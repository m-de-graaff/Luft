//! Move generation. Generates pseudo-legal moves, then keeps those that do
//! not leave the mover's own king attacked.

use crate::bitboard::{bishop_attacks, king_attacks, knight_attacks, pawn_attacks, pop_lsb, queen_attacks, rook_attacks};
use crate::position::{Position, BLACK_KINGSIDE, BLACK_QUEENSIDE, WHITE_KINGSIDE, WHITE_QUEENSIDE};
use crate::types::{Color, Move, MoveKind, PieceType, Square};

/// A fixed-capacity list of moves. No chess position has more than 218 legal moves.
pub struct MoveList {
    moves: [Move; 256],
    len: usize,
}

impl MoveList {
    pub fn new() -> MoveList {
        MoveList { moves: [Move::NULL; 256], len: 0 }
    }

    pub fn push(&mut self, m: Move) {
        self.moves[self.len] = m;
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_slice(&self) -> &[Move] {
        &self.moves[..self.len]
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Move> {
        self.as_slice().iter()
    }
}

impl Default for MoveList {
    fn default() -> MoveList {
        MoveList::new()
    }
}

const PROMOTIONS: [PieceType; 4] = [PieceType::Queen, PieceType::Rook, PieceType::Bishop, PieceType::Knight];

fn push_pawn_move(list: &mut MoveList, from: Square, to: Square, promotes: bool) {
    if promotes {
        for kind in PROMOTIONS {
            list.push(Move::new(from, to, MoveKind::Promotion(kind)));
        }
    } else {
        list.push(Move::new(from, to, MoveKind::Normal));
    }
}

/// Every move that obeys piece movement rules, ignoring whether it leaves the
/// mover's king in check.
pub fn pseudo_legal_moves(pos: &Position) -> MoveList {
    let mut list = MoveList::new();
    let us = pos.side();
    let them = us.flip();
    let own = pos.color_bb(us);
    let enemy = pos.color_bb(them);
    let occupied = pos.occupied();

    // Pawns.
    let (up, start_rank, last_rank): (i8, u8, u8) = match us {
        Color::White => (8, 1, 6),
        Color::Black => (-8, 6, 1),
    };
    let mut pawns = pos.pieces(us, PieceType::Pawn);
    while pawns != 0 {
        let from = pop_lsb(&mut pawns);
        let promotes = from.rank() == last_rank;
        let ahead = Square((from.0 as i8 + up) as u8);
        if occupied & ahead.bb() == 0 {
            push_pawn_move(&mut list, from, ahead, promotes);
            if from.rank() == start_rank {
                let two_ahead = Square((ahead.0 as i8 + up) as u8);
                if occupied & two_ahead.bb() == 0 {
                    list.push(Move::new(from, two_ahead, MoveKind::DoublePush));
                }
            }
        }
        let attacks = pawn_attacks(us, from);
        let mut captures = attacks & enemy;
        while captures != 0 {
            push_pawn_move(&mut list, from, pop_lsb(&mut captures), promotes);
        }
        if let Some(ep) = pos.ep() {
            if attacks & ep.bb() != 0 {
                list.push(Move::new(from, ep, MoveKind::EnPassant));
            }
        }
    }

    // Knights, bishops, rooks, queens and the king.
    for kind in [PieceType::Knight, PieceType::Bishop, PieceType::Rook, PieceType::Queen, PieceType::King] {
        let mut pieces = pos.pieces(us, kind);
        while pieces != 0 {
            let from = pop_lsb(&mut pieces);
            let mut targets = !own
                & match kind {
                    PieceType::Knight => knight_attacks(from),
                    PieceType::Bishop => bishop_attacks(from, occupied),
                    PieceType::Rook => rook_attacks(from, occupied),
                    PieceType::Queen => queen_attacks(from, occupied),
                    _ => king_attacks(from),
                };
            while targets != 0 {
                list.push(Move::new(from, pop_lsb(&mut targets), MoveKind::Normal));
            }
        }
    }

    // Castling. The king may not be in check or pass through an attacked square.
    // Whether it lands on an attacked square is left to the legality filter.
    let (rank, kingside, queenside) = match us {
        Color::White => (0u8, WHITE_KINGSIDE, WHITE_QUEENSIDE),
        Color::Black => (7u8, BLACK_KINGSIDE, BLACK_QUEENSIDE),
    };
    let king = Square::new(4, rank);
    let row = 8 * rank as u32;
    if pos.castling() & kingside != 0
        && occupied & (0x60u64 << row) == 0
        && !pos.is_attacked(king, them)
        && !pos.is_attacked(Square::new(5, rank), them)
    {
        list.push(Move::new(king, Square::new(6, rank), MoveKind::Castle));
    }
    if pos.castling() & queenside != 0
        && occupied & (0x0Eu64 << row) == 0
        && !pos.is_attacked(king, them)
        && !pos.is_attacked(Square::new(3, rank), them)
    {
        list.push(Move::new(king, Square::new(2, rank), MoveKind::Castle));
    }

    list
}

/// True if the pseudo-legal move `m` does not leave the mover's king attacked.
pub fn is_legal(pos: &Position, m: Move) -> bool {
    let next = pos.make_move(m);
    !next.is_attacked(next.king_sq(pos.side()), next.side())
}

pub fn legal_moves(pos: &Position) -> MoveList {
    let mut list = MoveList::new();
    for &m in pseudo_legal_moves(pos).iter() {
        if is_legal(pos, m) {
            list.push(m);
        }
    }
    list
}

/// Finds the legal move written as `text` in UCI notation ("e2e4", "e7e8q").
pub fn parse_uci_move(pos: &Position, text: &str) -> Option<Move> {
    legal_moves(pos).iter().copied().find(|m| m.to_uci() == text)
}
