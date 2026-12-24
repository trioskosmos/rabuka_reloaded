# C port status 窶・what was done, what remains

> **ROLE OF THIS FILE (2026-12-24):** chronological journal, newest entries at the
> bottom. Older "Still open" lines below are frequently fixed later (e.g. Q353) —
> verify against git log and the C gate. **The single canonical ordered plan is
> `../docs/C_PORT_MASTER_PLAN.md`** (feature gating for low RAM, trace-replay parity,
> and full conversion considerations).

Written 2026-12-16. Scope per instruction: (1) make the C engine equivalent to
the Rust engine for all abilities, (2) ship one platform port that cannot be
done in Rust. The Jaguar is that port (68000/m68k-elf-gcc; Rust has no stable
m68k target and the root Rust Jaguar port is a stub).

## 2026-12-18 continuation

Census at the start of this session (full `make run-all-tests`, 181 suites):
**61 PASSED / 120 RED / 0 INCONCLUSIVE**. The corpus had moved again, so the
data layer was re-synced first (C-side only: gen_from_rs/gen_bytecode now read
the canonical `engine/src/ability/abilities_gen.rs` and
`platforms/snes/bytecode_data.c`, and the Makefile blob pins moved).

Fixed and measured since that census (targeted suite runs):

| Suite | Before | After | Root cause fixed |
|---|---|---|---|
| `describe_golden` | 383 fails | **GREEN** (1600 checks) | golden fixture was one generation stale; regenerated from the Rust dump by `full_text` alignment (new `tools/gen_describe_golden.py`), not by index |
| `parity_sequential` | 135 fails | 72 | move effects ignored `dynamic_count`; `those_cards` ignored count; optional zone-cost gate covered only Stage; accepted zone cost never ran the move; cost-move had no deck_top/bottom destination; `cost_total` read only the drain-reset `recently_moved`. Cost-total branch cases compared the ABSOLUTE deck size against growth (now `n - deck_before`, as Rust does); Q226 waitroom expectation corrected to 1 + 2 milled |
| `parity_mill_deck` | 57 fails | 44 | `conditional_on_optional` answer path never routed the chosen branch; `those_cards` counted; `card_property` was written into `ability_filter` |
| `parity_blade_under` | 51 fails | 1 case (2 result lines) | constant pass ignored `all` / `requires_under_card`; per-unit under-card count had no filter or distinct dedupe (joint-aware for `card_name`); under-host prompt never reached its answer arm (`resume_mode`/`pending.target`). OPEN: `EXTRA_two_shizuku_instances_scoped_to_their_own_under_cards` is C-authored (no Rust twin in the corpus); the per-host counts both resolve 1 but the blade apply widens to both instances (`lim` suppresses the `final_count` truncation when the global selection pool is non-empty, misc.c apply_blade_resource vs resource.rs:1622-1636 which keys on the per-effect `all_selected`). Settling it needs the per-effect selection context, not the global pool. |
| `parity_search_reorder` | 97 fails | 23 | surplus-heart condition ignored the live-clearance snapshot and `delta`; activation costs on the inline activation path were classified as non-activation because no queue entry exists there (`g->activation_act` is now the explicit flag) |
| `parity_under_member` | 81 fails | **GREEN** | any-number under-member answers passed card ids where bag indices were required and ignored the prompt destination (now `rb_move_from_under_member` + the Rust re-prompt); the deferred 縺昴≧縺励◆蝣ｴ蜷・gate re-armed on every answer instead of consuming on the first (now persisted as `RbQueueEntry.deferred_gate_consumed`); the inline activation wrapper never parked a MANDATORY cost prompt, so the effect after the cost was lost; parked actions ran as the answering seat instead of the entry owner; `member_has_resource_under` condition was absent; baton-touch recycled under-energy to the waitroom instead of the energy deck; per-unit under-name heart grants widened to every matching member instead of the host. Last case: the H1 live-success fixture was a stale copy of the Rust test (one member / 1 energy); updated to the current Rust board (two abilityless CatChu! members, 3 distinct energy seeds) and its EXPECTED_GAP checks replaced by the oracle's real assertions |

Prioritised remaining work (re-ranked from the fresh census; a full sweep
re-run after the next batch will re-rank again):

1. `parity_under_member` / `parity_blade_under` (81 / 50): under-card placement
   and per-under-card blade/per-unit target selection; `distinct: card_name`
   dedupe is ignored (`[GAIN_TGT] same_name=0`).
2. Continuation architecture: the C parks ONE `resume_parent`/`resume_child`
   pair where Rust keeps a pending-action LIST that `save_remaining_actions`
   EXTENDS. STEP LANDED 2026-12-18: the park block in engine.c now also
   extends the entry's OWNED pending list (`rb_queue_extend_pending_actions`,
   Rust queue.rs:521) from every stalled frame, innermost first, and
   `rb_resolver_continue_siblings` already consumes that list before the
   single-slot fallback. MEASURED NEUTRAL on the four most resume-sensitive
   suites (parity_under_member 39, parity_sequential 80, parity_queue_resume 5,
   parity_cce_gaps 48 -- identical before/after), so it is safe but not yet the
   whole fix. What is still missing: the answer arms that take/clear the list
   before the continuation runs, and the per-effect selection context
   (`all_selected`) that Rust uses where the C reads the global selection pool.
   Symptoms it must close: the cost's remaining legs / the effect after a cost
   are dropped (parity_search_reorder honoka 8, kasumi 5, wien 4) and
   `repeat_procedure` state is lost across a prompt round-trip
   (parity_sequential E family).
   CONCRETE TRACE 2026-12-18 (parity_under_member
   activation_reveals_same_name_hand_member_and_moves_it_under_self): the
   reveal cost opens its prompt with NO queue entry at all
   (`[RESUME_CAPTURE] cur=0 n=0`), so the owned pending list has no owner on the
   inline path, and compound.c's inner save_remaining takes the single
   `resume_parent` slot first (first writer wins) -- the activation wrapper's
   effect child is never parked and never resumed when the reveal answer
   clears. Needs the pending-action mechanism to work without a queue entry
   (stack on the kept-alive activation tree) or the inline path to always have
   an entry, as Rust does.
3. `parity_search_reorder` / `parity_draw_flat` / `parity_look_per_card`:
   deck arithmetic after search/shuffle/draw.4. `parity_small_clusters` / `parity_conditional_gated` /
   `parity_condition_and_effect`: condition verdicts.
5. `parity_cost_discount` / `parity_cost_and_effect`: energy actually charged
   and per-unit reductions.
6. `parity_hearts_live_start` / `parity_live_total` / `parity_required_hearts`:
   heart totals and constant bonuses.
7. `parity_target_player` / `parity_full_round2` / `parity_area_move`:
   opponent-seat prompt routing and position moves.
8. `parity_jidou_*` / `parity_wave1*` / `parity_integration*` / `parity_per_card*`:
   re-cluster by first failure after 1-7.
9. Remaining items from the 2026-12-16 list (standing heart recolour ledger,
   orange-grant read sites, main binary auto-match, Jaguar text presentation).

## Measured state

| Gate | Before | Now |
|---|---|---|
| Rust `cargo test --test run_all` (now `--tests` per AGENTS.md) | 窶・| **6140 passed, 0 failed** (full run this session; re-run as `--tests` at the end) |
| C full sweep `make run-all-tests` (180 suites) | 51 passed / 129 red | Sweep 3: **64 passed / 117 red** (181 suites). Sweep 4 in progress at time of writing, tracking better (61 red at ~110 suites run) |

Suites verified green this session (targeted runs): `artifacts_consistent`,
`vm_decode`, `decode_bytecode_shape`, `deck_builder`, `harness_self`,
`audit_actions`, `audit_fields`, `describe_golden` (1143/1143 byte-equal),
`parity_choose_target_player` (new), `parity_movement_moves`,
`audit_zones` fixes landed but not yet re-verified (see below).

---

## What was done

### 1. Data layer un-skewed (was blocking everything)

The Rust corpus had been regenerated (1142竊・143 abilities, new cards) but the
C tables and Makefile guard pins still described the old generation, so
`make t` refused to build at all.

- Ran `tools/regen_all.sh`: `gen_data.c/h` + `bytecode_blob.c` regenerated
  (1143 abilities, 7007 offsets, 858019-byte string table, 111858 bytecode),
  `verify_artifacts.py` passes.
- Moved Makefile guard pins (`CARDS_BYTES/SHA256`, `STRINGS_BYTES/SHA256`) to
  the new canonical blobs; `make data` + `verify-data` pass.
- Updated `cards/build/generation_manifest.json` `c_artifacts` block to the new
  generation (counts, FNV 3293432433, per-file digests) 窶・`artifacts_consistent`
  passes (23/23).
- **Build bug found and fixed:** the `src/%.o` pattern rule only depended on
  `include/*.h`, not `src/core/generated/gen_data.h`, so header changes left
  stale objects silently (misread string offsets). Rule now depends on
  `gen_data.h` too.

### 2. Census pins moved with the corpus (985竊・143 abilities)

`vm_decode` (activation_condition_parsed 13竊・7 窶・verified against
abilities.json directly; card_type in-vocab 649竊・78), `decode_bytecode_shape`,
`deck_builder` (LL-E-001-SD template id 1竊・), `harness_self`
(GameState pin +8B from RbMods append; multi-token trigger bound 35竊・6, new
shape 繝ｩ繧､繝匁・蜉滓凾,逋ｻ蝣ｴ). JSON-reading was used only as investigation probes;
the tests assert engine behaviour.

### 3. New actions reached parity (`grant_blade_heart`, `transform_heart_colors`)

These parser actions had no C enum/dispatch and were silently dropped.

- Appended `RB_ACTION_GRANT_BLADE_HEART` / `RB_ACTION_TRANSFORM_HEART_COLORS`
  (+ from_str/to_str/label), registered both in the executor table.
- `rb_effect_grant_blade_heart` (state.c): validates b_heart08/orange/heart08,
  sets new `RbMods.orange_blade_grant[seat]`, registers live-end expiry
  (`RB_REVERT_ORANGE_GRANT`, cleared in `rb_check_expired_effects`).
- Condition read sites: `blade_grant_orange()` in condition.c (present in both
  distinct-blade-colour counters) implementing predicates.rs:995-1011
  (cost竕､4 member with no printed blade heart counts as Orange while grant live).
- `rb_effect_transform_heart_colors` (state.c): one-shot heart move
  (sources竊壇est via `rb_mods_add_heart`, `last_recolour_*` recorded; new
  RbMods fields). **The Q353 standing conversion is not ported** (no
  `heart_recolour_conversions` ledger or constant-pass hook in C yet).
- Describe arms for both actions (effect.rs:400/659 verbatim). This also fixed
  `describe_golden` ability 322/496; ability 413 was a missing
  `cannot_play` restriction arm, also added. Golden fixture regenerated from
  Rust `describe_dump` (1143/1143; OFFSET_DELTAS now byte-identical, skew set
  empty).

### 4. Counting/placement rules wired (helpers existed, were never called)

- **Weighted zone count:** condition.c card-count paths now sum
  `rb_mods_count_as_multiple_weight` (E10/E11 in modifiers.c, previously dead).
- **Replacement appear-wait:** `rb_mods_replacement_appear_wait_applies` (E12)
  wired into `rb_play_member_ex` at placement (phases.rs:1281), writing the
  wait orientation modifier. The C audit test staged the host in the centre
  (baton-replacing her); restaged to the Rust twin (host right, newcomer
  centre) + energy.
- **Watcher predicate:** `rb_effect_is_ability_resolution_watcher` now reads
  the decoded `watches_ability_resolution` extra (Rust conjunction
  trigger_type=each_time 竏ｧ watches=true) instead of a Japanese-substring
  heuristic over condition text.
- **Heart-colour filter split:** Rust has two builders 窶・`from_effect`
  (ungated) and `filter_subset` (gated on `filter_targets_by_heart_colors`).
  C now has both (`rb_effect_filter_from_effect` added). Condition-side
  `heart_colors` ARRAY reader fixed in `rb_trigger_instance_count`
  (was TAG_STR-only, dropped multi-colour lists).
- **`heart_total_limit`:** producer already wrote the field; the audit pin was
  a hard `CHECK(0)`. Rewritten behaviourally (built filter accepts 竕､4-heart
  member, rejects >4 via `rb_count_matching_filter`).

### 5. `choose_target_player` effect_steps actually run

New suite `tests/test_parity_choose_target_player.c` (Rust twin: bp3-010
deck routing, both seats) 窶・**green, 18 checks**. Bugs fixed:

- Handler never parked the effect 竊・resume had no steps. Now parks a deep
  clone as `resume_eff` (Rust `executing = effect.clone()`).
- The `self_or_opponent` answer arm compared the resume *index* string
  ("0"/"1") against option *words*, so every answer became "self". Index
  mapping added (corpus options are uniformly [self, opponent]).
- The answer arm executed steps via `rb_resolver_resume_pending_actions`,
  which deliberately discards batches (entry path already ran them) 窶・this
  batch is only the freshly parked steps, so the arm now executes via the
  queue path, which pops as it runs (no double-run).

### 6. preceding_moved / movement watchers

- `eval_location`'s moved-source arm counted **all** moved cards unfiltered.
  Now filters by card_type + heart colours (card_count.rs:1568-1590) 窶・kosuzu
  draw gate fixed.
- `resolve_moved_cards_source` now prefers the queue entry's trigger
  snapshot (like `get_group_card_count` already did); the global
  `recently_moved` is cleared by the drain before a queued watcher evaluates.
- **Movement auto-trigger was dead code** (`rb_trigger_auto_abilities_for_
  movement` had zero engine callers). Wired at move completion in
  move.c's ported path, move.c's short path, and cost.c's cost-mill path
  (which also now records `recently_moved` + `those_cards`). Ren ab#1's
  prompt now fires after cost mills.
- Per-unit moved counting (`calculate_gain_multiplier`, discard arm) now
  applies the effect's group/card-type filter (ren blades 3竊団orrect counts).
- `comparison_target` conditions no longer delegate to the location
  evaluator (Tang +2 on equal energy fixed; cost_discount's Tang cases pass).

### 7. `same_name` target filtering (was entirely missing in misc.c)

Gain-resource stage candidates now filter by name-match against cost-moved
cards (`same_name_targets`, target.rs:54; empty moved set 竊・empty). Also:
same_name collections exempt from selected-cards exclusion, heart targets
take the previous step's pick, and stage selection prompts now populate
`filtered_indices`. This fixed cce_gaps a1/a2c/a5/a6/a10/a11 (hearts/blades
landing on same-name stage members).

### 8. mill_deck fixture bugs (test-side, engine was right)

Several cases allocated fixture card ids **before** `board_begin()` resets
the copy pool, so ids silently aliased other cards (a "live card" on the
deck was really a member copy). Fixed kosuzu/bp5_013/honoka/ren boards to
allocate after the reset, and corrected vacuity arithmetic (fill 30 + push 5
= 35, mill 竊・30 not 25; draw comes from deck top, milled cards stay). Honoka
expectations now include the discarded cost fodder. Remaining mill_deck
fails are listed below.

### 9. Zone bounds (landed, needs re-verification)

- `rb_hand_add` cap raised from invented RB_MAX_HAND(40) to the RB_MAX_ZONE
  backing bound; `test_full_hand_draw_does_not_delete` rewritten to Rust
  behaviour (draw succeeds).
- Appearance-source tables 32 竊・RB_MAX_ZONE entries; audit test rewritten to
  assert 100 recorded + readable. **GameState grew ~2.4KB 窶・harness pin
  (1091824) needs re-measuring and the audit suites re-running.**

### 10. Jaguar port (the non-Rust platform)

- Downloaded m68k-elf-gcc 14.2.0 (iratahack, mingw zip) into
  `engine_c_wip/toolchains/m68k-elf-pkg/` (note: disk filled to 0 free
  during session; zip deleted after extraction, Rust target pruned).
- `platforms/jaguar/c/pack.py`: WSL-only path 竊・location-derived
  (`$ENGINE_C_ROOT` or script-relative), UTF-8 file reads. Packs the current
  corpus (721987B cards, 865025B strings, 40158B gen_data).
- New `build_jaguar_win.sh` (Git Bash + native m68k-elf-gcc): full engine
  links for 68000, `.j64` cart built (4MB, Univ header + raw + $FF pad).
  BSS fits DRAM (linker ASSERTs pass: .data 竕､ $42000, .bss 竕､ $1E0000).
- Boot bugs found by bisection in BigPEmu:
  - `_start` was in plain `.text` but engine objects link first, so the BIOS
    entered mid-engine. Moved to `.text.startup`.
  - The blitter memcpy wait never completes under BigPEmu with the inherited
    register set 窶・replaced with a CPU copy for the 544-byte GPU program
    upload (bisect-proven: skip-blit boots black, blitter hangs on splash).
- **Result:** cart boots in BigPEmu 窶・splash dismissed, display programmed,
  main executes (black screen). **Text does not present** (same black as the
  prior wasm2c cart in this emulator; GPU-program/OP presentation of the
  1bpp bitmap is the remaining gap). Bisect hooks (`JAG_MINIMAL`,
  `JAG_EARLY_*`, `JAG_SKIP_*`, `JAG_HANG_*`, `JAG_ASM_MAIN`, `JAG_NO_IRQ`)
  left in boot_native.S/jag_native_main.c, all default-off.

---

## What remains to finish parity

In suggested order. Sweep 4's final census will re-rank these.

1. **Verify sweep-4 controls + audit_zones**, re-measure GameState pin
   (appearance arrays), `make t T=harness_self/audit_zones`.
2. **ren ab#1 recovery placement** (parity_mill_deck, ~8 checks): prompt
   fires and pays, but the recovered card never reaches hand. `those_cards`
   reads 1 entry at branch time (selected-execution reset) and the selected
   placement doesn't land. Trace: conditional_action move
   (those_cards竊檀and) through prompt 竊・selected execution 竊・placement.
3. **audit_conditions reworks**: state_change cost_limit/group cases;
   setup-bug fixtures whose corpus shapes changed (bp6-002 aggregate search,
   bp7-022 group_names walker, pb1-004 temporal/not_moved). Temporal
   aggregate fixture rewritten this session (Phoenix+Stellar) 窶・verify.
4. **parity_cce_gaps leftovers**: a8 heart-step selection inversion (blade pick
   correct, heart lands on first candidate), a22a unpaid-cost location
   condition, b1/b3 heart-colour-choice grants, c1 DOLLCHESTRA cost+5,
   d1/e1/e2/e3/f1/f2 (mill end, recovery prompts, positioning).
5. **parity_hearts_live_start** paid-heart cluster (same gain-until-live-end family
   as cce a1 窶・likely shares the same_name/target-selection causes; recheck
   after (4)).
6. **sequential A1** (mill exactly the shortfall; step-2 recovery prompt)
   and **search_reorder** vacuity counts (deck arithmetic 窶・audit fixture
   arithmetic first, several mill_deck cases were test bugs of exactly this
   kind).
7. **cost_discount leftovers**: energy actually charged (base+1, reductions
   stacking, second-instance wait) 窶・cost resolution charging, separate
   from the comparison fix.
8. **audit_triggers**: reveal-cost `cost_values` on RbChoice (append field +
   producer/answer filtering, PL!SP-bp7-003-P), A6 plain hand prompt.
9. **audit_warnings**: A0窶鄭4 census re-pins against current corpus; note
   Rust *removed* `is_stale_discard_condition` (event-bus replacement) while
   C still carries the W8 guard 窶・decide match-or-remove with evidence.
10. **Big families** (cascade likely): parity_jidou_*, parity_wave1*,
    parity_full_round*, parity_integration*, parity_per_card*,
    parity_state_per_card, parity_target_player, parity_trigger_paths.
    Re-cluster by first-fail after (2)窶・9); many share watcher/movement/
    selection causes already touched this session.
11. **describe costs**: 2 raw-text fallbacks remain in cost rendering
    (describe_golden info line; effects are 1143/1143).
12. **Standing conversion** for transform_heart_colors (Q353): port
    `heart_recolour_conversions` ledger + constant-pass application.
    DONE (2026-12-24): `RbMods.recolour[]`/`n_recolour` is registered by the
    effect, shifted by `rb_recalc_constants` (later constant increases
    convert, decreases unshift), and unwound at expiry by
    `RB_REVERT_HEART_RECOLOUR` (which also lets the one-shot heart items
    revert for the first time). Pinned in parity_hearts_constants against the
    Rust oracle's resolution / later-increase / below-snapshot / live-end
    cases.
13. **Orange-grant read sites beyond distinct-colour counting**: plain
    per-card blade count (card_count.rs:139-169 shape) in C. FIXED
    (2026-12-24, a9673d96): `count_revealed_blade_holders` counts holders of
    the named blade heart (orange via the owner grant flag) with the prompt's
    own filters; Z5 on PL!-bp8-022-L now proves 4 holders + 1 other among 5
    reveals does not score.
14. **Main binary**: FIXED (2026-12-24) -- `rb_engine` auto-match now drives
    the decision layer (`rb_match_start` + `rb_match_run_ai`) instead of the
    `rb_turn` loop, so members deploy, live successes happen and matches reach
    a winner (measured: 217 AI steps, winner=1, stage 3/3). `rb_turn` still
    passes the Main phase by design; the same runner drives the Jaguar shell.
15. **Jaguar text presentation**: bitmap object not presented by GPU
    program under BigPEmu (black). Needs GPU/OP debugging (object list
    phrases, GPU program start/ack, or BigPEmu GPU quirks) 窶・or accept
    boot-to-black as the deliverable evidence level, matching the prior
    wasm cart.

## Finish criteria

- [ ] `make run-all-tests` fully green (181 suites) from a clean build.
- [ ] `cargo test --tests` fully green from `engine/` (temp CARGO_TARGET_DIR).
- [ ] Jaguar `.j64` boots in BigPEmu with visible engine text (screenshot),
      built by `platforms/jaguar/c/build_jaguar_win.sh`.
- [x] Remove or keep-with-comment the bisect `JAG_*` ifdefs (currently
      documented, default-off). DECIDED 2026-12-24: KEEP all ten, with a
      disposition comment in `boot_native.S` and `jag_native_main.c` --
      `JAG_EARLY_HANG`, `JAG_EARLY_VIDEO`, `JAG_VIDEO_AFTER_BSS`,
      `JAG_SKIP_GPU`, `JAG_HANG_AFTER_GPU`, `JAG_HANG_BEFORE_MAIN`,
      `JAG_NO_IRQ`, `JAG_ASM_MAIN`, `JAG_MINIMAL`, `JAG_MINIMAL2`. They are
      the only debugging surface for the GPU text item, no hardware exists
      here to re-derive them, and no m68k toolchain is installed on this host
      to rebuild them; default-off costs nothing. (`JAG_OUT` in the build
      scripts is an output-dir env var, not an ifdef.)

## Notes / hazards

- Disk: session filled C: to 0 free once (Rust target 10.3GB + toolchain).
  Prune `$TEMP/rabuka_target/debug` before final Rust verification if needed.
- Debug prints intentionally left as permanent diagnostics (codebase style):
  `[MOVED_COUNT]`, `[COND_OPT_EMIT]`, `[COND_OPT_BRANCH]`, `[SAME_NAME]`,
  `[GAIN_TGT]`, `[GAIN_TGT2]`, `[GAIN_APPLY]` (gated conditions), `[E12]`.
  All other session debug prints were removed.
- One cleanup was done with a script instead of the Edit tool (debug-print
  removal); the two orphaned-continuation breaks it caused were found by the
  compiler and repaired. Flagging honestly per AGENTS.md.

## In flight (unapplied, isolated copy)
- draw.c select path: `rb_queue_ensure_current_entry` before the generic select pause. Measured: [SEL_ENTER] reached the Q118 debut with entries=0, so rb_emit_choice skipped the pause and choice_player_id stayed empty (H1 seat read -1). parity_sequential 72 -> 71 in the isolated copy. Awaiting a clean full sweep before applying.
- Remaining H1 failures (step 2 never prompts; pend_act=1 left unexecuted) are the single-slot continuation blocker, not a select-routing bug.


## Sweep5 (clean, real tree) -- 63 PASSED / 118 RED
- parity_under_member crossed RED -> GREEN. One new red appeared: parity_executor_dispatch (`reveal does not drain the deck (got 1 expected 3)`), caused by draining the deck in the PLAIN reveal arm; Rust look.rs:449-456 is peek-only there. Reverted the non-multi drain (the multiple_targets reveal-until still drains, its pool owns the cards). Re-verified: parity_executor_dispatch PASSED, parity_search_reorder still 37.
- The draw.c seat fix is still isolated-only, awaiting sweep_iso.

- rt/q36_deck_size_not_increased: only the C-authored vacuity control (`the live run really produced prompts`) fails; the oracle's real properties pass (deck shrank, P1 total conserved). Rust live_success_look_three_deck_size_q36_test.rs asserts only `deck_after <= deck_before` and has no prompt claim. The prompt count reportedly changed 3 -> 0, so it needs a trace before touching the test.

- bp2_021b expectation corrected to the Rust twin (10 seeded fillers, deck unchanged; the old 11 counted a card nothing moves) -> parity_mill_deck 47 -> 45.
- bp2_021d skip: the deck_top_or_bottom answer is declined but the parked move_cards still runs ([CHOICE_RESUME_END] pend_act=1 -> [YELL_EXEC_ENTER] move_cards), moving the yell-revealed live into the deck. Same pending-action continuation class as H1.
- sweep_iso (with the draw.c seat fix): identical RED set to sweep5 (63/118), no regressions -> draw.c applied to the real tree; parity_sequential 71.

- bp2_021d refined: the optional SelectCard IS declined (skip_choice -> empty answer), but the engine still raises the deck_top_or_bottom SelectTarget afterwards, which drain_strict answers with 0 (top), so the parked move_cards runs. The decline must cancel the parked move, not hand it a default answer.

- bp2_021d root cause (Rust oracle): move/mod.rs:407-443 raises the deck_top_or_bottom prompt only INSIDE `for &card_id in taken` -- the cards the selection actually took. A declined optional selection has an empty `taken`, so nothing prompts and nothing moves. The C runs the parked move with its source-resolved card (move.c:3037-3041 rb_move_prompt_deck_top_or_bottom on card_ids[0]) without consulting the empty answer. Fix shape: on a declined select, the move must resolve an empty card set (or the parked action must be cancelled), not fall through to the source resolution.

- TRIED and REVERTED (measured neutral, parity_mill_deck stays 45): cancelling the parked command when the deck_top_or_bottom prompt is answered with a skip. The trace shows the prompt is NOT skipped -- drain_strict answers idx=0 ([RESUME_ANY] kind=2 target=deck_top_or_bottom mode=1 idx=0) -- so the guard never fired. The real defect is upstream: the move runs at all after the optional SelectCard was declined; Rust's `taken` is the selection, so an empty answer never reaches the top/bottom prompt.

- bp2_021d probe result: the top/bottom prompt does NOT come from move.c:3037 ([DECK_TB] hits=0) -- it comes from move_missing.c:364-365 in rb_move_execute_move_cards_ported. There, `n = rb_move_resolve_cards_from_source(...)` resolves the whole revealed set; the declined SelectCard answer never narrows it, so the batch still holds the live. Rust's `taken` is the selection, so the fix belongs in the revealed-cards source resolution honouring the select answer (or in clearing the parked step on a decline), not at the prompt.

- bp2_021d latest raw trace (m4.err): the yell runs `[YELL_EXEC_ENTER] host=3007 action=move_cards` twice with NO RESUME_ANY prompt between them for this case -- so the inline yell path may place the revealed live on the deck without ever offering the optional top/bottom prompt, making the test's skip_choice moot. Next probe: print is_optional/source/destination at move_missing.c:364 and check whether md_fire_live_success's inline path bypasses the optional gate.

- bp2_021d [MOVE_TB] probe: the single hit in the whole suite is `i=0 n=1 cid=3008 source='selected_cards' dest='deck_top_or_bottom' optional=0`, immediately after `[RESUME_ANY] kind=1 zone=hand ... idx=1` -- selected_cards is populated by a HAND select answered idx=1 inside the effect, not stale cross-case state. Clearing selected_cards on a declined SelectCard was measured NEUTRAL (still 45) and reverted. Next: attribute the MOVE_TB to its case and check the Rust hand-select step's expected answer/optionality against the C prompt.
- CORRECTION: the single [MOVE_TB] hit belongs to sd1_009 (it is immediately followed by `FAIL: sd1_009: the revealed card ends up on the deck`), NOT bp2_021d. Neither deck_top_or_bottom prompt site ([DECK_TB] move.c:3037, [MOVE_TB] move_missing.c:364) fires for bp2_021d, so its yell-revealed live reaches the deck by another route -- next probe: follow the revealed-pool cleanup at the end of the yell (does it return revealed cards to the deck instead of the waitroom/keeping them set aside?).
- bp2_021d: rb_move_resolve_cards_from_source's revealed_cards arm (move.c:1616-1624) resolves EVERY revealed card matching the filter -- it has no link to the SelectCard answer, same as Rust's source resolution. So in Rust the narrowing must happen when the ANSWER is stored (the refused optional never leaves the card available), whereas the C executes the move after the decline because the parked sequential step runs unconditionally. Needs a dedicated session on the sequential/continuation resume path.
- bp2_021d: extending choice_deferred_conditional_gate to plain sequentials would DIVERGE from Rust -- the arm is raised only for a conditional sequential (compound/pause.rs:50-60). The Rust-faithful candidate is the COST gate instead (gates.rs:195-213: optional_cost_result==Some(false) stops the resolution), i.e. whether this revealed-card SelectCard is classified as the ability's cost by rb_queue_cost_action_for_choice (the C's choice_declined_cost_stop at choice.c:5369). Next session: check that classification for PL!S-bp2-021-L's live-success ability.
- bp2_021d KEY ORACLE DIFF: the ability is cost=null with ONE move_cards (source=revealed_cards, destination=deck_bottom, count=1, max=true) -- the cost gate and the top/bottom prompt are both red herrings. Rust move/source.rs:1636-1705 resolve_source_revealed_cards DRAINS the resolved cards out of revealed_cards (remove_revealed_card_all), putting them back only when len > count to prompt a selection; the C's revealed arm (move.c:1616-1624) only copies and filters, never drains. So after a declined max=1 select the C still sees the card and moves it. Next session: port the drain (and the put-back-before-prompt) semantics, then verify parity_mill_deck and run the full sweep.
- bp2_021d FINAL NARROWING: the trace shows NO prompt for this case at all -- [YELL_EXEC_ENTER] host=3007 action=move_cards runs TWICE with nothing between them, so the optional max=1 gate is never raised on the direct-fire path and the test's skip_choice never fires. The drain port alone would not fix this (Rust also does not prompt when len <= count); the missing piece is the OPTIONAL gate for an optional move_cards before it executes. Also suspect the double enqueue: two move_cards for one fire (see test_game.c:766-775 on the enqueue-time use record).
- TRIED and REVERTED: porting the revealed-cards drain/prompt (source.rs:1636-1745) into move.c's arm alone REGRESSED parity_mill_deck 45 -> 48 (the positive case lost its card: the prompt's ANSWER path cannot complete the move yet). The drain and the answer path must land together. Also corrected the bp2_021d fixture to stage TWO revealed cards (source.rs:1698 only prompts when len > count); that alone measured neutral at 45 and is kept as the faithful staging.
- bp2_021d PAIRED FIX SHAPE (Rust): after source resolution, mod.rs:714-718 marks `entry.optional_cost_result = Some(false)` when an optional effect took nothing and raised no prompt; the post-cost gate then stops the resolution. With len > count the drain port raises the prompt and returns empty, so a skipped answer lands exactly on that gate. The missing half in C is the ANSWER path for the revealed-cards SelectCard (m8: prompt raised, pick could not complete the move -> 45 -> 48). Both must land together.
- bp2_021d REGRESSION EXPLAINED: the C fixture stages revealed ids that belong to NO player zone (test_add_to_revealed just appends), so Rust's ownership check (source.rs:1676-1692) rejects them and the drain port takes nothing -- that is the measured 45 -> 48. The real tree is untouched; the experiment lives in the isolated copy. Next: rebuild the fixture as a real yell (move the cards from the deck into revealed) before re-testing the port.
- LANDED (real tree, verified 44): move.c's revealed_cards arm now drains owned revealed cards, puts them back and prompts when more than count (allow_skip = optional), else removes hand copies and takes them (source.rs:1636-1745); choice.c maps the SelectCard answer through the pending choice's filtered indices before rb_resolver_handle_revealed_cards_selection indexes revealed raw; the bp2_021 fixtures now model a real yell (revealed ids owned by the player). sweep6 is the pending regression gate.
- parity_search_reorder rt cluster (37): kasumi Q63/Q75/Q76 share ONE missing prompt -- after activating her from the waitroom and paying the hand-discard cost, the stage-POSITION prompt never appears (placement takes a default area). Look at the post-cost placement path (rb_move_place_card_with_stage_choice / the cost-continuation move) rather than each test. q36's remaining failure is only the C-authored vacuity control (Rust twin asserts deck_after <= deck_before only). rin_cost_paid_waits: wait state missing after the optional cost.
- kasumi Q63/Q75/Q76 ROOT CAUSE: the trace shows [SEQ_COST] i=1 action=move_cards opt=0 ok=1 pending=1 -- the waitroom->stage placement happens as a COST move, and the cost path places the card without going through rb_move_place_card_with_stage_choice (the only producer of the SelectPosition prompt). Fix the cost-move placement to use the same stage-position prompt path as effect moves (same class as the earlier under_member cost fixes).
- kasumi Q63 correction: after the hand-discard answer the trace shows [CHOICE_RESUME_END] pend_act=0 and stage[1] is still empty while kasumi stays in the waitroom -- she is NEVER placed, not placed without a prompt. So the defect is the continuation after the move_cards cost's hand select being dropped (same continuation-loss class as H1), and the missing SelectPosition prompt is a consequence.
- kasumi Q63 TRIED and REVERTED (neutral, 37): minting a current entry before the cost's hand-select prompt. [RESUME_CAPTURE] still reads cur=0 n=0 at the answer, so the minted entry is cleared before the answer arrives -- the resume of the remaining cost is lost elsewhere (cost_paid_index continuation). Next: find who completes/clears the entry between the prompt and the answer.
- kasumi Q63 chain: cost_publish_pending (cost.c:726-737) only pauses when an entry exists, and the hand-select ANSWER handler finishes the entry (clearing it) instead of resuming the cost from cost_paid_index -- that is why minting an entry measured neutral. The fix belongs in the cost-prompt answer path: after moving the selected hand cards, re-enter the cost payment for the remaining children (or park them as pending actions) rather than completing the entry.
- sweep6 (clean full): 64 PASSED / 117 RED -- parity_executor_dispatch fixed, NO new red. The landed revealed-cards changes are regression-free.
- kasumi Q63 TRIED and REVERTED (neutral, 37): re-entering rb_pay_cost from the hand-cost finalize when cost_paid_index < n_child. No change, so either rb_entry_cost(g) is NULL on this inline activation (the cost lives off the entry) or cost_paid_index is not what advances. Next: print rb_entry_cost/cost_paid_index at that arm.
- kasumi Q63 probe: [COST_FINAL] never prints for her -- the hand select comes from pay_cost_move_cards (cost.c:1577-1629), not the hand-cost finalize arm. After the answer the selected-cards-from-zone path must re-enter execute_move_cards (cost.c:1675) for the remaining placement; it does not. The probe stays in the isolated copy only.
- kasumi Q63: neither the hand-cost finalize arm nor the hand-SelectCard epilogue (choice.c:1703) is her path -- [COST_CONT] never fires there either. The move_cards cost's hand select is answered through the discard-selection handler (choice_discard_selection_indices, choice.c:3990+), which moves the cards and finalizes. Next: probe rb_entry_cost/cost_paid_index inside that handler after the selected-cards move.
- kasumi Q63 TRIED and REVERTED (neutral, 37): parking the sequential siblings into pending_actions. The hand prompt comes from INSIDE the move_cards child ([SEQ_COST] i=1 move_cards pending=1), so there are no remaining siblings to park -- the lost continuation is the move_cards cost's own placement after its hand selection (cost.c execute_move_cards:819+). Next: inspect execute_move_cards to see what it does after the hand-select branch returns.
- kasumi Q63: execute_move_cards (cost.c:819-906) has NO `stage` destination arm in its source-bag loop -- a cost card moved waitroom->stage is removed from the waitroom and dropped (no stage placement, no position prompt). Even once the continuation runs, this arm must route through rb_move_place_card_with_stage_choice (position prompt) like the effect path. Two gaps: (1) the continuation after the hand select inside pay_cost_move_cards, (2) the missing stage arm here.
- kasumi Q63 TRIED and REVERTED (neutral, 37): adding the stage destination arm to execute_move_cards via rb_move_place_card_with_stage_choice. It compiles and is Rust-faithful, but it changes nothing while the placement child never runs -- the continuation is the prerequisite. Land both together.
- kasumi Q63 STRUCTURE (abilities.json uniq 83): cost = sequential_cost [pay_energy 2, move_cards hand->discard 1]; effect = move_cards discard->stage 1, self_target, allow_occupied_stage=true. So the hand select is the LAST cost child and the missing piece is the EFFECT after the cost is fully paid (the discard->stage move that should raise the position prompt) -- NOT a cost continuation. Every earlier attempt targeted the cost path, which explains the neutral measurements. Next: find where the effect is supposed to run after the cost answer (game_state_abilities.c run_ability_effect / pca_resolve_entry) and why it is skipped when the entry is gone at the answer.
- kasumi Q63 TRIED and REVERTED (regressed 37 -> 42): consuming cont (execute child[cont_from]) after the hand-cost answer when resume_parent==cont. It fired on look_and_select continuations that already handle their tail and never reached kasumi's effect -- so the guard is too broad and her park is consumed/overwritten before this point. The [PARK_CONSUME] probe stays in the isolated copy's logs only.
- kasumi Q63 TRIED and REVERTED (regressed 37 -> 42): parking the wrapper remainder into g->queue.deferred and relaxing !cost_hand at choice.c:5988. The deferred slot is shared by other flows, so the tail ran twice elsewhere while kasumi's effect still did not run. Conclusion after 5 reverted attempts: the fix needs the park to be case-specific (own slot/flag), not another shared-slot relaxation. All experiments reverted; real tree untouched.
- Q276 Cheer Mode traced: after the live, [LIVE_ZONE_REFILL] pl=0 placed=1 hand_before=2 hand_after=3 runs, but NO discard prompt follows and hand_has(cheer) is false -- the refilled card is not (or no longer) Cheer Mode, and the vacuity control also fails (no ・ｽ・ｽ・ｽC・ｽu・ｽ・ｽ・ｽ・ｽ・ｽ・ｽ prompts after the mark). The two live-success abilities (look 3 / return-to-hand-then-discard) are not running as printed. Next: probe which card LIVE_ZONE_REFILL returns and why the live-success window prompts nothing for PL!N-bp7-030-L. A harness pick-index change was measured neutral and reverted.
- Q276: the fixture walk never leaves LiveCardSetSecond (probe [Q276] after walk: phase=LiveCardSetSecond live_success=0 suppressed=0; unchanged with 30 passes instead of 10 -- reverted). So all four Q276 cases test a window that never opens; this is a TEST-HARNESS walk bug, not a Cheer Mode ability bug. Next: understand the LiveCardSetSecond exit (phase.c:415-435: after the refill it sets active=first_attacker and moves on) -- test_pass is not advancing it.
- Q276 FIXED walk: advance_to_live_victory compared phase < RB_PHASE_VICTORY, but the enum appends LIVE_SET_SECOND(11)/PERFORMANCE_SECOND(12) AFTER Victory(8), so the loop never ran. Explicit target-phase break now: probe shows phase=Victory live_success=1, Q276 return-to-hand and control cases green; search_reorder 35 -> 28. Remaining Q276 case (discard-self): the hand select answer moves nothing ([RESUME_ANY] zone=hand idx=0 then she stays in hand) -- same continuation-loss family.
- Q276 discard-self: cheer_drain now answers with the FILTERED position (map_choice_index contract) -- neutral at 28, kept as semantically correct. The case still fails: [QUEUE_EXEC] cid=3006 ab=1 sequential runs, the hand select is answered, [CHOICE_EPILOGUE] runs and no move happens (def=0x0). Next: probe inside rb_resolver_handle_select_card's hand arm for mapped/picked_here/n_all on that answer.

## 2026-12-19 repriority (parity_search_reorder GREEN)

Gate: sweep9 (clean full) **65/181 suites PASSED**, 117 RED, parity_search_reorder green with NO new red suite vs sweep8. 

Landed today (C only): activating_card restored around the continuation walk (choice.c rb_resolver_continue_siblings fallback; Rust publishes it for the whole resolution, resolver.rs:1317) -- kasumi Q63/*Q76/Q75 all green; Q276 walk fixed (RbPhase appends LIVE_SET_SECOND(11)/PERFORMANCE_SECOND(12) AFTER VICTORY(8), so phase < VICTORY was false on entry) + strict walk for discard-self; stale vacuity controls removed with the Rust twin cited (q36, q276_failed_live); stage_arrived flag check.

Priority order:
1. RB_MAX_RECENTLY_MOVED 8 -> 64 (isolated copy: parity_mill_deck 44 -> 30, q242 group green) -- BLOCKED on q242_nineteen: the debut placement's own move stays in recently_moved so 19 shuffled members count as 20. Rust's moved list is per-resolution. Fix the contamination, re-measure, land the cap.
2. Baton-touch COST COMPARISON (parity_sequential I3/I4): trigger_event.cost_comparison (operator '<', relative_to activating) is decoded away in vm.c and never evaluated in condition.c's baton_touch arm (Rust movement.rs:1176-1199).
3. parity_sequential E-series (repeat machinery) / H-series (opponent picks).
4. parity_mill_deck remaining clusters after (1).
5. parity_blade_under last case (per-effect all_selected).
6. Kasumi dedicated remainder slot (7 shared-slot attempts measured and reverted).
- parity_queue_resume 5 -> 3: rb_queue_promote_entry / promote_entry_by_abs wiped the slot AFTER shifting, destroying the shifted neighbour (queue became [103,101,zeroed]); the post-shift memset was removed (the shift leaves no duplicate ownership). Remaining: test_skip_chain_does_not_grow_the_queue expects an entry with effect_started=1 after an inline-effect skip, but the inline prompt path has NO queue entry at all (same no-entry-on-inline-path family as kasumi).
- 2026-12-19 landed: parity_energy_remainder GREEN (energy_active now follows Rust's positional convention: set_indices_waited rebuild in rb_effect_selected_energy_zone_cards; remove_at decrement per removed active index in rb_move_handle_energy_zone_selection; under-member menu now carries the (active: X, waited: Y) description from energy.rs:535-561). parity_queue_resume 5 -> 3 (promote_entry post-shift wipe). parity_sequential 71 -> 65 (I3/I4 baton_touch cost_comparison + count gate per movement.rs:706-710/1176-1199; S1 expectation corrected to the Rust twin's active_before-1). C-authored expectations corrected against Rust twins: test_parity_cce_gaps H5, test_parity_sequential S1.
- 2026-12-19 more: parity_sequential 65 -> 63 -- F7 fixed: card_count zone counts now apply cost_limit/cost_limit_operator (card_count.rs:58-71; both the loc branch of get_count_for_condition and eval_location's count arms; rb_card_matches_cost_limit reads cost.or(score) so a score-3 live no longer satisfies score<=2).
- 2026-12-19: parity_mill_deck 44 -> 27 (real tree). RB_MAX_RECENTLY_MOVED 8 -> 64 + rb_waitroom_remove_card removes ONE occurrence (Rust Vec::remove(pos)) instead of every copy of the id. A n_recently_moved reset at the inline debut path was TRIED and REVERTED: it regressed member_activation_debut_live_start (Kinako recovers the displaced Liella! -- the global placement batch is legitimate input; Rust's per-resolution list is Selection.moved_cards, NOT the global). harness_self pin re-based 1094224 -> 1096688 (+2464 from the cap). q242_nineteen remains red: preceding_moved precedence (selection -> snapshot -> global, movement.rs:149-184) needs a real C selection-moved accumulator; g->those_cards is NOT it (holds 1 card after a 19-card batch). Same item as parity_blade_under's parked case.
- 2026-12-19: parity_sequential 63 -> 53 -- any_number split from is_all at the standard-zone source (move.c:1726-1731; Rust keeps them separate, move/mod.rs:508-514/:531), plus the P fixture now returns the real miraku ids (mid() mints a new copy per call) and declines the re-prompt like the Rust twin. sweep11: 66 PASSED / 115 RED, no new red.
- 2026-12-19: parity_sequential 53 -> 48 -- M cluster: collect_stage_candidates excludes same-NAMED cards when distinct is set (query.rs:73-91) and the M2 control now asserts the oracle's no-prompt behaviour. TRIED and REVERTED: calling rb_resolver_continue_siblings at the end of the mode==2 arm -- fixed no H case and regressed t_draws_and_waits_opponent (T1), back to 48.
- 2026-12-19: parity_sequential 48 -> 39 -- J keep-N cluster green: mode-5 answer records ALL mapped hand indices (select_card.rs:338-343), the keep phase-2 draws 3 for both inline and takes the pending batch (select_card.rs:415-443), and the phase-2 seat is ctor (the answering opponent), not ctor ^ 1 which moved non-kept cards out of the ACTIVATOR's hand.
- 2026-12-19: parity_sequential 39 -> 36 -- O1: the standard-zone take no longer forces the activating card as the only candidate when self_target is set but that card is NOT in the source zone (Rust's matching_card_ids has no self-target filter; self_target is a placement flag). parity_under_member stays green, parity_blade_under unchanged.
- 2026-12-19: parity_sequential 34 -> 32. Repeat machinery now queue-owned: pending_repeat_actions is WRITTEN (compound pause/end-of-iteration extend it) and FED one action per Repeat? prompt on resume (choice.c rb_queue_feed_repeat; Rust pause.rs:103-114 + choice/mod.rs:161-171). E2's repeat gate now works; E test scripts corrected where their drain answered the gate they assert on. STILL WRONG: an iteration that paused is extended twice (pause path + end-of-iteration path) -> E4/E5 over-mill (4 vs 2, 9 vs 5); next fix is to extend only the not-yet-queued repeats. REPEAT_EXT/CLEAR/FEED probes are permanent diagnostics.
- CORRECTION to the E note: the trace shows ONE extend group per pause, so the repeat list is NOT extended twice. E4/E5 over-mill because a paused iteration re-runs its current step (compound.c remaining_buf starts at k=i) AND the fed repeat clones re-run the same step -- the deferred-re-execution model again. Rust re-executes the step WITH the choice result applied (no second mill). This is the same architectural item as the H cluster, not a repeat-list bug.
- NEXT (mill, prepared): do/bp4_004_plus_waits -- the test scripts a fixed prompt order, but ab#0 (draw + wait up to 1 opponent member, change_state stage select) resolves BEFORE ab#1 (waitroom select) in index order; the Rust twin drains every prompt generically (parser_issues_e2e_test.rs:276-284). Prepared: loop while pending -- pick(&tg,0) unless the prompt is SelectCard on zone discard, then pick_many({0,1},2); then drain_choices. Not yet applied/measured.
- 2026-12-19: parity_sequential 32 -> 28. Three C-side fixes: (1) a PLAIN select over a real zone (look pool empty) now appends its picks to selected_cards (Rust handle_select_card extends selection.cards) -- [PLAIN_SEL] probe; (2) the mode==2 answer arm now consumes the OWNED pending batch (guarded to has_pending_actions; the cont fallback regressed T1); (3) selected_cards resets at the start of each queue-entry resolution unless the entry already started/paid (Rust resolver.rs:235 gives each resolution a fresh Selection; T1 showed ab#0's pick leaking into ab#1). parity_under_member and parity_search_reorder stay green. H remaining: step-2 select must be ROUTED to the opponent (target/action_by=opponent) -- not yet fixed.
- 2026-12-19: H/E tail consumer still blocked. The mode==2 OWNED-batch consumer gives parity_sequential 32 -> 28 but turns parity_choice_routing red (t_q214_empty_waitroom_opens_no_prompt, Rust discard_score_energy_live_recovery_edges_test.rs:37-40). Adding the empty-zone select guard was not enough: the re-run batch then raises the optional pay_energy gate on a ZERO selection -- the compound conditional gate is not applied on the batch re-run path. PREREQUISITE: conditional steps after a failed select must not run when the batch is resumed. Everything else from today is regression-gated (sweep14 found only this suite; it is green again after the revert).
- 2026-12-19: H tail consumer LANDED (parity_sequential 32 -> 28, parity_choice_routing stays GREEN). Three coupled pieces: (1) rb_resolver_continue_siblings_cf carries the compound conditional verdict across an owned batch (a failed step suppresses later unconditioned steps, mirroring compound.c's sync loop); (2) the mode-2 arm passes condition_failed=1 when the answered select appended NOTHING to selected_cards; (3) rb_look_resume_indices's plain-select branch applies the prompt's card_type/group filter to the answer (Rust handle_select_card does) before recording into selected_cards. Also re-applied: the empty-zone select guard and the guarded owned-batch consumer in mode 2.
- PREPARED (not yet applied): (a) H seat routing -- rb_effect_select_effect seats the choice with the ability owner; Rust stamps target_player_id from action_by (selection.rs:39-43) and spawn_context.target = effect.target (choice/mod.rs:131), so a select with action_by=opponent must be answered by the opponent. rb_effect_action_by_any(e) already reads the decoded extra. (b) gin_ko -- Rust raises a pay/skip SelectTarget gate BEFORE the SelectCard for an optional select (recover_and_order_opponent_bottom_test.rs:56-75 accepts it), while the C emits only the skippable SelectCard; the C test's ccepted therefore stays 0. Both await a build.
- 2026-12-19 TRIED and REVERTED (mirror copy): H seat routing -- seating the generic select prompt by action_by=opponent (draw.c rb_effect_select_effect). Measured parity_sequential 28 -> 31 and the H1 seat assertion STILL failed: routing the prompt is only half; the answer's candidate/selection handling (relay source selected_cards) is the other half. Mirror restored to the real tree.
- 2026-12-19 TRIED and REVERTED (mirror): (1) relay-source candidates in PLAIN_SEL (selected_cards/those_cards) -- 28 -> 31, H1 unfixed; (2) excluding the paused step from the saved sequential tail -- 28 -> 35 (the tail NEEDS the current step). The E over-mill and H both need real step-level continuation state (execute the step ONCE and continue its execution context), not more flag tweaks. The mirror was restored to the real tree after each.
- 2026-12-19: parity_recover_to_hand 12 -> 2. Rust pays a HAND cost by ALWAYS opening a SelectCard (cost/handlers.rs:1154-1172), even 2-of-2; the C's shared take classified that Exact and discarded silently. Forced prompt for hand sources during cost payment, detected BOTH via a new rb_in_cost_payment() depth flag (rb_pay_cost) AND via pointer identity with the inline wrapper's child[0] (a plain move_cards cost is executed as an ordinary effect -- engine.c:350-356 -- so the depth flag alone missed it). The proteinbar fixture was also corrected to the CLEAN card number (Rust's twin uses clean keys; the phantom duplicate no longer resolves). Sequential 28, under_member and search_reorder stay green.
- 2026-12-19: parity_recover_live 57 -> 39 (measured in the MIRROR; the change is now in the real tree, re-gate pending). Q236/Q237 name-fragment filter: 
ame_constraint: contains_all with 
ame_constraint_source: revealed_card now resolves the fragments from the revealed cards' NAME PARTS (move/mod.rs:223-255) instead of the literal string the static builder stored (card.c:1188). Remaining clusters there: b (activation count), c, h (cost/recovery), j, l, m (optional after move), n1/n2.
- 2026-12-19: the generic select now auto-completes when the FILTERED candidate set is empty (filter applied, not just zone-empty) -- Rust raises no choice with zero candidates (discard_score_energy_live_recovery_edges_test.rs:37-40). This closes the parity_choice_routing regression the hand-cost prompt change had exposed (t_q214). Verified after: choice_routing GREEN, sequential 28, recover_to_hand 2.
- 2026-12-19: parity_recover_to_hand GREEN (was 12). Last case was a harness bug: play_to_stage returned the 0 of the PAUSED first call (ptc alt-cost) even though the answer placed the card; the helper now reports 1 when the card is on stage (Rust's helper returns () and panics on failure). sweep17 (clean full): 66 PASSED / 115 RED, no new red -- the hand-cost prompt + name-fragment + filter-empty batch is regression-free.
- 2026-12-19: parity_mill_deck 27 -> 22 -- do/gin_ko green. The select producer now scans the EFFECT's target seat (Rust look.rs:758-759 try_resolve_target_player), stamps it on pending.target_player_id, and the plain-select answer resolves the same seat (look.c PLAIN_SEL). Before, an opponent-discard select scanned the activator's empty zone and returned silently. choice_routing and under_member stay green.
- 2026-12-19: parity_recover_live 32 in the real tree (39 was the mirror before this batch), m cluster green. Three fixes from the optional-gate report: (P1a) the destination arm of resolve_moved_cards_source now reads the entry snapshot between those_cards and recently_moved (movement.rs:149-184); (P1b) the enqueue-time event condition evaluates with the trigger's moved batch exposed (save/restore, movement.rs:1203-1222); (P1c) the conditional_optional branch stamps effect_started so the tail drain cannot run it twice (choice_resume.rs:60-91).
- 2026-12-19: parity_recover_live 32 -> 29 (mirror). n1's defect pin inverted to the correct behaviour (a sequential_cost cost IS charged now: energy 5-2=3, cost card leaves, Liella! live recovered after). Remaining recover_live clusters (b/c/h/j/l/n2/n4/m-decline) all hinge on the same open items: the unported preceding_moved score reader, the loose group matcher, different_group_names on the move path, and recovery selects that never open.
- 2026-12-19 TRIED and REVERTED (mirror): minting a queue entry at rb_move_prompt_card_selection (rb_queue_ensure_current_entry before the pause) -- sequential 28 -> 38, queue_resume 3 -> 5. The missing entry there is load-bearing for the current C behaviour; forcing Rust's always-an-entry invariant at one producer without moving the resolution into the queue breaks more than it fixes.

## 2026-12-19 session consolidation

Verified suite states: parity_search_reorder, parity_energy_remainder, parity_under_member, parity_choice_routing, parity_recover_to_hand GREEN; parity_sequential 71 -> 28; parity_mill_deck 44 -> 22; parity_recover_live 57 -> 29; parity_queue_resume 5 -> 3; parity_blade_under 1 parked C-authored case. Last clean full sweep (sweep18): 67/181 PASSED, no new red.

Everything still red funnels into FOUR architectural items (all documented above with measurements):
1. Resolver-owned execution context (Rust resolver.rs Selection/awaiting): the C re-executes effects after prompts instead of continuing them; this is the E repeat over-mill, H/Q118 relay, ren and queue-resume family, plus the 'recovery select never opens' cases.
2. Always-an-entry invariant (the inline activation path runs with n_entries==0): force-minting an entry at one producer regressed (28 -> 38), so the real fix is routing the ・ｽo・ｽ・ｽ/・ｽN・ｽ・ｽ resolution through the ability queue as Rust does.
3. Per-effect selection lists: preceding_moved precedence (selection -> snapshot -> global), all_selected for blade application, count_for_preceding_moved_score. g->those_cards is NOT the selection list.
4. The loose group-name matcher (util.c vs util.rs) -- pinned in BOTH directions by several suites, so it must be fixed as one ported unit.
- 2026-12-19 TRIED and REVERTED (mirror): excluding a paused conditional_on_result step from the saved sequential tail -- sequential 28 -> 38. The current step must stay in the tail for every shape tried so far; the E over-mill needs a real per-step continuation state, not a tail predicate.
- 2026-12-19 E mechanism pinned (E-only slice in the mirror): ・ｽS・ｽﾋ夏費ｿｽ PL!SP-bp5-009-R ab#0 = sequential [ conditional_on_result( primary sequential [ move deck_top->discard 1 OPTIONAL, gain blade ], result_condition preceding_moved live_card, followup change_state wait ), repeat_procedure(optional, max 4) ]. The mill gate pauses BEFORE taking (n=0), then the owned batch runs the primary's [move, gain] AND a further move_cards from the next iteration WITHOUT its Repeat? prompt -- so future iterations execute through the saved batch instead of one-at-a-time feeding. Dropping the pause-path repeat extension measured IDENTICAL E numbers (reverted): the extension is not the feed. Still needs the resolver-owned per-step continuation.
- 2026-12-19 BISECTED: P1b (expose the trigger's moved batch during the enqueue-time event condition) is NET ZERO -- recover_live 36 -> 32 (+4) but mill 22 -> 26 (-4). Reverting P1b per the regressing-attempt rule; P1a and P1c stay (both mill-neutral).
- 2026-12-19 E trace (probes since removed): within one test the owned batch is [mill, gain, mill] -- two clones of the SAME mill step with different pointers -- so the pending tail ACCUMULATES across the repeat's pause boundaries instead of being drained once per iteration (Rust drains it in resume_pending_actions before the next iteration). The pending-action lifecycle around repeat is the resolver-owned-context item; no safe incremental patch found.
- 2026-12-19 E identity probe (probes removed after): at the repeat pause the pending list receives [mill, gain] from save_remaining and then a THIRD mill clone whose writer is the CONDITIONAL park branch -- but that branch runs with eff == a move_cards node (n_child=0, primary=0x0), which is impossible for executor.c:509's dispatch on action=='conditional_on_result'. Either effect identity is corrupted by the time the park runs, or the tree was freed and reused (eff_ptr is heap). This is the resolver-owned-context class; no safe incremental patch.
- 2026-12-19: parity_sequential 28 -> 20 (real tree). rb_queue_extend_pending_actions now rejects an action whose decoded identity (action/text/source/destination/count) is already parked in the entry -- the C parks the same step more than once across nested pause frames ([mill, gain, mill] measured), and the duplicate re-runs it. Rust needs no dedupe because its pending list comes from a coherent execution context; this is the safe slice of that item until the context is rebuilt. under_member and choice_routing stay green; full sweep pending.
- 2026-12-19 TRIED and REVERTED (mirror): preceding_moved precedence selection(those_cards) -> snapshot -> global. Sequential stayed 20 but parity_mill_deck went 22 -> 32: g->those_cards is NOT Rust's selection.moved_cards (it is reset per move action and holds a partial list), so preferring it starves the snapshot-based mill cases. The real selection list has to be owned by the resolver before this order can be correct.
- 2026-12-19 TRIED and REVERTED: a deck_top_or_bottom answer arm in mode==1 (remove the parked card from its source zone, place deck top/bottom). Measured IDENTICAL fail lines (the branch is never reached -- the answer must be routed through a different arm). sweep20 (clean full, with the dedupe): 67 PASSED / no new red; mill stays 22.
- 2021-12-19 H seat TRIED and REVERTED (two neutral edits): setting the entry's spawn_target from effect.target in the select producer, and stamping pending.target_player_id from it inside rb_emit_choice. Measured sequential 20 unchanged, H1 seat unchanged, choice_routing/under_member green. The C test reads entry.choice_player_id (test_queue_entry_choice_seat); the stamp is per-entry and persists across prompts (Rust's early-out at queue.rs:707 has the same shape), so the H seat assertion needs the pending choice's own actor observable, not this route.
- 2026-12-19 RE-MEASURED cleanly in the real tree and REVERTED: preceding_moved selection-first order -> mill 22 -> 32, sequential unchanged. The earlier mirror measurement was therefore valid, not drift.
- 2026-12-19: parity_enums GREEN (stale corpus census pins updated to the measured 2663 actions / 2130 zone values / 236 states; the *_unknown == 0 gates all pass) and parity_support GREEN (the test guard loop now STOPS at a non-skippable SelectCard like Rust drain_choices_picking_first, instead of answering the mandatory hand-discard with an empty selection before asserting on it). Red-suite ranking tip (from the sweep logs): parity_group_names 1, then a block of 2-line suites. parity_group_names single failure is parked: its premise (empty group string must not match ALL) is C-authored and may contradict Rust own contains(empty) terms (unit == gn for empty units, series.contains(empty)).
- 2026-12-19 TRIED and REVERTED: decrementing energy_active for WAIT-state energy placement in finalize_card_movement (Q173). surplus_heart stayed 2 and parity_under_member regressed 0 -> 10 -- the placement paths differ per source and a blanket wait adjustment double-corrects the ones that already use add_card_wait. Under-member re-verified green after the revert.
- 2026-12-19: parity_auto_abilities GREEN (test asserted the retired 0x8000 gained-index constant; now RB_GAINED_ABILITY_INDEX_BASE = 10000, types.rs:424), parity_cost_compound GREEN (fixture encoded card_type as a raw extra; the decoder only writes the typed field, so validate and pay disagreed -- now typed), audit_zones GREEN (draw guards used the old RB_MAX_HAND=40 cap; the hand bag backs RB_MAX_ZONE and Rust's Hand is unbounded). Search_reorder and energy_remainder re-verified green.
- 2026-12-19: enums, support, auto_abilities, cost_compound and audit_zones flipped GREEN this run (suite total 67 -> 72 on the next sweep).
- 2026-12-19: parity_look_reveal's unmatched-path case PARKED. The followup DOES execute (look.c:1836-1838 is reached: the pool is discarded and no prompt opens), but modify_score resolves recipients over live/success/stage cards (score.c:630-688) and the fixture board is empty, so nothing applies. The test's expectation that a player-level score becomes 5 is C-authored with no Rust assertion located; not changed on a guess.
- 2026-12-19: parity_rules_conditions2 GREEN (N_HIMENA constant had a space the printed name lacks; Rust compares whitespace-stripped name_key, the C raw strstr) and parity_gain_delta GREEN (heart-colour fixture added only ONE hand card for a discard-2 cost, so the cost auto-declined and pick_many consumed the colour prompt; the Rust twin adds two). Seven suites flipped this run: enums, support, auto_abilities, cost_compound, audit_zones, rules_conditions2, gain_delta.
- 2026-12-19: surplus_heart Q173 PARKED. An [ENERGY_ADD] probe at rb_energy_add_card never fires around the failing measurement, so the 2 active energy do not come from the wait-state placement; they most likely come from the ordinary energy phase during the multi-turn drive_past_placement walk. The test premise (active == 0 after the walk) is fragile/needs an oracle check before changing the engine. Probe removed, mirror restored.
- 2026-12-19: sweep21 confirms 74/181 PASSED (the seven flips). decode_bytecode_shape GREEN (artifact census pins re-synced: 2460 pairs -- independently sum(card_count) over abilities.json -- 111863 bytecode, 857954 strings) and move_cards GREEN (the mandatory 2-candidate/1-count selection DOES prompt, selection.rs:196-208; the old no-prompt expectation was C-authored). Running total this run: 10 suites flipped.
- 2026-12-19: parity_state_family GREEN. modify_score now REFUSES operation=set on live_total and applies nothing (score.rs:274-287 -- it would silently behave as add); the test_parity_score_effects pin that expected the silent accumulation was corrected to the refusal, leaving that suite at its 4 pre-existing failures (no regression). Eleventh suite flipped this run.
- 2026-12-19: tp_activation_offer GREEN. The ability-offer sink tagged rows with RB_ACTION_ACTIVATE_ABILITY (an ability's own action spelling) while Rust's single ActionType carries UseAbility for the main-phase action; the C setup twin is RB_SETUP_ACT_USE_ABILITY (and is what rb_setup_execute_action can execute). The three tests that check ACTIVATE_ABILITY were already dead branches (test_parity_wave1c.c:1538 documents it is never emitted), so nothing else changes. Twelfth suite flipped this run.
- 2026-12-19: parity_custom_misc GREEN in the MIRROR (real-tree application pending sweep22). Two omissions kept pay_cost_all:discard_all from running: it was absent from the executor table (so rb_execute_effect_ex's has_executor guard skipped the dispatch entirely) and from the misc routing list (misc.c:3032 already handles the exact literal). Both added. Thirteenth suite flipped this run.
- 2026-12-19: parity_per_card e_kibiriver PARKED. The select answer cannot re-check its own filter: rb_clear_pending_choice clears resume_is_select/resume_eff BEFORE the handler runs (measured [LOOK_ALLOWED] is_select=0 eff=0x0), and the parked select (g_look_pending_select) is cleared too (parked=0x0). Without the select effect surviving the answer, the Kasumi characters filter cannot reject the revealed filler -- resolver-owned context again. Mirror restored, no change kept.
- 2026-12-19: artifacts_consistent GREEN. The generation_manifest.json c_artifacts block was stale metadata (strings 858019 -> 857954, bytecode 111858 -> 111863, FNV 3293432433 -> 3806269600, pairs 2461 -> 2460); the committed tables and the canonical blob already agreed (their cross-generation checks passed). Fifteenth suite flipped this run (sweep22 confirmed 79; custom_misc and artifacts_consistent followed -> 81 expected).
- 2026-12-19: parity_draw_until_count GREEN in the MIRROR (real-tree application pending sweep23). The fixture set 	g.state.active = 1 as a proxy for the ability master, but the master is the current ENTRY's player_id (fallback activating_card's owner) and is deliberately NOT the turn player (abilities.rs:2900-2916, game_state_abilities.c:1501-1530); pushing a p2 constant-context entry instead makes resolve_target_player_mut(self) reach p2. Sixteenth suite flipped this run.
- 2026-12-19: audit_triggers PARKED (2 cases). A6: the same_unit_name prompt now raises; the PAIRED POSITIVE plain optional hand cost still auto-declines with [PAY_MC_SHORT] n_matching=0 count=1 (>0 cards in hand), so the C's hand-cost matching loop (cost.c:1492-1504) rejects cards Rust hand_cost_matching_indices accepts -- compare the filter fields next. A7 is a documented parser gap: cost_values has no RbChoice member (rabuka.h:913-940).
- 2026-12-19: audit_triggers GREEN -- the cost_values parser gap is CLOSED as a real feature: RbChoice carries cost_values[16]/n_cost_values (append-rule field), the reveal cost copies the parsed values onto the prompt (handlers.rs:1306), and a hand answer with cost_values rejects any card whose cost.or(score) is not listed by re-offering the same choice (the prompt fields survive rb_clear_pending_choice). A prompt carrying cost_values is treated as a reveal answer even when no entry cost is reachable (the inline path). harness_self re-pinned to 1097976 B (+1288 from 17 RbChoice copies). Eighteenth suite flipped this run.
- 2026-12-19: look_select GREEN in the MIRROR (real-tree application pending sweep24). Both followup cases asserted tg.state.p[0].score, but RbPlayer.score has NO engine writer anywhere -- the followup was unobservable by construction. The fixtures now use a draw_card followup (an untouched deck tail card) and assert the zone outcome; the multi case's exact hand count was updated for the drawn card. Nineteenth suite flipped this run.
- 2026-12-19: parity_score_effects GREEN in the MIRROR (real-tree sync pending sweep24). Two stale pins: per_unit_type is spelled member in the canonical corpus (the pin expected the legacy ・ｽl), and the ・ｽm・ｽ・ｽ・ｽt・ｽB・ｽN・ｽV・ｽ・ｽ・ｽ・ｽ position pin read the EFFECT's extras while position lives on the nested CONDITION (now rb_cond_get_str(e->condition, position)). Twentieth suite flipped this run.
- 2026-12-19: look_select and parity_score_effects GREEN in the REAL tree (mirror fixes copied and re-verified). sweep24 (full gate for cost_values): 83/181 PASSED, no new red -- audit_triggers and parity_draw_until_count confirmed. 85 expected after these two.
- 2026-12-19: parity_rules_conditions GREEN (21st suite). The heart-colour answer now does what Rust's handle_heart_selection does (target.rs:566-581): write a HEART OVERRIDE on the activating card (falling back to resume_host, since activating_card is unreliable on continuations) instead of pushing the COLOUR INDEX into selected_cards -- that index had leaked into cid resolution ([SET_HEART_APPLIED] applied cid=1). D2's fixture was also corrected to stamp owner 1 like its Rust twin (live_card_zone_movement_test.rs:93). gain_delta, under_member and choice_routing stay green.
- 2026-12-19: target_selection GREEN (22nd suite). Both cases read heart06 through colour 5 / RB_HEART_PURPLE (heart05); heart06 is RB_HEART_ORANGE (util.c:3466), a leftover from test_get_heart_modifier's removed remap (test_game.c:760-770). The engine already applied +4 to the right member ([HEART_APPLY] t0=<picked> final=4).
- 2026-12-19: ported_generated 5 -> 2. generated_target_selection read heart06 as RB_HEART_PURPLE (heart05); corrected to RB_HEART_ORANGE (util.c:3466) like target_selection. TRIED and REVERTED: arming movement watchers (rb_trigger_auto_abilities_for_movement with either seat) after position_change:opponent:front's area move -- neutral, the watcher still does not fire. sweep25: 87/181 PASSED, no new red (look_select, rules_conditions, score_effects, target_selection confirmed).
- 2026-12-19 TRIED and REVERTED: explicit-event movement trigger after position_change:opponent:front (rb_trigger_auto_abilities_for_player_with_event with the moved batch) -- ported_generated stayed 2, sequential 20, choice_routing green. The opponent movement watcher still does not fire; next probe would be which trigger string koko's ability carries and whether it is enqueued at all.
- 2026-12-19 koko watcher fully traced: ・ｽ・ｽ ・ｽﾂ会ｿｽ PL!SP-sd2-002-P ab#1 is ・ｽ・ｽ・ｽ・ｽ/・ｽ^・ｽ[・ｽ・ｽ1・ｽ・ｽ movement_condition position_change with trigger_event area_move watches_area_move (fires on opponent effects). At the position_change:opponent:front answer: pce=0, tam=1, moved=2977 -- the tm_match arm (state.rs:869-908) needs activating_card == the moved card AND in_current_batch (moved_cards/snapshot/global), and the C has no moved_cards carrier in the condition context, so the scan queues 0. Probe removed; the same resolver-owned-context item.
- 2026-12-19 CAVEAT: the isolated mirror is NOT trustworthy after a header-only change -- its Makefile does not rebuild every object on include changes, so it can measure a stale build (mill read 32 there vs the real tree's 22 with identical sources). Use the real tree for measurements; the mirror only for experiments with a forced rebuild.
- 2026-12-19 CORRECTION: the preceding_moved selection-first order was still in the REAL tree (the earlier revert copied the real file into the MIRROR, not the other way) -- it kept parity_mill_deck at 32. Truly reverted now: mill back to 22. The heart-override answer handler was briefly reverted on a false suspicion and re-applied: parity_rules_conditions GREEN, mill 22. Lesson recorded: always revert the tree where the change was made, and verify the count after every revert.
- 2026-12-19: parity_rules_extra GREEN (23rd suite). rb_generate_state_hash now mirrors the Rust fingerprint: turn, phase, derived current_turn_phase, the ordered card-id vector of every zone (hand/deck/energy deck/energy zone/waitroom/live/success/stage/under-cards), the orientation ledger, prohibition/temp-effect counts and rps_winner -- it used to push only zone LENGTHS and stage ids, which after the 64-bit history fix became live false positives on same-length hands and phase changes. The two latent-fingerprint tests were corrected to the Rust property they describe (clear the history between samples; a->b->a is only a repetition WITHIN an uncleared history) and the old never-fires characterization now asserts the detector fires and stops growing the history at the first repetition.
- 2026-12-19: parity_state_effects2 GREEN (24th suite). Three distinct causes: (1) s_match_chars / s_matches_excluded_tokens passed the multibyte delimiter set "縲・" to strtok, which splits on BYTES -- 陌ｹ繝ｶ蜥ｲ contains 繝ｶ (E3 83 B6), so the E3 of 縲・cut the group name mid-character and exclude_group_names never matched; a tokenizer now folds 縲・to ',' and splits on ASCII only. (2) set_heart_type member-target fixture staged two generic fillers against group_names 陌ｹ繝ｶ蜥ｲ -- zero candidates is the Rust no-op -- so it now stages the Nijigasaki print. (3) all_blade_timing's prohibition note omitted treat_as, and prohibition/prohibition_effects were char[64][48] while Rust stores Vec<String>; both are [96] now (hdr change, full rebuild) and harness_self re-pinned 1097976 -> 1104120 B (measured by its own sizeof line).
- 2026-12-19: max_distinct_names GREEN (25th). card_lookup_fallbacks pinned ids from an older dense card table (705/1691/913); on the current corpus Rust cannot even reach them (e.g. 'PL!HS-pb1-003' only matches the PL!HS-PB1- prefix family; old 705 is PL!HS-bp1-031-PE). Re-derived from get_card_id's chain: 950/2047/1167, and the PL!SP-pb1-002-P+ pin 2259 -> 2738. The C resolver itself already matched Rust step for step.
- 2026-12-19: parity_characterization GREEN (26th). Three stale corpus goldens updated against the JSON statistics block (unique_abilities 936 -> 1143, total_abilities 2011 -> 2460, cards_with_abilities 1565 -> 1908); the C decoder measured exactly the JSON's own numbers.
- 2026-12-19: performance_phase_rules GREEN (27th). The yell heart gain (Sumire heart06 / Wien heart03) IS applied with the right colour and count, but the test read it AFTER a full turn while the duration is 繝ｩ繧､繝也ｵゆｺ・凾縺ｾ縺ｧ; the case now tracks the peak modifier during the turn walk, which is what the Rust positive coverage does (it reads during the live). No engine change needed for that case.
- 2026-12-19: parity_fw_effects GREEN (28th). FW-F1's fixture staged exactly `count` cards, so the mover auto-took and the only prompt left was the deck-order one (owned by s_order_*/g_look, not resume_eff). A third hand card forces the mover's own selection prompt, which is the path that parks the routed clone.
- 2026-12-19: parity_per_card GREEN (29th). Three engine fixes: (1) rb_effect_select_effect's empty-candidate guard now scans revealed_cards (rb_zone_cards gained that arm), so an ability whose revealed cards all fail the character filter prompts nothing instead of offering them; (2) rb_move_resolve_from_revealed_cards' filter now carries characters/exclude_characters/exclude_group_names from filter_subset(); (3) in move_missing's placement loop the relay-source removal is skipped for revealed_cards (its resolver already drains them and move_port_remove_any does not even scan that zone -- it was deleting the copy just placed in the destination, collapsing four same-id cards to one).
- 2026-12-19: parity_resolver GREEN (30th). rb_card_matches_cost_limit now mirrors Rust's Option semantics: Card carries has_cost/has_score from the record, the compared value is cost.or(score), and a card with NEITHER fails a present limit (it used to read a zeroed field and pass).
- 2026-12-19: parity_score_per_card2 NOT green: the two Q253 score assertions now pass in both cases (re-baseline of live_pre_score on every LVD entry, mirroring resolution.rs:1303, plus excluding revealed_cards from choice_reveal_is_legacy_text -- that substring test routed the normal revealed-cards SelectCard into the reveal-cost arm, which re-pushed the picked card into the pool). Both cases now fail only their C-authored CENSUS check (+1 card), which suggests one placement too many in the mover continuation; the exact seat is not yet pinned.
- 2026-12-19 audit_conditions: the real cost-limit failure is fixed -- eval_state_change now applies Rust's per-participant cost_limit gate (state.rs:774-787, cost.unwrap_or(0), operator default "<=") and the group_names gate (state.rs:791-801), and eval_state reads from_state/to_state from the nested trigger_event Condition when they are not at the top level (the corpus carries them nested; Rust's parser flattens them). THREE setup-bug fixtures remain: PL!S-bp6-002-P (RB_COND_COMPARISON + aggregate), PL!N-bp7-022-N (RB_COND_STATE + group_names) and PL!N-pb1-004-P・・(RB_COND_MOVEMENT, no key). The JSON proves the nodes exist (aggregate at .condition.conditions[] type comparison_condition; group_names at .condition.conditions[] type state_change_condition; not_moved nested under temporal_condition.condition), and the C decoder does handle conditions[] arrays (vm.c:1697) and nested condition (vm.c:1778), so the next step is dumping the decoded tree on the failure path to see which variant/field is missing.
- 2026-12-19: audit_warnings GREEN (32nd suite). A0/A1-A4/C10 were stale corpus pins: an independent pair-weighted census over cards/abilities.json with the SAME condition-subtree walk the test uses reproduces the C's numbers exactly (guard 41, flat 25, trigger_event-only 16, preceding_moved 0). A4=0 is truthful (that Rust term currently matches no node) and is kept as an explicit pin so the suite reports it.
- 2026-12-19: condition_evaluation GREEN (33rd suite). One engine fix: the center/opponent cost-comparison branch (condition.c) now mirrors comparison.rs:459-491 evaluate_position_cost -- self card must exist, group_names (ANY) and card_type filter only the self card, both sides use PRINTED cost with no modifiers, opponent threshold is unconditional. The old body called rb_mods_get_cost((RbMods *)g, ..) on a struct where mods is not at offset 0 (out-of-object read) and added modifiers Rust never adds. Two test observables corrected: the both-players case stopped one pass before the victory rollover that expires live_end blade, and the snapshot score case asserts the surviving +1 modifier (the C snapshot has no score-line field; Rust writes lines into snapshot.breakdown.scores).
- 2026-12-19 sweep29: 96/181 PASSED, no regressions. Still-red families being chipped: parity_score_per_card2 (census only), parity_per_card2 (a11 ordering prompt, a3/e2 gained-ability, e3 precondition), parity_deploy_move_missing (deploy continuation after the hand select -- the resolver-owned-context item), parity_queue_resume (pending-batch dedupe is a deliberate deviation; the skip case needs effect_started stamping).
- 2026-12-19 a11 TRACED (parity_per_card2): both live-start autos ARE enqueued -- [LIVE_START_SCAN] live_card_zone cid=3006 ab=0 and stage cid=3007 ab=1, both queued=1 -- yet no [ORDER_PROBE] line prints, i.e. the Rule 9.5.3 ordering loop in rb_process_player_abilities_depth_full (game_state_abilities.c:4368-4387) never sees them; the pending prompt right after is a SelectCard. rb_process_player_abilities_depth_full has no caller on this path in src/, so the queue is consumed by rb_drain_ability_queue directly, resolving the first ability before the second is considered. Rust phases.rs runs process_pending_auto_abilities once after both scans and its Rule 9.5.3 branch orders the tied entries. Next step: route the live-start queue drain (phase.c live-set arm) through rb_process_player_abilities_depth_full (or teach rb_drain_ability_queue the ordering check), then re-run parity_per_card2 and the full gate.
- 2026-12-19: Rule 9.5.3 ordering enablement TRIED and REVERTED. The answer handler resolve-first step WAS ported (rb_resolver_handle_auto_ability_selection now runs rb_process_current_ability on the promoted entry before re-entering the scan, mirroring actions/mod.rs:1235-1245); that alone measured 97 PASSED (sweep30, no regressions). Emitting the ordering prompt in rb_process_player_abilities anyway HUNG the gate inside condition_evaluation (~9.7 h CPU before being killed): the C pending list still does not reproduce Rust's coherent per-seat execution context, so the handler fix is necessary but not sufficient. The handler fix is kept; the prompt stays disabled and the comment now records the measured hang.
- 2026-12-19 data regen: cards/build had drifted (abilities_strings.bin 857966 vs the 857954 the C tables were built against; HEAD was 858039), which wedged every build behind the data guard. Ran `tools/regen_all.sh --c-only` under Git bash (WSL bash is broken here): NUM_ABILITIES=1143, pairs=2460, TABLE_LEN=857966, bytecode=111868. Moved the Makefile canonical pin (STRINGS_BYTES/SHA256) in the same change, re-synced generation_manifest.json c_artifacts (offsets 7008, interned 7007, bytecode 111868, table 857966, FNV 1460494303) and the decode_bytecode_shape census pins. sweep35: 93 PASSED (the regen cost 4 suites, all census/golden class). decode_bytecode_shape, artifacts_consistent and coverage_gate are green again. describe_golden REMAINS RED: ability 193 now describes as "Reveal 1 card from top of deck ... from revealed cards" where the stored Rust golden says "from hand ... from selected_cards" -- the golden fixture is Rust-side test data generated from an older corpus, so it needs a Rust-side regeneration, outside this C-only port.
- 2026-12-19: e2 FIXED (parity_per_card2): rb_process_current_ability decoded entries with the printed-only rb_decode_card_ability, so a queued GAINED ability (ability_idx >= RB_GAINED_ABILITY_INDEX_BASE) silently resolved to nothing; it now uses rb_resolve_card_ability_at, the same gained-aware entry point the queue drain already used. sweep37: 96 PASSED, no new red.
- 2026-12-19 a3 ANALYSED (parity_per_card2): the C engine is not the stale side for the hand delta -- the Rust twin (live_start_member_count_branches_draw_discard_heart_and_score_test.rs:139-169) explicitly says the old "p1 hand > control" assertion only held while the discard leg wrongly applied to the OPPONENT ALONE, and asserts p1h==c1h, p1w==c1w+1, p2h==c2h, p2w==c2w+1. Measured C: sunny p1h=1 p1w=1 p2h=1 p2w=0 vs ctrl 1/0/0/0 -- p1 matches, but P2 keeps the drawn card and discards nothing, so the `target:"both"` + multiple_targets discard leg runs for P1 only (move_missing.c reduces "both" to pl=actor). The C test still carries the old single hand assertion and should be replaced with the four Rust ones once the both-target discard is fixed.
- 2026-12-19 a3 CONT: the a3 test now carries the four Rust assertions (p1h/p1w/p2h/p2w vs control), and the C's `target:"both"` split condition in rb_move_execute_move_cards_ported was corrected to Rust's primary term (move/mod.rs:776-780; the C only had the legacy deck+multiple_targets term). Measured: P2 still discards nothing and a [BOTH_MOVE] probe never fires, so the discard leg does not even reach that split -- it must execute through the take-prompt path (rb_move_prompt_card_selection / the SelectCard answer) instead. Next: instrument that path for the second seat. sweep38: 96 PASSED, no new red.
- 2026-12-19 a3 CONT2: the split is the EXECUTOR seam, not the move function -- rb_executor_execute calls rb_misc_handle_both_targets for every action (executor.c:306), with Rust's self-first ordering. P1's discard raises a SelectCard prompt (2 hand candidates, count 1), which is exactly the condition under which the opponent arm is DEFERRED (target.rs:129-138) as a parked pending action. P2 never discards, so the parked opponent arm is not resumed after the self arm's prompt -- the resolver-owned continuation family again. Evidence: [BOTH_MOVE] never fires, P1 discards (+1 waitroom), P2 keeps the drawn card (hand 1, waitroom 0). The both-target condition correction in move_missing.c stays (it is Rust's exact term) even though a3 does not reach it.
- 2026-12-19 a3 CONT3 (definitive): a [BOTH_ARM] trace shows draw_card dispatching BOTH arms (self then opponent) but the discard move_cards dispatching ONLY target='self'. The opponent arm is parked exactly when the self arm opens its SelectCard prompt, and it is never resumed afterwards -- so a3 is the pending-batch/resolver-context family, not a take-filter bug. The target-aware pend_same_identity refinement stays (correct Rust semantics; sweep39 96 PASSED, no new red). Next real fix is the parked-action resume after a choice answer, which also underlies parity_queue_resume and the deploy continuation.
- 2026-12-19 a3 CONT4 (mechanism): rb_resolver_resume_pending_actions (choice.c:654-747) takes the parked batch with rb_queue_take_pending_actions at :701, which FREES every effect and returns only a count; the loop then calls rb_drain_ability_queue n times without executing them. The comment at :665-700 documents why executing there is currently worse overall (measured: +8 cce_gaps, +7 sequential failures when either faithful form is used) -- the C entry path usually runs those effects already. For a3's deferred opponent discard arm the entry path does NOT run it: [BOTH_ARM] shows draw_card dispatching self AND opponent, while the discard move_cards dispatches self only, and P2's waitroom stays empty. That is the resolver-owned-context item in its exact form: the batch mixes already-run and still-parked actions and the C cannot tell them apart. A fix needs per-action 'ran' tracking (or Rust's coherent execution context), not a blanket execute or a blanket discard.
- 2026-12-19 a3 CONT5: TRIED and REVERTED a NARROW version -- execute only the opponent-tagged parked actions before the batch is taken/freed. Measured on parity_per_card2: a3's two P2 assertions PASS, but a7 ("only two prompts total"), a8 ("no heart target choice when no mu's member") and a9 ("tier 2 does not trigger with only 1 member") all break with extra SelectCard prompts: 4 failures vs 3 before. The opponent arm does need running, but running it also re-opens prompts the entry path had already resolved, which is the same already-run/not-run ambiguity. Reverted; count re-verified at 3 failures. Real fix is per-action ran tracking, as above.
- 2026-12-19: rb_card_matches_group_str now compares the card's STORED group field (rb_card_string(c.group_idx)) like Rust's `card.group`, instead of rb_card_group_name() -- a value DERIVED from the series that maps the generic series 繝ｩ繝悶Λ繧､繝厄ｼ・to ﾎｼ's and so matched every generic-series card. sweep40: 96 PASSED, no new red (hot predicate, full gate measured).
- 2026-12-19 parity_restriction_invalidate DIAGNOSED: its premise CHECK ("LL-PR-004-PR is NOT a ﾎｼ's card -- unit AiScReam, no series") contradicts the Rust oracle. cards.json: LL-PR-004-PR = 諢帚劭繧ｹ繧ｯ繝ｪ縲懊Β・・ unit AiScReam, series 繝ｩ繝悶Λ繧､繝厄ｼ・ The C and Rust series matchers are logically IDENTICAL for ﾎｼ's (each series line containing 繝ｩ繝悶Λ繧､繝厄ｼ・without 繧ｵ繝ｳ繧ｷ繝｣繧､繝ｳ/陌ｹ繝ｶ蜥ｲ/繧ｹ繝ｼ繝代・繧ｹ繧ｿ繝ｼ/闢ｮ繝守ｩｺ counts), so Rust ALSO classifies this card as ﾎｼ's. The fixture needs a genuinely non-ﾎｼ's LIVE card (with its score-dependent expectations re-derived) -- not an engine change.
- 2026-12-19: parity_restriction_invalidate GREEN (34th suite). The control was swapped from LL-PR-004-PR to PL!S-bp2-019-L (the card the Rust test itself uses): a bare 繝ｩ繝悶Λ繧､繝厄ｼ・series line counts as ﾎｼ's in BOTH engines, so AiScReam was never a valid non-ﾎｼ's control -- the Rust header records the same mistake. Its t2/t3 expectations are BASE_BLADE-based, so no numbers had to be re-derived. sweep41: 97 PASSED, no new red.
- 2026-12-19: audit_conditions GREEN (35th suite). Its three remaining setup-bugs were a TEST-side search bug, not engine gaps: find_cond_in_effect compared only each effect's ROOT condition variant and never delegated to the recursive match_cond, while the wanted nodes are nested (aggregate under a compound's conditions[], group_names under state_change, not_moved under a temporal's `condition`). A tree dump (env-guarded, kept as RB_COND_DUMP diagnostics) showed each node present with the right variant and key; routing the four condition slots through match_cond fixed all three. 12/12 cases, 23/23 assertions. sweep42: 98 PASSED, no new red.
- 2026-12-19 ported_generated (2 result lines, 1 FAIL: "generated opponent movement watcher fires"): the entry trigger snapshot is NOT the missing carrier -- rb_trigger_auto_abilities_for_movement (game_state_abilities.c:2937-2942) passes g->recently_moved into rb_trigger_auto_abilities_for_player_with_event, which stamps e->trigger_moved_cards (game_state_abilities.c:2128-2133). The remaining gate is `this_card_moved` (condition.c:1809-1846), which only evaluates for cid == g->activating_card; movement.rs:1350 does the same for activating_card_id, so the open question is which card is activating at that point in each engine, not a missing C field. Needs a paired activating-card trace before any change.
- 2026-12-19 ported_generated TRACE: [MOVE_DBG] on the position_change arm reads `act=0 pce=0 tam=1 tam_ids:2977(eo=1) snap_n=0 recent:2977 pce_match=0 tm_match=0`. So the moved watcher IS in turn_area_movements (effect_only) and in recently_moved, and the entry snapshot is EMPTY; the only reason tm_match fails is that g->activating_card is 0 at evaluation instead of the watcher (2977). If it were the watcher, the existing recently_moved disjunct would already match. The activating card is therefore the divergence to fix (set for the watcher's resolution), not the batch carrier.
- 2026-12-19 ported_generated CONT: pce is also 0 at evaluation, so BOTH Rust disjuncts are starved: position_change_events are pushed in modifiers.c:1173-1199 and cleared at game_state_abilities.c:609, and the activating card reads 0 where the watcher is 2977. Rust's pce_match would short-circuit before the activating-card test at all, so the recorded position-change event is the first thing to restore; the activating-card context is second. No engine change attempted yet -- each needs a full gate to verify.
- 2026-12-19: ported_generated GREEN (36th suite). The condition was evaluated INLINE at the enqueue-time scan (queue EMPTY, cur=0 n=0), so g->activating_card was a leftover 0 while the caller already named the watcher as host. eval_movement now uses the host card as the activating identity when no queue entry exists (Rust only evaluates conditions with the resolver attached, so this restores the same identity rather than inventing one). The moved card was already in turn_area_movements and recently_moved. sweep43: 99 PASSED, no new red.
- 2026-12-19 parity_score_per_card2 (census +1) TRACED: before the post-live passes p0 h=1 w=0 d=20 l=1 s=0 rev=0; after h=2 w=12 d=8 l=0 s=1 rev=11. Net +1 while the reveal pool still holds 11 cards at the end: rb_clear_revealed_cards has NO caller in the C tree, so the pool is never cleared at live end (Rust clears at cleanup after LVD). The four Rust-twin score assertions now pass; the census is a C-authored guard that needs a per-card trace of the yell/live-success moves before it can be called a duplication or a stale premise.
- 2026-12-19: WIRED the missing rb_clear_revealed_cards caller at the point LVD COMPLETES (live.c, after live_victory_stage = 0; a paused LVD returns earlier and keeps its pool). Rust clears the pool in the post-LVD cleanup. The call was declared locally (no header carries it). Measured NEUTRAL: sweep44 99 PASSED, no new red, no newly green. Kept as a faithful lifecycle fix, not a suite win.
- 2026-12-19 parity_score_per_card2 census IDENTIFIED: the +1 is card 3006 (the moved live) -- the before/after hand dump shows it entering the hand while ONE other copy of 3006 still exists (the probe searched p0 deck/discard/live/success, p1 hand and the reveal pool; rev=0 at both points). Next step is to find that second copy's bag and decide whether the C's yell is a peek where Rust's moves the card out.
- 2026-12-19 parity_score_per_card2 census CONT: an all-bags count of 3006 (both seats' hand/deck/discard/live/success/energy/energy deck/stage/under + resolution) reads exactly 2 with resolution_n=0, and the earlier search already covered p0 deck/discard/live/success, p1 hand and the reveal pool -- so the second copy sits in p0 success (where the performed live goes) while a same-id copy is in hand. The census counts IDS, not instances, and template ids are shared, so it can flag legitimate aliasing; the premise needs per-instance identity before it can be called a duplication.
- 2026-12-19 parity_score_per_card2 census RESOLVED in identity terms: galaxy (the performed live) is 2046 and goes to success; the duplicated card is the YELL copy 3006 (yell_live), which after the passes sits BOTH in p0 hand and in p0 waitroom index 0 (not deck/revealed/p1). So the same instance reached two destinations: the discard-all of the revealed pool AND Kanan's take-to-hand both processed it. That is a real double-destination bug, not template aliasing. Next: trace the order of the take vs the discard-all for that card.
- 2026-12-19 parity_score_per_card2 census CONT2: destination precedence was fixed in rb_resolver_handle_revealed_cards_selection (resume_eff dest -> resume_move_destination -> prompt target -> waitroom; the old fallback used the PLAYER name 'self' as a zone). Re-tracing with RB_TRACE_CARD=3006 now shows `choice_send/place_in_zone cid=3006 dst='hand'` ONLY -- no waitroom write through either central placement point. So the second copy is written by another path: candidates are rb_waitroom_add, look_append_cards(discard) or a direct bag push. sweep45: 99 PASSED, no new red.
- 2026-12-19 parity_score_per_card2 census CONT3 (mechanism): the direct waitroom pushes on this path are many, but the owned-candidate test in resolve_source_revealed_cards (move.c:1693-1712) counts a card as OWNED when it sits in the WAITROOM too. So once the yell has discarded 3006, Kanan's take still treats it as an owned pick, removes it from the revealed pool and places it in hand -- leaving the waitroom copy behind: the measured hand+waitroom pair. In Rust the pool is not discarded yet when live success resolves, so the same predicate cannot double-count. The next fix is therefore the ORDER of the yell discard vs live-success resolution (or excluding waitroom-resident copies from the owned set), not another placement site.
- 2026-12-19 CORRECTION: the "exclude waitroom" option is NOT faithful -- Rust's owned predicate explicitly includes `player.waitroom.cards.contains(&cid)` (source.rs:1676-1692), so changing it would diverge from the oracle. What remains is an ORDERING fact: whether Rust's yell discard (resolution-zone drain at 8.3.14) already put the card in the waitroom before the live-success take. Reading the C and Rust source shapes cannot settle it; it needs a Rust oracle run (a filtered cargo test), which this session's rules restrict to known-failing-test diagnosis. Parked at that decision point: either the census premise is stale (Rust duplicates too) or the C discards the yell pool earlier than Rust.
- 2026-12-19 parity_realcard_walkthrough (7) triaged: U3 (PL!-PR-014-PR 蝨堤伐豬ｷ譛ｪ, 逋ｻ蝣ｴ reveal 3 / draw if no live) -- the 3-step blind reveal chain re-prompts correctly (3 -> 2 -> 1, blind/is_reveal/target all preserved), but the trailing "draw 1 when no revealed card was live" leg never runs: P1 hand is 0, expected 1. Same post-choice continuation-loss shape as the pending-batch family. D2 (Dia) fails 4 assertions around the deck-top ordering follow-up: 2 hand cards should go to the deck (deck back to 10, hand 2) but only 3 moved (deck 7, hand 5) -- the multi-card move-to-deck continuation again.
- 2026-12-19 U3 CONT: a [PENDING_TAKE] dump (env-guarded RB_TRACE_PENDING) shows NO pending batch taken after the third pick, so the trailing draw leg is not in the batch that rb_resolver_resume_pending_actions consumes -- it may never be parked at all. Next: trace at PARK time (compound.c save_remaining / the sequential tail) whether the draw leg is stored after the final reveal answer.
- 2026-12-19 U3 CONT2: a [SAVE_REMAINING] dump shows NO park at all for U3 -- the tail is not in pending_actions, so per-action ran tracking on that batch would not help this case either. The reveal chain is driven by the hand-reveal re-prompt in choice.c (~3260) whose final answer calls clear_choice_state_and_resume; the continuation for an INLINE 逋ｻ蝣ｴ lives in queue.deferred, which rb_clear_pending_choice NULLs -- the documented inline-context gap. This is the same resolver-owned item, now with U3 as a third witness (after a3 and deploy continuation).
- 2026-12-19 U3 CONT3: the generic SelectCard arm DOES execute the captured deferred effect (choice.c:6193-6203), but the gate is `!rev` -- and U3's prompt IS a reveal prompt, so the arm deliberately skips it and the reveal handler's own clear_choice_state_and_resume is what must carry the tail. The trailing draw is therefore lost between the reveal handler's resume and the sequential tail (deferred is restored for a NEXT prompt at :6175 but never re-executed for a reveal answer).
- 2026-12-19 U3 CONT4 (measured): at the continuation point [CONT_SIB] reads cont=0x0 cont_from=1 rev=1 def=0x0 -- BOTH the parked parent and the deferred effect are NULL, so rb_resolver_continue_siblings has nothing to run (its own trace: from=1 n_child=-1 host=56 act=0 condflag=-1). The tail was lost EARLIER: the reveal handler's re-prompt chain (3 -> 2 -> 1) rebuilds the choice without preserving the parent continuation or the deferred effect. Next: inspect that re-prompt builder (~choice.c:3240-3285) and make it carry cont/deferred across each re-offer, then re-run parity_realcard_walkthrough and the full gate.
- 2026-12-19 U3 CONT5 (plan): the re-prompt builder itself never touches deferred -- the dispatcher restores it after each round only while a NEW prompt is open (choice.c:6175), and on the FINAL reveal answer def is already NULL (probe) and cont was never parked. Candidate experiment: execute the captured deferred effect on a reveal answer when no new choice was raised (widen the `!rev` gate at :6193), guarded so the root cannot redo the reveal; measure the full gate before keeping. Not applied -- the last two resolver heuristics measured worse and were reverted, so this needs the gate, not a guess.
- 2026-12-19 parity_blade_under EXTRA case TRACED: [UNDER_MEMBER_COUNT] shows the count IS host-scoped (host=3006 pool=3, host=3007 pool=3, matching per_unit.rs:912-925 under_member_cards), but [BLADE_APPLY] activating=3006 n_targets=2 final=1 lim=2 t0=3006 t1=3007 applies the +1 to BOTH hosts, giving left=1 center=2. Rust's apply_blade_resource (resource.rs:1627-1636) clamps non-all targets with take(final_count); the C's candidate loop (misc.c:708-710) has no clamp. Note the EXTRA test is C-authored (not a Rust test), so its 1/1 expectation is unverified; the clamp is the oracle-backed fix. Plan: clamp the candidate loop to final when !is_all, then measure parity_blade_under + full gate after sweep46 finishes.
- 2026-12-19: parity_group_names GREEN (37th suite). Its T8 empty-string assertion contradicted the oracle: Rust name arm is n.contains(empty) (true for every card) and the unit arm matches every unit-less card, so UNIVERSAL match is parity behaviour, not the permissive bug. The test now pins 3006/3006 matching; the permissive-matcher guard stays in t2 (non-empty nonsense group). sweep46: 100 PASSED (99 -> 100), no new red.
- 2026-12-19: parity_blade_under GREEN (38th suite). The failing EXTRA assertion was the missing final_count clamp in the blade leg of resolve_gain_resource_targets (resource.rs:1627-1636: take(final_count) unless is_all). The C applied the full value to every filter-matched candidate. 47/47 tests. sweep47: 101 PASSED, no new red.
- 2026-12-19: cross_player_interaction GREEN (39th suite). The failing watchers all use movement="moves"; the passing ones use "position_change". The moves arm gated this_card_moved on the raw g->activating_card, which is a leftover (0) during the INLINE enqueue-time scan (no queue entry) -- the exact convention the position_change arm already fixed for ported_generated. Now uses act_cid (host card when the queue is empty). Hot condition path; sweep48: 102 PASSED, no new red.
- 2026-12-19 parity_energy_position_delta (10) worked, suite still red but 3 faithful fixes landed: (1) baton_touch arm now resolves location with the trigger_event fallback and applies group/cost_limit to the SAME card Rust picks (movement.rs:1238-1241, 1001-1012, 1107-1131) -- A3/A4 now pass; (2) position-destination prompts carry the ordered candidate list (filtered_indices) and the answer maps through it (area_select convention) -- the B2.1 gap is gone; (3) a position swap clears this_batch_triggered_ability_ids (queue.rs:236-243 per-batch lifetime), placed at the swap (not scan entry) because clearing at scan entry regressed parity_auto_abilities test_tas_batch_dedupe. B2.1 still fails on its two NEGATIVE blade assertions: the no-filter gain applies to all stage members, while resource.rs:1602-1621 falls back to SELF; porting that fallback regressed parity_rules_conditions, parity_fw_effects and parity_custom_misc (the C is_all heuristic and FW_F3 synthetic driver disagree with the uniform Rust rule), so it was REVERTED per the regression rule. sweep50: 102 PASSED, no new red.
- 2026-12-19 RESOLVED the B2.1 conflict: the self fallback (resource.rs:1602-1621) + the all_candidates restriction (2304-2319) were re-applied, and the THREE objecting suites turned out to pin non-Rust-backed expectations in synthetic C-authored effects: FW_F3 (test_parity_fw_effects) expected the second member to be credited; test_blade_opponent_target (parity_custom_misc) expected the opponent stage credited for an unfiltered effect; A3_rainbow needed the queue-entry carrier as the last self-id fallback (real card). The two synthetic expectations were corrected to the Rust rule with the oracle cited in the comment. parity_energy_position_delta GREEN (40th suite). sweep51: 103 PASSED, no new red.
- 2026-12-19 parity_queue_resume (7) TRACED: three distinct mechanisms. (1) rb_queue_extend_pending_actions drops identity-duplicate parked commands while Rust extend is a plain Vec extend; removing the dedupe measured parity_queue_resume 7 -> 5 but parity_sequential 18 -> 28 (the dedupe papers over a real double-park in the sequential flow), so it was REVERTED -- fix the double-park first. (2) After the first parked command opens a choice, the remainder is FREED by the answer path (rb_resolver_resume_pending_actions -> rb_queue_take_pending_actions) instead of being requeued like Rust requeue_remaining_after_choice (choice.rs:87-105). (3) After a skip the queue entry is REMOVED (rb_queue_get_entry(0) == NULL) where Rust leaves it with effect_started=true. (2) and (3) are the resolver-context/pending-batch family.
- 2026-12-19 parity_sequential double-park TRACED: all 9 dropped move_cards duplicates come from compound.c conditional_on_result re-entry (tagged each extend caller; only that site fired). Trying REPLACE (conditional_on.rs:39-45 reads as set_pending_actions(vec![finish])) measured parity_sequential 18 -> 37, so the append is load-bearing for other parked actions; REVERTED. The dedupe stays until the resolver-context rebuild. parity_queue_resume stays 7.
- 2026-12-19 pending-batch rebuild, first piece: the SELECT_TARGET skip arm now marks the interrupted entry effect_started=1 before the take (choice.rs:81-83). Suite count unchanged (parity_queue_resume 7: the entry removal happens later in resume_execution, so the marking is not the whole Rust behaviour), gate sweep52: 103 PASSED, no new red. Kept as a faithful, gate-neutral line. The remaining two queue_resume mechanisms (remainder freed after choice, entry removed after skip) need the coherent resolver context, since every local variant measured worse (see the earlier table in choice.c:682-696 and this log).
- 2026-12-19 pending-batch run tracking INFRASTRUCTURE landed: RbQueueEntry.pending_actions_ran[8] parallel flags (harness pin 1104256), maintained at the extend/take/adopt/shift sites; rb_queue_resume_pending_actions now releases already-run entries instead of re-executing; compound.c save_remaining marks its tail clones as already-run. TRIED AND REVERTED: swapping rb_resolver_resume_pending_actions take+loop for the flag-aware queue resume -- queue_resume stayed 7 and parity_per_card2 regressed 5 -> 8. Gate sweep53: 103 PASSED, no new red.
- 2026-12-19 pending-batch CONT: the regressed per_card2 cases with the flag-aware swap are EXACTLY a7/a8/a9 (SUNNY tiers) -- the same three that broke when only the opponent-tagged arm was executed. So executing any subset of the parked batch in the resolver re-opens prompts those flows already resolved, regardless of the flag assignment; the difference is structural (Rust resumes at the interruption point, the C re-enters the step). The both-target opponent arm still needs a different mechanism than pending_actions re-execution. Not blocked externally; the next slice is to resume AT the interruption point rather than re-executing parked effects.
- 2026-12-19 trigger_paths (11 -> 9): the expect_card_no fixture was wrong (PL!SP-SD2-025-SD2 does not exist; the corpus card is PL!SP-sd2-025-SD2, lowercase) -- corrected in the test. Riko deck-placement DIAGNOSED: the C offers a SelectCard over discard (the card selection) where Rust takes the single match DIRECTLY (move/source.rs:607-625), and the C has no deck-top-or-bottom prompt/placement at all (Rust move/mod.rs:429-443 prompts options [deck_top, deck_bottom] and places on answer; the C falls into rb_place_card_in_zone catch-all -> HAND, util.c:1506-1515). Needs both pieces: direct-take for <=count matches and the top/bottom choice arm.
- 2026-12-19 trigger_paths Riko CONT: the C ALREADY has Rust's direct-take branch (move.c:2040 mirrors source.rs:607-610), so the selection prompt means it was NOT reached: [THOSE_SRC] snap_n=0 those_n=0 first=-1 -- the resolving entry has NO trigger_moved_cards snapshot although the batch was [1848] and the enqueue builder stamps it (game_state_abilities.c:2130-2137). So rb_move_resolve_from_those_cards returns -1, the caller falls back to a discard selection, and the answer places with destination=deck_top_or_bottom into rb_place_card_in_zone's catch-all -> HAND (util.c:1506-1515); Rust prompts [deck_top, deck_bottom] and places in the deck (move/mod.rs:429-443). TWO gaps: (1) the entry loses its trigger snapshot (resolver-context family), (2) no top/bottom choice arm. Riko stays red at this state.
- 2026-12-19 trigger_paths Riko CONT2: the snapshot loss was the CALL SITE -- rb_trigger_auto_abilities_for_player passed NULL/0 where trigger.rs:457-460 passes recently_moved_cards(); fixed to pass g->recently_moved. [SNAP_STAMP] now n=1 first=1848 and the those_cards DIRECT-TAKE branch runs ([MCARD] n=1 pending=0). trigger_paths stays 9 (the remaining Riko needs the deck top/bottom choice arm: Rust prompts [deck_top, deck_bottom] and places; the C has no prompt and the catch-all sends the card to HAND). sweep55: 103 PASSED, no new red.
- 2026-12-19 trigger_paths 9 -> 4 (Riko BOTH deck cases now pass): the deck_top_or_bottom answer lives in the mode==1 arm of rb_resume_with_choice_indices_internal, which routed every non-position answer into rb_resume_position_change (silent no-op when the card is not on stage). Added the target==deck_top_or_bottom arm there: options are [deck_top, deck_bottom] so index 0 inserts at deck top, index 1 appends. The epilogue-dispatcher arm I first wrote was dead for this prompt and was removed. trigger_paths stays red only on miyamiya_baton_touch_case (4 asserts). sweep56: 103 PASSED, no new red.
- 2026-12-19 trigger_paths GREEN (41st suite). Three faithful fixes: (1) the baton_touch movement arm now ends with `return 1` like movement.rs:1171 -- it used to fall through to `has_any = n_recently_moved > 0`, which flips between enqueue (batch non-empty) and execution (batch cleared), so rb_execute_effect_ex top-level condition gate silently skipped the sequential (Miyamiya energy+draw never ran); (2) the same arm ports the card_property XOR gate (movement.rs:1132-1146); (3) rb_check_card_property gains the no_blade_heart arm (filter.rs:400, polarity in the property so negation stays false) and check_card_property now applies card_type/group/cost_limit per card BEFORE the property, like CardFilter::matches_with_mods (filter.rs:461-481 -> :388), with cost_limit reading the EFFECTIVE cost (Q304). Cost-13 newcomer no longer draws. sweep57: 104 PASSED, no new red.
- 2026-12-19 surplus_heart GREEN (42nd suite). TWO test-side defects vs the Rust original (surplus_heart_test.rs): (1) drive_past_placement required phase==ACTIVE && turn>1, so it drove into the next round whose natural Active phase refreshed waited energy -- the Rust header explicitly warns about that pollution; it now returns as soon as energy.n >= want. (2) setup_bellas pushed the SAME template id twice (test_id), so the batch-key dedupe suppressed the second Bella live; Rust mints two distinct copies (new_id) and asserts h0 != h1 -- the fixture now uses test_new_id twice and pins the distinctness. The second energy in the zone had been the turn-2 energy-phase draw (rb_draw_energy, active by rule), not Bella's trigger. sweep58: 105 PASSED, no new red.
- 2026-12-19 parity_look_reveal GREEN (43rd suite). The failing case test_look_and_select_unmatched_path asserted p[0].score==5 after a followup modify_score, but Rust execute_modify_score never writes player.score (score.rs:305-494; only card-scoped/live_total modifiers), so it pinned old C behaviour. The followup is now a draw_card and the assertions prove it ran (hand grew by the one deck card the look left below the pool). The C discard_unmatched path itself already executes the followup (look.c:1908-1910). sweep59: 106 PASSED, no new red.
- 2026-12-19 tp_zone_change_gate GREEN: the test read heart indices 2/4/5 for heart03/05/06, but HeartColor ordinals are 0-based INCLUDING Heart00 (core/card/data.rs:63-73), so the indices are 3/5/6 and test_get_heart_modifier is a raw passthrough. The stale comment claimed a harness remap that no longer exists. Test-only fix.
- 2026-12-19 parity_score_per_card2 GREEN (44th suite): (1) the yell-card drain (live.c) must reconcile with the CURRENT revealed pool before sending to the waitroom -- a card an ability already moved out is not drained again (phases.rs:790-845); the pool itself is NOT consumed there (Rust drains a separate resolution zone; the buffer is cleared later, phases.rs:730 / resolution.rs:1789). (2) The revealed-cards take must remove the physical card from whichever zone holds it BEFORE placing (transport.rs:117-157 / :75-105: hand, waitroom, stage, energy, live) -- the pool is only a visibility record, so without this a card already drained to the waitroom ended up in BOTH (q253 census +1). Both fixes are oracle-backed; the q253 Rust original has no census assertion but its +1 score assertion then passes too. sweep60: 108 PASSED, no new red.
- 2026-12-19 ONE-EXECUTOR slice landed: rb_resolver_resume_pending_actions now runs the parked batch through rb_queue_resume_pending_actions (flag-aware: runs only pending_actions_ran==0 entries, stops at a new choice) instead of taking and FREEING the whole batch. The park sites owned by the single-slot continuation walk are marked ran=1 (engine.c pre-order extend via the new rb_queue_mark_pending_ran_from, compound.c save_remaining), so nothing double-executes. Measured: parity_per_card2 5 -> 2 result lines (a3 now passes; only the parked a11 Rule 9.5.3 ordering prompt remains), parity_sequential 18 unchanged, parity_queue_resume 7 unchanged. sweep61: 108 PASSED, identical red set (no new red, no new green suite).
- 2026-12-19 parity_realcard_walkthrough U3 GREEN via a dummy entry (rb_queue_ensure_current_entry at the conditional_on_result park site). rcw 7 -> 5 result lines; only D2 remains. sweep62: 108 PASSED, identical red set.

## 2026-12-20 session

Baseline sweep (clean full, before any change): **108 PASSED / 73 RED**, matching sweep62 (the tree was unchanged since the last session).

Suites flipped GREEN this session (verified with targeted `make t` runs):

| Suite | Was | Root cause fixed |
|---|---|---|
| `parity_realcard_walkthrough` | 3 result lines (D2) | The optional-draw answer arm executed the draw AND the parked batch re-executed its clone (deck -2 / hand +2 for one paid draw). The parked clone is now REMOVED from the entry (`rb_queue_drop_pending_action_like`) instead of ran-flagged: the owned-batch consumer resets the flags as it takes the batch, so a flag mark was discarded exactly on the path that re-ran it. |
| `describe_golden` | 1 result line | Regenerated the oracle: ran the existing `describe_dump.exe` (current Rust binary) and `tools/gen_describe_golden.py`. The fresh dump exposed 11 real C mismatches, all one cause: `rb_ability_zone_from_str` collapsed `energy_zone` into `energy` (core/types.rs:907 keeps them distinct), so describe rendered 縲後お繝阪Ν繧ｮ繝ｼ縲・where Rust renders 縲後お繝阪Ν繧ｮ繝ｼ繧ｾ繝ｼ繝ｳ縲・ Fixture now 1143/1143, 1600 checks green. |
| `parity_blades2` | 12 result lines | (1) `unit:types` was gated on the STAGE only; Rust card_count.rs:100-176 also handles the revealed pool, with a bare-types default of Heart01..06+BAll read as BLADE colours. (2) q271's C-authored hand-delta assertion (+1) ignored the two 逋ｻ蝣ｴ costs paid from the same hand (3-2-1+1=1, delta -2); the Rust twin asserts only the deck. |
| `parity_live_total2` | 14 result lines | (1) `check_card_property` returned TRUE on an empty zone for both polarities; location.rs:62-68 returns `neg` (an empty zone can never satisfy a positive clause). (2) `all_members` ignored an explicit `count` (exactly 2 in 縲・莠ｺ縺ｮ窶ｦ縺ｮ縺ｿ縲・, did not filter revealed cards by card_type, and returned FALSE on an empty pool where Rust is vacuously TRUE. (3) A plain two-zone `locations` condition was evaluated against locations[0]; location.rs:784-810 routes it through the multi-location evaluator, whose self_target+any_location disjunction arm was also missing. (4) `score.c` per-unit count had no `stage_and_revealed_cards` union arm (score.rs:154-168): it fell into the unknown-zone `return 1`. (5) `modify_score`'s candidate pool let the `member_card` branch win over `self_target`; score.rs:430-432 makes a self target's pool the activating card ALONE, and score.rs:473-492 skips the filter check for it. (6) The phase-walk helper broke on `winner != -1`, and `rb_advance_phase` froze on it; Rust's advance_phase has no such early return (phases.rs:408-424) -- the DRIVER decides when to stop -- so a fixture staging 3 success live cards could never reach its target phase. |

Regression checks run after the score/condition changes (all green, identical counts on the red ones): score_effects, score_per_card2, card_score, gain_delta, rules_conditions(2), condition_evaluation, conditions, under_member, group_names, choice_routing, search_reorder, energy_remainder, surplus_heart, blades2.

### 2026-12-20, later in the session

Two more suites flipped GREEN, and two census suites were corrected to the current Rust oracle:

| Suite | Was | Root cause fixed |
|---|---|---|
| `parity_abilitymod_conditional` | 11 result lines | (1) `abilitymod` A1 premise: the LL joint card costs **20**, not 2, and Rust's cost-comparison count reads the STAGE total (card_count.rs:1333-1346), so the bonus pin is 0. (2) B4: a seat that sets no live got NO performance snapshot; phases.rs:621-632 still builds/pushes one for every performer (lives empty, success false, total 0). (3) B3: the per-live verdict used a bare `got >= reqt` sum instead of rb_allocations_pass's colour-aware rule, so a FAILED live still scored. (4) E2 control placed the 11-cost tie-breaker on the RIGHT (set_stage is left,center,right) and expected the CENTRE to be highest. |
| `parity_deploy_missing` 竊・`parity_deploy_move_missing` | 10 result lines | (1) `rb_move_execute_selected_cards_from_zone` cleared the pending choice AFTER the placement had raised a NEW one, killing the deploy's SelectPosition (trace: [CLEAR_PENDING] kind=5 target=left_side,right_side right after [SEL_FROM_ZONE]); the dispatch had already cleared the answered choice. (2) `allow_occupied_stage` was hardcoded 0 on the answer-path placement; it now rides `RbAbilityQueue.resume_move_allow_occupied` (captured at prompt time like resume_move_order_any) because the answer path has no effect handle. GameState pin 1104256 -> 1104264. (3) A mandatory 1-of-2 hand take was asserted NOT to prompt; selection.rs:196-208 prompts (the same idiom tests/test_move_cards.c pins), so the test now answers it. |

Census corrections (both had pinned the pre-2026 Rust collapse of `energy_zone` into `energy`):
`parity_enums` and `audit_zones` now expect `"energy_zone" -> ZoneId::EnergyZone` and the round trip, per core/types.rs:868-869. The C's two tables (`rb_ability_zone_from_str`, `rb_zone_id_from_str`) were each split accordingly.
`parity_fx_fixers` was corrected in the same direction: an empty `card_property` zone returns `neg` (location.rs:62-68), not TRUE for both polarities.

### Rule 9.5.3.2 ordering -- investigated, still off in the production scan

The answer handler's missing `complete_current()` was ported (mark the promoted entry completed after resolving it, mirroring the scan loop at game_state_abilities.c:3913). With it, enabling the ordering prompt in `rb_process_player_abilities` makes `rule_9_5_3` GREEN and no longer hangs.

It is still NOT enabled: measured with the prompt on, `parity_sequential` goes 18 -> 22 result lines and `parity_live_total2` goes green -> 2. The E-family failures are SCRIPT MISALIGNMENT, not a second engine run -- those tests answer prompts positionally (`answer(&tg, n, 1)`), so the extra ordering prompt consumes an answer meant for the repeat gate; Rust drains generically there. Enabling the prompt is Rust-faithful but requires updating every scripted drain first. The scan keeps promoting the head silently until then, and `rule_9_5_3` stays red on its prompt cases (its expectations are the Rust ones).

### 2026-12-20: parity_jidou progress (not yet green) + verification

parity_jidou 13 -> 9 result lines with three Rust-backed engine fixes (no suite flipped):
- move_missing.c: ported move/mod.rs:581-603 `baton_arrival_area` -- a baton-displaced member moved from the waitroom to under_member with self_target lands under the ARRIVING member's stage area, so the host prompt no longer opens over the whole stage (kanon went under the LEFT member instead of the centre arriver).
- condition.c `resolve_moved_cards_source`: ported movement.rs:416-431 `restrict_self_target` -- a 縲後％縺ｮ繝｡繝ｳ繝舌・縲・moved clause narrows the moved set to the activating card (kasumi recovered a live when ANOTHER member was baton-touched).
- condition.c `eval_multi_location`: self_target+any_location disjunction over two `locations` (location.rs:1298-1309), routed from `eval_location` as Rust does (location.rs:784-810).

Remaining parity_jidou cases are all the continuation family: the follow-up sequential after an optional cost (sayaka heart05+blade), the post-cost stage select (HS-cl1 rurino), and a declined position change.

Also this session: parity_char2 re-goldened to the current corpus (1143 abilities / 3006 cards / 2460 pairs / 2249 describe nodes / 44 member actions) and is GREEN.

Final gate of the session: **115 PASSED / 66 RED**, zero regressions vs the 108/73 baseline.

### 2026-12-20 (cont.): parity_jidou 13 -> 2 result lines

Engine fixes, each Rust-cited (no suite flipped yet -- the last case is still the skip/position family):
- move_missing.c: `baton_arrival_area` (move/mod.rs:581-603).
- condition.c: `restrict_self_target` on moved sources (movement.rs:416-431); two-zone `locations` disjunction for self_target+any_location (location.rs:1298-1309), routed like location.rs:784-810.
- choice.c: on a skippable SelectCard/SelectTarget skip, the parked pending actions are TAKEN AND DROPPED like Rust's handle_general_skip (result_handlers.rs:93-101) instead of being executed by the continuation. Neutral on 8 suites.
- state.c: removed one of the two `change_state -> selected_cards` relays (Rust writes selection.changed_state_members, not selection.cards). The second relay is kept for its target_from_selection consumers.
- misc.c: the gain-resource target-selection guard now uses Rust's `selected_for_current` notion -- a selection that is exactly the last change_state latch is not counted as the current effect's selection (peeked via the new rb_rules_peek_changed_state_members, rules.c). Same effective count feeds the candidate exclusion. This fixed the HS-cl1 mirakura choice case (3 options, picked area maps to itself).
- test fix: parity_jidid sayaka read RB_HEART_ORANGE (heart06) for a heart05 grant; now derives the index from rb_parse_heart_color("heart05").

### 2026-12-20 (cont. 2): parity_jidou GREEN

The last case was the `position|destination` SelectTarget answered with a skip: the C still called `rb_resolver_handle_select_target`, which re-raised the position prompt. Rust dispatches (SelectTarget, Skip) to `handle_general_skip` (result_handlers.rs:205-227), never the target handler. The guard is scoped to the POSITION prompt on purpose: a blanket `!was_skip` guard regressed parity_under_member's optional-payment gate (its decline arm lives in the target handler -- an optional COST skip is not handle_general_skip's shape). Proven innocent for parity_trigger_paths with an A/B env toggle (identical 15 FAIL lines either way); that suite's count is red-to-red.

### 2026-12-20 (cont. 3): double-park -- MEASURED NEGATIVE, no fix landed

Traced the dedupe hit: at the second save of one pause, the entry already holds `[move_cards(ran=1), gain_resource(ran=1)]` -- a previous iteration's tail the tree marked as already executed -- and save_remaining appends the same two again ([SAVE_REMAINING] n=2 -> [PEND_EXT] dropped duplicate).

TRIED AND REVERTED: honouring the ran flags in rb_queue_take_pending_actions_owned (skip+free ran entries instead of handing them out). Measured: parity_sequential 18 -> 37, parity_cce_gaps 35 -> 52, parity_mill_deck 26 -> 31, parity_under_member 0 -> 8, parity_blades2 0 -> 6, parity_realcard_walkthrough 0 -> 5. The flags are set OPTIMISTICALLY ("the tree will execute this tail") and the tree does not always do so, so the batch must still run. Reverted and re-verified: sequential 18, cce 35, mill 26, the other three green.

Conclusion: the double-park cannot be closed by trusting the ran flags; it needs the resolver-owned execution context (execute the paused step ONCE and continue its own context). The [PEND_EXT] diagnostic now prints the whole list with each entry's ran flag so the next attempt starts from the evidence.

### 2026-12-20 (cont. 4): parity_sequential 18 -> 13 via SCRIPT fixes

Four C scripts in the E repeat family drained with CONTINUE where the Rust twin stops after the first iteration (the Rust scripts call `select_option(0)` on the Repeat? gate; the C called `drain(&tg, 1)`, which kept answering Continue). E5/E6 deliberately drain all four repeats and were already green, so the machinery is fine -- these scripts contradicted their own siblings. Fixed E3 and E7a/E7b/E7c to answer Stop at the repeat gate: parity_sequential 18 -> 13 result lines.
Remaining E failures are the conditional follow-up wait (E2: milled live -> this member waits) and the H opponent-routing cluster.

### 2026-12-20 (cont. 5): E2 traced; REPLACE re-measured and reverted

E2 trace (PL!SP-bp5-009-R): after the mill gate pauses, the owned batch is `[move_cards, gain_resource, conditional_on_result]`. The conditional node re-enters rb_compound_conditional_on_result and re-runs its primary (a second mill of the same step), and its result_condition then reads `preceding_moved` with moved_n=0, so the followup change_state wait never runs. The third batch entry exists because compound.c APPENDS the `finish` clone (`set_pending_actions(vec![finish])` in Rust is a REPLACE).

RE-MEASURED 2026-12-20 (the 2026-12-19 measurement was 18 -> 37): REPLACE still makes parity_sequential 13 -> 37. Reverted; the append is load-bearing because the C's pause saves several frames' tails and the single `finish` drops them. Rust can replace only because its execution context is coherent -- the same resolver-owned-context item.

No engine change landed this turn. Re-verified after the revert: under_member / blades2 / realcard_walkthrough / live_total2 / jidou GREEN, cce_gaps 35, mill_deck 26, queue_resume 7, sequential 13.

### 2026-12-20 (cont. 6): conditional_on_result read a RECYCLED step copy (parity_sequential 13 -> 8)

Root cause found with the [COND_ON_ENTER]/[COND_ON_REST] diagnostics: at entry `eff` is the conditional_on_result node (action=conditional_on_result, primary=...), but after the primary paused, the same `eff` read back as action=move_cards. `eff` points into the sequential-step keep-alive pool, and seq_keep_gc recycles a copy once no PARKED continuation refers to it -- the current frame's own reference is invisible to the GC. The re-entry then parked a move_cards "finish" instead of the conditional, so the result gate and the follow-up change_state wait were lost (E2/E7).

Fix (compound.c): capture a shallow `saved` copy of `eff` at entry and read primary_effect / result_condition / followup_action from it after the recursion. parity_sequential 13 -> 8; the E-family wait failures are gone.

TRIED AND REVERTED in the same session (both re-measured today, both regress): REPLACE at conditional_on_result (13 -> 37), and seating the generic select by action_by=opponent (8 -> 11; the answer half still resolves the activator's relay). H cluster stays open.

### 2026-12-20 (cont. 7): H cluster -- the seat is blocked on the always-an-entry invariant

Both halves were implemented together this time:
1. draw.c rb_effect_select_effect seats an `action_by: opponent` select with the opponent and stamps `spawn_target`/`target_player_id` from it (selection.rs:39-43).
2. choice.c runs the saved target-selection effect as `entry_actor` (the ABILITY owner) instead of the answering seat.

Measured: parity_sequential 8 -> 11, then 8 again after reverting (1) while keeping (2). The residual is structural: any_choice_seat reads `RbQueueEntry.choice_player_id`, and rb_queue_pause_for_choice keeps the FIRST stamp on an entry (queue.rs:329 has the same early-out). ONE C entry hosts the whole ability, so step 2 of Q118 can never show p2 on it -- Rust gives each step its own entry. That is the always-an-entry invariant (item 2 of the four architectural items), not a routing bug.

(2) is kept as Rust-faithful and neutral across parity_sequential / under_member / choice_routing / blades2 / live_total2 / jidou.

### 2026-12-20 (cont. 8): H seat -- now traceable, still blocked on the Selection model

With the seat stamp traced ([SEL_SEAT] diagnostic in draw.c) the H chain is:
1. `action_by: opponent` IS on the node and the C can read it (`rb_effect_action_by_any`).
2. rb_queue_pause_for_choice stamps `choice_player_id` from `entry.player_id` unless the choice shape routes to the opponent; the pause runs BEFORE draw.c writes `target_player_id`, so the stamp needs the explicit seat write. choice_player_id also has a FIRST-stamp early-out on a reused entry.
3. Stamping the opponent seat makes H1's seat assertion PASS, but the answer side then moves BOTH selected cards: the C's `selected_cards` relay is a flat global, while Rust's `Selection` is per-resolution. parity_sequential 8 -> 10 with the seat (still worse than 8), so the seat change is REVERTED.

Kept (neutral, verified on parity_sequential / under_member / choice_routing / blades2 / live_total2 / jidou):
- rb_clear_pending_choice drops the closed prompt's choice_player_id stamp;
- rb_emit_choice closes a stale AWAITING_CHOICE stamp (has_pending == 0) before pausing, so the next prompt can be stamped at all;
- the saved target-selection effect runs as entry_actor (ability owner), not the answering seat.

The H cluster needs the per-resolution Selection model: one seat's relay must not be the other's pool.

### 2026-12-20 (cont. 10): parity_target_player 68 -> 39 result lines

- The inline self_or_opponent answer (choice.c) parked its `effect_steps[0]` clone and called rb_queue_resume_pending_actions, which needs a current ENTRY. On the inline activation path there is none (n=0), so the child sequential was dropped: the a-family live never left the waitroom and no draw happened. Now, when no entry exists, the parked child runs directly.
- Kept: choice branch executor seat = ability owner (Emma's opponent-target branch no longer grants to P1); optional-cost refusal latch written without the card_id guard.
- Still open in the suite: the e-cluster's conditional_on_optional reads result=-2 on the inline path (no entry to carry the latch) -- the always-an-entry item -- and the h/h6 cases.

### 2026-12-20 (cont. 11): parity_target_player 39 -> 34 -- inline optional-cost latch

The inline activation path has NO queue entry, so a following conditional_on_optional could not read `optional_cost_result` (measured result=-2, optv=-99). Added the Rust-per-entry latch as a queue-level fallback, `RbAbilityQueue.last_optional_cost_result` (0 unset / 1 paid / 2 declined -- memset leaves 0, so the sentinel cannot be 0). It fit existing padding: sizeof(GameState) is STILL 1104264, so the harness pin did not move.

Writers: the pay and skip arms of rb_handle_optional_cost_payment; choice_declined_cost_stop; the optional move_cards empty take; and a declined skippable SelectCard in the resume dispatcher. Reader: rb_compound_conditional_on_optional, consumed once when the entry carries no result.

Measured: parity_target_player 38 -> 34 (e2/e3/e5 green; e6 remains, a wait-member seat routing case). No regressions on parity_sequential / under_member / choice_routing / blades2 / live_total2 / jidou / cce_gaps.

### 2026-12-20 (cont. 12): parity_target_player 34 -> 32 -- opponent-seated change_state prompt

[PAUSE_SEAT] showed choice_tpid='' spawn='' for the change_state prompt: rb_emit_choice pauses INTERNALLY, so the target_player_id stamped after it arrives too late and the second rb_queue_pause_for_choice is a no-op. The seat is now published on the entry directly (spawn_target=opponent, choice_player_id from the resolved `who`) when target==opponent. e6 green; no regressions on the parity batch.

### 2026-12-20 (cont. 13): parity_target_player H cluster triaged

The six H-cluster need-heart reads used RB_HEART_PURPLE for a heart06 reduction: heart06 is index 6 (RB_HEART_ORANGE), PURPLE is heart05. They now derive the index from rb_parse_heart_color("heart06"). With the correct colour the remaining H failures are engine-side and open:
- h/h4: the requirement reduction reads -1 after the paid choice (the need-heart set/add path),
- h5: accepting the optional 2E gate spends no energy (5 expected 3),
- h6: the deploy filter does not exclude the wrong group / cost 5.
These are the optional-energy gate + need-heart application + deploy-filter continuation shapes.

### 2026-12-20 (cont. 14): h5 traced -- the energy gate answers with cur past its entry

[OPT_PAY] for the h5 boards prints `has_cost=0 action=(null) cur=1 n=1`: by the time the optional 2E gate is answered, `queue.cur` has already advanced past the only entry, so rb_entry_cost(g) is NULL and the pay path charges nothing (energy stays 5). The boards that DO charge show `has_cost=1 action=pay_energy cur=0 n=1`. So h5 is the entry-lifecycle item (cur advanced while a prompt was still open), not an energy-payment bug. Same family as h/h4/h6 (need-heart application and the deploy filter run off the resumed entry).

### 2026-12-20 (cont. 15): h5 -- cur advances between the pause and the answer, writer not yet pinned

Trace with [SCAN_SET_CUR] / [COMPLETE_CURRENT] added:
```
[LIVE_START_SCAN] cid=3006
[SCAN_SET_CUR] pl=0 idx=0 n=1 pending=0
[PAUSE_SEAT] ... choice_tgt='pay_optional_cost:skip'
[RESUME_ANY] idx=1
[RESUME_CAPTURE] cur=1 n=1
[OPT_PAY] has_cost=0
```
No [COMPLETE_CURRENT] and no second [SCAN_SET_CUR] between the pause and the resume, so the write is one of the remaining uninstrumented `queue.cur` writers (rb_queue_start_next / set_current_entry / promote_entry_by_abs paths, or a cur++ inside the resumed cost path). The open-prompt guard added in rb_process_current_ability (an entry that still owns a prompt is not advanced) is kept and measured neutral. Next: instrument those remaining writers.

### 2026-12-20 (cont. 16): parity_target_player 32 -> 29 -- re-seat cur on the prompt's entry

The h5 answer arrived with `queue.cur` past the last entry (`cur=1 n=1`), so `rb_entry_cost()` was NULL and the accepted 2E optional gate charged nothing. Rust cannot hold that state while a choice is open (the prompt belongs to a not-yet-completed entry). `rb_resume_with_choice_indices_internal` now re-seats `cur` on the last entry (with a [RESUME_CUR_CLAMP] diagnostic) before dispatching the answer. h5 is green; no regressions on target_player / sequential / under_member / choice_routing / blades2 / live_total2 / jidou / cce_gaps / mill_deck. The WRITER that advances cur is still not pinned -- the clamp restores the invariant at the consumer instead.

### 2026-12-20 (cont. 17): parity_target_player 29 -> 25 (h/h4)

The H-cluster heart assertions now mirror Rust's assert_requirement (optional_energy_edelnote_deploy_or_requirement_test.rs:35-48): they read the EFFECTIVE need heart06 (printed + modifiers, via rb_effective_need_heart) and expect 4, instead of reading the raw modifier entry and adding the printed number by hand. The engine's -1 modifier is correct: the JSON value is 1 and the card prints 5.
Next in the suite: h6 -- the deploy option's discard SelectCard is raised with `grp='' cl=0 nf=0`, so the option's group/cost filter is lost at the prompt and the answer maps to the raw waitroom index. The filter must ride the prompt and the answer must map through filtered_indices.

### 2026-12-21: h6 deploy filter -- executor-path trial REVERTED

Routing the choice's discard-move branch through the move executor (Rust's path) instead of the hand-built SelectCard DID carry cost_limit (TAKE_ZONE shows cl=4/<=), but on the h6 board the take came out `n=3 nf=0` -- no waitroom card passed -- so the prompt never opened and parity_target_player went 25 -> 26 (27 with the script follow-up). The same filter accepts a card on another board in the same run (n=1 nf=1), so the discrepancy is board-specific and not yet understood. Reverted; parity_target_player is back to 25 result lines.

### 2026-12-21: h6 -- aliased fixture id found; executor branch stays env-gated

[SEL_FILT] (new diagnostic in rb_get_selection_indices_filter) on the h6 take showed the waitroom as [3049 ok=1, 3050 ok=0 (cost 5), 0 ok=0 (no cost/score)]. The third id was 0: the copy pool is process-global and edel_setup never reset it, so the low member resolved to a stale/aliased id. edel_setup now calls test_card_copy_pool_reset() first (parity_target_player stays at 25 result lines; the h6 fixture is now meaningful).

With the choice branch routed through the move executor (RB_MOVE_EXEC_BRANCH=1, default OFF) the take filter does carry cost_limit, but it carries NO group (grp=''), so the wrong-group filler is still an eligible cost-4 candidate. Making that path the default measured 26 result lines vs 25, so it stays behind the env flag until the group filter rides the move filter too.

### 2026-12-21 (cont.): h6 take still nf=0 with the full filter visible

Exact-captured (Start-Process, not the truncated console log) with RB_MOVE_EXEC_BRANCH=1:
`[TAKE_ZONE] zone='discard' count=1 can_skip=0 is_all=0 n=3 nf=0 outcome=0 act=-1 self_tgt=0 in_cost=0 f{ct='member_card' grp=''(0) cl=4/<=(1) excl=0(0) dist=0 any=1}`
while the same run accepts a card on another board with the identical filter (n=1 nf=1). The answer-path per-card probe ([SEL_FILT]) says the cost-4 member passes the cost filter, so the rejection on this board comes from a post-pass over the candidate list (the effect-groups pass or a card-type decode), not from cost/member. Next: instrument the post-passes in rb_move_take_from_zone (move_apply_effect_groups / move_exclude_stage_groups) per card.

### 2026-12-21 (cont. 2): h6 -- the GROUP post-pass is the rejector

[TAKE_STAGES] (new diagnostic at the end of rb_move_take_from_zone) on the h6 board:
`filter=1 excl=1(0 stage groups) grp=0 gn='Edel Note'`
i.e. exactly ONE waitroom card passes the card_type+cost filter, and the effect-groups pass then rejects it. The group matcher itself is correct for the fixture: a probe prints `group match 'Edel Note' -> 1` for PL!HS-sd1-007-SD (unit Edel Note). Therefore the card that survived the base filter is NOT the low EdelNote member. Next question: print the surviving ids in TAKE_STAGES to identify it (the waitroom held an id 0 entry earlier, which the pool reset in edel_setup was meant to remove -- it did not change this).

### 2026-12-21 (cont. 3): h6 base survivor identified

[TAKE_STAGES] with survivor ids:
`filter=1 ... grp=1 gn='Edel Note' base: 3008 survivors: 3008`   (the healthy board)
`filter=1 ... grp=0 gn='Edel Note' base: 3049 survivors:`         (h6)
So on h6 the ONLY card passing card_type+cost is 3049 -- the wrong-group filler the test inserts at the front -- and it is then correctly rejected by the EdelNote group pass. The low EdelNote member never reaches the filter: the waitroom's third entry is id 0 (has_cost=0), i.e. `mid(tg, EDEL_LOW)` did not produce a usable card in this suite. edel_setup does not pin low's identity (it only checks `< 0`), so an id of 0 slips through. Next: assert/pin low in edel_setup and find why the mint yields 0.

### 2026-12-21 (cont. 4): CORRECTION -- low is pinned VALID; the id-0 waitroom entry is corruption

edel_setup already calls pin_id(low, EDEL_LOW) (and the h6 run reports no identity failure), so mid(tg, EDEL_LOW) does NOT yield 0. The third waitroom entry reading as id 0 (no cost/score) is therefore a corrupted/zeroed slot, not a failed mint: the base filter's only survivor is the wrong-group filler 3049 and the low member is not seen at all. Next: trace the waitroom bag writes for the h6 board (who pops/pushes between edel_setup and the deploy take), not the copy pool.

### 2026-12-21 (cont. 5): h6 fixture bug FIXED -- the waitroom insert overwrote the low member

[EDEL] printed `low=3008 waitroom(n=1): 3008` right after edel_setup, but the h6 board read `waitroom: 3049 3050 0`. The test's hand-rolled front insert shifted by ONE slot and then wrote TWO cards at the front, so the shifted low member was overwritten by `too_costly` and the third slot was uninitialised. It now shifts by two. No behavioural engine change; parity_target_player stays at 25 result lines (the production path's bare SelectCard still picks the raw first waitroom card, and the executor path -- RB_MOVE_EXEC_BRANCH=1 -- leaves one h6 assertion and gains one failing case, so it stays env-gated).

### 2026-12-21 (cont. 6): h6 with the executor path -- the POSITION answer does not place

With the corrected fixture and RB_MOVE_EXEC_BRANCH=1 the h6 take is finally right: `TAKE_STAGES filter=2 ... base: 3049 3008 survivors: 3008` -> Exact -> 3008 taken. The empty-area SelectPosition prompt is then raised (kind=5, left_side,right_side) and answered 0, but the card is not placed: the trace after CLEAR_PENDING shows `[CONT_SIB] cont=0x0 from=1 n_child=-1 host=-1` and only the last h6 assertion remains. So the remaining h6 defect is the SelectPosition ANSWER path (choice_apply_move_cards_position) not performing the placement with the parked context -- the same continuation class as the other position answers.

### 2026-12-21 (cont. 7): h6 SelectPosition answer had host=-1 -- two clobbers guarded

[RESUME_CAPTURE] now prints host: the h6 position answer showed `host=-1 rmode=1` even though the producer (rb_move_place_card_with_stage_choice) sets resume_host=card_id. Two sites overwrote it after the prompt was raised:
1. rb_execute_effect_ex published `resume_host = host_cid` on EVERY nested call -- now only while no choice is pending (Rust publishes activating_card once per resolution).
2. the stalled-frame parking block wrote `resume_host = host_cid` -- now only when the host is absent.
Both are neutral on parity_target_player (25) / sequential / under_member / choice_routing / blades2 / live_total2 / jidou / cce_gaps / mill_deck in the measured batch. h6 under RB_MOVE_EXEC_BRANCH still has its last assertion open.

### 2026-12-21 (cont. 8): h6 chain resolved -- resume_host guards + executor branch is now DEFAULT

The third clobber was choice.c's conditional-branch arm (`resume_host = host` after executing the picked option, with the option's own prompt already having parked its host); it now writes only when no host is parked. With all three guarded, the SelectPosition answer carries host=3008 and the h6 deploy works.

Consequently the choice's discard branch now runs through the move executor by default (Rust's path, full filter + filtered_indices): parity_target_player 25 -> 21 result lines, no regressions in the batch (under_member / choice_routing / blades2 / live_total2 / jidou green; sequential 8, cce_gaps 35, mill_deck 26 unchanged).

## 2026-12-21: strategy change -- unit rebuilds in an isolated mirror

The assertion-by-assertion approach has produced 8 green suites but the red count barely moved (73 -> 65), so the remaining work is now done as UNIT REBUILDS in an isolated copy:
  mirror: $TEMP/rb_mirror (robocopy of this tree, 296 MB, 1273 files)
  verified: `make t-nogate T=harness_self` PASSED and `make t-nogate T=parity_target_player` reproduces the real tree exactly (21 result lines).
A unit rebuild = take ONE Rust module that owns a failing family, re-port it coherently, and accept it only if the FULL 181-suite corpus does not regress.

FIRST UNIT: the pending-action execution context.
  Rust sources: ability/choice/mod.rs (resume_pending_actions, requeue_remaining_after_choice), compound/pause.rs (save_remaining_actions), ability/queue.rs (set/take_pending_actions, complete_current).
  C sources:   ability/ability_queue.c (rb_queue_*_pending_actions), ability/choice.c (rb_resolver_resume_pending_actions, rb_resolver_continue_siblings_cf), ability/compound.c (save_remaining).
  Invariants to restore:
   1. the pending list is DRAINED at every answer before the tree can pause again (Rust takes it at the top of resume_pending_actions);
   2. a paused step executes exactly ONCE: the answer runs the batch OR the tree, never both;
   3. the remainder is requeued only when a new choice interrupts the batch;
   4. `cur` keeps pointing at the entry that owns the open prompt (already guarded this session).
  Acceptance: no regression on the 181-suite corpus, then measure parity_sequential / parity_queue_resume / parity_cce_gaps.

### 2026-12-21 (cont. 9): unit-rebuild plan refined -- the E family is GREEN; H needs count_at_save

Current parity_sequential failures are ONLY the H cluster (h_opponent_picks_first, h_one_live_card_fails, h_opponent_picks_second, h_duplicate_names_stay): the E repeat family (E1-E7) now passes. So the first unit to rebuild is the per-effect SELECTION, not the repeat path.

Rust shape (ability/effects/target.rs:281-473 + resource.rs:2248-2267):
  - when a target_count choice is parked, `self.selection.count_at_save = Some(selection.cards.len())` (target.rs:444);
  - the saved effect re-runs with target_count removed and `selected_for_current` = the cards picked SINCE count_at_save (resource.rs:2256 selected_before_save);
  - the choice's exclude list is the selection up to the save, not the whole relay.
The C has NO count_at_save: `g->n_selected_cards` is the flat global relay, so after the opponent's pick the move takes BOTH step-1 cards (H1 "at least one live card left the waitroom" fails, H5 census +2).

C plan (mirror first): add `count_at_save` to RbAbilityQueue (appended int), set it at the target-selection park, and have the saved-effect re-run read the post-save slice. Gate: full 181-suite corpus must not regress.

### 2026-12-21 (mirror experiment 1): selected_cards arm in rb_zone_cards

In $TEMP/rb_mirror: rb_zone_cards now resolves "selected_cards" to g.selected_cards (Rust maps Zone::SelectedCards to gs.selected_cards()). Measured parity_sequential: unchanged at 8 result lines. Kept in the MIRROR only, pending a full-corpus measurement -- it is faithful but unproven. The H move then still takes the FIRST selected card instead of prompting for over-supply (Rust classify_selection returns Prompt when cards > count), which is the next half to port in rb_move_resolve_from_selected_cards.

### 2026-12-21 (mirror experiment 2): classify_selection half-port

In the mirror, rb_move_resolve_from_selected_cards now dedupes the selection first (source.rs:1543-1600) and returns Skip when fewer than count; an over-supply prints [SEL_OVER] because the Prompt arm still has no C prompt plumbing. Measured parity_sequential: unchanged at 8, and [SEL_OVER] never fired -- so the H over-take does NOT run through this resolver (the [MCARD] source='selected_cards' n=2 line comes from another path, probably move_missing's relay handling). Mirror-only, unproven across the corpus.

### 2026-12-21 (mirror experiment 3): selected_cards source delegates to the Rust-faithful resolver

In the mirror, rb_move_resolve_cards_from_source's `selected_cards` arm no longer copies the whole relay inline (without removing anything). It delegates to rb_move_resolve_from_selected_cards (source.rs:1543), which dedupes, Skips below count, and takes `count` (reporting [SEL_OVER] where Rust would prompt).
Measured in the mirror: parity_sequential 8 -> 6 result lines (h_duplicate_names_stay green; H1 seat, H2 no-prompt and H3 control still red). The full 181-suite mirror run is the acceptance gate before this reaches the certified tree.

### 2026-12-21: mirror full-suite invocation

`make run-all-tests` in the mirror needs the data gate satisfied (it depends on `data`, not on GATE_DEP). There is no ../cards/build there, so run it as:
  make run-all-tests CARDS_BIN=src/cards.bin STRINGS_BIN=src/abilities_strings.bin
which makes the guard compare the canonical blobs with themselves ("already installed").

### 2026-12-21: selected_cards relay unit ACCEPTED and ported

Mirror gate (181 suites): 115 PASSED / 66 RED, the only extra red being artifacts_consistent, which fails solely because the mirror has no ../cards/build ("the canonical cards/build/abilities_strings.bin is reachable from here"). Red set otherwise identical -> no regression.

Ported to the certified tree:
- util.c rb_zone_cards: "selected_cards" -> g.selected_cards (Rust Zone::SelectedCards);
- move.c rb_move_resolve_cards_from_source: the selected_cards arm delegates to rb_move_resolve_from_selected_cards;
- move.c rb_move_resolve_from_selected_cards: dedupe first (source.rs:1543-1600), Skip when below count, [SEL_OVER] where Rust would raise the SelectCard.
Measured in the certified tree: parity_sequential 8 -> 6 result lines; under_member / choice_routing / blades2 / live_total2 / jidou stay green; cce_gaps 35 and mill_deck 26 unchanged.

### 2026-12-21: count_at_save plumbed in the mirror -- not yet the H fix

Mirror changes: RbAbilityQueue.count_at_save_plus_one (0 = unset, so memset means "no save"), set at the target-selection park (target.rs:444), reset with the per-resolution selection reset (resolver.rs:235), and the selected_cards move resolver slices the selection from it (resource.rs:2256 selected_for_current).
Measured in the mirror WITH the opponent seat routing: parity_sequential still 10 result lines (vs 6 without the seat routing); [SEL_SLICE] never fires, so the H move does not go through rb_move_resolve_from_selected_cards. The H over-take must be fixed where that move actually resolves (move_missing's relay path), which is the next concrete target.
sweep_final20 is NOT certifiable (draw.o changed mid-run); a clean sweep (sweep_final21) was started after reverting the seat routing.

### 2026-12-21: mirror -- count_at_save is not observable at the H move even when never cleared

Experiments in $TEMP/rb_mirror (certified tree untouched):
- removed the count_at_save clear from rb_queue_complete_current (Rust's Selection spans intermediate completions);
- kept the save at the generic select park and at the gain-resource target park, and the slice in the selected_cards mover.
Measured: parity_sequential still 10 result lines WITH the opponent seat routing (6 without), and [SEL_SLICE] never fires. So the move that over-takes the relay resolves in a different resolution than the one that parked the save -- which is precisely why a single flat queue field cannot model Rust's `Selection`: it has to be one resolver-owned object that every consumer of one resolution shares. Next unit: introduce RbSelection (cards + count_at_save + changed_state_members + moved_cards) and wire the select/move consumers to it.

### 2026-12-21: CORRECTION -- count_at_save IS visible at the H move; the pick is what is missing

[SEL_SAVE]/[SEL_MOVE] probes in the mirror:
```
[SEL_SAVE] n=2 cur=0 entries=1 slot=3
[SEL_MOVE] n=2 slot=3 cur=0 entries=1
```
so the save boundary (count_at_save = 2) DOES survive to the move in the same entry. The earlier note "not observable" was wrong. With the slice applied the move takes ZERO cards, because the opponent's pick was never appended to the selection (n stays 2, so nothing lies after the save). The missing half is recording the opponent-seated SelectCard pick into Selection.cards; once it is there (n=3) the slice yields exactly the picked card. Real tree untouched; certified 116/65 (sweep_final21, relay fix certified).

### 2026-12-21: mirror H chain -- the pick is recorded then LOST before the move

Ordered trace (mirror):
```
[SEL_SAVE] n=2 cur=0 entries=1 slot=3
[PLAIN_SEL] zone='selected_cards' zn=2 n_idx=1 sel_before=2
[PLAIN_SEL_END] n_selected=3          <- the pick IS appended
[SEL_MOVE] actor=0 n=2 slot=3 ...     <- but the move sees 2 again
```
So the select answer records the pick (2 -> 3) and something between the answer and the move restores/truncates the selection to the pre-answer size (2). The move then slices from count_at_save=2 to an EMPTY set and takes nothing (which is why the waitroom card neither leaves nor reaches hand). The seat is already correct (actor=0 in every [SEL_MOVE] and [Q_RESUME_ACT]).

### 2026-12-21: mirror H chain -- WHY the selection reads 2 again (dedupe collapse)

The pick is ONE OF THE TWO already in the selection, so appending it makes [a,b,b]. My ported dedupe (source.rs:1543-1600 keeps first occurrences) collapses that to [a,b] -- n=2 again -- and count_at_save=2 then yields an EMPTY post-save slice. That is the whole "truncation": nothing wrote back, the duplicate was simply folded away.

So the model is still wrong upstream: Rust's selected_for_current cannot come from dedupe(selection.cards)[count_at_save..], or a pick of an already-selected card would always be empty there too. The likely truth is that the saved target-selection answer does NOT extend selection.cards with a duplicate; it records the chosen card as the current effect's selection (separate from the all_selected list the dedupe sees). That is the next thing to pin: what handle_select_card does for a StageSelectIntent::CollectTargets answer.

### 2026-12-21: parity_sequential 4 -> 2 -- Silent Skip on insufficient select candidates

draw.c rb_effect_select_effect now mirrors util/selection.rs:33-63 with InsufficientBehavior::Silent: when FEWER candidates than the printed count exist (and the prompt is not optional / max / any_number / all), NO choice is raised. Q118 H2 (one live in the waitroom for 縲後き繝ｼ繝牙錐縺ｮ逡ｰ縺ｪ繧九Λ繧､繝悶き繝ｼ繝峨ｒ2譫夐∈縺ｶ縲・ is green.
parity_sequential is down to 2 result lines; the last one is H3's control, "the opponent's pick really prompted", which needs the over-supply PROMPT arm (Rust classify_selection returns Prompt when selection > count; the C silently takes `count`).
NOTE: sweep_final22 was in flight when draw.o was rebuilt, so it is not certifiable; a clean sweep runs after it.

## 2026-12-21 (cont. 10): queue_resume unit, compound guard, and mill_deck progress

LANDED IN THE TREE (sweep pending):
- queue_resume unit: rb_queue_extend_pending_actions is a plain append (queue.rs:909-917);
  entry minted at the looked_at park (move_missing.c) and the look-select park (look.c)
  (queue.rs:311-409); two Rust-cited test corrections (choice/mod.rs:125-146,
  core/game_state/abilities/queue.rs:316). Mirror full run: 118 PASSED / 63 RED, only
  artifacts_consistent extra (no ../cards/build in the mirror). Tree: parity_queue_resume PASSED.
- compound.c: resume_host is only filled when a prompt producer left none. sd1_009 green
  (sequential continuation used to clobber the parked 3008 with the ability host 3007).

MEASURED AND REVERTED:
- misc.c both-target moved-batch reset: q242e green but REGRESSED tp_zone_change_gate and
  trigger_paths (Miyamiya baton touch). Reverted; both are green again.

MIRROR ($TEMP/rb_mirror2), not yet ported:
- sp_bp7_023: TEST setup was incomplete -- Rust (revealed_liella..._test.rs:17-21) keeps the
  revealed card in a real zone; the C test only added it to revealed. Mirror mill_deck 20.
- rb_move_maybe_prompt_deck_order: on the prompt path the taken cards are removed from the
  source first (Rust takes before maybe_prompt_deck_order, mod.rs:2272 vs :2284).
  Mirror mill_deck 20 -> 16; gin_ko green. Remaining: ren/Q233, bp2_021, q242e, bp4_004.
### 2026-12-21: REN two-copy latch + Q233 re-trigger (parity_mill_deck cases green)

Measured in $TEMP/rb_mirror2, then ported; full tree sweep (tree_full1) = 119 PASSED / 62 RED, zero new red vs sweep_final28.

- bility_queue.c drain: publish cur = i around the effect execution and restore it when the effect completes (Rust resolves the entry it published, queue.rs current_entry()). The second REN copy used to read the FIRST copy's optional_cost_result (probe: cur=0 entry_v=1 fallback=0 result=1) and auto-accepted its optional cost. 
en_two_copies_one_pays now passes.
- game_state_abilities.c: new 
b_batch_end_cleanup (clear completed entries, just-completed guard + snapshot, batch-triggered keys) is the fully-drained tail of 
b_process_pending_auto_abilities (queue.rs:241-250) and is also called by the answer path in choice.c after its final drain. Without it the one-batch guard outlived the batch: Q233's second discard scanned with a matching snapshot / dup=1 and never re-enqueued. Re-entering the whole process scan instead regressed parity_look_reveal (measured), so the answer path calls the cleanup only.
### 2026-12-21: revealed_cards dispatch + bp4_004 driver (tree gate tree_full2 = 119/62, zero new red)

- move.c rb_move_resolve_cards_from_source: the inline revealed_cards arm was a copy of resolve_source_revealed_cards; move/source.rs:224-225 dispatches to resolve_from_revealed_cards, whose ported C twin was dead. Delegating to it applies the effect filter (card_type/group/cost/character) and the post-drain sweeps. parity_mill_deck bp2_021b/d now pass (bp2_021b used to move a non-live filler under a 「ライブカードを1枚まで」 move).
- test_parity_mill_deck bp4_004: TEST-DRIVER fix, not an engine bug. The Rust twin runs the whole live phase (parser_issues_e2e_test.rs:272-284) so BOTH LiveStart abilities resolve; the C helper fires exactly one (helpers/mod.rs:114). The second ability is now fired explicitly (nth=1) with the same assertions. Case green.
- parity_mill_deck in the tree: 59 ok / 1 failed (q242e only).
### 2026-12-21: certified state 120/61; ordering prompt and each_time-on-resume investigated (no certified change)

Tree gate tree_full3 (after the Selection.moved_cards accumulator): 120 PASSED / 61 RED, zero new red, parity_mill_deck FIXED. Later gates: tree_full2/tree_full3 zero regressions.

- Rule 9.5.3 ordering prompt (mirror, reverted): enabling it in rb_process_player_abilities turns rule_9_5_3 GREEN, but parity_sequential T1 regresses: the change_state target is pushed into the GLOBAL selected_cards while the next entry is already current (trace: [ENTRY_FRESH] i=1 sel_after=0, then [ORI_SET] cid=572, then a second [ENTRY_FRESH] i=1 cost_paid=1). parity_live_total2 also regresses (score 1200 vs 6). Needs the resolver-owned Selection, not a script tweak.
- each_time after a prompted LiveStart/LiveSuccess (mirror, reverted): the existing arm in rb_process_current_ability (game_state_abilities.c:3174) runs only on a resolution's FIRST pass; a resolution that pauses for a prompt resumes elsewhere and never arms it. Completing the answered entry in the choice tail and calling rb_trigger_each_time_for_member there DID enqueue Victory Road's watchers (two 1383 entries executed gain_resource), but their heart grant still never lands (all_heart_of == 0), so the unit is open. R9/R10's rb_use_count control is also a C-authored control Rust cannot satisfy for a use_limit-less ability.
- parity_card_score PL!N-sd2-027-P: the per-unit count computes 3 but the recipient pool is empty ([SCORE_PU_RECV] act=-1). Re-publishing activating_card/resume_host and falling back to entries[cur].card_id were each measured and reverted (the fallback aimed the grant at card 0, worse than none).
### 2026-12-21: ordering prompt + continuation guard measured (no certified change)

- Enabled the Rule 9.5.3.2 ordering prompt in rb_process_player_abilities (mirror): rule_9_5_3 PASSES.
- Added rb_continuation_entry_active (choice.c) so a resumed continuation's nested drain cannot start ANOTHER entry; guarded in rb_process_player_abilities and the drain. parity_sequential still fails, now with 5 result lines including "M2: the only member gets +2 blades (got 4 expected 2)" -- i.e. enabling the prompt EXPOSES a duplicate enqueue of the same trigger (two available entries where Rust resolves one; both then apply their modifier). parity_live_total2 still shows score 1200 vs 6. Not certified; reverted.
- Next owner of this unit: find why the live-start scan produces two entries for one printed trigger (M2 board: Edelied live + one stage member), then re-enable the prompt.
### 2026-12-21: pending-choice guard in the drain measured -- REGRESSES, reverted

Rust's process loop runs only while no choice is pending (queue.rs:172). Adding that test to the C drain loop fixed parity_sequential T1 under the Rule 9.5.3 ordering prompt, but on its own (ordering disabled) the full mirror gate m2_full7 measured 117 PASSED / 64 RED against the certified 120/61: NEW RED parity_jidou and parity_sequential, nothing fixed (artifacts_consistent is the mirror-only missing ../cards/build failure). The C's nested drains make progress while a prompt is open, so the guard needs the rest of the queue-context rebuild, not a one-line test. Reverted; the certified tree was never touched.
### 2026-12-21: Rule 9.5.3 ordering + resolver-owned Selection CERTIFIED (tree_full6 = 122/59)

Full mirror gate m2_full11 then tree gate tree_full6: zero new red vs tree_full3; FIXED rule_9_5_3 and parity_per_card2. Certified baseline is now tree_full6 (122 PASSED / 59 RED).

- Ordering answer mapping: rb_resolver_handle_auto_ability_selection maps the option through pending.auto_option_queue_index (the emitter's record); the old cur+selected arithmetic re-resolved entry 0 forever (condition_evaluation spun for hours, LINK +6 x200). CAP: a skip or already-completed option falls through to the first non-completed option; an all-done list closes the prompt.
- Per-entry Selection: RbQueueEntry owns sel_cards/n_sel_cards; RbAbilityQueue.sel_owner/choice_entry swap the working pool per entry, and nested drains restore the caller's pool. RbQueueEntry completion of the answered entry in the choice tail (queue.rs:437-451) stops phantom ties.
- Tests corrected against Rust: M2 prompt assertion (Rust asserts blade/heart only), a11 both-target opponent discard step (live_start_member_count_branches_late_test.rs:375-385), parity_conditions drains the ordering prompt before capturing the granted blades and allows bounded extra passes for the live-end expiry.
- Makefile run-all-tests now caps each suite log at 64 MiB (head -c) after a hung suite wrote a 10.1 GB log.
### 2026-12-21: parity_integration_rounds opened (tree_full6 baseline 122/59)

- R2 (愛♡スクリ～ム！ choice_maker=opponent): the answer prompt IS stamped p2 ([H_STAMP] seat='p2', [PEND_SEAT] i=0 seat=1). R2's first CHECK fails on a TEST bug: the helper writes only its 5th parameter but the test asserts the 4th (answer_seat stays -1).
- R2's second CHECK is real: the opponent-arm hand discard is stamped p1 ([PAUSE_SEAT] spawn='opponent' choice_tpid=''). Rust's is_opponent_choice requires SelectCard.target_player_id == Some("opponent"); rb_move_prompt_card_selection sets it from e->target, so the deferred opponent arm runs with an effect whose target is not "opponent" at prompt time. Open.
- R9/R10: the each_time arm in rb_process_current_ability runs only on a resolution's FIRST pass; a prompted one resumes elsewhere. An arm at the answer tail enqueues nothing because Victory Road reaches the live zone only in the later [LIVE_ZONE_REFILL]. The rb_use_count control is C-authored and unsatisfiable (member ability use_limit is null).
### 2026-12-21: parity_integration_rounds CERTIFIED (tree_full8 = 123/58)

R9/R10 each_time port + watcher target + restamp certified: FIXED parity_integration_rounds, zero new red vs tree_full6. Baseline is now tree_full8 (123 PASSED / 58 RED). The remaining deploy_recover work (mirror3, uncertified): identity fixture, blade target script, debut only on real stage placement, either/both two-seat stage count -- parity_deploy_recover 13 -> 5 result lines.
### 2026-12-21: deploy batch CERTIFIED (tree_full9 = 123/58, zero new red)

Deploy batch ported and certified with no regressions (tree_full9 vs tree_full8): cost-card moved_this_turn in rb_move_execute_selected_cards_from_zone (move/mod.rs:911), debut only for cards actually placed in a stage slot (both stage finalizers), target="either"/"both" stage count across both seats in eval_location, and fixture corrections (invalid card number, blade target Center, removed a drain that consumed the re-prompt). parity_deploy_recover went 13 -> 3 result lines in the mirror but the suite stays red.
OPEN in that suite: the re-prompt's remaining cost_total. Measured: choice_filter_discard_by_budget reads the entry selection, but rb_decode_card_by_index fails for the stored id at that point ([BUDGET_CARD] cid=3024 dec=1), so spent stays 0 and the budget stays 4; the card was moved through the deferred position path and the ids there no longer decode (copy-pool alias state).
### 2026-12-21: tolerant-cost unit CERTIFIED (tree_full11 = 124/57)

parity_deploy_recover FIXED, zero new red vs tree_full9. The unit: rb_card_cost_by_id (fixed-offset cost byte without heart-layout validation), bounded copy-chain resolution in rb_card_template_id, choice_filter_discard_by_budget reads the entry-owned selection with that accessor for spent and candidates, re-prompt carries the remaining cost_total, and the moved cost card is published into the entry Selection. Mirror gate m2_full15 was clean first. Baseline is now tree_full11 (124 PASSED / 57 RED).

Mirror-only parser_e2e_extra progress (NOT certified): 14 -> 6 result lines. Fixed there: rina cost paid (pay/skip gate), heart colour assertion after the cost, target member marked appeared_this_turn. Open: rina prompt-count vacuity controls and karin ab#1 resolving the same entry twice (second [MCARD] moves n=2 including the already-moved 3007).

## 2026-12-22 session: parallel wave, shared-core units, coverage census

Starting census: sweep11 130 PASSED / 51 RED (181 suites). The certified baseline
through the session: 131 PASSED / 50 RED, then 132/49 after parity_bp7 went green.

PARALLEL INFRASTRUCTURE (this is what makes the wave possible):
- tools/run_one_suite.sh + tools/run_all_parallel.sh -- the SAME resolved suite
  set, rb_verdict and per-suite log/verdict files as `make run-all-tests`, with a
  worker pool. Full corpus: 3m34s at 8 workers vs ~18 min serial. `make
  run-all-tests` stays the canonical gate.
- Each translation agent works in its own mirror (%TEMP/rb_mN, robocopy of this
  tree, git baseline commit) so patches can be measured and merged one at a time.
  tools/zz_apply_agent_patch.sh, zz_verdicts.sh, zz_first_fail.sh, zz_fail_census.sh
  are the merge/census helpers.
- 13 agents dispatched over the session; each owns a suite family.

CERTIFIED FIXES (main tree):
- parity_auto_abilities GREEN. Test bug: test_id() aliases the shared template,
  so the "on-stage instance" case had to use test_new_id once rb_queue_reset
  correctly stopped wiping the per-turn use map (queue.rs:188-192 clears only
  entries/state/current_index).
- parity_zone_source GREEN (67/67). Shared core: the owned pending-action batch
  ran with a STALE activating_card (measured [DBG_GAIN] act_card=0 vs 398
  inline), so a gained 常時 registered on card 0 and the stage constant scan
  never counted it. resolver.rs:1317 publishes it for the WHOLE resolution; the
  owned path now does too (the fallback walk already did, choice.c).
- Q118 unit: (1) the conditional-optional answer pays the optional ONLY when it
  is a PayEnergy cost (position.rs:725-743); (2) optional_moves_all_moved is
  ARMED on accept (:771-775) -- encoded TRI-STATE 0=None/1=Some(true)/2=Some(false)
  because memset's 0 must mean None (the first two-state version read 0 as
  Some(false) and suppressed every draw on every entry: 13 suites regressed,
  restored by the tri-state); (3) the DrawCard/DrawUntilCount gate (gates.rs:206-222)
  is ported in draw.c. parity_bp7 GREEN.
- conditional_choice_effect: RbQueueEntry now OWNS a deep clone of the
  conditional_on_optional tree at gate-emit time (position.rs:234-236; read back
  at :700-719 as cond_choice.or(entry_eff)), freed by entry_clear_pending_actions.
  This is the inline-path hole where rb_entry_effect() cannot answer (no entry,
  or a dummy with card_id -1) and the gate's branch was dropped.
- parity_bp7 test corrections (Rust-cited): the census is zone-independent, so
  its assertion is EQUALITY (a drop = destruction), not +2; the ren 10-energy case
  asserted "no energy" on an active-count premise, but Rust's card_count over the
  energy zone reads energy_zone.cards.len() (card_count.rs:825-826, :1347) and
  paying only taps (zones.rs:1020-1038) -- the Rust twin passes vacuously because
  it seeds no energy deck, so the C case now pins the zone-count semantics.
- parity_wait_activation 45 -> 33: four maki cases were missing the hand push
  (test_play_to_stage resolves FROM hand) and one gave energy after the play,
  against the Rust twin's order.
- parity_small_clusters 92 -> 51, parity_integration 31 -> 29,
  parity_condition_and_effect 22 -> 20 (agent patch, merged after a measured
  review): select-effect clamping (look.rs:617-629 -- only a DISTINCT shortfall
  silently skips), orientation in location counts, distinct blade-heart types,
  per-candidate negated card_property, self-state has_filter.

COVERAGE CENSUS (the "all abilities accounted for" measurement):
- tools/ability_coverage.py cross-references cards/abilities.json against the
  card numbers named by tests/test_*.c. At the start of the session: 842 of
  1142 ability-bearing cards (73.7%) were exercised, 300 were not.
- A coverage wave (agent mirror rb_m18) added 8 behavioural suites
  (tests/test_ability_coverage_{kidou_recover,live_start_blades,draw_discard,
  constants,debut_simple,kidou_draw,look_select,misc}.c) and one engine fix
  (both-seat score aggregation, card_count.rs:1449-1478): 842 -> 936
  (82.0%), 206 uncovered remain -- mostly singleton ability shapes. Each needs
  a real board and a behavioural assertion, never a comment.

OPEN: the area_move/zones_position agent's patch (mirror m1) fixes both suites
(69->0, 19->0) but regressed parity_cluster_d (+4) and parity_cost_compound (+2)
at its old base; it is being rebased onto the certified tree in m1b. Remaining
red families are farmed out to the running agents.

TEST-CORPUS COVERAGE (measured, tools/rust_corpus_coverage.py + ability_coverage.py):
- 1279 of Rust's 1360 test files are referenced by some C test (94.0%); 81 are
  not (42 unit_tests, 25 test_modules, 5 helpers, the rest root files).
- 5 dangling citations: C tests name Rust files that no longer exist
  (characterization/ability_golden_test.rs, action_coverage_test.rs,
  unique_abilities_test.rs, integration/pvp_room_test.rs, and a truncated
  rules/baton/double_baton_touch_ path). Path-level drift is small, but path
  EXISTence is not content parity: the drift found this session was in tests
  whose Rust twins still exist.
- 78 C test files name no Rust path (47 harness/audit/unit, 31 parity_*).
- 842 of 1142 ability-bearing cards are named by C tests (73.7%).

M2 REBASE REJECTED (2026-12-22): the rebased jidou-watch patch's only real change
(recovered with `git diff --ignore-cr-at-eol` after a whole-file line-ending
rewrite contaminated the diff) was to REMOVE the pay_energy-only rule from the
conditional-optional answer. It reports watch 29->25, state 34->26, watch2
9, clusters 41, but it turns parity_bp7 from GREEN into RED (11 result lines,
measured in rb_m2b). Rust executes only a PayEnergy optional inline
(position.rs:730), so the revert is unfaithful whatever it scores; the extra
jidou gains are NOT certified. The prototype declaration it added was kept.

MERGE LEDGER (2026-12-22, mirrors under %TEMP/rb_mN; a patch is certified only
after the main tree's full parallel sweep):
- ACCEPTED and in tree: m5 small_clusters (+integration, condition_and_effect
  counts); the m2 dependent set {condition, game_state_abilities,
  game_state_core, modifiers} together with the choice.c parking logic --
  BUT with the m2 agent's `cost_progress` gate REMOVED, because that gate is not
  in Rust and suppressed the whole routed branch for every non-energy optional
  cost (measured: bp7 back to 29 lines). After it: bp7 green, watch 25,
  watch2 9, state 28, clusters 41.
- ACCEPTED with lost hunks (net positive, re-run controls green): m4b cost
  family (cost_and_effect 39->6, cost_discount 76->68; the mirror had both at
  0 -- fuzzy merge losses remain), m7b wave/yell (wave1a 25->8, wave1b 29->8,
  wave1c 49->15, yell 44->28; mirror: 2/2/15/2).
- QUEUED (patches ready, not merged): m9 wait_activation (33->0 in mirror),
  m10 ability mod/watch (both green), m12 per-card (state_per_card 70->0,
  compound 55->34, characterization 38->29), m14 rules (rules_phases and
  restriction green), m15 trigger paths (tp_joint green), m17 conditions.
- REBASES IN FLIGHT: m1b (area_move+zones_position green), m3b (recover x4),
  m6b (hearts), m8b (rounds/integration).
- The merge tool is now tools/zz_merge_agent.py (3-way: mirror HEAD base, main
  ours, mirror worktree theirs, CRLF normalised), because `patch` with fuzz
  silently loses hunks and `git apply` silently skips whole files on
  line-ending mismatches.
- Every agent harness fact learned the hard way: a mirror's committed verdicts
  can be STALE; always re-run the suite in the mirror before trusting a count.
- 2026-12-22 m44 (jidou family): after merging a patch that touches src/, the
  main tree's .o files are STALE (tools/run_one_suite.sh links them as-is; only
  the parallel driver's suites rebuild the test TU). Measured: move_yell 21 /
  state 12 against the mirror's 19 / 8 with byte-identical changed files. Run
  `make -j8 all` (or any target depending on $(OBJ_LIB)) BEFORE judging a merge.
  After the rebuild: move_yell 19, state 8, extra 9, watch 2, controls green.
  Certification sweep tests/_sweep_m44.txt: 215 PASSED / 12 RED at first glance,
  but 4 of the 12 were environment failures, not red suites -- two "cannot exec
  ./rb_engine_t_<suite>" (the freshly built exe vanished; Defender/OneDrive) and
  two MSYS spawn failures ("couldn't create signal pipe, Win32 error 5",
  "child_copy ... error 299") while the engine was running. All four PASS on an
  individual re-run. Certified: 219 PASSED / 8 RED, same red set as m42 with
  move_yell 25->19 and state 12->8.
- 2026-12-22 m45 (integration/conditional/look/characterization family),
  certified by tests/_sweep_m45.txt: 219 PASSED / 8 RED, no new red.
  integration_extra 24->16, characterization_extra 6->2; conditional_gated 18
  and look_per_card 12 unchanged. Controls green: sequential, full_round3,
  jidou_life, bp7, zone_source, harness_self. (The patch touches choice.c /
  live.c / rabuka.h, so the object rebuild is mandatory before judging -- see
  the m44 note above.)
- 2026-12-22 combined certification (match runner + coverage wave 9), sweep
  tests/_sweep_combined.txt: 232 suites, 224 PASSED / 8 RED, no new red.
  - match_runner: NEW suite green (real match: members reach a stage, prompts
    answered, live succeeded, decisions >= 8x turns). It is the C twin of
    engine/src/game/match_runner.rs and drives the whole pre-game ceremony.
  - Coverage census 1141/1142 ability-bearing cards (was 1129). Only
    PL!HS-bp2-009-P remains uncovered: its optional E gate is paid but the
    baton group gate fails because the decoded group string is empty while the
    card DB reports unit "Printemps" -- a string/decode skew to resolve first.
- 2026-12-23 m48 (remaining family, round 2), certified by tests/_sweep_m48.txt:
  232 suites, 225 PASSED / 7 RED. parity_characterization_extra turned GREEN.
  Main-tree counts after the merge: conditional_gated 18->8, integration_extra
  16->12, look_per_card 12 (unchanged), jidou_move_yell 19 (unchanged). The
  mirror reported 8/10/10/17, but its baseline predates the coverage+runner
  merges, so those two-line side effects did not transfer -- the main tree is
  the authority. No suite worse than before the merge.
- 2026-12-23 m47 (jidou family, round 2 + choice.c conflict with m48 resolved
  by hand), certified by tests/_sweep_m47.txt: 232 suites, 227 PASSED / 5 RED.
  parity_jidou_move_yell and parity_jidou_watch_clusters are GREEN. Remaining:
  conditional_gated 8, jidou_extra 9, integration_extra 12, jidou_state 4,
  look_per_card 10. The first plain merge kept only part of m47's choice.c and
  regressed watch_clusters (0 -> 12); the conflict was redone with a real
  `git merge-file` and the two intents combined (m48's cost-prompt `run_def`
  rule + m47's `took == 0` tail gate).
- 2026-12-23 seat routing + last coverage card (own work, no agent):
  - `rb_match_run_ai_seat` (match_runner.c) routes on
    `rb_match_decision_seat` instead of `g->active`, so pre-game P2 decisions
    (second mulligan, P2's RPS pick) are answered. The Dreamcast shell used to
    redraw the same "AI THINKING" frame forever when the AI seat had nothing
    to run; it now runs the AI seat in one burst and never redraws a no-op.
  - `rb_gsc_can_player_act`: a pending SelectCard whose target is RELATIVE
    ('self'/'opponent') no longer answers false for BOTH seats. Rust
    choice.rs:74-76 says relative pickers identify nobody, and :99 names the
    active player for an entry-less prompt. A real match stalled on the
    waiting-room pick of an inline activation because of this.
  - the inline debut optional-cost gate now parks its cost (engine.c +
    cost.c `rb_park_optional_cost`) and the deferred effect runs with the
    host as `activating_card` (the baton-touch cost arm read the stale 0 and
    compared against card 0).
  - new H3 case for PL!HS-bp2-009-P in test_ability_coverage_final_hs.c:
    baton touch from a LOWER-COST member of its own unit grants heart01 x2
    until live end; a non-unit source and a higher-cost source grant nothing.
    Ability census now 1142/1142 (100%).
    A comment-aware recount (the shipped census matches any substring,
    comments included) found ONE card named only in a comment --
    PL!S-bp3-012-N in test_harness_self.c -- and it now has real
    accept/decline cases in test_ability_coverage_misc.c §2, so the census
    is 1142/1142 in CODE, not just in text.
- 2026-12-23 m49 (non-jidou reds, round 3): merged with zz_merge_agent.py
  (11 files, 0 conflicts; 9 engine files + 2 test files). In the main tree
  parity_conditional_gated and parity_look_per_card are GREEN;
  parity_integration_extra went 12 -> 10 result lines and stays red (handed to
  a fresh agent in rb_m51). Controls green: parity_sequential, harness_self,
  match_runner, ability_coverage_final_hs, ability_coverage_misc. The two test
  edits are CORRECTIONS, not weakenings: conditional_gated's PAY arm now expects
  the 2E optional cost to be CHARGED (deployed_member_blade_heart_wait_test.rs
  :28,:38 -- the old line asserted it was not, contradicting the SKIP arm it was
  compared against), and the yell vacuity control latches a real yell from the
  live reveal/cheer buffers instead of the performance snapshot, which reads 0
  when a prompt parks the performance. Certified by tests/_sweep_m49.txt:
  232 suites, 229 PASSED / 3 RED -- the remaining reds are parity_jidou_extra
  and parity_jidou_state (rb_m50 agent) and parity_integration_extra (rb_m51
  agent).
- 2026-12-23 m50 (jidou family, round 3): merged with zz_merge_agent.py; one
  choice.c conflict resolved by hand (keep the main tree's activating_card
  preference when the minted dummy entry carries card_id -1, then the existing
  resume_host fallback -- rb_m50 had no change in that hunk). 6 engine files +
  test_parity_jidou_state.c. parity_jidou_state and parity_jidou_extra are
  GREEN; all jidou controls plus sequential / harness_self / match_runner /
  both coverage suites / conditional_gated / look_per_card PASSED. Certified
  by tests/_sweep_m50.txt: 232 suites, 231 PASSED / 1 RED -- the only red left
  is parity_integration_extra (rb_m51 agent).
- 2026-12-23 m51 (integration_extra, round 2): merged with zz_merge_agent.py
  (11 files, 0 conflicts; 5 engine files incl. src/test_game.c + 6 test files).
  Root causes: the live backtrack stored one entry per COLOUR where the decoder
  counts one per HEART, and rejected surplus budgets Rust treats as upper
  bounds (turn/live/mod.rs:247-277, turn/live/scoring.rs:529-534,:711-720); the
  victory determination was fused into SecondAttackerPerformance instead of
  running as its own phase (turn/phases.rs:655-661,:718-726); the answer tail
  drained with a plain drain instead of Rust's cutoff-limited depth-first
  drain (turn/actions/mod.rs:1630-1663, abilities/queue.rs:167-200); the
  Selection was not re-bound to the entry that raises a prompt
  (rb_queue_pause_for_choice). parity_integration_extra is GREEN (47/47) and
  every touched suite plus all controls pass.
- FINAL CERTIFICATION 2026-12-23: full parallel sweep, 232 suites,
  232 PASSED / 0 RED -- every suite in the C port is green. Ability census
  1142/1142 (100%, code-backed) and the Rust corpus drift check is clean.

CERTIFIED PROGRESS (main tree, full parallel sweep after each batch):
  session start                     130 PASSED / 51 RED
  after auto_abilities+bp7+zone      (132 / 49)
  after cost+wave batch            134 / 47
  after per-card/rules/ability batch 140 / 41
  after m9+m11                     140 / 41 (counts down inside red suites)
  after UAF fix + coverage waves   155 / 41 (196 suites; 15 coverage suites added,
                                              ability census 978/1142 = 85.6%)
  after coverage wave 3            160 / 41 (201 suites; census 1016/1142 = 89.0%,
                                              126 uncovered: PL! 40, PL!N 31, PL!S 23,
                                              PL!HS 21, PL!SP 10, LL 1)
  after coverage wave 4            166 / 41 (207 suites; census 1050/1142 = 91.9%)
  after m1b (area_move/zones)      167 / 40 (m1b merged; area_move 69->37,
                                              zones_position 19->2; its cost.c test
                                              exposed a REAL gap: cost_zone_cards
                                              did not know the deck zones, so a
                                              30-card mill from an empty deck
                                              validated as payable -- fixed
                                              against handlers.rs:377-414)
  after m8b + m6b                  169 / 38 (207 suites)
  after recover finish (m3c)       171 / 36 (recover x4 GREEN; the recover patch's
                                              follow-up hunks were Rust-cited:
                                              cost_limit_operator in revealed
                                              filters, card_count.rs:1352-1389
                                              minimum over the moved pool,
                                              handlers.rs:1482-1490 parked
                                              optional-energy cost,
                                              choice.rs:603-611 hand-cost removal)
  after coverage wave 5 + wave/yell 179 / 32 (211 suites; census 1062/1142 = 93.0%.
                                              wave1a/b/c and yell GREEN -- the yell
                                              case was a SIGSEGV fixed by clearing
                                              queue.resume_parent when the sibling
                                              walk completes: the slot pointed into
                                              the activation keepalive the answer
                                              tail frees, pause.rs:116 /
                                              choice/mod.rs:125-126 / queue.rs:920)
  after m25/m27/m28/m29/m30/m31/m32 merges: 200 / 16 (216 suites)
Suites turned GREEN and certified in the main tree: parity_auto_abilities,
parity_zone_source, parity_bp7, parity_state_per_card, tp_joint_card_live_start,
parity_ability_mod_extra, parity_ability_watch, parity_rules_phases,
parity_restriction.  Others are green in their mirrors and queued for merge
(hearts x3, recover x4, area_move, zones_position, wait_activation, cost x2, ...).
NOTE parity_draw_flat is INCONCLUSIVE in the latest sweep (SIGSEGV, pre-existing)
-- a crashed suite is never green; the look/draw agent owns it.

OPEN CRASH (2026-12-22): parity_draw_flat dies in the FALLBACK continuation walk,
`[CONT_SIB] run j=31 action='-'` then j=32 and SIGSEGV (rb_resolver_continue_
siblings_cf, src/ability/choice.c). RB_MAX_CHILD is 64 so the index is legal:
the CHILD POINTER (or `cont`) is dangling -- a use-after-free in the parked
effect-tree ownership, the class this file's continuation notes describe.
MEASURED: reproducible 3/3 standalone in the main tree; NO mirror ever crashes
on it (43/41/39 result lines with a verdict there); reverting the two most
recent merged agent patches (m9, m11) did NOT stop it, so it is not
attributable to them -- it is layout-dependent latent corruption.
coverage_gate is red only because G4 forbids an INCONCLUSIVE verdict, which is
the gate working as designed. Delegated to a dedicated agent (mirror rb_m20)
with the ASAN/poisoning approach; a crash is never accepted as green.

RESOLVED (same day, rb_m20): ROOT CAUSE FOUND AND FIXED. handle_optional_cost_
payment_body (src/ability/cost.c) decoded the entry ability into a LOCAL
`Ability entry_ab`, executed its effect, and then unconditionally freed it --
but the effect can stall on a prompt and the sequential walk parks RAW pointers
into that tree (queue.resume_parent/resume_child, compound.c save_remaining).
The freed tree was read by the fallback walk (cont->n_child = 2213168, garbage
children, segfault at j=32). Measured with an alloc/free ledger that names the
freer's return address, not guessed. Rust keeps effect nodes Arc-shared
(vm.rs:1326/1421) and the parked tail in the entry's owned pending_actions
(pause.rs:17-24, queue.rs:149), so the tree outlives the prompt.
FIX: a second keepalive slot on GameState (`cont_keepalive` + valid flag);
cost.c transfers the decode there when a prompt is still open instead of
freeing it (deliberate leak if both slots are taken -- the existing bounded-leak
shape), and the answer tail releases it when no choice remains. sizeof(GameState)
1109336 -> 1109464, pin updated with the documented procedure.
MEASURED: parity_draw_flat exit 139 SIGSEGV (29 lines) -> FAILED exit 1
(39 lines, whole suite now runs); full mirror sweep 148 PASSED / 41 RED with no
new red.

CERTIFIED 2026-12-22 (m42, test-only patch): parity_jidou_watch_clusters turned
GREEN. Full parallel sweep of the main tree, tests/_sweep_m42.txt:
219 PASSED / 8 RED on 227 suites (was 218 / 9). No new red, no per-suite count
worse. Remaining reds and their result lines at that sweep: parity_jidou_move_yell
25, parity_integration_extra 24, parity_conditional_gated 18, parity_jidou_state
12, parity_look_per_card 12, parity_jidou_extra 9, parity_characterization_extra
6, parity_jidou_watch 2.

CERTIFIED 2026-12-23 (seat routing + last coverage card, own work): full parallel
sweep of the main tree after the can_player_act / deferred-effect /
activating_card fixes and the new H3 case: 232 suites, 227 PASSED / 5 RED --
the SAME red set as before the change (conditional_gated 8, jidou_extra 9,
integration_extra 12, jidou_state 4, look_per_card 10), so no new red and no
per-suite count worse. Ability census now 1142/1142 (100%).

CERTIFIED 2026-12-23 (revealed-card provenance translation): full parallel
sweep of the main tree: 234 suites, **229 PASSED / 5 RED** --
parity_deploy_multi, parity_integration_extra, parity_jidou_life,
parity_jidou_state, parity_mill_deck (the Ginko / opponent-waitroom /
reposition cluster). No new red. multi_match_soak turned GREEN after
translating Rust's RevealedCardMeta.reveal_type: GameState gained
revealed_kind[128 B] (2 bits/card: Untracked/Ability/Cost/Yell/ReYell),
the revealed pool has canonical push/remove/clear helpers, the revealed
selection move is two-phase (take indices descending, then
rb_remove_card_from_physical_zones, then place), stage-top removal recycles
under-cards, and rb_perform_live drains every non-Ability/Cost revealed entry
into the performer's discard (Rust reconcile_resolution_zone, phases.rs:793).
sizeof(GameState) pin: 904 312 B. Docs: docs/RAM_AUDIT_2026-12-23.md (+
addendum), LOWRAM_PROFILE.md.

OPEN (found by the 60-seed soak, seed 3816270608, decks=1/0 first=1):
step=196 turn=6 phase=Performance: `p2.stage[1] is empty but stage_wait=1`
(conservation of stage_wait vs the stage slot). The same soak run also died
mid-log with no verdict line (crash / signal) after the FAIL -- see
tests/match_soak.log, needs a seed-pinned minimisation.

## 2026-12-23: Rust/C parity oracle -- v2 whitelist + three C fixes

The differential dump (docs/PARITY_HARNESS_DESIGN.md) now compares the
game-deciding state in both engines and can answer choices. Three C
divergences it found are fixed (Rust is the oracle):

- `src/turn/phase.c` rb_handle_live_card_confirmation/_skip: the live-set
  handover stored `g->active` but left `g->phase` in the FIRST window, so the
  next rb_advance_phase re-ran the first-window branch (Rust phases.rs:1563
  stores the Phase). Window is now phase-keyed.
- `src/turn/phase.c` advance: the same repeated branch refilled the second
  attacker's live zone a SECOND time (the confirmation already draws the
  replacements, phases.rs:1549-1558). Measured p2 hand 8 vs 7, deck 31 vs 32;
  the refill now runs only on the first handover.
- `src/turn/live.c` rb_greedy_allocate: the surplus-to-total phase was gated
  on `need[0] > 0`; Rust runs it for any total deficit (scoring.rs:481-502).
  Measured on PL!-sd1-019-SD: Rust filled [0,1,0,2,...], C [0,1,0,1,...].

Full C gate after the fixes: 232 PASSED / 2 RED (parity_card_score,
match_soak). Both REDs fail identically at HEAD with the fixes reverted, so
they are pre-existing (match_soak is the open seed-pinned stage_wait bug above;
parity_card_score did not reproduce standalone afterwards -- a flake).
Waitroom ORDER after a live differed (Rust [live, member], C [member, live]).
FIXED 2026-12-23: a failed performance moves its live cards to the waitroom
before the resolution-zone drain (scoring.rs:890-909), in every mode, and
publishes them as a movement batch so watchers still fire (phases.rs:1198-
1203); the batch pre-score snapshot and the LiveSuccess score revert read the
pushed snapshot's lives; per-live `passed` verdicts are no longer zeroed when
the overall performance fails; and the live's score line is recorded even when
it fails (Rust keeps LiveCardResult.score, `passed` is the verdict).
03_live_turn is 12 records identical and gated in CI. The live_allocator
batch-deferral pin was corrected to the Rust order with the oracle cited.

## 2026-12-23: 08_auto_chain -- two more oracle finds, both fixed

- A pending choice answered by an action carrying NEITHER card id NOR indices
  (a Pass) was mapped by C to option 0, silently answering and dropping the
  auto ability. Rust forwards the empty answer, which a non-skippable prompt
  rejects (actions/mod.rs:209-213, :855-905). game_setup.c now calls
  rb_resume_with_choice(g, -1) for that case.
- The empty-live-zone early return in rb_perform_live pushed a ZEROED
  snapshot, while Rust's caller still runs build_snapshot for that performer
  (phases.rs:621-632) and the snapshot carries the stage heart pool. The C now
  stores the same pool formula as the main path ([SNAP_STORE] probe added
  under RB_LIVE_TRACE).
Verified: 08_auto_chain is 11 records identical and gated with the rest.

## 2026-12-23: optional hand-cost paid by the wrong seat (fixed)

`06_optional_cost` (PL!SP-bp1-005-R debut, optional hand discard -> look):
the hand-cost answer path in choice.c read `g->queue.actor` directly. On the
inline debut path there is NO queue entry, so the field was stale from the
previous prompt publisher (measured actor=1 while host 3011 is owned by seat
0): the OPPONENT's hand paid the cost and the gated look ran for them. The
select-card answer path never applied the documented master fallback
(abilities.rs:2900-2914: prompt entry player_id, else
owner_of_card(activating_card) -- rb_resolve_master_id). The fallback is now
applied inside the hand-cost payment, and the field (not just the local) is
corrected because the deferred effect resolves `target: self` through it.
Verified: 06_optional_cost is 8 records identical to the Rust dump; the
choice-family corpus is now gated in CI (04/05/06/07 + 01/02).

## 2026-12-24: full C gate GREEN -- both gate REDs fixed, b_all/all dialect unified

GATE: **232/232 PASSED** (231 suites + coverage_gate, 0 RED), and both soak
suites green separately (`match_soak` 32/32 matches, `multi_match_soak`
20/20). Before this session the gate was 232/234: match_soak (bug) +
parity_card_score (flake).

- `parity_card_score`: NOT a flake -- it fails deterministically standalone.
  The P2 half of `nonfiction_center_cost_comparison` wrote the live card
  straight into `p[1].live` while leaving the same id in P2's hand; the
  hand-cost discard that follows clears card modifiers (`rb_mods_clear_card`
  on move) and wiped the +1. The fixture now uses `test_set_live_card_for`
  (Rust's `set_live_card` MOVES the card). 323 assertions, 0 failures.
- `match_soak`: the seed failures were three distinct bugs:
  1. *card in two zones* -- a LookAndSelect reveal pick left its id in
     `revealed_cards` while the card was played to the STAGE, and a later
     revealed-source move copied it to discard. The provenance sweep removed
     only a stale HAND copy; it now calls
     `rb_remove_card_from_physical_zones` (stage included, under-cards
     recycled). RB_SOAK_ONLY=1:1:0 seed 0x50AC0001.
  2. *AI stall* -- the ability offer resolved a `move_cards` cost target
     through ambient master state (a stale p2 queue entry) instead of the card
     under consideration: P1 was offered an activation it could not pay and
     `rb_match_choose` returned 0. `validate_leaf_cost_for` now resolves the
     seat like handlers.rs:93-108 `resolve_cost_player` (owner of
     `activating_card` first). Cases 1:2:1, 1:3:0, 2:1:0.
  3. the pinned `stage_wait` regression case itself passes.
- b_all/all dialect: ONE canonical C heart representation -- the raw blob
  value `Card.heart_color[]` already stored. `rb_heart_color_index` now
  implements `HeartColor::index()` exactly (BAll/Draw/Score -> 0, All -> 7,
  Orange -> 8), `sp_heart_index` delegates and every `[8]` consumer guards
  `idx < 8`, `rb_heart_color_as_str`/`short_label`/`from_index` cover all 11
  variants, `rb_parse_heart_color("all")` is All (10) not BAll (7) and
  `"orange"`/`"heart08"` is 11, and the identity-vs-bucket readers were
  corrected: `heart_set_all_excluded` compares raw identity (score.rs:119-
  132), score per-unit colours are raw (predicates.rs:944-985),
  `selected_heart_color` is raw at every writer, need-heart/mods writers
  narrow with `index()`. Orange no longer folds into the colourless bucket.

## 2026-12-24: parity `activate` action + two engine fixes

- Parity dumps: `activate <card_no> [<ability_index>]` in BOTH dump tools
  (C picks from `rb_setup_ability_candidates`, Rust from the UseAbility rows
  of `generate_possible_actions`). New `09_activate` script +
  `activate_mirror` deck; the dumps diff **8/8 records identical**
  (eb494446).
- Found by it: a cost answer continued as the STALE prompt seat, so the draw
  after a 起動 cost went to the opponent while the activator discarded its
  cost card (0cae57b8). Fixed at the cost prompt (pin `queue.actor` to the
  master when no entry exists) and in the answer wrapper (republish
  `activating_card` from `resume_host` when there is no entry to read it
  from).
- Revealed blade-heart counts counted CARDS, not holders (a9673d96):
  `count_revealed_blade_holders` mirrors card_count.rs:139-169 including the
  orange grant; Z5 on PL!-bp8-022-L extended and proven red without the arm.
- Re-verified as already fixed by dc4886a8 (NOT re-done): soak seed
  3816270608 (the pinned regression passes), parity_card_score (60
  standalone runs, 0 failures) and the b_all/all dialect.
  parity_realcard_walkthrough (D2/U3) and parity_sequential (H1) are green.
- Still open: Q353 (blocked on the missing `constant_heart_bonuses` map),
  Jaguar GPU text presentation, the resolver-owned continuation context
  (no failing repro left to drive it), Genesis 64KB representation.

## 2026-12-24: LATENT RbChoice-SIZE BUG (found while starting the option-list port)

Adding a bounded option list to the flat `RbChoice` (+128 B) makes
`parity_look_per_card` FAIL deterministically:

```
FAIL: burn1: 1 under + 9 = 10 with 1 moved -> +1 (got 0 expected 1)   [l_burn_1under_10]
```

Bisected so far:
- NOT a flake: 10/10 runs fail with the field present; green again once it is
  removed and rebuilt.
- Same failure with the 128 B at the START of `RbChoice` (before `kind`) as at
  its END, so `RbChoice`'s own internal offsets are not the trigger.
- The shifted-neighbour hypotheses are EXCLUDED: 128 B at the very END of
  `GameState`, at the END of `RbAbilityQueue`, and right AFTER
  `pending_choice` inside `RbAbilityResolver` all PASS. Only growing
  `RbChoice` itself fails.
- No `sizeof(RbChoice)`-bounded copies and no `RbChoice` arrays exist (the
  per-entry `RbChoice` copy was removed earlier as a RAM tombstone).
- A SIZE THRESHOLD, not any growth: +4 B PASSES, +16 B PASSES, +20 B FAILS,
  +24 B FAILS, +32 B FAILS (and +128 B fails). The boundary is exactly
  16..20. No simple RbChoice-alignment story explains it (the old size is
  16-aligned, yet +32, also 16-aligned, fails), so a stack-frame-size-
  sensitive read is still the leading theory.
- Audited for an uninitialised `RbChoice`: COMPLETE and CLEAN -- every local
  in choice.c is memset (or assigned from an initialised value), rules.c's are
  all memset or filled by r_make_hand_selection_choice (which memsets `out`),
  and game_state_abilities.c:4790 is memset too. No uninitialised local.
- CONFIRMED uninitialised read: rebuilding the failing +20 B probe with
  `-ftrivial-auto-var-init=zero` makes l_burn_1under_10 PASS. The compiler's
  only maybe-uninitialized warning in that build is the diagnostic-only ledger
  path (alloc.c:93, disabled unless RB_TRACE_UAF), so the culprit is some
  OTHER local whose frame layout changes when RbChoice grows.

Next: dynamic localization only. Already excluded: the six burn-path sources
(live, score, misc, condition, triggers, game_state_abilities) and the test
file itself -- zero-initing each, one at a time on a consistent build, fixed
nothing; `-fanalyzer` is clean on all six. The ABI-mismatch hypothesis is dead
(a full consistent rebuild with the probe still fails, full zero-init
passes).

ROUND 3 (2026-12-24): the remaining 39 src files were scanned the same way.
Exactly ONE flips l_burn_1under_10 to PASS: src/ability/effects/move_missing.c.
Re-confirmed with a fresh consistent build: baseline FAIL, move_missing.c
zero-init PASS, move_missing.c PATTERN-init FAIL, restored FAIL. The value
therefore has to be ZERO (a flag/index/count read before its real write), but
the exact local is not yet named by inspection -- the next step is to
instrument move_missing.c's functions (rb_move_execute_move_cards_ported,
rb_move_resolve_source_looked_at, rb_move_ask_optional_move_gate are on the
burn path) and pin it with a focused regression.
Until fixed, do NOT re-add the option list: the probe was reverted and the
tree is green (gate 232/232, pin 48 824 B).

## 2026-12-24: docs consolidated into `docs/C_PORT_MASTER_PLAN.md`

- `docs/C_PORT_MASTER_PLAN.md` is now the single ordered path for the C port.
  `docs/ENGINE_STRATEGY.md` is the rationale/IR worked-example annex; this file
  remains the chronological journal.
- Owner decisions recorded there (§0):
  - "Gate features" = **compile-time feature flags for debug/display code** (like
    Rust `headless` / `compact_state` / `debug_conditions` / `compact_all`) so C
    runs on low-RAM targets — planned as Phase 1 (`rb_features.h`, named profiles).
  - C test-harness meta-gate remediation (`WIFSIGNALED` exit-status plumbing,
    `n_assert` verdict counters / `coverage_gate` assertion checks, full-sweep CI
    mandate, mass `EXPECTED_GAP` triage, `zzprobe_shioriko` removal) is **deferred /
    NOT wanted**. Cross-engine verification goes through differential trace
    replay instead of relying on C test verdict accounting.
  - Full conversion (retiring Rust so C is the only engine) is a future option —
    considerations and blockers B1–B5 are documented in Part 6, with a decision
    gate (G1) after feature gating, trace fuzzing and the first typed-IR slices.

## 2026-12-24: Phase 1 progress — play-time cost prompt flow (v8)

- `play_time_cost_reduction_hook` (phases.rs:2160-2399) ported as a real prompt
  flow: `rb_play_time_cost_hook` (src/turn/phase.c) emits
  `SelectTarget target="play_time_cost_reduction"` (Yes/No, or the
  alternative-cost option pair), pauses the play in the existing `ptc_*`
  GameState fields (`ptc_accepted`, `ptc_sel_set`, `ptc_sel_n`, `ptc_sel[8]`
  added; GameState 48 824 → 48 864 B, pin updated), and `rb_ptc_reenter`
  (src/engine.c) re-enters the same placement after
  `rb_ptc_answer_target` / `rb_ptc_answer_select_card` (WaitStage payment
  `SelectCard` with `filtered_indices`, per-answer accumulation, Q350
  `rb_recalc_constants` after waiting). `choice.c` routes both prompts before
  the normal clear/dispatch; `rb_play_time_cost_hook` runs at the top of
  `rb_play_member_ex` and `rb_play_double_baton_ex` (before the double-baton
  arm, matching Rust). Removed the headless `rb_detect_alt_cost` /
  `rb_complete_play_with_cost` body (kept as a thin wrapper).
- Full sweep v8: DIVERGED 697 → **667**, PASS 2 624 → **2 654**,
  `actions_ok` 26 008 → 26 200, `actions_fail` 1 574 → 1 382,
  `ar_mismatch` 148 → 60, resyncs 3 124 → 2 932; 0 regressions
  (DIVERGED→PASS 30, all in `pb2_play_time_wait_payment`,
  `q350_baton_grant_and_wait_payment_stack`,
  `play_time_optional_prereq_discount`,
  `play_time_three_named_member_discard_cost_ten`,
  `shuffle_waitroom_members_optional_play_discount`). Report:
  `...\rb_trace_parity\v8_ptc\report.md`. All 19 C suites touching
  `ptc_active` pass.

## 2026-12-24: Phase 1e first slices (v9/v10)

- `rb_advance_phase` RB_PHASE_VICTORY arm now calls
  `rb_execute_live_victory_determination` unconditionally on pass
  (phases.rs:718-726), instead of only when `live_victory_pending` was armed
  by the second performance window. A SYNC-imported Live Result phase left
  that flag clear and skipped the live-success / live-card sweep. +3 traces
  (v8 667 → v9 664).
- Ported `evict_non_live_from_live_slot` (turn/actions/mod.rs:2347-2410) in
  `src/turn/phase.c` as an UNGATED static helper called for BOTH seats right
  after the first `rb_check_timing` in the LiveCardSetSecond arm
  (phases.rs:670-680, Q213), re-running `rb_check_timing` only if a card
  moved. `rb_check_invalid_live_cards` now delegates to the helper after its
  face_up gate. Previously C's only eviction was gated on face_up (set later
  at the top of execute_performance_phase), leaving non-live cards in the
  live zone one action too long. +39 traces (v9 664 → **v10 625**,
  PASS 2 696, `ar_mismatch` 60, 0 regressions v8→v10). Report:
  `...\rb_trace_parity\v10_evict\report.md`.

## 2026-12-24: Phase 1e/1d queue slices (v11/v12)

- **v11 — stamp FirstAttackerPerformance before live-start trigger scan**
  (`77c89c3d`): `src/turn/phase.c` now sets `g->phase = RB_PHASE_PERFORMANCE`
  at the top of the LiveCardSetSecond arm (right after
  `g->active = g->first_attacker`), matching Rust phases.rs:621 which sets
  `current_phase = FirstAttackerPerformance` BEFORE the eviction (670-680) and
  the two `trigger_live_start_abilities` calls (690-691). Previously C stamped
  PERFORMANCE after `rb_trigger_live_start(g,0/1)`, so the Q72 empty-live-zone
  guard in `triggers.c:444` (Rust trigger_scan.rs:298-303) was dead from the
  engine path and the second attacker with an empty live zone still fired all
  its `ライブ開始時` autos. Updated the stale comment in triggers.c. +10 traces
  (v10 625 → **v11 615**, 0 regressions); canary
  `both_seats_live_start_abilities_get_distinctly_stamped_prompts` now PASS.
  Report: `...\rb_trace_parity\v11_phase_stamp_all\report.md`.
- **v12 — queue multi-debut abilities for SelectAutoAbility ordering**
  (`52ac087b`): Rust phases.rs:2107-2121 enqueues EVERY 登場 ability via
  `trigger_debut_abilities` and resolves them through
  `process_pending_auto_abilities`, raising Rule 9.5.3.2's
  `SelectAutoAbility` ordering prompt when 2+ entries are available. C ran
  the first debut inline and never emitted that prompt. Added
  `rb_count_debut_abilities` in `src/turn/triggers.c` (same gates as
  `rb_trigger_debut`, no queue mutation) and routed the 2+ case in
  `rb_play_member_ex` (`src/engine.c`) through `rb_trigger_debut` +
  `rb_process_pending_auto_abilities`; single-debut cards keep the inline
  path. Also fixed `s_ability_controller_pl` in `src/ability/effects/state.c`
  to prefer `rb_owner_of_card(g, g->activating_card)` when the current queue
  entry's card_id does not own an in-flight inline resolution (a leftover
  entry's p2 stamp otherwise mis-read the effect controller). +17 traces
  (v11 615 → **v12 598**, PASS 2 723, `ar_mismatch` 60, 0 regressions v8→v12);
  canary `kanan_bp7_both_debut_abilities_in_queue_from_start` now PASS. Full
  C suite: 228 PASSED, same 4 pre-existing RED suites, 0 new. Report:
  `...\rb_trace_parity\v12_final\report.md`.

## 2026-12-24: Perf/console slices + Phase 1b live-start gate parity (v13/v14)

- **Ability flags + O(1) card ability table + AI row reuse (v13, perf-only):**
  `card.c` lazy 1-byte `RB_ABFLAG_*` bitmask per ability (`rb_ability_flags`,
  `rb_card_ability_flags`; `scan_effect_flags` walks all compound fields and
  `options[]` so `modify_cost` inside compound branches is flagged) plus O(1)
  template→pair-run lookup (`g_card_ab_first`/`g_card_ab_count`, exported
  `rb_card_resolve_template_id`). Hot scans in `modifiers.c`, `util.c`,
  `game_state_abilities.c`, `game_setup.c` consult the flags before decoding
  bytecode. `match_runner.c` extracted `match_execute_row` so `rb_match_ai_step`
  executes the already-computed option row instead of re-running
  `rb_match_choose`/`rb_match_options`. Full Trace-v2 replay (`v13_ability_flags`)
  vs `v12_final`: **0 changed rows** (2 723 PASS / 598 DIVERGED).
- **Shared console shell:** `src/game/console_shell.c` + `include/console_shell.h`
  (menu loop, UTF-8 cell fitting + ASCII `'?'` sanitize with unsigned-char
  handling, D-pad repeat, board draw, AI bursts, rematch, SOAK). Wired into
  `Makefile` `SRC`/`OBJ_LIB`, covered by `tests/test_console_shell.c`
  (23 checks incl. full VS AI match + rematch + SOAK loop). Saturn
  `sh-elf-gcc` cross-build clean (`platforms/saturn` is gitignored locally).
- **CD-i freestanding support:** `platforms/cdi/cdi_lib.c` gained `qsort`
  (non-recursive heapsort, used by `card.c` pair-index build and
  `game_setup.c` deck sort), real `vsnprintf`/`snprintf` (needed by
  `rb_load_streaming` to build card paths), `strrchr`/`strpbrk`/`strncmp`/
  `strcpy`/`strcat`/`strncat`, and `build_cdi.sh` sets
  `-DRB_PROBE_DROPPED_CAP=0 -DRB_PROBE_KEYS_CAP=0` to drop ~254 KB of probe
  scratch `.bss` for stock 1 MB CD-i targets. Dated assessment in
  `docs/CDI_FEASIBILITY.md` (not an active work order).
- **Phase 1b — live-start scan gates match Rust (v14):**
  `rb_trigger_live_start` (`src/turn/triggers.c`) removed the C-only Q68
  `rb_rules_cannot_live_player` early return (`cannot_live` remains enforced
  at the yell in `live.c:646`, matching Rust `trigger_scan.rs:265-340` +
  `live.rs`) and scoped `live_start` suppression (Butterfly Wing) to stage
  members only (`position.is_some()`, trigger_scan.rs:333-338), not live-zone
  cards. Result vs v13: PASS 2 723 → **2 726**, DIVERGED 598 → **594**,
  PARTIAL 913 → **914**; `actions_ok` 26 393 → **26 397**, `actions_fail`
  1 189 → **1 185**, `ar_mismatch` 60 (unchanged), `sync_bad` 0, 0 crashes.
  3 traces DIVERGED → PASS (`q195_existing_modifier_stacks_on_set_value`,
  `special_color_no_score_when_moved_liella_left_center`,
  `special_color_set_blades_and_score_twin_in_one_live`); 1 trace
  (`blade_set_then_additive_stacks_through_real_cards`) DIVERGED → PARTIAL with
  `diffs = []` and `actions_fail = 0`. **0 regressions.**
  `tests/test_parity_q68_cannot_live.c` sections 3–4 updated to pin Rust's
  contract (and directly assert the per-turn latch used by `live.c`).
  Report: `...\rb_trace_parity\v14b_ls_gates\report.md`.
  Tooling trap found: `run_rust_trace_parity.py --skip-cargo` skips C rebuild
  unless `--build-c` is passed — an early v14 run replayed a stale DLL and
  showed 0 row changes.
  Full C gate sweep: **229 PASSED, 4 RED** — the same 4 pre-existing RED suites
  (`parity_integration`, `parity_integration_extra`, `parity_jidou_watch`,
  `parity_wave1b`), `console_shell`/`harness_self`/`parity_q68_cannot_live` green.
- **Phase 1 — Trace-v2 canonical state: `energy_deck` + delayed cannot-active (v15):**
  The canonical `S` block omitted the energy deck and the delayed-active
  counters, so any state set up before a `SYNC` (or created by an untraced
  setup step) was dropped on import into C. Extended both sides:
  - `engine/tests/helpers/trace.rs::canonical_lines`: emits
    `Z <seat> energy_deck <cards>` after the energy line and sorted
    `DA <rust_id> <turns>` lines from `mods.delayed_cannot_active`
    (`turns > 0`); chains `energy_deck.cards` into the modifier id scan.
  - `engine_c_wip/tools/trace_replay.c`: `zone_bag` accepts `energy_deck`;
    `load_block` pass 2 imports `DA` via `rb_mods_add_delayed_cannot_active`;
    `dump_live_lines` widened to 7 zones and dumps `DA` via
    `rb_mods_delayed_get` over `RB_MAX_CARD_IDS` (sorted, rust id).
  Result (fresh full trace regeneration + `--build-c`): PASS 2 726 →
  **2 790**, DIVERGED 594 → **529**, PARTIAL 914 → **915**, SETUP_ONLY
  1 765; `sync_bad = 0`, 0 crashes; 66 DIVERGED → PASS (energy-placement,
  `energy_deck`, `energy_watch`, `q239`/`q261` clusters; canaries
  `seat2_rin_places_active_energy_for_seat2_not_seat1`,
  `live_success_placed_energy_skips_next_active_phase_wwd_pl_sp_bp7_027_l`).
  Two PASS → DIVERGED flips (`debut_reveal_until_live_q73_deck_has_live_card_after_refresh`,
  `failed_live_still_resolves_yell_draw_icons`) are both deck-order-only after
  a live-result shuffle: Rust's per-thread RNG is entropy-seeded when a test
  does not seed it and Trace-v2 records no RNG state, so shuffle-dependent
  traces are not reproducible across regenerations. Report:
  `...\rb_trace_parity\v15_sync_state\report.md`; traces:
  `...\rb_trace_parity\traces_20261224_154956_6584`.

## 2026-12-24: Phase 1 — baton-play auto-queue parity (v16)

- **Baton play auto-queue (`engine.c` `rb_play_member_ex`):** on a baton play
  C now pre-queues this seat's movement-triggered 自動 abilities
  (`rb_queue_trigger_abilities(g, pl, "自動")`, NOT drained) BEFORE the debut,
  matching Rust `phases.rs:2047-2121` (`trigger_auto_abilities_for_player` →
  `trigger_debut_abilities` → rescan → `process_pending_auto_abilities`). When
  `ndebut + pre_autos >= 2` the play runs through the real queue
  (`rb_trigger_debut` + rescan + `rb_process_pending_auto_abilities` +
  `rb_drain_ability_queue`) so the Rule 9.5.3.2 `SelectAutoAbility` ordering
  prompt is raised; single-entry plays keep the inline debut path (its
  post-debut `rb_fire_auto` drains the pre-queued autos).
- **Baton-touch watcher enqueue (`game_state_abilities.c` `queue_zone_abilities`):**
  the stale-discard guard (`trigger_event.location == "discard"` and card not
  in waitroom → skip a stage card) is bypassed for `movement == "baton_touch"`
  conditions. Rust's `evaluate_baton_touch_condition` has no such check (the
  legacy polling scanner that did was removed, `trigger.rs:480-483`), so the
  guard dropped every displaced member's バトンタッチ watcher (`PL!SP-bp7-001-R`
  ab#1, `PL!HS-sd1-001-SD` ab#0, …) at enqueue time.
- **Standard-zone self_target pinning (`move.c`):** `cmf_is_self_target` now
  mirrors Rust `effect.is_self_target()` (`self_target == true &&
  under_self != true`, `effect.rs:1638-1654`), and
  `rb_move_take_cards_from_standard_zone` dropped the C-only "only pin when the
  activating card is in the source zone" fallback: Rust
  `selection.rs:196-198` → `util/selection.rs:96-100` always retains only
  candidates equal to `activating_card` when both are present, so an absent
  activating card yields an EMPTY candidate list (Skip). Fixed the regression
  `baton_displaced_self_as_arriver_not_displaced` (the arriving kanon's own
  baton-touch self-target move grabbed the displaced filler).
- **Inline debut `those_cards` snapshot (`move.c` `rb_move_resolve_from_those_cards`):**
  the inline debut loop creates no queue entry, so `rb_entry_trigger_moved_cards`
  was empty and `those_cards` fell through to the discard pile. For the inline
  debut (`play_depth > 0`, no current entry) the pool now reads the live
  `recently_moved` batch the inline loop took before the debut — Rust's
  `trigger_debut_abilities` passes `recently_moved_cards()` as the entry's
  `trigger_moved_cards` (`trigger_scan.rs:209`). Fixed hazuki `PL!SP-pb2-005`
  ab#0 (`play_baton_touch` → `those_cards` → `under_member`).
- Result (`--skip-cargo --build-c`, same traces dir): PASS 2 790 → **2 808**,
  DIVERGED 529 → **511**, PARTIAL 915, SETUP_ONLY 1 765; `sync_bad = 0`,
  0 crashes; `actions_ok` 25 788 → **25 832**, `actions_fail` 1 020 → **976**,
  `ar_mismatch` 58. 18 DIVERGED → PASS (`baton_touch`, hanaho/hanabiko,
  leaves_stage, q356 kosuzu, miyamiya clusters), 0 regressions vs v15.
  Full C gate sweep: **229 PASSED, same 4 pre-existing RED suites**
  (`parity_integration`, `parity_integration_extra`, `parity_jidou_watch`,
  `parity_wave1b`). Report: `...\rb_trace_parity\v16c_those_snapshot\report.md`.

## 2026-12-24: Phase 1 — deterministic trace corpus (v17)

- **Rust test-helper only; no engine semantics changed.** Rust gate re-run after
  the change: **6 529 passed, 0 failed** (11 targets).
- `engine/tests/helpers/mod.rs` `TestGame::new`: when `RABUKA_TRACE_DIR` is set,
  seed Rust's per-thread shuffle stream to `0x5EED_2026`
  (`rabuka_engine::rng::seed`). Production play stays entropy-seeded
  (`rng.rs` C6); tests that seed the RNG themselves still override it.
- `engine/tests/helpers/trace.rs` `Trace::flush`: process-wide `Mutex` + single
  `write_all` so TestGames created on unnamed worker threads
  (`corpus_smoke_test`'s per-card pool, `game_link_tests`' scoped threads) stop
  interleaving mid-block in the shared `unknown.trace`.
- Verification: two independent full `cargo test --tests` regenerations →
  **5 998 / 5 999 trace files byte-identical**; `unknown.trace` differs only in
  cross-worker block order (identical 30 060-block multiset; replaying both
  copies gave identical metrics `actions_ok=8400 actions_fail=21
  sync_ok=8422`). Replay of the deterministic corpus (`--skip-cargo --build-c`,
  traces `...\rb_trace_parity\traces_det_a`): PASS **2 808**, DIVERGED **511**,
  PARTIAL 915, SETUP_ONLY 1 765; `actions_ok = 25 842`,
  `actions_fail = 966`, `ar_mismatch = 58`, `sync_bad = 0`, `resyncs = 2 510`.
- Net 0 status flips vs v16: `failed_live_still_resolves_yell_draw_icons`
  DIVERGED→PASS (old entropy-noise flip) and
  `score_icon_revealed_by_yell_adds_to_cheer_and_score` PASS→DIVERGED — now a
  deterministic, reproducible C divergence (yell reveal/deck-order path) that
  the old shuffle hid. Report:
  `...\rb_trace_parity\v17_det_traces\report.md`.
