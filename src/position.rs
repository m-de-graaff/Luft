//! A chess position: piece placement, side to move, castling rights, en passant
//! square, move counters and an incrementally maintained Zobrist hash.
//!
//! `Position` is `Copy`. Making a move returns a new position and leaves the
//! old one untouched, so there is no unmake.

use crate::bitboard::{bishop_attacks, king_attacks, knight_attacks, lsb, pawn_attacks, rook_attacks, RANK_1, RANK_8};
use crate::types::{Color, Move, MoveKind, Piece, PieceType, Square};
use crate::zobrist::ZOBRIST;

pub const WHITE_KINGSIDE: u8 = 1;
pub const WHITE_QUEENSIDE: u8 = 2;
pub const BLACK_KINGSIDE: u8 = 4;
pub const BLACK_QUEENSIDE: u8 = 8;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Castling rights that survive a move touching each square. A move clears the
/// rights of any king or rook home square it starts from or lands on.
const CASTLE_KEEP: [u8; 64] = {
    let mut keep = [15u8; 64];
    keep[0] = 15 & !WHITE_QUEENSIDE; // a1
    keep[4] = 15 & !(WHITE_KINGSIDE | WHITE_QUEENSIDE); // e1
    keep[7] = 15 & !WHITE_KINGSIDE; // h1
    keep[56] = 15 & !BLACK_QUEENSIDE; // a8
    keep[60] = 15 & !(BLACK_KINGSIDE | BLACK_QUEENSIDE); // e8
    keep[63] = 15 & !BLACK_KINGSIDE; // h8
    keep
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Position {
    pieces: [u64; 6],
    colors: [u64; 2],
    board: [Option<Piece>; 64],
    side: Color,
    castling: u8,
    ep: Option<Square>,
    halfmove: u16,
    fullmove: u16,
    hash: u64,
}

impl Position {
    pub fn startpos() -> Position {
        Position::from_fen(START_FEN).expect("start position FEN is valid")
    }

    /// Parses a FEN string. The halfmove and fullmove fields may be omitted.
    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        if parts.len() < 4 {
            return Err(format!("FEN needs at least 4 fields, got {}", parts.len()));
        }
        let mut pos = Position {
            pieces: [0; 6],
            colors: [0; 2],
            board: [None; 64],
            side: Color::White,
            castling: 0,
            ep: None,
            halfmove: 0,
            fullmove: 1,
            hash: 0,
        };

        let rows: Vec<&str> = parts[0].split('/').collect();
        if rows.len() != 8 {
            return Err(format!("FEN board needs 8 ranks, got {}", rows.len()));
        }
        for (i, row) in rows.iter().enumerate() {
            let rank = 7 - i as u8;
            let mut file = 0u8;
            for c in row.chars() {
                if let Some(digit) = c.to_digit(10) {
                    if !(1..=8).contains(&digit) || file as u32 + digit > 8 {
                        return Err(format!("rank {} does not have 8 squares", rank + 1));
                    }
                    file += digit as u8;
                } else {
                    let piece = Piece::from_char(c).ok_or_else(|| format!("bad piece letter '{c}'"))?;
                    if file > 7 {
                        return Err(format!("rank {} has too many squares", rank + 1));
                    }
                    pos.put(Square::new(file, rank), piece);
                    file += 1;
                }
            }
            if file != 8 {
                return Err(format!("rank {} does not have 8 squares", rank + 1));
            }
        }
        for color in [Color::White, Color::Black] {
            if pos.pieces(color, PieceType::King).count_ones() != 1 {
                return Err(format!("{color:?} must have exactly one king"));
            }
            if pos.color_bb(color).count_ones() > 16 {
                return Err(format!("{color:?} has more than 16 pieces"));
            }
        }
        if (pos.pieces[PieceType::Pawn.idx()] & (RANK_1 | RANK_8)) != 0 {
            return Err("pawns cannot stand on the first or eighth rank".to_string());
        }

        pos.side = match parts[1] {
            "w" => Color::White,
            "b" => Color::Black,
            other => return Err(format!("bad side to move '{other}'")),
        };

        if parts[2] != "-" {
            for c in parts[2].chars() {
                pos.castling |= match c {
                    'K' => WHITE_KINGSIDE,
                    'Q' => WHITE_QUEENSIDE,
                    'k' => BLACK_KINGSIDE,
                    'q' => BLACK_QUEENSIDE,
                    other => return Err(format!("bad castling letter '{other}'")),
                };
            }
        }
        // Keep only rights whose king and rook are still on their home squares,
        // so move generation never castles with a piece that is not there.
        for (right, color, king, rook) in [
            (WHITE_KINGSIDE, Color::White, 4, 7),
            (WHITE_QUEENSIDE, Color::White, 4, 0),
            (BLACK_KINGSIDE, Color::Black, 60, 63),
            (BLACK_QUEENSIDE, Color::Black, 60, 56),
        ] {
            let home = |sq: u8, kind| pos.board[sq as usize] == Some(Piece { color, kind });
            if !home(king, PieceType::King) || !home(rook, PieceType::Rook) {
                pos.castling &= !right;
            }
        }

        if parts[3] != "-" {
            let sq = Square::parse(parts[3]).ok_or_else(|| format!("bad en passant square '{}'", parts[3]))?;
            // Keep the square only if it is one a double push could have just passed over
            // and a pawn of the side to move could capture onto it. Two positions that
            // differ only in an unusable en passant square are the same position.
            let them = pos.side.flip();
            let (ep_rank, pushed_rank, start_rank) = match pos.side {
                Color::White => (5, 4, 6),
                Color::Black => (2, 3, 1),
            };
            let pushed = Square::new(sq.file(), pushed_rank);
            let plausible = sq.rank() == ep_rank
                && pos.board[sq.idx()].is_none()
                && pos.board[Square::new(sq.file(), start_rank).idx()].is_none()
                && pos.board[pushed.idx()] == Some(Piece { color: them, kind: PieceType::Pawn });
            if plausible && pawn_attacks(them, sq) & pos.pieces(pos.side, PieceType::Pawn) != 0 {
                pos.ep = Some(sq);
            }
        }

        if let Some(s) = parts.get(4) {
            pos.halfmove = s.parse().map_err(|_| format!("bad halfmove clock '{s}'"))?;
        }
        if let Some(s) = parts.get(5) {
            pos.fullmove = s.parse().map_err(|_| format!("bad fullmove number '{s}'"))?;
        }

        // The side that just moved may not have left its king attacked.
        let them = pos.side.flip();
        if pos.is_attacked(pos.king_sq(them), pos.side) {
            return Err(format!("{them:?} is in check but it is not their move"));
        }

        pos.hash = pos.compute_hash();
        Ok(pos)
    }

    pub fn to_fen(&self) -> String {
        let mut fen = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                match self.board[Square::new(file, rank).idx()] {
                    Some(piece) => {
                        if empty > 0 {
                            fen.push_str(&empty.to_string());
                            empty = 0;
                        }
                        fen.push(piece.to_char());
                    }
                    None => empty += 1,
                }
            }
            if empty > 0 {
                fen.push_str(&empty.to_string());
            }
            if rank > 0 {
                fen.push('/');
            }
        }
        fen.push(' ');
        fen.push(if self.side == Color::White { 'w' } else { 'b' });
        fen.push(' ');
        if self.castling == 0 {
            fen.push('-');
        } else {
            for (bit, c) in [(WHITE_KINGSIDE, 'K'), (WHITE_QUEENSIDE, 'Q'), (BLACK_KINGSIDE, 'k'), (BLACK_QUEENSIDE, 'q')] {
                if self.castling & bit != 0 {
                    fen.push(c);
                }
            }
        }
        fen.push(' ');
        match self.ep {
            Some(sq) => fen.push_str(&sq.to_string()),
            None => fen.push('-'),
        }
        fen.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        fen
    }

    pub fn side(&self) -> Color {
        self.side
    }

    /// Bitmask of `WHITE_KINGSIDE`, `WHITE_QUEENSIDE`, `BLACK_KINGSIDE`, `BLACK_QUEENSIDE`.
    pub fn castling(&self) -> u8 {
        self.castling
    }

    /// The en passant target square, present only when a capture onto it is possible.
    pub fn ep(&self) -> Option<Square> {
        self.ep
    }

    /// Plies since the last capture or pawn move.
    pub fn halfmove(&self) -> u16 {
        self.halfmove
    }

    pub fn hash(&self) -> u64 {
        self.hash
    }

    pub fn piece_on(&self, sq: Square) -> Option<Piece> {
        self.board[sq.idx()]
    }

    pub fn pieces(&self, color: Color, kind: PieceType) -> u64 {
        self.pieces[kind.idx()] & self.colors[color.idx()]
    }

    pub fn color_bb(&self, color: Color) -> u64 {
        self.colors[color.idx()]
    }

    pub fn occupied(&self) -> u64 {
        self.colors[0] | self.colors[1]
    }

    pub fn king_sq(&self, color: Color) -> Square {
        lsb(self.pieces(color, PieceType::King))
    }

    /// The hash recomputed from scratch. Must always equal `hash()`.
    pub fn compute_hash(&self) -> u64 {
        let mut hash = 0u64;
        for i in 0..64 {
            if let Some(piece) = self.board[i] {
                hash ^= ZOBRIST.piece[piece.color.idx()][piece.kind.idx()][i];
            }
        }
        hash ^= ZOBRIST.castling[self.castling as usize];
        if let Some(sq) = self.ep {
            hash ^= ZOBRIST.ep_file[sq.file() as usize];
        }
        if self.side == Color::Black {
            hash ^= ZOBRIST.side;
        }
        hash
    }

    /// True if any piece of colour `by` attacks `sq`.
    pub fn is_attacked(&self, sq: Square, by: Color) -> bool {
        let occupied = self.occupied();
        let queens = self.pieces(by, PieceType::Queen);
        pawn_attacks(by.flip(), sq) & self.pieces(by, PieceType::Pawn) != 0
            || knight_attacks(sq) & self.pieces(by, PieceType::Knight) != 0
            || king_attacks(sq) & self.pieces(by, PieceType::King) != 0
            || bishop_attacks(sq, occupied) & (self.pieces(by, PieceType::Bishop) | queens) != 0
            || rook_attacks(sq, occupied) & (self.pieces(by, PieceType::Rook) | queens) != 0
    }

    /// True if the side to move is in check.
    pub fn in_check(&self) -> bool {
        self.is_attacked(self.king_sq(self.side), self.side.flip())
    }

    fn put(&mut self, sq: Square, piece: Piece) {
        debug_assert!(self.board[sq.idx()].is_none());
        self.pieces[piece.kind.idx()] |= sq.bb();
        self.colors[piece.color.idx()] |= sq.bb();
        self.board[sq.idx()] = Some(piece);
        self.hash ^= ZOBRIST.piece[piece.color.idx()][piece.kind.idx()][sq.idx()];
    }

    fn remove(&mut self, sq: Square) -> Piece {
        let piece = self.board[sq.idx()].expect("remove from an empty square");
        self.pieces[piece.kind.idx()] ^= sq.bb();
        self.colors[piece.color.idx()] ^= sq.bb();
        self.board[sq.idx()] = None;
        self.hash ^= ZOBRIST.piece[piece.color.idx()][piece.kind.idx()][sq.idx()];
        piece
    }

    /// Returns the position after `m`. `m` must be pseudo-legal in this position;
    /// the result may leave the mover's king in check, which the caller checks.
    pub fn make_move(&self, m: Move) -> Position {
        let mut pos = *self;
        let us = pos.side;
        let them = us.flip();
        let from = m.from();
        let to = m.to();
        let kind = m.kind();

        if let Some(sq) = pos.ep {
            pos.hash ^= ZOBRIST.ep_file[sq.file() as usize];
        }
        pos.ep = None;
        pos.hash ^= ZOBRIST.castling[pos.castling as usize];
        pos.halfmove = pos.halfmove.saturating_add(1);

        if kind == MoveKind::EnPassant {
            pos.remove(Square::new(to.file(), from.rank()));
        } else if pos.board[to.idx()].is_some() {
            pos.remove(to);
            pos.halfmove = 0;
        }

        let moved = pos.remove(from);
        if moved.kind == PieceType::Pawn {
            pos.halfmove = 0;
        }
        match kind {
            MoveKind::Promotion(promoted) => pos.put(to, Piece { color: us, kind: promoted }),
            _ => pos.put(to, moved),
        }

        if kind == MoveKind::Castle {
            let rank = from.rank();
            let (rook_from, rook_to) = if to.file() == 6 { (7, 5) } else { (0, 3) };
            let rook = pos.remove(Square::new(rook_from, rank));
            pos.put(Square::new(rook_to, rank), rook);
        }

        if kind == MoveKind::DoublePush {
            let passed = Square::new(from.file(), (from.rank() + to.rank()) / 2);
            if pawn_attacks(us, passed) & pos.pieces(them, PieceType::Pawn) != 0 {
                pos.ep = Some(passed);
                pos.hash ^= ZOBRIST.ep_file[passed.file() as usize];
            }
        }

        pos.castling &= CASTLE_KEEP[from.idx()] & CASTLE_KEEP[to.idx()];
        pos.hash ^= ZOBRIST.castling[pos.castling as usize];

        pos.side = them;
        pos.hash ^= ZOBRIST.side;
        if us == Color::Black {
            pos.fullmove = pos.fullmove.saturating_add(1);
        }
        pos
    }

    /// Returns the position with the side to move passing: no piece moves, the
    /// en passant square is cleared and the other side is to move. Only for the
    /// search's null-move pruning; must not be called when in check.
    pub fn make_null_move(&self) -> Position {
        let mut pos = *self;
        if let Some(sq) = pos.ep {
            pos.hash ^= ZOBRIST.ep_file[sq.file() as usize];
        }
        pos.ep = None;
        pos.halfmove = pos.halfmove.saturating_add(1);
        pos.side = pos.side.flip();
        pos.hash ^= ZOBRIST.side;
        pos
    }
}
