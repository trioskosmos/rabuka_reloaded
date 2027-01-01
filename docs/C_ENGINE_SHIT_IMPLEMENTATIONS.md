# C engine: remaining shit implementations

**Scope:** `engine_c_wip/src/` and `engine_c_wip/include/`, measured on the tree
at master `480c0c5e` plus the 2027-01-01 refactor commits (`985a8e45`).
Generated decoders/tables are cited as evidence of the schema that produces
them, not as hand-written code. For the Rust oracle's own remaining critique,
see `RUST_ENGINE_SHIT_IMPLEMENTATIONS.md`; for sequencing and acceptance see
`C_PORT_MASTER_PLAN.md` and `ENGINE_COMPLEXITY_REMAINING.md`.

Every count below is reproducible from `engine_c_wip` (`.c`/`.h` files only):

```bash
grep -ro 'strcmp(' src --include=*.c | wc -l          # 730
grep -ro 'strcmp(' include --include=*.h | wc -l      # 7
grep -ro '\[RB_MAX_ZONE\]' src include --include=*.c --include=*.h | wc -l  # 143
grep -ro 'fprintf(stderr' src --include=*.c | wc -l    # 342
find src -name '*.c' -print0 | xargs -0 wc -l | tail -1   # 104,042
make -j6 all 2>&1 | grep -c 'warning:'                 # 2
```

## TL;DR — what is still ugly

The big structural rot is gone: there is no pointer-keyed side table, no
`RbRulesState` global list, no `RbFullChoice` cluster, no `s_explicit` relay,
and the stringly dispatch chains in the dynamic-count / condition / state /
cost / draw executors now go through sorted `{wire, kind}` tables. What is
left is three narrower patterns:

1. **A few file-scope mutable scratch objects** that are shared process-wide
   instead of owned by `GameState` (mostly the ability-log ring).
2. **`strcmp(` at the leaves** — 730 in `src/`, concentrated in `describe.c`
   (legitimate presentation) and in a handful of runtime helpers.
3. **Fixed-capacity stack scratch** — 143 `[RB_MAX_ZONE]` sites even though
   `GameState`'s corpus-measured caps are gone.

---

## 1. Remaining file-scope mutable state — **medium**

| Location | What it is | Why it is debt |
|---|---|---|
| `src/ability/log.c:46` `static RbAbilityLogItem g_log_buf[RB_LOG_BUF_MAX]` (+ `g_log_n`, `g_log_dropped`) | Global ability log ring | Shared across all `GameState`s; reset discipline lives outside the game object. The entry points (`rb_log_push_verdict`, `rb_log_drain_verdicts`, …) do not receive a `GameState`, so moving it into the game needs a signature change at every call site. |

Cleared earlier and deliberately NOT debt: `src/core/data.c` (`s_copy_alias`,
`s_str_cache`, `s_rec_cache`, `s_bc_cache`) and `src/core/card.c`
(`g_pair_index_heap`, `g_card_ab_first`, `g_ab_flags`) are process-lifetime
caches keyed by the static card database, shaped for CD-i/Amiga ROM
execution (`gen_data_cdi.c` is live).

## 2. Stringly control flow still at the leaves — **medium**

730 `strcmp(` calls remain in `src/` (7 in `include/`). `describe.c` (49) and
`web_server.c` (20) are presentation boundaries — those strings are
legitimate. The runtime concentrations are:

- `src/ability/util.c` (48): zone-class ladders that duplicate the generated
  `rb_core_zone_from_str` / `rb_per_unit_zone_from_str` tables — in
  `rb_zone_remove_at_indices` (`"live"`, `"success"`, `"success_live_zone"`,
  `"success_live_card_zone"` compared by hand) and in `zone_cards_bag`'s
  namesake arm. The removal path also re-lists which bag a zone name maps to
  instead of reusing `zone_cards_bag` / `rb_remove_card_from_zone`.
- `src/core/game_state_abilities.c` (41), `src/ability/condition.c` (41),
  `src/ability/effects/misc.c` (40): per-ability filter spellings
  (`"has_ability"`, `"no_ability"`, `"has_member"`, …), boolean truthiness
  (`"true"`/`"1"`) and zone spellings re-compared at each leaf.
- `src/turn/triggers.c` (27), `src/ability/vm.c` (27),
  `src/ability/effects/move.c` (25), `src/core/card.c` (20),
  `src/ability/effects/score.c` (15), `src/ability/cost_reduction.c` (15).

The pattern is the same as the chains that were already converted: a closed
vocabulary spelled as strings should be decoded ONCE through a sorted
`{wire, kind}` table, not re-compared at every consumer.

## 3. Fixed-capacity stack scratch — **medium**

143 `[RB_MAX_ZONE]` sites remain in `src/` and `include/` (`.c`/`.h` only;
down from 243):

- `src/ability/choice/choice_discard.c`, `choice_reveal.c`,
  `choice_payment.c`, `choice_resume.c`, `choice_position.c`: stack arrays
  sized to the old 128-card zone ceiling.
- `src/ability/util.c` `rb_zone_remove_at_indices` (`sorted[RB_MAX_ZONE]`).
- `include/rabuka.h`: `keep_shuffle_under_snapshot[2][RB_MAX_HAND]`,
  `keep_shuffle_under_selected[RB_MAX_HAND]`.

True rules bounds (stage 3, live 3, deck 60, energy 12) are not debt; these
128/60-element scratch arrays are, because they silently truncate on overflow.

## 4. Mega-files and oversized headers — **medium**

| File | Lines |
|---|---:|
| `include/rabuka.h` | 4,157 |
| `src/ability/cost.c` | 3,464 |
| `src/core/game_state_abilities.c` | 3,196 |
| `src/ability/effects/misc.c` | 3,151 |
| `src/core/modifiers.c` | 3,103 |
| `src/ability/effects/move.c` | 3,099 |
| `src/ability/condition.c` | 3,025 |
| `src/ability/effects/state.c` | 2,903 |
| `src/ability/util.c` | 2,881 |
| `src/turn/live.c` | 2,860 |

`include/rabuka.h` is still ~215 KB; public struct definitions and comments
keep it large.

## 5. Compiler warnings on a clean build — **low**

`make -j6 all` emits **2 warnings** (down from 51):

- `src/ability/util.c` `-Wformat-truncation=` — a `%s` of up to 1023 bytes
  into a 64-byte buffer.
- `src/ability/effects/move.c` `-Wnonnull` — a possibly-NULL argument passed
  where non-NULL is expected.

## 6. Redundant generated blobs — **low**

The same ability corpus is compiled into `src/bytecode_data.c`,
`src/core/generated/bytecode_blob.c`, `src/core/generated/gen_data.c` and
`src/core/generated/gen_rom_strings.h`. This is deliberate platform
packaging (ROM vs host vs CD-i), not a single duplicate, but it makes every
extraction a ~1.3 MB generated diff.

---

## Cleared (kept as the record of what is already ONE authority)

| Mechanism | Authority | Cleared |
|---|---|---|
| Rules continuation state (`choice_repeats_remaining`, `replacement_index`, …) | `GameState.rules` (`RbRulesState` inline); `rb_rules_state(g)` → `&g->rules`, no global list, no `rb_rules_forget` hook | R-series |
| Explicit-play arguments | `GameState.explicit_play` (`RbExplicitPlay`) | R-series |
| Generated play-action scratch matrix, `extra_format` ring, decode-fallback tripwire | deleted | R-series |
| Effect duration semantics | `rb_duration_is_temporary` / `rb_effect_duration_kind` / `rb_parse_duration` (`src/ability/util.c`) — mirrors `util.rs::is_temporary_duration`. The `s_duration_kind` wire table in `state.c` and the inline `strcmp(d, "permanent")` copies in `misc.c`, `misc_formation.c`, `score.c`, `ability.c` are deleted | 2027-01-01 |
| Card hearts total (`Card::total_hearts`) | `rb_card_total_hearts` (`src/ability/effects/state.c`); the hand-rolled copies in `condition.c` and `util.c` are deleted | 2027-01-01 |
| Place a card in a named destination zone | `rb_place_card_in_zone` (`src/ability/util_zone.c`); the `draw_place_in_zone_g` copy in `draw.c` and `look_place_stage` in `look.c` are deleted | 2027-01-01 |
| Dynamic-count reference spellings, state/condition/zone/cost-op ladders | sorted `{wire, kind}` tables in `dynamic_count.c`, `state_compound.c`, `state.c`, `cost.c`, `draw.c` | R-series |
| `RbFullChoice` cluster and its satellites (`rb_desc_apply_bilingual`, `rb_full_choice_set_*`) | deleted | R-series |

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
