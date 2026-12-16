"""Stage/temporal condition handlers (A9 split, D93).

Leaf module: imports parser_utils / parser_text / parser_fields /
parser_condh_movement / parser_appearance / parser_condh
(TEMPORAL_PATTERNS marker only), plus lazy-delegate parse_condition
from parser.py (X12). Band moved verbatim from parser_condh.py (stage-area
spellings + highest-cost-on-stage, both, activated-this-turn marking,
self-became-wait, temporal-this-turn, phase gate, temporal turn
phase, baton touch, temporal count, OR). parser_condh re-exports
these names so the CONDITION_PATTERNS registry and parser.py wiring
are unchanged.
"""

import re
from typing import Any, Dict, Tuple

from parser_utils import (
    POSITION_KEYWORDS,
    as_int,
    detect_card_property,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_target,
    note_swallowed_parse_error,
)
from parser_text import (
    _apply_phase_restriction,
    extract_location,
    extract_phase_gate,
)
from parser_fields import detect_exclude_self
from parser_condh_movement import _fix_distributed_baton_arrival
from parser_appearance import _try_appear_or_move, _try_live_success_or_move
from parser_condh import TEMPORAL_PATTERNS

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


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
        except (KeyError, IndexError) as e:
            # Counted (A6): the generic split below is the designed
            # fallback, but a rising count means a specialized helper is
            # tripping on shapes it should handle.
            note_swallowed_parse_error(f"try_or:{specialized.__name__}:{type(e).__name__}")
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
