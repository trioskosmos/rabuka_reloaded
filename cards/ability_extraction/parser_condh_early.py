"""Early condition handlers (A9 split, D89).

Leaf module: imports parser_utils / parser_text / parser_fields /
parser_condh (COMPOUND_OPERATOR marker only), plus lazy-delegate
parse_condition from parser.py (X12). Band moved verbatim from
parser_condh.py (this-turn opponent live-success, complex delegate,
character-each, compound, dual-distinct, distinct, blade-count).
parser_condh re-exports these names (import placed after its marker
constants, alongside the tail re-export) so the CONDITION_PATTERNS
registry and parser.py wiring are unchanged.
"""

import re

from parser_utils import (
    ConditionPattern,
    as_int,
    extract_all_groups,
    extract_card_type,
    extract_target,
)
from parser_text import (
    extract_location,
    extract_locations,
    parse_complex_condition,
)
from parser_fields import _quoted_names
from parser_condh import COMPOUND_OPERATOR

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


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
