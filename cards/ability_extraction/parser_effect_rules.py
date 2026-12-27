"""Effect rule tables for ability_extraction (P3 extraction, D62).

Leaf module: imports parser_utils / parser_defaults / parser_fields /
parser_cascade / parser_front only, plus lazy-delegate
parse_ability/parse_action/parse_effect from parser.py (X12). Band moved
line-identical from parser.py: _STRUCTURAL_EFFECT_RULES, the
_Effect_RULES registry rows and their _set_* setters, plus
_try_yell_source_modifier. Registration order is file order here,
exactly as in parser.py (the dispatch loop lives in parser.py).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    BLADE_ICON,
    EffectPattern,
    as_int,
    as_int_mixed,
    extract_all_quoted_names,
    iter_dict_nodes,
    make_sequential,
)
from parser_defaults import _fill_defaults
from parser_fields import extract_optional
from parser_cascade import (
    _set_blade_conversion,
    _set_blade_count_set,
    _set_blade_same_thing_gain,
    _set_cannot_play_fields,
    _set_global_modifier_fields,
    _set_grant_blade_heart_fields,
    _set_restriction_fields,
    _try_ability_activation,
    _try_activation_history_tiers,
    _try_activation_suffix,
    _try_answer_choice,
    _try_baton_touch_effect,
    _try_both_discard_until,
    _try_character_specific,
    _try_choice,
    _try_choose_self_opponent,
    _try_compound_select,
    _try_conditional,
    _try_conditional_alternative,
    _try_conditional_sequential,
    _try_cost_modification,
    _try_cost_set_from_reference,
    _try_duration_effect,
    _try_each_time,
    _try_energy_ahead_alternative,
    _try_furthermore,
    _try_heart_choice,
    _try_heart_select_reveal,
    _try_implicit_sequential,
    _try_kore_niyori_cascade,
    _try_kore_niyori_case,
    _try_kore_niyori_result,
    _try_look_and_select,
    _try_opponent_action,
    _try_opponent_after_conditional,
    _try_period_conditional,
    _try_play_baton_touch,
    _try_re_yell,
    _try_reveal_until_chosen_card,
    _try_reveal_until_live,
    _try_self_and_other,
    _try_sequential,
    _try_sequential_duration,
    _try_shi_sequential,
    _try_sou_shinakatta,
    _try_te_sequential,
    _try_unless_effect,
)
from parser_perunit import _try_per_unit
from parser_front import (
    _try_discard_hand_reactivate_optional,
    _try_discard_hand_recover_self_optional,
    _try_discard_live_and_member_optional,
    _try_discard_shuffle_to_bottom_optional,
    _try_self_to_deck_bottom_optional,
    _try_those_cards_add_hand_optional,
)

def parse_ability(*args, **kwargs):
    """Lazy delegate to parser.py's parse_ability (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_ability as _impl

    return _impl(*args, **kwargs)


def parse_action(*args, **kwargs):
    """Lazy delegate to parser.py's parse_action (X12)."""
    from parser import parse_action as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


_try_yell_source_modifier = EffectPattern(
    condition=lambda t: "エール" in t
    and "代わりに" in t
    and "行う" in t
    and ("デッキの上から" in t or "デッキの下から" in t)
    and re.search(r"エール.*?代わりに.*?(デッキの[上下]から|山札の[上下]から).*?行う", t)
    is not None,
    action="modify_yell_source",
    setter=lambda t, r: r.update(
        {
            "yell_source": "deck_bottom"
            if "デッキの下から" in t or "山札の下から" in t
            else "deck_top"
        }
    ),
)


# ====================================================================
# EFFECT HANDLER DEFINITIONS & DISPATCH
# ====================================================================
# The _STRUCTURAL_EFFECT_RULES list defines the priority-ordered effect rules.
# Each EffectPattern takes raw effect text and returns a parsed dict or None.
# The first match wins — ordering is CRITICAL.
#
# Key constraints:
#   - Per-unit (につき) must be checked early because it restructures text
#   - Conditional shapes (場合/そうした場合) must be checked before single actions
#   - Sequential patterns (その後) must be checked before _try_conditional
# ====================================================================


def _set_timing_condition_gain(text, result):
    match = re.search(
        r"このターン中にエリアを移動した(?:(?:全て|すべて)の)?(?:(.+?)の)?メンバー[は、]+(.+?)を得る",
        text,
    )
    if not match:
        return
    resource_text = match.group(2)
    blade_count = resource_text.count(BLADE_ICON)
    result["text"] = resource_text + "を得る"
    result["resource"] = "blade"
    result["count"] = blade_count
    result["card_type"] = "member_card"
    result["timing_condition"] = "moved_this_turn"
    result["target"] = "self"
    if re.search(r"このターン中にエリアを移動した(?:全て|すべて)の", text):
        result["all"] = True
    if match.group(1):
        result["group_names"] = [
            match.group(1).strip("｢「『　 ").rstrip("｣」』　 ")
        ]


_try_timing_condition_gain = EffectPattern(
    condition=lambda t: re.search(
        r"このターン中にエリアを移動した(?:(?:全て|すべて)の)?(?:(.+?)の)?メンバー[は、]+(.+?)を得る",
        t,
    )
    is not None
    and t.count(BLADE_ICON) > 0,
    action="gain_resource",
    setter=_set_timing_condition_gain,
)


def _parse_place_under_heart_copy(text):
    """The two legs of 「…下に置く。そうしたとき、元々持つハートと同じになる」.

    Returns (move, heart_text) when both legs are present and the placement
    really does parse as a move; None otherwise. Matcher and setter share this
    so "does this phrase match?" and "build the effect" can never disagree.
    """
    if "同じになる" not in text or "そうしたとき" not in text:
        return None
    separator = "そうしたとき、" if "そうしたとき、" in text else "そうしたとき"
    place_text, _, heart_text = text.partition(separator)
    place_text = place_text.strip()
    heart_text = heart_text.strip().lstrip("、")
    if "このメンバーの下に置く" not in place_text:
        return None
    if "元々持つハート" not in heart_text or "と同じになる" not in heart_text:
        return None
    move = parse_action(place_text)
    if not move or move.get("action") != "move_cards":
        move = parse_effect(place_text)
    if not isinstance(move, dict) or move.get("action") != "move_cards":
        return None
    return move, heart_text


def _matches_place_under_heart_copy(text):
    return _parse_place_under_heart_copy(text) is not None


def _set_place_under_heart_copy(text, result):
    move, heart_text = _parse_place_under_heart_copy(text)
    move.setdefault("destination", "under_member")
    move.setdefault("count", 1)
    make_sequential(
        result,
        [
            move,
            {
                "text": heart_text,
                "action": "set_heart_type",
                "heart_type": None,
                "ref_value": "placed_under",
                "original_value": True,
                "self_target": True,
                "card_type": "member_card",
                "duration": "live_end",
            },
        ],
    )
    result["conditional"] = True


_try_place_under_heart_copy = EffectPattern(
    condition=_matches_place_under_heart_copy,
    action="sequential",
    setter=_set_place_under_heart_copy,
)


_STRUCTURAL_EFFECT_RULES = [
    EffectPattern(action="custom", handler=_try_timing_condition_gain),
    EffectPattern(action="custom", handler=_try_self_and_other),
    # Cost modification BEFORE _try_per_unit: both rules want 「…につき」
    # texts, but only the cost one can type them (ver.1.09 PL!N-bp8-005
    # 「コストは…1枚につき、1増える」 used to fall out as a custom per-unit
    # node). No non-cost text can match its コストは/減る/増える guard.
    EffectPattern(action="custom", handler=_try_cost_modification),
    EffectPattern(action="custom", handler=_try_per_unit),
    EffectPattern(action="custom", handler=_try_yell_source_modifier),
    EffectPattern(action="custom", handler=_try_activation_history_tiers),
    EffectPattern(action="custom", handler=_try_cost_set_from_reference),
    EffectPattern(action="custom", handler=_try_energy_ahead_alternative),
    EffectPattern(action="custom", handler=_try_conditional_alternative),
    EffectPattern(action="custom", handler=_try_character_specific),
    EffectPattern(action="custom", handler=_try_activation_suffix),
    EffectPattern(action="custom", handler=_try_kore_niyori_case),
    EffectPattern(action="custom", handler=_try_heart_select_reveal),
    EffectPattern(action="custom", handler=_try_choose_self_opponent),
    EffectPattern(action="custom", handler=_try_look_and_select),
    EffectPattern(action="custom", handler=_try_answer_choice),
    EffectPattern(action="custom", handler=_try_each_time),
    EffectPattern(action="custom", handler=_try_those_cards_add_hand_optional),
    EffectPattern(action="custom", handler=_try_discard_shuffle_to_bottom_optional),
    # 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」 — the offer
    # must be a conditional_on_optional, not a bare consequence, and it has to be
    # claimed BEFORE _try_conditional_sequential / _try_sequential turn the two
    # clauses into an unconditional sequence (which is what made
    # PL!-bp8-002-P/R and PL!-bp8-005-* free).
    EffectPattern(action="custom", handler=_try_self_to_deck_bottom_optional),
    EffectPattern(action="custom", handler=_try_discard_hand_recover_self_optional),
    EffectPattern(action="custom", handler=_try_discard_hand_reactivate_optional),
    EffectPattern(action="custom", handler=_try_discard_live_and_member_optional),
    EffectPattern(action="custom", handler=_try_unless_effect),
    EffectPattern(action="custom", handler=_try_opponent_action),
    EffectPattern(action="custom", handler=_try_opponent_after_conditional),
    EffectPattern(action="custom", handler=_try_reveal_until_chosen_card),
    EffectPattern(action="custom", handler=_try_reveal_until_live),
    EffectPattern(action="custom", handler=_try_furthermore),
    EffectPattern(action="custom", handler=_try_kore_niyori_result),
    EffectPattern(action="custom", handler=_try_sequential_duration),
    _try_place_under_heart_copy,
    EffectPattern(action="custom", handler=_try_conditional_sequential),
    EffectPattern(action="custom", handler=_try_sequential),
    EffectPattern(action="custom", handler=_try_duration_effect),
    EffectPattern(action="custom", handler=_try_sou_shinakatta),
    EffectPattern(action="custom", handler=_try_period_conditional),
    EffectPattern(action="custom", handler=_try_compound_select),
    EffectPattern(action="custom", handler=_try_shi_sequential),
    EffectPattern(action="custom", handler=_try_te_sequential),
    EffectPattern(action="custom", handler=_try_re_yell),
    EffectPattern(action="custom", handler=_try_implicit_sequential),
    EffectPattern(action="custom", handler=_try_conditional),
    EffectPattern(action="custom", handler=_try_ability_activation),
    EffectPattern(action="custom", handler=_try_heart_choice),
    EffectPattern(action="custom", handler=_try_choice),
    EffectPattern(action="custom", handler=_try_kore_niyori_cascade),
    EffectPattern(action="custom", handler=_try_baton_touch_effect),
    EffectPattern(action="custom", handler=_try_play_baton_touch),
    EffectPattern(action="custom", handler=_try_both_discard_until),
]

# ======================================================================
# EFFECT RULE REGISTRY (ADD NEW EFFECT PHRASES HERE)
# Each EffectPattern(...) row is dispatched before structural handlers. Rows use
# the same contract as every other effect rule. Keep rows narrow so they only
# fire on their phrase and do not shadow longer structural text.
# ======================================================================
_EFFECT_RULES: List[Any] = []


def _register_effect_rule(rule: EffectPattern) -> EffectPattern:
    _EFFECT_RULES.append(rule)
    return rule


# --- example rows: simple phrase → shape (proven identical to legacy output) ---
# Each setter calls _fill_defaults so the row's output carries the same
# source/destination enrichment as the structural effect rules. The condition
# matches the exact phrase (post-normalization) so a row never shadows longer
# structural text.
def _exact_effect_phrase(phrase: str):
    return lambda t: t.strip().rstrip("。") == phrase


_register_effect_rule(
    EffectPattern(
        condition=_exact_effect_phrase("カードを1枚引く"),
        action="draw_card",
        defaults={"count": 1},
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
_register_effect_rule(
    EffectPattern(
        condition=_exact_effect_phrase("カードを3枚引く"),
        action="draw_card",
        defaults={"count": 3},
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
# C5: dynamic blade-limit wait — "元々持つブレードの数がこのメンバーの下にある
# エネルギーカードの枚数に1を足した数以下のメンバー1人をウェイトにする".
# The limit is computed at resolution time as (energy cards under this member)
# + N, with N read from the printed 「枚数にNを足した数」 (D45: was pinned 1;
# a future 「2を足した数」 printed variant would have parsed with offset 1).
def _set_blade_limit_energy_under(t: str, r: Dict[str, Any]) -> None:
    _fill_defaults(r, t)
    m = re.search(r"枚数に([0-9０-９一二三四五六七八九十]+)を足した数", t)
    if m:
        r["blade_limit_offset"] = as_int_mixed(m.group(1))


_register_effect_rule(
    EffectPattern(
        match_all=["の下にあるエネルギーカードの枚数に", "を足した数以下"],
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_energy_under": True,
            "blade_limit_offset": 1,
            "blade_limit_operator": "<=",
            "source": None,
        },
        setter=_set_blade_limit_energy_under,
    )
)
# Relative blade-limit wait referenced to the ACTIVATING member
# (PL!S-pb2-011-P＋): 「相手のステージにいる、このメンバーより少ない数の
# ブレードを持つメンバー1人をウェイトにする」. Limit = (activating
# member's printed blade) − 1, computed at resolution time. Without
# this row the clause parsed as target=self with no limit at all —
# the 「相手の」evidence the clause linter requires was never emitted.
_register_effect_rule(
    EffectPattern(
        match_all=[
            "相手のステージにいる",
            "このメンバーより少ない数",
            "ウェイトにする",
        ],
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_activating_member": True,
            "blade_limit_offset": 1,
            "blade_limit_operator": "<=",
        },
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
# Q266: dynamic blade-limit wait referenced to the COSTED member —
# "元々持つブレードの数がこれによりウェイトにしたメンバーが元々持つブレードの数より2つ以上
# 少ないメンバー1人をウェイトにする". Limit = (original blade of the member paid as the wait
# cost) − N, computed at resolution time. "Nつ以上少ない" = at most that many
# fewer → <=. N is read from the printed 「Nつ以上少ない」 (D45: was pinned 2).
def _set_blade_limit_cost_member(t: str, r: Dict[str, Any]) -> None:
    _fill_defaults(r, t)
    m = re.search(r"([0-9０-９一二三四五六七八九十]+)つ以上少ない", t)
    if m:
        r["blade_limit_offset"] = as_int_mixed(m.group(1))


_register_effect_rule(
    EffectPattern(
        match_all=[
            "これによりウェイトにしたメンバー",
            "より",
            "以上少ないメンバー",
        ],
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_cost_member": True,
            "blade_limit_offset": 2,
            "blade_limit_operator": "<=",
            "source": None,
        },
        setter=_set_blade_limit_cost_member,
    )
)


def _set_both_hand_keep_shuffle_under(t: str, r: Dict[str, Any]) -> None:
    """C6: 自分と相手はそれぞれ、手札のカードをN枚まで選び、選んだカード以外を
    シャッフルして自身のデッキの下に置く。その後、それぞれカードをN枚引く。
      select (hand, both, count=N, max, keep_shuffle_under)  keep up to N,
              shuffle the REST under own deck (handled by the engine)
      draw   (deck -> hand, both, count=N)
    """
    cm = re.search(r"カードを(\d+)枚まで選び", t)
    count = as_int(cm.group(1)) if cm else 1
    cm2 = re.search(r"その後、[^。]*カードを(\d+)枚引く", t)
    draw_count = as_int(cm2.group(1)) if cm2 else count
    actions = [
        {
            "text": t,
            "action": "select",
            "source": "hand",
            "count": count,
            "max": True,
            "keep_shuffle_under": True,
            "target": "both",
            "multiple_targets": True,
        },
        {
            "text": t,
            "action": "draw_card",
            "source": "deck",
            "destination": "hand",
            "count": draw_count,
            "target": "both",
            "multiple_targets": True,
        },
    ]
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        match="選んだカード以外のカードをシャッフルし",
        action="sequential",
        setter=_set_both_hand_keep_shuffle_under,
    )
)


def _set_both_draw_then_discard(t: str, r: Dict[str, Any]) -> None:
    """「自分と相手はカードをN枚引き、手札を1枚控え室に置く」 (idx294 SUNNY
    DAY SONG): ONE printed clause whose subject 「自分と相手は」 spans
    BOTH verbs. Splitting it into legs stamped `target: both` only on
    the draw leg, leaving the discard leg untargeted — the engine then
    discarded for one player only. Both legs are `both` here
    (move_cards carries multiple_targets, the corpus both-shape).
    Anchored at the clause start so the condition-prefixed full text
    does not fire this early and swallow its condition; the
    conditional-sequential handler strips the prefix and recurses.
    """
    m1 = re.search(r"カードを(\d+)枚引き", t)
    m2 = re.search(r"手札を(\d+)枚控え室に置く", t)
    draw_count = as_int(m1.group(1)) if m1 else 1
    discard_count = as_int(m2.group(1)) if m2 else 1
    actions = [
        {
            "text": f"自分と相手はカードを{draw_count}枚引く",
            "action": "draw_card",
            "source": "deck",
            "destination": "hand",
            "count": draw_count,
            "target": "both",
        },
        {
            "text": f"手札を{discard_count}枚控え室に置く",
            "action": "move_cards",
            "source": "hand",
            "destination": "discard",
            "count": discard_count,
            "card_type": "card",
            "target": "both",
            "multiple_targets": True,
        },
    ]
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分と相手はカードを\d+枚引き、手札を\d+枚控え室に置く", t.strip()
        )
        is not None,
        action="sequential",
        setter=_set_both_draw_then_discard,
    )
)


def _set_waitroom_to_deck_bottom_followup(t: str, r: Dict[str, Any]) -> None:
    """「自分の控え室からコストN以下の『G』のメンバーカードを1枚デッキの
    一番下に置いてもよい。そうしたとき、これによりデッキに置かれた
    メンバーカードが持つ{{heart}}1つにつき、必要ハートを減らす」
    (PL!S-pb2-041-L Amazing Travel DNA): the generic split collapses
    this to the trailing modify_required_hearts leg alone, losing the
    optional placement (and with it the deck-bottom destination the
    clause linter requires). Mirror the idx610 conditional_on_result
    shape: optional move waitroom->deck_bottom (group+cost filtered),
    preceding_moved result condition, per-heart followup counted over
    the moved cards (per_unit_source previous_moved_cards).
    """
    gm = re.search(r"『([^』]+)』のメンバーカードを1枚デッキの一番下に置いてもよい", t)
    group = gm.group(1) if gm else ""
    cm = re.search(r"コスト(\d+)以下", t)
    cost_limit = as_int(cm.group(1)) if cm else None
    hm = re.search(r"\{\{heart_(\d+)\.png\|(heart\d+)\}\}", t)
    if not hm:
        # Fail loud at regen (D67): the pre-D67 fallback silently
        # stamped heart04 — a wrong colour with no signal.
        raise ValueError(f"_set_waitroom_to_deck_bottom_followup: no heart icon in text: {t[:80]!r}")
    heart_color = hm.group(2)
    heart_icon = hm.group(0)
    split_at = t.find("。そうしたとき、")
    leg1 = t[:split_at].strip() if split_at >= 0 else t
    leg2 = t[split_at + len("。そうしたとき、"):].strip() if split_at >= 0 else ""
    primary = {
        "text": leg1,
        "action": "move_cards",
        "source": "discard",
        "destination": "deck_bottom",
        "count": 1,
        "card_type": "member_card",
        "target": "self",
        "group_names": [group] if group else [],
        "optional": True,
    }
    if cost_limit is not None:
        primary["cost_limit"] = cost_limit
        primary["cost_limit_operator"] = "<="
    followup = {
        "text": leg2,
        "action": "modify_required_hearts",
        "heart_colors": [heart_color],
        "operation": "decrease",
        "self_target": True,
        "count": 1,
        "per_unit": True,
        "per_unit_count": 1,
        "per_unit_heart_colors": [heart_color],
        "per_unit_source": "previous_moved_cards",
        "card_type": "member_card",
    }
    conditional = {
        "text": t,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": {
            "type": "card_count_condition",
            "source": "preceding_moved",
            "card_type": "member_card",
            "count": 1,
            "operator": ">=",
            "text": leg2,
        },
        "followup_action": followup,
    }
    r.clear()
    r.update(make_sequential({"text": t}, [conditional]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分の控え室からコスト\d+以下の『[^』]+』のメンバーカードを1枚デッキの一番下に置いてもよい。そうしたとき、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_waitroom_to_deck_bottom_followup,
    )
)


def _set_both_totals_score_and_heart(t: str, r: Dict[str, Any]) -> None:
    """「自分と相手の手札の枚数の合計がN枚以上あるなら、スコアを+1して
    必要ハートを増やし、自分と相手のエネルギーの合計がM枚以上あるなら、
    スコアを+1して必要ハートを増やす」 (PL!S-pb2-040-L Braveheart
    Coaster): two independent both-players-total legs under the outer
    condition. The generic split kept only the trailing hearts leg —
    both totals conditions and both score legs were lost, and the
    「相手の」evidence the linter requires never emitted. Conditions
    are card_count_condition with resource hand_count/energy at
    target/scope both (engine sums both players for those).
    """
    hm = re.search(r"\{\{heart_(\d+)\.png\|(heart\d+)\}\}", t)
    if not hm:
        raise ValueError(f"_set_both_totals_score_and_heart: no heart icon in text: {t[:80]!r}")
    heart_color = hm.group(2)
    heart_icon = hm.group(0)
    parts = t.split("、自分と相手のエネルギーの合計が", 1)
    leg_texts = [parts[0]]
    if len(parts) > 1:
        leg_texts.append("自分と相手のエネルギーの合計が" + parts[1])

    def make_leg(leg_text: str, resource: str, threshold: int) -> Dict[str, Any]:
        cond_end = leg_text.find("なら、")
        cond_text = leg_text[: cond_end + 2] if cond_end >= 0 else leg_text
        return {
            "text": cond_text,
            "condition": {
                "type": "card_count_condition",
                "resource_type": resource,
                "target": "both",
                "scope": "both",
                "aggregate": "total",
                "count": threshold,
                "operator": ">=",
                "text": cond_text,
            },
            "action": "sequential",
            "actions": [
                {
                    "text": "このカードのスコアを+1して",
                    "action": "modify_score",
                    "value": 1,
                    "operation": "add",
                    "self_target": True,
                },
                {
                    "text": f"必要ハートを{heart_icon}増やす",
                    "action": "modify_required_hearts",
                    "heart_colors": [heart_color],
                    "operation": "increase",
                    "self_target": True,
                    "count": 1,
                },
            ],
        }

    actions = []
    m_hand = re.search(r"手札の枚数の合計が(\d+)枚以上あるなら", t)
    m_en = re.search(r"エネルギーの合計が(\d+)枚以上あるなら", t)
    if m_hand:
        actions.append(make_leg(leg_texts[0], "hand_count", as_int(m_hand.group(1))))
    if m_en and len(leg_texts) > 1:
        actions.append(make_leg(leg_texts[1], "energy", as_int(m_en.group(1))))
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分と相手の手札の枚数の合計が\d+枚以上あるなら、.*自分と相手のエネルギーの合計が\d+枚以上あるなら、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_both_totals_score_and_heart,
    )
)


def _set_chosen_member_max_heart_look(t: str, r: Dict[str, Any]) -> None:
    """「自分のステージにいる『G』のメンバー1人を選ぶ。そのメンバーが持つ
    ハートの中で、最も数が多い色1つの数と等しい枚数だけ、自分のデッキの
    上からカードを見る。その中からカードを1枚手札に加える。残りを控え室
    に置く」 (PL!S-pb2-004-PP): the generic parse looked a fixed 1 card
    and never asked which member — the look count is the CHOSEN member's
    largest single-colour printed heart count. Shape: select the stage
    member first, then look_and_select whose look count is the new
    `selected_member_max_heart` dynamic reference.
    """
    gm = re.search(r"『([^』]+)』のメンバー1人を選ぶ", t)
    group = gm.group(1) if gm else ""
    parts = t.split("。")
    leg_choose = parts[0].strip() if parts else t
    leg_look = parts[1].strip() if len(parts) > 1 else ""
    leg_take = "。".join(p.strip() for p in parts[2:] if p.strip())
    groups = [group] if group else []
    select_step = {
        "text": leg_choose,
        "action": "select",
        "source": "stage",
        "count": 1,
        "card_type": "member_card",
        "target": "self",
        "group_names": groups,
    }
    look_step = {
        "text": t,
        "action": "look_and_select",
        "look_action": {
            "text": leg_look,
            "action": "look_at",
            "source": "deck_top",
            "dynamic_count": {
                "type": "dynamic_count",
                "reference": "selected_member_max_heart",
                "mode": "equals",
            },
            "card_type": "member_card",
            "target": "self",
            "group_names": groups,
        },
        "select_action": {
            "action": "select_cards",
            "discard_remaining": True,
            "text": leg_take,
            "destination": "hand",
            "count": 1,
        },
        "group_names": groups,
    }
    r.clear()
    r.update(make_sequential({"text": t}, [select_step, look_step]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分のステージにいる『[^』]+』のメンバー1人を選ぶ。そのメンバーが持つハートの中で、最も数が多い色1つの数と等しい枚数だけ、自分のデッキの上からカードを見る。その中からカードを1枚手札に加える。残りを控え室に置く",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_chosen_member_max_heart_look,
    )
)


def _set_named_bottom_mill_followup(t: str, r: Dict[str, Any]) -> None:
    """「『G』のメンバーの名前を1つ選ぶ。その後、自分のデッキの一番下の
    カードを控え室に置く。これにより選んだ名前を持つメンバーカードが
    控え室に置かれた場合、そのカードを手札に加え、…ブレードを得る」
    (PL!S-pb2-003-PP): the generic parse invented a `select` from
    deck_bottom (no such zone for the select executor — the pool was
    empty and the whole ability no-opped) and lost the name-match
    condition. Correct shape: select any G member in deck (the name
    choice), mill deck-bottom unconditionally, name-match result
    condition, followup moves THE moved card to hand + blades.
    """
    gm = re.search(r"『([^』]+)』のメンバーの名前を1つ選ぶ", t)
    group = gm.group(1) if gm else ""
    blade_count = t.count("icon_blade") or 1
    parts = t.split("。", 2)
    leg_select = parts[0].strip() if parts else t
    leg_mill = parts[1].strip() if len(parts) > 1 else ""
    cond_text = parts[2].strip() if len(parts) > 2 else ""
    primary = {
        "text": leg_select + "。" + leg_mill,
        "action": "sequential",
        "actions": [
            {
                "text": leg_select,
                "action": "select",
                "source": "deck",
                "count": 1,
                "card_type": "member_card",
                "target": "self",
                "group_names": [group] if group else [],
                "distinct": "card_name",
            },
            {
                "text": leg_mill,
                "action": "move_cards",
                "source": "deck_bottom",
                "destination": "discard",
                "count": 1,
                "card_type": "card",
                "target": "self",
            },
        ],
    }
    conditional = {
        "text": t,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": {
            "type": "comparison_condition",
            "comparison_type": "name",
            "reference_card": "previous_selected",
            "source": "preceding_moved",
            "text": cond_text,
        },
        "followup_action": {
            "text": cond_text,
            "action": "sequential",
            "actions": [
                {
                    "text": "そのカードを手札に加え",
                    "action": "move_cards",
                    "source": "preceding_moved",
                    "destination": "hand",
                    "count": 1,
                    "card_type": "card",
                    "target": "self",
                },
                {
                    "text": "{{icon_blade.png|ブレード}}を得る",
                    "action": "gain_resource",
                    "resource": "blade",
                    "count": blade_count,
                    "duration": "live_end",
                },
            ],
        },
    }
    if group:
        conditional["group_names"] = [group]
    r.clear()
    r.update(make_sequential({"text": t}, [conditional]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^『[^』]+』のメンバーの名前を1つ選ぶ。その後、自分のデッキの一番下のカードを控え室に置く。これにより選んだ名前を持つメンバーカードが控え室に置かれた場合、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_named_bottom_mill_followup,
    )
)
# Trailing effect rules. Named constants so the dispatch list below can hold
# them in order without burying the order in register() calls.
_EFFECT_BLADE_CONVERSION = EffectPattern(
    condition=lambda t: ("すべて[" in t and "]になる" in t)
    or ("すべて{{blade_heart0" in t and "になる" in t),
    action="set_blade_type",
    setter=_set_blade_conversion,
)
# PL!N-bp3-011-P/R's effect is split into legs BEFORE effect dispatch, and the
# repeat leg 「元々のブレードの数が同じ場合についても同じことを行う」 contains
# neither を得る nor コストが同じ — only this rule reads it. It was deleted once
# on the theory that a broader blade-gain rule shadowed it; the golden diff
# caught it immediately (the leg fell to `custom`, losing resource/count).
# (The broader `_EFFECT_BLADE_EQUAL_GAIN` was retired once the matcher rejected
# 「同じことを行う」: it matched no real dispatch input and the registry
# coverage test rightly forbids dead effect rules.)
_EFFECT_BLADE_SAME_THING_GAIN = EffectPattern(
    match="同じことを行う",
    action="gain_resource",
    setter=_set_blade_same_thing_gain,
)
_EFFECT_BLADE_COUNT_SET = EffectPattern(
    condition=lambda t: re.search(
        r"ブレードの数[はが](\d+)つになる",
        re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", re.sub(r"\s+", "", t)),
    )
    is not None,
    action="set_blade_count",
    setter=_set_blade_count_set,
)
_EFFECT_RESTRICTION = EffectPattern(
    condition=lambda t: "ウェイトしない" in t
    or "アクティブにならない" in t
    or "アクティブにしない" in t,
    action="restriction",
    setter=_set_restriction_fields,
)
# ver.1.09 (PL!HS-bp8-005): 「このカードをプレイできない」 — standing play
# restriction, condition re-evaluated at play time.
_EFFECT_CANNOT_PLAY = EffectPattern(
    match="このカードをプレイできない",
    action="restriction",
    setter=_set_cannot_play_fields,
)
# ver.1.09 (PL!-bp8-023 ab#0): the orange blade heart grant. Requires BOTH
# halves of the sentence — 「ブレードハートを持たない」 (the grant's own
# filter) and the granted icon — so an ordinary 「Xを持つ」 text cannot hit it.
_EFFECT_GRANT_BLADE_HEART = EffectPattern(
    # Gate on the SHAPE (any blade-heart icon), not the literal
    # blade_heart08.png: the setter derives blade_type from the
    # printed icon, so a future b_heart05 grant parses correctly
    # instead of falling through (D67).
    condition=lambda t: "ブレードハートを持たない" in t
    and re.search(r"blade_heart\d+\.png", t) is not None,
    action="grant_blade_heart",
    defaults={"blade_type": "b_heart08"},
    setter=_set_grant_blade_heart_fields,
)
_EFFECT_GLOBAL_MODIFIER = EffectPattern(
    condition=lambda t: re.search(r".+は、.+", t)
    is not None
    and "ある場合" not in t
    and "必要ハート" in t
    and ("多くなる" in t or "少なくなる" in t),
    action="modify_required_hearts_global",
    setter=_set_global_modifier_fields,
)


def _try_play_time_cost_set(text):
    """「このカードのプレイに際し、<move>。そうしたとき、このカードのコストはNになる。」

    Play-time alternative cost (rule 7.x): <move> is an optional payment
    made when playing the card; if paid, this card's play cost becomes N.
    Generic handler for any card with this template — replaces the former
    LL-bp7-001-specific override.

    Shape contract with the engine's play-time cost hook:
      effect = {action: modify_cost, operation: set, value: N,
                source/location: hand, characters, count, optional}
      cost   = the move itself (move_cards, per_character) — embedded as
               effect["cost"]; parse_ability lifts it to ability level.
    """
    if "プレイに際し" not in text:
        return None
    vm = re.search(r"このカードのコストは(\d+)になる", text)
    mm = re.search(r"プレイに際し、(.+?)。そうしたとき、", text)
    if not vm or not mm:
        return None
    move_text = mm.group(1)
    characters = extract_all_quoted_names(move_text)
    # 控え室に置く / 置いて / 置き — any placement form
    if not characters or "控え室に置" not in move_text:
        return None
    optional = extract_optional(move_text)
    effect = {
        "text": text,
        "action": "modify_cost",
        "operation": "set",
        "value": as_int(vm.group(1)),
        "source": "hand",
        "location": "hand",
        "card_type": "member_card",
        "characters": characters,
        "count": len(characters),
        "optional": optional,
        # Typed play-time intent: the engine keys the play-time hook and the
        # constant-pass exclusion off this field, never off text or a field
        # shape.
        "play_time_cost": "alternate_cost",
        # Embedded play-time payment; parse_ability lifts this to
        # ability["cost"].
        "cost": {
            "text": move_text,
            "type": "move_cards",
            "source": "hand",
            "zone": "hand",
            "destination": "discard",
            "card_type": "member_card",
            "characters": characters,
            "count": 1,
            "per_character": True,
            "optional": optional,
        },
    }
    return effect


def mark_play_time_cost(effect, source_text=None):
    """Stamp typed play-time cost intent on `modify_cost` nodes.

    A `modify_cost` whose clause is the ACT of playing (「このカードをプレイ
    する際」 / 「プレイに際し」) is not a passive constant. The parser resolves
    which mechanic it is here so the engine never re-sniffs the printed text:

      play_time_cost = "reduction" | "alternate_cost"
      play_time_payment = "shuffle_waitroom" | "wait_stage"  (reductions)
    """
    if not isinstance(effect, dict):
        return effect
    for node in iter_dict_nodes(effect):
        if node.get("action") != "modify_cost":
            continue
        text = node.get("text") or source_text or ""
        if "プレイする際" not in text and "プレイに際し" not in text:
            continue
        if node.get("operation") == "set":
            node["play_time_cost"] = "alternate_cost"
            continue
        if "そうしたとき" not in text:
            continue
        node["play_time_cost"] = "reduction"
        if "シャッフル" in text:
            node["play_time_payment"] = "shuffle_waitroom"
        elif "ウェイト" in text:
            node["play_time_payment"] = "wait_stage"
    return effect


def mark_distinct_discarded_heart_colors(effect):
    """Stamp the「控え室に置いた…カードが持つハートの色1つにつき」grant.

    The grant is one heart per DISTINCT colour among the cards this ability
    just discarded; the engine reads this flag instead of detecting the card
    by field-shape.
    """
    if not isinstance(effect, dict):
        return effect
    for node in iter_dict_nodes(effect):
        if node.get("action") != "gain_resource" or node.get("resource") != "heart":
            continue
        text = node.get("text") or ""
        if "控え室に置いた" in text and "ハートの色" in text and "につき" in text:
            node["heart_colors_from_discarded_cards"] = True
    return effect


def mark_deck_refresh_conditions(effect):
    """Stamp `trigger_event.type = "deck_refresh"` on リフレッシュ conditions.

    The engine's 自動 watcher classifier reads the parsed event type instead
    of substring-matching the condition's printed text.
    """
    if not isinstance(effect, dict):
        return effect
    for node in iter_dict_nodes(effect):
        if node.get("type") != "location_condition":
            continue
        if "リフレッシュ" not in (node.get("text") or ""):
            continue
        if node.get("location") not in (None, "deck"):
            continue
        trigger_event = node.setdefault("trigger_event", {})
        if isinstance(trigger_event, dict) and not trigger_event.get("type"):
            trigger_event["type"] = "deck_refresh"
            trigger_event.setdefault("tense", "past")
    return effect


def mark_revealed_from_hand_success_move(ability, effect):
    """Mark the move that places a revealed-from-hand card into the success zone.

    Q301: a card revealed from hand as a cost and then placed into the success
    zone returns concealed to hand if a success-zone replacement is chosen.
    The parser records that on the move effect, so the engine does not look
    the activating card up by card number.
    """
    if not isinstance(ability, dict) or not isinstance(effect, dict):
        return effect
    cost = ability.get("cost")
    if not (
        isinstance(cost, dict)
        and (cost.get("action") == "reveal" or cost.get("type") == "reveal")
        and cost.get("source") == "hand"
    ):
        return effect
    for node in iter_dict_nodes(effect):
        if (
            node.get("action") == "move_cards"
            and node.get("source") == "selected_cards"
            and node.get("destination") == "success_live_zone"
        ):
            node["revealed_from_hand"] = True
    return effect

