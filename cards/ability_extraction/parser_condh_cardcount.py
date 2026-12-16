"""Card-count condition handlers (A9 split, D92).

Leaf module: imports parser_utils / parser_text / parser_enrich /
parser_vocab / parser_fields / parser_characters /
parser_condh_movement only, plus lazy-delegate parse_condition
from parser.py (X12). Band moved verbatim from parser_condh.py (card-count
enrichment, hand-count compound promotion, card-count patterns, cost
override comparison). parser_condh re-exports these names so the
CONDITION_PATTERNS registry and parser.py wiring are unchanged.
"""

import re

from parser_utils import (
    as_int,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit_with_operator,
    extract_target,
)
from parser_text import (
    _apply_phase_restriction,
    extract_location,
)
from parser_enrich import (
    _contiguous_comparison_target,
    _extract_generic_fields,
    _noun_comparison_target,
)
from parser_vocab import _heart_ids
from parser_fields import _quoted_names, detect_exclude_self
from parser_characters import _infer_baton_touch, _infer_heart_source
from parser_condh_movement import _try_either_target

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def _enrich_card_count_condition(result, text):
    """Post-match enrichment for card_count_condition: extracts all filter fields
    from the raw text (exclude_self, negation, character names, cost limits,
    heart colors, location, target, etc.).
    """
    # Heart colors leaked from effect text into condition are incorrect.
    # The condition text "恰好で2人" has no heart icons; heart05 belongs only
    # in the effect's gain_resource. If condition text has no {{heart_ icons
    # but heart_colors is set, strip it — this is effect metadata, not a filter.
    hc = result.get("heart_colors")
    if hc and "{{heart_" not in text:
        del result["heart_colors"]
    # Unit → card_type inference
    u = result.get("unit", "")
    if u == "人":
        result["card_type"] = "member_card"
    # Extract exclude_self for "このメンバー以外" pattern
    if detect_exclude_self(text):
        result["exclude_self"] = True
        result["card_type"] = "member_card"
    # Detect negation
    if "ない" in text or "いない" in text or re.search(r"がなく", text):
        result["negation"] = True
    # Detect distinct card name constraint
    if "カード名の異なる" in text or "カード名が異なる" in text:
        result["distinct"] = "card_name"
    # Extract character names
    char_m = re.search(r"「([^」]+)」の(?:メンバーカード|ライブカード)", text)
    if char_m:
        result["characters"] = [char_m.group(1)]
    elif "characters" not in result:
        bracketed = _quoted_names(text)
        if bracketed:
            result["characters"] = bracketed
    # Same name constraint
    if "同じ名前" in text:
        result["same_name"] = True
    # Distinct cost constraint
    if "コストがそれぞれ異なる" in text:
        result["distinct"] = "cost"
    # Surplus heart → comparison_condition
    if "余剰ハート" in text:
        result["type"] = "comparison_condition"
        result["resource_type"] = "surplus_heart"
        if "相手" in text:
            result["target"] = "opponent"
        if "失っている" in text and "これにより" in text:
            result["delta"] = True
    # ALL blade property
    if "ALLブレード" in text or "{{icon_b_all.png" in text:
        result["card_property"] = "has_all_blade"
    # Revealed cards context
    if "エールにより" in text and "公開" in text:
        result["location"] = "revealed_cards"
    elif "これにより公開" in text:
        result["location"] = "revealed_cards"
    # Generic card_type/location/target (don't re-add if or_card_types is already set)
    ct = extract_card_type(text)
    if ct and "or_card_types" not in result:
        zone_keywords = ["置き場", "ゾーン"]
        if not any(kw in text for kw in zone_keywords):
            result["card_type"] = ct
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    # Comparison targets: a literal phrase first, else a 「<noun>より」 phrasing.
    cmp_target = _contiguous_comparison_target(text) or _noun_comparison_target(text)
    if cmp_target:
        result["comparison_target"] = cmp_target
    # Fix: when target=both AND comparison_target is set, the comparison_target
    # already handles the opponent side, so target should be self
    if result.get("target") == "both" and result.get("comparison_target"):
        result["target"] = "self"
    # Live card zone
    if "ライブ中の" in text and not result.get("location"):
        result["location"] = "live_card_zone"
    # Under member takes priority when both "下" and "エネルギー" appear
    if "メンバーの下" in text or "このメンバーの下" in text:
        if not result.get("location") and not result.get("resource_type"):
            result["location"] = "under_member"
    # 「このメンバーの下に置かれているカードがN枚以下」 is scoped to the
    # ACTIVATING card. Make that explicit so a compound sibling clause scoped to
    # the opponent (e.g. the trigger of PL!-pb2-011-P＋ 絢瀬絵里 ab#1: 相手の
    # ステージにいるメンバーが…ウェイト状態になるたび) cannot bleed
    # `target: opponent` onto it via _propagate_compound_branch_context and read
    # the count off the wrong stage.
    if (
        result.get("location") == "under_member"
        and not result.get("target")
        and "この" in text
    ):
        result["target"] = "self"
    # Energy zone
    if (
        "エネルギー" in text
        and not result.get("location")
        and not result.get("resource_type")
    ):
        result["location"] = "energy_zone"
    # Either target
    either_result = _try_either_target(text)
    if either_result:
        if "target" in either_result:
            result["target"] = either_result["target"]
        if "location" in either_result:
            result["location"] = either_result["location"]
    # Group names
    gns = extract_all_groups(text)
    if gns and "を含む" not in text:
        result["group_names"] = gns
    # Cost limit
    cl_op = extract_cost_limit_with_operator(text)
    if cl_op:
        result["cost_limit"] = cl_op[0]
        result["cost_limit_operator"] = cl_op[1]
    # Heart colors
    colors = _heart_ids(text)
    if colors:
        if not result.get("check_self"):
            result["heart_colors"] = colors
    elif "heart_colors" in result:
        del result["heart_colors"]
    # Heart source: blade (ブレードハート) vs base (default)
    _infer_heart_source(result, text)
    # Type enumerations that list {{icon_all}} count ALL as one of the
    # types (idx 101 Ayumu: 「…{{icon_all}}のうち、3種類以上」). _heart_ids
    # only reads heart_NN icons, so the ALL entry must be appended
    # explicitly: "b_all" for blade-sourced conditions (the BAll blade
    # type), "all" for base-sourced ones.
    if result.get("unit") == "types" and "icon_all" in text:
        hc = result.get("heart_colors") or []
        all_entry = "b_all" if result.get("heart_source") == "blade" else "all"
        if all_entry not in hc:
            result["heart_colors"] = hc + [all_entry]
    # A blade-heart ICON immediately followed by 「を持つ」 is a check on the
    # card's BLADE hearts, not on its base-heart pool. `card_matches_heart_colors`
    # reads `base_heart`, so leaving `b_heart05` in the plain `heart_colors`
    # channel would test the wrong pool — and the failure mode is a silent PASS,
    # because a card with any base heart satisfies it.
    #
    # Emitted as a blade-sourced entry instead, so the engine counts cards
    # holding that blade heart (printed, or granted: Snow halation ab#0 hands
    # b_heart08 to cost<=4 members with no blade heart).
    #
    # Narrow on purpose — only the 「…を持つ」 shape. The same icons appear in
    # `set_blade_type` lists (「…は、すべて{{blade_heart05.png|b_heart05}}になる」,
    # PL!-bp8-005-P), which are not counts and do not reach this function.
    #
    # Was hardcoded to `{{blade_heart08.png` only, so 「{{blade_heart05.png|
    # b_heart05}}を持つカードが5枚以上」 (PL!-bp8-022-L) parsed to a bare
    # `card_count_condition` with NO filter at all: it counted every revealed
    # card, printed or not, blade heart or not.
    icon = re.search(r"\{\{blade_heart0(\d)\.png\|b_heart0(\d)\}\}を持つ", text)
    if icon and icon.group(1) == icon.group(2):
        result["heart_colors"] = ["b_heart0" + icon.group(1)]
        result["heart_source"] = "blade"
    # Baton touch trigger (ターンにバトンタッチして登場した)
    _infer_baton_touch(result, text)
    # State (wait/active)
    if "ウェイト状態" in text:
        result["state"] = "wait"
    elif "アクティブ状態" in text:
        result["state"] = "active"
    # Phase restriction: 自分のメインフェイズ / 相手のメインフェイズ
    _apply_phase_restriction(text, "main", result)


def _try_hand_count_compound(result, text):
    """Detect 手札がN枚以下 (hand ≤ N cards) pattern within a card_count_condition
    and promote to a compound AND condition: [original_condition, hand_count_condition].
    Returns the compound condition, or None if no hand count pattern found.
    """
    hand_m = re.search(r"手札が(\d+)枚以下(の|の場)", text)
    if not hand_m:
        return None
    hand_count = as_int(hand_m.group(1))
    split_pos = hand_m.start()
    for marker in ["とき、", "場合、", "なら、"]:
        pos = text.rfind(marker, 0, hand_m.start())
        if pos >= 0:
            split_pos = pos + len(marker)
            break
    first_text = text[:split_pos].strip()
    second_text = text[split_pos:].rstrip("、。，").strip()
    hand_cond = {
        "type": "comparison_condition",
        "resource_type": "hand_count",
        "location": "hand",
        "count": hand_count,
        "operator": "<=",
        "text": second_text,
    }
    full_text = text
    if first_text and first_text != text:
        first_cond = parse_condition(first_text)
        if first_cond and first_cond.get("type") not in ("custom", None):
            result = first_cond
        else:
            result["text"] = first_text
            for k in (
                "card_type",
                "location",
                "target",
                "group_names",
                "card_property",
                "exclude_self",
            ):
                result.pop(k, None)
            _extract_generic_fields(result, first_text)
    return {
        "type": "compound",
        "operator": "and",
        "conditions": [result, hand_cond],
        "text": full_text,
    }


def _try_card_count(text):
    """Card count condition: N枚以上, N人以上, etc.
    Matches numeric count patterns, then enriches with filter fields.
    Also detects hand-count sub-conditions and promotes to compound.
    """
    for pat, op, unit in [
        (r"(\d+)枚以下の場合", "<=", None),
        (r"(\d+)枚以下の", "<=", None),
        (r"(\d+)枚以下", "<=", None),
        (r"(\d+)つ以上ある", ">=", None),
        (r"(\d+)枚以上ある", ">=", None),
        (r"(\d+)種類以上ある", ">=", "types"),
        (r"(\d+)種類以上の.+?色がある場合", ">=", "types"),
        (r"(\d+)枚ある", "=", None),
        (r"(\d+)枚以上", ">=", None),
        (r"(\d+)人以上", ">=", "人"),
        (r"(\d+)(人|枚|つ)以上いる", ">=", None),
    ]:
        m = re.search(pat, text)
        if m:
            result = {
                "type": "card_count_condition",
                "count": as_int(m.group(1)),
                "operator": op,
                "text": text,
            }
            if unit:
                result["unit"] = unit
            elif len(m.groups()) >= 2 and m.group(2):
                result["unit"] = m.group(2)
            # G18: "それらのメンバーカードの中に…色がある場合" — the color diversity
            # is counted among the cards just moved (preceding_moved), not the stage.
            if "それらの" in text and "色がある" in text:
                result["source"] = "preceding_moved"
            _enrich_card_count_condition(result, text)
            compound = _try_hand_count_compound(result, text)
            return compound or result
    return None


def _try_cost_override_condition(text):
    # Pattern: "相手のXにいるすべてのメンバーのそれぞれの[属性]より[属性]が[高い/低い]メンバーが自分のYにいる"
    # Semantics: exists self member such that self[attr] > every opponent[attr]
    # (universal comparison over opponent individuals, existential over self)
    m = re.search(
        r"相手の(.+?)にいる(?:すべての|全ての)?(?:メンバー|カード)のそれぞれの(.+?)より\2が(高い|大きい|低い|小さい)(?:メンバー|カード)が自分の(.+?)にいる",
        text,
    )
    if not m:
        return None
    opp_location = m.group(1)
    comp_type_raw = m.group(2)
    self_location = m.group(4)
    op_text = m.group(3)

    comp_type_map = {
        "コスト": "cost",
        "レベル": "level",
        "スコア": "score",
    }
    comparison_type = comp_type_map.get(comp_type_raw, comp_type_raw)

    operator = ">" if op_text in ("高い", "大きい") else "<"

    return {
        "type": "all_cost_comparison_condition",
        "comparison_source": "opponent",
        "comparison_target": "self",
        "comparison_type": comparison_type,
        "operator": operator,
        "location": self_location,
        "card_type": "member_card",
        "text": text,
    }
