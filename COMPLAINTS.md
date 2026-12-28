# Complaints ledger

Running record of things that look wrong, stale, contradictory, or fragile while
reviewing the repository. Started 2026-12-17.

Rules for this file: every entry names its evidence (path, line, command output).
No component gets blamed without a measurement. Severity is about how likely the
item is to mislead a reader or cause wrong behaviour, not how hard it is to fix.

Severity key: **H** = can hide a real defect or produce wrong state, **M** =
misleads maintainers or costs correctness margin, **L** = hygiene / polish.

---

## Open

### C1 - Six different "current test count" numbers (H)

The project's own count of its test suite disagrees with itself:

| Source | Count |
|---|---|
| `README.md:5`, `:14`, `:69` | 6,102 tests |
| `/.out` (captured run, 2026-12-15 18:00) | `6102 passed; 0 failed` for the first binary |
| `engine/tests/TEST_INVENTORY.json` (`n_tests`, `n_test_fns_parsed`) | 6,105 |
| `docs/POST_TECH_DEBT.md:5` (census) | 6,155 tests |
| `docs/POST_TECH_DEBT.md` suite lines (many) | 6,113 passed |
| `.github/workflows/engine-tests.yml` comment | 6,101 already ran |
| raw `#[test]` attributes under `engine/tests/**/*.rs` | 6,121 |
| **measured** `cargo test --tests`, 2026-12-17 | **6,113 passed / 0 failed** across 9 targets |

The measured number is 6,113, so the README is 11 short, the inventory is 8
short, the census is 42 high, and the CI comment is 12 short.

`py -3 cards/test_inventory.py --check` exits 0, so the inventory is "fresh" by
its own definition; the README and the debt ledger are simply not derived from
it. A reader cannot tell which number describes the gate.

Why it matters: "6,102 green" is used as evidence that batches are safe. When
the real count moves and the doc does not, a green claim can describe a suite
that no longer exists.

Fix: make the README count generated from `TEST_INVENTORY.json` (or state a
date-stamped number), and have the ledgers quote one canonical field.

### C2 - README project-structure numbers are stale (M)

`README.md:100-109` describes the tree as it was several refactors ago:

| README claim | Measured now |
|---|---|
| engine "~74K LOC hand-written, 125 source files" | `engine/src` = 207 `.rs` files, 155,150 lines |
| "15 binary targets" | 21 `.rs` files in `engine/src/bin` |
| web_ui "63 JS files, 11 CSS" | 68 JS files (excluding `node_modules`), 11 CSS |

(Counts from `Get-ChildItem ... | Measure-Object` on 2026-12-17.) The source
tree nearly doubled since the README was written; the project structure section
still reads like the old layout.

Why it matters: it is the first thing a new contributor reads, and it
understates the crate by ~2x.

### C3 - Canonical findings ledger says "no open rows" while README lists known issues (H)

`docs/FINDINGS.md:17-20` states:

> ## OPEN
> _No open rows._

But `README.md:182-188` lists open issues: DS ability activation needs hardware
confirmation, Wii GX FIFO error, exit code 1 on success, clippy warnings. Some
may be non-defects or platform notes, but they are not recorded as
`NON-DEFECT`/`COVERED` rows anywhere in the canonical ledger. The ledger's own
contract (`docs/FINDINGS.md:3-6`) says status lives there and nowhere else.

Why it matters: the canonical ledger currently answers "nothing is open" to any
auditor, which is not true of the repository's own README.

Fix: add rows (OPEN/NON-DEFECT per case) or move the README items to a platform
notes doc and link it.

### C4 - `/.out` is a stale, half-finished test capture left at repo root (M)

`/.out` is 881,980 bytes, untracked, last written 2026-12-15 18:00. It starts
with `running 6102 tests`, contains the `run_all` binary's result
(`test result: ok. 6102 passed; ... finished in 7.25s`), and then ends in the
middle of the next binary's output (last lines are unit tests, no final result).

`.gitignore:100` ignores `a.out` but not `.out`, so `git status` shows `?? .out`
forever. Anyone grepping the repo for the latest suite result can pick up a
partial capture from two days ago.

Fix: delete it, or write captures under `test_output/` (already exists) and
ignore root-level `*.out`.

### C5 - FINDINGS.md contains a duplicated sentence (L)

`docs/FINDINGS.md:29-30`:

```
(P11) to keep this ledger navigable. Search that file by ID/keyword;
(P11) to keep this ledger navigable. Search that file by ID/keyword;
```

Looks like a bad merge of the P11 doc split. Minor, but it is the canonical
ledger, so it should not look edited by a script that ran twice.

### C6 - God files keep growing (M)

Largest `engine/src` files by line count (2026-12-17):

| Lines | File |
|---|---|
| 9,016 | `engine/src/game/llcg.rs` |
| 4,012 | `engine/src/core/game_state/modifiers.rs` |
| 3,851 | `engine/src/bin/bot_arena.rs` |
| 3,549 | `engine/src/game/web_server.rs` |
| 3,253 | `engine/src/bot/strategy_v7.rs` |
| 2,870 | `engine/src/bot/solver/main_dag.rs` |
| 2,838 | `engine/src/game/game_setup.rs` |
| 2,722 | `engine/src/turn/phases.rs` |

`llcg.rs` is exempted by user directive (`docs/POST_TECH_DEBT.md:30`), but the
others are regular engine paths. `modifiers.rs` alone is 4k lines in the
recalculation hot path, and `docs/TECH_DEBT.md` already records the related
5-system movement-tracking stack (E1). The debt programme has been splitting
functions (E3/E4/E6), but file-level size is still growing.

Why it matters: review cost and merge conflicts; every concurrent session
touches the same few files (the dirty tree in C8 shows exactly that).

### C7 - Panicking paths remain inside the engine library (M)

In `engine/src` (excluding tests): 7 `panic!`, 80 `.expect(`, 164 `.unwrap()`.

Many are in `src/bin/*` where a panic on bad CLI input is acceptable, but some
are in library code:

- `engine/src/ability/vm.rs:230` and `:260` - `expect("bytecode decompress failed")`
  on the embedded bytecode blob.
- `engine/src/ability/gates.rs:35` - `panic!("Called unwrap_stop on Continue")`.
- `engine/src/ability/effects/move/handlers.rs:702` - `expect("index bounds checked above")`.
- `engine/src/ability/effects/move/source.rs:469` - `expect("matching index within revealed_cards")`.

These are probably invariants, but "probably" is the point: a malformed card or
an unexpected choice sequence aborts the process instead of failing an action.
Each site should be triaged as unreachable-by-construction (debug_assert /
documented) or converted to a refusal.

### C8 - Working tree is a large unreviewable mixture of concurrent work (M)

`git status` on 2026-12-17:

- unstaged: 69 files, +27,765 / -23,937 (engine bin, `engine_c_wip`, DS and
  Jaguar platforms, web_ui card images, tools)
- staged: 37 files, -7,819 (`.workbuddy-ai/memory` deletions, fonts, GBA assets)
- untracked: `.out`, new DS/Jaguar/font bake scripts, hundreds of new card
  images

`docs/POST_TECH_DEBT.md:72-76` was adopted under "tree check: engine/src,
engine/tests, cards clean; dirty concurrent work confined to platforms/ds,
platforms/jaguar/c, platforms/nitro_shared". The current tree is wider than
that note. Nothing here says the work is bad - it says any suite result or
doc claim produced now cannot be attributed to a commit without bisecting.

### C9 - Jaguar status is contradictory across documents (M)

`README.md:36` and `:158` say Jaguar is "unlikely to work" / "not buildable"
(no Rust/LLVM target). Meanwhile `platforms/jaguar` contains a native C build
and artifacts: 15 `.j64` ROMs, 13 `.elf`, 64 `.o`, plus `build_jaguar_win.sh`
(untracked). `docs/POST_TECH_DEBT.md:33` treats the Jaguar port as real enough
that its deletion is "BLOCKED while concurrent jaguar work is dirty in-tree".

Both can be true (Rust target absent, hand-written m68k C port present), but the
README presents it as a dead end while the debt programme schedules its
deletion. Pick one story.

### C10 - docs index misses the current debt document (L)

`docs/README.md` points to `TECH_DEBT.md` as "Technical-debt backlog ... 2026-12-12;
documented only, not fixed by recording". It does not link `POST_TECH_DEBT.md`,
which is the successor programme and states that TECH_DEBT was "closed at D202"
(`docs/POST_TECH_DEBT.md:3`). A reader following the index lands on a closed
ledger.

### C11 - `start.bat` builds into one target dir and launches a binary from another (H)

`start.bat:27` sets `CARGO_TARGET_DIR=%TEMP%\rabuka_target`, then builds with
`cargo build --release --features server --bin rabuka_engine`. But `start.bat:86`
launches:

```
"C:\rust_targets\release\rabuka_engine.exe" web-server %FORWARD_ARGS%
```

So the executable it starts is not the one it just built. On this machine
`C:\rust_targets` is exactly the target path AGENTS.md says fails (the reason
`start.bat` itself moves to `%TEMP%`), so the launch path is either missing or a
stale binary from an older build. Symptom would be "I edited the server and
nothing changed" or a launch failure right after a successful build.

Fix: launch `%CARGO_TARGET_DIR%\release\rabuka_engine.exe`.

### C12 - `start.bat` advertises bots that no longer exist (M)

`start.bat:69-74` prints a bot ladder including `v14`, `v16`, `v13`, `v12`
(and `vbr15` as a diagnostic). The current registry
(`engine/src/bot/registry.rs:116-131`) has 12 kinds: `v7`, `v7plain`, `v8`,
`v8cg`, `v11`, `v15`, `azalea`, `vbr`, `vbr15`, `v18`, `neural`, `random`.
`docs/POST_TECH_DEBT.md:31` records that V12/V13/V14/V16/V19 were deleted in
batch B2. The text also says v15 is "-30% faster than v14", a bot that cannot
be selected any more.

Fix: generate the ladder text from `BotKind::names()` or delete the stale rows.

### C13 - README calls a subset "all tests" (M)

`README.md:69-70` and `:177-178` say `cargo test --test run_all` is "all
tests". `AGENTS.md` (Tests section) says the gate is `cargo test --tests`,
because `llcg_bridge` was extracted to its own test root
(`engine/tests/llcg_bridge.rs`, 299 tests) and further roots are planned.
Following the README skips those tests.

Fix: point the README at `cargo test --tests`.

### C14 - `GameState` remains a 142-public-field god object (M)

`engine/src/core/game_state/mod.rs:177` starts `pub struct GameState`; counting
`pub` fields up to the closing brace gives 142, matching the census in
`docs/POST_TECH_DEBT.md:6-7`. `POST_TECH_DEBT.md:43` dispositions the full
Core/Display split as a multi-week migration and only lands scoped clone wins.
Every new mechanic adds another field and another cross-cutting invariant.

This is recorded debt, not a surprise - but it is the root cause class behind
several other complaints (clone cost, state that must be manually cleared,
search/bot code reaching into display state).

### C15 - The binary count is stated four different ways (L)

- `README.md:106`: "15 binary targets"
- `start.bat:34`: "ALL ~17 [[bin]] targets"
- `engine/Cargo.toml:26`, `:62`, `:70`: "~27 bins", "27 binaries", "~28 binaries"
- actual: 21 `.rs` files in `engine/src/bin` (+ `src/main.rs` as the lib bin)

All are comments/docs, but the Cargo.toml ones are used to justify build-time
decisions (LTO settings, why single-bin builds matter), so a wrong number makes
the rationale look wrong too.

### C16 - Generated test-quality report still flags vacuous tests (L)

`engine/tests/TEST_QUALITY.md` (generated, currently fresh) lists:

- `no_drive` (2): `llcg_bridge.rs::mill_if_subunit_declines_thin_deck` (line
  6038) and
  `.../sayaka_bp5_002_debut_cost_two_from_waitroom_test.rs::sayaka_activation_not_offered_when_waitroom_has_no_cost_two_member`
  (line 106)
- `assert_only_negative` (1): every assertion is a bare `is_err()`/`is_none()`

These are report-only by design, but they are precisely the "passes while
nothing happened" shape AGENTS.md warns about. Each needs a decision: drive the
engine and pin the outcome, or mark it as a documented negative.

### C17 - A known-broken allocator feature stays enabled-able (L)

`engine/Cargo.toml:171-186` documents `fast_alloc` as "currently BROKEN for any
multi-threaded host": the first allocation on a new thread recurses until the
stack dies. It is off by default, but it remains a buildable feature with a
failure mode ("thread 'main' has overflowed its stack") that points nowhere
near the allocator. Either fix it per the note or make enabling it a compile
error until fixed.

### C18 - README documents platform ports whose directories no longer exist (M)

`README.md:27-34` and `:120-131` list Wii, PS1 and CD-i as current targets / tree
entries. `platforms/` now contains only:

```
3ds  dc  ds  gba  genesis  jaguar  nitro_shared  psp  shared  snes  wasm
```

`platforms/wii`, `platforms/ps1` and `platforms/cdi` are gone (Test-Path false),
and `docs/POST_TECH_DEBT.md:33` records their deletion as Batch A. The README
still says Wii is "code complete" and PS1 "Works - full game flow", which now
describes directories that do not exist. `engine/PORTS.md:809` and `:821` also
still document `platforms/wii/` and `platforms/wii/build_wii.bat` as the Wii
build entry point.

Fix: move removed ports to a "removed/history" note, or keep the dirs if the
work is meant to remain buildable.

### C19 - DeckLog import is implemented twice in JS with different rules (M)

Two independent parsers accept the same pasted deck HTML/text:

- `web_ui/js/modals/GameSetupModal.js:9-133` -
  `convertDecklogHtml` handles DeckLog `<span title=...>`, the official site
  `cardno=` form, and generic `ID x N` lines (accepts any id containing `-`).
- `web_ui/deck_converter.html:254-332` - a separate inline copy of the DeckLog
  regex plus a plain-text fallback that only matches `PL!...` ids, with its own
  suffix whitelist (`PR|RM|R|SEC|P|N|AR|L|...`).

So the converter and the game-setup paste box disagree about which decks they
accept (e.g. `HS-`, `N-`, and other series prefixes work in one and not the
other). `docs/POST_TECH_DEBT.md:66` still lists "unify DeckLog parsing (3x JS +
1x Rust)" as TODO. The Rust side (`engine/src/game/deck_parser.rs`) is a third
implementation.

### C20 - Lint suppression is the norm in the engine library (M)

`engine/src` excluding `src/bin` (2026-12-17):

- 141 `#[allow(...)]` attributes, of which **73** are
  `#[allow(clippy::too_many_arguments)]`, 13 `should_implement_trait`,
  5 `box_collection`, 3 `dead_code`.
- 106 `println!`/`eprintln!` outside `src/bin` (23 `alloc_counter.rs`,
  15 `web_server.rs`, 14 `timer.rs`, 14 `main.rs`, 11 `strategy_v7.rs`,
  8 `v7_main.rs`, 8 `main_dag.rs`). Some are entry-point or feature-gated
  diagnostics; the point is that nothing currently distinguishes those from
  leftover debugging.

73 too-many-arguments suppressions is the same disease as the god files (C6):
functions grew instead of being decomposed, and the lint was silenced. Worth a
per-site triage: either introduce a context struct or keep the allow with a
comment naming why.

### C21 - Dockerfile copies a directory that no longer exists (H)

`Dockerfile:45`:

```
COPY --from=rust-builder /build/engine/baked/decks/ /app/engine/baked/decks/
```

`tools/bake_deck_cards.py:228-231` writes `engine/baked/deck_indices.bin` (a
single file, directly under `baked/`); the old per-deck `baked/decks/*.bin`
directory was deleted on 2026-12-14 (`.workbuddy-ai/memory/2026-12-14.md:98`,
"598M -> 443K"). `engine/baked/decks` does not exist locally, and
`engine/build.rs:261` confirms the per-deck indices replaced it.

So `docker build` fails at this COPY, even though `README.md:77-82` advertises
Docker as a supported quick start.

Fix: copy `engine/baked/` (or drop the line - the engine reads the blob via
`include_bytes!` at compile time, so the runtime image may not need it at all).

### C22 - CI path filter references a file that does not exist (M)

`.github/workflows/coverage.yml` triggers on `engine/src/core/card.rs`, but
`core/card` is a directory (`condition.rs`, `data.rs`, `effect.rs`, `mod.rs`,
`watch.rs`) and there is no `card.rs`. GitHub path filters are literal, so a
change to `core/card/effect.rs` - the file holding the 163-field
`EffectFilter` - does not run the coverage/decoder-freshness workflow.

Fix: use `engine/src/core/card/**`.

### C23 - Build and run scripts hardcode one machine's paths (M)

34 occurrences of `C:\rust_targets`, `C:\Users\trios`, or
`/mnt/c/Users/trios` across 26 scripts, including:

- `start.bat:86` (C11)
- `platforms/3ds/build_3ds.bat:153,167,171,172`
- `platforms/gba/build_gba.bat:9,61`
- `platforms/dc/build_dc.bat:29,56` and `link_dc.sh:7-8`
- `engine_c_wip/platforms/cdi/{link_test,probe,sizes}.sh:2-3`
- `tools/{arena_ab,round_robin,sweep_daemon,queue_runner,play}.ps1`

Several of these point at `C:\rust_targets`, the exact target directory
AGENTS.md says cannot work on this machine (rustc's temp-archive deletion is
denied there), so those scripts either run stale binaries or fail at link.
Others embed the repo path, so they only work from this one checkout.

The counts above were measured before 2026-12-18; several platform scripts have
since been fixed (see the correction in C32), and some remaining matches are
comments quoting the old path rather than live code. The surviving instances
are real, but the list is no longer exact.

Fix: use `%~dp0` / `$(dirname $0)` / `${CARGO_TARGET_DIR:-...}` consistently, as
`start.bat` already does for its build step.

### C24 - The action dispatcher silently "succeeds" on unhandled action types (M)

`engine/src/turn/actions/mod.rs:281` ends the main dispatch with `_ => Ok(())`.
`ActionType` has 27 variants (`engine/src/game/game_setup.rs:51-80`); the
dispatcher matches 18 of them explicitly. The remaining 9 fall into `_`:
`DrawCard`, `ChoiceDecision`, `ChoiceSelect`, `ChoiceSkip`, `ChoiceOption`,
`ChoicePosition`, `EnergyCharge`, `PassRemaining`, `Concede`.

Some are legitimately handled elsewhere (`Choice*` via `resume_with_choice`
when a choice is pending, `Concede` at `game_setup.rs:529`), but the arm cannot
distinguish "intentionally inert" from "forgot to implement". A direct caller of
`execute_main_phase_action` (harness, 3DS binary, ISMCTS, web server) passing
`PassRemaining` or `EnergyCharge` gets `Ok(())` and no state change. In a project
whose stated policy is fail-closed `try_*` resolution, this is the one place an
unknown action is treated as success.

Fix: enumerate the intentional no-ops explicitly (as `LiveCardHeader => Ok(())`
already does) and return `Err("unhandled action type ...")` for the rest.

### C25 - Missing comparison operator means ">=", and one card is still stuck in the resulting tautology (H)

`engine/src/ability/util/utility.rs:47-56` treats a missing operator as `>=`.
That is deliberate (`cards/ability_extraction/PARSER_NOTES.md:270-278`: "so a
parser gap does not silently disable an ability"), and the documented cost is
tautological conditions.

The notes then record that it is still live for `PL!N-bp5-010-*` 三船栞子
(`PARSER_NOTES.md:285` and `:288-311`): the clause parses to
`comparison_condition { resource_type: "surplus_heart", negation: true }` with no
count and no operator, the engine does **not** apply `negation` on that path, so
`compare_counts(None, surplus, 0)` evaluates `surplus >= 0` and fires on every
board. A parser-only fix was tried and reverted because it moved the over-fire
from surplus 0-infinity to 1-infinity. The notes say the unpinned case is surplus
**exactly 1** and no test covers it.

So a known wrong behaviour is documented in a notes file while
`docs/FINDINGS.md:17-20` says "No open rows" (C3), and the next person to fix it
must rediscover the ordering constraint from prose.

### C26 - Unknown phase strings pass one gate and fail another (L)

`engine/src/ability/condition/mod.rs:252-257` fails closed on an unrecognised
phase (`[PHASE_GATE] unknown phase ... failing closed`), while
`engine/src/ability/condition/state.rs:311` has `_ => true` for an unrecognised
phase in the temporal-condition path. The comment at `state.rs:277-286` defends
the catch-all for restriction-shaped conditions, but the result is that a
misspelled phase is caught in one evaluator and silently ignored in the other.
A test pinning a bogus phase string through both paths would settle whether the
difference is intentional.

### C27 - Two complete game-client stacks with no shared interface (M)

The web frontend ships two implementations of the same game API:

| Stack | Files | Lines |
|---|---|---|
| Server (HTTP + SSE) | `web_ui/js/services/GameService.js` | 328 |
| | `web_ui/js/services/SSEClient.js` | 70 |
| | `web_ui/js/network.js` (`apiFetch`, backend URL) | - |
| Local WASM | `web_ui/js/services/WasmGameService.js` | 242 |
| | `web_ui/src/workers/gameWorker.js` | 101 |

Both services expose `sendAction`, `fetchState`, `init` and `export` (counted by
name); `Network.startOffline` is a `null` placeholder where the WASM one would
plug in. `docs/POST_TECH_DEBT.md:66` records "Two client stacks ... pick one" as
still TODO, with transport unification explicitly a product decision.

Why it matters: any game-API change has to be made twice, and the offline path
only gets exercised when someone manually flips it - which is how one stack drifts
into rot while the other stays tested.

Measured follow-up: in the current tree the WASM stack is not imported by
anything. `WasmGameService.js` is referenced only by itself, `Network.startOffline`
and `compat.js:98` are `null` placeholders with no callers, and the UI always
talks through `GameService.js` (HTTP/SSE). So the second stack is currently dead
code rather than a live alternative - which makes the duplication cost real and
the benefit zero until something wires it in.

### C28 - Parser audit table records a known engine limitation instead of a pin (L)

`cards/ability_extraction/PARSER_NOTES.md:524`: `per_character` (1 card,
`LL-bp7-001` play cost) - "known limitation: engine selects
count=len(characters) restricted to those names but cannot enforce
exactly-one-per-name; single card, low impact".

AGENTS.md says gaps are fixed end-to-end, never documented around. This is a
one-card gap, so the correct form is either an engine enforcement plus a
behavioural test, or a `FINDINGS.md` row marked `MITIGATED`/`NON-DEFECT` with
evidence - not a table cell in a notes file.

### C29 - `abilities.json` ships a provenance field that is always null (L)

`cards/abilities.json` has `"input_hash": null`. The only writer is
`cards/ability_extraction/extract_card_abilities.py:485`:

```python
"input_hash": None,  # filled by caller if needed
```

and nothing fills it (`cards/build_lib.py:115,189` takes a real `input_hash` for
the generation manifest instead). A field named `input_hash` in the tracked data
file reads as "this corpus is pinned to an input", but it is always empty. Either
populate it from the same digest the manifest uses, or delete it so nobody trusts
it.

### C30 - ~196 MB of untracked build output accumulates under `platforms/*/output` (L)

Measured 2026-12-17:

| Directory | Files | MB |
|---|---|---|
| `platforms/3ds/output` | 21 | 72.0 |
| `platforms/jaguar/output` | 56 | 72.6 |
| `platforms/gba/output` | 4 | 28.2 |
| `platforms/jaguar/c/output` | 5 | 13.6 |
| `platforms/ds/output` | 69 | 9.6 |
| `platforms/snes/output` | 2 | 0.1 |

Only 6 files under `platforms/*/output` are tracked (`DS_PORT_NOTES.md`,
screenshots, `GBA_PORT_NOTES.md`); the rest is ignored build product. This is the
same class as C4/C8: large local state with no retention policy, which makes
"what is actually in the repo" hard to answer without `git ls-files`.

### C31 - One parser text is matched by two rules and only downstream normalization makes them agree (L)

`cards/ability_extraction/tests/test_rule_shadowing.py` measures the real
dispatch surface (1,793 texts) and finds exactly one multi-matched text:
`PL!N-bp3-011-P/R`'s 「…コストが同じ場合…同じことを行う…」, accepted by both
`_set_blade_same_thing_gain` and `_set_blade_equal_gain`. The two raw parses
differ (one carries `duration: live_end`); the full normalize+finalize pipeline
produces the same node. The test rotates the tied rules to prove order
invariance today.

The docstring itself says the correct resolution, if the pipeline stops
equalizing them, is "narrowing a matcher, not hoping the order holds". So the
overlap is a known fragile spot protected by a test rather than removed.

### C32 - Console build scripts default their target dir into the OneDrive tree (M)

**CORRECTED 2026-12-18.** The earlier version of this entry said the three
scripts copy from a hardcoded `C:\rust_targets` without setting
`CARGO_TARGET_DIR`. That is no longer true in the current working tree (all
three files are modified): they now read `%CARGO_TARGET_DIR%` and default it
locally.

- `platforms/3ds/build_3ds.bat:155`:
  `if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"`;
  consumed at `:170-175`.
- `platforms/gba/build_gba.bat:38`: the same default; consumed at `:63`.
- `platforms/dc/build_dc.bat:34` reads
  `%~dp0..\wasm\target\wasm32-unknown-unknown\release\rabuka_wasm.wasm`.

The remaining defect is the default itself: `%~dp0target` sits inside the
OneDrive checkout, and AGENTS.md records that rustc's temp-archive deletion is
denied under OneDrive (and under `C:\`), so a build with no
`CARGO_TARGET_DIR` override still fails. Fix: default to
`%TEMP%\rabuka_<platform>_target`.

### C33 - Jaguar's "ONLY entry point" points at a directory that does not exist (H)

`platforms/jaguar/build_jaguar.bat:9-13`:

```
REM  This is the ONLY entry point. Everything runs under WSL.
set WSL_ROOT=/mnt/c/Users/trios/OneDrive/Documents/rabuka_reloaded/research/jaguar/rabuka_boot
...
wsl -d Ubuntu -- bash %WSL_ROOT%/build_m68k.sh
```

`research/jaguar/rabuka_boot` does not exist (Test-Path false), so step 1 dies.
Meanwhile `platforms/jaguar` actually contains six build scripts
(`c/build_c.sh`, `c/build_jaguar_win.sh`, `wasm/build_boot_rom.sh`,
`wasm/build_engine_cart.sh`, `wasm/run_native_probe.sh`, `build_jaguar.bat`),
so the "ONLY entry point" claim is false as well. The native path
`platforms/jaguar/c/build_c.sh` has its shell assets present
(`wasm/gpu_blob.bin`, `font.S`, `light8x8.fnt` all Test-Path true).

### C34 - Android instructions run `start_android.sh` from a directory that never contains it (M)

`README.md:89-91`:

```bash
cd ~/rabuka_reloaded/engine
./start_android.sh
```

`engine/start_android.sh` does not exist; the script is
`android/start_android.sh`. The same wrong `cd engine` is repeated in the
README's Android guide (`android/README_ANDROID.md:36-37` and `:50-54`) and by
`android/setup_termux.sh:65` ("To start the server, run: cd $REPO_DIR/engine;
./start_android.sh"). README_ANDROID also uses `./start_android.sh` from the
repo root (`:37`, `:54`, `:60`, `:102`), which only works in the packaged
layout where `create_package.*` copies the script to the package root - never in
a normal git checkout.

### C35 - Android setup clones a repository that does not exist (H)

`android/setup_termux.sh:44` and `android/README_ANDROID.md:29,49` use
`https://github.com/yourusername/rabuka_reloaded` (README also requests the
`main` branch, while this repo is `master`-only). The real URL is
`https://github.com/trioskosmos/rabuka_reloaded` (`render.yaml:5`).

A fresh user following the Android guide clones a nonexistent repo. This is
already noted in passing at `docs/TECH_DEBT.md:1820` but was never fixed.

### C36 - `create_package.bat` contains a bash heredoc that cmd.exe cannot run (M)

`android/create_package.bat` ends with:

```bat
cat > "%PACKAGE_DIR%\TRANSFER_INSTRUCTIONS.txt" << 'EOF'
...
EOF
```

`cat` and `<<` are not cmd.exe syntax, so on a normal Windows shell this block
fails (and would run `EOF` as a command). The file is a batch script pretending
to be bash. It also derives the date with `%DATE:~10,4%%DATE:~4,2%%DATE:~7,2%`,
which assumes the US `Day Mon dd yyyy` format and produces garbage on other
locales.

### C37 - Android packaging produces a layout its own instructions do not match (M)

`android/create_package.sh` (Termux shebang, but its header says "Run this on
your PC") copies whole `engine`, `web_ui`, `cards` trees into
`android_package/`, then tars that directory's contents:

```
tar -czf "$PACKAGE_NAME" -C "$PACKAGE_DIR" .
```

so extracting gives `engine/`, `web_ui/`, `cards/`, `setup_termux.sh` at the
current directory. The generated instructions then tell the user
`cd rabuka_reloaded` - a directory that never exists in the archive. The inner
`transfer_to_android.sh` re-tars the same directory with `--exclude=target`, but
the outer tarball has no exclusions, so build artifacts are included. The
Windows `.bat` twin copies the same trees and inherits the layout problem.

### C38 - `pc_relay` defaults point at a nonexistent deck directory (M)

`pc_relay/src/main.rs` declares:

```rust
#[arg(long, default_value = "../cards/decks/")]
decks_path: String,
```

`cards/decks` does not exist (Test-Path false; decks live under `web_ui/decks`
and are baked per platform). Running `pc_relay` with no arguments fails at
`DeckParser::parse_all_decks_from_directory`. The parsed decks are then passed
into `handle_udp`/`handle_websocket` as `_decks`/`_cards` and never used, so the
whole directory is loaded for nothing even when the path exists. The crate also
has no README, no tests, and is referenced only by platform docs saying it
speaks the 3DS `RBKP` wire format (`platforms/ds/README.md:30`). It is a 16.5 KB
binary with no documented way to run it correctly.

### C39 - `research/README.md` documents two of the three vendored trees (L)

The README's provenance table lists `gym-locm` and `SabberStone` with commit
ids. `research/` also contains `ds_github/` - 3,342 files, 41 MB (a BlockSDS
SDK checkout with its own `COPYING` files) - which is not mentioned at all.
The directory is untracked except for the README, so that table is the only
provenance record, and it is incomplete. `platforms/gba/src/link.rs:4` also
points readers at `research/gba_homebrew`, which does not exist.

### C40 - The C port is 64/181 suites green and still the Jaguar deliverable (M)

`docs/archive/PORT_STATUS.md:10-14` (written 2026-12-16) records:

| Gate | State |
|---|---|
| C full sweep `make run-all-tests` (181 suites) | 64 passed / 117 red |
| Finish criteria (`:240-245`) | all unchecked: full C sweep, full Rust suite, Jaguar text visible, bisect ifdefs |

The document is honest and lists the remaining parity work (`:184-236`), but
the Jaguar port - the one platform that cannot be done in Rust - is built on a
C engine where 65% of the suites are red, and the Jaguar result is "boots to
black, text does not present" (`:175-180`). This is a status complaint, not a
new bug: the deliverable is not there yet and the status lives only in this
file.

### C41 - Hundreds of MB of untracked experiment state with no manifest (L)

Two examples measured 2026-12-17:

- `engine_c_wip/zzcorpus/`: 252.4 MB (plus `zzlogs`, `alias*`,
  `choicemeas_*`, `zzctl_fix1` scratch dirs).
- `training/`: 809.7 MB - 2,890 log files plus ~40 model `.bin`/`.pt` files
  (`best.bin`, `cand.bin`, `policy.bin`, many `value_<deck>_<bot>.bin`), with no
  README, manifest, or mapping from file to run. `Get-FileHash` shows 11 of the
  12,899,516-byte files share one MD5 (`8F46F641...`) - `init_v11.bin` plus the
  `_policy.bin` half of every per-deck value file - and two backup pairs are
  duplicates, so roughly 155 MB is exact copies.

Both are gitignored local state and may be intentional, but nothing records what
is safe to delete, and several 12.9 MB files look like copies of the same
network. Same retention-policy complaint as C30.

### C42 - Jaguar wasm scripts depend on a deleted research tree and a wasm target dir nothing builds (M)

Both `platforms/jaguar/wasm/build_boot_rom.sh` and `build_engine_cart.sh` use

```
BJL=$REPO/research/jaguar/new_bjl/bin
...
bzcat "$BJL/allff.bin.bz2" > allff.bin
cat "$BJL/Univ.bin" ...
```

(`build_boot_rom.sh:9,20-21`; `build_engine_cart.sh:16,55-56`). `research/jaguar`
does not exist, so both scripts fail before producing a cart. `Univ.bin` does
exist at `platforms/jaguar/c/Univ.bin` if that is the intended replacement.

`build_engine_cart.sh:17` also reads

```
WASM_SRC=/mnt/c/rust_targets/wasm32-jag/wasm32-unknown-unknown/release/rabuka_wasm.wasm
```

`wasm32-jag` occurs nowhere else in the repository, and `C:\rust_targets` does
not exist on this machine, so there is no documented command that produces this
input. All three wasm scripts hardcode the repo path and `/mnt/c/Emulators/BigPEmu`
as output, and no document references them - they are orphaned scripts with dead
inputs (same family as C33).

### C43 - The DS build packs pre-baked assets without a freshness check (M)

`platforms/ds/build_ds.bat:82-84`:

```bat
REM -d packs the baked/ dir as NitroFS (cards_fronts.bin card art;
REM regenerate with: py -3 ..\..\tools\bake_ds_card_art.py)
"C:\devkitPro\tools\bin\ndstool.exe" ... -d "%~dp0baked"
```

There is no comparison between `platforms/ds/baked/` and its sources, so if
cards, art, fonts, names or ability text changed since the last manual bake, the
ROM silently ships stale data. The tools to regenerate it all exist
(`bake_ds_card_art.py`, `bake_ds_ability_en.py`, `bake_ds_jp_font.py`,
`bake_ds_names.py`, `bake_ds_texticons.py`, `bake_ds_font16.py`,
`bake_ds_icons16.py`), and `platforms/ds/baked/cards_fronts.bin` is currently
modified in the working tree. The 3DS build does gate this (`build_3ds.bat`'s
`:need_bake`); the DS one does not.

### C44 - Eight broken relative links in first-party docs (L)

Swept every relative markdown link outside `research/`, `archive/` and hidden
dirs: 123 checked, 9 missing - 8 first-party (the ninth is inside vendored
`tools/mkpsxiso`). The targets still exist, just moved or deleted:

| Doc | Line | Link | Reality |
|---|---|---|---|
| `docs/BOT_STRATEGY.md` | 58, 1147 | `V8_IMPROVEMENT_LOG.md` | now `archive/V8_IMPROVEMENT_LOG.md` |
| `docs/BOT_STRATEGY.md` | 59, 1148 | `V8_NEXT_METHODS.md` | now `archive/V8_NEXT_METHODS.md` |
| `docs/V15_GAP_WORKLIST.md` | 318 | `BOT_NEXT_ARCHITECTURE.md` | now `archive/BOT_NEXT_ARCHITECTURE.md` |
| `docs/MATH_SOLVER_DESIGN.md` | 10, 28 | `../engine/src/bot/v10_live_solver.rs` | deleted in POST_TECH_DEBT B2 |
| `docs/MATH_SOLVER_DESIGN.md` | 28 | `../engine/tests/unit_tests/bot_solver_tests.rs` | does not exist |

These are the kind of links a reader follows while trying to understand the bot
solver, so they land on a 404 exactly where the design doc points for detail.

### C45 - The C port's artifact verifier fails on a path the main pipeline no longer writes (M)

Running the port's own independent checker:

```
$ cd engine_c_wip && py -3 tools/verify_artifacts.py
FATAL: required artifact missing: cards/build/abilities_gen.rs
       Run: bash tools/regen_all.sh
exit 2
```

`cards/build/abilities_gen.rs` does not exist; the canonical generated file is
now `engine/src/ability/abilities_gen.rs` (exists). `docs/TECH_DEBT.md:421`
records the old duplicate write, and `engine_c_wip/tools/regen_all.sh:97` is the
only remaining producer of the old path. `docs/archive/PORT_STATUS.md:33`
claims "`verify_artifacts.py` passes", which is no longer true on this tree.
`cards/ability_extraction/PARSER_NOTES.md:166-172` still says the C port
consumes `cards/build/abilities_gen.rs`.

So the C port's only independent data-consistency check cannot run unless a
port-specific regen script is executed first, and the Rust pipeline it is
supposed to check against has moved.

### C46 - Standing heart recolour (Q353) is absent in the C engine (M)

Verified by search:

- Rust: `heart_recolour_conversions` is a `GameModifiers` field
  (`core/game_modifiers.rs:378`) applied during constant recalculation
  (`core/game_state/modifiers.rs:840`), during effect resolution
  (`core/game_state/abilities/effects.rs:205,219,245`) and in
  `ability/effects/heart.rs:398-426`.
- C: **0 occurrences** in `engine_c_wip/src`.
  `engine_c_wip/src/ability/effects/state.c:1225` says so in a comment: the
  standing conversion from `heart.rs:389-428` (Q353) "is not ported: C has no
  heart_recolour_conversions".

`PORT_STATUS.md:225-226` lists this as remaining item 12. It is a real
behavioural divergence (a recoloured heart that should persist through the
constant pass does not), not just a missing test.

**RESOLVED (2026-12-28, verified on `985a3a5d`):** C now implements Q353 end-to-end:
`RbMods.recolour` (`RbHeartRecolour`, `rabuka.h:499-506`) is registered in
`state.c::rb_effect_transform_heart_colors`, shifted by the constant pass in
`triggers.c::rb_recalc_constants` (snapshot/shifted per source colour, negative
unshift below snapshot included), and unwound + dropped on expiry through
`RB_REVERT_HEART_RECOLOUR` in `triggers.c::rb_check_expired_effects`. The
`state.c` comment claiming the unwind half was missing is stale. The three
remaining `q353` trace divergences are a **trace-v2 hidden-state gap** (the
`mods.recolour` ledger is not exported/imported on `SYNC`, see
`docs/DIVERGENCE_BURNDOWN_PLAN.md` §F), not a missing C implementation.

### C47 - The C port's "honest audit" overstates stubs, so its 17 is not a parity metric (L)

`engine_c_wip/tools/dep_audit.py` reports:

```
files=49 total_fns=2459 REAL=2058 DONE_SMALL=384 STUB_NOOP=1 STUB_MARKER=13 STUB_EMPTY=3
Depth-1 stubs (implement first, 12): ...
```

Spot-checking the depth-1 list:

- `rb_value_ref_resolve` (`ability/types.c:149-168`) is fully implemented
  (literal / step value / accepted / offset) - flagged `STUB_MARKER` because
  the marker list matches ordinary words like `fallback`.
- `gsc_resolve_card` (`core/game_state_core.c:598-618`) is fully implemented -
  same cause (`placeholder` in a comment).
- `rb_live_can_place_card` (`core/zones.c:639-642`) is `STUB_NOOP` but is a
  faithful mirror of Rust's unconditionally-true `LiveCardZone::can_place_card`
  (the comment explains a previously invented capacity rule), and it has zero
  callers.

So the tool is useful as a worklist but its counts cannot be quoted as "17
unimplemented functions"; at least three depth-1 entries are implemented or
intentionally inert. The port's real parity evidence is the 181-suite sweep
(C40), not this number.

### C48 - The C port's data gate refuses the current tree, so no suite can run (H)

A bounded sweep was attempted with `make t T=parity_mill_deck` (and two others).
The build compiles, then `make data` refuses:

```
DATA GUARD: REFUSING TO INSTALL ../cards/build/abilities_strings.bin
the source blob is 858039 bytes, not the canonical 858019.
  source        ../cards/build/abilities_strings.bin
  source bytes  858039
  dest          src/abilities_strings.bin
  dest bytes    858019
This blob is NOT the one src/core/generated/gen_data.c was compiled against.
Copying it would BYTE-SPLICE the interned string table ...
FIX: bash tools/regen_all.sh
make[1]: *** [Makefile:236: data] Error 1
make: *** [Makefile:379: t] Error 2
```

The tracked `cards/build/abilities_strings.bin` really is 858,039 bytes, while
the committed C tables pin 858,019. Every `make t` exits 2 before a suite
binary runs, so `PORT_STATUS.md`'s 64/181 sweep cannot be reproduced from this
tree without a full `tools/regen_all.sh`. (This also explains C45: the same
regen script is the only producer of the `cards/build/abilities_gen.rs` the
verifier wants.)

### C49 - PORT_STATUS cites suite names that do not exist (L)

`docs/archive/PORT_STATUS.md:199-205` refers to `cce_gaps` and
`hearts_live_start`. `make t T=cce_gaps` answers:

```
make t T=cce_gaps: NO SUCH SUITE: tests/test_cce_gaps.c does not exist.
```

The real names are `parity_cce_gaps` and `parity_hearts_live_start` (from
`make suites`, 181 suites). The Makefile has explicit machinery for exactly
this confusion, but the status document uses the short names anyway.

### C50 - The C port builds with 97 warnings, including silent truncation writes (M)

One library build during the bounded sweep produced 97 `warning:` lines:

| Kind | Count |
|---|---|
| `-Wstringop-truncation` | 40 |
| `-Wunused-function` | 22 |
| `-Wformat-truncation=` | 16 |
| `-Wunused-variable` | 8 |
| `-Wcomment` | 4 |
| `-Wrestrict` | 3 |
| `-Wunused-but-set-variable` | 2 |
| `-Wmisleading-indentation` | 1 |

The truncation warnings are not cosmetic, because the destinations are fixed
buffers used for identity/matching or display:

- `src/ability/effects/rules.c:261` - `prohibition[...]` is 48 bytes, receiving
  up to 96 (`prohibition_effects` likewise at `state.c:1549`).
- `src/ability/effects/rules.c:895` and `:1398` - `heart_options[i]` is 24
  bytes, receiving up to 192.
- `src/ability/choice.c:2308` - Japanese choice description is 64 bytes,
  receiving 73.
- `src/game/game_setup.c:218` redefines `RB_SETUP_MAX_DOUBLE_BATON` to 6 while
  `include/rabuka.h:3830` defines it as 8 (the local value wins in that file).
- `src/ability/condition.c:1068` - `if (cc.score == want) found = 1;
  rb_free_card(&cc);` is flagged as misleading indentation (the free is
  unconditional, which is probably intended, but it reads as guarded).

`PORT_STATUS.md` does not mention the warning baseline at all.

### C51 - Choice ownership disagrees between the typed accessor and the JSON field the web server filters on (M)

Three pieces of one prompt-routing contract:

1. `core/game_state/abilities/choice.rs:16-93` (`get_pending_choice_player_id`)
   - for `pending_loop_protocol` it returns the **opponent of the active
     player** (`:17-24`; the local variable is named `active` but is assigned
     the other seat), with no comment or test explaining why;
   - for the entry-less dummy entry it returns the **active player** (`:58-89`),
     and the long comment at `:47-57` says this fix exists because
     `web_server.rs` DROPS `pending_choice` when `choice_player_id` is missing,
     hiding the prompt from both seats in PVP.
2. `get_pending_choice_json` -> `inject_choice_ability_context`
   (`choice.rs:104-190`) never calls that accessor. It writes
   `choice_player_id` from the queue entry (the empty sentinel for the dummy
   entry), and for `Choice::SelectTarget` - the Rule 12.1 loop offer - there is
   no entry-less branch at all (`to_frontend_json`, `types.rs:758-775`, has no
   player field).
3. `web_server.rs:1220-1228` deletes `pending_choice` unless the JSON
   `choice_player_id` exactly equals the requester.

So the typed owner and the JSON owner can disagree, and for the loop offer the
JSON owner may be absent - which hides the prompt from everyone. There are
**zero tests** mentioning `rule_12_1`, `pending_loop_protocol`, or
`resolve_loop_protocol` in `engine/tests` (grep: no matches), so neither the
seat choice nor the JSON round-trip is pinned.

Fix: decide who owns the loop offer (probably the active player), derive the
JSON field from `get_pending_choice_player_id` instead of duplicating the logic,
and add a two-seat test.

### C52 - Four choice paths skip owner capture, so answer-time code falls back to "what ran last" (M)

`engine/src/ability/resolver.rs:940-956` states that every path offering a
choice must call `capture_choice_owner`, or "the answer-time
`answering_effect` lookup silently degrades to guessing among `current_effect` /
`entry_effect()`". It then names four paths that deliberately do not re-capture:
the reprompt restore, a re-selection offer, the deck-order pick, and the
choice-string offer in `look.rs`.

`answering_effect` (`resolver.rs:433-438`) is `of_pending_choice` ->
`owning_effect`, and `owning_effect` (`:419-424`) is `owner.executing` ->
`gs.entry_effect()`. `owner.executing` is whatever ran last, which the doc itself
says is wrong while a choice waits. The guess is consumed by real routing
decisions - e.g. `choice/select_card.rs:1121-1131` uses
`effect_uses_selected_cards` to decide whether the answered cards become
pending actions - so a wrong guess changes where selected cards go.

Nothing asserts that the fallback equals the choice's true owner on those four
paths, and no test distinguishes them. Either capture the owner on all four
(cheap: it is an `Option` clone) or make the fallback unreachable in answer
paths.

### C53 - Bot documentation still describes deleted bots and modules as current (M)

The registry now has 12 kinds (`engine/src/bot/registry.rs:116-131`: v7,
v7plain, v8, v8cg, v11, v15, azalea, vbr, vbr15, v18, neural, random), and
`docs/POST_TECH_DEBT.md:31,107-108` records the B2 deletions. Current-facing
docs still say otherwise:

| Doc | Line | Claim | Reality |
|---|---|---|---|
| `README.md` | 16 | AI is "`v15` / `v18` / `v19`" | v19 deleted |
| `HANDOFF_ML.md` | 14 | v19 row: `pimc::choose_action_v19`, `V19_MIN_DETS`... | v19 and its driver deleted |
| `MATH_SOLVER_DESIGN.md` | 3-6 | "`v15` is the current rung: `v14` with ..." | v14 deleted; v15 remains but the description is historical |
| `MATH_SOLVER_DESIGN.md` | 10 | links `engine/src/bot/v10_live_solver.rs` | file deleted (also C44) |
| `MATH_SOLVER_DESIGN.md` | 149 | "`v13` stays wired (`BotKind::V13`, CLI `v13`) as a re-runnable ablation" | no V13 in the registry |
| `BOT_STRATEGY.md` | 355-365 | describes `strategy_v2`...`v6`, "v6 current strongest heuristic (2026-08-27)" | modules deleted; v6 was never current this year |
| `BOT_STRATEGY.md` | 488 | references `strategy_v4::choose_action_v4` | module deleted |
| `engine/src/bot/registry.rs` | 28-31 | "`v7`/`v7plain`/`v7rollout` are kept as ablation seats" | v7rollout deleted - the same file's `KINDS` comment (`:117-118`) lists it among the dead generations |
| `engine/src/bot/strategy_v8.rs` | 27-28 | "The next rung, `v9`, replaces the Main phase with an ISMCTS search and has to beat THIS number to ship" | v9 deleted (`registry.rs:117-118`) |

`HANDOFF_ML.md` is the "start here for ML" document, so a reader following it
tries to run a bot that no longer exists.

### C54 - The energy zone's type check is discarded even where it is called (M)

`EnergyZone::add_card(card_id, card_db) -> Result<(), String>`
(`engine/src/core/zones.rs:901-916`) is the one insertion that enforces Rule
7.2 ("Only energy cards can be placed in Energy Zone"). Its only callers are in
`TurnEngine::setup_initial_energy` (`turn/phases.rs:2735-2750`), and both are

```rust
if let Some(card_id) = game_state.player1.energy_deck.draw() {
    let _ = game_state.player1.energy_zone.add_card(card_id, &game_state.card_database);
}
```

The card is already removed from the energy deck when the `Result` is dropped,
so a non-energy card in the energy deck would silently vanish instead of being
rejected. Every other placement uses `add_card_wait` / `push_active`, which do
not check the card type at all:

- `ability/util/utility.rs:461-463` - the generic destination writer:
  `Some(ZoneId::Energy) => player.energy_zone.add_card_wait(card_id)`.
- `ability/effects/energy.rs:50,347` and `move/transport.rs:41` - safe today
  (the cards come from `energy_deck`, or `is_energy` was checked first).

Fix: handle the `Result` at the setup sites (return the card or fail loudly),
and validate in `add_card_wait` or route the generic writer through
`add_card`.

### C55 - `move_from_under_member` reports the requested cards, not the cards it actually moved (L)

`engine/src/ability/effects/move/transport.rs:304-377`:

1. collects `cards_to_move: Vec<(usize, i16)>` from the flat under-member
   indices (`:317-339`),
2. removes each by searching for its id in that slot (`:341-349`) and pushes
   only successful removals into `moved_out`,
3. places `moved_out` (`:366-368`),
4. returns `cards_to_move.iter().map(|&(_, cid)| cid).collect()` (`:376`).

If an id appears twice in `cards_to_move` but only once under the member (or the
second lookup lands after the first removal), step 2 removes one copy while step
4 reports two. Callers then believe a card moved that never left. The return
should be `moved_out` (or step 2 should error on a failed lookup). With today's
unique physical card ids the duplicate case is mostly a fixture concern, hence
L, but the contract is wrong by construction.

### C56 - The "whichever physical zone" remover only knows three zones (M)

`remove_one_from_physical_zones` (`engine/src/ability/effects/move/transport.rs:171-224`)
is documented as taking `cid` "out of whichever physical zone still holds it"
and its caller (`move_from_revealed`, `:227-301`) relies on that before placing
the card via `place_card_in_zone_checked` (which only inserts). But the search
covers only `waitroom`, `main_deck` and `hand` (p1 then p2). It never looks at
`stage`, `energy_zone`, `live_card_zone` or `success_live_card_zone`.

A revealed card that physically sits on the stage (or in energy/live) would
therefore be placed a second time without being removed from its zone - the
exact duplication the function exists to prevent. Whether any corpus ability
reveals a stage/energy card and then moves it from `revealed_cards` is not
established here; the invariant gap is real either way, and the doc comment
should not claim more than the code searches.

### C57 - Rule 10.5.4 (energy in waitroom -> energy deck) is documented but implemented nowhere (M)

`engine/src/core/player.rs:765-767` states, in the refresh comment:

```
Energy deck: does NOT refresh. Energy cards are recycled via:
  Rule 10.5.3 member underneath without a member above -> waitroom
  Rule 10.5.4 energy card in waitroom -> energy deck instead
```

But `refresh()` (`:768-790`) does `waitroom.take_all()` and shuffles **every**
card into `main_deck`, with no type split. `Waitroom::add_card`
(`core/zones.rs:1441-1444`) does no routing either. Searching the engine finds no
waitroom -> energy-deck sweep: the `energy_deck.add_card` sites in
`turn/actions/mod.rs:2347,2386,2447,2486` handle live-zone eviction,
duplicate-member under-cards, invalid energy-zone cards and resolution-zone
cleanup; `ability/cost/handlers.rs:1858-1859` routes paid energy to the energy
deck. None of them reads the waitroom's contents. No refresh test mentions
energy (the refresh-related test files only cover deck refresh).

So either energy can reach the waitroom through a generic move/discard path -
and then refresh silently shuffles it into the main deck - or it cannot, and the
10.5.4 comment is wrong. A debug assertion in `refresh()` (no energy in the
waitroom) or a test would settle which.

### C58 - A Result-returning deck-setup step is discarded at every call site (M)

`DeckBuilder::add_default_energy_cards_from_database`
(`engine/src/game/deck_builder.rs:177-213`) returns
`Err("No energy cards found in database")` when no energy template exists, but
every caller throws the `Result` away:

- `engine/src/main.rs:156,160`
- `engine/src/game/web_server.rs:2774,2778,3367,3371`
- `pc_relay/src/main.rs` (`.ok()` twice)

A failure leaves the deck with zero energy cards and no log line; the game
starts and only misbehaves later (no energy to pay with). The function
deliberately returns a `Result`, so either log internally and make it
infallible, or propagate at these sites.

### C59 - `undo`/`redo` are always registered and never check the session token (M)

Routes are unconditional (`engine/src/game/web_server.rs:3902-3903`):

```
.route("/api/undo", web::post().to(undo))
.route("/api/redo", web::post().to(redo))
```

The handlers (`:1665-1733` and `:1735-1800`) read only the room id
(`get_room_id_from_req`) and the room's `history`/`future` snapshots. They never
call `get_session_token_from_req`, unlike `execute_action` (`:1534`,
`:3442`) or the state view (`:987`), which map the token to a player. In a PVP
room, either participant - or anyone who knows the room id - can POST and
rewind/forward the shared game, mutating both seats' state and bumping the frame
counter.

The E5 gating pass put 8 debug handlers behind `server_debug`
(`docs/POST_TECH_DEBT.md:66`) but these two were not in that set, and
"merge duplicate undo/redo pairs" is still listed as remaining. Beyond
duplication, they need an authorization decision: debug-only or
token-checked/sandbox-only.

### C60 - `import_game` is an ungated destructive stub (M)

`engine/src/game/web_server.rs:2316-2330`:

```rust
/// Import game state from JSON (for replay/debug)
async fn import_game(data: web::Data<AppState>, _req: web::Json<serde_json::Value>) -> impl Responder {
    let mut game_state = lock_state!(data.game_state, write);
    *game_state = crate::game_state::GameState::new(... fresh players ...);
    HttpResponse::Ok().json(serde_json::json!({"success": true, "message": "Import endpoint ready - full implementation pending"}))
}
```

It ignores the payload, wipes the current game to a fresh state, and reports
success. It is registered unconditionally (`:3916`) and is not in the
`server_debug` set, even though its own doc comment says it is for
replay/debug. A stray call loses the running game; there is no way to import
anything.

Fix: gate it with `server_debug`, and return `501 Not Implemented` without
touching state until it actually parses the payload.

### C61 - A known `previous_moved_card` cost reference can abort a legal action (M)

The 400-game corpus fuzz (`bot_arena --games 400 --seed 20261213 --jobs 4
--fuzz-decks`, exit 0, no conservation break) logged exactly one action failure:

```
ARENA game=113 decision=60 action=choose_option failed: Unknown or unresolved cost reference: previous_moved_card
```

`previous_moved_card` is a *known* reference - it is handled at
`ability/effects/move/source.rs:1051-1059,1451,1542`,
`ability/effects/move/selection.rs:97`, `ability/util/per_unit.rs:90`, and 20
corpus abilities use it. The error comes from
`resolve_cost_limit_reference` (`move/source.rs:20-47`): it resolves
`moved.or(recently)` from

```rust
let moved = self.selection.moved_cards.last().copied();
let recently = gs.recently_moved_cards().as_ref().and_then(|cards| cards.last().copied());
```

and when both are empty it returns `Err("Unknown or unresolved cost reference: ...")`.
So a legal action was offered, then aborted because the preceding-moved evidence
was missing at that point. Possible causes: the legality check does not validate
the reference, or this path should read the queued entry's trigger snapshot the
way `moved_fact`/`preceding_moved_pool` do (movement.rs:105-126, 149-179).

The message also conflates "unknown reference" with "known reference with no card
to resolve", which is why this looked like a parser gap at first.

Re-run at 2,000 games (seed 7) reproduces it: **7 occurrences across 6 games**
(game/decision 256/68, 385/78, 438/21, 700/121, 1566/71 and 1566/90, 1879/58).

### C62 - "No resolver found on queue entry" recurred, and its diagnostic is debug-only (M)

The 2,000-game fuzz (seed 7) logged two resolver-less queue entries:

```
ARENA game=1177 decision=53 action=choose_option failed: No resolver found on queue entry
ARENA game=1867 decision=82 action=select_card  failed: No resolver found on queue entry
```

This is a hard queue invariant: a paused prompt must find its resolver on the
current entry. `ability/queue.rs:825-843` documents a previous instance
(constant-context evaluation overwrote a paused state; audit_b15 `6MKTD` game 3
decision 64) and fixes it with a saved-state stack - so these two are another
path with the same symptom.

The error site (`turn/actions/mod.rs:1676-1688`) prints
`[RESOLVER_MISSING] len=... queue=...` only at `log::debug!`, and returns a bare
`Err("No resolver found on queue entry")`. In a normal arena run the dump is
therefore absent from the log, exactly when it is needed. A missing resolver
should carry the queue dump in the error (or log at warn/error), not require
re-running an entire fuzz with debug logging.

### C63 - Half of the corpus-fuzz games end in a stall/no-contest draw (L)

The same 2,000-game run reports:

```
v8 vs random  E2000 games in 9.6s (209.0 gps)
total actions 71706 | avg turns/game 6.0
DRAW TYPES: real 3-3 draws=0 | stall/no-contest draws=1035 | stuck/iteration-cap ends=0 | game timeouts=0
```

1,035 of 2,000 games (52%) end as stall/no-contest rather than a decided game.
Random legal decks may simply be unable to assemble a winning live set, so this
is not proof of an engine bug - but it means the conservation fuzz only exercises
full games half the time, and the stall detector is doing a lot of the
"finishing". Worth separating "decks cannot win" from "engine gives up" (the
stuck/iteration-cap counter is 0, so it is the stall rule, not a cap).

### C64 - CI never compiles the `server` feature (M)

Every workflow runs the default feature set (plus `json_path_test`,
`alloc_tracker`, or `--lib`). Searching `.github/workflows` for
`features server` / `server_debug` returns nothing.

So `engine/src/game/web_server.rs` (3,549 lines), the actix routes, the
`server_debug` gating (C59/C60 live here) and every `#[cfg(feature = "server")]`
module are never compiled by CI. They are only compiled by the Docker image
build that Render runs on deploy - i.e. a server-only compile error or a broken
debug-gate is discovered after deploy, not on the PR. The suite that was run
locally with `--features server` (recorded in `docs/POST_TECH_DEBT.md:95`) is
not in the workflow.

Fix: add one `cargo test --features server --tests --locked` job (or at least a
compile step) to `engine-tests.yml`.

Verified locally 2026-12-17: `cargo test --features server --tests` passes
(6,113 passed / 0 failed, same 9 targets). So this is a coverage-policy gap,
not a current break - but nothing in CI would notice the next one.

### C65 - The only web-UI test is never run, and its run instruction points at a stale path (L)

`web_ui/js/tests/ui_logs.test.js` (10.7 KB) is the only JS test in the repo. Its
header says:

```
Run with: node --experimental-vm-modules frontend/web_ui/js/tests/ui_logs.test.js
```

There is no `frontend/` directory in this repo (the path is
`web_ui/js/tests/ui_logs.test.js`), no `package.json` anywhere, and no workflow
invokes node/npm/jest (grep of `.github/workflows`: no matches). The test is
unwired and its documented command cannot work as written.

### C66 - The WASM harness attributes every frame action to P2 (M)

`platforms/wasm/src/game_api.rs:151` records the acting player as:

```rust
player_id: if self.game_state.active_player().id == "player1" { 0 } else { 1 },
```

Seat ids are `"p1"`/`"p2"` (the enum-backed `PlayerId`/`Seat`; normalisation of the
old `"player1"` spelling is recorded as removed in `docs/POST_TECH_DEBT.md:41`),
so the comparison is never true and `player_id` is always `1` (P2). This is the
same wrong-literal class that `FINDINGS.md` records for the pre-D41 success
replacement default. Every `JsFrameAction` in the WASM replay/audit stream
therefore names the wrong seat.

Fix: compare against `"p1"` or use the seat index accessor.

Update (2026-12-19): the frame-action site is now fixed (`:154` uses
`active_player_index()`), but the SAME wrong literal survives in
`build_state_delta` (`:248`):

```rust
let active_player = if self.game_state.active_player().id == "player1" { 0 } else { 1 };
```

so `JsStateDelta.active_player` is always `1` (P2), and
`WasmGameService.applyStateDelta` copies it into the UI state on every frame.
This site needs the same fix.

### C67 - `get_state_delta` ignores its `since_frame` argument (L)

`platforms/wasm/src/game_api.rs:181-184`:

```rust
pub fn get_state_delta(&self, _since_frame: u64) -> JsValue {
    let delta = self.build_state_delta(None);
    ...
}
```

The parameter is unused, so the API cannot serve an incremental delta no matter
what frame the caller asks for (the worker always passes 0 anyway,
`gameWorker.js:24-26`). Either implement since-frame filtering or drop the
argument so the name does not promise incrementality.

### C68 - Deck construction rules are only enforced by tests (M)

`DeckBuilder::validate_deck_construction` (`engine/src/game/deck_builder.rs:31-84`,
checks 48 members / 12 live / 12 energy and max 4 copies) has **no production
caller**. Grep over `engine` finds it only at its definition and in
`engine/tests/test_modules/rules/deck_construction_test.rs`. No deck-loading path
(`game/deck_parser.rs`, `web_server.rs` `set_deck`, `bot_arena`) calls it, and no
other deck-legality check exists in `engine/src` (the only "maximum 4"/"exactly
48" strings are inside this function).

So an illegal deck (wrong totals, 5+ copies) is accepted by every real entry
point, while a test suite pretends the rule is enforced. Either call it where
decks enter the game (and decide what a sandbox should do), or delete it.

### C69 - The max-4 rule counts printings, not cards (M)

Even where `validate_deck_construction` runs, it keys copies on
`card.card_no` (`deck_builder.rs:47-55`):

```rust
let canonical_card_no = card.card_no.as_ref();
*copies_by_card_no.entry(canonical_card_no).or_insert(0) += 1;
if *copies > 4 { return Err(...); }
```

`cards.json` has 3,008 entries, and **753 base card numbers have more than one
printing** (up to 4; e.g. `LL-E-002` -> `LL-E-002-PR`, `LL-E-002-SD`). The
project's identity rule (AGENTS.md) is that a different rarity suffix is the
same card, so 4x `-SD` plus 4x `-SRL` is eight copies of one card and passes.

The existing test (`deck_construction_test.rs:99-118`) only covers alias
*spellings* of the same printing (lowercase), which `get_card_id` folds to one
template id - it never mixes two printings of one base.

The fuzz sampler already gets this right and documents the rule:
`bin/bot_arena.rs:2252-2255` - "Base = card number without its final `-SUFFIX`
segment, because sibling rarity printings of one number are one card for
deckbuilding (≤4 copies)" - so the validator is the outlier.

Fix: count by the base number (the same folding `card_no_resolve_chain` /
`strip_rarity_suffixes` already implement in `core/card/data.rs:1326-1332`).

### C70 - Four `normalize_card_no` implementations with different semantics (M)

| Location | Behaviour |
|---|---|
| `core/card/data.rs:1278` | fullwidth -> ASCII: `＋`->`+`, `！`->`!`, `－`->`-`, `＊`->`*`, `＃`->`#`; uppercase |
| `core/card_binary.rs:607` | fullwidth -> ASCII: `＋`->`+`, `！`->`!`, `－`->`-`; uppercase; **no** `＊`/`＃` |
| `game/deck_parser.rs:203` | **ASCII -> fullwidth** (`+`->`＋`, `!`->`！`) then strips trailing `＋`/`！` |
| `platforms/nitro_shared/src/card_no.rs:24` | fullwidth -> ASCII incl. `ａ-ｚ`, `０-９`, and `－`/`ー`->`-`; has unit tests |

The first two are near-duplicates that already disagree on `＊`/`＃`; the third
runs in the opposite direction; the fourth is the most complete (it folds the
prolonged sound mark `ー`, which the engine copies do not) but lives in a
separate platform crate. `web_server.rs:2450` uses the deck_parser one for
incoming deck text, while card lookup (`core/card/data.rs:1226`) uses the
data.rs one. Any fix to one silently changes only part of the pipeline. One
canonical function (with the parse-side stripping as a separate helper) would
remove the whole class.

### C71 - `load_two_decks` can panic on the first index and silently returns an empty deck on bad JSON (M)

`engine/src/game/deck_parser.rs:38-53` (serde path):

```rust
let json1 = DECK_CARD_FILES[deck1_idx];              // unchecked
let mut merged = serde_json::from_str(json1).unwrap_or_default();
if deck1_idx != deck2_idx && deck2_idx < DECK_CARD_FILES.len() {  // second IS checked
    let cards2 = serde_json::from_str(json2).unwrap_or_default();
```

- `DECK_CARD_FILES` has exactly 16 entries (`:93-110`), while the project ships
  **1,267** deck files (`web_ui/decks`) and the compact path
  (`decode_deck_cards`, `:54-70`) supports all of them. A serde-enabled host
  caller passing index >= 16 panics on the first deck, while the second index
  is guarded.
- Both JSON parses fall back to an empty deck on error with no log, so a
  corrupt baked file boots a game with no cards instead of failing.

Console callers (`platforms/{dc,gba,psp,jaguar,snes}`) use this function with
menu indices, so the unchecked index is on a real API.

### C72 - Deck directory order is not sorted, but baked deck indices are defined as sorted (L)

`parse_all_decks_from_directory` (`engine/src/game/deck_parser.rs:136-153`)
iterates `fs::read_dir` and pushes decks in filesystem order. The baked blob
index defines index 0 as the first `web_ui/decks/*.txt` **sorted by filename**
(`tools/bake_deck_cards.py:25-26`, and `:203` does `sorted(...)`).

Callers of the unsorted list: `main.rs:109`, `harness.rs:29`,
`profile_target.rs:123`, `rabuka_3ds.rs:25`, `web_server.rs:3769`. No caller was
found that currently cross-references the two index spaces, so this is a latent
mismatch rather than a live wrong deck - but the two lists are both "the decks"
and order silently differs. Sort in the parser to match the bake.

### C73 - Malformed deck lines are silently dropped (M)

`parse_line` (`engine/src/game/deck_parser.rs:215-238`) returns `None` for any
line it cannot parse (e.g. `4x PL!...` without the spaced ` x `, a typo'd card
number, a line with a space in a bare id). `parse_deck_file` (`:126-130`) only
collects `Some` and returns `Ok(DeckList)`, so a deck with five bad lines loads
short with no warning.

Combined with C68 (the validator has no production caller), a mistyped deck is
indistinguishable from a legal one until the game misbehaves. At minimum,
unparseable non-comment lines should be reported (warn or `Err`).

### C74 - A failed ability decode becomes an empty default ability at runtime (M)

`engine/src/ability/ability_store.rs:123-131`:

```rust
fn decode(&self) -> Ability {
    match crate::ability::vm::get_ability(self.0 as usize) {
        Ok(ability) => ability,
        Err(e) => {
            log::error!("AbilityRef::resolve() failed for index {}: {e}", self.0);
            Ability::default()
        }
    }
}
```

A decode error is logged but the caller receives a valid-looking `Ability` with
no effect and no trigger, so the card silently does nothing. This is the one
unchecked item in the pipeline review (`docs/ABILITY_PIPELINE.md:338-342`,
"Still open"), which asks for `Result<Ability, DecodeError>` with the ability
index, not a default.

The decode-fallback audit pins the corpus at zero substitutions
(`ability/vm.rs:80-90`), so this path is for corruption/mismatch - precisely
when continuing with an empty ability hides the problem. It should be an error
(or an explicit compatibility mode), not `default()`.

### C75 - Deterministic card-conservation violation in the corpus fuzz (H)

Command (release `bot_arena`, temp `CARGO_TARGET_DIR`):

```
cargo run --release --bin bot_arena -- --games 2000 --seed 11 --jobs 4 --fuzz-decks
```

Result: exit 1, and it reproduces identically on a second run:

```
ARENA failure recipe written to arena_failure_g172.json (91 actions) ? replay with: cargo run --bin bot_arena -- --replay arena_failure_g172.json
Error: "ARENA game=172 decision=91 action=decision: card conservation violated: card 9283 (PL!S-bp5-016-N): expected 1, found 2 at [\"p2.main_deck\"]"
```

So one physical card (9283, `PL!S-bp5-016-N`, cost 9) exists twice in P2's main
deck at decision 91. This is the DecisionAudit multiset gate - the strongest
correctness check the project has - failing on the current tree. Other seeds are
green (400-game seed 20261213, 2,000-game seed 7), so it is input-dependent, not
a universal break. The fuzz sampler builds legal decks by construction
(48 members + 12 lives, <=4 copies per base number,
`bin/bot_arena.rs:2252-2278`), so this is an engine defect, not an illegal-deck
artifact.

The recipe is `engine/arena_failure_g172.json` (48,746 bytes), but see C76: it
does not replay. The identical failure (game 172, decision 91, card 9283) also
occurs with `--jobs 1`, so it is not a parallelism artifact.

### C76 - The failure recipe the arena writes cannot be replayed, and a diverged replay exits 0 (M)

Following the instruction printed by C75:

```
bot_arena.exe --replay arena_failure_g172.json
  REPLAY game=172 base_seed=11 actions=91 decks 60/60 entries
  REPLAY diverged at action 6: the recorded action is no longer legal, so earlier behaviour changed and the rest of the recipe is unreachable
  (exit code 0)
```

Same result with `--jobs 4` to match the failing run's lane count, and a recipe
written by a serial `--jobs 1` run also diverges at action 6. Yet the original
fuzz command reproduces the failure at the same game/decision deterministically
(C75).

The recipe is not missing the RNG: the arena records a checkpoint at every
decision (`bin/bot_arena.rs:2114-2118`, history entries `{"rng", "action"}` at
`:2154-2157`), writes the full history (`:2197-2203`), and replay restores it
before each action (`:407-415`). So the divergence is in reconstructing the
state around the recorded actions (initial deal/setup), not in the RNG stream.

So the advertised debugging loop is broken: the recipe captures the actions but
not whatever state makes them legal, and the replay process reports divergence
while returning success, so a script cannot tell a failed replay from a
successful one.

Fix: make divergence a non-zero exit, and record whatever is needed for
determinism (per-lane RNG state, deck order, job count) so the recipe reaches
the conservation failure it was written for.

**Root cause (code reading, 2026-12-17):** per-copy card ids are monotonic
(`core/card/data.rs:1013-1019`: `let copy_id = self.next_id; self.next_id += 1`).
The recipe's `copy_id_base` is the lane database's `next_id` at setup
(`bin/bot_arena.rs:3459`, `:3661`), recorded as **3008** - exactly the template
count of `cards.json`. Replay captures `new_copy_id_base = db.next_id` on a
fresh database (`:394`) and remaps recorded ids by
`delta = new_copy_id_base - old_base` (`:423-432`). With both bases at 3008 the
delta is **0**, so nothing is remapped. But the recorded ids (action 6:
`card_id: 9224`) came from a lane database that had already created copies over
many earlier games, while the replay database has only the two rebuilt decks'
copies (roughly 120 ids). The first six recorded actions all carry
`card_id: null`, which is exactly why the first illegal action is number 6.

So the recipe is internally consistent but the replay reconstructs a different
id space. Seeding/padding the replay database to the recorded base before
applying actions (or recording a real old->new id map) would make the recipe
usable again.

### C77 - README advertises a `trace_game` binary that does not exist (L)

`README.md:19` lists the arena/CLI tooling as "`bot_arena` ..., `trace_game`,
`harness`, `play_game`". `engine/src/bin` has 21 binaries and no
`trace_game.rs` (harness, bot_arena and play_game do exist), and a recursive
search for any `trace_game*` file outside `target/` and `.git/` finds nothing.
Either the tool was deleted without updating the README, or it lives somewhere
else.

### C78 - The repository has no license file (L)

`README.md:210` says "License TBD" and there is no `LICENSE`/`COPYING` at the
repo root (root file listing: only docs/config/scripts). The project is
published (GitHub Pages deploy, Render service) and vendors third-party code
under `research/` (which does carry its own licenses). Until a license exists,
reuse and redistribution terms are undefined for the 8,039 tracked files.

### C79 - The Docker build context includes the multi-gigabyte local trees (M)

`.dockerignore` excludes `training/`, `test_output/`, `research/`,
`source_images/`, `.git/`, `.kilo/`, `.opencode/` and
`web_ui/img/cards_webp/`, but not the local dependency/dump trees. Measured
working-tree sizes 2026-12-17:

| Included | MB |
|---|---|
| `tools/` (node_modules + `.venv`, 77k files) | 2,294 |
| `artifacts/` | 830 |
| `platforms/` | 465 |
| `engine_c_wip/` | 279 |
| `docs/` (image-heavy Pages site) | 237 |
| `cards/` | 99 |
| `engine/` | 61 |
| `web_ui/` (without `cards_webp`) | ~35 |

That is roughly **4 GB** sent to the Docker daemon for an image whose final
contents are the server binary, `web_ui`, two JSON card files and deck files.
The Dockerfile's `COPY . .` needs only `engine/`, `cards/`, `tools/bake_deck_cards.py`
and `web_ui/`. Add `tools/`, `artifacts/`, `engine_c_wip/`, `docs/`,
`platforms/*/output/` (and ideally `web_ui/img/` beyond what the server serves)
to `.dockerignore`.

### C80 - The canonical trigger label cannot say which trigger fired (L)

`canonical_trigger` (`engine/src/triggers.rs:146-164`) scans the **whole**
`triggers` string for the first matching needle in a fixed priority order
(debut > live_start > live_success > activation > constant > auto). Both callers
pass the ability's full trigger field, not the trigger being evaluated:

- `ability/resolver.rs:1150-1156` (`self.session.current_ability.triggers`)
- `core/game_state/abilities/mod.rs:58-60` (`ability.triggers`)

So an ability printed with e.g. `ライブ開始時, 登場` is always labelled `debut`,
and `自動, ライブ成功時` always `auto`. The label pairs a `trigger_evaluation`
entry with its eventual `ability_resolution`; that pairing is consistent only
because both sides canonicalize the same string. It cannot distinguish which of
the triggers actually fired, so a future consumer that needs the specific
trigger will read the wrong one for multi-trigger abilities.

### C81 - Choice dedupe keys action 0 differently from every other action (L)

`web_ui/js/components/ChoiceView.js:441`:

```js
const key = item.action.index || JSON.stringify(item.action);
```

`index` is a number starting at 0, so for the first legal action `0 || ...`
evaluates to the JSON string, while every other action is keyed by its numeric
index. The dedupe set (`:439-445`) therefore mixes two key spaces: an action
with index 0 and the same action without an index do not collapse, and two
different index-0 items only collapse if their full JSON is identical.

Fix: `item.action.index ?? JSON.stringify(item.action)`.

### C82 - The QA test index points at six test files that no longer exist (L)

`docs/TEST_AUDIT_PLAN.md:41-64` is the "QA test naming and index" table in the
living maintenance document (`:3-6`), and `:64` requires the table to be
updated whenever a QA test is added or moved. Six of its rows name files that
are absent from the whole tree:

| Line | QA | Listed file |
|---|---|---|
| `:45` | Q163 | `activate_wait_other_group_draw_test.rs` |
| `:46` | Q160 | `miyashita_ai_test.rs` |
| `:57` | Q116 | `dream_with_you_test.rs` |
| `:60` | Q90 | `ll_bp1_001_test.rs` |
| `:61` | Q88 | `action_coverage_test.rs` |
| `:62` | Q89 | `multiname_card_test.rs` |

A repo-wide filename index (all files outside `target/`, `node_modules/`,
`.git/`) has no match, and no substring variant of each stem exists either, so
these are not just shorthand paths: the files are gone (presumably renamed by
the behavior-led re-sort) while the index still presents them as the coverage
for those QA rulings. A reader looking up Q116/Q88/Q89 coverage finds nothing,
and the "remaining edge focus" column describes work on files that cannot be
opened. Fix: repoint each row at the current behavior-led file(s), or drop the
row if the ruling is no longer separately covered.

### C83 - `select_indices` silently drops its own validation error (M)

`engine/tests/helpers/choices.rs:188-194`:

```rust
fn resume_indices(&mut self, indices: &[usize]) -> Result<(), String> {
    if self.select_via_generated(indices).is_err() {
        TurnEngine::resume_with_choice(&mut self.state, None, Some(indices.to_vec().into()))
    } else {
        Ok(())
    }
}
```

`select_via_generated` (`:196-253`) is the only check that a single index is an
index the engine actually offered: it searches the generated `ChoiceSelect`
actions and returns `Err("No ChoiceSelect action with card_indices=...")` when
none matches (`:234-247`). `resume_indices` discards that error and resumes with
the raw indices anyway. The resume path does not re-validate: for a
`SelectCard`, `build_choice_result_select_card`
(`engine/src/turn/actions/mod.rs:1257-1268`) just wraps the indices in
`ChoiceResult::CardSelected` with no bounds or membership check.

The comment at `:204-209` says the single-index arm "keeps generation: it
validates the indices against the generated ChoiceSelect actions, which is test
integrity the fallback does not provide" - but because the error is swallowed,
the validation only holds while it succeeds. A test that answers with an
out-of-range or non-offered index therefore proceeds into the handler instead
of failing at the selection site, where the message would name the available
indices. Fix: fall back only for the `Not a SelectCard choice` case and
propagate every other error.

### C84 - `assert_conditional_optional` passes when the prompt has no options (L)

`engine/tests/helpers/assertions.rs:42-47`:

```rust
if let Some(ref opts) = options {
    assert_eq!(opts.len(), expected_opts.len(), "Option count mismatch");
    ...
}
```

When `Choice::SelectTarget { options: None, .. }` is pending, the whole
comparison is skipped, so a test calling this with a non-empty
`expected_opts` passes even though the engine offered no options at all - the
exact "prompt shape changed but the assertion still passes" failure the helper
exists to catch. Fix: when `expected_opts` is non-empty, require `options` to be
`Some` (`let opts = options.as_deref().expect(...)`).

### C85 - The "committed" PGO profile is git-ignored and untracked (M)

`docs/PERF_ENGINE_COMBINED.md:23-25` says the canonical build is the PGO build
and "the profile is committed at `engine/pgo/merged.profdata`". It is not:

```
$ git ls-files engine/pgo          # (no output)
$ git check-ignore -v engine/pgo/merged.profdata
.gitignore:319:engine/pgo/*.profdata      engine/pgo/merged.profdata
```

The file exists on disk (1,918,000 bytes) but `.gitignore:319` excludes it, so a
fresh clone has no profile and the documented canonical build cannot be
reproduced. Either the profile should be tracked (it is ~1.9 MB) or the doc and
the PGO build instructions should say it must be regenerated locally.

### C86 - The test "watchdog" is a fixed 300 s wall-clock kill, not a hang detector (L)

`engine/tests/helpers/mod.rs:69-84` starts one thread per test binary that
sleeps for `RABUKA_TEST_TIMEOUT_SECS` (default 300) from the first
`load_real_database` call and then `std::process::exit(101)` with
`"a test is hung; aborting the test binary"`. It never observes test progress
and is never reset, so a binary that is merely slow - a debug build, a
single-threaded run, or a slow CI runner - is killed with a message that
diagnoses a hang. No workflow or script sets the override: a repo-wide search
finds the variable only in this file. The full suite currently finishes under
the cap here, but the default is a whole-binary execution budget, not an
inactivity timeout.

### C87 - The Pages deploy's fallback backend URL is a dead placeholder (M)

`.github/workflows/deploy-pages.yml:96` injects the backend URL as

```
BACKEND_URL="${{ secrets.RABUKA_BACKEND_URL || 'https://your-rabuka-server.onrender.com' }}"
```

The real Render service is named `rabuka-server` (`render.yaml:3`) and lives at
`https://rabuka-server.onrender.com`. Measured 2026-12-17:

```
https://your-rabuka-server.onrender.com/health -> 404
https://rabuka-server.onrender.com/health       -> 200 OK
```

So whenever the `RABUKA_BACKEND_URL` secret is absent, the deployed Pages build
points every player at a host that returns 404, while the live backend answers
`/health` with 200. The placeholder looks like a filled-in default, which makes
the failure hard to spot. The frontend already knows the real host: its own
fallback is `'https://rabuka-server.onrender.com'`
(`web_ui/js/network.js:25-28`), so the workflow's placeholder is the odd one
out. Fix: use the real service URL as the fallback (or fail the deploy when the
secret is missing).

### C88 - The ML handoff calls one test target "the full suite" with a stale count (M)

`HANDOFF_ML.md:36`:

```
cargo test --test run_all          # Full suite (~5,068 tests, ~5s after build)
```

`--test run_all` runs exactly one of the nine test targets; the project gate is
`cargo test --tests` (AGENTS.md), measured at 6,113 passed across 9 targets
(C1). Even `run_all` alone is larger than the quoted number - `docs/TECH_DEBT.md:3879`
records `run_all 5593` in a suite breakdown. A reader following the handoff
gets a partial suite and a count that is 1,045 tests short, so "green" there
does not mean the gate is green. The same partial command is repeated for the
parser workflow at `HANDOFF_ML.md:134`.

### C89 - The handoff's inventory check fails on a fresh clone (M)

`HANDOFF_ML.md:38` says to run `python3 cards/test_inventory.py --check`, but
the files it checks are untracked generated artifacts (`.gitignore:135-145`),
so they do not exist after a clone. Measured on this tree with one generated
file temporarily removed (then restored):

```
$ mv docs/ABILITY_MATRIX.md /tmp/ && py -3 cards/test_inventory.py --check
CHECK FAIL: docs\ABILITY_MATRIX.md missing
exit code: 1
```

The coverage workflow knows this and runs `python cards/test_inventory.py`
before `--check` (`.github/workflows/coverage.yml:45-52`); the handoff omits the
generate step. Fix: document the two-command sequence (or make `--check`
generate into a temp dir and compare).

### C90 - The handoff's card-data counts are stale (L)

`HANDOFF_ML.md:129` says "`cards/cards.json` (2,884 cards) →
`cards/abilities.json` (1,097 unique abilities)". Measured 2026-12-17:

- `cards/cards.json` has **3,008** entries (124 more than documented).
- The parser corpus validation reports **1,143 unique abilities** across 2,461
  abilities on 1,909 cards (the "Validation complete: 0 issues found" run
  recorded in this ledger), 46 more than documented.

The same paragraph also describes `cards/build/abilities.bin.z` as "baked into
the Rust binary by `engine/build.rs`"; the actual `include_bytes!` lives in
`engine/src/ability/abilities_gen.rs:15`, with `engine/build.rs` only checking
freshness. None of this blocks a reader, but these are the numbers ML
onboarding uses to size the corpus.

### C91 - The WASM serialization API is documented as zero-copy but copies twice (L)

`platforms/wasm/src/game_api.rs:197-205` labels `serialize()` "Zero-copy
serialize: returns Uint8Array view into WASM memory", yet it ends with
`buffer.clone()` - a full copy of the serialized state out of the thread-local
buffer. `serialize_ptr` (`:207-221`) is documented as "return raw pointer +
length for true zero-copy", but it also allocates a new `Uint8Array` and
`copy_from`s the buffer into it; the returned object carries the array, not a
pointer.

So neither function is zero-copy, and the "advanced" one has the same cost plus
an object allocation. A caller choosing between them for performance reasons is
being misled. Fix: either implement the documented view (return the pointer and
length, and let JS wrap WASM memory) or correct the comments to say both copy.

### C92 - Importing the extractor closes pytest's capture stream (M)

`cards/ability_extraction/extract_card_abilities.py:30-34` runs at import time:

```python
try:
    sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8", errors="replace")
except (AttributeError, io.UnsupportedOperation):
    pass
```

It replaces the global `sys.stdout` unconditionally (the comment says it is
about cp932, but there is no encoding check). Under pytest, `sys.stdout` is the
capture object; the new wrapper takes ownership of its buffer and closes it
when collected, so pytest itself crashes while reading its capture file.

Measured:

```
$ py -3 -m pytest cards/ability_extraction/tests -q
1 failed, 66 passed, 3 errors in 4.37s
FAILED .../test_rule_shadowing.py::test_shadowed_rules_do_not_change_the_parse
ERROR at teardown ... ValueError: I/O operation on closed file   (tempfile.py:520)
```

The same test passes when run the way its docstring says
(`py -3 cards/ability_extraction/tests/test_rule_shadowing.py` ->
`2 passed, 0 failed`), and the other Python test files pass under pytest (66
passed). So the failure is the import-time stream rebinding, not the test.
`cards/ability_extraction/gap_report.py:20` repeats the same pattern.

Fix: use `sys.stdout.reconfigure(encoding="utf-8", errors="replace")` when the
stream supports it (no new object, no ownership transfer), or only wrap a real
console stream, never a runner's capture object.

### C93 - A bad `V15_PAIR_RESIDUAL` path silently disables the residual (M)

`engine/src/bot/solver/pair_residual.rs:105-112`:

```rust
if let Ok(path) = std::env::var("V15_PAIR_RESIDUAL") {
    ...
    let bytes = std::fs::read(&path).ok()?;
    let net = parse_net_bytes(&bytes, &path)?;
    ...
}
```

A path that does not exist, is unreadable, or has the wrong length makes
`load_net()` return `None` with no message (`parse_net_bytes` prints only for a
length mismatch, and the read error is discarded entirely). Every caller then
sees `is_active() == false` / `eval_pair_residual() == 0.0`, i.e. the same state
as `V15_NO_PAIR_RESIDUAL=1`. An A/B benchmark that is supposed to compare a
newly trained residual against the baked one silently measures plain `v15`
instead, and the only clue is the missing `v15 pair_residual loaded from ...`
line. Fix: print a warning naming the path and the error on read/parse failure
(or return an error instead of `Option`).

The same silent pattern exists for `V15_COMPACT_VALUE` in
`engine/src/bot/solver/main_dag.rs:189-207`: `std::fs::read(&path).ok()?`
returns `None` on a missing/unreadable file, while the wrong-length case does
print a message.

### C94 - Duplicated sentence in the canonical findings ledger (L)

`docs/FINDINGS.md:27-31`:

```
_Closed-incident write-ups were archived to
[archive/FINDINGS_CLOSED.md](archive/FINDINGS_CLOSED.md) on 2026-12-12
(P11) to keep this ledger navigable. Search that file by ID/keyword;
(P11) to keep this ledger navigable. Search that file by ID/keyword;
status remains here. ...
```

The fragment "`(P11) to keep this ledger navigable. Search that file by
ID/keyword;`" appears twice. It is only a merge/edit slip, but this file is
declared the canonical status authority, so it should not read as a half-applied
edit.

### C95 - The deck-profile cache key is not invariant: cards under members are skipped (L)

`engine/src/bot/solver/deck_profile.rs:66-68` claims the hash is stable because
"Cards move between main_deck / hand / stage / waitroom / live zones during a
game, so summing per-card hashes gives the exact same deck key on every turn!"
But the feed and the scan (`:86-106`, `:176-196`) walk only `p.stage.stage` -
the three top cards. Cards placed **under** a member
(`MemberStage::get_under_cards`, `engine/src/core/zones.rs:525`) are in no
visited zone, so the multiset changes as soon as an effect puts a card under a
member. The energy zone is also skipped, but that is harmless because energy
cards contribute nothing to the profile.

Effect: the cache key changes mid-game and the profile is recomputed from a
subset of the deck (for example `live_cnt` and `energy_ramp_count` shrink when
those cards go under a member), so the archetype and the Mulligan weights at
`mulligan.rs:347-369` can change because of a zone move, not because the deck
changed. Fix: feed and scan `stage.get_under_cards(area)` for the three areas
(or document that under-cards are deliberately excluded and drop the invariance
claim).

### C96 - `env_f64` documents clamping but silently discards out-of-range values (L)

`engine/src/bot/solver/variant.rs:84-92`:

```rust
/// Read a `f64` env knob, clamped to `[lo, hi]`, falling back to `default`.
pub fn env_f64(name: &str, default: f64, lo: f64, hi: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|w| (lo..=hi).contains(w))
        .unwrap_or(default)
}
```

An out-of-range value is rejected and replaced by `default`, not clamped to the
boundary: `V18_RACE_Z=99` yields the default `1.75`, not `5.0`, and a negative
value yields the default rather than `0.0`. Every tuning knob listed in the
`env_f64` call sites (`pimc.rs:265-1469`, `main_dag.rs:1030`,
`live_game.rs:1158`, `belief.rs:642-685`) therefore silently ignores a typo or
an extreme A/B arm. Fix: either `.clamp(lo, hi)` as documented, or change the
doc to say out-of-range values fall back to the default (and warn).

### C97 - Five tracked smoke captures are empty or invalid JSON and unreferenced (L)

A parse of every tracked `*.json` (138 files) with a UTF-8/CP932/BOM-aware loader
leaves five files under `engine_c_wip/` broken:

| File | Size | Problem |
|---|---|---|
| `engine_c_wip/smoke_action.json` | 0 B | empty |
| `engine_c_wip/smoke_version.json` | 0 B | empty |
| `engine_c_wip/smoke_init.json` | 2,586 B | invalid JSON at char 159: `"card_no":"LL-bp4-001-R・・,"name"` - the closing quote is missing and the text is mojibake |
| `engine_c_wip/smoke_state.json` | 2,586 B | same corruption as `smoke_init.json` |
| `engine_c_wip/smoke_status.json` | 87 B | valid (UTF-8 BOM) |

`git grep` finds no tracked reference to any of the five names, so they are not
fixtures anything reads. The other 133 tracked JSON files parse. Either repair
or delete the captures; committing empty and half-written files invites a reader
to treat them as expected output.

### C98 - A tracked engine test file is empty (M)

`engine/tests/test_modules/jidou/ability_watch/influence_ability_live_start_by_debut_revealed_blade_pl_pb2_007_l_test.rs`
is tracked and **0 bytes** (added in `be1685bb`, "wip(engine,c): parity sweep
..."). The test harness compiles it as a module, but it contributes no test and
covers none of the card behaviour its name claims. A reader scanning the
module list sees a PL!SP-pb2-007-L live-start test that does not exist, and the
inventory cannot distinguish it from real coverage. Fix: delete it, or write
the test it names.

### C99 - Live-card-set replacement draws do not refresh mid-draw (M)

`engine/src/turn/phases.rs:1529-1542`: after moving `placed` Live cards from
hand to the Live zone, the code draws the same number back with

```rust
for _ in 0..placed {
    let _ = player.draw_card();
}
```

`Player::draw_card` (`engine/src/core/player.rs:712-717`) only calls
`main_deck.draw()`; it does not perform the Rule 10.2.2.1 refresh when the deck
is empty. The `let _` discards the `None` that signals an empty deck. Refresh
does eventually run - `check_timing` calls `refresh()` for both seats
(`engine/src/turn/actions/mod.rs:2148-2154`) when `advance_phase` moves to the
Performance phase - but by then the draw loop is over, so any replacement draw
that happened after the deck emptied is simply lost: the player sets N Live
cards, draws fewer than N, and the later refresh refills the deck without
replaying the missed draws.

Fix: draw through a helper that refreshes between draws (the same pattern
`perform_cheer_check` uses at `core/game_state/tracking.rs:124-153`).

### C100 - Choice settlement in Main search silently gives up after 8 steps or on error (L)

`engine/src/bot/solver/main_dag.rs:1549-1592` (`settle_main_clone_fast` and
`settle_main_clone`):

```rust
for _ in 0..8 {
    if !sim.has_pending_choice() { break; }
    let acts = game_setup::generate_possible_actions(sim);
    if acts.is_empty() { break; }
    let act = ...;
    let _ = crate::bin_common::execute_and_settle(sim, &act);
}
```

Two failures are hidden. If `execute_and_settle` returns `Err`, the error is
discarded and the loop retries on the same pending choice up to 8 times before
falling through, so the clone can be left mid-choice with no diagnostic. And a
legitimate choice chain longer than 8 (a compound effect with several prompts)
is also cut off at 8. Every caller then evaluates or expands from a state that
still has a pending choice, without knowing settlement was incomplete. Fix:
break/return on `Err` (logging it), and loop until no choice remains with a
much higher safety bound that reports when it is hit.

### C101 - Solver caches outlive a game and are keyed without the deck identity (M)

Two thread-local caches in `engine/src/bot/solver/pimc.rs` persist across games
in the same worker thread and key only on mutable state, not on the decklist:

- `LIVE_CRN_CACHE` (`:1195-1207`, `:1417-1420`) keyed by
  `(turn_number, me, is_first_attacker, hand.cards, opp_live_zone_len)`.
- `MULL_CACHE` (`:1430-1449`, `:1549-1550`) keyed by
  `(me, is_first_attacker, hand.cards, main_deck.cards.len())`.

`bot_arena` lanes are long-lived threads that pull many games off a shared
counter (`engine/src/bin/bot_arena.rs:3128`, `:3163-3200`), and nothing clears
these caches at game start. Two different games with the same seat, same hand
and same deck length therefore reuse the previous game's mulligan mask or Live
portfolio - the cache cannot tell that the deck contents changed. This is
especially reachable under `--fuzz-decks`, where consecutive games use
different decks.

Fix: include a deck multiset hash (the profile code already builds one) in both
keys, or reset the caches when a game starts.

### C102 - Belief pool cancellation keys on the printing, not the card identity (L)

`note_spent_live` (`engine/src/bot/solver/belief.rs:32-38`) stores a spent Live
under `card.card_no`, and `note_mirror_live` (`:94-99`) cancels a mirror-pool
Live only when that exact string is present. But `card_no` carries the rarity /
printing suffix (`PL!SP-sd1-026-SD` vs `PL!SP-sd1-026-SRL`, or `-R` vs `-P`),
and the project's own rule is that the same base number with a different
suffix is ONE card (AGENTS.md; `CardDatabase::normalize_card_no` exists at
`engine/src/core/card/data.rs:1278` for exactly this).

So if the opponent spent a Live printed with a different suffix than the copy
in `me`'s mirror pool, the depletion correction does not remove it: the pool is
over-counted by one Live, `remaining_lives` is too high, and the starvation
ratio/pass probability is biased back toward "opponent can still perform".
The doc comment at `:30-31` says instance ids cannot be used because the seats
own different copies - the same argument applies to the printing suffix.
Fix: key both maps on the normalized base card number.

### C103 - `V14_NO_FORCE_JUNK` is honoured in one portfolio builder but not its twin (L)

`build_adversarial_portfolios` reads the ablation and applies it
(`engine/src/bot/solver/live_game.rs:1493-1495`):

```rust
let no_force_junk = variant::env_once!(bool, std::env::var("V14_NO_FORCE_JUNK").as_deref() == Ok("1"));
let (fold_junk, fold_gain, fold_cycled_lives) = if let Some(ref ctx) = junk_ctx {
    ctx.select_for_fold(max_slots, total_hand_lives, i_am_first && !no_force_junk)
```

The parallel fold-selection in the leaf evaluator
(`evaluate_live_phase_value_v14_ext_with`, `:1837-1850`) passes `i_am_first`
unconditionally:

```rust
ctx.select_for_fold(max_slots, total_hand_lives, i_am_first)
```

The UI ranking path also forces unconditionally
(`ranked_live_portfolios`, `:2246`: `junk_ctx.select(max_slots,
total_hand_lives, i_am_first)`). A repo-wide search finds
`V14_NO_FORCE_JUNK` only at `:1493`, so the flag never affects the leaf used
inside `main_dag` or the UI eval. An A/B run of this ablation therefore measures
a mix: the adversarial live-set solver honours it, the other two call sites do
not. Either thread the flag through all three or document that it is scoped to
the adversarial solver only.

### C104 - The Main-DAG transposition key fingerprints modifiers by count only (L)

`MainStateKey` (`engine/src/bot/solver/main_dag.rs:469-488`) is the visited-set
key for the Main search (`:2254-2255`, `:2427-2430`, `:2477-2480`,
`:2926-2927`, `:3002-3004`); a key already in the set causes the branch to be
skipped without evaluation.

One field is built as

```rust
score_mods: (gs.mods.heart_modifiers.len() + gs.mods.blade_modifiers.len()) as u16,
```

(`:549`). That is the *number* of active modifiers, not their contents or
targets: two branches with one +2 blade on different members, or a +2 heart
replacing a +2 blade, produce the same `score_mods` and collapse into one
transposition node. The key also casts energy/hand/waitroom counts to `u8`
without saturating (`:542-548`), though those counts are small today.

This cannot produce an illegal game state - it only makes the search skip a
distinct branch and reuse the first branch's position in the ranking. Fix: hash
the sorted `(card_id, kind, value)` modifier entries, or drop the field and
document that modifiers are deliberately not part of the key.

### C105 - Explicitly branched Main states are never inserted into the visited set (L)

`engine/src/bot/solver/main_dag.rs:2348`:

```rust
let is_new = explicitly_branched || visited.insert(c_key);
```

`||` short-circuits, so when `explicitly_branched` is true the
`visited.insert(c_key)` call never runs. Every child produced by the
`V15_CHOICE_BRANCH` expansion is therefore treated as new (and pushed to
`root_children` at `:2354-2356`) even if an identical `MainStateKey` was already
explored, and - worse for the dedupe's purpose - the key is never recorded, so
a later non-branched state with the same key is not skipped either.

This only costs search budget and can double-count a state in the Pass-2
ranking; it cannot produce an illegal state. Fix: insert unconditionally, e.g.
`let seen = visited.insert(c_key); let is_new = explicitly_branched || seen;`
(or `let _ = visited.insert(c_key);` before the `||`).

### C106 - The "reference" Python LZ77 decoder accepts an invalid back-reference (L)

`tools/check_lz77.py:38-46` decodes a back-reference as

```python
length = (b0 >> 4) + 3
offset = (((b0 & 0x0F) << 8) | b1) + 1
for _ in range(length):
    ...
    out.append(out[di - offset])
```

with no `offset <= di` check. Python's negative indexing then reads previously
unwritten bytes instead of failing. The Rust decoder this script is documented
as the reference for (`platforms/gba/src/card_art_gen.rs:104-107`) does reject
it (`if offset > di { ok = false; break 'outer; }`).

Measured with a crafted stream (`declared=4`: literal `A`, then offset 2 at
`di=1`):

```
$ py -3 lz77_probe.py
python check_lz77 accepted invalid stream -> b'AAAA'
```

So a corrupted baked blob can decode to plausible non-zero bytes in the checker
while the runtime decoder refuses it - the checker would report success on
exactly the malformed case it exists to catch. Fix: add the same
`assert offset <= di` the round-trip mirror already has
(`tools/check_lz77_roundtrip.py:50`).

### C107 - The deck baker parses comment prose as card entries (L)

`parse_deck_file` (`tools/bake_deck_cards.py:91-109`) treats every line that
does not match a `Nx card` / `card xN` pattern as a bare card number; it never
skips `//` or `#` comments. `deck_card_indices` (`:123-140`) then drops whatever
does not resolve, so today nothing breaks - but only because no comment text
happens to equal a real card number.

Measured over all 1,267 decks on 2026-12-17 (probe that imports the baker's own
functions, no files written):

```
deck files: 1267
distinct unresolved card numbers: 19
  starting with // : 19
  NOT comments     : 0
```

All 19 are prose lines from `aqours_azalea.txt` such as
`// TURN 3: STAGE ...` that are being fed through the card resolver. A comment
that quotes a card number would be silently added to the deck, and the
`unresolved` count at `:225-226` is only printed, never fatal. Fix: skip
comment lines in `parse_deck_file` and assert `unresolved == 0` afterwards.

### C108 - `card_usage.py` reports the last line's quantity, not the deck total (M)

`tools/card_usage.py:96-99`:

```python
deck_cards = {}
for cno, q in entries:
    deck_cards[da.base_no(cno)] = (cno, q, db.get(da.norm_no(cno)))
```

The key is the base card identity (`base_no` strips the printing suffix), but
the value is overwritten instead of accumulated. A deck that lists the same card
on two lines - two printings, or a `P` and a `P＋` - keeps only the last line's
quantity, so the `qty` column and the JSON report under-count it.

Measured over all 1,267 decks on 2026-12-17 with the tool's own
`parse_deck`/`base_no` (probe only, no writes):

```
decks: 1267
decks with duplicate BASE identities: 497
extra entries collapsed by last-wins (sum v-1): 2208
  10003.txt [('PL!HS-BP5-006', 2)]
  101PNG.txt [('PL!N-BP4-010', 4), ('PL!N-BP7-011', 2)]
```

39% of decks are affected. The play/offer counters are deliberately keyed by
base identity too (`:62`), so those aggregate correctly; only the quantity is
lost. Fix: sum `q` when the key already exists (and keep the first or best
printing for the name lookup).

### C109 - `rare_deck_arena.py` defaults to an input that is not in the repository (L)

`tools/rare_deck_arena.py:25`:

```python
DEFAULT_DECKS = ROOT / "tools" / "decklog" / "decks.jsonl"
```

`tools/decklog/decks.jsonl` is git-ignored (`.gitignore:289`; `git ls-files`
returns nothing for it), so it exists only on a machine that has scraped Decklog
raw data. A fresh clone running the documented command

```
python tools/rare_deck_arena.py --out engine/test_output/rare_deck_batch.json
```

fails with `FileNotFoundError` before printing anything useful. The tracked
counterpart is `tools/decklog/decks.txt` (compact `CARD-ID x QTY` lists), which
this tool does not read. `tools/decklog/make_train_set.py:25` opens the same
untracked `decks.jsonl`. Fix: default to a tracked input, or detect the missing
scrape and print the `scrape_decklog.py` instruction.

### C110 - Two corpus readers stop at the v6 layout and cannot read current v8 files (M)

The collector writes, per step, the v7 admissibility mask (`u64`, 8 bytes) and
the v8 optional search-target block (`has_search_pi: u8`, then
`search_value: f32` + `n_actions` f32s when set) after the fields the readers
know: `engine/src/bin/ppo_collect.rs:1748-1771` (`TRAJECTORY_VERSION = 8` at
`:211`).

- `tools/value_probe.py:52-55` skips only the v5 byte and the v6 oracle block.
- `tools/probe_corpus.py:60-61` does the same (it parses `done, seat,
  opp_next_type`, then the oracle block).

Measured on a current corpus (`training/value_5CP3Z_idou_v8.bin`, header
`magic=0x5242504B version=8 state_dim=2940 action_dim=201 oracle_dim=132`):

```
$ py -3 tools/value_probe.py training/value_5CP3Z_idou_v8.bin
training/value_5CP3Z_idou_v8.bin: state_dim drift at step        (exit 1)

$ py -3 tools/probe_corpus.py training/value_5CP3Z_idou_v8.bin --games 1
training/value_5CP3Z_idou_v8.bin: v8 state_dim=2940 action_dim=201 oracle_dim=132
Traceback ... struct.unpack_from("<I", buf, pos)   (exit 1)
```

`value_probe.py` at least stops with a message (though it blames state_dim
rather than the version); `probe_corpus.py` crashes. Both parse the header's
version and then ignore it. Fix: dispatch on the version and skip the v7 mask
and the v8 search block (the latter needs `n_actions`), or reject versions > 6
up front with a clear message.

### C111 - `reorder_for_gba.py` treats `//` comments as cards, inflating the deck (M)

`parse_deck` (`tools/reorder_for_gba.py:71-87`) skips only lines starting with
`#`; a `//` comment line falls through to `cards.append((normalize(line), 1))`
and is expanded, sorted and emitted like a card. `load_global_freq`
(`:45-67`) counts the same prose as card occurrences.

Measured on a real deck (`web_ui/decks/aqours_azalea.txt`):

```
$ $env:PYTHONIOENCODING='utf-8'; py -3 tools/reorder_for_gba.py web_ui/decks/aqours_azalea.txt
stdout lines: 75
lines starting with //: 38
//     GREEN-HEART MEMBERS; 5-POINT LIVE IS THE ASPIRATIONAL OUTCOME. x 1
...
Total: 91 cards, 42 unique
```

The real deck is 60 cards; the tool reports 91 and would write 38 comment lines
into the output deck. On a default Windows console it does not even finish:
`print(output)` (`:130`) raises
`UnicodeEncodeError: 'cp932' codec can't encode character '\u2014'`
because, unlike several sibling tools, it never reconfigures stdout.

Fix: skip `//` (and `#`) in both parsers, and write/print UTF-8 (the output file
path already uses `encoding="utf-8"`).

### C112 - The surrogate's feature extractor counts energy cards as lives (L)

`tools/deck_surrogate.py:41-45`:

```python
for no in deck:
    c = db.get(da.norm_no(no))
    if not c:
        continue
    (members if c.get("type") == "メンバー" else lives).append(c)
```

The card types are メンバー / ライブ / エネルギー, so every Energy card lands in
`lives`. Downstream that bucket drives the live-score histogram, the average
need-heart, the cheap-live fraction and the unique-live count (`:51-58`,
`:81-82`) - all computed over a set where half the entries are Energy.

Measured on `web_ui/decks/5CP3Z idou.txt` with the tool's own `load_cards` and
`features`:

```
deck entries: 72
by type: {'メンバー': 48, 'ライブ': 12, 'エネルギー': 12}
features()' `lives` bucket length: 24   (true lives: 12)
```

Fix: match `"ライブ"` explicitly and ignore `"エネルギー"` (or skip it before
the append).

### C113 - `deck_forge.py --verify-only` reads one seat and can crash on an empty result (L)

`tools/deck_forge.py:441-450`:

```python
rows = verify([flat, flat], ...)
print(f"verify {args.out}: {rows[0]['w']}-{rows[0]['l']} (mirror should be 50%)")
```

`verify` (`:358-365`) plays TWO jobs - the deck as P1 and as P2 - and
`duel_result` (`:368-378`) exists specifically to pool them (it flips
wins/losses for the reversed seat). The verify-only path instead prints only
`rows[0]`, i.e. one seat's result, so its "should be 50%" line is judging half
the evidence. It also indexes `rows[0]` without checking that any game
completed; a `--time-budget`/`--verify-seconds` cut-off that returns no rows
raises `IndexError` instead of the "no final duel games completed" message the
main path prints (`:516-518`).

Fix: use `duel_result(rows)` and guard `w + l == 0` as the main path does.

### C114 - The tracked meta analyser imports an untracked script at startup (M)

`tools/decklog/analyze_meta.py:15-29` locates and executes
`scrape_decklog.py` at import time:

```python
fetch_deck, record_from_raw, flat_cards = _load_sibling()
```

`tools/decklog/scrape_decklog.py` is git-ignored (`.gitignore:280`; `git ls-files`
returns nothing), so on a fresh clone the import raises
`SystemExit("could not locate scrape_decklog.py next to this script")` - even
for a plain analysis run that never uses `--spot-check`, the only mode that
needs the fetcher. The tracked analysis half of `tools/decklog` therefore
depends on the untracked acquisition half.

`tools/decklog/one_deck.py:22-31` repeats the same pattern (`load_module()` is
called from `main`, and raises the same `SystemExit` when the untracked scraper
is absent), `tools/decklog/bench_fetch.py:10-12` imports it at module load with
no existence check at all (`spec.loader` on a `None` spec), and
`tools/decklog/probe_carddata.py:12-13` imports it at top level too, so the
issue is not isolated to the meta analyser.

Fix: import the fetcher lazily inside the `--spot-check` branch, or vendor the
small `record_from_raw`/`flat_cards` helpers the analysis actually needs.

### C115 - `--spot-check` refetches every sampled deck without the guard it just used (L)

In `tools/decklog/analyze_meta.py:117-140` the first pass fetches each sampled
code inside `try/except` and reports failures (`:123-127`), but the title
mismatch pass immediately fetches every sample AGAIN:

```python
mism = [r for r in sample
        if r.get("title") and r["title"] != (record_from_raw(fetch_deck(r['code']), r['code']).get('title') or '')]
```

That second call has no `try/except`, so a transient network failure that the
first pass tolerated now aborts the whole report. It also doubles the live
requests for every sampled code. Fix: keep the record fetched in the first
pass and compare against it.

### C116 - Six tracked decklog tools require an untracked one-off backup (L)

`tools/decklog/ability_gap.py:17`, `tools/decklog/audit_cards_diff.py:13`,
`tools/decklog/fix_faq_and_coverage.py:20,26,55`,
`tools/decklog/probe_abilities.py:21`,
`tools/decklog/show_new_abilities.py:6` and `tools/decklog/diff_cards.py:4` all
start from

```python
OLD = json.loads((REPO / "cards/cards.json.bak-before-pr").read_text(encoding="utf-8"))
```

`cards/cards.json.bak-before-pr` does not exist in this tree (`Test-Path` ->
False) and is not tracked (`git ls-files cards` has no `bak`/`before-pr` entry;
`.gitignore:317` ignores `cards/archive/*.bak*`). All of them therefore die
with `FileNotFoundError` on their first real statement, before printing
anything. They are audits of one specific past PR, so the backup was local-only
by nature - but as tracked, documented tools they should either take the old
file as an argument, say where to get it, or live under an archive directory.

### C117 - `one_deck.py` defaults to a file in one developer's Downloads folder (L)

`tools/decklog/one_deck.py:62`:

```python
ap.add_argument("--codes", default="C:/Users/trios/Downloads/search_meta_partial_p100.jsonl")
```

The default input is a personal absolute path outside the repository, so
`--code` / `--index` fail with `FileNotFoundError` for everyone else even though
`--index` is presented as a normal mode. The repo already has a precedent for
this exact class: `tools/check_lz77.py:11-12` records "A16: repo-relative (was
a hardcoded C:\Users\trios\... absolute path)". Fix: default to a repo-relative
path (or require `--codes`).

### C118 - The GBA font still oversubscribes the tile pool, so text is silently dropped (M)

The GBA text path uploads every glyph through agb's shared BG tile allocator
and relies on an interim guard instead of the documented permanent fix.

Measured with `py -3 tools/check_font_budget.py` (2026-12-17):

```
regular region : 512 tiles
affine region  : 510 tiles
total          : 1022 tiles (32704 bytes)
glyphs         : 952
fullwidth 2x2  : 840  (4 tiles each)
halfwidth 1x2  : 112  (2 tiles each)
if every glyph is on screen at once: 3584 tiles
-> exceeds the pool by 2562 tiles (3.5x)
tiles usable in one frame (2-frame residency): 511
fullwidth glyphs per frame                    : 127
```

`platforms/gba/src/display.rs:107` sets `BG_TILE_BUDGET_PER_FRAME =
BG_TILE_POOL / 2`, and the text blitter at `:1379-1383` stops spending tiles
once that budget is gone - it still advances the cursor but draws nothing, so
long Japanese ability lists lose text with no error. `platforms/gba/VRAM_BUDGET.md:30-70`
documents this exact defect and calls the guard the "INTERIM GUARD" while the
permanent fix (bake the immutable font into its own charbase and address it by
index) is still the plan.

Fix: implement the charbase-resident font; the guard then only protects UI
chrome.

### C119 - DS bakers read a git-ignored 3DS build intermediate, not the canonical i18n source (M)

`tools/bake_ds_ability_en.py:21` reads

```python
SRC = os.path.join(ROOT, "platforms/3ds/romfs/locales/ability_en.json")
```

and `tools/bake_ds_jp_font.py:133` reads the same path. That file is git-ignored
(`.gitignore:177`) and is produced only by the 3DS build:
`platforms/3ds/build_3ds.bat:100-102` copies
`web_ui/js/i18n/ability_translations.json` over it.

The output of the first baker IS tracked
(`platforms/ds/baked/ability_en.bin`, `git ls-files` confirms), so a fresh clone
contains the generated artifact but cannot regenerate it: the source path does
not exist until someone runs a 3DS build. The canonical, tracked source is
`web_ui/js/i18n/ability_translations.json`.

The font whitelist has the same dependency:
`tools/font/used_chars.py:71` scans
`platforms/3ds/romfs/locales/**/*`, so on a fresh clone the EN ability-text
characters are absent when the GBA/3DS font is baked (ASCII is always included,
but non-ASCII punctuation from the translations would be dropped).
`tools/bake_ds_jp_font.py:133-137` reads the same ignored file behind an
`if os.path.exists`, i.e. it silently bakes a smaller DS glyph set instead of
failing when the 3DS copy has not been generated.

Fix: point all three consumers at the canonical file (or have them fall back to
it when the romfs copy is absent).

### C120 - The DS port declares two generated modules that are untracked and never built (M)

`platforms/ds/src/lib.rs:35-36` declares

```rust
pub mod font16_gen;
pub mod icons16_gen;
```

and `platforms/ds/src/display.rs` uses both (`:84`, `:98`, `:154-160`,
`:237-245`, `:299`). But neither file is in the repository:

```
$ git ls-files -- platforms/ds/src/font16_gen.rs platforms/ds/src/icons16_gen.rs
(no output)
$ git status --porcelain --untracked-files=all platforms/ds/src/font16_gen.rs platforms/ds/src/icons16_gen.rs
?? platforms/ds/src/font16_gen.rs
?? platforms/ds/src/icons16_gen.rs
```

They exist only in this working tree, produced by `tools/bake_ds_font16.py`
(from the tracked `jp_font_gen.rs`) and `tools/bake_ds_icons16.py`. Neither
baker is invoked by `platforms/ds/build_ds.bat` (no reference), and no other
tracked script calls them (`git grep` finds only prose mentions in
`platforms/ds/README.md`). A fresh clone therefore cannot compile the DS port.
Fix: track the generated sources like the other DS generated files
(`jp_font_gen.rs`, `texticons_gen.rs` are tracked), or run the two bakers from
`build_ds.bat` before `cargo build`.

### C121 - The DS handoff contradicts itself about the top-screen mode (M)

`platforms/ds/HANDOFF.md` says both of these on the same day:

- `:5-10` (the "top-screen postmortem (read before touching display.rs)"):
  "The MODE_5/BG2 bitmap top screen ... NEVER displayed text in any variant ...
  **Abandoned entirely.** Current top = MODE_0 BG3 tilemap (the pre-existing
  working path) with 16px glyphs from a VRAM tile cache (GBA-style)".
- `:55-57` (item 3 of the session list): "**Bigger font.** Top screen is now a
  MODE_5 Bmp8 bitmap BG with a 16px software-blitted font
  (`tools/bake_ds_font16.py` -> `font16_gen.rs`)".

A maintainer who reads item 3 will edit the bitmap path that the postmortem
says was thrown away; one who reads the postmortem will look for a tilemap path
that item 3 says was replaced. `platforms/ds/VERIFY.md:6` repeats the stale
claim ("16px top bitmap font with coloured icons"), and
`platforms/ds/README.md:56,63` calls it a "16px bitmap font" / "top bitmap
screen", so the wrong description is in three documents. The postmortem is the later, explicit "read before touching
display.rs" authority, so item 3, VERIFY.md and the README lines should be marked
superseded (or deleted). This is also the pair of modules at the centre of C120.

### C122 - The DS card-art index truncates card numbers to 23 bytes, making 13 cards unreachable (M)

`tools/bake_ds_card_art.py` documents a 23-byte name field in each index entry
(`:25-26`, `name[23]`) and writes it as

```python
name = k.encode("ascii", "replace")[:23]
```

(`:174`). The runtime binary-searches that index with the FULL normalized card
number (`platforms/ds/src/fronts.rs:227-244`, and the same for the live index at
`:399-403`), never a truncated one.

`cards/cards.json` contains 13 distinct card numbers that are 25 characters
long, and every one has art in `web_ui/img/cards_webp` (so the baker bakes
them):

```
LL-PR-007-PRLoveLive!Days
PL!N-bp1-014-PRproteinbar
PL!N-bp1-015-PRproteinbar
... (10 more PL!N-*-PRproteinbar)
```

Their index keys are stored as the first 23 bytes, so a 25-byte lookup cannot
compare equal - the art is in the ROM but never found - and for a long
live-type number `is_live_card` also returns false, selecting member geometry.
Fix: widen the name field (bump the `DSF1` format and the loader together), or
have the baker refuse/warn on names longer than 23 instead of silently
truncating.

### C123 - The font whitelist silently ignores sources it cannot read (M)

`tools/font/used_chars.py` is documented as the single source of truth for the
glyph set used by both the 3DS and GBA font builders (`:1-6`), but both readers
swallow every failure:

```python
def add_file(path):
    ...
    try:
        chars.update(open(path, encoding="utf-8", errors="ignore").read())
    except Exception:
        pass

def add_json(path):
    ...
    try:
        data = json.load(open(path, encoding="utf-8"))
    except Exception:
        return
```

(`:40-54`). A source file that is unreadable, or a JSON file that is malformed,
therefore contributes no characters - and nothing is printed. The font bake
succeeds with a smaller glyph set, and the missing characters show up as blanks
or tofu on the console at runtime, with no build-time clue. Given that this
module exists to prevent exactly that class of missing glyph, a failure should
at least warn (or fail the bake). Note also `errors="ignore"` on the Rust/JSON
text reads: undecodable bytes are dropped silently as well.

### C124 - `analyze_combos.classify` contains unreachable dead code (L)

`tools/decklog/analyze_combos.py:114-124`:

```python
def classify(decks, owners):
    names, hidden = owner_stats(decks, owners)
    if not names:
        return "all owners hidden"
    if len(names) == 1:
        return f"1 visible owner{f' (+{hidden} hidden)' if hidden else ''}"
    return f"{len(names)} visible owners"
    sa, sb = set(a), set(b)          # <-- unreachable
    if not sa or not sb:
        return 0.0
    return len(sa & sb) / len(sa | sb)
```

The last four lines can never run: they are a leftover copy of `jaccard`
(`:94-98`) with undefined names `a`/`b`. It is harmless at runtime but reads as
if `classify` had a numeric branch, and a linter cannot flag the undefined names
because they sit after an unconditional `return`. Delete them.

### C125 - `build_card_entries.py` prints a negative "members with ability text" count (L)

`tools/decklog/build_card_entries.py:122-125`:

```python
done = sum(1 for e in entries if e.get("ability"))
energy = sum(1 for e in entries if e.get("type") == "エネルギー")
print(f"  energy (no ability needed): {energy}")
print(f"  members with ability text  : {done - energy}")
```

Energy entries always carry `ability` `""` (`:101`), so they are already
excluded from `done`; subtracting `energy` double-counts the exclusion. With the
current `tools/decklog/missing_cards.json` (one entry, `card_kind` `E`), the
replicated classification prints:

```
entries: 1 done: 0 energy: 1
printed 'members with ability text': -1
```

A negative count is plainly wrong and would make a reader think the counters
are broken. Fix: print `done` (optionally alongside `energy`), not
`done - energy`.

### C126 - `build_card_entries.py` labels every non-member as energy, including lives (L)

`tools/decklog/build_card_entries.py:112`:

```python
base["type"] = "メンバー" if (info.get("card_kind") == "M") else "エネルギー"
```

The Decklog API has three card kinds - `M` member, `L` live, `E` energy - and
the sibling tools branch on exactly those (`tools/decklog/one_deck.py:90`
renders `M`/`L`, `analyze_combos.py:49` puts non-`L` in members). This fallback
treats every kind that is not `M` as energy, so a missing Live card would be
written into `cards_additions.json` with `type: "エネルギー"` and no ability,
instead of a live entry. Today `missing_cards.json` happens to contain only one
`E` entry, so the bug is latent, not visible in the current output. Fix:
`{"M": "メンバー", "L": "ライブ", "E": "エネルギー"}` with an explicit error for
unknown kinds.

### C127 - Restoring FAQ data rewrites all of cards.json with a different indent (M)

`tools/decklog/fix_faq_and_coverage.py:35-36`:

```python
if restored:
    CARDS.write_text(json.dumps(new, ensure_ascii=False, indent=1), encoding="utf-8")
```

The tracked `cards/cards.json` is formatted with **2-space** indentation (its
first lines are `{`, then `  "IKZL-PR-001-PR": {`, then four-space nested
fields), so a single restored FAQ entry rewrites all 3,008 entries with
1-space indentation. That turns a targeted data restore into a whole-file diff
- every line changes, blame is destroyed, and the actual FAQ change is
impossible to review.

Fix: keep the file's existing formatting (e.g. `indent=2`) or patch only the
affected entries. Note this path also requires the missing backup (C116), so it
cannot run in this tree at all today - the formatting bug would appear on the
machine that still has the backup.

### C128 - The 1-ply follow-up playout credits actions the engine refused (L)

`engine/src/bot/solver/choice_eval.rs:975-989` (`ranked_main_choice_candidates`):

```rust
for (n_i, _) in ranked {
    let mut follow = main_dag::take_pooled_sim(&sim);
    let _ = crate::bin_common::execute_and_settle(&mut follow, &next_acts[n_i]);
    main_dag::settle_main_clone(&mut follow, me);
    let f_val = main_dag::evaluate_end_of_main(...);
    ...
    if f_val > val { val = f_val; }
}
```

The `Result` is discarded, so when the follow-up action is refused the code
still settles and evaluates the untouched (or half-modified) clone, and can
raise the root candidate's value on the strength of an action that never
happened. The same file is careful about exactly this at the root
(`:905-920`) and in the rollout evaluator (`:1060-1072`: "an unexecutable
candidate must not win on its unmodified pre-action board"). Fix: `continue` on
`Err` (with the usual debug log).

### C129 - `max_live_projections` does not bound the multi-live projections (L)

`engine/src/bot/solver/live_solver.rs:1090-1104` enforces the projection budget in
the main candidate loop:

```rust
if live_projected >= max_live_projections { continue; }
live_projected += 1;
let proj = project_live_start_full(...);
```

but the `include_multi_live` block right afterwards (`:1159-1163`) calls
`project_live_start_full` for every extra portfolio with no budget check.
`extra_multi_live_portfolios` can return up to 6 pairs (`:970`) plus 6 triples
(`:998`), so a caller that asked for `max_live_projections = 2`
(`evaluate_live_phase_value`, `:1234`) can still pay for 14 projections.

The comment at `:1056-1058` describes the cap as the thing that bounds cost
inside `main_dag` leaves, so the bypass is inconsistent with the parameter's
purpose. Fix: share one counter across both loops (or give the multi block its
own explicit budget).

### C130 - `check_font_budget.py` hardcodes Windows path separators (L)

`tools/check_font_budget.py:22-23`:

```python
FONT = r"platforms/gba\src\font_tiles_gen.rs"
ICON = r"platforms\gba\src\texticons_gen.rs"
```

These are handed to `io.open` at `:33`/`:82`. On Windows this works (measured:
the script printed the 952-glyph / 3,584-tile budget), but on POSIX a backslash
is an ordinary filename character, so the paths do not resolve and the script
raises `FileNotFoundError`. The repository runs Python gates on Linux CI, and
sibling tools use `os.path.join`/`Path`, so the literal separators are an
unnecessary portability break. Fix: `os.path.join("platforms", "gba", "src",
"font_tiles_gen.rs")` or `Path(...)`.

### C131 - A failed card record is never retried because resume keys on the raw file (M)

`tools/decklog/harvest_all.py:459-460` builds the resume set from raw files:

```python
done = {p.stem for p in RAW.glob("*.json")} if RAW.exists() else set()
todo = [c for c in codes if c not in done]
```

but `pull` (`:468-475`) writes the raw and HTML files BEFORE deriving the record:

```python
data = sl.fetch_deck(code)
sl.save_raw(RAW, code, data)
sl.save_html(HTML, code, data)
return code, sl.record_from_raw(data, code), None
except Exception as exc:
    return code, None, exc
```

If `record_from_raw` (or `save_html`) raises after `save_raw`, the run reports a failure, yet on the next run the code is in `done` and is skipped forever - `decks.jsonl` permanently misses it even though its raw source is present. That breaks the module's "Every phase resumes" promise. Fix: key resume on the records actually written to `decks.jsonl` (or retry raw files that have no record).

### C132 - `auto_pickup.py` hardcodes an untracked Windows venv interpreter (M)

`tools/decklog/auto_pickup.py:22`:

```python
PY = HERE / ".venv" / "Scripts" / "python.exe"
```

and every child process is launched as `[str(PY), ...]` (`:133-136`). The
`tools/decklog/.venv` directory is not tracked (git reports 0 tracked files
there; 795 files exist only in this working tree), and `Scripts/python.exe` is
the Windows layout - a POSIX venv uses `bin/python`. On a fresh clone, or on
Linux/macOS, the watcher can wait for hours and then die with
`FileNotFoundError` at the moment it finally tries to run the card phase and
analysis. Fix: use `sys.executable` (or a `$PYTHON`/`--python` override) instead
of a hardcoded local venv path.

### C133 - The login probe's throttle is defeated by its own fallback (L)

`tools/decklog/login.py:109-114`:

```python
raw = detail_raw() if i % 3 == 2 else None
if page.url.startswith("https://decklog.bushiroad.com") and (
        "is_logined" in page.content() or detail_resolves(raw)):
```

The intent is to hit the API only every third 2-second tick, but
`detail_resolves` (`:97-104`) starts with

```python
if raw is None:
    raw = detail_raw()
```

so on the other two ticks it performs the full two-request probe anyway. The
throttle therefore does nothing except skip the explicit assignment. Fix: only
call `detail_resolves` when `raw` was actually fetched (or pass a flag that
forbids fetching).

Separately, `known_enc` (`:53-63`) is computed and never read - the comment at
`:66-70` explains why a stored enc must not be the probe - so that block is
dead and can be deleted.

### C134 - The missing-card fetcher joins an external path string without containment (L)

`tools/decklog/fetch_missing_cards.py:75-82`:

```python
img = info.get("img") or ""
url = CDN + img if img else ""
dest = IMAGES / img if img else None
...
size = fetch(url, dest)
```

`img` comes verbatim from the harvested Decklog API rows (e.g.
`BP01/LL-bp1-001-R2.png`), and `Path` joining accepts `..` components and (on
POSIX) absolute paths - `IMAGES / "../../x"` escapes `cards/images`, and
`IMAGES / "/x"` discards `IMAGES` entirely. The downloader is a network-fetching
tool processing third-party data, so the destination should be validated, not
trusted. Fix: reject absolute paths and `..`, or resolve and assert the result
is inside `IMAGES`.

### C135 - One failed image download aborts the whole parallel fetch (M)

`tools/decklog/fetch_new_card_images.py:25-44` wraps only the WebP conversion in
`try/except`:

```python
with urllib.request.urlopen(req, timeout=60) as r:
    data = r.read()
dest.write_bytes(data)
...
except Exception as exc:          # only around Image.open/save
    return card_no, f"png ok, webp failed ({exc})", size
```

A timeout, DNS error or HTTP error from `urlopen`/`read` (or a write error)
propagates out of the worker. `main` then calls `fut.result()` at `:65` without
a `try`, so the first failed card kills the run while the remaining downloads
are still queued; the `ThreadPoolExecutor` context also waits for them on exit.
For a network tool fetching many images this is the common case, not an edge.
Fix: catch the network errors inside `one` and return a `"failed"` status, or
handle the exception at `fut.result()` and continue.

### C136 - The "near-miss spelling" report in find_missing_cards can never fire (L)

`tools/decklog/find_missing_cards.py` promises to "check cards.json directly
for near-miss spellings so a renamed key is not mistaken for a missing card"
(`:1-5`). It builds `db_norm` from normalized keys (`:26`), then skips every raw
card whose normalized form is already known (`:42-43`):

```python
if cn in db_keys or normalize(cn) in db_norm:
    continue
```

Only after that does it print

```python
cousins = sorted(k for k in db_norm if k == base)
...
print(f"   db printings of {base}: {cousins if cousins else 'NONE'}")
```

(`:67`, `:74`). Since every entry that reaches the report has
`normalize(cn) not in db_norm`, and `base == normalize(cn)`, `cousins` is always
empty: the near-miss line always prints `NONE`. The diagnostic that was the
point of the script is dead. Fix: compute the cousins from the raw (unnormalized)
DB keys before the skip, or skip only exact `cn in db_keys` matches so the
report can distinguish "same base, other printing" from truly absent.

### C137 - `find_last_card.py` prints WANT but searches a hardcoded string (L)

`tools/decklog/find_last_card.py:21` defines

```python
WANT = "PL!SP-bp4-999-SEC＋"
```

and prints it (`:37`), but the actual search at `:55` is

```python
hit = [c for c in cards if "bp4-999" in (c.get("card_no") or "")]
```

so changing `WANT` changes only the banner, not what is searched for. The
sibling probe does it correctly (`find_last_card2.py:21,39` filters by `WANT`).
Fix: derive the needle from `WANT` (e.g. its base number) or delete the
variable and print the literal.

### C138 - The GBA card-art reference quotes stale current-build numbers (L)

`platforms/gba/CARD_ART_EXPANSION.md:3-16` is headed "Current build", but two
of its numbers no longer match the tree:

| Claim | Measured |
|---|---|
| "8bpp art for all **1,809** non-energy cards" (`:5`) | `cards/cards.json`: 1,772 members + 409 lives = **2,181** non-energy entries (827 energy) |
| "Shared master palette 240 RGB15 entries **484 B**" (`:16`) | `platforms/gba/baked/card_art/master_pal.bin` = **480 B** (240 x 2) |

The 484 B figure is also internally inconsistent with "240 RGB15 entries"
(240 x 2 = 480). The ROM-size estimates that follow are derived from the stale
card count, so they are at best unverified. Fix: regenerate the numbers from
the current bake, or mark the table with the date it was measured.

### C139 - The GBA port notes report 204 sprite groups as safe against a 128-object limit (M)

`platforms/gba/output/GBA_PORT_NOTES.md` says both of these:

- `:14-15`: "Verified stable in mGBA across many distinct screens (max observed
  **~204 sprite groups**, well under the 240 cap)."
- `:74-79`: 16x16 text sprites, "the sprite allocator has **1024 tiles**",
  "240-group safety cap (`layout.take(240)`): 240 groups x 4 tiles = 960 <
  1024", and "GBA OAM holds **128 objects max**; `Object::show` silently drops
  objects beyond 128".

A group is one 16x16 4bpp sprite (4 tiles), so 204 groups is 204 objects - above
the 128-object OAM limit the same document states. At least 76 of the observed
groups could not be displayed; agb drops them silently. So "max observed ~204
... well under the cap" describes the tile budget while ignoring the tighter
object budget, and the "verified stable" claim hides text truncation on those
screens. Fix: cap groups at 128 (or whatever the real per-screen object count
is after multi-object groups), report when the cap is hit, and correct the
status line.

### C140 - `final_state.py` shells out to bare `python` and ignores the result (L)

`tools/decklog/final_state.py:17-21`:

```python
import subprocess
r = subprocess.run(["python", "tools/decklog/find_missing_cards.py"],
                   capture_output=True, text=True)
for line in r.stdout.splitlines()[:4]:
    print("  " + line)
```

Three problems in four lines: it hardcodes `python` (AGENTS.md says this machine
uses `py -3`; a bare `python` may be absent or a different interpreter), it
discards `returncode`/`stderr` (a failing audit prints nothing and looks fine),
and it truncates the audit to four lines. Fix: `[sys.executable, ...]`, check
`r.returncode`, and surface `stderr` on failure.

### C141 - The shared-crate README says the DS port has no card art (L)

`platforms/nitro_shared/README.md:13` describes the DS profile as
"256×192×2, 32×24 text, **no card art**, 4 MiB", and `:21-22` says "The DS
renders through the BlocksDS text console". The DS port has had sprite card art
for a while:

- `platforms/ds/README.md:48`: "Board with real card art (stage/live/hand
  zones) | Done (sprite fronts from `cards_fronts.bin`)".
- `platforms/ds/src/fronts.rs:176-198` opens `nitro:/cards_fronts.bin` and
  uploads its palette; `board.rs:535-828` draws stage/live/hand fronts.
- `platforms/ds/baked/cards_fronts.bin` is tracked (3.41 MB).

The text console is still used for text, but "no card art" and "renders through
the text console" are no longer accurate summaries of the port. Fix: update the
profile row and the rendering paragraph to mention the tile/sprite layers.

### C142 - `try_live_profile.py` documents a `--use-copy` option nobody implements (L)

`tools/decklog/try_live_profile.py:7` says:

```
Run with --use-copy to point the harvester at the verified copy.
```

but the script never reads `sys.argv` (its `__main__` at `:84-90` unconditionally
copies and checks), and `git grep --fixed-strings 'use-copy'` finds this
docstring line and nothing else in the tree - `harvest_all.py` has no such flag
either. A reader who follows the instruction gets no effect. Fix: implement the
option where the profile is chosen, or delete the sentence.

### C143 - The isolated-tree guard's nesting check is case-sensitive on Windows (M)

`tools/isolated_tree_guard.ps1:96-105` compares the live tree and `ISOLATED_TREE`
with `-ieq` for equality, but the nested-path check uses the default
(case-sensitive) `String.StartsWith`:

```powershell
if ($tree.StartsWith($live + [System.IO.Path]::DirectorySeparatorChar) -or
    $tree.StartsWith($live + "/") -or
    $live.StartsWith($tree + [System.IO.Path]::DirectorySeparatorChar) -or
    $live.StartsWith($tree + "/")) {
    Stop "ISOLATED_TREE ($tree) and the live tree ($live) are nested."
}
```

Windows paths are case-insensitive, so a differently-cased path is the same
directory but does not start with the live prefix. Measured:

```
live: C:\Users\trios\OneDrive\Documents\rabuka_reloaded
tree: c:\users\trios\onedrive\documents\rabuka_reloaded\snapshot
tree nested (case-sensitive StartsWith): False
tree nested (case-insensitive):          True
```

So setting `ISOLATED_TREE` to a lower/mixed-case spelling of a directory inside
the live tree passes the guard the file describes as one that "cannot be talked
past". Fix: use the `[StringComparison]::OrdinalIgnoreCase` overloads (or
normalize both paths to one case before comparing).

### C144 - The queue runner records a measurement it just declared unusable (M)

`tools/queue_runner.ps1:157-168` checks that the baseline and candidate outcome
files have the same row count, and on mismatch writes

```
ROW-COUNT MISMATCH ... - discordance for this seed is NOT usable
```

Its own comment (`:151-156`) explains that a mismatched pair prints a
meaningless discordance. But the run then continues unconditionally: `:170-189`
aggregates the parsed discordance into `net-games` and appends a normal
`RESULT ...` line, and `:190` adds the arm to `arms_done.txt`. The invalid
measurement is therefore persisted as the arm's result and is never retried.
The same happens for a seed whose arena output cannot be parsed (`:176`
`ARENA-FAILED; continue`): the remaining seeds still yield a `RESULT` with a
partial net.

Fix: keep an `$invalid` flag from either failure and, when set, write an
explicit INVALID line (or nothing) without adding the arm to `done`.

### C145 - Tracked sweep/ladder scripts invoke deleted bots (M)

`tools/sweep_daemon.ps1` builds every arena command as `v9 v7` and parses
`P1(v9)` (`:174`, `:186`, `:233`, `:279`), and `tools/queue_runner.ps1:127,146`
does the same. But `v9` is not a bot kind any more:
`engine/src/bot/registry.rs:116-131` lists the 12 survivors and its comment
(`:117-118`) names `v9` among the "dead generations deleted". `bot_arena`
validates names against that table and exits with
`unknown bot: v9; expected ...` (`engine/src/bin/bot_arena.rs:283-286`).

Both daemons therefore fail immediately, before any measurement. Their arm
lists are v7/v8-era env knobs as well, so retargeting means deciding whether
these sweeps are still wanted; otherwise they belong in an archive directory.

`tools/analysis/value_loop.ps1:112` also runs `& $arena v9 v7 120 $Deck ...` -
its whole win-rate selector measures a bot that cannot be constructed.

`tools/round_robin.ps1` is worse: it plays `v9` as P1 (`:40`, `:43`) against
`@("v6", "v7", "v7rollout", "v8")` (`:23`) - and `v6`, `v7rollout` and `v9` are
all in the deleted list, so only the `v8` pairing can start at all (all four
pairings are run both ways). Fix: replace `v9` with a surviving kind and the
opponent list with `BotKind::ALL` survivors (or archive the daemons).

### C146 - `arena_ab.ps1` reports an all-zero result when an arena run failed (L)

`Save-Arena` (`tools/arena_ab.ps1:60-76`) prints an `ARENA FAILED` message when
the child exits non-zero, but still returns the (possibly nonexistent) output
path. The summary then reads the candidate CSVs unconditionally:

```powershell
$rows = Import-Csv (Join-Path $outDir "fix-$a.csv")
$mine = ($rows | Where-Object { [int]$_.result -eq 1 }).Count
...
"v8 wins $w  losses $l  draws $d  over $($w + $l + $d) games"
```

(`:105-114`). A missing CSV makes `Import-Csv` emit a non-terminating error and
`$rows` empty, so the script ends with `v8 wins 0 losses 0 draws 0 over 0 games`
- indistinguishable from a legitimate empty run unless the earlier failure
line was noticed. `$baseFiles` (`:81-93`) is also accumulated and never used.
Fix: track failures and abort (or print an explicit FAILED summary) instead of
aggregating empty data.

### C147 - `play.ps1` passes `--script`, which `human_vs_v7` rejects with a panic (M)

`tools/play.ps1:9-11`:

```powershell
$p = Start-Process (Join-Path $targetDir "release\human_vs_v7.exe") `
    -ArgumentList @("--deck", "`"5CP3Z idou`"", "--seed", "$Seed", "--script", "`"$Script`"") ...
```

but `engine/src/bin/human_vs_v7.rs` has no `--script` flag: its argument loop
(`:115-142`) handles `--seed`, `--deck`, `--side`, `--bot`, `--auto`, `--quiet`
and `--help`, and everything else hits

```rust
other => panic!("unknown flag {other}"),
```

(`:139`). So the documented replay workflow (the `$Script` parameter defaults
to `..\test_output\myscript.txt`) always panics before dealing a game. Either
the replay mode was removed with a deleted binary and this wrapper was left
behind, or the flag was renamed - `--script` appears nowhere in the current
source. Fix: implement scripted replay in `human_vs_v7` (or point `play.ps1`
at whatever binary reads script files now), and delete the wrapper if the
feature is gone.

### C148 - `gba_shots.py` claimed exact BG colours, but coloured pixels by x-position (L) - FIXED in the working tree 2026-12-18

`platforms/gba/src/shot.rs:197-213` records the BG pass as **one coverage bit
per pixel** - the tile index is read to decide "opaque or not", then only
`bits[b >> 3] |= 1 << (b & 7)` is stored. The decoder, however, documented
\"BG palette bank 15 -> exact text/chrome colours\" (`tools/gba_shots.py:4-5`)
and did

```python
elif getbit(bbuf, i):
    px.append(bg_pal[i & 0xF])      # exact BG colour
```

(`:69-70` at the time). `i` is the pixel index, so `i & 0xF` is the x-position
modulo 16 - it is not a palette index from anything the capture stores.

**Status:** the working tree (uncommitted at the time of writing) now renders
BG coverage as one colour, and its docstring says exact BG colours are not
recoverable. Re-measured with a synthetic capture (palette entries 0..15 all
distinct): both covered pixels, at x=0 and x=5, render `(235, 235, 220)`.

### C149 - `gba_shots_partial.py` read the palette from slot 1's bitmap (L) - FIXED in the working tree 2026-12-18

`platforms/gba/src/shot.rs:40-43` defines the layout as
`PAL_BASE = FRAME_BASE + 2 * FRAME_BYTES` ("After BOTH BG slots, so slot 1 does
not collide with the palettes") and `OBJ_BASE = PAL_BASE + 0x220`.
`tools/gba_shots.py:25-26` agrees. But `tools/gba_shots_partial.py:19-20` had:

```python
FRAME_BASE = 0x0020
PAL_BASE = FRAME_BASE + FRAME_BYTES
```

which is slot 1's coverage bitmap address. On a capture where both slots were
written, the palette chunk read at `:51` was slot 1's bitmap, so the
`palette=real` label was decided by whether a bitmap is non-`0xFF` (always
true) rather than by the palette. (The slot PNGs themselves were unaffected:
each reads its own correct address, and the palette is only printed, never
used for rendering.)

**Status:** the working tree (uncommitted) now uses
`FRAME_BASE + 2 * FRAME_BYTES` with a comment citing `shot.rs:40-43`.

### C150 - `gba_sample.py` defaults to a deleted binary and swallows the lookup failure (L)

`tools/gba_sample.py:39-45` builds the default ELF path from
`thumbv4t-none-eabi/release/smoke_autoplay`, but `smoke_autoplay` exists nowhere
in the tree: no `[[bin]]` in `engine/Cargo.toml`, no `engine/src/bin/smoke*`
file, and `git grep smoke_autoplay` finds only this line. `resolve()` then runs
addr2line on a missing file, catches the `FileNotFoundError`
(`:24-27: except Exception: return {}`), and every sampled PC prints as `?` -
the \"where\" column, which is the whole point of the tool, is silently empty.

Fix: point the default at a current binary (e.g. `rabuka_gba`) or require
`--elf`, and print the addr2line error instead of returning an empty map.

### C151 - A played move outside the ranked set is graded against the worst ranked score (M)

`grade_move` (`engine/src/bot/solver/analyze.rs:477-497`) walks the ranked
candidates looking for the action the human played, and when it does not find
it:

```rust
if played_label.is_empty() {
    if let Some(a) = actions.iter().find(|a| matches_action(a)) {
        played_label = format_action_label(a, db);
        played_score = ranked.last().map(|x| x.1).unwrap_or(best_score);
    } else {
        return None;
    }
}
let delta = (played_score - best_score).min(0.0);
```

`ranked_main_candidates` is not exhaustive: its root set goes through
`narrow_dag_roots` (`main_dag.rs:2192`, `:80-139`), which truncates to 12
roots plus a few cheap deploys/abilities/Pass when there are more, and
`deduplicate_main_actions` also collapses entries. A legal move can therefore
be absent from `ranked`, and the review then assigns it the score of the
*worst ranked* move - a number that was never computed for it. The result is
`played_rank = None` and a negative delta, so a good pruned move is graded as
a Mistake or Blunder with a fabricated EV loss.

Fix: when the played action is not ranked, evaluate it (one leaf call, same as
the ranked path) or mark the entry as ungraded (`None`) instead of borrowing
the last score.

### C152 - `analyze_deck.py` reads `card x qty` as one copy (M)

`tools/analysis/analyze_deck.py:15-20`:

```python
m = re.match(r'\s*(?:(\d+)\s*x\s+)?(\S+)', line)
...
cnt = int(m.group(1)) if m.group(1) else 1
no = m.group(2)
```

The optional quantity group only matches the `qty x card` form. The repository's
decks overwhelmingly use the opposite form; counting every non-comment line in
`web_ui/decks/*.txt`:

```
qty x card: 19   card x qty: 34005   bare/other: 1261
```

For `PL!SP-BP2-007-R x2` the regex captures `PL!SP-BP2-007-R` and no group 1, so
`cnt` is 1 and the `x2` is dropped. Members, lives, the producer totals and the
`supported5` verdict (`:37`) are all computed from those counts, so on 99% of
the corpus they are wrong (a 4-copy card contributes 1). Fix: parse
`card x qty` (e.g. `^(?:(\d+)\s*x\s+)?(\S+?)(?:\s+x\s*(\d+))?\s*$` and multiply
the two quantities), and skip `//` comment lines explicitly.

### C153 - The live-set half of `pass_probe.py` can never run (L)

`tools/analysis/pass_probe.py:22` skips every record whose phase is not
`"Main"`:

```python
if rec.get("event") != "decision" or rec.get("phase") != "Main":
    continue
```

but the `elif` at `:39` is gated on the opposite:

```python
elif rec.get("phase", "").startswith("LiveCardSet") and rec.get("selection_operation") == "confirm":
```

A record reaching that line has `phase == "Main"`, so the branch is dead and
`total_sets` / `junk_only_sets` always print 0 - the "junk-only live set"
diagnostic the script advertises in its docstring never fires. Fix: move the
live-set check into its own loop (or drop the `phase != "Main"` filter and
handle both events).

### C154 - `hunt_bad_plays.py` still reads the renamed `view["opponent"]` key (L)

`tools/analysis/hunt_bad_plays.py:69`:

```python
opp = view.get("opponent") or {}
opp_succ = opp.get("success_count", 0)
```

The arena only emits `own` and `opponent_public` in a decision view
(`engine/src/bin/bot_arena.rs:1311-1328`), and `tools/analysis/audit_io.py:1-8`
exists because of exactly this: "several of them read `view[\"opponent\"]`, a key
the arena stopped emitting in favour of `view[\"opponent_public\"]`, and simply
raised `KeyError` or `TypeError`". Here the `or {}` hides it instead of
crashing: every example line prints `succ=<mine>/0`, so the opponent's success
count in categories C and D is always reported as 0 - a 3-success opponent
looks like a 0-success one. The file is also the one the audit_io note names as
the original offender, so the fix missed this accessor. Fix: use
`audit_io.opponent_public(view)`.

### C155 - `analyze_v7_trace.py` treats the numeric `st` field as a status string (L)

`parse_m` (`tools/analysis/analyze_v7_trace.py:45-55`) parses

```python
("st", r"st=(-?\d+)"),
```

so `p["st"]` is an `int` (or `None`) - the string status is `p["status"]`,
printed at `:161`. But the Pass tie-break analysis at `:172-175` does

```python
elif mx["v"] == 0 and any(
    "BATON" in (p.get("st") or "") or "baton" in (p.get("st") or "").lower()
    or "PlayMember" in p["act"] for p in nonpass if p["v"] == 0
):
```

`"BATON" in 3` raises `TypeError: argument of type 'int' is not iterable`, and
`.lower()` on an int raises `AttributeError`. The branch is reached whenever
the best non-Pass candidate scores exactly 0.00 and some 0-scored candidate has
a nonzero `st` - i.e. exactly the tie case the code was written to classify.
Fix: use `p["status"]` (the string field) or drop the `st` tests.

### C156 - The guide model's score-requirement table is stale (M)

`tools/analysis/guide_model.py:50-52` says the table is "Measured across all
291 lives in cards.json" and feeds `requirement_band`, which
`tools/analysis/decision_report.py` uses for the
`scored_life_without_pass_probability` / `low_score_contested` /
`high_score_uncontested` violation checks.

`cards/cards.json` now has **409** live entries, and recomputing the same
statistic (sum of printed `need_heart` values per live, grouped by score) does
not reproduce the stored numbers:

| score | measured median/max | stored median/max |
|---|---|---|
| 0 | 2 / 14 | 2 / 4 |
| 2 | 5 / 9 | 5 / 8 |
| 8 | 18 / 21 | 19 / 21 |
| 9 | 21 / 36 | 21 / 21 |
| 10 | 24 / 24 | (no entry) |

(The medians agree for most scores, so the method was the same; the outliers
are cards whose printed requirement changed or was added since - score 0 has a
`heart0: 8` utility live and score 9 a 36-heart live.) A stale band means the
violation checks judge current decisions against numbers that no longer
describe the card pool.

Running `py -3 tools/analysis/guide_model.py` prints the table it ships
(`score bands 0:2/4, 1:3/4, 2:5/8, 3:7/9, 4:10/12, 5:12/14, 6:14/15, 7:16/18,
8:19/21, 9:21/21`) with no hint that it predates the current card pool and no
band for score 10+, which `requirement_band` silently clamps to 9.

The same table also exists a second time in the engine:
`engine/src/bot/v8_model.rs:71-76` (`SCORE_MEDIAN` / `SCORE_MAX`, with two
extra entries for scores 10-11 and the same "all 291 lives" comment). The two
copies agree where they overlap today, but they are maintained separately and
can drift, the same near-duplicate class as C70's four
`normalize_card_no`s.

Fix: regenerate both tables from cards.json (and update the count), or have
one generated file that both read.

### C157 - `analyze_losses.py` can never tag a game `folded_all`, and its failure counters are never printed (L)

`tools/analysis/analyze_losses.py:125-126`:

```python
if any(size == 0 for size, _, _, _, _ in f["sets"].values()) and not f["sets"]:
    tags.append("folded_all")
```

The two halves are mutually exclusive: `any(...)` needs at least one entry in
`f["sets"]`, while `not f["sets"]` needs none. The tag is therefore dead - a
game where the loser folded every set is reported under another cluster (or
`no_obvious_tag`).

Separately, the `fails` / `attempts` counters computed at `:88-103` are never
read again: the cluster code recomputes its own `failed` at `:121-122`, so the
per-player failed-check totals and attempt counts never reach the report.
Fix: use `any(...)` (or `all(...)`) alone for the tag, and either print the
counters or delete the block.

### C158 - `calibrate_live.ps1` divides by zero when no row joins (L)

`tools/analysis/calibrate_live.ps1:100-103`:

```powershell
$mpAll = ($chosen | Measure-Object model_pl -Average).Average
$rpAll = ($chosen | Measure-Object rplaced -Sum).Sum
"model p_place mean = {0:N3}   realized placement = {1:P1}   global bias = {2:N2}" -f `
    $mpAll, ($rpAll / $chosen.Count), (($rpAll / $chosen.Count) / $mpAll)
```

If no candidate row has `rset` - e.g. the run was built without the `V8CAL`
output, or no live set was ever confirmed - `$chosen` is empty and both the
`/ $chosen.Count` and the later `/ $mpAll` are divisions by zero. Measured in
PowerShell:

```
1/empty.Count threw: Attempted to divide by zero.
```

The per-card (`:95`), per-need and per-score blocks have the same division.
Fix: print "no matched rows" and return when `$chosen.Count -eq 0`, and skip
groups whose `model_pl` average is 0.

### C159 - `card_hygiene.ps1` measures nothing: it collects hand sizes and prints only their count (L)

`tools/analysis/card_hygiene.ps1` documents two measurements ("(A) LIVE PHASE
- `junk_keep_value` ... (B) MULLIGAN - dumps by descending printed cost",
`:6-17`) and calls itself the thing that "measures both from the engine's own
per-turn hand composition" (`:17`). The implementation parses only
`hand|P1|...size=N` lines into a last-seen hand size per player (`:29-38`) and
then ends:

```powershell
Write-Output "games with a parsable hand trace: $($rows.Count)"
if ($rows.Count -eq 0) { ... }
```

(`:48-54`). There is no junk-per-set, no mulligan dump analysis, and the
collected `p1hand`/`p2hand` rows are never printed or aggregated - the script is
a stub whose output is one number. Either finish the two measurements or
delete it; a tracked tool whose docstring promises analysis it does not
perform wastes a reader's run.

### C160 - `score_decline_audit.ps1` repeats the two parsing bugs its sibling documents as fixed (M)

`tools/analysis/seat_asymmetry.ps1:29-32` and `:41-45` record two hard-won
fixes:

- the live-result verdict token is variable (`P1-WINS` / `P2-WINS` /
  `TIE-both-place` / `NO-CONTEST`); hard-coding `LIVE P1-WINS` "silently dropped
  every phase v9 did not win outright, which is how this script came to report
  a 0% fold rate against a true 21.8%";
- several `V8CAL` lines are emitted per turn while the set is being built and
  only the LAST one is the decision; taking the first "reads mid-selection
  state".

`tools/analysis/score_decline_audit.ps1` still does both:

```powershell
if ($l -match '^t(\d+)\|SYSTEM\|live_result\|LIVE P1-WINS \| P1 set\[...')   # :29
...
if ($seen.ContainsKey($t)) { continue }                                      # :45 - first line wins
```

So `$live` is populated only for turns P1 won outright (else `$r` stays null,
and `oppSet/realScore/oppScore/placed` are all `$null` in every row at
`:84-87`), and the candidate table comes from the first mid-selection line.
Both biases push the bucket classification toward the same wrong conclusion the
sibling script already corrected.

`tools/analysis/score_value_test.ps1` repeats both: the hardcoded
`LIVE P1-WINS` at `:34` and the first-line-wins `$seen` guard at `:51`. Its
headline "did v9 take the higher-scoring life" is therefore computed on
mid-selection tables and on rows whose engine verdict is mostly unknown.
Fix: copy the sibling's verdict regex and keep the last `V8CAL` line per turn.

### C161 - The baseline delta table silently drops the change for every percentage metric (L)

`tools/analysis/decision_report.py:293-325` builds the `--baseline` comparison:

```python
rows = [
    ("main pass rate", lambda s: _pct(s.main_pass, s.main_decisions).strip()),
    ...
]
...
try:
    left = float(extract(a))
    right = float(extract(b))
except ValueError:
    lines.append(f"  {name:<24} {extract(a):>9}   {extract(b):>9}")
    continue
change = left - right
```

`_pct` always returns a string ending in `%` (or `n/a`, `:54-57`), so
`float("12.3%")` raises `ValueError` for every percentage row: main pass rate,
live-set empty rate and contested rate - the three rows the docstring's
headline example (\"v8 folds 31% of checks where v7 folds 0.3%\") is about. They
print the two values but never the change, while the count/mean rows do. Fix:
strip a trailing `%` before `float` (and keep the string fallback for `n/a`).

### C162 - `fold_seat_forensics.ps1` keeps only the last decision of each game (L)

`tools/analysis/fold_seat_forensics.ps1:41-64` walks every `V8CAL` line in a
game but overwrites `$last` on each one:

```powershell
$last = @{ second = ...; didSet = ...; ... }
$lastT = $t
```

and then adds exactly one row per game (`:65-81`). Its header asks "what does
v9 fold away from, in each seat?" about the whole game, and the 39.5% / 21.3%
fold rates it investigates were measured over all decisions - but this script
aggregates only the final live-set decision of each game. Endgame states are
the least representative ones (success counts decide the bar), so its "FOLD
RATE BY SEAT" is not comparable to the numbers it is supposed to explain.
The sibling `seat_asymmetry.ps1` keys its map per turn and reports every
decision. Fix: `$last[$t] = ...` and emit one row per turn.

### C163 - `semantic_invariants.py` registers the same rule twice under two names (L)

In `cards/semantic_invariants.py` two entries of `RULES()` have identical
predicates:

```python
"values_with_count": lambda n: isinstance(n.get("values"), list) and n.get("count") is not None,   # :38
...
"condition_values_with_count": lambda n: isinstance(n.get("values"), list)
and n.get("count") is not None,                                                                     # :79-80
```

Every node that trips one trips both, so a single violation is counted twice in
`counts` (`:156-159`) under two names, and clearing one name never clears the
report. The self-test treats them as separate rules with separate samples
(`:110`, `:125`), which hides the duplication. Keep one rule (the comment at
`:99-101` says conditions are walked by the same gate anyway).

### C164 - `cards/diff_redownload.py` needs two untracked inputs, one of which is absent (L)

`cards/diff_redownload.py:18-28` loads three files at startup:

```python
CUR = HERE / "cards.json"
NEW = HERE / "cards_redownload.json"
RAW = HERE / "_redownload" / "raw_details.json"
...
cur, new, raw = load(CUR), load(NEW), load(RAW)
```

`cards_redownload.json` is git-ignored (`.gitignore:318`) and `_redownload/` is
git-ignored as a directory (`.gitignore:151`); the raw file does not exist in
this tree at all (`Test-Path` -> False). Running the tracked script therefore
dies with `FileNotFoundError` before printing one line. It is a one-off audit of
a re-download, but as a tracked tool it should say how to produce its inputs
(or take them as arguments) instead of crashing.

### C165 - `refresh.py --test` runs one test target, not the documented gate (M)

`cards/refresh.py:58-61`:

```python
def cargo_test():
    step("engine suite (cargo test --test run_all)")
    code = subprocess.call(["cargo", "test", "--test", "run_all"], cwd=str(ROOT / "engine"))
    return code == 0
```

`--test run_all` builds and runs only that one target. The project's gate is
`cargo test --tests` - all test targets, "the run_all crate plus extracted roots
such as llcg_bridge" (AGENTS.md) - which the earlier full run measured as 9
targets / 6,113 tests. So `refresh.py --test` can report success while the
llcg_bridge root (or any other extracted root) fails. Fix: pass `--tests`
instead of `--test run_all`.

### C166 - `pipeline_report.py` hardcodes an ability count that is 18% low (L)

`cards/pipeline_report.py:3` says the pipeline is
"936 Japanese ability texts -> parser -> abilities.json -> Rust engine", and
`s6_untested` prints

```python
print(f"abilities whose cards appear in NO rust test: {len(missing)} / 936")
```

(`:218`). `cards/abilities.json` currently holds **1,143** unique abilities
(`len(data["unique_abilities"])`, also what section 1 prints), so the
denominator in section 6 is wrong by 18% and the docstring misstates the corpus
size. The count is a one-line derivation from the loaded data - use it.

### C167 - The GBA OAM decoders read the wrong attribute bits (M)

Both the on-console capture (`platforms/gba/src/shot.rs:226-250`) and its host
mirror (`tools/gba_capture.py:218-241`) decode sprite attributes by hand. The
authoritative layout is in the `agb` 0.25 crate this port builds against
(`agb-0.25.0/src/display/object/unmanaged/attributes.rs:294-321`), whose bilge
bitfields are declared LSB-first:

```rust
struct ObjectAttribute0 { y: u8, object_mode: ObjectMode, graphics_mode: GraphicsModeInternal,
                          mosaic: bool, colour_mode: ColourMode, shape: u2 }
struct ObjectAttribute1Standard { x: u9, __: u3, horizontal_flip: bool, vertical_flip: bool, size: u2 }
```

i.e. `colour_mode` = attr0 bit **13**, `shape` = attr0 bits 14-15, `hflip` =
attr1 bit **12**, `vflip` = attr1 bit **13**, `size` = attr1 bits 14-15.

Both decoders instead use:

| read | code | correct |
|---|---|---|
| 8bpp? | `(a0 >> 15) & 1` (`shot.rs:232`, `gba_capture.py:231`) | `(a0 >> 13) & 1` |
| hflip | `(a1 >> 11) & 1` (`shot.rs:249`, `gba_capture.py:241`) | `(a1 >> 12) & 1` |
| vflip | `(a1 >> 9) & 1` (`shot.rs:250`, `gba_capture.py:242`) | `(a1 >> 13) & 1` |
| size index | `(a1 >> 12) & 0xF` (`shot.rs:247`, `gba_capture.py:240`) | `shape*4 + size` from `(a0 >> 14) & 3` and `(a1 >> 14) & 3` |

So the 256-colour decision is actually the high shape bit, the flip bits are
unused bits, and the size index folds both flips into the size - a flipped
sprite is looked up as a different size, and a square 16x16 is read as 8x16.
The 16-entry size table itself (`shot.rs:74-79`, `gba_capture.py:218-221`) is
also not the hardware's shape/size table (GBATEK: shape 0 =
8x8,16x16,32x32,64x64; shape 1 = 16x8,32x8,32x16,64x32; shape 2 =
8x16,8x32,16x32,32x64), though `platforms/gba/SPRITE_REFACTOR.md:16-18` lists
exactly those 12 legal agb sizes. The same wrong-bit pattern also treats attr0
bit 14 (shape) as the affine flag (`gba_capture.py:229-233`) and attr0 bit 9 as
the affine/disable test (`shot.rs:229`), which misses affine mode
(object_mode = 1 sets bit 8, not 9). And the first test on that same line,
`a0 & (1 << 15) == 0 { continue }`, treats the shape MSB as a validity flag:
every square and horizontal sprite (shape 0 and 1) is skipped outright, so only
vertical shapes reach the OBJ pass at all - the port draws its card art with
ordinary `DynamicSprite256` objects of mixed shapes.

These are diagnostics-only paths (the game renderer uses agb), but every
capture / SRAM frame they produce has wrong sprite extents and wrong 4bpp/8bpp
selection. Fix: decode attr0/attr1 with the agb bit layout above.

### C168 - Test coverage counts a card number mentioned in a comment (M)

`cards/test_inventory.py:2989` decides whether a test file covers an ability with a raw
substring match over the whole file text:

```python
hit = any(c in text for c in cards) or (base in text)
```

`text` comes straight from `collect_test_files` (`:1292-1306`, `p.read_text`), so
`//` comments count exactly like code. The same raw body is then used to
classify the test as DIRECT (`:3023-3030`: the card number, a const alias or a
helper name appearing anywhere in the body) and to set `direct_asserted`
(`:3065`: any `assert` in a body that reached the card). The module already has
`strip_rust_line_comments` (`:1913`, used by `split_rust_fns` at `:2013`) but
does not use it here.

So a test whose body merely documents `// PL!SP-bp1-005-R: ...` and asserts
something unrelated is counted as covering and directly asserting that card's
ability. The trigger-path ratchet narrows this (`trigger_path_verified` needs a
real dispatch in the body), but the `covered` / `direct_asserted` /
`behavioural` numbers - the ones the coverage report headlines - inherit it.

The depth ladder has the same raw-text read: `infer_ability_depth` sets
`has_assert = any("assert" in t for t in covering_texts)` (`:2595`) over the
whole covering file, comments included, so a commented-out assertion awards L1.

Fix: run the card/alias/assert scans over comment-stripped bodies (keep string
literals, since card numbers live in them).

### C169 - `audit_vs_official.py` does not fail on ability-text differences (L)

`cards/audit_vs_official.py` documents four checks - CARDS, NODES, TEXT,
CLAUSES (`:5-18`) - and prints all four results (`:150-161`), but the exit code
only counts three of them:

```python
bad = len(missing) + len(node_bad) + len(clause_bad)
return 1 if bad else 0
```

(`:163-164`). `text_bad` - the list of cards whose held ability string differs
from the official one - is omitted. A run where the only problem is text
mismatch (the most direct data-correctness signal) exits 0, so a CI/caller that
trusts the exit code sees a clean audit while section 2 lists differences.
Fix: add `len(text_bad)` to `bad` (or state explicitly why text diffs are
report-only).

### C170 - Sweep A counts `assert` in comments while the other sweeps strip them (L)

`cards/jidou_test_audit.py` defines `code_only` specifically because a comment
that quotes an assertion is otherwise counted as one (`:61-69`: "Without this, a
doc comment that QUOTES a bad assertion ... is reported as if the bad assertion
were still there"). Sweeps C, D and E use it (`:282`, `:301`, `:338`, `:403`),
but Sweep A does not:

```python
body = chunk[m.end():]
...
n = len(re.findall(r"assert", body))    # :177 - raw body, comments included
if n > 1:
    continue                            # :178-179 - not reported as weak
```

A test whose only real assertion is accompanied by a comment mentioning
"assert" (or by an identifier containing it) is counted as having two
assertions and silently drops out of the weak list - the opposite bias of the
comment problem `code_only` was written for. Fix: `body = code_only(body)`
before counting (and count `assert!`/`assert_eq!`/`assert_ne!` calls, not the
bare substring).

### C171 - `redownload_all.py --rebuild` promises "no network" but calls the API (L)

`cards/redownload_all.py:65-69` documents the flag as

```python
ap.add_argument("--rebuild", action="store_true",
                help="rebuild cards_redownload.json from the cached raw_details.json (no network)")
```

but the rebuild branch is

```python
if args.rebuild:
    raw = json.loads((RAWDIR / "raw_details.json").read_text(encoding="utf-8"))
    ...
    write_entries(raw, dict(all_codes()), merge_missing=args.merge_missing, previous=previous)
    return
```

(`:86-94`), and `all_codes()` (`:46-58`) starts with
`data = S._get_json("createSearchForm")` - a live HTTP request. So the offline mode
still needs the network (and fails without it), contradicting the help text
that scripts and users rely on. The comment at `:89-90` explains why the title
master is used, not why it must be fetched; the mapping could be cached with
the raw payloads or the call made only when `code_names` is actually needed.

`carried = carry_over_missing(...)` (`:177`) is also assigned and never used.

### C172 - `StringTable.intern` silently aliases every string past 65,535 to one index (L)

`cards/build_lib.py:38-46`:

```python
def intern(self, s: str) -> int:
    if not s:
        return 0
    if s not in self._index:
        if len(self._strings) >= 0x10000:
            return 0xFFFF
        self._index[s] = len(self._strings)
        self._strings.append(s)
    return self._index[s]
```

The class is documented as "String interning with u16 indices" (`:32`) and the
wire format references strings by u16, so the limit is real - but overflowing it
returns `0xFFFF` (whatever string happens to hold that index) for every further
distinct string, with no warning. Every ability compiled after that point would
decode with the wrong strings, silently. It is not reachable with the current
corpus (the blob is 0.82 MB), but a silent wrong-index return is worse than a
raise: `raise ValueError("string table overflow")` would fail the build loudly,
which is what the compiler's other limit checks do (e.g. `delta_encode_offsets`
asserts at `:276`).

There is a second consumer that makes the overflow worse:
`cards/compile_cards.py:91,95` writes `0xFFFF` as the sentinel for "no unit" /
"no ability" (`st.intern(...) if card.get("unit") else 0xFFFF`), so after an
overflow an absent field and an overflowing one become indistinguishable.

### C173 - One failed image download aborts the whole scrape AFTER cards.json was written (L)

`cards/scrape_expansion.py:445-449`:

```python
import httpx
todo = list(entries)
async with httpx.AsyncClient(timeout=60) as session:
    results = await asyncio.gather(*(one(session, k, entries[k]) for k in todo))
```

`asyncio.gather` defaults to `return_exceptions=False`, and `one()` calls
`r.raise_for_status()` (`:437`) - so a single 404/timeout on one card's art
cancels every other download and raises out of `download_images`. Nothing in
`main` catches it (`:507-508`), so the process ends with a traceback - and the
cards were already installed at `:503-505`, leaving cards.json updated with
missing webp art. This is the same failure shape as
`tools/decklog/fetch_new_card_images.py` (C135), but here it also leaves a
half-finished corpus update. Fix: `return_exceptions=True` (or a try in
`one()`), report the failed cards, and return a failure status instead of
raising after the write.

### C174 - Two scrapers stop paginating after page 1 when `total` is absent (L)

`cards/scrape_expansion.py:127-138`:

```python
data = _get_json("list", title=expansion, page=page, per_page=100, sort="no")
items = data.get("items", [])
if not items:
    break
out += items
if len(out) >= data.get("total", 0):
    break
```

and `cards/scrape_qa.py:68-73`:

```python
total = int(payload.get("total") or 0)
...
if not batch or len(items) >= total:
    break
```

Both compare the accumulated count against a **default of 0**: if the API
response ever lacks `total` (shape change, error envelope with `items`), the
condition is true after the first page and the scrape silently returns the
first 100 cards / QAs as if complete. `scrape_qa` even prints `total: 0` and
proceeds to merge the partial result. The safer loop is the one
`cards/audit_vs_official.py:77-85` uses: keep requesting while a page returns a
full `per_page` batch, and stop on a short/empty one. Fix: treat a missing
`total` as unknown (continue until a short page) rather than as zero.

### C175 - The group-tree generator renders "no unit" as the Python `None` (L)

`cards/gen_group_tree.py:100` stores every card under its `unit`, including the
`None` of cards that have no unit:

```python
single[s][u] += 1
```

and `:132-135` then formats the key straight into the markdown:

```python
for u, n in single[s].most_common():
    label = f"`{u}` ({n})" + ...
```

The generated `docs/GROUP_TREE.md` therefore contains literal `` `None` ``
cells - 7 lines, e.g.:

```
| **Aqours** | `ラブライブ！サンシャイン!!` | `CYaRon！` (160) ..., `None` (106) ...
| **Liella!** | `ラブライブ！スーパースター!!` | `5yncri5e!` (235) ..., `None` ...
```

A reader looking up a unit sees a Python sentinel where the document should
say "no unit" (or omit the bucket). Fix: `if u is None: continue` in the render
loop, or label it `` `(no unit)` ``.

### C176 - An unknown heart key compiles to heart00, the wildcard (M)

`cards/compile_cards.py:13-29` defines the known heart keys and
`:47-59` maps them:

```python
for color_str, count in h.items():
    if color_str == "b_all":
        col_idx = 7
    elif color_str.startswith("b_"):
        col_idx = HEART_COLORS.get(color_str[2:], 0)
    else:
        col_idx = HEART_COLORS.get(color_str, 0)
    result.append((col_idx, min(count, 255)))
```

The default is `0`, which is `heart00` - the colourless WILDCARD heart. So any
key the table does not know is compiled as "can be satisfied by any colour"
instead of failing. That is the most permissive possible interpretation: a
future `heart07` (orange printed heart) or a typo like `heart1` would make the
card demand a wildcard rather than the printed colour - and rule 8.3.16.1.1
says a wildcard can never become orange, so the compiled card would accept
requirements the printed card cannot. The same default applies to
`special_heart` (`:109`).

Today no such key exists (`base_heart` uses heart01..06 and `need_heart` adds
`heart0`), so this is latent - but the failure mode is silent acceptance, not
a loud error. Fix: use `HEART_COLORS[color_str]` (KeyError names the bad key) or
skip-and-warn explicitly.

### C177 - The QR capacity table is total codewords, not level-M payload (L)

`cards/deck_compression.py:29-38` defines

```python
# QR code capacity (version, bytes) for error correction level M
QR_CAPACITY = { 1: 26, 2: 44, 3: 70, 4: 100, 5: 134, ... 40: 3706 }
```

Those are the **total codeword counts** per version (data + error correction),
not the usable payload at level M. The repository's own QR encoder carries the
real RS block table in `web_ui/js/qrcode.min.js`; for the first versions it
reads `[1,26,19],[1,26,16],[1,26,13],[1,26,9]` (v1: total 26, M data
codewords 16) and `[1,100,80],[2,50,32],[2,50,24],[4,25,9]` (v4: total 100,
M data codewords 2x32 = 64). After byte-mode overhead (4-bit mode + 8-bit
length) v4-M holds 62 payload bytes, not the 100 this table claims.

Every QR version in the report is therefore underestimated (`bits_to_qr_version`
picks a version that cannot hold the data), including the "QR version 4
(33x33) check" section, which is exactly the feasibility question the script
exists to answer. Fix: store the M-level DATA codeword counts (or the
byte-mode payload capacities) from the RS block table.

### C178 - `effect_can_prompt` recurses into a key that never exists (M)

`cards/test_inventory.py:153-170`:

```python
if action in CHOICE_CAPABLE_WRAPPERS:
    return any(
        effect_can_prompt(sub) for sub in (effect.get("compound") or {}).get(
            "actions", []
        )
    )
```

`CHOICE_CAPABLE_WRAPPERS = {"sequential", "conditional_on_result",
"repeat_procedure"}` (`:129`), but no node in `cards/abilities.json` has a
`compound` key - measured 0 across every effect/cost/condition tree. The
wrapper's children live elsewhere:

- `sequential` -> `actions` (111 plain nodes plus many variants, e.g.
  `{"action": "sequential", "actions": [...]}`),
- `conditional_on_result` -> `primary_effect` / `followup_action`,
- `repeat_procedure` -> no sub-effect at all (`max_repeats`, `optional`).

So the recursion always returns `False` for a wrapper, and `can_prompt` is
decided only by `_action_can_prompt(action, effect)` - and `sequential` is not
in `CHOICE_CAPABLE_ACTIONS`. Since 278 abilities have a top-level `sequential`
effect (the largest single action), a wrapper whose children are
`move_cards` / `select_cards` / ... is classified "cannot prompt", and `_is_thin`
(`:3180-3191`) never asks it for choice-level evidence - the opposite of the
false positive the docstring was written to avoid.

Fix: recurse over the real child fields, e.g. `actions`, `primary_effect`,
`followup_action` (and `options`/`effect_steps` if they can nest).

### C179 - The soft-guard ratchet's legacy branch reports every unchanged site as new (L)

`cards/test_inventory.py:905-909` (`check_soft_guard_ratchet`):

```python
# Legacy count-shaped baselines still compare by length so this change
# is not a silent ratchet bypass; regeneration upgrades them to sites.
if isinstance(allowed, int):
    allowed = [f"legacy:{i}" for i in range(allowed)]
new = [s for s in sites if s not in allowed]
```

The comment says a legacy integer baseline is compared by LENGTH, but the code
turns it into placeholder strings (`legacy:0`, `legacy:1`, ...) that no real
site can equal - so `new` is every site in that file, and an unchanged file
with a legacy baseline reports all of its sites as NEW violations. The
identical branch exists in `check_drain_loop_ratchet` (`:949-951`).
`_ratchet` (`:759`) would instead raise `TypeError` on an int baseline, since
it takes `len()` of it.

Fix: compare `len(sites) > allowed` for the legacy int case (as the comment
says), or drop legacy support and fail with "regenerate the baseline".

### C180 - `member_has_hearts` is dead and loads the wrong file for its card fields (L)

`cards/test_inventory.py:1003-1042` defines `member_has_hearts`, but it has no
call site anywhere in the file (the reachability prune it fed was reverted -
see the comment at `:1088-1101`).

If it were revived it would silently return `False` for any colour filter: it
reads `CARDS_JSON = ROOT / "cards" / "abilities.json"` (`:44`) and looks at
`pool.values()` for entries with `type == "メンバー"`, `need_heart` and
`blade_heart` - but abilities.json contains no card entries at all (only
`unique_abilities` list items plus metadata), and those card fields live in
`cards/cards.json`. So the loop never finds a member and the function reports
"no member can satisfy this".

Fix: delete it with the reverted prune, or switch it to `cards/cards.json`
before any use.

### C181 - Three places give contradictory counts for the unplayable-live set, and none matches the run (L)

`cards/test_inventory.py:1202-1203` says, about the current three-slot bound:

> against this bound the pool has **ZERO** unplayable lives.

while `:1475-1476` says:

> Measured on this card pool: **46 of the 291 lives** that carry a need_heart,
> 15.8%, are provably unplayable.

Both describe `unplayable_live_cards()`, and `SMELL_DOCS["live_success_impossible_live"]`
(`:2531`) repeats both figures again in the text rendered into the tracked
`TEST_QUALITY.md`. Running it on the current tree (2026-12-18) gives one row:

```
$ py -3 unplayable_probe.py
unplayable_live_cards() rows: 1
  PL!S-cl1-013-CL ["heart05 needs 15, a stage's three slots hold at most 12"]
```

So none of the statements is current: not 0, not 46, and the live count is
409, not 291. The ZERO claims are stale because card data changed after the
bound fix; the 46 figure is a leftover from the earlier single-member bound.
Fix: state the method and let the printed report carry the number, or refresh
all three.

### C182 - The fn splitter treats a lifetime apostrophe as a string opener (L)

`cards/test_inventory.py:1994-2005` (`split_rust_fns`):

```python
elif instr:
    if c == "\\":
        j += 1
    elif c == instr:
        instr = None
else:
    ...
    elif c in "\"'":
        instr = c
```

A `'` always opens a "string" that runs to the next `'`, so a Rust lifetime
(`&'static str`, `<'a>`) swallows everything between it and the next apostrophe
- including braces. Measured on
`engine/tests/test_modules/characterization/corpus_smoke_test.rs`:

```
all fn defs: ['assert_state_invariants', 'zone_vecs', 'smoke_one_card', 'every_card_executes_without_panicking']
-- assert_state_invariants line 17 test False body lines 36
   fn starts inside body: ['zone_vecs']
```

`zone_vecs` starts at line 21 - inside the recorded body of
`assert_state_invariants` - because `Vec<(&'static str, &[i16])>` at :21 opens
the phantom string and the next `'` (:34) is past `zone_vecs`' braces. Every
consumer of fn bodies (helper profiling, `no_assert`/`no_drive`, `_assert_calls`
credit) then attributes the swallowed code to the wrong function; a `#[test]`
body with a lifetime would swallow the tests after it.

Fix: treat `'` as a char literal only when it has a closing `'` within the next
few characters (accounting for escapes), otherwise treat it as a lifetime and
keep scanning code.

### C183 - Eleven cards/ scripts hardcode one machine's absolute repo path (L)

Measured with
`git grep -l --fixed-strings -e 'C:\Users\trios\OneDrive\Documents\rabuka_reloaded' -- cards`:
**11** tracked files, each of the form

```python
ROOT = Path(r"C:\Users\trios\OneDrive\Documents\rabuka_reloaded")
```

Eight are under `cards/archive/` (`find_hasunosora.py`, `find_liella.py`,
`fix_fixture_names.py`, `peek_hearts.py`, `peek_icons.py`, `peek_optcost.py`,
`rank_field_gaps.py`, `scrape_all.py`), plus `cards/audit_field_coverage.py:17`,
`cards/audit_fixture_annotations.py:24` and `cards/gen_pbl02_card_table.py:17`.

Every other path in each script derives from it, so on any other checkout (CI
included) they raise `FileNotFoundError` at their first file read (e.g.
`audit_field_coverage.py:20` on `cards/abilities.json`,
`audit_fixture_annotations.py:25-27` on `engine/tests` / `cards.json`) before
printing anything.

This is the exact defect its sibling already fixed:
`cards/audit_id_in_assert.py:27-32` reads

> Derived from this file, not hardcoded. The previous absolute path meant that
> on any other machine - CI included - `rglob` walked a directory that does not
> exist, matched nothing, and the script printed "0 findings", which reads
> exactly like a clean result.

Fix: `ROOT = Path(__file__).resolve().parent.parent`, as the sibling does.

### C184 - The deck auditor's wildcard exclusion compares against a spelling the corpus never uses (L)

`tools/deck_audit.py:473-488` (`color_context`):

```python
for hk, v in (c.get("need_heart") or {}).items():
    if hk.startswith("heart0") and hk != "heart00" and int(v or 0) > 0:
        needed.add(hk)
```

`heart0` is the COLORLESS WILDCARD requirement, and the `hk != "heart00"`
guard was meant to exclude it. But the corpus spells it `heart0`, not
`heart00` (`cards/cards.json` need_heart keys are `heart01`..`heart06` plus
`heart0`), so the guard never matches and the wildcard is added to `needed`
as if it were a seventh colour.

The downstream filter uses `needed` to decide whether a candidate member's
hearts are relevant (`:525-528`, `hk in needed`), so a wildcard entry makes
`needed` non-empty in cases where the deck's lives have no real colour need -
which is exactly the condition `if needed and matched == 0: continue` was
supposed to key on. Fix: compare against `"heart0"` (or test
`hk in ("heart0", "heart00")`).

`color_context` itself now has the corrected guard - it defines
`WILDCARD_HEART_KEYS = ("heart0", "heart00")` with a comment saying the old
comparison "only against `heart00`, which the corpus never uses" (`:473-476`)
- but the same old guard still runs at four other sites in the same file:
`:340` (member colour supply), `:349` (needed colours from lives), `:409`
(orphan requirement per live) and `:544` (candidate-pool orphan filter). At
`:544` the consequence is direct: `supply` comes from `color_context`, which
excludes the wildcard, so every `heart0` requirement reads
`supply.get("heart0", 0) / tot_supply = 0 < 0.05` and is counted as orphan -
a live whose 3+ requirements are colourless is dropped from the pool as
unpassable. Measured corpus: `heart0` appears in 380 `need_heart` maps. The
partial fix is the pattern the `WILDCARD_HEART_KEYS` comment warns about:
one site corrected, the other four still on the wrong spelling.

### C185 - The GBA front-art path is documented as the BIOS SWI but calls the software decoder (L)

`platforms/gba/src/display.rs:1156-1163`:

```rust
/// Fill `dst` from a baked FRONT/UI blob (a BIOS LZ77 stream).
///
/// The per-frame path: native ARM via SWI 0x11, zero allocation, zero software
/// work. `dst` must fit the declared size; callers size it from the grid
/// (`tiles * 64`).
fn decompress_lz77(src: &[u8], dst: &mut [u8]) {
    lz77_decompress_wram(src, dst);
}
```

`lz77_decompress_wram` is the pure-Rust byte loop at
`platforms/gba/src/card_art_gen.rs:60-122` - no SWI, no BIOS. The same claim
appears at `display.rs:700` ("per-frame art takes the BIOS SWI") and `:1109`
("goes through [`decompress_lz77`] and the BIOS SWI instead"), and it is the
stated reason `tools/bake_card_art.py:90-106` chooses LZ77 over deflate for
fronts ("the BIOS SWI is native ARM assembly while miniz_oxide inflate is
software running at 16.78MHz").

So both per-frame paths are software decoders today (a simple LZ77 copy loop
vs miniz_oxide inflate), and the documented hardware justification for the
format split does not hold. The choice may still be right on measured decode
cost, but the docs should say so instead of attributing it to a BIOS call that
is not made. (And if the BIOS SWI were ever wired in, these streams would need
checking against the BIOS's flag-bit convention first - the in-tree encoder and
decoder agree with each other, not necessarily with the BIOS.)

The same rationale also contradicts itself about decode frequency:
`tools/bake_card_art.py:90-98` says fronts are "drawn on EVERY frame (a board
is ~28 placements, redrawn after `clear_layers` wipes the BGs)", while the
generated header it emits says decode runs "on sprite-cache misses (screen
transitions), never in a steady frame" (`platforms/gba/src/card_art_gen.rs`,
the TWO CODECS comment written at `bake_card_art.py:869-878`), and the runtime
does have a `CardSpriteCache` with `retain_key` (`display.rs:286-912`).
Fix: correct the comments and the baker's rationale.

### C186 - The PBLL02 table generator's output is absent and its hardcoded count is stale (M)

`cards/gen_pbl02_card_table.py` is tracked, but the file it generates -
`engine/tests/test_modules/expansion/pbl02_card_table_test.rs` (`:129`) - does
not exist in the tree and has never been committed (`git ls-files` shows only
the generator; `git log -- path` is empty). So the property the docstring says
is asserted "for all 172 PBLL02 card numbers at once" (`:9-11`) is asserted
nowhere.

Regenerating today would produce a broken test anyway. The template hardcodes
the count instead of deriving it from the rows it just built:

```python
assert_eq!(
    EXPECTED.len(),
    172,
    "the table should cover every PBLL02 card number; if an expansion import changed \
     the count, regenerate it rather than editing the number here"
)
```

(`:85-90`), while the rows come from `sorted(k for k in cards if "-pb2-" in k)`
(`:38`) - measured 252 such cards in the current `cards.json`. Regenerating
would write 252 rows and an assertion demanding 172, i.e. the advice
"regenerate it rather than editing the number" cannot work: the generator
writes the stale number itself. Fix: emit `{len(rows)}` in the template, and
commit the generated test (or drop the generator).

### C187 - The heuristic chooser returns `actions[0]` even when the engine rejected it (L)

`engine/src/bot/evaluation.rs:268-291`:

```rust
let mut best_idx = 0usize;
let mut best_val = f64::NEG_INFINITY;

for (i, a) in actions.iter().enumerate() {
    let mut sim = gs.clone();
    let result = game_setup::execute_action(&mut sim, a);
    if result.is_err() {
        continue;
    }
    ...
    if val > best_val { best_val = val; best_idx = i; }
}

actions[best_idx].clone()
```

`best_idx` starts at 0 and only moves on a successful, better action. If every
action is rejected (or the list is empty except failures), the function returns
`actions[0]` - the one action it just proved unexecutable. The rest of the bot
treats that as a hard rule: `main_dag.rs:2275-2278` skips an unexecutable root
because "that would let the bot vote for an action the engine refuses
(audit_1SMJT2 g3 d42)". This is the rollout policy, so a rejected action would
be replayed into the rollout state.

Fix: keep the last successful index in an `Option`, and fall back to a Pass (or
`actions[0]` only when nothing was attempted) when no action executed.

### C188 - `choose_mulligan_v4` still panics where the module says the panic was removed (L)

`engine/src/bot/strategy_common.rs:1-14` states the policy:

> every generation used to end its emission chain with
> `.expect("live set actions non-empty")` (and the mulligan equivalent).
> An empty legal-action list is an engine edge case, not a bot decision -
> instead of panicking we now `log::warn!` and return a synthetic skip/pass
> action

`emit_mulligan` follows it (`:257-267` falls back to
`empty_action_fallback("mulligan", ActionType::SkipMulligan)`), but the
transplanted `choose_mulligan_v4` still ends with

```rust
    .or_else(|| actions.first())
    .cloned()
    .expect("mulligan actions non-empty")
```

(`:644-654`). On an empty action list this panics inside the bot - in a no_std
console build that halts the machine - which is exactly the failure the module
doc says was replaced.

`choose_mulligan_curve` (`engine/src/bot/strategy_v7.rs:3060-3070`) ends with
the same `.expect("mulligan actions non-empty")` chain, so the panic survives
in two mulligan paths.

Fix: return `empty_action_fallback("mulligan v4",
ActionType::SkipMulligan)` like its sibling.

### C189 - ISMCTS rollouts discard the engine's refusal and score the unchanged state (L)

`engine/src/bot/ismcts.rs:111-118`:

```rust
let _ = TurnEngine::execute_main_phase_action(
    &mut state,
    &action.action_type,
    ...
);
game_setup::settle_single_player_state(&mut state);
```

and again for the rollout policy action at `:139-147`. When the engine rejects
the action, the error is dropped and the rollout continues from the untouched
state, so the value returned is attributed to an action that never happened -
the same rule the rest of the bot enforces (`main_dag.rs:2275-2278`: an
unexecutable root must not be scored on the untouched fair root).

Fix: on `Err`, return a sentinel (e.g. `(-1.0e4, false)`) or skip the action,
instead of scoring the no-op.

### C190 - The ISMCTS rollout drops `stage_area_index` when playing an action (L)

Inside `run_rollout`, the root action goes through `action_area`
(`engine/src/bot/ismcts.rs:116`), which prefers `stage_area_index` and falls
back to the `stage_area` string (`:93-97`). The rollout's own chosen action
does not:

```rust
p2.as_ref()
    .and_then(|p| p.stage_area.as_deref().and_then(parse_area)),
```

(`:144-146`). `ActionParameters::stage_area` is only filled when display is
enabled, and the headless arena turns display off (`bot_arena.rs:1334-1335`
explains exactly this), so in every arena rollout the area is `None` while the
root action had it. The engine then falls back to the first empty area, which
`bot_arena.rs:436-440` records as wrong for a baton touch onto a specific
occupied lane. Fix: use `action_area(p2)` for the rollout action too.

### C191 - Gained-ability use counts are read with the printed index space (M)

`engine/src/bot/observation.rs:197-215` walks the runtime-gained abilities with
their list positions and reads the use counters with those positions:

```rust
if let Some(gained) = state.gained_card_abilities.get(&card_id) {
    for (ability_index, ability) in gained.iter().enumerate() {
        ...
        features.limited_used = features
            .limited_used
            .saturating_add(state.ability_uses_used(card_id, ability_index));
        ...
        if ability.has_trigger(crate::triggers::TriggerKind::Activation)
            && state.ability_uses_used(card_id, ability_index)
                < ability.use_limit.unwrap_or(u8::MAX)
```

but `ability_uses_used` is keyed by `(card_id, ability_index, turn)`
(`core/game_state/abilities/trigger.rs:132-138`), and a gained ability's index
is `GAINED_ABILITY_INDEX_BASE + gidx` everywhere it is queued or recorded:
`trigger.rs:926-937` builds the queue entry (and the LiveSuccess fire key) that
way, and `turn/actions/mod.rs:1958-1964` records uses from
`entry.ability_index`. `GAINED_ABILITY_INDEX_BASE` is `10_000`
(`ability/types.rs:385`).

So the gained loop reads the counter of the PRINTED ability at the same list
position (or 0), not of the gained one: `limited_used` and `usable_activation`
in `PlayerFeatures` are wrong whenever a card has both printed and gained
limited abilities. The printed loop above (`:172-196`) is correct because
`card.abilities` really is indexed by printed index.

The same index space also collapses in the u8 encoding of the current queue
entry: `ability_queue_current_ability = entry.ability_index.u8_count()`
(`:801-802`) reports 255 for EVERY gained ability (10_000+ cannot fit a u8),
so the feature cannot tell a gained 起動 from a gained 常時.

Fix: pass `crate::ability::types::GAINED_ABILITY_INDEX_BASE + ability_index` in
both counter reads, and encode the gained index separately (e.g. a flag plus
the low index) instead of saturating it.

### C192 - `live_score` drops the additive score when a set modifier is active (L)

`engine/src/bot/observation.rs:317-335`:

```rust
let base = i32::from(card.get_score());
let set = state.mods.get_score_set_modifier(card_id);
let additive =
    state.mods.get_score_modifier(card_id) - state.mods.get_score_set_modifier(card_id);
let effective = if set != 0 {
    i32::from(set)
} else {
    base + i32::from(additive)
};
```

The engine's single source of truth for this is
`GameModifiers::effective_score` (`core/game_modifiers.rs:1196-1205`): an
active `set` replaces the printed `base`, but `additive` still stacks on top -
`overridden_stat(set, additive)` = `saturate_u8(set + additive)`
(`core/constants.rs:102-104`). The observation instead uses `set` alone, so a
live carrying both a `スコアはNになる` override and an additive modifier is
scored lower than the engine scores it in `PlayerFeatures.live_score`.

The `additive` derivation itself is correct (`get_score_modifier` returns
`entry.total()` = set + additive, `game_modifiers.rs:170-172`).

Fix: call `state.mods.effective_score(card_id, card.get_score())` instead of
re-deriving it.

### C193 - `PolicyNet::load_weights` panics on a truncated file despite returning `io::Result` (L)

`engine/src/bot/neural.rs:353-363`:

```rust
pub fn load_weights(&mut self, path: &str) -> std::io::Result<()> {
    ...
    let read_f32 = |buf: &[u8], p: &mut usize| -> f32 {
        let bytes: [u8; 4] = buf[*p..*p + 4].try_into().unwrap();
        *p += 4;
        f32::from_le_bytes(bytes)
    };
```

The slice `buf[*p..*p + 4]` is unchecked: a file shorter than the layout expects
panics with an out-of-range slice index instead of returning the `Err` the
signature promises. The file's own history says this exact failure mode
happened - `:95-105` describes a checkpoint that was shorter than the loader
expected and "the panic only surfaced at the last field because the loader had
been reading the following arrays at the wrong offsets" - and the project
otherwise treats partial artifacts as a real hazard (see the atomic-write
rationale in `cards/compile_abilities.py:686-703`).

Fix: have `read_f32` check `*p + 4 <= buf.len()` and return
`Err(ErrorKind::InvalidData)`, or slice with `buf.get(*p..*p + 4)` and propagate.

### C194 - The "fictitious play" in `commitment_game` never updates a strategy (L)

`engine/src/bot/v8_live.rs:625-653`:

```rust
let rounds = 24usize;
let mut my_regret = vec![0.0f64; candidates.len()];
let mut their_regret = vec![0.0f64; scenarios.len()];
for _ in 0..rounds {
    let mi = (0..candidates.len()).max_by(... my_regret[a] ...).unwrap();
    let ti = (0..scenarios.len()).max_by(... their_regret[a] ...).unwrap();
    let ours = pay[mi][ti];
    let theirs = -ours;
    for r in my_regret.iter_mut() { *r += ours; }
    for r in their_regret.iter_mut() { *r += theirs; }
}
```

Each round adds the SAME payoff to EVERY entry of each regret vector, so the
relative order never changes after the first round: `mi`/`ti` are fixed (Rust's
`max_by` returns the last maximum on ties), and `my_regret`/`their_regret` end
as constant vectors. The final `weights` is therefore the uniform mixture
(`:656-666`, every `their_regret[k]` equal) and `equilibrium` is just the
average payoff across scenarios - not the equilibrium of the matrix game.

That contradicts the docstring above (`:576-585`): "Iterated best response
(fictitious play) over the small game, both seats best-responding, converging
on a mutual best response." Real fictitious play keeps each seat's AVERAGE
strategy from its past best responses and best-responds to that mixture; here
nothing ever accumulates per action.

The arm is off by default (`commit_game` defaults to 0 and "Nothing selects
this"), so no shipped behaviour changes - but any measurement of the idea
would be measuring a uniform mix, not the equilibrium it claims.

Fix: maintain `my_avg`/`their_avg` counts of the best responses chosen each
round and best-respond to the opponent's average (`pay[i] · their_avg`), which
is the actual fictitious-play update.

### C195 - The zone-order pass "probability" is 0 or 1, not a probability (L)

`engine/src/bot/v8_live.rs:1276-1325` (`V8_ZONE_ORDER`):

```rust
for pool in pools {
    let mut wildcards_left = wildcards;
    let mut all_ok = true;
    for life in chosen { ... }
    if all_ok {
        return 1.0;
    }
}
0.0
```

The function is named and consumed as a PASS PROBABILITY, but it returns
`1.0` on the first sampled pool that succeeds and only `0.0` if none does - it
never divides by `pools.len()`. With 256 samples, one lucky pool reports a
certain pass. The pooled branch it replaces returns
`v8_model::pass_probability(pools, &need)`, a real fraction. Fix: count hits
and return `hits as f64 / pools.len() as f64`.

(The sequential model also ignores `pool[7]` - the wildcard hearts a yell
reveals - while counting only the lives' own `need[7]` wildcards, so even as a
fraction it would understate; the pooled path's `pass_probability` handles the
pool wildcard.)

### C196 - The forward walk discounts a baton by the most expensive member while sending the cheapest (M)

Rule 9.6.2.3.2 prices a baton touch as `own_cost - sent_cost`, where the sent
card is the member being replaced. Both forward-walk implementations in
`engine/src/bot/v8_model.rs` target the CHEAPEST occupied slot but charge the
discount of the MOST EXPENSIVE one.

`Forward::step` (`:2229-2238`, `:2285`):

```rust
let baton_slot = occupied.iter().copied().min_by_key(|&i| card_cost(db, self.stage[i]));
...
let discount = occupied.iter().map(|&i| card_cost(db, self.stage[i])).max().unwrap_or(0);
...
self.budget -= cost.saturating_sub(if sent >= 0 { discount } else { 0 });
```

`reachable_ceiling` (`:2358-2367`, `:2379`) repeats it:

```rust
let discount = stage.iter().copied().max().unwrap_or(0);
let baton_slot = stage.iter().enumerate().filter(|(_, cost)| **cost > 0)
    .min_by_key(|(_, cost)| **cost).map(|(i, _)| i);
...
cost.saturating_sub(discount)
```

With stage costs `[2, 7]` the walk sends the 2-cost member (its own comment at
`:2360-2361` says this is deliberate: "that leaves the expensive member in
place") but charges `cost - 7`. A cost-7 card therefore looks free instead of
costing 5, so the affordability test and the budget accounting both
overestimate what is reachable this turn - in the Main-phase leaf's
development signal and in `reachable_ceiling`, which prices the guides' curve.

Fix: use the sent member's cost (`card_cost(db, self.stage[baton_slot])`) as
the discount, or target the most expensive slot if the max discount is what
the model means.

### C197 - The live payoff ignores the single-card tie rule it takes set sizes for (L)

`engine/src/bot/strategy_v7.rs:890-916` (`expected_live_value`) receives
`set_size` and `opp_set_size` and immediately discards them:

```rust
let _ = (set_size, opp_set_size);
...
} else {
    let my_place = my_success < 2;
    let opp_place = opp_success < 2;
    value += both_pass * live_payoff(my_success, opp_success, my_place, opp_place);
}
```

The tie branch checks only the success count, but the function's own docstring
(`:511-515`) says it resolves a tie with "the one-card-set tie rule", and the
set sizes are exactly what that rule needs - they are passed in and thrown
away. `tools/analysis/guide_model.py:75-78` records the rule as
`TIE_PLACES_BELOW_TWO` plus `TIE_PLACES_ONLY_SINGLE_CARD_SET`, i.e. a tie places
only for a below-two player who set a single card; if that is right, a two-card
set at one success is credited with a placement it does not get.
(`macro_dp.rs:217-218,305` models the tie without the single-card half, so the
project is not consistent about the rule either.)

The function feeds v7's default live set (`choose_live_set_experiment` via
`choose_live_set_v7`), so the approximation reaches the baseline bot.

Fix: either apply `set_size == 1` (and `opp_set_size`) in the tie branch, or
drop the parameters and the docstring's claim.

### C198 - `useful_blades` weights deck categories by conditional, not marginal, probabilities (L)

`engine/src/bot/strategy_v7.rs:1709-1730`:

```rust
let mut expected = 0.0f64;
let mut remaining = deck_len;
for (vector, count) in &cats {
    ...
    let share = *count as f64 / remaining as f64;
    ...
    expected += share * f64::from(fills).min(f64::from(needed));
    remaining -= *count;
}
```

`remaining` shrinks as categories are visited, so `share` is
`count_i / (N - sum of earlier counts)` - the probability the first card is
category `i` GIVEN all earlier categories were not - not the marginal
`count_i / N` for a single draw. The weights therefore sum to more than 1:

With a 4-card deck in two categories of 2, the loop yields shares `0.5` and
`1.0` (sum 1.5), where one draw is 50/50. The final
`f64::from(blades) * expected.min(...)` over-prices blades whenever a deck has
several categories, which defeats the function's stated purpose (price blades
by whether the deck holds the colours a held life needs).

Fix: divide by `deck_len` for every category, or compute the exact expected
fill of one draw as `sum(count_i * fills_i) / deck_len`.

### C199 - The response model samples the opponent's real deck composition (L)

`engine/src/bot/strategy_v7.rs:1777-1822` (`opponent_response_inputs`) says at
`:1774-1776`:

> Both come from the live zone, which is public once set. Neither reads their
> hand or deck order beyond the same 256-draw model the check itself uses.

but `:1812` is

```rust
let (cats, deck_len) = experiment_flip_categories(gs, opp_seat, db);
```

and `experiment_flip_categories` (`:778-816`) builds its categories from
`gs.seated_pair(me)`'s `my.main_deck.cards` - with `me = opp_seat` that is the
OPPONENT's hidden deck, read card by card.

The project's own fairness standard says that is off limits: `v8_model.rs`'s
`FlipSampler::build_with_draws` doc (`:301-304`) reads "Their deck is hidden, so
this samples ours and calls it theirs", and `YIELD_PRIOR`'s comment (`:82-88`)
calls the opponent decklist "not fair information". In a real game the
opponent's deck composition is unknown; a bot that reads it is using hidden
state even if the result is only a pass-probability estimate.

Gated behind `V7_RESPONSE` (default off, `response_model_enabled`), so it does
not affect shipped play - but the experiment's numbers are produced with
information the shipped bot would not have. Fix: use the same stand-in as
`FlipSampler::build_with_draws` (our deck, or the measured density prior).

### C200 - A debug assert forbids what the V7_JUNK_LIVES arm deliberately does (L)

`engine/src/bot/strategy_v7.rs:2578-2580` and `:2672-2675`:

```rust
let lives_before_junk = count_lives(gs, &desired, db);
experiment_junk_fill(gs, me, db, &mut desired);
let n_lives = count_lives(gs, &desired, db);
...
debug_assert!(
    lives_before_junk == n_lives,
    "junk fill must never displace a life (D2b)"
);
```

But `experiment_junk_fill` has an arm that deliberately ADDS lives to the
junk set: with `V7_JUNK_LIVES=1` it collects the lives below the reliability
floor into `unplayable_lives` (`:1938-1959`) and the junk filter accepts them
(`:1973-1979`), so `count_lives` after the call is larger and the debug assert
fires in any debug build (the test suite runs in debug).

The two pieces are each intentional - the arm exists so a life the bot will
never set does not clog the hand, and the assert exists to protect D2b's
"junk never displaces a life" - but together they panic. Fix: either count only
the pre-existing lives (so adding a junk life is not a "displacement"), or
exclude the arm's lives from the assert.

### C201 - `V7_MULLIGAN_KEEP=all` still discards lives beyond three (L)

`engine/src/bot/strategy_v7.rs:3276-3286`:

```rust
// `V7_MULLIGAN_KEEP=all` keeps the entire opening hand.
...
if std::env::var("V7_MULLIGAN_KEEP").as_deref() == Ok("all") {
    members.clear();
}
```

Only the member list is cleared. Lives beyond the third were already pushed
into `discard` at `:3260-3267` ("Only three lives are usable per turn"), so a
six-card hand holding four lives still discards one under a flag that claims to
keep the ENTIRE opening hand. The ablation it exists for ("is discarding better
than keeping at all?") is therefore not a clean keep-all comparison.

Fix: gate the lives-over-three push on the same flag (or rename the flag and
document that it is keep-all-members).

### C202 - `v7plain` is now a bit-identical alias of `v7`, so its mirror measures nothing (M)

`engine/src/bot/v7_main.rs:1479-1488`:

```rust
fn choose_action_impl(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    _forced: Option<bool>,
) -> Action {
    // B2: the ISMCTS refinement ... is deleted with its module; the scored path below
    // is the default behavior the refinement fell back to.
    let scores = score_actions(gs, actions, me);
```

The `_forced` argument is ignored. `choose_action` passes `None` and
`choose_action_plain` passes `Some(false)` (`:1466-1477`), so the two entry
points run identical code, and `registry.rs` maps `v7` -> `strategy_v7::choose_action`
-> `v7_main::choose_action` and `v7plain` -> `v7_main::choose_action_plain`.

The doc on `choose_action_plain` still says it exists "so a mirror
`v7 vs v7plain` measures the search and nothing else" (`:1472-1474`), but the
search it was isolating was deleted in B2. A `v7 vs v7plain` mirror therefore
measures two identical policies - the exact "0 discordant games" shape this
codebase records elsewhere as a dead experiment, not a null result.

Fix: delete the `v7plain` seat (and this entry point) now that its variable is
gone, or give it a variable that still exists.

### C203 - Neural-search rollouts discard every execute error (L)

`engine/src/bot/neural_search.rs` calls the engine through
`crate::bin_common::execute_and_settle` and drops the `Result` at seven sites:

```rust
let _ = crate::bin_common::execute_and_settle(sim, chosen);        // :484 (RPS/order)
let _ = crate::bin_common::execute_and_settle(sim, &acts[adm[0]]);  // :489
let _ = crate::bin_common::execute_and_settle(sim, &chosen);        // :524 (rollout policy)
let _ = crate::bin_common::execute_and_settle(&mut sim, &root_actions[rel_i]); // :753
let _ = crate::bin_common::execute_and_settle(&mut sim, &root_actions[confirm_rel]); // :755
let _ = crate::bin_common::execute_and_settle(&mut sim, &act0);     // :984
let _ = crate::bin_common::execute_and_settle(&mut sim, &act);      // :1000
```

When the engine refuses an action the state is left unchanged, but the rollout
continues and the resulting value is backed up to that action's edge
(`:1046-1053`) - so a rejected action is credited with the outcome of doing
nothing. The bot elsewhere treats this as a hard rule (`main_dag.rs:2275-2278`:
an unexecutable root must not be scored on the untouched state; C189 records
the same discard in `ismcts.rs`). Fix: on `Err`, abort the rollout with a
neutral/terminal value or skip the edge, rather than continuing.

### C204 - The describe-fidelity report compares a raw EN string against a normalised source (L)

`cards/archive/describe_fidelity_report.py:52-60`:

```python
src = normalize(e["full_text"])
ja = normalize(e["describe_ja"])
en = e["describe_en"]
identical = ja == src or en == src
```

`src` and `ja` are normalized (icons stripped, parens removed, punctuation and
whitespace dropped) but `en` is the raw description, so `en == src` can only
match by accident. The report's "raw-text fallbacks" count (`:81`, `:95`)
therefore only ever sees the JA fallback; a describe_en that fell back to the
raw text is invisible.

Fix: `en = normalize(e["describe_en"])` - the field is displayed raw later
(`:90`), so keep the raw value separately if the display wants it.

### C205 - `archive/find_liella.py` looks for a group in the `unit` field (L)

`cards/archive/find_liella.py:9`:

```python
if c.get("type") == "メンバー" and c.get("unit") == "Liella!":
```

`Liella!` is a SERIES-level group, and the repository's own generated
`docs/GROUP_TREE.md` states that no unit is named after a group
(`cards/gen_group_tree.py:4-15`: "no unit is called after a group"); Liella!
members carry subunit units (`5yncri5e!`, `CatChu!`, `KALEIDOSCORE`, ...) or
none. The sibling probe does it correctly: `find_hasunosora.py:17` filters on
`series == target`. The script's "distinct Liella! members" line therefore
reports a near-empty list instead of the group's members.

Fix: filter on `series` (the group) or on `unit` for a specific subunit.

### C206 - The two field-coverage scripts carry already-diverged copies of the same accessor map (L)

`cards/audit_field_coverage.py:29-76` and `cards/archive/rank_field_gaps.py:18-39`
are copies of the same idea - map a JSON key to the Rust accessor a test would
read it through - and the copies already disagree:

| key | audit_field_coverage | rank_field_gaps |
|---|---|---|
| `discard_remaining` | absent | `discard_remaining_any` |
| `cost_limit_operator` | absent | `cost_limit_operator_any` |
| `stage_select_intent` | `stage_select` | absent |
| `post_debut` | `post_debut` | absent |

So a field the audit reports as "never asserted" can be silently considered
asserted by the ranking (and vice versa) purely because of which copy was
edited. The two scripts otherwise duplicate the card filter, the
`collect` walk and the blob construction line for line. Fix: one shared
module with the accessor map, as `cards/_resolve.py` does for resolution.

### C207 - Determinization can put one card instance in both hand and deck (L)

`engine/src/bot/determinization.rs:274-291` samples the opponent's unknown
hand from the remaining pool:

```rust
let hand_to_sample = view.hand_size.saturating_sub(hand_known);
let mut sampled = 0usize;
for i in 0..hand_to_sample {
    if i < remaining.len() && remaining[i] >= 0 {
        player.hand.add_card(remaining[i]);
        sampled += 1;
    }
}
remaining.drain(0..sampled);
```

`remaining` can hold `-1` placeholders: `resolve_counts` (`:51-62`) maps a
card_no that is not in the database (`card_no_to_id.get(..).unwrap_or(-1)`)
to `-1`, and the open-lists sampler feeds it decklist strings.

When a `-1` sits before a real card, the loop skips it (no `sampled += 1`)
but still consumed that position, and `drain(0..sampled)` then removes the
WRONG prefix. Example: `remaining = [-1, X, ...]`, `hand_to_sample = 1` -
the loop adds `X` to the hand (`sampled = 1`), and `drain(0..1)` removes the
`-1`, leaving `X` in `remaining` to be pushed into `main_deck` at `:287-291`.
The same instance is now in the hand and in the deck.

Fix: compact `-1`s out of `remaining` before sampling, or drain by the indices
actually taken.

### C208 - The history feature's turn delta is measured from the oldest event, so it is always 0 (L)

`engine/src/bot/encoding.rs:162-180` (`history_features`):

```rust
let turn_delta = obs
    .history
    .last()
    .map_or(0, |last| last.turn.saturating_sub(event.turn));
v[base + 3] = f32::from(turn_delta) / 30.0;
```

`obs.history` is newest-first: `observation.rs:831-846` builds it with
`state.action_history.iter().rev().take(OBS_HISTORY_EVENTS)`. So `.last()` is
the OLDEST event, and for every event newer than it `last.turn - event.turn` is
negative and saturates to 0; for the oldest event it is exactly 0. The
`turn_delta/30` dimension is therefore zero in every encoded state, even
though the docstring advertises it (`:156-161`) as part of the memory the net
was given.

The same comment says the events are encoded "oldest first", while the loop
writes them in stored (newest-first) order - harmless for a net trained on the
same encoder, but another sign the ordering was not thought through here.

Fix: measure against the newest event (`obs.history.first()`) or the current
turn, and encode in the documented order.

### C209 - The scraper's heart-colour table disagrees with the baked heart icons (M)

`cards/scrape_expansion.py:46` documents which colour each API heart field is:

```python
BASE_HEART_IDX = {"桃": "01", "緑": "02", "青": "03", "赤": "04", "黄": "05", "紫": "06", "無": "0"}
```

The baked icon assets say something different. Measured dominant opaque colour
of each `web_ui/img/texticon/heart_NN.png`:

| field | scraper label | icon colour (measured RGB) |
|---|---|---|
| heart01 | 桃 | pink (229, 24, 121) |
| heart02 | 緑 | **red** (231, 26, 16) |
| heart03 | 青 | **yellow** (252, 202, 0) |
| heart04 | 赤 | **green** (31, 171, 58) |
| heart05 | 黄 | **blue** (0, 161, 233) |
| heart06 | 紫 | purple (129, 34, 137) |

Four of six disagree. The rest of the tree sides with the icons: the AZALEA
specialist calls `heart04` "green" (`engine/src/bot/strategy_azalea.rs:61-84`,
and its guides build 10+ green hearts), トリコリコPLEASE!!'s entry uses
`heart04` both as its requirement (`need_heart: {heart04: 8}`) and in its
printed "10+ hearts" condition, and `docs/GROUP_TREE.md`-style colour reasoning
follows the same convention. The engine's own `BladeColor` enum
(`engine/src/core/card/data.rs:242-254`) names its variants 桃/赤/黄/緑/青/紫 in
declaration order - the icons' order, not `BASE_HEART_IDX`'s 桃/緑/青/赤/黄/紫.

Why it matters beyond naming: the table drives ability-text substitution -
`ICONS[f"[{_jp}ハート]"] = f"{{{{heart_{_idx}.png|heart{_idx}}}}}"`
(`scrape_expansion.py:99-102`) - so a `[緑ハート]` token in the API text is
stored as the RED icon. Either the table or the icons is wrong, and whichever
it is, hearts are mislabelled somewhere in the pipeline for every card that
carries a coloured heart token.

The same disagreement is printed as doctrine in `docs/ADDING_AN_EXPANSION.md:209-217`:
its base-heart column reads 桃=heart01, 赤=heart04, 黄=heart05, 緑=heart02,
青=heart03, 紫=heart06 - while the blade column in the SAME table follows the
icons' order (桃赤黄緑青紫 -> b_heart01..06, matching `BladeColor`), i.e. the doc
says heart04 is red and b_heart02 is red at the same time.

Fix: derive the label mapping from one authoritative source (the icon assets,
or the engine's `HeartColor` order) instead of a hand-written table.

A fourth copy of the same wrong shift is in `web_ui/js/utils/TextEnricher.js`
`ICON_MAP` (`:71-84`): ピンク→`heart_00`, レッド→`heart_01`,
イエロー→`heart_02`, グリーン→`heart_03`, ブルー→`heart_04`,
パープル→`heart_05`, 全色→`heart_06` - i.e. it starts at the COLOURLESS
`heart_00` icon and walks up one, so every named colour renders the icon of
the previous one (and 全色 renders `heart_06` rather than the all-heart).
The measured icon colours say pink is `heart_01` and the rest follow
`heart02..06`.

### C210 - The DECK_DUP error diagnostic fires on the determinization padding path (L)

`engine/src/core/zones.rs:1112-1126` makes `add_to_bottom` / `add_to_top` /
`insert_at` log at ERROR level when the id is already in the deck:

```rust
fn warn_if_duplicate(&self, card_id: i16, op: &str) {
    if card_id >= 0 && self.cards.contains(&card_id) {
        log::error!("[DECK_DUP] {} card {} but main_deck already holds it ...", op, card_id);
```

justified as "one physical card exists once ... report it at the WRITE".

But `engine/src/bot/determinization.rs:292-304` deliberately pads a sampled
world by pushing the SAME id until the deck reaches its public size:

```rust
while player.main_deck.cards.len() < view.main_deck_size {
    let pad_id = match first_card_no { Some(_) => first_id, None => self.fallback_id };
    match pad_id {
        Some(cid) => { player.main_deck.add_to_bottom(cid); }
        None => break,
    }
}
```

The first iteration can already duplicate (the pad card is usually still in
the remaining pool), and every further one is a guaranteed `[DECK_DUP]`
ERROR. The loop is reached whenever the pool holds unresolvable entries
(`-1`, see C207) or fewer cards than the public deck size.

So the diagnostic that is supposed to mark a conservation failure fires on an
intended construction. Fix: push padding through a raw/no-warn path (the
determinized world is a throwaway simulation, not the conserved game state),
or make the pad choose a card not already present.

### C211 - `contains_card` is documented as checking every zone but checks six (L)

`engine/src/core/player.rs:792-800`:

```rust
/// Returns true if the given card ID exists in any of this player's zones.
pub fn contains_card(&self, cid: i16) -> bool {
    self.stage.stage.contains(&cid)
        || self.hand.cards.contains(&cid)
        || self.live_card_zone.cards.contains(&cid)
        || self.success_live_card_zone.cards.contains(&cid)
        || self.energy_zone.cards.contains(&cid)
        || self.waitroom.cards.contains(&cid)
}
```

Missing from "any of this player's zones": `main_deck`, `energy_deck`,
`stage.under_cards`, `exclusion_zone` - all listed by the complete sibling
`all_card_ids` (`:691-710`) in the same impl.

The callers use it for OWNERSHIP attribution, not just a membership test:
`fire_opponent_cause_watchers_for_move` (`core/game_state/abilities/trigger.rs:645-651`)
returns early when neither player "contains" the moved card, and
`record_state_change` (`core/game_state/state_changes.rs:164-180`) falls back to
the queue entry's player when the activating card is not found. Today that
mostly degrades gracefully, but a card that just left a checked zone (or sits
under a member) is silently attributed to nobody.

Fix: either include the remaining zones (delegating to `all_card_ids`), or
narrow the doc to the zones it really checks and rename it (e.g.
`in_public_zones`).

### C212 - `ZoneId::EnergyZone` never round-trips through its own string form (L)

`engine/src/core/types.rs:851-885` parses both energy spellings to ONE variant:

```rust
"energy" | "energy_zone" => Some(ZoneId::Energy),
```

while `to_str` (`:888-923`) distinguishes them:

```rust
ZoneId::Energy => "energy",
ZoneId::EnergyZone => "energy_zone",
```

So `from_str(to_str(ZoneId::EnergyZone))` is `Energy`, not `EnergyZone`.
The `PartialEq<&str>` impl inherits this (`:1027-1031` converts with
`from_source_str` then compares exactly), i.e. `ZoneId::EnergyZone ==
"energy_zone"` is **false** while `ZoneId::Energy == "energy_zone"` is true -
even though `equivalent()` (`:942-948`) exists to declare those two the same
zone.

`EnergyZone` is constructed directly in engine code (`game_state/abilities/mod.rs:727`,
`ability/effects/energy.rs:61`, `ability/effects/move/transport.rs:47`), so a
later string comparison against it silently fails. Fix: give `EnergyZone` its
own parse arm, or make the string comparisons go through `equivalent()`.

### C213 - A mismatched value tag desyncs the bytecode stream instead of failing the decode (M)

The primitive readers in `engine/src/ability/vm.rs` consume the TAG byte and,
for any tag they do not expect, return `None` WITHOUT consuming the payload:

```rust
fn read_arc_str_value(&mut self) -> Option<ArcStr> {
    let tag = self.read_u8()?;
    match tag {
        TAG_NULL => None,
        TAG_STR => { ... }
        _ => None,        // tag consumed, payload still in the stream
    }
}
```

(`:524-534`; the same shape in `read_string_value` `:512-522`,
`read_u32_value` `:565-572`, `read_bool_value`, `read_card_type_value`,
`read_operation_value`, ...).

That is safe only where the caller propagates the `None`. `decode_ability`
(`:1171-1201`) assigns three fields without `?`:

```rust
"triggerless_text" => { triggerless_text = bc.read_string_value(); }
"triggers" => { triggers = bc.read_arc_str_value(); }
"use_limit" => { use_limit = bc.read_u32_value(); }
```

On a tag mismatch the loop then reads the next "key" from the middle of the
unconsumed payload. The decoder can still finish with `Some(Ability)` carrying
wrong values - and no `note_decode_fallback` is recorded, so the
`bytecode_no_silent_decode_fallbacks` oracle stays at zero. That is the exact
silent wrong-op the decode-audit design exists to prevent.

Fix: for an unexpected tag either skip the value (`skip_value_with_tag`) or
return `None` so the ability decode fails loudly, and use `?` at the field
sites.

### C214 - Two heart-index tables disagree for five of eleven colours (L)

The engine and the bot both map `HeartColor` to an array index, with different
answers:

| variant | `HeartColor::index()` (`core/card/data.rs:105-122`) | `hc_index()` (`bot/strategy_common.rs:57-79`) |
|---|---|---|
| Heart00 | 0 | 0 |
| Heart01-06 | 1-6 | 1-6 |
| BAll | **0** | **7** |
| Draw | **0** | **8** |
| Score | **0** | **9** |
| All | **7** | **10** |
| Orange | **8** | **0** |

Both are deliberate - the engine table is the 8-bucket heart space and the
bot's is the 11-slot `Acc` - and each is documented at its own site
(`game_modifiers.rs:103-118` for the engine's non-injective table, `hc_index`'s
comment for the Orange fold). But nothing cross-references them, and they meet
in the same functions: `v8_model::feasible(pool, need)` (`v8_model.rs:197-215`)
takes `pool` built with `index()` (`board_pool`, `:127-144`) and `need` built
with `hc_index()` (`life_need`, `:224-238`). For every real card the two agree
(requirements only carry heart01-06 and heart0), but a heart that is `BAll`,
`Draw`, `Score`, `All` or `Orange` is counted in a different bucket by each
side - e.g. an Orange heart on the board is dropped by `board_pool` (`idx < 8`
fails at index 8) while `hc_index` would have put it in the grey bucket.

This is the same near-duplicate class as C70's four `normalize_card_no`s: one
concept, several tables, no test that they agree. Fix: name the two spaces
distinctly (e.g. `heart_bucket()` vs `acc_slot()`), or derive one from the
other with a documented conversion.

### C215 - `get_heart_modifier(card, Heart00)` counts the Heart00 entry twice (L)

`engine/src/core/game_modifiers.rs:1093-1109`:

```rust
pub fn get_heart_modifier(&self, card_id: i16, color: HeartColor) -> i16 {
    let by_color = self.heart_modifiers.get(&card_id);
    let color_val = || -> i16 {
        by_color.and_then(|colors| colors.get(&color)).map_or(0, |e| e.total())
    };
    let wildcard_val = || -> i16 {
        by_color.and_then(|colors| colors.get(&HeartColor::Heart00)).map_or(0, |e| e.total())
    };
    color_val().saturating_add(wildcard_val())
}
```

The Heart00 entry is added as a wildcard to every colour query - but when
`color` IS `HeartColor::Heart00`, both closures read the same entry and its
value is added twice. `Heart00` is queried for real:
`stage_buff_hearts` (`bot/strategy_common.rs:401-421`) loops over
`ALL_COLORS`, whose first element is `Heart00`, so a Heart00 heart buff is
reported at double strength there (and that value feeds v7's buff accounting).

Fix: `if color == HeartColor::Heart00 { color_val() } else { color_val() + wildcard_val() }`.

### C216 - The card-record length guard is five bytes short of what the decoder reads (L)

`engine/src/core/card_binary.rs:149-184`:

```rust
fn decode_card_from_record(rec: &[u8], strings: &[&str]) -> Option<Card> {
    ...
    if data.len() < 20 {
        return None;
    }
    ...
    let type_flags = data[18];
    let cost_val = data[19];
    let blade_val = data[20];
    let score_val = data[21];
    let num_base = data[22] as usize;
    let num_blade = data[23] as usize;
    let num_need = data[24] as usize;
```

The guard admits records of 20-24 bytes, but the fixed part of a record is 25 bytes (9 u16 fields + 7 u8 fields, see `cards/compile_cards.py:encode_card`), and the code indexes up to `data[24]`. A truncated last record - `decode_all_cards_from_slice` clamps a record's end to the blob length (`:351`), and `decode_card_from_blob` slices to the end of the blob (`:323`) - therefore panics with an out-of-range index instead of returning `None`.

Fix: `if data.len() < 25 { return None; }`.

### C217 - An unpayable cost aborts the ability search instead of trying the next ability (L)

`engine/src/turn/actions/mod.rs:490-528` documents its loop as "Find the
requested ability, or the first one for legacy callers, that can be activated
from the current location", and handles a used-up ability correctly:

```rust
if !crate::ability::util::ability_under_use_limit(game_state, &key, use_limit) {
    continue;                      // :515 - try the next ability
}
Self::check_mandatory_activation_cost(
    game_state, &player_id, &ability, player.energy_zone.active_count(),
)?;                                 // :518-523 - aborts the whole search
ability_to_activate = Some(...);
break;
```

`check_mandatory_activation_cost` returns `Err` when the cost exceeds active
energy, and the `?` propagates it out of `handle_use_ability`. So a card whose
first 起動 ability is unaffordable fails the whole `UseAbility` action even
when a later ability on the same card is payable - the opposite of the
use-limit arm beside it. (With an explicit `ability_index` the other
abilities are skipped by the `requested` filter, so this only bites the legacy
`None` callers.)

Fix: on an unaffordable cost, `continue` to the next ability (remembering
the first error for the final message) instead of returning.

### C218 - Queue-level choice routing derives the opponent from a p1/p2 literal (L)

`engine/src/ability/queue.rs:733` (inside `pause_for_choice`):

```rust
let opp = if entry.player_id == "p1" { "p2" } else { "p1" };
Some(crate::core::player::PlayerId::from(opp))
```

This is the exact pattern the sibling router in `turn/actions/mod.rs` documents
as wrong (`route_sub_choice_player`, `:1791-1809`): it now calls
`try_opponent_id(&current)` and, when that fails, logs an error and leaves
`choice_player_id` untouched rather than "set it from an unresolvable id
(the legacy `opponent_id` silently substituted player1)".

`PlayerId` keeps non-canonical spellings verbatim (`core/player.rs:55-73`,
`Custom(Arc<str>)`), so for an entry whose player id is `"player1"` (or any
custom id) the literal comparison is false and the opponent is set to `"p1"`
regardless of seat - a wrong-player routing with no guard. Canonical games
always use "p1"/"p2", so this is latent, but the queue path is the one that
was fixed elsewhere.

Fix: use `game_state.try_opponent_id(...)` here too (or route through the same
helper).

### C219 - `excluded_matches` promises group-name normalisation but compares strings exactly (L)

`engine/src/core/card/effect.rs:301-308`:

```rust
/// True when an exclusion list is exactly the one group an inclusion names.
///
/// Both spellings can occur in the corpus, so the comparison is by the same
/// whitespace-and-micro-sign normalisation `card_matches_group_str` uses rather than by
/// string equality.
fn excluded_matches(excluded: &[String], included: &str) -> bool {
    excluded.len() == 1 && excluded[0] == included
}
```

The body is plain `==` - no whitespace stripping, no micro-sign fold - so the
doc describes a normalisation that is not there. A group printed `μ's` in one
place and `μ’s` (micro sign) or with surrounding spaces in another compares
unequal, and the exclusion then does not fire.

Fix: normalise both sides the way `card_matches_group_str` does (or call it),
or correct the doc and accept the exact-match limit.

### C220 - `count_or` and `count_any` answer the same question differently (L)

`engine/src/core/card/effect.rs` has two count readers:

```rust
pub fn count_any(&self) -> Option<u8> {          // :1589-1595
    self.count.or_else(|| self.kind.as_deref().and_then(|f| f.count))
}

pub fn count_or(&self, n: u8) -> u8 {            // :1830-1832
    self.count.unwrap_or(n)
}
```

`count_any` merges the top-level field with the filter's copy; `count_or`
reads only the top-level one. For an effect whose count lives in the filter
(which the JSON shim can produce - `kind_from_action` reads `count` into the
filter), `count_any()` returns `Some(5)` while `count_or(1)` returns `1`. The
names give no hint that one sees the filter and the other does not, and both
are used on the same effect structs.

No divergence is reachable today (both are populated from the same wire key
and the bytecode decoder copies the top-level value into the filter), which is
why this is latent - but the two should answer the same question the same way.

Fix: `count_or` should be `self.count_any().unwrap_or(n)`.

### C221 - A passed live with total score 0 is recorded as a failure (L)

`engine/src/turn/live/cheer.rs:306`:

```rust
let won = all_passed && pre_score > 0;
results[seat_index] = (won, no_excess);
```

and those results become `p1_live_success_this_turn` / `p2_live_success_this_turn`
(`:312-319`), which ライブ成功時 conditions read.

Passing the check is what makes a live succeed - 8.4.3.2 places the sole
passer "regardless of score" - so the extra `pre_score > 0` turns a passed
live into a reported failure whenever the total is 0. That is reachable: 11
live cards in `cards/cards.json` print score 0 (e.g. the cheapest utility
lives), and a set of them with no score icons and no constant bonus sums to 0.

The same condition appears again in `finalize_snapshot_fields`
(`turn/live/resolution.rs:413`):

```rust
snap.success = snap.lives.iter().all(|l| l.passed) && snap.total_score > 0;
```

There the `> 0` doubles as the "no live was performed" guard (an empty live
zone forces `total_score` to 0 at `:399-412`), so it conflates two different
cases: a live that passed and scored 0, and a seat that never performed.

Fix: `let won = all_passed;` in cheer.rs (the score belongs to the
comparison, not to success), and in resolution.rs key the empty-zone case on
`zone_empty` instead of on the score.

### C222 - The allocation backtracking search only accepts fully spent budgets (L)

`engine/src/turn/live/scoring.rs:157-171`: the smart greedy allocator runs
first, and only when `allocations_pass` rejects it does `backtrack_allocate`
run; if that returns `None` the failing greedy result is returned anyway
("Fallback: return greedy result even if some cards failed").

The backtracking search, however, only accepts leaves that spend every budget
exactly:

- `try_surplus_compositions` (`:561-566`), the surplus-colour composition for
  a card's heart0 bucket:
  ```rust
  if color_idx >= colors.len() {
      if remaining > 0 { return false; }
      return Self::try_phase4(...);
  }
  ```
- `try_all_distribution` (`:742-754`), the icon_all distribution:
  ```rust
  if di >= deficit_indices.len() {
      if remaining > 0 {
          // icon_all left but no deficits → use for heart00 surplus
          *pool = saved_pool; allocs.truncate(saved_len); return false;
      }
  ```

Spending fewer hearts than the budget and leaving the rest in the pool for a
later card is legal (and often necessary), but no leaf can represent it. The
`SuffixDemand` prune is only a necessary condition, so nothing else rejects
the valid subtree - the search simply never reaches it.

Worked example (hand-traced through the code): two lives, A needing 2 any
hearts (`need[0] = 2`) and B needing 2 pink (`need[1] = 2`); pool pink = 2,
icon_all = 3.

- Greedy gives A both pinks and 2 icon_all, leaving 1 icon_all for B → B
  short by one → `allocations_pass` false.
- Backtracking, card A: the surplus composition must spend both pinks
  (`remaining > 0` at `:562` rejects take = 1), reaching `try_phase4` with
  filled = 2/2; `all_count = 3 > 0` and there are no deficits left, so
  `try_all_distribution` hits `:743` with `remaining = 3` and rejects. Card A
  fails, so `backtrack_allocate` returns `None`.
- A valid allocation exists: A takes 1 pink + 1 icon_all, B takes 1 pink +
  1 icon_all (one icon_all spare).

So the one live that could pass is failed. Fix: accept a leaf with leftover
budget (leave it in the pool and recurse to the next card); the budgets are
upper bounds, not obligations.

### C223 - `hearts_satisfy` claims to be the single definition, but scoring keeps two more copies (L)

`engine/src/turn/live/mod.rs:239-271` documents `hearts_satisfy` as

> One definition, shared by live resolution and live scoring so the two cannot drift.

yet `engine/src/turn/live/scoring.rs` carries two private re-implementations of
the same rule:

- `allocations_pass` (`:391-446`), per card at `:406-444`: total check, then
  the heart0 bucket covered by `filled[1..7] + filled[0] + icon_all`, then each
  colour deficit paid from the remaining `icon_all`.
- `card_ok_with_wildcard` (`:823-848`): the same three steps again.

All three agree today (I compared them line by line), but the drift the doc
warns about is exactly what the copies allow: any future change to the
wildcard spend order has to be made in three places, and the two in scoring.rs
are private so a test through the public `hearts_satisfy` cannot catch them.
Fix: have both scoring call sites call `hearts_satisfy` (it is
`pub(crate)`, same crate).

### C224 - The GBA sort table labels the series groups wrongly and lists SECL twice (L)

`engine/src/game/deck_ordering.rs:12-42` is the single source of truth for the
GBA deck builder's navigation order, with a group per series prefix:

```rust
"PL!",      // μ's (most common)
"PL!SP",    // μ's Special
"PL!S",     // Aqours
"PL!N",     // 虹ヶ咲
"PL!HS",    // Liella!
"LL",       // 蓮ノ空
```

Measured against `cards/cards.json` (card count and the dominant `series`
value per prefix): PL! = 553 (ラブライブ！), PL!SP = 657
(ラブライブ！スーパースター!!), PL!S = 592 (サンシャイン!!), PL!N = 692
(虹ヶ咲学園), PL!HS = 468 (蓮ノ空女学院), LL = 37 (ラブライブ！). So PL!SP is
Superstar, not "μ's Special"; PL!HS is Hasunosora, not Liella!; LL is the
generic Love Live prefix, not 蓮ノ空. The order is justified as
"popularity/frequency" ordering, which is only meaningful if the labels are
the real groups.

The same table also repeats one rarity: `"SECL"` appears at `:36` and again at
`:41`, and `rarity_priority` (`:50-52`) can only ever return the first
position, so the second is dead.

Fix: correct the comments from the measured series mapping, drop the duplicate
`SECL` (and decide where the unlisted prefixes LL!, PL!SIM, IKZL and PYHN
belong).

### C225 - `encode_setup` silently drops the deck image, and the peer then waits forever (L)

`engine/src/game/link.rs:262-270`:

```rust
pub fn encode_setup(seed: u64, deck: &SavDeck) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    v.push(MSG_SETUP);
    v.extend_from_slice(&seed.to_le_bytes());
    if let Ok(mut image) = crate::game::sav::encode_sav(core::slice::from_ref(deck)) {
        v.append(&mut image);
    }
    v
}
```

The sav codec deliberately rejects bad decks - name empty or >= 32 bytes, 0
or more than 72 cards, a card number over 24 bytes (`sav.rs:122-177`, doc:
"Rejects oversize names / card numbers / counts loudly instead of truncating
silently"). Here the error is swallowed and a seed-only packet is still
returned. The receiver's `decode_setup` (`:274-287`) then returns `None` (empty
image = `TooShort`), so the peer never records a setup.

Both setup loops treat that as silence and retry forever: `match_runner.rs:487-515`
and `platforms/gba/src/bin/rabuka_gba.rs:82-113` only abort on B (the GBA loop
never checks link liveness at all). A 32-byte deck name or a 73-card deck
therefore hangs the link screen with no message. The margins are thin: every
baked deck is exactly 72 cards (the cap), and the GBA builder already refuses
such a deck at save time (`deck_builder.rs:569`) - but the setup path never
sees that error.

Fix: return `Result` from `encode_setup` (or log and refuse), and have the
setup loops show "deck cannot be sent" instead of retrying forever.

### C226 - The DUO scenario duplicates deck cards into the hand and sets 15 active energy on a 12-card zone (L)

`arrange_duo_scenario` (`engine/src/game/match_runner.rs:537-566`) builds the
3DS Scenario Debug state:

```rust
let extra: Vec<i16> = gs.player1.main_deck.cards.iter().take(4).copied().collect();
...
p.hand.add_card(duo);
p.hand.add_cards(extra);
p.energy_zone.set_active_count(15);
```

`extra` is copied from the top of the main deck but never removed from it, so
four card instances exist in the hand AND in the deck at the same time - the
one-physical-card-one-zone conservation every real move path maintains (and
what the `[DECK_DUP]` diagnostic exists to surface, C210).

The energy line writes the count field directly (`set_active_count`,
`core/zones.rs:959-962`, no clamp), but a deck holds at most 12 energy cards
(`validate_deck_construction`, `game/deck_builder.rs:97-102`). The zone's
documented positional convention is "cards[0..active_energy_count] are
active" (`zones.rs:1001-1013`), so the scenario runs with 15 active energy
backed by 12 cards - three phantom energy - and any later `push_active` uses
the wrong boundary.

Fix: drain the four cards from the deck (`main_deck.cards.drain(..4)`) and give
the energy zone real cards (or clamp `set_active_count` to `cards.len()` and
accept 12).

### C227 - The SelectPosition menu ignores the choice's allowed areas and offers all three (L)

`handle_choice`'s `SelectPosition` arm (`engine/src/game/menu.rs:1178-1198`):

```rust
let items: Vec<String> = ["Left", "Center", "Right"].iter().map(|s| s.to_string()).collect();
let sel = menu_select(ui, &items, prompt, allow_skip);
match sel {
    None => TurnEngine::resume_with_choice(gs, Some(-1), None).ok(),
    Some(idx) => TurnEngine::resume_with_choice(gs, Some(idx.i16_count()), None).ok(),
}
```

But the choice carries the allowed areas in `position`
(`Choice::SelectPosition { position, .. }`, `ability/types.rs:168-182`), and
the engine's own action generator expands exactly that list
(`game/game_setup.rs:1557-1590`: `position.split(',')` -> one action per
area). The human menu never reads it: a choice offering only `center,right`
still shows "Left", and the resolver accepts it - the card_id channel is
range-checked only against 0..2 (`turn/actions/mod.rs:1441-1453`), not against
the offered set. The bot's answer has the same shape: `ai_handle_choice`
(`match_runner.rs:157-160`) rolls 0..2 regardless of `position`.

So a human or AI can move a card to an area the effect never offered.

Fix: build the menu items from `position.split(',')` (as game_setup does) and
send the ordinal through the indices channel, or reject an answer outside the
offered list.

### C228 - `settle_auto` keeps advancing RPS / first-attacker phases that `advance_phase` ignores (L)

`engine/src/game/game_setup.rs:487-516`:

```rust
if is_automatic_phase(gs)
    || matches!(gs.current_phase, Phase::RockPaperScissors | Phase::ChooseFirstAttacker)
{
    TurnEngine::advance_phase(gs);
} else { break; }
```

`advance_phase` (`turn/phases.rs:408-785`) has no arm for either phase: its
match over `current_phase` ends in `_ => {}` (`:782`), and the only early
return covers the mulligan phases (`:416-421`). So on a normal opening -
`setup_game` leaves the state in `RockPaperScissors` (`:358-364`) - every
`settle_auto` call spins **500** no-op advances and then logs

```
[SETTLE_AUTO_CAP] phase=... pending_choice=false result=Ongoing
```

which reads as "the loop is spinning without reaching a decision", i.e. a
stall, on a perfectly normal state. That fires several times per game (after
setup, after each RPS pick, after the first-attacker pick - each followed by
`reset_loop_detection` + `settle_auto` in the match loops).

The sibling settle is explicit about the correct set: `settle_single_player_state`
(`:416-483`) advances only `is_automatic_phase` phases and stops at RPS. Fix:
drop the RPS/ChooseFirstAttacker clause here too (their actions are offered by
`generate_possible_actions`, `:754-758`), or give `advance_phase` real arms.

### C229 - The draw-any-number and order menus read only the LAST DIGIT of the maximum (L)

`engine/src/game/game_setup.rs:1237-1243`:

```rust
let max_count = description
    .matches(char::is_numeric)
    .next_back()
    .and_then(|s| s.parse::<i16>().ok())
    .unwrap_or(5);
return (0..=max_count).map(|n| { ... }).collect();
```

and the same shape for the card-order count (`:1268-1273`). `next_back()` yields
the last numeric CHARACTER, not the last number, so a two-digit maximum is
misread: "Draw up to 10 cards" -> `'0'` -> `0`, and the menu offers only
"Draw 0 (skip)"; an order prompt for 10 cards yields `count = 0`, i.e. an empty
action list. A description with no digits silently falls back to 5 (draw) or 3
(order), which may exceed the engine's real maximum.

These menus are the only way a player or `ai_handle_choice` can answer the
prompt, so the misparse directly removes legal options.

Fix: parse the last run of digits (or carry the real maximum on the `Choice`
instead of re-reading prose).

### C230 - `heart_color_index` maps Orange to index 8, but every target is 8-wide (L)

`engine/src/game/display.rs:20-25`:

```rust
fn heart_color_index(color: &HeartColor) -> Option<usize> {
    match color {
        HeartColor::BAll | HeartColor::Draw | HeartColor::Score => None,
        _ => Some(color.index()),
    }
}
```

The function exists to drop colours the 8-slot display arrays cannot hold, but
it misses `HeartColor::Orange`, whose `index()` is **8** (`core/card/data.rs:105-122`:
`Orange => "orange", "orange", 8`). Every caller indexes an 8-element vector:

- `bonus_hearts[idx]` / `set_hearts[idx]` on `vec![0i8; 8]` (`:820-832`)
- `totals[idx]` in `add_hearts` (`:959-965`) and `add_modified_hearts`
  (`:969-978`), whose totals are `vec![0u8; 8]` (`:1072`, `:1105`, `:1122`)
- `total_hearts[idx] += total` (`:1083-1086`)

So any Orange heart in a `HeartMap` or heart-modifier map panics the display
with an out-of-bounds index. It is latent today - the only orange heart in the
corpus is `b_heart08` in Snow halation's `blade_heart` (`PL!-bp8-023-L`),
which is a `BladeHeart`, and no modifier writes an Orange heart - but
`HeartColor::Orange` is a real decoded variant (`core/card_binary.rs:389`,
`11 => HeartColor::Orange`).

Fix: add `HeartColor::Orange` (and any future out-of-range variant) to the
`None` arm, or size the arrays to the full colour space.

### C231 - Each player's displayed `current_score` adds every score modifier, including the opponent's (L)

`engine/src/game/display.rs:1161-1170` in `player_to_display`:

```rust
let mut current_score = 0u8;
for &cid in &player.stage.stage {
    if let Some(card) = card_db.get_card(cid) {
        current_score = current_score.saturating_add(card.score.unwrap_or(0));
    }
}
for &val in score_modifiers.values() {
    current_score = crate::constants::effective_stat(current_score, val);
}
```

The base part is scoped to `player`'s own stage, but `score_modifiers` is the
game-wide table keyed by card id (both seats' cards, plus live-zone cards - it
is built from `game_state.mods.score_modifiers` at `:1569-1570`). So P1's
displayed score includes every modifier applied to P2's cards, and P2's
includes P1's - each player sees the same (wrong) aggregate.

Fix: only fold modifiers whose card id belongs to `player` (e.g.
`player.all_card_ids()`), the way the base part already filters by the player's
own stage.

### C232 - `live_success_total_score` is hardcoded to `None`, so its UI row can never appear (L)

`engine/src/game/display.rs:607` declares `pub live_success_total_score: Option<u8>`
on `PlayerDisplay`, and the only construction site sets it to `None`
(`:2034`). The web UI renders a row for it when non-null
(`web_ui/js/modals/GameStateModal.js:356`), so the "Last Live Total Score" line
is dead code on both ends: nothing ever produces a value.

Fix: fill it from the last `PerformanceSnapshot`'s total score, or delete the
field and the UI row.

### C233 - The PVP hide-card scrub leaves the set_* badges, triggers and cost on a face-down card (L)

`filter_display_for_player`'s `hide_card` (`engine/src/game/web_server.rs:1142-1157`)
is explicitly meant to prevent leaks - the surrounding code collects the ids
"so bonus attribution ... can be stripped for them - a face-down card must not
leak its sources or received bonuses" (`:1159-1162`).

It clears the identity fields, `bonus_*`, `heart_transform`, `blade` and
`total_blade`, but `CardDisplay` carries more per-card figures and the scrub
leaves them in place: `set_blade`, `set_hearts`, `set_score`, `set_cost`,
`bonus_triggers`, `cost` and `orientation` (`display.rs:106-225`). A hidden
opponent hand card that received a `SetCost`/`SetBlade`-style modifier (or a
gained-ability trigger badge) is still rendered with those badges - revealing
exactly the kind of received-bonus information the function promises to hide.

Fix: clear every per-card figure in `hide_card`, or better, construct a
default `CardDisplay` with only `id: -1`, `card_no: "-1"`, `hidden: true`.

### C234 - One SSE client disconnecting tears down every other client's stream for the room (L)

`engine/src/game/web_server.rs:2709-2762`. `sse_events` keeps one broadcast
Sender per room in `data.room_broadcasts` (created on first connect,
`:2710-2718`) and each connection subscribes to it (`:2722`). The handler
returns immediately with the streaming response, so afterwards the map holds
the only Sender clone. The spawned task's disconnect cleanup then removes
that entry unconditionally:

```rust
let mut broadcasts = lock_recover(&cleanup_data.room_broadcasts);
broadcasts.remove(&cleanup_room_id);
```

With two clients connected to one room, when either disconnects the entry is
removed, the last Sender drops, and the other client's `rx.recv()` returns
`Err(RecvError::Closed)` - its loop breaks (`:2742`) and its stream ends.
`notify_room_clients` then finds no sender and logs "No broadcast sender"
(`:2686`) until someone reconnects and recreates the channel.

Fix: only remove the entry when no subscribers remain
(`sender.receiver_count() == 0`), or tie the sender's lifetime to the room.

### C235 - Lock-order inversion between `data.rooms` and the per-room game-state lock can deadlock a worker (M)

Two request paths take the same two locks in opposite orders. Both are
blocking std locks (`std::sync::{Mutex, RwLock}`, `:17`) and actix serves
requests on several worker threads.

Rooms first, then game state (read):

- `get_game_state` `:1020-1032`: the `rooms` guard is alive (`room` is used
  at `:1022-1027`) when `lock_state!(gs_arc, read)` runs at `:1030`.
- `rooms_spectate` `:2647-2658`: `let rooms = ...`, then
  `lock_state!(gs_arc, read)` at `:2658`; the guard stays alive through
  `room.mode` in the response (`:2665`).

Game state (write) first, then rooms:

- `execute_action`: write guard acquired at `:1291`, `commit_room_move`
  locks `data.rooms` at `:846`, and `:1370` / `:1403` lock it again - all
  before `drop(game_state)` at `:1409`.
- `undo` `:1715-1739` and `redo` `:1787-1811`: write guard at `:1715` /
  `:1787`, then `pvp_mode_for_room` (which locks rooms, `:1657`) and
  `data.rooms.lock()` at `:1718`, `:1739` / `:1790`, `:1811`.
- `init_game` calls `run_ai_replies` with a write guard held
  (`:3523-3524`); the reply path also locks rooms.

So a GET (`rooms -> gs.read`) concurrent with a POST (`gs.write -> rooms`)
on the same room can deadlock: each thread waits on the lock the other
holds. Fix: establish one order - e.g. always take `data.rooms` first and
drop it before touching the game-state lock (as `get_game_state` already
does at `:1016`), and never lock `data.rooms` while a game-state guard is
held.

### C236 - `/api/game-state/delta` sends both players' RPS choices unfiltered (M)

`game_state_delta` `:1564-1567` returns

```rust
rps_winner: game_state.rps_winner,
player1_rps_choice: game_state.player1_rps_choice,
player2_rps_choice: game_state.player2_rps_choice,
```

straight from the engine state, while the full-state endpoint deliberately
scrubs the opponent's choice in `filter_display_for_player` (`:1207-1215`:
"Hide opponent's RPS choice until resolution is complete (prevents P2 from
seeing P1's choice before submitting their own)"). The delta path only runs
the filter on the display object (`:1544-1546`) and copies `pending_choice`
from it; the RPS fields bypass the filter. Any PVP client polling
`?since=N` after the opponent submits sees the choice before making its
own. Fix: null the opponent's choice in the delta response (same rule as
the display filter) or drop the fields.

### C237 - Undo in one room discards the newest move-review entry, which may belong to another room (L)

`undo` pops the room's own history (`:1694-1708`) but then pops the GLOBAL
review log:

```rust
lock_recover(&data.review_log).pop();
```

(`:1713`). `data.review_log` is one Vec for the whole server (`:575`),
written by `execute_action` (`:1414`) and read by `/api/bot/review`
(`:2264-2267`), shared by every room; it is only cleared by the global
`init_game` (`:3557`). So undoing in room A throws away the latest graded
move, possibly room B's, and `redo` (`:1762-1832`) never puts it back - the
entry is lost for good. Fix: tag review entries with their room (or keep a
per-room review log) and pop the entry matching the undone move.

### C238 - `/api/get_decks` reports `card_count` 0 for 19 decks and a wrong count for 44 (L)

`get_decks` `:2442-2447` counts only lines containing " x ":

```rust
.filter_map(|l| l.split(" x ").nth(1))
.filter_map(|q| q.trim().parse::<u8>().ok())
.sum::<u8>();
```

while `parse_deck_text` (`:2402-2429`), which fills the same response's
`main` field, also accepts one card per line (quantity 1). Measured over the
1,267 deck files in `web_ui/decks`: 44 files report a different count than
the parsed main list, and in 19 of them `card_count` is 0 while `main` is
not empty (whole files written one card per line, e.g. `bp8_1YCV04_mid.txt`
with 53 lines). Fix: derive the count from the parsed list
(`parse_deck_text(&content).len()`) instead of a second ad-hoc parse.

### C239 - `map_series` in the archived scraper labels every PL!SP card as Sunshine (L)

`cards/archive/scrape_all.py:147-156`:

```python
if "PL!S" in card_no:
    return "ラブライブ！サンシャイン!!"
if "PL!SP" in card_no:
    return "ラブライブ！スーパースター!!"
```

A `PL!SP-...` card number contains `PL!S` as a prefix, so the Sunshine branch
wins for all 657 PL!SP cards in `cards/cards.json` and the Superstar branch
is unreachable for them. The file is deprecated ("the endpoints this scrapes
are gone. Do not run this."), but it is tracked and kept as the reference for
`download_and_convert`; if it is ever reused, the series fallback is wrong
for an entire product line. Fix: test `PL!SP` before `PL!S` (or match the
prefix before the first `-`).

### C240 - `find_hasunosora.py` filters on a series string that no card has (L)

`cards/archive/find_hasunosora.py:17`:

```python
target = "ラブライブ！サンシャイン"
```

The corpus stores the series with its `!!` suffix. Measured against
`cards/cards.json`: `"ラブライブ！サンシャイン!!"` appears on 595 cards; the
bare `"ラブライブ！サンシャイン"` appears on none. So the probe's
"distinct members of ...: N" prints 0 and its top-10 list is always empty.
Fix: use the exact series string (or a `startswith` test).

### C241 - The GBA software renderer samples BG pixels by tile index, so every 8x8 tile is drawn as one solid colour (L)

`tools/gba_capture.py:176-215` in `render`:

```python
for y in range(H):
    ty = ((y + py) >> 3) % mh
    for x in range(W):
        tx = ((x + px) >> 3) % mw
        ...
        ix, iy = (x >> 3) & 7, (y >> 3) & 7
```

`tx`/`ty` are the tile coordinates, but `ix`/`iy` - the pixel position *inside*
the tile, used to index the tile's VRAM pixels (`iy * 4 + (ix >> 1)` for 4bpp,
`iy * 8 + ix` for 8bpp) - are computed from the tile index again. For every
8 consecutive pixels `x`, `(x >> 3) & 7` is constant, so each 8x8 screen cell
is filled with the colour of a single VRAM pixel; `hflip`/`vflip` then flip
that constant. The OBJ loop in the same function does it correctly
(`:265-266`: `tx, ty = sx // 8, sy // 8` and `ix, iy = sx % 8, sy % 8`), which
is the contrast that shows the BG path is wrong, not stylised.

Fix: `ix, iy = (x + px) & 7, (y + py) & 7`.

### C242 - Three different "GBA navigation orders" exist and the claimed single source of truth is unused (L)

The GBA deck builder navigates with its own tables at
`platforms/gba/src/deck_builder.rs:206-213`:

```rust
const SERIES_LIST: &[&str] = &["μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空", "PR", "Other"];
const RARITY_LIST: &[&str] = &["N", "N＋", "R", "R＋", "SR", "SR＋", "SEC", "P", "P＋",
                              "PR", "PR＋", "L", "PE＋", "SECL", "SRE", "SD", "SD2"];
```

and filters cards by those indices (`:355-356`, `:818-826`).

`engine/src/game/deck_ordering.rs` says it is the "Single source of truth for
Series/Rarity ordering" and "Used by both GBA deck_builder.rs and web_ui
card_browser.html export", but its series table is keyed by card-number prefix
(`PL!`, `PL!SP`, `PL!S`, ...) while the platform keys by group name (`μ's`,
`Liella!`, ...) - `series_priority` can never match a platform group - and it
has zero callers: `git grep deck_ordering` finds only the `lib.rs` re-export,
its unit tests, and the C port. The rarity list also carries entries the
platform does not (`L+`, `LLE`, `AR`, `RM`, `SECE`) plus the duplicate `SECL`
(C224).

Third, `tools/reorder_for_gba.py:91-96` claims to compute the "Optimal GBA
navigation sort key" but sorts alphabetically on the prefix and rarity strings:

```python
return (series, rarity, -freq, card_no)
```

which is neither the platform's `SERIES_LIST`/`RARITY_LIST` order nor the
engine's. A deck reordered with it does not follow the menu the GBA actually
scrolls.

Fix: move the platform's real lists into `deck_ordering` (or delete the dead
module), and have `reorder_for_gba.py` use the same order it claims to
optimise for.

### C243 - `dial_run.py` backs up and restores by basename, and `FILES` has two basename collisions (L)

`tools/dial_run.py:28-31` lists the nine files the ability compiler rewrites;
`:129-132` backs each up to `BACKUP/<basename>` and the `finally` at
`:194-198` restores each from `BACKUP/<basename>`. Two basenames appear twice:

- `abilities_gen.rs`: `cards/build/abilities_gen.rs` and
  `engine/src/ability/abilities_gen.rs`
- `bytecode_data.c`: `cards/build/bytecode_data.c` and
  `platforms/snes/bytecode_data.c`

The later copy overwrites the earlier one in `BACKUP`, so the restore writes
the wrong file's bytes into `cards/build/...`; the hash check then only
*prints* `RESTORED byte-exact: False` - it does not redo the restore. Both
clobbered paths are git-ignored generated files (`.gitignore:135`, `:164`), so
no tracked file loses data, but the safety mechanism the docstring promises
("restores them byte-exact in a finally block, verifying hashes") is broken
for exactly the files it cannot tell apart.

Related: two of the `FILES` are git-ignored outputs that do not exist on a
fresh tree, and the backup loop runs before the `try` (`:127-132`), so the
tool aborts with a bare `FileNotFoundError` instead of a message - it cannot
bootstrap its own inputs.

Fix: key the backup by the full relative path (create parent dirs), and treat
absent generated files as absent.

### C244 - PPO early-stop compares the cumulative mean KL, not the epoch's KL (L)

`tools/train_ppo.py:1281-1289`:

```python
epoch_kl = stats["kl"] / max(stats["n"], 1)
if args.target_kl > 0 and epoch_kl > 1.5 * args.target_kl:
    print(f"early stop after epoch {epoch}: approx_kl {epoch_kl:.4f} ...")
```

`stats["kl"]` is accumulated over every minibatch since the run started, so
`epoch_kl` is the average over all epochs so far, not this epoch's KL - while
the metrics writer in the same loop already computes the per-epoch value as
`(stats['kl'] - prev['kl']) / en` (`:1260-1278`, `prev` is snapshotted at
`:1130`). The consequence is that a policy that diverges in a late epoch is
diluted by the earlier epochs' history and early stopping fires late or not
at all; the printed label ("approx_kl" for the epoch) also reports the wrong
statistic. Fix: use the per-epoch mean for the decision
(`(stats["kl"] - prev["kl"]) / max(stats["n"] - prev["n"], 1)`).

### C245 - The DSF2 index writes 40-byte entries but the header offsets are computed with 32 (M)

`tools/bake_ds_card_art.py` is mid-migration to the widened index (working
tree: the script, `platforms/ds/src/fronts.rs` and the tracked
`platforms/ds/baked/cards_fronts.bin` are all modified). `emit_index`
(`:169-186`) now writes 40-byte entries:

```python
entry_size = 40
base = len(out) + entry_size * len(keys)
...
out += struct.pack("<B31sII", len(name), name.ljust(31, b"\x00"), off, ln)
```

but the header offsets are still computed with the old DSF1 entry size
(`:157-160`):

```python
stage_data_off = stage_index_off + 32 * len(stage_keys)
live_index_off = stage_data_off + stage_blob_len
live_data_off = live_index_off + 32 * len(live_keys)
```

So `stage_data_off`, `live_index_off` and `live_data_off` are each short by 8
bytes per preceding entry - and `live_index_off` is READ by the loader
(`platforms/ds/src/fronts.rs:196-197`), which then binary-searches 40-byte
entries at an offset `8 * stage_count` bytes before the real live index.

That the 32 is a leftover is measurable from the previous artifact: the
tracked DSF1 `cards_fronts.bin` header implies exactly 32-byte entries -
`(67168-544)/2082 = 32.0` and `(3075592-3063816)/368 = 32.0`. The migration
widened the entry but not the offset math.

Fix: use 40 (one named constant shared by the header and `emit_index`) for
every offset computation.

### C246 - `round_robin.ps1` reads P2's NAME as the loss count, so every pairing reports 100% (M)

`tools/round_robin.ps1:28-35`:

```powershell
$rec = [regex]::Match($a, "P1\((\w+)\)\s+(\d+)\s+-\s+P2\((\w+)\)\s+(\d+)")
...
$w = [int]$rec.Groups[2].Value
$l = [int]$rec.Groups[3].Value
$n = $w + $l
"{0,-10} {1,5}-{2,-5} {3,6}%  (n={4})" -f "$name vs ...", $w, $l,
    [math]::Round(100.0 * $w / $n, 2), $n
```

The regex groups are: 1 = P1 name, 2 = P1 score, 3 = **P2 name**,
4 = P2 score. Group 3 is a bot name like `v7`, so the cast throws
(measured: `[int]"v7"` -> "cannot convert ... to System.Int32" under
`$ErrorActionPreference = "Continue"`), `$l` stays `$null`, and
`$n = $w + $l` collapses to `$w`: every line prints `w-` with a **100%**
win rate and `n = w`, for every opponent and both seats. The script's only
output is the ladder table it appends to `test_output/ladder/round_robin.txt`,
so the whole measurement is wrong.

Fix: `$l = [int]$rec.Groups[4].Value`.

### C247 - `calibrate_live.ps1` keeps the first V8CAL line per turn and only samples phases P1 won (L)

`tools/analysis/calibrate_live.ps1` repeats two bugs that the sibling analysis scripts document as fixed:

1. **First V8CAL line instead of the last** (`:40-47`):

   ```powershell
   $seen = @{}
   foreach ($cl in [System.IO.File]::ReadAllLines($errPath)) {
       if ($cl -notmatch 'V8CAL t=(\d+) me=0 ') { continue }
       ...
       if ($seen.ContainsKey($t)) { continue }
   ```

   Several V8CAL lines are emitted per turn while the live set is built up;
   `fold_seat_forensics.ps1:41-45` says only the LAST one is the decision and
   that taking the first reads mid-selection state ("which is why an earlier
   version of this script reported a 0% fold rate against a true 21.8%").

2. **Hard-coded verdict token** (`:25`):

   ```powershell
   if ($l -match '^t(\d+)\|SYSTEM\|live_result\|LIVE P1-WINS \| P1 set\[...')
   ```

   `seat_asymmetry.ps1:29-32` documents that the token is one of
   `P1-WINS` / `P2-WINS` / `TIE-both-place` / `NO-CONTEST`, and that
   hard-coding `"LIVE P1-WINS"` silently drops every phase P1 did not win
   outright. Here that is not just a missing row: the calibration compares the
   model's `p_place` against `rplaced` = `succ` delta > 0, and a P1-won phase
   guarantees that delta, so the realized placement it reports is conditioned on
   winning - the bias ratio is measured on a sample where placement is ~100% by
   construction.

3. `$passed` (`:52`) uses `yell N/Mflips` (`$r.y -ge $r.f`) as the heart check;
   `live_phase_leak.ps1:6-16` shows that field is the number of blade-hearts
   revealed, not whether the requirement was met (`set[...]` with `FAIL(...)` is
   the verdict). It only feeds the stored `rpassed` field, which nothing
   downstream reads, so this one is dead data rather than a wrong number.

Fix: take the last V8CAL line per turn (as the siblings now do), match any
verdict token, derive pass/fail from the `set[...]` annotation, and drop
`rpassed`.

The same two defects are still in `tools/analysis/score_value_test.ps1`:
its `$seen` map keeps the FIRST V8CAL line per turn (`:47-52`) and its
live_result match hard-codes `'LIVE P1-WINS'` (`:34`) - so its
higher-scoring-life table is built from mid-selection candidates and only
from phases P1 won outright.

### C248 - `deck_surrogate.features` indexes 7-slot heart arrays with heart07/heart08 (L)

`tools/deck_surrogate.py:65-77`:

```python
supply = np.zeros(7, dtype=float)
blade = np.zeros(7, dtype=float)
for c in members:
    for k, v in (c.get("base_heart") or {}).items():
        if k.startswith("heart0") and len(k) == 7 and k[6].isdigit():
            supply[int(k[6])] += int(v or 0)
    ...
    if k.startswith("b_heart0") and len(k) >= 9 and k[-1].isdigit():
        blade[int(k[-1])] += val * 0.5
```

Both arrays have indices 0..6, but `heart07`, `b_heart07` and `b_heart08`
pass the prefix/digit tests and index 7/8 -> `IndexError`. Measured in
`cards/cards.json`: `b_heart07` is on 10 cards and `b_heart08` on Snow
halation - all Live cards today, and `features()` reads `blade_heart` only
from members, so it is latent. The first member printing with either heart
crashes the labelling run during feature extraction, after the games were
already played.

Fix: size the arrays 9 (heart00..heart08) or clamp/guard the index.

### C249 - DS port notes claim a 998-glyph Japanese font; the generated table has 872 (L)

`platforms/ds/output/DS_PORT_NOTES.md:250-258` describes the DS Japanese font as
"the baked 8x8 JP glyph subset (998 glyphs, `tools/bake_ds_jp_font.py` →
`jp_font_gen.rs`, tile 128)".

Measured in the generated file: `platforms/ds/src/jp_font_gen.rs` holds
**872** `JP_GLYPHS` entries over **858** unique tiles (27,456 tile bytes).
998 is the repo-wide `tools/font/used_chars.py` set, which the DS baker
deliberately does not use - its docstring says the DS set is narrower because
"the repo-wide set (998) overflowed into tile wrap (glyphs past tile 1023
rendered as ASCII punctuation, and texticons past them rendered blank)". The
doc therefore quotes exactly the number the DS-specific set exists to avoid.
Fix: state the DS counts (or no number).

### C250 - `CARD_ART_EXPANSION.md` describes the pre-deflate art pipeline (L)

`platforms/gba/CARD_ART_EXPANSION.md` still documents the pipeline that
`tools/bake_card_art.py` replaced:

- `:57-68` "LZ77 contract": "`tools/bake_card_art.py` emits standard BIOS LZ77
  streams. Every `.bin` has a `0x10` header ... The runtime decompresses
  through the BIOS SWI 0x11 path for card fronts, detail art, and UI assets."
  The baker now uses TWO codecs: detail art (`tiles_*`) is zlib/deflate
  inflated by miniz_oxide, and every LZ77 blob is decoded by the pure-Rust
  `lz77_decompress_wram` it emits into `card_art_gen.rs` - whose own doc says
  "no SWI, no alignment requirement, no register-clobber risk". The file's
  module docstring also says every blob is a ZLIB stream now.
- `:89-90`: "`pal_*.bin` files are embedded by the current asset set but are
  not consumed by the runtime; remove them only after checking the generated
  include graph." The per-card palette blobs were removed entirely - the
  baker's docstring: "The field and the blobs are gone; the struct keeps only
  what is read", and `write_gen` prunes any stale `.bin` not written this bake.

Fix: update the LZ77 section to the two-codec design and drop the `pal_*.bin`
caveat.

### C251 - `GBA_PORT_NOTES.md` contradicts itself on the 240-group text cap (L)

The same file says both:

- `:79-80`: "The old \"240-group safety cap\" (`layout.take(240)`) is gone: it
  sized the TILE budget while ignoring the tighter OBJECT budget."
- `:112`: "3. **`.take(240)` cap** - bounds any single screen."
- `:134`: "- Screens are capped at 240 groups; very long lines can be
  truncated."

The code agrees with the first: `platforms/gba/src/display.rs` has no
`take(240)` (the only 240s are a palette loop and palette constants); the
binding limit is OAM objects, `const OAM_OBJECTS: usize = 128` (`:139`), with
dropped parts counted per frame (`:136-138`). So the §5 fix list and §7
limitations describe a cap that no longer exists.

Fix: delete the `.take(240)` item and restate §7 as the OAM-128 cap.

### C252 - `BOT_STRATEGY.md`'s V8 section asserts the per-side placement ceiling that §1 retracts (L)

The same document states two mutually exclusive per-side ceilings:

- §1 "Correction (measured 2026-10-02)" (`docs/BOT_STRATEGY.md:104-125`): the
  per-side rule ceiling is **1.0** - "8.4.7 pays exactly one card per won
  check, so one live phase can place **one** card for a **single** side; the
  per-side ceiling is 1.0, not 0.5" - and it says explicitly: "An earlier
  correction in this file divided the ~1.0 **combined** ceiling by two seats
  and called the quotient a per-side rule limit; that conflated an average of
  two players with a bound on one".
- The V8 section (`:1015-1025`) still does exactly that: "The ceiling is
  therefore **1.0 placements per live phase across both seats, 0.5 per
  side**", then P1 0.427 = "85%", P2 0.434 = "87%" "of the 0.5 ceiling", and
  concludes "The bots convert 86% of every placement the rules allow ... No
  live-set work can exceed that, which is why ten weeks of it moved
  nothing".

§1 is the later, correct statement; the V8 section's percentages and its
"no live-set work can exceed that" conclusion rest on the retracted bound.
The stale 0.5 reading also survives in `engine/src/bin/bot_arena.rs:648-655`
(`GameOutcome::pace`'s doc: "The rule ceiling for a single side is 0.5, not
1.0"), while `report_health` in the SAME file states the corrected one at
`:1101-1127` ("The per-side ceiling is 1.0, NOT 0.5").
Fix: correct the V8 section to the 1.0 per-side bound (or drop the per-side
percentages) and reconcile it with §1.

### C253 - `BOT_STRATEGY.md` cites a mulligan test file and an arena test that do not exist (L)

- `:1201`: "Five unit tests in `engine/src/turn/mulligan_tests.rs`". That path
  does not exist; the five tests now live in
  `engine/tests/unit_tests/turn_mulligan_tests_mulligan_tests.rs`
  (`mulligan_replaces_the_choosing_players_cards_not_the_opponents`,
  `the_second_mulligan_phase_belongs_to_the_second_seat`,
  `mulligan_owner_follows_turn_order`, `an_empty_confirmation_changes_nothing`,
  `a_single_selected_card_is_replaced`) - all engine unit tests were moved out
  of `engine/src` (AGENTS.md; `engine/Cargo.toml` sets `[lib] test = false`).
- `:110-111`: "the number `bot_arena`'s own `multiple placements per phase is
  legal` test asserts". No test with that name exists: a whole-repo
  `git grep` finds it only in this document and
  `docs/archive/BOT_GAP_ANALYSIS.md`, and no placement-per-phase test exists
  in `engine/tests` or `engine/src`.
- `engine/src/bin/bot_arena.rs:1117` cites
  `pace_tenths_pace_allows_multiple_placements` as the test that asserts the
  1.0 per-side pace. That test does not exist either - a whole-repo grep finds
  the name only in that comment.

Fix: update the path and cite the real test (or delete the claim).

### C254 - `Player::refresh()` shuffles waitroom energy into the main deck, against rule 10.5.4 (M)

`engine/src/core/player.rs:765-790`. The comment immediately above `refresh`
states the rule:

```
// Energy deck: does NOT refresh. Energy cards are recycled via:
//   Rule 10.5.3 ... member underneath without a member above -> waitroom
//   Rule 10.5.4 ... energy card in waitroom -> energy deck instead
```

but the code moves EVERY waitroom card, energy included, into the main deck:

```rust
let mut waitroom_cards = self.waitroom.take_all();
crate::rng::shuffle_slice(&mut waitroom_cards);
for card in waitroom_cards {
    self.main_deck.add_to_bottom(card);
}
```

So a discarded energy card becomes a main-deck card (dead draws) and is
lost from the energy deck forever, instead of returning to the energy deck
as 10.5.4 requires. `refresh()` has no `CardDatabase`, so it cannot tell an
energy card from another.

This is independently verified here, and it is also the project's own OPEN
row `RULE-10-5-4` in `docs/FINDINGS.md:24` (which notes the fix is to thread
the db through refresh's 21 call sites, or store it on `Player`, and that no
test pins either answer).

**FIXED in the working tree (2026-12-18, uncommitted):** `refresh()` now takes
`&CardDatabase` and splits the waitroom pool - energy cards go to the energy
deck, everything else is shuffled into the main deck
(`engine/src/core/player.rs:768-797`), with the rule citation in the code.

### C255 - `WEB_MULTIPLAYER_ARCHITECTURE.md` describes the pre-E5 API (stub import, POST export, old CORS lines) (L)

`docs/WEB_MULTIPLAYER_ARCHITECTURE.md` is labelled "DEPLOYED"/"Implemented",
but several rows no longer match `engine/src/game/web_server.rs`:

- `:107` (and `:23`): `/api/import_game` - "Stub (returns success)". The
  handler now refuses: `NotImplemented` with
  `"import_game is not implemented; the running game was left untouched"`
  (`web_server.rs:2353-2368`), and it is gated behind `server_debug` (403 in
  production builds, E5).
- `:106`: `/api/export_game` listed as **POST**; the registered route is
  `web::get()` (`web_server.rs:3978`).
- `:224`: "Updated CORS middleware in `web_server.rs:3178-3182`" - the CORS
  configuration now lives at `:3923-3944`.
- `:9-11`, `:188`: asset sizes are stale - it lists `cards.json` 2.5 MB,
  `abilities.json` 1.4 MB and "3,232 card .webp"; measured today: 3.85 MB,
  2.05 MB and 3,714 webp files.

Fix: update the endpoint table and the asset figures, or mark the document's
v2 section as a snapshot.

### C256 - `docs/3ds/VISUAL_DESIGN.md` presents an early text-UI plan as the current 3DS design (L)

The document has no status banner and its "Technical Constraints" section
claims:

- "**No per-card images yet**: Render cards as text (card_no + name)"
- "**No touch input yet**: D-pad + buttons only"
- "Phase 2 - Zone-based Board Layout (NEXT)"

while `platforms/3ds/README.md` describes the shipped graphical port:
`src/game/render.rs` draws the board ("stage/live/hand zones, slot queues to
the C board API"), `src/game/input.rs` is "Board navigation + touch input ->
actions", `src/ui/card_atlas.rs` is the card_no -> texture atlas lookup, and
stereo depth layers exist. So Phase 2/3/5 items are listed as future while
their features are already implemented.

Fix: mark the document as the original plan (or delete it) and point at the
3DS README for the current design.

### C257 - `TEST_AUDIT_PLAN.md` tells auditors to verify with `cargo test --test run_all`, which is no longer the suite (L)

`docs/TEST_AUDIT_PLAN.md` (status: "living maintenance document ... the
policy ... is canonical") says:

- `:125`: "Regen + verify: `cargo test --test run_all` (engine/), ..."
- `:130`: "`cargo test --test run_all` from `engine/` (5091 passed / 0 failed at
  2026-12-07 ~22:00)."

After the X11 test-root split (TECH_DEBT D160-D171) `run_all` is one root among
ten: the effects, rules, jidou, integration, characterization, abilities,
journal_equivalence and llcg_bridge roots were extracted, leaving `run_all`
with unit_tests + harness + support + two inline tests (127 at the split;
TECH_DEBT D171). AGENTS.md states the gate is `cargo test --tests` and that a
`--test run_all` run "is NOT a green light: a change can break a module you did
not run". Following this policy doc's verification step would therefore miss a
regression in any extracted root - the exact failure the split's own total
checks were designed to prevent.

Fix: change both commands to `cargo test --tests`, and mark the 5091 count as
the dated figure it is.

Same stale commands in `docs/ADDING_AN_EXPANSION.md`: `:49` describes
`refresh.py --test` as running `cargo test --test run_all`, but `refresh.py`
itself runs `cargo test --tests` (`cards/refresh.py:58-62`, whose comment
explains the gate); `:398` says `engine-tests.yml` runs
`cargo test --test run_all --locked`, while the workflow's gate is
`cargo test --tests --locked` (`engine-tests.yml:82`).

### C258 - The canonical perf doc prescribes the allocation command a tracked audit measured as ~17% profiler self-measurement (L)

`docs/PERF_ENGINE_COMBINED.md` §1 (the measurement contract) says:

> **Gate on allocation counts, not games per second.** ...
> `cargo build --release --features "profiling alloc_tracker" --bin sim_bench`
> ... two runs of the same binary gave *exactly* 10,228,233 allocations

`docs/archive/ALLOCATION_TARGETS.md:15-60` measured that same command
(`RABUKA_TRACE_ALLOC_AT=40`, 200-game run, same seed):

| build | alloc calls |
|---|---:|
| `--features "profiling alloc_tracker"` | 5,442,137 |
| `--features "alloc_tracker"` | 4,539,607 |

i.e. **16.6% of every allocation counted is the profiler measuring itself**
(the top entry being `Timer as Drop`), and its conclusion is "Fix the command
before using it for anything: `--features alloc_tracker` only. `profiling` is
for flamegraphs, not for allocation counts."

The CI allocation gate already uses the clean form
(`.github/workflows/engine-tests.yml:144`:
`cargo test --features alloc_tracker --test perf_tests --locked -- alloc_profile`).
The profiler's own allocation share was reduced but not eliminated since
(PERF_ENGINE_COMBINED §3, round 4: interning removed 474,715 alloc calls =
40.6% of the counted allocations in a profiling build), so the two documents
still disagree about which command produces the gate number.

Fix: drop `profiling` from §1's allocation command, or state explicitly that
it deliberately measures an instrumented baseline and why the counts remain
comparable.

### C259 - 13 `cards.json` keys carry spliced text fragments and duplicate a clean print's gameplay payload (L)

Measured against `cards/cards.json` today:

- **13 keys contain a spliced lowercase fragment**: twelve `*PRproteinbar`
  (`PL!N-bp1-014-PRproteinbar`, `PL!N-sd1-005-PRproteinbar`, …) and
  `LL-PR-007-PRLoveLive!Days`.
- For **all 13**, the gameplay signature (`ability`, `cost`, `type`,
  `base_heart`, `blade_heart`, `need_heart`, `special_heart`, `series`,
  `blade`, `score`) is byte-identical to a clean key's - e.g.
  `PL!N-bp1-014-PRproteinbar` == `PL!N-bp1-014-N`,
  `PL!N-sd1-005-PRproteinbar` == `PL!N-sd1-005-SD`. Only identity/art fields
  differ (`card_no`, `img`, `_img`, `product`, `rare`; for LL-PR-007 also
  `name`, `name_key`, `rare_list`), and some `_img` values point at yet another
  card (`PL!N-bp1-014-PRproteinbar` → `img/cards/PR/PL!N-sd1-014-PR.png`).

Impact: the DB holds 13 extra entries (any "cards in the database" count is
off by 13), a fixture can stage the same gameplay card through two identities,
and the mangled card_no can never match an official number.

This is recorded as DATA in `docs/archive/EDGE_CASE_FINDINGS.md` ("13 phantom
card entries") and was deliberately left for one corpus-wide pass. It is still
present. Fix: decide per key whether it is a distinct PR printing (renumber it
to its real card_no) or a phantom (remove it), then regenerate the blob and
abilities in that one pass.

### C260 - The NN action encoding gives Pass, Concede and DrawCard the same feature row (M)

`engine/src/bot/encoding.rs::action_type_index` (`:572-602`) maps:

```rust
ActionType::Pass => 0,
...
ActionType::Concede | ActionType::DrawCard => 0,
```

Index 0 already IS Pass, so conceding, drawing and passing are
indistinguishable to the policy net - and `encode_with_attrs` (`:402-409`)
uses that index to slice the action-type embedding the model sees. The same
function is the single encoder for the data-generating bins
(`collect_data.rs:178`, `ppo_collect.rs:239,1235`) and the solver
(`choice_eval.rs:958`, `main_dag.rs:1251,1684,1707`), so the aliasing is in
training data, inference and search at once.

Related, same table: `ACTION_TYPE_COUNT = 25` (`:8`) against the 28
variants of `ActionType` (`engine/src/game/game_setup.rs:51-80`), with a
silent clamp on both sides - `:402` `.min(ACTION_TYPE_COUNT - 1)` and
`tools/train_ppo.py:625` `atype.clamp(0, ACTION_TYPE_COUNT - 1)` - so a
future variant is folded into row 24 instead of failing.

Both were already named as a live defect in
`docs/archive/PARSER_ENGINE_REWRITE_PLAN.md:861-871` ("conceding, drawing
and passing are indistinguishable to the policy net - and a wrong call
there is unrecoverable"); the plan is archived, the defect is not.

Fix: give each variant its own row (or drop Concede/DrawCard from the
encoded action set), size the table from the enum, and make an unmapped
variant panic rather than clamp.

### C261 - The state-change fast path returns the global counter before checking target, cause or card filters (L, latent)

`engine/src/ability/condition/state.rs:675-681`:

```rust
if let (Some(from), Some(to)) = (condition.get_from_state(), condition.get_to_state()) {
    if let Some(target_count) = condition.get_count() {
        if condition.get_operator() == Some(">=") {
            let actual = self.game_state.last_state_change_wait_to_active_count;
            return actual >= target_count;
        }
    }
```

The early return happens before the target/ownership resolution, the
`self_effect_only` cause check, the `cause_group_names` check and the
`card_type` filter that the code immediately below applies to the
`recently_state_changed` window (`:682-749`). A condition carrying from/to,
a count and `>=` is therefore answered from one global counter that includes
the opponent's transitions and every cause.

Reachability measured against `cards/abilities.json` today: 12 condition
nodes carry both `from_state` and `to_state`, and **none** of them carries
`count` or `operator`, so the fast path is unreachable with the current
corpus - latent, like the `values` + `negation` pair documented at
`condition/comparison.rs:363-369`. It was recorded as PE13 item 3 in
`docs/archive/PARSER_ENGINE_COMPARISON.md` and never had a corpus-anchored
failing test.

Fix: only take the fast path when no filter is requested, or run the same
filter pipeline over the counter.

### C262 - `decision_report.py` reports one more mulligan replacement per hand than the engine draws (L)

`tools/analysis/decision_report.py:114-119`:

```python
if kind == "SelectMulligan":
    st.mulligans += 1
    st.mulligan_replacements.append(
        len(decision.get("mulligan_selected_hand_indices_before") or []) + 1
    )
```

The audit field is `gs.mulligan_selected_indices` (`bot_arena.rs:2108`), and
the engine puts the replaced cards on the deck bottom and redraws exactly the
number removed: `removed_count` is counted from the selection and
`for _ in 0..removed_count { ... }` draws (`turn/phases.rs:1398-1419`). So the
replacement count is `len(selected)`, and the `+ 1` inflates the reported
"mean replacements" by one per hand. The sibling reader `analyze_losses.py:58`
uses the plain `len(...)` for the same field.

Fix: drop the `+ 1`.

### C263 - Two life models in the same bot disagree on a life's requirement (L)

`engine/src/bot/strategy_v7.rs` prices the same hand life two ways:

- **Printed requirement** - `strategy_common.rs:521-537` `hand_lives` reads
  `card.need_heart` directly. Its consumers in `strategy_v7.rs` are
  `passable_count_buffed` (`:118-125`, the Main leaf's weight-60 term),
  `safest_portfolio` (`:612-749`, which picks the live set on the
  non-contested path) and `cheapest_deterministic_life` (`:751-761`).
- **Effective requirement** - `experiment_lives` (`:1008-1027`) calls
  `core::stats_pipeline::effective_need_heart(base, cid,
  &gs.mods.need_heart_modifiers)`. Its consumers are `check_pressure`,
  `best_available_set_pass_probability`, `live_set_plan` and
  `best_response_set`.

So with any need-heart modifier active (live-start reductions are common -
e.g. `PL!-sd1-022` reduces by heart0 per success-zone card), the Main phase
believes a life is harder or easier to pass than the live set does, and
`safest_portfolio` can reject a life the same module's `live_set_plan` would
accept. Neither path has a comment saying which model is intended - the
disagreement is silent.

Fix: route `hand_lives` callers through `experiment_lives` (or give
`hand_lives` the modifiers), so one requirement model feeds both phases.

### C264 - The `V8_ZONE_ORDER` check model never consumes the shared heart supply (L)

`engine/src/bot/v8_live.rs:1283-1343` (`zone_ordered_pass_probability`) is
the arm that is supposed to price a live zone the way the engine resolves it -
"resolved in order, one card at a time. Each card draws from the pool until
its own requirement is met, then the next draws from what is left"
(`:1262-1268`). The per-pool loop does not do that:

```rust
for life in chosen {
    let mut ok = true;
    for c in 0..7usize {
        let want = i32::from(life.need[c]);
        if want == 0 { continue; }
        let deficit = want - i32::from(pool[c]);   // pool never changes
        ...
```

`pool` is read-only across lives, so two lives that each need the same colour
are both judged against the FULL pool. With pool heart03 = 3 and two lives
needing 3 each, both pass, although the first consumes all three. The same
file's `zone_success_distribution` (`:1394-1439`) does it correctly - it
keeps `let mut avail` and does `avail[c] -= take` per life - and its doc
explicitly says "a card consumes what it takes" (`:1391-1392`), which is the
contract `zone_ordered_pass_probability` states but does not implement.

Latent at the shipped default (the arm is behind `V8_ZONE_ORDER`, off by
default, and width is 1, where the arm is inert by its own `chosen.len() <= 1`
short-circuit), but every number measured under the arm would be a bound
looser than the engine, in the optimistic direction.

Fix: carry a mutable remaining-supply copy per pool and subtract what each
life takes, exactly as `zone_success_distribution` does.

### C265 - Victory determination rewrites the verdict of every past snapshot (L)

`performance_snapshots` accumulates for the whole game in real play - the
only clear is the search-clone bound `bound_sim_bookkeeping`
(`core/game_state/tracking.rs:235-240`), whose comment calls the Vec
"per-live display/replay history". `turn/live/resolution.rs` then walks it
with no turn filter:

- `populate_live_verdicts` (`:188-358`) recomputes `passed`, `filled`,
  `required`, `adjustments` and `score` for every snapshot, using the CURRENT
  need-heart modifiers and the CURRENT allocation breakdown.
- `finalize_snapshot_fields` (`:369-465`) writes `snap.p0_wins = p1_won`,
  `snap.p1_wins = p2_won` and `snap.total_score = <this turn's score>`, and
  recomputes `snap.success` from the CURRENT live-zone emptiness, for every
  snapshot as well.

The file itself records that the Vec spans turns: "this pass runs once per
turn but walks EVERY snapshot accumulated so far" (`:210-218`), in the
comment explaining an O(turns²) allocation it fixed. So after turn N every
earlier snapshot carries turn N's winners, scores and success bit. Game
logic is not affected (`stored_live_verdict` filters `s.turn == turn`), but
the history the snapshots exist for - display, replay and the review
overlay - is overwritten on every determination, leaving N copies of the
last turn's verdict.

Fix: skip snapshots whose `turn` is not the current turn in both passes
(the fields for past turns were final when those turns ended).

### C266 - `turn_tree`'s replay claims to reproduce the arena's opening, but picks the attacker order by a different rule (L)

`engine/src/bin/turn_tree.rs:44-46` documents `--seed S --game G --turn T --seat N`
as replaying "the same deal `bot_arena` gives game `G` at seed `S`", and
`drive` (`:489-496`) says "RPS and the attacker-order pick are engine-controlled
exactly as in the arena (a uniform draw from the same LCG)":

```rust
Phase::RockPaperScissors | Phase::ChooseFirstAttacker => {
    actions[rng.range(actions.len())].clone()
}
```

The deal half is exact (`deal_seeds` is byte-for-byte `bot_arena::game_seeds`).
The opening half is not: the arena's default for `ChooseFirstAttacker` is
`winner_kind.choose_first_attacker(&gs, &actions)` - the RPS winner takes
SECOND (S6) - and it consumes NO LCG draw; only `ARENA_ATTACKER_ORDER=random`
does `actions[rng.range(actions.len())]` (`bot_arena.rs:2889-2909`). So
`turn_tree` can seat a different first attacker than the arena for the same
`(seed, game)`, and it also advances the arena LCG by one draw the arena does
not take.

The tool is a position viewer, so this does not corrupt a game - but the
position it explores can be a different game from the one the arena played,
which is exactly what the `--seed/--game/--turn/--seat` contract promises it
is not.

Fix: mirror the arena's default (RPS winner picks second) and draw from the
LCG only in the modes that do.

### C267 - `--matrix` treats each row's own reply list as one shared column axis (L)

`build_matrix` (`engine/src/bin/turn_tree.rs:1631-1667`) builds the replies
per ROW, from the position after that row's play:

```rust
let their_actions = game_setup::generate_possible_actions(&after);
let their_idx = ranked(&after, &their_actions, 1 - me, k, brain);
let replies: Vec<Action> = their_idx.iter().map(|&j| their_actions[j].clone()).collect();
if i == 0 { their_plays = replies.clone(); }
let row: Vec<f32> = replies.iter().map(|theirs| resolve_vs(base, &[ours], &[theirs], me, 2, brain).value_end).collect();
```

Only row 0's list becomes `their_plays`, and nothing checks that another
row's list is the same sequence. A zero-sum matrix game requires the column
player's pure strategies to be the same set in every row; `expected[i]`
(`:1684-1690`) and `game_value` (`:1692-1694`) then combine `payoff[i][j]`
with a mixture solved over row 0's columns. When two rows offer different
replies - they generally will, since our play changes their board and their
legal actions - column `j` denotes a different opponent strategy in different
rows, and the reported mixture, `worst`, `expected` and `game value` are not
the quantities their labels claim.

Fix: either fix one reply list (row 0's) and score every row against it, or
key the matrix by a shared reply identity and assert the lists agree before
solving.

### C268 - `filter_subset` encodes `exclude_self` as a sentinel that can never match a card (L, latent)

`engine/src/ability/util/filter.rs:166-174` (`CardFilter::check_exclude_self`)
excludes a card by exact id:

```rust
if let Some(exclude_id) = self.exclude_self {
    if id == exclude_id { return false; }
}
```

Two producers write `Some(-1)` instead of the activating card's id:
`AbilityEffect::filter_subset` (`core/card/effect.rs:1781-1785`) and
`CardFilter::from_effect` (`util/filter.rs:669-673`). Card ids are `i16` and
never negative, so `id == -1` is never true and the exclusion silently does
nothing on those paths. Callers that need it overwrite the field with a real
id first (`condition/card_count.rs:1735`, `condition/compound.rs:97`,
`condition/location.rs:1122`, `effects/resource.rs:2073`,
`effects/target.rs:330-331`).

Reachability measured: of the `filter_subset()` call sites that do NOT
overwrite it, `effects/blade.rs:79` (`execute_set_blade_type`) is the clear
one - it collects every stage member including the activating card, then
filters with the sentinel. Probing `cards/abilities.json` for
`set_blade_type`/`set_blade_count` with `exclude_self` finds 0, so the wrong
result is latent today; the four `gain_resource` + `exclude_self` cards are
on the resource path that does overwrite it.

Fix: have the producers either leave `exclude_self` `None` (so a caller must
set it deliberately) or fill the real activating card id, and make
`check_exclude_self` reject negative ids with a debug panic.

### C269 - `check_keywords` reads the ターン1回/ターン2回 keywords as "the turn number is 1/2" (L, latent)

`engine/src/ability/resolver.rs:886-895`:

```rust
Keyword::Turn1 => {
    if gs.turn_number != 1 { return false; }
}
Keyword::Turn2 => {
    if gs.turn_number != 2 { return false; }
}
```

`Turn1`/`Turn2` are the per-turn use-limit keywords, not turn-number
restrictions: their own declaration reads `Turn1, // ver.1.09 rule 11.2
(ターン1回): once per turn` and `Turn2, // ... (ターン2回): twice per turn`
(`core/card/data.rs:263-265`), and the wire decoder maps "Turn1"/"Turn2"
from the bytecode (`ability/vm.rs:1629-1630`). The limit is already enforced
by `use_limit` / `turn_limited_abilities_used`; this arm would additionally
lock a ターン1回 ability to the first turn of the game.

Reachability measured: `cards/abilities.json` contains 0 abilities with a
`keywords` list, so no corpus card reaches it today. `check_keywords` has
two callers - `gates.rs:114` (the full keyword list) and `gates.rs:155`
(only the positional subset, where these arms cannot be reached).

Fix: make the Turn1/Turn2 arms no-ops here (the use-limit system owns
them) or delete the arms.

### C270 - `LiveCardZone::calculate_live_score` accumulates in `u8`, the overflow `total_blades` documents as fixed (L, latent)

`engine/src/core/zones.rs:792-851`:

```rust
let mut total_score = 0;                 // inferred u8
for card_id in &self.cards {
    let card_score = crate::constants::effective_stat(card.get_score(), modifier);
    if heart_needs_satisfied {
        total_score += card_score;       // u8 += u8
    }
}
total_score
    + cheer_blade_heart_count
    + crate::constants::saturate_u8(i32::from(constant_total_score_bonus))
```

`effective_stat` saturates each card at `u8::MAX`, so a zone of two or three
cards each near that value overflows the running total: a panic under
`overflow-checks` (debug) and a wrap in release. The sibling in the SAME
file was fixed for exactly this - `total_blades` (`:647-676`) carries an
`i32` accumulator and its comment records the incident: "The old `let mut
total = 0` inferred u8 and panicked (debug) / wrapped (release) once the
stage summed past 255." `calculate_live_score` kept the old shape.

Reachability: latent - it needs summed effective scores past 255, which
ordinary printed scores (<= ~10 each) never reach; only large score
modifiers, as in synthetic tests, do.

Fix: accumulate in `i32` and saturate once at the return, as `total_blades`
does.

### C271 - `parse_heart_color`'s "known corpus spellings" list omits `heart0`, the corpus's spelling for colourless hearts (L)

`engine/src/core/card/data.rs:227-249`:

```rust
let known = matches!(
    s,
    "heart00" | "heart01" | ... | "orange"
) || s.strip_prefix("b_").is_some_and(|rest| matches!(rest, "heart00" | ... ));
if !known {
    log::warn!("[HEART_COLOR] unknown heart color '{s}' — treating as heart00");
}
```

The comment above it says "Corpus spellings are all in the known set
(audited)". The corpus spells the colourless heart **`heart0`**, not
`heart00` - measured in C184's entry and re-checked this sweep:
`cards/cards.json` carries `heart0` in 380 `need_heart` maps (and the serde
alias on `HeartColor` at `:64` already accepts `heart0`). `FromStr` maps it
to `Heart00` correctly through the fallback, but the warning that exists to
catch TYPOS fires on the most common legitimate spelling - once per card
with a colourless requirement, whenever a corpus key reaches
`parse_heart_color` (the `HeartMap` deserializer at `:398-416` calls it per
key).

Fix: add `"heart0"` (and the `b_heart0` form) to the known set.

### C272 - The baton-touch trace blocks are empty, though the doc says the traces are load-bearing (L)

`engine/src/ability/condition/movement.rs:850-892` documents
`ABILITY_DEBUG_BATON_TOUCH` at length, including that the traces "are
load-bearing for whoever is debugging the baton-touch condition and must not
be removed" and that leaving them unguarded makes the engine UNTRACED (~40
lines of stderr per game). The gated blocks in
`evaluate_baton_touch_condition` contain nothing:

```rust
let trace = Self::baton_touch_trace();
if trace {
}
...
if trace {
}
if bt_count == 0 {
    if trace {
    }
    return false;
}
```

The flag now does nothing and `baton_touch_trace()` exists only to be read by
empty blocks. This is the shape the project itself names as worse than a
plain revert in `game/game_setup.rs`: "A reverted change that leaves its
scaffolding behind is worse than the change." The doc describes output that
cannot be produced.

Fix: restore the trace bodies, or delete the empty blocks, the helper and
the doc that promises them.

### C273 - `graded_coverage` refuses wildcards for a specific-colour shortfall, though the step function it smooths accepts them (L, latent)

`engine/src/bot/v7_main.rs:260-286` (`graded_coverage`, the
`V7_COVERAGE_GRADIENT` term) documents itself as following the engine's
allocation order "exactly as `requirements_met` and the engine's
`check_heart_requirement` do". Its specific-colour loop never consults the
wildcard supply:

```rust
for c in 1..8usize {
    let want = i32::from(required[c]);
    if want <= 0 { continue; }
    let take = want.min(i32::from(have[c]));
    have[c] -= i16::try_from(take).unwrap_or(0);
    satisfied += take;
}
```

`requirements_met` (`engine/src/bot/strategy_common.rs:139-158`) is the
function this is the gradient OF, and it does exactly the opposite:

```rust
let mut wildcard = have[10].saturating_add(have[7]); // All + BAll
for c in 1..=6 {
    let deficit = need[c] - have[c];
    if deficit > 0 {
        wildcard -= deficit;
        if wildcard < 0 { return false; }
    } ...
```

So a board with 0 heart04 and one `icon_all` heart is a PASSING board
(`requirements_met` true, step coverage 1.0) but scores below 1.0 here - the
gradient reports "closer than nothing but not there" for a board the step
says is there. That is the one shape a gradient smoothing a step function
must not have: it should agree at the endpoints.

Latent at the shipped default (`V7_COVERAGE_GRADIENT` unset; the arm measured
-0.7/-0.8/-1.1 pp in `V8_IMPROVEMENT_LOG.md` §28.3), but the measurement was
of this implementation, not of the documented rule.

Fix: bridge specific-colour deficits with `have[7] + have[10]` before
falling through to the leftovers, matching `requirements_met`.

### C274 - Observation history exposes the opponent's face-down live-set picks (M)

`engine/src/bot/observation.rs:622-644` (`public_card_id`) decides whether a
recorded action's card may appear in the `history` block of an observation.
It treats a card as public if it sits in ANY player's live zone - without
reading `live_card_zone.face_up`:

```rust
players.iter().any(|player| {
    player.stage.stage.contains(&card_id)
        || ...
        || player.live_card_zone.cards.contains(&card_id)
        || ...
})
```

Live-set commits are face-down until the performance (Rule 8.2.2), and the
engine states that itself in `opponent_has_performed`'s doc
(`core/game_state/mod.rs:665-668`): the helper exists to decide "when the
opponent's live zone / need-hearts may be revealed to the local player".
`action_history` records the opponent's `SelectLiveCard` decisions with
their card ids at the `execute_action` choke point, so the next observation
built for the OTHER seat marks those cards public and puts them in
`history` before the performance - an information leak into every neural
input and every bot that reads history.

Fix: for the live-zone arm require `player.live_card_zone.face_up` (or the
`opponent_has_performed` verdict), as the display path does.

### C275 - The live-set move grader prices an unranked played set at the worst portfolio's score (L)

`engine/src/bot/solver/analyze.rs:591-607` (`grade_move`, live-set branch):

```rust
let mut played_score = ranked.last().map(|x| x.total).unwrap_or(best_score);
for (r, p) in ranked.iter().enumerate() { ... if pl == played_lives && pj == played_junk { ... } }
let delta = (played_score - best_score).min(0.0);
...
let grade = grade_from_delta(played_rank, delta);
```

When the set the player actually committed is not in `ranked` (the portfolio
list is a heuristic enumeration, not every legal set), the fallback is the
LAST - i.e. worst - ranked score, so the move is graded on an EV loss that
was never computed for it. The Main branch in the same file fixed exactly
this and says why (`:489-498`):

> Do NOT borrow the worst ranked score: it was never computed for this move,
> and the negative delta it produced graded a good pruned move as a Mistake
> or Blunder with a fabricated EV loss. ... an unranked legal move is
> reported as ungraded instead.

So the same fabricated grade survives one branch below its documented fix.

Fix: mirror the Main branch - when the played portfolio is absent, set an
`Ungraded` grade and a zero delta instead of the worst score.

### C276 - The revealed-cards modal drops card id 0 (L)

`web_ui/js/components/LogRenderer.js` `showRevealedCardsModal`:

```js
const addCard = (id, revealType, owner) => {
    if (id === null || id === undefined || id <= 0) return;
    ...
```

The engine's "no card" sentinel is `-1` (`CardId::EMPTY` / `EMPTY_SLOT`), and
`CardDatabase` assigns real ids densely from **0** - id 0 is an ordinary card.
Every other JavaScript reader tests `id >= 0` or `id !== -1`; this one treats
0 as absent, so the first card in the database never appears in the modal
(neither as a revealed card nor as a cost-revealed one). The same `id <= 0`
would also hide it from the fallback path over the raw arrays.

Fix: reject only negative ids (`id < 0`).

FIXED in the working tree (2026-12-19): `addCard` now rejects only
negative ids (`id < 0`), with a comment naming this exact bug.

### C277 - The performance-guide panel can never render: no producer for its data, and its member lookup uses the wrong key (L)

`web_ui/index.html:281` carries `#perf-guide-panel` (display:none), and
`PerformanceRenderer.renderPerformanceGuide` reads `player?.performance_guide`
(`web_ui/js/components/PerformanceRenderer.js:1206`) - a field nothing
produces. A whole-repo `git grep performance_guide` finds only that read, in
neither the Rust `PlayerDisplay` nor any other JS. `guide` is always
`undefined`, so the panel stays hidden and the function returns before
building anything.

Even with the field, its member-heart section would stay empty:
`perfResults[perspectivePlayer] || perfResults[0]` (`:1220`) indexes
`performance_results` by SEAT, but the engine serialises that map keyed by
player id (`game/display.rs` inserts `snap.player_id`, i.e. `"p1"`/`"p2"`),
so both lookups are `undefined`.

Fix: emit `performance_guide` from the engine (or delete the panel), and key
the map by `p${perspectivePlayer + 1}`.

FIXED in the working tree (2026-12-19): `renderPerformanceGuide` now reads the
performance snapshot from `performance_results` keyed by
`p${perspectivePlayer + 1}` and derives members/lives from it; the
nonexistent `performance_guide` field is no longer read.

### C278 - The live-zone card click never opens the detail modal in view mode, because `card_no > 0` compares a String (L)

`web_ui/js/components/CardRenderer.js`, `renderLiveZone`:

```js
slot.onclick = () => {
    const _uiMode = State.uiMode;
    if (_uiMode === 'view' && card && card.card_no && card.card_no > 0) {
        const m = window.__modals?.CardDetailModal;
        if (m) m.open(card, containerId);
        return;
    }
    ...
```

`card_no` is a STRING (`CardDisplay.card_no: String` on the Rust side, e.g.
`"PL!S-sd1-001-SD"`), so `card.card_no > 0` coerces it to `Number`, yields
`NaN`, and is always false. The view-mode branch is therefore dead for every
real card: clicking a live card in the live zone does nothing (the `play`
branch does not apply and `isValid` is false in view mode). The `card_no`
truthiness check just before it is the correct test, and the stage renderer
uses exactly that (`slotCard.card_no`, CardRenderer.js `renderStage`).

Fix: drop the `> 0` (or test `!== '-1'`), matching the stage path.

### C279 - The debug inspector reads `State.data.players` and an array-shaped `stage`, neither of which the engine sends (L)

`web_ui/js/modals/DebugModal.js:233`:

```js
const players = State.data.players || [];
```

Nothing produces a `players` field on the game-state display: `GameStateDisplay`
carries `player1` / `player2`, a whole-repo grep for the JSON key finds no
producer, and this line is its only reader. So `currentPlayer` is always
`null`: the Player dropdown has no options, Zone Diagnostics never render
(`currentPlayer ? … : ''`), and the Card Detail list is always the
"No cards match" empty state.

The shape is wrong even if the field existed: `zoneDefinitions` (`:109-117`)
reads `player.stage` as an ARRAY (`cards: player?.stage || []`), but
`PlayerDisplay.stage` is a `StageDisplay` OBJECT
(`{ left_side, center, right_side, left_under, center_under, right_under }`),
so `zone.cards.map` would throw on the Stage row.

Fix: build the definitions from `State.data.player1` / `player2`, flattening
the stage object into its slots - or delete the inspector.

The same LOCM-era shape is assumed in `web_ui/js/services/DebugService.js`:
`_buildSlimReport` reads `p.hand`, `p.stage` and `p.live_zone` as plain arrays
(`:41-49`) and `raw.players` (`:122`). The Rust payload has `player1` /
`player2`, `stage` as a `StageDisplay` object and each zone as a
`ZoneDisplay { cards }` wrapper, so every one of those branches is skipped and
the slim report carries no player detail at all (it is only the fallback used
when the standardized-state dump fails, but it is then the whole evidence).

### C280 - `Highlighter.highlightCardById` can never match, and indexes stage slots through a filtered list (L)

`web_ui/js/components/Highlighter.js:266-332`:

```js
const stageCards = [p.stage.left_side, p.stage.center, p.stage.right_side].filter(c => c);
for (let idx = 0; idx < stageCards.length; idx++) {
    const card = stageCards[idx];
    const cid = card ? card.card_no : -1;
    if (cid === srcId) {
        Highlighter.addHighlight(`${pMap.prefix}-stage-slot-${idx}`, className);
```

Two independent defects, in a function whose whole job is to find the card:

1. **The comparison can never be true.** `card_no` is a STRING
   (`CardDisplay.card_no: String`, e.g. `"PL!S-sd1-001-SD"`) while `srcId` is a
   numeric card id (`source_card_id` / `card_id`, an `i16`). `cid === srcId` is
   `"PL!S-…" === 42` - always false - and the same comparison is used for the
   hand, live, discard and energy zones. So the function highlights nothing.
2. **The slot index is taken from a filtered list.** `.filter(c => c)` drops
   empty slots, so `idx` is the position among OCCUPIED slots, not the stage
   slot. With the left slot empty and the centre occupied, `stageCards[0]` is
   the centre card and the highlight lands on `stage-slot-0` (left).

Fix: compare against the card's numeric id (or resolve `card_no` to one), and
iterate the three raw slots instead of a filtered array.

### C281 - `/api/debug/conditions` always reads the default game state, not the room's (L)

`engine/src/game/web_server.rs:2339-2341`:

```rust
#[cfg(feature = "server_debug")]
async fn debug_conditions(data: web::Data<AppState>) -> impl Responder {
    let game_state = lock_state!(data.game_state, read);
```

The handler takes no `HttpRequest` and reads `data.game_state`, the
single-player default state. In room mode the live game lives in
`data.rooms[room_id].game_state`, which every other per-game handler reaches
through `resolve_game_state_arc(&data, &req)` (see `get_game_state`,
`sse_events`, `rooms_spectate`). So the debug conditions tab in a PVP/room
session evaluates the wrong game - or an idle default state.

The client already assumes room scoping: `DebugModal._fetchConditions`
(`web_ui/js/modals/DebugModal.js:215-217`) sends
`X-Room-ID: State.roomCode`, and the handler never reads it.
`GameStateModal.fetchAndCacheConditions` (`:121`) omits the header, which is
moot until the handler resolves the room.

Fix: take the request and resolve the room's game state like the sibling
handlers, then drop the room header from neither client.

### C282 - The leave-on-unload beacon is sent as `text/plain`, which the JSON-only endpoint rejects (L)

`web_ui/js/app_controller.js:410-421`, in the `beforeunload` handler:

```js
const payload = JSON.stringify({ room_id: State.roomCode, session_id: State.sessionToken });
navigator.sendBeacon('api/rooms/leave', payload);
```

`sendBeacon(url, string)` sends the string with
`Content-Type: text/plain;charset=UTF-8`. The endpoint extracts JSON:

```rust
pub async fn rooms_leave(
    data: web::Data<AppState>,
    req: web::Json<serde_json::Value>,
```

(`engine/src/game/web_server.rs:3277-3279`), and actix's `web::Json`
extractor rejects any other content type with 415 before the handler runs.
So the comment's claim - "Use sendBeacon to notify server on tab close
(works during unload)" - is false: the beacon never reaches the handler, and
the room is only cleaned up by its idle timeout.

Fix: send a `Blob` typed `application/json`
(`new Blob([payload], { type: 'application/json' })`), or accept the body as
bytes and parse it in the handler.

### C283 - The game-over banner compares a player-id string to a seat number and prints `Player p11` (L)

`web_ui/js/components/ActionMenu.js:255-263`:

```js
renderGameOver: (state) => {
    const winnerName = state.winner === State.perspectivePlayer ? "YOU" : `Player ${state.winner + 1}`;
```

`winner` is a player-ID string (`GameStateDisplay.winner: Option<String>`,
filled with `first_attacker().id` / the other seat's id, i.e. `"p1"` /
`"p2"`), while `State.perspectivePlayer` is a number (`ui_config
.perspective_player`). So the identity test is always false, and the
fallback string-concatenates: `"p1" + 1` renders **`Player p11`** (and a
`null` winner renders `Player 2` - `null + 1 === 1`).

Fix: compare against the id of the perspective seat
(`winner === \`p${State.perspectivePlayer + 1}\``) and derive the label from
the winner id, not by adding 1 to it.

### C284 - The zone viewer's deck sections read fields the display never sends, so it always shows "no cards" (L)

`web_ui/js/components/ZoneViewer.js:160-170` (`showZoneViewer`):

```js
const initialDeck = player.initial_deck || [];
const deck = player.deck_cards || player.deck || player.full_deck || [];
const energyDeck = player.energy_deck_cards || player.energy_deck || [];
```

`PlayerDisplay` carries only `main_deck_count` and `energy_deck_count` for
the decks (`engine/src/game/display.rs:252-253`, filled at `:1326-1327`);
none of those six field names exists anywhere in the display or web server,
so every `addSection` is skipped and the viewer - the "show my deck"
surface - always renders the "no cards" message.

Fix: send the perspective player's deck contents (it is their own
decklist) under one of these names, or delete the viewer.

### C285 - RpsView compares the 1-based `rps_winner` to the 0-based seat, so the win/loss text is wrong for both players (L)

`web_ui/js/components/RpsView.js:110-121`:

```js
const winner = state.rps_winner;
const iWon = winner === myIdx;
```

`rps_winner` is 1-based (`1 = P1`, `2 = P2`) - the convention
`ActionMenu.js:166-167` documents and converts with `- 1`, and what
`bot_arena` uses (`rps_winner == Some(if policy_is_p1 { 1 } else { 2 })`) -
while `myIdx` is 0-based (`perspectivePlayer`, or `pending_rps_player_id` in
sandbox). So `winner === myIdx` can only hold for `winner == 1 && myIdx == 1`,
i.e. it tells P2's viewer they won when P1 did. Concretely:

- P1 wins: P1's viewer is told "P2 Wins.", P2's viewer is told "P1 Wins!".
- P2 wins: both viewers are told "P1 Wins.".

Fix: `const iWon = winner === myIdx + 1;` (with `None` still the draw branch).

### C286 - The optimistic play preview assumes `stage` slots are arrays and corrupts the `StageDisplay` shape (L)

`web_ui/js/services/GameService.js:218-243` (`sendAction`):

```js
if (card && player.stage?.[stageArea] !== undefined) {
    ...
    if (!p.stage[stageArea]) p.stage[stageArea] = [];
    if (Array.isArray(p.stage[stageArea])) p.stage[stageArea].push(removed[0]);
    else p.stage[stageArea] = [removed[0]];
```

`PlayerDisplay.stage` is a `StageDisplay` object whose slots are single
`CardDisplay` values keyed `left_side` / `center` / `right_side`
(`engine/src/game/display.rs`). Two consequences:

1. `stage_area` is `"left"` / `"center"` / `"right"`, so
   `player.stage[stageArea]` is `undefined` for left and right and the
   preview silently never runs there - only `center` matches the key.
2. On that center case the `else` arm runs and REPLACES the slot object with
   `[card]`, so the board renders a broken slot (readers expect
   `stage.center.card_no`) until the server response overwrites the state.

Fix: map the area to `left_side`/`center`/`right_side` and assign the card to
the slot directly, keeping it an object.

The same optimistic-update code was copied into
`web_ui/js/services/WasmGameService.js:147-177` (`applyOptimisticUpdate`), so it
has the same two defects - and there the guard `player.stage?.[stageArea] !==
undefined` is even true for an EMPTY centre slot (`StageDisplay.center` is
`null`, and `null !== undefined`), so the corruption path runs without a card
already present.

### C287 - SSE reconnect backoff never grows: `connect` resets the counter it was called to advance (L)

`web_ui/js/services/SSEClient.js:10-27` documents "exponential backoff with
jitter, capped at 5s" and computes

```js
const baseDelay = Math.min(1000 * Math.pow(2, reconnectAttempt), 5000);
...
reconnectTimeout = setTimeout(() => {
    reconnectAttempt++;
    SSEClient.connect(currentRoomCode, currentOnUpdate);
}, delay);
```

but `connect` starts with `reconnectAttempt = 0;` (`:27`), so the increment is
undone before the next `scheduleReconnect` reads it: every retry is
`Math.pow(2, 0) = 1`, i.e. a constant ~1-2 s, and neither the growth nor the
5 s cap is reachable. `onopen` already resets the counter on a successful
connection (`:51`), so the reset inside `connect` is redundant for manual
connects and harmful for automatic ones.

Fix: remove the reset from `connect` and keep the one in `onopen`.

### C288 - Drag-and-drop never dispatches an action: it matches LOCM-era action fields (M)

`web_ui/js/ui_drag_drop.js:223-278` (`executeDrop`) looks up the legal action for a
drop with the old payload vocabulary:

```js
action = state.legal_actions.find(a =>
    (a.type === 'PLAY' || a.type === 'FORMATION') && a.hand_idx === index
    && (a.area_idx === targetIndex || a.slot_idx === targetIndex));
```

The Rust `Action` carries `action_type` (the snake_case display string) and
`parameters.{card_index, stage_area_index, card_id, …}` - there is no `type`,
`hand_idx`, `area_idx` or `slot_idx` - so every lookup misses and a drop does
nothing. The rearrange-formation branch above (`:229-254`) is dead for the
same reason (`state.pending_choice.choice_type === 29`; the Rust choice JSON
has no numeric `choice_type`) and, even if reached, only mutates the local
payload and re-renders without telling the server.

This is the same root as C279/C286 - UI written against the pre-Rust payload
and never ported - but it is a primary interaction rather than a debug view.

Fix: resolve from `action_type === 'play_member_to_stage'` plus
`parameters.card_index` / `stage_area_index`, and route the formation swap
through the real confirm action.

### C289 - A refresh during yell draw-icon draws is not recorded as a movement event (L, latent)

`engine/src/turn/live/cheer.rs:431-444` (`draw_for_yell_icons`):

```rust
for _ in 0..total_draw_icons {
    if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
        player.refresh(card_db);
    }
    ...
}
```

The refresh moves every waitroom card into the deck, but nothing records it.
The sibling refresh in the same file does record it, with the QA reason
written out (`reveal_yell_cards`, `:355-359`): "QA Q339: record WHAT moved so
the caller can emit the waitroom→deck movement event this refresh really is."
So a 「控え室にあるカードがデッキに置かれたとき」 watcher (PL!HS-bp8-001) sees
a yell-reveal refresh but misses a refresh caused by a yell draw icon
(8.3.12.1).

Reachability: needs a revealed draw icon AND an empty main deck at that draw
- rare but legal.

Fix: return the refreshed ids from `draw_for_yell_icons` and append them to
`LivePerformanceData.refreshed_ids`, or emit the movement event directly.

### C290 - `view_state.js` references an unimported `State`, throwing whenever `state.mode` is empty (L, latent)

`web_ui/js/view_state.js:39`:

```js
const gameMode = state.mode || State.data?.mode;
```

The module imports only `isMulliganPhase, isLiveCardSetPhase` from
`constants.js` - there is no `State` binding. When `state.mode` is falsy the
fallback evaluates `State.data` and throws `ReferenceError: State is not
defined` (optional chaining does not rescue an undeclared identifier).
`buildRenderModel` runs inside `Rendering.renderInternal`, which the render
loop wraps in a try/catch, so the whole board render aborts.
`GameStateDisplay.mode` is `String::new()` unless the web server fills it
from a room, so an empty mode is reachable on any display not backed by one
(e.g. a replay or a direct engine view).

Fix: drop the fallback - `state` already IS `State.data` - or import
`State`.

### C291 - `i18n/index.js` does not re-export `translateLogMarkers`, so the log-detail modal never translates markers (L)

`web_ui/js/i18n/translator.js:657` exports `translateLogMarkers`, and
`web_ui/js/modals/LogDetailModal.js:20` calls it through the barrel:

```js
const marked = (i18n.translateLogMarkers ? i18n.translateLogMarkers(body || '') : (body || ''));
```

But `web_ui/js/i18n/index.js:6-25` re-exports a fixed list that does not
include `translateLogMarkers`, so `i18n.translateLogMarkers` is always
`undefined` and the fallback - which does nothing - is always taken: raw
`[[log_…:…]]` markers reach the detail modal. `LogRenderer.js:1201` has the
same guarded call but at least falls back to its own local regex; the detail
modal has no fallback.

Fix: add `translateLogMarkers` to the barrel's export list.

### C292 - `opp_cause_key` XORs three overlapping bit fields, so distinct triggers can collide into one dedupe key (L)

`engine/src/core/game_state/abilities/trigger.rs:620-624`:

```rust
pub(crate) fn opp_cause_key(num_key: u32, moved_card_id: i16, seq: u16) -> u64 {
    (num_key as u64)
        ^ (u64::from(moved_card_id.u32_count()) << 20)
        ^ (u64::from(seq) << 44).rotate_left(44)
}
```

The doc says it "folds the ability key, the moved card, and the movement
sequence number into one u64", but the three fields OVERLAP:
`num_key` occupies bits 0-31, `moved_card_id << 20` bits 20-35, and
`(seq << 44).rotate_left(44)` is `seq` rotated to bits 24-39
(`rotate_left(44)` maps bit `44+i` to `(88+i) mod 64 = 24+i`). XOR of
overlapping fields is not injective: e.g. `num_key = 1<<20, card = 0, seq = 0`
and `num_key = 0, card = 0x10, seq = 0` produce the same key, and the
`record_opp_cause_fired` dedupe (turn-scoped) then suppresses the second
legitimate watcher firing.

Fix: pack disjoint ranges (e.g. `num_key` in 0-31, `card` in 32-47,
`seq` in 48-63), or hash the tuple with a real mixer instead of XOR.

FIXED in the working tree (2026-12-19): the function now packs disjoint ranges -
`num_key` in bits 32-63, `moved_card_id` in 16-31, `seq` in 0-15 - with a doc
comment recording the old XOR collision.

### C293 - The from-source constant rebuild clears EVERY gained ability on its card, not only its own copies (L, latent)

`engine/src/ability/effects/ability_ops.rs:1009-1011`
(`execute_gain_ability_from_source`):

```rust
gs.gained_abilities.remove(&activating_card);
gs.gained_card_abilities.remove(&activating_card);
gs.gained_ability_sources.remove(&activating_card);
```

The comment above it says "all three tables are the same grant seen from three
sides … and all three are owned by THIS constant". That ownership is an
assumption, not an enforced invariant: `execute_gain_ability` (`:832-945`) and
`copy_cost_card_ability` (`:261-281`) write the SAME three maps keyed by the
same `card_id`. A card carrying this 常時 plus any other grant would have the
other grant silently erased on the next `recalculate_constants` (which runs
twice per action), because the rebuild removes by CARD, not by source.

Measured reachability: 4 card numbers use `gain_ability_from_source`, and
none of them also carries a `gain_ability` (probe over
`cards/abilities.json`), so it is latent today.

Fix: remove only the entries this constant owns (track their indices, or
filter by a source tag in `gained_ability_sources`).

### C294 - A looked-at card placed on stage always lands on player1's stage (L)

`engine/src/ability/effects/move/handlers.rs:180-210`, the
`LookAndSelectStep::Finalize` arm of `handle_select_position`:

```rust
if ZoneId::from_str(destination) == Some(ZoneId::Stage) {
    if let Some(&card_id) = gs.looked_at_cards.last() {
        let player = &mut gs.player1;
        ...
        do_place(player, 0, card_id, should_lock);
```

The seat is hardcoded. The sibling `ExecutionContext::MoveCardsPosition` arm
in the same function resolves it from the choice
(`gs.try_resolve_target_player_mut(&target)`) and refuses when it cannot
resolve. So when P2 is the one resolving a look-and-select that deploys to
stage, the card is placed on P1's stage - and if that slot is occupied, P1's
member is sent to P1's waitroom. Both seats take these decisions in a real
game.

Fix: resolve the seat the same way the sibling arm does (fail closed on an
unresolvable target).

### C295 - `handle_double_baton_touch` always operates on player1 and misidentifies the arriving card (L)

`engine/src/ability/choice/position.rs:573-655`:

```rust
let p1 = &mut gs.player1;
...
let arriving = gs.player1.stage.stage.iter().find(|&&cid| cid != -1).copied();
gs.record_baton_touch(&p1_id, arriving);
```

The handler replaces members and records baton touches on `player1`
unconditionally, ignoring the seat the choice belongs to, and it derives the
arriving card as the FIRST non-empty stage slot - which is wrong whenever an
untouched member occupies slot 0. Its own comment admits both:

> Known limitations of this standalone path (...): it mutates player1
> unconditionally, and `arriving` is derived as the first non-empty stage
> slot, which misidentifies the arriving card when an untouched member
> occupies slot 0.

Reachability is the standalone constant-ability trigger (the canonical
PlayMemberToStage path handles the normal flow), but the handler is still
live code with a seat-hardcoded mutation and a wrong identity read.

Fix: resolve the target seat like the sibling handlers, and pass the
arriving card id from the queue entry/play context instead of scanning the
stage.

### C296 - The replacement-effect prompt treats "Don't apply" as acceptance (M)

`engine/src/ability/choice/target.rs:298` (`handle_apply_replacement`):

```rust
let accepted = selected == "0";
```

The two options are built in `game_setup` as `[Apply replacement, Don't apply]`
(`make_choice_pair(ActionType::ChoiceOption, "Apply replacement", "Don't apply")`),
and `make_choice_pair` stamps the FIRST option with `card_id: Some(1)` and the
second with `Some(0)`. The SelectTarget answer path passes that id through as
the string (`build_choice_result_select_target`: `Some(id) => id.to_string()`),
so `"1"` means APPLY and `"0"` means DON'T.

Read literally, the code does the opposite of the printed choice:
- answering "Don't apply" (`accepted = true`) runs the replacement effects and
  marks the original suppressed;
- answering "Apply" (`accepted = false`) runs only the original.

Fix: `let accepted = selected == "1";` (and keep the "skip" spelling out of
this branch - the prompt is non-skippable).

### C297 - The score-modifier expiry record includes cards the floor check skipped (L, latent)

`engine/src/ability/effects/score.rs:514-573` (`execute_modify_score`):

```rust
for (card_id, delta) in &live_card_ids {
    if has_floor {
        let current_mod = gs.mods.get_score_modifier(*card_id);
        if current_mod.saturating_add(*delta) < 0 { continue; }   // skipped
    }
    ...
}
let effect_data = {
    let items = live_card_ids.iter().map(|(card_id, delta)| CardEffectItem { card_id: *card_id, amount: *delta, color: None }).collect();
    Some(EffectData::MultiCard { items })
};
```

The revert record is built from ALL candidates, not from the cards actually
modified. At expiry the `modify_score_*` arm of `revert_expired_effect`
(`core/game_state/abilities/effects.rs:312-328`) removes the recorded amount
from every listed card, so a card the floor skipped - which was never touched
on apply - has the delta SUBTRACTED at expiry: a skipped `-3` becomes `+3`
(`remove_score_modifier` subtracts a negative). The `set` operation is the
same shape: a skipped card's set modifier would be cleared even though it was
never written.

Reachability: needs a score floor (「0未満にはならない」 / `min:0`) together
with a multi-card negative delta where at least one card is skipped and one is
applied. Latent.

Fix: collect only the cards actually modified into `effect_data`.

### C298 - `transform_heart_colors` only gives a zero-move expiry marker when NO target moved (L, latent)

`engine/src/ability/effects/heart.rs:435-448`:

```rust
// A target that moved zero hearts still needs an expiry vehicle for
// its standing conversion (registered above) ...
if items.is_empty() {
    for cid in &registered_cards {
        items.push(CardEffectItem { card_id: *cid, amount: 0, color: Some(dest.to_string()) });
    }
}
```

The marker is added only when the WHOLE item list is empty. Every target's
standing conversion is registered unconditionally (`:425-432`), but with two
targets where A moved hearts and B moved none, `items` is non-empty from A, so
B gets no snapshot-shaped item - and the `gain_heart` expiry sweep unwinds a
conversion only for cards carrying such an item (`revert_expired_effect`'s
"gain_heart" arm, which retains `heart_recolour_conversions` by the
`(card_id, dest)` pairs it actually unwound). B's conversion therefore
survives the live and keeps shifting its constant source hearts to `dest`
for the rest of the game.

Reachability: a multi-target transform where one target has source hearts now
and another only gains them later from a constant. Latent.

Fix: push the zero marker per target that moved nothing, inside the loop.

### C299 - `clear_all_for_card` omits the paired `constant_cost_set_bonuses` map (L, latent)

`engine/src/core/game_modifiers.rs:1401-1424` (`clear_all_for_card`) is the
zone-exit cleanup - "rule 4.1.4: a card that changes zones is a NEW card, all
runtime state resets" - called from the move/choice cleanup sites
(`ability/choice/mod.rs:430`, `move/handlers.rs:259,325,729,1328`). It removes
`cost_modifiers` AND `constant_cost_bonuses`, but not
`constant_cost_set_bonuses`, the set half of the same pair (both are written
together by `recalculate_constant_cost_modifiers_with_ids`,
`core/game_state/modifiers.rs:2718-2725`: `set_cost_modifier` for each set value
and then the wholesale assignment `self.mods.constant_cost_set_bonuses = expected_set;`).
A 「コストはNになる」 constant on a card that leaves its zone therefore survives
until the next `recalculate_constants` rebuilds that map wholesale - unlike its
additive twin, which is cleared here immediately.

Fix: add `self.constant_cost_set_bonuses.remove(&card_id);` to the list.

### C300 - `max_distinct_names` shifts past the u128 width before its >128 guard runs (L, latent)

`engine/src/ability/util/predicates.rs:1194-1224`:

```rust
let mut universe_len = 0u32;
for names in name_sets {
    ...
    None => { let id = universe_len; universe_len += 1; ids.push((name, id)); id }
    ...
    mask |= 1u128 << id;
}
if universe_len > 128 {
    // Pathological universe - bitmask DP impossible.
    return max_distinct_names_greedy(name_sets);
}
```

The 129th unique name gets `id = 128`, so `1u128 << id` overflows BEFORE the
guard that exists for exactly that case. Measured with a standalone rustc probe
(runtime `id`, not a constant): the debug build panics with
`attempt to shift left with overflow`, and an optimised build masks the shift
(`1u128 << 128 == 1`), aliasing the 129th name onto bit 0. In release the
corrupted masks are then discarded by the greedy fallback, so only the debug
build (which runs the test suite) crashes - but the fallback branch is
unreachable in debug by construction.

Reachability: needs >128 unique name strings among the counted cards.
`count_distinct_in_cards` (`ability/condition/card_count.rs:1100-1135`) calls
this on an arbitrary zone source (deck, waitroom, ...), and multi-name cards
contribute 2-3 names each, so a large zone can exceed 128 - the guard's own
presence shows the authors expected it. No corpus test reaches it today.

Fix: check the width before assigning a new id
(`if universe_len == 128 { return max_distinct_names_greedy(name_sets); }`).

### C301 - `moved_cards_match_cost_limit` reads the live batch instead of the terminal enqueue snapshot (L, latent)

`engine/src/ability/condition/movement.rs:830-848`:

```rust
fn moved_cards_match_cost_limit(&self, condition: &Condition) -> bool {
    let Some(cost_limit) = condition.get_cost_limit() else { return true; };
    ...
    let owned_moved = self.game_state.recently_moved_cards();
    let Some(moved) = owned_moved.as_ref() else { return false; };
    moved.iter().any(|&cid| ...)
}
```

It is ANDed into the `"moved"` and `"has_moved"` arms (`:1275-1278`,
`:1326-1329`) but reads only the live `recently_moved_typed` batch. The same
file documents that the batch is not durable: "the batch itself is cleared
after the first watcher resolves, Q358" (`:364-366`) and "a present enqueue
snapshot is terminal" (`:105-109`, A8/D106). So for the second watcher on one
mill, or a deferred cross-seat resolution, the cost filter is decided by a
cleared or later batch: cleared means the condition is false even though the
enqueue snapshot records the moved cards, and a later batch can match the
wrong card's cost.

Fix: read `preceding_moved_pool_evidence()` (or at least prefer
`entry_trigger_moved_cards()` when present), as every other moved-batch reader
in this file does.

Reachability: needs a cost-limited moved condition on a watcher that is not
the first to resolve for its batch. Latent.

### C302 - `--trace` combined with `--ab` writes six interleaved sweeps but a Completion count for one (L)

`engine/src/bin/sim_bench.rs`: `run_once` (`:1099-1114`) forwards the same
`TraceWriter` on every call, and the `--ab` block calls it five times
(`:1121-1138`: off/on x 2 rounds plus one final on run); the ordinary sweep
loop then runs once more (`:1140-1150`) and `writer.finish` (`:1152-1159`)
records `all_runs`' games - i.e. only the last sweep's - as the Completion
count. `parse_args` rejects `--trace` with `--repeat != 1` or `--jobs != 1`
(`:163-165`) but not with `--ab`.

Consequences in one trace file: six sweeps' worth of `GameTrace` lines against a
Completion claiming one sweep's games (the game indices repeat six times), a
Completion `actions` count that `TraceWriter::write_game` accumulated over all
six sweeps while `games` covers one, and games played under DIFFERENT engine
flag settings (the off and on arms), so no single configuration reproduces the
file. The `Header.games` field (`:942`) is also the `--games` default even in
`--secs` mode, where the played count is only known at the end.

Fix: reject `--ab` with `--trace` (or skip tracing in the A/B sweeps), and
either refuse `--secs` with `--trace` or rewrite the header when the run ends.

### C303 - The cross-seat card-count comparison counts stage SLOTS (always 3) as the owner's count (L, latent)

`engine/src/ability/condition/card_count.rs:814-826`, the `comparison_target:
Self_` block that compares the opponent's zone against the owner's own:

```rust
let own_count = match (own_player, ZoneId::from_str(location)) {
    (Some(p), Some(ZoneId::Hand)) => p.hand.cards.len().u8_count(),
    (Some(p), Some(ZoneId::Discard)) | (Some(p), Some(ZoneId::Waitroom)) => {
        p.waitroom.cards.len().u8_count()
    }
    (Some(p), Some(ZoneId::Stage)) => p.stage.stage.len().u8_count(),
    ...
```

`Stage::stage` is a fixed three-slot array (every reader indexes `stage[0..2]`,
and `all_areas_occupied` counts `filter(|&&c| c != -1).count() == 3`), so the
Stage arm returns **3 whether the stage is empty or full** - while every other
arm counts real cards and the `actual` side of the same comparison filters
empty slots out. A printed 「相手のステージのメンバーが自分よりN人以上多い」
would therefore compare against `3 + N` and could never pass for `N >= 1`.

Reachability: no corpus condition combines `target: opponent`,
`comparison_target: self` with `location: stage` (probe over
`cards/abilities.json`: the only such shape is `hand`), so latent.

Fix: `p.stage.stage.iter().filter(|&&id| id != -1).count().u8_count()`.

### C304 - `move_card`'s A1 fallback removes the card, then the placement's fallback cannot locate it - the card is dropped (L, latent)

`engine/src/ability/util/utility.rs:148-191` (`move_card`):

```rust
let (removed, member_under, energy_under) = {
    let player = match gs.try_resolve_target_player_mut(player_target) {
        Some(player) => player,
        None => match gs.locate_card(card_id) {
            Some((0, _)) => &mut gs.player1,
            Some((_, _)) => &mut gs.player2,
            None => return (false, ...),
        },
    };
    remove_card_from_zone(player, card_id, src_zone, card_db)
};
if removed {
    let placed = place_card_in_zone_checked(gs, player_target, card_id, dst_zone, ...);
```

Both halves use the same fallback ("the moving card's located owner"). But the first half REMOVES the card from that owner, so by the time the placement runs, `locate_card(card_id)` finds nothing - and with `player_target` still unresolvable the checked writer refuses (`[PLACE] unresolvable target ... and card ... unlocated`), returning false without parking the card. The removed card ends in no zone at all.

The intent is stated in the comments: "neither => nothing removed, nothing placed" and the placement "refuse WITHOUT placing (the card stays where the caller took it from - conserved, never lost)". With an unresolvable target that intent is not met: the card is removed but never placed.

Reachability: needs an unresolvable `player_target` together with a locatable card - the defensive case both comments describe - so latent.

Fix: resolve the removal seat ONCE, keep it, and hand that resolved id to the placement (or restore the card to its source zone when the placement refuses).

### C305 - `reveal_until` re-implements deck refresh by hand, keeping energy cards in the main deck and skipping the refresh events (M)

`engine/src/ability/effects/look.rs:1573-1587` (`reveal_until`, the deck-empty
arm):

```rust
let refresh_count = player.waitroom.cards.len();
if refresh_count == 0 { break; }
for _ in 0..refresh_count {
    if let Some(card) = player.waitroom.pop_back() {
        player.main_deck.add_to_bottom(card);
    }
}
player.main_deck.shuffle();
```

`Player::refresh` (`engine/src/core/player.rs`, rule 10.2.2.1) is the one place
that owns this: it splits ENERGY cards out of the waitroom into the energy deck
(rule 10.5.4), shuffles, appends, and sets `deck_refreshed_this_turn` plus
`deck_refresh_pending_event` (from which the DeckRefreshed event and the
waitroom→deck placement watchers are fed). The hand-rolled copy does none of
that:

- an ENERGY card in the waitroom lands in the main deck and is lost from the
  energy deck permanently (10.5.4);
- `deck_refreshed_this_turn` stays false, so 「このターン、自分のデッキが
  リフレッシュしていた場合」 reads false after a real refresh;
- no DeckRefreshed movement is recorded, so the Q339 waitroom-placement
  watchers (PL!HS-bp8-001) miss it.

The same file calls the real `player.refresh(&card_db)` in
`look_at_with_refresh` (`:1410-1412`), so the two refresh sites already
disagree. Reachable: `reveal_until` backs `execute_reveal_until_live_card` /
`execute_reveal_until_target` (used by corpus cards), and any game that empties
its deck mid-reveal takes this arm.

Fix: call `player.refresh(&card_db)` instead of the manual loop.

### C306 - The state-change count branch answers any from→to pair from the wait→active counter, bypassing filters (L, latent)

`engine/src/ability/condition/state.rs:675-681`:

```rust
if let (Some(from), Some(to)) = (condition.get_from_state(), condition.get_to_state()) {
    if let Some(target_count) = condition.get_count() {
        if condition.get_operator() == Some(">=") {
            let actual = self.game_state.last_state_change_wait_to_active_count;
            return actual >= target_count;
        }
    }
```

`last_state_change_wait_to_active_count` is written only for a change to
`active` (`ability/effects/change_state.rs:437-443`) and counts EVERY member
activated, not the ones matching the condition's cost/group/cause filters. The
branch never checks that `(from, to)` is `(wait, active)`, so any other
transition carrying a `>=` count - e.g. active→wait - is judged by a stale
activation count, and even the wait→active case ignores the filters that the
exact `recently_state_changed` scan below applies (cost_limit, group_names,
cause_group_names, self_effect_only).

Reachability: no corpus condition carries `from_state` + `to_state` + `count`
together (probe over `cards/abilities.json`), so latent.

Fix: gate the fast path on `from == wait && to == active` with no filters, or
drop it and let the exact scan answer.

### C307 - `check_original_heart_filter` counts a Heart00 modifier eight times (L)

`engine/src/ability/condition/comparison.rs:1096-1101`:

```rust
for color in ORIGINAL_HEART_COLORS {   // Heart01..06, Heart00, All
    let modifier = self.game_state.mods.get_heart_modifier(card_id, color);
    if modifier > 0 { current_hearts += modifier.u8_count(); }
}
```

`GameModifiers::get_heart_modifier` (`core/game_modifiers.rs:1093-1116`) returns
the queried colour's entry PLUS the `Heart00` entry for every colour other than
`Heart00` itself ("Two independent entries on the same card"). Iterating all
eight colours therefore adds a single `Heart00` modifier 6 + 1 + 1 = **8
times** (once per Heart01..06, once as Heart00, once via All). The sibling
`get_card_total_hearts` in the same file (`:736-766`) sums the stored entries
once each, so the two heart totals disagree by construction for any card with
a positive Heart00 modifier.

Effect: for an `original_value` heart condition (`「元々持つハートの数より
多い…メンバー」`) a card with one wildcard buff reads as +8 hearts, flipping
`>` / `=` / threshold comparisons.

Reachability: needs a positive Heart00 modifier on a card checked by an
original-heart condition; `stage_buff_hearts` writes Heart00 entries
(`ALL_COLORS[0]`), so such modifiers exist.

Fix: sum the stored `heart_modifiers` entries once (as `get_card_total_hearts`
does), or query only the six specific colours plus the two buckets without the
wildcard fold.

### C308 - An unpayable optional energy cost still runs the "そうした場合" consequence (M)

`engine/src/ability/compound/conditional_on.rs:161-183`
(`execute_conditional_on_optional`):

```rust
if opt.action == ActionType::PayEnergy {
    let need = opt.energy_count_any().unwrap_or(0) as usize;
    if need > 0 {
        let active = ...active_count();
        if active < need {
            ...
            let cmd: AbilityEffect = cond.as_ref().clone();
            gs.ability_queue.set_pending_actions(vec![cmd]);
            return resolver.resume_pending_actions(gs);
        }
    }
}
```

`cond` is `conditional_action`, which `route_conditional_branch`
(`compound/conditional.rs:16-28`) maps to the branch for **yes + no negation**
(the follow-up) and for **no + negation** (the penalty) - `no + no negation`
fires nothing. The precheck never reads `is_negation`, so with insufficient
active energy it always queues `cond`:

- non-negated shape: the consequence runs as if the cost had been paid;
- negated shape: the penalty runs, which is correct.

Measured corpus cases (probe over `cards/abilities.json`): non-negated
PL!SP-bp5-005 葉月恋 ab#1 「…{{icon_energy.png|E}}支払ってもよい。そうした場合、
それらのカードの中から1枚手札に加える」 and PL!HS-pb1-001 日野下花帆 ab#0
「…{{icon_energy.png|E}}支払ってもよい。そうした場合、エネルギーを2枚アクティブ
にする」; the negated PL!SP-pb1-001 澁谷かのん ab#0 「…E E支払わないかぎり、
手札を2枚控え室に置く」 is the shape the code is right for.

Reachability: live - zero active energy is common.

Fix: honour the negation - queue `cond` only when `is_negation`, otherwise do
nothing (the `(false, false)` route).

### C309 - The Orange heart maps to `heart_08`, an icon that exists nowhere (L, latent)

`engine/src/game/platform_ui.rs:539-557` (`heart_icon_for`, GBA/DS builds):

```rust
// ver.1.09: 橙 heart (rule 2.1.1.1). Rendered with the same marker as
// the orange blade heart on BP08 cards.
HeartColor::Orange => Some("heart_08"),
```

Measured: `git ls-files` finds no `heart_08` asset and `git grep heart_08`
finds no other reference anywhere in the tree. `web_ui/img/texticon/` carries
only `heart_00`..`heart_06` (plus `icon_all`), and the console icon tables
likewise stop at `heart_06` + `icon_all` (`platforms/3ds/src/util.rs:29`,
`platforms/gba/src/overlay.rs:248`). The orange BLADE heart is `b_heart08`, a
different icon family, so the comment's justification does not hold either.

Latent: a probe over `cards/cards.json` shows every printed heart map uses
only `heart0`/`heart01..06`, so no current card reaches this arm; the first
card with an orange base heart would render an unknown token on GBA/DS.

Fix: map Orange to the real orange-heart icon (or `icon_all`) once one exists.

### C310 - `segment_text` duplicates the text when a `{{` token is unterminated (L, latent)

`platforms/3ds/src/ui/text.rs:529-549`:

```rust
while let Some(start) = rest.find("{{") {
    if start > 0 { segs.push(TextSeg::Text(rest[..start].to_string())); }
    let after = &rest[start + 2..];
    if let Some(end) = after.find("}}") {
        segs.push(TextSeg::Icon(after[..end].to_string()));
        rest = &after[end + 2..];
    } else {
        segs.push(TextSeg::Text(rest[start..].to_string()));
        break;   // `rest` is never updated
    }
}
if !rest.is_empty() { segs.push(TextSeg::Text(rest.to_string())); }
```

When a marker has no closing `}}`, the else branch pushes the tail but leaves
`rest` pointing at the original string, so the post-loop push appends the whole
remaining text a SECOND time: `"a{{b"` yields `[Text("a"), Text("{{b"),
Text("a{{b")]`. Downstream, `wrap_text` renders the duplicated tail twice and
`truncate_aware_segments` can exceed its character budget.

Reachability: needs an unterminated `{{` in ability/card text (a malformed
corpus entry or an in-progress regeneration); every tracked text today is
balanced, so latent.

Fix: clear or advance `rest` before the `break`, or return the segments
directly from that branch.

### C311 - The need-heart header lines overlap and ignore the perspective seat (L)

`platforms/3ds/src/game/render.rs:332-349` (`draw_game_header`):

Both need-heart lines are queued at the SAME y:

```rust
render_text_with_icons(4.0, 46.0, &need_display, COL_GOLD, SCALE_SMALL);   // P1
...
render_text_with_icons(4.0, 46.0, &need_display, COL_GOLD, SCALE_SMALL);   // P2, after performed
```

so once the opponent has performed the two strings are drawn on top of each
other (unreadable overlap) instead of on separate rows.

The seats are also hardcoded: both lines read `gs.player1` / `gs.player2`
directly, while the visibility gate is expressed through the perspective seat
(`opponent_has_performed(ctx.my_player_idx)`) and every other header field goes
through `pref(gs, my)` (`header_status_line`). On a 3DS multiplayer guest
(`my_player_idx = 1`) the ungated "P1" line shows the OPPONENT's need hearts
before their set cards are revealed - exactly the hidden information the gated
second line is careful to withhold.

Fix: resolve both seats through `pref(gs, my)` / `pref(gs, 1 - my)`, gate each
on its own performer's reveal, and draw them on separate rows (or one line).

### C312 - The perf-stats summary scroll clamp can push the cursor row off screen (L)

`platforms/3ds/src/game/overlays.rs:832-834`:

```rust
let top_row = total
    .saturating_sub(cursor + 1)
    .min(cursor.saturating_sub(max_vis - 1));
```

The summary list is newest-first: row `r` shows snapshot
`idx = total - top_row - r - 1`, so the cursor's row is `cursor - top_row` and
it stays visible only while `top_row` lies in
`[cursor - (max_vis - 1), cursor]`. The second term supplies the lower bound,
but the `min` with `total - cursor - 1` can undercut it: with `total = 20`,
`max_vis = 11`, `cursor = 15` the clamp yields `min(4, 5) = 4`, putting the
cursor in row 11 while only rows 0..10 are drawn - the selection highlight
vanishes for the oldest entries (at `cursor = total - 1` the first term is 0,
so nothing is highlighted at all), while A still acts on the invisible
selection.

Fix: `top_row = cursor.saturating_sub(max_vis - 1).min(total.saturating_sub(max_vis))`.

### C313 - The double-baton sheet indexes an empty row slice and panics (H)

`platforms/3ds/src/game/baton.rs:596-603` (`render_double_rows`):

```rust
for row in 0..3 {
    ...
    let row_tiles = &picker.tiles()[row * 3..(row * 3 + 3).min(picker.tiles().len())];
    let first = &row_tiles[0];
```

On the Double tab `picker.tiles()` is the padded pair-major list, and `build`
pushes exactly three entries per pair (`:254-256`), so its length is
`3 x pairs` - a stage with one or two members yields 3 or 6 entries. The loop
always runs three rows, so for the missing row(s) the range is empty
(`&tiles[6..6]`) and `row_tiles[0]` panics with index out of bounds. The Double
tab is the default whenever any pair exists (`:265-268`), so opening the baton
picker with fewer than three stage members crashes.

Fix: `let Some(first) = row_tiles.first() else { continue };` and skip the row.

### C314 - The size-class report's share column divides allocation counts by the total call count (L)

`engine/src/timer.rs:557-583` (`write_full_report`, `alloc_tracker` builds):

```rust
let global: u64 = rows.iter().map(|r| r.2).sum();   // r.2 is CALLS
let mut gsum = [0u64; 14];
for r in rows.iter() {
    for i in 0..14 { gsum[i] += r.1[i]; }            // r.1 is ALLOC COUNTS
}
...
writeln!(out, "{:>7}  {:>9}  {:>6.1}%  {}", gsum[i], bucket_bytes(i),
    gsum[i] as f64 / global.max(1) as f64 * 100.0, bucket_label(i))
```

`gsum[i]` counts allocations in size class `i`, while `global` sums the CALL
counts of the same rows - different units. The printed share is therefore not
a share of allocations (it can exceed 100% whenever a path allocates more than
once per call), and the per-path table right below divides by the actual
allocation sum, so the two sections disagree.

Fix: build `gsum` first and use `let global: u64 = gsum.iter().sum();`.

### C315 - A folded live check's row is joined to a later check's snapshot (L)

`engine/src/bin/live_calibrate.rs:585-708` (`resolve`): a pending row is kept
while NEITHER seat has gained a snapshot since the prediction (`:619-622`),
and each seat is then joined to its first snapshot after the boundary
(`snapshot_at`, `:161-170`). A seat that folds writes no snapshot - the file
states that at `:151-160`. So a check where both seats folded stays pending,
and once either seat performs in a LATER round, the old row is joined to that
later check's snapshot: `passed` / `score` / supply come from a different
check, while `placed` is the success-zone diff since the original boundary
(captured in `Pending::z_me`/`z_them`). That is the same stale-verdict artifact
the base+nth join was introduced to remove, one round later.

Reachability: a round in which both seats fold, followed by a round where at
least one seat performs.

Fix: at a live-set boundary, resolve a row with no new snapshot as "no
performance" (passed=false) instead of keeping it - the boundary proves the
check is over, so no future snapshot can belong to it.

### C316 - The `snes` feature cannot compile: `get_ability` reads `OFFSET_DELTAS` outside its cfg (M)

`engine/src/ability/vm.rs:1-8`:

```rust
#[cfg(not(feature = "snes"))]
use super::abilities_gen::{NUM_ABILITIES, OFFSET_DTELTAS, STRINGS_OFFSETS, get_string};
...
#[cfg(feature = "snes")]
use super::abilities_gen::{ABILITY_LOCS, NUM_ABILITIES, STRINGS_OFFSETS, bytecode_slice, get_string};
```

but `get_ability` (no cfg of its own, `:273`) reads it unconditionally:

```rust
if idx >= OFFSET_DELTAS.len() {          // :291
    return Err(DecodeError::IndexOutOfRange {
        idx,
        max: OFFSET_DELTAS.len(),        // :294
    });
}
```

Every other `OFFSET_DELTAS` use is inside a `#[cfg(not(feature = "snes"))]`
item (`:136-139` counter, `:173-189` prefix table, `:297-325` decode block), so
this is the one ungated reference. Under `snes` the name is not in scope, so
the crate fails to compile with E0425 - and `platforms/snes/Cargo.toml`
builds the engine with exactly `default-features = false, features = ["snes"]`.
No CI workflow references snes, which is why it went unnoticed.

Fix: gate the bounds check with `#[cfg(not(feature = "snes"))]` (the snes arm
bounds-checks through `ABILITY_LOCS`), or move it into the non-snes block.

### C317 - A candidate can hold more lives than `max_slots`; `spare` underflows (M)

`engine/src/bot/v8_live.rs:1169` (`enumerate_candidates`):

```rust
let max_slots = usize::from(3u8.saturating_sub(p.live_card_set_limit_reduction));  // :915
...
if chosen.len() > width_cap { continue; }                                          // :1132
let spare = max_slots - chosen.len();                                              // :1169
```

`max_slots` can be 1 (`restriction.rs:279` accumulates the reduction with
`+= count`), but nothing keeps `width_cap <= max_slots`:

- the late-band rule (`:1048-1053`, on by default: `late_band_turn()` returns
  `Some(5)` when the env var is unset) sets the mask cap to
  `max(...).max(2)`, and on a contested check with a band-crossing pair
  (`:1122-1131`) sets `width_cap = 2`;
- `cfg.wide` (v11) sets `base_lives = 2` directly (`:947`), and the
  `1..=max_slots` clamp at `:948-952` only applies to the ENV override.

With `max_slots == 1` and a pair, `1 - 2` panics in a debug build
(`attempt to subtract with overflow`, which is how the test suite builds) and
wraps to `usize::MAX` in release: `worth_burning.iter().take(spare)` then takes
every junk card, `filter_value` charges credits for slots that do not exist,
and `desired` in `choose_live_set_v8_inner` (`:1853-1854`) carries more cards
than the zone allows into `emit_live_set`.

Reachability: a live-set-limit reduction of 2 (any cumulative reduction card),
two lives in hand, and a contested turn-5+ check where the pair out-scores the
opponent - or the v11 `wide` bot at reduction 2.

Fix: clamp the chosen width to `max_slots` before the subtraction
(`let chosen = &chosen[..chosen.len().min(max_slots)]`, or `width_cap =
width_cap.min(max_slots)` after the late-band block).

### C318 - `decode_qr_binary` overflows on a QR payload whose first byte is 0 (L)

`platforms/3ds/src/ui/card_atlas.rs:104-107`:

```rust
let count = (data[0] as usize).wrapping_sub(1);
if count == 0 || data.len() < 1 + count * 3 {
    return None;
}
```

The format is `[count+1]` per entry of three bytes, so a first byte of 0 is
malformed - and `wrapping_sub(1)` turns it into `usize::MAX`, not 0, so the
`count == 0` guard does not catch it. The very next expression computes
`count * 3` before any length check: in a debug build that is an arithmetic
overflow panic (`attempt to multiply with overflow`); in release it wraps to
`usize::MAX - 2`, `1 + ...` wraps again, the length check passes, and the
per-entry `sorted_indices.get(idx)?` rejects the payload - so only the debug
profile crashes.

Reachability: the data comes from the QR camera scanner
(`platforms/3ds/src/setup.rs:1206`), i.e. arbitrary scanned bytes; a misread or
an unrelated QR can start with 0.

Fix: `let Some(count) = (data[0] as usize).checked_sub(1) else { return None };`
then `data.len() < 1 + count.saturating_mul(3)`.

### C319 - `test_ai_vs_ai` computes its iteration cap in `u8`, overflowing for `max_turns >= 7` (L)

`engine/src/game/game_setup.rs:744-745`:

```rust
let max_iter = (max_turns * 40) as usize;
while gs.game_result == GameResult::Ongoing && turns < max_turns * 2 && count < max_iter {
```

`max_turns` is a `u8` and both products are evaluated as `u8`: `max_turns * 40`
overflows once `max_turns >= 7` (debug builds panic with `attempt to multiply
with overflow`; release wraps, e.g. 10 -> 144 instead of 400), and
`max_turns * 2` overflows at 128. The `as usize` comes too late to widen it.

Reachability: both current callers pass 5 (`platforms/3ds/src/setup.rs:141`,
`platforms/psp/src/bin/rabuka_psp.rs:237`), so latent - but a caller asking for
a longer test game is the obvious next use.

Fix: `(usize::from(max_turns) * 40)` and `usize::from(max_turns) * 2`.

### C320 - A `same_group_name` hand cost accepts cards from different groups (M)

`engine/src/ability/cost/handlers.rs:879-905`
(`hand_cost_matching_indices`):

```rust
let indices: Vec<usize> = if is_same_group_name {
    let mut group_counts: HashMap<&str, Vec<usize>> = HashMap::default();
    ...
    for members in group_counts.values() {
        if members.len() >= needed { indices.extend(members); }
    }
    indices.sort_unstable();
    indices
```

The prompt then receives this UNION as `filtered_indices`
(`:1104-1108`: `filtered = Some(matching_indices.clone())` when
`is_same_group_name`) and the `Choice` carries only `group_names_any`
(`:1132-1135`) - never `group_reference`. The answer path maps ordinals
through the filter (`ability/choice/select_card.rs:316`) and executes the move
(`:541-553`, `:618-630`) without any cross-card check; `git grep
same_group_name engine/src/ability/choice` finds no consumer. So with two
qualifying groups in hand, selecting one card from each is accepted although
the cost prints 「同じグループを持つカード2枚」.

Measured: one corpus cost node has this shape (probe over
`cards/abilities.json`: `move_cards` cost, `group_reference:
same_group_name`, `count: 2`, 「手札の同じグループを持つカード2枚を控え室に置いて
もよい」), so it is live, not latent.

Fix: after the answer, verify the selected cards share one group (or offer
the groups first and re-prompt with the chosen group's remaining members).

### C321 - `useful_blades` caps the fill before multiplying by the blade count, so a deficit is filled several times (M)

`engine/src/bot/strategy_v7.rs:1731-1737`:

```rust
expected += share * f64::from(fills).min(f64::from(needed));
...
// capped at the size of the deficit so we never credit blades for filling
// a requirement twice.
f64::from(blades) * expected.min(f64::from(needed).max(1.0))
```

The cap is applied to `expected` - the fill of ONE draw - and the blade count
multiplies afterwards, so the total can reach `blades x needed`. The stated
invariant ("never credit blades for filling a requirement twice") requires the
cap on the product: `(f64::from(blades) * expected).min(f64::from(needed))`.
With two blades and a one-colour deficit, the second blade is credited as if it
filled the same requirement again.

Reachability: live - `v7_main.rs:1205-1216` calls this with the blade delta of
every candidate action and adds `blade_arith * (useful - flat)` to the score, so
the over-credit directly rewards blade-granting abilities beyond what the
deficit can absorb.

Fix: `(f64::from(blades) * expected).min(f64::from(needed).max(1.0))`.

### C322 - `handle_use_ability` ignores the requested index when it resolves to a gained ability (L)

`engine/src/turn/actions/mod.rs:497-544`:

```rust
for (idx, ar) in card.abilities.iter().enumerate() {
    if requested_ability_index.is_some_and(|requested| requested != idx) { continue; }
    ...
}
if ability_to_activate.is_none() {
    ability_to_activate = Self::find_gained_activation(game_state, player, card_id);
}
```

The generation side offers every gained Activation ability with its own index
`GAINED_ABILITY_INDEX_BASE + gained_index` (`game/game_setup.rs:2891-2898`),
and those indices exceed every printed `idx`, so the printed loop skips them all
by construction - and `find_gained_activation` (`:395-430`) then returns the
FIRST gained activation whose use limit is not exhausted, never the requested
one. With two gained Activation abilities available on one card, asking for the
second activates the first (with the first's cost and effect).

The same fallback also runs when a REQUESTED printed ability exists but is
unactivatable right now (wrong position, unpayable mandatory cost): the request
is silently replaced by a gained ability instead of being refused.

Reachability: needs a card carrying two gained Activation abilities at once
(gained copies come from ability-copying effects; Q311 already documents two
distinct copies under 葉月恋). Latent until both are available together.

Fix: pass `requested_ability_index` into `find_gained_activation` and match
`GAINED_ABILITY_INDEX_BASE + i`, and skip the gained fallback when a printed
index was requested.

### C323 - `game_state_delta` reads the global frame history, so room games never report `executed_action` or a phase change (L)

`engine/src/game/web_server.rs:1582-1592` (`game_state_delta`):

```rust
let old_frame = if since > 0 && since < current_frame {
    let frames = lock_recover(&data.frame_history);
    frames.iter().find(|f| f.frame == since).cloned()
} else { None };
let phase_changed = old_frame.as_ref().map(|f| f.phase != format!(...)).unwrap_or(false);
let executed_action = old_frame.and_then(|f| f.action);
```

`current_frame` is resolved from the ROOM when an `X-Room-Id` header is
present (`:1544-1548`), and every room move is recorded in the room's own
`frame_history` (`Room::frame_history`, `:277`, pushed by `commit_room_move`
at `:873-878`). But the lookup above always reads the GLOBAL
`data.frame_history`, which rooms never write. In a room the frame numbers
therefore never match, so `executed_action` is always `None` and `phase` is
never included - the two fields the endpoint exists to deliver
(`docs/WEB_MULTIPLAYER_ARCHITECTURE.md:31,102` document the response as
`{"frame_id":43,"executed_action":{...}}`).

`debug_frames` / `debug_dump_frames` (`:2240-2273`) have the same room/global
mismatch, but they are debug-only.

Reachability: any client using the delta endpoint against a room; no tracked
JS consumer calls it today (grep over `web_ui`), so latent.

Fix: when `room_id_str` is present, search `room.frame_history` (as
`resolve_game_state_arc` does for the state itself).

### C324 - `check_keywords` returns early for PositionChange/FormationChange, skipping later keywords (L)

`engine/src/ability/resolver.rs:929-934`:

```rust
Keyword::PositionChange => {
    return gs.position_change_occurred_this_turn;
}
Keyword::FormationChange => {
    return gs.formation_change_occurred_this_turn;
}
```

Every other keyword arm gates with `if !cond { return false; }` and keeps
checking the rest, so the function is an AND over the list. These two return the
flag itself: when it is true, any keyword AFTER them is never evaluated (e.g.
`[PositionChange, Turn1]` on turn 2 with a position change resolves true although
`Turn1` does not hold). When the flag is false the answer is the same either way,
so the defect needs a true flag plus a later failing keyword.

Reachability: a multi-keyword ability whose parsed keyword list carries
PositionChange/FormationChange before another keyword (Center/LeftSide/RightSide,
Turn1/Turn2, LiveStart...). Latent until such a card exists.

Fix: `Keyword::PositionChange => { if !gs.position_change_occurred_this_turn { return false; } }`
(and the same for FormationChange).

### C325 - `Ability::triggerless_text` forgets the `【` when slicing, so the closing `】` stays (L, latent)

`engine/src/core/card/effect.rs:255-268`:

```rust
let ft = self.full_text.trim_start();
if let Some(rest) = ft.strip_prefix("【") {
    if let Some(idx) = rest.find('】') {
        return &ft[idx + '】'.len_utf8()..];
    }
}
```

`idx` is a byte offset into `rest`, i.e. it does not include the 3-byte `【`
that `ft` still has. The slice therefore starts 3 bytes early: for
`"【自】abc"`, `idx = 3` and `ft[3 + 3..]` is `"】abc"`, not `"abc"` (the correct
index into `ft` is `3 + idx + 3`, or simply `rest[idx + 3..]`).

Reachability: latent - a probe over `cards/abilities.json` shows all 1,143
unique abilities carry an explicit `triggerless_text`, so the derivation is
not used by the corpus. It is used by any ability built without that field
(tests, a future parser), and then every `contains`-based consumer sees a
text that still begins with the trigger's closing bracket.

Fix: `return &rest[idx + '】'.len_utf8()..];`

### C326 - A `location_condition`'s top-level `ability_filter` is dropped, so the card's gate matches any stage member (M)

The corpus node (probe over `cards/abilities.json`, the only location condition
carrying a filter) belongs to **PL!SP-pb2-046-L Butterfly Wing ab#1**:

```json
{"type": "location_condition", "ability_filter": "has_ability",
 "ability_filter_triggers": ["ライブ開始"], "location": "stage",
 "text": "自分のステージに{{live_start.png|ライブ開始}}能力を持つメンバーがいる場合"}
```

`Condition::Location` has no `ability_filter` field of its own
(`core/card/condition.rs:777-785`: `common`, `unit`, `group_reference`,
`heart_type`, `state`, `sub_checks`), so the key is lost on both paths:

- serde: `ConditionCommon` does not define it and the enum does not deny
  unknown fields, so the flattened decode silently ignores it;
- bytecode: the decoder reads it into the shared accumulator
  (`condition_decoder_gen.rs:136`), but `build_location` (`:327-405`) copies
  only `l.ability_filter_triggers` into the common and `l.sub_checks` into the
  variant - `l.ability_filter` is never placed anywhere (`Movement` and
  `AbilityFilter` do consume it, the Location builder does not).

The triggers alone do not rescue it: `check_ability_filter`
(`ability/condition/location.rs:283-286`) returns `true` immediately when
`get_ability_filter()` is `None`, and the triggers are only read inside the
filter arms (`:295-341`). `Condition::get_ability_filter` also has no
`sub_checks` fallback, unlike every mirrored field
(`get_activation_position`, `get_group_reference`, `get_unit`, ...).

Effect: the condition passes whenever ANY member is on the stage, not only one
with a ライブ開始 ability - a live card's gate is unconditionally true on a
non-empty stage.

Fix: carry the field (e.g. read `ability_filter` from `sub_checks` in the
getter, and have the Location builder fold the top-level value into
`sub_checks`), or make the decoder/parser emit it inside `sub_checks`.

### C327 - The live-set move review grades an unranked portfolio against the worst ranked score (L)

`engine/src/bot/solver/analyze.rs:592` (`grade_move`, LiveCardSet branch):

```rust
let mut played_score = ranked.last().map(|x| x.total).unwrap_or(best_score);
for (r, p) in ranked.iter().enumerate() { ... if matches { played_rank = Some(r+1); played_score = p.total; break; } }
let delta = (played_score - best_score).min(0.0);
```

When the played portfolio is not in `ranked`, `played_rank` stays `None` and
`played_score` is the WORST ranked score - a number that was never computed
for this move. `grade_from_delta(None, delta)` then turns it into
Mistake/Blunder by magnitude. The ranked list is not exhaustive: it enumerates
fold + every distinct 1-live + at most 6 pairs and never any triple
(`live_game.rs::ranked_live_portfolios`), so a legal 3-live set - or any pair
past the cap - is always graded against the worst line.

The Main branch of the same function documents this exact trap and avoids it:
"the root ranking is not exhaustive (`narrow_dag_roots` truncates), so an
unranked legal move is reported as ungraded instead" (`:493-498`), setting
`ungraded = true` and `delta = 0.0`. The LiveSet branch never got that fix.

Reachability: any reviewed game where a player confirms a 3-live set (needs a
multi-live synergy gate) or a pair outside the top-6 cap.

Fix: mirror the Main branch - when `played_rank` is `None`, report "Ungraded"
with a zero delta instead of borrowing `ranked.last()`.

### C328 - `ppo_learn` reads `PPO_ENTCOEF` and never applies an entropy gradient (L)

`engine/src/bin/ppo_learn.rs:313`:

```rust
let _ent_coef: f32 = env_f32("PPO_ENTCOEF", 0.01);
```

The module documents the entropy bonus as part of the objective
(`L_total = L_policy - c_v * L_value + c_e * H(pi)`, `:22`) and argues it matters
more than usual here because the cloned policy collapsed onto "never pass"
(`:37-39`). The comment at `:461-463` even says the entropy backward is
"applied per batch rather than per step" - but no such code exists:
`apply_policy_grad` (`:483-588`) contains only the policy and pointer-head
gradients, `apply_value_grad` only the critic's, and the entropy is merely
accumulated for the printed metric (`ent_sum`). The coefficient is bound with a
leading underscore and discarded.

Consequence: `PPO_ENTCOEF` is a knob that does nothing, so any run that raised
it to keep the policy from collapsing measured no change - the exact
"knob not connected to the decision" signature the same file warns about for
per-chunk advantage normalisation.

Fix: add `+ c_e * dH/dz` to the logit gradient in `apply_policy_grad`
(`dH/dz_i = -p_i * (ln p_i + H)`), or delete the documented term and the env
knob so the tool does not claim an objective it does not optimise.

### C329 - `turn_tree --matrix` builds each row against its own reply list, then solves it as one matrix (L)

`engine/src/bin/turn_tree.rs:1633-1679` (`build_matrix`):

```rust
for (i, ours) in our_plays.iter().enumerate() {
    ...
    let their_idx = ranked(&after, &their_actions, 1 - me, k, brain);
    let replies: Vec<Action> = their_idx.iter().map(|&j| their_actions[j].clone()).collect();
    if i == 0 { their_plays = replies.clone(); }
    let row: Vec<f32> = replies.iter().map(|theirs| { ...resolve_vs(...).value_end }).collect();
    payoff.push(row);
}
let width = payoff.iter().map(|r| r.len()).max().unwrap_or(0);
for row in &mut payoff { row.resize(width, 0.0); }
```

A matrix game needs ONE opponent strategy set shared by every row, but each
row is built against a different list: `ranked` orders the replies by the
network's logits *in that row's post-play state*, so column `j` of row 0 and
column `j` of row 1 are generally different opponent actions. The solver
(`regret_matching`, `:1679`) then treats the columns as if they were one set,
and `worst`/`expected`/`game_value` are read off that mixed matrix. Rows that
come out shorter (fewer distinct replies, or an illegal play pushing
`vec![0.0; 1]` at `:1639`) are padded with `0.0` payoffs, which the minimax
prices as a real, middling outcome rather than an unavailable one.

Reachability: every `--matrix` run - the per-row reply sets differ as soon as
two plays leave positions with different opponent action lists or ordering.

Fix: fix the opponent's pure-strategy set once (from the position after the
opening move, or the union of all rows' replies), evaluate every row against
that same list, and exclude illegal rows instead of zero-padding them.

### C330 - The HTML report still describes the removed v7/v8 policy (L)

`engine/src/bin/turn_tree.rs:1345-1357` (the HTML note) says:

```text
Each row is the play, then <b>v7's own Main argmax</b> for the rest of the phase, then the live
set <b>v8's solver</b> would commit, then the turn resolved.
```

The module header records that v7 and v8 were removed from this binary on
2026-11-19 (`:16-21`) and that every decision is now `PolicyNet`'s argmax, and
the TEXT report's note was updated accordingly (`:1087` "the network finishes
the Main phase", `:1173` "Nothing in this table comes from v7 or v8"). The HTML
note was not, so the HTML output tells the reader the opposite of what the tool
does and of what the text output says.

Fix: reuse the text report's note in the HTML template.

### C331 - `value_train` labels every sampled state with one seat's outcome (M)

`engine/src/bin/value_train.rs:148-149` and `:173-186`:

```rust
if version >= 3 { skip_bytes(&mut r, 1); }   // seat
...
if done && reward.abs() > 0.9 && outcome == 0.0 { outcome = reward.signum(); }
...
let target = outcome;
out.extend(kept.into_iter().map(|state| Sample { state, target }));
```

`ppo_collect` records BOTH seats in one trajectory and signs each step's reward
by its own seat (stated in `ppo_learn.rs:27-29`), and each step's
`state_flat` is the observation encoded from the acting seat. The loader
skips the seat byte and keeps the FIRST decisive terminal reward, then gives
that one signed target to every reservoir-sampled state of the game - half of
which were encoded for the other seat. Those samples train the value head to
predict the opponent's outcome from their own perspective, i.e. the wrong sign.

`Sample.target`'s own comment says "the raw terminal outcome from this seat's
view" (`:52`), which the code does not implement.

Reachability: any both-seat corpus (the normal `ppo_collect` output).

Fix: keep each step's seat byte and sign its target by that seat (record the
terminal reward per seat, not the first one seen), or sample states from one
seat only.

### C332 - The `VF_RESIDUAL` arm's parameters are never trained, and the trunk gradient ignores the residual (L)

`engine/src/bin/value_train.rs`: `trunk` computes the residual branch in the
forward pass (`:202-218`, `if net.w2_state.len() == hidden * hidden { ... h[i] += h2[i]; }`), but the training code never differentiates or updates it:

- `Adam::new(net.w1_state.len(), net.w_value.len(), hidden)` (`:419`) has no
  moments for `w2_state`/`b2`, and `Adam::step` (`:266-277`) updates only
  `w1_state`, `w_value`, `b1`, `b_value`;
- the backward pass (`:443-451`) masks on `h[j] > 0.0` - the POST-residual
  activation - and adds no path through `w2_state`, so the first ReLU's
  gradient is also wrong whenever the residual changed its sign;
- `h_pre_resid` is computed and then discarded (`let _ = &mut h_pre_resid;`).

So with `VF_RESIDUAL=1` the residual weights keep their random Xavier init
forever, while the trunk gradient is computed for a network without the
residual. The file's own comment (`:202-204`) states the requirement this
violates: "The trainer must compute the same forward pass as inference or the
gradients are for a different function."

Fix: add the residual parameters to `Adam`/`Grad` and backprop through the
branch (`dh_pre += dh_post * relu'(pre2) * W2`), or drop the arm.

### C333 - `bot_replay` seeds the engine RNG AFTER dealing, so `--seed` does not change the deal (L)

`engine/src/bin/bot_replay.rs:357-359`:

```rust
let mut gs = rabuka_engine::bin_common::deal_default_game(&db, &t1, &t2);
rabuka_engine::rng::seed(options.seed as u32);
let mut rng = Lcg::new(options.seed ^ 0x9E37_79B9_7F4A_7C15);
```

`deal_default_game` shuffles both decks through the engine RNG
(`bin_common.rs`: `d1.shuffle_main_deck(); ...`), and that RNG starts at a fixed
`0` (`rng.rs:81-82`: `static STATE: RefCell<u32> = const { RefCell::new(0) };`).
Seeding after the deal therefore leaves the deal identical for EVERY `--seed`
- only the later decisions vary - contradicting the tool's own help
("--seed N deterministic deal+decisions (default 11)", `:32`) and the pattern
every other bin uses (`turn_tree.rs:2168-2171` seeds before
`deal_default_game`).

Fix: move the `rng::seed` call above the deal.

### C334 - The checked-in WASM bundle is stale: `get_state_delta` still requires an `i64`, but the worker calls it with none (M)

`platforms/wasm/src/game_api.rs:187`:

```rust
pub fn get_state_delta(&self) -> JsValue {
```

but the checked-in generated bundle still has the old one-argument signature:

- `web_ui/public/wasm/rabuka_wasm.js:73-75`:
  `get_state_delta(_since_frame) { const ret = wasm.wasmgameengine_get_state_delta(this.__wbg_ptr, _since_frame); ... }`
- `web_ui/public/wasm/rabuka_wasm.d.ts:12`: `get_state_delta(_since_frame: bigint): any;`
- `web_ui/public/wasm/rabuka_wasm_bg.wasm.d.ts:14`:
  `(a: number, b: bigint) => any`

The worker was written against the NEW Rust API and calls it with no argument
(`web_ui/src/workers/gameWorker.js:81`: `engine.get_state_delta()`), while the
service still sends the request (`web_ui/js/services/WasmGameService.js:227`).
Against the checked-in wasm, the `i64` parameter receives `undefined`, and the
WebAssembly JS API throws `TypeError` on `ToBigInt(undefined)` - the worker's
catch turns that into an ERROR message, so the WASM delta path never returns a
delta.

The bundle is therefore a build from before the signature change, and the
`.js`/`.d.ts`/`.wasm` triple is internally consistent with itself but not with
the Rust source it is supposed to be generated from.

Fix: rebuild the wasm bundle from the current source (regenerating glue and
`.d.ts`), or restore the parameter in `game_api.rs` until it is rebuilt.

### C335 - `play_game` byte-slices Japanese card names and panics (M)

`engine/src/bin/play_game.rs:121`, `:157`, `:189`:

```rust
format!("{}[c{}b{}]", &c.name[..c.name.len().min(8)], cost, blade)
```

`c.name` is UTF-8 and the card names are Japanese (3 bytes per character), so
`len().min(8)` is a BYTE index. For any name of three or more Japanese
characters (byte 8 falls inside the third character: boundaries are 0/3/6/9),
the slice panics with "byte index 8 is not a char boundary". `print_board`
runs on every step for the hand, stage and live zone, so the binary aborts on
the first real board it prints.

Fix: truncate on characters (`c.name.chars().take(8).collect::<String>()`) as
`human_vs_v7.rs::short` and the other display helpers already do.

### C336 - The empty-deck-list fallback in `harness` and `rabuka_3ds` is the thing that panics (L)

`engine/src/bin/harness.rs:37-42` and `engine/src/bin/rabuka_3ds.rs:33-38`:

```rust
let deck1 = deck_lists.first().cloned().unwrap_or_else(|| deck_lists[0].clone());
```

`unwrap_or_else` runs exactly when `first()` is `None` - i.e. when
`deck_lists` is empty - and the closure then indexes `deck_lists[0]`, which
panics. The fallback can never succeed; with an empty decks directory (or an
empty `parse_all_decks` result) both binaries panic instead of reporting that
no deck exists.

Fix: handle the empty case explicitly (print the same "Failed to load decks"
style message and return), or use a single `deck_lists.first().cloned()` with a
`None` branch.

### C337 - `curve_prob`'s mulligan keeps the most expensive cards, the opposite of its documented rule (L)

`engine/src/bin/curve_prob.rs:197-201` documents the model as "v7's default
rule keeps at most 3 lives and dumps the most expensive members", and `:214`
says "Keep the cheapest 2 (the curve floor)". The code (`:211-216`) sorts the
opening hand DESCENDING by cost and truncates:

```rust
hand.sort_by(|a, b| b.cost.cmp(&a.cost));
let mut keep: Vec<Card> = hand.clone();
let keep_n = keep.len().saturating_sub(3);
keep.truncate(keep_n.max(2));
```

`saturating_sub(3)` on a 5-card hand gives 2, and `truncate(2)` keeps the FIRST
two of a descending list - the two MOST expensive cards. The cheapest are the
ones discarded, exactly inverted from both comments. (The `keep_4` policy the
block also describes is not implemented at all.)

Fix: sort ascending (or truncate from the other end) if the intended rule is
"keep the cheapest", and state the policy actually implemented.

### C338 - `ActionSync::from_bytes` panics on a truncated packet instead of returning `None` (L)

`platforms/3ds/src/uds.rs:257-296`:

```rust
pub fn from_bytes(data: &[u8]) -> Option<Self> {
    if data.len() < 2 || data[0] != MSG_SYNC_ACTION { return None; }
    let player_id = data[1];
    let mut off = 2;
    let action_tag = u16::from_le_bytes(data[off..off + 2].try_into().ok()?);   // :263
    off += 2;
    let has_card_id = data[off];                                              // :265
    ...
    let idx_len = data[off] as usize;                                         // :274
    ...
    let stage_area = data[off];                                               // :281
    let use_baton_touch = match data[off] { ... };                            // :283
    let has_abi = data[off];                                                  // :289
    ...
    let action_seq = if data.len() >= off + 4 { ... } else { 0 };              // :296 (guarded)
```

Only the final field is length-guarded; every earlier field is indexed directly. A
2-3 byte payload (or any packet cut before the optional fields) panics with an
index-out-of-bounds instead of returning `None`, even though the function's
whole contract is "malformed packet -> `None`" - and UDS is documented here as
an unreliable transport whose packets are decoded by the peer.

Fix: check `data.len()` before each read (or parse with a bounds-checked cursor),
mirroring the `take_into().ok()?` style already used for the multi-byte fields.

### C339 - The choice grid's page indicator can print a page number past the total (L)

`platforms/3ds/src/game/render.rs:1269-1291` (`render_image_choice_grid`):

```rust
let total_p = (n_cards + pp - 1) / pp;
let cards_before = display_order[..pos].iter().filter(|&&fi| !is_text_only(&acts_cache[fi])).count();
let pg = cards_before / pp + 1;
if total_p > 1 { ... format!("{}/{}", pg, total_p) ... }
```

The grid's own page anchor (`:995-1011`) walks forward to the first card of the
page and, for a cursor sitting on a text-only option (the "skip" row), stops at
the page containing the LAST card before it. The indicator instead counts the
cards before the cursor and rounds up. The two disagree exactly when
`cards_before` is a non-zero multiple of `pp`: the grid shows the previous
card page while `pg` names the next one - and when `cards_before == n_cards`
(the cursor on a trailing text option) `pg` is `total_p + 1`, so the screen
prints e.g. `3/2`.

Reachability: a choice with `pp`-many (5 with an ability queued, else 10) card
options plus a trailing text option (skip), cursor on the text option - e.g.
20 selectable cards + skip shows `3/2` while the grid is still on page 2.

Fix: derive the indicator from the same anchor the grid uses (or clamp:
`pg.min(total_p)`), and treat a text option as belonging to the page it is
drawn on.

### C340 - A stage tap right of the third slot underflows `2 - raw` on the opponent's section (L)

`platforms/3ds/src/game/input.rs:873`, `:889`, `:926`:

```rust
let raw = ((tx as f32 - 2.0) / (st_slot_w + 2.0)) as usize;
let idx = if y0 != p1y0 { 2 - raw } else { raw };
```

Only the Y coordinate is bounded before this (the stage branch is entered for
any `tx`), so `raw` is unconstrained. Measured from the shim's own geometry
(`ctru_shim.c:1119-1125` `zone_heights`, `:1154-1155` `st_slot_w = stage_h - 4`):
split view has `st_slot_w = 34.85`, so the three slots end at x = 112.55 while
the stage row continues to x = 318 (the utility zone); a tap there on the
opponent's section gives e.g. `raw = 3` and evaluates `2 - 3`. Debug builds
panic (`attempt to subtract with overflow`); release wraps to `usize::MAX` and
the following `idx < 3` guard rejects it. Single view: slots end at 244.85, same
situation.

Reachability: split view (the default, `ctru_shim.c:98`), tap on the
opponent's half of the stage row beyond the third slot - i.e. on the
waitroom/success area it visually contains.

Fix: `let idx = if y0 != p1y0 { 2usize.saturating_sub(raw) } else { raw };`
and reject `raw >= 3` before using it.

### C341 - In opponent view every board tap resolves against the player's empty section (L)

`platforms/3ds/src/game/input.rs:822-828`, `:852-856`, `:862-866`:

The tapped section is chosen by matching `ty` against the p1/p2 rects, but for
view 1 ("opponent", `ctru_shim.c:468`: `0=player, 1=opponent, 2=both`) the Rust
side sets `p1h = 0` and `p2h = 240`, both at y = 0 - so the p2 branch yields
`(y0, h) = (0, 240)` and `y0 == p1y0` is true. Everything downstream then uses
the P1 geometry and the local player's zones:

```rust
let (stage_y, stage_h, st_slot_w) = if y0 == p1y0 { (p1_stage_y, ..) } else { (p2_stage_y, ..) };
let pb = if y0 == p1y0 { pref(&gs, my_player_idx) } else { pref(&gs, 1 - my_player_idx) };
```

P1's section rect was set with height 0 (`:831-838`), and the zone getters read
that rect (`ctru_shim.c:862-900`), so `zone_heights(0)` produces negative zone
heights and no tap can fall inside any zone. In opponent view, tapping a card -
stage, hand or utility - does nothing, while the same tap works in the other two
views.

Reachability: SELECT cycles the board view (`input.rs:365-370`), so view 1 is
one press away.

Fix: keep which branch matched (e.g. `let (y0, h, is_p2) = ...`) and branch on
`is_p2` instead of comparing `y0` to `p1y0`.

### C342 - PC multiplayer deadlocks after connecting: each handler has its own `static mut PC_MP` (M)

`platforms/3ds/src/setup.rs` declares the connection state three times, inside
three different functions:

- `multiplayer_pc_host_wait` (`:1716`)
- `multiplayer_pc_client_connect` (`:1803`)
- `multiplayer_pc_sync_deck` (`:2584`)

Each `static` inside a function body is a distinct item, so the `PcMultiplayer`
created and connected in one handler is invisible to the others. Flow for the
client: `multiplayer_pc_client_connect` builds its `PC_MP`, `init_client`
succeeds (`:1831-1833`) and the phase becomes
`MultiplayerPcSyncDeck(p1_idx, 0, false)`. `multiplayer_pc_sync_deck`'s client
branch (`:2630-2646`) then checks ITS OWN `PC_MP`, which nothing ever assigns,
so it always takes the `else` and returns the same phase:

```rust
if let Some(ref mut mp) = PC_MP {   // always None here
    ...
} else {
    Step::Setup(..., SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, false), false)
}
```

The client hangs forever on "Receiving deck data..." - the branch handles no
keys at all, so even B does nothing. The host branch (`:2586-2620`) reads the
same never-initialised static. (`PcMultiplayer` owns its transport instance -
`pc_transport.rs:6-14` - so there is no global socket that would make the
duplicated statics alias.)

Fix: one shared static (module-level) or carry the `PcMultiplayer` through the
`SetupPhase`.

### C343 - `setup.rs` byte-slices UTF-8 card names and scanned QR text (M)

Three sites slice by BYTE length `len()`:

- `:127` `&c.name[..nl.min(20)]` - card name in the on-device test report.
- `:1218` `&text[..text.len().min(40)]` - the QR payload in a debug line
  (`dprintln!` is unconditional: `steps.rs:19-25` formats and prints in every
  build).
- `:1397` `&scanned_text[..40]` - the preview on the QR-not-a-deck screen.

Both QR strings come from `String::from_utf8_lossy` over arbitrary scanned
bytes (`:1197`), and Japanese text is 3 bytes per character: any payload whose
byte 40 (or 20) falls inside a character panics with "byte index N is not a
char boundary". The not-a-deck preview is the worst: scanning any non-deck QR
with multibyte text longer than 40 bytes crashes the console.

Fix: truncate on characters (`s.chars().take(40).collect::<String>()`).

### C344 - The deck preview's close returns to the wrong deck (L)

`pick_deck` opens the preview with a fresh grid offset and no deck index
(`:438-459`: `SetupPhase::DeckViewer(card_ids, 0, 0, ...)`), but
`deck_viewer`'s close handler reconstructs the cursor from the CARD offset
(`:1477-1482`):

```rust
GridAction::CloseGrid => Step::Setup(..., SetupPhase::PickDeck(offset / 10, vs_ai, is_multiplayer), true),
```

`offset` is a card index in the previewed deck's grid (10 cards per page), not
a deck index. Previewing deck 5 and pressing B returns to deck 0; scrolling the
preview two pages and closing jumps to deck 2. Same for the Local-MP
`multiplayer_deck` preview. Fix: store the deck index in the phase.

FIXED in the working tree (2026-12-19): `deck_idx` is now threaded through
`deck_viewer` and `CloseGrid` returns `PickDeck(deck_idx, …)`
(`platforms/3ds/src/setup.rs:1500`) - no `offset / 10` remains.

### C345 - A client-supplied deck index is used unchecked on the host (L)

`multiplayer_host_wait` reads the client's hello packet and uses its second byte
directly as a deck index (`:2087-2093`):

```rust
let p2_idx = if n >= 2 { hello[1] as usize } else { 0 };
Step::Setup(..., SetupPhase::MultiplayerSyncDeck(p1_idx, p2_idx, true), true)
```

`multiplayer_sync_deck` then indexes the host's own deck list with it
(`:2334`: `DeckParser::deck_list_to_card_numbers(&decks[p2_idx])`, and again in
the `p1_idx == p2_idx` comparison). The two consoles have independent deck
lists, so a client with more decks than the host crashes the host with an
index-out-of-bounds panic. Fix: validate `p2_idx < decks.len()` (fall back to
`p1_idx` or clamp) before entering the phase.

### C346 - The GBA deck-name editor mixes byte lengths with character indices and panics on Japanese names (M)

`platforms/gba/src/deck_builder.rs`: `name_cursor` is a CHARACTER index (it
indexes the `chars()` vector at `:626-627`), but every bound and offset it is
compared against is a BYTE length:

- `:605` / `:625`: `self.name_cursor < self.deck_name.len()` - `len()` counts
  bytes, so with a multibyte name the cursor can advance past the character
  count (one Japanese char is 3 bytes).
- `:627`: `chars[self.name_cursor] = NAME_CHARSET[...]` - index out of bounds on
  Up/Down once the cursor exceeds the character count.
- `:641`: `self.deck_name.remove(self.name_cursor)` - `String::remove` takes a
  BYTE index and panics when it is not a char boundary.
- `:805-808`: `cursor_pos = name_display.len() - (deck_name.len() -
  name_cursor)` mixes the same two spaces and then `name_display.insert(
  cursor_pos, '_')` panics when it lands inside a character.

Reachability: the charset includes hiragana/katakana (`NAME_CHARSET`,
`:194-197`). With one Japanese character in the name (`"い"`, cursor 0), one
Right press moves the cursor to 1 (`:605`: `1 < 3`), and the very next render
computes `cursor_pos` inside the character and panics; Up/Down or B then would
too.

Fix: keep the cursor in character space - index/rebuild a `Vec<char>` and
convert to a String once - never compare it with `String::len()`.

### C347 - The DS zone viewer draws its card grid only in English mode (M)

`platforms/ds/src/ui.rs:1196` (`show_zone_grid`):

```rust
if cards.is_empty() {
    self.println(self.tr("(empty)  A/B back", "(空) A/B:戻る"));
} else if self.is_jp() {
    self.println(&alloc::format!("{}枚 上下:ページ A/B:戻る", cards.len()));
} else {
    self.println(&alloc::format!("{} cards  UP/DN page  A/B back", cards.len()));
    for (i, &cid) in cards.iter().skip(page * PER_PAGE).take(PER_PAGE).enumerate() {   // :1219
        ... self.board.draw_grid_card / draw_card_box ...
    }
}
```

The per-card draw loop is nested inside the English `else`, so in Japanese
mode - the default language (`lang: platform_ui::Lang::Japanese`,
`DsUi::new`) - the viewer prints the title and a card count and draws NO
cards at all; `clear_screen` has just wiped the board, so the screen is text
only and Up/Down paging has nothing to page. English mode draws the grid
correctly.

Reachability: Start menu → any zone row, with the UI in Japanese (default).

Fix: move the draw loop after the language if/else.

### C348 - The double-baton sheet panics when there are fewer than three baton pairs (M)

`platforms/3ds/src/game/baton.rs:596-603` (`render_double_rows`):

```rust
for row in 0..3 {
    ...
    let row_tiles = &picker.tiles()[row * 3..(row * 3 + 3).min(picker.tiles().len())];
    let first = &row_tiles[0];
```

The Double tab's tile list is padded in groups of exactly three per baton
pair (`build`, `:238-258`: one tile per landing slot, missing landings filled
with placeholders), so its length is `3 * pairs`. With one pair the list has 3
entries and row 1 slices `3..3` - an empty slice - and `row_tiles[0]` panics
(index out of bounds); with two pairs row 2 does. The sheet opens on the Double
tab by default whenever any double-baton action exists (`:265-266`), so the
first double-baton play crashes the 3DS.

Fix: `let Some(first) = row_tiles.first() else { continue };` (and still draw
the row background if desired).

### C349 - The perf summary list repeats the oldest snapshot down the screen when there are fewer than 11 (L)

`platforms/3ds/src/game/overlays.rs:835-839`:

```rust
for row in 0..max_vis {                       // max_vis = 11
    let idx = total.saturating_sub(top_row + row + 1);
    if idx >= total { continue; }
```

`saturating_sub` clamps to 0 instead of going "past the end", so once
`top_row + row + 1 > total` every remaining row resolves to `idx = 0` - the
OLDEST snapshot - and the `idx >= total` guard never fires (idx is always
`<= total - 1`). With 5 snapshots the list draws snapshot 4 (newest) down to
snapshot 0 and then snapshot 0 another six times.

Reachability: every game with fewer than 11 performance snapshots - i.e. the
normal early game - Start menu → Performance → summary.

Fix: `if top_row + row >= total { continue; }` before computing `idx`.

### C350 - The game-log cursor can never point at a visible entry (L)

`platforms/3ds/src/game/overlays.rs`: the cursor is kept in the same index
space as `offset` (`:180-224`):

```rust
if *cursor >= *offset + max_vis || *cursor < *offset { *cursor = *offset; }
```

but the renderer compares it against ABSOLUTE entry indices (`:455-472`):

```rust
let end_idx = n.saturating_sub(offset);
let start_idx = end_idx.saturating_sub(max_vis);
for idx in (start_idx..end_idx).rev() {
    let is_cursor = idx == cursor;
```

The visible window is `[n - offset - max_vis, n - offset)`, while the cursor is
clamped into `[offset, offset + max_vis)`. For n = 100, offset = 0 the window is
88..100 and the cursor is 0; after Up (offset = 88) the cursor becomes 88 while
the window is 0..12. In both cases no visible row is highlighted - the gold
cursor colour is effectively dead, and only for n <= 12 does entry 0 (the
oldest) ever highlight.

Fix: keep the cursor as an absolute index inside the visible window
(`cursor = n.saturating_sub(offset + 1)` style), or compare it against the
window in the renderer.

### C351 - ImageLoader's caches never hit: their keys are fresh `String` objects on every call (L)

`web_ui/js/components/CardRenderer.js:273-281` returns
`new String(candidates[0] || '')` (the wrapper exists so `_fallbacks` can be
attached), and `ImageLoader` keys its caches on that object's identity:

```js
if (this.loadedImages.has(src)) { ... }              // :119
if (this.failedImages.has(src)) { ... }              // :127
img.onload = () => { this.loadedImages.add(src); ... } // :53-57
```

`Set`/`Map` compare objects by identity, and every `resolveCardImagePath` call
mints a NEW `String`, so a URL that loaded successfully last frame is a cache
miss this frame: the "already loaded" fast path and the retry backoff are both
dead across calls (they only work within one call chain, where the same object
is threaded through `_doLoad`). For an image that cannot load (a card with no
art file - the fallback machinery exists exactly because that happens), every
render starts a fresh retry chain: up to 5 scheduled retries
(200/500/1000/3000/10000 ms) per render, overlapping, for as long as the card
stays on screen. The happy path only wastes the work, since re-assigning the
same URL is a browser cache hit.

Reachability: every card render; the cache is never consulted successfully
after the first call.

Fix: key the caches on the primitive URL (`const key = String(src)`) and read
`_fallbacks` from `src` itself. The same identity check defeats the preloader
at `web_ui/js/ui_rendering.js:335` (`ImageLoader.loadedImages.has(src)` can never
be true for a freshly resolved `String`), so every render re-requests the
board's card images.

### C352 - The card inspector's Live check compares against a casing its own fallback never produces (L)

`web_ui/js/modals/DebugModal.js:770`, `:804` (`_renderCardInspector`):

```js
const cardType = card.card_type || (card.score !== undefined ? 'Live' : 'Member');
...
${renderScalarCell(cardType === 'live' ? 'score' : 'cost',
    (cardType === 'live' ? (card.score ?? 0) : (card.cost ?? 0)))}
```

When `card_type` is absent the fallback is `'Live'` (capital L), and the very
next comparison is against lowercase `'live'` - so the fallback can never match
its own consumer: a Live card without `card_type` is shown with a `cost` row
(0) instead of its `score`. The same comparison drives the name colour at
`:792`. (If the engine sends `card_type` as `'Live'` rather than `'live'`, the
row is wrong for every Live card.)

Fix: normalise once - `const cardType = String(card.card_type || (card.score !== undefined ? 'live' : 'member')).toLowerCase();`

### C353 - `platforms/psp/src/input.rs` has two stray closing braces, so the PSP crate cannot compile (H)

`platforms/psp/src/input.rs:48-54`:

```rust
    pub fn just_pressed(&self, btn: Button) -> bool {
        let mask = button_to_mask(btn);
        !self.prev.contains(mask) && self.curr.contains(mask)
    }
}
    }
}
```

The `impl Input` block already closes at `:52`; `:53-54` close nothing and
are a syntax error ("unexpected closing delimiter"). The module is gated by
`#[cfg(feature = "psp")]` in `lib.rs:5-8`, so host builds and the shared test
suite never compile it - which is why it went unnoticed. Building the PSP
target (`cargo build --features psp`, or the bin that uses it) fails
immediately.

Fix: delete lines 53-54.

### C354 - The PSP font path uses the 26.6 ascender as pixels, placing every glyph off-screen (M)

`platforms/psp/src/display.rs:252-253` (`draw_glyph_at`):

```rust
let px = x + char_info.bitmap_left as i32;
let py = y + (char_info.bitmap_top as i32 - char_info.sfp26_ascender as i32);
```

`SceFontCharInfo` documents its `sfp26_*` fields as "Glyph metrics (in 26.6
signed fixed-point)" (`vendored/psp/src/sys/font.rs:124-133`), and this same
function shifts the advance (`sfp26_advance_h >> 6` at `:248` and `:275`) but
not the ascender. With a 16px font the ascender is ~13*64 = 832, so `py`
becomes `y - ~820`: every glyph row fails the `dst_y < 0` clip and nothing is
drawn whenever `sceFontOpen*` succeeds (the normal CFW case, which also turns
`use_bitmap` off). The bitmap fallback is unaffected.

Fix: `char_info.sfp26_ascender >> 6`.

### C355 - The log viewer fetches `/data/metadata.json`, which does not exist, so its annotations are always inert (L)

`web_ui/js/modals/LogViewerModal.js:22-46` (`loadMetadata`):

```js
const res = await fetch('/data/metadata.json');
if (!res.ok) return;
```

No `metadata.json` exists anywhere in the repository (`git ls-files` finds
none) and nothing writes one - this fetch is the only reference to the name in
the whole tree. `_metadata`/`_revMaps` therefore stay `null`, and every consumer
is dead: the trigger-name lookup (`:451`), the opcode-name lookup (`:538-549`)
and `annotateEnums` (`:643-671`) all short-circuit. The path is also absolute,
so it would miss a GitHub-Pages sub-path even if the file existed.

Fix: ship the file at a base-relative path (or generate it from
`web_ui/js/generated_constants.js`, which already carries the enums), or drop
the annotation feature.

### C356 - Toggling a log filter discards the active search text (L)

`web_ui/js/modals/LogViewerModal.js:223`, `:227` and `:235`:

```html
<input type="checkbox" ... onchange="LogViewerModal.filterLogs()">
...
filterLogs: (searchText = '') => { ... }
```

The search box passes its value (`onkeyup="...filterLogs(this.value)"`), but
the two checkboxes call `filterLogs()` with no argument, so `searchText`
defaults to `''` and the search condition is skipped: flipping a type filter
re-shows every entry the search had hidden (the input's text is untouched, so
the next keystroke re-applies it). Fix: read the input's current value inside
`filterLogs` when no argument is given.

### C357 - `Highlighter.highlightAction` has a duplicate `play_member_to_stage` arm, so its stage target is never highlighted (L)

`web_ui/js/components/Highlighter.js:141` and `:152`:

```js
} else if (actionType === 'play_member_to_stage' || actionType === 'use_ability') {   // :141
    ...
} else if (actionType === 'play_member_to_stage' || actionType === 'formation') {     // :152
    const idx = ... stage_area ...;
    if (idx !== undefined) { Highlighter.addHighlight(`${targetPrefix}-stage-slot-${idx}`, 'highlight-target'); ... }
```

The first arm already claims `play_member_to_stage`, so the second can only ever
run for `formation`: a deploy action highlights its hand source but never its
target stage slot, even though the second arm exists precisely to do that.
Fix: merge the arms (hand source from the first, stage target from the second)
or order the stage-area test first.

### C358 - An SSE disconnect never restarts the polling fallback (L)

`web_ui/js/services/GameService.js:65-70`:

```js
setSseConnected: (connected) => {
    GameService._sseConnected = connected;
    if (connected) {
        GameService.stopGameplayPolling();
    }
},
```

`SSEClient` calls `setSseConnected(false)` when the stream closes and then
schedules a reconnect (`SSEClient.js:57-63`, backoff capped at ~5s + jitter),
but nothing restarts the 250ms poll: its only callers are `fetchState`
(`GameService.js:179`, which can only run after a fetch already happened) and
`RoomManager.js:163` at room start. So the polling fallback works only BEFORE
the first SSE connection - after a drop the UI is dark until SSE reconnects,
and stays dark indefinitely if SSE cannot reconnect (proxy/firewall blocking
EventSource) while the ordinary HTTP API still works.

Fix: `if (!connected) GameService.startGameplayPolling();` (the poll's own
`_sseConnected` guard and empty-game check stop it again on reconnect).

### C359 - The slim debug report maps legal actions with fields the Rust backend never sends (L)

`web_ui/js/services/DebugService.js:134-139`:

```js
report.legal_actions = raw.legal_actions.map(a => ({
    id: a.id, name: a.name, type: a.type, hand_idx: a.hand_idx,
    area_idx: a.area_idx, slot_idx: a.slot_idx, cost: a.cost, cost_label: a.cost_label
}));
```

The current backend's actions are `{ action_type, description, parameters,
index }` (see `GameService.js:7-17`'s `normalizeLegalActions` comment, and every
consumer reading `parameters.card_index`/`stage_area`), so every mapped field
except `cost`/`cost_label` is `undefined` and the report carries a list of
near-empty objects. `submitReport` uses this slim report whenever the
standardised dump is unavailable - which includes every offline/WASM session,
since `fetchStandardizedState` returns null without a room code.

Fix: copy the current fields (action_type, index, description and the whole
`parameters` object).

### C360 - A failed room join still hides the lobby and starts polling/SSE (L)

`web_ui/js/services/RoomManager.js:134-164` (`joinRoom`):

```js
try {
    const res = await apiFetch('api/rooms/join', ...);
    const data = await res.json();
    if (data.success) { ... }
} catch (e) { console.error("Join API error", e); }
ModalManager.hide(DOM_IDS.MODAL_ROOM);
...
GameService.startGameplayPolling();
await RoomManager.connectSSE();
```

Neither `data.success === false` (e.g. the room is full or gone) nor a thrown
request stops the function: the lobby modal is closed anyway and the client
starts polling `api/game-state` and opens the SSE stream for a room it never
joined, leaving the player on an empty game screen with no error shown.

Fix: return early (with a message) unless the join succeeded.

### C361 - The card detail modal's stats row reads fields no card carries, so it is always empty (L)

`web_ui/js/modals/CardDetailModal.js:114-120`:

```js
const b = [];
if (cardObj.energy_cost !== undefined) b.push(`<span class="stat-badge">Cost: ${cardObj.energy_cost}</span>`);
if (cardObj.power !== undefined) b.push(`<span class="stat-badge">Power: ${cardObj.power}</span>`);
if (cardObj.soul !== undefined) b.push(`<span class="stat-badge">Soul: ${cardObj.soul}</span>`);
if (b.length) statsEl.innerHTML = b.join(' ');
```

None of those fields exist on a Love Live card: `CardDisplay`
(`engine/src/game/display.rs:115-127`) sends `cost`/`blade`/`total_blade`/
`base_heart`/`score`/`ability_text` and the bonus badges, and the static
database has `cost`/`blade`/`heart`/`score` as well - `power` and `soul` belong
to another TCG's schema. The stats area therefore never renders, on every card
detail open, even though the data a stat line needs (`card_stat_text`) is
available.

Fix: render `card_stat_text(resolvedCard)` (or the cost/blade/hearts/score
fields) instead.

### C362 - The unload beacon posts to a relative URL, so it misses the backend on GitHub Pages (L)

`web_ui/js/app_controller.js:417-426`:

```js
navigator.sendBeacon(
    'api/rooms/leave',
    new Blob([payload], { type: 'application/json' })
);
```

Every other request goes through `apiFetch`/`buildUrl`
(`web_ui/js/network.js:42-46`) precisely because the backend can live on
another origin - on GitHub Pages it defaults to
`https://rabuka-server.onrender.com` (`network.js:24-31`). `sendBeacon`
resolves its relative URL against the page origin, so on github.io the leave
notification goes to the static host and never reaches the server (the
carefully fixed JSON content type notwithstanding); only same-origin
deployments deliver it.

Fix: resolve the URL from the already-cached backend URL (a synchronous
accessor) before calling `sendBeacon`.

### C363 - A resizer click without movement stores width 0, which is restored as `width: 0px` next load (L)

`web_ui/js/layout.js:163-173`:

```js
document.addEventListener('mouseup', () => {
    if (isResizingLeft) {
        ...
        if (leftSidebar) localStorage.setItem(STORAGE_KEY_LEFT, parseInt(leftSidebar.style.width) || 0);
```

A mousedown on the resizer followed by a mouseup with no mousemove in between
(a plain click) leaves `leftSidebar.style.width` empty: `parseInt('')` is NaN
and `|| 0` stores `0`. On the next load `:106-107` reads it back - the string
`"0"` is truthy - and applies `width: 0px` to the sidebar.

Fix: store only when a width was actually set (`if (leftSidebar.style.width)`),
or ignore a non-positive parsed value on restore.

### C364 - The zone viewer's selection highlight indexes sections instead of cards (L)

`web_ui/js/components/ZoneViewer.js`: `_cards` is one flat list pushed in section
order (`:143-153`), but `_highlightCard` indexes the CONTAINER's direct children
(`:27-38`):

```js
const grid = document.getElementById('discard-modal-cards');
...
const slots = grid?.children;
if (slots && slots[_selectedIndex]) {
    slots[_selectedIndex].classList.add('selected');
```

In `showDiscard` the container's children are exactly the cards, so that path
is right. In `showZoneViewer` each section is appended as ONE child
(`section.appendChild(grid)` then `container.appendChild(section)`, `:156-157`),
so `slots[_selectedIndex]` is a section element: the prev/next buttons (shared
with the discard modal) move a `selected` class between whole sections while
the "view card" button opens the correct flat-list card - the highlight and the
opened card disagree.

Fix: keep a parallel array of created card elements and index that.

### C365 - RpsView's history calls every RPS round a draw (L)

`web_ui/js/components/RpsView.js:19-33` maps every structured `rps` entry to
`{ p1, p2, winner, p1_value, p2_value }`, and `:92-104` renders the list as
`Draws: ${drawCount}` with each row hardcoded to
`<span class="rps-history-draw">Draw</span>` - `h.winner` is extracted and then
never read. The engine pushes one entry per RPS round, decided ones included
(`engine/src/turn/phases.rs:2817-2862`, `push_rps_log` with
`LogMetadata::RpsResult { winner: "P1の勝利" | "P2の勝利" | draw }`), so after a
second round the history shows "Draws: 2" and labels the winning round "Draw".

Fix: label each row from `h.winner`, and count only entries whose winner is
empty/draw.

### C366 - bot_eval reads room-id sources nothing ever sets, so its requests are never room-scoped (L)

`web_ui/js/bot_eval.js:26-29`:

```js
function roomHeaders() {
    const rid = window.currentRoomId || sessionStorage.getItem("rabuka_room_id") || "";
    return rid ? { "X-Room-Id": rid } : {};
}
```

Neither source is ever written anywhere in `web_ui` (both identifiers appear
only on this line), while the real room id lives in `State.roomCode` - the
value `apiHeaders()` sends as `X-Room-Id` for every other request
(`web_ui/js/network.js:65-71`). So the eval and review fetches
(`:232-235`) always go out without a room header and the server resolves its
global/default state: on a multi-room server the overlay scores a different
game than the one being played. The review-clear POST (`:290`) has the same
gap.

Fix: build the header from `State.roomCode` (or reuse
`Network.getHeaders()`).

### C367 - A per-unit cost modifier multiplies in `u8`, overflowing on large counts (L)

`engine/src/ability/effects/cost.rs:104`, `:143` (`execute_modify_cost`):

```rust
let mut value: u8 = effect.value_any().unwrap_or(0);
...
let mut units = matching_count / per_unit_count;
...
value *= units;
```

Both operands are `u8` (`resolve_per_unit_count` returns `u8`), so a product
above 255 panics in a debug build (the whole test suite) with "attempt to
multiply with overflow" and wraps in release, silently writing the wrong cost
modifier.

Reachability: the corpus has per-unit cost modifiers with base values 2 and 4
(probe over `cards/abilities.json`: `(2, 1, 'under_member')`, `(4, 1,
'under_member')`, `(2, 1, 'member')`, `(1, 1, 'card')`, ...). For the value-4
under-member shape, 64 stacked under-cards is enough - possible in a long
sandbox game, where nothing bounds the number of energy/member cards placed
under a member.

Fix: `value = value.saturating_mul(units);` The same unchecked `u8` product
recurs at `effects/score.rs:418,668` (`value * capped_units(...)`) and
`effects/change_state.rs:45,97` (`(… / per_unit_cnt) * count.max(1)`) - sweep
them together.

### C368 - The distinct-name draw never refreshes an empty deck, unlike the plain draw (L)

`engine/src/ability/effects/deck.rs:398-457` (`execute_draw`): the distinct
branch draws in a loop and simply stops when the deck is empty:

```rust
while drawn.len() < final_count as usize && attempts < max_attempts {
    attempts += 1;
    if let Some(card) = player.main_deck.draw() { ... }
    else { break; }          // no refresh here
}
```

while the non-distinct branch (`:459-470`) calls `draw_cards_for_player`,
which implements Q104 / rule 10.2.1 - "deck empty mid-draw → refresh from
waitroom" (`:120-127`). So a 「名前の異なる…」 draw silently draws fewer cards
once the main deck runs out, even though the waitroom has cards.

Reachability: a distinct-name draw when the main deck is empty or empties
mid-draw (late game, or a mill-heavy deck).

Fix: refresh in the distinct loop exactly like `draw_cards_for_player`
(`if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
player.refresh(card_db); continue; }`), recording the movement events the way
the re-yell path does.

### C369 - `change_state` divides by `per_unit_count` without the clamp every other consumer has (L, latent)

`engine/src/ability/effects/change_state.rs:40`, `:45`, `:97`:

```rust
let per_unit_cnt = effect.per_unit_count_any().unwrap_or(1);
...
return (self.selection.moved_cards.len().u8_count() / per_unit_cnt) * count.max(1);
...
(matched_count / per_unit_cnt) * count.max(1)
```

`unwrap_or(1)` covers a MISSING count but not a decoded `0`, and `x / 0`
panics. Every other per-unit consumer clamps: `capped_units` uses
`per_unit_count.max(1)` (`score.rs:27`), `scale_per_unit_draw_count` uses
`.max(1)` (`deck.rs:38`), and `reyell.rs:94` says outright "Clamped so a decoded
`per_unit_count: 0` cannot panic". Current card data has no zero (probe over
`cards/abilities.json`: values 1, 2, 4, 5, 6), so this is latent - but a parser
regression emitting 0 would panic here while the rest of the engine stays safe.

Fix: `let per_unit_cnt = effect.per_unit_count_any().unwrap_or(1).max(1);`

### C370 - The both-target move path overwrites pending actions instead of preserving them (L)

`engine/src/ability/effects/move/mod.rs:1085-1093`
(`execute_move_cards_both`):

```rust
if self.awaiting.choice.is_some() {
    let mut self_eff = effect.clone();
    self_eff.target = Some("self".into());
    gs.ability_queue.set_pending_actions(vec![self_eff]);
    ...
```

The opponent half's pending choice suspends the sequence, and the self half is
queued with `set_pending_actions(vec![...])`, which REPLACES whatever was
already pending. The sibling both-target handler (`effects/target.rs:194-203`)
does the opposite, and its comment names exactly this content: "Preserve any
existing pending commands (e.g. remaining sequential actions)". Any remaining
sequential step queued before this move is dropped when the opponent half
prompts.

Reachability: a sequential ability whose earlier step queued follow-ups and
whose `move_cards` targets both players, with the opponent half raising a
selection prompt. The identical overwrite is at `effects/position.rs:300`
(`execute_both_targets`), so a fix should cover both.

Fix: mirror `handle_both_targets`:
`let mut existing = gs.ability_queue.take_pending_actions();
existing.push(self_eff); gs.ability_queue.set_pending_actions(existing);`

### C371 - Replacing an occupied stage slot in a position answer strands the old member's under-cards on the new member (M)

`engine/src/ability/effects/move/handlers.rs:208-211` (look-and-select
finalize) and `:259-268` (MoveCardsPosition):

```rust
if player.stage.stage[idx] != -1 {
    player.waitroom.add_card(player.stage.stage[idx]);
}
player.stage.set_slot(idx, card_id);
```

`Stage::set_slot` writes only `stage[index]` (`engine/src/core/zones.rs`), so
the replaced member's stacked under-cards stay in the slot and now sit under
the newly placed card. Rules 10.5.3/10.5.4 - implemented by the ordinary move
path through `record_under_card_recycling` - send a departing member's
under-cards to the waitroom (members) or energy deck (energy). The engine has
dedicated helpers for this (`take_all_under`, `recycle_under_cards`), used by
the formation path, so this arm is the odd one out.

Reachability: `move/placement.rs:85-95` offers OCCUPIED slots when the effect
allows occupied-stage placement, and this branch exists precisely to handle
that answer.

The same omission appears at `move/placement.rs:163-167` (the
single-available-slot occupied replace - same reachability) and
`move/transport.rs:86-90` (`remove_card_from_any_zone`'s stage branch empties
the slot for a transfer, and the transfer helpers take stage cards from
selection/moved lists). The revealed-card path in the same file already
recycles under-cards (`remove_stage_top_card`, `:267-290`), which is the
behaviour every other path should share.

A fourth site (2026-12-19): `ability/choice/position.rs:626-640`
(`handle_double_baton_touch`) moves both replaced members straight into
`waitroom` and calls `set_slot(idx, -1)`, again leaving whatever was under
those slots behind for the arriving members.

Fix: recycle the slot's under-cards before `set_slot` (members to the
waitroom, energy to the energy deck).

### C372 - Heart transform/copy attribution records the target card as the source (L)

`engine/src/ability/effects/heart.rs:217-224`:

```rust
gs.record_ability_application(
    card_id,                                  // <- source_card_id
    format!("Transform hearts to {}", ht),
    "transform",
    card_id,                                  // <- target_card_id
```

`record_ability_application`'s first parameter is `source_card_id`
(`core/game_state/mod.rs`), and its other callers pass
`gs.activating_card.unwrap_or(-1)` (e.g. `effects/score.rs:557`). The same file
repeats the mistake for the heart copy (`:293-300`: source `member_card`, target
the copied card). Consumers render the first field as "from <source>"
(`utils/Attribution.js:69-73`, `:108-111`), so the detail panel attributes a
transform to the card that RECEIVED it rather than the ability that produced it
- and for PL!S-bp7-024-L, which transforms ANOTHER member, the named card is
entirely wrong.

Fix: pass `gs.activating_card.unwrap_or(-1)` as the source, keeping `card_id`
as the target.

### C373 - The sequential same-condition shortcut reuses a verdict an optional step never recorded (L, latent)

`engine/src/ability/compound/sequential.rs:83-92` (`route_sequential_step`):

```rust
let same_as_prev = i > 0 && repeat_actions[i - 1].condition.as_ref() == action.condition.as_ref();
if same_as_prev {
    if *condition_failed == Some(true) { return StepRoute::Skip; }
    return StepRoute::Execute;
}
... evaluate ...
if !action.optional.unwrap_or(false) { *condition_failed = Some(!passed); }   // :107-109
```

An optional step deliberately does NOT store its verdict (so a failed optional
step does not gate the following clause). But the shortcut then reads
`condition_failed` as if it were that step's verdict: after
`[optional step X (fails), step X]` the value is still `None`, so the second
step executes WITHOUT ever evaluating X - even though X just failed. The
symmetric case is also wrong: `[step X (passes), optional step Y (fails),
step Y]` executes the last step on the stale `Some(false)`.

Reachability: needs two consecutive steps whose conditions are structurally
equal with the first optional - no corpus instance confirmed, latent.

Fix: track the last evaluated verdict per condition independently of the
optional gating (e.g. a separate `last_cond_verdict: Option<bool>` set for every
step, used only by the shortcut).

### C374 - The PC transport treats one TCP read as one message, with no length in the frame (L)

`platforms/3ds/src/transport.rs:131-174` (`PcTransport`):

```rust
// send: magic + payload, NO length field
buf.extend_from_slice(&PC_TRANSPORT_MAGIC.to_be_bytes());
buf.extend_from_slice(data);

// recv: one read == one message
let rc = unsafe { _3ds_pc_recv(self.sock, tmp.as_mut_ptr(), tmp.len() as u32) };
if rc <= 0 { return Err(rc); }
if rc < 4 { return Err(-5); }
let magic = u32::from_be_bytes([tmp[0], tmp[1], tmp[2], tmp[3]]);
if magic != PC_TRANSPORT_MAGIC { return Err(-6); }
let payload_len = (rc - 4) as usize;
```

TCP is a byte stream with no message boundaries, but the frame carries no
length: the receiver infers the message length from how many bytes ONE `recv`
returned. A short read (a split segment - certain for the 4 KB `DeckSync`, and
possible for any action) is either discarded as `-5` (the leading bytes of the
next message lost) or misparsed as a magic mismatch (`-6`), desynchronising the
stream permanently. Conversely two coalesced messages are read as one, with the
second message's magic treated as payload.

Fix: prefix the payload with its length on send and reassemble on receive
(loop until the full frame is buffered) before decoding.

### C375 - `unicode_to_sjis` truncates non-BMP chars to `u16` and can alias another character (L, latent)

`platforms/psp/src/sjis_table.rs:6886-6887`:

```rust
fn unicode_to_sjis(c: char) -> Option<u16> {
    let code = c as u16;
```

`c as u16` keeps only the low 16 bits, so every supplementary-plane character
(U+10000..U+10FFFF) is looked up as if it were the BMP character with the same
low bits - e.g. a char U+1FFxx would be searched as U+FFxx, and the table DOES
map the fullwidth forms there, so the caller would draw a completely different
glyph instead of falling back to its bitmap path. No assigned character is
known to collide today, so latent - but the lookup has no reason to answer for
input outside its domain.

Fix: `let code = u16::try_from(c as u32).ok()?;`

### C376 - `psp_filename` returns a pointer into a dropped temporary `String` (M)

`platforms/psp/vendored/psp/src/test_runner.rs:228-230`:

```rust
fn psp_filename(filename: &str) -> *const u8 {
    format!("host0:/{}\0", filename).as_bytes().as_ptr()
}
```

The `String` lives only for that expression; `as_ptr` hands back a pointer
into its heap buffer, and the buffer is freed when the temporary drops at the
end of the statement - so both callers (`get_test_output_pipe`,
`get_test_output_file`) pass a dangling pointer to `sceIoOpen`. It happens to
work because nothing reallocates between the drop and the syscall, but it is a
use-after-free by construction.

Fix: bind the string in the caller and pass a slice, or take `&mut [u8; N]`
and fill it, like `platforms/psp/src/display.rs`'s `cstr` helper does.

### C377 - `Framebuffer::draw_pixel` clips with inclusive bounds, writing one pixel past the framebuffer (L)

`platforms/psp/vendored/psp/src/embedded_graphics.rs:54-58`:

```rust
if let Ok((x @ 0..=SCREEN_WIDTH, y @ 0..=SCREEN_HEIGHT)) = coord.try_into() {
    let ptr = (self.vram_base as *mut u32)
        .offset(x as isize)
        .offset((y * BUF_WIDTH) as isize);
    *ptr = ...;
}
```

`SCREEN_WIDTH`/`SCREEN_HEIGHT` are the dimensions, so valid coordinates are
`0..WIDTH` / `0..HEIGHT`; the inclusive pattern admits `x == 480` and
`y == 272`. `y == 272` computes `272 * 512 * 4` bytes past the frame start -
exactly one row past the end of the 512×272 buffer - an out-of-bounds write.
embedded-graphics coordinates are exclusive of the target size, so this only
triggers for a caller that draws outside `OriginDimensions` (which the target
is supposed to clip, not fault on).

Fix: `x @ 0..SCREEN_WIDTH, y @ 0..SCREEN_HEIGHT` (exclusive ranges).

### C378 - A debut choice loop on `PL!-bp6-002-R` / `PL!-pb1-015-R` runs to the 500-iteration cap (M, reported)

`docs/MATH_SOLVER_DESIGN.md:569` (§5 Known Remaining Gaps #4) records that
these two cards "trigger Debut choice loops hitting the 500-iteration cap for
both `v11` and `v8` (engine/card bug, separate from solver logic)" when the
`5ZNN5 sakkakubibi` deck is played. The cap itself is the settle guard
(`settle_single_player_state`'s `iters > 500` error arm), so the symptom is a
turn that silently gives up rather than a hang.

The parsed shapes are consistent with a re-prompting optional chain:
`PL!-bp6-002-R` carries an optional `look_and_select` (look top 2, may take a
常時 μ's card), and `PL!-pb1-015-R` a center-gated optional wait choice whose
follow-up waits an active member.

Attribution: this entry is from that recorded observation plus the parsed
card shapes; it was NOT independently re-run in this sweep session. Fixing it
means finding why an answer does not close the chain (the same class the
under-member any-number fix addressed).

### C379 - A replacement effect's recorded player is taken from the turn phase, not the card's owner (L, latent)

`engine/src/ability/effects/replacement.rs:118-123`
(`register_replacement_effect`):

```rust
let player_id =
    if gs.current_turn_phase == crate::game_state::TurnPhase::FirstAttackerNormal {
        gs.player1.id.clone()
    } else {
        gs.player2.id.clone()
    };
```

The registering card's owner is knowable (`gs.activating_card` +
`locate_card`, and `card_id` is already captured one line above), but the
stamp uses the turn phase instead. It is wrong in both directions: during
the Live phase `current_turn_phase` is `Live`, so **every** registration -
including the first attacker's own live-start replacement - is labelled
P2; during P1's normal phase a P2 card's registration would be labelled
P1. The field is displayed (`ReplacementEffectDisplay.player_id`,
`game/display.rs`), so the label shown to the player can name the wrong
seat. It does not affect resolution: `run_replacement_effects` filters on
`original_event` and `applied_this_event` only.

Reachability: latent - a probe over `cards/abilities.json` finds **0**
nodes with `effect_type: "replacement"`, so no current card registers one.

Fix: derive the id from the registering card's owner (the same
`locate_card` rule every other seat attribution uses) instead of the
phase.

---

### C380 - `LogRenderer.getPhaseKey`'s numeric fallback tests `Phase` names its own local enum does not define (L)

`web_ui/js/components/LogRenderer.js` declares a local `Phase` object at
`:13-17` with `RPS`, `MULLIGAN_P1`/`MULLIGAN_P2`, `ACTIVE`, …, `PERFORMANCE_P1`/
`PERFORMANCE_P2`, `LIVE_RESULT`, but the numeric fallback switch at `:162-178`
tests `Phase.ROCK_PAPER_SCISSORS`, `Phase.MULLIGAN`,
`Phase.LIVE_CARD_SET_FIRST_ATTACKER`, `Phase.LIVE_CARD_SET_SECOND_ATTACKER`,
`Phase.FIRST_ATTACKER_PERFORMANCE`, `Phase.SECOND_ATTACKER_PERFORMANCE` and
`Phase.LIVE_VICTORY_DETERMINATION` - none of which exist on that object. Each
of those cases compares against `undefined` and can never match, so a numeric
phase for RPS, mulligan, live-set, performance or victory determination
renders as its raw number instead of a translated label. The correct
implementation already exists beside it: `PerformanceRenderer._getPhaseKey`
uses the real `Phase` enum imported from `constants.js` (plus
`isMulliganPhase`/`isLiveCardSetPhase`), so the two log renderers disagree
about the same enum.

Reachability: the string branch above the switch handles the phases the
backend actually sends (`"FirstAttackerPerformance"`, …); the numeric path is
a legacy fallback, so this is latent unless a numeric phase ever reaches it.

Fix: delete the local `Phase` copy and reuse the imported enum (or delegate
to `PerformanceRenderer._getPhaseKey`).

---

### C381 - 78 curated ability translations are unreachable: their exact-match keys were left behind by upstream text edits (L)

`web_ui/js/i18n/ability_translations.json` is a 1,096-key table looked up by
EXACT string equality (`translator.js:434,447` - `abilityTranslations[rawText]`,
no normalization). Measured against the current corpus:

```
keys: 1096
exact full_text matches (abilities.json): 888
exact triggerless_text matches:            0
keys matching none of full_text / triggerless (trigger-stripped) / cards.json raw ability: 78
```

888 exact `full_text` hits show the keying convention is abilities.json's
`full_text`; a sample dead key is 0.992 SequenceMatcher-similar to its closest
live `full_text`, i.e. a one-character upstream edit (punctuation, icon
spelling, a typo fix) invalidates the entry. `translator.js` has no fallback
that could find them, so the abilities they were written for silently fall
back to the heuristic translator - the "quietly less data" failure mode the
scrape pipeline elsewhere treats as a defect.

No gameplay impact (web-UI display only) and nothing crashes. Fix: canonicalize
both sides before lookup (the icon/space normalization the parser already
applies), or regenerate/prune the table against the corpus so stale keys are
reported instead of silently dead.

---

### C382 - `base.css` never closes its `:root` block, so every following rule is nested inside it (M)

`web_ui/css/base.css:11` opens `:root {`, and the file ends at `:164` without a
closing `}`. Brace count after stripping comments: **10 open / 9 close** - the
only unbalanced CSS file in `web_ui/css/` (all ten others balance exactly).

With CSS Nesting (shipped in every current browser) every later rule is parsed
as a descendant of `:root`. `html, body { height: 100dvh; overflow: hidden;
display: flex; ... }` becomes `:root html, :root body`, and `:root html` can
never match - `html` IS the root, not its own descendant - so the html-level
sizing/overflow/flex rules never apply; only `body` gets them. In a parser
without nesting support the remaining rules are dropped entirely.

Fix: close the block after `--z-max: 9999;`.

---

### C383 - `ui_modals` wraps four methods that exist nowhere, and one runs at startup (M)

`web_ui/js/ui_modals.js` delegates to methods its target modules do not
implement (each target module was read in full):

| line | wrapper | target | exists? |
|---|---|---|---|
| `:37` | `startGame` | `GameSetupModal.startGame` | no |
| `:44` | `updateBoardScale` | `SettingsModal.updateBoardScale` | no |
| `:46` | `toggleFriendlyAbilities` | `SettingsModal.toggleFriendlyAbilities` | no |
| `:48` | `toggleDebugMode` | `SettingsModal.toggleDebugMode` | no (healed later: `DebugModal.js:939` overwrites `window.Modals.toggleDebugMode`) |

`SettingsModal` contains only `updateLanguage` and `toggleLang`; a
`git grep updateBoardScale web_ui` finds only the wrapper, its `window` alias
(`compat.js:141`) and the caller below.

Reachability: `app_controller.js:446` runs
`if (savedScale) Modals.updateBoardScale(savedScale);` during `initialize()`
whenever `localStorage['lovelive_board_scale']` is set - a TypeError there is
caught only by `main.js`'s `initialize().catch(...)`, so the saved board scale
is silently never applied. The others are exposed as `window` aliases
(`startGame` at `compat.js:118`, `toggleFriendlyAbilities` at `:140`) and throw
only if invoked.

Fix: implement the four methods on their modules, or delete the wrappers and
their `window` aliases.

---

### C384 - The DS build script's toolchain PATH prefix drops the gcc bin dir and uses a Windows-only separator (L)

`platforms/ds/build.rs:7-19` (`with_toolchain_path`):

```rust
let gcc_bin = wonderful.join("toolchain/gcc-arm-none-eabi/bin");
let mut path = PathBuf::from(&gcc_bin);
path.push(wonderful.join("bin"));
...
joined.push(";");
joined.push(&existing);
```

Two independent faults:

1. **`push` replaces, not appends.** `wonderful.join("bin")` is an ABSOLUTE
   path (every source of `wonderful` is absolute: the env var, the Windows
   fallback, `/opt/wonderful`), and `PathBuf::push` replaces the whole buffer
   when given an absolute path. The intended two-entry prefix
   (`gcc_bin` + `wonderful/bin`) is therefore only `wonderful/bin`; the gcc
   toolchain directory the comment says the driver needs is never added.
2. **Hardcoded `;` separator.** `PATH` is `;`-separated only on Windows. On a
   Unix host the prepended entry becomes part of the first existing entry
   (`gcc_bin;wonderful/bin;/usr/bin:...` splits at the first `:`), so the
   toolchain dirs are not resolvable unless they were already on `PATH`.

The correct construction is `std::env::join_paths([gcc_bin, wonderful_bin])`
then prepend that to the existing `PATH` with the platform's own separator.

Reachability: latent - the script invokes `gcc`/`ar` by absolute path, so a
Windows build with the devkit on `PATH` already works; it breaks when the
toolchain dirs are NOT already on `PATH`, and always on non-Windows hosts.

---

### C385 - The GBA deck builder keeps a second copy of the rarity list, so cross-rarity copy limits depend on manual sync (L)

`engine/src/game/deck_ordering.rs:26-31` defines `GBA_RARITY_LIST` and states:
"ONE list - the platform used to keep its own copy." But
`platforms/gba/src/deck_builder.rs:905` still hardcodes the same 17 suffixes
inside `extract_base_card_no`, the helper that aggregates copies per base card
for the Rule 6.1.1.2 limit (`check_legality:126`, `add_card:457`).

Today the two lists are equal, so no wrong behaviour is observable. The hazard
is drift: add a rarity to the engine list (the menu's source) and the builder
can then add that print while the base extractor treats it as a different card
- e.g. 4x base-P plus 4x base-NEW = 8 copies pass the 4-copy check. The
vocabulary is not hypothetical: the corpus already carries **14 suffixes
outside both lists** (PE 172 cards, SECE 101, LLE 99, SRL 89, AR 49, CL 32,
PP 29, SEC＋ 18, RE 16, RM 15, L＋ 10, SECS 5, DUO 3, SEC2 1 - measured over
`cards/cards.json`).

Fix: import the list (or a shared `base_card_no` helper) from the engine
instead of repeating it.

---

### C386 - The baton sheet's Double tab slices past the end when there is exactly one pair (M)

`platforms/3ds/src/game/baton.rs:602` (`render_double_rows`):

```rust
let row_tiles = &picker.tiles()[row * 3..(row * 3 + 3).min(picker.tiles().len())];
```

The loop is `for row in 0..3`, and the Double tab's list is padded to a
multiple of 3, so with exactly one pair (`len == 3`) the `row == 2` iteration
builds the range `6..3` - a panic ("slice index starts at 6 but ends at 3")
that fires before the `row_tiles.first()` guard three lines below can skip the
row. The comment on that guard records the earlier `[0]` panic on this same
path; the range itself is still unguarded.

Reachability: the Double tab is the initial tab whenever any double-baton
action exists, and one pair exists with 2 stage members - so opening the baton
sheet in that state panics.

Fix: skip before slicing, e.g.
`if row * 3 >= picker.tiles().len() { continue; }`.

---

### C387 - Per-colour surplus-heart counting reads the OLDEST performance snapshot, not this live's (M)

`engine/src/ability/effects/score.rs:74-85` (`surplus_heart_count_for`):

```rust
return gs.performance_snapshots.iter()
    .find(|snap| snap.player_id == player.id)
    .map(|snap| colors.iter()
        .map(|hc| snap.surplus_hearts[crate::card::parse_heart_color(hc).index()])
        .fold(0u8, u8::saturating_add))
    ...
```

`performance_snapshots` accumulates the WHOLE game's history (stated in
`turn/live/resolution.rs`'s `populate_live_verdicts` doc: "The Vec is the
WHOLE game's history"), so for any player who has performed an earlier live
the first match is an old snapshot and its `surplus_hearts` describe that
live, not the current one. Every other current-turn snapshot reader filters
by turn and takes the newest - `stored_live_verdict` and
`process_delayed_gained_effects` both use
`.iter().rev().find(|s| s.player_id == id && s.turn == gs.turn_number)`.

Consequence: 「余剰ハートの heart02 2つにつき」 (Circle of Love, PL!N-bp8-029-L)
counts the wrong surplus colours from the player's second live onward.

Fix: `.iter().rev().find(|s| s.player_id == player.id && s.turn == gs.turn_number)`.

**RESOLVED (2026-12-28):** fixed in `ability/effects/score.rs` (colour-filtered
surplus), `ability/condition/card_count.rs` (colour surplus condition) and
`ability/effects/resource.rs` (`gain_surplus_heart` negative-all); the matching
C readers in `per_unit.c`, `condition.c`, `misc.c` use the newest current-turn
snapshot. Rust 6,531 passed / 0 failed; 5,999 traces regenerated; C parity
unchanged at 5,068 PASS / 237 DIVERGED / 217 PARTIAL / 477 SETUP_ONLY.

---

### C388 - Trace-v2 parity exercises the host's flat_isa fast path, not the console AST executor (H)

`engine_c_wip/src/core/game_state_abilities.c:4609-4622`: host builds try
`rb_flat_isa_run()` first and fall through to `rb_execute_effect_ex()` (the
native AST engine) only on failure; console builds define `CDI_DISC_DATA`
(Amiga `build_amiga.sh:24`, CD-i `build_app.sh:29`), `RB_ROM_STRINGS`
(Genesis `build_genesis.sh:31`) or `RB_NO_FLAT_ISA` (Dreamcast
`build_dreamcast.sh:44`), which compile the branch to `if (0)` — every ability
runs the AST path.

`py -3 cards/compile_flat_isa.py --why` reports `abilities: 1143 LOWERED: 138
(12.1%)` (2,908 B opcode ROM). `tools/run_rust_trace_parity.py::run_c_build`
compiles `trace_replay` with default flags (flat_isa ON), so for those 138
abilities the AST path is never executed in parity; and no parity run has been
done with `RB_NO_FLAT_ISA`/`CDI_DISC_DATA`/`RB_ROM_STRINGS`. The only
profile-variant check is `tools/profile_smoke.sh` with `harness_self`,
`mechanics`, `decode_bytecode_shape` — none of which replays Rust traces.

Consequence: a green Trace-v2 count describes a dispatch mix that no console
ships. Fix: add a `--no-flat-isa` mode to `run_c_build`/`trace_replay` and run
the 5,999-trace corpus once with `RB_NO_FLAT_ISA` to verify the console AST
path (at minimum for the 138 lowered abilities).

**RESOLVED (2026-12-26):** `run_rust_trace_parity.py --no-flat-isa` builds an
isolated `-DRB_NO_FLAT_ISA` copy (`nm -u` confirms zero `rb_flat_isa_run`
references in `game_state_abilities.o`) and replayed all 5,999 traces with
exact metric-for-metric and per-trace status identity to the host profile
(`4,619 PASS / 375 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`, `CRASH 0`,
0 per-trace status differences; `docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md §8`).
The remaining action is CI coverage of the `--no-flat-isa` profile (C389).

### C389 - CI parity gate is the 8-script legacy harness, not Trace-v2 (H)

`.github/workflows/parity-tests.yml:55-70` runs only
`bash tools/parity/run_parity.sh 01_ceremony_pass ... 08_auto_chain`. No
workflow invokes `engine_c_wip/tools/run_rust_trace_parity.py` or records its
status. The 375 diverged / 4,619 PASS Trace-v2 state lives only in local
`docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md` and `TEMP/rb_trace_parity/`.

Consequence: CI can be fully green while 375 Trace-v2 divergences exist, and
a C rules regression that moves that number is invisible to CI. Fix: publish
the Trace-v2 summary as a CI artifact / ratchet (threshold on regressions,
not a hard zero while burn-down is active).

### C390 - Trace-v2 proves C ≡ Rust, not AST ≡ printed card text (M)

`cards/abilities.json` holds 1,143 unique abilities extracted from 3,006 card
texts into 244 flat bytecode keys
(`engine/src/ability/flat_bytecode_gen.rs:15`), 51 action kinds and 24
condition kinds. `coverage.yml` gates parser round-trip
(`--validate-only --check`), clause linter, generated decoder freshness,
generated `abilities_gen.rs` freshness and `test_inventory.py --check`;
`cards/refresh.py:278-295` additionally wires the Python wire-contract tests
that guard `ActionType::from_str` against `decode_effect_field`'s silent
`log::error!("unknown action string ...")` fallback
(`effect_decoder_gen.rs:53`). Those wire-contract tests are NOT in CI.

None of these gates compares executed AST behavior against the Japanese rules
text or FAQ rulings. A systematic parser misreading shared by Rust and C
passes Trace-v2 by construction. Fix: wire the wire-contract tests into CI
and add text/FAQ-derived oracle tests (not Rust-internal characterization
tests) for the high-lift AST features identified by
`trace_parity_analysis.py` (`cache`, `delta`, `reference_card`,
`own_waited_side_blade_total`, `per_unit_source=previous_moved_cards`).

### C391 - Trace-v2 canonical comparison has structural blind spots (M)

`engine_c_wip/tools/trace_replay.c:537-567` (`normalize_line`) drops `CL`,
`TM`, `AH`, `AP`, `PC` on ALL blocks and `PD`/`PF` on SYNC blocks;
`TR2_MAX_DIFF_PER_FILE=40` (`:54`) and `budget=8` pairs per mismatch (`:1124`)
truncate detail; `load_block` does not import C's ability queue or pending
choice.

Measured on v73i4 (`4,550 PASS / 444 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`,
`actions_fail=800`, `resyncs=1598`, `ar_mismatch=54`, `checks_ok=102`,
`checks_fail=22`): 388 of 411 PARTIAL traces have a `SYNC` with a non-`none`
`PD` immediately before `A select` (264) / `A resume` (124) — `SelectCard` 230,
`SelectTarget` 111, `SelectAutoAbility` 41, `SelectHeartColor` 6 — so C's
choice-answer handling is never verified for them; 594 SETUP_ONLY traces have
`ops=0` (pure helper tests). Accept/refuse and C-side CHECKs cover <0.2% of
31,095 ops. Fix: serialize/import the pending ability queue in an `R`-op so
blocked prompts become verified steps, and raise diff budget for diagnostics.

### C392 - Ability identity is split across five namespaces with no single cross-check (M)

A single ability is addressed by: `abilities.json` `unique_abilities` index
(0..1142), Rust `card_no` + local `ability_index`, C `rust_id` (i16 instance
id) + local `aidx`, flat_isa `global_aidx`, and `RB_GAINED_ABILITY_INDEX_BASE`
(`game_state_abilities.c:4605-4617` resolves `(cid, aidx) -> flat_aidx`).
Canonical trace lines mix `card_no@rust_id` tokens for `Z`/`ST`/`U` with bare
`rust_id` for `M`/`O` (`engine/tests/helpers/trace.rs:30-35`), and `A fire_idx`
carries `card_no@rust_id ab_idx`.

Consequence: off-by-one / wrong-namespace attribution bugs are easy on both
sides of the harness (this was hit while writing `trace_parity_analysis.py`:
an `ab#16677` cluster was actually a `rust_id` mistaken for `ab_idx`). Fix:
emit an explicit `ability_id` field in the trace breadcrumb and assert in
`trace_replay.c` that `(cid, aidx) -> flat_aidx` resolves to the card's
declared ability index.

### C393 - C keeps three competing continuation models that cannot be serialized or safely freed (H)

C pauses ability execution through three overlapping mechanisms simultaneously:
(1) raw AST pointers `resume_parent`/`resume_child` (`rabuka.h:1817-1818`) plus
`resume_outer_parent[16]`/`resume_outer_child[16]` (`rabuka.h:1897-1898`), capped
at depth 16; (2) queue-entry `pending_actions[]` deep clones plus parallel
`pending_actions_ran[]` flags (`rabuka.h:1497-1507`); and (3) `resume_mode` plus
~40 `resume_*` scratch fields on `GameState::queue` (`rabuka.h:1773-1880`) where
`resume_host` is overloaded for several meanings (`choice.c:9405-9435` documents
three wrong-card/wrong-seat bugs from guessing it).

To stop raw AST pointers from dangling across re-entrant sequential drains, C
maintains a manual garbage-collection pin pool `g_seq_keep[64]` with
`pinned`/`stale`/`frame` flags (`compound.c:100-125`), alongside the
`rb_ledger_effect_*` ownership ledger. Because continuation state is a web of
pointers and globals rather than a value, `trace_replay.c::load_block` cannot
import Rust's queue on `SYNC` (the structural cause of C391's 411 PARTIAL and
the ~1,379 resyncs that leave `prompt_missing` set).

Rust has ONE mechanism: `entry.pending_actions: Vec<AbilityEffect>` plus the
~55-line `resume_pending_actions` (`choice/mod.rs:125-179`), where
`requeue_remaining_after_choice` (`choice/mod.rs:95-121`) merges `[inner tail...,
outer tail...]` as plain values (unbounded nesting, zero raw AST pointers).
Full strangler migration plan: `docs/C_PORT_MASTER_PLAN.md §2 R3 & R5`. Also 181
file-scope non-const `static` globals outside `GameState` (e.g. `s_cost_parked`,
`s_pos_plan`, `g_current_ability`) escape `SYNC` import and `test_game_new`
resets, causing cross-trace bleed (`C_PORT_MASTER_PLAN.md §2 R3`).

**Update (2026-12-26, `5f967862`):** mechanism (1)/(2) raw pointer stacks and
`pending_actions_ran` are deleted; sequential tails now park as deep clones in
`entry.pending_actions` with ONE drain. Remaining from this complaint: raw
sibling-tail cloning skips `pause.rs`/`post_step.rs` transforms (→ R5), stack-local
`memset` `RbAbilityResolver` + `queue.resume_*` scratch fields (→ R3), and statics (→ R3).

**Update (2026-12-28, `8ae982e6`, `0e6b98e6`, `985a3a5d`):** further continuation
ownership landed: `RbChoice.resume_route` owns the answer route and
`RbResolverState.session.mode` + `rb_resolver_{set_,}resume_mode` are deleted
(`8ae982e6`); queue-level `resume_*` fields are gone from `rabuka.h` (per-entry
`RbResolverState` owns them); resolver/queue selection, awaiting, carried and
cond-cache lists are owned dynamic `RbI16Vec`/`RbStrVec` storage with explicit
reset/free/move helpers and no fixed-cap `[OVERFLOW]` clamps (`0e6b98e6`), and
`GameState.selected_cards` is an owned dynamic pool (`985a3a5d`). Still open from
this complaint: `RbResolverState`/queue paused state is not yet serialized into
trace v2 `SYNC` (trace contract v3 item), and `RbChoice` fixed string lists
(`heart_options`, `characters`) remain value-copied arrays.

### C394 - Filtering is re-implemented via 26 `extra_k` string scanners and C-only tests pin a known bug (H)

`engine_c_wip/src` has 2,977 `strcmp` calls (2,402 in `src/ability/`), 191
`n_extra` sites, 48 non-reentrant `strtok` calls, and **26 separate static
definitions** of the same linear `*_extra(const AbilityEffect *, const char *)`
lookup (`choice.c` has two, `cost.c` has three, `move.c` and `move_missing.c`
each define `cmf_extra`). Filter fields live as CSV strings in `extra_v[]` with
inconsistent ownership (`cost.c:3204` casts string literal `k_false` to
`char *` into `extra_v[i]`).

`RbCardFilter` (`rb_effect_filter_subset`/`rb_count_matching_filter`) exists but
is bypassed in candidate collectors (`collect_stage_candidates` `misc.c:443-620`
hand-loops `extra_k` for `cost_limit`/`blade_limit` via `atoi` and uses loose
whole-CSV `rb_card_matches_group_str`) because `RbCardFilter` itself compares
multi-value `group_names` as one CSV string (`dynamic_count.c:409`,
`ability_effects.c:628`). `build_filter` (`vm.c:2938`) is a dead stub.

Worst: `misc.c:525-545` explicitly documents keeping the wrong whole-CSV
`group_names` comparison because legacy C tests (`parity_gain_delta`,
`parity_blades2`) passed by accident and fixing the matcher turned 5 cases RED.
Rust centralizes all of this in `CardFilter::from_effect` + `matches(card, mods)`
(`util/filter.rs`). Plan: `docs/C_PORT_MASTER_PLAN.md §2 R1`.
- **RESOLVED (2026-12-26, R1a–R1h `4bb23746`..`1144d4d1`):** all 27 `*_extra` scanners deleted, `extra_k`/`extra_v`/`n_extra`/`RB_MAX_EXTRA` replaced by generated 195-field typed `RbEffectExtras`, `RbCardFilter` group-list/blade semantics fixed, `build_filter` dead stub deleted, `move_missing.c` merged into `move.c` (`197980e4`), 0 literal `strcmp(e->action, ...)` in `src/`.

### C395 - `ChoiceResult` two answer channels collapsed into one `int`; Rust `Choice` variant reverse-guessed (M)

Rust's choice answer has two independent optional channels (`card_id: Option<i16>`,
`card_indices: Option<SmallVec>`) with variant-specific precedence
(`turn/actions/mod.rs:1443-1520`). C collapses them into
`rb_resume_with_choice(g, int)` / `rb_resume_with_choice_indices(g, idx, n)` and
overloads `RbChoice.kind` + `target` strings for distinct Rust `Choice` variants.
`trace_replay.c::tr2_pd_body` (`:586-610`) has to heuristically reverse-map C's
overloads back to Rust's variant name for `PD`, and `exec_a` (`:915-990`) needs
~90 lines of channel guessing (including CSV-parsing `ch->target` to turn a
global position slot into an ordinal into offered CSV). Plan:
`docs/C_PORT_MASTER_PLAN.md §2 R4`.
- **RESOLVED (2026-12-27, R4a–R4b `06a79b7d`, `247e7bda`):** 7-variant `RbChoiceVariant` stamped on `RbChoice`, two-channel `rb_build_choice_result` + Rust-order `rb_dispatch_choice_result` + `rb_provide_choice_result` landed in `choice.c`; `trace_replay.c` `tr2_pd_body` and `A select`/`A resume`/`A drain` now have zero `kind`/`target`/`n_auto_options` heuristics and zero CSV parsing (`-99` lines).

---

## Checked and clean so far


- `cards/compile_abilities.py` (926 lines): no defect found. The condition
  variant table and `generate_condition_decoder.py` parse the same
  `Condition` enum with the same `(\w+)\s*\{` + brace-depth rule, so their
  variant indices agree; `compact_bytecode`'s count and rewrite passes walk
  tags symmetrically; and both `atomic_write_*` helpers clean up their temp
  file on every path.
- `web_ui/js/qrcode.min.js` (19,927 B, one minified vendor line): the
  standard `QRCode` generator. A minified blob is not line-reviewable, so
  it was checked structurally: it exports only the `QRCode` global and
  contains no `eval`, `new Function`, `fetch`, `XMLHttpRequest`,
  `document.cookie`, `localStorage`, `WebSocket`, `importScripts` or
  `postMessage` - pure QR encoding with no I/O or dynamic code execution.
  No defect.
- `tools/value_train_gpu.py`: no defect found. Its outcome inference (first
  `done` step's reward) is safe on the measured corpora -
  `training/value_5CP3Z_idou_{v8,v15}.bin`, 300 games each, every `done`
  reward exactly `+1.0`/`-1.0` and one seat per game - and `training/best.bin`
  starts with schema `11.0`, matching the script's `SCHEMA` constant.
- `engine/Cargo.toml` feature scan (2026-12-17): every declared feature either
  gates code/dependencies or is an umbrella consumed by a platform crate. The
  features with no direct `cfg(feature = ...)` use are umbrellas
  (`jaguar`/`wii`/`cdi`/`genesis`/`console`/`compact_all` expand into
  `no_std` + `compact_*`) or consumer-side switches (`bot-archive` is used by
  `[[bin]] required-features`, `neural` is enabled by the 3DS crate and the host
  default). No dead feature found.
- Full engine gate `cargo test --tests` (temp `CARGO_TARGET_DIR`, 2026-12-17):
  9 targets, **6,113 passed, 0 failed**. The ERROR-level lines in the capture
  come from deliberate negative-path tests (`turn_rollover_enforces_the_invariant`
  catches the phase-hygiene debug abort; seat-refusal tests exercise
  `try_resolve_target_player*`), not from failing behaviour.
- `py -3 cards/refresh.py --check`: **clean** - build provenance, parser
  round-trip, inventory freshness, name_key freshness, card art parity, wire
  contract, semantic invariants all PASS. (The alarming "cards.bin.z does not
  match" lines in that output are the provenance gate's negative self-tests,
  `cards/ability_extraction/tests/test_refresh_provenance.py:71-81`.)
- `docs/TRIGGER_GAP_WORKLIST.md`: 0 undriven trigger gaps.
- `#[cfg(test)]` modules inside `engine/src`: 0 (matches the AGENTS.md claim).
- Zone/seat resolution defaults: `try_resolve_target_player*` refuses with no
  seat default, and `unresolvable_target_never_defaults_to_a_real_seat` pins it;
  `ZoneId::Unknown` is a deliberate sentinel consumed by movement tracking
  (`core/types.rs:902-904`, `condition/movement.rs:600,710,734`).
- Queue placeholder entries (a paused choice with no active entry) use the empty
  `PlayerId` sentinel, and `core/game_state/abilities/choice.rs:59` handles that
  case explicitly - checked, not a routing bug.
- `resume_with_choice` restores the waiting choice on the rejection paths that
  were traced (`turn/actions/mod.rs:851,875,877,1139`), so a rejected answer
  does not silently consume the prompt there.
- Live-success placement validates twice: `process_player_live_result` bounds-
  checks `place_index` (`turn/live/resolution.rs:1409`) and
  `handle_live_success_choice` re-checks both the index and
  `is_live() && can_place_card_in_zone` (`:1828-1845`); an illegal card goes to
  the waitroom, never the success zone.
- `resume_pending_actions` (`ability/choice/mod.rs:125-178`) requeues the
  remaining pending actions when a choice pauses, stops on
  `cancel_remaining_commands`, and drives repeat prompts one at a time.
- `can_place_card_in_zone` ignoring `player_id` is documented: neither the
  printed nor the runtime prohibition is player-specific
  (`core/game_state/abilities/mod.rs:1060-1072`).
- `V15_OLD_Q213` is a documented ablation switch
  (`docs/V15_GAP_WORKLIST.md:78-89`), not an undocumented rule dial.
- Web WASM worker: the action `id` is echoed back (`gameWorker.js:68-75`), so
  `WasmGameService`'s pending-action map can correlate answers, and
  `normalizeBigints` (`:88-101`) converts u64 frame ids to JS numbers on
  purpose.
- WASM platform contract: every symbol the worker/service calls
  (`WasmGameEngine`, `execute_action`, `get_state_delta`, `get_legal_actions`,
  `serialize`, `get_frame_counter`, `wasm_seed`, `wasm_shuffle`) is exported by
  `platforms/wasm/src/{game_api,rng_api}.rs`.
- The compact deck-loading path (`deck_parser.rs:54-70`) supports all 1,267
  baked decks and dedupes by card number; only the serde path is capped at 16
  (C71).
- Move conservation has two real guards: `atomic_take_for_transfer`
  (`move/transport.rs:117-157`) refuses placement when the card is still located
  in another zone, and `move_from_revealed` removes every selected card from its
  physical zone before placing any of them (`:266-294`).
- Deck-top move draw loop is bounded: `resolve_from_deck_top`
  (`move/source.rs:736-771`) increments its attempt counter on every drawn card
  (including filtered ones) and caps at `count + deck_len + 10`, so an
  all-filtered deck cannot spin forever. `Player::refresh`
  (`core/player.rs:768-790`) appends refreshed cards under the existing deck,
  preserving Rule 10.2.3 order for mid-effect refreshes.
- `GameService.fetchState` (`GameService.js:130-195`) coalesces overlapping
  callers, keeps the board on transient errors, and always clears its in-flight
  flags in `finally`.
- Web CORS is not wildcard: `web_server.rs:3861-3881` allows only
  `https://trioskosmos.github.io` plus local-dev origins, with an explicit
  header allow-list and credentials.
- Real-game conservation gates on 2026-12-17 (release `bot_arena`, temp
  `CARGO_TARGET_DIR`): the 8-game seeded smoke, the 400-game `--fuzz-decks`
  corpus sweep and a 2,000-game run (seed 7, 71,706 actions) exited 0 with no
  conservation abort. A second 2,000-game run (seed 11) is **RED** - C75.
  Action failures in the green runs are C61/C62; stall-draw rate is C63.
- Entry-cost selection cannot underpay: `choice/select_card.rs:1067` errors
  when fewer valid cards than the required count survive filtering/range checks.
- Parser corpus validation `extract_card_abilities.py --validate-only --check`
  (from `cards/`, 2026-12-17): exit 0 - 2,461 abilities across 1,909 cards,
  1,143 unique; clause linter 0 mismatches / 0 new residual qualifiers; custom
  gate 0 untyped action nodes; missing-mechanics report 0 mismatches;
  "Validation complete: 0 issues found".
- `cards/cards.json` and `cards/abilities.json`: 0 strings contain U+FFFD
  (no mojibake in the committed card data).
- Build inputs referenced by the platform scripts that were spot-checked all
  exist: 3DS (`rabuka.rsf`, `web_ui/js/i18n/ability_translations.json`,
  `tools/bake`, `platforms/3ds/scripts/convert_cards.py` and `build_font.py`),
  Dreamcast (`platforms/dc/wasm/dc_main.c`, `build_dc_wasm.sh`, `relink_dc.sh`,
  `runtime/`), Jaguar wasm shell (`gpu_blob.bin`, `font.S`, `light8x8.fnt`,
  `boot_test.c`, `boot_jw.S`, `jag_main.c`, `jag_libc.c`, `jag_setjmp.S`,
  `link_jagwasm.ld`, `runtime/`, `native_probe.c`), and
  `android/setup_termux.sh` / `scripts/bench.{sh,ps1}`.
- `platforms/ds/build_ds.bat:33` is the one platform script that gets the
  target-dir rule right (`CARGO_TARGET_DIR=%TEMP%\rabuka_ds_target`); its
  remaining inputs (`baked/`, `tools/patch_nitrofs_magic.py`, the target JSON)
  all exist.
- README links: every linked local path in `README.md` and `docs/README.md`
  exists.
- tracked binaries: 0 `.exe`, 0 `.o`, 0 `.pyc`; only 14 `.bin` (baked assets,
  intentional).
- Yell/cheer refresh is careful: mid-yell refresh records the waitroom cards
  before calling `refresh()` (so the movement event can name them) and handles
  the exact-empty boundary (`turn/live/cheer.rs:369-400`); draw-for-yell-icons
  refreshes the same way (`:446-455`). No defect found in this pass.
- `py -3 cards/test_inventory.py --check`: exit 0 (generated inventory docs are
  fresh as of this run).
- CI does run the two canonical gates that matter for the Rust/Python side:
  `cargo test --tests --locked` and `python3 cards/refresh.py --check`
  (`.github/workflows/engine-tests.yml`). The gaps are server-feature coverage
  (C64) and JS tests (C65).
- The `server` feature suite was run manually on 2026-12-17:
  `cargo test --features server --tests` = 6,113 passed / 0 failed. It compiles
  and passes; CI just never runs it (C64).
- Every `docs/*.md` file is mentioned in `docs/README.md` except
  `POST_TECH_DEBT.md` (C10).
- Heart allocation (`turn/live/scoring.rs:126-172`) is best-effort and returns the
  failed greedy allocation when backtracking also fails, but every caller
  re-checks it (`allocations_pass` at `:160`, and `hearts_satisfy_lives` at
  `:186-195`), so the fallback cannot silently declare a live successful.
- `docs/QA_TRIAGE_Q349_Q363.md`: all 16 QA entries pinned (some with engine fixes), no open rows.
- `docs/PERF_ENGINE_COMBINED.md` open table is current, not stale: its sampled
  item "`player_prefix()` -> `player_prefix_id()` at 12 sites" still measures
  exactly 12 `player_prefix()` calls (and `player_prefix_id` exists).
- Trigger vocabulary: all 6 distinct trigger tokens in `cards/abilities.json`
  (`ライブ開始時`, `登場`, `ライブ成功時`, `常時`, `起動`, `自動`) are recognised by
  `TriggerKind::from_token` (`engine/src/triggers.rs:62-74`), so the documented
  "no unimplemented trigger appears in the corpus" claim holds.
- The `json_path_test` deep-compare oracle (never in the default gate) was run
  on 2026-12-17:
  `cargo test --test characterization_tests --features json_path_test --locked bytecode_deep_matches_json_path`
  = 1 passed / 0 failed - the decoded bytecode and the JSON path still agree.
- Allocation-regression gate (a configuration the default suite never compiles):
  `cargo test --features alloc_tracker --test perf_tests -- alloc_profile`
  = 6 passed / 0 failed (2026-12-17); one `unused_mut` warning in `perf_tests`.
- Web state layer: `State.update` (`web_ui/js/state.js:131-168`) replaces the whole
  state object (no stale-field merge), so an absent `pending_choice` cannot
  survive an update; only `ui_config` is merged, via `Object.assign`
  (`:104`).
- `docs/ABILITY_DIALS.md` env-name sweep: all real dial/env names it cites
  (`V15_LVD_CHAIN`, `V15_PERF_*`, `V18_FAST_RESIDUAL`, `DIAL_DOSE_TARGET`,
  `DIAL_BACKUP`, ...) still exist in the engine/tools; only the literal example
  placeholder `V15_X` is absent.

## Review queue (next passes)

- engine core: pass 10 done 2026-12-17 (game-setup review; C54 corrected - the
  validating energy insert IS called, but both Results are discarded; earlier
  C62/C63, C58, C57, C55/C56). Real-game fuzzing backs the invariant review
  (8/400/2,000-seed7 runs green; seed-11 run RED - C75).
- parser: pass 2 done 2026-12-17 (C29 null provenance, C31 matcher overlap);
  corpus validation is clean. Deeper per-rule coverage is unmeasured - the
  tooling reports missing mechanics, not "which handler never fires".
- web UI: pass 3 done (C59/C60 server endpoints; earlier C27 two stacks, C19
  DeckLog duplication). CORS verified non-wildcard.
- docs: pass 6 done (C74 runtime decode default; earlier C53 stale bot docs,
  C18, C34, C35, C44). QA triage and dials docs verified current.
- research/training contents: pass done (C39 provenance, C41 duplicate weights).
- platforms: pass 5 done (C66/C67 WASM harness; pass 4: C42 Jaguar wasm
  dead inputs, C43 DS bake freshness). Build scripts and the wasm harness are
  covered; hardware/emulator behaviour claims cannot be verified here.
- unreviewed top-level areas: pass 1 done 2026-12-17 -
  `android/` (C34, C35, C36, C37), `pc_relay/` (C38), `research/` (C39),
  `engine_c_wip/` (C40, C41, and pass 2: C45, C46, C47), `training/` (C41).
  Contents pass done (C39 extended, C41 duplicate measurement).
- deck validation: pass done 2026-12-17 (C68 test-only validator, C69
  per-printing copy limit, C70 three normalizers).
- deck parsing: pass done 2026-12-17 (C71 unchecked index/empty-on-error, C72
  unsorted directory order, C73 dropped malformed lines).
- CI/workflows: pass done 2026-12-17 (C64 server feature not compiled, C65 JS
  test unwired). Both canonical gates are present.
- conservation fuzz: RED on seed 11 (C75, deterministic card duplication); its
  recipe replay is broken (C76). Root cause pinned 2026-12-17 by code reading:
  the recorded per-copy ids come from a lane DB whose `next_id` had advanced,
  but the recipe's `copy_id_base` equals the fresh DB base (3008), so the
  remap delta is 0 and the ids dangle - not an RNG problem. Fixing it (and the
  C75 duplication) is separate from the review sweep and needs its own pass.
- packaging/docker: pass done 2026-12-17 (C79 context size; C21 Dockerfile COPY
  already recorded). `scripts/auto_continue.bat` reviewed - intentional
  polyglot batch/PowerShell SendKeys helper, no defect.
- C suite sweep: attempted 2026-12-17 but blocked before any suite by C48
  (data guard refuses `abilities_strings.bin` 858,039 vs canonical 858,019).
  A live ranking of the 117 red suites needs `bash tools/regen_all.sh` first,
  which rewrites tracked generated tables - not done in a review pass.