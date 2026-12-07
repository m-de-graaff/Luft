# Luft Piece 2: Search, Evaluation and Match Harness — Implementation Plan

> **To execute:** use the `executing-plans` skill. Steps use `- [ ]` for tracking.

**Goal:** Turn the piece 1 move generator into a searching engine with switchable textbook pruning, and measure it with paired-opening matches that report Elo with error bars.

**Architecture:**
- **Evaluation:** a hand-written evaluation (material and piece-square tables) adjusted by correction history.
- **Search:** iterative-deepening principal variation search with quiescence, a transposition table, move ordering, and repetition and fifty-move draws. Null-move pruning, futility pruning, late-move reductions and correction history each sit behind a UCI on/off option.
- **Threading:** the search runs on its own thread, so the UCI loop can answer `stop` and `isready` during a search.
- **Match harness:** matches are run by fastchess, wrapped by two PowerShell scripts in `scripts/`.

**Tech stack:** Rust stable (1.80 or newer), no runtime dependencies. Dev-dependency `shakmaty` 0.27 (from piece 1). PowerShell 7 for the scripts. fastchess and an opening book, installed by the user, outside the repo.

**Design:** `docs/design/2026-12-07-piece-2-search-harness.md`. The parent design is `docs/design/2026-12-07-luft-engine.md`.

**Status of the code below:** Tasks 1–5 were built from `main` at `35f22d3` and run on 2026-12-07 with Rust 1.100.1 on Windows. Results:
- All 80 tests pass, with 1 ignored (the slow perft test from piece 1).
- `cargo clippy --all-targets` is clean.
- `luft bench` prints `3019947 nodes`, at about 2.9 million nodes per second.
- The `-DryRun` commands in Task 5 print exactly what is shown.
- Eight games at 2 s + 20 ms, driven through UCI and checked move by move against shakmaty, were all legal.

Tasks 6 and 7 need fastchess, which was not installed on the machine the plan was written on, so they have not been run. The fastchess flags in `match.ps1` follow its documentation. If fastchess rejects one, Task 6 Step 3 says what to do.

The plan is a hypothesis about your machine: if a step's result differs from what is written, stop and find out why before going on.

## Global Constraints

- Everything in piece 1's Global Constraints still holds: crate root at the repository root, edition 2021, no `unsafe`, no runtime dependencies, clippy clean at the end of every task, standard chess only, a1 = 0 square numbering, integration tests in `tests/`, `Cargo.lock` committed.
- Scores are `i32` centipawns from the side to move's point of view. `MATE` = 32000. A mate found at ply `p` scores `MATE - p` for the winner. Scores at or beyond `MATE_BOUND` = `MATE - 128` are mates.
- The search is deterministic for a given position, history, options and depth limit: no randomness, and no use of the clock except to stop early.
- Every optional rule has a UCI check option, on by default until Task 7 measures it: `NullMove`, `Futility`, `Lmr`, `CorrHist`.
- `luft bench` and the `bench` UCI command print `<nodes> nodes <nps> nps`. The node count is the build signature: any change to search behaviour or to a default option changes it. Update the test that pins it only on purpose, and say so in the commit message.
- Scripts are PowerShell 7 and run from the repository root.
- fastchess and the opening book are never committed. Scripts find them through a parameter, or through `LUFT_FASTCHESS` and `LUFT_BOOK`.

## Prerequisites

- Everything piece 1 needed (Rust stable with the MSVC toolchain).
- For Tasks 6 and 7 only:
  - **fastchess:** a Windows build from its GitHub releases page (`github.com/Disservin/fastchess`). Put it anywhere and set `LUFT_FASTCHESS` to the full path of `fastchess.exe`.
  - **A balanced opening book** in EPD or PGN format, such as the 8-move book distributed with OpenBench (`8moves_v3.pgn`). Set `LUFT_BOOK` to its full path. Do not use a UHO book for these tasks: UHO books are built to be lopsided, which wastes games for an engine as weak as this one.

## File map

| File | Responsibility |
|---|---|
| `src/eval.rs` | Static evaluation and pawn-structure hash |
| `src/tt.rs` | Transposition table |
| `src/search.rs` | `Engine`, `Limits`, `Options`, iterative deepening, alpha-beta, quiescence, pruning rules, correction history, time limits, `bench` |
| `src/position.rs` | Gains `make_null_move` |
| `src/uci.rs` | Rewritten: search thread, options, `info` lines, `Random` mover |
| `src/main.rs` | `luft bench` switches to the search signature |
| `scripts/build-ref.ps1` | Build any commit into `target/match/<sha>.exe` |
| `scripts/match.ps1` | Run a fastchess match: SPRT or fixed games, paired openings |
| `tests/eval.rs`, `tests/tt.rs`, `tests/search.rs` | New integration tests |
| `tests/uci.rs`, `tests/position.rs` | Extended |

---

### Task 1: Static evaluation

**Files:**
- Create: `src/eval.rs`
- Modify: `src/lib.rs`
- Test: `tests/eval.rs`

**Interfaces:**
- Consumes (piece 1):
  - `luft::position::Position::{pieces, side, from_fen}`
  - `luft::types::{Color, PieceType}`, with `PieceType::ALL` and `PieceType::idx`
- Produces (in `luft::eval`):
  - `evaluate(pos: &Position) -> i32`: centipawns for the side to move.
  - `pawn_hash(pos: &Position) -> u64`: depends only on where the pawns are.

- [ ] **Step 1: Write the failing test**

`tests/eval.rs`:

```rust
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
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test eval`
Expect: compile error, `unresolved import `luft::eval``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod eval;
pub mod movegen;
pub mod perft;
pub mod position;
pub mod types;
pub mod uci;
pub mod zobrist;
```

`src/eval.rs`:

```rust
//! Static evaluation: material plus piece-square tables, blended between
//! middlegame and endgame values by the material left on the board.
//!
//! The tables are built from simple rules (centralise knights, advance pawns,
//! keep the king home in the middlegame and central in the endgame) rather
//! than tuned. Piece 3 replaces this whole module with a network.

use crate::position::Position;
use crate::types::{Color, PieceType};

/// Middlegame and endgame value of each piece type, in centipawns.
const MATERIAL: [(i32, i32); 6] = [(100, 120), (320, 300), (330, 310), (500, 520), (950, 950), (0, 0)];

/// Contribution of each piece type to the game phase. 24 is a full board.
const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const MAX_PHASE: i32 = 24;

/// Distance from the nearest edge: 0 on the rim, 3 on the four centre squares.
const fn ring(file: i32, rank: i32) -> i32 {
    let f = if file < 7 - file { file } else { 7 - file };
    let r = if rank < 7 - rank { rank } else { 7 - rank };
    if f < r { f } else { r }
}

/// Positional bonus for a white piece of `kind` on (`file`, `rank`), as (middlegame, endgame).
const fn square_bonus(kind: usize, file: i32, rank: i32) -> (i32, i32) {
    let ring = ring(file, rank);
    let central_file = file == 3 || file == 4;
    match kind {
        // Pawn: advance, and hold the centre in the middlegame.
        0 => {
            let advance = if rank >= 1 { rank - 1 } else { 0 };
            let centre = if central_file && rank >= 3 { 12 } else { 0 };
            (6 * advance + centre, 12 * advance)
        }
        // Knight: strongly prefers the centre.
        1 => (10 * ring - 15, 8 * ring - 12),
        // Bishop: mildly prefers the centre.
        2 => (5 * ring - 5, 5 * ring - 5),
        // Rook: the seventh rank and the central files.
        3 => {
            let seventh = if rank == 6 { 20 } else { 0 };
            (seventh + if central_file { 5 } else { 0 }, seventh / 2)
        }
        // Queen: slightly central in the middlegame, more so in the endgame.
        4 => (2 * ring - 3, 6 * ring - 9),
        // King: tucked in a corner of the home rank in the middlegame, central in the endgame.
        _ => {
            let mg = if rank == 0 {
                if file <= 2 || file >= 6 { 20 } else { 0 }
            } else {
                -20 * if rank < 3 { rank } else { 3 }
            };
            (mg, 12 * ring - 18)
        }
    }
}

/// `TABLES[phase][kind][square]` for White, material included. Black reads the
/// square mirrored vertically.
const TABLES: [[[i32; 64]; 6]; 2] = {
    let mut t = [[[0; 64]; 6]; 2];
    let mut kind = 0;
    while kind < 6 {
        let mut sq = 0;
        while sq < 64 {
            let (mg, eg) = square_bonus(kind, (sq % 8) as i32, (sq / 8) as i32);
            t[0][kind][sq] = MATERIAL[kind].0 + mg;
            t[1][kind][sq] = MATERIAL[kind].1 + eg;
            sq += 1;
        }
        kind += 1;
    }
    t
};

/// Static evaluation in centipawns from the point of view of the side to move.
pub fn evaluate(pos: &Position) -> i32 {
    let mut mg = 0;
    let mut eg = 0;
    let mut phase = 0;
    for kind in PieceType::ALL {
        let k = kind.idx();
        for (color, sign, flip) in [(Color::White, 1, 0), (Color::Black, -1, 56)] {
            let mut bb = pos.pieces(color, kind);
            while bb != 0 {
                let sq = bb.trailing_zeros() as usize ^ flip;
                bb &= bb - 1;
                mg += sign * TABLES[0][k][sq];
                eg += sign * TABLES[1][k][sq];
                phase += PHASE[k];
            }
        }
    }
    let phase = phase.min(MAX_PHASE);
    let score = (mg * phase + eg * (MAX_PHASE - phase)) / MAX_PHASE;
    match pos.side() {
        Color::White => score,
        Color::Black => -score,
    }
}

/// A hash of the pawn structure alone, used to index correction history.
pub fn pawn_hash(pos: &Position) -> u64 {
    let white = pos.pieces(Color::White, PieceType::Pawn);
    let black = pos.pieces(Color::Black, PieceType::Pawn);
    let h = white.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ black.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(32);
    h ^ (h >> 29)
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test eval`
Expect: `6 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "feat(eval): add material and piece-square evaluation"
```

---

### Task 2: Transposition table

**Files:**
- Create: `src/tt.rs`
- Modify: `src/lib.rs`
- Test: `tests/tt.rs`

**Interfaces:**
- Consumes: `luft::types::Move`, including `Move::NULL` (piece 1).
- Produces (in `luft::tt`):
  - `enum Bound { Exact, Lower, Upper }`
  - `struct TtEntry { pub key: u64, pub mv: Move, pub score: i16, pub depth: u8, pub bound: Bound, pub age: u8 }`, 16 bytes.
  - `struct Tt` with:
    - `new(mb: usize) -> Tt`: at least one entry.
    - `len`, `is_empty`, `clear`.
    - `new_search(&mut self)`
    - `probe(&self, hash: u64) -> Option<TtEntry>`
    - `store(&mut self, hash: u64, mv: Move, score: i32, depth: i32, bound: Bound)`

- [ ] **Step 1: Write the failing test**

`tests/tt.rs`:

```rust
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
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test tt`
Expect: compile error, `unresolved import `luft::tt``.

- [ ] **Step 3: Implement**

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod eval;
pub mod movegen;
pub mod perft;
pub mod position;
pub mod tt;
pub mod types;
pub mod uci;
pub mod zobrist;
```

`src/tt.rs`:

```rust
//! The transposition table: a fixed-size cache of search results keyed by
//! position hash, so a position reached by several move orders is searched once.

use crate::types::Move;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bound {
    /// The score is exact.
    Exact,
    /// The true score is at least this (the search failed high).
    Lower,
    /// The true score is at most this (the search failed low).
    Upper,
}

/// One stored result. 16 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TtEntry {
    /// Full position hash; 0 marks an empty slot.
    pub key: u64,
    pub mv: Move,
    pub score: i16,
    pub depth: u8,
    pub bound: Bound,
    /// The search generation that wrote this entry.
    pub age: u8,
}

const EMPTY: TtEntry = TtEntry { key: 0, mv: Move::NULL, score: 0, depth: 0, bound: Bound::Upper, age: 0 };

pub struct Tt {
    entries: Vec<TtEntry>,
    age: u8,
}

impl Tt {
    /// A table using about `mb` megabytes (at least one entry).
    pub fn new(mb: usize) -> Tt {
        let len = (mb * 1024 * 1024 / std::mem::size_of::<TtEntry>()).max(1);
        Tt { entries: vec![EMPTY; len], age: 0 }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Empties every slot.
    pub fn clear(&mut self) {
        self.entries.fill(EMPTY);
        self.age = 0;
    }

    /// Marks the start of a new search, so entries from earlier ones are replaced first.
    pub fn new_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    fn index(&self, hash: u64) -> usize {
        // Maps the hash onto 0..len without needing a power-of-two size.
        ((hash as u128 * self.entries.len() as u128) >> 64) as usize
    }

    pub fn probe(&self, hash: u64) -> Option<TtEntry> {
        let entry = self.entries[self.index(hash)];
        (entry.key == hash && hash != 0).then_some(entry)
    }

    /// Stores a result. Keeps the old entry only when it is from this search,
    /// about a different position, deeper, and not exact.
    pub fn store(&mut self, hash: u64, mv: Move, score: i32, depth: i32, bound: Bound) {
        let idx = self.index(hash);
        let old = self.entries[idx];
        let depth = depth.clamp(0, u8::MAX as i32) as u8;
        if old.key != hash && old.age == self.age && old.depth > depth && bound != Bound::Exact {
            return;
        }
        // Keep a known best move when re-storing the same position without one.
        let mv = if mv == Move::NULL && old.key == hash { old.mv } else { mv };
        let score = score.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        self.entries[idx] = TtEntry { key: hash, mv, score, depth, bound, age: self.age };
    }
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test tt`
Expect: `5 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "feat(tt): add transposition table"
```

---

### Task 3: Search

**Files:**
- Create: `src/search.rs`
- Modify: `src/position.rs` (add `make_null_move`), `src/lib.rs`
- Test: `tests/search.rs`; add one test to `tests/position.rs`

**Interfaces:**
- Consumes:
  - From Task 1: `luft::eval::{evaluate, pawn_hash}`
  - From Task 2: `luft::tt::{Bound, Tt}`, with `Tt::{new, clear, new_search, probe, store}`
  - From piece 1:
    - `luft::movegen::{legal_moves, pseudo_legal_moves}`
    - `luft::perft::BENCH`
    - `Position::{make_move, in_check, is_attacked, king_sq, hash, halfmove, side, color_bb, pieces, piece_on, from_fen}`
    - `Move::{from, to, kind, NULL}`
- Produces:
  - `Position::make_null_move(&self) -> Position`
  - In `luft::search`:
    - Constants `MAX_PLY: usize = 128`, `INF: i32 = 32001`, `MATE: i32 = 32000`, `MATE_BOUND: i32 = MATE - 128`, `BENCH_DEPTH: u32 = 9`
    - `struct Options { pub null_move: bool, pub futility: bool, pub lmr: bool, pub corr_hist: bool }`, all `true` by default (`Default`)
    - `struct Limits { pub depth: Option<u32>, pub nodes, movetime, wtime, btime, winc, binc, movestogo: Option<u64> }`, with `Default`
    - `struct Info<'a> { pub depth: u32, pub score: i32, pub nodes: u64, pub elapsed: Duration, pub pv: &'a [Move] }`
    - `struct SearchResult { pub best: Move, pub score: i32, pub depth: u32, pub nodes: u64 }`. `best` is `Move::NULL` only when there are no legal moves.
    - `struct Engine { pub tt: Tt, pub options: Options, .. }` with:
      - `new(hash_mb: usize) -> Engine`
      - `clear(&mut self)`
      - `search(&mut self, pos: &Position, history: &[u64], limits: &Limits, stop: &AtomicBool, on_info: &mut dyn FnMut(&Info)) -> SearchResult`
    - `bench() -> (u64, Duration)`

- [ ] **Step 1: Write the failing tests**

Add to the end of `tests/position.rs`:

```rust
#[test]
fn null_move_passes_the_turn_and_clears_en_passant() {
    let pos = Position::from_fen("rnbqkbnr/pppp1ppp/8/8/3Pp3/8/PPP1PPPP/RNBQKBNR b KQkq d3 0 3").unwrap();
    let passed = pos.make_null_move();
    assert_eq!(passed.to_fen(), "rnbqkbnr/pppp1ppp/8/8/3Pp3/8/PPP1PPPP/RNBQKBNR w KQkq - 1 3");
    assert_eq!(passed.hash(), passed.compute_hash());
    assert_eq!(passed.make_null_move().side(), Color::Black);
}
```

`tests/search.rs`:

```rust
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
```

The mate positions were chosen with `forced_mate`, the brute-force check in the test file, so the expected mate distances do not come from Luft's own search. Some positions were rejected because they did not test what they claimed to. `r3k3/8/8/1N6/8/8/8/4K3 w` looks like a knight fork, but the knight is trapped on a8 afterwards. `2r1k3/8/8/1N6/8/8/8/4K3 w` looks like one too, but the king recaptures on c8. Use the positions as given.

- [ ] **Step 2: Run them, confirm they fail**

Run: `cargo test --test search --test position`
Expect: compile errors: `unresolved import `luft::search``, and `no method named `make_null_move``.

- [ ] **Step 3: Implement**

In `src/position.rs`, add this method inside `impl Position`, after `make_move`:

```rust
    /// Returns the position with the side to move passing: no piece moves, the
    /// en passant square is cleared and the other side is to move. Only for the
    /// search's null-move pruning; must not be called when in check.
    pub fn make_null_move(&self) -> Position {
        let mut pos = *self;
        if let Some(sq) = pos.ep {
            pos.hash ^= ZOBRIST.ep_file[sq.file() as usize];
        }
        pos.ep = None;
        pos.halfmove = pos.halfmove.saturating_add(1);
        pos.side = pos.side.flip();
        pos.hash ^= ZOBRIST.side;
        pos
    }
```

`src/lib.rs`:

```rust
pub mod bitboard;
pub mod eval;
pub mod movegen;
pub mod perft;
pub mod position;
pub mod search;
pub mod tt;
pub mod types;
pub mod uci;
pub mod zobrist;
```

`src/search.rs`:

```rust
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
```

How the pieces fit:
- `negamax` checks for draws, extends one ply in check, and drops into `quiescence` at depth 0.
- It probes the table and cuts only outside principal-variation nodes.
- It tries the null move, marks the node futile if it qualifies, then searches the moves in order. The first move gets a full window. Later moves get a null window, reduced by LMR when they qualify, and are searched again if they beat alpha.
- It updates the killers and history on a quiet cutoff and correction history at the end, then stores the result in the table.
- Depth 1 always finishes (`should_stop` ignores limits there), so `search` always has a move when one exists.

- [ ] **Step 4: Run them, confirm they pass**

Run: `cargo test --test search --test position`
Expect: `12 passed` for search and `18 passed` for position.

If `bench_signature` alone fails, something in search behaviour differs from this plan. Find out what before changing the number.

- [ ] **Step 5: Confirm the draw tests can fail**

In `src/search.rs`, change the body of `is_repetition` to `false`.

Run: `cargo test --test search repeating`
Expect: FAIL. Without repetition detection the search finds the mate, so the score is not 0.

Restore the body, then run `cargo test --test search`. Expect `12 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 6: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "feat(search): add alpha-beta search with switchable pruning"
```

---

### Task 4: UCI with a search thread

**Files:**
- Modify: `src/uci.rs` (replace the whole file), `src/main.rs` (replace)
- Test: `tests/uci.rs` (replace the whole file)

**Interfaces:**
- Consumes:
  - From Task 3:
    - `luft::search::{self, Engine, Info, Limits, MATE, MATE_BOUND}`
    - `Engine::{new, clear, search}` and `Engine::options` (fields `null_move`, `futility`, `lmr`, `corr_hist`)
    - `search::bench`
  - From piece 1: `luft::movegen::{legal_moves, parse_uci_move}`, `luft::perft::divide`, `Position::{startpos, from_fen, make_move, hash, to_fen}`
- Produces:
  - `luft::uci::run<R: BufRead, W: Write + Send + 'static>(input: R, out: W) -> std::io::Result<W>`. This replaces piece 1's `run(input, &mut out)`: the writer moves in and is handed back.
  - UCI options: `Hash` (spin, 1–4096, default 16), `NullMove`, `Futility`, `Lmr`, `CorrHist` (check, default true), `Random` (check, default false).
  - `go` accepts `depth`, `nodes`, `movetime`, `wtime`, `btime`, `winc`, `binc`, `movestogo`, `infinite` and `perft N`. `stop` ends a search.
  - Each finished iteration prints `info depth D score cp S|mate M nodes N nps X time T pv ...`, followed at the end by `bestmove`.
  - At end of input, a search with a limit is allowed to finish; an infinite one is stopped.

- [ ] **Step 1: Write the failing test**

Replace `tests/uci.rs` with:

```rust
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
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test uci`
Expect: compile error in `session`: `run` still takes `&mut W` (a mismatched-types error, E0308).

- [ ] **Step 3: Implement**

Replace `src/uci.rs` with:

```rust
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
```

Replace `src/main.rs` with:

```rust
use std::io;

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("bench") {
        let (nodes, elapsed) = luft::search::bench();
        let nps = (nodes as f64 / elapsed.as_secs_f64().max(1e-9)) as u64;
        println!("{nodes} nodes {nps} nps");
        return Ok(());
    }
    luft::uci::run(io::stdin().lock(), io::stdout())?;
    Ok(())
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test uci`
Expect: `18 passed`.

- [ ] **Step 5: Confirm the history test can fail**

In `src/uci.rs`, inside `go`, change `self.history.clone()` to `Vec::<u64>::new()`.

Run: `cargo test --test uci losing_side`
Expect: FAIL. Without the game history, Black is mated instead of repeating.

Restore the line, then run `cargo test --test uci losing_side` again. Expect it to pass.

If it still fails, cargo did not rebuild. That happens if you restored the file by copying an older copy over it: run `(Get-Item src/uci.rs).LastWriteTime = Get-Date` and test again.

- [ ] **Step 6: Run everything**

Run: `cargo test`
Expect: every file reports `ok`; 80 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

Run: `cargo build --release` and then `.\target\release\luft.exe bench`
Expect: `3019947 nodes` followed by the speed (about 2.9 million nps on the reference machine).

- [ ] **Step 7: Commit**

```powershell
git add src tests
```

```powershell
git commit -m "feat(uci): run the search on its own thread with rule options"
```

---

### Task 5: Match scripts

**Files:**
- Create: `scripts/build-ref.ps1`, `scripts/match.ps1`

**Interfaces:**
- Consumes: the `luft` binary and its UCI options from Task 4. Also `git` and `cargo` on `PATH`.
- Produces:
  - `./scripts/build-ref.ps1 <ref>` prints the path of `target/match/<10-char sha>.exe`. It builds that commit if the binary is missing and reuses it otherwise.
  - `./scripts/match.ps1 -New <exe> -Base <exe>` takes these parameters:
    - `[-NewOptions Name=Value,...]` and `[-BaseOptions Name=Value,...]`
    - `[-Tc 10+0.1]` and `[-Concurrency 14]`
    - `[-Games N]`: a fixed number of games. Omit it for SPRT.
    - `[-Elo0 0]`, `[-Elo1 10]` and `[-MaxGames 40000]`: the SPRT bounds and cap.
    - `[-Book path]` and `[-Fastchess path]`
    - `[-DryRun]`: prints the fastchess command instead of running it.

- [ ] **Step 1: Write the scripts**

`scripts/build-ref.ps1`:

```powershell
<#
.SYNOPSIS
Builds Luft as it was at a git ref and prints the path of the binary.

.DESCRIPTION
Checks the ref out into a temporary worktree, builds it in release mode, and
copies the binary to target\match\<short sha>.exe. A binary that already
exists is reused. The working tree you are in is not touched.

.EXAMPLE
./scripts/build-ref.ps1 main
#>
param(
    [Parameter(Mandatory)][string]$Ref
)
$ErrorActionPreference = 'Stop'

$root = (git rev-parse --show-toplevel).Trim()
$sha = (git rev-parse --short=10 "$Ref^{commit}" 2>$null)
if ($LASTEXITCODE -ne 0 -or -not $sha) { throw "Unknown git ref '$Ref'." }
$sha = $sha.Trim()

$out = Join-Path $root "target/match/$sha.exe"
if (Test-Path $out) { return $out }

$tree = Join-Path ([IO.Path]::GetTempPath()) "luft-build-$sha"
$buildDir = Join-Path $root 'target/match-build'
git worktree add --detach $tree $sha 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Could not create a worktree for $sha." }
try {
    cargo build --release --quiet --manifest-path (Join-Path $tree 'Cargo.toml') --target-dir $buildDir
    if ($LASTEXITCODE -ne 0) { throw "Build of $sha failed." }
    New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
    Copy-Item (Join-Path $buildDir 'release/luft.exe') $out
}
finally {
    git worktree remove --force $tree 2>$null | Out-Null
}
return $out
```

`scripts/match.ps1`:

```powershell
<#
.SYNOPSIS
Plays a match between two Luft binaries with fastchess and reports Elo with error bars.

.DESCRIPTION
Each opening is played twice with colours swapped. Without -Games the match is
an SPRT between -Elo0 and -Elo1 and stops as soon as either is accepted (or
after -MaxGames). With -Games it plays exactly that many games. fastchess
prints the Elo difference, its error bars and the pentanomial counts as it
goes; the games are saved to target\match\<time>.pgn.

UCI options are passed as Name=Value, for example -BaseOptions NullMove=false.

.EXAMPLE
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Lmr=false

.EXAMPLE
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Random=true -Games 200
#>
param(
    [Parameter(Mandatory)][string]$New,
    [Parameter(Mandatory)][string]$Base,
    [string[]]$NewOptions = @(),
    [string[]]$BaseOptions = @(),
    [string]$Tc = '10+0.1',
    [int]$Concurrency = 14,
    [int]$Games = 0,
    [double]$Elo0 = 0,
    [double]$Elo1 = 10,
    [int]$MaxGames = 40000,
    [string]$Book = $env:LUFT_BOOK,
    [string]$Fastchess = $(if ($env:LUFT_FASTCHESS) { $env:LUFT_FASTCHESS } else { 'fastchess' }),
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'

if (-not $Book) { throw 'No opening book: pass -Book or set LUFT_BOOK.' }
if ($Games % 2 -ne 0) { throw '-Games must be even: every opening is played twice.' }
$format = switch ([IO.Path]::GetExtension($Book).ToLowerInvariant()) {
    '.epd' { 'epd' }
    '.pgn' { 'pgn' }
    default { throw "Opening book must be .epd or .pgn, got '$Book'." }
}
$rounds = if ($Games -gt 0) { $Games / 2 } else { [int][math]::Ceiling($MaxGames / 2) }

$root = (git rev-parse --show-toplevel).Trim()
$pgn = Join-Path $root ("target/match/{0:yyyyMMdd-HHmmss}.pgn" -f (Get-Date))

$arguments = @('-engine', "cmd=$New", 'name=new') + ($NewOptions | ForEach-Object { "option.$_" })
$arguments += @('-engine', "cmd=$Base", 'name=base') + ($BaseOptions | ForEach-Object { "option.$_" })
$arguments += @('-each', 'proto=uci', "tc=$Tc", 'option.Hash=16')
$arguments += @('-openings', "file=$Book", "format=$format", 'order=random')
$arguments += @('-repeat', '-games', '2', '-rounds', "$rounds", '-concurrency', "$Concurrency")
$arguments += @('-recover', '-ratinginterval', '50', '-pgnout', "file=$pgn")
if ($Games -eq 0) {
    $arguments += @('-sprt', "elo0=$Elo0", "elo1=$Elo1", 'alpha=0.05', 'beta=0.05')
}

if ($DryRun) {
    return "$Fastchess $($arguments -join ' ')"
}

foreach ($path in @($New, $Base, $Book)) {
    if (-not (Test-Path $path)) { throw "Not found: $path" }
}
if (-not (Get-Command $Fastchess -ErrorAction SilentlyContinue)) {
    throw "fastchess not found: pass -Fastchess or set LUFT_FASTCHESS."
}
New-Item -ItemType Directory -Force (Split-Path $pgn) | Out-Null
& $Fastchess @arguments
if ($LASTEXITCODE -ne 0) { throw "fastchess exited with code $LASTEXITCODE." }
```

- [ ] **Step 2: Check the command line `match.ps1` builds**

Run:

```powershell
./scripts/match.ps1 -New new.exe -Base base.exe -BaseOptions Lmr=false -Book books/8moves.epd -DryRun
```

Expect one line:
- It starts `fastchess -engine cmd=new.exe name=new -engine cmd=base.exe name=base option.Lmr=false -each proto=uci tc=10+0.1 option.Hash=16 -openings file=books/8moves.epd format=epd order=random -repeat -games 2 -rounds 20000 -concurrency 14 -recover -ratinginterval 50 -pgnout file=`
- then a path under `target\match\` ending in `.pgn`
- and finally ` -sprt elo0=0 elo1=10 alpha=0.05 beta=0.05`.

Run:

```powershell
./scripts/match.ps1 -New a.exe -Base a.exe -BaseOptions Random=true -Games 200 -Book b.pgn -DryRun
```

Expect `-rounds 100`, `format=pgn`, `option.Random=true` on the second engine, and no `-sprt`.

Run each of these. Each must fail with the message shown:
- `./scripts/match.ps1 -New a -Base b -Book x.epd -Games 3 -DryRun` gives `-Games must be even`.
- `$env:LUFT_BOOK = $null; ./scripts/match.ps1 -New a -Base b -DryRun` gives `No opening book`.

- [ ] **Step 3: Check `build-ref.ps1`**

Run: `./scripts/build-ref.ps1 HEAD`
Expect: after a release build, the path of `target\match\<sha>.exe`, where `<sha>` is the first 10 characters of `git rev-parse HEAD`.

Run that binary with `bench`.
Expect: `3019947 nodes` and a speed. `HEAD` is the Task 4 commit, because the scripts are not committed yet.

Run: `./scripts/build-ref.ps1 HEAD` again.
Expect: the same path, printed at once with no build.

Run: `./scripts/build-ref.ps1 no-such-ref`
Expect: error `Unknown git ref 'no-such-ref'.`

Run: `git worktree list`
Expect: only your own checkout. No `luft-build-*` worktree is left behind.

- [ ] **Step 4: Commit**

```powershell
git add scripts
```

```powershell
git commit -m "feat(scripts): add build-ref and fastchess match scripts"
```

---

### Task 6: Beat the random mover

**Files:** none changed. This task checks that the harness works end to end.

**Interfaces:**
- Consumes: `scripts/match.ps1` (Task 5), the `Random` option (Task 4), and `LUFT_FASTCHESS` and `LUFT_BOOK` from the Prerequisites.
- Produces: the first real match result, which piece 2's "Done when" needs.

- [ ] **Step 1: Build and check the tools**

Run: `cargo build --release`

Run: `& $env:LUFT_FASTCHESS --version`
Expect: a version line.

Run: `Test-Path $env:LUFT_BOOK`
Expect: `True`.

If either is missing, stop: the Prerequisites have not been met.

- [ ] **Step 2: Play 200 games against the random mover**

Run:

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Random=true -Games 200
```

Expect:
- fastchess plays 200 games (about two minutes at 14 at a time) and ends with a result for `new` vs `base` that includes the Elo difference with an error margin, and pentanomial counts.
- `new` scores at least 95%. Against a random mover nearly every game should be a win; draws come from stalemate or repetition.
- The output contains no `illegal move`, `disconnect` or `timeout` messages.

- [ ] **Step 3: If fastchess rejects the command**

fastchess versions differ in flag spelling. If it reports an unknown option, run `& $env:LUFT_FASTCHESS --help`, change only the affected flag in `scripts/match.ps1`, update the expected `-DryRun` output in Task 5 Step 2 of this plan to match, and rerun Step 2. Record the change in the commit message.

If fastchess cannot be made to run at all, stop and report it. Do not write a replacement harness: the design rules that out.

- [ ] **Step 4: Record the result**

Under "Measured results" in `docs/design/2026-12-07-piece-2-search-harness.md`, replace the placeholder line with a heading `### Random mover` followed by:
- the date
- the fastchess version
- the book file name
- the score, wins/draws/losses, and the Elo with its error margin

Commit:

```powershell
git add docs scripts
```

```powershell
git commit -m "docs: record piece 2 result against the random mover"
```

---

### Task 7: Measure each rule and set the defaults

**Files:**
- Modify: `docs/design/2026-12-07-piece-2-search-harness.md` ("Measured results")
- Possibly modify:
  - `src/search.rs`: `Options::default`
  - `src/uci.rs`: the `option name ... default` lines
  - `tests/search.rs`: `bench_signature`

**Interfaces:**
- Consumes: `scripts/match.ps1` (Task 5), and the options `NullMove`, `Futility`, `Lmr`, `CorrHist` (Task 4).
- Produces: measured defaults, so piece 2b's engine A is a fair baseline.

Each SPRT asks "does this rule gain at least 0 Elo rather than lose?" with bounds [0, 10] at 10+0.1. A large gain ends in a few hundred games; a rule close to zero can take many thousands, which means hours. Run the four one after another, not side by side: each uses 14 of the 16 threads.

- [ ] **Step 1: Null move**

Run:

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions NullMove=false
```

Note:
- the SPRT outcome: H1 accepted, H0 accepted, or neither by `-MaxGames`
- the number of games
- the Elo with its error margin
- the pentanomial counts

- [ ] **Step 2: Futility**

Run:

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Futility=false
```

Note the same four things as in Step 1.

- [ ] **Step 3: Late-move reductions**

Run:

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Lmr=false
```

Note the same four things as in Step 1.

- [ ] **Step 4: Correction history**

Run:

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions CorrHist=false
```

Note the same four things as in Step 1.

- [ ] **Step 5: Record all four**

Under "Measured results" in the design doc, add a heading `### Rules` followed by one table row per rule. Columns: rule, outcome, games, Elo ± margin, pentanomial counts, and the default it gets. A rule keeps its default of on only if H1 was accepted. Below the table, add one sentence: "Each rule was measured with the other three on, so interactions between them are not separated."

- [ ] **Step 6: Switch off the rules that did not earn their place**

Skip this step if all four accepted H1.

For each rule that did not accept H1:
- In `src/search.rs`, set its field to `false` in `impl Default for Options`.
- In `src/uci.rs`, change its `option name <Name> type check default true` line to `default false`.

Then:

Run: `cargo build --release` and then `.\target\release\luft.exe bench`
Note the new node count. It changes because the defaults changed.

In `tests/search.rs`, set `bench_signature` to that number.

Run: `cargo test`
Expect: 80 passed, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 7: Commit**

```powershell
git add docs src tests
```

```powershell
git commit -m "docs: record measured value of each pruning rule"
```

If Step 6 changed any defaults, the message should name them and the new bench node count, for example `feat(search): switch Futility off by default after SPRT; bench 2912345`.

---

## Done when

- `cargo test` passes (80 tests, 1 ignored), `cargo test --release --test perft -- --ignored` passes, and `cargo clippy --all-targets` is clean.
- `luft bench` prints the node count pinned in `tests/search.rs`.
- Luft scores at least 95% against `Random` over 200 games, and the result is recorded in the design doc.
- Each of the four rules has a recorded SPRT result, and the defaults follow it.

## What this plan leaves for later pieces

- **Piece 2b:** a learned cut that replaces null move, futility and LMR. It trains on nodes logged with these switches off, and its engine A is this piece's search with the measured defaults.
- **Piece 3:** the network replaces `eval.rs`. Correction history stays in the search.
- **Piece 5:** huge pages and prefetch for the hash table, multithreaded search, and faster move generation.
