# Gomoku-Rust-AI

A high-performance Gomoku (五子棋) AI written in Rust, featuring an **alpha-beta search engine** with a **256-bit SIMD bitboard** and a **lock-free transposition table**. The engine is **~2700 lines** of pure Rust with zero non-Rust dependencies.

## Features

### Search Engine
- **Iterative Deepening** with PVS / Aspiration Window
- **Late Move Reduction (LMR)**, Null-Move Pruning, Futility Pruning
- **Move Ordering**: TT move first, then killer (2-ply), counter-move, history heuristic; staged move generation (radius-1 then radius-2)
- **VCF (Victory by Continuous Four) Tactical Solver** — dedicated forced-win search up to depth 20, invoked when the evaluator detects a promising attacking position
- **Adaptive Time Management** — dynamic soft time limit based on PV stability; early stop on mate score

### Bitboard Engine
- 256-bit board (`[u64; 4]`) with **AVX2 SIMD** acceleration (AND, OR, XOR, NOT, ANDNOT, shift with cross-lane carry via `_mm256_permute4x64_epi64`)
- Stride-16 padding for efficient shift-based neighbor lookups
- Pattern evaluation in 4 directions simultaneously using bitboard operations (five-in-a-row, open-four, dead-four, open-three, etc.)
- Zobrist hashing with pre-generated random keys

### Concurrency
- **Lock-free Transposition Table** — 4-way set-associative buckets using `AtomicU64`; AVX2 vectorized probe (`_mm256_cmpeq_epi64`) and hardware prefetch (`_mm_prefetch`)
- Thread pool with `parking_lot::Condvar` coordination; thread 0 reports results, all threads share TT and node counter
- Root move distribution across threads for better load balancing

### GUI
- Built with **egui** (pure Rust, no GPU required)
- Interactive 15×15 board with click-to-place, stone rendering, and last-move highlight
- Side panel with adjustable AI time limit (1–10s) and search depth (8–32), plus live engine stats: depth, score, nodes, NPS, hash fill rate, PV

## Getting Started

### Prerequisites
- Rust toolchain (edition 2024). If your Rust is older than 2024, set `edition = "2021"` in `Cargo.toml`.
- An x86-64 CPU with AVX2 support (most Intel Haswell+ / AMD Excavator+). The engine falls back to scalar code on other targets.

### Build & Run (Release)

```bash
cargo run --release
```

Or build the binary only:

```bash
cargo build --release
./target/release/gomoku_rust.exe
```

### Configuration

Edit `config.toml` to set the human player color: `'B'` (Black, plays first) or `'W'` (White).

```toml
[game]
human_player_color = 'B'
```

The remaining sections in `config.toml` (`[model]`, `[training]`, `[self_play]`, `[mcts]`, `[evaluation]`) are reserved for a future machine-learning based version and are **not used by the current alpha-beta engine**.

## Project Structure

```
src/
├── main.rs              # Entry point, window setup
├── lib.rs
├── config.rs            # TOML config loader
├── core/
│   ├── traits.rs        # Core abstractions: Position, Move, Searcher, Game, TacticalPlanner
│   └── mod.rs
├── engine/
│   ├── mod.rs
│   ├── alpha_beta.rs    # Alpha-beta searcher with all heuristics
│   ├── tt.rs            # Lock-free transposition table
│   └── executor.rs      # Thread pool & search manager
├── game/
│   └── gomoku/
│       ├── mod.rs
│       ├── bitboard.rs  # 256-bit SIMD bitboard + GomokuPosition
│       ├── eval.rs      # Pattern-based evaluation
│       ├── game.rs      # GomokuGame (history, undo, reset)
│       ├── types.rs     # Player, GomokuMove, board constants
│       └── vcf.rs       # VCF tactical solver
└── ui/
    ├── mod.rs
    └── app.rs           # egui application
```

## Architecture

The engine is built on generic traits (`Position`, `Searcher`, `TacticalPlanner`, `Game`) that can be reused for other board games. The alpha-beta searcher is parameterized over position and planner types:

```
AlphaBetaSearcher<P: Position, TP: TacticalPlanner<P>>
```

A `SearchExecutor` manages a pool of worker threads. On a `start` command, all threads run `negamax` concurrently, sharing a lock-free TT and atomic node counter. Thread 0 sends `SearchInfo` updates (every completed iteration) and a final `BestMove` event through an `mpsc` channel to the GUI.

## Performance Notes

- Release build with `lto = "fat"` and `codegen-units = 1` is strongly recommended.
- `.cargo/config.toml` sets `target-cpu=native` to enable AVX2; remove it if you need a portable binary.
- The engine statically links the C runtime (`+crt-static`) on Windows to avoid DLL dependencies.

## Comparison with C++ Version (Gomoku-MCTS-AI)

| Aspect | Rust (this) | C++ (Gomoku-MCTS-AI) |
|---|---|---|
| Search | Alpha-Beta + heuristics | Pure MCTS (UCT + Virtual Loss) |
| Bitboard | 256-bit, AVX2 SIMD | `std::bitset<225>` |
| TT | Lock-free, AVX2 probe | Shared-mutex sharded TT |
| VCF | Dedicated solver (depth 20) | None |
| GUI | egui (pure Rust) | Raylib + rlImGui |
| Build | Cargo | xmake |

## License

MIT
