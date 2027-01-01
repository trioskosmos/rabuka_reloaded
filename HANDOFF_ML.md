# ML & GPU Handoff Guide (`rabuka_reloaded`)

Start here if you have CPU/GPU hardware and want to train, distill, or evaluate stronger bots for Rabuka Reloaded.

---

## 1. What Is Live vs. What to Ignore

### Active SOTA Bot Stack (`engine/src/bot/solver/`)
| CLI Name (`BotKind`) | Role | Entry Point | Notes |
|---|---|---|---|
| **`v15`** | **Fast exact solver** (baseline / rollout policy) | `solver::choose_action_v15`, `live_game::choose_live_set_v15` | Transposition-deduped Main DAG + exact hypergeometric Live-Set solver + baked `models/pair_residual_v2.bin` (`W=0.50`). |
| **`v18`** | **Current search SOTA** | `pimc::choose_action_v18` | Fair-determinization CRN rollouts over top-K `v15` candidates + `V18_LOG_PAIRS` distillation logger. |
| **`v8`** | **Legacy benchmark opponent** | `strategy_v8` | Standard reference opponent for quick strength checks (`v15` scores ~72–73% vs `v8`; `v18` adds +3–4 pp over `v15`). |

### Ignore These (Legacy / Out of Scope)
- **Deleted generations `v1`–`v6`, `v9`, `v10`, `v12`–`v14`, `v16`, `v17`, `conductor`, `v7rollout`, `v15probe`** (removed in POST_TECH_DEBT B2). The current registry is `v7, v7plain, v8, v8cg, v11, v15, azalea, vbr, vbr15, v18, neural, random` (`engine/src/bot/registry.rs`); of those, only `v15`/`v18` are the SOTA stack and `v8` is the benchmark opponent.
- **`ppo_collect`, `ppo_learn`, `ppo_train`, `value_train`, `bot_data_gen`** (`engine/src/bin/`): older PPO/value-head pipeline superseded by the solver + residual stack.
- **`engine_c_wip/`** and **`platforms/`**: retro console / C ports, completely separate from the Rust solver.

---

## 2. Quick Start (Build, Test, Benchmark)

### Prerequisites
- **Rust** (stable toolchain, `cargo`)
- **Python 3.10+** with ML deps:
  ```bash
  pip install -r requirements-ml.txt
  ```

### Verify the Engine
```bash
cd engine
cargo test --tests                # Full suite (6,113 tests, ~5s after build)
cd ..
python3 cards/test_inventory.py          # regenerate the checked-in inventory docs
python3 cards/test_inventory.py --check  # then verify they are fresh
```
> **Windows note:** If `rustc` hits `RemoveDirectory: access denied` under OneDrive/C:, set `CARGO_TARGET_DIR=$env:TEMP\rabuka_target` before running `cargo`.

### Run the Canonical Paired Both-Seats Benchmark
Always evaluate **both seats** (`p1` and `p2`) on the **same `--seed 11`** with fixed `--games N` so the paired discordant sign test is valid:

```bash
# Linux / macOS:
./scripts/bench.sh v18 v15 100        # 100 games/seat (200g/deck) across 6-deck suite

# Windows PowerShell:
.\scripts\bench.ps1 -BotA v18 -BotB v15 -GamesPerSeat 100
```

Or invoke `bot_arena` directly (always use `--profile arena` for fast optimized builds):
```bash
cd engine
cargo run --profile arena -p rabuka_bins --bin bot_arena -- \
  v18 v15 10 aqours_cup --games 200 --seed 11 --outcomes /tmp/p1.csv
cargo run --profile arena -p rabuka_bins --bin bot_arena -- \
  v15 v18 10 aqours_cup --games 200 --seed 11 --outcomes /tmp/p2.csv
```
> **CSV `result` encoding:** `1` = P1 win, **`-1` = P2 win**, `0` = draw.
> **Parallelism:** `bot_arena` runs `--jobs` game lanes in parallel (default: all CPU cores) and automatically pins `V18_JOBS=1` per lane so multi-lane runs stay bit-identical to `--jobs 1`. For single-game interactive play, `V18_JOBS` defaults to `min(cores, 8)`.

### Standard Deck Splits (`web_ui/decks/` & `tools/decklog/`)
- **6-deck core benchmark:** `aqours_cup`, `5CP3Z idou`, `nijigaku_cup`, `hasunosora_cup`, `muse_cup`, `aiscream 37PMZ`
- **BP08 / unseen meta decks (hold out for generalization checks):** `bp8_1YCV04`, `bp8_2K6640`, `bp8_16WAQ8`, `bp8_19RX9A`, `bp8_285TFW`, `bp8_8BQ0C`, `bp8_KP7J0`, `bp8_MB4MA`, `bp8_NQ51N`, `bp8_RGV00`, `liella_cup`
- **Full real-player deck corpus (tracked in `tools/decklog/`):**
  - `tools/decklog/codes.txt` (36,499 Bushiroad Decklog codes), `train_codes.txt` (35,660), `codes_new.txt` (2,522)
  - `tools/decklog/decks.txt` (~4 MB, all parsed real-player decklists in `CARD-ID x QTY` format)
  - Deck code → deck JSON API spec: [tools/decklog/README.md](tools/decklog/README.md) (`GET https://decklog.bushiroad.com/system/app/api/view/{code}` with `Referer`/`Origin` headers)

---

## 3. Current ML Pipeline (`pair_residual_v2`)

The active learned model is an **ID-free 48-feature MLP** (`48 -> 64 ReLU -> 32 ReLU -> 1`, scaled by `w * 0.35 * tanh(v)`) distilled from `v18` CRN rollout rankings into `v15`'s Main-phase leaf evaluator:

- **Rust loader & feature extractor:** [engine/src/bot/solver/pair_residual.rs](engine/src/bot/solver/pair_residual.rs)
- **Baked default weights:** [models/pair_residual_v2.bin](models/pair_residual_v2.bin) (raw little-endian `f32`, **no header**, exact length **`5,249` floats = `20,996` bytes** in row-major order `w1, b1, w2, b2, w3, b3`)
- **PyTorch trainer:** [tools/train_pair_residual.py](tools/train_pair_residual.py)

### End-to-End Training Loop
1. **Collect `v18` paired CRN decision groups** (TSV: `group_id\tturn\tme\tprior_v\tq_mean\tf0..f47`):
   ```bash
   cd engine
   V18_LOG_PAIRS=/tmp/pairs.tsv cargo run --profile arena -p rabuka_bins --bin bot_arena -- \
     v18 v15 10 aqours_cup --games 200 --seed 101 --jobs 1
   ```
   *(Repeat across diverse training decks; keep unseen BP08 decks out of the training TSV!)*
2. **Train & export raw `f32` weights:**
   ```bash
   python3 tools/train_pair_residual.py /tmp/pairs.tsv /tmp/pair_residual_new.bin
   ```
3. **Evaluate against baked `v15` (paired both seats, unseen decks):**
   ```bash
   V15_PAIR_RESIDUAL=/tmp/pair_residual_new.bin V15_PAIR_RESIDUAL_W=0.50 \
     ./scripts/bench.sh v15 v8 200
   ```
   Use `V15_NO_PAIR_RESIDUAL=1` to ablate against pure zero-ML `v15`.

---

## 4. Key Runtime Knobs (`v18`)

| Env Var | Default | Meaning |
|---|---:|---|
| `V15_PAIR_RESIDUAL` | baked `v2` | Path to custom `20,996`-byte `f32` residual (`0`/`none` disables) |
| `V15_PAIR_RESIDUAL_W` | `0.50` | Output scale of the residual |
| `V15_NO_PAIR_RESIDUAL` | `0` | `1` disables baked residual |
| `V18_JOBS` | `min(cores, 8)` | Worker threads per `v18` decision (`bot_arena` pins `1` when `--jobs > 1`) |
| `V18_DETS` / `V18_TOPK` / `V18_GAP` | `12` / `3` / `0.15` | Determinizations, candidate width, and prior-gap gate |
| `V18_LOG_PAIRS` | unset | Path to append `v18` CRN decision groups (TSV) for distillation |

*(Ignore the ~300 older `V4_*`–`V15_*` env flags — those are historical single-variable ablations defaulted OFF.)*

---

## 5. High-Leverage Next Steps for GPU Hardware

1. **Richer neural leaf / value+policy network:** Replace or widen the 48-feature `pair_residual` MLP (e.g., card-embedding transformer or larger residual MLP trained on multi-deck `v18` self-play + realized game outcomes). Keep **strict hidden-information discipline**: features must NEVER read opponent hand or deck order (`PublicObservation` / `v8_model` public-only boundary).
2. **Large-scale multi-deck self-play corpus:** Run `v18` across diverse decks (`web_ui/decks/bp8_*.txt` + cup decks + custom decklists) with `V18_LOG_PAIRS` on many cores to generate millions of high-signal decision groups.
3. **Live-Set & Mulligan distillation:** `pair_residual` currently only scores `main_dag` leaves; Live-Set (`live_game.rs`) and Mulligan (`mulligan.rs`) are still pure analytical solvers.

---

## 6. Card Data & Rules Maintenance

- **Source of truth:** `cards/cards.json` (3,008 cards) → `cards/abilities.json` (1,143 unique abilities) → compressed bytecode, embedded by `include_bytes!` in `engine/src/ability/abilities_gen.rs` (`engine/build.rs` only checks freshness).
- **If you change the parser or card data:**
  ```bash
  python3 cards/ability_extraction/extract_card_abilities.py
  python3 cards/test_inventory.py
  cd engine && cargo test --tests
  ```
- **Architecture docs:** [docs/README.md](docs/README.md) is the docs index; the older `MATH_SOLVER_DESIGN.md`, `V15_GAP_WORKLIST.md` and `BOT_STRATEGY.md` were removed in the docs cleanup (search git history or archive notes).
