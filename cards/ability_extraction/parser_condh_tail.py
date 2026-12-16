"""Late-dispatch condition handlers (A9 split, D88).

Leaf module: imports parser_utils / parser_text / parser_enrich /
parser_defaults / parser_fields / parser_condh (marker constants
only) — no bind()-injected names are needed. Band moved verbatim
from parser_condh.py (opponent-choice, unless-pay, position-change,
position, ability-filter, state-change, otherwise, card-property-
from-icons, zone card-property, heart possession, live-mid).
parser_condh re-exports these names (import placed after its marker
constants so the condh->tail->condh import resolves) so the
CONDITION_PATTERNS registry and parser.py wiring are unchanged.
"""

import re
from typing import Any, Dict

from parser_utils import (
    ENERGY_ICON,
    as_int,
    extract_all_groups,
    extract_target,
)
from parser_text import (
    _apply_phase_restriction,
    extract_location,
)
from parser_enrich import _extract_generic_fields
from parser_defaults import _CARD_PROPERTY_PHRASES
from parser_fields import detect_exclude_self, detect_positions
from parser_condh import CONDITION_MARKERS, DURATION_MARKER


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
