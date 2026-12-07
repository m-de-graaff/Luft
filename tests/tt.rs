use luft::tt::{Bound, Tt, TtEntry};
use luft::types::{Move, MoveKind, Square};

fn mv(from: &str, to: &str) -> Move {
    Move::new(Square::parse(from).unwrap(), Square::parse(to).unwrap(), MoveKind::Normal)
}

#[test]
fn entries_are_16_bytes_and_size_follows_megabytes() {
    assert_eq!(std::mem::size_of::<TtEntry>(), 16);
    assert_eq!(Tt::new(1).len(), 65536);
}

#[test]
fn store_then_probe_round_trips() {
    let mut tt = Tt::new(1);
    let hash = 0xDEAD_BEEF_1234_5678;
    assert_eq!(tt.probe(hash), None);
    tt.store(hash, mv("e2", "e4"), -37, 5, Bound::Lower);
    let e = tt.probe(hash).unwrap();
    assert_eq!((e.mv, e.score, e.depth, e.bound), (mv("e2", "e4"), -37, 5, Bound::Lower));
    tt.clear();
    assert_eq!(tt.probe(hash), None);
}

/// Two hashes that land in the same slot of a one-entry table.
const A: u64 = 0x1111_1111_1111_1111;
const B: u64 = 0x2222_2222_2222_2222;

#[test]
fn deeper_entry_from_this_search_survives_a_shallower_one() {
    let mut tt = Tt::new(0);
    assert_eq!(tt.len(), 1);
    tt.store(A, mv("e2", "e4"), 10, 8, Bound::Lower);
    tt.store(B, mv("d2", "d4"), 20, 3, Bound::Upper);
    assert!(tt.probe(A).is_some());
    assert_eq!(tt.probe(B), None);
}

#[test]
fn exact_results_and_new_searches_replace_deeper_entries() {
    let mut tt = Tt::new(0);
    tt.store(A, mv("e2", "e4"), 10, 8, Bound::Lower);
    tt.store(B, mv("d2", "d4"), 20, 3, Bound::Exact);
    assert!(tt.probe(B).is_some());

    tt.store(A, mv("e2", "e4"), 10, 8, Bound::Lower);
    tt.new_search();
    tt.store(B, mv("d2", "d4"), 20, 3, Bound::Upper);
    assert!(tt.probe(B).is_some());
}

#[test]
fn restoring_without_a_move_keeps_the_old_move() {
    let mut tt = Tt::new(1);
    tt.store(A, mv("g1", "f3"), 0, 4, Bound::Exact);
    tt.store(A, Move::NULL, 5, 6, Bound::Upper);
    assert_eq!(tt.probe(A).unwrap().mv, mv("g1", "f3"));
}
