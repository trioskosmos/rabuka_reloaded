# Performance Review Logging — Work Log (2026-10-13)

Task: ensure the performance review (web + 3DS) shows essential information about
abilities that were **considered** during a performance window — not only the ones
that contributed.

## What was built

### Engine (Rust)

- **`engine/src/core/types.rs`**
  - New `ConsideredAbility { source_card_id, effect_text, condition_passed }` — an
    ability that reached its condition gate during a performance window.
  - `TriggeredAbility` gained two fields:
    - `condition_passed: Option<bool>` — `Some(true)` for applied abilities,
      `Some(false)` for considered-but-skipped, `None` when the ability carries
      no condition.
    - `applied: bool` — whether the ability recorded an `AbilityApplication`.

- **`engine/src/core/game_state/mod.rs`**
  - New `considered_abilities: SmallVec<[ConsideredAbility; 4]>` on `GameState`,
    initialized in `GameState::new()`.

- **`engine/src/ability/resolver.rs`** (`can_activate_effect`)
  - After a condition verdict is computed and cached, if the current phase is
    `FirstAttackerPerformance`/`SecondAttackerPerformance`/
    `LiveVictoryDetermination`, the ability is pushed
    onto `gs.considered_abilities` with the verdict — pass or fail.
    `LiveVictoryDetermination` is part of the window because
    ライブ成功時 abilities gate there: without it, a live_success
    ability that records no application (e.g. a draw) was invisible
    to the review — its condition was never recorded anywhere.
  - The same gate pushes a chronological **rule log** line,
    `P1 <card>: [[log_ability_considered:passed=result_pass|result_fail]] <effect text>`,
    so the log shows what the performance involved — not only the abilities
    that applied. Gated on `logging_enabled()` before the card-name lookup
    (same pattern as `rule_log_activated`).

- **`engine/src/turn/live/mod.rs`**
  - `find_ability_condition()` / `ability_condition_text()` — recover the gate
    condition text by matching the recorded effect text back to the card's
    decoded abilities, descending into sequential/compound sub-steps.
  - `enrich_from_applications()` takes a new `considered: &[ConsideredAbility]`
    parameter. Applied entries get `condition_passed: Some(true)`, `applied: true`
    and their recovered condition text; considered-but-not-applied entries are
    appended after the applied ones (the `seen` set guarantees no duplicates)
    with `applied: false`.

- **`engine/src/turn/phases.rs`**
  - Snapshot build splits `considered_abilities` by performer (mirroring the
    `ability_applications` split via `performer_owns`); the remainder waits for
    the other performer's snapshot.
  - Turn rollover clears the log (performance-window scoped).
  - The draw pseudo-entry gets `condition_passed: None, applied: true`.
- **`engine/src/turn/live/resolution.rs`**
  - `log_performance_summary` now also lists every
    triggered ability with its verdict (`OK` applied /
    `OK*` condition met but no heart/blade effect / `NG`
    condition failed / `--` no condition) and an indented
    `condition:` line when the gate text was recovered —
    the performance's ability involvement in one place.
  - New `merge_late_considered()`, called from
    `execute_live_victory_determination` before
    `merge_late_score_apps`: abilities gated at
    ライブ成功時 timing belong to the performer whose
    stage/live/success zones hold the source card, so
    they are merged into that performer's snapshot
    (skipping any (source, text) pair already
    represented by an application or an earlier
    snapshot entry). This is what surfaces a
    condition-met live_success draw that records no
    heart/blade application.

### Systematic output cross-check (all tests)

Why not verify the outputs in every test instead of one
audit file: most of the suite never reaches a performance
phase, and a blanket "every applied ability has a rule log
line" invariant is false by design (ライブ成功時 abilities
gate at LiveVictoryDetermination, and score-only
applications never create triggered entries). What IS sound
— and now wired in — is a Drop-time audit on the shared
`TestGame` harness (`engine/tests/helpers/diagnostics.rs`):

- `TestGame::drop` calls `audit_perf_review_coverage()`
  when `RABUKA_PERF_AUDIT=1`, so **every** test that
  produces performance snapshots gets its review
  cross-checked against its rule log automatically — no
  per-test boilerplate.
- The invariant: every `triggered_abilities` entry the
  review surfaces as considered-but-not-applied
  (`applied == false`, non-empty effect text) must have a
  matching `log_ability_considered` line carrying the
  verdict and the effect text.
- Skipped when logging is off, or when the rule log hit
  `LOG_BOUND_RULE` (old lines were dropped, so absence
  proves nothing).
- Verified to have teeth: disabling the resolver's rule
  log push makes the suite abort under `RABUKA_PERF_AUDIT=1`.
- Full suite green with the flag on: 4386 passed, 0 failed.

### Tests (`engine/tests/test_modules/characterization/performance_snapshot_audit_test.rs`)

- `run_to_end_abilities()` — drives a game with conditional live_start abilities
  (answers the `SelectAutoAbility` order prompt with an empty selection) and
  returns the hand size right after the live cards are set.
- `dump_perf_review()` — full review dump: lives, member contributions, yell
  cards, triggered abilities with condition verdicts, score/requirement breakdown.
- `audit_perf_review_dump` (TEST 13) — passing live so live_success fires on
  top of live_start; dumps the whole review.
- `audit_perf_review_shows_considered_abilities` (TEST 11) — 黒澤ダイヤ
  (live_start, needs 2+ live-zone cards → FAILS) vs 高坂穂乃果 (live_start,
  µ's card in live zone → PASSES, grants a blade). Asserts the applied entry
  shows `condition_passed: Some(true)` + recovered condition text + the blade
  bonus, and the failed entry shows `applied: false`, `condition_passed:
  Some(false)` + its condition text.
- `audit_perf_review_condition_met_without_resource_effect` (TEST 12) —
  西木野真姫 live_start "if 2+ cards in live zone, draw a card": condition
  PASSES, draw fires, but a draw records no heart/blade application — the
  review must surface it as considered, condition met, `applied: false`.
- `audit_rule_log_shows_considered_abilities` (TEST 14) — same stage as
  TEST 11; asserts the chronological rule log carries a
  `log_ability_considered` line with `result_pass` for 高坂穂乃果
  (applied) and `result_fail` for 黒澤ダイヤ (skipped), each with the
  card name and effect text.
- `audit_perf_review_shows_live_success_abilities` (TEST 15) —
  高坂穂乃果's ライブ成功時 ability (draw + waitroom, no
  heart/blade application): with no cheer-revealed µ's member
  without blade hearts its condition FAILS at
  LiveVictoryDetermination, and the review must surface it as
  considered-but-skipped with the recovered condition text, plus
  the rule log line.

### Web UI

- **`web_ui/js/components/PerformanceRenderer.js`**
  - Step 2 (Live Start Triggers) splits `triggered_abilities` into
    `appliedTriggered` and `consideredOnly`. Applied entries render as before
    (count in the summary); considered-only entries render under a new
    "Considered but did not contribute" subheading.
  - Each row shows: card name, effect text (primary content — the debug-only
    `name` label only fills in when the effect text is absent), a verdict pill
    (Condition met / Condition not met), a "no heart/blade effect" pill for
    condition-met-but-not-applied entries, and the condition text.
  - `globalTriggered` (the "Global Bonuses" card) now filters to
    `t.applied !== false` so considered-but-not-applied entries never render as
    bonus-granting abilities.
- **`web_ui/css/modals.css`** — `.perf-step-trigger` (column layout) and
  `.perf-step-subheading` styles.
- **`web_ui/js/i18n/locales/{en,jp}.json`** — `perf_condition_met`,
  `perf_condition_not_met`, `perf_considered_no_effect`,
  `perf_considered_heading`, and `log_ability_considered`
  ("Ability considered (condition: {passed})" /
  「能力を検討しました（条件：{passed}）」) so the new rule log
  marker renders localized via the existing `translateLogMarkers`.

### 3DS (`platforms/3ds/`)

- **`src/i18n.rs`** — new `translate_log_markers()` mirroring the
  web UI's marker translation: `[[key:p=v,...]]` markers in rule
  log lines are replaced with the locale template, `result_*` /
  `zone_*` / `trigger_*` values go through `t()`, and a missing
  template keeps the raw marker visible.
- **`src/game/overlays.rs`** — the GameLog overlay translates each
  rule log line through `translate_log_markers()` before the
  55-char truncation, so performance summaries and
  considered-ability verdicts read in the active language.
- **`romfs/locales/{en,jp}.json`** — added `log_ability_considered`,
  `log_performance`, `result_pass`, `result_fail`.
- **`src/game/overlays.rs`** (performance review, from the first pass) —
  - `plain_text()` flattens `{{img|alt}}` markers to alt text so pixel
    measurement sees the rendered width.
  - `ability_verdict()` maps `(condition_passed, applied)` to OK / OK* / NG / --.
  - The Triggered tab renders `card [verdict] effect-text` (truncated to fit via
    `truncate_to_width`) plus an indented condition-text line when present.

## Fixes made while validating

1. **overlays.rs compile error** — `ta.condition_text` is `Option<String>`;
   `!ta.condition_text.is_empty()` / `plain_text(ta.condition_text)` did not
   compile. Fixed with
   `ta.condition_text.as_deref().filter(|s| !s.is_empty())`.
2. **Test file formatting** — `fn dump_perf(...) {    eprintln!(...)` was
   malformed onto one line; split it.
3. **3DS `net.rs` type drift (pre-existing)** — the engine migrated
   `ActionParameters.card_indices` to `SmallVec<[usize; 2]>` but the platform
   still passed `Vec<usize>`. Fixed both sites:
   `Some(sync.card_indices.iter().copied().collect())` (Vec → SmallVec, type
   inferred from the parameter) and `.unwrap_or_default().to_vec()`
   (SmallVec → Vec for the wire struct).
4. **Web `globalTriggered`** — considered-but-not-applied entries would have
   rendered in "Global Bonuses" as if they granted bonuses; filtered out.
5. **Web row detail** — preferred the debug-only `name` over the effect text;
   flipped so the effect text leads (matches the 3DS rendering).

## Validation

- **Engine suite** (`cargo test --test run_all`, engine/): **4386 passed,
  0 failed** (was 4381; +5 new tests). Only warning is a pre-existing unused
  import in an untouched file (`sd2_nijigasaki_abilities_gap_test.rs`).
- **Engine suite with the output cross-check on**
  (`RABUKA_PERF_AUDIT=1 cargo test --test run_all`): **4386 passed,
  0 failed** — every test that produces performance snapshots has its
  review entries cross-checked against its rule log.
  *(Re-verified 2026-10-21 at the current suite size: 4424 passed, 0 failed.
  The check is now a CI step — `engine-tests.yml` "Run performance-review
  cross-check" — so it cannot rot the way the json_path_test oracle did.)*
- **3DS crate** (`cargo +nightly-2026-08-15 test --features 3ds`,
  platforms/3ds, with `DEVKITPRO`/`DEVKITARM` pointed at `C:\devkitPro`):
  the lib compiles with **0 errors** (8 warnings, all pre-existing in
  pc_transport.rs / setup.rs / net.rs:25 — none from the changed files).
  Final link fails on the host by design: the build script emits GNU-ld args
  (`-Wl,--allow-multiple-definition`, `-lctru_shim`, …) and ARM objects that
  MSVC `link.exe` cannot consume — that is the expected cross-target link
  failure, not a code error. (The pinned `nightly-2025-05-23` from
  rust-toolchain.toml resolves `link.exe` to GNU ld on this box, so the
  toolchain override is needed for host type-checking.)
- **Web**: `en.json` / `jp.json` (web + 3DS romfs) parse as valid JSON;
  `PerformanceRenderer.js` passes `node --check`; the
  `perf-status-pill tiny success/failure` classes it uses exist in
  `web_ui/css/performance.css`.

## Data flow

```
can_activate_effect (resolver.rs)
  └─ condition verdict computed
       └─ performance phase (incl. LiveVictoryDetermination)?
            ├─ gs.considered_abilities.push(ConsideredAbility)
            └─ logging_enabled? → rule_log "[[log_ability_considered:passed=…]]"
turn rollover (phases.rs) ── clears the log
snapshot build (phases.rs)
  └─ split by performer → enrich_from_applications(apps, considered)
       ├─ applied:      condition_passed=Some(true), applied=true, condition text recovered
       └─ considered:   condition_passed=Some(verdict), applied=false, condition text recovered
            └─ PerformanceSnapshot.triggered_abilities
                 ├─ web:  PerformanceRenderer (applied list + "Considered but did not contribute")
                 └─ 3ds:  overlays.rs PerfTab::Triggered (OK/OK*/NG/-- verdict + condition line)
live victory determination (resolution.rs)
  ├─ merge_late_considered ── ライブ成功時 gates merged into the owner's snapshot
  └─ merge_late_score_apps ── late score applications merged into the breakdown
log_performance_summary (resolution.rs, ABILITY_DEBUG)
  └─ per snapshot: score line + one "ability <card> [verdict]" line per
     triggered ability (+ indented "condition:" line) → rule_log
TestGame::drop (tests/helpers/diagnostics.rs, RABUKA_PERF_AUDIT=1)
  └─ audit_perf_review_coverage: every considered-but-not-applied
     review entry must have a matching rule log line
```
