//! Basic value types: colours, pieces, squares and moves.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub const fn flip(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }

    pub const fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PieceType {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceType {
    pub const ALL: [PieceType; 6] = [
        PieceType::Pawn,
        PieceType::Knight,
        PieceType::Bishop,
        PieceType::Rook,
        PieceType::Queen,
        PieceType::King,
    ];

    pub const fn idx(self) -> usize {
        self as usize
    }

    /// Lower-case letter: p, n, b, r, q, k.
    pub fn to_char(self) -> char {
        b"pnbrqk"[self.idx()] as char
    }

    /// Accepts either case.
    pub fn from_char(c: char) -> Option<PieceType> {
        match c.to_ascii_lowercase() {
            'p' => Some(PieceType::Pawn),
            'n' => Some(PieceType::Knight),
            'b' => Some(PieceType::Bishop),
            'r' => Some(PieceType::Rook),
            'q' => Some(PieceType::Queen),
            'k' => Some(PieceType::King),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Piece {
    pub color: Color,
    pub kind: PieceType,
}

impl Piece {
    /// FEN letter: upper case for White, lower case for Black.
    pub fn to_char(self) -> char {
        let c = self.kind.to_char();
        match self.color {
            Color::White => c.to_ascii_uppercase(),
            Color::Black => c,
        }
    }

    pub fn from_char(c: char) -> Option<Piece> {
        let kind = PieceType::from_char(c)?;
        let color = if c.is_ascii_uppercase() { Color::White } else { Color::Black };
        Some(Piece { color, kind })
    }
}

/// A board square. 0 is a1, 7 is h1, 56 is a8, 63 is h8.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Square(pub u8);

impl Square {
    /// `file` and `rank` are both 0..=7 (file 0 is the a-file, rank 0 is the first rank).
    pub const fn new(file: u8, rank: u8) -> Square {
        Square(rank * 8 + file)
    }

    pub const fn file(self) -> u8 {
        self.0 & 7
    }

    pub const fn rank(self) -> u8 {
        self.0 >> 3
    }

    pub const fn idx(self) -> usize {
        self.0 as usize
    }

    /// Bitboard with only this square set.
    pub const fn bb(self) -> u64 {
        1u64 << self.0
    }

    /// Parses algebraic notation such as "e4".
    pub fn parse(s: &str) -> Option<Square> {
        let b = s.as_bytes();
        if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
            return None;
        }
        Some(Square::new(b[0] - b'a', b[1] - b'1'))
    }
}

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", (b'a' + self.file()) as char, (b'1' + self.rank()) as char)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveKind {
    /// Any move that is not one of the special cases below, captures included.
    Normal,
    /// A pawn advancing two squares from its starting rank.
    DoublePush,
    /// Encoded as the king's move: e1g1, e1c1, e8g8, e8c8.
    Castle,
    EnPassant,
    Promotion(PieceType),
}

/// A move packed into 16 bits: from (6 bits), to (6 bits), kind (4 bits).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Move(u16);

impl Move {
    /// Placeholder for "no move". Never produced by the move generator.
    pub const NULL: Move = Move(0);

    pub fn new(from: Square, to: Square, kind: MoveKind) -> Move {
        let flag: u16 = match kind {
            MoveKind::Normal => 0,
            MoveKind::DoublePush => 1,
            MoveKind::Castle => 2,
            MoveKind::EnPassant => 3,
            MoveKind::Promotion(PieceType::Knight) => 4,
            MoveKind::Promotion(PieceType::Bishop) => 5,
            MoveKind::Promotion(PieceType::Rook) => 6,
            MoveKind::Promotion(PieceType::Queen) => 7,
            MoveKind::Promotion(other) => panic!("cannot promote to {other:?}"),
        };
        Move(from.0 as u16 | (to.0 as u16) << 6 | flag << 12)
    }

    pub const fn from(self) -> Square {
        Square((self.0 & 63) as u8)
    }

    pub const fn to(self) -> Square {
        Square((self.0 >> 6 & 63) as u8)
    }

    pub fn kind(self) -> MoveKind {
        match self.0 >> 12 {
            0 => MoveKind::Normal,
            1 => MoveKind::DoublePush,
            2 => MoveKind::Castle,
            3 => MoveKind::EnPassant,
            4 => MoveKind::Promotion(PieceType::Knight),
            5 => MoveKind::Promotion(PieceType::Bishop),
            6 => MoveKind::Promotion(PieceType::Rook),
            _ => MoveKind::Promotion(PieceType::Queen),
        }
    }

    /// UCI long algebraic notation: "e2e4", "e7e8q", "e1g1".
    pub fn to_uci(self) -> String {
        let mut s = format!("{}{}", self.from(), self.to());
        if let MoveKind::Promotion(kind) = self.kind() {
            s.push(kind.to_char());
        }
        s
    }
}

impl fmt::Debug for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_uci())
    }
}
