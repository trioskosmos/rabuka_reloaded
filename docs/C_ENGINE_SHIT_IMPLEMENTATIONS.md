# C engine: remaining shit implementations

**Scope:** `engine_c_wip/src/` and `engine_c_wip/include/`, measured on the tree
at HEAD `9a71bf16` (after R1–R11 of `C_PORT_MASTER_PLAN.md` §3 are Done).
Generated decoders/tables are cited as evidence of the schema that produces
them, not as hand-written code. For the Rust oracle's own remaining critique,
see `RUST_ENGINE_SHIT_IMPLEMENTATIONS.md`; for sequencing and acceptance see
`C_PORT_MASTER_PLAN.md` and `ENGINE_COMPLEXITY_REMAINING.md`.

Every count below is reproducible from `engine_c_wip`:

```bash
grep -ro 'strcmp(' src | wc -l                 # 879
grep -ro 'strcmp(' include | wc -l             # 7
grep -ro '\[RB_MAX_ZONE\]' src include | wc -l # 243
grep -ro 'fprintf(stderr' src | wc -l          # 339
find src -name '*.c' -print0 | xargs -0 wc -l | tail -1  # 102,747
```

## TL;DR — what is still ugly

The R1–R11 queue deleted the worst duplicates, global string bags, dead caps on
`GameState`, and made parser-stamped enums (`ConditionRoute`, `PerUnitMode`,
`EnergyPlaceShape`, `Ability.keywords`) the dispatch path for the clauses that
had precedence chains. What remains is not one big hack but five recurring
patterns:

1. **Runtime state living outside `GameState`** — a pointer-keyed side table
   (`rules.c`) plus file-scope scratch globals in `engine.c`, `phase.c`,
   `alloc.c`, `log.c`.
2. **Stringly control flow at the leaves** — 879 `strcmp(` calls in `src/`,
   concentrated in dynamic-count, condition, state, cost and draw executors.
3. **Fixed-capacity stack scratch** — 243 `[RB_MAX_ZONE]` sites even though
   `GameState`'s corpus-measured caps are gone.
4. **Dead legacy structures and stale comments** — `RbFullChoice` and its
   helpers have zero callers; three comments refer to a deleted function.
5. **Hygiene debt** — 51 compiler warnings on a clean `make -j6 all`, and six
   hand-written TUs still ≥3,000 lines.

---

## 1. Pointer-keyed `GameState` side table — **severe**

`src/ability/effects/rules.c:95-150` (`rb_rules_fallback`, `rb_rules_head`,
`rb_rules_state`, `rb_rules_forget`)

```c
static RB_REMOTE RbRulesState rb_rules_fallback;
static RbRulesState *rb_rules_head = NULL;

static RbRulesState *rb_rules_state(GameState *g)
{
    if (!g) return &rb_rules_fallback;
    for (RbRulesState *s = rb_rules_head; s; s = s->next)
        if (s->owner == (const GameState *)g) return s;
    ...
}
```

`RbRulesState` carries rule-specific continuation state (`choice_repeats_remaining`,
`replacement_index`, `replacement_source`, ...) in a heap node keyed by the
**address of `GameState`**, with a static fallback node for `NULL` and a manual
`rb_rules_forget(g)` called from the reset path. `rb_rules_state()` is called
from 21 sites in `rules.c` (`476`, `490`, `502`, `585`, `616`, `624`, `665`,
`684`, `694`, `702`, `712`, `726`, `744`, `770`, `784`, `796`, `806`, `815`, ...).

**Why it's stupid:** a `GameState` value does not own its own rules state, so
copying/tearing down a game requires remembering to call `rb_rules_forget`, and
a stale pointer can silently attach a live game to another game's side node.
This is exactly the pointer-keyed side-table pattern the port otherwise retired.

**What it should be:** `RbRulesState` embedded in `GameState` (or an owned
member of `GameState` freed by `rb_game_destroy`), with `rb_rules_state(g)`
returning `&g->rules` — no global list, no owner pointer comparison, no forget
hook. Size cost is small relative to the 19,320 B `GameState`.

## 2. File-scope mutable scratch and relays — **high**

| Location | What it is | Why it is debt |
|---|---|---|
| `src/engine.c:818` `static RbExplicitPlay s_explicit` | Global one-slot relay for "explicit play" arguments between `rb_play_member_ex` / `rb_play_double_baton_ex` and the generic play handler (`833-852`) | Arguments to a call are smuggled through process-global mutable state; concurrent/re-entrant calls clobber each other. |
| `src/turn/phase.c:2188` `static RbGeneratedArea rb_action_areas[RB_MAX_HAND * RB_STAGE_SIZE][RB_STAGE_SIZE]` | Static scratch matrix for generated play actions | Fixed capacity and shared across calls instead of owned by the action generator. |
| `src/core/alloc.c:285-286` `static char s_extra_val_buf[16][24]`, `s_extra_val_i` | 16-slot ring of formatted ints returned as `const char *` by `extra_format()` | Caller holds a pointer into a rotating global buffer; a 17th format in one expression overwrites the 1st. |
| `src/ability/log.c:46` `static RbAbilityLogItem g_log_buf[RB_LOG_BUF_MAX]` | Global ability log ring | Shared across all `GameState`s; reset discipline lives outside the game object. |
| `src/ability/vm.c:1432` `static uint8_t g_decode_fallback_abilities[...]` | Diagnostic tripwire recording which abilities hit silent decode fallbacks | Monitoring for a class of bug a total decoder eliminates; mirrors Rust's `DECODE_FALLBACK_ABILITIES`. |

**Deliberate, not debt:** `src/core/data.c:74-196` (`s_copy_alias`, `s_str_cache`,
`s_rec_cache`, `s_bc_cache`) and `src/core/card.c:239-289` (`g_pair_index_heap`,
`g_card_ab_first`, `g_ab_flags`) are process-lifetime caches keyed by the static
card database, explicitly shaped for CD-i/Amiga ROM execution (`gen_data_cdi.c`
is live). They are documented caches, not accidental relays.

## 3. Stringly control flow still in the executors — **high**

879 `strcmp(` calls remain in `src/` (plus 7 in `include/`), down from 1,194
before the R-series but far from "strings at presentation boundaries only".
Representative runtime dispatch chains:

- `src/ability/dynamic_count.c:132-347`: ~19-arm `else if (!strcmp(reference_text, ...))`
  chain (`selected_card_score`, `selected_member_max_heart`, `previous_moved_cards`,
  `previous_draw`, `revealed_cards`, `unit_count`, `energy_difference`, ...,
  `energy_cards_under_this_member`), then `count_type` / `calculation` / `on_p1`
  string gates at `:366`, `:372`, `:424`.
- `src/ability/condition/state_compound.c:33-43` phase/temporal string ladder
  (`"main"`, `"main_phase"`, `"active"`, `"live"`, `"live_end"`, `"during_live"`,
  `"this_live"`, `"before_live"`, `"first_turn"`, `"this_turn"`), `:137-142`
  `"not_moved"`/`"has_moved"` aliases, `:737-785` ability/zone filter ladder
  (`"has_ability"`, `"no_ability"`, `"no_ability_type"`, `"has_member"`,
  `"has_energy"`, `"has_hand"`, `"has_live_card"`, `"has_blade_heart"`).
- `src/ability/effects/state.c:2049-2107`: `op` chain (`"set_from_reference"`,
  `"set"`, `"subtract"`, `"add"`); `"permanent"` duration string checked at
  `:1250`, `:1313`, `:1561`, `:1681`, `:2088`, `:2110`, `:2538`; destination
  position strings at `:2175-2178`; `"this_member"` at `:2222`.
- `src/ability/cost.c:865-873` source-zone string ladder, `:1108-1139` action
  strings (`"change_state"`, `"move_cards"`, `"pay_energy"`), `:242-244`
  distinct-mode strings.
- `src/ability/effects/draw.c:37-54`, `:262-265`, `:821-823`: repeated
  success/stage/energy zone spellings (`"success"`, `"success_zone"`,
  `"success_live_zone"`, `"success_live_card_zone"`, `"staged"`, `"main_deck"`).
- `src/ability/effects/misc.c:41` strcmp sites, `src/ability/util.c:42`,
  `src/core/game_state_abilities.c:42`, `src/turn/triggers.c:27`.

`src/ability/describe.c` (49) and `src/web_server.c` (20) are presentation
boundaries — those strings are legitimate. The rest are runtime semantics that
should be parser-stamped enums with sorted lookup or direct `RbCoreZone` /
`rb_compare_op` dispatch. Note that `RbCoreZone` and the sorted descriptor
tables already exist; many of these chains predate them and were never migrated.

## 4. Fixed-capacity stack scratch — **medium**

`GameState`'s corpus-measured fixed arrays are retired (R10), but **243**
`[RB_MAX_ZONE]` sites remain in `src/` and `include/`:

- `src/ability/choice/choice_internal.h:54-55`: `indices[RB_MAX_ZONE]` and
  `filtered_indices[RB_MAX_ZONE]` embedded in a choice scratch struct.
- `src/ability/choice/choice_discard.c:299,510,538,622,645,716,719,781,820,853`
  and `choice_reveal.c:123,146,234,252,323,426,480,481,568,602`: stack arrays
  sized to the old 128-card zone ceiling.
- `src/ability/choice/choice_payment.c:432,472,473,481,511`,
  `choice_resume.c:799,801,926,1107,1164`, `choice_position.c:29,64`.
- `include/rabuka.h:2925-2927`: `keep_shuffle_under_snapshot[2][RB_MAX_HAND]`,
  `keep_shuffle_under_selected[RB_MAX_HAND]`.
- `include/rabuka.h:2007-2029`: dead `RbFullChoice` fixed arrays (see §5).

True rules bounds (stage 3, live 3, deck 60, energy 12) are not debt; these
128/60-element scratch arrays are, because they silently truncate on overflow
and several already produce `-Wstringop-truncation` / `-Wformat-truncation`
warnings.

## 5. Dead `RbFullChoice` cluster and stale comments — **medium**

`include/rabuka.h:1993-2024` defines `RbFullChoiceKind`, `RbFullChoiceU8Vec`,
`RbFullChoiceStringVec`, and `RbFullChoice` (fixed `strings[RB_MAX_CC_STRINGS][64]`,
`filtered_indices[RB_MAX_ZONE]`, `card_indices[RB_MAX_CC_CARDS]`, `group[32]`,
`target_player_id[16]`, ...). **Zero callers** construct or read a
`RbFullChoice` anywhere in `src/` or `tests/`. Its only satellites are also
dead:

- `rb_desc_apply_bilingual(RbFullChoice *, ...)` — defined twice in
  `src/ability/describe.c:240` (compiled-out `RB_FEAT_DESC_TEXT=0` arm) and
  `:2018` (text-enabled arm), declared at `include/rabuka_internal.h:562`,
  called from nowhere.
- `rb_full_choice_set_description` / `rb_full_choice_set_bilingual` —
  `src/ability/types.c:223-232`, declared `include/rabuka_internal.h:503-504`,
  called only by the dead `rb_desc_apply_bilingual`.

Stale comments around this dead cluster actively mislead:

- `rb_full_choice_to_header()` is cited in `src/ability/choice_renderer.c:1954`,
  `src/ability/describe.c:2007` and `src/core/game_state_queries.c:362`
  (`types.c:515-541`) — **no such function exists** in the tree.
- `src/ability/describe.c:200-215` claims "nothing in engine_c_wip calls any
  `rb_desc_*` entry point yet (no consumer anywhere under `src/` or `tests/`)"
  and cites `rabuka.h:937-939` / `:1114`. Both claims are false now:
  `console_shell.c:301`, `match_runner.c:706,1067`, `cost.c:3077` and
  `test_describe_golden.c:151-283` call `rb_desc_*` directly.

Deleting the struct, its three helpers, and fixing those three comments is a
self-contained cleanup with no behavioural risk.

## 6. Mega-files and oversized headers — **medium**

R3 split the eight original mega-files, but stopped at a ≤3,354-line ceiling:

| File | Lines |
|---|---:|
| `include/rabuka.h` | 4,088 |
| `src/ability/cost.c` | 3,355 |
| `src/ability/effects/misc.c` | 3,177 |
| `src/core/game_state_abilities.c` | 3,083 |
| `src/ability/effects/move.c` | 2,998 |
| `src/ability/condition.c` | 2,879 |
| `src/turn/live.c` | 2,814 |
| `src/ability/describe.c` | 2,172 |

`include/rabuka.h` is still 214 KB (R2 moved 336 src-only prototypes to
`rabuka_internal.h`, but public struct definitions and comments keep it large).
`src/ability/describe.c` is a presentation-layer module with 49 presentation
`strcmp` calls; it is cohesive but has no split equivalent to Rust's
`describe.rs` decomposition.

## 7. Compiler warnings on a clean build — **medium**

`make -j6 all` emits **51 warnings** (measured on the R9 tree):

| Warning | Count | Example |
|---|---:|---|
| `-Wstringop-truncation` | 22 | fixed `char[]` description/group buffers in `strncpy` paths |
| `-Wnonnull` | 6 | `src/ability/effects/misc.c:777` `strcmp(rbe_per_unit_source_str(e), ...)` with a possibly-NULL argument |
| `-Wmisleading-indentation` | 5 | `src/ability/condition/comparison.c:227,229,232,332` |
| `-Wformat-truncation=` | 4 | `src/ability/choice/choice_misc.c:34` `snprintf(num, sizeof num, "%d", chosen_number)` (8-byte buffer) |
| `-Waddress` | 4 | — |
| `-Wunused-variable` | 3 | `src/ability/condition/location.c:59`, `state_compound.c:190,192` |
| `-Wrestrict` | 3 | — |
| `-Wdiscarded-qualifiers` | 2 | `src/engine.c:1729` passing `const RbAbilityQueue *` to `rb_use_count` |
| `-Wunused-but-set-variable` / `-Wmaybe-uninitialized` | 2 | — |

None of these are currently causing a known parity failure, but `-Wnonnull`
and `-Wstringop-truncation` are exactly the classes that hide silent corruption
on unusual card text.

## 8. Redundant generated blobs and thin wrappers — **low**

- The same ability corpus is compiled into `src/bytecode_data.c` (591 KB),
  `src/core/generated/bytecode_blob.c` (313 KB), `src/core/generated/gen_data.c`
  (236 KB) and `src/core/generated/gen_rom_strings.h` (148 KB). This is
  deliberate platform packaging (ROM vs host vs CD-i), not a single duplicate,
  but it makes every extraction a ~1.3 MB generated diff.
- Thin pass-through wrappers remain: `execute_place_energy_under_member_non_optional`
  in `src/ability/cost.c:826` and `h_place_energy_under_member` in
  `src/ability/effects/misc.c:3117` both just forward to the shared impl with a
  `force_non_optional` flag. Low value to remove; listed for completeness.

---

## What is NOT shit code (do not re-propose)

- `RbZone` (8-value movement-side projection in `rabuka.h`) is a deliberate
  narrowing of `RbCoreZone` with load-bearing conversion edges pinned by
  `test_audit_zones.c` and `test_position_and_source.c`.
- CD-i / Amiga caches in `src/core/data.c` and `src/core/card.c`, and live
  `gen_data_cdi.c`, are platform-required; do not delete.
- The `RbEffectArena` ownership classes and delta `SYNC` import are the
  load-bearing lifetime/parity mechanisms; do not restore `detached_trees`,
  `SYNC` queue-import-for-PASS hacks, pointer-keyed side tables, per-card
  branches, compact-profile caps, or restored deleted code.
- Rust-side critique and its remaining open items (§1.1 flat schema → typed
  AST, §4.1 coroutine collapse, §5.3 full constant-derive unification,
  §6.4 parser-shaped `GainResource`) live in
  `RUST_ENGINE_SHIT_IMPLEMENTATIONS.md`.
