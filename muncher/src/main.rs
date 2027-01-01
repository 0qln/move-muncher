use std::time::Instant;

use clap::{Parser, ValueEnum};
use muncher_core::{DivideVisitor, UciMove, perft_divide_fen, perft_fen};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long)]
    depth: u8,

    /// FEN string (defaults to the starting position).
    #[arg(long)]
    fen: Option<String>,

    #[arg(long, value_enum, default_value_t = Mode::Count)]
    mode: Mode,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
enum Mode {
    /// Only the node count.
    Count,
    /// Every depth up to `--depth`, each timed, like Gigantua.
    Gigantua,
    /// Node count per root move, then the total, like `go perft` in
    /// Stockfish and nephrid.
    Uci,
}

/// Prints each root move with its node count, as `go perft` does.
struct PrintRootMoves;

impl DivideVisitor for PrintRootMoves {
    fn visit<M: UciMove>(&mut self, m: &M, nodes: u64) {
        println!("{}: {nodes}", m.uci());
    }
}

fn main() {
    let args = Args::parse();

    let fen = args.fen.as_deref().unwrap_or("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    match args.mode {
        Mode::Count => println!("{}", perft_fen(fen, args.depth)),
        Mode::Gigantua => {
            println!("Depth: {} - {fen}", args.depth);
            for depth in 1..=args.depth {
                let start = Instant::now();
                let nodes = perft_fen(fen, depth);
                let elapsed = start.elapsed();
                let mnps = nodes as f64 / elapsed.as_secs_f64() / 1e6;
                println!("Perft {depth}: {nodes} {}ms {mnps:.2} MNodes/s", elapsed.as_millis());
            }
        }
        Mode::Uci => {
            let start = Instant::now();
            let nodes = perft_divide_fen(fen, args.depth, &mut PrintRootMoves);
            let elapsed = start.elapsed();
            let nps = (nodes as f64 / elapsed.as_secs_f64()) as u64;
            println!("\nNodes searched: {nodes}");
            println!("Time: {:.2} ms", elapsed.as_secs_f64() * 1e3);
            println!("Nodes per second: {nps}");
        }
    }
}
