# DESIGN AUDIT -- is the engine over-engineered?

> **ROLE (updated 2026-12-24):** complexity audit + J1–J4 judge verdicts (evidence).
> The refactor and ownership sequence adopted from the judge consensus (named
> `Option` enums -> single `Selection`/`pending_actions` -> shadow-latch deletion
> -> `look.c` ownership; NO tagged-union rewrite, KEEP extras bag with key constants)
> is folded into `docs/C_PORT_MASTER_PLAN.md` Part 3 (P3.2).

Written 2026-12-22 during the C-port parity push. It is a JUDGMENT document, not
a gate: every claim is tagged

  [M] measured this session (command output or code read at the cited line)
  [J] judgment from working inside both trees -- to be confirmed by a judge agent

The question it answers: the abilities are not simple, but are they MORE
complex than the game needs? Both trees are considered: the Rust engine is the
oracle, the C port (engine_c_wip) is the translation.

## 0. Scale, so the discussion is grounded

  [M] Rust engine sources: 159047 lines in 208 .rs files (engine/src).
  [M] C port sources:      92216 lines in 55 .c files (engine_c_wip/src).
  [M] Rust test corpus: 1360 .rs test files; C corpus: 216 suites.
  [M] 1142 unique parsed abilities over 1142 ability-bearing cards.
  [M] sizeof(GameState) in C: 1109464 bytes, embedding RbChoice 17 times
      (Makefile comment) and RbQueueEntry 16 times.
  [M] RB_MAX_CHILD = 64 (include/rabuka.h:89); AbilityEffect carries
      child[64] + options[64] (include/rabuka.h:103-105).

## 1. What is INHERENT (not over-engineering)

  [J] Card games with continuous modifiers, replacement effects, timing
  windows, durations ("until live end", "as long as"), priority ordering and
  costs that can pause mid-payment are genuinely hard. Evidence in this tree:
  the rules suites exist as their own corpus (rule_9_5_3, phase_machine_rules,
  live_success_rules, performance_phase_rules, restriction_mechanics,
  b8_live_timing, baton_touch, replacement paths) and each ports a rule
  section. QA rulings pinned in code: Q68 (cannot live), Q118 (all-or-nothing
  placement consequence), Q144 ("up to N" is an upper bound), Q167 (resolve as
  much as possible), Q184, Q233, Q255, Q275 (wait immunity), Q320, Q326.

  [J] The state machine is inherently stateful across PROMPTS: a cost can wait
  for an answer, an effect can pause mid-sequential, a watcher can fire from
  inside another ability's resolution. Rust models this with an owned
  resolver whose awaiting/in_flight/session/selection live on the queue entry
  (engine/src/ability/resolver.rs:162 InFlight; queue.rs:149 pending_actions).
  That model is not decorative; it is what makes the rules expressible.

## 2. ACCIDENTAL complexity catalogue

Each entry: claim, evidence, why it is accidental rather than inherent, and
what a better representation looks like.

### C1. Dual encodings of the same field  [M]

- CLAIM: an effect field can exist BOTH as a typed struct member and as an
  entry in the extra_k/extra_v string bag, and different readers disagree.
- EVIDENCE: an agent found `per_unit` read from the extras table only while
  the decoder also wrote the struct field (engine/src/ability/vm.rs:1178-1200);
  a later agent fixed "per_unit/distinct inheritance from the struct field"
  (compound/sequential.rs:163-175, :227-263). Another found `activation_position`
  decoded only in the condition decoder, not the effect decoder.
- WHY ACCIDENTAL: one fact, two homes. Any reader can pick the stale one.
- BETTER: one canonical home per field (the typed member), with the extras bag
  reserved for genuinely free-form text -- or generated accessors so no reader
  can bypass the typed field.

### C2. Parallel latches for one fact  [M]

- CLAIM: the optional-cost verdict is spread over several variables.
- EVIDENCE (C): `entry.optional_cost_result`, `queue.last_optional_cost_result`,
  `s_cost_choice_armed` and `s_cost_parked` (src/ability/cost.c),
  `entry.deferred_gate_consumed` (include/rabuka.h), `pending_deferred_costs`
  (include/rabuka.h:1429). Rust has ONE `entry.optional_cost_result:
  Option<bool>` (queue.rs:122) plus the owned pending list.
- WHY ACCIDENTAL: each variable was added to patch one case; they must now be
  kept consistent by hand at every site. This is the pattern that produced
  the bp7 double-move bug and the cost_progress conflict.
- BETTER: port the single Rust field and DELETE the shadows once the
  continuation is entry-owned.

### C3. Multiple selection stores  [M]

- CLAIM: the selected-card set exists in several partial copies.
- EVIDENCE: global `g->selected_cards` / `n_selected_cards`; per-entry
  `sel_cards[RB_ENTRY_SEL_CAP]` / `n_sel_cards` (include/rabuka.h:1167-1168)
  with `sel_owner` / `choice_entry` swapping in `rb_selection_enter`
  (ability_queue.c); `resolution_moved` / `n_resolution_moved`. Rust has one
  resolver-owned `Selection` (cards + count_at_save + changed_state_members +
  moved_cards).
- WHY ACCIDENTAL: four partial copies have to be synchronised; every
  continuation bug this session (bp7, zone_source, draw_flat's ancestors) was
  in this layer.
- BETTER: one RbSelection owned by the resolver, exactly Rust's shape.

### C4. Sentinel integers instead of Option  [M]

- CLAIM: absence and false are encoded in the same bits.
- EVIDENCE: `-1` = None, `-2` = no result (compound.c COND_OPT path), and the
  Q118 encoding: the first two-state design used 0 for Some(false), which is
  what memset produces -- 13 suites went red until the tri-state
  (0=None, 1=true, 2=false) was introduced (draw.c
  draw_blocked_by_incomplete_placement and PORT_STATUS).
- WHY ACCIDENTAL: Rust's Option<bool> cannot be mis-defaulted by zeroing.
- BETTER: a named enum (RB_OPT_UNSET / RB_OPT_TRUE / RB_OPT_FALSE) or an
  (int set, int value) pair, never a bare int whose 0 is meaningful.

### C5. Fat nodes  [M]

- CLAIM: one AbilityEffect struct carries every action's payload at once.
- EVIDENCE: child[64] + options[64] (include/rabuka.h:103-105), plus
  primary/alternative/look/select/followup/optional/conditional/gained
  pointers (all on the same node), plus typed fields for every action family.
  sizeof(GameState) 1109464 B, with RbChoice embedded 17 times.
- WHY ACCIDENTAL [J]: most fields are meaningless for any given action, so
  illegal states are representable and the decoder must fill a huge struct.
- BETTER: a tagged union with a per-action payload struct; shared header
  (action tag, children, condition) small. Blast radius: the VM decoder, the
  executor dispatch and every deeply cloned tree. Needs the parity corpus as
  the safety net.

## 3. Rust-side assessment

  [J] PRINCIPLED, keep: the resolver/awaiting/in_flight/session/selection
  design; Arc-shared effect nodes (vm.rs:1326, :1421); the owned pending-action
  list (queue.rs:149, :909-920); exhaustive enums for ActionType with a wire
  table (enums.rs:411-490).

  [J] PRUNE candidates:
  - Legacy text fallbacks: e.g. parsing "+N"/"＋N" out of the ability text when
    a structured gained_effect is absent (ability_ops.rs:865-885). Every such
    fallback is a second semantics that can disagree with the structured one.
  - The fat AbilityEffect node (C5).
  - Fields readable from two sources (C1).
  - Scattered resume state (C2/C3) -- the pending list should be the only
    continuation owner.

## 4. C-port-side assessment

  [J] The C inherits every Rust complexity AND adds manual emulation:
  - no ownership, so effect-tree lifetimes are conventions (keepalive slots,
    entry pending_actions, bounded leaks). This session's two crashes
    (draw_flat, yell) were both dangling effect trees.
  - sentinels instead of Option (C4), partial copies instead of one Selection
    (C3), shadows instead of one latch (C2).
  - string dispatch (strcmp on action names) where Rust has enums -- a typo is
    a silent no-op.

  [J] Priorities if the C is ever simplified, highest value per risk:
  1. one Selection owned by the resolver (closes the continuation class);
  2. delete the shadow latches after (1);
  3. named Option enums everywhere;
  4. tagged-union effects (biggest blast radius, do last).

## 5. Process (test drift)

  [M] 1279 of 1360 Rust test files are referenced by C tests (94.0%); 81 are
  not. 5 C citations point at Rust paths that no longer exist. 78 C test files
  name no Rust path (47 harness/audit/unit, 31 parity_*).
  [M] This session corrected several stale C tests against their Rust twins:
  a KNOWN GAP block that pinned the bug instead of the rule (bp7), a census
  assertion that was arithmetically impossible, an "insufficient energy"
  premise that contradicted card_count.rs, four fixtures missing the hand push,
  and a template-vs-instance identity bug.
  [J] Test drift is a process cost, not a language cost: hand-ported tests go
  stale silently. Generating the C conformance cases from the Rust tests (or
  at least mechanically checking case-name coverage) would remove the class.

## 6. Summary verdict

  [J] The RULES are as complex as the game actually is. The STATE
  REPRESENTATION is more complex than it needs to be -- in Rust at the margins
  (fat nodes, dual homes, legacy fallbacks) and in C substantially (manual
  ownership, sentinels, four selections, six latches). The C's extra burden is
  inherited design plus emulation overhead, not card-game complexity.

  Sequenced plan (the caution is part of the verdict): finish parity against
  the CURRENT structure first -- the parity corpus is the only thing that makes
  a later refactor safe -- then simplify in the order in section 4.

## 7. Questions for the judge agents

  J1 (Rust structure): are C1/C5 real on the Rust side, and how many fields of
     AbilityEffect are dead for any given action? Which prunings pay?
  J2 (C structure): are C2/C3/C4 fair; what is the minimal target design; what
     is the migration order and how does the parity corpus gate it?
  J3 (Process): is the test-drift claim measurable, and is generating C cases
     from Rust tests feasible or a trap?
  J4 (Devil's advocate): argue the current design is NOT over-engineered --
     what would the proposed simplifications cost (cache behaviour, decoder
     complexity, churn during a port)?

## 9. JUDGES' VERDICTS (independent agents, 2026-12-22)

Each judge was told to verify or refute, with evidence, and to say so when a
claim did not survive. Their full reports are in the session record; the
verdicts are:

### J2 (C structure) -- judge over the C port

  - C2 "parallel latches": PARTIAL. Real and hand-synchronised (the verdict
    lives in entry + queue fallback + cost.c static, written in lockstep), but
    the six named are NOT one fact: deferred_gate_consumed, pending_deferred_
    costs, optional_moves_all_moved and cost_paid_index have direct Rust twins
    with distinct meanings. The audit's "Rust has ONE optional_cost_result" is
    WRONG: queue.rs:122 (cited) is optional_moves_all_moved; optional_cost_
    result is :114, and Rust also has in_flight.deferred_conditional_gate
    (resolver.rs:176) and awaiting.deferred_costs (:208).
  - C3 "selection stores": PARTIAL, substance confirmed. At least SIX card-id
    stores (global, per-entry, resolver working copy, moved working,
    resolution_moved, those_cards) plus keep_shuffle/recently_moved -- the
    audit undercounted. resolution_moved is not a duplicate of selected_cards:
    Rust's Selection holds BOTH. The genuine duplication is the three copies
    of cards.
  - C4 "sentinels": CONFIRMED as a class, with two weak named examples
    (cost_paid_index is a cursor in Rust too; heart_multiplier = -1 is the SAFE
    form). The dangerous subset is precisely "memset produces a value that is
    also meaningful": the Q118 two-state default regressed 13 suites, and a
    zero-init optional_cost_result was read as Some(false).
  - Jaguar memory: CONFIRMED BINDING. sizeof(GameState) = 1109464 B is 53% of
    the Jaguar's 2 MB DRAM and 56% of its .bss ceiling (2 MB total; .bss limit
    1966080 B per PORT_STATUS). RbMods alone is 594640 B (53.6%), ~98.5% of it
    fixed per-card-id arrays. So the 1.1 MB is representational in origin but
    a real port requirement on that target.
  - Minimal target design proposed: one RbSelection (cards, moved,
    changed_state, area, count_at_save, keep_shuffle) + one RbResolver
    (selection, awaiting, in_flight) owned by RbQueueEntry, pending_actions as
    the only continuation list, and named RbOptBool enums.
  - Migration order: baseline -> named enums -> Selection consolidation ->
    continuation owner (then delete shadows) -> tagged union LAST; each step
    gated by a full sweep requiring "no new red AND no per-suite count worse",
    with the specific guarding suites named per step.

### J3 (process) -- judge over test drift

  - Drift measurable? CONFIRMED at file/citation level; NOT for semantic drift.
    Numbers STALE within a day: 1298/1360 referenced (not 1279), 10 dangling
    citations (6 genuine, 4 regex artifacts), 90 C files naming no Rust path,
    1076/1142 cards. Root cause: the Rust corpus is a MOVING TARGET -- 188
    uncommitted changes under engine/tests right now -- so C citations rot with
    zero C changes.
  - Generating C conformance from Rust tests: TRAP TODAY. The existing
    generator (tools/port_one.py) achieves 24-27% of functions and 5-10% of
    assertions, with 67-80% of emitted assertions as TODOs; it maps Rust
    game.id() to C test_id() (the shared template), reproducing the
    template-vs-instance class BY CONSTRUCTION; and Rust tests themselves are
    sometimes vacuous. Feasible only as a reviewed skeleton emitter with
    mutation-based admission.
  - Case-name cross-check: REJECTED as formulated -- 84.1% of C case names do
    not match any Rust fn name; only a FORWARD convention is viable.
  - Cheapest wins, ranked: (1) a check-corpus-drift target wired next to the
    existing check-suite-names gate with baseline ratchets; (2) normalize
    citations and drive dangling to 0; (3) require new C test files to name a
    Rust path; (4) forward naming convention; (5) adopt RB_TEST_ID_STRICT;
    (6) fix the census tool's mojibake console output (done same day).

### J4 (devil's advocate) -- argue the design is NOT over-engineered

  - C5 REFUTED as written for RUST: Rust's AbilityEffect has 19 fields, with
    action payload behind kind: Option<Arc<EffectFilter>> and compound:
    Option<Box<CompoundBranch>> (core/card/effect.rs:646-699). The fat node is
    the C's. The 1.1 MB GameState is 41.3% per-card modifier tables and 15%
    embedded choices/entries -- AbilityEffect is not embedded by value at all.
    A union decoder would ALSO need the flat staging struct because `action`
    is not the first wire key in 92% of effect objects. The tree's existing
    union design (Condition: 22 variants over a 69-field common) costs a
    2072-line generated decoder vs 605 for effects -- the price is already
    measured next door.
  - extra_k/extra_v bag: LOAD-BEARING (56 keys read, also written as an
    inheritance overlay). Keep; generate key constants instead.
  - C2/C3 examples ARGUE FOR the current design: three separate attempts to
    collapse the latches measured regressions (bp7 11->29 lines, 13 suites on
    the Q118 encoding).
  - Refactor-during-port risk: 498 references across 25 of 55 C files for the
    Selection concept (Rust: 318); with 16 red suites and 18% of abilities
    uncovered, a single-shot refactor landing cleanly is estimated well under
    15% [J].
  - VERDICT per simplification: tagged union -> NOT WORTH THE RISK; remove the
    extras bag -> NOT WORTH THE RISK; generated key constants -> WORTH IT;
    named Option enums -> WORTH IT (do FIRST: 75 bare tri-state sites, 0 named
    constants, one measured 13-suite regression); one owned Selection -> worth
    it AFTER parity; delete shadows before Selection -> MARGINAL; lazy compound
    Box -> WORTH IT (vm.rs:1426 always allocates while its comment claims the
    common case is free).

### Consensus across judges (J1 pending)

  Agreed: named Option enums first; Selection consolidation after parity;
  tagged union last or never; keep the extras bag but add key constants; the
  Jaguar memory budget makes C-side size reduction a port requirement, not
  tidiness. Disagreed/nuanced: whether C2 is a distinct defect from C3 (J2:
  it is a restatement of the ownership gap; the audit: a separate class).

### J1 (Rust structure) -- the last judge

  - C1 "dual encodings": PARTIAL, and the audit's evidence was WRONG about
    Rust. There is no extras table in the Rust engine at all (0 hits for
    extra_k/extra_v in engine/src, and none in history); vm.rs:1178-1200 is
    decode_ability, not per_unit. per_unit has one home: EffectFilter
    (core/card/effect.rs:429). What IS real is a narrower dual home:
    AbilityEffect vs EffectFilter, 7 fields written twice (vm.rs:1394-1400),
    with merged readers at effect.rs:1458/1597/1605/1614/1622 preferring one
    copy -- a LATENT hazard, no current disagreement found. The extras dual
    encoding is real only in the C port (rabuka.h:107-109, compound.c:345,
    core/data.c:477-482).
  - C5 "fat nodes": PARTIAL. Rust's AbilityEffect is 19 fields (~120 B); the
    165-field payload is EffectFilter behind Option<Arc> (~1.3 KB). Median
    effect node sets 7 of 184 possible keys -- "most fields dead per action"
    confirmed (>=94% of key occurrences are SHARED across actions, though).
    A tagged union was ALREADY TRIED and reverted in this tree
    (edae728e -> 87cbb811): by the time it was reverted every variant carried
    the identical filter box, because the payload is predominantly shared.
    Modeled saving 41-85% of filter size; churn 31 match sites + 163
    accessors + the generated decoder.
  - Text fallbacks: ability_ops.rs:865-885 CONFIRMED redundant (0 of 24
    corpus cases reach it); choice.rs:129 replaceable in scope; watch.rs:142
    REFUTED as redundant (6 of 10 objects have no structured marker).
  - Ranked prunings: (1) delete the +N fallback, (2) choice.rs:129 ->
    per_unit_any(), (3) delete never-read filter fields, (4) collapse the
    AbilityEffect/EffectFilter duplicate homes, (5) delete read-but-never-
    populated fields, (6) unused ActionType variants, (7) tagged union last.

### All four judges in

  The strongest converging result: NAMED OPTION ENUMS first (J2, J4), the
  selection/continuation ownership after parity (J2, J4), and the tagged union
  last or never (J1, J4 -- J1 adds that it was already attempted and reverted
  in the Rust tree, which settles it). The audit's Rust-side C1 evidence was
  corrected by J1; its C-side claims were largely confirmed by J2.

## 8. How the MAIN RULES were translated (recorded from the port work)

The rules are not a separate subsystem: they are the turn/live machinery plus
the ability layer, and the C mirrors the Rust module-for-module [M]:

  Rust (engine/src)                C (engine_c_wip/src)
  turn/phases.rs         2763  ->  turn/phase.c            2259
  turn/live/*            ~2000 ->  turn/live.c             2766
  trigger dispatch       ~1000 ->  turn/triggers.c         2108
  ability/resolver.rs    1818  ->  ability/resolver.c     1199
  ability/queue.rs       ~900  ->  ability/ability_queue.c 1928
  ability/choice/*       ~7000 ->  ability/choice.c        6920
  ability/condition/*    ~4000 ->  ability/condition.c     5032
  ability/cost/*         ~2600 ->  ability/cost.c          2923
  ability/compound/*     ~1000 ->  ability/compound.c
  core/game_state/*      ~9000 ->  core/game_state_{core,abilities}.c
  turn/actions/mod.rs    2466  ->  engine.c                2014

  Translation method [J]: keep the Rust function boundaries and names, keep the
  rule-section vocabulary in comments (Rule 9.5.3 ordering, 9.4 cost payment,
  9.6 activation, 9.10 replacement, 10.5 cleanup/refresh, the live resolution
  window), and cite the Rust file:line at every non-obvious decision. The C
  rules tests (rule_9_5_3, phase_machine_rules, live_success_rules,
  performance_phase_rules, restriction_mechanics, b8_live_timing, baton_touch,
  opponent_live_success_flow, replacement paths) are ports of the Rust rules
  tests and are ALL GREEN as of this audit [M].
  What did NOT map easily [M]: ownership across prompts. Rust's resolver owns
  the continuation; the C emulates it with keepalive slots and pending lists,
  and that layer produced both crashes fixed this session (draw_flat, yell).

  The scale check is section 0: 159047 Rust lines vs 92216 C lines -- but the
  C figure includes generated data tables (~8700 lines) and the test harness,
  and the Rust figure includes bots/ML/server code outside the port's scope, so
  it is not a like-for-like ratio. It is enough to say this is a six-figure
  rules codebase, not a toy.
