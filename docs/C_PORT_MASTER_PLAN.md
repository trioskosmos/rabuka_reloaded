# C Port Master Plan — Active Work Order

Canonical, current-state plan for `engine_c_wip/`. **This is the only active work order for the C port.** Historical rationale and superseded status live in [archive/](archive/README.md) or git history; the trace protocol contract is [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md).

## 1. Scope and governing rules

- **Target:** the full current card game — **all 1,143 unique abilities across every ability-bearing card** — running on C with full behavioural parity against the frozen Rust oracle. The next expansion is not part of this scope; the current card corpus and Rust rules are the spec until the port is done.
- **No calendar estimates.** Work order is dependency order, not weeks. Stop when the Definition of Done in §5 is met.
- **Phase 1 (active):** make C a faithful, clean, C-native implementation of the Rust engine, then close every trace divergence. **Phase 2 (deferred):** console RAM/`.text` compression. **RAM is not a Phase 1 design constraint** (RAM can go up): use dynamic/generous storage and typed records; only genuine target toolchain limits (e.g. stack/endianness on real console builds) may impose a bound, and those bounds must be checked, never silently truncated.
- **Code quality outranks trace count, but the steady state target is zero divergences.** Delete approximations, global relays, wire-string bags, duplicate executors and fixed-capacity drops; do not buy a trace with per-card hacks or by restoring deleted bad code. A verbatim rewrite may temporarily show a root-caused regression, which must be tracked and then retired through the shared mechanism.
- **Rust is the behavioural oracle, not sacred text.** Bad Rust — duplicated state, dead fallbacks, stringly bags, shadow latches, approximations, accidental complexity that also makes the C port worse — can and should be refactored or rewritten. You have git and the 6,000+ Rust tests: use them. Behaviour-preserving Rust refactors land whenever the full unfiltered Rust gate stays green; deliberate behaviour changes are gated by the Rust suite, trace regeneration and the matching C port. Record the oracle commit/trace corpus before and after. Keep the Rust module layout familiar because C deliberately mirrors it.
- **C-native end-state, not Rust-shaped emulation.** Rust is the behavioural oracle; C gets its own clean runtime shapes:
  - one owner with one lifetime for resolver/continuation state (inline queue-entry ownership, moves on push);
  - immutable effect/condition trees in a match-lifetime arena or stable handles — no deep cloning, pin pools or allocation ledgers;
  - explicit typed continuations/choices/results/routes; generated enums/tables/decoders from one schema; no `strcmp` in engine logic;
  - dynamic collections/strings or generous checked bounds; explicit error statuses instead of ignored `void`/`int` failures;
  - real internal headers and opaque engine boundaries; test/web/console host code outside the core library.
- **Anti-goals (never re-propose):** greenfield rewrite of working leaf executors; new global relays; fixed-capacity truncation or pointer-keyed side tables; per-card special cases; `step_results`/`ValueRef`/`RbStepState`; M5 `SYNC` queue-import-for-PASS hacks; piecemeal Flat ISA lowering or Rust-on-Saturn (`wasm2c`); keeping bad code to preserve a green number.

### 1.0 Binding directive (owner, 2026-12-29): REWRITE THE C, DO NOT PATCH ABILITIES

**This overrides every lower-priority item below.** The goal is to make the C
engine *less shit* by porting Rust's shared mechanisms faithfully — **Rust
already solved these problems; the answers are already there.** Read the Rust
implementation (ownership, data flow, invariants, tail order) and make the C
match that shared mechanism. Do **not** focus on specific cards: the centre of
gravity is a big structural rewrite of the C execution core, not card-by-card
inspection, ability-JSON archaeology, or another round of moving one field at a
time. Divergence lists and `abilities.json` are *diagnostics*, not a work queue:
never spend a turn reading individual card abilities to find a local patch,
never add a card-specific branch to get a green sweep, and never restore
deleted bad code to preserve a trace count. Fix the shared mechanism the Rust
engine already implements; the card traces then follow.

**Why — the specific part.** `engine_c_wip/src/ability/compound.c:42-89`
documents the root cause of the entire continuation mess. Rust executes a
sequential step as an owned stack value and only *borrows* it, so the borrow
checker guarantees it cannot outlive the frame. C's `rb_effect_draw_card`
parks the raw `AbilityEffect *` it was handed in `resume_eff`, and `choice.c`
mode 4 reads it back after the frame is gone. A stack address was a
use-after-free that silently disabled the paid branch of every optional draw.
To survive that, C built a lifetime bureaucracy around raw pointers into
decoded ability trees:

- `seq_keep` / `custom_keep` effect-copy pools whose shallow copies alias
  `child[]`, `options[]`, borrowed extras strings and `condition`;
- `rb_effect_keep_reachable` (`compound.c:92-134`) scanning ~12 scattered
  root fields, extended by every P2 slice just to stay conservative;
- **two-pass GC grace** (`compound.c:81-89`, `:168-179`) because
  `rb_resume_with_choice_indices_internal` NULLs `resume_eff` while still
  holding a local pointer; `pinned` + `frame` counters, `settle`/`release`/
  `unpin`;
- three GameState-level decoded-ability lifelines — `activation_keepalive`,
  `cont_keepalive`, `entry_keepalive[8]` (a ring whose comment admits a
  returned pointer is only valid for `SLOTS-1` further accessor calls, and
  `cont_keepalive` explicitly documents a deliberate bounded leak when both
  slots are taken);
- `rb_game_destroy`'s alias-containment pass (`game_state_core.c:1294-1437`)
  with ambiguity skips, and `tools/alias_probe.c`.

Every shared-mechanism change is therefore non-local: adding Rust's post-loop
batch-trigger scan to `rb_process_player_abilities` was measured at **net zero**
(1 DIVERGED→PASS, 1 PASS→DIVERGED on
`hs_pb1_001_declining_jidou_leaves_live_start_unable_to_pay`) because it
perturbed prompt ordering and parked-pointer reachability at the same time.
Paused state is unserializable for v3-B for the same reason: an
`AbilityEffect *` has no meaning across a trace boundary.

**The rewrite target (big slices, in order):**
1. **One owned, serializable resolver value per queue entry.** Delete
   `activation_keepalive`, `cont_keepalive`, `activation_act`, the
   `entry_keepalive` decode ring, `seq_keep`/`custom_keep`, their pin/frame/
   two-pass GC/reachability machinery, and `rb_game_destroy`'s alias-containment
   pass. Each resolution owns its decoded trees and continuation values with
   `rb_resolver_state_reset/free/move` lifecycle; no raw pointer into a tree
   that can be freed under a parked continuation.
2. **Typed resume routes and choice values.** Kill `resume_mode` and answer
   string round-trips; move `queue.choice_options` onto the resolver (and
   update host `match_runner`); replace `RbChoice` fixed string/option arrays
   with owned typed values.
3. **Split the 10k-line `choice.c`** into the Rust `choice/` module layout with
   internal headers; delete duplicate executors and loose `extern` prototypes.
4. **Typed targets/zones in `condition/`** and `look.c` lifecycle cleanup.

**Acceptance per slice:** fewer fields, fewer pools, fewer lifetime
workarounds, fewer lines — not more helpers around the old ones. Gate: C host
60/0 + `make regen-check` + full v3-A parity ratchet, with 1–2 root-caused
PASS regressions allowed under §1's code-quality rule (log as tracked debt;
fix through the shared mechanism, never with a test-specific branch). 3+
regressions, a crash, or a host-gate failure blocks the slice.

## 2. Current measured state

Latest full trace sweep on HEAD `9e1a1dec` (5,999 traces from `traces_p313`, host AST-only; `report_hygiene1` on code HEAD `588531fa`, byte-for-byte identical status counts and metric totals to `report_extern1`, `report_dead6` and `report_p327`; `9e1a1dec` changed only platform build scripts; 0 crashes):

| Gate | Recorded result |
|---|---|
| Full trace parity | **5,254 PASS / 132 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, 0 crashes; `actions_ok=29,750`, `actions_fail=187`, `ar_mismatch=12`, `sync_ok=19,976`, `sync_bad=14`, `checks_ok=118`, `checks_fail=6`, `ops=30,185`, `ops_skipped=0`, `blocked_steps=247`, `resyncs=436` |
| C host gate | **60 PASSED / 0 RED**, `make regen-check` PASSED |
| Rust oracle | `cargo test --tests` — 6,531 passed, 0 failed (verified on step19; no Rust changes in step20) |
| `sizeof(GameState)` | **83,864 B** (`<= 131,072 B` soft ceiling; RAM compression is Phase 2, deferred) |
| Ability corpus | 1,143 parsed unique entries = **1,141 real abilities** + 2 `is_null` reminder-text entries; 51 action kinds, 24 condition kinds |
| Ability execution coverage | **1,133 / 1,141 real unique abilities** exercised by `# RESOLVE`/`# ABIL` trace hooks (8 missing; 2 `is_null` excluded); manifest: `engine_c_wip/tools/ability_exec_coverage.py` |
| Historical P2 structural refactors (do not redo) | `6790a08f`/`8b661c45`/`cbbd9789`/`74c3fe3f` **P2 steps 1–5**: detached debut trees → `GameState.detached_trees`; `deferred`/`target_selection_eff`/`choice_result`/`snapshot_requested`/`last_action_result` → `RbResolverState`; `pending_success_replacement_card_id` → `GameState`; `pending_deferred_costs`/`pending_repeat_actions`/`paused_cmd_keep` → `RbResolverState.awaiting` as owned `RbEffectPtrVec` (Rust `AbilityResolver` owns the first two). All five measured zero parity change (`5116/185/221/477`); `7cb197f5` trace contract v3-A hidden ledgers (`RC`/`WI`/`AI`/`SN`/`TE`) flipped 10 DIVERGED→PASS with 0 regressions. Earlier: | `0e6b98e6`/`985a3a5d` resolver/queue selection and continuation lists are owned dynamic vectors (`RbI16Vec`/`RbStrVec`, dynamic `RbCondCacheEntry`; `RB_ENTRY_SEL_CAP`/`RB_RESOLVER_SEL_CAP`/`RB_RESOLVER_LIST_CAP`/`RB_COND_CACHE_CAP` and their `[OVERFLOW]` clamps removed; explicit reset/free/move lifecycle wired through handoff, queue pop/clear, `rb_game_destroy`, trace replay; `GameState.selected_cards` working pool dynamic; >256/>16/40-entry/long-name regressions in `test_state_effects`; `sizeof(GameState)=91312`, Track F); `5ab77283` Wave 0 parity attribution: failing-block card/`ab` resolution via op ids + nearest `# RESOLVE` fallback, DIVERGED clusters attributed by failing ability (`report_wave0`: 235/237 attributed, 117 abilities, 153 clusters); `c47ca706` stale removed-seam prototypes in `rabuka.h` dropped + extras comment updated (Track G follow-up); `e8e10224` remaining literal effect-extra reads outside `src/ability/**` migrated to generated typed accessors; dead `rb_effect_extra` / `rb_effect_has_extra` / `rb_effect_extra_slot` / `rb_effect_set_extra_value_borrowed` deleted from `alloc.c` (Track G); `6b605e9c` `allocate_and_verdict` takes an explicit snapshot sink, pregame/re-yell no longer mutate snapshots, unused yell refresh helper deleted (`live.c` warnings clean); `f5f5216a` `RbModMap`/`RbSparseI16` are owned dynamic growable hash tables (`rb_modmap_foreach`/`rb_si16_foreach`, deep-copy `rb_mods_copy`/`rb_mods_free`; fixed caps, `FATAL` drops and CAP scan loops deleted; 300-entry/clear/copy/free regressions in `test_state_effects`, Track D); `826cba37` Rust per-unit profile tables (`PerUnitProfile`/`GainCountRequest`/`PerUnitArm`/`PerUnitOverride`/`EffectiveTypeMode`) collapsed into the typed `PerUnitCountRequest` enum + three explicit resolvers, callers trimmed; full Rust gate 6,531 passed / 0 failed (Track E); `8ae982e6` pending `RbChoice.resume_route` owns continuation route; `RbResolverState.session.mode` + `rb_resolver_{set_,}resume_mode` deleted, stale `keep_shuffle_under_phase` guard removed (Track C slice 1); `6b1da3e5` ability effect-extra reads migrated to generated typed accessors (`gen_effect_extras.py`; 0 code `rb_effect_extra(`/literal wrapper calls under `src/ability`, Track A); `4dc0a7a4` prohibition / prohibition_effects are owned dynamic pointer vectors (no fixed count/width cap; `rb_prohibition_remove_text`; 300-entry + 1100-char regression in `test_state_effects`); `779b2c6b` split `choice.c` (10k LOC) into Rust-aligned `choice/` modules (`resume`/`select`/`reveal`/`position`/`discard`/`payment`/`target`/`misc`/`emit`); `88733fa9`/`7c71b5e4`/`8736c895`/`a833466e`/`69b41198`/`09fb58ed` moved look/filter, draw, move, is_select/active, actor and resume_mode off shared queue scratch into per-entry `RbResolverState`; `779b2c6b` moved host tooling out of `OBJ_LIB`; `ed526489`/`c4713d42` per-unit resolver consolidation (`src/ability/per_unit.c`); `d4b25b4d` single group-name CSV owner (`group_names.h`); `9700e9df` `queue.actor` relay removal; `77355cdf` 3DS/GBA host toolchain build fixes |

The C working tree is clean as of `9e1a1dec` (only untracked `tools/video_sync_player.html`). A draft that briefly added a file-static `s_all_blade_timing[64]` side table keyed by `const GameState*` was removed — do not reintroduce pointer-keyed side tables. All code-level `g->queue.actor` accesses are gone; remaining grep hits are comments only.

**Landing history since `report_p314` (`5,240 PASS / 146 DIVERGED`, HEAD `cab26e16`):** +14 PASS / 0 regressions, all by porting shared Rust mechanisms:
`b8680b1a` step14 reveal-cost answer epilogue (`+4`), `63ae6427` step15 debut-side post-loop TAS scan (`+2`), `e7f1b69b` step16 `looked_at` skip keeps sequential tail (`+3`), `d1c3f8aa` step17 SelectAutoAbility answer skips `finish_paid`/`complete_and_scan` (`+2`), `70126e2b` step18 gained 起動 per-copy `ターン1回` gate (`+1`), `98a5f283` step19 retire `recently_appeared` marker at batch end (`+1`), `57279eb0` step20 `activation_location` gate on direct activation (`+1`).

**Operating rule adopted 2026-12-29 (owner correction):** steps 18–20 were 1:1 yield despite each being a genuine Rust mechanism port. Stop selecting work one trace at a time. Every next change must target a **root cause shared by >= 3 DIVERGED traces**, chosen from the grouped table in §2.2 before any code edit. Acceptance for a structural slice is *fewer fields/pools/lifetime workarounds/lines* (§1.0), not merely +1 PASS. Never add a test-specific branch or restore deleted bad code for a green sweep.

**P4 structural dead-code purge LANDED (2026-12-29, `f2ef9c23` → `31ea1a64`):** 4 commits, **~3,595 lines deleted**, **0 parity status changes** vs `report_p327` on all four (`report_dead1`..`report_dead6`):
- `f2ef9c23` (9 files, −469): 15 declared-only choice handlers + the unused third `RbChoiceRouteKind` enum and its 5 converters.
- `2a830388` (6 files, −1,647): `types.c` Rust-shape emulation layer (StepOutput, ChoiceBuilder, TriggerEvent, EffectSpawnContext, ArcStr, LookAndSelectStep, EffectPipeline, AbilityError, ZoneSnapshot/TraceNode), 18 dead `zones.c` helpers incl. 129-line `rb_stage_formation_change`, 16 dead `card.c` enum tables, 8 dead `enums.c` converters; fixed a nested-comment warning in `rabuka.h` and trailing `#endif` tokens in `describe.c`.
- `3c3784c1` (4 files, −344): 25 dead `rb_gsc_*` relay accessors plus now-dead `gsc_phase_is_live`.
- `31ea1a64` (19 files, −1,135): **all 72 remaining declared-only public `rb_*` functions** (679 lines) found by a prototype+definition-only audit, plus 5 static cascade helpers (`rb_resolve_selection_filter`, `apply_constant_node`, `rb_queue_yell_ability`, `rb_condition_requires_yell`, `rb_condition_mentions_revealed`) and 16 headers' worth of dead prototypes. Notable deletions: `rb_resolver_fmt_ids`'s `static char[1024]`, duplicate `rb_collect_constant_hand`/`rb_collect_live_modifiers`, `rb_queue_yell_auto_abilities` approximation, dead full `RbEffectData` accessor tables, `rb_ability_ref_to_arc` alias.

**Audit method (do not reintroduce the false-positive version):** a symbol is declared-only dead iff it appears **exactly twice** across `engine_c_wip/**`, `platforms/**` (all `.c/.h/.py/.sh/.ps1/.txt/.rs/.toml/.json`) **and** at least once in a `.h` prototype. Token-count==2 alone falsely flags `static` helpers with one internal caller (e.g. `rb_rend_wrap_text`). Test-visible symbols (`tests/test_prototype_closure.c` pins `rb_gsc_mulligan_owner_index`) have count > 2 and are retained. Future dead-code work should target static helpers with zero callers, `RB_TRACE_CARD` direct `getenv`, and `gen_data_cdi.c`; **do not re-audit public symbols or file-local `extern` prototypes** (both COMPLETE at `7cf8544b`).

**P4 internal prototype hoist LANDED (2026-12-29, `7cf8544b`, 34 files, +154/−205, 0 parity diffs):** all remaining file-local `extern rb_*` declarations in `src/` and `src/ability/choice/choice_internal.h` are gone; **77 cross-module internal symbols** are declared once in the canonical block at `include/rabuka_internal.h:924`. Compiling against one contract immediately exposed two real signature mismatches that scattered externs had hidden: `rb_queue_resume_pending_actions_for` (`void` in `choice_internal.h` vs `int` in `ability_queue.c`) and `rb_move_execute_selected_cards_from_zone` (`const char *const *` local extern vs `const char **` definition; fixed by widening `rb_card_matches_characters` to `const char *const *`, an ABI-identical deep-const improvement). `tests/test_web_server_mods_init.c`'s site assertion had been accidentally matching the deleted `extern void rb_web_state_created(GameState *g);` line in `web_server.c` rather than the definition; it now verifies the non-static definition in `src/core/modifiers.c` plus the canonical prototype in `rabuka_internal.h`. Verified: C host gate **60 PASSED / 0 RED**, `make regen-check` PASSED (`sizeof(GameState)=83,864`), `report_extern1` **summary.json byte-for-byte equal to `report_dead6`**.

**P4 hygiene close-out LANDED (`588531fa`, 7 files, +18/−13, 0 parity diffs):** all four direct `getenv("RB_TRACE_CARD")` probes (`choice_misc.c`, `effects/look.c`, `util.c`, `zones.c`) now call cached `rb_trace_card_id()` in `core/debug.c` (reset by `rb_debug_reset_cache`), leaving `debug.c`'s single cached `getenv` as the only engine-side lookup. Full-tree audit found `sc_is_true` (`effects/score.c`) as the **last zero-caller static helper** in `src/`; deleted, so `make -j4 all` now builds with zero unused-function warnings. `core/generated/gen_data_cdi.c` is **LIVE** on CD-i/Amiga (`rb_load_gen_data_cdi_fd` in `data.c`, listed in `platforms/{cdi,amiga}/build_*.sh`) — do NOT delete it as "unbuilt legacy". **Next-person handoff (2026-12-29, HEAD `9e1a1dec`):** P4 structural hygiene is COMPLETE — declared-only public functions, zero-caller statics, file-local `extern rb_*`, direct `RB_TRACE_CARD` `getenv`, and stale platform source lists are all at **0**, with **0 parity diffs** across `f2ef9c23` → `9e1a1dec`. Start with the §1.0 big slices in order, NOT card-by-card trace chasing: (1) collapse `rb_game_destroy`'s ~160-line alias-containment pass (`src/core/game_state_core.c:908-1085`) by giving the 4 ambiguous continuation roots (`deferred_eff`/`resume_eff`/`after_look`/`target_selection_eff`) single owners, then (2) replace `RbChoice`'s fixed string/option arrays (`include/rabuka.h:1578-1696`) with owned dynamic values, then (3) typed targets/zones in `condition/` and `look.c` lifecycle. For behavioral work, use §2.2's >=3-DIVERGED shared-mechanism rule (top cluster `prompt_mismatch` 44 traces, `A select` 16 / `A play` `energy_mismatch` 6 / `A resume` `prompt_mismatch` 6); 146 `PARTIAL` remain 100% trace v3-B paused-state export debt, not engine bugs. Do not restore deleted code or add test-specific branches.

**Cross-platform build lists repaired at `9e1a1dec`:** six scripts (`platforms/amiga/build_amiga.sh`, `platforms/cdi/{build_cdi,build_app,probe}.sh`, `platforms/dreamcast/build_dreamcast.sh`, `platforms/genesis/build_genesis.sh`) no longer list the deleted `src/ability/choice.c` and now include `src/core/debug.c` (owner of `rb_debug_enabled`/`rb_trace_card_id`). Host C code unchanged; C gate 60/0, `make regen-check` PASS.

**P4 §1.0 slice 1 LANDED (`4c2ebada`, 9 files, +43/−229, 0 parity diffs):** the four continuation roots (`deferred_eff` / `resume_eff` / `after_look` / `target_selection_eff`) are now explicit NON-OWNING views. The 6 sites that built independent continuation clones (`state.c` ×3, `move.c` collect-targets, `misc.c` gain-resource target selection + choose_target_player) use `rb_effect_arena_clone`, so `GameState.effect_arena` is the single owner of every heap-copy effect and every decoded tree has exactly one owner (resolver trees, queue clones, gained slots, delayed gained, choice options, detached debut trees). `rb_game_destroy`'s ~160-line alias-containment pass (`check_roots[384]`, `ambig`/`ambig_skip`, `det_owned`, dual release logic) is deleted; the destructor now releases each real owner once, frees detached trees directly, frees the arena last. Also deleted the now-zero-caller `rb_effect_tree_contains` / `rb_effect_arena_contains` / `rb_detached_trees_data` helpers and the test's manual free of the arena-owned `deferred_eff`. Verified: `report_slice1` **summary.json byte-for-byte equal to `report_hygiene1`** (5,254/132/146/467), 0 crashes; `sizeof(GameState)=83,864`.

**P4 §1.0 slice 3 LANDED (`6481827d`, 5 files, +112/−127, 0 parity diffs):** `look.c`'s parked slots (`pending_select`, `reprompt_followup`, `or_parent`) are no longer raw aliases into producer trees: `look_park_select` / `look_park_followup` / `rb_look_set_or_parent` store OWNED arena clones, and the paired resolver slots (`resume_eff`, `after_look`) share that ONE arena clone (the joint conversion; the 2026-10-05 single-slot clone+release attempt was measured unsafe). Updated all 4 park sites + the 3 `or_parent` producers (look.c / draw.c / move.c); `tests/test_alias_ownership.c` now pins the owned topology (clone != caller stack node, paired slots identical, clone carries source action). `report_slice3` **summary.json byte-for-byte equal to `report_hygiene1`**; 60/0 gate, `regen-check` PASS.

**Soak-crash root cause fixed (`0e7c6e16`, 3 files, 0 parity diffs):** `tests/test_match_soak.c` SIGSEGV was a pre-existing use-after-free: the inline activation wrapper `act` created in `engine.c activate_resolved_ability` was owned by `RbResolverTrees.activation_act`; a synchronous nested queue drain handed `inline_resolver` into a queue entry and `rb_queue_entry_release → rb_resolver_state_free` freed the wrapper while `rb_execute_effect_ex` was still walking its children (reproducer `RB_SOAK_PLAN=1:0:1` seed `1353449473`). The wrapper and its cloned children now live in `GameState.effect_arena` (`rb_effect_arena_clone`), making the resolver slot a non-owning view; `resolver_trees_clear` / `rb_resolver_clear_activation` drop the view instead of freeing.

**Soak census failures fixed (`3161c054`, 6 files, 0 parity diffs; full 32/32 soak PASS):** two pre-existing game-logic bugs surfaced once the crash was gone: (1) live-phase success-replacement/success-zone prompts were raised with a stale `queue.cur == n_entries`, so `rb_emit_choice` skipped the pause, the entry was never stamped, `rb_resolver_set_actor` landed on `inline_resolver`, and the answer ran as seat 0 — duplicating the card in `p1.success` + `p2.live`; fixed by clamping stale `cur` to the last entry at the top of `rb_emit_choice`, initialising `session.actor` to `-1` (unstamped sentinel) and returning `-1` from `rb_resolver_actor` when absent. (2) a plain `select` over `live_card_zone` removed the picked card from `live` on re-prompt; now the `rb_resolver_handle_select_card` live-zone arm receives an explicit `is_select_action` argument from the answer context and PEEKs (records into `selected_cards`) for select actions, only removing in the non-select move path; the look.c plain-select re-prompt re-arms `is_select`. Result: C gate **60/0**, `make regen-check` PASS, `report_soakcensus` summary.json byte-for-byte equal to `report_hygiene1`, `match_soak` **PASSED** (32/32) and `multi_match_soak` PASSED.

**Resolver-state dead fields removed (`72a5c201`):** `RbResolverOwner` (never read), unused `RbResolverSession` fields (`activating_card_id`/`master_id`/`player`/`cost_paid`) and unused `RbResolverInFlight` scratch (`context_tag`/`card_id`/`state_change`/`source_zone`/`target`/`sub_choice_created`/`spawn_target`) deleted. `sizeof(GameState)` 58,320 → **57,696 B**; C gate 60/0, regen-check PASS, `match_soak` 32/32, `report_resolver_clean` parity summary byte-for-byte identical to baseline.

**Prompt-owned flag cleanup continued (`493f1116`):** `discard_order_any` moved off `RbResolverInFlight` onto `RbChoice` (the prompt it describes); `rb_emit_choice` no longer clears a resolver scratch bit, and the discard-order answer reads `pending.discard_order_any`. Parity `report_discard_order` matches `report_actor_clean2` byte-for-byte, gate 60/0, soak PASS.

**Resolver actor flag removed (owner-approved tracked debt):** `RbResolverSession.actor` and `rb_resolver_actor/set_actor` are gone; the answering seat is carried only by `RbChoice.actor` (the success-replacement answer reads `pending.actor`). All ~30 producer `set_actor` calls deleted. C gate **60/0**, regen-check PASS (`sizeof(GameState)=57,696`), `match_soak` 32/32. Full parity `report_actor_clean2`: **5,250 PASS / 136 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY** — 4 PASS→DIVERGED regressions accepted by owner as tracked debt for the cleaner single-source seat (fix through the shared mechanism later; no per-card branches).

**P4 §1.0 slice 2 LANDED (`fddda513`, 47 files merged; `rb_choice` dynamic ownership, sizeof(GameState) 83,864 → 58,320 B):** `RbChoice`'s fixed arrays are replaced with owned dynamic typed values: nullable heap-owned strings (`rb_free`, NULL = absent), `RbI16Vec` for `filtered_indices` / `auto_option_queue_index` / `cost_values` / `under_hosts`, `RbStrVec` for `heart_options` / `characters`. Lifecycle API in `types.c` (`rb_choice_init/reset/free/copy/move`, alias-safe deep copy, self-safe string setters, `RB_PROFILE_TIGHT` cleanup); all struct copies/memsets migrated (saved_pending deep copy, discard reprompt copies, queue pause copies, tight heap wrappers), null-safe reads everywhere. Verified: C gate **60/0**, `make regen-check` PASS, `match_soak` 32/32 and `multi_match_soak` PASS, `report_slice2_merged` summary.json byte-for-byte equal to baseline.

**Flag-kill refactor LANDED (this commit):** removed the mutable `RbResolverSession.is_select` flag and `rb_resolver_is_select/set_is_select` accessors; Rust's `Choice::SelectCard.is_select_action` now lives on `RbChoice` itself (`is_select_action`), set by the producers (`draw.c`, `look.c`) on the pending prompt, read by the answer path from the captured choice, and copied by the look.c plain-select re-prompt without any re-arm. `rb_clear_pending_choice` clears the prompt-owned bit. Verified: C gate **60/0**, regen-check PASS, `match_soak` 32/32, parity `report_flagkill` byte-for-byte identical to baseline.

**Interpretation of non-PASS buckets:**
- `DIVERGED` (132) are real behavioural differences in C, concentrated in prompt/phase state (`PD`/`PH`/`PF`), zone transfers (`Z`/`U`), and modifiers (`M`/`E`/`ST`). They are the ratchet: root-cause clusters, never individual cards.
- `PARTIAL` (146) are **100% replay-harness trace v3-B gaps, not C engine divergence.** Every one has `prompt_blocked > 0`, `resyncs > 0`, `blocked_steps > 0`, and `ops_skipped = 0`: `trace_replay.c:1941-1963` cannot serialize/restore Rust's paused ability queue, open prompt and resolver state across a `SYNC` block, so the next `S` is counted blocked and resynced without comparison. Deferred as harness work (trace v3-B paused-state export), not as engine bugs.
- `SETUP_ONLY` (467) execute zero engine transitions (pure helper/fixture tests). They are honest non-coverage and must not be counted toward ability coverage.

### Already-landed foundation (do not redo)

Stage 1 coverage baseline: Rust trace hooks `TRACE_RESOLVE_HOOK` + `# RESOLVE` comments (`runtime_flags.rs`, `process_current_ability`, constant scans) and `engine_c_wip/tools/ability_exec_coverage.py`; full Rust gate green (`cargo test --tests`), 5,999 traces regenerated, 1,133/1,141 real unique abilities covered (8 remaining: ab#171, #346, #539, #642, #691, #730, #912, #1077).

Stage 1 direct-fixture op tracing landed: `TRACE_DIRECT_ENTER_HOOK`/`TRACE_DIRECT_LEAVE_HOOK` wrap direct `GameState::trigger_auto_ability` and `process_pending_auto_abilities` calls as verified `A trigger_auto_idx` / `A process_pending` ops (Rust `trigger.rs`/`queue.rs`, C `tools/trace_replay.c`); `EngineActionGuard` + trigger arming suppress partial ops inside untraced high-level actions. `report_pass9` reached 4,973 PASS; the current sweep (`report_p2e_v3a`, `74c3fe3f`) is **5,116 PASS / 185 DIVERGED / 221 PARTIAL / 477 SETUP_ONLY**. Divergence burn-down is Stage 3 (below, planned in [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md)); after the Wave 0 attribution fix (`report_wave0`) the 237 baseline divergences join to 117 distinct `abilities.json` unique abilities across 153 clusters (235/237 attributed; 2 unattributed, 43 `ab#None` play/activate traces), dominated by prompt/selection (57% of first failing ops) and look/reveal/conditional/modifier capability families. Wave 1 (`ecb1c02b` + `2292bda7`) flipped 34 divergences, activation energy-cost routing (`5d7f15ee`) 3 more, and the yell-gate/dynamic-ledger commits (`0f4ec81d`, `cc3c6e8c`) 1 more, all with 0 regressions; 40 remaining DIVERGED traces have a mid-trace `SYNC` and several are trace-v2 hidden-state gaps (see [ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md)).

R0 AST-only host default; R1 typed `RbActionType`/`RbOperator`/zones/`RbEffectExtras`/`RbCardFilter`; R2 typed `RbCondCtx`/`rb_cond_eval`, structural condition equality and generated condition types; R3 per-entry/inline `RbResolverState` with `rb_cur_resolver` and ownership handoff; R4 7-variant `RbChoiceVariant`, `rb_build_choice_result`, Rust-order `rb_dispatch_choice_result` and `rb_provide_choice_result`; R5 typed dispatch; R6 single `rb_move_cards_core`; R7a/b deleted corpse helpers and split `condition/`; R3e moved cost/look/choice scratch onto `GameState`; R4c began typed routes and deleted file statics. `sizeof(GameState)` is no longer a correctness target; its old pinned-byte ceiling is retired.

### Rust oracle cleanup / parser-owned semantics (Stage 1, in progress)

The engine is being stripped of text and field-shape sniffing: the parser owns printed-language interpretation and emits explicit typed fields; the engine reads fields only. This also removes guessing that the C port would otherwise have to mirror.

- Removed duplicate `EffectFilter` storage for `source`, `target`, `destination`, `count`, `optional`, `non_stackable`, `alternative_condition`; getters read the one canonical field on `AbilityEffect`/`CompoundBranch` (`e4b901e1`, `39b450d0` for comment-archaeology batch 1).
- Retired the dead `_EFFECT_BLADE_EQUAL_GAIN` rule and its setter: after the matcher rejected `同じことを行う` it matched zero real dispatch inputs; the effect-registry coverage test caught it, and removing it keeps a zero corpus diff.
- Removed the dead position-keyword scan in `zones.rs` / `Ability::trigger_position_allows` (zero corpus triggers carry position words; parser `activation_position` owns the real gate), the dead `wants_wait_energy_to_zone` inverted-source branch in `energy.rs`, the dead `ability_gain.contains("ALL")` branch and printed-text `gain_text.split('+')` fallback in `modifiers.rs`.
- Trace v2 direct ops now carry `maps=rid:card_no` hints for cards that never appear in a canonical SYNC block, and hidden fixture state is imported on SYNC: `TS` (turn_state_changes), `RS` (recently_state_changed + owner want), `RM` (recently_moved), `YC` (yell_occurred), `DR` (deck_refreshed_this_turn), `RV` (reveal owner/kind). This dropped `ops_skipped` from 52 to 0.
- C parity fixes: standalone double-baton answer path (option-index pair resolution + play-path delegation), `paid_cost_this_turn` membership scan (was indexing the list by card id), `state_change_condition` primary window + target either/both union, state-change window cleared at queue drain (Q323), revealed-pool owner scoping (`zone_ids_cond`), and Riko deck_top_or_bottom keeping the selected waitroom card until the position answer.
- C cleanup pass 5: deleted ~2,280 lines of uncalled duplicate executors/accessors from `rules.c`, deleted duplicate score group matchers, removed stringly debug spam/archaeology, fixed truncation warnings; C host gate stays 60/60.
- C cleanup pass 6: `rules.c` perform_yell now reads resolver-owned moved cards + full per-unit branch, heap-grown rule state; trigger matching uses exact token kinds (`rb_trigger_is`/`rb_parse_triggers`), dead printed-trigger position scan and `g_ident` side table deleted, action prompts use typed triggers; parity `4973 PASS / 332 DIVERGED`.
- Parser-emitted fields now consumed by the engine:
  - `play_time_cost` (`"reduction"` / `"alternate_cost"`) and `play_time_payment` (`"shuffle_waitroom"` / `"wait_stage"`): replaces `is_ll_bp7_play_cost` shape sniffing, `is_play_time_cost` text matching, `そうしたとき` matching, and the shape branch in `play_time_alt_cost_chars`.
  - `heart_colors_from_discarded_cards`: replaces the `handle_bp6_pattern` field-shape detector (`resource=heart + per_unit + per_unit_type=discard + multiple_targets`).
  - `select_stage_members`: replaces the gained-ability text check (`ステージ`/`メンバー`) in `ability_ops`.
  - `copy_ability_from_cost_card`: replaces the `そのカードが持つ` text check in `ability_ops`.
  - `revealed_from_hand`: replaces the `"PL!-sd1-006-SD"` card-number literal in `move/placement.rs` (also covers `PL!-pb2-014`, same printed clause).
  - Condition `trigger_event.type = "deck_refresh"` (parser-stamped) replaces the `リフレッシュ` condition-text check in `watch.rs`; `watches_ability_resolution` effect field replaces the `能力が解決` text check; the `ライブが成功/に成功` text fallback was removed (the parser already emits `live_success` trigger events).
  - `choice` option-group propagation keys off the existing parsed `per_unit` field instead of `effect.text.contains("につき")`.
- Remaining Stage 1 parser/schema work: move the `energy.rs` under-member→energy/empty_area "special case" shapes to canonical parser output; decide whether the legacy trigger-text position scan in `zones.rs` is still reachable (current corpus triggers contain no position words); continue typed-enum / payload migration for `EffectFilter`.
- Rust oracle simplification (rules in [RUST_SIMPLIFICATION.md](RUST_SIMPLIFICATION.md)): the per-unit subsystem is documented and started in Rust; follow-ups (typed per-unit descriptor, C387 surplus-snapshot fix, `GainCountRequest` profile collapse) are listed below under "Rust oracle work".

### 2.0 Reprioritized work order (2026-12-28; priority sharpened 2026-12-29)

The earlier candidate split — "trace v3 hidden-state export" vs "continuation
rewrite" — is not a binary choice: trace v3 has two separable tiers. **Owner
priority (2026-12-29): make the C code not shit — big structural refactors
first.** Do not settle for field-by-field tidying while the raw-pointer
lifetime machinery remains; and as fixes come in, the DIVERGED count must keep
dropping (ratchet, 0 status regressions). Code quality outranks trace count,
but neither is an excuse for a parity regression.

| Priority | Item | Why now | Gate |
|---|---|---|---|
| **P1 (landed `7cb197f5`)** | **Trace contract v3-A: hidden-ledger export/import** — `RC` (standing heart recolour conversions), `WI` (wait-immunity members, triggered + constant halves), `AI` (ability invalidations), `SN` (performance snapshots incl. per-colour surplus/total hearts/live requirements), `TE` (temporary-effect revert ledger). Emitted by Rust `canonical_lines_of`, imported authoritatively by C `load_block`, excluded from S-block equality. | Removed 10 false DIVERGED (q353 x3 recolour, Chisato blade expiry, Circle of Love x4 surplus, area-move expiry x2) and 4 DIVERGED→PARTIAL with 0 regressions; deleted C-side save/restore heuristics. Format reused by v3-B. | Full C gate 60/0 + `regen-check` + regenerated trace parity with 0 regressions |
| **P2 (LANDED; steps 1–13; big rewrite governed by §1.0)** | **REWRITE THE C: single owned continuation model** — step 6 (`c3912026`) gave each `RbResolverState` its own `RbResolverTrees`; step 7 replaced `seq_keep`/`custom_keep` with the append-only `GameState.effect_arena` and made the awaiting `RbEffectPtrVec`s non-owning views; step 8 moved the entry cost/effect/destination decode into `RbResolverTrees.entry` and deleted the `entry_keepalive[4]` ring; step 9 moved `queue.choice_options` + `choice_reprompt_pending` into `RbResolverAwaiting` with resolver lifecycle and updated host `match_runner`/`engine.c` readers to the const accessors; step 10 typed targets/zones/positions/comparison types across `condition*.c` (single-parse decoders, append-only enums); step 11 deleted the last `choice.c` monolith + 16 dead helpers; step 12 typed choice target/answer dispatch (`RbChoiceTargetKind`); step 13 centralized `look_tx` lifecycle in `look.c`; 0 parity status changes. Deliberately kept queue-level: `selected_heart_color` (Rust global channel), `auto_ability` (queue FSM), `last_optional_cost_result` (inline-path fallback). | Landed with zero parity regressions; remaining raw AST pointers into arena/trees are the v3-B serialization boundary. | §1.0: C gate + `regen-check` + parity ratchet; 1–2 root-caused regressions allowed, not per-card patches |
| **P3 (COMPLETE; steps 1–20 landed)** | **Trace contract v3-B: paused queue/resolver/choice state + shared mechanism repair** — step 1 closed the untraced-direct-call blind spot by emitting `A` ops around direct `TurnEngine::execute_main_phase_action*` calls (no `SYNC` queue import, no test-specific branch); steps 4–20 ported Rust's select-answer tail, under-member handler, keep_shuffle_under position flow, shared move-cost executor, live-success option/checked-placement contract, trace-SYNC hidden appearance/live-success/heart import, reveal-cost answer epilogue, debut-side post-loop TAS scan, `looked_at` skip tail, SelectAutoAbility answer tail, gained 起動 per-copy `ターン1回` gate, `recently_appeared` batch-end retirement, and `activation_location` gate. Verified baseline on corpus `traces_p313` (`report_p327`): **5,254 PASS / 132 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, 0 regressions since `report_p313`. Remaining: 146 `PARTIAL` are trace v3-B harness gaps (paused state not exported on `SYNC`); 132 `DIVERGED` are grouped in §2.2. | P2 made resolver state serializable; root-cause of the original 221 `PARTIAL` was direct Rust calls with no `A` op, not missing paused-state export. | Parity + C gate |
| **P4 (ACTIVE)** | **Shared-mechanism divergence burndown + §1.0 structural rewrite slices** — rank by the grouped clusters in §2.2 (>=3 traces per root cause); interleave §1.0 big slices (owned serializable resolver per entry; typed resume routes/choice values; `choice/` module cleanup; typed targets/zones). No 1:1 trace chasing, no per-card branches. | P1–P3 provide a trustworthy parity baseline and cleaned primitives. | §1.0 acceptance: fewer fields/pools/lifetime workarounds + parity ratchet (1–2 root-caused regressions allowed; 3+/crash/host-gate blocks) |

Paused/deferred until they block P2: small fixed-cap swaps (e.g. embedded
`RB_QUEUE_DEPTH`), extra per-trace debug prints, and single-trace ordering
archaeology. Do not mix them into the P1/P2 commits.

**P2 step 7 landed (2026-12-29):** the step-6 blocker was the three owning
`RbEffectPtrVec`s on `RbResolverState.awaiting` (`pending_deferred_costs` /
`pending_repeat_actions` / `paused_cmd_keep`) freeing pointers a replacement
arena also owned. Step 7 made them non-owning views and made the arena the
single owner: `GameState.effect_arena` (append-only `AbilityEffect**` roots,
`rb_effect_arena_clone` / `rb_effect_arena_own` / `rb_effect_arena_contains` /
`rb_effect_arena_free`) now owns every sequential step copy, custom routed
clone, look/move card-type override copy, repeat/deferred-cost clone and
paused command. `seq_keep`/`custom_keep`, `RbEffectKeepPool`, all
`rb_effect_keep_*` pin/frame/GC helpers and the keep-pool branches in
`rb_game_destroy` are deleted; `rb_effectptrvec_clear` drops pointers only;
`rb_queue_feed_repeat` deep-clones the arena root it adopts into the owning
`pending_actions`; `rb_pay_deferred_costs` no longer frees paid arena entries.
`sizeof(GameState)` 84840 → 82792; C host gate 60/60, `regen-check` PASSED;
full v3-A parity (`report_p2g_v3a`): 5,116 PASS / 185 DIVERGED / 221 PARTIAL /
477 SETUP_ONLY, 0 crashes, 0 per-trace status or metric changes vs
`report_p2f_v3a`.

**P2 step 8 landed (2026-12-29):** `rb_entry_cost` / `rb_entry_effect` /
`rb_entry_destination` now decode the current entry's ability once into
`RbResolverTrees.entry` on `queue.entries[cur].resolver` (keyed by
`(entry_cid, entry_aidx)`), owned for the whole resolution and released by
`rb_resolver_state_reset`/`free`/`move` through `resolver_trees_clear`. The
GameState-wide `entry_keepalive[RB_ENTRY_KEEPALIVE_SLOTS]` ring
(`entry_keepalive_used`/`entry_keepalive_next`, `RB_ENTRY_KEEPALIVE_SLOTS`) is
deleted, along with its `rb_game_destroy` containment and release branches
(the resolver trees loop now also checks `entry.cost`/`entry.effect`). Returned
pointers stay valid for the whole resolution instead of wrapping after 3
further calls. `sizeof(GameState)` 82,792 → 83,568 (still under the 131,072
soft ceiling); C host gate 60/60, `regen-check` PASSED; full v3-A parity
(`report_p2h_v3a`): 5,116 PASS / 185 DIVERGED / 221 PARTIAL / 477 SETUP_ONLY,
0 crashes, 0 per-trace status or metric changes vs `report_p2g_v3a`.

**P2 step 9 landed (2026-12-29):** `choice_options` / `choice_options_n` /
`choice_options_cap` / `choice_reprompt_pending` moved off `RbAbilityQueue`
into `RbResolverAwaiting`, with resolver reset/free/move lifecycle (reset frees
the option effects and preserves the pointer array; free releases both). New
resolver API in `resolver.c`/`rabuka.h`: const, side-effect-free
`rb_resolver_choice_options_count` / `rb_resolver_choice_option` /
`rb_resolver_choice_reprompt_pending` for host and report code, plus
`rb_resolver_choice_options_build` / `_clear` / `_remove`,
`rb_resolver_choice_option_mut` and `rb_resolver_set_choice_reprompt_pending`
for engine paths. Consumers updated: `effects/misc.c` (build + group
propagation + reprompt flag), `choice_target.c` (pick/remove/clear/reprompt),
`choice_discard.c` (`clear_choice_options`/`emit_choice_reprompt`/epilogue),
`choice_resume.c` (log), `engine.c` (peak probe), host `match_runner.c`
(option count/labels/header) and `rb_game_destroy`'s check roots (now scans
resolver awaiting lists). `queue_free_effect_vec` deleted. `sizeof(GameState)`
83,568 → 83,760; C host gate 60/60, `regen-check` PASSED; full v3-A parity
(`report_p2i_v3a`): 5,116 PASS / 185 DIVERGED / 221 PARTIAL / 477 SETUP_ONLY,
0 crashes, 0 per-trace status or metric changes vs `report_p2h_v3a`.

**P2 step 10 landed (2026-12-29):** typed targets/zones/comparison types across
the condition modules, replacing closed-set `strcmp` chains with single-parse
decoders in `condition.c` / `condition_internal.h`:
`rb_cond_cmp_type` (`RB_CCT_*`), `rb_cond_op_kind` (`RB_COP_*`),
`rb_cond_zone_kind` (`RB_CZ_*`), `rb_cond_pos_kind` (`RB_CPOS_*`),
`rb_cond_target_kind`; target decoding reuses `rb_target_player_from_str`
(NULL → -1). Literal spellings stay distinct enumerators where the three
comparison helpers disagreed (`EXACT`/`EQ_ALIAS`/`NE_ALIAS`), so each helper
keeps its old default. `comparison_target_count` / `comparison_self_count`
take an `int ctype_kind`. Landed as `6158e094` (10a: `comparison.c`, 70 → 14
compares), `ef71b7ee` (10b: `location.c`, `movement.c`, `state_compound.c`,
`group_appearance.c`), `c523425d` (10c: `condition.c`). New enum kinds are
**append-only after the sentinel** — the Makefile has no header-dependency
tracking, and inserting kinds mid-enum shifted numeric values under stale
`.o` files (`movement.o` compared old `RB_CZ_DISCARD` against new
`rb_cond_zone_kind()`; 2 suites went RED until enum order was fixed).
Each slice: C host gate 60/0, `regen-check` PASSED, full v3-A parity
(`report_p2j_v3a` / `report_p2k_v3a` / `report_p2l_v3a`): 5,116 PASS / 185
DIVERGED / 221 PARTIAL / 477 SETUP_ONLY, 0 per-trace diffs vs the prior
report.

**P2 steps 11–13 landed (2026-12-29) — P2 complete:**
- `1337e694` (11): deleted the last 1,388-line `choice.c` monolith. Live functions moved into the Rust-aligned modules (`choice_misc.c`: seats/group CSV/prompt accessors/spawn_target/set_chosen_target/send_to_dst/reprompt builders/draw_any_number; `choice_resume.c`: clear/publish/resume lifecycle, execute_selected_cards, looked_at handler, hand-to-deck-bottom, resume_execution, feed_repeat, resume_pending_actions, finalize_choice, reveal_selected_looked_at, deferred conditional gate; `choice_position.c`: selection-area/position answer plumbing; `choice_payment.c`: declined_cost_stop). 16 dead helpers with 0 callers repo-wide deleted (`rb_get_card`, `rb_card_db_unit`, `rb_ability_master_id` + its header decl, `rb_choice_destination`, `rb_compound_route_conditional_branch`, `rb_effect_answers_any`, `rb_effect_resource_on_select`, `rb_effect_alternative_count_type_any`, `rb_entry_conditional_choice_effect`, `rb_resolver_build_choice_select_cards`, `rb_resolver_card_name`, `rb_resolver_entry_effect`, `rb_resolver_look_select_finalize_dest`, `rb_selection_context_mfi[_count]`, `choice_next_position_change`); `choice.c` removed from Makefile `SRC`.
- `0fc050de` (12): added `RbChoiceTargetKind` + `choice_target_kind()` in `choice_internal.h`/`choice_misc.c` and converted ~40 closed-set target/answer `strcmp` dispatch sites across `choice/{discard,misc,position,resume,reveal,select,target}.c`. Destination/zone names, Japanese answer spellings and substring guards remain data comparisons.
- `7b94fdc4` (13): `look.c` lifecycle cleanup — `rb_look_reset_all` now calls the file-static single no-transaction initializer `rb_look_tx_reset` before re-seeding both pools (drops redundant adjacent calls in `engine.c`, `game_state_core.c`, `test_game.c`), `look_end_offer()` owns the `look_clear_select` + `pool_select_offered = 0` pair at all seven sites, `rb_look_clear_or_gate()` encapsulates drain-end `or_*` clearing out of `game_state_abilities.c`. Alias slots pinned by `test_alias_ownership.c` deliberately unchanged.
- Each slice verified: C host gate 60/0, `regen-check` PASSED, v3-A parity `report_p2m_v3a` / `report_p2n_v3a` / `report_p2o_v3a` = **5,116 PASS / 185 DIVERGED / 221 PARTIAL / 477 SETUP_ONLY**, 0 per-trace diffs vs prior. P2 continuation ownership is complete; next is P3 (trace contract v3-B).

**P3 step 1 landed (2026-12-29) — direct main-phase action trace hook:**
- Rust `core/runtime_flags.rs` + `turn/actions/mod.rs`: `DirectMainActionGuard` / `trace_direct_main_action_enter` emits `A pass`, `A activate[_idx]`, `A setlive`, `A play`, `A play_nb`, `A play_double` with `maps=rid:card_no` around direct `TurnEngine::execute_main_phase_action*` calls (guarded by `EngineActionGuard` / invalid card ids so nested calls and botanical refusal probes keep the old `SYNC` behaviour). C derives the paused queue/resolver/choice state itself; no `SYNC` queue import.
- C shared-mechanism repairs exposed by newly executable direct ops (all rule-level, no per-card branches): tri-state `use_baton_touch` (`-1=None`, `0=Some(false)`, `1=Some(true)`) in `engine.c`/`phase.c`/`trace_replay.c`; deleted C's non-Rust inline `double_baton_touch` prompt + dead `effect_is_double_baton()` helper (test `restriction_mechanics` now calls the explicit two-area helper); Q336 non-baton occupied deploy removes/recycles the old occupant unconditionally; double-baton `cannot_baton_touch` check hoisted before energy payment and all replaced members pushed into the debut movement batch (`recently_moved`/`cards_moved_this_turn`); `deck_emptied_by_effect` armed for cost as well as effect deck-top/bottom depletion (`move/source.rs:800-817`).
- Verified: Rust `cargo test --tests` **6,531 passed / 0 failed**, C host gate **60 PASSED / 0 RED**, `regen-check` PASSED (`sizeof(GameState)=83,760`), full v3-A parity `report_p3g` = **5,185 PASS / 201 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p2o_v3a`, `ops_skipped=0`, 195 blocked steps retired (442→247), 167 fewer resyncs (709→542), +69 net PASS. 19 `PARTIAL→DIVERGED` and 4 `DIVERGED→PASS` are newly verified steps rather than regressions.

**P3 step 2 probe (2026-12-29) — direct auto-scan hook rejected under the 3+ regression rule; `ap=` snapshot landed:**
- Probe: removed `EngineActionGuard::enter()` from `trigger_auto_abilities_for_player` / `_for_movement` / `_with_event` and added `trace_direct_trigger_enter`/`leave` to `trigger_auto_ability_by_index`. This retired 36 `PARTIAL→PASS` + 42 `SETUP_ONLY→PASS` (blocked steps 247→191) but caused **12 `PASS→DIVERGED`** (`report_p3j`). Root cause is shared and structural, not per-card: C's `load_block()` calls `test_game_new()` on every fixture `SYNC`, wiping C's derived queue plus hidden event logs (`position_change_events`, `turn_area_movements`, `batch_movements`) that Rust's `GameState` keeps across pokes; the canonical `SYNC` lines do not serialize them. Variants tested and rejected: broad queue/resolver preservation (`report_p3i`, 33 PASS regressions), `PD`-gated preservation (9 remaining regressions + collateral), and adding event-log preservation (broke another previously green trace). Per owner mandate (§1.0), 3+ regressions block; all preservation experiments were reverted, not committed.
- Landed: `A trigger_auto_idx` now carries `ap=<recently_appeared_cards>` (plus id hints), mirroring Rust `trigger.rs:287` → `AbilityQueueEntry.trigger_appeared_cards` (`RbQueueEntry.trigger_appeared_cards` in C). `trace_replay.c` seeds `g->recently_appeared` before `rb_trigger_auto_ability` so the C entry snapshots the same appearance event Rust saw. No `SYNC` import, no queue preservation, no test-specific branch.
- Verified: Rust `cargo test --tests` **6,531 passed / 0 failed**, C host gate **60 PASSED / 0 RED**, `regen-check` PASSED (`sizeof(GameState)=83,760`), full parity `report_p3k` = **5,185 PASS / 201 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3g` (contract fidelity improvement; dormant on current HEAD traces). Committed as `c12f17a2`.

**P3 step 3 landed (2026-12-29) — shared `or_card_types` / reveal-until rules (0 regressions):**
- `look.c` `rb_effect_reveal` multiple_targets deck path now mirrors Rust `reveal_until`: draws ONE card at a time via `look_take_top`, runs the single Rule 10.2.2.1 `rb_player_refresh` when the deck empties mid-walk, records `REV` in DRAW ORDER (the matched card leads only the `looked_at` pool), and uses `rb_card_matches_cost_limit` for the `member_card` cost gate.
- `draw.c` `rb_effect_select_effect` or_card_types gate records `g->look_tx.or_parent = e`; `rb_look_resume_or_gate` appends the parent `RB_ACTION_SELECT` effect to the entry's pending actions (Rust `handle_choice_string_selection` order: parked tail reveal/move/move then parent re-run) so the re-entry re-prompts `SelectCard:1` after the reveal. The re-run scans the DERIVED source (Rust `collect_select_candidates`), layers the chosen answer as `card_type` on the filter, and builds `filtered_indices` only where Rust `select_filtered_indices` returns `Some` (Stage, distinct, narrowed discard/waitroom, `ability_filter` override) — hand/deck prompts print no `PF` line.
- Verified: C host gate **60 PASSED / 0 RED**, `regen-check` PASSED (`sizeof(GameState)=83,760`), full parity `report_p3m` = **5,195 PASS / 191 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3k`, +10 `DIVERGED→PASS` (all PL!-pb1-001-R q166/q167 reveal-until traces), `actions_fail` 292→281. Committed as `616486ce`.

**P3 step 4 landed (2026-12-29) — select-answer movement tail matches Rust (0 regressions):**
- `choice_discard.c::choice_discard_move_card` no longer calls `rb_move_finalize_card_movement` (which recalculated constants mid-answer); it now performs Rust `execute_selected_cards_from_zone`'s exact tail (per-card `clear_all_for_card`, deduped selection pushes, `set_orientation` for `wait`, `push_movement_event`), and fires the stage-destination debut from the placement path.
- `choice_select.c` under-member host answer now mirrors Rust `choice/mod.rs:429-451`: `clear_all_for_card`, `record_card_movement`, deduped `selection.moved_cards`, `state_change=="wait"` orientation, `push_movement_event(..., effect_only=true)`, then `recalculate_constants()`.
- Verified: C host gate **60 PASSED / 0 RED**, `regen-check` PASSED (`sizeof(GameState)=83,760`), full parity `report_p3p` = **5,201 PASS / 185 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3m`, 6 `DIVERGED→PASS` (all 5 requires_under_card cluster traces + one shared select-move case), `actions_fail` 281→274. Committed as `ab981643`.

**P3 step 5 landed (2026-12-29) — shared under-member answer handler matches Rust (0 regressions):**
- Ported Rust `choice/stage_discard.rs::handle_under_member_zone` into `choice_payment.c::choice_under_member_apply` + scoped `under_member_reprompt`: both M=1 and M>1 dispatchers call one handler; the first allowed pick fixes the host and scopes every further pick to that host; answer indices are filtered through the prompt's offered set; cards are validated against the choice filter; the whole scoped batch is moved/accumulated; any_number re-prompts only remaining cards under that host matching the filter.
- Verified: C host gate **60 PASSED / 0 RED**, `regen-check` PASSED, full parity `report_p3q` = **5,205 PASS / 181 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3p`, 4 `DIVERGED→PASS` (all awakening_promise + energy_and_member_under_sayaka under-member cluster traces). Committed as `7b68f463`.

**P3 step 6 landed (2026-12-29) — keep_shuffle_under uses Rust position snapshots (0 regressions):**
- `effects/draw.c` + `choice/choice_resume.c` now mirror Rust `selection.rs` / `select_card.rs:316-445`: prompts carry `target_player_id` self/opponent, answer indices are mapped to hand POSITIONS (`keep_shuffle_selected`), partial answers re-prompt with remaining positions, non-kept snapshot positions are removed once, shuffled as a group and appended to deck bottom, and phase 2 draws 3 for both. This fixes duplicate card IDs in hand (card-id dedupe had treated all copies as kept).
- Verified: C host gate **60 PASSED / 0 RED**, full parity `report_p3r` = **5,209 PASS / 177 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3q`, 4 `DIVERGED→PASS` (all group_baton_both_hands keep_shuffle_under traces). Committed as `08aa0cb0`.

**P3 step 7 landed (2026-12-29) — move costs use the shared move executor (0 regressions vs p3r):**
- `cost.c::execute_move_cards` was a private simplified move ladder missing shared sources/behaviour (`deck_bottom`, `energy_zone` alias, waitroom self-cost, finalize/Q332 refresh). Rust cost/handlers.rs:1429-1430 clones the cost and calls the SAME `execute_move_cards`; C now routes through `rb_move_execute_move_cards_ported`. Added shared `energy_zone` alias normalization and waitroom `self_cost` resolution in `move.c`, and the Q332 immediate deck-bottom-cost refresh in the cost wrapper.
- Verified: C host gate **60 PASSED / 0 RED**, full parity `report_p3u` = **5,221 PASS / 165 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3r`, 12 `DIVERGED→PASS` (all deck_bottom cost / Q332 / energy-return cluster traces). Committed as `16acd089`.

**P3 step 8 landed (2026-12-29) — resolve_ability clears `selection.cards` on every pass (0 regressions):**
- Rust `core/game_state/abilities/mod.rs:226-230` clears the resolver's `selection.cards` at the START of every `resolve_ability` pass (including resolver reuse on the cost→effect `Reprocess` transition) while keeping `selection.moved_cards`. C only cleared global `g->selected_cards` on fresh-entry setup (`ability_queue.c:2251`), so `PL!S-pb2-042-L`'s wait-2 cost picks `[Yoshiko, Mari]` survived into the effect phase; `execute_activate_ability` with `source_card = "previous_selected"` then enqueued BOTH members' Debut abilities, causing a phantom `SelectAutoAbility:0` tie where Rust had only the chosen member's own cost prompt. Clearing `g->n_selected_cards = 0` at C's shared `rb_process_current_ability` resolve entry point fixes the resolver lifecycle for all reuse paths, not the auto-ability prompt arbitration or any individual card.
- Verified: C host gate **60 PASSED / 0 RED**, `make regen-check` PASSED (`sizeof(GameState)=83,760`), full parity `report_p3v` = **5,226 PASS / 160 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3u`, 5 `DIVERGED→PASS` (4 `new_romantic_sailors_pb2_042` + `two_ginako_discard_one_gains_blade_on_self`).

**P3 step 9 landed (2026-12-29) — hoist repeated cross-module prototypes into `rabuka_internal.h` (0 parity diffs):**
- §2.1 #5 measured 55 file-local `extern rb_*` declarations in `.c` files, including 20 copies of 6 cross-module symbols (`rb_resolve_master_id` ×7, `rb_process_pending_auto_abilities_for_player` ×4, `rb_check_effect_position` ×3, `rb_order_prompt_begin` ×3, `rb_purge_revealed_snapshot` ×3, plus 5 declarations already in `rabuka.h`/`rabuka_internal.h`). Hoisted the 5 missing canonical prototypes into `include/rabuka_internal.h` and deleted the local copies across 15 files, plus a stale `BLOCKED-ON: include/rabuka.h` tombstone now satisfied. Remaining file-local `extern rb_*`: **36** (mostly single-site helpers, `game_setup.c` phase actions, `test_game.c` shims).
- Verified: C host gate **60 PASSED / 0 RED**, `make regen-check` PASSED, full parity `report_p3w` = **5,226 / 160 / 146 / 467**, **0 status or metric diffs** vs `report_p3v` (`actions_ok=29,704`, `resyncs=482`).

**P3 step 10 landed (2026-12-29) — combined-pool `target="both"` activation budget + `conditional_on_result` change_state binding (0 regressions):**
- Ported Rust's shared mechanisms for `PL!-bp5-111-R` idx298 (the largest remaining `DIVERGED` cluster, 4 traces):
  - `target.rs:145-190`: `rb_misc_handle_both_targets` now stamps `action_by` on BOTH arm clones unconditionally (Rust `set_action_by`), resets the carried budget at the head of the split, and forces `for_self.max = true` when the opponent has a waited member so the printed cross-stage choice is offered even with a single own candidate.
  - `resolver.rs:371-372` / `change_state.rs:414/495/769` / `stage_discard.rs:214-225/306-309`: added `both_activation_pending_self` and `both_activation_spent` to `RbResolverCarried` with accessors; `rb_effect_change_state` skips the deferred opponent half once the budget is spent, and arms `pending_self` on a prompted self half. A pick spends the budget; a skip suppresses the self re-apply at `choice_resume.c`'s generic decline gate while leaving the parked opponent arm for the tail drain (C stores the self re-apply in `deferred_eff`, not `pending_actions[0]`, so Rust's `pending.remove(0)` must not be copied literally).
  - `conditional_on.rs:63-90`: `rb_compound_conditional_on_result` binds a `Location{location:"stage"}` result condition to the card actually changed by the primary `ChangeState` (`selection.cards.last()`), instead of asking whether any member happens to be on the target stage. This stops own-member activation from firing the opponent-scoped recovery follow-up.
- Verified: C host gate **60 PASSED / 0 RED**, `make regen-check` PASSED (`sizeof(GameState)=83,760`), full parity `report_p3_final` = **5,230 PASS / 156 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3w`, **4 `DIVERGED→PASS`** (all 4 `discard_activate_opponent_recover_live_test` traces); `actions_ok=29,710`, `resyncs=476` (down from 29,704 / 482).

**P3 step 11 landed (2026-12-29) — live success zone contract + checked placement (0 regressions):**
- `choice_emit.c::rb_build_choice_result` now maps a `SelectLiveSuccess` answer through the offered option→zone-index table (`filtered_indices`) before handing the card index to `rb_handle_live_success_choice`, mirroring Rust `turn/actions/mod.rs::build_choice_result_select_live_success` + `LiveSuccessOption.card_index`.
- `tools/trace_replay.c` dumps `PF` only for `RB_CHOICE_VAR_SELECT_CARD` (Rust trace.rs emits PF only for `Choice::SelectCard { filtered_indices }`); `SelectLiveSuccess` keeps its option map internally without a bogus PF line.
- `ability/util.c::rb_place_card_in_zone` now enforces Rust `place_card_in_zone_checked` at the shared writer: a card barred from the success live card zone (`rb_can_place_card_in_zone`, printed 常時 cannot_place / runtime prohibition, Rule 8.4.7/Q125) goes to the waitroom on every ability route.
- Verified: C host gate **60 PASSED / 0 RED**, `regen-check` PASSED, full parity `report_p3x` = **5,233 PASS / 153 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3_final`, all 3 `live_set_and_success_zone_card_types_test` traces `DIVERGED→PASS`. Committed as `5e6800f6`.

**P3 step 12 landed (2026-12-29) — trace SYNC appearance provenance/current batch (0 regressions):**
- Rust `engine/tests/helpers/trace.rs` now emits hidden `RA` (recently-appeared current batch) and `AS` (appearance source `rid:source,...`) lines; C `tools/trace_replay.c` imports both on SYNC and excludes them from S-block equality like AP/AH/PC. Fixtures that call `record_card_appearance(card, "discard")` before a direct trigger now give C the same appearance/waitroom-debut evidence Rust has.
- Verified: full Rust `cargo test --tests` green (6,531 passed / 0 failed), C host gate **60 PASSED / 0 RED**, `regen-check` PASSED, new corpus `traces_p3z` parity = **5,237 PASS / 149 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p3z` predecessor (`report_p3z` first run had 4 fewer PASS), 4 `DIVERGED→PASS`. Committed as `a4e2b012`.

**P3 step 13 landed (2026-12-29) — trace SYNC live-success flags + heart wildcard import (0 regressions):**
- Rust trace helper emits hidden `LS <opp_flag> <p1won> <p1noexcess> <p2won> <p2noexcess>`; C imports into `opponent_live_success_this_turn`, `live_success[]`, and per-seat no-excess flags. Fixes fixture-set `opponent_live_success` conditions (`opponent_success_pl_n_sd2_007_p`, `strawberry_trapper`).
- C trace importer reconstructs the raw heart buckets from Rust's EFFECTIVE `M heart` lines (`bucket0 = v[0]` wildcard, `specific[c] = v[c] - v[0]`), instead of adding the wildcard twice on every SYNC import.
- Verified: C host gate **60 PASSED / 0 RED**, `regen-check` PASSED, full parity on corpus `traces_p313` = **5,240 PASS / 146 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**, **0 PASS regressions** vs `report_p313`, +3 `DIVERGED→PASS` (`opponent_success_pl_n_sd2_007_p`, `strawberry_p2_deck_resident_owner_measures_p1_success`, `q46_live_card_removed_condition_fails_blade_removed`). Committed as `cab26e16`.

**2026-12-29 wrap-up audit (documented, no code change):**
- §2.1 work-order rows #3 and #4 were stale relative to HEAD: the generated typed `RbEffectExtras` seam (R1f/R1g/R1h) and the dynamic pending/selection/prohibition storage are already landed. Rows updated above with measured audits so future sessions do not redo them.
- Live `rb_effect_extra(...)` literal-key calls: **0**; `rb_effect_set_extra` is confined to `vm.c`'s dynamic bytecode wire-key decode. High-payload fixed-cap drops (`RB_ENTRY_PENDING_CAP`, selection caps, `prohibition[16][64]`, `g_ident` side table): **all gone**.
- Next genuine structural targets: §2.1 **#5** (module/header boundaries, move host/UI tooling out of `OBJ_LIB`, retire `flat_isa` under `RB_NO_FLAT_ISA`) and **#6** (debug/dead-code hygiene: unconditional stderr prints, cached `RB_*` debug gate, unbuilt corpses, dead prototypes), plus closed-set enum cleanup in `comparison.c` if desired. Do **not** re-propose the rejected P3 step 2 hidden-state preservation variants.
- **Correction (2026-12-29, P3 step 9):** #5/#6 are also already mostly landed — do not re-propose moving host tooling out of `OBJ_LIB`, retiring `flat_isa`, or adding a second debug gate. The real remaining work is P3/P4 divergence burndown by porting Rust's shared mechanisms.

### 2.2 Regrouped divergence state and shared-mechanism work order (2026-12-29, HEAD `57279eb0`)

**Honest split of the 278 non-PASS / SETUP_ONLY-free failures (`report_p327`, corpus `traces_p313`):**

| Bucket | Count | Classification |
|---|---|---|
| `PARTIAL` | 146 | **Poor tracing (100%).** Replay harness cannot export/import paused Rust queue + open prompt + resolver state across `SYNC` (trace v3-B). `prompt_blocked > 0`, `resyncs > 0`, `blocked_steps > 0`, `ops_skipped = 0` on every one. Not C engine divergence. |
| `DIVERGED` | 132 | **Genuine C port divergence (100%).** Rust already solved every underlying behavior; these are C failures to reproduce the shared mechanisms (ownership/lifetime, prompt/phase transitions, event-bus multiplicity, revealed-ledger provenance, modifier windows). |

Old corpus `traces_p3k` is superseded by `traces_p313` (Rust trace helper emits hidden `AS`/`RA`/`LS` lines).

**Grouping by first differing canonical field (132 DIVERGED):**

| exp -> got | count | exp -> got | count |
|---|---|---|---|
| `PD -> PD` | 36 | `REV -> REV` | 4 |
| `Z -> Z` | 24 | `REV -> ST` | 3 |
| `M -> PD` | 14 | `PH -> PF` | 3 |
| `E -> E` | 8 | `M -> M` | 3 |
| `PD -> M` | 6 | `O -> O` | 3 |
| `ST -> ST` | 5 | `O -> PD` | 3 |
| `NONE -> NONE` | 5 | `ST -> REV` | 2 |
| `U -> Z` | 4 | other (`PH->PH`, `PD->O`, `DA->DA`, `PF->PH`, `Z->E`) | 5 |
| `PF -> PF` | 4 | | |

Field totals: `PD` 43, `Z` 25, `M` 17, `E` 8, `REV` 7, `ST` 7, `O` 6, `PF` 5, `NONE` 5, `PH` 4, `U` 4, `DA` 1.

**Grouping by action preceding the first diff:**

| Action | count | Action | count |
|---|---|---|---|
| `A select` | 44 | `A activate` | 6 |
| `A play` | 24 | `A play_double` | 3 |
| `A resume` | 17 | `A process_pending` / `R recalc` / `A activate_idx` | 2 each |
| `A pass` | 14 | `A play_nb` / `A drain` / none | 1 each |
| `A fire_idx` | 12 | | |

**Largest exact first-diff line shapes (semantic grouping):**
`Z 1 -> Z 1` 23, `E 1 -> E 1` 8, `PD SelectAutoAbility:0 -> PD none` 7, `PD none -> PD SelectCard:1` 5, `CHECK pending` 5, `U 1 -> Z 1` 4, `M score -> PD none` 4, `ST 1 -> ST 1` 4, `PD SelectCard:1 -> PD none` 4, `PD none -> PD SelectCard:2` 3, `PD none -> PD SelectAutoAbility:0` 3, `PD SelectTarget:0 -> PD SelectAutoAbility:0` 2, `PH Main -> PF 1,2` 2, `O 3663 -> PD none` 2.

**Active shared-mechanism work order (ranked by cluster size AND code-quality leverage; work only on >=3-trace root causes):**

1. **Prompt / phase / resume boundary** — `PD->PD` 36 + `M->PD` 14 + `PD->M` 6 + `PH`/`PF` 8 = **64 traces**, preceded by `A select` 44 / `A play` 24 / `A resume` 17 / `A pass` 14. Target Rust `choice/`/`resolver.rs` prompt-construction and `core/game_state/abilities/queue.rs` resume routes; C equivalent lives in `src/ability/choice/*.c` and `src/core/game_state_abilities.c`. Directly advances §1.0 slices 1–2 (one owned serializable resolver value; typed resume routes/choice values).
2. **Zone-transfer ledger** — `Z->Z` 24 + `U->Z` 4 = **28 traces** (`Z 1 -> Z 1` 23, `U 1 -> Z 1` 4). Target Rust `core/game_state/movement.rs` and `ability/effects/move.rs` (`position_change_events`, `turn_area_movements`, `batch_movements`, under/origin provenance) vs C `src/move.c`.
3. **Modifier / score / heart / blade windows** — `M->*` 17 + `E->E` 8 + `ST->*` 7 + `O->*` 6 = **38 traces**. Target Rust `core/game_state/modifiers.rs` window lifecycle vs C `src/modifiers.c` / `effects/score.c`.
4. **Reveal ledger provenance** — `REV->*` 7 (+ `REV` involvement in `ST->REV` 2). Target Rust `handle_reveal_selection` / `prune_yell_reveals_after_deck_refresh` / `revealed_card_meta` vs C `choice/choice_reveal.c`.
5. **§1.0 big structural slices** (owned serializable resolver per entry; typed resume/choice values; `choice/` module cleanup; typed targets/zones) run as the umbrella for 1–4 — never as a parallel set of local hacks.

**Explicitly NOT the work queue:** individual card abilities from `abilities.json`, 1-trace patches, `cost_four_start_abilities_are_locked_while_the_named_member_is_active`, and the three rejected P3 step 2 queue/event-log preservation variants. Do not re-propose them.

**Verification recipe:**
- MSYS2 login shell only: `C:\devkitPro\msys2\usr\bin\bash.exe -lc`, `export PATH="/tmp/rb_test_cache:/usr/bin:$PATH"`, rebuild `/tmp/rb_test_cache/rabuka.dll` + import lib + `trace_replay.exe` after `.o` changes; `/tmp` = `C:\devkitPro\msys2\tmp`.
- Single trace: from `engine_c_wip`, `/tmp/rb_test_cache/trace_replay.exe "<trace>"`.
- Full sweep: `bash tools/run_all_parallel.sh 4` (60/0 gate); `make regen-check`; full parity with `tools/run_rust_trace_parity.py --skip-cargo --trace-dir .../traces_p313 --limit 0 --out .../report_pNNN --threads 4`; require `0 PASS regressions` before committing (or 1–2 root-caused tracked regressions under §1 for a structural slice). If Rust `engine/tests/helpers/trace.rs` changes, regenerate the corpus with `cargo test --tests` via the parity tool (without `--skip-cargo`).

**MD files to read:** `docs/C_PORT_MASTER_PLAN.md` (§1.0 directive, §2.0 work order, §2.2 this grouping, §2.1 historical audit), `docs/DIVERGENCE_BURNDOWN_PLAN.md`, `docs/ENGINE_COMPLEXITY_REMAINING.md`, `.workbuddy-ai/memory/MEMORY.md` and `.workbuddy-ai/memory/2026-12-29.md`.

### 2.1 Code-quality audit and ranked work order (HEAD `9700e9df`)

Code quality is the active work order; trace divergences are secondary signals to re-measure after each structural item. Ranked by expected payoff, evidence measured on HEAD. `ms` = `engine_c_wip/src`.

| # | Item | Measured evidence | Why it matters / files | Timing & risk |
|---|---|---|---|---|
| 1 | ~~Split `choice.c` along Rust `choice/` modules; typed choice dispatch~~ **LANDED as P2 steps 11–12** | Historical measurement before the split: 10,262 LOC, 124 functions, 231 `strcmp`/`strncmp`/`strstr`/`snprintf` occurrences, 25 switch cases, 35 file-local `extern` prototypes. P2 step 11 deleted the monolith into 9 `choice/` modules + removed 16 dead helpers; P2 step 12 introduced typed `RbChoiceTargetKind` dispatch and deleted loose `extern` prototypes. | Remaining under §1.0 slices 1–2: typed resume routes and owned choice values (`RbChoice` fixed string/option arrays), file-local externs now 0 (P4 hoist `7cf8544b`). | **Split done; do not redo.** Continue with typed resume/choice values as part of §2.2 cluster 1 |
| 2 | ~~Finish continuation ownership (P2)~~ LANDED steps 1–13: `choice.c` deleted, typed choice dispatch, `look.c` lifecycle | Steps 1–5 moved most `resume_*` fields, effect-clone vectors and `pending_success_replacement_card_id` to per-entry resolver/GameState ownership; `c3912026` gave resolvers their own decoded trees; step 7 deleted `seq_keep`/`custom_keep` for the single-owner `GameState.effect_arena` and made the awaiting vectors non-owning views; step 8 moved the entry cost/effect/destination decode into `RbResolverTrees.entry` and deleted the `entry_keepalive` ring; step 9 moved `choice_options`/`choice_reprompt_pending` into `RbResolverAwaiting`; step 10 typed targets/zones/comparison types across `condition*.c`; step 11 deleted the last `choice.c` (9 modules + 16 dead helpers); step 12 typed `RbChoiceTargetKind` dispatch; step 13 centralized `look_tx` lifecycle. Still for P3/v3-B: `RbChoice` fixed string lists and raw AST pointers into arena/trees | P2 achieved 0 parity regressions across 13 slices; remaining work is P3 trace contract v3-B (paused queue/resolver/choice state export) and `RbChoice` string-list ownership. | **P2 complete (2026-12-29); P3 is now active.** |
| 3 | ~~Retire the stringly `rb_effect_extra` seam; generate typed field accessors~~ **LANDED (R1f/R1g/R1h)** | **2026-12-29 audit:** `include/rb_effect_extras.h` is auto-generated by `tools/gen_effect_extras.py` from `tools/effect_extras_keys.json` — `RbEffectExtras` has one typed field per key (130 `const char *`, 72 `int32_t`) plus `has` bitmap, `enum RbEffectExtraId`, and `rb_extra_fields[]` descriptor table. Live code has **0 literal-key `rb_effect_extra(...)` calls** (all 11 grep hits are historical comments); reads go through generated `rb_ex_has` / `rb_ex_str_*` / `rb_effect_set_extra_id` (`rb_ex_has` 209, `rb_ex_str_u8` 131, `rb_effect_set_extra_id` 205, `rb_effect_extra_count` 5). `rb_effect_set_extra(e, key, val)` survives only as the bytecode wire-key decode boundary in `vm.c` (dynamic keys from card data), backed by binary search in `alloc.c`. | Typed direct fields replaced the 24-pair string bag; compile-time `RB_EX_*` ids replace literal reads. Remaining minor residue: reflection-only `s_extra_val_buf[16][24]` static ring in `alloc.c` (used by `rb_effect_extra_value_at` for debug output/tests) and closed-set string compares outside extras (`comparison.c` `ctype`/`loc`, 2,569 repo-wide `strcmp` incl. generated `enums.c` 212 and `vm.c` 199). | **Complete for the extras seam.** Do not redo; pick #5/#6 or the remaining closed-set enums in `comparison.c` instead. |
| 4 | ~~Kill fixed-capacity drops and pointer-keyed side tables~~ **MOSTLY LANDED** | **2026-12-29 audit:** `RB_ENTRY_PENDING_CAP` gone (`RbQueueEntry.pending_actions` is dynamic `AbilityEffect **`); selection caps gone (`ability_queue.c:806` "no selection cap, no silent truncation"); `prohibition[16][64]`/`prohibition_effects[16][64]` replaced by owned dynamic pointer vectors (`game_state_core.c:1106-1127`, `RB_PROHIBITION_INIT_CAP 8` growth); process-wide `g_ident` side table deleted (`util.c:3592`). **Remaining bounded sites:** `RB_PENDING_LIVE_START_HEART_MOD_CAP 16` (`effects/score.c:874`, explicit `[OVERFLOW]`), `RB_OPP_CAUSE_FIRED_CAP 16` and `RB_MODS_TRACE_CAP 32` (ring-drop oldest, `game_state_abilities.c:3174`, `modifiers.c:886`), `RB_DRAIN_SEEN_CAP` (`ability_queue.c:1993`, "unreachable; allow rather than drop"), `RB_RESOLVER_DRAIN_CAP 64` (stack drain buffer, `resolver.c:2075`). | The high-payload drop/truncation sites (pending actions, selections, prohibitions) are already dynamic owned storage. The remaining ones are diagnostic trace rings or explicit loud-overflow guards, plus `RB_ENERGY_CAP 7` (rules-bound). | **Mostly complete.** Do not redo pending/selection/prohibition; only touch the remaining rings if a trace proves a hit. |
| 5 | ~~Module/header boundaries, host tooling out of `OBJ_LIB`, retire `flat_isa`~~ **MOSTLY LANDED (audit 2026-12-29; P3 step 9; extern hoist COMPLETE at `7cf8544b`)** | **Measured on HEAD:** `OBJ_LIB` already excludes `HOST_SUPPORT_OBJ` (`test_game`, `match_runner`, `console_shell`, `choice_renderer`) plus `web_server`/`main`; `flat_isa` sources and `RB_NO_FLAT_ISA` are gone (single native AST executor, only a Makefile comment and stale `platforms/dreamcast/output` binaries remain); `include/rabuka.h` 4,860 lines / 783 `rb_*` prototypes; file-local `extern rb_*` in `.c` reduced 55 → **36** by P3 step 9, then **0** by P4 `7cf8544b` (77 canonical cross-module prototypes hoisted into `rabuka_internal.h`; two hidden signature mismatches fixed). Remaining: shrinking `rabuka.h` to the platform/UI API. | Host code and internal helpers no longer leak into `OBJ_LIB`; the remaining single-site externs and public-header bulk are incremental cleanup, not a blocker. Do **not** re-propose moving host tooling out of `OBJ_LIB` or retiring `flat_isa` — both are done. | **Mostly complete.** See §2.2 for the regrouped 132 `DIVERGED` shared-mechanism work order; 146 `PARTIAL` are trace v3-B harness gaps |
| 6 | ~~Debug/dead-code hygiene~~ **MOSTLY LANDED (audit 2026-12-29; declared-only public purge COMPLETE at `31ea1a64`)** | **P4 update:** all 72 declared-only public `rb_*` functions + 5 cascade statics deleted across `f2ef9c23`/`2a830388`/`3c3784c1`/`31ea1a64` (~3,595 lines, 0 parity changes). Optional hygiene COMPLETE at `588531fa` (zero-caller statics, `RB_TRACE_CARD` direct `getenv`, file-local `extern` prototypes all 0; `gen_data_cdi.c` is LIVE on CD-i/Amiga — keep). **Measured on HEAD:** `rb_debug_enabled()` is the single cached gate (4 `getenv` calls total, `s_debug_tags` cache); `RB_DEBUG_LOG` has ONE definition in `rabuka_internal.h` and `DEBUG [EXEC_CHANGE_STATE]`, `[DBG_GAIN]`, `[PCA_ENTRY]` are all gated; 326 `fprintf(stderr, ...)` across 39 files are gated diagnostics, continuations inside gated blocks, or intentional error/`[ALLOC_FAIL]`/`[OVERFLOW]` reports; `alloc_counter.c` and `debug_umi.c` already deleted; only `core/generated/gen_data_cdi.c` remains unbuilt (legacy CDI loader), and 4 direct `RB_TRACE_CARD` `getenv` sites remain. | Hot-path per-call `getenv` and unconditional production debug prints are gone; remaining work is optional (route `RB_TRACE_CARD` through the cached gate, delete `gen_data_cdi.c`). | **Mostly complete.** Do not redo cached debug gates or `[DBG_GAIN]` gating (tests assert on `[DBG_GAIN]` under its gate) |
| 7 | Parser/engine text-shape surfaces beyond extras | Remaining Stage 1 parser/schema work: `energy.rs` under-member→energy/empty_area shapes, legacy trigger position scan decision, typed `EffectFilter` migration | Keeps C from re-deriving printed-language rules from text/shape. Mostly Rust/parser work; do alongside #3 so C consumes the final typed shape instead of migrating twice | **Later / parallel with #3** |
| 8 | Per-unit follow-through | `per_unit.c` is now the single C owner (1,309 LOC; `per_unit.h`; `group_names.h` 17 LOC), but its inputs are still strings (`per_unit_type`, `per_unit_heart_colors`, `location`) with 103 `strcmp`/`strstr`/`snprintf`; `score.c`/`dynamic_count.c`/`draw.c`/`modifiers.c`/`misc.c` still carry per-unit-related branches (e.g. `misc.c` 51 `per_unit/surplus_heart/heart_colors` refs) around the shared resolver | Do after the Rust typed per-unit descriptor lands; then C consumes one descriptor and deletes remaining per-unit string sniffing. Touches `src/ability/per_unit.c/.h`, `effects/score.c`, `dynamic_count.c`, `effects/draw.c`, `modifiers.c`, `effects/misc.c` | **Later** (depends on Rust descriptor) |

**Rust oracle work (not the P1 driver; do where it removes C duplication or fixes an oracle bug):**
1. **Typed per-unit descriptor** (Rust parser + engine field; per-unit resolver reads kind/source/divisor/cap/colour filter/aggregate/host-drop instead of `per_unit_type`/`location`/`per_unit_heart_colors` strings). Feeds C item #8; sequence with #3.
2. **C387 surplus snapshot fix** (`COMPLAINTS.md` C387): `surplus_heart_count_for` reads the oldest performance snapshot for colour-filtered surplus count. Deliberate behaviour change: Rust suite green → regenerate 5,999 traces → C change. Schedule after P1 structure or when touching live/score (it changes the parity baseline, so do not mix into a "pure refactor" commit).
3. **`GainCountRequest` profile collapse** where it encodes historical per-caller accidents; then simplify the C gain multiplier surface. **Landed `826cba37` (Track E)**: profiles and 20-field `GainCountRequest` replaced by `PerUnitCountRequest` (Gain/Constant/Draw variants) with per-caller resolvers; full Rust gate 6,531/0; C mirror simplification can follow.
4. **Parser typed `EffectFilter` / energy.rs special cases** (see #7): emit canonical typed fields, remove engine-side text/shape sniffing in both engines.

**Later (Stage 3, parity burn-down):** after P1 items 1–6, cluster the remaining 237 `DIVERGED` and 217 `PARTIAL` by owning Rust module (`resolver`, `choice`, `condition`, `cost`, `move`, `triggers`, `live`, `modifiers`) and close them against the cleaned primitives; no per-card hacks or restored relays. The measured similarity analysis and wave plan are in [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md). Phase 2 RAM/`.text` compression stays deferred until correctness and structure are done.

## 3. Golden path

### Stage 0 — Freeze the oracle and establish the real baseline

1. Tag/record the Rust oracle commit and trace corpus. Rust gameplay rules are the spec unless a deliberate, tested Rust refactor/cleanup improves both engines. Behaviour-preserving Rust refactors are always allowed (full Rust gate green, regenerate traces if trace output changes); gameplay-behaviour changes require Rust suite green → regenerate traces → port change → update C. See the Rust-refactor permission in §1.
2. Run fresh baseline: Rust full suite, full 5,999-trace parity (both host and `--no-flat-isa`), C host gate, soak, and record the trace-corpus hash.
3. Build an **ability coverage manifest** from `cards/abilities.json` + `cards/cards.json`:
   - every unique ability id → the Rust test/trace that executes it (not merely constructs state);
   - every ability-bearing card → at least one executed trace;
   - target 100% of unique abilities and ability-bearing cards.
   - `SETUP_ONLY` traces do not count as coverage.

### Stage 1 — Rust oracle hardening and Rust-quality cleanup (behaviour-preserving)

Touch Rust test/trace serialization/accessors first, and also refactor/rewrite bad Rust when you find it. The 6,000+ Rust tests and git history are the safety net. Rust `cargo test --tests` must remain green with the same passing count for behaviour-preserving work; never weaken/delete tests to land a cleanup.

1. **Trace v3 paused-state serialization:** export/import ability queue entries (identity, flags, `pending_actions`, conditional choices, trigger snapshots, choice repeats, condition cache), pending choice and variant/options, resolver selection/awaiting/in-flight/carried state, and queue state/current index in `SYNC` blocks. The queue's private fields and resolver's `serde(skip)` need a small public snapshot accessor or dedicated trace serializer.
2. **Close comparison blind spots:** stop excluding semantically relevant hidden ledgers (`CL`, `TM`, `AH`, `AP`, `PC`, and `PD`/`PF` on `SYNC`) from equality once C can represent them; classify anything intentionally non-canonical explicitly.
3. **Turn the 217 `PARTIAL` traces into real verified steps** by importing the new state; do not whitelist them away.
4. **Complete ability coverage traces:** add missing Rust test-only scenarios until the manifest reaches 100%; each should exercise the ability through the engine action API and assert real outcomes.
5. **Add full-match differential record/replay:** same seeded match + same legal-action sequence in Rust and C; compare full canonical state after every action.
6. **Wire gates into CI as a ratchet:** Rust tests → regenerate traces → replay C; PASS/`actions_ok`/`actions_fail`/`ar_mismatch`/`sync_bad`/`checks_fail`/`resyncs`; `--no-flat-isa` parity; C host gate + soak; ASan/UBSan host build.

### Stage 2 — C-native foundation

Implement as real structural commits, each verified against the expanded oracle and C host gate.

1. **Kill low-RAM correctness hazards:** replace fixed tables/strings that drop or truncate (`prohibition_effects`, route strings, choice lists, etc.) with dynamic/generous owned storage. Delete pointer-keyed process-lifetime side tables; never add another.
2. **Arena/immutable effect trees:** load card effects/conditions once per match into an arena; queue entries and pending actions hold stable handles/pointers into it. Delete deep cloning of effect trees, keep pools and allocation-ledger machinery where arena ownership replaces them.
3. **One continuation state machine:** `RbQueueEntry` owns inline resolver state, `pending_actions` as owned values, awaited choice, in-flight execution context and selection. Delete `queue.resume_*` scratch fields, `resume_mode` ladders and cross-call relays. Paused state must be serializable and restorable.
4. **Typed values from one schema:** generate C enums/tables/decoders/field accessors from the card/ability schema and Rust type schema; typed `Choice`/`ChoiceResult`/`ExecutionContext`/route/zones/actions. Keep strings only for presentation at UI/renderer boundary. Compile dispatch with `-Wswitch-enum -Werror=switch`.
5. **Explicit error propagation:** typed status/result returns where Rust returns `Result`/`Option`; checked calls; no silently ignored failures.
6. **Module boundaries:** split `choice.c` along Rust's `choice/` modules behind internal headers; shrink `rabuka.h`; move test/web/console host tooling out of the engine library. Retire `flat_isa` if host and console both run the AST executor.

### Stage 3 — Divergence burn-down

- Plan and measured breakdown: [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md).
- Current snapshot (P3 steps 1–20, `report_p327`, `57279eb0`): **5,254 PASS / 132 DIVERGED / 146 PARTIAL / 467 SETUP_ONLY**; `actions_fail` 187, `ar_mismatch` 12, `sync_bad` 14, `checks_fail` 6, `blocked_steps` 247, `resyncs` 436, `ops_skipped` 0. `report_wave0` remains the attribution baseline for the 237-trace starting point. All 146 `PARTIAL` are trace v3-B harness serialization gaps (paused queue/prompt/resolver on `SYNC`); all 132 `DIVERGED` are real C behavioural differences grouped by shared mechanism in §2.2.
- Waves: 0 attribution tooling **landed (`5ab77283`, `report_wave0`: 235/237 attributed, 117 abilities, 153 clusters)** -> 1 prompt option/candidate contract **landed (`ecb1c02b` + `2292bda7`, `report_wave1_main`: 34 flipped, 0 regressions; C gate 60/0, regen-check PASSED)** -> 2 look/reveal/order + appearance (~25-35) -> 3 conditional result/optional chains (~20-30) -> 4 modifiers/per-unit/dynamic counts (~25-40) -> 5 change-state/target filters + residual. Wave 2 starts from `2292bda7`.
- Cluster every remaining `DIVERGED`/prompt trace by owning Rust module (`resolver`, `choice`, `condition`, `cost`, `move`, `triggers`, `live`, `modifiers`).
- Translate the Rust module's field accesses and branch order verbatim into C; delete the superseded C approximation.
- No per-card branches, no restored pooling, no `SYNC` queue-import-to-PASS hacks. Target **0 DIVERGED, 0 PARTIAL with real steps, 0 `actions_fail`, 0 `ar_mismatch`, 0 `sync_bad`, 0 `checks_fail`.**

### Stage 4 — Full-game / all-abilities gate

- Ability manifest: 100% unique abilities and ability-bearing cards exercised and passing.
- Full trace corpus: every trace with executed ops PASS (no blocked prompt steps); `SETUP_ONLY` non-coverage explicitly listed.
- Full-match differential replay across many seeds and complete games; full state equal after every action; zero crashes/leaks under ASan/UBSan.
- C host gate all suites including soak; `--no-flat-isa` identical; target platform profile builds compile and pass a scripted match smoke test (endianness/stack checked per target; RAM is not a gate).
- Only after this may Phase 2 RAM/`.text` compression begin, measured against a correct, clean engine.

## 4. Verification, environment and commit discipline

1. **Grep before/after** for carriers being replaced; delete the old field/helper only at zero references.
2. **Rust fidelity:** port in Rust's branch order; check liveness in Rust callers before porting any field or state.
3. **Full parity sweep** (from repo root; AST-only is the default):
   ```
   py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c \
     --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/<trace_dir> \
     --limit 0 --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/<run_name>
   ```
   Compare every metric; root-cause every regression before commit. `--no-flat-isa` parity must match.
4. **C host gate — devkitPro MSYS2 login shell only** (never bare Git Bash / PowerShell `make`/`cc`; max 4 workers; after editing any `include/*.h`, clear the cache):
   ```
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j4 all && bash tools/run_all_parallel.sh 4 && make regen-check'
   ```
   C exes need `C:\devkitPro\msys2\usr\bin` on `PATH` (`cygwin1.dll`). Target: 60 PASSED, 0 RED. Tier flags and soak commands are in [engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md).
5. **Never truncate failing output:** full output to file, then read it. No throwaway scripts to patch files — use exact edits.
6. **Rust files:** refactor/rewrite bad Rust freely when it is accidental complexity or a porting hazard; keep behaviour identical unless the change is intentional and regression-tested. Gate every Rust change with the full unfiltered suite from `engine/`:
   ```
   CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests
   ```
   Never `cargo check`/`cargo build`; never hand-edit `*_decoder_gen.rs`. Python may have been edited without BOM-aware tooling, so keep literal Unicode edits to this file or framework. Never delete or weaken a test to make a refactor pass.
7. **Commit every verified milestone** with git: build + C host gate + `make regen-check` + measured parity delta (and Rust gate if Rust changed). No `git revert`/`reset` fallbacks; fix forward. Use `git mv`/`git rm` when restructuring docs or deleting dead code.

## 5. Definition of Done (full port)

- [ ] Rust oracle frozen at recorded commit; trace contract v3 exports/imports full paused state and compares hidden state.
- [ ] 1,143/1,143 unique abilities and all ability-bearing cards covered by executed passing traces.
- [ ] Full trace corpus: 0 `DIVERGED`, 0 `PARTIAL` with real steps, 0 `actions_fail`, 0 `ar_mismatch`, 0 `sync_bad`, 0 `checks_fail`, 0 `blocked_steps` from missing state.
- [ ] Full-match differential replays pass across the seed corpus with zero crashes/UB/leaks.
- [ ] C host gate 60/60 (+ soak) and `--no-flat-isa` parity green; console profile builds compile and run scripted match smoke tests.
- [ ] No pointer-keyed global side tables, no fixed-capacity silent truncation/drops, no engine-logic `strcmp` dispatch, no `queue.resume_*`/`resume_mode` continuation scratch, no deep-cloned effect trees/pin ledgers; typed schema-generated definitions; explicit error propagation.
- [ ] Trace/coverage gates in CI as regression ratchets.

## 6. Companions

- [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md) — Stage 3 measured divergence breakdown, `abilities.json` similarity families and wave plan.
- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) — trace protocol, statuses, oracle contract and Stage 1 additions.
- [engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) — C build shell, test tiers, cache and soak commands.
- [engine_c_wip/tools/TRANSLATION_BRIEF.md](../engine_c_wip/tools/TRANSLATION_BRIEF.md) — how to port a Rust module into C.
- [archive/README.md](archive/README.md) — retired historical documents.
- [COMPLAINTS.md](../COMPLAINTS.md) — C/architecture defect ledger; [FINDINGS.md](FINDINGS.md) — Rust defect ledger.
