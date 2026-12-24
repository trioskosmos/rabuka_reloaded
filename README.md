# Rabuka Reloaded

A certain school idol collectible card game engine, AI, and web UI — built in Rust, with a work-in-progress C port (`engine_c_wip/`) targeting low-RAM retro consoles.

**3,008 cards · 1,143 unique abilities · 6,500+ Rust tests · Rust oracle engine + WIP C engine + exact/CRN solver AI**

[ML / GPU Handoff](HANDOFF_ML.md) · [Web UI](#web-ui) · [Console Ports](#target-platforms) · [AI Bot](#features) · [Quick Start](#quick-start) · [Docs](#documentation)

---

## Features

- **Full game rules engine** — all phases (Active, Energy, Draw, Main, Live), all card types, full zone system (hand, stage, deck, waitroom, energy zone, etc.)
- **3,008 real cards** with **1,143 unique abilities** compiled from Japanese card text via a Python extraction pipeline, verified by **6,113 behavioral tests** (`cargo test --tests`, measured 2026-12-17)
- **Custom bytecode VM** — compiles abilities into compressed binary opcodes (~34 KB compressed), enabling console targets with <1MB RAM
- **Mathematical + Search AI (`v15` / `v18`)** — exact hypergeometric Live-Set solver, transposition-deduped Main DAG, baked ID-free pairwise residual MLP (`models/pair_residual_v2.bin`), and fair-determinization CRN rollouts. See **[HANDOFF_ML.md](HANDOFF_ML.md)** for GPU training & benchmarking.
- **Web UI** — full game board, card browser, deck converter, interactive tutorial, multiplayer via SSE + chat, QR code deck sharing, i18n
- **Memory-optimized** — bytecode VM + struct compaction keeps runtime RAM small enough for retro consoles (as low as 2 MB).
- **Arena & CLI tooling** — `bot_arena` (paired both-seats benchmark + JSONL decision audit), `harness`, `play_game`, plus platform builds.

## Target Platforms

Modern/mid-RAM platforms run the canonical **Rust** engine. For retro consoles without a usable Rust/LLVM target (SH-2, 68000) or with tight RAM budgets, a **native C port (`engine_c_wip/`)** is slowly coming together — still incomplete and being verified against Rust via differential trace replay ([docs/C_PORT_MASTER_PLAN.md](docs/C_PORT_MASTER_PLAN.md)), but already booting and running matches through a shared `console_shell` on Dreamcast, Saturn, and CD-i.

| Platform | RAM | Status |
|----------|-----|--------|
| **PC / Web** (x86-64, aarch64) | unlimited | ✅ Works (Rust) |
| **Android** (ARM64 via Termux) | 4GB+ | ✅ Works (Rust) — native compile, cloudflared tunnel for free multiplayer |
| **Nintendo 3DS** (ARM11 @ 268MHz) | 128MB | ✅ Works (Rust) |
| **PlayStation Portable** (MIPS R4000 @ 333MHz) | 32MB | 🟡 Code complete (Rust) — font rendering bug |
| **Nintendo DS** (ARM9 @ 67MHz) | 4MB | 🟡 Boots, loads decks, plays (Rust) — heap exhaustion on ability activation fixed; needs hardware confirmation |
| **Game Boy Advance** (ARM7TDMI @ 16MHz) | 288KB | ✅ Works (Rust) — boots & plays full flow via agb object-text rendering; sprite-VRAM crash fixed |
| **Sega Dreamcast** (SH-4 @ 200MHz) | 16MB | ✅ **Works — playable** via Rust wasm→C (`platforms/dc/wasm/`) **and** native WIP C port (`engine_c_wip/platforms/dreamcast`, shared `console_shell`) in Flycast |
| **Sega Saturn** (SH-2 @ 28MHz, dual) | 2MB + 4MB RAM cart | 🟡 **Playable (WIP C engine)** via Jo Engine (`engine_c_wip/platforms/saturn`, shared `console_shell`); Japanese VDP2 font, full AI matches in Ymir. Still requires a 4 MB DRAM cart and inherits C-engine rules gaps |
| **Philips CD-i** (68000 @ 15.5MHz, Mono-I) | 1MB + DVC SYSRAM | 🟡 **Early WIP (C engine)** via OS-9 (`engine_c_wip/platforms/cdi`, shared `console_shell`); boots, loads all 3,006 cards from `/cd/`, and steps matches in MAME `cdimono1`; video CLUT/plane polish still open ([docs/CDI_PLAYABLE_STATUS.md](docs/CDI_PLAYABLE_STATUS.md)) |
| **WebAssembly** (wasm32 headless) | unlimited | ✅ Works (Rust) — full no_std engine + bytecode VM; headless AI-vs-AI match harness with C ABI (`platforms/wasm/`) |

**No Rust/LLVM target (C-only territory):** SNES (5A22), Mega Drive/Genesis (68000, 64 KB — early linker/skeleton under `engine_c_wip/platforms/genesis/`, requires deeper RAM redesign), Atari Jaguar (68000, native C port under `platforms/jaguar/`). Portability analysis for 15+ consoles at [engine/PORTS.md](engine/PORTS.md).

**Removed Rust ports:** the old Rust Wii, PlayStation 1, and CD-i platform directories were deleted on 2026-12-16 (see [docs/POST_TECH_DEBT.md](docs/POST_TECH_DEBT.md), Batch A/B4); CD-i later returned as a native C port under `engine_c_wip/platforms/cdi/`.

### Free Multiplayer Hosting (Zero Cost)

The web UI supports **two free hosting models** for multiplayer:

#### Option 1: GitHub Pages (Frontend) + Render (Backend) — Recommended
- **Frontend**: Static files on GitHub Pages (free CDN, 260 MB card images cached globally)
- **Backend**: Rust server on Render (free tier: 750 hrs/mo), deployed by Render's own `autoDeploy` from `render.yaml` + `Dockerfile` (the single live trigger — see the A13 note in render.yaml)
- **Architecture**: Browser loads UI/images from Pages → API/SSE calls go cross-origin to backend
- **Bandwidth**: ~0 MB on backend (only JSON game state ~2 KB/request); 260 MB served free from GitHub
- **Deploy**: Push to `master` → GitHub Actions deploys Pages (frontend+WASM); Render auto-deploys the backend from the same push

#### Option 2: Android/Termux (Phone as Server) — Zero Cloud Cost
- Run server locally on Android via Termux + cloudflared tunnel
- Share `https://*.trycloudflare.com` URL with friends
- **No cloud account needed** — runs on your phone

See [android/README_ANDROID.md](android/README_ANDROID.md) for full guide.

---

## Quick Start

```bash
# Build & run the engine (CLI)
cd engine
cargo run --release

# Build with web server
cargo run --release --features server -- web-server
# → Open http://127.0.0.1:8080

# Run all ~6,113 tests (every test target)
cargo test --tests

# Run the canonical 6-deck paired bot benchmark (see HANDOFF_ML.md)
cd ..
./scripts/bench.sh v15 v8 100
```

### Docker

```bash
docker build -f Dockerfile -t rabuka .
docker run -p 8080:8080 rabuka
```

### Android / Termux (Free Multiplayer — No VPS Needed)

```bash
# Install Termux from F-Droid, then:
curl -fsSL https://raw.githubusercontent.com/trioskosmos/rabuka_reloaded/master/android/setup_termux.sh | bash
cd ~/rabuka_reloaded/android
./start_android.sh
# Share the printed https://*.trycloudflare.com URL with friends!
```

Full guide: [android/README_ANDROID.md](android/README_ANDROID.md)

## Project Structure

```
rabuka_reloaded/
├── engine/            # Core Rust crate (~155K LOC, 207 source files)
│   ├── src/core/      #   Card data, game state, player, zones, types
│   ├── src/ability/   #   Ability system: effects, conditions, costs, VM
│   ├── src/game/      #   Game setup, display, deck builder, web server
│   ├── src/turn/      #   Turn phases, actions, live phase, triggers
│   ├── src/bot/       #   ISMCTS AI, neural network, determinization
│   ├── src/bin/       #   21 binary targets (harness, bot_arena, play_game, etc.)
│   ├── tests/         #   Integration tests using real card data
│   └── benches/       #   Criterion benchmarks
├── engine_c_wip/      # Work-in-progress C11 engine port for retro consoles (SH-2, 68000)
│   ├── src/           #   C engine core, ability VM, shared console_shell
│   └── platforms/     #   Dreamcast, Saturn, CD-i, and early Genesis skeleton
├── web_ui/            # Vanilla JS web frontend (68 JS files, 11 CSS)
│   ├── index.html     #   Game board
│   ├── card_browser.html
│   ├── deck_converter.html
│   └── tutorial.html
├── cards/             # Card data & compilation pipeline
│   ├── cards.json     #   Master database of 3,008 cards
│   ├── abilities.json #   1,143 unique ability definitions
│   ├── compile_cards.py / compile_abilities.py / gen_vm_decoder.py
│   └── ability_extraction/  # ~25K-line Python parser (parser.py kernel + 17 parser_* modules)
├── platforms/         # Console platform glue
│   ├── 3ds/           #   Nintendo 3DS (working)
│   ├── psp/           #   PlayStation Portable
│   ├── dc/            #   Sega Dreamcast (playable, wasm→C pipeline)
│   ├── ds/            #   Nintendo DS
│   ├── gba/           #   Game Boy Advance (working, via agb)
│   ├── snes/          #   Super Nintendo (no Rust target — dead end)
│   ├── genesis/       #   Mega Drive / Genesis (no Rust target — dead end)
│   ├── jaguar/        #   Atari Jaguar (native m68k C port; no Rust target)
│   ├── nitro_shared/  #   Shared DS/Nitro helpers
│   ├── shared/        #   Shared console glue (baked decks, etc.)
│   └── wasm/          #   WebAssembly headless harness
├── training/          # PPO training artifacts & scripts
├── docs/              # GitHub Pages site (frontend synced from web_ui at deploy time)
└── tools/             # Image baking, font generation, deck analysis
```

## Build Configuration

The engine uses Cargo feature flags to toggle platform support and optimizations:

| Feature | Purpose |
|---------|---------|
| `server` | actix-web server + async runtime |
| `3ds` | 3DS target (xorshift64 RNG) |
| `wii` | Wii target (no_std + once_cell) |
| `psp` | PSP target (no_std + alloc) |
| `ds` | DS target (no_std + compact everything) |
| `ps1` | PS1 target (no_std + compact everything, card data streams from CD) |
| `gba` | GBA target (no_std + compact everything, via agb) |
| `dc` | Dreamcast target (no_std) |
| `bytecode_abilities` | Use bytecode VM instead of JSON serde |
| `compact_cards` | Strip display-only fields from Card struct |
| `compact_state` | Bounded log/application Vecs |
| `profiling` | Timer instrumentation for flamegraphs |

Console build scripts are provided (each lives in its platform folder): `platforms\3ds\build_3ds.bat`, `platforms\ds\build_ds.bat`, `platforms\psp\build_psp.bat`, `platforms\dc\build_dc.bat`, `platforms\gba\build_gba.bat`, `platforms\jaguar\c\build_c.sh`. Builds output to `platforms\<platform>\output\`.

**Note:** SNES and Genesis lack Rust/LLVM targets and are not buildable. Jaguar has only the native C port (`platforms/jaguar`).

## Memory Optimization

The engine targets retro consoles with as little as 288 KB (GBA) and 2 MB (PS1). A bytecode VM and struct compaction have reduced runtime RAM from ~3 MB to ~130-170 KB, enabling full game flow on both platforms.

For the current memory/bytecode optimization state, see [docs/PERF_ENGINE_COMBINED.md](docs/PERF_ENGINE_COMBINED.md) §8.

## Testing

- Integration tests in `engine/tests/` using real card data
- Custom `TestGame` harness with helpers: `add_to_hand()`, `play_to_stage()`, `activate_ability()`, `fill_decks()`, etc.
- Card-specific tests per character (Chika, Yoshiko, Maki, etc.)
- Mechanic tests (baton touch, heart color, position change, live success, blade, score)
- Bytecode deep-compare tests (bytecode vs JSON execution paths)
- QA test suite for regression detection

```bash
cd engine
cargo test --tests                # all tests (every target)
cargo test --tests -- --nocapture  # with stdout
cargo bench                         # Criterion benchmarks
```

## Known Issues

Open items are tracked in the canonical ledger, [docs/FINDINGS.md](docs/FINDINGS.md). Platform-specific notes live with their port:

- **DS ability activation** — heap exhaustion on ability activation was fixed; needs confirmation on actual DS hardware. See [platforms/ds/output/DS_PORT_NOTES.md](platforms/ds/output/DS_PORT_NOTES.md).
- **Exit code 1 on success** and **clippy warnings** are recorded as OPEN rows in [docs/FINDINGS.md](docs/FINDINGS.md).
- The Dreamcast port is solved (wasm→C pipeline) and the Wii port was removed, so neither is an open issue.

## Documentation

| Document | Description |
|----------|-------------|
| [docs/README.md](docs/README.md) | **Start here for docs.** Index of canonical, generated, historical, and archived documents |
| [docs/C_PORT_MASTER_PLAN.md](docs/C_PORT_MASTER_PLAN.md) | Canonical C-port plan: Rust-vs-C trace parity, RAM strategy, and console roadmap |
| [docs/CDI_PLAYABLE_STATUS.md](docs/CDI_PLAYABLE_STATUS.md) | Philips CD-i port status, OS-9 hybrid build, and controls |
| [engine/PORTS.md](engine/PORTS.md) | 450-line console port feasibility analysis for 15+ consoles |
| [platforms/gba/output/GBA_PORT_NOTES.md](platforms/gba/output/GBA_PORT_NOTES.md) | GBA port build/toolchain + object-text rendering + VRAM crash fix |
| [engine/3DS_CROSS_COMPILE_GUIDE.md](engine/3DS_CROSS_COMPILE_GUIDE.md) | 3DS porting guide, plan, and progress |
| [docs/PERF_ENGINE_COMBINED.md](docs/PERF_ENGINE_COMBINED.md) | The single engine-performance document: measurement contract, landed work, parallelism, RAM |
| [docs/ADDING_AN_EXPANSION.md](docs/ADDING_AN_EXPANSION.md) | **Start here for card data.** The field mapping, the three heart palettes, and the one command that regenerates everything (`cards/refresh.py`) |
| [docs/FINDINGS.md](docs/FINDINGS.md) | Canonical defects ledger — the status authority every audit doc defers to |
| [docs/ABILITY_PIPELINE.md](docs/ABILITY_PIPELINE.md) | Historical: the 2026-09 architecture review and migration plan (paths predate the `core/card/` split) |
| [engine/tests/WRITING_TESTS.md](engine/tests/WRITING_TESTS.md) | 530-line guide for writing card tests |
| [cards/ABILITY_DOCUMENTATION.md](cards/ABILITY_DOCUMENTATION.md) | Ability system reference |
| [ai_design/rabuka_bot_design.md](ai_design/rabuka_bot_design.md) | Consolidated neural architecture and bot design |
| [docs/QR_DECK_SHARING.md](docs/QR_DECK_SHARING.md) | QR code deck sharing guide |
| [android/README_ANDROID.md](android/README_ANDROID.md) | **Android/Termux hosting guide — free multiplayer via cloudflared** |

## License

TBD
