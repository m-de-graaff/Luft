//! Plays random games and compares every position against shakmaty, an
//! independent chess library: same legal moves, same FEN, and an incremental
//! hash that matches a from-scratch recomputation.

use luft::movegen::{legal_moves, parse_uci_move};
use luft::position::Position;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position as _};

const GAMES: usize = 2000;
const MAX_PLIES: usize = 200;

#[test]
fn random_games_agree_with_shakmaty() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    for game in 0..GAMES {
        let mut ours = Position::startpos();
        let mut theirs = Chess::default();
        let mut history: Vec<String> = Vec::new();

        for _ in 0..MAX_PLIES {
            let context = format!("game {game}, moves: {}", history.join(" "));

            let their_fen = Fen::from_position(theirs.clone(), EnPassantMode::PseudoLegal).to_string();
            assert_eq!(ours.to_fen(), their_fen, "FEN differs in {context}");
            assert_eq!(ours.hash(), ours.compute_hash(), "hash drifted in {context}");

            let mut our_moves: Vec<String> = legal_moves(&ours).iter().map(|m| m.to_uci()).collect();
            let their_list = theirs.legal_moves();
            let mut their_moves: Vec<String> =
                their_list.iter().map(|m| m.to_uci(CastlingMode::Standard).to_string()).collect();
            our_moves.sort();
            their_moves.sort();
            assert_eq!(our_moves, their_moves, "legal moves differ in {context}");

            if our_moves.is_empty() {
                break;
            }
            let pick = &our_moves[(next() % our_moves.len() as u64) as usize];
            let their_move = their_list
                .iter()
                .find(|m| &m.to_uci(CastlingMode::Standard).to_string() == pick)
                .expect("move present in both lists");
            theirs.play_unchecked(their_move);
            ours = ours.make_move(parse_uci_move(&ours, pick).expect("move is legal"));
            history.push(pick.clone());
        }
    }
}
