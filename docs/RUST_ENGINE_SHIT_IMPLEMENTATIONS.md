# Rust engine: card ability / rule implementation critique

**Scope:** only the Rust card-game rules code (`engine/src/ability/`, `engine/src/core/`, `engine/src/turn/`). Deliberately excludes bots, solvers, web server, UI, platform ports, training binaries, and the C port. Generated decoders are cited as evidence of the schema that generates them, not criticised as hand-written code.

**Reference:** HEAD `65472854`, line numbers from that tree. Section bodies
below are the original critique at that tree; consult the progress table first —
items marked DONE or PARTIAL have been refactored since, and line numbers have
shifted accordingly.

---

## TL;DR — the five root causes

Almost every ugly thing below is a downstream symptom of five decisions:

1. **The parser emits untyped field soup, so the runtime re-parses the card text's intent at every evaluation.** `EffectFilter` (~130 optional fields), `ConditionCommon` (~100 optional fields), `AbilityEffect`, `CompoundBranch`, and a 22-variant `Condition` enum are one giant flat bag where any clause can be glued to any node.
2. **Semantics are encoded in *field presence*, *string spellings*, and *routing flags*, not in types.** The engine decides which rule applies by asking "is `count` set? is `card_property == NoBladeHeart`? does this string start with `gain_ability:`?".
3. **Continuation state is stored on shared mutable god-structs and string vectors** (`AbilityResolver`, `AbilityQueueEntry`, `prohibition_effects`, `ChoiceRoute::Raw`), because a paused ability cannot simply be a value on the stack.
4. **Per-card / per-clause workarounds accumulate in generic executors** instead of being modelled, so generic code carries precedence chains, pinning tables, and "fifth source" passes.
5. **Control flow uses log strings and `GateResult` strings**, and decoding/execution failures often log-and-return `Ok(())` instead of failing loudly.

The result is ~67k lines of rules code where "what does this card do?" cannot be answered by reading one function.

---

## Progress (2026-12-31)

Worked through the ranked cleanup order; every milestone below passed the full
Rust gate (`cargo test --tests`, 6549 passed / 0 failed, zero code warnings —
the two `bytecode size` build notices are pre-existing). The
6.5 flat-VM deletion, 1.3/2.4 strict-decode milestone, §6.3/§4.5 cleanup and
§4.2 typed route payload also passed full Rust→C trace parity (**5,675 PASS /
73 DIVERGED**, 0 regressions, 0 crashes) on the settled C tree. Subsequent
Rust-only milestones (§5.3 constant set-blade channel `cf0973dd`, §6.7 debug
description split `1a5e6507`) kept the Rust gate green and were parity-neutral
on the moving C tree (no `PL!HS-PR-044-PR` divergence; C-side parity counts
reflect concurrent C port work, not Rust regressions).

| Audit item | Status | Commit |
|---|---|---|
| §2.3 Context-aware condition evaluation; delete condition-tree overlay clones | DONE | `0accd689` |
| §3.2 `TemporaryEffectKind` enum replaces dual string allow-lists | DONE | `0f5142c1` |
| §3.2 dead `TemporaryEffect.creation_order` field deleted | DONE | `6a30595c` |
| §3.3 `Prohibition` enum replaces `SmallVec<[String;4]>` | DONE | `188401e4` |
| §4.4 `GateResult` → typed `GateOutcome` (no prose-string control flow) | DONE | `7e221a82` |
| §4.2 `ChoiceRoute::Raw` deleted; typed `PositionChange` / `PayOptionalCost`; `PositionChangeSource` enum replaces parsed `Option<String>` payload | DONE | `7e221a82`, `afdd0b94` |
| §6.6 `execute_gain_ability` card-text `+N` digit parse deleted | DONE | `d6de42e2` |
| §6.2 duplicate `AbilityId::new` encoding deleted | DONE | `cb627471` |
| §6.8 `target_player_index` fails closed on unknown master | DONE | `cb627471` |
| §3.4 `SuppressAbilityTrigger` pretend executor → declarative marker | DONE | `e0aef57a` |
| §1.4 `ActionType::Custom` | CLOSED BY CORPUS GATE | `corpus_decode_coverage_test.rs` pins 0 `Custom` effects in `abilities.json` |
| §4.3 unified sequential step inheritance into one `StepPatch` | DONE | `bec102e9` |
| §6.5 flat VM / ISA proof ground retired | DONE | `b220b069` |
| §1.3 silent decode fallbacks deleted; decoder is total (`None` → `Err`) | DONE | `dda0f115` |
| §1.2 generated `decode_effect_field` writes through `&mut AbilityEffect` / `&mut CompoundBranch` / `&mut EffectFilterLocals` (5 args instead of 30 locals) | DONE | `b42b0941` |
| §2.4 `Condition::Unsupported` fails closed before any flag/gate | DONE | `dda0f115` |
| §3.1 dispatch is a pure routing table; card-specific branch moved beside executors | DONE | `8990a250` |
| §4.7 typed `OfferSignature` replaces formatted string signature | DONE | `33801762` |
| §6.7 condition decomposition: largest file 2172 → 889 lines; `describe.rs`, `count_eval.rs`, `location_predicates.rs`, `movement/{filter,baton}.rs`, `state/temporal.rs`, `comparison/superlative.rs`, `card_count/zone.rs`, `routes.rs` | DONE | `1a5e6507`, `8ac0f5ef`, `6bbc8ab2`, `17635d78`, `b67148ad`, `034cbb59`, `ee523f21`, `6fd01457` |
| §6.1 single `card_owner_seat` lookup; no more stage-only ownership guesses | DONE | `33801762` |
| §2.1 flag-encoded condition semantics scoped to defining variant + named evaluators | DONE | `33801762` |
| §4.5 `pre_gated_pass` → explicit `pre_gated` verdict; global verdict-buffer index snapshots and `AbilityLogItem::Condition.children` deleted | DONE | `db0ee88e`, `71d13987` |
| §5.1 ONE `effective_activation_cost` evaluator shared by offer, affordability, validation and payment | DONE | `11068dab` |
| §2.5 watch-event subscription stamped by parser (`parser_watch.py`); delete Rust/C 11-rule heuristic classifiers | DONE | `169a398a` |
| §6.3 total `AbilityEffect::filter()` accessor; all 32 `*_any()` getters and macros deleted; ~190 call sites migrated | DONE | `b50b32fa`, `71d13987` |
| §5.3 constant derivation: one `ConstantAccum`, saturated `i16` (every constant/success-zone `i16` accumulator uses `saturating_add`, incl. score bonuses, all-heart/colour-split hearts, success-zone blade/heart/score maps and pending-heart restore), under-card phase named, `set_blade_count` on the real `ModifierEntry.set` channel, one `ModifierEntry::apply_to` layering definition, typed `Modifier::Add`/`Set` + `StatChannel` commit vocabulary with one `clear_set` expiry (all production stat writes routed through `apply_stat_modifier`); constant `gained_effect` actions the pass does not model log a warn instead of vanishing silently; movement/reveal tracking, constant-cost derivation and the accumulation pass split out of `modifiers.rs` (3658 → 1414 lines) | PARTIAL — typed `Add`/`Set` vocabulary is the single production commit path and every accumulation is saturated; full "derive over active constant abilities" unification (folding the separate cost-modifier / success-zone / yell-source passes into the one entry loop) still open | `c6f140fd`, `9c6123c0`, `cf0973dd`, `4450d432`, `3d81bee8`, `f986b798`, `52a63d86`, `c6043078`, `b7bcc309`, saturated-accumulator + unhandled-gained warn pass (this change) |
| §5.2 per-unit: parser-emitted `per_unit_mode` (`parser_per_unit.py` → typed `PerUnitMode`); the gain/constant/draw chains dispatch on the stamped mode instead of re-deriving precedence; `StepPatch` propagates the mode to sequential steps; corpus gate `per_unit_mode_wire_consistency_test.rs`; `resolve_per_unit` + `CountSource` + shared `stage_slot_matches` lower layer unchanged | DONE | `9ca5e117`-era E10 unification, `b8f3ddd3`, parser-per-unit-mode stamp + chain dispatch (this change) |
| §6.4 `GainResource` early-return cases extracted into named handlers and moved into `effects/resource/special_cases.rs`; `ResourceKind` typed; target resolution and canonical execution split into `effects/resource/targets.rs` and `apply.rs` (2059 → 830 lines) | PARTIAL — canonical path decomposed into 4 cohesive submodules; parser-shaped `GainResource` schema still open | `ae76c01f`, `5d362e33`, `b401a056` |
| §2.2 parser-emitted condition routes: `parser_routes.py` stamps `condition_route` at extraction (incl. the effect-root position overlay); typed `ConditionRoute` in `core/card/condition.rs`; `condition/routes.rs` is dispatch-only and fails closed on a missing/wrong-family route; corpus gate `condition_route_wire_consistency_test.rs` | DONE | `9ca5e117`, `63459a9d` (classifiers), parser-route stamp + dispatch-only router + hand-built-test migration (this change) |
| §4.1 scoped continuation typing: `FormationEntry.dest: Option<MemberArea>`, `KeepShuffleState` + `KeepShufflePhase`, `BothActivationBudget`, `LookedAtState`, `StageSelectState`, `ReplacementState`, `DeferredWork` (reprompt / repeat-actions / deferred-costs / energy-payment, one atomic owner), `StepMemos` (five memoised last-result fields + `clear_step_verdicts`), `FlowControl` (one-shot answer signals on `InFlight` with named mark/take transitions), `TriggerSnapshots`, `ChoiceContinuation` (route, payload, answer seat, prompt text, repeat budget on `AbilityQueueEntry` with one atomic clear / repeat / seat transition), `CostSettlement` (paid / waived / paid-index / optional-cost verdict / optional-moves-all-moved lifecycle on `AbilityQueueEntry` with one settlement owner), `clone_from_reset` field-coverage guard | PARTIAL — flat rule-specific fields collapsed into typed sub-states; full coroutine state machine still open | `eab3b3fe`, `44b3410e`, `c509533b`, `1ff75e9c`, `91fea55f`, `0dffca5e`, `48240cd7`, `5ac50e2b`, `3055e101`, `b6633abf`, `fe1d348b` |
| §4.6 mandatory prompts reject empty answers: `Choice::legacy_fail_open_skip()` deleted; `Choice::allow_skip()` is the single exhaustive verdict; `answer_choice` routes every option prompt through `select_option`; `TestGame::pass_or_answer` replaces the fail-open `pass()` step in walk helpers; ~35 test modules + `WRITING_TESTS.md` migrated | DONE | `071be277` |
| §1.1, §4.1 coroutine collapse, §5.3 full derive unification, §6.4 parser shapes | REMAINING | Parser/AST (§1) or deep rules unification; see notes below. §2.2 and §5.2 are DONE (parser-emitted `condition_route` / `per_unit_mode`; the C port's `rb_condition_types.h` / `score.c` still carry the concurrent C-side §2.2 work) |

**Why the remaining items were not touched in this pass:**

- §1.1 is downstream of the parser's flat `EffectFilter` / `ConditionCommon`
  bag. Making `AbilityEffect.kind` non-optional would allocate a ~2 KB filter
  for every effect (GBA IWRAM regression), so that cleanup must follow a real
  per-action AST. §1.2 was completed independently: the generated decoder now
  writes directly through the structs with 5 parameters, and §6.3 removed all
  `*_any()` getters via the total `filter()` accessor.
- §2.2 / §6.4 parser shapes require changing the wire schema and the C trace
  replayer; §5.3's uniform `Modifier` enum (`Add`/`Set`/`Override`) beyond the
  constant blade `set` channel and §4.1's coroutine continuation are cross-cutting
  programmes touching snapshots, display and LLcg bridge. §4.1's scoped typing
  is in place (typed formation destinations, `KeepShuffleState` /
  `BothActivationBudget`, `LookedAtState`, `StageSelectState`,
  `ReplacementState`, `DeferredWork`, `StepMemos` and `FlowControl` on `AbilityResolver`,
  plus `TriggerSnapshots`, `ChoiceContinuation` (route, conditional payload,
  answer seat, prompt text, repeat budget) and `CostSettlement` (paid / waived /
  paid-index / optional verdict / optional-moves flag) on `AbilityQueueEntry`,
  and an exhaustive `clone_from_reset` coverage guard),
  while the full coroutine collapse still requires the typed schema. §6.7's
  file decomposition is complete (every condition module now under 1100 lines,
  largest 889). §2.2 and §5.2 are DONE: the parser stamps `condition_route`
  (`parser_routes.py`) and `per_unit_mode` (`parser_per_unit.py`); the runtime
  routers/chains only dispatch on the stamped typed enums (`ConditionRoute`,
  `PerUnitMode`), with corpus gates `condition_route_wire_consistency_test.rs`
  and `per_unit_mode_wire_consistency_test.rs` plus parser tests
  `tests/test_parser_stamps.py`. §6.4's parser-shaped `GainResource` schema and
  §5.3's full "derive over active constant abilities" unification remain open.
- §4.6 (mandatory prompts rejecting empty answers) is DONE (`071be277`):
  `Choice::legacy_fail_open_skip()` is deleted, `Choice::allow_skip()` is the
  single exhaustive verdict, and `resume_with_choice` rejects an empty answer
  to `SelectHeartColor` / `SelectHeartType` / `SelectAutoAbility` /
  `SelectLiveSuccess`. `answer_choice` dispatches every option-prompt variant
  through `select_option`, `drain_auto_ability_choices` and
  `drain_choices_strict` answer `SelectAutoAbility` with `select_option(0)`,
  and `TestGame::pass_or_answer()` reproduces the old fail-open `pass()` step
  for walk loops (pass, or answer one pending prompt the way the empty answer
  used to resolve); `advance_to_phase` answers a pending prompt before
  stepping. All ~35 affected test modules and `WRITING_TESTS.md` examples were
  migrated; the C trace replayer half (`RB_CR_SKIP` in
  `engine_c_wip/tools/trace_replay.c`, queue index 0 in `choice_emit.c`) stays
  outside Rust-only scope and is behaviour-compatible because the replayer's
  default-0 answer is the same option the Rust callers now send explicitly.

Canonical Display strings of all newly typed enums (`TemporaryEffectKind`,
`Prohibition`, `GateOutcome`, `ChoiceRoute`) were preserved so the C trace
replayer and UI logs stay byte-compatible while the Rust types become total.

---

## 1. Data model: the everything-bag schema

### 1.1 `EffectFilter` + `ConditionCommon` are god-structs with no type discipline — **severe**
`core/card/effect.rs:361-615`, `core/card/condition.rs:541-753`, `core/card/condition.rs:761-986`

- `EffectFilter` has ~130 `Option<...>` fields (`blade_limit_from_energy_under`, `blade_limit_from_cost_member`, `blade_limit_from_activating_member`, `heart_colors_from_discarded_cards`, `counted_by`, `same_name_from_success_zone`, `paid_cost_this_turn`, `baton_discount_bonus`, ...). `ConditionCommon` has ~100 more. `Condition` has 22 variants, most of which are literally `{ common: Box<ConditionCommon> }` with zero extra data (`Group`, `Resource`, `ScoreThreshold`, `PositionCond`, `OpponentChoice`, `OpponentLiveSuccess`, `NoExcessHeart`, `AlwaysTrue`, `AllRevealedMatchHeartColor`, `StageMembersShareHeartColour`, `Unsupported`).
- The comments openly admit this is a dumping ground: *"A flag on `ConditionCommon` rather than a `Location` variant because the counted set is the stage and the qualifier is a property of each card in it"* (`condition.rs:740-744`), *"Appended LAST for wire-order safety"* (`condition.rs:750`, `effect.rs:669-671`).
- `AbilityEffect` (`effect.rs:621-674`) carries 20 fields plus `kind: Option<Arc<EffectFilter>>` and `#[serde(flatten)] compound`; `kind` is `#[serde(skip)]` and has to be **re-populated recursively from JSON** by an oracle-only path (`ability/vm.rs:1492-1594`).
- **Why it's stupid:** there is no invariant saying a `DrawCard` effect can't carry `blade_limit_from_cost_member`, or that a `Group` condition must know what it's grouping. Every executor must defensively ignore 120 irrelevant fields, and adding one clause to one card grows the struct that every decode and clone touches.
- **What it should be:** a typed, closed AST — one struct per action/condition family with only the fields that family can legally have, versions/tags for the wire format, no `flatten`, no `#[serde(skip)]` that needs a separate rehydration pass.

### 1.2 The "bytecode" is JSON with string keys, decoded by a 30-argument generated function — **severe**
`ability/vm.rs:1366-1487`, `ability/effect_decoder_gen.rs:12-45`, `ability/condition_decoder_gen.rs`

- `decode_ability_effect_direct` declares 30 local `&mut` variables and passes all of them plus `&mut ek` to `decode_effect_field` (which explicitly allows `clippy::too_many_arguments` and `clippy::vec_box`). `EffectFilterLocals` has **~166 fields (~2 KB)**; it had to be `Box`-ed because constructing it on the stack overflowed GBA IWRAM and zero-filled the BIOS vector table (`vm.rs:1399-1408`).
- The wire format stores literal JSON key strings (`"blade_limit_from_activating_member"`, etc.), so the "compiled bytecode" is basically a compressed JSON object with a tag byte.
- **Why it's stupid:** every new clause requires regenerating three layers (Python parser → generated decoder → local variables → struct literal), and a mismatch silently drops a clause on the floor. The GBA stack explosion is a direct consequence of the flat bag.
- **What it should be:** numbered, typed fields in a real binary schema (or just structured per-action records), so decode is a direct struct read with no 30-arg dispatch.

### 1.3 Silent decode fallbacks are policed by process-global atomics — **medium**
`ability/vm.rs:80-130`

- `static DECODE_FALLBACKS: AtomicUsize` + `static DECODE_FALLBACK_ABILITIES: [AtomicUsize; 4096]` count every place the decoder silently substitutes a default; a corpus test pins the total at 0. Unknown keywords are dropped with `note_decode_fallback` (`vm.rs:1653-1673`); unknown action strings log an error and leave `ActionType::Custom` (`effect_decoder_gen.rs:40-48`).
- **Why it's stupid:** global mutable counters are a tripwire around a decoder that should be total by construction. It's monitoring for a class of bug that a typed schema eliminates.

### 1.4 `ActionType::Custom` guesses semantics from unrelated fields, then no-ops — **severe**
`ability/effects/dispatch.rs:4-6`, `ability/effects/dispatch.rs:264-320`

- 2 of 936 abilities parse to no known action. `execute_custom` tries: (1) `placement_order == AnyOrder` → rewrite into `MoveCards` from `looked_at` to `deck_top`; (2) `duration.is_some()` → treat as `execute_gain_ability`, falling back to the raw card text as `ability_text`; (3) otherwise `log::error!("Unhandled custom action (parser gap) ...")` and `return Ok(())`.
- **Why it's stupid:** a whole printed clause silently does nothing and reports success. Rule (1) infers "reorder the deck" from a placement-order enum + missing source/destination; rule (2) infers "grant an ability" from a duration field. Neither is a rule, both are guesses at what the parser meant.
- **What it should be:** parser fails the build on an unrecognised action; no runtime `Custom` executor at all.

---

## 2. Condition evaluation: shape-sniffing and tree mutation

### 2.1 `evaluate_condition` has pre-dispatch flag checks that bypass the `Condition` variant — **severe**
`ability/condition/mod.rs:487-553`, `ability/condition/mod.rs:629-656`

- Before the `match condition`, four `if` blocks short-circuit on `ConditionCommon` flags (`no_heart_color_from_choice`, `changed_hearts_from_recolour`, `all_moved_heart_colors_included`, `aggregate == "total" && heart_colors.is_some() && location != stage`) — regardless of the variant. The comment at `:488-493` explicitly says `Condition::Unsupported` can still evaluate correctly because of these pre-dispatches.
- Phase gate (`:587`), `activation_position` gate (`:608-627`), compound early return (`:575-582`), and negation post-processing (`:659+`) wrap the match.
- **Why it's stupid:** the `Condition` enum is supposedly the typed AST, but half the semantics live in cross-cutting boolean flags checked before dispatch. The type system is decorative.
- **What it should be:** these are distinct condition variants with their own evaluators; `Unsupported` fails closed immediately.

### 2.2 Routing by field-presence combinations, with polarity that changes per route — **severe**
`ability/condition/mod.rs:272-387`

- `route_comparison_condition` picks among 5 evaluators by checking `values.is_some() && operator.is_none()`, `position.is_some() && count.is_none() && position_compare.is_none() && comparison_target.is_none()`, `comparison_type == "cost" && ... && all == true`, etc.
- `route_location_condition` is worse: `card_property == NoBladeHeart && !moved_source` goes to one evaluator; `count.is_some() || moved_source` goes to another; `distinct && locations` to a third. The comment (`:331-348`) explains that `negation` means **property polarity** on one path and **double negation** on another, and that missing the `moved_source` check made a card unconditionally false.
- `route_state_condition` splits on `from_state`/`to_state`/`energy_state`.
- **Why it's stupid:** the *same* parsed field (`count`, `negation`, `source`) has different meanings depending on which of four shape predicates fires first. Every bug fix narrows one predicate and risks breaking the other routes — exactly what the comments document card-by-card.
- **What it should be:** the parser emits distinct condition types with explicit semantics; the engine matches on the type, not on the presence of sibling keys.

### 2.3 Condition trees are deep-cloned and rewritten at gate time to inject effect fields — **severe**
`ability/resolver.rs:591-779`, `core/card/effect.rs:165-193`, `ability/condition/mod.rs:608-627`, `ability/resolver.rs:840-866`

- `can_activate_effect` clones `Condition` to patch `position` / `activation_position` from the `AbilityEffect` into it, and recursively merges `group_names` into nodes that "need" it. To avoid paying 10–30 allocations per resolution, three *mirror predicates* (`condition_needs_position_overlay`, `condition_needs_overlay`, `condition_node_needs_group_merge`) must perfectly reproduce the exact conditions under which the mutation would write anything. The same overlay is also precomputed in `Ability::activation_overlay_condition` (`core/card/effect.rs:165-193`), and there is a fourth standalone `act_pos.split(',')` position check when `condition` is `None` (`resolver.rs:840-866`) duplicated with `condition/mod.rs:608-627`.
- **Why it's stupid:** a condition shouldn't need to be mutated to know its own context. The mirror predicates are a guaranteed drift bug; if one forgets a field, evaluation silently uses the unpatched condition. This exists because `ConditionContext` doesn't receive the executing effect's position/group context.
- **What it should be:** pass `&AbilityEffect` (or an explicit `ActivationContext` with position and group names) into `ConditionContext` and read it during evaluation. Zero clones, zero overlay caches, zero mirror predicates.

### 2.4 `Condition::Unsupported` still participates in evaluation — **medium**
`ability/condition/mod.rs:488-493`, `ability/condition/mod.rs:656`

- Dispatch falls through to `Condition::Unsupported { .. } => false` (fail closed), but only *after* four flag checks and two gates have run.
- **Why it's stupid:** a known-bad node should abort at decode, not be evaluated with a maybe-meaningful result.

### 2.5 Watch-event subscription is re-derived from 11 structural heuristics — **medium**
`core/card/watch.rs:217-307`

- `classify_watch` takes an `Ability`, inspects `triggers == "自動"`, then runs 11 numbered field-shape tests (`te_type == "zone_change"`, `cond.get_locations().is_some_and(|l| l.len() >= 2)`, `cond.get_source() == Some("preceding_moved")`, ...) to build a `WatchMask`, then a 12-branch priority `if/else` to pick the single `WatchEvent` used for subscription.
- **Why it's stupid:** the parser already knew which event the Japanese text described; the engine re-guesses it from incidental field combinations (e.g. "two locations ⇒ zone change"), and priority order decides what wins when multiple bits are set.

---

## 3. Effect dispatch, temporary effects, and the string-bag state

### 3.1 `execute_effect` is a 68-arm match with no-op semantic markers and card-specific branches — **medium**
`ability/effects/dispatch.rs:62-261`

- `ReplacementAppearWait`, `CountAsMultiple`, `RepeatProcedure`, `CompoundAction`, `OpponentAction`, `ActionBy`, `SequentialCost`, `ChoiceCondition`, `EnergyCondition` all dispatch to `Ok(())` — their actual meaning is implemented in some other pass (constant scan, compound expander, cost handler, `turn/phases.rs`), so `ActionType` is carrying side-channel tags.
- `ActionType::ModifyRequiredHeartsGlobal` (`:202-228`) has an inline branch `if effect.timing_condition_any() == Some("opponent_live_start")` that parks the effect for the opponent's next live start, otherwise calls a different executor with a `count` derived from `all_any()`.
- **Why it's stupid:** the "dispatch table" is not a table of executors; it's a pile of heterogeneous behaviours plus markers, with at least one card-timing special case hardcoded in the switch.

### 3.2 Temporary-effect revert is a stringly dual-list that has *already drifted* — **severe**
`ability/util/duration.rs:29-90`, `core/game_state/abilities/effects.rs:103-341`

- `push_temporary_effect` takes `effect_type: &str` and checks `is_revertable_effect_type`, an allow-list of exact strings plus `starts_with("gain_blade")`, `gain_heart`, `gain_ability:`, `set_blade_type:`, `modify_score_`. A separate 240-line `revert_expired_effect` match implements the actual reverts. The doc comment explicitly warns: *"Registering a temporary effect outside this set means its modifiers will silently leak past expiry — a new kind must extend BOTH this list and the expiry match."*
- **It has already drifted:** `revert_expired_effect` has a `"grant_blade_heart"` arm (`effects.rs:134-147`), but `grant_blade_heart` is **not** in `is_revertable_effect_type`, so every registration warns that its modifiers will leak even though a revert exists. Unknown kinds hit `_ => log::warn!("... were NOT reverted")`.
- `gain_ability` uses `&format!("gain_ability:{}", ability_text)` — the entire printed card text is the effect-type key (`ability/effects/ability_ops.rs:953-960`).
- `creation_order: 0` is hardcoded for every entry (`duration.rs:85`) even though `TemporaryEffect` declares the field.
- **Why it's stupid:** expiry correctness depends on two hand-maintained string lists staying in sync, with runtime `log::warn` as the only guard. Effect identity is a formatted natural-language sentence.
- **What it should be:** an enum `TemporaryEffectKind` with a single exhaustive `revert(&self, gs)` method; registration and revert are the same type, so a new kind cannot compile without a revert.

### 3.3 `prohibition_effects` is a `SmallVec<[String; 4]>` queried by substring — **severe**
`core/game_state/mod.rs:216-217`, `core/game_state/tracking.rs:177-179`, `core/game_state/abilities/mod.rs:1075-1083`, `ability/choice/target.rs:190-194`, `ability/effects/restriction.rs:52-54`

- Game rules are pushed as strings like `"restriction:cannot_place:..."`, `"chosen_required_hearts:{}"`, `"selected_heart_color:{color}"`, `"activation_cost_increase..."`.
- `is_action_prohibited(action)` is literally `self.prohibition_effects.iter().any(|e| e.contains(action))` — an unanchored substring match over rule strings. `zone_placement_prohibited` uses `starts_with("restriction:cannot_place:")`.
- **Why it's stupid:** a rule lookup can match the wrong restriction because one restriction's text happens to contain another's action word. Same list mixes zone restrictions, heart-color choices, cost changes, and delayed restrictions; expiry clears the whole list (`core/game_state/abilities/effects.rs:349`).
- **What it should be:** typed `Prohibition` variants in a `Vec<Prohibition>` with typed queries (`can_activate`, `can_place_in_zone`, `chosen_heart_color`).

### 3.4 `SuppressAbilityTrigger` executor does nothing — **medium**
`ability/effects/ability_ops.rs:795-816`

- The whole executor pushes a rule log and returns `Ok(())`; the real suppression is a fresh board scan in `trigger_live_start_abilities` (documented at `:780-794`). Note `AbilityEffect.suppressed_trigger` is decoded as a string and only used for logging.
- **Why it's stupid:** an `ActionType` that resolves to a log line pretends the effect was executed. The rule is a state-independent board property, so it shouldn't be an effect in the tree at all.

---

## 4. Paused abilities: god-structs, string routes, and duplicated accounting

### 4.1 `AbilityResolver` and `AbilityQueueEntry` are continuation god-structs — **severe**
`ability/resolver.rs:52-88`, `ability/resolver.rs:376-390`, `ability/queue.rs:81-180`, `ability/queue.rs:185-199`

> **Status (PARTIAL, `eab3b3fe`–`0dffca5e`):** the 6 public groups are now
> documented with lifetimes, `EffectOwner` / `ResolverSession` are named
> sub-structs, and the flat rule-specific scratch fields have been collapsed
> into typed machines: `FormationEntry.dest: Option<MemberArea>`,
> `KeepShuffleState` + `KeepShufflePhase`, `BothActivationBudget`,
> `LookedAtState`, `StageSelectState`, and `TriggerSnapshots` plus
> `ChoiceContinuation` (route, payload, answer seat, prompt text, repeat budget)
> and `CostSettlement` (paid / waived / paid-index / optional verdict /
> optional-moves flag) on `AbilityQueueEntry`, plus `FlowControl` on `InFlight`.
> `clone_from_reset` has an exhaustive struct-literal
> coverage guard. The full coroutine/state-machine collapse of the remaining
> `AwaitingChoice` / `Carried` / `AbilityQueueEntry` fields still awaits the
> typed schema (§1.1). The paragraphs below are the original critique.

- `AbilityResolver` has 6 public groups (`owner`, `session`, `in_flight`, `awaiting`, `selection`, `carried`) containing ~50 fields. Its own doc admits: *"They were accumulated one `pub` field at a time, which is why 'which effect is in flight?' had no single answer"* (`:68-72`). `EffectOwner` alone has three `Option<AbilityEffect>` fields because answer-time code had to guess which effect a choice belonged to.
- `Carried` holds rule-specific scratch flags: `last_move_moved_any`, `both_activation_pending_self`/`both_activation_spent` (a printed one-member activation split across two halves, `:363-372`), `looked_at_taken`, `looked_at_taken_series`, `keep_shuffle_phase: u8`, `keep_shuffle_count`, `keep_shuffle_snapshots`, `looked_at_deck_position`.
- `AbilityQueueEntry` has 28 fields including snapshots of four different movement/appearance buffers, `pending_actions: Vec<AbilityEffect>`, `condition_cache: SmallVec<[(Condition, bool); 2]>`, and `resolver: Option<Box<AbilityResolver>>` (~1.9 KB). `clone_from_reset` manually re-copies every field — one field added without updating it silently drops state on journal restore.
- **Why it's stupid:** a paused ability is a coroutine whose continuation has been flattened into named fields on two long-lived structs. Every new card clause adds another flag that must be saved, restored, cleared at the right phase, and hash-considered for loop detection (`core/game_state/abilities/loop_detect.rs:200` hashes `prohibition_effects.len()`).
- **What it should be:** an explicit per-ability continuation state machine (or generator/coroutine) with one `Pending` value carrying the current step and its typed context; no cross-step memos on a shared resolver.

### 4.2 Choice routing is half-typed, half-formatted strings — **severe**
`ability/types.rs:55-77`, `ability/choice/target.rs:65-230`, `ability/queue.rs:101-104`, `ability/choice/position.rs:39-215`, `ability/effects/position.rs:154-540`

- `ChoiceRoute` has 5 enum variants + `Raw(String)`. `Raw` strings are constructed with `format!` (e.g. `"position_change:opponent:{}"`, `"position_change:self"`), parsed with `starts_with("position_change")` (`choice/target.rs:154`), `s.contains(":select")` (`choice/position.rs:78`), and `raw.starts_with("position_change:opponent:")` (`ability/queue.rs:721`).
- Falling through that, `handle_target_selection` parses `target` with `SelectTargetKind::from_str(target)` into ~15 more variants; e.g. `ChooseRequiredHearts` writes `"chosen_required_hearts:{}"` into `prohibition_effects` (`choice/target.rs:190-194`), `SelfOrOpponent` matches Japanese literals `"自分"` / `"相手"` (`:222-226`).
- **Why it's stupid:** the answer path is a second parser that must agree with the executor that created the prompt. A typo in a `format!` string silently sends the answer to the wrong handler or to `_ => {}`.
- **What it should be:** `ChoiceRoute` is a single enum carrying typed payloads (`PositionChange { target, card_no }`), with an exhaustive match on answer.

### 4.3 Sequential steps are cloned and patched at runtime to inherit parent fields — **severe**
`ability/compound/sequential.rs:118-260`, `ability/effects/mod.rs:146-178`

- `prepare_sequential_action` deep-clones a child `AbilityEffect` (~1.7 KB, 4 allocations) to strip `condition` (already gated) and inherit `per_unit`, `per_unit_count`, `per_unit_type`, `self_target`, `card_names`, `distinct` from the parent effect, but only for a whitelist of 7 action types (`DrawCard | GainResource | ModifyScore | ModifyRequiredHearts | GainAbility | SetBladeCount | LookAt`) and only when `i > 0` for `self_target` with a `card_type` exception.
- `sequential_step_needs_patch` (`:142-208`) exists solely to avoid that clone when nothing would change, and its doc says *"Mirrors the guards inside the function exactly"* — two copies of a 60-line inheritance rule that must stay in sync.
- **Why it's stupid:** field inheritance is a runtime deep-copy pass because the parser didn't resolve scope when building the tree. The whitelist of "which actions support per_unit" is duplicated across the engine (also in `ability/util/per_unit.rs`, `ability/effects/resource.rs`, etc.).
- **What it should be:** parser resolves inherited fields into each step once at compile time; executor just runs the step.

### 4.4 `GateResult` strings drive error-vs-success control flow; use-limit accounting is duplicated — **severe**
`ability/gates.rs:15-30`, `ability/gates.rs:82-100`, `ability/gates.rs:249-312`, `ability/resolver.rs:1585-1592`, `ability/resolver.rs:1632-1645`, `ability/resolver.rs:1448-1474`, `ability/resolver.rs:1503-1676`

- `GateResult::Stop { reason: String, result_type: String }` is compared by string equality: `result_type == "skipped"` turns a gate failure into `Ok(())` for `Auto` triggers (`resolver.rs:1585-1591`); `reason == "optional cost not paid"` turns another gate failure into `Ok(())` (`resolver.rs:1632-1645`).
- Use-limit recording is implemented twice with different rules: `record_use_limit` in `gates.rs` (`Early`/`Pending`/`Final` phases, checking `choice_target == Some("conditional_optional")` and `target == "position|destination"` with `is_optional_effect`), and inline in `run_ability_effect` (`resolver.rs:1448-1474`) with its own `skip_use_limit` computation. `resolve_ability` calls `record_use_limit` three times, `handle_pending_choice` calls it again, and `run_ability_effect` does its own thing. `use_limit_gate` calls `gs.ability_uses_used` twice (`:91-92`).
- **Why it's stupid:** the question "did this ability consume its once-per-turn use?" has three answer sites with subtly different conditions, and gate outcomes are classified by English prose strings.
- **What it should be:** a typed `GateOutcome` enum (`Continue`, `Skip { reason: SkipReason }`, `Fail { reason }`) and one `record_use_limit` called at a single, well-defined point in the ability lifecycle.

### 4.5 `pre_gated_pass` + global log-buffer snapshots are load-bearing for control flow — **medium**
`ability/effects/mod.rs:197-210`, `ability/resolver.rs:150-154`, `ability/resolver.rs:709-718`, `ability/resolver.rs:767-775`, `ability/gates.rs:270-283`

- `record_use_limit(Early)` evaluates `can_activate_effect` and returns `Some(true)`; `resolve_ability` sets `session.pre_gated_pass = true`, which makes `gate_effect_activation` and `run_ability_effect` skip re-evaluation (assuming state didn't change). Around each pre-check, the code snapshots `crate::ability::log::buffer_len()` and `drain_verdicts_since(snapshot)` to avoid duplicate verdicts in a **process-global** log buffer.
- **Why it's stupid:** correctness of the verdict log depends on global buffer offsets across nested evaluations, and skipping a condition gate depends on a boolean claiming "nothing changed since the last evaluation" while cost payment and other effects have run in between.
- **What it should be:** evaluate the condition once, pass the verdict down as a value; verdicts belong to the evaluation result, not a global ring buffer trimmed by index.

### 4.6 Mandatory prompts accept empty answers with a warning — **medium**
`turn/actions/mod.rs:870-903`

> **Status (DONE, `071be277`):** `Choice::allow_skip()` is the single
> exhaustive verdict on empty answers; the four mandatory variants
> (`SelectHeartColor`, `SelectHeartType`, `SelectAutoAbility`,
> `SelectLiveSuccess`) reject empty answers in `resume_with_choice`, and
> `Choice::legacy_fail_open_skip()` is deleted. All callers/tests that sent
> the legacy empty/default-0 answer were migrated to explicit answers
> (`select_option(0)`), with `TestGame::pass_or_answer()` preserving the old
> fail-open `pass()` step where a walk loop relied on it. Historical critique
> below.

- `Choice` variants `SelectHeartColor`, `SelectHeartType`, `SelectAutoAbility`, `SelectLiveSuccess` have no `allow_skip` field, so the code treats them as skippable (`_ => true`). Failing closed was attempted and *"broke 121 tests — the empty-answer/default-0 handling is load-bearing legacy"*, so the fix was `log::warn!` and continue.
- **Why it's stupid:** a rule gate that cannot reject illegal input isn't enforcing the rule; 121 tests are quietly relying on default-0 answers to mandatory questions.
- **What it should be:** make those choices explicitly typed (mandatory vs optional) and fix the callers/tests that send empty answers.

### 4.7 Offer deduplication uses a formatted string signature — **low**
`ability/resolver.rs:39-50`, `ability/resolver.rs:319-323`

> **Status: DONE (`33801762`)** — `OfferSignature` is now a typed struct with a
> typed key; `choice_offer_sig` no longer exists. Historical critique below.

- `choice_offer_sig` writes `skip={};[0]label[1]label...` into a `String`, stored in `Carried.last_offered_sig` to detect re-presented offers. Fine as a workaround, but it means log dedup depends on display labels rather than choice identity.

---

## 5. Costs, counts, and constant modifiers

### 5.1 Cost reduction walks the *effect* tree to mutate the *cost* tree — **severe**
`ability/resolver.rs:1687-1841`, `ability/resolver.rs:1710-1718`

- `adjusted_cost_after_modify` first checks `cost_reduction_per_group` (a flag hoisted onto `pay_energy` by the parser), then falls back to `util::find_modify_cost(ability.effect)` — searching the **effect** tree for a `modify_cost` sub-action to retroactively adjust the **cost** before paying it. The comment (`:1693-1705`) explains the parser drops the duplicate `modify_cost` step because leaving it would apply the reduction twice, and that *three routes* must agree (`effective_activation_cost`, offer's `final_cost`, and charging).
- `apply_per_unit_cost_reduction` has a special arm for `per_unit_type` in `{"success_live_card_zone", "success_live_zone", "live_card_zone", "live_zone"}` that hardcodes `cost.action == MoveCards` and fails closed if there's no queue entry (`:1798-1840`), with the exact arithmetic duplicated in the generation-side effective-cost evaluator (`:1768-1769`).
- **Why it's stupid:** a cost modifier is modelled as an executable effect that *also* has to be interpreted declaratively before payment. The bridge between "printed cost" and "effective cost" is three separate implementations.
- **What it should be:** one `effective_cost(ability, gs)` function used by offer generation, affordability, and payment; `modify_cost` is either a declaration or an executor, never both.

### 5.2 "Per unit" has four slightly different definitions pinned by a fallback chain — **severe**
`ability/util/per_unit.rs:194-269`

- `CountSource` has 12 variants (`UnitGate`, `WaivedZero`, `HeartColors`, `ZoneTally`, `ZoneScoreSum`, `RawZoneCount`, `MemberWithEnergyUnder`, `MovedBatchFiltered { pool, fallback }`, `RawLen`, `MovedNonEmpty`, `LastDiscardScalar`, `LastDrawPositive`). `resolve_per_unit` takes a `precedence: &[CountSource]` and a `terminal: u8` — *"the pin that differs per legacy fn: tally/calc = 1, score/dynamic = 0"*. Four legacy wrappers each pin a different precedence + terminal, and each variant carries caveats like *"host-drop=TRUE for the -1 sentinel"*, *"host-drop FALSE, distinct ignored, clamp u8::MAX"*, *"group filter here only, state_filter ignored"*.
- **Why it's stupid:** "N per X" is one concept in the card game, but the engine has four incompatible implementations preserved behind an archeological fallback chain. Whether a `-1` sentinel or `distinct` is honoured depends on which caller asked.
- **What it should be:** one canonical per-unit count with explicit parameters (what's counted, host inclusion, distinctness, cap), and parser-emitted arguments instead of four legacy entry points.

### 5.3 `recalculate_constants` is a 3,649-line, 12-phase re-derivation with a "fifth source" — **severe**
`core/game_state/modifiers.rs:1738-2010`, `core/game_state/modifiers.rs:2158-2368`, `core/game_state/modifiers.rs:1231-1243`

> **Status (PARTIAL, `c6f140fd`, `9c6123c0`, `cf0973dd`):** one `ConstantAccum`
> crosses the derive/commit boundary instead of 12 positional collections,
> accumulation is saturated `i16`, the under-card blade pass is named and timed,
> and constant `set_blade_count` now commits to the real `ModifierEntry.set`
> channel (`constant_blade_set_bonuses` → `set_blade_modifier`, expiry via
> `clear_blade_set_modifier`) rather than faking an additive delta. All
> production stat writes now go through `GameModifiers::apply_stat_modifier`
> with the typed `Modifier::Add`/`Set` + `StatChannel` vocabulary (`c6043078`),
> and the accumulation methods have been split out into
> `core/game_state/modifiers/accumulate.rs` (`b7bcc309`). The uniform derivation
> over active constant abilities and full phase unification remain open. The
> paragraphs below are the original critique.

- `modifiers.rs` is 3,649 lines; `recalculate_constants` runs twice per action and rebuilds ~12 accumulators plus UI-only `DisplaySources`, then `commit_recalculated_constants` takes ten collections by value and moves them into `mods`, then collects hand effects, then cost modifiers, then success-zone constants, then yell sources, then delayed gains.
- `grant_under_card_constant_blades` (`:2310-2318`) is documented as *"the FIFTH 常時 source and it lives here, outside every other phase timer — it walks `stage.under_cards` directly and is in no zone collection. Four earlier attempts to gate this pass missed it."*
- `accumulate_set_blade_count_constant` (`:1236-1242`) admits *"Modelled as the additive delta (N - printed blade) through the same exp_blade commit diff... A true ModifierEntry.set would need its own commit diff; with no other set-blade source on a member the totals agree"* — a known approximation relying on a corpus assumption.
- `accumulate_gain_resource_constant` (`:1987`) has `.max(1).max(1)` (duplicate typo) and `i16::try_from(n).unwrap()` (`:1974`) that can panic on a layer that was just converted to `i16` everywhere to avoid panics (`:1746-1752`). Blade accumulation uses plain `+=` on `i16` (`:1815`, `:1856`, `:1867`) with no saturation.
- Constant gained abilities are stored as **text strings** in `constant_gained_abilities` / `gained_abilities` and expired by removing the text (`:2254-2294`), even though `gained_card_abilities` also holds structured `Arc<Ability>` objects.
- **Why it's stupid:** instead of "for each active constant ability, apply its modifier", the engine has a hand-rolled incremental rebuild with per-source passes, scratch-buffer ping-pong, UI-only gates, and approximations justified by corpus surveys. Every new constant clause has to find its place in one of five ad-hoc passes.
- **What it should be:** one uniform "effective modifiers" derivation over the set of active constant abilities (which can be incrementally cached later), with a `Modifier` enum (`Add`, `Set`, `Override`) so `set_blade_count` is not faked as an additive delta.

---

## 6. Assorted bad calls in generic code

| # | Location | What's wrong |
|---|---|---|
| 6.1 | `ability/resolver.rs:1866-1886`, `core/game_state/modifiers.rs:1830-1834`, `:1924` | Card ownership is guessed by scanning `player1.stage.stage`, `live_card_zone`, `hand` and assuming "else player2". Any card in waitroom, under-member, deck, removed/limbo, or a revealed pool is misattributed; `player_prefix` then falls back to the active player. |
| 6.2 | `ability/queue.rs:44-55` | `AbilityId::new` formats `"{card_no}_{idx}_{trigger_type}"` while `from_parts` formats `"{card_no}_{idx}_{trigger:?}"` — two string encodings for the same identity. |
| 6.3 | `core/card/effect.rs` (32 `*_any()` methods) | Every field on the filter has a hand-written `*_any()` accessor with inconsistent return types (`Option<&T>` vs `Option<T>` vs `Option<&str>`), because `kind` is an `Option<Arc<EffectFilter>>` that may be absent. Every executor starts with 15–25 `*_any()` calls to rehydrate a typed problem. |
| 6.4 | `ability/effects/resource.rs` (2,389 lines) | One `ActionType` (`GainResource`) has ~8 early-return special-case handlers (`handle_distinct_discarded_heart_colors`, `gain_heart_colors_from_selected_card`, `gain_heart_all_type`, `execute_gain_surplus_heart`, `try_apply_self_target_gain`, ...) before the main executor; `ResourceKind::from_str` normalises EN/JA strings at runtime (`:1187-1191`). |
| 6.5 | `ability/flat_vm.rs:1-12` + `ability/flat_bytecode_gen.rs` | A whole second VM/ISA proof ground lives beside the AST interpreter, with a `Fallback` sentinel to route back to it. Not wrong as an experiment, but while both exist there is no single implementation of "what does an ability do". |
| 6.6 | `ability/effects/ability_ops.rs:867-878` | `execute_gain_ability` falls back to splitting the **printed card text** on `'+'` / `'＋'` and taking leading ASCII digits to recover a `+N` score value when `gained_effect` has no structured value. |
| 6.7 | `ability/condition/card_count.rs` (2,172 lines), `ability/condition/location.rs` (1,549), `ability/condition/movement.rs` (1,602), `ability/condition/comparison.rs` (1,110) | Condition evaluation is split across ~10 large files with overlapping `get_count_for_condition` / `resolve_moved_cards_source` / `CardFilter` logic; correctness depends on which route (§2.2) called which tally. |
| 6.8 | `ability/util/cost.rs:505-517` | `target_player_index` maps `("self", Some(master))` to a seat via `Seat::from_label(master) == Some(Seat::P2)` — an unrecognised master string silently takes the "not P2" branch (seat 0 for self, 1 for opponent), preserving legacy behaviour. |

---

## Ranked cleanup order (biggest win first)

1. **Fix the schema** (§1.1–1.2): typed per-action/per-condition AST, real binary wire format, delete `Custom`/`Unsupported` runtime fallbacks. This is a parser + wire regeneration job, but it collapses most of §2, §3 and §4.
2. **Pass execution context into `ConditionContext`** (§2.3): delete condition-tree cloning, the three mirror overlay predicates, and `activation_overlay`. Highest benefit/effort ratio in the current tree.
3. **Replace `prohibition_effects` and `effect_type` strings with enums** (§3.2, §3.3): makes expiry and restriction checks total by construction; fixes the already-drifted `grant_blade_heart` allow-list.
4. **Type `ChoiceRoute` and `GateResult`** (§4.2, §4.4): removes stringly control flow and stops `Ok(())` from masking unhandled answers.
5. **Unify cost/per-unit/constant derivation** (§5.1–5.3): one `effective_cost`, one `per_unit_count`, one `recalculate_constants` over active constant abilities with a `Modifier` enum.
6. **Collapse `AbilityResolver` + `AbilityQueueEntry` continuation state** (§4.1) once the routes and flags above are typed — otherwise the refactor just moves the god-struct around.
7. **Delete `execute_gain_ability`'s text parsing and `SuppressAbilityTrigger`'s no-op** (§3.4, §6.6) — DONE; mandatory prompts reject empty answers (§4.6) — DONE (`071be277`).

**Rule of thumb while reading this code:** whenever a comment says *"mirrors ... exactly"*, *"appended LAST for wire-order safety"*, *"extend BOTH lists"*, *"four earlier attempts missed it"*, or *"failing closed broke N tests"*, you are looking at accidental complexity that should be a type, not a convention.
