//! Perft: counts the leaf positions reachable in exactly `depth` plies.
//! The counts for well-known positions are published, so any difference
//! means a move generation bug.

use crate::movegen::legal_moves;
use crate::position::{Position, START_FEN};
use crate::types::Move;

pub fn perft(pos: &Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = legal_moves(pos);
    if depth == 1 {
        return moves.len() as u64;
    }
    moves.iter().map(|&m| perft(&pos.make_move(m), depth - 1)).sum()
}

/// Perft split by first move. Used to find which move a wrong count hides behind.
/// Empty at depth 0, where there is no first move to split by.
pub fn divide(pos: &Position, depth: u32) -> Vec<(Move, u64)> {
    if depth == 0 {
        return Vec::new();
    }
    legal_moves(pos)
        .iter()
        .map(|&m| (m, perft(&pos.make_move(m), depth - 1)))
        .collect()
}

/// Positions and depths for the bench signature.
pub const BENCH: [(&str, u32); 6] = [
    (START_FEN, 4),
    ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 3),
    ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 4),
    ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", 3),
    ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", 3),
    ("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", 3),
];

/// Total node count over the `BENCH` positions. A change in this number means
/// move generation changed behaviour.
pub fn bench() -> u64 {
    BENCH
        .iter()
        .map(|&(fen, depth)| perft(&Position::from_fen(fen).expect("bench FEN is valid"), depth))
        .sum()
}
