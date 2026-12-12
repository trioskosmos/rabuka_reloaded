"""Validation tables + structural validators extracted from parser.py (P3).

Leaf module: imports nothing from parser, so parser can import it at the
top with the other sibling modules. Behaviour is verbatim from the former
parser.py block (regen-hash identical after the move).
"""

import re
from typing import Callable, NamedTuple, Tuple

from parser_utils import HEART_ICON
from parser_vocab import _heart_ids_in_order

# Required field validators per action type.
# Only list fields the engine cannot default: count falls back to
# count_or(1)/dynamic_count/all paths, and modify_required_hearts reads
# value_or_count (value OR count), so requiring "count" there was a false
# positive that drowned the real signals.
_VALIDATORS = {
    "gain_resource": {"required": ["resource"]},
    "move_cards": {"required": ["source", "destination"]},
    "modify_score": {"required": ["operation", "value"]},
    "modify_required_hearts": {"required": ["heart_colors"]},
    "change_state": {"required": ["state_change"]},
}

# Known action names that the Rust engine and bytecode compiler accept.
# Anything not in this set will trigger a warning during extraction.
_KNOWN_ACTIONS = {
    "activate_ability",
    "change_state",
    "choose_target_player",
    "conditional_on_optional",
    "replacement_appear_wait",
    "count_as_multiple",
    "conditional_on_result",
    "discard_until_count",
    "do_nothing",
    "draw_card",
    "draw_until_count",
    "gain_ability",
    "gain_ability_from_source",
    "gain_resource",
    # ver.1.09 (PL!-bp8-023 Snow halation): ActionType::GrantBladeHeart is
    # implemented by execute_grant_blade_heart / dispatch.rs; leaving it out of
    # the whitelist made every extraction print a spurious "Unknown action type".
    "grant_blade_heart",
    "invalidate_ability",
    "look_at",
    "modify_cost",
    "modify_required_hearts",
    "modify_required_hearts_global",
    "modify_score",
    "modify_yell_count",
    "modify_yell_source",
    "move_cards",
    "pay_energy",
    "perform_yell",
    "place_energy_under_member",
    "play_baton_touch",
    "position_change",
    "re_yell",
    "reduce_live_card_set_limit",
    "repeat_procedure",
    "restriction",
    "reveal",
    "reveal_until_live_card",
    "select",
    "select_cards",
    "select_number",
    "set_blade_count",
    "set_blade_type",
    "set_card_identity",
    "set_heart_type",
    "transform_heart_colors",
    "specify_heart_color",
    "suppress_ability_trigger",
    "conditional_alternative",
    # Compound / structural types
    "sequential",
    "choice",
    "look_and_select",
    # Legacy / alias names accepted by the engine
    "draw",
    "look",
    "reveal_effect",
    "modify_required_hearts_success",
    "set_cost",
    "set_cost_to_use",
    "activation_cost",
    "activation_restriction",
    "all_blade_timing",
    "shuffle",
    "custom",
    # Special / internal
    "conditional_optional",
    "set_card_identity_all_regions",
}

# Known condition types that the Rust engine and bytecode compiler accept.
_KNOWN_CONDITIONS = {
    "card_count_condition",
    "location_condition",
    "comparison_condition",
    "group_condition",
    "movement_condition",
    "temporal_condition",
    "appearance_condition",
    "state_condition",
    "energy_state_condition",
    "position_condition",
    "or_condition",
    "and_condition",
    "end_condition",
    "highest_cost_on_stage_condition",
    "state_change_condition",
    "card_blade_condition",
    "all_cost_comparison_condition",
    "ability_filter_condition",
    "has_moved",
    "not_moved",
    "opponent_live_success",
    "no_excess_heart",
    # Compound / structural
    "compound",
    "or_condition",
    # Legacy / alias names
    "both_condition",
    "complex_condition",
    "otherwise_condition",
    "action_success_condition",
    "revealed_condition",
    "member_state",
    "zone_placement_condition",
    "position_change_condition",
    "opponent_choice_condition",
    "any_of_condition",
    "all_revealed_match_heart_color",
    "stage_members_share_heart_colour",
    "score_threshold_condition",
    "choice_condition",
}


def _validate_condition_types(cond, context=""):
    """Recursively validate condition types."""
    if not isinstance(cond, dict):
        return
    ctype = cond.get("type", "")
    if not ctype or ctype not in _KNOWN_CONDITIONS:
        raise ValueError(
            f"Unsupported condition type {ctype!r} in {context or '(root)'}"
        )
    for key in ("cause", "condition"):
        nested = cond.get(key)
        if nested is not None:
            if isinstance(nested, list):
                for sub in nested:
                    _validate_condition_types(sub, context)
            else:
                _validate_condition_types(nested, context)
    for sub in cond.get("conditions", []):
        _validate_condition_types(sub, context)


def _validate_effect(eff, context=""):
    """Check required fields, known action names, and condition types. Non-fatal warnings."""
    import logging

    _log = logging.getLogger("parser")
    if not isinstance(eff, dict):
        return
    action = eff.get("action", eff.get("type", ""))
    if action and action not in _KNOWN_ACTIONS:
        _log.warning("Unknown action type '%s' in %s", action, context or "(root)")

    rules = _VALIDATORS.get(action)
    if rules:
        for field in rules["required"]:
            if field not in eff or eff[field] is None:
                _log.warning(
                    "Action '%s' missing required field '%s' in %s",
                    action,
                    field,
                    context or "(root)",
                )

    cond = eff.get("condition")
    if cond is not None:
        _validate_condition_types(cond, context)
    # Also check alternative_condition, choice_condition
    for cond_key in (
        "alternative_condition",
        "choice_condition",
        "result_condition",
        "activation_condition_parsed",
    ):
        sub_cond = eff.get(cond_key)
        if isinstance(sub_cond, dict):
            _validate_condition_types(sub_cond, context)

    for sub_key in (
        "actions",
        "options",
        "primary_effect",
        "followup_action",
        "optional_action",
        "conditional_action",
        "look_action",
        "select_action",
        "opponent_action",
    ):
        sub = eff.get(sub_key)
        if isinstance(sub, dict):
            _validate_effect(sub, context)
        elif isinstance(sub, list):
            for item in sub:
                _validate_effect(item, context)


def _enrich_effect_type(effect, triggerless=""):
    """Extract heart colors from ability text after parsing.
    This is called by the extraction pipeline (extract_card_abilities.py)
    to patch a parser gap: heart_colors not propagated to conditions."""
    if effect is None:
        return
    heart_colors = _heart_ids_in_order(triggerless)
    # Never patch heart_colors onto a gain_resource effect. Heart-gain colors
    # must come from the parser's multiset logic (one token per granted heart);
    # the full-text heart icons here belong to a CONDITION/requirement clause
    # (e.g. "heart01..06がすべてある場合、ブレードを得る") and would otherwise
    # leak onto the gain.
    if (
        heart_colors
        and "heart_colors" not in effect
        and effect.get("action") != "gain_resource"
    ):
        effect["heart_colors"] = heart_colors
    if "heart_colors" in effect and "condition" in effect:
        cond = effect["condition"]
        if (
            isinstance(cond, dict)
            and cond.get("type") == "location_condition"
            and "heart_colors" not in cond
            and not cond.get("check_self")
        ):
            cond["heart_colors"] = effect["heart_colors"]


def _json_has(obj, pred):
    """Recursively check if any nested dict/list satisfies pred."""
    if isinstance(obj, dict):
        if pred(obj):
            return True
        for v in obj.values():
            if _json_has(v, pred):
                return True
    elif isinstance(obj, list):
        for item in obj:
            if _json_has(item, pred):
                return True
    return False


def _json_has_action(obj, action_str):
    return _json_has(
        obj, lambda d: isinstance(d, dict) and d.get("action") == action_str
    )


def _json_has_field(obj, field, value=None):
    def check(d):
        if not isinstance(d, dict):
            return False
        if field not in d:
            return False
        if value is not None:
            return d[field] == value
        return True

    return _json_has(obj, check)


def _match_in_quotes(text, m):
    """Matched text inside 「」 quotes is probably an ability name, not effect context."""
    start = text.rfind("「", 0, m.start())
    end = text.find("」", m.end())
    return start != -1 and end != -1 and m.start() > start and m.end() < end


def _match_in_parens(text, m):
    """Matched text inside parenthetical clauses ( ... ) is game-rule reminder
    text, not actual card effect. Checks both ASCII and full-width parens."""
    for o, c in [("(", ")"), ("（", "）")]:
        before = text[: m.start()]
        after = text[m.end() :]
        last_open = before.rfind(o)
        if last_open == -1:
            continue
        between = before[last_open + 1 :]
        if c in between:
            continue
        next_close = after.find(c)
        if next_close != -1:
            return True
    return False


def _report_semantic_issue(all_issues, seen_by_rule, rule_name, cards, i, trigger, snippet, desc):
    """Append a semantic issue with per-rule+cards dedup.

    Unifies the dozen copy-pasted `dedup_key` blocks across the structural
    checks and the regex-rule loop below."""
    dedup_key = (rule_name, frozenset(cards) if cards else i)
    if dedup_key not in seen_by_rule:
        seen_by_rule[dedup_key] = True
        all_issues.append((rule_name, cards, trigger, snippet, desc))


def _check_change_state_energy_type(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # change_state: energy needs card_type=energy_card
    if (
        eff.get("action") == "change_state"
        and "エネルギー" in t
        and "メンバー" not in t
    ):
        if eff.get("card_type") != "energy_card":
            all_issues.append(
                (
                    "energy_card_type",
                    cards,
                    trigger,
                    t[
                        max(0, t.find("エネルギー") - 10) : t.find("エネルギー")
                        + 30
                    ],
                    "energy change_state without card_type=energy_card",
                ),
            )


def _check_move_cards_cost_limit(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # move_cards: cost_limit in text but not in effect
    if eff.get("action") == "move_cards" and re.search(r"コスト\d+", t):
        has_cl = (
            eff.get("cost_limit") is not None
            or eff.get("cost_limit_min") is not None
            or eff.get("cost_limit_max") is not None
            or eff.get("cost_limit_operator") is not None
        )
        if not has_cl:
            cond = eff.get("condition") or {}
            has_cl = (
                cond.get("cost_limit") is not None
                or cond.get("cost_limit_min") is not None
                or cond.get("cost_limit_max") is not None
            )
        if not has_cl:
            _report_semantic_issue(
                all_issues,
                seen_by_rule,
                "cost_limit",
                cards,
                i,
                trigger,
                t[max(0, t.find("コスト") - 10) : t.find("コスト") + 30],
                "'コスト' referenced in text but no cost_limit in effect or condition",
            )


def _check_look_select_reveal_hearts(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # look_and_select: heart_colors on select parent but not on reveal sub-action
    if eff.get("action") == "look_and_select":
        sa = eff.get("select_action")
        if sa and isinstance(sa, dict):
            for act in sa.get("actions", []):
                if (
                    isinstance(act, dict)
                    and act.get("action") == "reveal"
                    and not act.get("heart_colors")
                ):
                    if sa.get("heart_colors"):
                        _report_semantic_issue(
                            all_issues,
                            seen_by_rule,
                            "reveal_heart_colors",
                            cards,
                            i,
                            trigger,
                            t[:60],
                            "heart_colors on select parent but not on reveal sub-action",
                        )


def _check_sequential_sub_patterns(sub, j, acts, cards, i, trigger, all_issues, seen_by_rule):
    if sub.get("action") in ("specify_heart_color", "reveal"):
        if sub.get("group_names"):
            dedup_key = (
                f"leaked_group_names[{j}]",
                frozenset(cards) if cards else i,
            )
            if dedup_key not in seen_by_rule:
                seen_by_rule[dedup_key] = True
                all_issues.append(
                    (
                        "leaked_group_names",
                        cards,
                        trigger,
                        f"[{j}] action={sub['action']} group_names={sub['group_names']}",
                        f"sub-action '{sub['action']}' has leaked group_names={sub['group_names']}",
                    ),
                )
    if sub.get("action") == "select_cards" and sub.get("discard_remaining"):
        for k in range(j + 1, len(acts)):
            if (
                isinstance(acts[k], dict)
                and acts[k].get("action") == "move_cards"
            ):
                dedup_key = (
                    f"discard_remaining_conflict[{j},{k}]",
                    frozenset(cards) if cards else i,
                )
                if dedup_key not in seen_by_rule:
                    seen_by_rule[dedup_key] = True
                    all_issues.append(
                        (
                            "discard_remaining_conflict",
                            cards,
                            trigger,
                            f"[{j}] select_cards discard_remaining + [{k}] move_cards",
                            f"select_cards with discard_remaining=True conflicts with explicit move_cards at [{k}]",
                        ),
                    )
                    break
    if sub.get("condition") and j > 0:
        prev = acts[j - 1]
        if isinstance(prev, dict) and prev.get("condition"):
            prev_text = prev["condition"].get("text")
            cur_text = sub["condition"].get("text")
            if prev_text and cur_text and prev_text == cur_text:
                if not sub["condition"].get("cache"):
                    # shared_condition_no_cache is an optimization hint, not a correctness issue
                    pass


def _check_sequential_patterns(eff, cards, i, trigger, all_issues, seen_by_rule):
    # Structural validation: sequential action patterns
    if eff.get("action") == "sequential":
        acts = eff.get("actions", [])
        for j, sub in enumerate(acts):
            if not isinstance(sub, dict):
                continue
            _check_sequential_sub_patterns(sub, j, acts, cards, i, trigger, all_issues, seen_by_rule)


def _check_structural_semantics(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    """Non-regex structural checks for one ability entry.

    The dispatcher for every structural check, so adding one is a line here
    rather than a fourth argument list to remember at the call site.
    """
    _check_change_state_energy_type(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_move_cards_cost_limit(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_look_select_reveal_hearts(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_sequential_patterns(eff, cards, i, trigger, all_issues, seen_by_rule)


class SemanticRule(NamedTuple):
    """One "did the parser actually handle this phrase?" check.

    `pattern` matches the ability text; a hit outside quotes and parentheses is
    a candidate mechanic. `handled` receives (ability_entry, effect) and returns
    True when the parsed JSON already represents it — False is the reportable
    case, and means the phrase survived parsing with nothing standing for it.
    """

    name: str
    pattern: str
    handled: Callable[[dict, dict], bool]
    description: str


def _validate_semantic(abilities):
    """Validate parsed JSON against text patterns to find missing mechanics.

    Returns a list of issues: (rule_name, cards, trigger, snippet, desc).
    """
    # The rules are grouped by what they are about rather than by where the
    # phrase sits in the text, so a mechanic can be found by its family. The
    # order of this tuple does not affect the report: _print_semantic_report
    # groups hits by rule name and prints in its own priority order.
    RULES: Tuple[SemanticRule, ...] = (
        # ═══ Counting, selection and repetition ═══
        # Scaling sense only ("…1枚/1人/1つにつき"); "各グループ名につき" is
        # per-group selection inside look_and_select, not a count multiplier.
        SemanticRule(
            "per_unit",
            r"[枚人つ個]につき",
            lambda e, eff: _json_has_field(eff, "per_unit", True)
            or _json_has_field(eff, "dynamic_count")
            or _json_has_field(eff, "type", "dynamic_count"),
            "Per-unit scaling (につき) but no per_unit/dynamic_count structure",
        ),
        SemanticRule(
            "select_number",
            r"(数を選ん|[数数字]を[選選え])",
            lambda e, eff: _json_has_action(eff, "select_number")
            or _json_has_field(eff, "action", "select"),
            "Text says 'choose a number' but no select_number action found",
        ),
        SemanticRule(
            "distinct_name",
            r"(カード名の異なる|カード名が異なる|名前の異なる|名前が異なる|異なるカード名)",
            # 「名前の異なる」 frequently modifies the COST, not the effect:
            # PL!-pb2-018-P＋ 矢澤にこ is
            # 「手札の名前の異なる『BiBi』のメンバーカードを3枚控え室に置いてもよい：…」 — the
            # `distinct: "card_name"` lives on the cost node and the effect is the 「…」 that
            # follows. Reading only the effect reported a missing mechanic that was in fact
            # expressed (and unenforced) on the cost.
            lambda e, eff: _json_has_field(eff, "distinct", "card_name")
            or _json_has_field(e.get("cost") or {}, "distinct", "card_name")
            # 「このメンバーと名前の異なる」 is satisfied by naming the source
            # instead of the set (Q281/Q282 米女メイ): copies count, same-name
            # cards do not. See _REFERENCE_NAME_MARKERS.
            or _json_has_field(eff, "exclude_by_name_source", "activating_card")
            or _json_has_field(
                e.get("cost") or {}, "exclude_by_name_source", "activating_card"
            ),
            "Distinct card names required but no distinct field on the effect or cost",
        ),
        SemanticRule(
            "reveal_until",
            r"(公開するまで|まで公開し続け|現れるまで)",
            lambda e, eff: _json_has_action(eff, "reveal_until_live_card")
            or _json_has_action(eff, "reveal_until_chosen_card"),
            "Reveal until condition but no reveal_until action",
        ),
        SemanticRule(
            "repeat_procedure",
            r"(繰り返す|まで繰り返|もう一度行う|再度)",
            lambda e, eff: _json_has_action(eff, "repeat_procedure")
            or _json_has_field(eff, "repeat_limit"),
            "Repeat/loop described but no repeat_procedure or repeat_limit",
        ),
        SemanticRule(
            "discard_until",
            r"(枚になるまで.*捨て|枚になるまで.*トラッシュ|枚になるまで.*墓地|になるまで捨て|になるまでトラッシュ)",
            lambda e, eff: _json_has_action(eff, "discard_until_count"),
            "Discard until hand size but no discard_until_count",
        ),
        SemanticRule(
            "draw_until_hand",
            r"(枚になるまで|になるまで)",
            lambda e, eff: _json_has_action(eff, "draw_until_count")
            or _json_has_action(eff, "discard_until_count"),
            "Until-hand-size action but no draw_until_count or discard_until_count",
        ),
        SemanticRule(
            "multiple_targets",
            r"(?:枚|人|体)(?:まで|.{0,15}?まで)",
            lambda e, eff: _json_has_field(eff, "multiple_targets")
            or _json_has_field(eff, "max")
            or _json_has_field(eff, "count")
            or _json_has_field(e.get("condition", {}), "operator")
            or _json_has_field(e.get("cost", {}), "max")
            or _json_has_field(e.get("cost", {}), "count"),
            "Multiple target count but no multiple_targets or max/count field",
        ),
        # ═══ Cost and payment ═══
        SemanticRule(
            "pay_energy_cost",
            r"(エネルギーを.*支払|エネルギー.*払う)",
            lambda e, eff: _json_has_action(eff, "pay_energy"),
            "Pay energy described but no pay_energy action",
        ),
        SemanticRule(
            "set_cost",
            r"(コストを.*変更|コストを.*増や|コストを.*減ら|コスト.*変え|支払うコスト)",
            lambda e, eff: _json_has_action(eff, "set_cost")
            or _json_has_action(eff, "modify_cost"),
            "Cost modification but no set_cost or modify_cost",
        ),
        SemanticRule(
            "state_change",
            r"(ウェイト|レスト|スタンド)(状態)?(にす|にで)(る|き)",
            lambda e, eff: _json_has_field(eff, "state_change")
            or _json_has_field(e.get("cost", {}), "state_change"),
            "State change described but no state_change field",
        ),
        SemanticRule(
            "shuffle",
            r"(シャッフルする|シャッフルして)",
            lambda e, eff: _json_has_action(eff, "shuffle")
            or _json_has_field(eff, "shuffle")
            or _json_has_field(e.get("cost", {}), "shuffle"),
            "Shuffle described but no shuffle action or flag",
        ),
        # ═══ Restrictions and negation ═══
        SemanticRule(
            "cannot_restriction",
            r"できない",
            lambda e, eff: _json_has_field(eff, "restriction_type")
            or _json_has_field(eff, "negation")
            or _json_has_field(eff, "conditional_negation")
            or _json_has_action(eff, "restriction"),
            "できない but no restriction/negation structure",
        ),
        SemanticRule(
            "restriction",
            r"(?<!支払)(?:ことが|を)?できない",
            lambda e, eff: _json_has_action(eff, "restriction")
            or _json_has_field(eff, "max_repeats"),
            "Restriction/cannot described but no restriction action or max_repeats",
        ),
        SemanticRule(
            "conditional_alt",
            r"(なかった場合|なければ|ない場合|なけれ|以外の場合)",
            lambda e, eff: _json_has_action(eff, "conditional_alternative")
            or _json_has_action(eff, "conditional_on_result")
            or _json_has_action(eff, "conditional_on_optional")
            or _json_has_field(eff, "negation")
            or _json_has_action(eff, "choice")
            or _json_has_field(
                (e.get("effect") or {}).get("condition") or {}, "operator"
            )
            or _json_has_field(eff, "no_excess_heart")
            or _json_has_action(eff, "position_change")
            or _json_has_field(eff, "otherwise_condition")
            # 「～の中にその色のハートがない場合」 is a negative CONDITION,
            # not a fallback action. 優木せつ菜 (PL!N-bp8-019-N) encodes it in a
            # nested compound condition inside a sequential step, so the old
            # top-level-only `condition.operator` probe missed it and reported
            # a phantom conditional_alternative regression.
            or _json_has_field(eff, "no_heart_color_from_choice")
            or _json_has_field(eff, "conditional_negation"),
            "Fallback/alternative (if not) but no conditional_alternative",
        ),
        SemanticRule(
            "invalidate_ability",
            r"(無効|発動しな|発動を防|無効にす|能力を.*失)",
            lambda e, eff: _json_has_action(eff, "invalidate_ability")
            or _json_has_action(eff, "suppress_ability_trigger"),
            "Ability nullification but no invalidate_ability or suppress_ability_trigger",
        ),
        # ═══ Card movement and zones ═══
        SemanticRule(
            "under_member",
            r"(?:この)?メンバーの下(?:に置|にあ|から|に置かれ)",
            lambda e, eff: _json_has_field(eff, "source", "under_member")
            or _json_has_field(eff, "destination", "under_member")
            or _json_has_action(eff, "place_energy_under_member")
            or _json_has_field(eff, "per_unit_source", "under_member")
            or _json_has_field(eff, "location", "under_member")
            or _json_has_field(eff, "source_location", "under_member")
            or _json_has_field(e.get("cost", {}), "destination", "under_member")
            or _json_has_field(e.get("cost", {}), "location", "under_member"),
            "Under-member operation but no under_member source/destination",
        ),
        SemanticRule(
            "energy_deck_to_zone",
            r"(エネルギー置き場|エネルギーデッキ)",
            lambda e, eff: _json_has_field(eff, "source", "energy_deck")
            or _json_has_field(eff, "destination", "energy_zone")
            or _json_has_field(eff, "destination", "energy_deck")
            or _json_has_action(eff, "place_energy_under_member")
            # Costs discriminate on `action`, never on `type` (289/289 of the
            # corpus). This branch used to test `cost["type"]`, so it could not
            # match anything and the 5 abilities whose ONLY energy-zone reference
            # is the activation cost (PL!N-bp5-012/-008, -bp7-004/-010,
            # -pb1-011) were reported as regressions on every run.
            or _json_has_action(e.get("cost", {}), "place_energy_under_member")
            or _json_has_field(e.get("cost", {}), "destination", "energy_deck")
            or _json_has_field(e.get("cost", {}), "source", "energy_zone")
            or _json_has_field(
                (e.get("effect") or {}).get("condition") or {},
                "location",
                "energy_zone",
            )
            # ver.1.09 (PL!N-bp8-005-P): a per-card cost aura scaled by the
            # ENERGY DECK encodes the zone as per_unit_location, not as a
            # source/destination. The engine reads it in compute_play_cost.
            or _json_has_field(eff, "per_unit_location", "energy_deck")
            or _json_has_field(eff, "per_unit_location", "energy_zone"),
            "Energy deck/zone operation but no energy_deck/energy_zone field",
        ),
        SemanticRule(
            "placement_order",
            r"(好きな順番|任意の順番|好きな順序|任意の順|好きな順)",
            lambda e, eff: _json_has_field(eff, "placement_order")
            or _json_has_field(e.get("cost", {}), "placement_order"),
            "Any-order placement but no placement_order field",
        ),
        # Energy returned to the energy deck must come from the zone. Covers both
        # effect moves and activation costs (エネルギーN枚を…デッキに置く：).
        # Engine defaults an empty source to discard, which never holds energy,
        # so a missing source makes the move silently no-op.
        SemanticRule(
            "energy_to_deck_source",
            r"エネルギー\d*枚をエネルギーデッキに置",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("action") == "move_cards"
                and d.get("destination") == "energy_deck"
                and bool(d.get("source")),
            )
            or _json_has(
                e.get("cost") or {},
                lambda d: isinstance(d, dict)
                and d.get("destination") == "energy_deck"
                and bool(d.get("source")),
            ),
            "Energy-to-energy-deck move but move/cost has no source "
            "(engine defaults empty source to discard, which never holds energy)",
        ),
        SemanticRule(
            "replacement_destination",
            r"成功ライブカード置き場に置く場合、代わりに",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("action") == "move_cards"
                and d.get("destination") == "success_live_zone",
            ),
            "Replacement effect but alternative move has no "
            "destination=success_live_zone",
        ),
        SemanticRule(
            "or_location",
            r"(?:成功)?ライブカード置き場(?:か(?!ら)|又は)",
            # Search the WHOLE condition tree, not just the top level. A 「AかB」 zone
            # clause is very often one leg of an AND — PL!-pb2-038-L 嵐のなかの恋だから is
            # 「このカードが自分のライブカード置き場か成功ライブカード置き場にあり、**かつ**
            # 自分のステージに2人の『μ's』のメンバーがいる場合」 — so the `locations` array
            # lives on a sub-condition and a top-level-only read reports a false positive.
            lambda e, eff: _json_has(
                eff.get("condition") or {},
                lambda d: isinstance(d, dict)
                and isinstance(d.get("locations"), list)
                and len(d["locations"]) >= 2,
            ),
            "OR location pattern but fewer than 2 locations anywhere in the condition",
        ),
        # ═══ Types, identity and conversion ═══
        SemanticRule(
            "blade_type",
            r"ブレード(?:として扱|とみな|treat)",
            lambda e, eff: _json_has_action(eff, "set_blade_type"),
            "Blade type conversion but no set_blade_type",
        ),
        SemanticRule(
            "heart_type",
            r"ハート(?:として扱|とみな|treat)",
            lambda e, eff: _json_has_action(eff, "set_heart_type")
            or _json_has_action(eff, "all_blade_timing"),
            "Heart type conversion but no set_heart_type",
        ),
        SemanticRule(
            "card_identity",
            r"(としても扱|として扱う|同一として扱|として見な)",
            # `count_as_multiple` is the correct mechanic for 「このカードは2枚として扱う」 —
            # it states the counting weight AND the card set it weights, where
            # `set_card_identity` would only swap group/heart identity. PL!-pb2-041-L
            # 春情ロマンティック parses to `count_as_multiple` with
            # `counted_by: ["lily white"]`, which is strictly more precise than the
            # alternative, so demanding `set_card_identity` here reports a false positive.
            lambda e, eff: _json_has_action(eff, "set_card_identity")
            or _json_has_action(eff, "all_blade_timing")
            or _json_has_action(eff, "set_heart_type")
            or _json_has_action(eff, "count_as_multiple"),
            "Card identity/card name treated as but no set_card_identity/count_as_multiple",
        ),
        SemanticRule(
            "all_blade",
            r"(ALLブレード|全てのブレード|任意の色のブレード|ALL blade)",
            lambda e, eff: _json_has_field(eff, "all_blade_timing")
            or _json_has_action(eff, "all_blade_timing")
            or _json_has_action(eff, "set_blade_type")
            or _json_has_field(eff, "card_property", "has_all_blade"),
            "ALL blade / any-color handling but no all_blade_timing",
        ),
        SemanticRule(
            "baton_touch",
            r"バトンタッチして登場",
            lambda e, eff: _json_has_field(eff, "baton_touch_trigger")
            or _json_has_field(eff, "baton_touch_source"),
            "Baton touch but no baton_touch_trigger or baton_touch_source",
        ),
        SemanticRule(
            "non_stackable",
            r"重複しない",
            lambda e, eff: _json_has_field(eff, "non_stackable"),
            "Non-stackable described but no non_stackable flag",
        ),
        # ═══ Card properties and filters ═══
        SemanticRule(
            "card_property",
            r"(ブレードハートを持|ブレードハートがない|スコアを持つ)",
            lambda e, eff: _json_has_field(eff, "card_property")
            or _json_has_field(e.get("cost", {}), "card_property")
            # ver.1.09 (PL!-bp8-023 Snow halation): a GRANT of a blade heart
            # is encoded as blade_type, not as a card_property filter. The
            # engine's execute_grant_blade_heart consumes it at yell time.
            or _json_has_field(eff, "blade_type"),
            "Card property (blade heart / score icon) but no card_property field",
        ),
        SemanticRule(
            "same_name",
            r"同じ名前",
            lambda e, eff: _json_has_field(eff, "same_name")
            or _json_has_field(eff.get("condition", {}), "same_name"),
            "Same name required but no same_name field",
        ),
        SemanticRule(
            "heart_content",
            rf"必要ハートに含まれる{HEART_ICON}が\d+",
            lambda e, eff: _json_has_field(eff, "heart_colors")
            and _json_has_field(eff, "count"),
            "Heart content pattern but missing heart_colors or count",
        ),
        SemanticRule(
            "exclude_self",
            r"(自分以外|自身以外|このカード以外|このメンバー以外|自分を除く)",
            lambda e, eff: _json_has_field(eff, "exclude_self")
            or _json_has_field(e.get("cost", {}), "exclude_self"),
            "Exclude self described but no exclude_self field",
        ),
        # ═══ Targeting, choice and turn state ═══
        SemanticRule(
            "both_targets",
            r"(お互い|両プレイヤー|相手と自分(?!の)|自分と相手(?!の)|両方(?!(?:とも|ある)))",
            lambda e, eff: _json_has_field(eff, "target", "both")
            or _json_has_field(eff, "comparison_target"),
            "Both players affected but no target='both'",
        ),
        SemanticRule(
            "opponent_choice",
            r"相手[はが].*[選選え]ぶ",
            lambda e, eff: _json_has_field(eff, "action_by", "opponent"),
            "Opponent chooses but no action_by: opponent",
        ),
        SemanticRule(
            "additional_yell",
            r"(追加で.*エール|エール.*追加|もう一度.*エール|さらに.*エール|追エール)",
            lambda e, eff: _json_has_action(eff, "perform_yell")
            or _json_has_action(eff, "re_yell")
            or _json_has_action(eff, "modify_yell_count"),
            "Additional Yell but no perform_yell or re_yell",
        ),
        SemanticRule(
            "per_group",
            r"各グループ",
            lambda e, eff: _json_has_field(eff, "per_group")
            or _json_has_field(eff, "per_group_count")
            or _json_has_field(eff, "per_unit_type"),
            "Per-group described but no per_group/per_group_count/per_unit_type field",
        ),
        SemanticRule(
            "look_at",
            r"(見てもよい|見ることができる|(?<!必要ハートを)確認する)",
            lambda e, eff: _json_has_action(eff, "look_at"),
            "Look at cards described but no look_at action",
        ),
        SemanticRule(
            "lose_resource",
            r"失う",
            lambda e, eff: _json_has_field(eff, "sign", "negative"),
            "Lose resource described but no sign: negative",
        ),
        # "ALL of the antecedent cards match" is either the moved set
        # (source=preceding_moved) or, when the preceding step REVEALED them,
        # the reveal pool (location=revealed_cards). Both use operator "=".
        SemanticRule(
            "all_preceding_match",
            r"それらがすべて",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("operator") == "="
                and (
                    (
                        d.get("type") == "card_count_condition"
                        and (
                            d.get("source") == "preceding_moved"
                            or d.get("location") == "revealed_cards"
                        )
                    )
                    # PL!S-pb2-020-N: 「それらがすべて同じユニット名を
                    # 持つカード」 is a comparison_condition over the
                    # preceding moved batch (distinct-unit count == 1).
                    or (
                        d.get("type") == "comparison_condition"
                        and d.get("source") == "preceding_moved"
                        and d.get("same_unit_name") is True
                    )
                ),
            ),
            "'それらがすべて' (all preceding cards match) but no "
            "card_count_condition with source=preceding_moved or "
            "location=revealed_cards + operator='='",
        ),
        # Engine evaluates temporal=this_turn + location=deck as
        # deck_refreshed_this_turn — anything else loses the mechanic.
        SemanticRule(
            "refresh_condition",
            r"リフレッシュし(?:ていた|た)場合",
            lambda e, eff: _json_has(
                eff.get("condition") or {},
                lambda d: isinstance(d, dict)
                and d.get("location") == "deck"
                and d.get("temporal") == "this_turn",
            ),
            "Deck-refresh condition but condition is not "
            "{location: deck, temporal: this_turn}",
        ),
        SemanticRule(
            "exact_count",
            r"ちょうど\d+(人|枚|つ)",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and (
                    (
                        d.get("operator") in ("=", "==")
                        and d.get("count") is not None
                    )
                    # blade-count filters encode ちょうど as blade_limit + "=="
                    or d.get("blade_limit_operator") in ("=", "==")
                ),
            ),
            "'ちょうどN' (exactly N) but no condition with operator '='",
        ),
        # 「この効果ではライブの合計スコアは０未満にならない」 → represented as
        # score_floor:0 / effect_constraint:"min:0" on the parent and on each
        # modify_score child.
        SemanticRule(
            "effect_self_clamp",
            r"この効果では.{0,20}ない",
            lambda e, eff: _json_has_field(eff, "score_floor", 0)
            or _json_has_field(eff, "effect_constraint", "min:0"),
            "Self-referential effect clamp (この効果では…) has no structural representation",
        ),
    )

    seen_by_rule = {}  # rule_name -> set of frozenset(cards)
    all_issues = []  # (rule_name, cards, trigger, snippet, desc)

    for i, entry in enumerate(abilities):
        t = entry.get("triggerless_text", "") or entry.get("full_text", "")
        eff = entry.get("effect") or {}
        if not t or not isinstance(eff, dict):
            continue
        cards = entry.get("cards", [])
        trigger = entry.get("triggers", "")

        for rule in RULES:
            for m in re.finditer(rule.pattern, t):
                # Skip matches inside quoted ability names (「」) — those are text
                # references, not actual mechanic descriptions.
                if _match_in_quotes(t, m):
                    continue
                # Skip matches inside parenthetical clauses ( ) / （） — those
                # are game-rule reminder text, not card effect descriptions.
                if _match_in_parens(t, m):
                    continue
                # Report the phrase only when the JSON has nothing standing for it.
                if not rule.handled(entry, eff):
                    start = max(0, m.start() - 20)
                    end = min(len(t), m.end() + 30)
                    _report_semantic_issue(
                        all_issues,
                        seen_by_rule,
                        rule.name,
                        cards,
                        i,
                        trigger,
                        t[start:end],
                        rule.description,
                    )

        # ─── Structural checks (not regex-based) ─────────────────────────
        _check_structural_semantics(eff, t, cards, i, trigger, all_issues, seen_by_rule)

    _print_semantic_report(all_issues, len(abilities))
    return all_issues


def _print_semantic_report(all_issues, total_abilities):
    """Print the grouped missing-mechanics report. Extracted from
    `_validate_semantic` so the validator reads as collect → report."""
    # Group by rule
    by_rule = {}
    for r in all_issues:
        by_rule.setdefault(r[0], []).append(r)

    print("=" * 80)
    print("MISSING MECHANICS ANALYSIS")
    print("=" * 80)
    print(f"\nTotal abilities checked: {total_abilities}")
    print(f"Total mismatches found: {len(all_issues)}")
    print(f"Unique rule types triggered: {len(by_rule)}")
    print()

    priority_order = [
        "select_number",
        "distinct_name",
        "opponent_choice",
        "reveal_until",
        "repeat_procedure",
        "discard_until",
        "draw_until_hand",
        "additional_yell",
        "under_member",
        "baton_touch",
        "non_stackable",
        "placement_order",
        "multiple_targets",
        "energy_deck_to_zone",
        "conditional_alt",
        "both_targets",
        "blade_type",
        "set_cost",
        "heart_type",
        "card_identity",
        "invalidate_ability",
        "exclude_self",
        "pay_energy_cost",
        "all_blade",
        "energy_card_type",
        "cost_limit",
        "shuffle",
        "restriction",
        "look_at",
        "per_group",
        "lose_resource",
        "same_name",
        "card_property",
        "reveal_heart_colors",
        "leaked_group_names",
        "discard_remaining_conflict",
    ]

    SEP = "-" * 60
    listed = set(priority_order)

    # Priority rules first, in the order above; anything that triggered but is
    # not listed follows, sorted by name. The two groups differ only in how
    # many example cards they show, so they print through one path.
    ordered = [(name, 10) for name in priority_order if name in by_rule]
    ordered += [(name, 5) for name in sorted(by_rule) if name not in listed]

    for rule_name, sample_size in ordered:
        entries = by_rule[rule_name]
        print(f"\n{SEP}")
        print(f">> {rule_name}  ({len(entries)} abilities)")
        print(f"   {entries[0][4]}")
        print(SEP)
        for _, cards, trigger, snippet, _ in entries[:sample_size]:
            card_str = cards[0] if cards else "(no card)"
            print(f"\n  CARD: {card_str}")
            if trigger:
                print(f"  TRIGGER: {trigger}")
            print(f"  TEXT: ...{snippet}...")

    print(f"\n\n{'=' * 80}")
    print("END OF MISSING MECHANICS REPORT")
    print(f"{'=' * 80}")

    print(f"  Validation complete: {len(all_issues)} issues found")
