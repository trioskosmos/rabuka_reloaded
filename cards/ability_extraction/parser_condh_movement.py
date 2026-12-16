"""Movement/zone condition handlers (A9 split, D91).

Leaf module: imports parser_utils / parser_text / parser_enrich only;
no bind()-injected names are needed. Band moved verbatim from
parser_condh.py (distributed baton arrival fix, place-restriction
destination extraction, either-target, movement/energy-placed,
zone-change verbs/phrases, zone placement). parser_condh re-exports
these names so the CONDITION_PATTERNS registry and parser.py wiring
are unchanged.
"""

import re
from typing import Any, Dict

from parser_utils import (
    detect_position_matches,
    extract_cost_limit,
    extract_operator,
)
from parser_text import _apply_phase_restriction
from parser_enrich import _extract_generic_fields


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
