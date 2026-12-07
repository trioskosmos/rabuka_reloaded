# Rabuka Reloaded

A certain school idol collectible card game engine, AI, and web UI — built in Rust and ported to a dozen platforms.

**2,884 cards · 1,097 unique abilities · 5,068+ real-card tests · Rust engine + exact/CRN solver AI**

[ML / GPU Handoff](HANDOFF_ML.md) · [Web UI](#web-ui) · [Console Ports](#target-platforms) · [AI Bot](#features) · [Quick Start](#quick-start) · [Docs](#documentation)

---

## Features

- **Full game rules engine** — all phases (Active, Energy, Draw, Main, Live), all card types, full zone system (hand, stage, deck, waitroom, energy zone, etc.)
- **2,884 real cards** with **1,097 unique abilities** compiled from Japanese card text via a Python extraction pipeline, verified by **5,068+ behavioral tests** (`cargo test --test run_all`)
- **Custom bytecode VM** — compiles abilities into compressed binary opcodes (~34 KB compressed), enabling console targets with <1MB RAM
- **Mathematical + Search AI (`v15` / `v18` / `v19`)** — exact hypergeometric Live-Set solver, transposition-deduped Main DAG, baked ID-free pairwise residual MLP (`models/pair_residual_v2.bin`), and fair-determinization CRN rollouts. See **[HANDOFF_ML.md](HANDOFF_ML.md)** for GPU training & benchmarking.
- **Web UI** — full game board, card browser, deck converter, interactive tutorial, multiplayer via SSE + chat, QR code deck sharing, i18n
- **Memory-optimized** — bytecode VM + struct compaction keeps runtime RAM small enough for retro consoles (as low as 2 MB).
- **Arena & CLI tooling** — `bot_arena` (paired both-seats benchmark + JSONL decision audit), `trace_game`, `harness`, `play_game`, plus platform builds.

## Target Platforms

| Platform | RAM | Status |
|----------|-----|--------|
| **PC / Web** (x86-64, aarch64) | unlimited | ✅ Works |
| **Android** (ARM64 via Termux) | 4GB+ | ✅ Works — native compile, cloudflared tunnel for free multiplayer |
| **Nintendo 3DS** (ARM11 @ 268MHz) | 128MB | ✅ Works |
| **Nintendo Wii** (PowerPC 750 @ 729MHz) | 88MB | 🟡 Code complete — GX FIFO bug blocks Japanese text |
| **PlayStation Portable** (MIPS R4000 @ 333MHz) | 32MB | 🟡 Code complete — font rendering bug |
| **Nintendo DS** (ARM9 @ 67MHz) | 4MB | 🟡 Boots, loads decks, plays — heap exhaustion on ability activation fixed; needs build test |
| **PlayStation 1** (MIPS R3000A @ 33MHz) | 2MB | ✅ Works — full game flow, BIOS vblank event; card data streams from CD |
| **Game Boy Advance** (ARM7TDMI @ 16MHz) | 288KB | ✅ Works — boots & plays full flow via agb object-text rendering; sprite-VRAM crash fixed |
| **Sega Dreamcast** (SH-4 @ 200MHz) | 16MB | ✅ **Works — playable** via wasm→C pipeline (rust→wasm32→wasm2c→sh-elf-gcc); full engine, text UI in Flycast. See `platforms/dc/wasm/` |
| **WebAssembly** (wasm32 headless) | unlimited | ✅ Works — full no_std engine + bytecode VM; headless AI-vs-AI match harness with C ABI (`platforms/wasm/`) |

**Unlikely to work (no Rust/LLVM target):** SNES (5A22), Mega Drive/Genesis (68000), Atari Jaguar (m68k), Philips CD-i (m68k). Portability analysis for 15+ consoles at [engine/PORTS.md](engine/PORTS.md).

### Free Multiplayer Hosting (Zero Cost)

The web UI supports **two free hosting models** for multiplayer:

#### Option 1: GitHub Pages (Frontend) + Render/Fly.io (Backend) — Recommended
- **Frontend**: Static files on GitHub Pages (free CDN, 260 MB card images cached globally)
- **Backend**: Rust server on Render (free tier: 750 hrs/mo) or Fly.io (free tier: 3 shared-CPU VMs)
- **Architecture**: Browser loads UI/images from Pages → API/SSE calls go cross-origin to backend
- **Bandwidth**: ~0 MB on backend (only JSON game state ~2 KB/request); 260 MB served free from GitHub
- **Deploy**: Push to `master` → GitHub Actions builds Docker image → deploys to Render/Fly + Pages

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

# Run all ~5,068 tests
cargo test --test run_all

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
curl -fsSL https://raw.githubusercontent.com/yourusername/rabuka_reloaded/main/android/setup_termux.sh | bash
cd ~/rabuka_reloaded/engine
./start_android.sh
# Share the printed https://*.trycloudflare.com URL with friends!
```

Full guide: [android/README_ANDROID.md](android/README_ANDROID.md)

## Project Structure

```
rabuka_reloaded/
├── engine/            # Core Rust crate (~74K LOC hand-written, 125 source files)
│   ├── src/core/      #   Card data, game state, player, zones, types
│   ├── src/ability/   #   Ability system: effects, conditions, costs, VM
│   ├── src/game/      #   Game setup, display, deck builder, web server
│   ├── src/turn/      #   Turn phases, actions, live phase, triggers
│   ├── src/bot/       #   ISMCTS AI, neural network, determinization
│   ├── src/bin/       #   15 binary targets (harness, bot_arena, trace_game, etc.)
│   ├── tests/         #   Integration tests using real card data
│   └── benches/       #   Criterion benchmarks
├── web_ui/            # Vanilla JS web frontend (63 JS files, 11 CSS)
│   ├── index.html     #   Game board
│   ├── card_browser.html
│   ├── deck_converter.html
│   └── tutorial.html
├── cards/             # Card data & compilation pipeline
│   ├── cards.json     #   Master database of 2,526 cards
│   ├── abilities.json #   936 unique ability definitions
│   ├── compile_cards.py / compile_abilities.py / gen_vm_decoder.py
│   └── ability_extraction/  # 15K-line Python parser
├── platforms/         # Console platform glue
│   ├── 3ds/           #   Nintendo 3DS (working)
│   ├── wii/           #   Nintendo Wii (code complete)
│   ├── psp/           #   PlayStation Portable
│   ├── dc/            #   Sega Dreamcast (playable, wasm→C pipeline)
│   ├── ds/            #   Nintendo DS
│   ├── ps1/           #   PlayStation 1
│   ├── gba/           #   Game Boy Advance (working, via agb)
│   ├── snes/          #   Super Nintendo (no Rust target — dead end)
│   ├── genesis/       #   Mega Drive / Genesis (no Rust target — dead end)
│   ├── jaguar/        #   Atari Jaguar (no Rust target — dead end)
│   ├── cdi/           #   Philips CD-i (no Rust target — dead end)
│   └── wasm/          #   WebAssembly headless harness
├── training/          # PPO training artifacts & scripts
├── docs/              # GitHub Pages site (frontend synced from web_ui at deploy time)
├── tools/             # Image baking, font generation, deck analysis
└── deployment_scripts/# Hugging Face deploy helpers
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

Console build scripts are provided (each lives in its platform folder): `platforms\3ds\build_3ds.bat`, `platforms\wii\build_wii.bat`, `platforms\psp\build_psp.bat`, `platforms\dc\build_dc.bat`, `platforms\ps1\build_ps1.bat`, `platforms\gba\build_gba.bat`. Builds output to `platforms\<platform>\output\`.

**Note:** SNES, Genesis, Jaguar, and CD-i lack Rust/LLVM targets and are not buildable.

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
cargo test --test run_all          # all tests
cargo test --test run_all -- --nocapture  # with stdout
cargo bench                         # Criterion benchmarks
```

## Known Issues

- **DS ability activation** — Heap exhaustion on ability activation was fixed. Needs build test on actual DS hardware to confirm.
- **Dreamcast port** — **SOLVED** via the wasm→C pipeline (was: no LLVM backend for SH-4). `platforms/dc/build_dc.bat` builds engine→wasm→C→SH-4 ELF→bootable .cdi. Same pipeline unlocks Saturn/Jaguar later.
- **Exit code 1** — commands return exit code 1 even on success (breaks CI)
- **Wii GX FIFO** — `GX FIFO error 0x69` during system font rendering; currently falls back to printf console CLI
- **Clippy warnings** — the test target is now free of unused imports/variables (was ~10 files); what remains there is style (doc-list indentation, `map_or`/`Option` idioms, redundant same-type casts). `CardDatabase` / `GameModifiers` still lack `Default` impls, and the lib target carries ~1.6k warnings

## Documentation

| Document | Description |
|----------|-------------|
| [docs/README.md](docs/README.md) | **Start here for docs.** Index of canonical, generated, historical, and archived documents |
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
