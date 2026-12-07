//! Alpha-beta search: iterative deepening, principal variation search,
//! quiescence, a transposition table, and the textbook pruning rules, each of
//! which can be switched off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::eval::{evaluate, pawn_hash};
use crate::movegen::{legal_moves, pseudo_legal_moves};
use crate::position::Position;
use crate::tt::{Bound, Tt};
use crate::types::{Color, Move, MoveKind, PieceType};

pub const MAX_PLY: usize = 128;
pub const INF: i32 = 32_001;
pub const MATE: i32 = 32_000;
/// Scores beyond this are mates.
pub const MATE_BOUND: i32 = MATE - MAX_PLY as i32;

const CORR_SIZE: usize = 16_384;
/// Correction history stores values in 1/256 of a centipawn.
const CORR_GRAIN: i32 = 256;
const CORR_MAX: i32 = 64 * CORR_GRAIN;
/// Time kept back for communication with the GUI.
const OVERHEAD_MS: u64 = 20;

/// Which optional rules the search uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    pub null_move: bool,
    pub futility: bool,
    pub lmr: bool,
    pub corr_hist: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { null_move: true, futility: true, lmr: true, corr_hist: true }
    }
}

/// What the GUI allows for this search. Every field is optional; with none set
/// the search runs until stopped.
#[derive(Clone, Copy, Default, Debug)]
pub struct Limits {
    pub depth: Option<u32>,
    pub nodes: Option<u64>,
    pub movetime: Option<u64>,
    pub wtime: Option<u64>,
    pub btime: Option<u64>,
    pub winc: Option<u64>,
    pub binc: Option<u64>,
    pub movestogo: Option<u64>,
}

/// Progress after each completed iteration.
pub struct Info<'a> {
    pub depth: u32,
    pub score: i32,
    pub nodes: u64,
    pub elapsed: Duration,
    pub pv: &'a [Move],
}

pub struct SearchResult {
    /// `Move::NULL` only when the position has no legal moves.
    pub best: Move,
    pub score: i32,
    pub depth: u32,
    pub nodes: u64,
}

/// State that lasts between searches: the transposition table, correction
/// history and the rule switches.
pub struct Engine {
    pub tt: Tt,
    pub options: Options,
    corr: Vec<[i32; CORR_SIZE]>,
}

impl Engine {
    pub fn new(hash_mb: usize) -> Engine {
        Engine { tt: Tt::new(hash_mb), options: Options::default(), corr: vec![[0; CORR_SIZE]; 2] }
    }

    /// Forgets everything learned in earlier searches (for a new game).
    pub fn clear(&mut self) {
        self.tt.clear();
        for side in &mut self.corr {
            side.fill(0);
        }
    }

    /// Searches `pos`. `history` holds the hashes of the game's earlier
    /// positions, oldest first, for repetition detection. `stop` ends the search
    /// early when set. `on_info` is called after each completed iteration.
    pub fn search(
        &mut self,
        pos: &Position,
        history: &[u64],
        limits: &Limits,
        stop: &AtomicBool,
        on_info: &mut dyn FnMut(&Info),
    ) -> SearchResult {
        self.tt.new_search();
        let start = Instant::now();
        let (soft, hard) = time_limits(limits, pos.side());
        let mut s = Searcher {
            tt: &mut self.tt,
            corr: &mut self.corr,
            options: self.options,
            stop,
            start,
            hard,
            node_limit: limits.nodes,
            nodes: 0,
            root_depth: 0,
            aborted: false,
            stack: history.to_vec(),
            killers: [[Move::NULL; 2]; MAX_PLY],
            history: vec![[[0; 64]; 64]; 2],
            pv: vec![[Move::NULL; MAX_PLY]; MAX_PLY],
            pv_len: [0; MAX_PLY],
            lmr: lmr_table(),
        };

        let mut result = SearchResult { best: Move::NULL, score: 0, depth: 0, nodes: 0 };
        let max_depth = limits.depth.unwrap_or(MAX_PLY as u32 - 1).clamp(1, MAX_PLY as u32 - 1);
        for depth in 1..=max_depth {
            s.root_depth = depth;
            let score = s.negamax(pos, depth as i32, -INF, INF, 0, false);
            if s.aborted {
                break;
            }
            let pv = &s.pv[0][..s.pv_len[0]];
            result = SearchResult { best: pv.first().copied().unwrap_or(Move::NULL), score, depth, nodes: s.nodes };
            on_info(&Info { depth, score, nodes: s.nodes, elapsed: start.elapsed(), pv });
            if result.best == Move::NULL || soft.is_some_and(|t| start.elapsed() >= t) {
                break;
            }
        }
        result.nodes = s.nodes;
        result
    }
}

/// Soft limit: no new iteration starts after it. Hard limit: the search stops
/// partway through when it is reached.
fn time_limits(limits: &Limits, side: Color) -> (Option<Duration>, Option<Duration>) {
    if let Some(ms) = limits.movetime {
        let t = Duration::from_millis(ms.saturating_sub(OVERHEAD_MS).max(1));
        return (Some(t), Some(t));
    }
    let (time, inc) = match side {
        Color::White => (limits.wtime, limits.winc),
        Color::Black => (limits.btime, limits.binc),
    };
    let Some(time) = time else { return (None, None) };
    let available = time.saturating_sub(OVERHEAD_MS).max(1);
    let moves_to_go = limits.movestogo.unwrap_or(30).clamp(1, 30);
    let soft = (available / moves_to_go + inc.unwrap_or(0) * 3 / 4).min(available / 2).max(1);
    let hard = (soft * 3).min(available / 4).max(soft);
    (Some(Duration::from_millis(soft)), Some(Duration::from_millis(hard)))
}

/// Late-move reduction in plies, by depth and move number.
fn lmr_table() -> Vec<[i32; 64]> {
    let mut table = vec![[0; 64]; 64];
    for (depth, row) in table.iter_mut().enumerate().skip(1) {
        for (moves, r) in row.iter_mut().enumerate().skip(1) {
            *r = (0.75 + (depth as f64).ln() * (moves as f64).ln() / 2.25) as i32;
        }
    }
    table
}

fn is_capture(pos: &Position, m: Move) -> bool {
    m.kind() == MoveKind::EnPassant || pos.piece_on(m.to()).is_some()
}

fn is_quiet(pos: &Position, m: Move) -> bool {
    !is_capture(pos, m) && !matches!(m.kind(), MoveKind::Promotion(_))
}

/// Value of the captured piece, minus a little for the capturing piece, so the
/// best victim comes first and the cheapest attacker breaks ties.
fn mvv_lva(pos: &Position, m: Move) -> i32 {
    let victim = match m.kind() {
        MoveKind::EnPassant => PieceType::Pawn.idx() as i32,
        _ => pos.piece_on(m.to()).map_or(0, |p| p.kind.idx() as i32 + 1),
    };
    let attacker = pos.piece_on(m.from()).map_or(0, |p| p.kind.idx() as i32);
    let promotion = if let MoveKind::Promotion(PieceType::Queen) = m.kind() { 8 } else { 0 };
    (victim + promotion) * 16 - attacker
}

fn has_non_pawn_material(pos: &Position, side: Color) -> bool {
    pos.color_bb(side) != pos.pieces(side, PieceType::Pawn) | pos.pieces(side, PieceType::King)
}

/// Converts a mate score relative to the root into one relative to this node, for storing.
fn score_to_tt(score: i32, ply: usize) -> i32 {
    if score >= MATE_BOUND {
        score + ply as i32
    } else if score <= -MATE_BOUND {
        score - ply as i32
    } else {
        score
    }
}

fn score_from_tt(score: i32, ply: usize) -> i32 {
    if score >= MATE_BOUND {
        score - ply as i32
    } else if score <= -MATE_BOUND {
        score + ply as i32
    } else {
        score
    }
}

struct Searcher<'a> {
    tt: &'a mut Tt,
    corr: &'a mut [[i32; CORR_SIZE]],
    options: Options,
    stop: &'a AtomicBool,
    start: Instant,
    hard: Option<Duration>,
    node_limit: Option<u64>,
    nodes: u64,
    root_depth: u32,
    aborted: bool,
    /// Hashes of the game history and of every position on the current path above this node.
    stack: Vec<u64>,
    killers: [[Move; 2]; MAX_PLY],
    /// Quiet-move history by side, from-square and to-square.
    history: Vec<[[i32; 64]; 64]>,
    pv: Vec<[Move; MAX_PLY]>,
    pv_len: [usize; MAX_PLY],
    lmr: Vec<[i32; 64]>,
}

impl Searcher<'_> {
    /// True once the search must stop. Depth 1 always finishes, so there is always a move.
    fn should_stop(&mut self) -> bool {
        if self.aborted {
            return true;
        }
        if self.root_depth > 1 {
            let over_nodes = self.node_limit.is_some_and(|n| self.nodes >= n);
            let check_clock = self.nodes.is_multiple_of(1024);
            self.aborted = over_nodes
                || check_clock
                    && (self.stop.load(Ordering::Relaxed) || self.hard.is_some_and(|t| self.start.elapsed() >= t));
        }
        self.aborted
    }

    fn is_repetition(&self, pos: &Position) -> bool {
        let window = (pos.halfmove() as usize).min(self.stack.len());
        self.stack[self.stack.len() - window..].contains(&pos.hash())
    }

    fn corr_index(pos: &Position) -> (usize, usize) {
        (pos.side().idx(), (pawn_hash(pos) % CORR_SIZE as u64) as usize)
    }

    /// The static evaluation, adjusted by correction history when that is on.
    fn static_eval(&self, pos: &Position) -> i32 {
        let raw = evaluate(pos);
        if !self.options.corr_hist {
            return raw;
        }
        let (side, idx) = Self::corr_index(pos);
        (raw + self.corr[side][idx] / CORR_GRAIN).clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }

    /// Moves the correction entry for `pos` towards `diff` centipawns, more for deeper results.
    fn update_corr(&mut self, pos: &Position, diff: i32, depth: i32) {
        let (side, idx) = Self::corr_index(pos);
        let weight = (depth * depth + 2 * depth + 1).min(128);
        let entry = &mut self.corr[side][idx];
        *entry = ((*entry * (1024 - weight) + diff * CORR_GRAIN * weight) / 1024).clamp(-CORR_MAX, CORR_MAX);
    }

    /// Orders `moves` in place: hash move, captures by MVV-LVA, killers, then quiet moves by history.
    fn order(&self, pos: &Position, moves: &mut [Move], tt_move: Move, ply: usize) {
        let side = pos.side().idx();
        let mut keyed: Vec<(i32, Move)> = moves
            .iter()
            .map(|&m| {
                let key = if m == tt_move {
                    3_000_000
                } else if !is_quiet(pos, m) {
                    2_000_000 + mvv_lva(pos, m)
                } else if m == self.killers[ply][0] {
                    1_000_001
                } else if m == self.killers[ply][1] {
                    1_000_000
                } else {
                    self.history[side][m.from().idx()][m.to().idx()]
                };
                (key, m)
            })
            .collect();
        keyed.sort_by_key(|&(key, _)| std::cmp::Reverse(key));
        for (slot, (_, m)) in moves.iter_mut().zip(keyed) {
            *slot = m;
        }
    }

    fn update_pv(&mut self, ply: usize, m: Move) {
        let child_len = self.pv_len[ply + 1].max(ply + 1);
        self.pv[ply][ply] = m;
        for i in ply + 1..child_len {
            self.pv[ply][i] = self.pv[ply + 1][i];
        }
        self.pv_len[ply] = child_len;
    }

    fn negamax(&mut self, pos: &Position, mut depth: i32, mut alpha: i32, beta: i32, ply: usize, allow_null: bool) -> i32 {
        self.pv_len[ply] = ply;
        if ply > 0 {
            if self.should_stop() {
                return 0;
            }
            if self.is_repetition(pos) {
                return 0;
            }
            if pos.halfmove() >= 100 && !(pos.in_check() && legal_moves(pos).is_empty()) {
                return 0;
            }
        }
        let in_check = pos.in_check();
        if in_check {
            depth += 1;
        }
        if depth <= 0 {
            return self.quiescence(pos, alpha, beta, ply);
        }
        self.nodes += 1;
        if ply >= MAX_PLY - 1 {
            return self.static_eval(pos);
        }

        let pv_node = beta - alpha > 1;
        let mut tt_move = Move::NULL;
        if let Some(entry) = self.tt.probe(pos.hash()) {
            tt_move = entry.mv;
            let score = score_from_tt(entry.score as i32, ply);
            if !pv_node && entry.depth as i32 >= depth {
                match entry.bound {
                    Bound::Exact => return score,
                    Bound::Lower if score >= beta => return score,
                    Bound::Upper if score <= alpha => return score,
                    _ => {}
                }
            }
        }

        let static_eval = if in_check { -INF } else { self.static_eval(pos) };

        // Null move: if passing still fails high, a real move would too.
        if self.options.null_move
            && allow_null
            && !pv_node
            && !in_check
            && depth >= 2
            && beta.abs() < MATE_BOUND
            && static_eval >= beta
            && has_non_pawn_material(pos, pos.side())
        {
            let r = 3 + depth / 6;
            self.stack.push(pos.hash());
            let score = -self.negamax(&pos.make_null_move(), depth - 1 - r, -beta, -beta + 1, ply + 1, false);
            self.stack.pop();
            if self.aborted {
                return 0;
            }
            if score >= beta {
                return if score >= MATE_BOUND { beta } else { score };
            }
        }

        // Futility: near the leaves, quiet moves cannot lift a hopeless static evaluation to alpha.
        let futile = self.options.futility
            && !pv_node
            && !in_check
            && depth <= 3
            && alpha.abs() < MATE_BOUND
            && static_eval + 100 * depth <= alpha;

        let list = pseudo_legal_moves(pos);
        let mut moves = list.as_slice().to_vec();
        self.order(pos, &mut moves, tt_move, ply);

        let us = pos.side();
        let mut best_score = -INF;
        let mut best_move = Move::NULL;
        let mut bound = Bound::Upper;
        let mut legal = 0;
        for m in moves {
            let next = pos.make_move(m);
            if next.is_attacked(next.king_sq(us), next.side()) {
                continue;
            }
            legal += 1;
            let quiet = is_quiet(pos, m);
            let gives_check = next.in_check();
            if futile && quiet && !gives_check && legal > 1 {
                continue;
            }

            self.stack.push(pos.hash());
            let new_depth = depth - 1;
            let score = if legal == 1 {
                -self.negamax(&next, new_depth, -beta, -alpha, ply + 1, true)
            } else {
                let mut r = 0;
                if self.options.lmr && depth >= 3 && legal >= 4 && quiet && !gives_check && !in_check {
                    r = self.lmr[(depth as usize).min(63)][legal.min(63)].clamp(0, new_depth - 1);
                }
                let mut s = -self.negamax(&next, new_depth - r, -alpha - 1, -alpha, ply + 1, true);
                if s > alpha && r > 0 {
                    s = -self.negamax(&next, new_depth, -alpha - 1, -alpha, ply + 1, true);
                }
                if s > alpha && s < beta {
                    s = -self.negamax(&next, new_depth, -beta, -alpha, ply + 1, true);
                }
                s
            };
            self.stack.pop();
            if self.aborted {
                return 0;
            }

            if score > best_score {
                best_score = score;
                best_move = m;
                if score > alpha {
                    alpha = score;
                    bound = Bound::Exact;
                    self.update_pv(ply, m);
                    if score >= beta {
                        bound = Bound::Lower;
                        if quiet {
                            if self.killers[ply][0] != m {
                                self.killers[ply][1] = self.killers[ply][0];
                                self.killers[ply][0] = m;
                            }
                            let h = &mut self.history[us.idx()][m.from().idx()][m.to().idx()];
                            *h = (*h + depth * depth).min(900_000);
                        }
                        break;
                    }
                }
            }
        }

        if legal == 0 {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }

        if self.options.corr_hist
            && !in_check
            && is_quiet(pos, best_move)
            && best_score.abs() < MATE_BOUND
            && !(bound == Bound::Lower && best_score <= static_eval)
            && !(bound == Bound::Upper && best_score >= static_eval)
        {
            self.update_corr(pos, best_score - static_eval, depth);
        }

        self.tt.store(pos.hash(), best_move, score_to_tt(best_score, ply), depth, bound);
        best_score
    }

    /// Searches captures and promotions only (every move when in check) until the position is quiet.
    fn quiescence(&mut self, pos: &Position, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        if self.should_stop() {
            return 0;
        }
        self.nodes += 1;
        self.pv_len[ply] = ply;
        let in_check = pos.in_check();
        if ply >= MAX_PLY - 1 {
            return if in_check { 0 } else { self.static_eval(pos) };
        }

        let mut best = -INF;
        if !in_check {
            let stand_pat = self.static_eval(pos);
            if stand_pat >= beta {
                return stand_pat;
            }
            alpha = alpha.max(stand_pat);
            best = stand_pat;
        }

        let list = pseudo_legal_moves(pos);
        let mut moves: Vec<Move> = list.iter().copied().filter(|&m| in_check || !is_quiet(pos, m)).collect();
        moves.sort_by_key(|&m| -mvv_lva(pos, m));

        let us = pos.side();
        let mut legal = 0;
        for m in moves {
            let next = pos.make_move(m);
            if next.is_attacked(next.king_sq(us), next.side()) {
                continue;
            }
            legal += 1;
            let score = -self.quiescence(&next, -beta, -alpha, ply + 1);
            if self.aborted {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    if score >= beta {
                        break;
                    }
                }
            }
        }
        if in_check && legal == 0 {
            return -MATE + ply as i32;
        }
        best
    }
}

/// Depth searched for each position by `bench`.
pub const BENCH_DEPTH: u32 = 9;

/// Searches every `perft::BENCH` position to `BENCH_DEPTH` with a fresh engine
/// and default options. Returns the total node count, which changes whenever
/// search behaviour changes, and the time taken.
pub fn bench() -> (u64, Duration) {
    let start = Instant::now();
    let limits = Limits { depth: Some(BENCH_DEPTH), ..Limits::default() };
    let mut nodes = 0;
    for (fen, _) in crate::perft::BENCH {
        let pos = Position::from_fen(fen).expect("bench FEN is valid");
        let mut engine = Engine::new(16);
        nodes += engine.search(&pos, &[], &limits, &AtomicBool::new(false), &mut |_| {}).nodes;
    }
    (nodes, start.elapsed())
}
