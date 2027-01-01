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
- `muncher-core/` — the move generator (lib `muncher_core`), plus `benches/perft.rs`.
- `~/repos/nephrid` — the **reference engine**. `muncher-core` depends on its
  `engine` crate for primitives (`Bitboard`, `Square`, magic bitboards, attack
  lookups, FEN parsing via `PieceInfo`) but has its own board, movegen and
  make/unmake. Treat nephrid
  as the correctness oracle and the benchmark reference.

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
hot path — keep changes surgical.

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
- **`cargo bench` runs lib/bin too.** By default it also benches the lib/bin
  targets with the *standard* test harness, which rejects criterion flags
  (`--save-baseline`). Both crates set `bench = false`
  (`[lib] bench = false`, `[[bin]] bench = false`) so only the criterion target
  runs.

## Toolchain

- Nightly Rust, edition 2024. Uses `#![feature(const_trait_impl)]` and
  `#![feature(const_cmp)]`; also `#![allow(unused_labels)]`,
  `#![allow(non_camel_case_types)]`.
- Nix shell (`flake.nix`) provides the dev environment.

## Testing & benchmarking

- **Tests** = perft against canonical node counts: the six standard positions
  (startpos, kiwipete, pos3–6) plus one with an en-passant square in the FEN.
  Run with `cargo test --release -p muncher_core` — depth-5/6 perft is slow in a
  debug build.
- **Benchmarks** = criterion over those positions: `cargo bench -p muncher_core`.
  Save/compare baselines with `--save-baseline <name>` / `--baseline <name>`.
- **Ground truth** = nephrid (`go perft N` UCI command, or its own perft tests).

## Style

- Prefer type-level state and macro dispatch over runtime branches in the hot
  path. When a type transition can't express a rule, backstop it with a runtime
  field and say so in a comment.
- Comment the *why* (compile-time elimination, ghost-cell single-ownership), not
  the *what*.
- Use `#[rustfmt::skip]` where formatting fights the code (e.g. the `Castling`
  table); `#[allow(...)]` for generated type names (`_0000`..`_1111`).
- Keep `fold_moves` surgical.
