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
