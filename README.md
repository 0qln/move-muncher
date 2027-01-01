# move-muncher

A bulk chess move generator.

## Usage

```sh
nix develop
cargo run -p muncher --release -- --depth 6 --fen "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1"
```

Without `--fen` it counts from the starting position.
The build uses `-C target-cpu=native` (`.cargo/config.toml`), so binaries need
a CPU as new as the one they were built on.

## Compared to Gigantua

[Gigantua](https://github.com/Gigantua/Gigantua) is a fast C++ bulk perft generator. Both count the same
positions, single-threaded, no transposition table, with bulk leaf counting.

| position | depth | nodes | move-muncher | Gigantua | muncher faster by |
|---|---:|---:|---:|---:|---:|
| startpos | 7 | 3,195,901,860 | 3.27 s (976 MN/s) | 3.56 s (899 MN/s) | 9% |
| kiwipete | 6 | 8,031,647,685 | 5.94 s (1353 MN/s) | 6.40 s (1254 MN/s) | 8% |
| pos3 | 8 | 3,009,794,393 | 3.71 s (812 MN/s) | 3.71 s (811 MN/s) | 0% |
| pos4 | 6 | 706,045,033 | 0.55 s (1288 MN/s) | 0.59 s (1205 MN/s) | 7% |
| pos5 | 6 | 3,048,196,529 | 2.57 s (1187 MN/s) | 2.81 s (1086 MN/s) | 9% |
| pos6 | 6 | 6,923,051,137 | 4.44 s (1559 MN/s) | 5.09 s (1361 MN/s) | 15% |

Best of 5 runs each, Intel i7-9700, 2027-01-01. move-muncher at `df78353`,
nightly-2027-01-01, `target-cpu=native`; Gigantua at `2e82933`, C++20 `-O3
-march=x86-64-v3`. move-muncher's times are whole-process wall time, Gigantua's
are its own reported time for the last depth, so process startup counts only
against move-muncher. Node counts match on every position.

## Inspiration

- [Stockfish](https://github.com/official-stockfish/Stockfish)
- [Gigantua](https://github.com/Gigantua/Gigantua)
- [Nephrid](https://github.com/0qln/Nephrid)
