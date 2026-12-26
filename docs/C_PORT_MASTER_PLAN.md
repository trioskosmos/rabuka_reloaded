# C Port Master Plan

Canonical, minimal plan for shrinking the C engine (`engine_c_wip/`) to fit low-RAM consoles (Amiga 500 512 KB–1 MB, CD-i 1 MB, Saturn, Genesis 64 KB RAM / 4 MB ROM) while keeping full Rust parity.

> **Active work order:** [NEXT_WORK_HANDOFF.md](NEXT_WORK_HANDOFF.md) holds the
> biggest-targets-first sequence and current measured status. The §1 baseline
> below is the 2026-12-25 starting point; §3 is the ordered RAM-reduction plan;
> **§6 is the structural C-vs-Rust audit and wholesale parity-consolidation plan**
> (why per-card fixes move 4–11 traces and which shared spines to replace first).

---

## 1. Current Baseline (2026-12-25)

- **Rust oracle:** `6,529 passed, 0 failed` (`CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`).
- **C parallel sweep:** 62 C-only suites (173 redundant `test_parity_*` / `test_ability_coverage_*` Rust ports pruned 2026-12-25; Trace-v2 is the behavioral gate), via `bash tools/run_all_parallel.sh 6` in devkitPro MSYS2.
- **Trace-v2 corpus (v26b):** 5,999 traces — `4,243 PASS / 753 DIVERGED / 409 PARTIAL / 594 SETUP_ONLY` (`M btype`, `PF`, `REV`, `fire_idx` with `card_no@rid`, `activate_idx`, `SelectPosition` channel translation, and `R recalc` for direct `recalculate_constants()` calls). `ops_skipped = 0`, `actions_ok = 28,630`. The `594 SETUP_ONLY` are pure fixture/JSON tests with zero `A`/`R`/`AR`/`CHECK`/`X` ops. See `docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md`.
- **Measured Amiga ELF (`platforms/amiga/output/rabuka.elf`):**
  - `.text` **586 KB**, `.rodata` **59 KB** (total **645 KB**)
  - `.bss` **110.9 KB** (`GameState` 43.2 KB + `[4096]` static tables ~35 KB + misc)
  - Runtime heap: `cards.bin` **729 KB** loaded whole into RAM + **409 KB** 32-match heap leak (`match_soak`).

---

## 2. Why GBA Rust Fits in 256 KB RAM (The Actual Blueprint)

A match of Love Live! OCG only has **144 card instances** (2 × 60 main + 2 × 12 energy). Its true runtime state is a few kilobytes.

The Rust engine **already runs all 1,143 abilities on GBA (256 KB EWRAM)** *without* rewriting abilities into a new VM, because GBA does five things the C port does not yet do:
1. **XIP from ROM:** `.text`, `abilities.bin` (112 KB), and the string table live in cart ROM (0 B RAM). One ability is decoded on demand and immediately freed.
2. **Deck-only cards (`compact_card_data` + `compact_cards`):** only the ~30–50 distinct cards in the two active decks are loaded into RAM, with all display text stripped (~15 KB vs 729 KB).
3. **Zero log buffers (`LOG_BOUND_RULE = 0`, `LOG_BOUND_STRUCTURED = 0`):** drops ~116 KB of log RAM.
4. **No `[4096]` static `.bss` arrays and no `char[512]` UI strings inside `GameState` / `Choice`.**
5. **Automatic `Drop`:** zero multi-match heap leaks, zero AST keepalive rings.

---

## 3. Ordered Work Plan

Execute in order. Every step deletes bloat and produces an immediate, measured RAM or `.text` drop while keeping all 1,143 abilities working:

### Step 1 — Kill the 1.1 MB heap hogs
1. **`rb_game_destroy(GameState *g)`:** free snapshots, rule log, queue clones, keepalive rings, gained abilities, and reset rules/blade timing. Target: `match_soak` 32-match heap peak **409 KB → <50 KB**.
2. **Deck-only / 16 KB LRU `cards.bin`:** stop malloc'ing all 729 KB of `cards.bin` in `rb_load_cdi()`; keep offset index + 64-slot LRU cache (or load only the two decks' ≤144 cards, matching GBA). Target: **729 KB → <20 KB RAM**.

### Step 2 — Crush `.bss` and `GameState` (`110.9 KB → ~10–15 KB`)
1. **Match-local `uint8_t` card IDs (`0..191` + `uint16_t match_template[192]`):**
   - Shrink every zone array (`deck`, `hand`, `discard`, `energy`, `stage`, `under_member`, `selected_cards`, `moved_this_turn`) 4× (`int` → `uint8_t`).
   - Delete or shrink every `[4096]` static table (`g_card_alias_plus_one` → bake canonical IDs at compile time; `g_ident_n` → `[192]`; `s_opp_cause_fired` → compact ring; `s_str_cache` → remove; `rb_rules_states` → 1 active state).
2. **Zero UI strings inside `RbChoice` / `RbQueueEntry`:** remove embedded `char description[512]` / `description_en[512]` / `description_ja[512]` / `filter_group[64]` from engine state; store numeric enums + ROM IDs and format text only at the UI boundary.
   - *Result:* `.bss + heap` drops below **~40 KB**, fitting **Genesis (64 KB RAM, 4 MB ROM XIP)** with all 1,143 abilities intact.

### Step 3 — Shrink `.text` for RAM-loaded consoles (Amiga 500 / CD-i, `645 KB → ~200–250 KB`)
1. Gate all `fprintf(stderr, ...)` and `getenv("RB_*")` debug logging behind `#ifdef RB_DEBUG_LOG`.
2. Build console targets with `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -ffunction-sections -fdata-sections -Wl,--gc-sections`.
3. **Do NOT delete `flat_isa` as a RAM saving:** it is already compiled out of
   all console builds (`RB_NO_FLAT_ISA` / `CDI_DISC_DATA` / `RB_ROM_STRINGS`),
   so deleting it only changes host parity (138 lowered abilities out of 1,143;
   1,005 sentinels fall through to the AST executor). Instead replace
   string-keyed `extra_k[]`/`extra_v[]` `strcmp` lookups in the one C engine
   with `uint8_t` enums. The real host/console split is tracked as C388 in
   `COMPLAINTS.md` and addressed by `--no-flat-isa` parity verification.

### Step 4 — Trace-v2 Parity Burn-Down
Run `py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c --trace-dir C:\Users\trios\AppData\Local\Temp\rb_trace_parity\traces_det_a --limit 0 --out C:\Users\trios\AppData\Local\Temp\rb_trace_parity\run_latest` and burn down the largest `DIVERGED` clusters against Rust. **Before grinding the thin card+ability tail (159 clusters, 90 singletons), apply §6's shared-spine consolidations** — per-cluster patches keep hitting the same un-unified helpers.

---

## 4. Explicit Anti-Goals (Do Not Re-Propose)

- **No piecemeal Flat ISA lowering (20 abilities at a time):** saves 0 bytes of RAM and 0 bytes of `.text` until 1,143/1,143 are done, and duplicates the entire TCG rules engine.
- **No Rust-on-Saturn (`wasm2c` spike permanently withdrawn):** Saturn uses native C.
- **No C test-harness meta-gate/maintenance work** (`WIFSIGNALED` plumbing, `verdicts/*.json` schema churn, `EXPECTED_GAP` mass burn-down).

---

## 5. General Code Health / Maintenance Debt (Non-Priority)

Recurring patterns observed across `engine_c_wip/src/` (and a few upstream parser quirks) to clean up opportunistically during maintenance:

1. **Linear `extra_k[]`/`extra_v[]` `strcmp` scans & duplicated helpers:** there are **26 separate static definitions** of the same `*_extra(const AbilityEffect *, const char *key)` linear string-map scan across the tree (`choice_effect_extra` + `choice_eff_extra` in `choice.c`, three in `cost.c`, separate copies in `move.c` and `move_missing.c`, etc. — full list in §6.2), repeatedly parsing `"true"`/`"1"` booleans and bilingual strings (`"purple"` vs `"紫ブレード"`). See §6.2 for the consolidation plan.
2. **Unconditional card decode + `snprintf` for disabled logs:** handlers (e.g. `state.c:rb_effect_set_blade_type`) decode full `Card` structs just to format `rule_log` strings, and hundreds of `fprintf(stderr, ...)` / `getenv("RB_*")` debug blocks compile into release builds.
3. **Oversized `RB_MAX_ZONE` (512) stack/heap scratch buffers:** functions declare `int zids[RB_MAX_ZONE]` (2 KB each) even when scanning 3-slot zones (`stage`, `success`), and `draw.c:941` permanently leaks a 48 KB static `unit_names[RB_MAX_ZONE][96]` allocation for a zone capped at 3 cards.
4. **String-tagged runtime dispatch:** temporary-effect expiry checks `strncmp(effect_type, "set_blade_type:", 15)` (`util.c:3643`) and choice reprompts inspect English `description` substrings (`CHOICE_COST_REPROMPT_TAG`) even where numeric enums already exist.
5. **Global mutable selection/resume side-channels:** `g->selected_cards[]`, `g->queue.resume_mode`, and `keepalive` rings substitute for per-entry state, making nested/interleaved triggers fragile and requiring deep-cloning `AbilityEffect` trees.
6. **Upstream parser text/alias bloat (`abilities.json`):** `sequential` steps duplicate the full Japanese `text` on every child node, and fields mix aliases (`"discard"`/`"waitroom"`, `"energy"`/`"energy_zone"`, `"purple"`/`"黄ブレード"`). Normalizing at compile time removes runtime alias checks in both engines.

---

## 6. Structural Debt vs. Rust: Why Per-Card Fixes Only Move 4–11 Traces

*(Audit of 2026-12-26 at `0272d090` (`4,647 PASS / 347 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`). Ledger entries: `COMPLAINTS.md` **C393–C395**.)*

### 6.0 Verdict — is Rust poorly architected, and do we need a big-bang C rewrite?

**Neither.** Rust's core runtime architecture is sound and is already proven in 256 KB EWRAM on GBA with all 1,143 abilities. C's parity grind is self-inflicted: the C port translated Rust's top-level effect/choice functions family-by-family while **stubbing, collapsing, or locally re-implementing the shared primitives those functions depend on** (`CardFilter`, per-entry `AbilityResolver` state, `pending_actions` continuation values, and `ChoiceResult`'s two channels).

- **Rust is NOT the main bottleneck.** Rust has real but local warts (`ChoiceRoute::Raw(String)` string routes in `types.rs:55-62`, an oversized `SelectCard` enum variant, deep-cloning `AbilityEffect` lists on pause, `resolver.rs` at 1,893 lines). Those do **not** cause cross-mechanism divergence: in Rust, a sequential tail, a filter, and a choice answer each have **one canonical representation**.
- **RAM scarcity did not force C's sprawl.** C flattened per-entry resolver state into shared `GameState` globals, raw AST pointers, and string/CSV bags under the belief that Rust's model is too heavy for consoles. §2 already refutes that for GBA (256 KB EWRAM running Rust's actual `Vec<AbilityEffect>` + per-entry `Box<AbilityResolver>` model). Ironically, C's "low-RAM" shortcuts cost **more** code (9,874-line `choice.c`, 26 duplicate `*_extra` helpers, a manual GC pin pool) and large inline buffers (`RbChoice` ~3.6 KB, `char description[512]` strings).
- **Do NOT do a big-bang rewrite of C.** 4,647 traces currently PASS: `choice.c`, `move.c`, `condition.c`, etc. encode thousands of correct rules edge cases. Throwing them away forfeits those passes and stalls parity for weeks.
- **Do medium-sized, strangler-style spine refactors of C.** Replace one shared primitive at a time behind a single chokepoint, migrate producers/callers incrementally with the 5,999-trace sweep + C host gate green after each commit, and **delete the old mechanism once its call-site count reaches zero** (verified by grep, the same discipline used for the `rabuka.h` RAM tombstones). The goal is to make whole divergence classes impossible by construction, not to patch their 50th symptom.

### 6.1 Spine 1 — Continuation state: 3 competing models → one owned `pending_actions` value list (C393)

**What C does today (three overlapping mechanisms):**
1. **Raw AST pointer continuations:** `resume_parent` / `resume_child` (`rabuka.h:1817-1818`) plus the `resume_outer_parent[16]` / `resume_outer_child[16]` stack added in `58105a45` (`rabuka.h:1897-1898`). Hard depth-16 ceiling; pointers point into decoded AST trees whose lifetimes are not owned by the pointer holder (see lifetime hazard comments at `engine.c:1620-1629`).
2. **Owned deep-clone list (parallel path):** queue-entry `pending_actions[]` + parallel `pending_actions_ran[]` run flags (`rabuka.h:1497-1507`), with its own ownership contract and `rb_ledger_effect_alloc/freed` tracking.
3. **Shared mode + scratch globals:** `resume_mode` (0..4) plus ~40 `resume_*` fields on `GameState::queue` (`rabuka.h:1773-1880`: `resume_eff`, `deferred`, `resume_after_look`, `target_selection_eff`, `resume_draw_*`, `resume_move_*`, etc.). `resume_host` is overloaded for activating card, placed card, and fallback identity — `choice.c:9405-9435` documents three separate wrong-seat/wrong-card bugs from callers guessing its meaning.

**Cost of that choice:**
- To stop raw pointers from dangling across nested re-entry and queue drains, C runs a **manual garbage-collection pin table** `g_seq_keep[64]` with `pinned`/`stale`/`frame` slots and `seq_keep_reachable()` (`compound.c:100-125`).
- Continuation state **is not a value**, so `SYNC` / `load_block` in `trace_replay.c` cannot import it. That is the root reason behind the 411 `PARTIAL` (`trace_replay.c:1263` blocks `expect_block && prompt_missing` whenever `SYNC` left a non-`none` `PD`), the 6 remaining `pending expected SelectCard` check failures, and ~1,379 resyncs (extends C391).
- Sequential pause logic itself is duplicated: `engine.c:538-750` (`rb_execute_effect_ex` pre-order child walk + `entry_park` guard + `resume_parent` save), `compound.c` (`g_seq_keep` sequential loop), and `ability_queue.c` (`rb_queue_resume_pending_actions`).

**Rust's canonical shape:**
- `entry.pending_actions: Vec<AbilityEffect>` on the queue entry (`queue.rs:149`), drained by **`resume_pending_actions` (`choice/mod.rs:125-179`, ~55 lines)**: loop over `pending`; run `execute_effect`; if a new choice opens, call `requeue_remaining_after_choice`.
- **Nesting without a pointer stack:** `requeue_remaining_after_choice` (`choice/mod.rs:95-121`) takes whatever the inner step already parked in `pending_actions` (`[A2, A3]`) and appends the outer loop's remainder (`[B, C]`), yielding `[A2, A3, B, C]`. Inner remainder always runs before outer tail; nesting depth is unbounded; there are **zero raw AST continuation pointers** and nothing for a GC pin table to protect.

**Wholesale refactor (strangler, 3–4 commits):**
1. Port `requeue_remaining_after_choice` + Rust `pause.rs` semantics into ONE canonical C drain loop (`rb_queue_resume_pending_actions` reshaped as an exact twin of `choice/mod.rs:125-179`). Store continuation elements as owned `AbilityEffect` values in fixed per-entry pool/arena slots (no heap `Vec` growth on consoles; size the pool from measured peak `pending_actions` across the corpus, using `engine.c`'s existing peak-telemetry infrastructure).
2. Convert sequential/compound/look/conditional tails to park into `entry.pending_actions` **instead of** setting `resume_parent`/`resume_child`. Migrate family-by-family (`sequential`/`conditional` first, then `look`, `position_change`, cost tails). After each family, grep that no producer in that family still writes `resume_parent`/`resume_child`.
3. Once `resume_parent`/`resume_child`/`resume_outer_*` have zero writers, **delete** them along with `g_seq_keep` and the obsolete `resume_*` scratch fields (most of which exist only to patch around non-value continuations). Shrinks both `.text` and `sizeof(GameState)`.

### 6.2 Spine 2 — Filters: 26 duplicate `extra` readers + ad-hoc CSV matching → one `RbCardFilter` matcher (C394)

**Measured sprawl:**
- **2,977 `strcmp` calls** in `engine_c_wip/src/` (**2,402** in `src/ability/`), **191 `n_extra` sites**, and **48 non-reentrant `strtok` calls** (global-cursor state clobbered if any predicate/helper called inside a token loop calls `strtok` again).
- **26 static definitions** of the same linear `extra_k` lookup helper (`choice_effect_extra` at `choice.c:129`, `choice_eff_extra` at `choice.c:6341`, `eff_extra` at `compound.c:33`, `cost.c:171`, `cr_eff_extra` at `cost.c:3450`, `d_extra` at `describe.c:372`, `dc_extra` at `dynamic_count.c:380`, `gain_extra` at `ability.c:387`, `effect_extra` at `ability_effects.c:7` and `executor.c:144`, `custom_extra` at `custom.c:90`, `draw_extra` at `draw.c:167`, `look_extra` at `look.c:133`, `misc.c` `eff_extra` at `:54`, `cmf_extra` at `move.c:227` and `move_missing.c:648`, `r_extra` at `rules.c:191`, `sc_extra` at `score.c:35`, `s_eff_extra` at `state.c:2491`, `resolver.c` `eff_extra` at `:94`, `util.c` `eff_extra` at `:293`, `fx_extra` at `core/card.c:912`, `cost_extra` at `modifiers.c:2176`, `setup_effect_extra` at `game_setup.c:299`, `ptc_effect_extra` at `phase.c:1294`, `cextra` at `triggers.c:1113`).
- Values in `extra_v[]` are heap strings (`vm.c` `rb_strdup`) with ad-hoc ownership: e.g. `choice.c:4631-4633` frees/replaces `e->extra_v[i]` in place, while `cost.c:3204` writes `(char *)k_false` (a string literal cast to `char *`) into `committed.extra_v[i]` — an immediate `free()`/double-free hazard if a shallow copy of `committed` is cleaned up.
- Because fields are in string `extra` bags rather than typed filter structs, callers hand-scan for whichever keys they remember: `collect_stage_candidates` (`misc.c:443-620`) manually scans `extra_k` for `cost_limit` (`:549-555`) and `blade_limit` (`:587-592`) via `atoi`/`strcmp`, uses loose whole-CSV `rb_card_matches_group_str` for `group_names`, and calls `rb_card_matches_characters` for `characters` — partially bypassing the existing `RbCardFilter` (`rb_effect_filter_subset` / `rb_count_matching_filter`) that it *does* use 50 lines away in `calculate_gain_multiplier` (`misc.c:640-643`).
- `RbCardFilter` is itself bypassed elsewhere because its list handling is wrong (`group_names` compared as one whole CSV string — documented at `dynamic_count.c:409` and `ability_effects.c:628`); `build_filter` (`vm.c:2938`) is a dead ABI stub. Even `decode_extra_value` (`vm.c:204-241`) comma-joins string arrays and quotes tokens containing `,` or `"`, while `rb_card_matches_characters` (`util.c:805`) splits with plain `strtok(buf, ",")` (ignoring CSV quotes).
- **The 60-suite C gate actively blocks fixing this:** `misc.c:525-545` documents keeping a known-wrong whole-CSV `group_names` comparison because legacy C tests (`parity_gain_delta`, `parity_blades2`) were green by accident and fixing the matcher turned 5 cases RED in isolated A/B.

**Rust's canonical shape:**
- One `CardFilter<'a>` + `CardFilter::from_effect` + `matches(card)` / `matches_with_mods(card, mods)` (`engine/src/ability/util/filter.rs`). Fields are typed lists (`groups: Option<&[String]>`, `characters: Option<&Vec<String>>`, `exclude_group_names`, etc.), not CSV strings.
- `characters` match (`predicates.rs:859-878`) splits `card.name_key` on `&` and uses `part.contains(cn)` with needles pre-squashed by `parser_utils.squash_name_needles` at generation time — no runtime whitespace mismatch (`"唐 可可"` vs `"唐可可"`) and no separator-spanning false match.
- Printed vs current cost is an **explicit parameter** (`mods: Option<&Modifiers>`), encoding Q298/Q304 in one place rather than being re-decided at 20 call sites.

**Wholesale refactor (2–3 commits):**
1. Fix `RbCardFilter` itself: store/compare `group_names` and `exclude_group_names` as multi-element lists (match any-of-list like Rust `check_group`), split `characters`/`exclude_characters` on commas respecting quotes and squash **both** card-name parts and needles (or store squashed `name_key` parts once per card at load), and encode `cost_mode` (`printed` vs `current`) + `original_value` explicitly on `RbCardFilter`.
2. Route **all** card-filtering entry points through `rb_card_matches_filter(g, cid, &f, mode)` and `rb_collect_matching(g, pool, n, &f, out)`: start with `collect_stage_candidates` (`misc.c`), `move.c`'s candidate collectors, `look.c`, `state.c`, `dynamic_count.c`, and `choice.c`'s candidate filter blocks, deleting their local `cost_limit`/`blade_limit`/`group`/`characters` loops. Replace all `strtok` uses with cursor-based scanning.
3. When legacy C tests go RED because they pinned the C bug: **audit each red test against Rust's behavior on the same input and fix the test in the same commit** with a comment citing the Rust file/line. Never leave a shared primitive broken to protect an accidental green.
4. Later (optional code-size/RAM cleanup): promote the most-used `extra_k` keys to typed fields on `AbilityEffect` (or `uint8_t` key enums at decode time per Step 3 item 3) and collapse the 26 `*_extra` readers into one `rb_effect_extra` function.

### 6.3 Spine 3 — `Choice` identity & `ChoiceResult` channels: collapsed `int` API → explicit two-channel struct (C395)

**What C does today:**
- C overloads `RbChoice.kind` + `target` strings to stand for different Rust `Choice` variants. The parity harness must **reverse-engineer** which Rust variant C meant (`trace_replay.c:586-610`, `tr2_pd_body`): `RB_CHOICE_SELECT_NUMBER` → `SelectTarget:0`, `RB_CHOICE_SELECT_AUTO_ABILITY` with `n_auto_options==0` → `SelectLiveSuccess:0`, `RB_CHOICE_SELECT_CARD` with `target=="select_live_success"` → `SelectLiveSuccess:0`. Answer code in `trace_replay.c` and `choice.c` repeats the same `kind`/`target` heuristics.
- Rust answers carry **two separate optional channels** (`ChoiceResult` in `turn/actions/mod.rs:1443-1520`): `card_id: Option<i16>` and `card_indices: Option<SmallVec>`, with variant-specific precedence (position reads `card_indices` as an ordinal into the offered CSV; generated position actions read global slot `0/1/2` on `card_id`; `SelectAutoAbility` reads only `card_id`; `SelectLiveSuccess` uses global slot on `card_id`).
- C collapses this into `rb_resume_with_choice(g, int selected_idx)` and `rb_resume_with_choice_indices(g, idx, n)`. Consequently `trace_replay.c:915-990` (`exec_a` `A select`/`A resume`) contains ~90 lines of channel guessing — including parsing `ch->target` CSV (`left,center,right`, plus `left_side` aliases) to translate a global slot into an ordinal — and engine callers must guess the same encodings.

**Wholesale refactor (1–2 commits):**
1. Add an explicit `rb_choice_type_t rust_kind` (or `uint8_t`) to `RbChoice`, 1:1 with Rust's `Choice` variants, **assigned at prompt creation** — `tr2_pd_body`, `exec_a`, and `test_pending_choice_type` read `rust_kind` directly and the heuristic reverse-mapping blocks are deleted.
2. Add `typedef struct { int card_id; int n_indices; int indices[64]; } RbChoiceResult` (`card_id < 0` = `None`, `n_indices < 0` = `None` channel absent) and **one** `rb_provide_choice_result(GameState *g, const RbChoiceResult *cr)` implementing Rust's `build_choice_result_*` channel precedence. Keep `rb_resume_with_choice(g, int)` as a thin wrapper during migration, then migrate engine callers and shrink `trace_replay.c` `A select`/`A resume` to pure struct packing (`sel` → `card_id`, `csv` → `card_indices`). This directly reduces `prompt_mismatch` (119) / `PF` noise and eliminates a whole family of wrong-channel answer bugs.

### 6.4 Parallel engines, movement twins, and module globals

1. **AST-only on host too (`flat_isa` retirement from active builds):**
   - T0 proved AST (`RB_NO_FLAT_ISA`) produces **metric-for-metric and per-trace identical results** to host's hybrid `flat_isa`+AST dispatch across all 5,999 traces (`docs/NEXT_WORK_HANDOFF.md` T0). All 138 lowered abilities equal AST.
   - Every console build already compiles `flat_isa` out (`CDI_DISC_DATA`, `RB_ROM_STRINGS`, `RB_NO_FLAT_ISA`).
   - Yet host runs `flat_isa` first (`game_state_abilities.c:4609-4622`), which keeps `compile_flat_isa.py`, `flat_isa_gen.c`, `global_aidx`, and the five-namespace ability-identity ambiguity (`C392`) alive in host debugging. Step 3 item 3 already rejects deleting `flat_isa` *as a RAM saving* — the point here is different: **running host AST-only removes a dispatch dimension from bug reports** at zero console cost. Build host lib/test targets with `-DRB_NO_FLAT_ISA` (or `-DRB_HOST_AST_ONLY` wired to the same branch) and treat `flat_isa` as frozen legacy code (do not maintain it; only remove source files once CI covers `--no-flat-isa` — C389).
2. **One `move_cards` primitive; merge movement twins:**
   - Reveal-snapshot purge (`6a8dd5fd`) had to be patched into **two** C `move_cards` twins, and only landed after 6 traces failed. `move.c` (4,692 lines) and `move_missing.c` (736 lines) split `move_cards` logic and duplicate `cmf_extra` (`move.c:227` vs `move_missing.c:648`).
   - Route every card zone transfer through one physical primitive (single place that updates bags, purges reveal snapshots, updates movement ledgers/`n_recently_moved`, and emits movement events). Merge `move_missing.c` into `move.c` and delete its duplicate helpers. Same rule for target/candidate collection (one pool builder per zone, filtered by `RbCardFilter`, never a bespoke loop per action file).
3. **Eliminate/centralize the 181 file-scope mutable `static` globals:**
   - Counted `^static` non-const non-function declarations across `src/*.c`: **181** (e.g. `s_pos_plan`/`s_pos_plan_n`, `s_order_cards`/`s_order_n`, `s_discard_def_reprompt`, `s_selection_area` in `choice.c`; `s_cost_parked`, `s_seq_cost_resume`, `s_pending_energy_payment` in `cost.c`; `g_current_ability`, `g_activating_card_id` in `resolver.c`; `g_cancel_remaining_commands` in `compound.c`; `s_deck_refresh_pending` in `modifiers.c`).
   - Because they live outside `GameState`, `SYNC` does not serialize them and `test_game_new()` / `rb_game_init()` only reset them if someone remembered to wire a manual reset (already caused the `s_deck_refresh_pending` "passes standalone, fails in batch" regression on 2026-12-26).
   - **Fix:** move gameplay-meaningful globals into a single `RbEngineTransients` sub-struct inside `GameState` (so `test_game_new`/`memset`-style init and `rb_game_destroy` cover them automatically), and provide one `rb_reset_transients(GameState*)` for genuine module-static remainders, called from `rb_game_init`, `test_game_new`, and `load_block` (on every `SYNC` and resync). That eliminates cross-trace bleed and phantom singleton clusters.

### 6.5 How consolidation unlocks M5 (411 `PARTIAL`) cleanly — not by loosening the gate

Once Spine 1 (`pending_actions` as values on an entry) and Spine 3 (explicit `rust_kind` + two-channel `ChoiceResult`) exist, C's open prompt + continuation are **serializable values** — which they are not today.

Add to Rust's `canonical_lines` / `SYNC` block (`engine/tests/helpers/trace.rs:475-525`, already emitting `PD`/`PF`):
- `PJ <json>`: `state.get_pending_choice_json()` (**already implemented**, used at `trace.rs:501`) plus `choice_card_no` route and entry flags (`cost_paid`, `effect_started`, `optional_cost_result`, `activating_card`).
- `PA <hex-or-base64>`: `entry.pending_actions` encoded in the **existing `TAG_OBJECT_VARIANT` tagged-tree bytecode format** produced by `cards/compile_abilities.py` (the exact format `vm.c` already decodes). Strings can reference inline UTF-8 or appended string entries via a small self-contained slice decoder in `vm.c` — no new C AST parser needed.

In `trace_replay.c::load_block`, import those into `g->queue.entries[0]` + `g->queue.pending` + `entry.pending_actions` and clear `prompt_missing`. Then `A select` / `A resume` genuinely execute C's continuation and are verified by the following `S` block (never counted as pass on skipped ops). **Expect PARTIAL → DIVERGED conversions initially** — measure success by `actions_ok` and total non-PARTIAL/non-SETUP_ONLY coverage, not by expecting +400 PASS on day one. This is real engine-state import (M5 in `NEXT_WORK_HANDOFF.md`), not test-gate schema churn.

### 6.6 Measured priority check (2026-12-26, `m4_kokoro` corpus) — what NOT to refactor right now

Measured directly from `C:/Users/trios/AppData/Local/Temp/rb_trace_parity/m4_kokoro/summary.json` (`4,647 PASS / 347 DIVERGED`) and `semantic_analysis.json`:

- **The C engine's traced execution is already 98% correct at block granularity.** `actions_ok=29,547` vs `actions_fail=586` (98.05% match line-for-line on traced `A`/`R` transitions). Even **inside the 347 DIVERGED traces**, 9,477 / 10,063 action blocks (94.2%) pass, and **290 of 347 fail only 1–2 blocks** out of the whole trace (then resync and pass everything after). Only 6 traces fail ≥6 blocks.
- **Therefore the remaining 347 are NOT substrate rot — they are ~586 local decision forks.** Rewriting the substrate underneath 29,547 working blocks carries large regression risk for small expected gains.
- **Explicit control experiment already run:** `58105a45` fixed genuine nested-continuation stack ordering (adding `resume_outer_parent/child[16]`) + success-zone legality and gained **+10 traces**. That is strong empirical evidence that raw-pointer continuation nesting is **not** the cause of the bulk of the 347.

**Consequences — revised priority over the earlier Wave A–D draft:**

1. **DO NOT run Wave C (§6.1 `pending_actions` continuation rewrite) now.** Multi-hour/day refactor of the code producing 29,547 passing blocks, with empirical prior from `58105a45` pointing at ~10–20 traces of payoff. Keep §6.1 only as background context; revisit **only** if a first-diff autopsy shows ≥25–30 traces caused by wrong-parent/wrong-tail pointer resumption.
2. **DO NOT run Wave B (§6.3 `RbChoiceResult` API rewrite) for trace gain.** `trace_replay.c` already translates most channels, so cleanup mostly moves existing compensations. Only add `rust_kind` if needed for diagnostic clarity.
3. **DO NOT run Wave D (§6.5 / M5 `SYNC` queue import) to improve PASS.** Prompts in those 388 `PARTIAL` traces came from **untraced fixture setup C never executed**. Even with `PJ` + `PA` import, `SYNC` lacks hidden per-resolution context (`looked_at_cards`, `previous_selected`/`reference_card` history, etc.), so many `PARTIAL` will convert to fresh `DIVERGED` (count goes UP, PASS barely moves). Treat M5 as a long-term coverage-expansion project after `DIVERGED` is low (e.g. <100), never as a parity-burn-down shortcut.
4. **Shrink Wave A to only its 2-file filter core + measured static check:**
   - Fix `RbCardFilter`'s multi-value `group_names` list matching and quote-aware CSV splitting + both-sides squashing in `rb_card_matches_characters` (`util.c:787-813`) and its immediate callers — **do NOT migrate all 26 `*_extra` loops across 14 files** (`PF` is only 31 first-diffs; count-only `SelectCard:N` vs `SelectCard:M` appears in **only 8 traces total**). Also audit/fix the 2 C tests pinning whole-CSV `group_names` (`misc.c:525-545`).
   - Do **not** refactor 181 module statics blindly for parity. First run a 5-minute **order-dependence test**: replay the same cached corpus with reversed/shuffled trace order vs normal order. If <5 traces change status without code changes, cross-trace static bleed is negligible for parity — drop that work (or do it purely as RAM/hygiene).
   - Host AST-only default (§6.4.1) is worth doing as **risk/CI hygiene** (already proven 0 per-trace diffs in T0), **not** as a trace-gain measure (it flips 0 traces by definition).

**What to do instead — bounded, falsifiable 30–90 minute policy/mechanism bets with measured upper bounds:**
- **Mandatory pre-check (10 seconds, zero edits):** compute the candidate's **upper bound** from `summary.json` = number of `DIVERGED` traces where the target pattern is in the **first failing block** (or strongly causal before the first `Z`/`M`/`PD` diff), weighted by `actions_fail <= 2`. Report `diverged / traces` and `pass` from `feature_fail_rates` too (high lift with 300+ PASS traces = high regression risk). Never spend >2 hours on a bet with upper bound <25 unless explicitly chosen as a stepping stone. Time-box each attempt to **90 minutes**; if it doesn't cleanly beat ~10 traces net (or 0 regressions), stop and bank what works.
- **Concrete bounded pockets measured on `m4_kokoro`:**
  - **`SelectAutoAbility` ordering prompt is explicitly DISABLED in C** (`game_state_abilities.c:3945` comment: "`SelectAutoAbility` prompt stays disabled in `rb_process_player_abilities`" because `rb_resolver_handle_auto_ability_selection` in `choice.c` omits Rust's `process_current_ability()` call — an exported helper was added for `choice.c` and **never called**). Meanwhile C resolves auto-abilities silently in queue order where Rust prompts. Measured bound: **34 diverged traces mention `SelectAutoAbility` in diffs; 19 have expected `PD SelectAutoAbility` on first diff (16 with ≤2 failed blocks)**. Cost: 1–2 hours in `choice.c`/`ability_queue.c`/`game_state_abilities.c` mirroring `turn/actions/mod.rs:1229-1245`. Falsifiable, bounded, easy A/B.
  - **Other measured 9–15-trace high-lift pockets** (check sub-causes on 3 examples before editing): `position_compare` 14/57 (lift 4.25), `temporal_scope` 14/58 (lift 4.17), `cost:path=discard->deck_bottom` 14/47 (lift 5.15), `reference_card` 13/35 (lift 6.42), `min_count` 7/19 (lift 6.37). Each is a single-mechanism lookup/field-plumbing fix, not a system refactor.
  - **Avoid broad-field bets for now:** `extra_key=max` (77 diverged but **497 PASS**) and `extra_key=negation` (59 diverged, **309 PASS**) touch too many working traces — poor risk/reward until narrower sub-features are isolated.

- **T1 `uint8_t` card IDs vs parity order:** regardless of which parity strategy runs, avoid running T1 simultaneously with any continuation/choice struct change. T1 rewrites every `cid` width and `RbChoice` layout at once; keep it as its own standalone mechanical commit once parity structs are stable.

**Standing guardrails (apply to all work):**
- Every commit must pass: full 5,999-trace replay (`run_rust_trace_parity.py --skip-cargo ...`) and host C gate in devkitPro MSYS2 (`bash tools/run_all_parallel.sh 4` — if a red C test pinned a known C bug, audit vs Rust and fix the test with citation in the same commit). Check `sizeof(GameState)` / RAM profile for any struct changes.
- No loosening of `S`-block or `CHECK` comparison, no `EXPECTED_GAP`/whitelist mass additions, no big-bang `choice.c` rewrite.

---

## 7. Source-Fidelity Work Order (Active Parity Method — owner-approved 2026-12-26)

**Principle:** the goal is to rewrite the engine in C so that **C ≡ Rust by construction** on shared engine mechanisms — not to chase trace diff tags one card at a time. Trace-v2 remains the fast, authoritative referee (~30,000 full-state transitions per run, far superior to hand-porting 6,000 Rust tests), **but a trace diff tag is a symptom, not a work item.** Where C diverges, port Rust's shared helper/module faithfully and let untested cards inherit the fix.

### 7.1 The 3-question shared-core audit (apply per Rust shared module, before looking at card clusters)
1. **Struct/state present?** Does C hold Rust's runtime state for this mechanism (`step_results`, selection pool, queue entry flags, modifiers, etc.)?
2. **Live writers AND readers?** Grep callers of every struct/function **outside the `.c` file that defines it**. Dead implementations in `types.c` count as *absent* (this audit found all `rb_step_state_*` and `rb_value_ref_*` have 0 external callers).
3. **Guards & order match Rust 1:1?** Port Rust's exact conditions, merge semantics, and reset boundaries — do not approximate with string-keyed `extra_k` heuristics.

### 7.2 First target — wire C's dead cross-step variable table (`step_results` / `ValueRef`)
- **Rust truth:** `engine/src/ability/compound/post_step.rs:65-102` (`record_step_output`), `types.rs` `StepState`/`StepOutput`/`ValueRef`, and `sequential.rs` step loop (`id_any()`, `ref:` references, clearing boundary at top-level sequential start, `last_draw_count` reset, merge of `cards` from `selection.cards` → `moved_cards` → `looked_at_cards` → `revealed_cards`, and `value` from `last_draw_count`).
- **C today:**
  - `src/ability/types.c:285-345` already implements `RbStepState` (`rb_step_state_init/record/record_value/get/clear`, `rb_step_output_merge`) and `types.c` `rb_value_ref_init_*` — **zero callers outside `types.c`**.
  - `src/ability/compound.c:484` has only a placeholder comment `/* clear step_results at top of every sequential */` above `g->last_draw_count = 0;`.
  - Instead of `step_results`, ~31 ad-hoc string checks for `reference_card` / `previous_selected` / `previous_moved` are scattered across `ability/*.c` (`condition.c`, `ability_effects.c`, `dynamic_count.c`, `modifiers.c`, etc.).
- **Work:** add a fixed-capacity `RbStepState` (sized within RAM budget; update `RB_GAMESTATE_BYTES_PINNED` and console `.bss`/`.data` checks) to resolution state; clear per Rust's boundary; record after each step per `record_step_output`; route `ref:` / step-id `ValueRef` and existing `reference_card` lookups to read from it **while preserving Rust's distinct `previous_selected` / `previous_moved` semantics** (do not conflate named `ref:` with movement-history sources — check each `ref` tag against Rust's `ValueRef` enum).
- **Acceptance:** grep proves non-zero external callers for `rb_step_state_record`, `rb_step_state_clear`, and `rb_step_state_get`; `RB_GAMESTATE_BYTES_PINNED` updated deliberately; full 5,999-trace sweep gains exceed losses with 0 CRASH; C host gate `bash tools/run_all_parallel.sh 4` green (audit any red C test vs Rust before touching it).

### 7.3 Next items in the source-fidelity queue (ordered by evidence so far)
1. **`SelectAutoAbility` Rule 9.5.3.2 prompt enablement** (`turn/actions/mod.rs:1229-1245` vs `game_state_abilities.c:3935-3955,5545-5600` + `choice.c` `rb_resolver_handle_auto_ability_selection`): C explicitly disabled the prompt because `process_current_ability`-equivalent is never called after promoting the chosen entry. Wire the missing call(s) and re-enable per Rust, measuring gains vs `SelectAutoAbility`-touching traces (measured bound: 34 diverged traces mention it, 19 on first diff).
2. **Tighten Trace-v2 blind spots in ISOLATED measurement commits (never bundled with engine gains):**
   - `trace_replay.c::normalize_line` currently drops `TM`, `CL`, `AH`, `AP`, `PC` on **all** blocks (`:539-550`) with comments admitting C's `moved_this_turn` bitset and `CL` ledger shapes don't match Rust. Measure a strict run comparing `CL`/`AH`/`AP`/`PC` (and `TM` once C's movement ledger is a faithful port of `cards_moved_this_turn` events rather than a bitset approximation) to quantify how many of the 4,647 PASS hide ledger drift. Fix C's ledger logic in the engine (do **not** re-hide lines to keep PASS high).
   - `normalize_line` strips `@rust_id` from `Z`/`ST`/`U`/`REV` tokens — measure an instance-exact run to expose physical-copy swaps invisible today.
   - Keep `PD`/`PF` checks strict on non-SYNC blocks; never loosen `CHECK` or `S`-block comparison to manufacture gains.

### 7.4 Standing rules for this work order
- **Environment:** all C builds/tests in devkitPro MSYS2 (`C:/devkitPro/msys2/usr/bin/bash.exe -lc`), `bash tools/run_all_parallel.sh 4` (4 workers max), `rm -rf /tmp/rb_test_cache` after any `include/*.h` edit. Never run `cargo check`/`cargo build`; full Rust gate only if Rust sources change.
- **Commits:** one shared mechanism per commit; commit only green milestones; commit doc updates separately from engine changes. Keep baseline comparison runs on the same C profile (`host` default matches `m4_kokoro` `4,647 PASS / 347 DIVERGED`; `--no-flat-isa` AST profile also checked when touching sequential/choice paths so AST console parity doesn't silently regress).
