# Luft Piece 1: Board, Move Generation and UCI — Implementation Plan

> **To execute:** use the `executing-plans` skill. Steps use `- [ ]` for tracking.

**Goal:** A Rust crate that represents chess positions, generates exactly the legal moves, and speaks enough UCI to play legal games in a GUI.

**Architecture:** One crate, `luft`, with a library and a thin binary. Positions are `Copy`; making a move returns a new position, so there is no unmake. Move generation produces pseudo-legal moves and filters out those that leave the mover's king attacked. Correctness is pinned by published move counts (perft), random games compared against an independent library, and a fixed node-count signature.

**Tech stack:** Rust stable (1.80 or newer), no runtime dependencies. Dev-dependency: `shakmaty` 0.27 (reference move generator for the fuzz test).

**Design:** `docs/design/2026-12-07-luft-engine.md`. This plan covers piece 1 only.

**Status of the code below:** every file in this plan was compiled and run on 2026-12-07 with Rust 1.97.1 on Windows. All 41 tests pass, the slow perft test passes (about 595 million positions in 30 s, roughly 20 million per second on one thread), `cargo clippy --all-targets` is clean, and `luft bench` prints `500117 nodes`.

**Amended 2026-12-07 after execution.** Code review of the first build found that `from_fen` accepted inconsistent positions (castling rights with no rook, impossible en passant squares, the side not to move in check), and each one crashed the engine on `go`. It also found that `go perft 0` gave the wrong count and that the move counters could overflow. The code, tests and counts below include those fixes: 48 tests now, re-run with Rust 1.100.1. `luft bench` still prints `500117 nodes`. The plan is still a hypothesis on your machine: if a step's result differs from what is written, stop and find out why before going on.

## Global Constraints

- Crate root is the repository root (`C:\Development\Luft`): `Cargo.toml` sits next to `LICENSE`.
- Rust edition 2021. No `unsafe`. No runtime dependencies.
- `cargo clippy --all-targets` must report no warnings at the end of every task.
- Standard chess only. No Chess960.
- Squares are numbered 0..=63 with a1 = 0, h1 = 7, a8 = 56, h8 = 63. Files and ranks are 0..=7.
- Castling is encoded as the king's move (`e1g1`, `e1c1`, `e8g8`, `e8c8`), which is also UCI notation.
- The en passant square is stored only when a pawn of the side to move attacks it. A FEN that names an unusable en passant square is read as having none.
- `from_fen` returns only positions that move generation can handle. It drops castling rights whose king or rook is not on its home square. It drops an en passant square that no double push could have produced: wrong rank, an occupied square, no enemy pawn just past it, or that pawn's start square occupied. It rejects positions where the side not to move is in check, pawns stand on the first or eighth rank, or a side has more than 16 pieces. It rejects rank digits outside 1–8 and ranks that run past the h-file. The engine never panics on a FEN it accepted.
- Move counters saturate at `u16::MAX` rather than overflow.
- Tests live in `tests/` as integration tests, one file per module.
- `Cargo.lock` is committed (the crate builds a binary).

## Prerequisites

- Rust stable via rustup, with the MSVC toolchain and the Visual Studio "Desktop development with C++" workload (x64 libraries).
- If linking fails with `LNK1104: cannot open file 'msvcrt.lib'`, the Visual Studio install Rust picked has no x64 libraries. Add the C++ workload to it, or run cargo from that install's "x64 Native Tools Command Prompt".
- Internet access on the first `cargo test`, to download `shakmaty`.

## File map

| File | Responsibility |
|---|---|
| `Cargo.toml` | Package, dev-dependency, build profiles |
| `src/lib.rs` | Module declarations only |
| `src/types.rs` | `Color`, `PieceType`, `Piece`, `Square`, `MoveKind`, `Move` |
| `src/bitboard.rs` | Bit helpers and attack lookups for every piece |
| `src/zobrist.rs` | Compile-time hash keys |
| `src/position.rs` | `Position`: state, FEN in and out, attack queries, `make_move` |
| `src/movegen.rs` | `MoveList`, pseudo-legal and legal generation, UCI move parsing |
| `src/perft.rs` | `perft`, `divide`, `bench` signature |
| `src/uci.rs` | UCI command loop |
| `src/main.rs` | Binary entry: `luft` (UCI) and `luft bench` |
| `tests/*.rs` | One integration test file per module, plus `fuzz.rs` |

---

### Task 1: Crate scaffold and basic types

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `src/lib.rs`, `src/types.rs`
- Test: `tests/types.rs`

**Interfaces:**
- Consumes: nothing.
- Produces (all in `luft::types`):
  - `enum Color { White, Black }` with `flip(self) -> Color`, `idx(self) -> usize`
  - `enum PieceType { Pawn, Knight, Bishop, Rook, Queen, King }` with `ALL: [PieceType; 6]`, `idx(self) -> usize`, `to_char(self) -> char`, `from_char(char) -> Option<PieceType>`
  - `struct Piece { pub color: Color, pub kind: PieceType }` with `to_char(self) -> char`, `from_char(char) -> Option<Piece>`
  - `struct Square(pub u8)` with `new(file: u8, rank: u8) -> Square`, `file(self) -> u8`, `rank(self) -> u8`, `idx(self) -> usize`, `bb(self) -> u64`, `parse(&str) -> Option<Square>`, and `Display` ("e4")
  - `enum MoveKind { Normal, DoublePush, Castle, EnPassant, Promotion(PieceType) }`
  - `struct Move` with `NULL`, `new(from: Square, to: Square, kind: MoveKind) -> Move`, `from(self) -> Square`, `to(self) -> Square`, `kind(self) -> MoveKind`, `to_uci(self) -> String`

- [ ] **Step 1: Create the scaffold and the failing test**

`Cargo.toml` (the dev-dependency is first used in Task 5):

```toml
[package]
name = "luft"
version = "0.1.0"
edition = "2021"

[dev-dependencies]
shakmaty = "0.27"

[profile.release]
lto = true
codegen-units = 1
panic = "abort"

[profile.test]
opt-level = 3
```

`.gitignore`:

```gitignore
/target
```

`src/lib.rs`: create it empty.

`tests/types.rs`:

```rust
use luft::types::{Color, Move, MoveKind, Piece, PieceType, Square};

#[test]
fn square_parse_and_display_round_trip() {
    for idx in 0..64u8 {
        let sq = Square(idx);
        assert_eq!(Square::parse(&sq.to_string()), Some(sq));
    }
    assert_eq!(Square::parse("a1"), Some(Square(0)));
    assert_eq!(Square::parse("h8"), Some(Square(63)));
    assert_eq!(Square::parse("e4"), Some(Square::new(4, 3)));
    assert_eq!(Square::parse("i1"), None);
    assert_eq!(Square::parse("a9"), None);
    assert_eq!(Square::parse("e"), None);
}

#[test]
fn square_file_rank_and_bitboard() {
    let e4 = Square::parse("e4").unwrap();
    assert_eq!((e4.file(), e4.rank(), e4.idx()), (4, 3, 28));
    assert_eq!(e4.bb(), 1u64 << 28);
}

#[test]
fn move_packs_and_unpacks_every_kind() {
    let from = Square::parse("e7").unwrap();
    let to = Square::parse("e8").unwrap();
    let kinds = [
        MoveKind::Normal,
        MoveKind::DoublePush,
        MoveKind::Castle,
        MoveKind::EnPassant,
        MoveKind::Promotion(PieceType::Knight),
        MoveKind::Promotion(PieceType::Bishop),
        MoveKind::Promotion(PieceType::Rook),
        MoveKind::Promotion(PieceType::Queen),
    ];
    for kind in kinds {
        let m = Move::new(from, to, kind);
        assert_eq!((m.from(), m.to(), m.kind()), (from, to, kind));
    }
}

#[test]
fn move_uci_notation() {
    let sq = |s| Square::parse(s).unwrap();
    assert_eq!(Move::new(sq("e2"), sq("e4"), MoveKind::DoublePush).to_uci(), "e2e4");
    assert_eq!(Move::new(sq("e7"), sq("e8"), MoveKind::Promotion(PieceType::Queen)).to_uci(), "e7e8q");
    assert_eq!(Move::new(sq("a2"), sq("b1"), MoveKind::Promotion(PieceType::Knight)).to_uci(), "a2b1n");
    assert_eq!(Move::new(sq("e1"), sq("g1"), MoveKind::Castle).to_uci(), "e1g1");
}

#[test]
fn piece_letters_and_colour_flip() {
    let white_knight = Piece { color: Color::White, kind: PieceType::Knight };
    assert_eq!(white_knight.to_char(), 'N');
    assert_eq!(Piece::from_char('N'), Some(white_knight));
    assert_eq!(Piece::from_char('q'), Some(Piece { color: Color::Black, kind: PieceType::Queen }));
    assert_eq!(Piece::from_char('x'), None);
    assert_eq!(Color::White.flip(), Color::Black);
    assert_eq!(Color::Black.flip(), Color::White);
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test types`
Expect: compile error, `unresolved import `luft::types``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod types;
```

`src/types.rs`:

```rust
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
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test types`
Expect: `5 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add Cargo.toml Cargo.lock .gitignore src tests
```

```powershell
git commit -m "Add crate scaffold and basic chess types"
```

---

### Task 2: Bitboards and attack lookups

**Files:**
- Create: `src/bitboard.rs`
- Modify: `src/lib.rs`
- Test: `tests/bitboard.rs`

**Interfaces:**
- Consumes: `luft::types::{Color, Square}` from Task 1 (`Square(pub u8)`, `Square::idx`, `Square::bb`, `Color::idx`).
- Produces (all in `luft::bitboard`; a bitboard is a plain `u64`):
  - `const FILE_A: u64`, `FILE_H`, `RANK_1`, `RANK_8`
  - `lsb(bb: u64) -> Square`, `pop_lsb(bb: &mut u64) -> Square`
  - `knight_attacks(sq: Square) -> u64`, `king_attacks(sq: Square) -> u64`
  - `pawn_attacks(color: Color, sq: Square) -> u64` — squares attacked by a pawn of `color` on `sq`
  - `bishop_attacks(sq: Square, occupied: u64) -> u64`, `rook_attacks(sq: Square, occupied: u64) -> u64`, `queen_attacks(sq: Square, occupied: u64) -> u64` — each includes the first blocker on every ray

- [ ] **Step 1: Write the failing test**

`tests/bitboard.rs`:

```rust
use luft::bitboard::{bishop_attacks, king_attacks, knight_attacks, lsb, pawn_attacks, pop_lsb, queen_attacks, rook_attacks};
use luft::types::{Color, Square};

fn bb(squares: &[&str]) -> u64 {
    squares.iter().fold(0, |acc, s| acc | Square::parse(s).unwrap().bb())
}

fn sq(s: &str) -> Square {
    Square::parse(s).unwrap()
}

#[test]
fn lsb_and_pop_lsb() {
    let mut board = bb(&["c3", "a1", "h8"]);
    assert_eq!(lsb(board), sq("a1"));
    assert_eq!(pop_lsb(&mut board), sq("a1"));
    assert_eq!(pop_lsb(&mut board), sq("c3"));
    assert_eq!(pop_lsb(&mut board), sq("h8"));
    assert_eq!(board, 0);
}

#[test]
fn leaper_attacks() {
    assert_eq!(knight_attacks(sq("a1")), bb(&["b3", "c2"]));
    assert_eq!(knight_attacks(sq("e4")).count_ones(), 8);
    assert_eq!(king_attacks(sq("e1")), bb(&["d1", "d2", "e2", "f2", "f1"]));
    assert_eq!(king_attacks(sq("h8")), bb(&["g8", "g7", "h7"]));
}

#[test]
fn pawn_attacks_depend_on_colour_and_stop_at_the_edge() {
    assert_eq!(pawn_attacks(Color::White, sq("e2")), bb(&["d3", "f3"]));
    assert_eq!(pawn_attacks(Color::Black, sq("e7")), bb(&["d6", "f6"]));
    assert_eq!(pawn_attacks(Color::White, sq("a2")), bb(&["b3"]));
    assert_eq!(pawn_attacks(Color::Black, sq("h7")), bb(&["g6"]));
}

#[test]
fn slider_attacks_stop_at_the_first_blocker() {
    assert_eq!(rook_attacks(sq("a1"), 0).count_ones(), 14);
    let blockers = bb(&["d6", "f4"]);
    assert_eq!(
        rook_attacks(sq("d4"), blockers),
        bb(&["d5", "d6", "e4", "f4", "d3", "d2", "d1", "c4", "b4", "a4"])
    );
    assert_eq!(
        bishop_attacks(sq("c1"), bb(&["e3"])),
        bb(&["b2", "a3", "d2", "e3"])
    );
    assert_eq!(queen_attacks(sq("d4"), 0).count_ones(), 27);
}

/// Independent ray walk to check the magic lookups against.
fn slow_attacks(from: Square, occupied: u64, deltas: [(i8, i8); 4]) -> u64 {
    let mut attacks = 0;
    for (df, dr) in deltas {
        let (mut file, mut rank) = (from.file() as i8 + df, from.rank() as i8 + dr);
        while (0..8).contains(&file) && (0..8).contains(&rank) {
            let target = Square::new(file as u8, rank as u8);
            attacks |= target.bb();
            if occupied & target.bb() != 0 {
                break;
            }
            file += df;
            rank += dr;
        }
    }
    attacks
}

#[test]
fn magic_lookups_match_a_ray_walk_on_random_boards() {
    let mut state = 0x1234_5678_9ABC_DEF1u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..2000 {
        // AND two random numbers for a sparser, more realistic board.
        let occupied = next() & next();
        for idx in 0..64 {
            let from = Square(idx);
            assert_eq!(
                rook_attacks(from, occupied),
                slow_attacks(from, occupied, [(1, 0), (0, 1), (-1, 0), (0, -1)]),
                "rook on {from} with occupancy {occupied:#x}"
            );
            assert_eq!(
                bishop_attacks(from, occupied),
                slow_attacks(from, occupied, [(1, 1), (1, -1), (-1, -1), (-1, 1)]),
                "bishop on {from} with occupancy {occupied:#x}"
            );
        }
    }
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test bitboard`
Expect: compile error, `unresolved import `luft::bitboard``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod types;
```

`src/bitboard.rs`:

```rust
//! Bitboard helpers and attack lookups.
//!
//! A bitboard is a `u64` with one bit per square (bit 0 is a1, bit 63 is h8).
//! Knight, king and pawn attacks are compile-time tables. Bishop and rook
//! attacks use magic bitboards whose magic numbers are found once at start-up
//! from a fixed seed, so the tables are identical on every run.

use std::sync::OnceLock;

use crate::types::{Color, Square};

pub const FILE_A: u64 = 0x0101_0101_0101_0101;
pub const FILE_H: u64 = FILE_A << 7;
pub const RANK_1: u64 = 0xFF;
pub const RANK_8: u64 = RANK_1 << 56;

/// The lowest set square. `bb` must not be zero.
pub fn lsb(bb: u64) -> Square {
    debug_assert!(bb != 0);
    Square(bb.trailing_zeros() as u8)
}

/// Removes and returns the lowest set square. `bb` must not be zero.
pub fn pop_lsb(bb: &mut u64) -> Square {
    let sq = lsb(*bb);
    *bb &= *bb - 1;
    sq
}

const fn leaper(deltas: &[(i8, i8)]) -> [u64; 64] {
    let mut table = [0u64; 64];
    let mut sq = 0;
    while sq < 64 {
        let mut i = 0;
        while i < deltas.len() {
            let file = (sq % 8) as i8 + deltas[i].0;
            let rank = (sq / 8) as i8 + deltas[i].1;
            if file >= 0 && file < 8 && rank >= 0 && rank < 8 {
                table[sq] |= 1u64 << (rank * 8 + file) as u32;
            }
            i += 1;
        }
        sq += 1;
    }
    table
}

static KNIGHT: [u64; 64] =
    leaper(&[(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)]);
static KING: [u64; 64] =
    leaper(&[(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]);
static PAWN: [[u64; 64]; 2] = [leaper(&[(-1, 1), (1, 1)]), leaper(&[(-1, -1), (1, -1)])];

pub fn knight_attacks(sq: Square) -> u64 {
    KNIGHT[sq.idx()]
}

pub fn king_attacks(sq: Square) -> u64 {
    KING[sq.idx()]
}

/// Squares attacked by a pawn of `color` standing on `sq`.
pub fn pawn_attacks(color: Color, sq: Square) -> u64 {
    PAWN[color.idx()][sq.idx()]
}

const BISHOP_DELTAS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, -1), (-1, 1)];
const ROOK_DELTAS: [(i8, i8); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// Slow ray walk. Used only to build the magic tables.
fn slide(sq: usize, occupied: u64, deltas: &[(i8, i8); 4]) -> u64 {
    let mut attacks = 0u64;
    for &(df, dr) in deltas {
        let mut file = (sq % 8) as i8 + df;
        let mut rank = (sq / 8) as i8 + dr;
        while (0..8).contains(&file) && (0..8).contains(&rank) {
            let bit = 1u64 << (rank * 8 + file) as u32;
            attacks |= bit;
            if occupied & bit != 0 {
                break;
            }
            file += df;
            rank += dr;
        }
    }
    attacks
}

#[derive(Clone, Copy)]
struct Magic {
    mask: u64,
    magic: u64,
    shift: u32,
    offset: usize,
}

struct Sliders {
    bishop: [Magic; 64],
    rook: [Magic; 64],
    table: Vec<u64>,
}

static SLIDERS: OnceLock<Sliders> = OnceLock::new();

fn sliders() -> &'static Sliders {
    SLIDERS.get_or_init(|| {
        let mut table = Vec::new();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let bishop = find_magics(&BISHOP_DELTAS, &mut table, &mut seed);
        let rook = find_magics(&ROOK_DELTAS, &mut table, &mut seed);
        Sliders { bishop, rook, table }
    })
}

fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn find_magics(deltas: &[(i8, i8); 4], table: &mut Vec<u64>, seed: &mut u64) -> [Magic; 64] {
    let mut out = [Magic { mask: 0, magic: 0, shift: 0, offset: 0 }; 64];
    for (sq, slot) in out.iter_mut().enumerate() {
        // Blockers on the board edge never change the attack set, so leave them out of the mask.
        let rank_bb = RANK_1 << (8 * (sq / 8));
        let file_bb = FILE_A << (sq % 8);
        let edges = ((RANK_1 | RANK_8) & !rank_bb) | ((FILE_A | FILE_H) & !file_bb);
        let mask = slide(sq, 0, deltas) & !edges;
        let bits = mask.count_ones();
        let size = 1usize << bits;
        let shift = 64 - bits;

        // Every subset of the mask, with the attack set it produces.
        let mut occupancies = Vec::with_capacity(size);
        let mut attacks = Vec::with_capacity(size);
        let mut subset = 0u64;
        loop {
            occupancies.push(subset);
            attacks.push(slide(sq, subset, deltas));
            subset = subset.wrapping_sub(mask) & mask;
            if subset == 0 {
                break;
            }
        }

        let offset = table.len();
        table.resize(offset + size, 0);
        let mut stamp = vec![0u32; size];
        let mut attempt = 0u32;
        let magic = loop {
            let candidate = xorshift(seed) & xorshift(seed) & xorshift(seed);
            if (mask.wrapping_mul(candidate) >> 56).count_ones() < 6 {
                continue;
            }
            attempt += 1;
            let mut ok = true;
            for i in 0..size {
                let idx = (occupancies[i].wrapping_mul(candidate) >> shift) as usize;
                if stamp[idx] != attempt {
                    stamp[idx] = attempt;
                    table[offset + idx] = attacks[i];
                } else if table[offset + idx] != attacks[i] {
                    ok = false;
                    break;
                }
            }
            if ok {
                break candidate;
            }
        };
        *slot = Magic { mask, magic, shift, offset };
    }
    out
}

fn lookup(magic: &Magic, table: &[u64], occupied: u64) -> u64 {
    table[magic.offset + ((occupied & magic.mask).wrapping_mul(magic.magic) >> magic.shift) as usize]
}

/// Squares a bishop on `sq` attacks, given all occupied squares. Includes the first blocker
/// on each ray, whatever its colour.
pub fn bishop_attacks(sq: Square, occupied: u64) -> u64 {
    let s = sliders();
    lookup(&s.bishop[sq.idx()], &s.table, occupied)
}

/// Squares a rook on `sq` attacks, given all occupied squares. Includes the first blocker
/// on each ray, whatever its colour.
pub fn rook_attacks(sq: Square, occupied: u64) -> u64 {
    let s = sliders();
    lookup(&s.rook[sq.idx()], &s.table, occupied)
}

pub fn queen_attacks(sq: Square, occupied: u64) -> u64 {
    bishop_attacks(sq, occupied) | rook_attacks(sq, occupied)
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test bitboard`
Expect: `5 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "Add bitboard attack lookups with magic sliders"
```

---

### Task 3: Position, FEN, hashing and make_move

**Files:**
- Create: `src/zobrist.rs`, `src/position.rs`
- Modify: `src/lib.rs`
- Test: `tests/position.rs`

**Interfaces:**
- Consumes:
  - `luft::types::{Color, Move, MoveKind, Piece, PieceType, Square}` from Task 1
  - `luft::bitboard::{bishop_attacks, king_attacks, knight_attacks, lsb, pawn_attacks, rook_attacks}` from Task 2
- Produces:
  - `luft::zobrist::ZOBRIST` (used only by `position.rs`)
  - `luft::position::{WHITE_KINGSIDE, WHITE_QUEENSIDE, BLACK_KINGSIDE, BLACK_QUEENSIDE}: u8` = 1, 2, 4, 8
  - `luft::position::START_FEN: &str`
  - `luft::position::Position` (`Clone + Copy + PartialEq + Debug`) with:
    - `startpos() -> Position`, `from_fen(&str) -> Result<Position, String>` (validates as described under Global Constraints), `to_fen(&self) -> String`
    - `side(&self) -> Color`, `castling(&self) -> u8`, `ep(&self) -> Option<Square>`, `halfmove(&self) -> u16`, `hash(&self) -> u64`
    - `piece_on(&self, Square) -> Option<Piece>`, `pieces(&self, Color, PieceType) -> u64`, `color_bb(&self, Color) -> u64`, `occupied(&self) -> u64`, `king_sq(&self, Color) -> Square`
    - `compute_hash(&self) -> u64` — from scratch; must always equal `hash()`
    - `is_attacked(&self, sq: Square, by: Color) -> bool`, `in_check(&self) -> bool`
    - `make_move(&self, m: Move) -> Position` — `m` must be pseudo-legal; the result may leave the mover's king in check

- [ ] **Step 1: Write the failing test**

`tests/position.rs`:

```rust
use luft::position::{Position, START_FEN};
use luft::types::{Color, Move, MoveKind, PieceType, Square};

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const CASTLING: &str = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";

fn mv(from: &str, to: &str, kind: MoveKind) -> Move {
    Move::new(Square::parse(from).unwrap(), Square::parse(to).unwrap(), kind)
}

/// Plays `m`, checks the incremental hash, and returns the resulting FEN.
fn play(fen: &str, m: Move) -> String {
    let next = Position::from_fen(fen).unwrap().make_move(m);
    assert_eq!(next.hash(), next.compute_hash(), "incremental hash drifted after {m:?}");
    next.to_fen()
}

#[test]
fn fen_round_trips() {
    for fen in [START_FEN, KIWIPETE, CASTLING, "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 b - - 12 34"] {
        assert_eq!(Position::from_fen(fen).unwrap().to_fen(), fen);
    }
}

#[test]
fn fen_without_move_counters_gets_defaults() {
    let pos = Position::from_fen("4k3/8/8/8/8/8/8/4K3 w - -").unwrap();
    assert_eq!(pos.to_fen(), "4k3/8/8/8/8/8/8/4K3 w - - 0 1");
}

#[test]
fn bad_fens_are_rejected() {
    assert!(Position::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err(), "no kings");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/4K3 w").is_err(), "too few fields");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/4K3 x - - 0 1").is_err(), "bad side");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/3K w - - 0 1").is_err(), "short rank");
    assert!(Position::from_fen("4k3/8/8/8/8/8/4K3 w - - 0 1").is_err(), "seven ranks");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/4Kz2 w - - 0 1").is_err(), "bad letter");
}

#[test]
fn accessors_describe_the_start_position() {
    let pos = Position::startpos();
    assert_eq!(pos.side(), Color::White);
    assert_eq!(pos.castling(), 15);
    assert_eq!(pos.ep(), None);
    assert_eq!(pos.occupied().count_ones(), 32);
    assert_eq!(pos.pieces(Color::White, PieceType::Pawn), 0xFF00);
    assert_eq!(pos.king_sq(Color::Black), Square::parse("e8").unwrap());
    assert_eq!(pos.piece_on(Square::parse("d1").unwrap()).unwrap().kind, PieceType::Queen);
    assert_eq!(pos.piece_on(Square::parse("d4").unwrap()), None);
}

#[test]
fn double_push_omits_en_passant_square_nobody_can_use() {
    assert_eq!(
        play(START_FEN, mv("e2", "e4", MoveKind::DoublePush)),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
}

#[test]
fn double_push_records_usable_en_passant_square_and_capture_removes_the_pawn() {
    let before = "rnbqkbnr/pppp1ppp/8/8/4p3/8/PPPPPPPP/RNBQKBNR w KQkq - 0 3";
    let pushed = play(before, mv("d2", "d4", MoveKind::DoublePush));
    assert_eq!(pushed, "rnbqkbnr/pppp1ppp/8/8/3Pp3/8/PPP1PPPP/RNBQKBNR b KQkq d3 0 3");
    assert_eq!(
        play(&pushed, mv("e4", "d3", MoveKind::EnPassant)),
        "rnbqkbnr/pppp1ppp/8/8/8/3p4/PPP1PPPP/RNBQKBNR w KQkq - 0 4"
    );
}

#[test]
fn unusable_en_passant_square_in_a_fen_is_dropped() {
    let pos = Position::from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1").unwrap();
    assert_eq!(pos.ep(), None);
}

#[test]
fn castling_moves_the_rook_and_clears_rights() {
    assert_eq!(play(CASTLING, mv("e1", "g1", MoveKind::Castle)), "r3k2r/8/8/8/8/8/8/R4RK1 b kq - 1 1");
    assert_eq!(play(CASTLING, mv("e1", "c1", MoveKind::Castle)), "r3k2r/8/8/8/8/8/8/2KR3R b kq - 1 1");
    let black = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1";
    assert_eq!(play(black, mv("e8", "g8", MoveKind::Castle)), "r4rk1/8/8/8/8/8/8/R3K2R w KQ - 1 2");
    assert_eq!(play(black, mv("e8", "c8", MoveKind::Castle)), "2kr3r/8/8/8/8/8/8/R3K2R w KQ - 1 2");
}

#[test]
fn rook_capturing_rook_clears_both_sides_rights() {
    assert_eq!(play(CASTLING, mv("a1", "a8", MoveKind::Normal)), "R3k2r/8/8/8/8/8/8/4K2R b Kk - 0 1");
}

#[test]
fn promotion_with_capture() {
    assert_eq!(
        play("1n2k3/P7/8/8/8/8/8/4K3 w - - 0 1", mv("a7", "b8", MoveKind::Promotion(PieceType::Queen))),
        "1Q2k3/8/8/8/8/8/8/4K3 b - - 0 1"
    );
}

#[test]
fn same_position_by_a_different_route_has_the_same_hash() {
    let start = Position::startpos();
    let back = start
        .make_move(mv("g1", "f3", MoveKind::Normal))
        .make_move(mv("g8", "f6", MoveKind::Normal))
        .make_move(mv("f3", "g1", MoveKind::Normal))
        .make_move(mv("f6", "g8", MoveKind::Normal));
    assert_eq!(back.hash(), start.hash());
    assert_ne!(start.make_move(mv("g1", "f3", MoveKind::Normal)).hash(), start.hash());
}

#[test]
fn check_detection() {
    assert!(!Position::startpos().in_check());
    assert!(Position::from_fen("4k3/8/8/8/8/8/4r3/4K3 w - - 0 1").unwrap().in_check());
    assert!(Position::from_fen("4k3/8/8/8/8/5n2/8/4K3 w - - 0 1").unwrap().in_check());
    assert!(!Position::from_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1").unwrap().in_check());
    let pos = Position::from_fen("4k3/8/8/8/8/8/3p4/4K3 w - - 0 1").unwrap();
    assert!(pos.is_attacked(Square::parse("e1").unwrap(), Color::Black));
    assert!(!pos.is_attacked(Square::parse("d1").unwrap(), Color::Black));
}

#[test]
fn castling_rights_without_king_or_rook_at_home_are_dropped() {
    let no_rooks = Position::from_fen("4k3/8/8/8/8/8/8/4K3 w KQkq - 0 1").unwrap();
    assert_eq!(no_rooks.castling(), 0);
    let king_moved = Position::from_fen("r3k2r/8/8/8/8/8/8/R4K1R w KQkq - 0 1").unwrap();
    assert_eq!(king_moved.to_fen(), "r3k2r/8/8/8/8/8/8/R4K1R w kq - 0 1");
    let one_rook = Position::from_fen("r3k3/8/8/8/8/8/8/4K2R w KQkq - 0 1").unwrap();
    assert_eq!(one_rook.to_fen(), "r3k3/8/8/8/8/8/8/4K2R w Kq - 0 1");
}

#[test]
fn impossible_en_passant_square_is_dropped() {
    // d5 attacks e6, but no black pawn stands on e5.
    let no_pawn = Position::from_fen("4k3/8/8/3P4/8/8/8/4K3 w - e6 0 1").unwrap();
    assert_eq!(no_pawn.ep(), None);
    // Wrong rank for the side to move.
    let wrong_rank = Position::from_fen("4k3/8/8/8/8/8/3P4/4K3 w - e3 0 1").unwrap();
    assert_eq!(wrong_rank.ep(), None);
    // Target square occupied.
    let occupied = Position::from_fen("4k3/8/4n3/3Pp3/8/8/8/4K3 w - e6 0 1").unwrap();
    assert_eq!(occupied.ep(), None);
    // A real one is kept.
    let real = Position::from_fen("4k3/8/8/3Pp3/8/8/8/4K3 w - e6 0 1").unwrap();
    assert_eq!(real.ep(), Square::parse("e6"));
}

#[test]
fn illegal_positions_are_rejected() {
    assert!(Position::from_fen("4k3/4R3/8/8/8/8/8/n3K3 w - - 0 1").is_err(), "side not to move in check");
    assert!(Position::from_fen("4k2P/8/8/8/8/8/8/4K3 w - - 0 1").is_err(), "pawn on rank 8");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/p3K3 w - - 0 1").is_err(), "pawn on rank 1");
    assert!(Position::from_fen("QQQQQQQQ/QQQQQQQQ/QQ6/8/8/8/8/k3K3 w - - 0 1").is_err(), "17 white pieces");
}

#[test]
fn bad_rank_digits_are_rejected() {
    let long_rank = format!("{}3/8/8/8/8/8/8/4K2k w - - 0 1", "9".repeat(29));
    assert!(Position::from_fen(&long_rank).is_err(), "digits summing past 255");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/4K2k0 w - - 0 1").is_err(), "digit 0");
    assert!(Position::from_fen("4k3/9/8/8/8/8/8/4K3 w - - 0 1").is_err(), "digit 9");
    assert!(Position::from_fen("4k3/8/8/8/8/8/8/4K3p1 w - - 0 1").is_err(), "piece past h-file");
}

#[test]
fn move_counters_saturate_instead_of_overflowing() {
    let pos = Position::from_fen("4k3/8/8/8/8/8/8/4K3 b - - 65535 65535").unwrap();
    let next = pos.make_move(Move::new(Square::parse("e8").unwrap(), Square::parse("d8").unwrap(), MoveKind::Normal));
    assert_eq!(next.to_fen(), "3k4/8/8/8/8/8/8/4K3 w - - 65535 65535");
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test position`
Expect: compile error, `unresolved import `luft::position``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod position;
pub mod types;
pub mod zobrist;
```

`src/zobrist.rs`:

```rust
//! Zobrist keys: fixed random numbers XORed together to hash a position.
//! Generated at compile time from a fixed seed.

pub struct Zobrist {
    /// Indexed by colour, piece type, square.
    pub piece: [[[u64; 64]; 6]; 2],
    /// Indexed by the 4-bit castling-rights value.
    pub castling: [u64; 16],
    /// Indexed by the file of the en passant square.
    pub ep_file: [u64; 8],
    /// XORed in when Black is to move.
    pub side: u64,
}

const fn splitmix(state: u64) -> (u64, u64) {
    let next = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = next;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (next, z ^ (z >> 31))
}

impl Zobrist {
    const fn new() -> Zobrist {
        let mut z = Zobrist { piece: [[[0; 64]; 6]; 2], castling: [0; 16], ep_file: [0; 8], side: 0 };
        let mut state = 0x4C55_4654u64; // "LUFT"
        let mut color = 0;
        while color < 2 {
            let mut kind = 0;
            while kind < 6 {
                let mut sq = 0;
                while sq < 64 {
                    let (next, value) = splitmix(state);
                    state = next;
                    z.piece[color][kind][sq] = value;
                    sq += 1;
                }
                kind += 1;
            }
            color += 1;
        }
        let mut i = 0;
        while i < 16 {
            let (next, value) = splitmix(state);
            state = next;
            z.castling[i] = value;
            i += 1;
        }
        let mut i = 0;
        while i < 8 {
            let (next, value) = splitmix(state);
            state = next;
            z.ep_file[i] = value;
            i += 1;
        }
        let (_, value) = splitmix(state);
        z.side = value;
        z
    }
}

pub static ZOBRIST: Zobrist = Zobrist::new();
```

`src/position.rs`:

```rust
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
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test position`
Expect: `17 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "Add Position with FEN, Zobrist hashing and make_move"
```

---

### Task 4: Legal move generation and perft

**Files:**
- Create: `src/movegen.rs`, `src/perft.rs`
- Modify: `src/lib.rs`
- Test: `tests/perft.rs`

**Interfaces:**
- Consumes:
  - `luft::types::{Color, Move, MoveKind, PieceType, Square}` from Task 1
  - `luft::bitboard::{bishop_attacks, king_attacks, knight_attacks, pawn_attacks, pop_lsb, queen_attacks, rook_attacks}` from Task 2
  - From Task 3: `Position::{side, castling, ep, pieces, color_bb, occupied, king_sq, is_attacked, make_move, from_fen}`, the four castling constants, `START_FEN`
- Produces:
  - `luft::movegen::MoveList` with `new()`, `push(&mut self, Move)`, `len(&self) -> usize`, `is_empty(&self) -> bool`, `as_slice(&self) -> &[Move]`, `iter(&self) -> std::slice::Iter<'_, Move>`
  - `luft::movegen::pseudo_legal_moves(pos: &Position) -> MoveList`
  - `luft::movegen::is_legal(pos: &Position, m: Move) -> bool` — for a pseudo-legal `m`
  - `luft::movegen::legal_moves(pos: &Position) -> MoveList`
  - `luft::movegen::parse_uci_move(pos: &Position, text: &str) -> Option<Move>` — `None` unless `text` is a legal move
  - `luft::perft::perft(pos: &Position, depth: u32) -> u64`
  - `luft::perft::divide(pos: &Position, depth: u32) -> Vec<(Move, u64)>`, empty at depth 0
  - `luft::perft::BENCH: [(&str, u32); 6]` and `luft::perft::bench() -> u64` (returns 500117)

- [ ] **Step 1: Write the failing test**

`tests/perft.rs`:

```rust
//! Reference move counts from https://www.chessprogramming.org/Perft_Results

use luft::movegen::{legal_moves, parse_uci_move};
use luft::perft::{bench, divide, perft};
use luft::position::{Position, START_FEN};

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
const POSITION_3: &str = "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1";
const POSITION_4: &str = "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1";
const POSITION_5: &str = "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8";
const POSITION_6: &str = "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10";

fn check(fen: &str, expected: &[u64]) {
    let pos = Position::from_fen(fen).unwrap();
    for (i, &nodes) in expected.iter().enumerate() {
        let depth = i as u32 + 1;
        assert_eq!(perft(&pos, depth), nodes, "perft({depth}) of {fen}");
    }
}

#[test]
fn start_position() {
    check(START_FEN, &[20, 400, 8_902, 197_281, 4_865_609]);
}

#[test]
fn kiwipete() {
    check(KIWIPETE, &[48, 2_039, 97_862, 4_085_603]);
}

#[test]
fn position_3() {
    check(POSITION_3, &[14, 191, 2_812, 43_238, 674_624]);
}

#[test]
fn position_4() {
    check(POSITION_4, &[6, 264, 9_467, 422_333]);
}

#[test]
fn position_5() {
    check(POSITION_5, &[44, 1_486, 62_379, 2_103_487]);
}

#[test]
fn position_6() {
    check(POSITION_6, &[46, 2_079, 89_890, 3_894_594]);
}

/// Slow. Run with `cargo test --release --test perft -- --ignored`.
#[test]
#[ignore]
fn deep() {
    assert_eq!(perft(&Position::startpos(), 6), 119_060_324);
    assert_eq!(perft(&Position::from_fen(KIWIPETE).unwrap(), 5), 193_690_690);
    assert_eq!(perft(&Position::from_fen(POSITION_3).unwrap(), 6), 11_030_083);
    assert_eq!(perft(&Position::from_fen(POSITION_4).unwrap(), 5), 15_833_292);
    assert_eq!(perft(&Position::from_fen(POSITION_5).unwrap(), 5), 89_941_194);
    assert_eq!(perft(&Position::from_fen(POSITION_6).unwrap(), 5), 164_075_551);
}

#[test]
fn divide_sums_to_perft() {
    let pos = Position::from_fen(KIWIPETE).unwrap();
    let split = divide(&pos, 3);
    assert_eq!(split.len(), 48);
    assert_eq!(split.iter().map(|&(_, nodes)| nodes).sum::<u64>(), 97_862);
}

#[test]
fn checkmate_and_stalemate_have_no_legal_moves() {
    let mate = Position::from_fen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    assert!(legal_moves(&mate).is_empty() && mate.in_check());
    let stalemate = Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert!(legal_moves(&stalemate).is_empty() && !stalemate.in_check());
}

#[test]
fn parse_uci_move_accepts_only_legal_moves() {
    let pos = Position::startpos();
    assert_eq!(parse_uci_move(&pos, "e2e4").unwrap().to_uci(), "e2e4");
    assert!(parse_uci_move(&pos, "e2e5").is_none());
    assert!(parse_uci_move(&pos, "nonsense").is_none());
    let promo = Position::from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(parse_uci_move(&promo, "a7a8n").unwrap().to_uci(), "a7a8n");
    assert!(parse_uci_move(&promo, "a7a8").is_none());
}

#[test]
fn bench_signature() {
    assert_eq!(bench(), 500_117);
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test perft`
Expect: compile error, `unresolved import `luft::movegen``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod movegen;
pub mod perft;
pub mod position;
pub mod types;
pub mod zobrist;
```

`src/movegen.rs`:

```rust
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
```

`src/perft.rs`:

```rust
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
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test perft`
Expect: `10 passed; 0 failed; 1 ignored`.

If a count is wrong, find the move behind it: compare `divide` at the failing depth against any trusted engine's `go perft` output for the same position, follow the first move whose count differs, and repeat one ply deeper.

Run: `cargo test --release --test perft -- --ignored`
Expect: `1 passed` (about 30 s).

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "Add legal move generation, perft and bench signature"
```

---

### Task 5: Fuzz against an independent move generator

Perft covers six positions. This test covers hundreds of thousands, and also checks FEN output and the incremental hash on each.

**Files:**
- Test: `tests/fuzz.rs`

**Interfaces:**
- Consumes:
  - `luft::movegen::{legal_moves, parse_uci_move}` from Task 4
  - `luft::position::Position::{startpos, to_fen, hash, compute_hash, make_move}` from Task 3
  - `Move::to_uci` from Task 1
  - `shakmaty` 0.27 (dev-dependency declared in Task 1): `Chess`, `Position` trait (`legal_moves`, `play_unchecked`), `fen::Fen::from_position`, `EnPassantMode::PseudoLegal`, `CastlingMode::Standard`
- Produces: nothing used by later tasks.

- [ ] **Step 1: Write the test**

`tests/fuzz.rs`:

```rust
//! Plays random games and compares every position against shakmaty, an
//! independent chess library: same legal moves, same FEN, and an incremental
//! hash that matches a from-scratch recomputation.

use luft::movegen::{legal_moves, parse_uci_move};
use luft::position::Position;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position as _};

const GAMES: usize = 2000;
const MAX_PLIES: usize = 200;

#[test]
fn random_games_agree_with_shakmaty() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    for game in 0..GAMES {
        let mut ours = Position::startpos();
        let mut theirs = Chess::default();
        let mut history: Vec<String> = Vec::new();

        for _ in 0..MAX_PLIES {
            let context = format!("game {game}, moves: {}", history.join(" "));

            let their_fen = Fen::from_position(theirs.clone(), EnPassantMode::PseudoLegal).to_string();
            assert_eq!(ours.to_fen(), their_fen, "FEN differs in {context}");
            assert_eq!(ours.hash(), ours.compute_hash(), "hash drifted in {context}");

            let mut our_moves: Vec<String> = legal_moves(&ours).iter().map(|m| m.to_uci()).collect();
            let their_list = theirs.legal_moves();
            let mut their_moves: Vec<String> =
                their_list.iter().map(|m| m.to_uci(CastlingMode::Standard).to_string()).collect();
            our_moves.sort();
            their_moves.sort();
            assert_eq!(our_moves, their_moves, "legal moves differ in {context}");

            if our_moves.is_empty() {
                break;
            }
            let pick = &our_moves[(next() % our_moves.len() as u64) as usize];
            let their_move = their_list
                .iter()
                .find(|m| &m.to_uci(CastlingMode::Standard).to_string() == pick)
                .expect("move present in both lists");
            theirs.play_unchecked(their_move);
            ours = ours.make_move(parse_uci_move(&ours, pick).expect("move is legal"));
            history.push(pick.clone());
        }
    }
}
```

- [ ] **Step 2: Confirm the test can fail**

The implementation already exists, so plant a bug to see the test go red. In `src/movegen.rs`, delete this one line from the kingside castling condition:

```rust
        && !pos.is_attacked(Square::new(5, rank), them)
```

Run: `cargo test --test fuzz`
Expect: FAIL, `legal moves differ in game 10`, with `e1g1` present in the left list only.

- [ ] **Step 3: Restore the line**

Put the deleted line back. `git diff src/movegen.rs` must print nothing.

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test fuzz`
Expect: `1 passed` (about 6 s).

- [ ] **Step 5: Commit**

```powershell
git add tests
```

```powershell
git commit -m "Add random-game fuzz test against shakmaty"
```

---

### Task 6: UCI loop and binary

**Files:**
- Create: `src/uci.rs`, `src/main.rs`
- Modify: `src/lib.rs`
- Test: `tests/uci.rs`

**Interfaces:**
- Consumes:
  - `luft::movegen::{legal_moves, parse_uci_move}` and `MoveList::{is_empty, len, as_slice}` from Task 4
  - `luft::perft::{bench, divide}` from Task 4
  - `luft::position::Position::{startpos, from_fen, make_move, hash, to_fen}` from Task 3
  - `Move::to_uci` from Task 1
- Produces:
  - `luft::uci::run<R: BufRead, W: Write>(input: R, out: &mut W) -> std::io::Result<()>`
  - Binary `luft`: no arguments runs the UCI loop on stdin/stdout; `luft bench` prints `500117 nodes`
  - Commands handled: `uci`, `isready`, `ucinewgame`, `position startpos|fen ... [moves ...]`, `go perft N` (`N` = 0 reports one node), `go ...` (answers `bestmove`), `d` (prints `Fen: ...`), `bench`, `quit`. Unknown commands are ignored.

- [ ] **Step 1: Write the failing test**

`tests/uci.rs`:

```rust
use std::io::Cursor;

use luft::movegen::parse_uci_move;
use luft::position::Position;

fn session(commands: &str) -> String {
    let mut out = Vec::new();
    luft::uci::run(Cursor::new(commands), &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn handshake() {
    let out = session("uci\nisready\nquit\n");
    assert!(out.contains("id name Luft"));
    assert!(out.contains("uciok"));
    assert!(out.contains("readyok"));
}

#[test]
fn position_with_moves_then_perft() {
    let out = session("position startpos moves e2e4 e7e5\nd\ngo perft 1\n");
    assert!(out.contains("Fen: rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2"), "{out}");
    assert!(out.contains("g1f3: 1"), "{out}");
    assert!(out.contains("Nodes searched: 29"), "{out}");
}

#[test]
fn position_from_fen() {
    let out = session("position fen 8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1 moves b4b1\nd\n");
    assert!(out.contains("Fen: 8/2p5/3p4/KP5r/5p1k/8/4P1P1/1R6 b - - 1 1"), "{out}");
}

#[test]
fn go_answers_with_a_legal_move() {
    let out = session("position startpos moves d2d4\ngo movetime 10\n");
    let best = out.lines().find_map(|l| l.strip_prefix("bestmove ")).expect("no bestmove line");
    let pos = Position::startpos();
    let pos = pos.make_move(parse_uci_move(&pos, "d2d4").unwrap());
    assert!(parse_uci_move(&pos, best).is_some(), "'{best}' is not legal");
}

#[test]
fn go_with_no_legal_moves_answers_null_move() {
    let out = session("position fen 7k/5Q2/6K1/8/8/8/8/8 b - - 0 1\ngo depth 1\n");
    assert!(out.contains("bestmove 0000"), "{out}");
}

#[test]
fn invalid_position_keeps_the_previous_one() {
    let out = session("position startpos moves e2e4\nposition startpos moves e2e5\nd\n");
    assert!(out.contains("info string invalid position command"), "{out}");
    assert!(out.contains("Fen: rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"), "{out}");
}

#[test]
fn stops_at_quit_and_ignores_unknown_commands() {
    let out = session("hello\nquit\nisready\n");
    assert_eq!(out, "");
}

#[test]
fn bench_command_prints_the_signature() {
    assert!(session("bench\n").contains("500117 nodes"));
}

#[test]
fn perft_zero_counts_one_node() {
    let out = session("position startpos\ngo perft 0\n");
    assert!(out.contains("Nodes searched: 1"), "{out}");
    assert!(!out.contains("e2e4"), "{out}");
}

#[test]
fn inconsistent_fens_do_not_crash_go() {
    for fen in ["4k3/8/8/8/8/8/8/4K3 w KQ - 0 1", "4k3/8/8/3P4/8/8/8/4K3 w - e6 0 1"] {
        let out = session(&format!("position fen {fen}\ngo depth 1\n"));
        assert!(out.contains("bestmove "), "{fen}: {out}");
    }
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test uci`
Expect: compile error mentioning `uci` (`could not find `uci` in `luft``).

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod movegen;
pub mod perft;
pub mod position;
pub mod types;
pub mod uci;
pub mod zobrist;
```

`src/uci.rs`:

```rust
//! The UCI protocol loop: how chess GUIs and match runners talk to the engine.
//! There is no search yet, so `go` answers with a legal move picked from the
//! position hash.

use std::io::{BufRead, Write};

use crate::movegen::{legal_moves, parse_uci_move};
use crate::perft::{bench, divide};
use crate::position::Position;

fn parse_position(tokens: &[&str]) -> Option<Position> {
    let moves_at = tokens.iter().position(|&t| t == "moves");
    let head = &tokens[..moves_at.unwrap_or(tokens.len())];
    let mut pos = match *head.first()? {
        "startpos" => Position::startpos(),
        "fen" => Position::from_fen(&head[1..].join(" ")).ok()?,
        _ => return None,
    };
    if let Some(i) = moves_at {
        for text in &tokens[i + 1..] {
            pos = pos.make_move(parse_uci_move(&pos, text)?);
        }
    }
    Some(pos)
}

/// Reads UCI commands from `input` and writes replies to `out` until `quit` or end of input.
pub fn run<R: BufRead, W: Write>(input: R, out: &mut W) -> std::io::Result<()> {
    let mut pos = Position::startpos();
    for line in input.lines() {
        let line = line?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        match tokens.first().copied() {
            Some("uci") => {
                writeln!(out, "id name Luft 0.1")?;
                writeln!(out, "id author the Luft authors")?;
                writeln!(out, "uciok")?;
            }
            Some("isready") => writeln!(out, "readyok")?,
            Some("ucinewgame") => pos = Position::startpos(),
            Some("position") => match parse_position(&tokens[1..]) {
                Some(parsed) => pos = parsed,
                None => writeln!(out, "info string invalid position command")?,
            },
            Some("go") => {
                if tokens.get(1) == Some(&"perft") {
                    let depth = tokens.get(2).and_then(|d| d.parse().ok()).unwrap_or(1);
                    let mut total = if depth == 0 { 1 } else { 0 };
                    for (m, nodes) in divide(&pos, depth) {
                        writeln!(out, "{}: {}", m.to_uci(), nodes)?;
                        total += nodes;
                    }
                    writeln!(out, "\nNodes searched: {total}")?;
                } else {
                    let moves = legal_moves(&pos);
                    if moves.is_empty() {
                        writeln!(out, "bestmove 0000")?;
                    } else {
                        let pick = moves.as_slice()[(pos.hash() % moves.len() as u64) as usize];
                        writeln!(out, "bestmove {}", pick.to_uci())?;
                    }
                }
            }
            Some("d") => writeln!(out, "Fen: {}", pos.to_fen())?,
            Some("bench") => writeln!(out, "{} nodes", bench())?,
            Some("quit") => break,
            _ => {}
        }
        out.flush()?;
    }
    Ok(())
}
```

`src/main.rs`:

```rust
use std::io;

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("bench") {
        println!("{} nodes", luft::perft::bench());
        return Ok(());
    }
    luft::uci::run(io::stdin().lock(), &mut io::stdout())
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test`
Expect: every test file reports `ok`; 48 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Check the release binary**

Run: `cargo build --release`

Run: `.\target\release\luft.exe bench`
Expect: `500117 nodes`.

Run:

```powershell
"position startpos`ngo perft 5`nquit" | .\target\release\luft.exe
```

Expect: twenty lines such as `e2e4: 405385`, then `Nodes searched: 4865609`.

- [ ] **Step 6: Play a game in a GUI**

Install any UCI chess GUI (Cute Chess is free and small). Add `target\release\luft.exe` as an engine, then start a game of Luft against itself with any time control. Expect: the game runs to checkmate, stalemate or a draw the GUI declares, with no "illegal move" or "engine disconnected" message. The moves will be poor; there is no search yet.

- [ ] **Step 7: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "Add UCI loop and luft binary"
```

---

## Done when

- `cargo test` passes (48 tests) and `cargo test --release --test perft -- --ignored` passes.
- `luft bench` prints `500117 nodes`.
- Luft completes a self-play game in a GUI without an illegal move.

## What this plan leaves for later pieces

- Search, evaluation and time management: `go` picks a move from the position hash. Piece 2.
- Repetition and fifty-move draw detection: the data is there (`hash()`, `halfmove()`); the search in piece 2 uses it.
- Speed: move generation makes every pseudo-legal move to test legality, and slider lookups go through a `OnceLock`. Both are simple and correct. Piece 5 replaces them, with the tests in this plan as the safety net.
