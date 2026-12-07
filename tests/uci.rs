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
