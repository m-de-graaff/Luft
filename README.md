# Luft

A chess engine in Rust that speaks UCI.

The long-term aim is an engine far smaller than Stockfish (under 2 MB including its network)
and as strong as that allows. Stockfish's strength comes from hundreds of hand-tuned search
rules, each checked over tens of thousands of games. Luft's bet is to learn those decisions from
the search itself instead. The reasoning, the plan for getting there, and what happens if the
bet fails are in [the engine design](docs/design/2026-12-07-luft-engine.md).

## Status

Luft is built in pieces, each with its own design and plan:

| Piece | What | State |
|---|---|---|
| 1 | Board, move generation, UCI | Done. Move counts match published perft results; fuzzed against [shakmaty](https://crates.io/crates/shakmaty) |
| 2 | Alpha-beta search, hand-written evaluation, match harness | Code done. The first matches (beating a random mover, measuring each pruning rule) have not been run yet |
| 2b | A learned pruning model compared against the textbook rules | Designed and planned, not built. Its matches need piece 2's matches first |
| 3 | Value network distilled from public data | Not started |
| 4 | Learned search control | Not started |
| 5 | Compression, SIMD, multithreading | Not started |

The evaluation is still a placeholder (material and piece-square tables), so Luft plays legal,
sensible chess, but it is not strong yet.

## Building

Needs stable Rust with the MSVC toolchain on Windows (any recent toolchain elsewhere). There
are no runtime dependencies.

```powershell
cargo build --release
```

The engine is `target/release/luft.exe`.

## Using it

Add the binary to any UCI chess GUI, such as Cute Chess or Arena.

| Option | Type | Default | Meaning |
|---|---|---|---|
| `Hash` | spin, 1–4096 | 16 | Transposition table size in MB |
| `NullMove` | check | true | Null-move pruning |
| `Futility` | check | true | Futility pruning near the leaves |
| `Lmr` | check | true | Late-move reductions |
| `CorrHist` | check | true | Correction history for the static evaluation |
| `Random` | check | false | Play a legal move without searching (a baseline opponent) |

The four rule switches exist so that each rule can be measured on and off in matches. Their
defaults will follow those measurements.

There are also two commands that are not part of UCI:
- `go perft N` counts the leaf positions N moves deep, split by first move.
- `d` prints the current position as FEN.

### Bench

```powershell
.\target\release\luft.exe bench
```

This searches a fixed set of positions to a fixed depth and prints the total node count and the
speed. The node count works as a signature: it changes whenever search behaviour changes, so
two builds with the same count search identically.

## Testing

```powershell
cargo test
```

```powershell
cargo test --release --test perft -- --ignored
```

The first command runs the full suite. The second runs the slow perft test: about 600 million
positions checked against published counts, which takes around 20 seconds.

## Measuring changes

Strength is measured in games between two builds, using
[fastchess](https://github.com/Disservin/fastchess). Neither fastchess nor an opening book is
included in this repo. To use them:

1. Download fastchess and a balanced opening book (an 8-move book, not a UHO book).
2. Set `LUFT_FASTCHESS` to the path of `fastchess.exe` and `LUFT_BOOK` to the path of the book.

```powershell
./scripts/build-ref.ps1 main
```

```powershell
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Lmr=false
```

`build-ref.ps1` builds any commit into `target/match/` without touching your checkout.

`match.ps1` plays both colours of every opening. By default it runs an SPRT between 0 and 10
Elo at 10+0.1 with 14 games at a time, and stops as soon as the result is clear. Use `-Games N`
to play a fixed number of games instead, or `-DryRun` to print the fastchess command without
running it.

## Documents

- [Engine design](docs/design/2026-12-07-luft-engine.md): goals, the bet, pieces, risks
- [Piece 1 plan](docs/plans/2026-12-07-piece-1-board-movegen-uci.md)
- [Piece 2 design](docs/design/2026-12-07-piece-2-search-harness.md) and
  [plan](docs/plans/2026-12-07-piece-2-search-harness.md)
- [Piece 2b design](docs/design/2026-12-08-piece-2b-learned-cut.md) and
  [plan](docs/plans/2026-12-08-piece-2b-learned-cut.md)

## License

GPL-3.0. See [LICENSE](LICENSE).
