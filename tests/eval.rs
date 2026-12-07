use luft::eval::{evaluate, pawn_hash};
use luft::position::Position;

fn eval(fen: &str) -> i32 {
    evaluate(&Position::from_fen(fen).unwrap())
}

#[test]
fn start_position_is_level() {
    assert_eq!(eval("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"), 0);
    assert_eq!(eval("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1"), 0);
}

#[test]
fn score_is_from_the_side_to_move() {
    let white = eval("4k3/8/8/8/8/8/8/3QK3 w - - 0 1");
    let black = eval("4k3/8/8/8/8/8/8/3QK3 b - - 0 1");
    assert!(white > 800, "{white}");
    assert_eq!(white, -black);
}

#[test]
fn mirrored_positions_score_the_same() {
    // The same position with colours swapped and the board flipped.
    let a = eval("r3k2r/pp1n1ppp/2p1pn2/q2p4/2PP4/2N1PN2/PPQ2PPP/R3KB1R w KQkq - 0 1");
    let b = eval("r3kb1r/ppq2ppp/2n1pn2/2pp4/Q2P4/2P1PN2/PP1N1PPP/R3K2R b KQkq - 0 1");
    assert_eq!(a, b);
}

#[test]
fn material_outweighs_placement() {
    // A knight on the rim is still worth far more than no knight.
    assert!(eval("4k3/8/8/8/8/8/8/N3K3 w - - 0 1") > 250);
    // An extra pawn is worth roughly a pawn.
    let pawn = eval("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
    assert!((80..=160).contains(&pawn), "{pawn}");
}

#[test]
fn placement_prefers_central_knights_and_advanced_pawns() {
    assert!(eval("4k3/8/8/8/4N3/8/8/4K3 w - - 0 1") > eval("4k3/8/8/8/8/8/8/N3K3 w - - 0 1"));
    assert!(eval("4k3/8/4P3/8/8/8/8/4K3 w - - 0 1") > eval("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"));
}

#[test]
fn pawn_hash_depends_only_on_pawns() {
    let a = Position::from_fen("4k3/pp6/8/8/8/8/PP6/4K3 w - - 0 1").unwrap();
    let b = Position::from_fen("3k4/pp6/8/8/8/8/PP6/3QK3 b - - 0 1").unwrap();
    let c = Position::from_fen("4k3/pp6/8/8/8/1P6/P7/4K3 w - - 0 1").unwrap();
    assert_eq!(pawn_hash(&a), pawn_hash(&b));
    assert_ne!(pawn_hash(&a), pawn_hash(&c));
}
