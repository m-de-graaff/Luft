//! Static evaluation: material plus piece-square tables, blended between
//! middlegame and endgame values by the material left on the board.
//!
//! The tables are built from simple rules (centralise knights, advance pawns,
//! keep the king home in the middlegame and central in the endgame) rather
//! than tuned. Piece 3 replaces this whole module with a network.

use crate::position::Position;
use crate::types::{Color, PieceType};

/// Middlegame and endgame value of each piece type, in centipawns.
const MATERIAL: [(i32, i32); 6] = [(100, 120), (320, 300), (330, 310), (500, 520), (950, 950), (0, 0)];

/// Contribution of each piece type to the game phase. 24 is a full board.
const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const MAX_PHASE: i32 = 24;

/// Distance from the nearest edge: 0 on the rim, 3 on the four centre squares.
const fn ring(file: i32, rank: i32) -> i32 {
    let f = if file < 7 - file { file } else { 7 - file };
    let r = if rank < 7 - rank { rank } else { 7 - rank };
    if f < r { f } else { r }
}

/// Positional bonus for a white piece of `kind` on (`file`, `rank`), as (middlegame, endgame).
const fn square_bonus(kind: usize, file: i32, rank: i32) -> (i32, i32) {
    let ring = ring(file, rank);
    let central_file = file == 3 || file == 4;
    match kind {
        // Pawn: advance, and hold the centre in the middlegame.
        0 => {
            let advance = if rank >= 1 { rank - 1 } else { 0 };
            let centre = if central_file && rank >= 3 { 12 } else { 0 };
            (6 * advance + centre, 12 * advance)
        }
        // Knight: strongly prefers the centre.
        1 => (10 * ring - 15, 8 * ring - 12),
        // Bishop: mildly prefers the centre.
        2 => (5 * ring - 5, 5 * ring - 5),
        // Rook: the seventh rank and the central files.
        3 => {
            let seventh = if rank == 6 { 20 } else { 0 };
            (seventh + if central_file { 5 } else { 0 }, seventh / 2)
        }
        // Queen: slightly central in the middlegame, more so in the endgame.
        4 => (2 * ring - 3, 6 * ring - 9),
        // King: tucked in a corner of the home rank in the middlegame, central in the endgame.
        _ => {
            let mg = if rank == 0 {
                if file <= 2 || file >= 6 { 20 } else { 0 }
            } else {
                -20 * if rank < 3 { rank } else { 3 }
            };
            (mg, 12 * ring - 18)
        }
    }
}

/// `TABLES[phase][kind][square]` for White, material included. Black reads the
/// square mirrored vertically.
const TABLES: [[[i32; 64]; 6]; 2] = {
    let mut t = [[[0; 64]; 6]; 2];
    let mut kind = 0;
    while kind < 6 {
        let mut sq = 0;
        while sq < 64 {
            let (mg, eg) = square_bonus(kind, (sq % 8) as i32, (sq / 8) as i32);
            t[0][kind][sq] = MATERIAL[kind].0 + mg;
            t[1][kind][sq] = MATERIAL[kind].1 + eg;
            sq += 1;
        }
        kind += 1;
    }
    t
};

/// Static evaluation in centipawns from the point of view of the side to move.
pub fn evaluate(pos: &Position) -> i32 {
    let mut mg = 0;
    let mut eg = 0;
    let mut phase = 0;
    for kind in PieceType::ALL {
        let k = kind.idx();
        for (color, sign, flip) in [(Color::White, 1, 0), (Color::Black, -1, 56)] {
            let mut bb = pos.pieces(color, kind);
            while bb != 0 {
                let sq = bb.trailing_zeros() as usize ^ flip;
                bb &= bb - 1;
                mg += sign * TABLES[0][k][sq];
                eg += sign * TABLES[1][k][sq];
                phase += PHASE[k];
            }
        }
    }
    let phase = phase.min(MAX_PHASE);
    let score = (mg * phase + eg * (MAX_PHASE - phase)) / MAX_PHASE;
    match pos.side() {
        Color::White => score,
        Color::Black => -score,
    }
}

/// A hash of the pawn structure alone, used to index correction history.
pub fn pawn_hash(pos: &Position) -> u64 {
    let white = pos.pieces(Color::White, PieceType::Pawn);
    let black = pos.pieces(Color::Black, PieceType::Pawn);
    let h = white.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ black.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(32);
    h ^ (h >> 29)
}
