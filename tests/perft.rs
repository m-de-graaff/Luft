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
