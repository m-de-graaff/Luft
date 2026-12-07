use std::io::Cursor;

use luft::movegen::parse_uci_move;
use luft::position::Position;

fn session(commands: &str) -> String {
    let out = luft::uci::run(Cursor::new(commands.to_string()), Vec::new()).unwrap();
    String::from_utf8(out).unwrap()
}

fn bestmove(out: &str) -> &str {
    out.lines().find_map(|l| l.strip_prefix("bestmove ")).expect("no bestmove line")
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
    let best = bestmove(&out);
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
fn bench_command_prints_the_search_signature() {
    let out = session("bench\n");
    assert!(out.contains(&format!("{} nodes", luft::search::bench().0)), "{out}");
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

#[test]
fn uci_lists_the_options() {
    let out = session("uci\n");
    for name in [
        "Hash type spin",
        "NullMove type check",
        "Futility type check",
        "Lmr type check",
        "CorrHist type check",
        "Random type check",
    ] {
        assert!(out.contains(&format!("option name {name}")), "{name} missing: {out}");
    }
}

#[test]
fn go_depth_reports_each_iteration_then_the_move() {
    let out = session("position startpos\ngo depth 4\n");
    let lines: Vec<&str> = out.lines().collect();
    for d in 1..=4 {
        assert!(lines.iter().any(|l| l.starts_with(&format!("info depth {d} score cp "))), "{out}");
    }
    assert!(lines.last().unwrap().starts_with("bestmove "), "{out}");
    assert!(parse_uci_move(&Position::startpos(), bestmove(&out)).is_some());
}

#[test]
fn mate_scores_are_reported_in_moves() {
    let out = session("position fen 7k/8/8/8/8/8/R7/1R5K w - - 0 1\ngo depth 5\n");
    assert!(out.contains("score mate 2"), "{out}");
    let out = session("position fen 7k/R7/8/8/8/8/8/1R5K b - - 0 1\ngo depth 4\n");
    assert!(out.contains("score mate -1"), "{out}");
}

#[test]
fn stop_ends_an_infinite_search() {
    let out = session("position startpos\ngo infinite\nisready\nstop\nd\n");
    assert!(out.contains("readyok"), "{out}");
    assert!(parse_uci_move(&Position::startpos(), bestmove(&out)).is_some(), "{out}");
    assert!(out.find("bestmove").unwrap() < out.find("Fen:").unwrap(), "{out}");
}

#[test]
fn end_of_input_lets_a_limited_search_finish() {
    let out = session("position startpos\ngo depth 6\n");
    assert!(out.contains("info depth 6 "), "{out}");
}

#[test]
fn random_option_answers_without_searching() {
    let out = session("setoption name Random value true\nposition startpos moves e2e4\ngo depth 10\n");
    assert!(!out.contains("info depth"), "{out}");
    let pos = Position::startpos();
    let pos = pos.make_move(parse_uci_move(&pos, "e2e4").unwrap());
    assert!(parse_uci_move(&pos, bestmove(&out)).is_some(), "{out}");
}

#[test]
fn rule_switches_and_hash_size_are_accepted() {
    let out = session(concat!(
        "setoption name Hash value 1\n",
        "setoption name NullMove value false\n",
        "setoption name Futility value false\n",
        "setoption name Lmr value false\n",
        "setoption name CorrHist value false\n",
        "position startpos\ngo depth 3\n",
    ));
    assert!(out.contains("info depth 3 "), "{out}");
}

#[test]
fn losing_side_escapes_by_repeating_a_game_position() {
    // Black is about to be mated, but g8h8 brings back the position the game started from.
    let out = session("position fen 7k/8/5K2/8/8/8/8/Q7 w - - 60 80 moves a1b1 h8g8 b1a1\ngo depth 6\n");
    assert_eq!(bestmove(&out), "g8h8", "{out}");
    assert!(out.contains("info depth 6 score cp 0 "), "{out}");
    // Without that history the same position is lost.
    let out = session("position fen 6k1/8/5K2/8/8/8/8/Q7 b - - 63 81\ngo depth 6\n");
    assert!(out.contains("score mate -"), "{out}");
}
