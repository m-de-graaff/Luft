//! The UCI protocol loop: how chess GUIs and match runners talk to the engine.
//! There is no search yet, so `go` answers with a legal move picked from the
//! position hash.

use std::io::{BufRead, Write};

use crate::movegen::{legal_moves, parse_uci_move};
use crate::perft::{bench, divide};
use crate::position::Position;

fn parse_position(tokens: &[&str]) -> Option<Position> {
    let moves_at = tokens.iter().position(|&t| t == "moves");
    let head = &tokens[..moves_at.unwrap_or(tokens.len())];
    let mut pos = match *head.first()? {
        "startpos" => Position::startpos(),
        "fen" => Position::from_fen(&head[1..].join(" ")).ok()?,
        _ => return None,
    };
    if let Some(i) = moves_at {
        for text in &tokens[i + 1..] {
            pos = pos.make_move(parse_uci_move(&pos, text)?);
        }
    }
    Some(pos)
}

/// Reads UCI commands from `input` and writes replies to `out` until `quit` or end of input.
pub fn run<R: BufRead, W: Write>(input: R, out: &mut W) -> std::io::Result<()> {
    let mut pos = Position::startpos();
    for line in input.lines() {
        let line = line?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        match tokens.first().copied() {
            Some("uci") => {
                writeln!(out, "id name Luft 0.1")?;
                writeln!(out, "id author the Luft authors")?;
                writeln!(out, "uciok")?;
            }
            Some("isready") => writeln!(out, "readyok")?,
            Some("ucinewgame") => pos = Position::startpos(),
            Some("position") => match parse_position(&tokens[1..]) {
                Some(parsed) => pos = parsed,
                None => writeln!(out, "info string invalid position command")?,
            },
            Some("go") => {
                if tokens.get(1) == Some(&"perft") {
                    let depth = tokens.get(2).and_then(|d| d.parse().ok()).unwrap_or(1);
                    let mut total = if depth == 0 { 1 } else { 0 };
                    for (m, nodes) in divide(&pos, depth) {
                        writeln!(out, "{}: {}", m.to_uci(), nodes)?;
                        total += nodes;
                    }
                    writeln!(out, "\nNodes searched: {total}")?;
                } else {
                    let moves = legal_moves(&pos);
                    if moves.is_empty() {
                        writeln!(out, "bestmove 0000")?;
                    } else {
                        let pick = moves.as_slice()[(pos.hash() % moves.len() as u64) as usize];
                        writeln!(out, "bestmove {}", pick.to_uci())?;
                    }
                }
            }
            Some("d") => writeln!(out, "Fen: {}", pos.to_fen())?,
            Some("bench") => writeln!(out, "{} nodes", bench())?,
            Some("quit") => break,
            _ => {}
        }
        out.flush()?;
    }
    Ok(())
}
