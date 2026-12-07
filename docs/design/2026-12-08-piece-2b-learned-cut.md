# Luft piece 2b: the learned cut

Date: 2026-12-08. Status: approved in conversation. The code in the plan was prototyped and
tested, but is not merged. No data has been generated and no matches played yet.

Parent design: `docs/design/2026-12-07-luft-engine.md` (section "Proof of concept (piece 2b)").
Piece 2b depends on piece 2 (`docs/design/2026-12-07-piece-2-search-harness.md`), including its
last task, which measures each pruning rule and sets the defaults. Plan:
`docs/plans/2026-12-08-piece-2b-learned-cut.md`.

## Goal

Find out whether one learned model can replace null-move pruning, futility pruning and late-move
reductions without losing strength. This is the experiment the whole engine design rests on: if
it fails, Luft keeps hand-written pruning rules and the later pieces change.

Two engines, both built from the same binary:
- **Engine A:** piece 2's search with the defaults piece 2 measured.
- **Engine B:** the same search with `NullMove`, `Futility` and `Lmr` off and a model file loaded
  with `CutModel`. Correction history stays as A has it.

## Decisions taken in conversation

| Question | Decision | Why |
|---|---|---|
| What the model predicts | The probability that a node fails high (scores at least beta) | One number, cheap to compute, and every node the search finishes labels it for free |
| What it does with it | Above a cut threshold, return beta. Above a lower reduce threshold, search shallower first | Covers what null move and futility do (cut) and what late-move reductions do (search less) with one model |
| Model | Logistic regression over 16 features | Small enough to train on the CPU in seconds and to read by eye. A small MLP is held back for the last retraining round |
| Match test | SPRT [−5, 0] at 10+0.1: B must not be worse than A | The proof of concept asks whether the learned cut can stand in for the rules. Beating them is not required |
| Training data | Self-play with all three rules off | With a rule on, the nodes it prunes are never searched, so their outcome is unknown |

## The model (`src/cut.rs`)

Inputs at a node, all from information the search already has:

| # | Feature | Scaling |
|---|---|---|
| 0 | Depth left | plies, capped at 30 |
| 1 | Static evaluation − beta | pawns, clamped to ±10 |
| 2 | Improving: static evaluation higher than two plies ago | 0 or 1 |
| 3 | Evaluation swing: how much the parent's move gained, from the parent's side | pawns, clamped to ±10 |
| 4 | Move number of the move that led here | ln(1 + n) |
| 5–7 | That move was a capture, a promotion, a killer | 0 or 1 |
| 8 | Its history score | ln(1 + max(h, 0)) |
| 9 | Hash table hit | 0 or 1 |
| 10 | Hash lower bound at or above beta | 0 or 1 |
| 11 | Hash upper bound below beta | 0 or 1 |
| 12 | Hash score − beta | pawns, clamped to ±10 |
| 13 | Hash depth − depth | plies, clamped to ±10 |
| 14 | Side to move has a piece other than pawns and king | 0 or 1 |
| 15 | Game phase | 0 (bare kings and pawns) to 1 (all pieces) |

The model is `p = sigmoid(bias + Σ weight × (x − mean) / std)`. Mean and std come from the
training data, so the weights are comparable with each other. It is saved as a five-line text
file: a header naming every feature (so a model built for other features is refused), then the
means, spreads, weights and bias.

## In the search (`src/search.rs`)

- The model is asked only at nodes below the root that are not on the principal variation, not
  in check, and whose beta is not a mate score. The principal variation is never cut, so a mate
  the search can see is still found.
- If `p ≥ cut`: return beta.
- Otherwise if `p ≥ reduce` and depth ≥ 2: search this node first at `depth − max(1, depth / 3)`.
  If that fails high, its score stands; if not, the node is searched in full as usual.
- The same node features feed the data logger, which records (features, failed high) for one
  finished node in N. Logging does not change the search.
- UCI options: `CutModel` (path, empty by default, so the model is off), `CutThreshold` and
  `ReduceThreshold` (per mille, defaults 990 and 900). The defaults are placeholders; the tuned
  values are passed in the match.

Cost: computing the features and the prediction at every eligible node slows the search by
about 2–3% (3.66 against 3.57 million nodes per second, with a model that never fires).

## Data (`luft datagen`)

- Each game starts with 8 random moves. If a depth-4 search then scores the position beyond
  ±300 centipawns, the game is skipped.
- Every move is chosen by a depth-7 search with the three rules off. That search logs one finished
  node in 10000 (about 700 rows per game).
- A game ends at mate, stalemate, the fifty-move rule, a repetition, a score beyond ±2000, or
  after 400 plies.
- Threads each play whole games. Rows carry their game number, so games ending in 0 can be held
  out for testing. One position per game, 8 plies after the random opening, is written to `<data>.fens`
  for the tree benchmark.
- Measured on the 7800X3D: 52 games and 37592 rows in 146 seconds with 8 threads. 80% of the
  logged nodes fail high. The real run, about 2 million rows from about 2800 games, takes
  about an hour and a half with 16 threads. That many games are needed for 200 held-out
  positions: one game in ten is held out, and about one game in five is skipped or ends too early to give one.

## Training (`luft train`)

Logistic regression with Adam, mini-batches of 256, 10 epochs, on the games not held out. It
reports, on the held-out games:
- the log loss, next to the log loss of always predicting the base rate
- the Brier score
- a calibration table: predictions in ten buckets, with the mean prediction and the observed
  fail-high rate in each.

It also prints the weights, largest first. On the 37592-row test set, training took under a
second:
- Held-out log loss was 0.07, against 0.49 for the base rate.
- The middle buckets were off by up to 0.2, and in the under-confident direction. 34000 training
  rows give Adam only about 1300 steps in 10 epochs. With 20 epochs, the largest gap shrank to
  0.12.
- The real data set has about 50 times as many rows, so it gets about 50 times as many steps per
  epoch.

## Tree benchmark (`luft treebench`)

- **Positions:** 200 positions from held-out games.
- **Reference:** each position's best move from a depth-11 search with the three rules off. It
  takes about 15 minutes for 200 positions and is cached next to the positions file.
- **Measurement:** each configuration is searched to depth 9. It reports the mean nodes and how
  often its move matches the reference.
- **Configurations:** A, the rules off, and B at every point of a grid:
  - cut threshold 900, 950, 975, 990, 995, 998 or 999 per mille
  - reduce threshold 500, 700, 800, 900 or 950, below the cut threshold, or none.
- **Best point:** the B point with the fewest nodes among those that agree with the reference at
  least as often as A.

On the small test set, with 5 positions, the thresholds behaved in order. At cut 990, B searched
about as many nodes as A but agreed less often. At cut 998, it agreed as often as the rules-off
search with a fifth of its nodes. Five positions say nothing about which is better; they show
the mechanism works.

## Match and decision

B against A at 10+0.1, SPRT [−5, 0], with B's thresholds from the tree benchmark.
- **Success:** H1 accepted. The proof of concept passes and piece 4 builds on it.
- **A round fails** when any of these happens:
  - the calibration table is off by more than 0.05 in a bucket of at least 1000 rows
  - no grid point agrees with the reference as often as A
  - the SPRT accepts H0 or reaches its game limit.
- **Retraining:** up to two more rounds. Each changes what the failure points at:
  - calibration poor: features and data volume
  - no grid point: on-policy data, logged with the model active
  - match lost despite good trees: thresholds and speed
  - round 3 only: a small MLP.
  Each round is planned when it is reached, because what it changes depends on the result before it.
- **After round 3 fails:** a fixed 4000-game match. Below −20 Elo, the bet is killed and Luft
  keeps hand-written pruning. Between −20 and −5, the result is inconclusive and the user
  decides.

## Risks

- **Rules substitute for each other.** A with null move prunes far more than a model trained on
  rules-off trees may learn to. If the logged distribution is too unlike B's own trees, on-policy
  data (round 2) is the fix.
- **Selection bias in the labels.** Nodes are logged only when searched in full with the rules
  off. Nodes B cuts are never searched, so later rounds cannot learn from B's mistakes without
  on-policy data or occasional verification searches.
- **The match is slow.** A non-regression SPRT near zero can need tens of thousands of games.
  At 10+0.1 with 14 games at a time, that is a day or more of the machine.
- **Easy cases dominate.** Most logged nodes have the static evaluation far above beta, which is
  where the model is most confident. Its log loss can look excellent while the hard nodes, near
  beta, are still guessed poorly. The calibration buckets in the middle are the ones to watch.

## Measured results

To be filled in by the plan's tasks 7–9.

## Left for later

- On-policy data and the MLP: only if a retraining round needs them.
- Fail-low prediction (pruning moves rather than nodes): piece 4.
- Training data from a stronger evaluation: after piece 3 replaces the evaluation, the model
  has to be retrained anyway.
