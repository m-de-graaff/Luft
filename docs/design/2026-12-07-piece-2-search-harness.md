# Luft piece 2: search, evaluation and match harness

Date: 2026-12-07. Status: approved in conversation; nothing built yet.

Parent design: `docs/design/2026-12-07-luft-engine.md`. Piece 2 depends on piece 1 (board, move
generation, UCI), which is merged. Plan: `docs/plans/2026-12-07-piece-2-search-harness.md`.

## Goal

Turn the piece 1 move generator into an engine that searches. Also set up the means to measure
every later change in Elo with error bars. Piece 2 is judged on whether that measuring works,
not on how strong Luft is: piece 3 replaces the evaluation, and pieces 2b and 4 replace the
pruning.

## Decisions taken in conversation

| Question | Decision | Why |
|---|---|---|
| Match harness | fastchess, wrapped by scripts in this repo | A harness bug would mislead every later keep-or-kill decision. A widely used runner is easier to trust than one we write ourselves |
| Cache-aware hash table (huge pages, prefetch) | Deferred to piece 5 | Both need `unsafe`, which piece 1 ruled out. Huge pages on Windows also need the Lock Pages in Memory privilege. Piece 5 measures them against this baseline |
| Null-move, futility, late-move reductions | In piece 2, each behind a UCI switch | Piece 2b's engine A needs them measured. Its training data needs them switched off |
| Opening positions | A public book, downloaded by the user, kept out of the repo | Balanced, widely used and comparable with other engines. Ships in neither the repo nor the engine |

## Evaluation (`eval.rs`)

- Material plus piece-square tables, with separate middlegame and endgame values blended by the
  material left on the board. Values are written for Luft from textbook principles, not copied
  from another engine. The score is in centipawns, from the point of view of the side to move.
- **Correction history.** Two tables of 16384 entries, one per side to move, indexed by a hash
  of the pawn structure. When a node's search score falls outside what the static evaluation
  predicted, and the result is not a mate score, the entry moves towards the difference,
  weighted by depth. Later static evaluations of positions with the same pawn hash add the
  entry's value. The pawn hash is computed from the two pawn bitboards when needed, so piece 1's
  `Position` does not change. It can be switched off with a UCI option.

Risk: the hand-written values are weak. That is acceptable, because piece 3 replaces them.

## Search (`search.rs`, `tt.rs`; `uci.rs` reworked)

- **Core.** Iterative deepening over a principal-variation alpha-beta search (the first move at
  each node gets a full window, later moves a null window). A quiescence search follows
  captures and promotions only. One extra ply is searched when a move gives check. Mate scores
  are adjusted for distance, so a shorter mate scores higher.
- **Draws.** Repetition of any earlier position, using the game history from `position ...
  moves` as well as the search path, and the fifty-move rule.
- **Hash table.** A safe `Vec` of 16-byte entries, sized by the UCI `Hash` option in megabytes
  (default 16). On a clash, an entry from an earlier search or a shallower result is replaced
  first. Entries store the bound type (exact, lower or upper), depth, score, best move, the
  search generation, and the full 64-bit hash to confirm a match.
- **Move ordering.** The hash-table move first. Then captures, best victim first and cheapest
  attacker first. Then two killer moves per ply, then the remaining quiet moves by history score.
- **Pruning rules.** Each has a UCI check option, on by default until measured:
  - `NullMove`: if the side to move is not in check, has a piece other than pawns and king, and
    its static evaluation is at least beta, search a null move at depth − 1 − (3 + depth / 6).
    If that still fails high, cut.
  - `Futility`: at depth 1–3, outside check, skip quiet moves when the static evaluation plus
    `100 × depth` centipawns is still at or below alpha.
  - `Lmr`: from the fourth move onward, at depth 3 or more, quiet moves that do not give check
    are searched shallower by `0.75 + ln(depth) × ln(move number) / 2.25` plies. A move that
    beats alpha is searched again at full depth.
  - `CorrHist`: switches correction history (see Evaluation).
- **Time.** From `wtime`, `btime`, `winc`, `binc` and `movestogo`, the search computes a soft
  limit and a hard limit:
  - Soft limit: no new iteration starts after it, roughly time / 30 + 3/4 of the increment.
  - Hard limit: the search stops partway through when it reaches it, at most time / 4.
  - A fixed margin is kept for communication delay.
  - `movetime`, `depth`, `nodes` and `infinite` override the clock.
- **UCI.**
  - The search runs on its own thread with a shared stop flag, so `stop`, `isready` and `quit`
    are answered during a search.
  - Each finished iteration prints an `info` line: depth, score (cp or mate), nodes, nps, time
    and pv.
  - The `Random` option (off by default) answers `go` with piece 1's move picker, to serve as
    the random-mover opponent.
- **Bench.** `luft bench` becomes a fixed-depth search over a fixed set of positions, with a new
  hash table each time. It prints the total node count, which serves as the build signature, and
  the speed. The piece 1 perft signature stays in the tests and in `go perft`.

Risk: search bugs are quieter than move generation bugs. A broken rule costs Elo instead of
producing an illegal move. Mitigations:
- Tests: mate-in-N and win-material positions solved with every switch on and off, draw
  detection, hash table behaviour, time limits, and a deterministic bench signature.
- Every rule has to earn its place in a match.

## Match harness (`scripts/`)

- `scripts/build-ref.ps1 <git ref>` builds any commit in a temporary worktree and copies the
  binary to `target/match/<short sha>.exe`.
- `scripts/match.ps1` runs fastchess between two engine executables. Each engine can take UCI
  options, which is how one rule is switched off for a test. By default it uses:
  - paired openings (each opening played with both colours)
  - 14 games at a time on the 8-core, 16-thread 7800X3D
  - 10 seconds plus 0.1 seconds per move
  - fastchess's pentanomial Elo report with error bars
  - either SPRT between two Elo bounds, or a fixed number of games
- The fastchess executable and the opening book are passed by path, or found through
  environment variables (`LUFT_FASTCHESS`, `LUFT_BOOK`). Start with a balanced 8-move book. UHO
  books are built to be lopsided, which suits engines near the top but wastes games for an
  engine this weak.

Risk: tool setup on the user's machine. If fastchess cannot run here, the plan stops at that
step. It does not build a replacement harness.

## Done when

- Luft scores at least 95% against `Random` over 200 games.
- Each of `NullMove`, `Futility`, `Lmr` and `CorrHist` has been measured on against off with
  SPRT [0, 10] at 10+0.1, and the result is recorded under "Measured results" below. A switch
  whose test does not accept H1 ships off by default, so piece 2b's engine A is the honest
  baseline.

## Measured results

To be filled in by the piece 2 plan's final tasks.

## Left for later

- Huge pages, prefetch, multithreading: piece 5.
- Aspiration windows, singular extensions, history pruning and other Stockfish-style rules:
  not planned. Piece 2b is the experiment that decides whether hand-written rules get replaced.
- Pondering: left out by the parent design.
