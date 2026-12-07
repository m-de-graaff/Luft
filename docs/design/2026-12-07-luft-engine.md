# Luft: chess engine design

Date: 2026-12-07. Status: approved in conversation; nothing built yet.

## Goal

A chess engine in Rust that is far smaller than Stockfish (under 2 MB including its network,
against roughly 80 MB), faster per node, and as strong as the approach allows. The stated
ambition is to pass Stockfish. No design can promise that. What this design does is move the
bottleneck from game testing, which needs thousands of CPU-years, to network training, which
one GPU can do.

## Why Stockfish is expensive to build

Stockfish's strength is hundreds of hand-written search heuristics with thousands of tuned
constants. Each is worth 1–2 Elo and needs tens of thousands of games to verify, because one
game yields about one bit of signal. A solo project cannot repeat that.

## The bet

Learn the search decisions from dense signal instead of tuning them with games.

1. **Search oracle training.** Run the engine deep, then label every node of a shallower search
   with whether pruning or reducing there changed the answer. That is millions of labels per
   minute. A small network head learns the reduce, extend and prune decisions.
2. **One shared network, three heads.** Value, uncertainty and search control all read the same
   incrementally updated hidden layer, so the extra heads cost almost nothing per node.
   Uncertainty replaces hand-written extension and quiescence rules.
3. **Small by construction.** Factorised input embeddings (piece-square × king position) rather
   than king-bucketed tables, 8-bit weights, and distillation from public Lc0 and Stockfish
   training data.

Games are still needed to measure, but only for large changes (20–100 Elo each), which show up
in 1–2 thousand games.

**Biggest risk.** Learned search control has been tried in small forms and usually loses,
because the per-node cost outweighs the better decisions. The shared hidden layer is the answer
to that and it is unproven.

**Kill criterion.** If the control head cannot beat a plain hand-written reduction table at
equal time, Luft falls back to being a very small conventional engine (pieces 1–3 and 5).

## Pieces

Each piece ships on its own and gets its own implementation plan.

| # | Piece | Depends on | Done when |
|---|---|---|---|
| 1 | Board, move generation, UCI protocol, correctness kit | — | Move counts match reference values; plays legal games in a GUI |
| 2 | Minimal alpha-beta search and local match harness | 1 | Beats a random mover; harness reports Elo difference with error bars |
| 2b | Proof of concept: learned calibrated cut | 2 | See "Proof of concept" below |
| 3 | Value network and trainer, distilled from public data | 2 | Roughly 3000+ Elo at under 2 MB |
| 4 | Oracle data generator, uncertainty and control heads | 3 | Beats piece 3 at equal time, or the bet is killed |
| 5 | Compression and SIMD tuning | 3 | Size and speed targets hit with no Elo loss |

Plan for piece 1: `docs/plans/2026-12-07-piece-1-board-movegen-uci.md`.
Design and plan for piece 2: `docs/design/2026-12-07-piece-2-search-harness.md`,
`docs/plans/2026-12-07-piece-2-search-harness.md`.

## Additions by piece

"Proven" means top engines already use it. "Unproven" means it is our bet.

### Piece 1
- Correctness kit: reference move-count suite, random-game fuzzing against an independent move
  generator, fixed node-count signature (`luft bench`). Proven.
- Magic-bitboard sliding attacks found at start-up. Piece 5 swaps in PEXT. Proven.

### Piece 2
- Correction history: cheap tables that learn the evaluation's errors during a game. Proven.
- Cache-aware hash table: huge pages and prefetch, to use the 7800X3D's large cache. Proven.
- Paired-opening sequential testing in the match harness: about half the games for the same
  confidence. Proven.

### Piece 3
- Win/draw/loss output instead of a single score. Proven.
- Endgame tablebase distillation: train on perfect endgame labels so no tablebase files ship.
  Partly proven.
- Compact threat features (which piece attacks which), factorised to stay small. Unproven at
  this size.
- Lazy evaluation updates: skip network work for nodes pruned before they need a score. Proven.

### Piece 4
- Oracle agreement benchmark: score a search change in minutes on a fixed position set, without
  games. Unproven; must be checked against real Elo once before it is trusted. If it tracks
  Elo, every later idea is cheap to test. If not, testing falls back to games only.
- Hard-position mining: retrain on positions where the net disagreed most with deep search.
  Partly proven.
- Two-speed evaluation: a tiny net for most nodes, the full net where the uncertainty head says
  it matters. Proven by hand, unproven learned.
- Move-ordering head used only near the root. Partly proven.
- Learned time management: stop early when the uncertainty head says the move is settled.
  Proven by hand.

### Piece 5
- AVX-512 VNNI inference and PEXT move generation (both supported by the 7800X3D). Proven.
- Multithreaded search and profile-guided builds. Proven.

## Unproven ideas

All six are bets. Ideas 1 and 2 are the foundation and are what the proof of concept tests. The
others wait until the proof of concept has a result.

| # | Idea | What it replaces |
|---|---|---|
| 1 | **One calibrated cut.** A small model predicts the probability that a node fails high or low, given depth, window and position features. Prune when it is confident enough. | Null-move, futility, razoring, ProbCut and late-move reductions: about ten hand-tuned rules become one model with one threshold |
| 2 | **Free labels.** Every node the search finishes is a training example for idea 1: features at entry, outcome at exit. No games and no teacher engine. | Game-based tuning |
| 3 | **Budgeted search.** Each node gets a node budget instead of an integer depth, split among moves by probability of being best times uncertainty. | Depth, reductions and extensions as separate concepts |
| 4 | **Train the evaluation for the search.** Add a loss term for move-ordering quality, so the net is rewarded for making trees smaller. | Accuracy-only training |
| 5 | **Delta evaluation.** Predict a move's evaluation change from the hidden-layer delta before making the move. | Move-level pruning that needs a full evaluation |
| 6 | **Automated patch loop.** Agents propose search changes; the oracle agreement benchmark filters them and a match confirms the survivors. | A human contributor community |

Idea 1 has an ancestor: ProbCut (1990s), a single linear regression from shallow to deep search.
The multi-feature learned version replacing all pruning rules is the new part.

## Proof of concept (piece 2b)

Runs on Luft's own code once piece 2 exists, so nothing is thrown away. Detailed in
`docs/design/2026-12-08-piece-2b-learned-cut.md`, with its plan in
`docs/plans/2026-12-08-piece-2b-learned-cut.md`.

- **Engine A (baseline):** the piece 2 search with textbook null-move, futility and
  late-move-reduction rules.
- **Engine B:** identical, but those rules are replaced by one small model over about 16 cheap
  features (depth, static evaluation minus beta, move number, capture flag, check flag, history
  score, whether the evaluation is improving, hash-table hints). It is trained on nodes logged
  from A's searches with pruning switched off. Training runs on CPU in Rust.
- **Measurements:** calibration of the model; tree size at equal answers on a fixed position
  set; a B-versus-A match at equal time with error bars.
- **Success:** B is at least equal to A, with the error bars excluding a loss.
- **Kill:** B is still more than 20 Elo behind after two retraining rounds.

**What it cannot show.** A uses textbook constants, not tuned ones, and both engines are weak.
A win shows the signal exists. It does not show the approach scales to Stockfish's level.

## Left out

- Opening books and tablebase files: they break the size goal.
- GPU at play time, or Monte Carlo tree search: contradicts small and fast.
- Retraining the net during a game: correction history gets most of that gain at near-zero cost.
- Chess960 and pondering: no effect on strength at standard chess.

## Build environment

- Home PC: Ryzen 7 7800X3D (8 cores, 16 threads, AVX-512, fast PEXT), Radeon RX 7900 XTX,
  Windows 11.
- Language: Rust, stable toolchain.

## Open questions

- **GPU training on AMD under Windows (piece 3).** Most network trainers assume CUDA. Options
  to evaluate when piece 3 is planned: WSL2 with ROCm, or a trainer with an AMD backend. Not
  needed before piece 3.
- **Does oracle agreement track Elo (piece 4)?** Answered by one calibration run: several
  search variants of known Elo difference, scored by the benchmark.
