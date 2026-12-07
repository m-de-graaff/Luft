//! The UCI protocol loop: how chess GUIs and match runners talk to the engine.
//!
//! `go` starts the search on its own thread, so `stop`, `isready` and `quit`
//! are answered while it runs. The thread owns the engine (hash table and
//! correction history) while it searches and hands it back when it finishes.

use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::movegen::{legal_moves, parse_uci_move};
use crate::perft::divide;
use crate::position::Position;
use crate::search::{self, Engine, Info, Limits, MATE, MATE_BOUND};
use crate::types::Move;

const DEFAULT_HASH_MB: usize = 16;
const MAX_HASH_MB: usize = 4096;

/// The position after `position ...`, and the hashes of every position before it.
fn parse_position(tokens: &[&str]) -> Option<(Position, Vec<u64>)> {
    let moves_at = tokens.iter().position(|&t| t == "moves");
    let head = &tokens[..moves_at.unwrap_or(tokens.len())];
    let mut pos = match *head.first()? {
        "startpos" => Position::startpos(),
        "fen" => Position::from_fen(&head[1..].join(" ")).ok()?,
        _ => return None,
    };
    let mut history = Vec::new();
    if let Some(i) = moves_at {
        for text in &tokens[i + 1..] {
            let m = parse_uci_move(&pos, text)?;
            history.push(pos.hash());
            pos = pos.make_move(m);
        }
    }
    Some((pos, history))
}

fn parse_limits(tokens: &[&str]) -> Limits {
    let mut limits = Limits::default();
    let value = |i: usize| tokens.get(i + 1).and_then(|v| v.parse::<i64>().ok()).map(|v| v.max(0) as u64);
    for (i, &token) in tokens.iter().enumerate() {
        match token {
            "depth" => limits.depth = value(i).map(|d| d as u32),
            "nodes" => limits.nodes = value(i),
            "movetime" => limits.movetime = value(i),
            "wtime" => limits.wtime = value(i),
            "btime" => limits.btime = value(i),
            "winc" => limits.winc = value(i),
            "binc" => limits.binc = value(i),
            "movestogo" => limits.movestogo = value(i),
            _ => {}
        }
    }
    limits
}

/// UCI score: centipawns, or moves to mate (negative when being mated).
fn format_score(score: i32) -> String {
    if score >= MATE_BOUND {
        format!("mate {}", (MATE - score + 1) / 2)
    } else if score <= -MATE_BOUND {
        format!("mate -{}", (MATE + score) / 2)
    } else {
        format!("cp {score}")
    }
}

fn format_info(info: &Info) -> String {
    let ms = info.elapsed.as_millis() as u64;
    let nps = info.nodes * 1000 / ms.max(1);
    let pv: Vec<String> = info.pv.iter().map(|m| m.to_uci()).collect();
    format!(
        "info depth {} score {} nodes {} nps {} time {} pv {}",
        info.depth,
        format_score(info.score),
        info.nodes,
        nps,
        ms,
        pv.join(" ")
    )
}

fn say<W: Write>(out: &Mutex<W>, text: &str) -> io::Result<()> {
    let mut out = out.lock().expect("output lock poisoned");
    writeln!(out, "{text}")?;
    out.flush()
}

fn bestmove_line(m: Move) -> String {
    if m == Move::NULL {
        "bestmove 0000".to_string()
    } else {
        format!("bestmove {}", m.to_uci())
    }
}

struct Running {
    handle: JoinHandle<Engine>,
    stop: Arc<AtomicBool>,
    /// True when the search has no limit and only ends on `stop`.
    infinite: bool,
}

struct State<W> {
    out: Arc<Mutex<W>>,
    pos: Position,
    history: Vec<u64>,
    /// `None` while a search thread owns it.
    engine: Option<Engine>,
    running: Option<Running>,
    random: bool,
}

impl<W: Write + Send + 'static> State<W> {
    /// Waits for a running search to end, stopping it first if `stop` is set,
    /// and takes the engine back.
    fn finish_search(&mut self, stop: bool) {
        if let Some(running) = self.running.take() {
            if stop || running.infinite {
                running.stop.store(true, Ordering::Relaxed);
            }
            self.engine = Some(running.handle.join().expect("search thread panicked"));
        }
    }

    fn engine(&mut self) -> &mut Engine {
        self.engine.as_mut().expect("engine is home when no search runs")
    }

    fn set_option(&mut self, tokens: &[&str]) {
        let name_at = tokens.iter().position(|&t| t == "name");
        let value_at = tokens.iter().position(|&t| t == "value");
        let (Some(n), Some(v)) = (name_at, value_at) else { return };
        let name = tokens[n + 1..v].join(" ").to_ascii_lowercase();
        let value = tokens[v + 1..].join(" ");
        let on = value.eq_ignore_ascii_case("true");
        match name.as_str() {
            "hash" => {
                if let Ok(mb) = value.parse::<usize>() {
                    let options = self.engine().options;
                    let mut engine = Engine::new(mb.clamp(1, MAX_HASH_MB));
                    engine.options = options;
                    self.engine = Some(engine);
                }
            }
            "nullmove" => self.engine().options.null_move = on,
            "futility" => self.engine().options.futility = on,
            "lmr" => self.engine().options.lmr = on,
            "corrhist" => self.engine().options.corr_hist = on,
            "random" => self.random = on,
            _ => {}
        }
    }

    fn go(&mut self, tokens: &[&str]) -> io::Result<()> {
        if tokens.first() == Some(&"perft") {
            let depth = tokens.get(1).and_then(|d| d.parse().ok()).unwrap_or(1);
            let mut total = if depth == 0 { 1 } else { 0 };
            let mut text = String::new();
            for (m, nodes) in divide(&self.pos, depth) {
                text.push_str(&format!("{}: {}\n", m.to_uci(), nodes));
                total += nodes;
            }
            text.push_str(&format!("\nNodes searched: {total}"));
            return say(&self.out, &text);
        }
        if self.random {
            let moves = legal_moves(&self.pos);
            let pick = if moves.is_empty() {
                Move::NULL
            } else {
                moves.as_slice()[(self.pos.hash() % moves.len() as u64) as usize]
            };
            return say(&self.out, &bestmove_line(pick));
        }

        let limits = parse_limits(tokens);
        let infinite = tokens.contains(&"infinite")
            || (limits.depth, limits.nodes, limits.movetime, limits.wtime, limits.btime) == (None, None, None, None, None);
        let mut engine = self.engine.take().expect("engine is home when no search runs");
        let stop = Arc::new(AtomicBool::new(false));
        let (pos, history, out, flag) = (self.pos, self.history.clone(), Arc::clone(&self.out), Arc::clone(&stop));
        let handle = std::thread::spawn(move || {
            let result = engine.search(&pos, &history, &limits, &flag, &mut |info| {
                let _ = say(&out, &format_info(info));
            });
            let _ = say(&out, &bestmove_line(result.best));
            engine
        });
        self.running = Some(Running { handle, stop, infinite });
        Ok(())
    }
}

/// Reads UCI commands from `input` until `quit` or end of input, writing
/// replies to `out`, which is handed back at the end. At end of input a search
/// with a limit is allowed to finish; an infinite one is stopped.
pub fn run<R: BufRead, W: Write + Send + 'static>(input: R, out: W) -> io::Result<W> {
    let mut state = State {
        out: Arc::new(Mutex::new(out)),
        pos: Position::startpos(),
        history: Vec::new(),
        engine: Some(Engine::new(DEFAULT_HASH_MB)),
        running: None,
        random: false,
    };
    for line in input.lines() {
        let line = line?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        match tokens.first().copied() {
            Some("uci") => {
                let text = [
                    "id name Luft 0.2",
                    "id author the Luft authors",
                    &format!("option name Hash type spin default {DEFAULT_HASH_MB} min 1 max {MAX_HASH_MB}"),
                    "option name NullMove type check default true",
                    "option name Futility type check default true",
                    "option name Lmr type check default true",
                    "option name CorrHist type check default true",
                    "option name Random type check default false",
                    "uciok",
                ];
                say(&state.out, &text.join("\n"))?;
            }
            Some("isready") => say(&state.out, "readyok")?,
            Some("ucinewgame") => {
                state.finish_search(true);
                state.engine().clear();
                state.pos = Position::startpos();
                state.history.clear();
            }
            Some("setoption") => {
                state.finish_search(true);
                state.set_option(&tokens[1..]);
            }
            Some("position") => match parse_position(&tokens[1..]) {
                Some((pos, history)) => {
                    state.pos = pos;
                    state.history = history;
                }
                None => say(&state.out, "info string invalid position command")?,
            },
            Some("go") => {
                state.finish_search(true);
                state.go(&tokens[1..])?;
            }
            Some("stop") => state.finish_search(true),
            Some("d") => say(&state.out, &format!("Fen: {}", state.pos.to_fen()))?,
            Some("bench") => {
                state.finish_search(true);
                let (nodes, elapsed) = search::bench();
                let nps = (nodes as f64 / elapsed.as_secs_f64().max(1e-9)) as u64;
                say(&state.out, &format!("{nodes} nodes {nps} nps"))?;
            }
            Some("quit") => {
                state.finish_search(true);
                break;
            }
            _ => {}
        }
    }
    state.finish_search(false);
    let out = Arc::try_unwrap(state.out).ok().expect("search thread has ended");
    Ok(out.into_inner().expect("output lock poisoned"))
}
