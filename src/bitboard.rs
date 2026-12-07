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
