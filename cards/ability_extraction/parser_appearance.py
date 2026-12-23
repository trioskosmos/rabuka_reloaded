"""Appearance/state condition handlers (A9 split, D90).

Leaf module: imports parser_utils / parser_text / parser_fields only;
no bind()-injected names are needed. Band moved verbatim from
parser_condh.py (live-success-or-move, appear-or-move, appearance,
energy-state, state, and revealed-card conditions). parser_condh
re-exports these names so the CONDITION_PATTERNS registry and
parser.py wiring are unchanged.
"""

import re

from parser_utils import (
    ConditionPattern,
    HAS_SCORE_ICON,
    POSITION_KEYWORDS,
    as_int,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit,
    extract_target,
)
from parser_text import extract_location
from parser_fields import (
    _quoted_names,
    detect_exclude_self,
    set_cross_position_fields,
)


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
    # 「エールにより公開された相手のカードの中に…」 scopes the reveal pool to
    # the OPPONENT (PL!S-PR-046-PR). Kept off the two-sided differential
    # (「自分の…枚数が、相手が…公開したカードの枚数より少ない場合」), where
    # both names appear and the LEFT side is this player's own count - that
    # shape is handled by the comparison_target branch below.
    if "相手" in text and "自分" not in text:
        result["target"] = "opponent"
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
