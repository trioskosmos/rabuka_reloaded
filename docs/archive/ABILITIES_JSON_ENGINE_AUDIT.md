# abilities.json ↔ Rust engine audit

Status: **actioned** (see the checklist at the bottom). This file records what the
wire format looked like and what was changed. Regenerate the corpus with
`py -3 ability_extraction/extract_card_abilities.py` from `cards/` after any
parser change.

## How the artifact reaches the engine

`cards/abilities.json` is **not** serde-deserialized at runtime. `cards/compile_abilities.py`
packs each `unique_abilities[i]` entry into a tagged binary tree (interned
strings, variant byte per object) and writes:

- `cards/build/abilities.bin.z` (~31 KB compressed, ~100 KB raw)
- `cards/build/abilities_strings.bin` (~733 KB)
- `engine/src/ability/abilities_gen.rs` (offsets + string table)
- `engine/src/ability/effect_decoder_gen.rs` / `condition_decoder_gen.rs`

`engine/src/ability/vm.rs` decodes the blob straight into `Ability` /
`AbilityEffect` / `Condition` by dispatching on the **key string**. The JSON
schema is therefore the engine ABI: a key the decoder does not recognise is
silently skipped, and no gameplay test can see it.

The `json_path_test` deep-compare oracle (`populate_from_json` /
`normalize_cost_keys`) is **not** the gate. Rust gameplay tests are.

## Findings (baseline: 996 unique abilities, 237 distinct keys)

### 1. Keys written by the parser but not read by the decoder

| key | count | location | disposition |
|---|---|---|---|
| `event_type` | 12 | `trigger_event` | redundant alias of the event's own `type`; pruned by the parser |
| `baton_touch` | 2 | `trigger_event` | real signal is `baton_touch_trigger` / `min_baton_touch_count` on the condition; pruned |
| `position` | 1 | `trigger_event` | never decoded; pruned |
| `appearance_source` | 7 | `trigger_event` | never decoded; pruned |
| `count` | 2 | `trigger_event` | a trigger event has `min_count`, not `count`; pruned |
| `temporal`, `turn_number` | 1 each | `trigger_event` | never decoded; pruned |
| `costs` | 34 | cost sub-effects | rewritten to `actions` by the compiler; only the JSON used the legacy name |
| `card_count` | 996 | ability root | derivable from `cards.len()`; now excluded by `SKIP_KEYS` in `compile_abilities.py` |

The runtime effect decoder logs `unknown effect field`; the condition decoder
records a fallback; `read_trigger_event_value` and `decode_ability` skip
silently. There was **no build-time check that every JSON key is a known wire
key** — the compiler only reported unknown *action / condition / cost-type
values*. The extraction pipeline now runs `_validate_wire_keys` after decoder
generation: it derives the recognised sets from the generated decoders and from
`vm.rs::decode_ability` / `read_trigger_event_value`, walks every ability and
exits non-zero on an unrecognised key. It is a post-generation check, not a
compiler check, because the key sets live in Rust.

### 2. Two encodings of the same thing

- `trigger_event` sub-object on 137 conditions duplicated parent fields:
  `location` 28, `destination` 18, `source` 17, `phase` 9, `position` 8,
  `phase_target` 7, plus `from_state`, `to_state`. The engine read the parent
  first and fell back to the sub-object (e.g. `condition/mod.rs`
  `get_phase().or_else(|| te.phase)`). Identical copies are now dropped, and
  event keys the decoder never reads are pruned (table above).
- Cost nodes carried both `source` and `zone` in **185** nodes; costs used
  `type`/`costs` where effects use `action`/`actions`, requiring the compiler's
  alias rewrite pass.
- `count` and `value` co-occurred on 38 nodes and were **not** the same number
  (`modify_cost count=17 value=2`, `count=3 value=10`,
  `modify_required_hearts count=3 value=2`). `count` was overloaded per action.

### 3. Parser→engine boundary leaks

Raw Japanese in enum-like wire fields: `per_unit_type` mixed JP counters (`枚`,
`人`, `つ`) with engine names (`discard`, `card`, `live_card_zone`, …); likewise
`unit`, `blade_type`, and one `location: "ステージ"` outlier next to 305
`"stage"`. These are now canonical English on the wire:
`人→member`, `枚→under_member|card` (resolved against the sibling
`card_type`), `つ→paid_energy`, `紫ブレード→purple`, `青ブレード→blue`,
`ステージ→stage`.

Japanese that intentionally remains, because it is content rather than schema:

- marketing text: `text`, `full_text`, `triggerless_text`, `parenthetical`;
- printed trigger words matched against the card's `triggers` string:
  `triggers`, `target_trigger`, `trigger_filter`, `ability_filter_triggers`;
- synthetic ability text: `ability_gain`, `ability_gain_trigger`;
- card/group/character names: `characters`, `group_names`,
  `exclude_characters`, `exclude_group_names`, `identities`;
- player-facing choice labels: `question`, `choice_options`, `answers`.

### 4. Dead weight in the engine model

`EffectFilter` declared **166** fields; **19** were never emitted:
`target_from_selection`, `replaces_event`, `choice_based`, `repeat_limit`,
`custom_type`, `effect_type`, `timing`, `treat_as`, `is_reveal`,
`resource_on_select`, `replace_all`, `option`, `restricted_destination`,
`heart_selection`, `original_cost`, `resource_icon_count`, `ref_offset`, `id`,
`opponent_action`.

~1,400 emitted booleans were always `true`; several string fields were
single-valued constants (`aggregate='total'` ×75, `placement_order='any_order'`
×38, `trigger_type='each_time'` ×14, `scope='both'` ×13, `phase_target='self'`
×12, `quoted_type='character'` ×11, `relative_to='activating'` ×5,
`sign='negative'`).

## Changes

Checklist (all verified with the full `cargo test --test run_all` suite):

- [x] **Wire-key whitelist** in the extraction pipeline, after decoder
      generation: `_validate_wire_keys` derives the recognised sets from the
      generated decoders and the hand-written `vm.rs` decoders and fails the
      build on any unrecognised ability / effect / condition / trigger-event key.
- [x] **`card_count` and analysis metadata** stop entering the gameplay blob
      (`SKIP_KEYS`); the compiler consumes only the ability tree.
- [x] **Costs use the effect shape** (`action` / `source` / `actions`) at parse
      time. The compiler's `COST_TYPE_TO_ACTION` rewrite is retained only as a
      defensive fallback for hand-edited JSON; `normalize_cost_keys` survives
      only on the JSON-oracle test path.
- [x] **Enums normalised**: no Japanese in enum-like fields. Japanese that
      remains is content (text, names, printed trigger words, choice labels);
      see the allowlist above.
- [x] **`source`/`zone` duplication retired.** `count` vs `value`: `count` is
      **not** redundant — it is the payload only where the action defines it
      that way (`modify_cost`, `modify_required_hearts_global`, cost discounts),
      so it stays.
- [x] **`trigger_event` has one owner**; duplicated parent fields removed.
- [x] **Dead `EffectFilter` fields** pruned.

## Regeneration

```powershell
cd cards
py -3 ability_extraction/extract_card_abilities.py   # abilities.json + decoders + blob
cd ..\engine
cargo test --test run_all
```
