# Luft Piece 2b: The Learned Cut — Implementation Plan

> **To execute:** use the `executing-plans` skill. Steps use `- [ ]` for tracking.

**Goal:** Replace null-move pruning, futility pruning and late-move reductions with one learned model that predicts whether a node fails high, and find out in a match whether that loses strength.

**Architecture:**
- **Model:** a logistic model over 16 node features (`src/cut.rs`), saved as a small text file.
- **Search:** the model is asked at non-PV nodes and cuts or reduces them. The same features feed a logger that turns searches into training data.
- **Tools:** three subcommands of the `luft` binary:
  - `datagen` plays self-play games and logs nodes
  - `train` fits the model on the CPU and reports its calibration
  - `treebench` compares tree sizes and tunes the two thresholds.
- **Match:** engine B (rules off, model on) plays engine A (piece 2's measured defaults) with the piece 2 match script.

**Tech stack:** Rust stable (1.80 or newer), no runtime dependencies, dev-dependency `shakmaty` 0.27. PowerShell 7 and fastchess for the match tasks.

**Design:** `docs/design/2026-12-08-piece-2b-learned-cut.md`. The parent designs are `docs/design/2026-12-07-luft-engine.md` and `docs/design/2026-12-07-piece-2-search-harness.md`.

**Status of the code below:** Tasks 1–6 were built from `main` at `dffa71d` and run on 2026-12-08 with Rust 1.100.1 on Windows. Results:
- All 103 tests pass, with 1 ignored (the slow perft test).
- `cargo clippy --all-targets` is clean.
- `luft bench` still prints `3019947 nodes`, so the search without a model is unchanged.
- A 37592-row `datagen` run, `train` and a 5-position `treebench` ran as described in the design doc. Their timings are quoted in the tasks.
- Each "confirm the test can fail" step was run and failed as described.

Tasks 7–10 generate the real data, tune and play matches. They have not been run. Tasks 9 and 10 need piece 2's Tasks 6 and 7 done first (fastchess working, rule defaults measured).

The plan is a hypothesis about your machine: if a step's result differs from what is written, stop and find out why before going on.

## Global Constraints

- Everything in piece 1's and piece 2's Global Constraints still holds: crate root at the repository root, edition 2021, no `unsafe`, no runtime dependencies, clippy clean at the end of every task, integration tests in `tests/`, `Cargo.lock` committed, deterministic search.
- With no `CutModel` loaded, the search must behave exactly as before: `luft bench` prints `3019947 nodes` (or the count piece 2 Task 7 pinned, if it changed the defaults) at the end of every code task.
- The model is asked only at nodes with `ply > 0`, not on the principal variation (`beta - alpha == 1`), not in check, and with `|beta| < MATE_BOUND`. Logging uses the same nodes.
- Generated data, models and reference caches live under `target/cut/` and are never committed.
- Engine B is always `NullMove=false Futility=false Lmr=false` plus `CutModel`. `CorrHist` stays at whatever A uses.

## Prerequisites

- Tasks 1–8: Rust stable with the MSVC toolchain.
- Tasks 9–10: piece 2's Tasks 6 and 7 done, so `LUFT_FASTCHESS` and `LUFT_BOOK` are set and A's defaults are measured.

## File map

| File | Responsibility |
|---|---|
| `src/cut.rs` | Feature list, `NodeInfo` → features, `CutModel` (predict, save, load) |
| `src/search.rs` | `LearnedCut`, `NodeLog`, the cut and the logger inside `negamax` |
| `src/uci.rs` | Options `CutModel`, `CutThreshold`, `ReduceThreshold` |
| `src/datagen.rs` | Self-play data generation, data file format |
| `src/train.rs` | Logistic regression with Adam, calibration report |
| `src/treebench.rs` | Held-out positions, reference moves, tree size and agreement, threshold grid |
| `src/main.rs` | Subcommands `bench`, `datagen`, `train`, `treebench` |
| `src/lib.rs` | Declares the four new modules |
| `tests/cut.rs`, `tests/learned_cut.rs`, `tests/datagen.rs`, `tests/train.rs`, `tests/treebench.rs` | New integration tests |
| `tests/uci.rs` | Extended |
| `docs/design/2026-12-08-piece-2b-learned-cut.md` | "Measured results", filled in by Tasks 7–10 |

---

### Task 1: The cut model

**Files:**
- Create: `src/cut.rs`
- Modify: `src/lib.rs`
- Test: `tests/cut.rs`

**Interfaces:**
- Consumes: nothing from earlier tasks.
- Produces:
  - `luft::cut::{N_FEATURES, FEATURE_NAMES, Features, NodeInfo, features, CutModel}`
  - `pub const N_FEATURES: usize = 16;` and `pub type Features = [f32; N_FEATURES];`
  - `pub struct NodeInfo { depth: i32, beta: i32, static_eval: i32, eval_two_plies_ago: Option<i32>, parent_eval: Option<i32>, move_number: u32, capture: bool, promotion: bool, killer: bool, history: i32, tt: Option<(i32, i32, bool, bool)>, non_pawn_material: bool, phase: i32 }` (all fields `pub`; derives `Clone, Copy, Debug, Default`)
  - `pub fn features(n: &NodeInfo) -> Features`
  - `pub struct CutModel { pub mean: Features, pub std: Features, pub weights: Features, pub bias: f32 }` (derives `Clone, Debug, PartialEq`) with `predict(&self, &Features) -> f32`, `to_text(&self) -> String`, `from_text(&str) -> Result<CutModel, String>`

- [ ] **Step 1: Write the failing test**

Create `tests/cut.rs`:

```rust
use luft::cut::{features, CutModel, NodeInfo, FEATURE_NAMES, N_FEATURES};

fn model() -> CutModel {
    let mut m = CutModel { mean: [0.0; N_FEATURES], std: [1.0; N_FEATURES], weights: [0.0; N_FEATURES], bias: 0.25 };
    for i in 0..N_FEATURES {
        m.mean[i] = i as f32 * 0.5 - 3.0;
        m.std[i] = 1.0 + i as f32 / 7.0;
        m.weights[i] = (i as f32 - 8.0) / 3.0;
    }
    m
}

#[test]
fn feature_names_match_the_count() {
    assert_eq!(FEATURE_NAMES.len(), N_FEATURES);
}

#[test]
fn features_of_a_node() {
    let node = NodeInfo {
        depth: 5,
        beta: 50,
        static_eval: 170,
        eval_two_plies_ago: Some(100),
        parent_eval: Some(-200),
        move_number: 3,
        capture: true,
        promotion: false,
        killer: true,
        history: 99,
        tt: Some((80, 7, true, false)),
        non_pawn_material: true,
        phase: 12,
    };
    let x = features(&node);
    let expected = [
        5.0,           // depth
        1.2,           // (170 - 50) / 100
        1.0,           // improving: 170 > 100
        0.3,           // swing: (-170 - -200) / 100
        4f32.ln(),     // ln(1 + 3)
        1.0,           // capture
        0.0,           // promotion
        1.0,           // killer
        100f32.ln(),   // ln(1 + 99)
        1.0,           // tt hit
        1.0,           // lower bound 80 >= beta 50
        0.0,           // not an upper bound
        0.3,           // (80 - 50) / 100
        2.0,           // 7 - 5
        1.0,           // non-pawn material
        0.5,           // 12 / 24
    ];
    for i in 0..N_FEATURES {
        assert!((x[i] - expected[i]).abs() < 1e-5, "{}: {} vs {}", FEATURE_NAMES[i], x[i], expected[i]);
    }
}

#[test]
fn features_clamp_and_default() {
    let node = NodeInfo { depth: 3, beta: -5000, static_eval: 4000, ..NodeInfo::default() };
    let x = features(&node);
    assert_eq!(x[1], 10.0, "eval - beta clamps at 10 pawns");
    assert_eq!(x[2], 0.0, "no eval two plies ago: not improving");
    assert_eq!(x[3], 0.0, "no parent eval: no swing");
    assert_eq!(&x[9..14], &[0.0; 5], "no hash entry: hash features are zero");
}

#[test]
fn predict_is_the_logistic_of_the_standardised_sum() {
    let m = model();
    let x: [f32; N_FEATURES] = std::array::from_fn(|i| i as f32 * 0.3);
    let mut z = m.bias;
    for i in 0..N_FEATURES {
        z += m.weights[i] * (x[i] - m.mean[i]) / m.std[i];
    }
    let p = m.predict(&x);
    assert!((p - 1.0 / (1.0 + (-z).exp())).abs() < 1e-6);
    let flat = CutModel { weights: [0.0; N_FEATURES], bias: 0.0, ..m };
    assert_eq!(flat.predict(&x), 0.5);
}

#[test]
fn model_text_round_trips() {
    let m = model();
    let text = m.to_text();
    assert!(text.starts_with("luft-cut-model 1 depth,eval_minus_beta,"));
    assert_eq!(CutModel::from_text(&text), Ok(m));
}

#[test]
fn bad_model_text_is_rejected() {
    let text = model().to_text();
    assert!(CutModel::from_text("").is_err());
    assert!(CutModel::from_text(&text.replace("luft-cut-model 1", "luft-cut-model 2")).is_err());
    assert!(CutModel::from_text(&text.replace("bias ", "offset ")).is_err());
    let short: Vec<&str> = text.lines().take(4).collect();
    assert!(CutModel::from_text(&short.join("\n")).is_err(), "missing bias line");
    let mut zero_std = model();
    zero_std.std[3] = 0.0;
    assert!(CutModel::from_text(&zero_std.to_text()).is_err(), "zero std");
    let extra = text.replacen("weights ", "weights 1.0 ", 1);
    assert!(CutModel::from_text(&extra).is_err(), "17 weights");
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test cut`
Expect: a compile error, `could not find cut in luft` (or `unresolved import luft::cut`).

- [ ] **Step 3: Implement**

Create `src/cut.rs`:

```rust
//! The learned cut: a logistic model that estimates, at a search node, the
//! probability that the node fails high (scores at least beta). The search
//! uses it in place of null-move pruning, futility pruning and late-move
//! reductions (piece 2b).

/// Number of features per node.
pub const N_FEATURES: usize = 16;

/// Short names, in feature order, used in reports and the model file.
pub const FEATURE_NAMES: [&str; N_FEATURES] = [
    "depth",
    "eval_minus_beta",
    "improving",
    "eval_swing",
    "move_number",
    "capture",
    "promotion",
    "killer",
    "history",
    "tt_hit",
    "tt_lower_above_beta",
    "tt_upper_below_beta",
    "tt_score_minus_beta",
    "tt_depth_minus_depth",
    "non_pawn_material",
    "phase",
];

pub type Features = [f32; N_FEATURES];

/// What the search knows about a node when it decides whether to cut it.
/// Scores are centipawns from the point of view of the side to move.
#[derive(Clone, Copy, Debug, Default)]
pub struct NodeInfo {
    pub depth: i32,
    pub beta: i32,
    pub static_eval: i32,
    /// Static evaluation two plies earlier, same side to move, if known.
    pub eval_two_plies_ago: Option<i32>,
    /// Static evaluation at the parent, from the parent's point of view, if known.
    pub parent_eval: Option<i32>,
    /// 1-based position of the move that led here in the parent's move order.
    pub move_number: u32,
    pub capture: bool,
    pub promotion: bool,
    pub killer: bool,
    /// The parent's history score for the move that led here.
    pub history: i32,
    /// Hash table entry: (score, depth, is lower bound, is upper bound).
    pub tt: Option<(i32, i32, bool, bool)>,
    pub non_pawn_material: bool,
    /// 0 (bare kings) to 24 (full board).
    pub phase: i32,
}

fn pawns(cp: i32) -> f32 {
    cp.clamp(-1000, 1000) as f32 / 100.0
}

fn flag(b: bool) -> f32 {
    if b { 1.0 } else { 0.0 }
}

/// Turns a node into the model's inputs. Each value is scaled to roughly -10..10.
pub fn features(n: &NodeInfo) -> Features {
    let improving = n.eval_two_plies_ago.is_some_and(|e| n.static_eval > e);
    // How much the parent's move gained, from the parent's point of view.
    let swing = n.parent_eval.map_or(0.0, |p| pawns(-n.static_eval - p));
    let (tt_hit, lower_above, upper_below, tt_score, tt_depth) = match n.tt {
        Some((score, depth, lower, upper)) => (
            1.0,
            flag(lower && score >= n.beta),
            flag(upper && score < n.beta),
            pawns(score - n.beta),
            (depth - n.depth).clamp(-10, 10) as f32,
        ),
        None => (0.0, 0.0, 0.0, 0.0, 0.0),
    };
    [
        n.depth.min(30) as f32,
        pawns(n.static_eval - n.beta),
        flag(improving),
        swing,
        (1.0 + n.move_number as f32).ln(),
        flag(n.capture),
        flag(n.promotion),
        flag(n.killer),
        (1.0 + n.history.max(0) as f32).ln(),
        tt_hit,
        lower_above,
        upper_below,
        tt_score,
        tt_depth,
        flag(n.non_pawn_material),
        n.phase.clamp(0, 24) as f32 / 24.0,
    ]
}

/// A trained logistic model: p = sigmoid(bias + sum(weight * (x - mean) / std)).
#[derive(Clone, Debug, PartialEq)]
pub struct CutModel {
    pub mean: Features,
    pub std: Features,
    pub weights: Features,
    pub bias: f32,
}

fn sigmoid(z: f32) -> f32 {
    1.0 / (1.0 + (-z).exp())
}

impl CutModel {
    /// Probability that the node described by `x` fails high.
    pub fn predict(&self, x: &Features) -> f32 {
        let mut z = self.bias;
        for i in 0..N_FEATURES {
            z += self.weights[i] * (x[i] - self.mean[i]) / self.std[i];
        }
        sigmoid(z)
    }

    /// The model as text: a header line, then one line each for mean, std, weights and bias.
    pub fn to_text(&self) -> String {
        let row = |name: &str, v: &[f32]| {
            let values: Vec<String> = v.iter().map(|x| format!("{x:e}")).collect();
            format!("{name} {}\n", values.join(" "))
        };
        let mut s = format!("luft-cut-model 1 {}\n", FEATURE_NAMES.join(","));
        s += &row("mean", &self.mean);
        s += &row("std", &self.std);
        s += &row("weights", &self.weights);
        s += &row("bias", &[self.bias]);
        s
    }

    pub fn from_text(text: &str) -> Result<CutModel, String> {
        let mut lines = text.lines();
        let header = lines.next().ok_or("empty model file")?;
        let expected = format!("luft-cut-model 1 {}", FEATURE_NAMES.join(","));
        if header.trim() != expected {
            return Err(format!("model header does not match this build: '{header}'"));
        }
        let mut read = |name: &str, len: usize| -> Result<Vec<f32>, String> {
            let line = lines.next().ok_or(format!("missing '{name}' line"))?;
            let mut parts = line.split_whitespace();
            if parts.next() != Some(name) {
                return Err(format!("expected '{name}' line, got '{line}'"));
            }
            let values: Vec<f32> = parts.map(|p| p.parse().map_err(|_| format!("bad number '{p}'"))).collect::<Result<_, _>>()?;
            if values.len() != len {
                return Err(format!("'{name}' needs {len} values, got {}", values.len()));
            }
            Ok(values)
        };
        let to_array = |v: Vec<f32>| -> Features { v.try_into().expect("length checked") };
        let mean = to_array(read("mean", N_FEATURES)?);
        let std = to_array(read("std", N_FEATURES)?);
        let weights = to_array(read("weights", N_FEATURES)?);
        let bias = read("bias", 1)?[0];
        if std.iter().any(|&s| s <= 0.0 || !s.is_finite()) {
            return Err("every std must be positive".to_string());
        }
        Ok(CutModel { mean, std, weights, bias })
    }
}
```

In `src/lib.rs`, add `pub mod cut;` after `pub mod bitboard;`.

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test cut`
Expect: `6 passed`.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src/cut.rs src/lib.rs tests/cut.rs
```

```powershell
git commit -m "feat(cut): add the learned cut's features and logistic model"
```

---

### Task 2: The cut and the node logger in the search

**Files:**
- Modify: `src/search.rs`
- Test: `tests/learned_cut.rs`

**Interfaces:**
- Consumes: from Task 1, `luft::cut::{features, CutModel, Features, NodeInfo}`.
- Produces:
  - `luft::search::LearnedCut { pub model: CutModel, pub cut: f32, pub reduce: f32 }` (derives `Clone, Debug`). `cut` and `reduce` are probabilities.
  - `luft::search::NodeLog { pub keep_one_in: u32, pub rows: Vec<(Features, bool)>, .. }` with `NodeLog::new(keep_one_in: u32) -> NodeLog`. It keeps the `keep_one_in`-th, `2 × keep_one_in`-th, … eligible node to finish.
  - `Engine` gains `pub learned_cut: Option<LearnedCut>` and `pub log: Option<NodeLog>`, both `None` from `Engine::new`. `Engine::clear` leaves them alone.

- [ ] **Step 1: Write the failing test**

Create `tests/learned_cut.rs`:

```rust
use std::sync::atomic::AtomicBool;

use luft::cut::{CutModel, N_FEATURES};
use luft::movegen::legal_moves;
use luft::position::Position;
use luft::search::{Engine, LearnedCut, Limits, NodeLog, Options, SearchResult, MATE};

const MIDDLEGAME: &str = "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";

fn rules_off() -> Options {
    Options { null_move: false, futility: false, lmr: false, ..Options::default() }
}

/// A model that predicts sigmoid(bias) everywhere.
fn constant(bias: f32) -> CutModel {
    CutModel { mean: [0.0; N_FEATURES], std: [1.0; N_FEATURES], weights: [0.0; N_FEATURES], bias }
}

fn search(engine: &mut Engine, fen: &str, depth: u32) -> SearchResult {
    let pos = Position::from_fen(fen).unwrap();
    let limits = Limits { depth: Some(depth), ..Limits::default() };
    engine.search(&pos, &[], &limits, &AtomicBool::new(false), &mut |_| {})
}

fn engine(cut: Option<LearnedCut>) -> Engine {
    let mut e = Engine::new(16);
    e.options = rules_off();
    e.learned_cut = cut;
    e
}

#[test]
fn logging_does_not_change_the_search() {
    let plain = search(&mut engine(None), MIDDLEGAME, 6);
    let mut logged = engine(None);
    logged.log = Some(NodeLog::new(1));
    let with_log = search(&mut logged, MIDDLEGAME, 6);
    assert_eq!((plain.best, plain.score, plain.nodes), (with_log.best, with_log.score, with_log.nodes));
    let rows = logged.log.unwrap().rows;
    assert!(rows.len() > 1000, "only {} rows", rows.len());
    assert!(rows.iter().any(|r| r.1) && rows.iter().any(|r| !r.1), "both labels occur");
    assert!(rows.iter().all(|r| r.0[0] >= 1.0), "only nodes with depth left are logged");
}

#[test]
fn node_log_keeps_one_in_n() {
    let mut every = engine(None);
    every.log = Some(NodeLog::new(1));
    search(&mut every, MIDDLEGAME, 5);
    let mut tenth = engine(None);
    tenth.log = Some(NodeLog::new(10));
    search(&mut tenth, MIDDLEGAME, 5);
    let (all, kept) = (every.log.unwrap().rows, tenth.log.unwrap().rows);
    assert_eq!(kept.len(), all.len() / 10);
    assert_eq!(kept[0], all[9]);
}

#[test]
fn a_model_that_never_fires_changes_nothing() {
    let plain = search(&mut engine(None), MIDDLEGAME, 6);
    let never = LearnedCut { model: constant(-50.0), cut: 0.99, reduce: 0.9 };
    let with_model = search(&mut engine(Some(never)), MIDDLEGAME, 6);
    assert_eq!((plain.best, plain.score, plain.nodes), (with_model.best, with_model.score, with_model.nodes));
}

#[test]
fn cutting_and_reducing_save_nodes_and_keep_the_move_legal() {
    let pos = Position::from_fen(MIDDLEGAME).unwrap();
    let plain = search(&mut engine(None), MIDDLEGAME, 6);
    // p = sigmoid(3) = 0.953: cut at 0.9 prunes, at 0.99 only reduces.
    let cut = LearnedCut { model: constant(3.0), cut: 0.9, reduce: 0.5 };
    let reduce = LearnedCut { model: constant(3.0), cut: 0.99, reduce: 0.5 };
    let cut_result = search(&mut engine(Some(cut)), MIDDLEGAME, 6);
    let reduce_result = search(&mut engine(Some(reduce)), MIDDLEGAME, 6);
    assert!(cut_result.nodes < reduce_result.nodes, "{} vs {}", cut_result.nodes, reduce_result.nodes);
    assert!(reduce_result.nodes < plain.nodes, "{} vs {}", reduce_result.nodes, plain.nodes);
    for r in [cut_result, reduce_result] {
        assert!(legal_moves(&pos).iter().any(|&m| m == r.best));
    }
}

#[test]
fn nodes_in_check_are_never_cut_so_mates_are_still_found() {
    // The model would cut every node it is asked about. The mated position is
    // in check, so the model is not asked there and the back-rank mate is found.
    let always = LearnedCut { model: constant(50.0), cut: 0.5, reduce: 0.5 };
    let mate_in_one = search(&mut engine(Some(always)), "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", 4);
    assert_eq!(mate_in_one.best.to_uci(), "a1a8");
    assert_eq!(mate_in_one.score, MATE - 1);
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test learned_cut`
Expect: a compile error, `unresolved imports luft::search::LearnedCut, luft::search::NodeLog`.

- [ ] **Step 3: Implement**

Make these edits to `src/search.rs`, in order. Each "Find" text occurs exactly once.

#### Edit: `src/search.rs`

Find:

```rust
use crate::eval::{evaluate, pawn_hash};
```

Replace with:

```rust
use crate::cut::{features, CutModel, Features, NodeInfo};
use crate::eval::{evaluate, pawn_hash};
```

#### Edit: `src/search.rs`

Find:

```rust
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
```

Replace with:

```rust
/// The learned cut and its two thresholds, as probabilities of failing high.
/// At or above `cut` a node returns beta at once; at or above `reduce` it is
/// first searched shallower.
#[derive(Clone, Debug)]
pub struct LearnedCut {
    pub model: CutModel,
    pub cut: f32,
    pub reduce: f32,
}

/// Collects (features, failed high) for nodes the search finishes, keeping
/// one in `keep_one_in`. Used to make training data.
pub struct NodeLog {
    pub keep_one_in: u32,
    pub rows: Vec<(Features, bool)>,
    seen: u32,
}

impl NodeLog {
    pub fn new(keep_one_in: u32) -> NodeLog {
        NodeLog { keep_one_in: keep_one_in.max(1), rows: Vec::new(), seen: 0 }
    }

    fn record(&mut self, x: Features, failed_high: bool) {
        self.seen += 1;
        if self.seen.is_multiple_of(self.keep_one_in) {
            self.rows.push((x, failed_high));
        }
    }
}

/// State that lasts between searches: the transposition table, correction
/// history, the rule switches, and the learned cut and node log when in use.
pub struct Engine {
    pub tt: Tt,
    pub options: Options,
    pub learned_cut: Option<LearnedCut>,
    pub log: Option<NodeLog>,
    corr: Vec<[i32; CORR_SIZE]>,
}

impl Engine {
    pub fn new(hash_mb: usize) -> Engine {
        Engine {
            tt: Tt::new(hash_mb),
            options: Options::default(),
            learned_cut: None,
            log: None,
            corr: vec![[0; CORR_SIZE]; 2],
        }
    }
```

#### Edit: `src/search.rs`

Find:

```rust
            lmr: lmr_table(),
        };
```

Replace with:

```rust
            lmr: lmr_table(),
            cut: self.learned_cut.as_ref(),
            log: self.log.as_mut(),
            came: [Came::default(); MAX_PLY],
            evals: [None; MAX_PLY],
            skip_cut_at: None,
        };
```

#### Edit: `src/search.rs`

Find:

```rust
/// Converts a mate score relative to the root into one relative to this node, for storing.
```

Replace with:

```rust
/// Game phase: 24 with all pieces on the board, 0 with only kings and pawns.
fn phase(pos: &Position) -> i32 {
    let count = |kind| (pos.pieces(Color::White, kind) | pos.pieces(Color::Black, kind)).count_ones() as i32;
    count(PieceType::Knight) + count(PieceType::Bishop) + 2 * count(PieceType::Rook) + 4 * count(PieceType::Queen)
}

/// How the search reached a node: facts about the parent's move, for the learned cut.
#[derive(Clone, Copy, Default)]
struct Came {
    move_number: u32,
    capture: bool,
    promotion: bool,
    killer: bool,
    history: i32,
}

/// Converts a mate score relative to the root into one relative to this node, for storing.
```

#### Edit: `src/search.rs`

Find:

```rust
    lmr: Vec<[i32; 64]>,
}
```

Replace with:

```rust
    lmr: Vec<[i32; 64]>,
    cut: Option<&'a LearnedCut>,
    log: Option<&'a mut NodeLog>,
    /// `came[ply]`: how the node at `ply` was reached.
    came: [Came; MAX_PLY],
    /// `evals[ply]`: static evaluation at `ply`, `None` when in check.
    evals: [Option<i32>; MAX_PLY],
    /// Set while a node re-searches itself shallower, so the cut is not applied twice.
    skip_cut_at: Option<usize>,
}
```

#### Edit: `src/search.rs`

Find:

```rust
        let mut tt_move = Move::NULL;
        if let Some(entry) = self.tt.probe(pos.hash()) {
            tt_move = entry.mv;
            let score = score_from_tt(entry.score as i32, ply);
```

Replace with:

```rust
        let mut tt_move = Move::NULL;
        let mut tt_info = None;
        if let Some(entry) = self.tt.probe(pos.hash()) {
            tt_move = entry.mv;
            let score = score_from_tt(entry.score as i32, ply);
            tt_info = Some((score, entry.depth as i32, entry.bound == Bound::Lower, entry.bound == Bound::Upper));
```

#### Edit: `src/search.rs`

Find:

```rust
        let static_eval = if in_check { -INF } else { self.static_eval(pos) };
```

Replace with:

```rust
        let static_eval = if in_check { -INF } else { self.static_eval(pos) };
        self.evals[ply] = (!in_check).then_some(static_eval);

        // Learned cut and node logging: non-PV nodes below the root, not in check, outside mate scores.
        let mut logged_features = None;
        if (self.cut.is_some() || self.log.is_some()) && ply > 0 && !pv_node && !in_check && beta.abs() < MATE_BOUND {
            let came = self.came[ply];
            let x = features(&NodeInfo {
                depth,
                beta,
                static_eval,
                eval_two_plies_ago: if ply >= 2 { self.evals[ply - 2] } else { None },
                parent_eval: self.evals[ply - 1],
                move_number: came.move_number,
                capture: came.capture,
                promotion: came.promotion,
                killer: came.killer,
                history: came.history,
                tt: tt_info,
                non_pawn_material: has_non_pawn_material(pos, pos.side()),
                phase: phase(pos),
            });
            if let Some(cut) = self.cut {
                if self.skip_cut_at != Some(ply) {
                    let p = cut.model.predict(&x);
                    if p >= cut.cut {
                        return beta;
                    }
                    if p >= cut.reduce && depth >= 2 {
                        self.skip_cut_at = Some(ply);
                        let score = self.negamax(pos, depth - (depth / 3).max(1), alpha, beta, ply, allow_null);
                        self.skip_cut_at = None;
                        if self.aborted {
                            return 0;
                        }
                        if score >= beta {
                            return score;
                        }
                    }
                }
            }
            if self.log.is_some() {
                logged_features = Some(x);
            }
        }
```

#### Edit: `src/search.rs`

Find:

```rust
            let r = 3 + depth / 6;
```

Replace with:

```rust
            let r = 3 + depth / 6;
            self.came[ply + 1] = Came::default();
```

#### Edit: `src/search.rs`

Find:

```rust
            self.stack.push(pos.hash());
            let new_depth = depth - 1;
```

Replace with:

```rust
            self.came[ply + 1] = Came {
                move_number: legal as u32,
                capture: is_capture(pos, m),
                promotion: matches!(m.kind(), MoveKind::Promotion(_)),
                killer: m == self.killers[ply][0] || m == self.killers[ply][1],
                history: self.history[us.idx()][m.from().idx()][m.to().idx()],
            };
            self.stack.push(pos.hash());
            let new_depth = depth - 1;
```

#### Edit: `src/search.rs`

Find:

```rust
        self.tt.store(pos.hash(), best_move, score_to_tt(best_score, ply), depth, bound);
```

Replace with:

```rust
        if let (Some(x), Some(log)) = (logged_features, self.log.as_deref_mut()) {
            log.record(x, best_score >= beta);
        }

        self.tt.store(pos.hash(), best_move, score_to_tt(best_score, ply), depth, bound);
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test learned_cut`
Expect: `5 passed`.

Run: `cargo test --test search`
Expect: `12 passed`. The search without a model is unchanged.

- [ ] **Step 5: Confirm the check test can fail**

In `src/search.rs`, in the condition `if (self.cut.is_some() || self.log.is_some()) && ply > 0 && !pv_node && !in_check && beta.abs() < MATE_BOUND {`, delete `&& !in_check`.

Run: `cargo test --test learned_cut`
Expect: FAIL in `nodes_in_check_are_never_cut_so_mates_are_still_found`. The mated position is cut instead of scored as mate.

Put `&& !in_check` back and run the test again. Expect `5 passed`.

The `!pv_node` guard has no test that can fail. Along the leftmost path of the tree the window is (−INF, INF), so the mate-score guard already skips those nodes. Elsewhere, with a model that cuts everything, the null-window searches are cut before any PV re-search happens. Keep the guard: it is what the design specifies, and it matters for a real model.

- [ ] **Step 6: Run everything**

Run: `cargo test`
Expect: every file reports `ok`; 91 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

Run: `cargo build --release` and then `.\target\release\luft.exe bench`
Expect: `3019947 nodes`.

- [ ] **Step 7: Commit**

```powershell
git add src/search.rs tests/learned_cut.rs
```

```powershell
git commit -m "feat(search): add the learned cut and the node logger"
```

---

### Task 3: UCI options for the model

**Files:**
- Modify: `src/uci.rs`
- Test: `tests/uci.rs`

**Interfaces:**
- Consumes: from Task 1, `luft::cut::CutModel::from_text`; from Task 2, `luft::search::LearnedCut` and `Engine::learned_cut`.
- Produces:
  - `option name CutModel type string default <empty>`: a path to a model file. An empty value or `<empty>` unloads the model. A file that cannot be read or parsed prints `info string CutModel not loaded: <reason>` and leaves no model loaded.
  - `option name CutThreshold type spin default 990 min 0 max 1000` and `option name ReduceThreshold type spin default 900 min 0 max 1000`, in per mille.
  - The model survives a `Hash` change.

- [ ] **Step 1: Write the failing test**

In `tests/uci.rs`, in `uci_lists_the_options`, add three entries after `"Random type check",`:

```rust
        "CutModel type string",
        "CutThreshold type spin default 990 min 0 max 1000",
        "ReduceThreshold type spin default 900 min 0 max 1000",
```

At the end of `tests/uci.rs`, add:

```rust
/// Nodes reported on the last `info depth` line.
fn last_nodes(out: &str) -> u64 {
    let line = out.lines().rfind(|l| l.starts_with("info depth")).expect("no info line");
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words.iter().position(|&w| w == "nodes").unwrap();
    words[at + 1].parse().unwrap()
}

#[test]
fn cut_model_option_loads_a_model_or_says_why_not() {
    // A model that predicts a fail high everywhere: with it, every node it is
    // asked about is cut, so the search visits fewer nodes.
    let path = std::env::temp_dir().join(format!("luft-uci-cut-{}.txt", std::process::id()));
    let model = luft::cut::CutModel {
        mean: [0.0; luft::cut::N_FEATURES],
        std: [1.0; luft::cut::N_FEATURES],
        weights: [0.0; luft::cut::N_FEATURES],
        bias: 50.0,
    };
    std::fs::write(&path, model.to_text()).unwrap();
    let rules_off = "setoption name NullMove value false\nsetoption name Futility value false\nsetoption name Lmr value false\n";
    let load = format!("setoption name CutModel value {}\n", path.display());

    let plain = session(&format!("{rules_off}go depth 5\n"));
    let with_model = session(&format!("{rules_off}{load}go depth 5\n"));
    let after_hash = session(&format!("{rules_off}{load}setoption name Hash value 8\ngo depth 5\n"));
    let unloaded = session(&format!("{rules_off}{load}setoption name CutModel value <empty>\ngo depth 5\n"));
    assert!(!with_model.contains("not loaded"), "{with_model}");
    assert!(last_nodes(&with_model) < last_nodes(&plain), "{with_model}");
    assert_eq!(last_nodes(&after_hash), last_nodes(&with_model), "Hash keeps the model");
    assert_eq!(last_nodes(&unloaded), last_nodes(&plain), "<empty> unloads it");

    let bad = session("setoption name CutModel value does-not-exist.txt\ngo depth 2\n");
    assert!(bad.contains("info string CutModel not loaded"), "{bad}");
    bestmove(&bad);
    std::fs::remove_file(path).unwrap();
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test uci`
Expect: 2 failures:
- `uci_lists_the_options`: `CutModel type string missing`
- `cut_model_option_loads_a_model_or_says_why_not`: the node counts are equal, because the option is ignored.

- [ ] **Step 3: Implement**

Make these edits to `src/uci.rs`, in order.

#### Edit: `src/uci.rs`

Find:

```rust
use crate::movegen::{legal_moves, parse_uci_move};
```

Replace with:

```rust
use crate::cut::CutModel;
use crate::movegen::{legal_moves, parse_uci_move};
```

#### Edit: `src/uci.rs`

Find:

```rust
use crate::search::{self, Engine, Info, Limits, MATE, MATE_BOUND};
```

Replace with:

```rust
use crate::search::{self, Engine, Info, LearnedCut, Limits, MATE, MATE_BOUND};
```

#### Edit: `src/uci.rs`

Find:

```rust
const MAX_HASH_MB: usize = 4096;
```

Replace with:

```rust
const MAX_HASH_MB: usize = 4096;
/// Default probabilities, in per mille, at which the learned cut prunes a node
/// or searches it reduced first.
const DEFAULT_CUT_PM: u32 = 990;
const DEFAULT_REDUCE_PM: u32 = 900;
```

#### Edit: `src/uci.rs`

Find:

```rust
    random: bool,
}
```

Replace with:

```rust
    random: bool,
    /// The learned cut model loaded with `CutModel`, and its thresholds in per mille.
    cut_model: Option<CutModel>,
    cut_pm: u32,
    reduce_pm: u32,
}
```

#### Edit: `src/uci.rs`

Find:

```rust
                    let mut engine = Engine::new(mb.clamp(1, MAX_HASH_MB));
                    engine.options = options;
                    self.engine = Some(engine);
                }
            }
```

Replace with:

```rust
                    let mut engine = Engine::new(mb.clamp(1, MAX_HASH_MB));
                    engine.options = options;
                    self.engine = Some(engine);
                    self.apply_cut();
                }
            }
            "cutmodel" => {
                self.cut_model = None;
                let path = value.trim();
                if !path.is_empty() && path != "<empty>" {
                    match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| CutModel::from_text(&t)) {
                        Ok(model) => self.cut_model = Some(model),
                        Err(e) => {
                            let _ = say(&self.out, &format!("info string CutModel not loaded: {e}"));
                        }
                    }
                }
                self.apply_cut();
            }
            "cutthreshold" => {
                if let Ok(pm) = value.parse::<u32>() {
                    self.cut_pm = pm.min(1000);
                    self.apply_cut();
                }
            }
            "reducethreshold" => {
                if let Ok(pm) = value.parse::<u32>() {
                    self.reduce_pm = pm.min(1000);
                    self.apply_cut();
                }
            }
```

#### Edit: `src/uci.rs`

Find:

```rust
    fn go(&mut self, tokens: &[&str]) -> io::Result<()> {
```

Replace with:

```rust
    /// Hands the engine the learned cut as the options now describe it.
    fn apply_cut(&mut self) {
        let cut = self.cut_model.clone().map(|model| LearnedCut {
            model,
            cut: self.cut_pm as f32 / 1000.0,
            reduce: self.reduce_pm as f32 / 1000.0,
        });
        self.engine().learned_cut = cut;
    }

    fn go(&mut self, tokens: &[&str]) -> io::Result<()> {
```

#### Edit: `src/uci.rs`

Find:

```rust
                    "option name Random type check default false",
```

Replace with:

```rust
                    "option name Random type check default false",
                    "option name CutModel type string default <empty>",
                    &format!("option name CutThreshold type spin default {DEFAULT_CUT_PM} min 0 max 1000"),
                    &format!("option name ReduceThreshold type spin default {DEFAULT_REDUCE_PM} min 0 max 1000"),
```

#### Edit: `src/uci.rs`

Find:

```rust
        random: false,
    };
```

Replace with:

```rust
        random: false,
        cut_model: None,
        cut_pm: DEFAULT_CUT_PM,
        reduce_pm: DEFAULT_REDUCE_PM,
    };
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test uci`
Expect: `19 passed`.

- [ ] **Step 5: Confirm the Hash check can fail**

In `src/uci.rs`, in the `"hash"` arm, delete the line `self.apply_cut();`.

Run: `cargo test --test uci cut_model`
Expect: FAIL, `Hash keeps the model`.

Put the line back and run the test again. Expect it to pass. If it still fails, cargo did not rebuild: run `(Get-Item src/uci.rs).LastWriteTime = Get-Date` and test again.

- [ ] **Step 6: Run everything**

Run: `cargo test`
Expect: 92 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 7: Commit**

```powershell
git add src/uci.rs tests/uci.rs
```

```powershell
git commit -m "feat(uci): add CutModel, CutThreshold and ReduceThreshold options"
```

---

### Task 4: Training data from self-play

**Files:**
- Create: `src/datagen.rs`
- Modify: `src/lib.rs`
- Test: `tests/datagen.rs`

**Interfaces:**
- Consumes:
  - From Task 1: `luft::cut::{Features, N_FEATURES}`
  - From Task 2: `luft::search::{Engine, Limits, NodeLog, Options}` and `Engine::log`
  - From piece 1: `luft::movegen::legal_moves`, `Position::{startpos, make_move, hash, halfmove, to_fen}`
- Produces:
  - `luft::datagen::Row { pub game: u32, pub failed_high: bool, pub x: Features }` (derives `Clone, Copy, Debug, PartialEq`)
  - `luft::datagen::is_holdout(game: u32) -> bool`, true when `game % 10 == 0`
  - `luft::datagen::Config { pub rows: u64, pub threads: usize, pub depth: u32, pub keep_one_in: u32, pub random_plies: u32, pub seed: u64 }`
  - `luft::datagen::Summary { pub games: u32, pub rows: u64, pub failed_high: u64 }`
  - `luft::datagen::generate(cfg: &Config, out: &Path, on_progress: &(dyn Fn(&Summary) + Sync)) -> io::Result<Summary>`. It writes `out` and `<out>.fens`. Each thread finishes the game it is playing, so the row count overshoots `cfg.rows` by up to one game per thread.
  - `luft::datagen::read_rows(path: &Path) -> io::Result<Vec<Row>>`
  - The file format: the 8 bytes `LUFTCUT1`, a `u32` feature count, then rows of `u32` game, `u8` label and 16 `f32`, all little-endian. `<out>.fens` has lines `<game>;<fen>`.

- [ ] **Step 1: Write the failing test**

Create `tests/datagen.rs`:

```rust
use std::path::PathBuf;

use luft::datagen::{generate, is_holdout, read_rows, Config};
use luft::position::Position;

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("luft-datagen-{}-{name}", std::process::id()))
}

fn small(threads: usize) -> Config {
    Config { rows: 1, threads, depth: 3, keep_one_in: 20, random_plies: 8, seed: 7 }
}

#[test]
fn holdout_is_every_tenth_game() {
    let held: Vec<u32> = (0..35).filter(|&g| is_holdout(g)).collect();
    assert_eq!(held, vec![0, 10, 20, 30]);
}

#[test]
fn generates_readable_rows_and_sample_positions() {
    let path = temp("rows.bin");
    let summary = generate(&small(2), &path, &|_| {}).unwrap();
    let rows = read_rows(&path).unwrap();
    assert_eq!(rows.len() as u64, summary.rows);
    assert!(summary.rows > 0);
    assert!(summary.games >= 2, "each thread plays at least one game");
    assert_eq!(rows.iter().filter(|r| r.failed_high).count() as u64, summary.failed_high);
    assert!(rows.iter().all(|r| r.game < summary.games));
    assert!(rows.iter().all(|r| r.x.iter().all(|v| v.is_finite())));

    let fens = std::fs::read_to_string(format!("{}.fens", path.display())).unwrap();
    for line in fens.lines() {
        let (game, fen) = line.split_once(';').expect("game;fen");
        assert!(game.parse::<u32>().unwrap() < summary.games);
        Position::from_fen(fen).expect("sample FEN is valid");
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(format!("{}.fens", path.display())).unwrap();
}

#[test]
fn one_thread_is_deterministic() {
    let (a, b) = (temp("a.bin"), temp("b.bin"));
    generate(&small(1), &a, &|_| {}).unwrap();
    generate(&small(1), &b, &|_| {}).unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    for p in [a, b] {
        std::fs::remove_file(&p).unwrap();
        std::fs::remove_file(format!("{}.fens", p.display())).unwrap();
    }
}

#[test]
fn rejects_files_that_are_not_cut_data() {
    let path = temp("bad.bin");
    std::fs::write(&path, b"LUFTCUT1\x05\x00\x00\x00").unwrap();
    assert!(read_rows(&path).is_err(), "wrong feature count");
    std::fs::write(&path, b"NOTLUFT!\x10\x00\x00\x00").unwrap();
    assert!(read_rows(&path).is_err(), "wrong magic");
    std::fs::remove_file(&path).unwrap();
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test datagen`
Expect: a compile error, `could not find datagen in luft`.

- [ ] **Step 3: Implement**

Create `src/datagen.rs`:

```rust
//! Training data for the learned cut. Self-play games start from a few random
//! moves; every move is chosen by a fixed-depth search with null move,
//! futility and late-move reductions switched off, and the nodes that search
//! finishes are logged with whether they failed high.
//!
//! File format, little-endian: the 8 bytes `LUFTCUT1`, a `u32` feature count,
//! then rows of `u32` game number, `u8` label (1 = failed high) and the
//! features as `f32`. A text file next to it (`<data>.fens`) holds one line
//! `<game>;<fen>` per game, taken eight moves after the random opening.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

use crate::cut::{Features, N_FEATURES};
use crate::movegen::legal_moves;
use crate::position::Position;
use crate::search::{Engine, Limits, NodeLog, Options};

const MAGIC: &[u8; 8] = b"LUFTCUT1";

/// One logged node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub game: u32,
    pub failed_high: bool,
    pub x: Features,
}

/// Games whose number is a multiple of 10 are held out for testing.
pub fn is_holdout(game: u32) -> bool {
    game.is_multiple_of(10)
}

pub struct Config {
    /// Stop once at least this many rows are written.
    pub rows: u64,
    pub threads: usize,
    /// Depth of the search that picks each move and produces the labels.
    pub depth: u32,
    /// Keep one logged node in this many.
    pub keep_one_in: u32,
    /// Random moves played from the start position before logging begins.
    pub random_plies: u32,
    pub seed: u64,
}

pub struct Summary {
    pub games: u32,
    pub rows: u64,
    pub failed_high: u64,
}

fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn write_header(out: &mut impl Write) -> io::Result<()> {
    out.write_all(MAGIC)?;
    out.write_all(&(N_FEATURES as u32).to_le_bytes())
}

fn write_row(out: &mut impl Write, row: &Row) -> io::Result<()> {
    out.write_all(&row.game.to_le_bytes())?;
    out.write_all(&[row.failed_high as u8])?;
    for v in row.x {
        out.write_all(&v.to_le_bytes())?;
    }
    Ok(())
}

/// Reads every row of a data file.
pub fn read_rows(path: &Path) -> io::Result<Vec<Row>> {
    let mut input = BufReader::new(File::open(path)?);
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    if &header[..8] != MAGIC || u32::from_le_bytes(header[8..12].try_into().unwrap()) != N_FEATURES as u32 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Luft cut data file for this build"));
    }
    let mut rows = Vec::new();
    let mut buf = [0u8; 5 + 4 * N_FEATURES];
    loop {
        match input.read_exact(&mut buf) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        }
        let mut x = [0f32; N_FEATURES];
        for (i, v) in x.iter_mut().enumerate() {
            *v = f32::from_le_bytes(buf[5 + 4 * i..9 + 4 * i].try_into().unwrap());
        }
        rows.push(Row { game: u32::from_le_bytes(buf[..4].try_into().unwrap()), failed_high: buf[4] == 1, x });
    }
    Ok(rows)
}

/// Plays one game and returns its logged rows and its sample position.
fn play_game(game: u32, cfg: &Config, engine: &mut Engine) -> (Vec<Row>, Option<String>) {
    let mut rng = cfg.seed ^ (game as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut pos = Position::startpos();
    let mut history = Vec::new();
    for _ in 0..cfg.random_plies {
        let moves = legal_moves(&pos);
        if moves.is_empty() {
            return (Vec::new(), None);
        }
        let m = moves.as_slice()[(xorshift(&mut rng) % moves.len() as u64) as usize];
        history.push(pos.hash());
        pos = pos.make_move(m);
    }

    engine.clear();
    engine.options = Options { null_move: false, futility: false, lmr: false, ..Options::default() };
    let stop = AtomicBool::new(false);
    // Skip openings the random moves have already decided.
    let check = engine.search(&pos, &history, &Limits { depth: Some(4), ..Limits::default() }, &stop, &mut |_| {});
    if check.score.abs() > 300 {
        return (Vec::new(), None);
    }

    engine.log = Some(NodeLog::new(cfg.keep_one_in));
    let limits = Limits { depth: Some(cfg.depth), ..Limits::default() };
    let mut sample = None;
    for ply in 0..400 {
        if legal_moves(&pos).is_empty() || pos.halfmove() >= 100 || history.contains(&pos.hash()) {
            break;
        }
        if ply == 8 {
            sample = Some(pos.to_fen());
        }
        let result = engine.search(&pos, &history, &limits, &stop, &mut |_| {});
        if result.score.abs() >= 2000 {
            break;
        }
        history.push(pos.hash());
        pos = pos.make_move(result.best);
    }
    let log = engine.log.take().expect("log was set above");
    let rows = log.rows.into_iter().map(|(x, failed_high)| Row { game, failed_high, x }).collect();
    (rows, sample)
}

/// Generates data into `out` (and `<out>.fens`) until `cfg.rows` rows are written.
pub fn generate(cfg: &Config, out: &Path, on_progress: &(dyn Fn(&Summary) + Sync)) -> io::Result<Summary> {
    let mut data = BufWriter::new(File::create(out)?);
    write_header(&mut data)?;
    let fens_path = format!("{}.fens", out.display());
    let writer = Mutex::new((data, BufWriter::new(File::create(fens_path)?)));
    let next_game = AtomicU32::new(0);
    let rows_written = AtomicU64::new(0);
    let failed_high = AtomicU64::new(0);
    let games_done = AtomicU32::new(0);

    std::thread::scope(|scope| -> io::Result<()> {
        let workers: Vec<_> = (0..cfg.threads.max(1))
            .map(|_| {
                scope.spawn(|| -> io::Result<()> {
                    let mut engine = Engine::new(16);
                    while rows_written.load(Ordering::Relaxed) < cfg.rows {
                        let game = next_game.fetch_add(1, Ordering::Relaxed);
                        let (rows, sample) = play_game(game, cfg, &mut engine);
                        let mut files = writer.lock().expect("writer lock poisoned");
                        for row in &rows {
                            write_row(&mut files.0, row)?;
                        }
                        if let Some(fen) = sample {
                            writeln!(files.1, "{game};{fen}")?;
                        }
                        drop(files);
                        let fh = rows.iter().filter(|r| r.failed_high).count() as u64;
                        failed_high.fetch_add(fh, Ordering::Relaxed);
                        let total = rows_written.fetch_add(rows.len() as u64, Ordering::Relaxed) + rows.len() as u64;
                        let games = games_done.fetch_add(1, Ordering::Relaxed) + 1;
                        if games.is_multiple_of(50) {
                            on_progress(&Summary { games, rows: total, failed_high: failed_high.load(Ordering::Relaxed) });
                        }
                    }
                    Ok(())
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("datagen thread panicked")?;
        }
        Ok(())
    })?;

    let (mut data, mut fens) = writer.into_inner().expect("writer lock poisoned");
    data.flush()?;
    fens.flush()?;
    Ok(Summary {
        games: games_done.load(Ordering::Relaxed),
        rows: rows_written.load(Ordering::Relaxed),
        failed_high: failed_high.load(Ordering::Relaxed),
    })
}
```

In `src/lib.rs`, add `pub mod datagen;` after `pub mod cut;`.

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test datagen`
Expect: `4 passed`.

Run: `cargo test`
Expect: 96 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 5: Commit**

```powershell
git add src/datagen.rs src/lib.rs tests/datagen.rs
```

```powershell
git commit -m "feat(datagen): log search nodes from self-play as training data"
```

---

### Task 5: Training and calibration

**Files:**
- Create: `src/train.rs`
- Modify: `src/lib.rs`
- Test: `tests/train.rs`

**Interfaces:**
- Consumes:
  - From Task 1: `luft::cut::{CutModel, Features, FEATURE_NAMES, N_FEATURES}`
  - From Task 4: `luft::datagen::{is_holdout, Row}`
- Produces:
  - `luft::train::Config { pub epochs: u32, pub learning_rate: f32, pub batch: usize, pub seed: u64 }`, with `Default` = 10 epochs, rate 0.01, batch 256, seed 1
  - `luft::train::train(rows: &[Row], cfg: &Config) -> (CutModel, Calibration)`. It trains on games where `is_holdout` is false and reports on those where it is true, or on the training rows if no game is held out.
  - `luft::train::Calibration { pub rows: u64, pub base_rate: f64, pub log_loss: f64, pub base_log_loss: f64, pub brier: f64, pub buckets: Vec<Bucket> }`, with `report(&self) -> String`
  - `luft::train::Bucket { pub lo: f32, pub hi: f32, pub count: u64, pub mean_predicted: f64, pub observed: f64 }`, ten buckets of width 0.1
  - `luft::train::calibration(model: &CutModel, rows: &[&Row]) -> Calibration`
  - `luft::train::weights_report(model: &CutModel) -> String`: the bias line, then one line per feature, largest weight first

- [ ] **Step 1: Write the failing test**

Create `tests/train.rs`:

```rust
use luft::cut::{Features, N_FEATURES};
use luft::datagen::Row;
use luft::train::{calibration, train, weights_report, Config};

fn xorshift(state: &mut u64) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 40) as f32 / (1u64 << 24) as f32
}

fn truth(x: &Features) -> f32 {
    1.0 / (1.0 + (-(2.0 * x[0] - x[1] + 0.5)).exp())
}

/// Rows whose label is drawn from a known logistic model of the first two
/// features; the other features are constant. 100 rows per game.
fn synthetic(n: usize) -> Vec<Row> {
    let mut rng = 12345u64;
    (0..n)
        .map(|i| {
            let mut x = [0.0; N_FEATURES];
            x[0] = xorshift(&mut rng) * 4.0 - 2.0;
            x[1] = xorshift(&mut rng) * 4.0 - 2.0;
            let failed_high = xorshift(&mut rng) < truth(&x);
            Row { game: (i / 100) as u32, failed_high, x }
        })
        .collect()
}

#[test]
fn recovers_a_known_logistic_model() {
    let rows = synthetic(40_000);
    let (model, report) = train(&rows, &Config::default());
    for (a, b) in [(-1.5, 1.0), (0.0, 0.0), (1.0, -0.5), (0.3, 1.7)] {
        let mut x = [0.0; N_FEATURES];
        x[0] = a;
        x[1] = b;
        assert!((model.predict(&x) - truth(&x)).abs() < 0.05, "at ({a}, {b}): {} vs {}", model.predict(&x), truth(&x));
    }
    assert!(model.weights[2..].iter().all(|w| w.abs() < 0.05), "constant features get no weight");
    // The report is on the held-out tenth of the games.
    assert_eq!(report.rows, rows.iter().filter(|r| r.game % 10 == 0).count() as u64);
    assert!(report.log_loss < report.base_log_loss);
    assert!(weights_report(&model).lines().nth(1).unwrap().starts_with("depth"), "feature 0 has the largest weight");
}

#[test]
fn calibration_buckets_count_every_row() {
    let rows = synthetic(5_000);
    let (model, _) = train(&rows, &Config { epochs: 2, ..Config::default() });
    let all: Vec<&Row> = rows.iter().collect();
    let c = calibration(&model, &all);
    assert_eq!(c.buckets.iter().map(|b| b.count).sum::<u64>(), 5_000);
    assert!(c.buckets.iter().all(|b| b.count == 0 || (b.lo as f64..=b.hi as f64).contains(&b.mean_predicted)));
    assert!((c.base_rate - rows.iter().filter(|r| r.failed_high).count() as f64 / 5_000.0).abs() < 1e-12);
    assert!(c.report().contains("brier"));
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test train`
Expect: a compile error, `could not find train in luft`.

- [ ] **Step 3: Implement**

Create `src/train.rs`:

```rust
//! Fits the learned cut's logistic model to logged nodes, on the CPU, and
//! reports how well calibrated it is on games held out from training.

use crate::cut::{CutModel, Features, FEATURE_NAMES, N_FEATURES};
use crate::datagen::{is_holdout, Row};

pub struct Config {
    pub epochs: u32,
    pub learning_rate: f32,
    pub batch: usize,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config { epochs: 10, learning_rate: 0.01, batch: 256, seed: 1 }
    }
}

/// One calibration bucket: predictions in [lo, hi).
#[derive(Clone, Copy, Debug)]
pub struct Bucket {
    pub lo: f32,
    pub hi: f32,
    pub count: u64,
    pub mean_predicted: f64,
    pub observed: f64,
}

/// How well a model's probabilities match what happened.
#[derive(Clone, Debug)]
pub struct Calibration {
    pub rows: u64,
    /// Fraction of rows that failed high.
    pub base_rate: f64,
    pub log_loss: f64,
    /// Log loss of always predicting the base rate, for comparison.
    pub base_log_loss: f64,
    pub brier: f64,
    pub buckets: Vec<Bucket>,
}

pub fn calibration(model: &CutModel, rows: &[&Row]) -> Calibration {
    let n = rows.len().max(1) as f64;
    let base_rate = rows.iter().filter(|r| r.failed_high).count() as f64 / n;
    let clamp = |p: f64| p.clamp(1e-7, 1.0 - 1e-7);
    let mut log_loss = 0.0;
    let mut brier = 0.0;
    let mut buckets: Vec<Bucket> = (0..10)
        .map(|i| Bucket { lo: i as f32 / 10.0, hi: (i + 1) as f32 / 10.0, count: 0, mean_predicted: 0.0, observed: 0.0 })
        .collect();
    for r in rows {
        let p = model.predict(&r.x) as f64;
        let y = if r.failed_high { 1.0 } else { 0.0 };
        log_loss -= y * clamp(p).ln() + (1.0 - y) * (1.0 - clamp(p)).ln();
        brier += (p - y) * (p - y);
        let b = &mut buckets[((p * 10.0) as usize).min(9)];
        b.count += 1;
        b.mean_predicted += p;
        b.observed += y;
    }
    for b in &mut buckets {
        if b.count > 0 {
            b.mean_predicted /= b.count as f64;
            b.observed /= b.count as f64;
        }
    }
    let base = clamp(base_rate);
    let base_log_loss = -(base_rate * base.ln() + (1.0 - base_rate) * (1.0 - base).ln());
    Calibration { rows: rows.len() as u64, base_rate, log_loss: log_loss / n, base_log_loss, brier: brier / n, buckets }
}

impl Calibration {
    pub fn report(&self) -> String {
        let mut s = format!(
            "rows {}  base rate {:.4}  log loss {:.4} (base rate alone {:.4})  brier {:.4}\n",
            self.rows, self.base_rate, self.log_loss, self.base_log_loss, self.brier
        );
        s += "predicted      count  mean predicted  observed\n";
        for b in &self.buckets {
            s += &format!(
                "{:.1}-{:.1} {:>12}  {:>14.4}  {:>8.4}\n",
                b.lo, b.hi, b.count, b.mean_predicted, b.observed
            );
        }
        s
    }
}

fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Trains on the rows of games that are not held out, and reports calibration
/// on the held-out games.
pub fn train(rows: &[Row], cfg: &Config) -> (CutModel, Calibration) {
    let train: Vec<&Row> = rows.iter().filter(|r| !is_holdout(r.game)).collect();
    let test: Vec<&Row> = rows.iter().filter(|r| is_holdout(r.game)).collect();
    assert!(!train.is_empty(), "no training rows");

    // Standardise each feature with the training mean and spread.
    let n = train.len() as f64;
    let mut mean = [0f64; N_FEATURES];
    let mut var = [0f64; N_FEATURES];
    for r in &train {
        for i in 0..N_FEATURES {
            mean[i] += r.x[i] as f64 / n;
        }
    }
    for r in &train {
        for i in 0..N_FEATURES {
            var[i] += (r.x[i] as f64 - mean[i]).powi(2) / n;
        }
    }
    let mean: Features = mean.map(|m| m as f32);
    let std: Features = var.map(|v| if v > 1e-12 { v.sqrt() as f32 } else { 1.0 });

    // Mini-batch Adam on the logistic loss.
    let mut w = [0f32; N_FEATURES];
    let mut bias = 0f32;
    let (mut m_w, mut v_w) = ([0f32; N_FEATURES], [0f32; N_FEATURES]);
    let (mut m_b, mut v_b) = (0f32, 0f32);
    let (beta1, beta2, eps) = (0.9f32, 0.999f32, 1e-8f32);
    let mut order: Vec<usize> = (0..train.len()).collect();
    let mut rng = cfg.seed.max(1);
    let mut step = 0i32;
    for _ in 0..cfg.epochs {
        for i in (1..order.len()).rev() {
            order.swap(i, (xorshift(&mut rng) % (i as u64 + 1)) as usize);
        }
        for chunk in order.chunks(cfg.batch.max(1)) {
            let mut g_w = [0f32; N_FEATURES];
            let mut g_b = 0f32;
            for &idx in chunk {
                let r = train[idx];
                let mut z = bias;
                let mut xs = [0f32; N_FEATURES];
                for i in 0..N_FEATURES {
                    xs[i] = (r.x[i] - mean[i]) / std[i];
                    z += w[i] * xs[i];
                }
                let err = 1.0 / (1.0 + (-z).exp()) - if r.failed_high { 1.0 } else { 0.0 };
                for i in 0..N_FEATURES {
                    g_w[i] += err * xs[i];
                }
                g_b += err;
            }
            let k = chunk.len() as f32;
            step += 1;
            let (c1, c2) = (1.0 - beta1.powi(step), 1.0 - beta2.powi(step));
            for i in 0..N_FEATURES {
                let g = g_w[i] / k;
                m_w[i] = beta1 * m_w[i] + (1.0 - beta1) * g;
                v_w[i] = beta2 * v_w[i] + (1.0 - beta2) * g * g;
                w[i] -= cfg.learning_rate * (m_w[i] / c1) / ((v_w[i] / c2).sqrt() + eps);
            }
            let g = g_b / k;
            m_b = beta1 * m_b + (1.0 - beta1) * g;
            v_b = beta2 * v_b + (1.0 - beta2) * g * g;
            bias -= cfg.learning_rate * (m_b / c1) / ((v_b / c2).sqrt() + eps);
        }
    }

    let model = CutModel { mean, std, weights: w, bias };
    let report = calibration(&model, if test.is_empty() { &train } else { &test });
    (model, report)
}

/// The weights by feature name, largest effect first.
pub fn weights_report(model: &CutModel) -> String {
    let mut pairs: Vec<(&str, f32)> = FEATURE_NAMES.iter().copied().zip(model.weights).collect();
    pairs.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let mut s = format!("bias {:+.4}\n", model.bias);
    for (name, w) in pairs {
        s += &format!("{name:<22} {w:+.4}\n");
    }
    s
}
```

In `src/lib.rs`, add `pub mod train;` after `pub mod search;`.

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test train`
Expect: `2 passed`.

- [ ] **Step 5: Confirm the recovery test can fail**

In `src/train.rs`, change `let err = 1.0 / (1.0 + (-z).exp()) - if r.failed_high { 1.0 } else { 0.0 };` to `let err = -1.0 / (1.0 + (-z).exp()) + if r.failed_high { 1.0 } else { 0.0 };` (gradient ascent instead of descent).

Run: `cargo test --test train`
Expect: FAIL in `recovers_a_known_logistic_model`.

Restore the line and run the test again. Expect `2 passed`.

- [ ] **Step 6: Run everything**

Run: `cargo test`
Expect: 98 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

- [ ] **Step 7: Commit**

```powershell
git add src/train.rs src/lib.rs tests/train.rs
```

```powershell
git commit -m "feat(train): fit the cut model with Adam and report calibration"
```

---

### Task 6: Tree benchmark and the command line

**Files:**
- Create: `src/treebench.rs`
- Modify: `src/lib.rs`, `src/main.rs` (replace the whole file)
- Test: `tests/treebench.rs`

**Interfaces:**
- Consumes:
  - From Task 1: `CutModel::from_text`
  - From Task 2: `luft::search::{Engine, LearnedCut, Limits, Options}`
  - From Task 4: `luft::datagen::{generate, read_rows, is_holdout, Config}`
  - From Task 5: `luft::train::{train, weights_report, Config}`
  - From piece 1: `luft::movegen::parse_uci_move`
- Produces:
  - `luft::treebench::load_positions(path: &Path, limit: usize) -> io::Result<Vec<Position>>`: held-out games only, in file order. Bad lines are skipped.
  - `luft::treebench::rules_off() -> Options`: null move, futility and LMR off, correction history at its default.
  - `luft::treebench::search_all(positions: &[Position], depth: u32, options: Options, cut: Option<&LearnedCut>, threads: usize) -> Vec<(Move, u64)>`: a cleared engine per position, results in input order.
  - `luft::treebench::reference_moves(positions: &[Position], depth: u32, threads: usize, cache: &Path) -> io::Result<Vec<Move>>`: reads `cache` when it holds a legal move for every position, otherwise searches with `rules_off()` and writes it.
  - `luft::treebench::Measure { pub mean_nodes: f64, pub agreement: f64 }` and `measure(results: &[(Move, u64)], reference: &[Move]) -> Measure`
  - `luft::treebench::{CUT_GRID, REDUCE_GRID}`: `[900, 950, 975, 990, 995, 998, 999]` and `[500, 700, 800, 900, 950, 1000]` per mille. A reduce of 1000 means no reduced searches. Pairs with `reduce < 1000 && reduce >= cut` are skipped.
  - `luft::treebench::GridPoint { pub cut_pm: u32, pub reduce_pm: u32, pub measure: Measure }`
  - `luft::treebench::tune(positions: &[Position], reference: &[Move], depth: u32, model: &CutModel, floor: f64, threads: usize) -> (Vec<GridPoint>, Option<usize>)`: the index is the point with the fewest mean nodes among those with agreement at least `floor`.
  - Command line:
    - `luft` with no arguments runs UCI, as before
    - `luft bench`
    - `luft datagen <out> [--rows N] [--threads T] [--depth D] [--keep K] [--seed S]`, with defaults 1000000 rows, all hardware threads, depth 7, keep 1 in 10000 and seed 1.
    - `luft train <data> <model> [--epochs E] [--lr X] [--batch B]`
    - `luft treebench <fens> [--model M] [--positions N] [--depth D] [--ref-depth R] [--threads T]`, with defaults 200 positions, depth 9 and reference depth 11. The reference cache is `<fens>.ref<R>`.
    - Any other first argument prints the usage and exits with status 1.

- [ ] **Step 1: Write the failing test**

Create `tests/treebench.rs`:

```rust
use std::path::PathBuf;

use luft::cut::{CutModel, N_FEATURES};
use luft::movegen::legal_moves;
use luft::position::Position;
use luft::treebench::{load_positions, measure, reference_moves, rules_off, search_all, tune};
use luft::types::Move;

const FENS: [&str; 3] = [
    "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
    "r2q1rk1/ppp2ppp/2np1n2/2b1p1B1/2B1P1b1/2NP1N2/PPP2PPP/R2Q1RK1 w - - 0 8",
    "8/5pk1/6p1/8/3R4/6P1/5PK1/1r6 w - - 0 40",
];

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("luft-treebench-{}-{name}", std::process::id()))
}

fn positions() -> Vec<Position> {
    FENS.iter().map(|f| Position::from_fen(f).unwrap()).collect()
}

#[test]
fn loads_only_held_out_games_up_to_the_limit() {
    let path = temp("pos.fens");
    let text = format!("0;{}\n7;{}\nbad line\n20;{}\n30;not a fen\n40;{}\n", FENS[0], FENS[1], FENS[2], FENS[1]);
    std::fs::write(&path, text).unwrap();
    let loaded = load_positions(&path, 10).unwrap();
    let fens: Vec<String> = loaded.iter().map(|p| p.to_fen()).collect();
    assert_eq!(fens, vec![FENS[0], FENS[2], FENS[1]]);
    assert_eq!(load_positions(&path, 2).unwrap().len(), 2);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn search_all_keeps_input_order_whatever_the_threads() {
    let one = search_all(&positions(), 4, rules_off(), None, 1);
    let three = search_all(&positions(), 4, rules_off(), None, 3);
    assert_eq!(one, three);
    for (pos, (m, nodes)) in positions().iter().zip(&one) {
        assert!(legal_moves(pos).iter().any(|x| x == m));
        assert!(*nodes > 0);
    }
}

#[test]
fn measure_averages_nodes_and_counts_agreement() {
    let ps = positions();
    let moves: Vec<Move> = ps.iter().map(|p| legal_moves(p).as_slice()[0]).collect();
    let results = vec![(moves[0], 100), (moves[1], 200), (Move::NULL, 600)];
    let m = measure(&results, &moves);
    assert_eq!(m.mean_nodes, 300.0);
    assert!((m.agreement - 2.0 / 3.0).abs() < 1e-12);
}

#[test]
fn reference_moves_are_cached() {
    let cache = temp("ref");
    let _ = std::fs::remove_file(&cache);
    let ps = positions();
    let first = reference_moves(&ps, 4, 2, &cache).unwrap();
    // Replace the cache with other legal moves: they must be read back as they are.
    let others: Vec<Move> = ps.iter().map(|p| *legal_moves(p).as_slice().last().unwrap()).collect();
    let text: Vec<String> = others.iter().map(|m| m.to_uci()).collect();
    std::fs::write(&cache, text.join("\n")).unwrap();
    assert_eq!(reference_moves(&ps, 4, 2, &cache).unwrap(), others);
    // A cache with too few moves is recomputed.
    std::fs::write(&cache, &text[0]).unwrap();
    assert_eq!(reference_moves(&ps, 4, 2, &cache).unwrap(), first);
    std::fs::remove_file(cache).unwrap();
}

#[test]
fn tune_picks_the_cheapest_point_that_agrees_enough() {
    let ps = positions();
    let reference = reference_moves(&ps, 4, 3, &temp("tune-ref")).unwrap();
    let mut weights = [0.0; N_FEATURES];
    weights[1] = 2.0; // eval - beta
    let model = CutModel { mean: [0.0; N_FEATURES], std: [1.0; N_FEATURES], weights, bias: 0.0 };
    let (points, best) = tune(&ps, &reference, 4, &model, 0.0, 3);
    assert!(points.iter().all(|p| p.reduce_pm == 1000 || p.reduce_pm < p.cut_pm));
    let cheapest = points.iter().map(|p| p.measure.mean_nodes).fold(f64::INFINITY, f64::min);
    assert_eq!(points[best.unwrap()].measure.mean_nodes, cheapest);
    let (_, none) = tune(&ps, &reference, 4, &model, 1.1, 3);
    assert_eq!(none, None, "no point agrees more than always");
    std::fs::remove_file(temp("tune-ref")).unwrap();
}
```

- [ ] **Step 2: Run it, confirm it fails**

Run: `cargo test --test treebench`
Expect: a compile error, `could not find treebench in luft`.

- [ ] **Step 3: Implement**

Create `src/treebench.rs`:

```rust
//! Compares search configurations on positions from held-out games: how many
//! nodes each needs to reach a fixed depth, and how often its best move
//! agrees with a deeper reference search. Also searches the learned cut's two
//! thresholds for the setting that needs the fewest nodes without agreeing
//! less often than the hand-written rules.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::cut::CutModel;
use crate::datagen::is_holdout;
use crate::movegen::parse_uci_move;
use crate::position::Position;
use crate::search::{Engine, LearnedCut, Limits, Options};
use crate::types::Move;

/// Reads up to `limit` positions of held-out games from a `.fens` file
/// written by datagen, in file order.
pub fn load_positions(path: &Path, limit: usize) -> io::Result<Vec<Position>> {
    let text = fs::read_to_string(path)?;
    let mut positions = Vec::new();
    for line in text.lines() {
        let Some((game, fen)) = line.split_once(';') else { continue };
        let Ok(game) = game.trim().parse::<u32>() else { continue };
        if !is_holdout(game) {
            continue;
        }
        if let Ok(pos) = Position::from_fen(fen.trim()) {
            positions.push(pos);
        }
        if positions.len() == limit {
            break;
        }
    }
    Ok(positions)
}

/// The options of the hand-written baseline with every pruning rule off.
pub fn rules_off() -> Options {
    Options { null_move: false, futility: false, lmr: false, ..Options::default() }
}

/// Searches every position to `depth` with a cleared engine, on `threads`
/// threads, and returns each search's (best move, nodes), in input order.
pub fn search_all(
    positions: &[Position],
    depth: u32,
    options: Options,
    cut: Option<&LearnedCut>,
    threads: usize,
) -> Vec<(Move, u64)> {
    let limits = Limits { depth: Some(depth), ..Limits::default() };
    let chunk = positions.len().div_ceil(threads.max(1)).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = positions
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut engine = Engine::new(16);
                    engine.options = options;
                    engine.learned_cut = cut.cloned();
                    let stop = AtomicBool::new(false);
                    part.iter()
                        .map(|pos| {
                            engine.clear();
                            let r = engine.search(pos, &[], &limits, &stop, &mut |_| {});
                            (r.best, r.nodes)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("treebench thread panicked")).collect()
    })
}

/// Best moves of the reference search (`rules_off` at `depth`) for each
/// position. They are kept in `cache`, one UCI move per line, and read back
/// from it when it holds a move for every position, since the reference is by
/// far the slowest search here.
pub fn reference_moves(positions: &[Position], depth: u32, threads: usize, cache: &Path) -> io::Result<Vec<Move>> {
    if let Ok(text) = fs::read_to_string(cache) {
        let moves: Vec<Move> = positions.iter().zip(text.lines()).filter_map(|(pos, t)| parse_uci_move(pos, t.trim())).collect();
        if moves.len() == positions.len() {
            return Ok(moves);
        }
    }
    let moves: Vec<Move> = search_all(positions, depth, rules_off(), None, threads).into_iter().map(|r| r.0).collect();
    let text: Vec<String> = moves.iter().map(|m| m.to_uci()).collect();
    fs::write(cache, text.join("\n") + "\n")?;
    Ok(moves)
}

/// Mean nodes per position, and the fraction of best moves equal to the reference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub mean_nodes: f64,
    pub agreement: f64,
}

pub fn measure(results: &[(Move, u64)], reference: &[Move]) -> Measure {
    let n = results.len().max(1) as f64;
    let nodes: u64 = results.iter().map(|r| r.1).sum();
    let agree = results.iter().zip(reference).filter(|(r, m)| r.0 == **m).count();
    Measure { mean_nodes: nodes as f64 / n, agreement: agree as f64 / n }
}

/// Cut thresholds tried by `tune`, in per mille.
pub const CUT_GRID: [u32; 7] = [900, 950, 975, 990, 995, 998, 999];
/// Reduce thresholds tried by `tune`, in per mille. Pairs with reduce >= cut are skipped.
pub const REDUCE_GRID: [u32; 6] = [500, 700, 800, 900, 950, 1000];

/// One point of the threshold grid.
#[derive(Clone, Copy, Debug)]
pub struct GridPoint {
    pub cut_pm: u32,
    pub reduce_pm: u32,
    pub measure: Measure,
}

/// Measures the learned cut at every grid point. A reduce threshold of 1000
/// means no reduced searches. Returns every point and the index of the one
/// with the fewest nodes whose agreement is at least `floor`, if any.
pub fn tune(
    positions: &[Position],
    reference: &[Move],
    depth: u32,
    model: &CutModel,
    floor: f64,
    threads: usize,
) -> (Vec<GridPoint>, Option<usize>) {
    let mut points = Vec::new();
    for &cut_pm in &CUT_GRID {
        for &reduce_pm in &REDUCE_GRID {
            if reduce_pm < 1000 && reduce_pm >= cut_pm {
                continue;
            }
            let cut = LearnedCut { model: model.clone(), cut: cut_pm as f32 / 1000.0, reduce: reduce_pm as f32 / 1000.0 };
            let results = search_all(positions, depth, rules_off(), Some(&cut), threads);
            points.push(GridPoint { cut_pm, reduce_pm, measure: measure(&results, reference) });
        }
    }
    let best = points
        .iter()
        .enumerate()
        .filter(|(_, p)| p.measure.agreement >= floor)
        .min_by(|a, b| a.1.measure.mean_nodes.total_cmp(&b.1.measure.mean_nodes))
        .map(|(i, _)| i);
    (points, best)
}
```

In `src/lib.rs`, add `pub mod treebench;` after `pub mod train;`.

Replace `src/main.rs` with:

```rust
use std::io;
use std::path::Path;
use std::process::ExitCode;

use luft::cut::CutModel;
use luft::search::Options;
use luft::{datagen, train, treebench};

const USAGE: &str = "\
usage:
  luft                       run the UCI protocol on stdin/stdout
  luft bench                 search the bench positions, print nodes and speed
  luft datagen <out> [--rows N] [--threads T] [--depth D] [--keep K] [--seed S]
  luft train <data> <model> [--epochs E] [--lr X] [--batch B]
  luft treebench <fens> [--model M] [--positions N] [--depth D] [--ref-depth R] [--threads T]";

/// The value after `--name`, parsed, or `default` when the flag is absent.
fn flag<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> Result<T, String> {
    match args.iter().position(|a| a == name) {
        None => Ok(default),
        Some(i) => args
            .get(i + 1)
            .and_then(|v| v.parse().ok())
            .ok_or(format!("{name} needs a valid value")),
    }
}

fn threads_default() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

fn run_datagen(args: &[String]) -> Result<(), String> {
    let out = args.first().ok_or("datagen needs an output path")?;
    let cfg = datagen::Config {
        rows: flag(args, "--rows", 1_000_000)?,
        threads: flag(args, "--threads", threads_default())?,
        depth: flag(args, "--depth", 7)?,
        keep_one_in: flag(args, "--keep", 10_000)?,
        random_plies: 8,
        seed: flag(args, "--seed", 1)?,
    };
    let start = std::time::Instant::now();
    let summary = datagen::generate(&cfg, Path::new(out), &|s| {
        eprintln!(
            "{} games, {} rows, {:.3} failed high, {:.0} rows/s",
            s.games,
            s.rows,
            s.failed_high as f64 / s.rows.max(1) as f64,
            s.rows as f64 / start.elapsed().as_secs_f64().max(1e-9)
        );
    })
    .map_err(|e| e.to_string())?;
    println!(
        "{} games, {} rows, {:.3} failed high, {:.1} s",
        summary.games,
        summary.rows,
        summary.failed_high as f64 / summary.rows.max(1) as f64,
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn run_train(args: &[String]) -> Result<(), String> {
    let (Some(data), Some(model_path)) = (args.first(), args.get(1)) else {
        return Err("train needs a data path and a model path".to_string());
    };
    let rows = datagen::read_rows(Path::new(data)).map_err(|e| e.to_string())?;
    let defaults = train::Config::default();
    let cfg = train::Config {
        epochs: flag(args, "--epochs", defaults.epochs)?,
        learning_rate: flag(args, "--lr", defaults.learning_rate)?,
        batch: flag(args, "--batch", defaults.batch)?,
        ..defaults
    };
    let (model, report) = train::train(&rows, &cfg);
    std::fs::write(model_path, model.to_text()).map_err(|e| e.to_string())?;
    print!("held-out games:\n{}\n{}", report.report(), train::weights_report(&model));
    Ok(())
}

fn run_treebench(args: &[String]) -> Result<(), String> {
    let fens = args.first().ok_or("treebench needs a .fens path")?;
    let limit = flag(args, "--positions", 200)?;
    let depth = flag(args, "--depth", 9)?;
    let ref_depth = flag(args, "--ref-depth", 11)?;
    let threads = flag(args, "--threads", threads_default())?;
    let model: Option<String> = flag(args, "--model", String::new()).map(|m| Some(m).filter(|m| !m.is_empty()))?;

    let positions = treebench::load_positions(Path::new(fens), limit).map_err(|e| e.to_string())?;
    if positions.is_empty() {
        return Err("no held-out positions in that file".to_string());
    }
    let start = std::time::Instant::now();
    let cache = format!("{fens}.ref{ref_depth}");
    let reference = treebench::reference_moves(&positions, ref_depth, threads, Path::new(&cache)).map_err(|e| e.to_string())?;
    println!("{} positions, reference depth {ref_depth} ({:.1} s), depth {depth}", positions.len(), start.elapsed().as_secs_f64());

    let report = |name: &str, m: treebench::Measure| println!("{name:<28} {:>12.0} nodes  {:.3} agree", m.mean_nodes, m.agreement);
    let a = treebench::measure(&treebench::search_all(&positions, depth, Options::default(), None, threads), &reference);
    report("A (hand-written rules)", a);
    let off = treebench::measure(&treebench::search_all(&positions, depth, treebench::rules_off(), None, threads), &reference);
    report("rules off", off);

    if let Some(path) = model {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let model = CutModel::from_text(&text)?;
        let (points, best) = treebench::tune(&positions, &reference, depth, &model, a.agreement, threads);
        for p in &points {
            report(&format!("B cut {} reduce {}", p.cut_pm, p.reduce_pm), p.measure);
        }
        match best {
            Some(i) => {
                let p = points[i];
                println!(
                    "best: CutThreshold {} ReduceThreshold {} ({:.0}% of A's nodes)",
                    p.cut_pm,
                    p.reduce_pm,
                    100.0 * p.measure.mean_nodes / a.mean_nodes
                );
            }
            None => println!("best: none agrees with the reference as often as A"),
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => luft::uci::run(io::stdin().lock(), io::stdout()).map(|_| ()).map_err(|e| e.to_string()),
        Some("bench") => {
            let (nodes, elapsed) = luft::search::bench();
            let nps = (nodes as f64 / elapsed.as_secs_f64().max(1e-9)) as u64;
            println!("{nodes} nodes {nps} nps");
            Ok(())
        }
        Some("datagen") => run_datagen(&args[1..]),
        Some("train") => run_train(&args[1..]),
        Some("treebench") => run_treebench(&args[1..]),
        Some(_) => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
```

- [ ] **Step 4: Run it, confirm it passes**

Run: `cargo test --test treebench`
Expect: `5 passed`.

- [ ] **Step 5: Confirm the cache test can fail**

In `src/treebench.rs`, in `reference_moves`, change `if moves.len() == positions.len() {` to `if false && moves.len() == positions.len() {`.

Run: `cargo test --test treebench`
Expect: FAIL in `reference_moves_are_cached`.

Restore the line and run the test again. Expect `5 passed`.

- [ ] **Step 6: Run everything, and the tools once**

Run: `cargo test`
Expect: every file reports `ok`; 103 passed in total, 1 ignored.

Run: `cargo clippy --all-targets`
Expect: no warnings.

Run: `cargo build --release` and then `.\target\release\luft.exe bench`
Expect: `3019947 nodes`.

Run: `.\target\release\luft.exe nonsense`
Expect: the usage text, and `$LASTEXITCODE` is 1.

Run:

```powershell
New-Item -ItemType Directory -Force target/cut
```

```powershell
.\target\release\luft.exe datagen target/cut/smoke.bin --rows 2000 --keep 10000 --threads 8
```

Expect, after a minute or two: a last line like `N games, M rows, 0.8xx failed high, T s`, with N at least 8 and M at least 2000. About 80% of logged nodes fail high.

Run: `.\target\release\luft.exe train target/cut/smoke.bin target/cut/smoke.model`
Expect: a calibration table and the weights, with `log loss` below `base rate alone`. With this little data the buckets can be off by 0.2.

Delete `target/cut/smoke.*` afterwards. They are not committed (`target/` is ignored).

- [ ] **Step 7: Commit**

```powershell
git add src/treebench.rs src/lib.rs src/main.rs tests/treebench.rs
```

```powershell
git commit -m "feat(treebench): compare tree sizes and tune the cut thresholds"
```

---

### Task 7: Generate the data and train the model

**Files:**
- Modify: `docs/design/2026-12-08-piece-2b-learned-cut.md` ("Measured results")

**Interfaces:**
- Consumes: `luft datagen`, `luft train` (Tasks 4–6).
- Produces: `target/cut/data.bin`, `target/cut/data.bin.fens` and `target/cut/model.txt`, which Tasks 8 and 9 use. A recorded calibration table.

If piece 2 Task 7 changed the default options, rebuild first (`cargo build --release`). Datagen switches the three rules off itself, so it does not depend on those defaults, but correction history does.

- [ ] **Step 1: Generate**

Run:

```powershell
.\target\release\luft.exe datagen target/cut/data.bin --rows 2000000 --keep 10000 --threads 16
```

Expect: progress lines every 50 games. It ends after about an hour and a half with about 2800 games and 2 million rows, about 0.80 failed high. The file is about 140 MB. Do not run anything else heavy meanwhile: it uses every thread.

Check the number of held-out sample positions:

```powershell
(Get-Content target/cut/data.bin.fens | Where-Object { $_ -match '^\d*0;' }).Count
```

Task 8 needs 200. In the test run, 42 of 52 games wrote a sample position, so expect about 220. If there are fewer than 200, run Task 8 with `--positions` set to the number there are, and say so in the results.

- [ ] **Step 2: Train**

Run: `.\target\release\luft.exe train target/cut/data.bin target/cut/model.txt`
Expect: under a minute. It prints the held-out calibration table and the weights.

- [ ] **Step 3: Judge the calibration**

The round passes this gate if every bucket with at least 1000 rows has `mean predicted` and `observed` within 0.05 of each other, and `log loss` is below `base rate alone`.

If it fails, try `--epochs 30` once. If it still fails, the round has failed: go to Task 10.

- [ ] **Step 4: Record**

In the design doc, under "Measured results", add `### Round 1: data and calibration` with:
- the datagen summary line and how long it took
- the training command used
- the whole calibration table and the weights, in a code block
- one sentence: passed or failed the gate.

- [ ] **Step 5: Commit**

```powershell
git add docs/design/2026-12-08-piece-2b-learned-cut.md
```

```powershell
git commit -m "docs: record piece 2b round 1 data and calibration"
```

---

### Task 8: Tune the thresholds on the tree benchmark

**Files:**
- Modify: `docs/design/2026-12-08-piece-2b-learned-cut.md` ("Measured results")

**Interfaces:**
- Consumes: `luft treebench` (Task 6), and `target/cut/data.bin.fens` and `target/cut/model.txt` (Task 7).
- Produces: the thresholds `CutThreshold=<c>` and `ReduceThreshold=<r>` for Task 9.

- [ ] **Step 1: Run the benchmark**

Run:

```powershell
.\target\release\luft.exe treebench target/cut/data.bin.fens --model target/cut/model.txt --threads 16
```

Expect:
- The first run computes the depth-11 reference, about 15 minutes for 200 positions, and writes `target/cut/data.bin.fens.ref11`. Later runs read it.
- Then one line each for A and the rules-off search, 39 lines for B (one per grid point) and a `best:` line. The grid takes about another 10–20 minutes.
- A searches far fewer nodes than the rules-off search; on the small test set it was about 1%.

- [ ] **Step 2: Judge it**

If the `best:` line names a point, the round passes this gate: note its `CutThreshold` and `ReduceThreshold`.

If it says `none agrees with the reference as often as A`, the round has failed: record it (Step 3) and go to Task 10.

- [ ] **Step 3: Record**

Under "Measured results", add `### Round 1: tree benchmark` with the full output in a code block. Add one sentence giving the chosen thresholds and B's nodes as a percentage of A's.

- [ ] **Step 4: Commit**

```powershell
git add docs/design/2026-12-08-piece-2b-learned-cut.md
```

```powershell
git commit -m "docs: record piece 2b round 1 tree benchmark"
```

---

### Task 9: The match

**Files:**
- Modify: `docs/design/2026-12-08-piece-2b-learned-cut.md` ("Measured results")

**Interfaces:**
- Consumes:
  - `scripts/match.ps1` from piece 2
  - A's defaults from piece 2 Task 7
  - `target/cut/model.txt` (Task 7) and the thresholds from Task 8
- Produces: the SPRT result that decides the round.

- [ ] **Step 1: Check the command**

Replace `<c>` and `<r>` with Task 8's thresholds. Run:

```powershell
$model = (Resolve-Path target/cut/model.txt).Path
```

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -NewOptions NullMove=false,Futility=false,Lmr=false,"CutModel=$model",CutThreshold=<c>,ReduceThreshold=<r> -Elo0 -5 -Elo1 0 -DryRun
```

Expect: one fastchess command line. It contains `option.NullMove=false option.Futility=false option.Lmr=false option.CutModel=<full path> option.CutThreshold=<c> option.ReduceThreshold=<r>` after `name=new`, and `-sprt elo0=-5 elo1=0` at the end. The model path must not contain spaces. If it does, copy the model to a path without spaces.

- [ ] **Step 2: Check that B loads the model**

Run:

```powershell
"setoption name CutModel value $model`nisready`nquit" | .\target\release\luft.exe
```

Expect: `readyok` and no `CutModel not loaded` line.

- [ ] **Step 3: Play**

Run the Step 1 command without `-DryRun`.

Expect: fastchess prints the Elo with error bars every 50 games. A match whose true difference is near zero can take tens of thousands of games, which is a day or more. It ends when H0 or H1 is accepted, or at 40000 games.

- [ ] **Step 4: Record and decide**

Under "Measured results", add `### Round 1: match`. Include:
- the command
- the outcome (H1 accepted, H0 accepted, or neither by 40000 games)
- the number of games
- the Elo ± margin
- the pentanomial counts.

Then:
- **H1 accepted:** the proof of concept passes. Add to the design doc's status line: `Proof of concept passed in round 1.` Update the README's piece 2b row the same way. Skip Task 10.
- **Otherwise:** the round has failed. Go to Task 10.

- [ ] **Step 5: Commit**

```powershell
git add docs README.md
```

```powershell
git commit -m "docs: record piece 2b round 1 match"
```

---

### Task 10: When a round fails

**Files:**
- Modify: `docs/design/2026-12-08-piece-2b-learned-cut.md`, and possibly `README.md`

**Interfaces:**
- Consumes: the results recorded by Tasks 7–9.
- Produces: either a plan amendment for the next round, or the final verdict.

The round number counts from 1. Round 1 is Tasks 7–9 as written.

- [ ] **Step 1: Name the failure**

Find the first gate that failed and write one line under "Measured results", `### Round <n>: verdict`:

| Failed gate | What the next round changes |
|---|---|
| Calibration (Task 7) | Features (add or rescale one), more data, or more epochs |
| No grid point (Task 8) | On-policy data: datagen with the model loaded, so the logged nodes look like B's trees |
| Match (Task 9), with a grid point that beat A on nodes | Thresholds (the next-best grid points) and speed |
| Any, in round 3 | A small MLP in place of the logistic model |

- [ ] **Step 2: If this was round 1 or 2, plan the next round**

Append a section `## Round <n+1>` to the end of this plan file. It holds:
- the change, chosen from the table above with the recorded numbers as the reason
- its code changes, written as tasks in the same form as Tasks 1–6, with tests
- a rerun of Tasks 7–9 with the round number changed.

Show the section to the user before building it. Then commit it:

```powershell
git add docs/plans/2026-12-08-piece-2b-learned-cut.md docs/design/2026-12-08-piece-2b-learned-cut.md
```

```powershell
git commit -m "docs: plan piece 2b round <n+1>"
```

- [ ] **Step 3: If this was round 3, play the deciding match**

Run Task 9's command with the round 3 model and thresholds, without `-Elo0 -5 -Elo1 0` and with `-Games 4000`. It takes about 3 hours.

Record the Elo ± margin under `### Round 3: deciding match`, then:
- **Below −20 Elo:** the bet is killed. Set the design doc's status line to `Killed after round 3: the learned cut was <x> Elo behind the hand-written rules.` Update the README's piece 2b row. Luft keeps the hand-written rules, and the parent design's pieces 4 onward need replanning.
- **From −20 up:** inconclusive. Write the result into the design doc and ask the user whether to continue. Do not decide alone.

Commit with `docs: record piece 2b verdict`.

---

## Done when

- Tasks 1–6: `cargo test` passes (103 tests, 1 ignored), `cargo clippy --all-targets` is clean, and `luft bench` prints the same node count as before this piece.
- Tasks 7–10: the design doc records every round's calibration, tree benchmark and match, and ends with one of these verdicts: passed, killed, or inconclusive and handed to the user.

## What this plan leaves for later pieces

- **Piece 3:** the value network replaces `eval.rs`. The cut model must then be retrained, because `eval_minus_beta` and the evaluation swing change meaning.
- **Piece 4:** learned search control builds on the cut if it passes. That includes predicting fail-low to prune moves, not only nodes.
- **Piece 5:** speed. The model costs about 2–3% of nodes per second; a faster `exp` or a lookup table can win that back.
