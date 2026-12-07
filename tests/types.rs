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
