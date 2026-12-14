"""Condition handlers for ability_extraction (P3 extraction, D60).

Leaf module: imports parser_utils / parser_text / parser_enrich /
parser_defaults / parser_vocab / parser_fields only, plus
bind()-injected parse_condition/parse_effect from parser.py.
Band moved line-identical from parser.py (the _try_* condition
handlers, CONDITION_PATTERNS table and _CONDITION_DISPATCH_ORDER);
TEMPORAL_PATTERNS/CONDITION_MARKERS/DURATION_MARKER/COMPOUND_OPERATOR
moved with it (parser.py re-imports).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    ConditionPattern,
    ENERGY_ICON,
    HAS_SCORE_ICON,
    POSITION_KEYWORDS,
    as_int,
    detect_card_property,
    detect_position_matches,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_operator,
    extract_target,
)
from parser_text import (
    _apply_phase_restriction,
    extract_location,
    extract_locations,
    extract_phase_gate,
    parse_complex_condition,
    split_condition_action,
)
from parser_enrich import (
    _contiguous_comparison_target,
    _extract_generic_fields,
    _extract_group_scope,
    _noun_comparison_target,
)
from parser_defaults import _CARD_PROPERTY_PHRASES
from parser_vocab import _heart_ids
from parser_fields import (
    _quoted_names,
    detect_exclude_self,
    detect_positions,
    set_cross_position_fields,
)
from parser_finalize import _infer_baton_touch, _infer_heart_source

parse_condition = None
parse_effect = None


def bind(*, parse_condition_fn, parse_effect_fn):
    """Inject parser.py's recursive entries. Called once, at import,
    after parse_condition/parse_effect exist."""
    global parse_condition, parse_effect
    parse_condition = parse_condition_fn
    parse_effect = parse_effect_fn


TEMPORAL_PATTERNS = [
    ("移動していない", "not_moved"),
    ("移動している", "has_moved"),
    ("ライブを成功させていた", "opponent_live_success"),
    ("余剰ハートを持たない", "no_excess_heart"),
]
CONDITION_MARKERS = ["場合、", "とき、", "なら、"]
DURATION_MARKER = "かぎり"
COMPOUND_OPERATOR = "かつ"


def _try_this_turn_opponent_live_success(text):
    """「このターン、相手もライブを成功している場合」 — compound of this_turn + opponent success.
    Also handles bare 「相手もライブを成功している場合」 (without このターン、)."""
    if "相手もライブを成功している場合" in text:
        has_this_turn = "このターン" in text
        if has_this_turn:
            return {
                "type": "compound",
                "operator": "and",
                "conditions": [
                    {
                        "type": "temporal_condition",
                        "temporal": "this_turn",
                        "text": "このターン",
                        "trigger_event": {"type": "temporal", "temporal": "this_turn"},
                    },
                    {
                        "type": "opponent_live_success",
                        "text": "相手もライブを成功している場合",
                        "trigger_event": {"type": "opponent_live_success"},
                    },
                ],
                "text": text,
            }
        else:
            return {
                "type": "opponent_live_success",
                "text": text,
                "trigger_event": {"type": "opponent_live_success"},
            }
    return None


def _try_complex(text):
    return parse_complex_condition(text)


def _try_character_each(text):
    """「A」と「B」と「C」の...メンバーカードをそれぞれ1枚ずつ...控え室に置いた場合
    — "one of EACH named character placed into the discard". Emits a compound
    AND of one per-character location_condition so the engine requires ≥1 of
    every name, not merely 1 card matching any name.
    """
    if "それぞれ" not in text or "1枚ずつ" not in text:
        return None
    # Names joined by と/、 before のメンバーカード / のカード
    name_part = re.search(
        r"((?:「[^」]+」[と、]? ?)+)(?:」?の)?(?:メンバーカード|カード)", text
    )
    if not name_part:
        return None
    names = _quoted_names(name_part.group(1))
    if len(names) < 2:
        return None
    # Only for placement-to-zone conditions (手札から...控え室/下に置いた)
    if "控え室" not in text and "の下に置" not in text:
        return None
    # Location the cards were placed into (default discard / waitroom)
    location = "discard"
    if "デッキ" in text:
        location = "deck"
    subs = []
    for name in names:
        sub = {
            "type": "location_condition",
            "characters": [name],
            "location": location,
            "count": 1,
            "operator": ">=",
            "target": "self",
            # Short text WITHOUT "手札から" so the engine treats this as a
            # state-based discard check, not an event-based recent-move check.
            "text": "「{}」のメンバーカードが控え室にある".format(name),
        }
        subs.append(sub)
    result = {"type": "compound", "operator": "and", "conditions": subs, "text": text}
    if "控え室" in text:
        result["location"] = "discard"
    return result


def _try_compound(text):
    COMPOUND_OPERATOR_ALT = "あり、"
    if COMPOUND_OPERATOR not in text and COMPOUND_OPERATOR_ALT not in text:
        return None
    op = COMPOUND_OPERATOR if COMPOUND_OPERATOR in text else COMPOUND_OPERATOR_ALT
    parts = [p.strip() for p in text.split(op) if p.strip()]
    if len(parts) < 2:
        return None
    parsed = [parse_condition(p) for p in parts]
    if len(parsed) < 2:
        return None
    result = {"type": "compound", "operator": "and", "conditions": parsed, "text": text}
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    # Post-parse enrichment: convert bare comparison_condition to card_count_condition
    # when sub-condition text contains a people counter ('人')
    for sub in parsed:
        if sub.get("type") == "comparison_condition" and sub.get("count"):
            sub_text = sub.get("text", "")
            if "人" in sub_text:
                sub["type"] = "card_count_condition"
                sub["unit"] = "人"
                sub["card_type"] = "member_card"
    # Propagate distinct flag from sub-conditions to parent
    for sub in parsed:
        if sub.get("distinct"):
            result["distinct"] = sub.get("distinct")
            break
    # Also check compound text directly for distinct keywords
    if "コストがそれぞれ異なる" in text:
        result["distinct"] = "cost"
    elif any(kw in text for kw in ["名前が異なる", "名前の異なる", "カード名が異なる"]):
        result["distinct"] = "card_name"
    elif "グループ名が異なる" in text:
        result["distinct"] = "group_name"
    # Propagate location from first sub-condition to subsequent ones that
    # reference "その中に" (among those) — e.g. "ライブ中のカードが3枚以上あり、
    # その中に『虹ヶ咲』のライブカードを1枚以上含む" → both sub-conditions
    # should use live_card_zone.
    first_loc = None
    for sub in parsed:
        if not first_loc:
            first_loc = sub.get("location")
        elif (
            first_loc
            and not sub.get("location")
            and "その中に" in (sub.get("text") or "")
        ):
            sub["location"] = first_loc
    return result


def _try_dual_distinct(text):
    """Detect dual-distinct condition 'AとBが両方ともそれぞれ異なる' with count.

    e.g., "名前とコストが両方ともそれぞれ異なるメンバーが3人以上いる場合"
    Creates a compound (AND) condition with two card_count_condition sub-conditions,
    one for each attribute with the appropriate distinct flag.
    """
    ATTR_PAIRS = [
        ("名前", "コスト"),
        ("コスト", "名前"),
        ("名前", "グループ名"),
        ("グループ名", "名前"),
    ]
    ATTR_MAP = {
        "名前": "card_name",
        "コスト": "cost",
        "グループ名": "group_name",
        "ユニット名": "group_name",
    }
    for attr1, attr2 in ATTR_PAIRS:
        if f"{attr1}と{attr2}が両方ともそれぞれ異なる" not in text:
            continue
        cm = re.search(r"(\d+)人以上", text)
        if not cm:
            continue
        count = as_int(cm.group(1))
        dist1 = ATTR_MAP.get(attr1)
        dist2 = ATTR_MAP.get(attr2)
        if not dist1 or not dist2:
            continue

        def mk_sub(d):
            return {
                "type": "card_count_condition",
                "count": count,
                "operator": ">=",
                "unit": "人",
                "card_type": "member_card",
                "location": "stage",
                "target": "self",
                "distinct": d,
                "text": text,
            }

        result = {
            "type": "compound",
            "operator": "and",
            "conditions": [mk_sub(dist1), mk_sub(dist2)],
            "text": text,
        }
        tgt = extract_target(text)
        if tgt:
            result["target"] = tgt
        loc = extract_location(text)
        if loc:
            result["location"] = loc
        return result
    return None


def _try_distinct(text):
    if (
        "名前が異なる" not in text
        and "名前の異なる" not in text
        and "ユニット名がそれぞれ異なる" not in text
        and "グループ名がそれぞれ異なる" not in text
    ):
        return None
    locs = extract_locations(text)
    dist_val = "card_name"
    if "ユニット名" in text or "グループ名" in text:
        dist_val = "group_name"
    result = {
        "type": "location_condition",
        "target": "self",
        "distinct": dist_val,
        "text": text,
    }
    # 「メンバーがN人(以上)いる」 restricts the counted cards to members;
    # without this a group live card (e.g. Hasunosora live in the waitroom,
    # PL!HS-pb1-026-L) satisfies 「蓮ノ空のメンバー」 via its series name.
    if "メンバー" in text:
        result["card_type"] = "member_card"
    if locs:
        result["locations"] = locs
    else:
        result["location"] = "stage"
    # Override to revealed_cards for yell/reveal context
    if "エールにより公開された" in text or "これにより公開された" in text:
        result["location"] = "revealed_cards"
    if "エリアすべて" in text:
        result["all_areas"] = True
    m = re.search(r"(\d+)(人|枚|つ)以上(?:いる|ある)", text)
    if not m:
        m = re.search(r"(\d+)(人|枚|つ)以上", text)
    if not m:
        m = re.search(r"(\d+)人以上", text)
    if not m:
        # "名前の異なる『X』のメンバーが2人いる場合" — no 以上, exact people count.
        m = re.search(r"(\d+)人(?:いる|ある)", text)
    if m:
        result["count"] = as_int(m.group(1))
        result["operator"] = ">="
        result["unit"] = m.group(2) if len(m.groups()) >= 2 and m.group(2) else "人"
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    # Extract 「』-bracketed character names from のうち patterns
    cm = re.search(r"((?:「[^」]+」[とか、]? ?)+)(?:」?がいる|」?のうち)", text)
    if cm:
        names = _quoted_names(cm.group(1))
        if names:
            result["characters"] = names
    return result


def _blade_count_match(text):
    clean = re.sub(r"\{\{.*?\|([^}]+)\}\}", r"\1", text)
    for pattern, operator in (
        (r"ブレードが(\d+)つ以上", ">="),
        (r"ブレードの数が(\d+)以上", ">="),
        (r"ブレードが(\d+)より多い", ">"),
        (r"ブレードが(\d+)つ", ">="),
        (r"ブレードの数が(\d+)つ以上", ">="),
    ):
        match = re.search(pattern, clean)
        if match:
            return match, operator
    return None, None


def _set_blade_count_condition(text, result):
    match, operator = _blade_count_match(text)
    if match:
        result.update(
            {
                "type": "card_blade_condition",
                "count": as_int(match.group(1)),
                "operator": operator,
                "source": "selected_cards",
            }
        )


def _matches_blade_count_condition(text):
    match, _operator = _blade_count_match(text)
    return match is not None


_try_blade_count = ConditionPattern(
    condition=_matches_blade_count_condition,
    setter=_set_blade_count_condition,
)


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


# The stage-area spellings, derived from the single source of truth rather than
# re-declared. `POSITION_KEYWORDS` also holds 正面 -> front, which is a
# different concept and must NOT match this pattern, so the subset is selected by
# canonical id instead of being a second hand-written list.
_STAGE_POSITION_IDS = ("center", "left_side", "right_side")
_STAGE_AREA_KEYWORDS: Tuple[str, ...] = tuple(
    k for k, v in POSITION_KEYWORDS.items() if v in _STAGE_POSITION_IDS
)
_HIGHEST_COST_ON_STAGE_RE = re.compile(
    "(" + "|".join(_STAGE_AREA_KEYWORDS) + r")(?:エリア)?にいる(?:メンバー|カード)が最も大きいコストを持つ"
)


def _try_highest_cost_on_stage(text):
    """Detect 'positionにいるメンバーが最も大きいコストを持つ' (member at position has the highest cost among stage members)."""
    m = _HIGHEST_COST_ON_STAGE_RE.search(text)
    if not m:
        return None
    pos_raw = m.group(1)
    # Lookup via the canonical map. The previous local `pos_map` was a 6-entry
    # duplicate of POSITION_KEYWORDS that would silently go stale if the real map
    # changed.
    position = POSITION_KEYWORDS.get(pos_raw.strip())
    if not position:
        return None
    return {
        "type": "highest_cost_on_stage_condition",
        "position": position,
        "operator": ">",
        "location": "stage",
        "target": "self",
        "card_type": "member_card",
        "text": text,
    }


def _try_both(text):
    if "それらが両方ある" not in text:
        return None
    return {"type": "both_condition", "text": text}


def _mark_activated_this_turn(result, text):
    """Tag 「このターン中に…アクティブにしていた」 as a per-turn HISTORY clause.

    Not a state filter: those members were IN WAIT and have been ACTIVATED earlier
    this turn, by one of my named cards' effects. Left to the generic path it
    degraded to `state: "wait"` on a per-unit count — "members currently in wait",
    a different set of cards — which is why PL!-pb2-010-P＋ and PL!-pb2-040-L always
    counted zero. The marker is what the engine reads
    `GameState::cards_activated_this_turn` against.
    """
    if "このターン中に" in text and "アクティブにしていた" in text:
        result["activated_this_turn"] = True
        # The members are ACTIVE now, so the `state: wait` the generic path attached
        # would make the clause unsatisfiable. Drop it.
        result.pop("state", None)
    return result


def _try_self_became_wait(text):
    """"[このメンバーが,]自分のカードの効果によってウェイト状態になったとき".

    A 自動 condition on a state CHANGE, not a count. PL!-pb2-021-N 絢瀬絵里 reads
    「このメンバーが、自分のカードの能力のコストを支払うため**か**、自分のカードの効果
    によってウェイト状態になったとき」 — the two branches of the `or_condition` are
    "paid a cost" and "became wait". Only the second is handled here; the first is
    left to the generic comparison path.

    Emitting this as a `state_condition` is what stops the `or` from being vacuous.
    """
    if "ウェイト状態になった" not in text:
        return None
    if not any(marker in text for marker in ("自分のカード", "このカード")):
        return None
    result = {
        "type": "state_condition",
        "state": "wait",
        "target": "self",
        "text": text,
    }
    # The subject is the card itself in both phrasings: 「このメンバーが…」 states it
    # outright, and 「自分のカードの効果によって…」 refers to the same card. Without
    # `self_target` the clause is read as "SOME stage member is waited", so a 自動
    # would fire for a wait it had nothing to do with.
    if "このメンバー" in text or "このカード" in text or "自分のカード" in text:
        result["self_target"] = True
    if "このメンバー" in text:
        result["card_type"] = "member_card"
    return result


def _try_temporal_this_turn(text):
    if "このターン" not in text:
        return None
    for pattern, cond_type in TEMPORAL_PATTERNS:
        if pattern in text:
            result = {
                "type": "temporal_condition",
                "temporal": "this_turn",
                "condition": {"type": cond_type},
                "text": text,
                "trigger_event": {"type": "temporal", "event_type": cond_type},
            }
            ct = extract_card_type(text)
            if ct:
                result["card_type"] = ct
            gns = extract_all_groups(text)
            if gns:
                result["group_names"] = gns
            if (
                "余剰のハートを持たずに" in text
                or "余剰ハートを持たない" in text
                or "余剰ハート" in text
            ):
                result["condition"]["no_excess_heart"] = True
            if cond_type == "has_moved" and "このメンバーが" in text:
                # Subject is the activating member itself (「このメンバーが…
                # 移動している場合」), unlike the any-member shape
                # (「メンバーが…移動している場合」). Stamp it so the engine
                # does not widen to a whole-stage scan.
                result["condition"]["self_target"] = True
            return result
    return None


def _try_phase_gate(text):
    """Simple phase gate: Xフェイズの場合/の間/に — restricts activation to a specific phase.

    Single owner: delegates to extract_phase_gate (same regex, phase map,
    turn-number/phase-target extraction, and consequence-skip for 次の/来
    references). The condition-registry path previously duplicated all of
    this with subtly different behavior."""
    gate, remaining = extract_phase_gate(text)
    if not gate:
        return None
    return gate


def _try_temporal_turn_phase(text):
    if (
        "このゲームの" not in text
        or "ターン目" not in text
        or "ライブフェイズ" not in text
    ):
        return None
    result = {
        "type": "temporal_condition",
        "phase": "live_phase",
        "text": text,
        "trigger_event": {"type": "temporal", "scope": "game", "phase": "live_phase"},
    }
    tm = re.search(r"(\d+)ターン目", text)
    if tm:
        result["turn_number"] = as_int(tm.group(1))
        result["trigger_event"]["turn_number"] = as_int(tm.group(1))
    return result


def _try_baton_touch(text):
    is_teita = (
        "とバトンタッチしていた" in text
        or "とバトンタッチしていて" in text
        or "バトンタッチしていた" in text
    )
    if not (
        "バトンタッチして登場した" in text
        or "バトンタッチして登場しており" in text
        # 「このターン…バトンタッチして登場している場合」 (PL!S-pb2-000
        # ab#2) is a LiveStart STATE check, not a debut event. The bare
        # debut form 「…からバトンタッチして登場している場合」
        # (PL!SP-bp4-004-P ab#1) keeps its appearance_condition shape —
        # the movement evaluator does not check the centre position the
        # appearance evaluator enforces, so widening to that form would
        # silently drop the position gate.
        or ("バトンタッチして登場している" in text and "このターン" in text)
        or "バトンタッチして控え室に置か" in text
        or is_teita
    ):
        return None
    is_to_stage = (
        "バトンタッチして登場した" in text
        or ("バトンタッチして登場している" in text and "このターン" in text)
    )
    te_data: Dict[str, Any] = {"type": "baton_touch", "tense": "past"}
    result = {
        "type": "movement_condition",
        "movement": "baton_touch",
        "target": "self",
        "baton_touch_trigger": True,
        "text": text,
        "trigger_event": te_data,
    }
    if is_to_stage:
        te_data["location"] = "stage"
    else:
        te_data["location"] = "discard"
    # から-form: used with "baton touch FROM" (arriving member's perspective)
    # と-form: used with "baton touch WITH" (departing member's perspective)
    sep = "と" if is_teita else "から"
    # ver.1.09 (PL!HS-bp8-004-P ab#0): 「「日野下花帆」とバトンタッチして登場した
    # 場合」 is a と-form clause that still describes a STAGE arrival, so
    # `is_teita` is false and the old `sep = から` guess made the name regex
    # miss entirely — the extra draw fired after a baton touch with ANYONE.
    # Read the particle actually printed after the quoted name instead of
    # inferring it from the clause ending.
    printed_sep = re.search(r"「([^」]+)」(から|と)バトンタッチ", text)
    if printed_sep:
        sep = printed_sep.group(2)
    m = re.search(rf"「([^」]+)」{sep}バトンタッチ", text)
    if m:
        result["characters"] = [m.group(1)]
        te_data["source_character"] = m.group(1)
    # 「名」以外の...から/とバトンタッチ — exclude this character
    m = re.search(rf"「([^」]+)」以外の.*{sep}バトンタッチ", text)
    if m:
        result["exclude_characters"] = [m.group(1)]
        te_data["exclude_characters"] = [m.group(1)]
    m = re.search(rf"『([^』」]+)』{sep}バトンタッチ", text)
    if m:
        te_data["source_group"] = m.group(1)
        # Also add to characters if not yet set
        if "characters" not in result:
            result["characters"] = [m.group(1)]
    # と-form: also try 『X』のメンバーとバトンタッチ (group name before の)
    if is_teita:
        gns = extract_all_groups(text)
        if gns:
            result["group_names"] = gns
            if "characters" not in result:
                result["characters"] = gns[:1]
    count_m = re.search(rf"(\d+)人{sep}バトンタッチ", text)
    if count_m:
        te_data["min_count"] = as_int(count_m.group(1))
    # Extract cost limit (e.g., "コスト10以上" → cost_limit=10, cost_limit_operator=">=")
    cl_op = extract_cost_limit_with_operator(text)
    if cl_op:
        result["cost_limit"] = cl_op[0]
        result["cost_limit_operator"] = cl_op[1]
    else:
        # Exact cost like "コスト7のメンバーから" → cost 7, operator ==
        # Parser previously missed this because extract_cost_limit_with_operator requires 以上/以下
        cl = extract_cost_limit(text)
        if cl is not None and "コスト" in text and "メンバーから" in text and "バトンタッチ" in text:
            result["cost_limit"] = cl
            result["cost_limit_operator"] = "=="
    # Extract group_names (for から-form, this is handled below)
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    # Extract card_property
    cp = detect_card_property(text)
    if cp:
        result["card_property"] = cp[0]
        if cp[1]:
            result["negation"] = True
    # Extract cost comparison (e.g. "コストが低い" → comparison_type=cost, operator=<)
    if "コスト" in text and ("低い" in text or "高い" in text):
        te_data["cost_comparison"] = {
            "operator": "<" if "低い" in text else ">",
            "relative_to": "activating",
        }
    if detect_exclude_self(text):
        result["exclude_self"] = True
    if "能力を持たない" in text or "能力も持たない" in text:
        result["ability_filter"] = "no_ability"
    return result


def _try_temporal_count(text):
    if not (
        ("このターン" in text or "ターン目" in text)
        and ("回" in text or "登場" in text)
    ):
        return None
    result = {
        "type": "temporal_condition",
        "temporal": "this_turn",
        "text": text,
        "trigger_event": {"type": "temporal_count"},
    }
    m = re.search(r"(\d+)回", text)
    if m:
        result["count"] = as_int(m.group(1))
        result["trigger_event"]["count"] = as_int(m.group(1))
    elif "登場" in text and "回" not in text:
        result["count"] = 1
    if "ライブフェイズ" in text:
        result["phase"] = "live_phase"
    else:
        _apply_phase_restriction(text, "main_phase", result, result["trigger_event"])
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    if "エリアすべて" in text:
        result["all_areas"] = True
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    return result


def _try_or(text):
    # Delegate to the specialized OR helpers first — they build richer
    # movement/live_success legs than a generic split can. Falls back to the
    # generic split (handles compound triggers like this B4/かのん pattern).
    for specialized in (
        _try_live_success_or_move,
        _try_appear_or_move,
    ):
        try:
            specialized_result = specialized(text)
        except (KeyError, IndexError):
            specialized_result = None
        if specialized_result is not None:
            return specialized_result
    # OR trigger patterns: "A あるか、B" / "A するか、B" / "A たか、B" / "A か、B"
    # Split candidates from most-specific marker to generic "か、".
    # Only accept when every part parses into a real condition (guards against
    # generic "か、" that appears inside single clauses, e.g. "できるか、できないか").
    markers = ["あるか、", "するか、", "たか、", "か、"]
    for marker in markers:
        if marker not in text:
            continue
        parts = [p.strip() for p in text.split(marker) if p.strip()]
        if len(parts) < 2:
            continue
        # Restore "ある" suffix lost during split on "あるか、"
        if marker == "あるか、":
            parts = [
                p + "ある" if i < len(parts) - 1 else p
                for i, p in enumerate(parts)
            ]
        parsed = [parse_condition(p) for p in parts]
        if len(parsed) < 2 or any(
            p is None or p.get("type") in ("custom",) for p in parsed
        ):
            continue
        result = {
            "type": "or_condition",
            "operator": "or",
            "conditions": parsed,
            "text": text,
        }
        result = _fix_distributed_baton_arrival(result, text)
        leg_events = []
        for leg in result.get("conditions", []):
            event = leg.get("trigger_event")
            if event and event not in leg_events:
                leg_events.append(event)
        if leg_events:
            result["trigger_event"] = {
                "type": "or",
                "events": leg_events,
            }
        return result
    return None


def _fix_distributed_baton_arrival(result, text):
    """Fix "このメンバーか、ほかのメンバーがバトンタッチして登場(したとき)".

    The baton-touch arrival distributes over BOTH disjuncts (self arrival OR
    other-member arrival). The generic か、 split above misreads the first leg
    as a static presence check ("このメンバー" on stage — always true once
    staged), so the ability fires on any trigger scan, e.g. a plain debut.
    Rewrite that leg as the self-arrival movement leg; the engine's
    baton_touch evaluator (replaced-in-own-waitroom gate) handles the rest.
    """
    if result.get("type") != "or_condition":
        return result
    if "このメンバーか、" not in text or "バトンタッチして登場" not in text:
        return result
    conds = result.get("conditions", [])
    if len(conds) < 2:
        return result
    last = conds[-1]
    if not (last.get("type") == "movement_condition"
            and last.get("movement") == "baton_touch"):
        return result
    fixed = False
    new_conds = []
    for leg in conds[:-1]:
        if (leg.get("type") == "location_condition"
                and "このメンバー" in leg.get("text", "")
                and leg.get("trigger_event") is None):
            new_conds.append({
                "type": "movement_condition",
                "movement": "baton_touch",
                "target": leg.get("target", "self"),
                "baton_touch_trigger": True,
                "text": text,
                "trigger_event": {
                    "type": "baton_touch",
                    "tense": "past",
                    "location": "stage",
                },
            })
            fixed = True
        else:
            new_conds.append(leg)
    if not fixed:
        return result
    new_conds.append(last)
    result = dict(result)
    result["conditions"] = new_conds
    return result


def _extract_place_restriction_destination(text):
    """Extract the destination zone for a "cannot_place" restriction.

    Looks for patterns like:
      "成功ライブカード置き場に置くことができない" -> "success_live_zone"
      "ライブカード置き場に置くことができない" -> "live_card_zone"
      "控え室に置くことができない" -> "discard"
      "手札に置くことができない" -> "hand"
      "ステージに置くことができない" -> "stage"
      "エネルギー置き場に置くことができない" -> "energy_zone"
    """
    if "成功ライブカード置き場" in text:
        return "success_live_zone"
    if "ライブカード置き場" in text:
        return "live_card_zone"
    if "控え室" in text:
        return "discard"
    if "手札" in text:
        return "hand"
    if "エネルギー置き場" in text:
        return "energy_zone"
    if "ステージ" in text:
        return "stage"
    return None


def _try_either_target(text):
    if "自分か相手の" not in text:
        return None
    m = re.search(r"自分か相手の(.+?)(?:に|が|にある)", text)
    if not m:
        return None
    loc_text = m.group(1).strip()
    LOC_MAP = {
        "成功ライブカード置き場": "success_live_zone",
        "ライブカード置き場": "live_card_zone",
        "控え室": "discard",
        "手札": "hand",
        "ステージ": "stage",
        "エネルギー置き場": "energy_zone",
    }
    for kw, code in LOC_MAP.items():
        if kw in loc_text:
            result = {
                "type": "location_condition",
                "location": code,
                "target": "either",
                "text": text,
            }
            cl = extract_cost_limit(text)
            if cl:
                result["cost_limit"] = cl
            op = extract_operator(text)
            if op:
                result["cost_limit_operator"] = op
            return result
    return None


def _try_movement(text):
    """Area movement event: member moved between areas on stage.
    E.g. このメンバーがエリアを移動したとき (this member moved areas).
    Also handles G17: "エネルギーが置かれたとき" (energy placed into the zone,
    no から/source) — an event-based auto trigger that must fire only on the
    actual placement. e.g. "自分のカードの効果によって、自分のエネルギー置き場に
    エネルギーが置かれたとき". "から...に置かれた" (zone_change) is handled by
    _try_zone_placement.

    **The non-past 「〜が置かれるたび」 form is an EVENT too, and was excluded here
    deliberately until 2026-10-04.** Hazuki `PL!SP-bp4-016-N` reads
    「カードの効果によって自分のエネルギー置き場にエネルギーカードが置かれるたび」;
    「たび」 is habitual-present, so it does not carry 「置かれた」, the rule bailed, and
    the clause fell through to the generic extractor as a `comparison_condition` with
    **no operator and no count** — `compare_counts` reads a missing operator as `>=`, so
    it evaluated as `count >= 0` and was true on every board. The comment in
    `own_effect_energy_placed_each_time_gain_heart06_test.rs` recorded this honestly
    ("Condition: compares count of energy cards >= 0") and worked around it by seeding an
    energy card in every fixture, because the positive passes identically either way.

    What actually gated her was never the condition: it was the `each_time`
    movement-event scan guard. So the exclusion bought nothing and cost the clause its
    own meaning — a reader of the parse could not tell 「when energy is in the zone」
    (a state) from 「each time energy is placed there」 (an event), which is the whole
    difference the card is about. Accepting it here gives the identical shape its sibling
    already produces (`PL!SP-bp5-004-P`, 「〜置き場にエネルギーが置かれたとき」 →
    `movement_condition` + `trigger_event.energy_placed`), so the two clauses stop
    disagreeing about the same Japanese.

    The non-past form requires the energy card to be the grammatical SUBJECT
(「〜が置かれる」), which is what makes it a placement that happened rather than a
destination being described; a destination reads 「〜に置かれる」. Do NOT gate this on
「たび」/「とき」: those words live in the EFFECT text, not the condition clause —
`split_condition_action` strips them before dispatch, so 葉月恋's clause arrives here
already ending at 「置かれる」. Corpus blast radius is exactly one clause (葉月恋),
checked against every condition text in abilities.json.
    Sets trigger_event.watches_area_move=True when the text also watches an
    area move (absent otherwise — the normalizer strips False).
    """
    # G17: energy placed INTO the zone, no source zone. Past-tense 置かれた always; the
    # habitual-present 置かれる only with an event marker, per the docstring above.
    habitual_energy_placed = (
        "エネルギー" in text
        and "が置かれる" in text
        and "から" not in text
    )
    is_energy_placed = (
        ("エネルギー" in text and "置かれた" in text and "から" not in text)
        or habitual_energy_placed
    )
    if not (
        is_energy_placed
        or "移動した" in text
        or "移動している" in text
        or "移動する" in text
    ):
        return None
    tense = (
        "past"
        if (is_energy_placed or "移動した" in text or "移動している" in text)
        else "nonpast"
    )
    te_data: Dict[str, Any] = {
        "type": "energy_placed" if is_energy_placed else "area_move",
        "tense": tense,
    }
    if "たび" in text:
        te_data["recurrence"] = "each_time"
    is_future = (
        "移動する" in text and "移動した" not in text and "移動している" not in text
    )
    result = {
        "type": "movement_condition",
        "text": text,
        "trigger_event": te_data,
        "movement": "moves"
        if (is_future or is_energy_placed)
        else None,  # placeholder, set after generic fields
    }
    _extract_generic_fields(result, text)
    # Override movement: _extract_generic_fields may set "moved" from "置かれた"
    # patterns, but _try_movement handles area moves / energy placement, not
    # generic zone placements. Energy-placed and future area moves use "moves".
    result["movement"] = (
        "moves" if (is_future or is_energy_placed) else "position_change"
    )
    # Extract position (センター/左サイド/右サイド) and direction.
    # "センターエリアにいるメンバーがエリアを移動" → position=center, area_direction=from
    # "メンバーがセンターエリアに移動"               → position=center, area_direction=to
    if "position" not in result:
        _m = detect_position_matches(text)
        if _m:
            kw, pos = _m[0]
            result["position"] = pos
            if f"{kw}にいる" in text or f"{kw}にいて" in text:
                result["area_direction"] = "from"
        matched = {pos for _, pos in _m}
        if len(matched) > 1:
            positions_list = sorted(matched)
            result["position_compare"] = (
                positions_list[1]
                if positions_list[0] == result["position"]
                else positions_list[0]
            )
    if "position" in result:
        te_data["position"] = result["position"]
    if "移動していない" in text:
        result["negation"] = True
    # Extract "自分のカードの効果" (own card effect) constraint
    if "自分のカードの効果" in text:
        te_data["self_effect_only"] = True
    # Whether the text ALSO watches an area move (〜エリアを移動 / 移動した…).
    # Pure energy-placement texts (e.g. Ren bp7-005 ab#1:
    # "エネルギー置き場にエネルギーが置かれたとき") carry no move language,
    # while 〜か compounds (e.g. Sumire bp5-004 ab#0:
    # "このメンバーがエリアを移動するか…" ) do. The engine uses this to
    # decide whether the area-move disjunct applies; without it every S1
    # energy watcher also fires on its own area moves. True is persisted;
    # False is dropped by the pipeline normalizer, so absent means False.
    if re.search(r"エリアを移動|移動した|移動している|移動する", text):
        te_data["watches_area_move"] = True
    # Extract "エネルギーが置かれ" (energy placed) trigger. The placement verb
    # may be separated from エネルギー by a location phrase ("エネルギーが...メンバーの下に置かれた"),
    # so match on the energy subject + the 置かれ/置かれた placement verb.
    if re.search(r"エネルギー(?:カード)?が.*?(置かれ|置かれる)", text):
        te_data["energy_placed"] = True
        # "エネルギーが...メンバーの下に置かれた" → placed UNDER a member.
        if "メンバーの下に" in text:
            te_data["destination"] = "under_member"
            result["destination"] = "under_member"
    # Phase restriction: 自分のメインフェイズ / 相手のメインフェイズ
    _apply_phase_restriction(text, "main", te_data)
    return result


# 「AからBに…」 — the verbs a zone-change clause ends with.
_ZONE_CHANGE_VERBS = "置かれ|加えられ|加わる|移され|送られ"
# Same clause, with and without the destination captured. The bare form is the
# gate (it also matches when nothing sits between から and に) and the
# capturing form names the zone.
_ZONE_CHANGE_RE = re.compile(rf"から(.+?)に(?:{_ZONE_CHANGE_VERBS})")
_ZONE_CHANGE_PRESENT_RE = re.compile(rf"から.*?に(?:{_ZONE_CHANGE_VERBS})")

# Which zone a movement clause names, per direction. Both lists are ordered
# and first-match-wins because the phrases overlap — 「エネルギーデッキ」 contains
# 「デッキ」, 「エネルギー置き場」 contains 「置き場」 — and the overlap that has
# to win differs by direction: a source reads more specific energy zones
# first, a destination lists the bare zones first.
_ZONE_FROM_PHRASES = (
    (("控え室",), "discard"),
    (("ライブカード置き場",), "live_card_zone"),
    (("エネルギーデッキ",), "energy_deck"),
    (("エネルギー置き場",), "energy_zone"),
    (("デッキ",), "deck"),
    (("手札", "手元"), "hand"),
    (("ステージ",), "stage"),
)
_ZONE_TO_PHRASES = (
    (("控え室",), "discard"),
    (("手札", "手元"), "hand"),
    (("ステージ",), "stage"),
    (("ライブカード置き場",), "live_card_zone"),
    (("エネルギーデッキ",), "energy_deck"),
    (("デッキ",), "deck"),
)


def _zone_named(fragment, phrases):
    """The zone `fragment` names, or None when it names none."""
    for keywords, zone in phrases:
        if any(keyword in fragment for keyword in keywords):
            return zone
    return None


def _try_zone_placement(text):
    """Zone change event: card moves from one zone to another.
    E.g. このカードが控え室から手札に加えられた (this card added from discard to hand).

    Sets flat `source`/`destination` fields on the condition for the engine's
    `evaluate_card_count_condition` routing, plus keeps `trigger_event` for
    documentary use by `movement_condition` and phase-gate evaluation.
    """
    if not _ZONE_CHANGE_PRESENT_RE.search(text) or "バトンタッチ" in text:
        return None
    result = {
        "type": "card_count_condition",
        "count": 1,
        "operator": ">=",
        "text": text,
        "trigger_event": {
            "type": "zone_change",
        },
    }
    _extract_generic_fields(result, text)
    # The FROM zone is whatever precedes から; the TO zone is what sits between
    # から and the placement verb. Both are mirrored onto `trigger_event`.
    from_at = text.find("から")
    src = _zone_named(text[:from_at], _ZONE_FROM_PHRASES) if from_at >= 0 else None
    if src:
        result["source"] = src
        result["trigger_event"]["source"] = src
    dest_match = _ZONE_CHANGE_RE.search(text)
    dest = _zone_named(dest_match.group(1), _ZONE_TO_PHRASES) if dest_match else None
    if dest:
        result["destination"] = dest
        result["trigger_event"]["destination"] = dest
    # Phase restriction: 自分のメインフェイズに / 相手のメインフェイズに
    _apply_phase_restriction(text, "main", result["trigger_event"])
    # Remove location/locations — source+destination carry the zone info
    result.pop("location", None)
    result.pop("locations", None)
    return result


def _try_live_success_or_move(text):
    if "ライブが成功するか、" not in text or "エリアを移動" not in text:
        return None
    tense = "past" if "移動した" in text else "nonpast"
    return {
        "type": "or_condition",
        "operator": "or",
        "conditions": [
            {
                "type": "movement_condition",
                "movement": "live_success",
                "text": text,
                "trigger_event": {"type": "live_success", "tense": "past"},
                "self_target": True,
            },
            {
                "type": "movement_condition",
                "movement": "position_change",
                "text": text,
                "trigger_event": {"type": "area_move", "tense": tense},
                "self_target": True,
            },
        ],
        "text": text,
        "trigger_event": {
            "type": "or",
            "events": [
                {"type": "live_success", "tense": "past"},
                {"type": "area_move", "tense": tense},
            ],
        },
    }


def _try_appear_or_move(text):
    if "登場か、エリアを移動" not in text:
        return None
    tense = "past" if "移動した" in text else "nonpast"
    return {
        "type": "or_condition",
        "operator": "or",
        "conditions": [
            {
                "type": "appearance_condition",
                "appearance": True,
                "location": "stage",
                "text": text,
                "trigger_event": {"type": "appearance"},
            },
            {
                "type": "movement_condition",
                "movement": "moves",
                "text": text,
                "trigger_event": {"type": "area_move", "tense": tense},
            },
        ],
        "text": text,
        "trigger_event": {
            "type": "or",
            "events": [
                {"type": "appearance"},
                {"type": "area_move", "tense": tense},
            ],
        },
    }


def _try_appearance(text):
    if "登場" not in text:
        return None
    result = {
        "type": "appearance_condition",
        "appearance": True,
        "text": text,
        "trigger_event": {"type": "appearance", "location": "stage"},
    }
    # Default to stage since abilities almost always check member appearance
    result["location"] = "stage"
    # Detect "appeared from waiting room" (控え室から登場)
    if "控え室から" in text:
        result["appearance_source"] = "discard"
        result["trigger_event"]["appearance_source"] = "discard"
    # Detect "appeared from outside the hand" (手札以外から登場) — a member
    # played from the hand also 「登場」s, so this shape must exclude it.
    # `non_hand` is matched specially by evaluate_appearance_stage.
    if "手札以外から" in text:
        result["appearance_source"] = "non_hand"
        result["trigger_event"]["appearance_source"] = "non_hand"
    # Extract subject character (the one before が/を登場)
    # Pattern: 「X」が登場 → X is the subject
    # Pattern: 「A」よりコストの(大きい|高い)「B」が登場 → B is the subject
    subject = None
    m = re.search(r"「([^」]+)」[がを]登場", text)
    if m:
        subject = m.group(1)
    else:
        # Try to find the last quoted name before 登場 (the subject)
        quoted = _quoted_names(text[: text.find("登場")])
        if quoted:
            subject = quoted[-1]
    # Detect cost comparison: 「A」よりコストの(大きい|高い)「B」
    # Extract reference character A that B's cost is compared against.
    cost_ref_m = re.search(r"「([^」]+)」よりコストの(大きい|高い)", text)
    if cost_ref_m and subject:
        result["cost_reference_character"] = cost_ref_m.group(1)
        result["cost_reference_operator"] = (
            ">" if "大きい" in cost_ref_m.group(2) else ">"
        )
        # (comparison dimension is always cost — no type field emitted)
    if subject:
        # Detect position-specific character assignments (e.g.
        # "右サイドエリアに「大沢瑠璃乃」が、左サイドエリアに「安養寺姫芽」が")
        pos_char_pairs = re.findall(
            r"(右サイドエリア|左サイドエリア|センターエリア)に「([^」]+)」", text
        )
        if pos_char_pairs:
            result["positions_characters"] = [
                {"position": POSITION_KEYWORDS[pos], "character": char}
                for pos, char in pos_char_pairs
            ]
        all_quoted = _quoted_names(text)
        if all_quoted:
            result["characters"] = list(dict.fromkeys(all_quoted))
        else:
            result["characters"] = [subject]
        # Remove cost reference character from characters — it's not the one appearing
        if "cost_reference_character" in result:
            ref = result["cost_reference_character"]
            result["characters"] = [c for c in result["characters"] if c != ref]
    if "エリアすべて" in text:
        result["all_areas"] = True
    # Exclude self
    if detect_exclude_self(text):
        result["exclude_self"] = True
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    if "バトンタッチ" in text:
        result["baton_touch_trigger"] = True
        result["trigger_event"]["baton_touch"] = True
        bts = re.search(r"「([^」]+)」からバトンタッチ", text)
        if bts:
            result["baton_touch_source"] = bts.group(1)
            result["trigger_event"]["source_character"] = bts.group(1)
        # 「名」以外の...からバトンタッチ — exclude this character
        bte = re.search(r"「([^」]+)」以外の.*からバトンタッチ", text)
        if bte:
            result["exclude_characters"] = [bte.group(1)]
        count_m = re.search(r"(\d+)人からバトンタッチ", text)
        if count_m:
            result["min_baton_touch_count"] = as_int(count_m.group(1))
        # 「バトンタッチして登場していないかぎり、…する」 gates the action on
        # the event NOT having happened — encode the polarity explicitly.
        if re.search(r"バトンタッチ[^。]*?していない", text):
            result["negation"] = True
    # Propagate target from text
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    # Extract cost limit (e.g. コスト10の → cost_limit=10)
    cl = extract_cost_limit(text)
    if cl is not None:
        result["cost_limit"] = cl
    # Extract card type (e.g. メンバー → member_card)
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    # Extract position (左サイド/右サイド/センター) — skip when
    # positions_characters already encodes per-position character mappings.
    if "positions_characters" not in result:
        set_cross_position_fields(result, text)
    if "position" in result:
        result["trigger_event"]["position"] = result["position"]
    return result


def _set_energy_state_condition(text, result):
    result["type"] = "energy_state_condition"
    if "エネルギーがない" in text:
        result["negation"] = True
    if "アクティブ状態" in text:
        result["energy_state"] = "active"


def _matches_energy_state_condition(text):
    return "エネルギーがある" in text or "エネルギーがない" in text


_try_energy_state = ConditionPattern(
    condition=_matches_energy_state_condition,
    setter=_set_energy_state_condition,
)


def _set_state_condition(text, result):
    state = None
    for patterns, candidate in (
        (["ウェイト状態である", "ウェイト状態にある", "ウェイト状態の"], "wait"),
        (
            ["アクティブ状態である", "アクティブ状態にある", "アクティブ状態の"],
            "active",
        ),
    ):
        if any(pattern in text for pattern in patterns):
            state = candidate
            break
    if state is None:
        return
    result["type"] = "state_condition"
    result["state"] = state
    if state == "active" and "エネルギー" in text:
        result["resource_type"] = "energy"
    if "すべて" in text:
        result["all"] = True
    target = extract_target(text)
    if target:
        result["target"] = target
    location = extract_location(text)
    if location:
        result["location"] = location
    elif "ステージ" in text:
        result["location"] = "stage"
    card_type = extract_card_type(text)
    if card_type:
        result["card_type"] = card_type
    elif "メンバー" in text:
        result["card_type"] = "member_card"
    if "いる場合" in text or "いる" in text:
        result["count"] = 1
        result["operator"] = ">="
    groups = extract_all_groups(text)
    if groups:
        result["group_names"] = groups
    if re.search(r"この(メンバー|カード)[がは]", text) and "以外" not in text:
        result["self_target"] = True


def _matches_state_condition(text):
    return any(
        pattern in text
        for pattern in (
            "ウェイト状態である",
            "ウェイト状態にある",
            "ウェイト状態の",
            "アクティブ状態である",
            "アクティブ状態にある",
            "アクティブ状態の",
        )
    )


_try_state = ConditionPattern(
    condition=_matches_state_condition,
    setter=_set_state_condition,
)


# Comparatives that happen to CONTAIN 「ない」. Only 「少ない」 does today, but the
# set is named so the next one is a one-line addition rather than a rerun of the
# bug where 「より少ない」 set `negation: true` and made a card's ability
# permanently unsatisfiable.
_COMPARATIVE = re.compile(r"少ない|多い|長い|短い")

# Own-count vs opponent-count phrases, longest first so a shorter operator that
# appears inside a longer one cannot shadow it.
_REVEAL_COMPARATORS = (
    ("より少ない", "<"),
    ("より多い", ">"),
    ("と等しい", "="),
    ("と同じ", "="),
    ("以上", ">="),
    ("以下", "<="),
    ("未満", "<"),
)


def _try_revealed(text):
    if "エールにより公開された" not in text and "エールした" not in text:
        return None
    # 「ない」 marks a negation, but a COMPARATIVE contains it as a substring:
    # 「より少ない」 (PL!S-bp3-005-R) is "fewer", not "there is none". Without
    # stripping those, the card's two-sided count comparison arrived at the
    # engine as `negation: true` on a bare zone count — unsatisfiable in every
    # configuration, so its ライブ成功時 could never draw.
    has_negation = "ない" in _COMPARATIVE.sub("", text)
    result = {
        "type": "location_condition",
        "location": "revealed_cards",
        "target": "self",
        "text": text,
    }
    # 「エールしたとき」 (when you yell) vs 「エールにより公開された」 (when cards revealed by yell).
    # 「エールしたとき」 requires that a yell actually occurred (total_blade > 0 after modifiers).
    # If no yell was performed (e.g. all members wait), the ability should not trigger (Q264).
    if "エールしたとき" in text and "エールにより公開された" not in text:
        result["yell_trigger"] = True
    if has_negation:
        result["negation"] = True
    # TWO-SIDED count differential: 「自分の…枚数が、相手が…公開したカードの枚数より
    # 少ない場合」. The LEFT operand is this player's count in `location`; the RIGHT is
    # the OPPONENT'S count, another count rather than a literal — a shape the
    # one-sided `cost_limit`/`operator` pair cannot express. `comparison_target`
    # supplies that second side (Q153: an opponent who never live'd counts as 0
    # revealed). Exactly one card in the pool prints it.
    if "相手" in text and "公開" in text:
        for phrase, op in _REVEAL_COMPARATORS:
            if phrase in text:
                result["operator"] = op
                result["comparison_target"] = "opponent"
                # A comparison is never a negation, whatever the 少ない tail did.
                result.pop("negation", None)
                break
    # 「エールにより公開された自分のカードがすべて『G』の場合」
    # (PL!S-pb2-007-PP, PL!SP-bp7-028-L): ALL revealed cards must be in
    # the group — the generic のみ-based marking in _extract_group_scope
    # never runs on this handler's early return, so without this the
    # clause read as "any one revealed card is in the group".
    if "がすべて『" in text:
        result["all_members"] = True
    if "ブレードハートを持つ" in text or "ブレードハートを持たない" in text:
        result["card_property"] = "has_blade_heart"
    if HAS_SCORE_ICON in text:
        result["card_property"] = "has_score_icon"
    # "持たないカードが0枚" = cards WITHOUT property = 0.
    # This means NOT(at least 1 card has the property).
    # Set count:1 with operator >= so negation → false only when ≥1 match.
    if "0枚" in text:
        result["count"] = 1
        result["operator"] = ">="
    ct = extract_card_type(text)
    if ct:
        zone_keywords = ["置き場", "ゾーン"]
        if not any(kw in text for kw in zone_keywords):
            result["card_type"] = ct
    return result


def _try_opponent_choice(text):
    if "相手は" not in text or "てもよい" not in text or "そうしなかった" not in text:
        return None
    result = {
        "type": "opponent_choice_condition",
        "target": "opponent",
        "optional": True,
        "negation": True,
        "text": text,
    }
    if "手札を1枚控え室に置いてもよい" in text or "控え室に置いてもよい" in text:
        result["action"] = "discard_card"
        result["count"] = 1
        result["source"] = "hand"
        result["destination"] = "discard"
    return result


def _try_unless_pay(text):
    if "支払わないかぎり" not in text:
        return None
    result = {"type": "comparison_condition", "negation": True, "text": text}
    ec = text.count(ENERGY_ICON)
    if ec > 0:
        result["resource_type"] = "energy"
        result["count"] = ec
        result["operator"] = ">="
    return result


def _try_position_change(text):
    if (
        "ポジションチェンジしてもよい" not in text
        and "ポジションチェンジさせてもよい" not in text
        and "ポジションチェンジする" not in text
        and "フォーメーションチェンジ" not in text
    ):
        return None
    result = {
        "type": "position_change_condition",
        "action": "position_change",
        "optional": "してもよい" in text
        or "フォーメーションチェンジしてもよい" in text,
        "text": text,
    }
    if "自分と相手" in text or "相手は" in text:
        result["target"] = "both"
    if "センターエリア以外" in text:
        result["exclude_position"] = "center"
    if "センターにいる" in text:
        result["source_position"] = "center"
    # "メンバー1人をポジションチェンジ" = pick a member, don't auto-target this_member
    if "メンバー" in text and ("1人を" in text or "1人" in text):
        # Any count-based member selection implies the player chooses the target
        result["target_member"] = "select"
    return result


def _handle_position_change_fields(text, action):
    """Set position-related fields for a position_change action.

    Distinguishes three cases:
    1. Exclude:   "センターエリア以外に" → exclude_position='center'
    2. Source:    "センターにいる" → source_position='center'
    3. Destination: default → position='center'

    Clears pre-set 'position' from the keyword loop when setting source
    or exclude, to avoid ambiguity in the engine.

    Also sets exclude_self for single-target position changes per Rule 11.10.1:
    "ポジションチェンジするとは、そのメンバーを今いるエリア以外のエリアに移動させることである。"
    """
    if "センターエリア以外" in text or "センター以外" in text:
        action["exclude_position"] = "center"
        action.pop("position", None)
    elif "センター" in text:
        if "センターにいる" in text or "センターにある" in text:
            action["source_position"] = "center"
            action.pop("position", None)
        else:
            action["position"] = "center"

    # Rule 11.10.1: Position change MUST move to a different area.
    # Exclude the member's current position for single-target moves.
    # NOT for "メンバー1人を" (where the player selects a target first)
    # and NOT for formation change ("それぞれ" / multiple_targets).
    #
    # The "それぞれ" guard alone is not enough: on
    # 「自分のステージにいるメンバーをフォーメーションチェンジしてよい」 the only
    # 「それぞれ」 sits inside the parenthesised gloss, and parse_effect strips
    # parentheticals (line ~1407) BEFORE this rule runs. So the check passed and
    # exclude_self was set on 5 formation-change cards whose text never excludes
    # anyone. _is_whole_stage_formation_change recognises the printed shape directly.
    if (
        "それぞれ" not in text
        and not _is_whole_stage_formation_change(text)
        and "source_position" not in action
        and not ("メンバー" in text and ("1人" in text or "N人" in text))
    ):
        action["exclude_self"] = True


def _is_whole_stage_formation_change(text: str) -> bool:
    """True for a 「フォーメーションチェンジ」 — a reorder of your WHOLE stage.

    A formation change covers every member you control, which necessarily INCLUDES the
    activating card, so such an effect never excludes itself. Keying on the phrase alone
    is deliberate: the earlier attempt required 「自分のステージにいる」 and missed
    PL!S-bp7-012-N, whose text reads 「自分のステージに『Aqours』か『SaintSnow』の
    メンバーのみがいる場合、フォーメーションチェンジしてもよい」 — a whole-stage
    reordering stated only as 「フォーメーションチェンジ」.

    Distinct from 「このメンバーをポジションチェンジ」, which is single-target and keeps the
    exclude_self default. (ポジションチェンジ and フォーメーションチェンジ are separate
    strings; neither contains the other.)
    """
    if "フォーメーションチェンジ" not in text:
        return False
    if "このメンバー以外" in text or "このカード以外" in text:
        return False
    return True


def _try_position(text):
    # If the text has condition markers or duration markers, let the fall-through handle it
    if (
        any(m in text for m in CONDITION_MARKERS)
        or "場合" in text
        or "とき" in text
        or "なら" in text
        or DURATION_MARKER in text
    ):
        return None
    if detect_positions(text):
        return {"type": "position_condition", "text": text}
    return None


def _try_ability_filter(text):
    if "能力も持たない" not in text and "能力を持たない" not in text:
        return None
    result = {
        "type": "ability_filter_condition",
        "text": text,
        "ability_filter": "no_ability",
    }
    # Check for specific trigger type exclusions: "能力も...能力も持たない"
    # e.g., {{live_start.png|ライブ開始時}}能力も{{live_success.png|ライブ成功時}}能力も持たない
    if "能力も" in text:
        result["ability_filter"] = "no_ability_type"
        # Capture the JA alt-text (icon label), NOT the filename: the engine
        # matches these against stored trigger strings ("ライブ開始時"...).
        triggers = re.findall(r"\{\{\w+\.png\|([^}]+)\}\}能力も", text)
        if triggers:
            result["ability_filter_triggers"] = triggers
    if "ライブ" in text:
        # 「自分のライブ中のライブカードに…」 — the scanned zone is the
        # live-card zone, not the stage default.
        result["location"] = "live_card_zone"
    return result


def _try_state_change(text):
    """State change event: member transitions between active/wait.
    E.g. アクティブ状態からウェイト状態になった (member went from active to wait).

    Also covers a transition into wait with NO stated starting state
    (「自分か相手のステージにいるメンバーがウェイト状態になるたび」, PL!-PR-023-PR):
    stage members are active unless marked wait, so the effective start is
    active. A cause-attributed transition whose SUBJECT is the activating card
    itself is owned by _try_self_became_wait — leave those alone. A transition
    of ANOTHER member caused by an own-card effect is a real state-change
    trigger: it carries self_effect_only (and, for a group-qualified causer
    「自分の『X』のカードの効果」, cause_group_names) below — exactly the
    scoping _try_self_became_wait cannot express. See PL!-pb2-011-P＋ 絢瀬絵里
    ab#1 (plain) and PL!-pb2-015-P＋ 西木野真姫 ab#0 (BiBi-qualified).
    """
    named_active = "アクティブ状態からウェイト状態になった" in text or (
        "アクティブ状態" in text and "ウェイト状態" in text
    )
    becomes_wait = "ウェイト状態になる" in text or "ウェイト状態になった" in text
    # Own-card cause, optionally group-qualified: 「自分のカードの効果」 or
    # 「自分の『X』のカードの効果」. The captured group (None for the plain
    # form) is the GROUP the CAUSING card must belong to, recorded below as
    # cause_group_names — distinct from the transitioned card's own filters.
    cause_match = re.search(r"自分の(?:『([^』]+)』の)?カードの効果", text)
    if not named_active:
        if not becomes_wait:
            return None
        if any(
            k in text for k in ("効果によって", "効果で", "コストを支払うため")
        ):
            # _try_self_became_wait owns the self-card subject (「このメンバー
            # が…ウェイト状態になった」); only bail for that subject. Otherwise
            # proceed only for an own-card cause — plain or group-qualified —
            # which self_effect_only / cause_group_names scope.
            if "このメンバー" in text or "このカード" in text:
                return None
            if not cause_match:
                return None
    result = {
        "type": "state_change_condition",
        "text": text,
        "trigger_event": {"type": "state_change"},
    }

    # Detect direction
    if "ウェイト状態にな" in text or "アクティブ状態から" in text:
        result["trigger_event"]["from_state"] = "active"
        result["trigger_event"]["to_state"] = "wait"
    else:
        # Wait → active (e.g. ウェイト状態の...アクティブ状態になった)
        result["trigger_event"]["from_state"] = "wait"
        result["trigger_event"]["to_state"] = "active"

    # Extract "自分のカードの効果" (own card effect) constraint, e.g. Maki
    # pb1-015 ab#1: 自分のカードの効果によって、相手のステージにいる...
    # メンバーがウェイト状態になったとき. Absent means False (the pipeline
    # normalizer strips False). A group-qualified causer (西木野真姫
    # PL!-pb2-015 ab#0: 自分の『BiBi』のカードの効果によって…) additionally
    # scopes the cause to that group.
    if cause_match:
        result["trigger_event"]["self_effect_only"] = True
        cause_group = cause_match.group(1)
        if cause_group:
            result["trigger_event"]["cause_group_names"] = [cause_group]

    _apply_phase_restriction(text, "main", result["trigger_event"])

    # Extract target (self/opponent/both). Strip the cause phrase first: it
    # names the SEAT/group that caused the event, not the clause's subject, so
    # 「自分の『BiBi』のカードの効果によって、相手の…」 must read opponent.
    target_text = re.sub(r"自分の(?:『[^』]+』の)?カードの効果", "", text)
    tgt = extract_target(target_text)
    if tgt:
        result["target"] = tgt

    # Extract count (e.g. "3人以上" or "2枚以上")
    for pat, op, unit in [
        (r"(\d+)人以上", ">=", "人"),
        (r"(\d+)枚以上", ">=", None),
        (r"(\d+)人", "=", "人"),
        (r"(\d+)枚", "=", None),
    ]:
        m = re.search(pat, text)
        if m:
            result["count"] = as_int(m.group(1))
            result["operator"] = op
            if unit:
                result["unit"] = unit
            break

    # Extract generic fields (cost_limit, position, card_type, blade_limit,
    # etc.) from the cause-stripped text: the cause phrase 「自分の『X』のカード
    # の効果」 names the causer, not the transitioned member, so it must not
    # leak the causer's group into `group_names` (which filters the WAITED card)
    # nor flip `target` to both.
    _extract_generic_fields(result, target_text)

    return result


def _try_otherwise(text):
    """それ以外の場合 — else/otherwise condition."""
    if "それ以外の場合" not in text:
        return None
    return {"type": "otherwise_condition", "text": text}


def _card_property_from_icons(text):
    """Map 「…{{icon}}を持つ」 onto `(card_property, negated)`, or None.

    Thin wrapper over _CARD_PROPERTY_PHRASES so the icon table keeps exactly one
    definition.
    """
    for phrases, prop, negated in _CARD_PROPERTY_PHRASES:
        if any(phrase in text for phrase in phrases):
            return (prop, negated)
    return None


# A heart icon immediately before を持つ / 持たない. Covers the bare
# `{{heart_04.png|heart04}}` form, the `{{icon_heart_03.png|…}}` form, and the
# ALL-hearts `{{icon_all.png|ハート}}` form — and deliberately NOT
# `{{icon_score.png|スコア}}` or `{{icon_b_all.png|ALLブレード}}`.
_HEART_ICON_HELD_RE = re.compile(
    r"(?:{{[^}]*heart_\d\d[^}]*}}|{{icon_all\.png\|[^}]*}})(?:[^持]*)(?:持たない|を持つ)"
)


def _try_zone_card_property(text):
    """"<zone>にある…カードの中に、{{icon_X}}を持つ" — a card in a named zone, further
    filtered by a printed icon.

    Covers 「自分の成功ライブカード置き場に{{icon_score.png|スコア}}を持つ『μ's』の
    カードがある場合」 (PL!-pb2-004 園田海未) and the 「…の中に…」 phrasing on
    PL!-pb2-001 高坂穂乃果. Previously this text fell through to the generic
    extractor, which produced an unsupported `custom` type and — via
    _try_heart_possession — a member_card/stage condition that could never be true.
    """
    if "{{" not in text or "を持つ" not in text:
        return None
    prop = _card_property_from_icons(text)
    if not prop:
        return None
    card_property, negated = prop
    location = extract_location(text)
    if not location:
        return None
    result: Dict[str, Any] = {
        "type": "location_condition",
        "location": location,
        "text": text,
    }
    if "ライブカード" in text:
        result["card_type"] = "live_card"
    elif "メンバーカード" in text or "メンバー" in text:
        result["card_type"] = "member_card"
    groups = extract_all_groups(text)
    if groups:
        result["group_names"] = groups
    result["card_property"] = card_property
    if negated:
        result["negation"] = True
    return result


def _try_heart_possession(text):
    if "余剰ハート" in text:
        return None
    # 「それらがすべて{{heart_04.png|heart04}}を持つメンバーカードの場合」 (PL!HS-PR-019
    # 銀子) is ANAPHORIC: それら refers to the cards a preceding step moved, so the
    # test belongs to the generic extractor, which builds the `preceding_moved`
    # `card_count_condition` it needs. Claiming it here froze the subject to the
    # stage and the condition went true for the wrong reason.
    if re.search(r"それら|それらの|それがすべて|それらが", text):
        return None
    # The icon branch must name a HEART icon specifically.
    #
    # It used to accept any `{{icon_*}}` marker, so 「{{icon_score.png|スコア}}を
    # 持つ『μ's』のカード」 was claimed here and frozen into
    # `card_type: member_card, location: stage` — a condition that can never be
    # true, because a member card carries no スコア icon and the text names the
    # SUCCESS LIVE ZONE. That silently disabled PL!-pb2-005 星空凛, whose gained
    # 常時 is gated on exactly that clause.
    #
    # Heart icons print as `{{heart_04.png|heart04}}` (no `icon_` prefix) or
    # `{{icon_heart_03.png|…}}`, and ALL-hearts as `{{icon_all.png|ハート}}`. The
    # pattern has to keep covering all three: dropping the prefix coverage
    # regressed PL!HS-PR-019 銀子, whose 「それらがすべて{{heart_04.png|heart04}}
    # を持つメンバーカードの場合」 is an anaphoric `card_count_condition` over the
    # previously moved cards and must NOT be claimed here.
    if not _HEART_ICON_HELD_RE.search(text) and not (
        "ハート" in text and ("持たない" in text or "を持つ" in text)
    ):
        return None
    result = {
        "type": "location_condition",
        "card_type": "member_card",
        "text": text,
    }
    # Prefer the location the text actually names. "stage" is the right guess for a
    # bare 「ハートを持つ」, but not for 「成功ライブカード置き場にあるハートを持つ」.
    result["location"] = extract_location(text) or "stage"
    if text.strip().startswith("それが") and not extract_location(text):
        result.pop("location")
        result.update(
            type="card_count_condition",
            source="preceding_moved",
            count=1,
            operator=">=",
        )
    if "持たない" in text:
        result["negation"] = True
    if "icon_all" in text:
        result["heart_type"] = "all"
    # "元々持つハートの数より多い" → compare current hearts > base hearts per member
    if "元々" in text and "ハート" in text and "より多い" in text:
        result["original_value"] = True
        result["operator"] = ">"
        result["count"] = 1
    # Exclude self
    if detect_exclude_self(text):
        result["exclude_self"] = True
    return result


def _try_live_mid(text):
    if "ライブ中" not in text:
        return None
    result = {"text": text}
    score_match = re.search(r"スコア([0-9０-９]+)以下のライブカード", text)
    count_match = re.search(r"([0-9０-９]+)枚以上", text)
    if score_match:
        result["type"] = "card_count_condition"
        result["count"] = 1
        result["operator"] = ">="
        result["card_type"] = "live_card"
        result["location"] = "live_card_zone"
        result["cost_limit"] = as_int(score_match.group(1))
        result["cost_limit_operator"] = "<="
    elif count_match:
        result["type"] = "card_count_condition"
        result["count"] = as_int(count_match.group(1))
        result["operator"] = ">="
        result["card_type"] = "live_card"
        result["temporal"] = "during_live"
        if "ライブ中の" in text:
            result["location"] = "live_card_zone"
    else:
        result["type"] = "temporal_condition"
        result["temporal"] = "during_live"
    if "手札にある" in text:
        result["location"] = "hand"
    elif "ステージにいる" in text:
        result["location"] = "stage"
    # Also extract generic fields (target, location from full patterns, etc.)
    tgt = extract_target(text)
    if tgt and "target" not in result:
        result["target"] = tgt
    loc = extract_location(text)
    if loc and "location" not in result:
        result["location"] = loc
    return result


# ====================================================================
# CONDITION HANDLER REGISTRY (priority-ordered)
# ====================================================================
# Each entry: (name, priority_tier, handler_function).
# Priority tiers match the order in parse_condition's docstring.
# Handlers earlier in the list take precedence over later ones.
# Annotations show representative Japanese text → JSON type produced.
CONDITION_PATTERNS = [
    ConditionPattern("this_turn_opponent_live_success", 1, _try_this_turn_opponent_live_success),
    ConditionPattern("complex", 1, _try_complex),
    ConditionPattern("character_each", 1, _try_character_each),
    ConditionPattern("compound", 1, _try_compound),
    ConditionPattern("distinct", 1, _try_distinct),
    ConditionPattern("dual_distinct", 1, _try_dual_distinct),
    ConditionPattern("state_change", 2, _try_state_change),
    ConditionPattern("or", 2, _try_or),
    ConditionPattern("blade_count", 2, _try_blade_count),
    ConditionPattern("card_count", 3, _try_card_count),
    ConditionPattern("highest_cost_on_stage", 3, _try_highest_cost_on_stage),
    ConditionPattern("cost_override_condition", 3, _try_cost_override_condition),
    ConditionPattern("both", 3, _try_both),
    ConditionPattern("temporal_this_turn", 4, _try_temporal_this_turn),
    # 「自分のカードの効果によってウェイト状態になったとき」 — a STATE CHANGE, not a
    # count. Without this it fell through to a bare `comparison_condition` with
    # `count >= 1` and no type or location, which is VACUOUS: the enclosing
    # `or_condition` was therefore always satisfied, and PL!-pb2-021-N granted its
    # blade even when the member had neither paid a cost nor been waited.
    ConditionPattern("self_became_wait", 3, _try_self_became_wait),
    ConditionPattern("phase_gate", 4, _try_phase_gate),
    ConditionPattern("temporal_turn_phase", 4, _try_temporal_turn_phase),
    ConditionPattern("baton_touch", 4, _try_baton_touch),
    ConditionPattern("temporal_count", 4, _try_temporal_count),
    ConditionPattern("either_target", 5, _try_either_target),
    ConditionPattern("live_success_or_move", 5, _try_live_success_or_move),
    ConditionPattern("appear_or_move", 5, _try_appear_or_move),
    ConditionPattern("movement", 5, _try_movement),
    ConditionPattern("appearance", 5, _try_appearance),
    ConditionPattern("zone_placement", 5, _try_zone_placement),
    ConditionPattern("energy_state", 6, _try_energy_state),
    ConditionPattern("state", 6, _try_state),
    ConditionPattern("revealed", 6, _try_revealed),
    ConditionPattern("opponent_choice", 6, _try_opponent_choice),
    ConditionPattern("unless_pay", 6, _try_unless_pay),
    ConditionPattern("position_change", 7, _try_position_change),
    ConditionPattern("position", 7, _try_position),
    ConditionPattern("ability_filter", 7, _try_ability_filter),
    ConditionPattern("otherwise", 7, _try_otherwise),
    ConditionPattern("zone_card_property", 7, _try_zone_card_property),
    ConditionPattern("heart_possession", 7, _try_heart_possession),
    ConditionPattern("live_mid", 7, _try_live_mid),
]

# Conditions are ordered by TIER, not by list position: tier 1 clauses are the
# whole-sentence shapes, tier 7 the narrow fragments. The table is already in
# tier order, so registration index is the priority and the `tier` argument is
# documentation. (It used to drive `tier * 100 + index`, which silently breaks
# the tiering the moment the table passes 100 rows.)
#
# Rules whose clause shape must beat the whole-sentence handlers append to
# _CONDITION_DISPATCH_ORDER below; register all of them in one pass further
# down, once every handler is defined.
_CONDITION_DISPATCH_ORDER: List[Tuple[str, ConditionPattern]] = [
    (_rule.name, _rule) for _rule in CONDITION_PATTERNS
]
