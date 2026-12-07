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
