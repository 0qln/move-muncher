# AGENTS.md

Guidance for AI agents working in this repository.

## What this is

`move-muncher` is a chess move generator optimized for raw perft speed. It pairs a
**type-level position-state machine** (turn, castling rights, en-passant
availability all live in `Pos`'s type parameters) with **bitboard move
generation**, and leans on **compile-time branch elimination** to drop whole
move classes when the position type says they're impossible.

Speed is the whole point. When in doubt, prefer the compile-time/type-level
solution over a runtime branch in the hot path.

## Layout

- `muncher/` — thin CLI (`cargo run -p muncher --release -- --depth N --fen "..."`).
- `muncher-core/` — the move generator (lib `muncher_core`), plus criterion
  benches in `benches/` (`perft.rs`, `castling.rs`).
- `~/repos/nephrid` — the **reference engine**. `muncher-core` depends on its
  `engine` crate for primitives (`Bitboard`, `Square`, magic/`pext` slider
  lookups, attack tables, FEN parsing via `PieceInfo`) but has its own board,
  movegen and make/unmake. Treat nephrid as the correctness oracle.
  The dependency is a git dependency on nephrid's GitHub repo, pinned by
  `Cargo.lock` (`cargo update -p engine` to move it), not the local checkout.
  It uses `default-features = false`: the default `nnue` feature embeds a
  network from Git LFS, which cargo's git checkout doesn't fetch.
- `~/repos/Gigantua` — a fast C++ perft (`nix run . -- "<fen>" <depth>`), the
  speed reference. Its `Movelist.hpp` is where several of the techniques below
  came from.

## Core design

### Type-level position state

`Pos<'a, 'id, Turn, Castling, EpSquare>` — the side to move, castling rights and
en-passant availability are phantom type parameters, not runtime fields.

- `Turn` = `turns::White | turns::Black`
- `Castling` = 16 states (`castling::_0000 .. _1111`), one per rights bitmask
- `EpSquare` = `ep_squares::None | ep_squares::Some`

Only what the type can't encode is runtime. `Board` holds one bitboard per
color and piece type, the two color occupancies and the en-passant square;
castling rights exist only in `C`. nephrid's `PieceInfo` is only used at the
edges (FEN parsing and export), never in the hot path.

### Moves and make/unmake

A move is `MoveValue<F>` where `F: MoveFlag` is a ZST. The flags that move a
piece carry its type as a `PieceKind` ZST (`Quiet<P>`, `Capture<P>`,
`CaptureRook*<P>`, `Promotion<P>`, `CapturePromotion<P>`; plus
`DoublePawnPush`, `EnPassant`, `KingCastle`, `QueenCastle`). Each flag knows:

- how to `make`/`unmake` the board in place: XORs on the piece boards it
  names, which unmake repeats. A capture records the captured piece's type
  (found by testing the enemy boards) so unmake can put it back;
- how to transform the type-level state (`ApplyCastling<C, T>`, `ApplyEp`).

So every emit site must name the moving piece's type; the slider loops are
split into rooks, bishops and queens for that.

Wrapper flags add a castling transition on top of the wrapped flag's board
update: `KingMove<F>`, `RookLeavesK<F>`/`RookLeavesQ<F>` (a rook leaving its
home square) and `TakesRookK<F>`/`TakesRookQ<F>` (a promotion capturing a home
rook). They keep `C` exact.

`Pos::make_move` returns `Pos<T::Next, C::Next<M, T>, Ep::Next<M>>`, so the type
state advances in lockstep with the move at zero runtime cost.

### Compile-time branching

Two gates rely on dead-code elimination to remove whole move classes:

- castling: `C::has_k::<T>()` / `C::has_q::<T>()` (`const trait` methods —
  `Castling` is `const trait`), which also decide whether a home rook's moves
  need the `RookLeaves*` flags.
- en passant: `if Ep::AVAILABLE { ... }` (an associated const).

For these to be correct, `perft_fen_dispatch!` must map the runtime FEN fields
(side, castling mask, ep) onto the matching `Pos<...>` type. Keep the macro's
arms in sync with the type state it instantiates.

### Ghost cells

The board lives in a `GhostCell`; `Pos` holds `&GhostCell`. Single-owner
borrowing is checked statically — no `RefCell` overhead. `fold_moves` reads the
board's `Copy` state (~a dozen `u64` bitboards) into a `Snapshot` so it can drop
the borrow before the visitor takes the token mutably.

### Move generation

`fold_moves` is the single monolithic legal-move generator, generic over a
`MoveVisitor` accumulator (used by `perft`; the same shape serves move lists).
Checks, pins, evasions, castling and en passant are all handled inline. It is the
hot path — keep changes surgical. Its parts, in order:

- **Setup** (once per node, ~15% of the time): checkers from the knight and
  pawn lookups, plus the slider lookups only when an enemy slider stands on
  the king's empty-board lines. Pins as two masks, `pin_hv` (ranks/files) and
  `pin_d12` (diagonals): the squares between pinner and king plus the pinner,
  i.e. where a piece pinned on that line may still go. `blockers` is their union.
- **Pieces**: unpinned and pinned sets are looped over separately, so only the
  rare pinned ones pay for a mask. Pinned knights never move; a pinned slider
  uses its line's mask, and a pinned queen moves like a rook or a bishop
  depending on the line.
- **Pawns**: all at once with shifts, no per-pawn loop. The block is a macro
  expanded twice: with constant empty pin masks when no pawn is pinned
  (decided once per node) and with the real ones otherwise. Handling pins
  unconditionally cost ~14 instructions per node.
- **King moves and castling**: nothing is tested when the king has no target
  square (castling needs f1/d1 empty, and those are king targets). Up to
  `KING_TARGETS_TESTED_ONE_BY_ONE` targets are tested with `attackers_to`; with
  more, one enemy attack map is built. Castling reads f/d from the resulting
  safe set.
- **Counting**: a visitor with `const BULK: bool = true` (the leaf counter)
  makes every emit site add a whole target set with one popcount instead of
  looping over it. The leaf counter runs in `#[inline(never)] count_leaves` on
  `Pos<T, C::OnlyOf<T>, Ep>` (the opponent's rights can't matter without
  making a move), so 16 leaf copies are shared by all `perft` copies.

## Invariants

- `Ep::AVAILABLE == true` iff `board.ep_square.is_some()`.
- The type-level `C` is the only record of castling rights, and it is exact: a
  right is in `C` iff its king and rook never left home and the rook wasn't
  captured. Every move that can forfeit a right must carry a flag whose
  `ApplyCastling` drops it (`KingMove`, `RookLeaves*`, `CaptureRook*`,
  `TakesRook*`, the castles). A move emitted with a plain flag from a king or a
  home rook makes `C` stale and generates illegal castles.
- Positions enter only through `LegalBoard::parse` (one king per side, side
  not to move not in check, no back-rank pawns, castling rights backed by king
  and rook on home squares, ep square after a real double push). `Pos::new` is
  private and takes a `LegalBoard`, so the hot path trusts these invariants
  (`unwrap_unchecked`, no re-checks) instead of testing them at every node.
  A new invariant the hot path relies on belongs in `parse`, not in `fold_moves`.

## Lessons learned (do not reintroduce these)

- **Castling staleness.** Castling rights were once type-level-only, and a
  plain `Quiet` king/rook move couldn't clear them, so the engine generated
  illegal castles in "move away, return, castle" lines. It was first fixed with
  a runtime `Board::castling` byte; now the wrapper flags (`KingMove`,
  `RookLeaves*`, `TakesRook*`) clear the rights in `C` itself, and the byte is
  gone. While both existed, a debug check that they agreed at every node held
  across the perft suite.
- **Measured and rejected** (don't retry without a new idea):
  - *Copy-make* (each node gets its own board copy, no unmake): about the same
    instructions, 1–7% slower than in-place XOR make/unmake.
  - *Prefilters that skip a little work behind a branch* (a cheap test before
    the second pin lookup, a king-zone filter for the enemy attack map): fewer
    instructions, but the new branches and variable loop lengths mispredict,
    and they came out neutral or slower. A skipped lookup is often cheaper than
    the branch that decides to skip it. The prefilters that paid skip a lot at
    once: the slider check lookups, or the whole king section.
  - *Always building the enemy attack map* for king moves: 12% slower on pos6,
    where a castled king has exactly one free square; hence the threshold.
  - *Outlining `Counter::invoke`*: much less code, but +4% instructions from
    the calls; pos3/pos6 5–7% slower.
  - *Combining the checker and pin lookups* (x-ray through our first piece on
    each king ray): fewer branch misses, but two dependent lookups per node;
    net neutral to slightly slower.
- **`cargo bench` runs lib/bin too.** By default it also benches the lib/bin
  targets with the *standard* test harness, which rejects criterion flags
  (`--save-baseline`). Both crates set `bench = false`
  (`[lib] bench = false`, `[[bin]] bench = false`) so only the criterion target
  runs.

## Toolchain

- Nightly Rust, edition 2024. Uses `#![feature(const_trait_impl)]`,
  `#![feature(const_cmp)]` and `#![feature(const_convert)]`; also
  `#![allow(unused_labels)]`, `#![allow(non_camel_case_types)]`.
- `.cargo/config.toml` builds with `-C target-cpu=native`: without it x86-64
  has no `popcnt` (count_ones becomes ~12 instructions; the native build was
  24–42% faster) and nephrid's `pext` slider lookups fall back to magics.
  Binaries won't run on CPUs older than the build host.
- Nix shell (`flake.nix`) provides the dev environment.

## Testing & benchmarking

- **Tests** = perft against canonical node counts: the six standard positions
  (startpos, kiwipete, pos3–6) plus one with an en-passant square in the FEN,
  and `LegalBoard` round-trip and rejection tests. Run with
  `cargo test --release -p muncher_core` — depth-5/6 perft is slow in a debug
  build.
- **Debug-build perft** at depth 4–5 (`cargo build -p muncher`, then
  `target/debug/muncher --depth N --fen ...`) runs the `debug_assert!`s and the
  `unwrap_unchecked` checks the release build trusts. Run it after changes to
  move generation, against the canonical counts or nephrid.
- **Benchmarks** = criterion over those positions: `cargo bench -p muncher_core`.
  Save/compare baselines with `--save-baseline <name>` / `--baseline <name>`.
  A baseline from before a build-flag change (e.g. `target-cpu`) isn't comparable.
- **Comparing two builds**: run them alternately on the same positions (the
  machine's load drifts) and look at `perf stat -e instructions,cycles,branch-misses`
  too. Changes of ±2–4% on single positions are often code-layout effects of
  `fold_moves` as a whole; instruction counts separate those from real work.
  Check every position: a change that helps the opening often costs pos3
  (endgame) or pos6 (castled kings), and the reverse.
- **Profiling**: `--profile profiling` (release plus debug info). Almost all of
  `fold_moves` is inlined, so attribute samples through the inline chain
  (`addr2line -i`) to sections of `fold_moves`; single-line attributions at
  function entry/exit are unreliable.
- **Ground truth** = nephrid (`go perft N` UCI command, or its own perft tests).

## Style

- Prefer type-level state and macro dispatch over runtime branches in the hot
  path. When a type transition can't express a rule, backstop it with a runtime
  field and say so in a comment.
- Comment the *why* (compile-time elimination, ghost-cell single-ownership,
  what was measured), not the *what*.
- Use `#[rustfmt::skip]` where formatting fights the code (e.g. the `Castling`
  table); `#[allow(...)]` for generated type names (`_0000`..`_1111`).
- Keep `fold_moves` surgical.
