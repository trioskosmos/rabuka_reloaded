"""
Parser for ability extraction -- converts raw Japanese card ability text into
structured JSON consumed by the Rust engine and analysis tooling.

Architecture overview:
  cards.json (raw text, ../cards.json)
    → extract_card_abilities.py (splits by newline, extracts trigger icons;
        runs the clause linter, custom-action gate and validation gates;
        regenerates bytecode + decoders)
      → parser.py (this file, the kernel):
          parse_ability()  - phase gate, then cost/effect split
          1. parse_cost()      - cost before colon (：)   [cost_parser.py]
          2. parse_effect()    - effect after colon, dispatched through the
                                 registry built below from parser_front /
                                 parser_cascade / parser_effect_rules
          3. parse_condition() - trigger conditions (場合/とき/たび)
                                 [parser_condh.py]
          4. parse_action()    - individual actions (move, gain, etc.)
                                 [_ACTION_RULES in parser_rules.py]
      → process_abilities()    - _FinalizationPipeline: corpus repairs
                                 (parser_corpus + finalize _CORPUS_FIXES),
                                 card overrides, validation, wire-shape
                                 normalization (parser_finalize)
      → abilities.json (structured output consumed by Rust engine)

The handler bands that used to live in this file now live in sibling
modules (parser_front / parser_text / parser_condh / parser_cascade /
parser_effect_rules / parser_finalize / parser_perunit). They call back
into the recursive entries above, so parser.py injects those names into
their module globals in ONE place — _bind_recursive_handlers(), just
above _FinalizationPipeline. Nothing calls a bound name at import time
(registries only store handler functions), so that single late binding
site is safe. Leaf modules (parser_utils / parser_vocab / parser_fields /
parser_text / parser_enrich / parser_defaults / parser_validate /
parser_walk / parser_corpus / parser_rules / card_overrides) import no
parser module at all and are imported at the top of this file. The full
module map, dispatch-order sources of truth and the remaining-debt list
live in PARSER_NOTES.md ("Current architecture").

=== HOW TO ADD A PHRASE ===
Every parse layer is a data table now. Adding a new phrase = adding one rule
row in the right table, then validating (see below).

  Action phrases  →  _ACTION_RULES in parser_rules.py. Add one ActionRule
                      row with a stable name; LIST ORDER is the priority,
                      first match wins.
  Cost phrases    →  _COST_HANDLERS in cost_parser.py. Append a
                     @_register_cost handler (text, cost) -> dict|None.
  Effect phrases  →  _EFFECT_RULES / _STRUCTURAL_EFFECT_RULES in
                      parser_effect_rules.py (EffectPattern rows), or a
                     _try_* handler in parser_cascade.py registered in
                     _EFFECT_FRONT_PRIORITY below. Narrowest first.
  Condition phrases → CONDITION_PATTERNS in parser_condh.py (each
                      (name, tier, handler)); order comes from
                      _CONDITION_DISPATCH_ORDER there.

`py -3 cards/ability_extraction/parser.py --list-rules` prints the
EFFECTIVE dispatch order for every layer plus the corpus-repair pass
order. Trust it over the order rows appear in a file.

After adding a rule, regenerate + validate:
  py -3 cards/ability_extraction/extract_card_abilities.py
  (the regen must be zero-diff outside the abilities it intentionally
   changes: `git diff --numstat cards/abilities.json`)
  cd engine && cargo test --test run_all   # gameplay is the proof
  py -3 cards/ability_extraction/tests/test_ability_compiler.py   # wire contract only

Parse-shape unit tests were deliberately pruned: they asserted the JSON the parser
happened to emit, not that the card plays correctly. Correct gameplay follows from
the parser being expressed correctly, and the engine suite pins the outcome.

=== FILE STRUCTURE (this file) ===
  Imports (every sibling module; parser_rules + card_overrides included)
  Config constants, parse_ability, parse_effect, parse_condition
  parse_action (dispatches _ACTION_RULES from parser_rules.py)
  Condition/effect registries (registration order IS priority)
  _normalize_parsed_effect (its _steps table is the normalization order)
  _bind_recursive_handlers()         — the ONE bind() injection site
  _FinalizationPipeline / process_abilities (finalization step order)
  __main__ (--list-rules dumps every registered rule; otherwise delegates
            to extract_card_abilities.main)

Condition types produced (type field in condition dict):
  complex                - nested compound conditions (AかつBかつC)
  compound               - "AかつB" / "Aあり、B" → {operator: "and", conditions: [...]}
  compound (or)          - "Aか、Bか" → {operator: "or", conditions: [...]}
  location_condition     - location-based count with optional distinct/card_type filters
  card_count_condition   - "N枚以上" / "N人以上" → {count, operator, card_type}
  card_blade_condition   - "ブレードがNつ以上" → {count, operator}
  comparison_condition   - cost/resource comparisons → {comparison_target, ...}
  highest_cost_on_stage_condition - "センターにいるメンバーが最も大きいコストを持つ"
  both_condition         - "それらが両方ある"
  temporal_condition     - "このターン" / live during / phase-gate → {temporal, phase}
  movement_condition     - "エリアを移動" / "このターン中にエリアを移動した"
  appearance             - "登場した" / "場に出た" → {type: "appearance"}
  zone_placement         - zone-to-zone movement (discard → waitroom, etc.)
  state_change_condition - "アクティブ状態からウェイト状態になった"
  energy_state           - energy <= N / >= N → {resource_type: "energy", count, operator}
  member_state           - "アクティブ状態" / "ウェイト状態" → {member_state}
  revealed_condition     - revealed card matching
  opponent_choice        - opponent-driven selection condition
  position_condition     - position check (センター/左サイド/右サイド)
  position_change_condition - "ポジションチェンジ"
  ability_filter_condition - "能力を持たない" / "能力も持たない"
  otherwise_condition    - "それ以外の場合"
  temporal_during_live   - "ライブ中" (without count) → {temporal: "during_live"}
  custom                 - fallback when no handler matches

"""

import re
import copy
import sys
from typing import Callable, Dict, Any, NamedTuple, Optional, Tuple, List


from parser_utils import (
    extract_dynamic_count,
    COUNT_PATTERN,
    SPLIT_LIMIT,
    normalize_fullwidth_digits,
    as_int,
    as_int_mixed,
    squash_name_needles,
    strip_suffix_period,
    extract_by_pattern,
    extract_cost_values,
    extract_all_quoted_names,
    extract_all_groups,
    extract_field_context,
    detect_position_matches,
    position_fields_from_matches,
    FieldContext,
    ACTION_CARD_FIELDS_POLICY,
    ACTION_DESTINATION_POLICY,
    ACTION_POSITION_POLICY,
    ACTION_SOURCE_POLICY,
    HEART_ICON,
    HEART_ICON_ID,
    HEART_ICON_PAIR,
    HEART_REF,
    HEART_HAS_REF,
    HEART_LABEL,
    ALL_HEART_ICON,
    BLADE_ICON,
    BLADE_ICON_HELD_RE,
    BLADE_ICON_RE,
    BLADE_HEART_ICON_RE,
    BLADE_HEART_ICON_COLOUR,
    ENERGY_ICON,
    HAS_SCORE_ICON,
    HAS_ALL_BLADE_ICON,
    HAS_DRAW_ICON,
    count_icons,
    extract_count,
    extract_source,
    extract_destination,
    extract_target,
    extract_card_type,
    extract_operator,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_cost_comparison,
    extract_picker,
    detect_require_all_hearts,
    check_original_value,
    detect_card_property,
    LOCATION_PATTERNS,
    POSITION_KEYWORDS,
    heart_id,
    _ALL_KW_RE,
    _PLURAL_MEMBER_SUBJECT_RE,
    _MEMBER_QUANTIFIER_RE,
    iter_dict_nodes,
    transform_child_lists,
    walk_dict_tree,
    PriorityRegistry,
    ActionRule,
    ConditionPattern,
    EffectPattern,
    DURATION_PREFIX_MAP,
    _is_real_condition,
    _UNSET,
    make_sequential,
    make_conditional_on_optional,
    _split_optional_offer,
    _count_from_cards,
    _committed,
    _on_accept,
    _dedupe_sequential_leg_conditions_tree,
)

from cost_parser import (
    _COST_HANDLERS,
    _COST_FLAG_RULES,
    _COST_BATON_TOUCH_PATTERNS,
    _register_cost,
    _cost_verb_choice,
    _cost_energy,
    _cost_sequential,
    _cost_reveal,
    _cost_choice_comma,
    _classify_cost,
    _extract_basic_cost_fields,
    _fill_cost_source,
    _fill_cost_destination,
    _infer_destination_from_source,
    _mark_discard_all_hand,
    _mark_self_cost,
    parse_cost,
)
from parser_fields import (
    apply_group_exclusions,
    detect_note_positions,
    detect_positions,
    detect_icon_positions,
    detect_bracket_positions,
    set_cross_position_fields,
    extract_state_change,
    extract_optional,
    extract_max,
    _quoted_names,
    _has_shuffle,
    detect_exclude_self,
)

# ============== CONFIGURATION CONSTANTS ==============
# SPLIT_LIMIT is defined in parser_utils (shared with cost_parser).


# ============== POSITION FIELD SEMANTICS ==============
# The parser outputs three different position-related fields. They have different
# meanings and the Rust engine interprets them differently:
#
# "position" — Target card filter (single value only).
#   Used by: conditions (where must the target be?), actions (which cards to target?).
#   Engine check: compares against a specific stage slot. Expects ONE position
#   like "left_side" or "center". A comma-separated string here WILL BREAK
#   the engine's appearance condition cross-comparison check.
#
# "position_compare" — Second position for cross-comparison (single value only).
#   Used by: conditions that compare values at two positions
#   (e.g. "compare left vs right blade count"). Only set alongside "position".
#
# "activation_position" — Where the activating card must be (comma-separated OR).
#   Used by: effects to gate ability activation. "left_side,right_side" means
#   the ability works on EITHER side. The engine splits on comma and checks
#   if the card is at any listed position. This is the ONLY field that should
#   contain comma-separated multi-position values.
#
# RULE: When multi-position detection finds both left and right, set
#   activation_position = "left_side,right_side"
# Do NOT set position to "left_side,right_side" — that will break the engine.

# ============== POSITION KEYWORDS ==============


# ============== POSITION RESOLUTION (single owner) ==============
# Position/area logic lives in parser_fields (single owner for the keyword map,
# icon map, and every detector).

# ============== TEMPORAL CONDITION PATTERNS ==============



# ============== CONDITION MARKERS ==============

# ============== STRUCTURAL MARKERS ==============
PER_UNIT_MARKER = "につき"
# 「…（ライブ開始時/ライブ成功時）能力が解決したとき/解決するたび」 — resolution
# watchers (Dancing stars on me! PL!-bp6-020-L, Victory Road PL!N-bp5-030-L).
# Same each_time semantics as 〜たび: the trigger is an ability RESOLUTION
# event, not a board state query. Marker is stem-agnostic (解決) so both
# したとき (stem+た) and するたび (dictionary+たび) match.

# ============== DURATION PREFIXES ==============
# DURATION_PREFIX_MAP lives in parser_utils.py (P3 extraction); imported at top.

# ======================================================================
# HEART ICON VOCABULARY + HELPERS
# ======================================================================
# The patterns themselves live in parser_utils (see HEART_ICON there) because
# the shared helpers need them too. The parser-side readers that turn
# rendered icons into heart-colour lists live in parser_vocab — a leaf
# module, so the only code that spells heart-icon markup is there and
# parser_utils, not scattered through the cascades below.
from parser_vocab import (
    _heart_icons,
    _heart_count,
    _heart_id_list,
    _heart_ids,
    _heart_ids_in_order,
    _heart_ids_gained,
    _heart_label_counts,
    _heart_ref_ids,
    _count_heart_refs,
    _uniform_count,
)
from parser_validate import _validate_effect, _enrich_effect_type, _validate_semantic
from parser_corpus import (
    _fix_cost_moved_live_two_legs,
    _fix_heart_recolour_changed_gate,
    _fix_selected_member_superlatives,
    _fix_selected_vs_self_or_gate,
)
from parser_front import (
    _CONDITION_FRONT_PRIORITY,
    _try_activate_named_then_wait,
    _try_blade_count_set_duration,
    _try_cost_qualified_stage_existence,
    _try_discard_hand_reactivate_optional,
    _try_discard_hand_recover_self_optional,
    _try_discard_live_and_member_optional,
    _try_discard_shuffle_to_bottom_optional,
    _try_energy_return_then_draw,
    _try_energy_under_each_of_two_hosts,
    _try_look_then_group_grant,
    _try_opponent_draw_choice,
    _try_optional_discard_then_consequence,
    _try_paid_own_ability_cost,
    _try_placed_discard_live_or_member,
    _try_return_member_deploy_same_cost,
    _try_sacrifice_then_same_area_return,
    _try_self_live_return_then_discard_then_score,
    _try_self_to_deck_bottom_optional,
    _try_start_ability_lock,
    _try_those_cards_add_hand_optional,
    _try_under_card_stage_existence,
    _try_yell_revealed_area_move,
    deduped_groups,
)
from parser_front import bind as _bind_front_handlers
from parser_text import (
    COST_CHANGE_VERBS,
    SEQUENTIAL_MARKER,
    TRIGGER_GATE_SEPARATORS,
    _apply_phase_restriction,
    _attach_baton_touch_from_group_condition,
    _demote_partial_group_names,
    _fold_standalone_duration,
    _ir_depth_scan,
    _is_real_action,
    _leading_gate_condition,
    _parsed_to_something,
    _promote_self_cost_reduction,
    _quoted_group_names,
    _split_marker_depth0,
    _split_sentences_nesting,
    _strip_duration_prefix,
    _strip_icon_annotations,
    _strip_own_card_effect_cause,
    _sub_action_condition,
    _try_duration_prefix,
    categorize_quoted_text,
    detect_duration_code,
    extract_blade_limit,
    extract_cost_modification,
    extract_cost_range,
    extract_deck_position_constraint,
    extract_deck_position_for_action,
    extract_heart_colors_from_text,
    extract_heart_types,
    extract_location,
    extract_locations,
    extract_parenthetical,
    extract_phase_gate,
    is_zone_disjunction,
    normalize,
    normalize_multiline,
    parse_complex_condition,
    split_condition_action,
    split_cost_effect,
    strip_parenthetical,
)
from parser_text import bind as _bind_text_handlers
from parser_enrich import (
    _contiguous_comparison_target,
    _enrich_heart_content,
    _enrich_or_location,
    _extract_generic_fields,
    _extract_group_scope,
    _infer_condition_type,
    _noun_comparison_target,
)
from parser_defaults import (
    _CARD_PROPERTY_PHRASES,
    _OR_CARD_TYPE_PAIR_RE,
    _TYPED_COUNT_RE,
    _apply_ability_filter,
    _blade_icon_is_target_filter,
    _fill_defaults,
    _handle_cost_modification,
    _handle_dynamic_count,
    _ic,
    _fill_gain_resource,
    _fill_per_unit_extras,
    _infer_card_type,
    _match_card_property,
    _or_card_types_in,
)
from parser_walk import (
    _canonicalize_dynamic_counts,
    _fix_select_self_and_other,
    _fold_discard_shuffle_deck_bottom,
    _fold_select_shuffle_deck_bottom,
    _infer_baton_placement_source,
    _mark_live_total_clamp,
    _mark_live_total_score,
    _mark_same_name_success_zone_selects,
    _mark_success_pile_difference,
    _mark_under_card_gain,
    _own_clause_text,
    _restore_chosen_heart_gain,
    _restore_distinct_names_condition,
    _split_gain_ability_heart,
    _split_parallel_picks,
    _stamp_mid_sentence_duration,
    _type_member_count_gain_target,
    _type_position_target_member_gains,
    _walk,
    _walk_propagate_sequential_links,
    _walk_propagate_text_context_fields,
    _walk_split_look,
    _walk_split_mixed,
)
from parser_perunit import (
    CHOICE_MARKER,
    _INERT_ACTIONS,
    _per_unit_count_type,
    _per_unit_filters,
    _try_per_unit,
)
from parser_perunit import bind as _bind_perunit_handlers
from parser_finalize import (
    _PROPAGATE_CHILD_KEYS,
    _bind_sono_member_condition,
    _clean_gain_resource,
    _clean_per_unit_source,
    _collapse_position_changes,
    _drop_unsupported_child_location,
    _enrich_characters,
    _enrich_gain_abilities,
    _fix_member_selection_target,
    _fix_named_character_exclusion,
    _fix_reference_name_distinction,
    _fix_surplus_heart_per_unit,
    _fix_score_increase_cap,
    _fix_distinct_cost_per_unit,
    _insert_implicit_single_member_cost_pick,
    _mark_activated_this_turn_nodes,
    _post_fix_cost_and_select,
    _propagate_compound_branch_context,
    _propagate_compound_locations,
    _propagate_elided_condition_location,
    _split_property_negation,
    _split_to_joined_character_lists,
    _type_count_as_multiple,
    _type_replacement_appearance,
    _unleak_gain_ability_target,
)
from parser_finalize import (
    _ALT_INHERITED_KEYS,
    _ALT_INHERITED_KEYS_WITH_VALUES,
    _fix_auto_condition,
    _fix_both_characters_condition,
    _fix_both_target_to_self,
    _fix_compound_gain_split,
    _fix_condition_enrichment,
    _fix_primary_negation,
    _fix_sequential_chain,
    _fix_spurious_sequential_change_state,
    _infer_baton_touch,
    _infer_effect_action,
    _infer_heart_source,
    _prefix_condition_reparse,
    _repair_corpus,
    _stamp_allow_occupied_stage,
    _strip_self_appearance_card_type,
)
from parser_finalize import (
    _clean,
    _dedupe_trigger_event,
    _merge_parenthetical,
    _normalize_cost_shape,
    _normalize_wire_enums,
    _propagate_ability_cap,
    _propagate_optional,
    _strip_coo_child_optional,
)
from parser_finalize import bind as _bind_finalize_handlers
from parser_condh import (
    CONDITION_MARKERS,
    CONDITION_PATTERNS,
    DURATION_MARKER,
    _CONDITION_DISPATCH_ORDER,
    _card_property_from_icons,
    _extract_place_restriction_destination,
    _handle_position_change_fields,
    _is_whole_stage_formation_change,
    _mark_activated_this_turn,
    _try_compound,
    _try_or,
)
from parser_condh import bind as _bind_condh_handlers
from parser_cascade import (
    _add_score_threshold,
    _enrich_card_pool_filters,
    _resolve_preceding_moved_condition,
    _select_move_step,
    _set_blade_conversion,
    _set_blade_count_set,
    _set_blade_equal_gain,
    _set_blade_same_thing_gain,
    _set_cannot_play_fields,
    _set_global_modifier_fields,
    _set_grant_blade_heart_fields,
    _set_restriction_fields,
    _try_ability_activation,
    _try_activation_history_tiers,
    _try_activation_suffix,
    _try_baton_touch_effect,
    _try_cannot_play,
    _try_character_specific,
    _try_choice,
    _try_compound_select,
    _try_conditional,
    _try_conditional_alternative,
    _try_conditional_sequential,
    _try_cost_modification,
    _try_cost_set_from_reference,
    _try_duration_effect,
    _try_each_time,
    _try_energy_ahead_alternative,
    _try_heart_choice,
    _try_heart_select_reveal,
    _try_implicit_sequential,
    _try_kore_niyori_result,
    _try_look_and_select,
    _try_period_conditional,
    _try_self_and_other,
    _try_sequential,
    _try_success_zone_score_ref,
    _try_unless_effect,
    _rule_name,
    _try_optional_state_change_consequence,
    _try_two_step_zone_move,
    _try_answer_choice,
    _try_both_discard_until,
    _try_choose_self_opponent,
    _try_furthermore,
    _try_kore_niyori_cascade,
    _try_kore_niyori_case,
    _try_opponent_action,
    _try_opponent_after_conditional,
    _try_play_baton_touch,
    _try_re_yell,
    _try_reveal_until_chosen_card,
    _try_reveal_until_live,
    _try_sequential_duration,
    _try_shi_sequential,
    _try_sou_shinakatta,
    _try_te_sequential,
)
from parser_cascade import bind as _bind_cascade_handlers
from parser_effect_rules import (
    _EFFECT_BLADE_CONVERSION,
    _EFFECT_BLADE_COUNT_SET,
    _EFFECT_BLADE_EQUAL_GAIN,
    _EFFECT_BLADE_SAME_THING_GAIN,
    _EFFECT_CANNOT_PLAY,
    _EFFECT_GLOBAL_MODIFIER,
    _EFFECT_GRANT_BLADE_HEART,
    _EFFECT_RESTRICTION,
    _EFFECT_RULES,
    _STRUCTURAL_EFFECT_RULES,
    _set_timing_condition_gain,
    _try_play_time_cost_set,
)
from parser_effect_rules import bind as _bind_effect_rules_handlers

# _ACTION_RULES and the card overrides are leaf-module citizens now:
# neither imports this module (parser_rules imports only leaves;
# card_overrides takes parse_* via its own bind()), so both import at
# top like every other sibling. This replaces the old call-time lazy
# imports in parse_action (parser_rules) and _FinalizationPipeline
# (card_overrides), which existed only to dodge the import cycle.
from parser_rules import _ACTION_RULES
from card_overrides import apply_card_overrides
from card_overrides import bind as _bind_card_overrides_handlers



def parse_ability(triggerless_text: str) -> Dict[str, Any]:
    """Parse a complete ability text."""
    triggerless_text = normalize_multiline(triggerless_text.strip())

    ability: Dict[str, Any] = {
        "triggerless_text": triggerless_text,
    }

    # Extract phase gate as its own condition BEFORE splitting cost/effect.
    # The gate is a pure pre-check: "only during X phase" — no point
    # evaluating anything else if the phase is wrong.
    phase_gate, remaining_text = extract_phase_gate(triggerless_text)

    # Split cost and effect on the text with the phase prefix removed
    cost_text, effect_text = split_cost_effect(remaining_text)

    # Parse cost
    if cost_text:
        ability["cost"] = parse_cost(cost_text)

    # Extract activation_position from cost text (e.g. {{center.png|センター}})
    # This must be set before parse_effect so the effect gets the position.
    cost_icons = detect_icon_positions(triggerless_text)
    extra_pos_from_cost = cost_icons[0] if cost_icons else None

    # Parse effect
    effect = None
    if effect_text:
        effect = parse_effect(effect_text)
        if isinstance(effect, dict) and "cost" in effect:
            ability["cost"] = effect.pop("cost")

        effect = _normalize_parsed_effect(effect, triggerless_text)
        if not isinstance(effect, dict):
            effect = {}

        # Fill a missing condition from the text. Scan ONLY the effect
        # text (never the cost) and ONLY when the effect handler did not already
        # produce a condition — otherwise this pass would double-gate or
        # re-derive a worse copy of an existing condition.
        #
        # This runs AFTER normalization on purpose. The effect node's "text"
        # deliberately keeps its whole clause, condition prefix included, because
        # the text-driven rules inside `_normalize_parsed_effect` read it to
        # recover `distinct`, `baton_touch_trigger`, `exclude_self` and friends
        # for the effect. Trimming that text to hide the condition from the
        # enrichment walks instead costs ~280 abilities those fields.
        # `_own_clause_text` lets the two enrichment walks skip the condition
        # prefix without rewriting what every other rule sees.
        if not effect.get("condition"):
            if effect.get("action") == "sequential":
                # Sequential gating is handled by the そうした場合 executor.
                pass
            else:
                # Nothing to merge: attach the gate the text states, else
                # promote the first sub-action's own condition.
                gate = _leading_gate_condition(effect_text) or _sub_action_condition(
                    effect
                )
                if gate is not None:
                    effect["condition"] = copy.deepcopy(gate)

        # Apply activation_position from cost text to the effect
        if extra_pos_from_cost and "activation_position" not in effect:
            effect["activation_position"] = extra_pos_from_cost

        _fix_sequential_chain(effect)
        _fix_both_characters_condition(effect)
        effect = _clean(effect)
        _validate_effect(effect, triggerless_text[:40])
        ability["effect"] = effect

    if (
        isinstance(effect, dict)
        and effect.get("action") == "sequential"
        and effect.get("conditional") is True
        and ability.get("cost")
        and "そうした場合、これにより公開したカード" in triggerless_text
    ):
        effect.pop("conditional", None)
        ability["effect"] = effect

    _demote_partial_group_names(effect)

    # Both halves are attached by this point, so the cost/select_action fixes — which
    # the effect-only normalisers cannot reach — can run over the whole ability. The
    # child-location strip must also run here: earlier, the child clauses had not yet
    # been given their location, so it silently did nothing.
    _post_fix_cost_and_select(ability)
    _fix_reference_name_distinction(ability)
    _fix_member_selection_target(ability)
    _drop_unsupported_child_location(ability)
    _propagate_compound_branch_context(ability)
    if isinstance(ability.get("effect"), dict):
        ability["effect"] = _split_to_joined_character_lists(ability["effect"])


    # Merge phase gate into effect["condition"] (not ability["condition"])
    # so the Rust Ability struct picks it up via AbilityEffect.condition.
    if phase_gate and ability.get("effect") and isinstance(ability["effect"], dict):
        existing_cond = ability["effect"].get("condition")
        if existing_cond and isinstance(existing_cond, dict):
            ability["effect"]["condition"] = {
                "type": "compound",
                "operator": "and",
                "conditions": [phase_gate, existing_cond],
            }
        else:
            ability["effect"]["condition"] = phase_gate

    # Promote self-cost reduction clauses onto the cost (see helper docstring).
    _promote_self_cost_reduction(ability)

    # Clean cost too
    if "cost" in ability:
        ability["cost"] = _clean(ability["cost"])

    return ability


# ======================================================================
# COST RULE REGISTRY - ADD A COST PHRASE HERE
# Each handler (text, cost) -> Optional[dict] is tried in list order; the
# first non-None return wins and becomes the parsed cost. Recursive sub-cost
# parsing (choice/sequential) calls parse_cost itself. Handlers that merely
# set fields instead return None and fall through to the generic field
# accumulation + type classification at the bottom of parse_cost.
# ======================================================================
_DURATION_PROPAGATED_ACTIONS = frozenset(
    ("gain_resource", "modify_score", "change_state", "set_blade_count")
)


def _propagate_effect_duration(result: Dict[str, Any], duration: Optional[str]) -> None:
    if not duration:
        return
    action = result.get("action")
    if action in ("sequential", "conditional_alternative"):
        for child in result.get("actions", []):
            if "duration" not in child and child.get("action") in _DURATION_PROPAGATED_ACTIONS:
                child["duration"] = duration
        for key in ("primary_effect", "alternative_effect"):
            child = result.get(key)
            if (
                child
                and "duration" not in child
                and child.get("action") in _DURATION_PROPAGATED_ACTIONS
            ):
                child["duration"] = duration
    elif action == "choice":
        for child in result.get("options", []):
            if "duration" not in child and child.get("action") in _DURATION_PROPAGATED_ACTIONS:
                child["duration"] = duration
    elif action == "conditional_on_result":
        for key in ("primary_effect", "followup_action"):
            child = result.get(key)
            if child and "duration" not in child:
                child["duration"] = duration


def _apply_shared_finalize_hooks(result: Dict[str, Any], text: str) -> Dict[str, Any]:
    """The hooks both finalize paths share (P5): the fallback path in
    `parse_effect` used to carry its own copy ("fallback-path twin") that
    had to be kept in sync by hand. Order follows `_finalize_effect`;
    the fallback's `_add_score_threshold`-before-`_strip_coo_child_optional`
    ordering commuted because neither hook reads the other's fields
    (verified by byte-identical regen)."""
    result = _strip_coo_child_optional(result)
    _add_score_threshold(result, text)
    _enrich_card_pool_filters(result)
    _propagate_ability_cap(result, text)
    return result


def _finalize_effect(
    result: Dict[str, Any],
    prefix_effect: Dict[str, Any],
    parenthetical: List[str],
    activation_condition: Optional[Dict[str, Any]],
    activation_position: Optional[str],
) -> Dict[str, Any]:
    _merge_parenthetical(result, parenthetical)
    if "duration" in prefix_effect and "duration" not in result:
        result["duration"] = prefix_effect["duration"]
    _propagate_effect_duration(result, result.get("duration"))

    if result.get("action") not in ("choice", "conditional_on_result"):
        if activation_condition and "activation_condition_parsed" not in result:
            result["activation_condition_parsed"] = activation_condition
        if activation_position and "activation_position" not in result:
            result["activation_position"] = activation_position
    _propagate_optional(result)
    # 「スコアN以上のライブカード」 filters a card by its printed score. No handler used
    # to carry that clause, so the filter was simply dropped and any live card in the
    # zone qualified. Routed through the central finalizer rather than each builder —
    # see docs/FINDINGS.md §A2.
    result = _apply_shared_finalize_hooks(
        result, result.get("text") or prefix_effect.get("text") or ""
    )
    # 「これにより控え室に置いたカードがコスト13以下の『蓮ノ空』のメンバーカードの
    # 場合」 — the condition is about the ONE card this ability's cost moved, not
    # about every card in the zone. Left as `location: discard` the engine read it
    # as an aggregate over the whole waitroom: a second 『蓮ノ空』 member sitting
    # there (which Q346's scenario guarantees, since the cost card goes to the
    # waitroom alongside whatever was already there) changed the verdict of a
    # clause about a single card.
    #
    # Scoped to the COST comparison on purpose. The other 「これにより控え室に置いた
    # カードが…」 conditions (card_count / group / or shapes) already resolve
    # correctly through their zone reads and are covered by their own tests; only
    # the cost-limit shape was summing a zone's worth of costs, so only it moves.
    cond = result.get("condition")
    if (
        isinstance(cond, dict)
        and cond.get("comparison_type") == "cost"
        and "これにより" in (cond.get("text") or "")
    ):
        result["condition"] = _resolve_preceding_moved_condition(
            cond, cond.get("text") or ""
        )
    return result


def parse_effect(text: str) -> Dict[str, Any]:
    """Parse an effect text. Tries handlers in priority order, then falls back to single action."""
    text = normalize_fullwidth_digits(text).strip()

    # Handle duration prefix — strip and mark
    dur_result = _try_duration_prefix(text)
    had_duration = dur_result is not None
    if had_duration:
        text = dur_result["_rest"]
        effect: Dict[str, Any] = dur_result
    else:
        effect: Dict[str, Any] = {"text": text}

    # Extract parenthetical notes (e.g. "（この能力は...）")
    parenthetical = extract_parenthetical(text)
    text = strip_parenthetical(text)
    # Strip trailing period AFTER removing parenthetical, so main-clause
    # "。" at the end is properly removed (fixes _try_implicit_sequential splitting).
    text = strip_suffix_period(text)

    # Also check the full original text for activation condition patterns (e.g.
    # "（この能力はセンターエリアに登場している場合のみ起動できる。）") that
    # may have been in parenthetical notes. Extract them early so they can be
    # propagated to the effect even if _merge_parenthetical fails.
    extra_activation_cond = None
    extra_activation_pos = None
    if parenthetical:
        for note in parenthetical:
            if "起動できる" in note or "発動する" in note:
                if "センター" in note or "サイド" in note or "エリアにいる場合" in note:
                    cond_parsed = parse_condition(note)
                    if _is_real_condition(cond_parsed):
                        extra_activation_cond = cond_parsed
                # detect_note_positions is the single owner of the note
                # position vocabulary. This was an inline re-implementation
                # whose centre test only matched the FULL form
                # ("センターエリア"), while its left/right tests accepted both
                # forms and the helper accepts the short form for all three —
                # so a note reading 「センターに登場した場合のみ発動する」 set
                # activation_position here but not at the other two call sites.
                positions = detect_note_positions(note)
                if positions:
                    extra_activation_pos = ",".join(positions)

    # Also check the full_text/cost_text for position icon patterns
    # (e.g. {{center.png|センター}} in the cost/effect text)
    if extra_activation_pos is None:
        _icon_positions = detect_icon_positions(text)
        if _icon_positions:
            extra_activation_pos = ",".join(_icon_positions)

    # Try all handlers in priority order
    for _priority, hn, handler in _effect_registry.sorted_handlers():
        result = handler(text)
        if result is not None:
            _post = _effect_registry.get_post_normalize(hn)
            if _post is not None:
                result = _post(text, result)
            return _finalize_effect(
                result, effect, parenthetical, extra_activation_cond, extra_activation_pos
            )

    # No handler matched: fallback to parse_action
    effect.pop("_rest", None)
    fallback_text = text

    action = parse_action(fallback_text)
    effect.update(action)

    _merge_parenthetical(effect, parenthetical)
    if extra_activation_cond and "activation_condition_parsed" not in effect:
        effect["activation_condition_parsed"] = extra_activation_cond
    if extra_activation_pos and "activation_position" not in effect:
        effect["activation_position"] = extra_activation_pos
    _propagate_optional(effect)

    # Post-fallback disambiguation overrides. NOTE: their position AFTER
    # parse_action is their semantics — they override wrong registry
    # decisions using normalized pattern_text. Do not fold these into the
    # main registry (dispatch order would change).
    normalized = re.sub(r"\s+", "", fallback_text)
    pattern_text = re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", normalized)

    # Ensure action field
    if "action" not in effect and "actions" not in effect:
        effect["action"] = "custom"
    if "actions" in effect and not effect["actions"]:
        del effect["actions"]

    # Fallback per_unit action inference
    if effect.get("per_unit") and "action" not in effect:
        if "ブレードを得る" in fallback_text or "選んだブレード" in fallback_text:
            effect["action"] = "gain_resource"
            effect["resource"] = "blade"
            ic = fallback_text.count(BLADE_ICON)
            if ic > 0:
                effect["count"] = ic
        elif "ハートを得る" in fallback_text or "選んだハート" in fallback_text:
            effect["action"] = "gain_resource"
            effect["resource"] = "heart"
        elif "引く" in fallback_text:
            effect["action"] = "draw_card"

    # Shared finalize hooks (P5): this clause (「スコアN以上のライブカードを1枚
    # 手札に加える」) reaches the engine through parse_action, not the handler
    # registry, so it never sees _finalize_effect — it calls the same helper.
    # See docs/FINDINGS.md §A2.
    effect = _apply_shared_finalize_hooks(effect, effect.get("text") or fallback_text)
    return effect


def _enrich_condition_common(d: Dict[str, Any], text: str) -> None:
    """Apply shared enrichments that both the handler path and fallthrough path need."""
    if "scope" not in d and "自分と相手" in text:
        d["scope"] = "both"
    if "position" not in d and "positions_characters" not in d:
        # A bracketed marker 「[センター]」/「[左サイド]」/「[右サイド]」 restricts where
        # the ACTIVATING member must stand; it is not a "count cards at this area"
        # filter. The generic scan below matches センター anywhere, so it used to
        # stamp the restriction into `position` — a single value the counter reads
        # as an inert filter without `position_compare` — and the gate was silently
        # dropped (PL!S-cl1-004-CL fired off-centre). Route it to the field the
        # engine actually enforces (`activation_position`, condition/mod.rs).
        bracket_pos = detect_bracket_positions(text)
        if bracket_pos and "activation_position" not in d:
            d["activation_position"] = ",".join(bracket_pos)
        else:
            set_cross_position_fields(d, text)
    elif (
        "position_compare" not in d
        and d.get("comparison_type") == "equality"
    ):
        matched = {pos for _, pos in detect_position_matches(text)}
        matched.discard(d.get("position"))
        if matched:
            d["position_compare"] = sorted(matched)[0]
    if d.get("position") and d.get("position_compare"):
        if re.search(
            r"(?:センターエリア|左サイドエリア|右サイドエリア|センター|左サイド|右サイド).*にいる",
            text,
        ):
            d["require_position_cards"] = True
    _enrich_or_location(d, text)
    _enrich_heart_content(d, text)


def _enrich_condition_result(result: Dict[str, Any], text: str) -> Dict[str, Any]:
    if "cost_limit" not in result and "cost_limit_operator" not in result:
        cost_limit = extract_cost_limit_with_operator(text)
        if cost_limit:
            result["cost_limit"], result["cost_limit_operator"] = cost_limit
    # A 「AかB」 disjunction owns its qualifiers PER LEG, so `detect_card_property` must
    # not lift one leg's qualifier onto the parent. Both cards below printed a plain OR
    # whose leg-level negation carried the whole meaning, yet the hoist put an equivalent
    # `card_property` + `negation` on the parent too — and the engine's Compound path
    # returns before its negation post-processing, so that parent copy was dead weight
    # that would have inverted the entire OR if the early return were ever fixed:
    #   * PL!S-bp3-019-L MIRACLE WAVE
    #     「…ブレードハートを持たないカードが0枚の場合**か**、または余剰ハートを2つ以上…」
    #   * PL!N-bp7-006-P 近江彼方
    #     「…『虹ヶ咲』のライブカード**か**ブレードハートを持たない『虹ヶ咲』のメンバー…」
    # Keeping the qualifier on the leg it belongs to is also what lets the engine honour a
    # genuine top-level negation on a compound if one is ever printed.
    if "card_property" not in result and result.get("type") not in (
        "compound",
        "or_condition",
    ):
        card_property = detect_card_property(text)
        if card_property:
            result["card_property"] = card_property[0]
            if card_property[1]:
                result["negation"] = True
    if "aggregate" not in result and "合計" in text:
        result["aggregate"] = "total"
    _enrich_condition_common(result, text)
    if "より多くの" in text and "ブレード" in text and "持つ" in text:
        result["blade_greater_than_all"] = True
    # 「『X』のメンバーをN人ウェイトにしてもよい」 — N is a PRECONDITION on the
    # clause, not a count of the effect. This lives in the shared enrichment rather
    # than `_extract_group_scope` because high-priority handlers (`distinct` claims
    # this exact text) short-circuit the generic extractor, where group scope is
    # normally read. Without the count the condition degrades to "any X member is
    # present": PL!-pb2-012-P＋ 南ことり granted its −2 with ONE Printemps ally on
    # stage, and the 2人 and 名前の異なる filters were never actually checked.
    if result.get("group_names") and result.get("count") is None:
        headcount = re.search(r"『[^』]+』の(?:メンバー|メンバーカード)を(\d+)人", text)
        if headcount:
            result["count"] = as_int(headcount.group(1))
            result.setdefault("operator", ">=")
    # 「このメンバーのコストが20以上の場合」 (PL!HS-bp8-002-P 村野さやか ab#1):
    # Mark the activating card as the subject so the engine routes to
    # `evaluate_activating_cost` instead of summing empty `revealed_cards`.
    if (
        result.get("type") in (None, "comparison_condition")
        and result.get("comparison_type") == "cost"
        and "location" not in result
        and "position" not in result
        and "reference_card" not in result
        and "source" not in result
        and "cost_total" not in result
        and re.search(r"この(?:メンバー|カード)のコストが", text)
    ):
        result["location"] = "activating_card"
        result.setdefault("target", "self")
    return result


# D22: the property-comparison clause shapes of PL!N-bp3-011-P/R's 登場, in the
# order they are tested. See parse_condition for why these cannot go through
# the generic extractors.
_SELECTED_VS_SELF_PROPERTY_PATTERNS = (
    (
        "そのメンバーが持つハートと、このメンバーが持つハートの中に同じ色のハートがある場合",
        "hearts",
        False,
    ),
    ("それぞれのメンバーのコストが同じ場合", "cost", False),
    ("元々の{{icon_blade.png|ブレード}}の数が同じ場合", "blade", True),
)


def _selected_vs_self_property_condition(text: str):
    """The D22 property-comparison condition, or None when `text` is not one.

    The comparison is between the card chosen by the ability's own select
    (`reference_card: "previous_selected"`) and the member the ability belongs
    to (`comparison_target: "self"`). 「元々の」 (printed/original) is carried on
    the blade form so the engine reads the printed count, not a modified one.
    """
    for phrase, prop, is_original in _SELECTED_VS_SELF_PROPERTY_PATTERNS:
        if phrase in text:
            condition = {
                "text": text,
                "type": "comparison_condition",
                "comparison_type": prop,
                "comparison_target": "self",
                "reference_card": "previous_selected",
                "operator": "=",
            }
            if is_original:
                condition["original_value"] = True
            return condition
    return None


def _selected_number_condition(text: str):
    """「（コストが）選んだ数以上/以下の場合」 — a comparison against the number
    picked by a preceding `select_number` step (PL!HS-pb1-005-P＋/R 徒町小鈴).

    The subject (the top-of-deck revealed member's cost) is carried over from
    the sibling clause 「公開したカードがメンバーカードで、かつコストが選んだ数
    以上の場合」, so the bare form names neither a zone nor a card type. The
    generic extractor therefore emitted a `comparison_condition` with no
    `location`, and the engine's revealed-card fallback read the top card's
    cost with no member filter — a revealed ライブ (no cost → 0) satisfied
    「選んだ数以下」 and granted the blades the card's own parenthetical
    (「公開したカードがメンバーカード以外の場合、何も起こらない。」) forbids.

    Emit the same shape the sibling clause already resolves to
    (`comparison_type: cost`, `location: revealed_cards`, `card_type:
    member_card`). With `card_type` + `location` set, the engine's
    revealed-cards guard (`condition/comparison.rs`) fails the comparison for a
    non-member, and `comparison_target_count` still reads the chosen number as
    the threshold. The clause shape appears on this card only.
    """
    if "選んだ数" not in text:
        return None
    # The full 「…メンバーカードで、かつコストが選んだ数以上の場合」 is a compound
    # owned by `_try_compound`; only the elliptical bare follow-up is ours.
    if "かつ" in text:
        return None
    if "以上" in text:
        operator = ">="
    elif "以下" in text:
        operator = "<="
    else:
        return None
    return {
        "text": text,
        "operator": operator,
        "comparison_type": "cost",
        "type": "comparison_condition",
        "location": "revealed_cards",
        "target": "self",
        "card_type": "member_card",
    }


def parse_condition(text: str) -> Dict[str, Any]:
    """Parse a condition text using priority-ordered handler cascade.

    Priority tiers:
      Tier 1 - Complex/compound patterns (most specific):
        complex, compound, distinct, dual_distinct
      Tier 2 - State changes & OR triggers (event-based):
        state_change, or, blade_count
      Tier 3 - Card counts & cost comparisons (broad numeric patterns):
        card_count, cost_override_condition, both
      Tier 4 - Temporal constraints:
        temporal_this_turn, temporal_turn_phase, baton_touch, temporal_count
      Tier 5 - Target/location/zone patterns:
        either_target, appear_or_move, movement, appearance, zone_placement
      Tier 6 - State/resource checks:
        energy_state, state, revealed, opponent_choice, unless_pay
      Tier 7 - Position, ability, and other filters:
        position_change, position, ability_filter, otherwise,
        heart_possession, live_mid
    """
    text = strip_parenthetical(text)
    # D22: three clause shapes compare a PROPERTY of the previously chosen
    # member against THIS member (PL!N-bp3-011-P/R ミア・テイラー's 登場):
    #   「そのメンバーが持つハートと、このメンバーが持つハートの中に同じ色の
    #    ハートがある場合」              → hearts (any printed colour in common)
    #   「それぞれのメンバーのコストが同じ場合」 → cost equality
    #   「元々の{{icon_blade.png|ブレード}}の数が同じ場合」 → printed blade equality
    # The generic extractors read the 「同じ」 as `comparison_type: "equality"`
    # with no property, a comparison the engine cannot evaluate — the gate fell
    # through to a trivially-true count and the blade was granted
    # unconditionally. Emit the shape the engine DOES evaluate:
    # comparison_condition + reference_card=previous_selected +
    # comparison_target=self + the property. Measured on the corpus: these
    # shapes appear on this card only — the 「コストが同じ場合」 on
    # PL!S-bp5-002 桜内梨子 is position-based (右/左サイドエリア) and is claimed
    # by the position handler before this.
    selected_vs_self = _selected_vs_self_property_condition(text)
    if selected_vs_self is not None:
        return _enrich_condition_result(selected_vs_self, text)
    # 「それらのメンバーが同じ色のハートを持つ場合」 — a property of the SET of members the
    # sibling clause selected, not a per-card count. The generic extractors read
    # 「同じ」 as comparison equality and emit `card_count_condition count=1
    # operator="="`, which the engine evaluates as "the stage holds exactly ONE
    # member": the gate could never pass and PL!S-cl1-011-CL's ライブ成功時 never fired.
    # The dedicated shape lets the engine intersect the members' base-heart colours.
    if "同じ色のハート" in text and ("それらの" in text or "これらの" in text):
        shared = {
            "type": "stage_members_share_heart_colour",
            "text": text,
            "target": "self",
            "location": "stage",
            "card_type": "member_card",
        }
        # The clause almost always rides with a count on the same set
        # (「…が3人以上おり、かつ、それらのメンバーが…」). Fold that count in rather
        # than letting the early return drop it: the evaluator requires at least
        # `count` matching members before intersecting their colours.
        count_m = re.search(r"(\d+)人以上", text)
        if count_m:
            shared["count"] = int(count_m.group(1))
            shared["operator"] = ">="
        groups = deduped_groups(text)
        if groups:
            shared["group_names"] = groups
        return _enrich_condition_result(shared, text)
    # 「（コストが）選んだ数以上/以下の場合」 — the select_number follow-up clauses.
    selected_number = _selected_number_condition(text)
    if selected_number is not None:
        return _enrich_condition_result(selected_number, text)
    # Try early-return handlers (most specific first).
    for _priority, name, handler in _condition_registry.sorted_handlers():
        result = handler(text)
        if result is not None:
            _post = _condition_registry.get_post_normalize(name)
            if _post is not None:
                result = _post(text, result)
            return _enrich_condition_result(result, text)

    # Fall-through: generic field extraction + type inference
    condition: Dict[str, Any] = {"text": text}
    _extract_generic_fields(condition, text)
    _enrich_condition_result(condition, text)
    return _infer_condition_type(condition, text)


# bind() injection for every extracted handler module happens in ONE
# place: _bind_recursive_handlers() above _FinalizationPipeline. Nothing
# calls a bound name at import time, so the old per-band call sites that
# used to sit here / at the registries below were pure ceremony.


# _ic, _handle_dynamic_count and the cost-modification cluster
# (_COST_SET_RE … _handle_cost_modification) live in parser_defaults.py:
# parser_rules.py needs them, and a leaf home is what lets it import
# without touching this module (see parser_defaults header).


# (cost-modification cluster moved to parser_defaults.py — see above)




def _per_unit_effect(text, info):
    """What the per-unit clause grants, and for how long.

    A 「〜につき」 clause can introduce one of three things — a blade, a heart, or
    a draw — and all three take the same duration, so the duration is read once
    here instead of in each branch.
    """
    gains_blade = "ブレードを得る" in text or "選んだブレード" in text
    gains_heart = bool(re.search(r"ハート.*得る", text)) or "選んだハート" in text
    if gains_blade:
        info["action"] = "gain_resource"
        info["resource"] = "blade"
        icon_count = text.count(BLADE_ICON)
        if icon_count > 0:
            info["count"] = icon_count
            info["resource_icon_count"] = icon_count
    elif gains_heart:
        info["action"] = "gain_resource"
        info["resource"] = "heart"
    elif "引く" in text:
        info["action"] = "draw_card"
    else:
        return False
    if "ライブ終了時まで" in text:
        info["duration"] = "live_end"
    return True


def _extract_per_unit_info_from_text(text):
    """Extract per-unit info from text. Returns (per_unit_info_dict or None, cleaned_text)."""
    per_unit_match = re.search(r"(.*?)につき", text)
    if not per_unit_match:
        return None, text
    per_unit_text = per_unit_match.group(1).strip()
    if "。" in per_unit_text:
        return None, text
    count_match = re.search(r"(\d+)(?:人|枚|つ)", per_unit_text)
    per_unit_count = as_int(count_match.group(1)) if count_match else 1
    per_unit_type = None
    if "成功ライブカード置き場" in per_unit_text:
        per_unit_type = "success_live_card_zone"
    elif (
        "ライブ中のカード" in per_unit_text
        or "ライブ中のライブカード" in per_unit_text
        or "ライブカード置き場" in per_unit_text
    ):
        per_unit_type = "live_card_zone"
    elif "メンバー" in per_unit_text:
        per_unit_type = "member"
    elif "カード" in per_unit_text:
        per_unit_type = "card"
    info: Dict[str, Any] = {"per_unit": True, "per_unit_count": per_unit_count}
    if per_unit_type:
        info["per_unit_type"] = per_unit_type
    if "メンバーの下" in per_unit_text:
        info["location"] = "under_member"
    if "ステージ" in per_unit_text:
        info["per_unit_location"] = "stage"
    if "エネルギーカード" in per_unit_text:
        info["card_type"] = "energy_card"
        if "エネルギーデッキ" in text:
            info["per_unit_type"] = "energy_deck"
    elif "メンバーカード" in per_unit_text:
        info["card_type"] = "member_card"
    if "ブレードハートを持たない" in per_unit_text:
        info["card_property"] = "has_blade_heart"
        info["negation"] = True
    elif "ブレードハートを持つ" in per_unit_text:
        info["card_property"] = "has_blade_heart"
    elif HAS_SCORE_ICON in per_unit_text:
        # 「{{icon_score}}を持つ『μ's』のカード1枚につき」 — the per-unit clause also
        # filters on the スコア icon, exactly as the blade-heart clauses filter on
        # their own icon. Without this the count takes every card in the zone.
        info["card_property"] = "has_score_icon"
    _per_unit_effect(text, info)
    cleaned = text.replace(per_unit_match.group(0), "").strip()
    return info, cleaned


def _check_ability_gain_from_text(text, action):
    """Check for ability gain pattern. Returns True if gain_ability (with early return)."""
    quoted_text = extract_all_quoted_names(text)
    is_ability_gain = False
    if "を得る" in text and "能力" in text and quoted_text:
        is_ability_gain = True
    elif "を得る" in text and quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["abilities"]:
            is_ability_gain = True
        elif any(
            kw in text
            for kw in ("常時", "登場", "起動", "ライブ成功時", "ライブ開始時", "ライブ中")
        ):
            is_ability_gain = True
    if not is_ability_gain:
        return False
    action["action"] = "gain_ability"
    if "これによ" in text:
        action["anaphora"] = "cost_waited"
    if quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["abilities"]:
            trigger_match = re.search(r"\{\{[^|]+\|([^}]+)\}\}", categorized["abilities"][0])
            if trigger_match:
                action["ability_gain_trigger"] = trigger_match.group(1)
            action["ability_gain"] = _strip_icon_annotations(categorized["abilities"][0])
        elif categorized["characters"]:
            if len(categorized["characters"]) == 1:
                action["quoted_text"] = {"text": categorized["characters"][0], "quoted_type": "character"}
    # Fill defaults from the OUTER clause only. The quoted text is the ability being
    # GAINED, not this action's own target, so running _fill_defaults over the full
    # string leaks the inner clause's vocabulary onto the outer gain_ability node:
    # 「…{{center}}ライブ終了時まで、「{{jyouji}}自分のステージにいる『μ's』のメンバーは、
    # {{icon_blade}}を得る。」を得る」 (PL!-pb2-005) gave the OUTER node
    # source=stage / card_type=member_card / group_names=[μ's], and the engine reads
    # exactly that combination as "grant to chosen stage members" — so it prompted
    # for targets instead of granting the ability to the card that gained it. The
    # inner text is where those fields belong, and `gained_effect` carries them.
    outer_text = text
    for quoted in quoted_text:
        outer_text = outer_text.replace(quoted, "")
    _fill_defaults(action, outer_text)
    # 「自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを
    # 持つメンバーは…を得る」 (PL!N-bp8-031-L Eutopia). The recipients are NOT
    # "all members": `all: true` here means "each member that satisfies the
    # superlative", i.e. the UNIQUE member with strictly more hearts than every
    # OTHER member on both stages. The superlative itself was being dropped
    # entirely, so the engine bound the gain to the activating live card.
    # `picker` is the effect's existing "how targets are picked" field; the
    # gain_ability executor reads `most_hearts` as a selector over both stages.
    if "ほかのすべてのメンバーより多くのハートを持つ" in outer_text:
        action["picker"] = "most_hearts"
    # The node's own `text` is the outer clause, and stays that way: later
    # normalisation passes read it to derive the node's target/filter fields, and
    # with the quoted ability still in place they pick up the INNER clause's
    # vocabulary. For PL!-pb2-005 that meant `source: stage` + `card_type:
    # member_card` on the outer gain_ability, which the engine reads as "prompt to
    # pick stage members to gain this" (ability_ops.rs `stage_member_targeting`)
    # instead of granting the ability to the card that gained it.
    #
    # Cut at the opening bracket rather than stripping the quoted text out, so the
    # 「…」 delimiters and the trailing 「…を得る」 go with it. Nothing is lost: the
    # quoted text is preserved verbatim in `ability_gain` and structured in
    # `gained_effect`.
    quoted_ability = (categorized["abilities"] or [None])[0]
    if quoted_ability:
        cut = text.find(quoted_ability)
        if cut > 0:
            bracket = text.rfind("「", 0, cut)
            head = text[: bracket if bracket > 0 else cut]
            if head.strip():
                action["text"] = head
    return True


def _check_heart_blade_split_from_text(text, action):
    """Check for heart+blade concurrent grant → sequential. Returns result dict or None."""
    all_heart_count = text.count(ALL_HEART_ICON)
    if (
        BLADE_ICON not in text
        or ("{{heart" not in text and all_heart_count == 0)
        or "得る" not in text
        or "N人が" in text
        or _blade_icon_is_target_filter(text)
    ):
        return None
    blade_count = text.count(BLADE_ICON)
    heart_colors = _heart_ids_gained(text)
    actions = []
    if blade_count:
        actions.append({"action": "gain_resource", "resource": "blade", "count": blade_count})
    if all_heart_count:
        actions.append(
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_type": "all",
                "count": all_heart_count,
            }
        )
    if heart_colors:
        actions.append(
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_colors": heart_colors,
                "count": len(heart_colors),
            }
        )
    if not actions:
        return None
    tc_match = re.search(r"(\d+)人", text)
    target_count = as_int(tc_match.group(1)) if tc_match else None
    is_same_name = "と同じ名前" in text or ("同じ名前" in text and "持つ" in text)
    card_type = _infer_card_type(text, action)
    for sub in actions:
        if target_count is not None:
            sub["target_count"] = target_count
        if is_same_name:
            sub["same_name"] = True
        if card_type:
            sub["card_type"] = card_type
        _fill_defaults(sub, text)
    result = make_sequential({"text": text}, actions)
    _fill_defaults(result, text)
    return result


# ======================================================================
# ACTION PARSER
# ======================================================================

# Effect constraints (最小/最大/N未満にはならない/N以上にはならない) for
# parse_action. Keyed by the phrase that selects the rule; the pattern pulls
# out the bound. First match wins, so a more specific phrase listed earlier
# wins over a later one.
ACTION_CONSTRAINT_PATTERNS = (
    ("最小", "min", r"最小(\d+)"),
    ("最大", "max", r"最大(\d+)"),
    ("未満にはならない", "min", r"(\d+)未満にはならない"),
    ("以上にはならない", "max", r"(\d+)以上にはならない"),
)


def _split_period_before_per_unit(text):
    """「…。〜につき…」 — two sentences, so two actions.

    A period before the first 「につき」 means the per-unit clause belongs to a
    LATER sentence, so the two are split rather than parsed as one clause.

    When the first action counts from the discard (a baton touch replaced the
    member and put it in the waitroom) and a later action has a per-unit type
    that came from generic keyword matching ("メンバー" → "member"), the later
    one inherits the discard type: both sentences describe the same cards.
    Returns None when the text is a single clause.
    """
    first_period = text.find("。")
    first_perunit = text.find(PER_UNIT_MARKER)
    if not (0 <= first_period < first_perunit):
        return None
    parts = [part.strip().rstrip("。") for part in text.split("。") if part.strip()]
    actions = [parse_action(part) for part in parts]
    if actions and actions[0].get("per_unit_type") == "discard":
        for sub in actions[1:]:
            if sub.get("per_unit") and sub.get("per_unit_type") in ("member", "枚"):
                sub["per_unit_type"] = "discard"
    return make_sequential({"text": text}, actions)


def parse_action(text: str, *, stated_move: bool = True) -> Dict[str, Any]:
    """Parse an action text."""
    # _ACTION_RULES is imported at module top (parser_rules is a leaf
    # module now — see the import block). List order is the priority.
    # (The "カードを1枚引いてもよい" optional-draw phrase is handled by the
    # _ACTION_RULES registry dispatch below; no dedicated early-return needed.)

    # Strip parenthetical notes first (before any other processing)
    text = strip_parenthetical(text)

    # A period before the first 「につき」 means the per-unit reference belongs to
    # a later sentence: split into a sequential so the earlier sentence (e.g. a
    # draw effect) is not consumed by the per-unit match.
    if "。" in text and PER_UNIT_MARKER in text:
        sequential = _split_period_before_per_unit(text)
        if sequential:
            return sequential

    per_unit_info = None
    if PER_UNIT_MARKER in text:
        per_unit_info, text = _extract_per_unit_info_from_text(text)

    # Strip duration prefixes
    text, dur_code = _strip_duration_prefix(text)
    action: Dict[str, Any] = {"text": text}
    if dur_code:
        action["duration"] = dur_code
    # Also check for duration keywords embedded in text (as opposed to
    # stripped as a prefix by _strip_duration_prefix above). Same vocabulary:
    # DURATION_PREFIX_MAP is the one place a duration phrase is spelled.
    if "duration" not in action:
        for _dur_phrase, _dur_code in DURATION_PREFIX_MAP.items():
            if _dur_phrase in text:
                action["duration"] = _dur_code
                break

    # Shared extraction context owns one scan for the common action fields.
    field_context = extract_field_context(
        text,
        source=extract_source,
        destination=extract_destination,
        target=extract_target,
        card_type=extract_card_type,
        count=extract_count,
    )
    count = field_context.count
    target = field_context.target
    card_type = field_context.card_type
    state_change = extract_state_change(text)

    if per_unit_info is not None:
        action.update(per_unit_info)

    # Extract effect constraints (最小/最大/N未満にはならない/N以上にはならない)
    constraint_text = normalize_fullwidth_digits(text)
    for keyword, constraint_type, pattern in ACTION_CONSTRAINT_PATTERNS:
        if keyword in constraint_text:
            constraint_match = re.search(pattern, constraint_text)
            if constraint_match:
                action["effect_constraint"] = (
                    f"{constraint_type}:{constraint_match.group(1)}"
                )
            break

    # Extract source - handle "手札を" pattern for discard
    if "手札を" in text and "控え室に置く" in text:
        action["source"] = "hand"
    # Handle source description patterns: "この[X]で控え室に置かれた[Y]"
    # Extract the description of which cards from the source are being targeted
    source_desc_match = re.search(r"この([^で]+)で控え室に置かれた", text)
    if source_desc_match:
        action["source"] = "discard"
    # Check for under_member source (e.g., "下に置かれているエネルギーカード")
    if "下に置かれているエネルギーカード" in text:
        action["source"] = "under_member"
        action["card_type"] = "energy_card"

    source = field_context.source
    if source:
        action["source"] = source
        # Special case: if source is deck_top and no count was extracted, default to 1
        if source == "deck_top" and "count" not in action:
            action["count"] = 1
        # Special case: if source is revealed_remaining, use dynamic_count
        elif source == "revealed_remaining" and "count" not in action:
            action["dynamic_count"] = {
                "type": "revealed_cards",
                "reference": "previous_reveal",
            }
        # Special case: if source is revealed_cards and no count was extracted, use dynamic_count
        elif source == "revealed_cards" and "count" not in action:
            action["dynamic_count"] = {
                "type": "revealed_cards",
                "reference": "previous_reveal",
            }
        # Special case: if source is revealed_card(s) and no count was extracted, set to 1
        elif source in ("revealed_card", "revealed_cards") and "count" not in action:
            action["count"] = 1

    # 「このメンバーの下に置かれているすべての…を…に置く」 (PL!S-pb2-001-PP
    # ab#1): the source is the activating member's own under-cards.
    # extract_source has no phrase for the non-energy form (the check at
    # the top of this block is energy-only), so the leg parsed
    # source-less and the engine resolved nothing.
    if "メンバーの下に置かれているすべての" in text:
        action["source"] = "under_member"

    destination = field_context.destination
    if destination:
        action["destination"] = destination
    # Check for "好きな順番で" (in any order) placement
    if "好きな順番で" in text:
        action["placement_order"] = "any_order"
    # Extract deck position (Q226: 一番上から4枚目)
    deck_position = extract_deck_position_for_action(text)
    if deck_position:
        action.update(deck_position)
        # "デッキの上からN番目に置く" — inserting at position N of the deck top.
        # The engine reads effect.position for the DeckTop insert index.
        if "destination" not in action and re.search(r"(デッキ|山札)の上から\d+[枚番]目", text):
            action["destination"] = "deck_top"

    # Extract cost limit specifically for move_cards actions
    cost_range = extract_cost_range(text)
    if cost_range:
        action["cost_limit_min"] = cost_range["min"]
        action["cost_limit_max"] = cost_range["max"]
    else:
        cost_limit = extract_cost_limit(text)
        if cost_limit:
            # 合計 = total/sum → use cost_total instead of cost_limit
            is_total = "合計" in text
            op = "cost_total_operator" if is_total else "cost_limit_operator"
            key = "cost_total" if is_total else "cost_limit"
            action[key] = cost_limit
            # Extract operator: 以下(<=), 以上(>=), exact(=), 未満(<), 超(>)
            action[op] = extract_operator(text) or "="

    # Check for card name matching constraints (Q236/Q237 - 日野下花帆 pattern)
    # Pattern: "これにより公開したカードのカード名がすべて含まれる"
    if "カード名がすべて含まれる" in text or "カード名が含まれる" in text:
        action["name_constraint"] = "contains_all"
        action["name_constraint_source"] = "revealed_card"

    # Check for distinct card name constraints (Q118). Deliberately still the
    # explicit form: broadening this to bare `名前の異なる` changed the effect path for
    # existing cards (`PL!SP-bp2-005-P＋` Mia, the Q118 pair) whose text uses the
    # shorter phrase with different intent. The cost/select form is handled separately
    # in _post_fix_cost_and_select, which is where PL!-pb2-018-P＋ actually needs it.
    if "カード名の異なる" in text:
        action["distinct"] = "card_name"

    if state_change:
        action["state_change"] = state_change
        # When putting a member into wait, check if the text requires the member
        # to currently be in active state (アクティブ状態のメンバーをウェイトにする).
        # Emit state: "active" so the engine only targets currently-active members.
        # Without this, already-waited members become candidates and the effect
        # can softlock when the opponent has no active members to choose.
        if state_change == "wait" and "アクティブ状態" in text:
            action["state"] = "active"

    # Apply the common fields at their original insertion points. These
    # policies intentionally overwrite rule fields to preserve parse ordering.
    if not count and "これにより引いた枚数と同じ枚数を" in text:
        action["dynamic_count"] = {"type": "drawn_cards", "reference": "previous_draw"}
    else:
        dynamic_count = extract_dynamic_count(text) if not count else None
        if dynamic_count:
            action["dynamic_count"] = dynamic_count
            if (
                action.get("action") == "place_energy_under_member"
                and "energy_count" in action
            ):
                del action["energy_count"]
    field_context.apply(action, ACTION_CARD_FIELDS_POLICY)

    # Extract position restrictions (e.g., "センター", "センターエリア")
    # Also detect cross-position patterns (e.g. "右サイドエリアと左サイドエリア")
    field_context.apply(action, ACTION_POSITION_POLICY)

    # Extract exclude_self for actions (e.g., "このメンバー以外の" or "「character name」以外")
    # Only for filtering actions, NOT for gain_resource/select (self-buffs)
    if detect_exclude_self(text) and action.get("action") not in ("gain_resource", "select", "heart_selection"):
        action["exclude_self"] = True
    # Also check for specific character name exclusions like "「鬼塚冬毬」以外"
    if re.search(r"「.+」以外", text):
        action["exclude_self"] = True
        # NOTE: the quoted names themselves are NOT captured here — a previous
        # revision computed categorize_quoted_text(...) and dropped the result.
        # If an effect ever needs structured exclusion lists, capture them here.

    # Extract group names from 『』 brackets
    group_names = extract_all_groups(text)
    if group_names:
        action["group_names"] = group_names
        # Re-apply exclude_group_names if already set (line 2143 may have set it
        # but group_names extraction above may re-add the excluded groups)
        exc_gns = action.get("exclude_group_names")
        if exc_gns:
            action["group_names"] = [
                g for g in action["group_names"] if g not in exc_gns
            ]

    # Check for ability gain pattern - early return
    if _check_ability_gain_from_text(text, action):
        return action
    # Extract quoted text from 「」 for other contexts
    quoted_text = extract_all_quoted_names(text)
    if quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["characters"]:
            # Set characters list for filtering (used by engine for targeting)
            action["characters"] = categorized["characters"]
            # Also set quoted_text for single character (Rust expects QuotedText struct)
            if len(categorized["characters"]) == 1:
                action["quoted_text"] = {
                    "text": categorized["characters"][0],
                    "quoted_type": "character",
                }

    # Extract target count (e.g., "1人は" → target_count=1)
    tc_match = re.search(r"(\d+)(人|枚)は", text)
    if tc_match:
        action["target_count"] = as_int(tc_match.group(1))

    # Extract deck position
    position = extract_deck_position_constraint(text)
    if position:
        if isinstance(position, dict):
            action.update(position)
        else:
            # Output as PositionInfo struct format
            action["position"] = {"position": position}

    # Extract optional flag
    if extract_optional(text):
        action["optional"] = True

    # Check for multiple targets pattern (ずつ or それぞれ)
    if "ずつ" in text or "それぞれ" in text:
        action["multiple_targets"] = True

    # Extract max flag
    if extract_max(text):
        action["max"] = True

    # Heart+blade concurrent grant → sequential
    hb_result = _check_heart_blade_split_from_text(text, action)
    if hb_result:
        return hb_result

    # DISPATCH TABLE
    action["action"] = "custom"
    for entry in _ACTION_RULES:
        if entry.matches(text, action):
            entry.apply(text, action)
            break

    # 「（トリガー）能力を持たない」 on selection actions filters WHAT may be
    # selected. Derived at parse time rather than as a post-parse backfill
    # (dissolved FIX 7b, formerly in the finalization pipeline).
    if (
        "ability_filter" not in action
        and action.get("action") in ("select", "select_cards")
        and ("能力を持たない" in text or "能力も持たない" in text)
    ):
        _apply_ability_filter(action, text)

    # Rule 11.10.1: a position change MUST move to a different area — exclude
    # the member's current position for single-target moves (not "メンバー1人を"
    # player selection or "それぞれ" formation change). Derived at parse time
    # rather than as a post-parse backfill (dissolved FIX 15).
    if (
        action.get("action") == "position_change"
        and "source_position" not in action
        and not action.get("exclude_self")
        and "それぞれ" not in text
        and not _is_whole_stage_formation_change(text)
        and not ("メンバー" in text and ("1人" in text or "N人" in text))
    ):
        action["exclude_self"] = True

    _fill_defaults(action, text, _cached_source=source, _cached_dest=destination)

    # 「自分の控え室にあるライブカードを3枚まで選び、自分のデッキの上に好きな順番で
    # 置く」 — the action rules are first-match-wins, and `action_035_move_cards` is
    # disqualified by 「選び」, so `action_046_select` wins and the 置く clause would be
    # dropped (no destination, cards never leave the waitroom). Split into the select
    # plus the move the text states — the same shape `_select_move_step` already
    # builds for the conditional form.
    #
    # `stated_move=False` from `_try_conditional_sequential`: that path splits the
    # text itself and inserts ITS OWN move step, so wrapping here would nest the pair
    # inside a second sequential (百生吟子 PL!HS-PR-035-PR, 黒澤ダイヤ
    # PL!S-bp6-004-P).
    if stated_move:
        move_step = _select_move_step(action, text)
        if move_step:
            return make_sequential({"text": text}, [action, move_step])
    return action


# ======================================================================
# CONDITION MATCHING HANDLERS & HELPERS
# ======================================================================


# ====================================================================
# COMPONENT PARSING: CONDITION HANDLER CASCADE
# ====================================================================
# The condition parser (parse_condition) dispatches through the
# CONDITION_PATTERNS registry in priority order. Each handler tries to
# match a specific Japanese pattern (e.g. "N枚以上" → card_count_condition,
# "エリアを移動" → movement_condition). The first match wins. If no handler
# matches, generic field extraction runs and _infer_condition_type assigns
# the most likely type.
#
# Priority ordering is CRITICAL — more specific patterns must come first
# to prevent generic matchers from catching them incorrectly.
# ====================================================================


#
# Priority order is CRITICAL — each handler checks a text pattern and returns
# the parsed condition dict if it matches. The first match wins. Handlers are
# ordered from most specific (narrow text patterns) to most generic.
#
# Some patterns MUST precede others to prevent false matches:
#   - Compound (かつ/あり、) must come before count patterns like "1枚以上ある"
#     which would match part of a compound text and miss the full structure.
#   - Distinct names (名前が異なる) must come before count conditions since
#     both can appear in the same text ("名前が異なるメンバーが3人以上いる").
#   - Temporal count conditions ("このターン、～3回登場した") must precede
#     plain appearance conditions (登場) to extract time+count info.
#   - OR (か、) must precede movement conditions since "か、" also contains "移動".
#   - Position change must precede position keywords (センター etc) since it's
#     a more specific pattern about the change action, not position queries.
#
# Each _try_* function takes (text) and returns a complete condition dict or None.





# (parser_cascade / parser_effect_rules bind() injection lives in
# _bind_recursive_handlers() below — the one bind site.)


_condition_registry = PriorityRegistry("condition_rules")
for _ci, (_name, _rule) in enumerate(_CONDITION_FRONT_PRIORITY + _CONDITION_DISPATCH_ORDER):
    _condition_registry.register(_ci, _name, _rule)








# ======================================================================
# EFFECT DISPATCH — the one place the effect rules are registered, in the
# order they fire. Registration index IS the priority, so the order is read
# off this one list instead of inferred from scattered magic numbers.
#
# This reproduces the previous priorities exactly, which encoded:
#   -10  play_time_cost_set  (most specific shape; must win before the
#                             generic handlers mis-parse a play-time cost)
#    0..4   _EFFECT_RULES
#  100..147 _STRUCTURAL_EFFECT_RULES
# 10000..10005 the six trailing rules
#
# Ordering rule, if you add a rule: a NARROWER phrase must come before a
# broader one that would otherwise swallow it. Narrowest first.
# ======================================================================
# ----------------------------------------------------------------------
# Front-priority handlers live in parser_front.py (P3 extraction);
# imported at top, bind()ed in _bind_recursive_handlers() below. The
# registration list itself needs no bound names — it only stores the
# handler functions defined in parser_front.

# P4: named priority bands. Registration priority = band base + 10*index,
# so inserting a rule renumbers only its own band (and not even that, if
# inserted at a gap) instead of shifting every later rule's priority.
# Band 1000: narrow front handlers (explicit list order = priority order).
_EFFECT_FRONT_PRIORITY = [
    # Most specific: play-time costs must beat the generic cost/effect
    # handlers, which would otherwise mis-type 「プレイに際し…」.
    EffectPattern(action="custom", handler=_try_play_time_cost_set),
    # ver.1.09 (PL!HS-bp8-005): the cannot-play restriction. Top priority —
    # the generic かぎり duration rule would steal the sentence.
    EffectPattern(action="custom", handler=_try_cannot_play),
    # ver.1.09 (PL!-bp8-013-N): the success-zone score-total reference bonus.
    # Most specific — the generic score/modify handlers would claim
    # 「その合計の値を＋２する」 without the reference semantics.
    EffectPattern(action="custom", handler=_try_success_zone_score_ref),
    # ver.1.09 (PL!HS-bp8-007-P / PL!N-bp8-001-P): three BP08 sentences the
    # generic rules invert (起動できない → activate_ability) or silently drop
    # (under-member energy placement/return). Narrowest-first, ahead of the
    # generic move / restriction / activate_ability rules.
    EffectPattern(action="custom", handler=_try_start_ability_lock),
    EffectPattern(action="custom", handler=_try_energy_under_each_of_two_hosts),
    EffectPattern(action="custom", handler=_try_energy_return_then_draw),
    # ver.1.09 (PL!-bp8-020-L): a two-step 「Aする。そうしたとき、Bする」 whose
    # first leg the generic change_state rule collapses into a condition gate,
    # losing both the named character and the conditional second leg.
    EffectPattern(action="custom", handler=_try_activate_named_then_wait),
    # ver.1.09 (PL!HS-bp8-008-P ab#1): the sacrifice is an EFFECT leg, not a
    # condition. Must precede `_try_two_step_zone_move`, which claims every
    # 「Aする。そうしたとき、Bする」 sentence and would keep only the return.
    EffectPattern(action="custom", handler=_try_sacrifice_then_same_area_return),
    # ver.1.09 wave 10: the four parser-blocked 蓮ノ空 lives. All three effect
    # handlers must precede `_try_conditional` (p=57), `_try_shi_sequential`
    # (p=53) and `_try_implicit_sequential` (p=56), which would otherwise drop
    # the printed legs. Guards are exact printed phrases, so narrowest-first.
    EffectPattern(action="custom", handler=_try_self_live_return_then_discard_then_score),
    EffectPattern(action="custom", handler=_try_opponent_draw_choice),
    EffectPattern(action="custom", handler=_try_return_member_deploy_same_cost),
    # Optional discard payment → consequence (PL!N-sd2-010-SD2): the
    # generic parse dropped the discard leg, making the consequence free.
    EffectPattern(action="custom", handler=_try_optional_discard_then_consequence),
    # Look-and-select with a group-conditional grant tail
    # (PL!HS-sd1-002-SD): the generic parse leaks the tail into the
    # select filter and drops the grant.
    EffectPattern(action="custom", handler=_try_look_then_group_grant),
    # Ahead of every move handler: it owns a TWO-leg sentence the single-move
    # rules would otherwise claim, keeping the second leg and losing the first.
    EffectPattern(action="custom", handler=_try_two_step_zone_move),
    # Ahead of the generic conditional: the offer is an ACTION, so the generic
    # handler turns it into a gate and the consequence stops depending on it.
    EffectPattern(action="custom", handler=_try_optional_state_change_consequence),
    # かぎり-gated blade-count set (PL!HS-PR-044-PR): the generic duration
    # handler would claim the sentence and degrade it to `custom` (nested
    # parse_action cannot reach the band-4000 blade-count-set singleton).
    EffectPattern(action="custom", handler=_try_blade_count_set_duration),
]

# Band 4000: singleton rules after the structural table.
_EFFECT_SINGLETONS = [
    _EFFECT_BLADE_CONVERSION,
    _EFFECT_BLADE_SAME_THING_GAIN,
    _EFFECT_BLADE_EQUAL_GAIN,
    _EFFECT_BLADE_COUNT_SET,
    _EFFECT_RESTRICTION,
    # ver.1.09 additions: cannot-play restriction and the Snow halation
    # orange blade heart grant. Both sit after the generic restriction
    # pattern because their texts cannot reach it (no ウェイト/アクティブ
    # markers), and both would be stolen by broader rules if placed later.
    _EFFECT_CANNOT_PLAY,
    _EFFECT_GRANT_BLADE_HEART,
    _EFFECT_GLOBAL_MODIFIER,
]

# Band 2000 = *_EFFECT_RULES, band 3000 = *_STRUCTURAL_EFFECT_RULES.
_EFFECT_DISPATCH_ORDER = [
    *_EFFECT_FRONT_PRIORITY,
    *_EFFECT_RULES,
    *_STRUCTURAL_EFFECT_RULES,
    *_EFFECT_SINGLETONS,
]

# Stable, searchable name for a registered rule, in descending order of how
# well it identifies the phrase:
#   handler — structural rules are `EffectPattern(handler=_try_x)` wrappers,
#             so the phrase they recognise lives on the HANDLER's __name__;
#             asking the wrapper alone left 49 of 50 named `structural_rule_N`.
#   setter  — declarative rules are identified by the field-populator they
#             delegate to, which is unique per rule where the action is not.
#   action  — last resort before a positional index, so no rule is ever
#             identified only by where it happens to sit in the list.
_effect_registry = PriorityRegistry("effect_rules")
for _band_base, _band in (
    (1000, _EFFECT_FRONT_PRIORITY),
    (2000, _EFFECT_RULES),
    (3000, _STRUCTURAL_EFFECT_RULES),
    (4000, _EFFECT_SINGLETONS),
):
    for _bi, _rule in enumerate(_band):
        _prio = _band_base + 10 * _bi
        _effect_registry.register(_prio, _rule_name(_rule, f"effect_rule_{_prio}"), _rule)

def _normalize_parsed_effect(effect, original_text=None):
    # P2 — ORDER IS LOAD-BEARING. The steps below run in this sequence and
    # later steps consume earlier steps' output (typing before enrichment,
    # splits before folds, restores after splits, baton-touch attach last
    # among the text-keyed steps). Reordering silently undoes an earlier
    # pass; there is no structural guard. When adding a step, insert it at
    # its phase below and update this list in the same change:
    #   1. walk/collapse, leaked-group strip, replacement/count typing
    #   2. gain enrichment + gain-target unleak, live-total marking
    #   3. gain-heart split + chosen-heart/distinct-name restores
    #   4. dynamic-count canonicalize, walk-splits, shuffle folds
    #   5. parallel-pick split, position/member-count typing
    #   6. character enrichment (+ named-character exclusion), same-name/
    #      activated marking, resource clean
    #   7. mid-sentence duration stamp, under-card gain mark
    #   8. baton-touch-from-group condition attach (text-keyed, late)
    #   9. placement-source inference, implicit cost pick, sono-member bind,
    #      property-negation split, sequential-leg dedupe
    if not effect or not isinstance(effect, dict):
        return effect
    _full_text = effect.get("text") or original_text or ""
    effect = _walk(effect, _full_text, original_text, original_text)
    effect = _collapse_position_changes(effect)
    # Strip leaked group from draw that doesn't contain the group in its own text.
    # Exception: per_unit_type="discard" draws (「バトンタッチによって控え室に置かれた
    # 『X』のメンバーカード1枚につき、カードを1枚引く」, Q-pb2-000). Their text is
    # stored as the tail AFTER「につき」, so the group can never appear in it —
    # yet the group legitimately defines WHICH discarded cards count.
    def _strip_leaked_draw_g(node):
        for current in iter_dict_nodes(node):
            if (
                current.get("action") == "draw_card"
                and current.get("group_names")
                and current.get("per_unit_type") != "discard"
            ):
                txt = current.get("text") or ""
                if not any(g in txt for g in current["group_names"]):
                    current.pop("group_names", None)
    # P2: the step sequence as DATA. Order is load-bearing (see the phase
    # list at the function head); modes: "inplace" mutates in place,
    # "walk" returns the new tree, "src1"/"src2" take the source-text
    # snapshot captured at the marked points (the original code recomputed
    # `src` exactly twice — before the duration/under-card stamps, and
    # again before the baton-touch attach — and the snapshots are kept).
    _src1 = original_text or effect.get("text", "") or ""
    _steps = [
        ("strip_leaked_draw_g", _strip_leaked_draw_g, "inplace"),
        ("type_replacement_appearance", _type_replacement_appearance, "inplace"),
        ("type_count_as_multiple", _type_count_as_multiple, "inplace"),
        ("enrich_gain_abilities", _enrich_gain_abilities, "inplace"),
        ("unleak_gain_ability_target", _unleak_gain_ability_target, "inplace"),
        ("propagate_elided_condition_location", _propagate_elided_condition_location, "inplace"),
        ("mark_live_total_score", _mark_live_total_score, "inplace"),
        ("mark_live_total_clamp", _mark_live_total_clamp, "src1"),
        ("mark_success_pile_difference", _mark_success_pile_difference, "inplace"),
        ("split_gain_ability_heart", _split_gain_ability_heart, "inplace"),
        ("restore_chosen_heart_gain", _restore_chosen_heart_gain, "inplace"),
        ("restore_distinct_names_condition", _restore_distinct_names_condition, "inplace"),
        ("canonicalize_dynamic_counts", _canonicalize_dynamic_counts, "inplace"),
        ("fix_surplus_heart_per_unit", _fix_surplus_heart_per_unit, "src1"),
        ("fix_score_increase_cap", _fix_score_increase_cap, "src1"),
        ("fix_distinct_cost_per_unit", _fix_distinct_cost_per_unit, "src1"),
        ("walk_split_mixed", _walk_split_mixed, "walk"),
        ("walk_split_look", _walk_split_look, "walk"),
        ("fold_select_shuffle_deck_bottom", _fold_select_shuffle_deck_bottom, "walk"),
        ("fold_discard_shuffle_deck_bottom", _fold_discard_shuffle_deck_bottom, "walk"),
        ("split_parallel_picks", _split_parallel_picks, "walk"),
        ("type_position_target_member_gains", _type_position_target_member_gains, "walk"),
        ("type_member_count_gain_target", _type_member_count_gain_target, "walk"),
        ("mark_same_name_success_zone_selects", _mark_same_name_success_zone_selects, "walk"),
        ("enrich_characters", _enrich_characters, "inplace"),
        ("fix_named_character_exclusion", _fix_named_character_exclusion, "inplace"),
        ("mark_activated_this_turn_nodes", _mark_activated_this_turn_nodes, "inplace"),
        ("clean_gain_resource", _clean_gain_resource, "inplace"),
        ("fix_select_self_and_other", _fix_select_self_and_other, "inplace"),
        ("stamp_mid_sentence_duration", _stamp_mid_sentence_duration, "src1"),
        ("mark_under_card_gain", _mark_under_card_gain, "src1"),
        ("attach_baton_touch_from_group_condition", _attach_baton_touch_from_group_condition, "src2"),
        ("infer_baton_placement_source", _infer_baton_placement_source, "inplace"),
        ("insert_implicit_single_member_cost_pick", _insert_implicit_single_member_cost_pick, "inplace"),
        ("bind_sono_member_condition", _bind_sono_member_condition, "inplace"),
        ("split_property_negation", _split_property_negation, "inplace"),
        ("dedupe_sequential_leg_conditions_tree", _dedupe_sequential_leg_conditions_tree, "inplace"),
    ]
    for _step_name, _step_fn, _step_mode in _steps:
        if _step_mode == "walk":
            effect = _step_fn(effect)
        elif _step_mode == "src1":
            _step_fn(effect, _src1)
        elif _step_mode == "src2":
            _src2 = original_text or effect.get("text", "") or ""
            # baton-touch attach (late, text-keyed): "attach as gating
            # condition, strip leaked trigger/group off action steps".
            if "からバトンタッチして登場した場合" in _src2:
                _step_fn(effect, _src2)
        else:
            _step_fn(effect)
    return effect


# ======================================================================
# RECURSIVE-HANDLER INJECTION — the one bind() site
# ======================================================================
# The extracted handler bands (parser_front / parser_text / parser_condh /
# parser_cascade / parser_effect_rules / parser_finalize / parser_perunit
# and card_overrides) implement _try_* handlers that recurse into this
# module's parse_ability / parse_effect / parse_condition / parse_action
# (plus a few parser-local helpers). They cannot import this module —
# this module imports them — so each exposes a bind() that stores the
# callables in its own module globals, and this function injects them,
# once, here, where every name exists.
#
# Why one late site is safe: bind() only stores function objects, and
# nothing in any bound module calls a bound name at import time —
# registries store handler functions, dispatch happens at parse time.
# (This replaces five scattered call sites that sat next to whatever
# name each band happened to need first; the scattering was the mess,
# not the injection.) Adding a band = importing its bind alias at the
# top of this file and adding one block below. Regen must stay
# zero-diff: injection has no output of its own.


def _bind_recursive_handlers():
    _bind_text_handlers(parse_condition_fn=parse_condition)
    _bind_condh_handlers(
        parse_condition_fn=parse_condition, parse_effect_fn=parse_effect
    )
    _bind_cascade_handlers(
        parse_action_fn=parse_action,
        parse_condition_fn=parse_condition,
        parse_effect_fn=parse_effect,
    )
    _bind_effect_rules_handlers(
        parse_ability_fn=parse_ability,
        parse_action_fn=parse_action,
        parse_effect_fn=parse_effect,
    )
    _bind_front_handlers(
        parse_action_fn=parse_action,
        parse_condition_fn=parse_condition,
        parse_effect_fn=parse_effect,
        is_real_condition_fn=_is_real_condition,
    )
    _bind_finalize_handlers(
        parse_ability_fn=parse_ability,
        parse_effect_fn=parse_effect,
        normalize_parsed_effect_fn=_normalize_parsed_effect,
        card_property_from_icons_fn=_card_property_from_icons,
        check_ability_gain_from_text_fn=_check_ability_gain_from_text,
        mark_activated_this_turn_fn=_mark_activated_this_turn,
        parse_condition_fn=parse_condition,
        try_implicit_sequential_fn=_try_implicit_sequential,
        parse_action_fn=parse_action,
    )
    _bind_perunit_handlers(
        parse_action_fn=parse_action,
        parse_condition_fn=parse_condition,
        parse_effect_fn=parse_effect,
        look_and_select_fn=_try_look_and_select,
        normalize_wire_enums_fn=_normalize_wire_enums,
    )
    _bind_card_overrides_handlers(
        parse_action_fn=parse_action,
        parse_condition_fn=parse_condition,
        parse_effect_fn=parse_effect,
    )


_bind_recursive_handlers()


class _FinalizationPipeline:
    def _apply_card_specific_overrides(self, data):
        # card_overrides is top-imported (leaf module + bind()); no lazy
        # import needed any more.
        apply_card_overrides(data)

    def _validate_structured_output(self, data):
        for ability in data.get("unique_abilities", []):
            effect = ability.get("effect")
            if isinstance(effect, dict):
                _validate_effect(effect, ability.get("full_text", ""))
                _strip_self_appearance_card_type(effect)

    def _normalize_generated_metadata(self, data):
        data["_warning"] = (
            "DO NOT EDIT THIS MANUALLY. Run cards/ability_extraction/extract_card_abilities.py to regenerate."
        )
        _clean_per_unit_source(data["unique_abilities"])
        # Run last, over the FINAL tree, so no later pass can re-add what it strips.
        # PL!-pb2-042-L's centre clause had inherited `location: revealed_cards`
        # from the clause before it; the earlier in-parse call sites ran before the
        # child clauses were given their location and so did nothing.
        for ability in data["unique_abilities"]:
            _drop_unsupported_child_location(ability)
        # AFTER every fix-up and override, so a needle written by a late pass is
        # squashed too. Canonicalises name needles once, here, so the engine can
        # compare them against `Card::name_key` with no runtime normalisation.
        # No-op on the current corpus; see `squash_name_needles`.
        squash_name_needles(data["unique_abilities"])
        # Last, like the other wire-shape passes: emit costs in the effect
        # dialect so the compiler's cost-alias rewrite has nothing to do.
        for ability in data["unique_abilities"]:
            _normalize_cost_shape(ability.get("cost"))
            _normalize_wire_enums(ability.get("cost"))
            _normalize_wire_enums(ability.get("effect"))
            _dedupe_trigger_event(ability.get("cost"))
            _dedupe_trigger_event(ability.get("effect"))

    def run(self, data):
        # P2: the per-ability finalization sequence as DATA (mirrors the
        # `_steps` table in `_normalize_parsed_effect`). Order is load-bearing:
        # condition enrichment must attach `card_property` before the
        # negation/split fixes read it, and the gain split must precede the
        # spurious-sequential cleanup. Each step takes
        # (ability, effect, condition, triggerless_text).
        _steps = (
            (
                "prefix_condition_reparse",
                lambda ab, eff, cond, tt: _prefix_condition_reparse(ab, eff, cond),
            ),
            ("both_target_to_self", lambda ab, eff, cond, tt: _fix_both_target_to_self(cond)),
            ("infer_effect_action", lambda ab, eff, cond, tt: _infer_effect_action(eff)),
            (
                "fix_condition_enrichment",
                lambda ab, eff, cond, tt: _fix_condition_enrichment(eff, tt),
            ),
            ("fix_primary_negation", lambda ab, eff, cond, tt: _fix_primary_negation(eff)),
            (
                "fix_compound_gain_split",
                lambda ab, eff, cond, tt: _fix_compound_gain_split(eff, cond, tt),
            ),
            (
                "fix_spurious_sequential_change_state",
                lambda ab, eff, cond, tt: _fix_spurious_sequential_change_state(eff),
            ),
            ("fix_auto_condition", lambda ab, eff, cond, tt: _fix_auto_condition(ab, eff, tt)),
            (
                "stamp_allow_occupied_stage",
                lambda ab, eff, cond, tt: _stamp_allow_occupied_stage(eff),
            ),
        )
        for ability in data["unique_abilities"]:
            effect = ability.get("effect")
            if isinstance(effect, dict):
                condition = effect.get("condition")
                triggerless_text = ability.get("triggerless_text", "")
                for _step_name, _step_fn in _steps:
                    _step_fn(ability, effect, condition, triggerless_text)
        _repair_corpus(data)
        self._apply_card_specific_overrides(data)
        self._validate_structured_output(data)
        self._normalize_generated_metadata(data)
        return data


def process_abilities(data: Dict[str, Any]) -> Dict[str, Any]:
    return _FinalizationPipeline().run(data)


# Semantic validation cluster moved to parser_validate.py (P3).



def _list_rules() -> None:
    """Dump every registered rule across all four parse layers. Useful for
    seeing the whole phrase → shape mapping at once. (Body in
    parser_reports.py, P3 extraction; registries passed explicitly.)"""
    from parser_reports import list_rules

    list_rules(_COST_HANDLERS, _effect_registry, _condition_registry)


# NOTE: there is no import cycle left to dodge. parser_rules and
# card_overrides import only leaf modules; the handler bands take the
# recursive entries via _bind_recursive_handlers() above. If you find
# yourself reaching for a call-time `from parser import …` to break an
# ImportError, the fix is to move the needed helper into the leaf module
# that owns its vocabulary — not to add another lazy import.

if __name__ == "__main__":
    # --list-rules prints Japanese rule text with em dashes; on a cp932
    # console that raised UnicodeEncodeError mid-dump (the dump is the
    # debugging tool — it must not die halfway). Same lossless-console
    # treatment as tests/_runner.py.
    _reconfigure = getattr(sys.stdout, "reconfigure", None)
    if _reconfigure is not None:
        _reconfigure(errors="replace")
    if "--list-rules" in sys.argv:
        _list_rules()
        sys.exit(0)
    from extract_card_abilities import main

    main()
