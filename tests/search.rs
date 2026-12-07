use std::sync::atomic::AtomicBool;
use std::time::Instant;

use luft::movegen::legal_moves;
use luft::position::Position;
use luft::search::{Engine, Limits, Options, SearchResult, MATE};
use luft::types::Move;

/// Every switch on, every switch off, and each switch off on its own.
fn configs() -> Vec<Options> {
    let on = Options::default();
    vec![
        on,
        Options { null_move: false, futility: false, lmr: false, corr_hist: false },
        Options { null_move: false, ..on },
        Options { futility: false, ..on },
        Options { lmr: false, ..on },
        Options { corr_hist: false, ..on },
    ]
}

fn search_with(options: Options, pos: &Position, history: &[u64], limits: Limits) -> SearchResult {
    let mut engine = Engine::new(16);
    engine.options = options;
    engine.search(pos, history, &limits, &AtomicBool::new(false), &mut |_| {})
}

fn depth(d: u32) -> Limits {
    Limits { depth: Some(d), ..Limits::default() }
}

/// Independent check: can the side to move force mate within `n` of its own moves?
fn forced_mate(pos: &Position, n: u32) -> bool {
    legal_moves(pos).iter().any(|&m| {
        let next = pos.make_move(m);
        let replies = legal_moves(&next);
        if replies.is_empty() {
            return next.in_check();
        }
        n > 1 && replies.iter().all(|&r| forced_mate(&next.make_move(r), n - 1))
    })
}

#[test]
fn finds_forced_mates_at_the_right_distance() {
    for (fen, n) in [
        ("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", 1),
        ("7k/8/8/8/8/8/R7/1R5K w - - 0 1", 2),
        ("7k/8/5K2/8/8/8/8/Q7 w - - 0 1", 2),
        ("2k5/8/8/8/8/8/8/R5RK w - - 0 1", 3),
    ] {
        let pos = Position::from_fen(fen).unwrap();
        assert!(forced_mate(&pos, n), "{fen} is not mate in {n}");
        if n > 1 {
            assert!(!forced_mate(&pos, n - 1), "{fen} is mate in fewer than {n}");
        }
        for options in configs() {
            let result = search_with(options, &pos, &[], depth(2 * n + 1));
            assert_eq!(result.score, MATE - (2 * n as i32 - 1), "{fen} with {options:?}");
            let after = pos.make_move(result.best);
            let mated_now = legal_moves(&after).is_empty() && after.in_check();
            let still_forced = legal_moves(&after).iter().all(|&r| forced_mate(&after.make_move(r), n - 1));
            assert!(if n == 1 { mated_now } else { still_forced }, "{fen}: {:?} does not keep the mate", result.best);
        }
    }
}

#[test]
fn the_mated_side_sees_it_coming() {
    // Black to move, mated next move whatever it does.
    let pos = Position::from_fen("7k/R7/8/8/8/8/8/1R5K b - - 0 1").unwrap();
    for options in configs() {
        assert_eq!(search_with(options, &pos, &[], depth(4)).score, -(MATE - 2), "{options:?}");
    }
}

#[test]
fn wins_material() {
    for (fen, best) in [
        // An undefended queen.
        ("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", "d1d5"),
        // A knight fork of king and queen.
        ("8/8/2q3k1/8/8/3N4/8/4K3 w - - 0 1", "d3e5"),
    ] {
        let pos = Position::from_fen(fen).unwrap();
        for options in configs() {
            let result = search_with(options, &pos, &[], depth(6));
            assert_eq!(result.best.to_uci(), best, "{fen} with {options:?}");
            assert!(result.score > 200, "{fen} with {options:?}: {}", result.score);
        }
    }
}

#[test]
fn no_legal_moves_gives_no_move() {
    let stalemate = Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    let result = search_with(Options::default(), &stalemate, &[], depth(5));
    assert_eq!((result.best, result.score), (Move::NULL, 0));
    let mated = Position::from_fen("R6k/6pp/8/8/8/8/8/6K1 b - - 0 1").unwrap();
    let result = search_with(Options::default(), &mated, &[], depth(5));
    assert_eq!((result.best, result.score), (Move::NULL, -MATE));
}

#[test]
fn fifty_move_rule_turns_a_win_into_a_draw() {
    // Mate in 2, but White's next move reaches 100 plies without a capture or pawn move.
    let pos = Position::from_fen("7k/8/5K2/8/8/8/8/Q7 w - - 99 80").unwrap();
    assert_eq!(search_with(Options::default(), &pos, &[], depth(6)).score, 0);
}

#[test]
fn repeating_a_game_position_is_a_draw() {
    // Every position White can move to has occurred before in the game.
    let pos = Position::from_fen("7k/8/5K2/8/8/8/8/Q7 w - - 60 80").unwrap();
    let history: Vec<u64> = legal_moves(&pos).iter().map(|&m| pos.make_move(m).hash()).collect();
    assert_eq!(search_with(Options::default(), &pos, &history, depth(6)).score, 0);
    assert!(search_with(Options::default(), &pos, &[], depth(6)).score >= MATE - 3);
}

#[test]
fn search_is_deterministic() {
    let pos = Position::from_fen("r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3").unwrap();
    let a = search_with(Options::default(), &pos, &[], depth(7));
    let b = search_with(Options::default(), &pos, &[], depth(7));
    assert_eq!((a.best, a.score, a.nodes), (b.best, b.score, b.nodes));
}

#[test]
fn info_is_reported_once_per_depth_with_a_legal_pv() {
    let pos = Position::startpos();
    let mut engine = Engine::new(16);
    let mut depths = Vec::new();
    engine.search(&pos, &[], &depth(5), &AtomicBool::new(false), &mut |info| {
        depths.push(info.depth);
        let mut p = pos;
        for &m in info.pv {
            assert!(legal_moves(&p).iter().any(|&l| l == m), "illegal pv move {m:?}");
            p = p.make_move(m);
        }
    });
    assert_eq!(depths, [1, 2, 3, 4, 5]);
}

#[test]
fn node_limit_is_respected() {
    let limits = Limits { nodes: Some(20_000), ..Limits::default() };
    let result = search_with(Options::default(), &Position::startpos(), &[], limits);
    assert!(result.nodes <= 20_000 + 1, "{}", result.nodes);
    assert_ne!(result.best, Move::NULL);
}

#[test]
fn time_limits_are_respected() {
    let pos = Position::startpos();
    for limits in [
        Limits { movetime: Some(200), ..Limits::default() },
        Limits { wtime: Some(1_000), btime: Some(1_000), ..Limits::default() },
    ] {
        let start = Instant::now();
        let result = search_with(Options::default(), &pos, &[], limits);
        let ms = start.elapsed().as_millis();
        assert!(ms < 400, "{limits:?} took {ms} ms");
        assert_ne!(result.best, Move::NULL);
    }
}

/// Changes whenever search behaviour or a default option changes. Update it
/// deliberately, never to make the test pass.
#[test]
fn bench_signature() {
    assert_eq!(luft::search::bench().0, 3_019_947);
}

#[test]
fn stop_flag_still_returns_a_legal_move() {
    let pos = Position::startpos();
    let mut engine = Engine::new(16);
    let result = engine.search(&pos, &[], &Limits::default(), &AtomicBool::new(true), &mut |_| {});
    assert!(legal_moves(&pos).iter().any(|&m| m == result.best));
}
