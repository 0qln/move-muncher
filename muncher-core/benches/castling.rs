use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use muncher_core::perft_fen;

/// Castling-focused micro positions (bare kings + rooks, so castling dominates
/// the move mix). Each case stresses a different castling code path.
const CASES: &[(&str, &str, u8)] = &[
    ("both_sides", "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", 5),
    ("white_only", "6k1/8/8/8/8/8/8/R3K2R w KQ - 0 1", 5),
    ("one_side", "6k1/8/8/8/8/8/8/R3K2R w Q - 0 1", 5),
    ("no_rights", "r3k2r/8/8/8/8/8/8/R3K2R w - - 0 1", 5),
    // castling gate is skipped when in check
    ("in_check", "4r2k/8/8/8/8/8/8/R3K2R w KQ - 0 1", 5),
    // path attacked: castling is rejected by the attackers_to checks
    ("attacked_path", "2r2rk1/8/8/8/8/8/8/R3K2R w KQ - 0 1", 5),
    // rights get forfeited mid-search (king/rook move-away-and-return lines)
    ("forfeit_churn", "r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R b KQkq - 0 1", 4),
];

fn castling(c: &mut Criterion) {
    let mut group = c.benchmark_group("castling");
    group.sample_size(30);
    for (name, fen, depth) in CASES {
        group.bench_with_input(BenchmarkId::from_parameter(name), fen, |b, fen| {
            b.iter(|| perft_fen(black_box(fen), *depth))
        });
    }
    group.finish();
}

criterion_group!(benches, castling);
criterion_main!(benches);
