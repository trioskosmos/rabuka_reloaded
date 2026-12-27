"""Conditional/alternative effect handlers (A9 split, D74).

Leaf module: imports parser_utils / parser_text / parser_perunit /
parser_finalize / parser_condh / parser_fields only, plus
lazy-delegate parse_action/parse_condition/parse_effect from
parser.py (X12). Band moved verbatim from parser_cascade.py (activation
history tiers, conditional alternatives, character-specific gains,
cost modification, answer choices, each-time watchers, and the
opponent-action family). parser_cascade re-exports these names so
parser.py / parser_effect_rules wiring is unchanged.
"""

import re

from parser_utils import (
    ENERGY_ICON,
    EffectPattern,
    HEART_REF,
    SPLIT_LIMIT,
    _is_real_condition,
    as_int,
    heart_id,
    make_conditional_on_optional,
    make_sequential,
)
from parser_text import split_condition_action
from parser_perunit import CHOICE_MARKER
from parser_finalize import (
    _ALT_INHERITED_KEYS,
    _ALT_INHERITED_KEYS_WITH_VALUES,
)
from parser_condh import _try_or
from parser_fields import detect_exclude_self

def parse_action(*args, **kwargs):
    """Lazy delegate to parser.py's parse_action (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_action as _impl

    return _impl(*args, **kwargs)


def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


CONDITIONAL_SEQUENTIAL_MARKER = "そうした場合"
EACH_TIME_MARKER = "たび"
ABILITY_RESOLVE_MARKER = "能力が解決"
ALTERNATIVE_MARKER = "代わりに"


def _try_activation_history_tiers(text):
    """このターン…アクティブにしていた場合 tiers (Q203 Cara Tesoro).

    「このターン、自分の『G』のカードの効果によってウェイト状態の自分の
    エネルギーをアクティブにしていた場合、E1。さらに、…メンバーもアクティブに
    していた場合、代わりにE2。」

    The clauses are HISTORICAL conditions over this turn's activations — not
    state checks. Emitted as from/to state_change conditions with turn scope
    and source-group attribution; the engine evaluates them against
    GameState::turn_state_changes (see evaluate_state_change_condition).
    """
    if "アクティブにしていた場合" not in text or "さらに" not in text:
        return None

    def activation_cond(clause):
        gm = re.search(r"『([^』]+)』のカードの効果によって", clause)
        kind = "energy_card" if "エネルギー" in clause else "member_card"
        body = clause if clause.startswith("このターン") else "このターン、" + clause
        cond = {
            "type": "state_condition",
            "state": "active",
            "from_state": "wait",
            "to_state": "active",
            "temporal": "this_turn",
            "card_type": kind,
            "target": "self",
            "text": body,
        }
        if gm:
            cond["group_names"] = [gm.group(1)]
        else:
            return None
        return cond

    parts = [p.strip() for p in text.split("。") if p.strip()]
    if len(parts) < 2 or "さらに" not in parts[1]:
        return None

    m1 = re.match(r"^(.*?アクティブにしていた場合)、?(.*)$", parts[0])
    if not m1:
        return None
    cond1 = activation_cond(m1.group(1))
    if cond1 is None:
        return None
    effect1_text = m1.group(2).strip().lstrip("、")
    e1 = parse_effect(effect1_text)
    if e1.get("action") in ("custom", "do_nothing", None):
        return None

    second = parts[1]
    if second.startswith("さらに、"):
        second = second[len("さらに、"):]
    elif second.startswith("さらに"):
        second = second[len("さらに"):]
    m2 = re.match(r"^(.*?アクティブにしていた場合)、?(.*)$", second)
    if not m2:
        return None
    cond2 = activation_cond(m2.group(1))
    if cond2 is None:
        return None
    effect2_text = m2.group(2).strip().lstrip("、")
    if effect2_text.startswith("代わりに"):
        effect2_text = effect2_text[len("代わりに"):]
    e2 = parse_effect(effect2_text)
    if e2.get("action") in ("custom", "do_nothing", None):
        return None

    # Tier 2 requires BOTH activations: energy AND member.
    return {
        "text": text,
        "action": "conditional_alternative",
        "condition": cond1,
        "primary_effect": dict(e1, text=effect1_text),
        "alternative_condition": {
            "type": "compound",
            "operator": "and",
            "conditions": [cond1, cond2],
            "text": "さらに、" + m2.group(1),
        },
        "alternative_effect": dict(e2, text=effect2_text),
    }


def _try_energy_ahead_alternative(text):
    """〜置いてもよい。そうしたとき、相手のエネルギーが自分よりN1枚多い場合、E1。
    N2枚以上多い場合、代わりにE2。 — tiered relative-energy alternative
    (bp7-023-L family). The optional move gates the tiered comparison:
    「そうしたとき」 means E1/E2 only apply if the move was made."""
    if "そうしたとき" not in text or "相手のエネルギーが自分より" not in text:
        return None
    pre, sep, rest = text.partition("そうしたとき、")
    if not sep:
        return None
    m = re.search(
        r"相手のエネルギーが自分より(\d+)枚多い場合、([^。]+)。(\d+)枚以上多い場合、代わりに([^。]+)",
        rest,
    )
    if not m:
        return None
    n1, eff1_text, n2, eff2_text = m.group(1), m.group(2), m.group(3), m.group(4)
    move_text = pre.strip().rstrip("。")
    ct, at = split_condition_action(move_text)
    move = parse_action(at or move_text)
    if not isinstance(move, dict):
        return None
    primary = parse_action(eff1_text)
    alternative = parse_action(eff2_text)
    if not isinstance(primary, dict) or not isinstance(alternative, dict):
        return None
    inner = {
        "text": "そうしたとき、" + m.group(0),
        "action": "conditional_alternative",
        "condition": {
            "type": "comparison_condition",
            "comparison_type": "energy_relative",
            "count": as_int(n1),
            "operator": "==",
            "target": "self",
            "text": f"相手のエネルギーが自分より{n1}枚多い場合",
        },
        "primary_effect": primary,
        "alternative_condition": {
            "type": "comparison_condition",
            "comparison_type": "energy_relative",
            "count": as_int(n2),
            "operator": ">=",
            "target": "self",
            "text": f"{n2}枚以上多い場合",
        },
        "alternative_effect": alternative,
    }
    result = make_sequential({"text": text}, [move, inner])
    if ct:
        cond = parse_condition(ct)
        if _is_real_condition(cond):
            result["condition"] = cond
    return result


def _try_cost_set_from_reference(text):
    """「…を選ぶ。ライブ終了時まで、このメンバーのコストは、選んだメンバーが
    元々持つコストよりN低い/高い値に等しくなる。これによりこのカードのコストが
    M以上になった場合、…を得る。」 — cost mirror from a selected member plus an
    optional threshold followup (bp5-005-R 徒町小鈴 family)."""
    key = "のコストは、選んだメンバーが元々持つコストより"
    if key not in text:
        return None
    head, sep, tail = text.partition("これにより")
    m = re.search(
        r"^(?P<sel>[^。]*を選ぶ)。"
        r"(?P<dur>ライブ終了時まで|このターン中)?、?"
        r"この(?:メンバー|カード)のコストは、"
        r"選んだメンバーが元々持つコストより(?P<n>\d+)(?P<dir>低い|高い)値に等しくなる",
        head.strip(),
    )
    if not m:
        return None
    select_part = parse_action(m.group("sel"))
    if not isinstance(select_part, dict):
        return None
    n = as_int(m.group("n"))
    offset = -n if m.group("dir") == "低い" else n
    dur_txt = m.group("dur") or "ライブ終了時まで"
    duration = "live_end" if "ライブ" in dur_txt else "this_turn"
    modify = {
        "action": "modify_cost",
        "operation": "set_from_reference",
        "cost_reference": "previous_moved_card",
        "cost_offset": offset,
        "duration": duration,
        "card_type": "member_card",
        "target": "self",
        "text": m.group(0)[len(m.group("sel")) + 1 :],
    }
    result = {
        "action": "conditional_on_result",
        "primary_effect": make_sequential({}, [select_part, modify]),
    }
    if sep:
        mt = re.match(r"このカードのコストが(\d+)以上になった場合、(.*)", tail.strip().rstrip("。"))
        if mt:
            result["result_condition"] = {
                "type": "comparison_condition",
                "comparison_type": "cost",
                # Explicit subject marker: compare THE ACTIVATING CARD's current
                # effective cost. Distinguishes from Rina-style 「合計コストがN」
                # conditions (no location), which sum moved-card costs.
                "location": "activating_card",
                "count": as_int(mt.group(1)),
                "operator": ">=",
                "target": "self",
                "text": f"これによりこのカードのコストが{mt.group(1)}以上になった場合",
            }
            followup = parse_action(mt.group(2))
            if isinstance(followup, dict):
                result["followup_action"] = followup
    return result


def _inherit_condition_context(result, alt_cond, keys=_ALT_INHERITED_KEYS):
    """Let a shorthand secondary condition borrow context from the main one."""
    main_cond = result.get("condition")
    if not main_cond:
        return
    for key in keys:
        if key in main_cond and key not in alt_cond:
            alt_cond[key] = main_cond[key]


def _try_conditional_alternative(text):
    """代わりに — conditional alternative effects."""
    if ALTERNATIVE_MARKER not in text:
        return None
    # If choice marker is present before the alternative marker,
    # the choice handler should handle this text instead
    if CHOICE_MARKER in text and text.find(CHOICE_MARKER) < text.find(
        ALTERNATIVE_MARKER
    ):
        return None
    # If 代わりに is inside quoted text that ends with 」を得る (gain_ability
    # pattern), skip — the inline gain_ability handler in parse_action will
    # process it and the inner effect will be parsed from the quoted text.
    alt_pos = text.find(ALTERNATIVE_MARKER)
    qs = text.rfind("「", 0, alt_pos)
    qe = text.find("」", qs) if qs >= 0 else -1
    if qs >= 0 and qe >= 0 and alt_pos > qs and alt_pos < qe:
        after = text[qe + 1 :].strip()
        if after.startswith("を得る") or after.startswith("を得る。"):
            return None
    parts = text.split(ALTERNATIVE_MARKER, 1)
    if len(parts) != 2:
        return None
    primary_text = parts[0].strip()
    result = {
        "text": text,
        "action": "conditional_alternative",
        "alternative_effect": parse_action(parts[1].strip()),
    }
    ct, at = split_condition_action(primary_text)
    if ct:
        if "成功ライブカード置き場に置く" in ct:
            result["condition"] = {
                "type": "location_condition",
                "location": "success_live_card_zone",
                "card_type": "live_card",
                "text": ct,
            }
            # The alternative replaces the original placement, so it lands in
            # the SAME zone. Without an explicit destination the engine's move
            # would have nowhere to put the card.
            alt = result.get("alternative_effect")
            if isinstance(alt, dict) and not alt.get("destination"):
                alt["destination"] = "success_live_zone"
        else:
            cond = parse_condition(ct)
            if _is_real_condition(cond):
                result["condition"] = cond
    if at:
        # Check for secondary condition in action text (e.g. "2枚以上いる場合")
        # This handles the "代わりに" (instead of) pattern where a stricter
        # tiered condition qualifies the alternative effect.
        # Also handle "それらが両方ある場合" (both exist) pattern.
        if "両方" in at:
            sec_text = "それらが両方ある場合"
            alt_cond = parse_condition(sec_text)
            if _is_real_condition(alt_cond):
                _inherit_condition_context(
                    result, alt_cond, _ALT_INHERITED_KEYS_WITH_VALUES
                )
                result["alternative_condition"] = alt_cond
            at = at.replace(sec_text, "").strip().strip("、").strip()
        secondary_m = re.search(r"([^、。]*\d+)枚以上[いあ]る場合", at)
        if secondary_m:
            sec_text = secondary_m.group(0)
            alt_cond = parse_condition(sec_text)
            if _is_real_condition(alt_cond):
                # Inherit location/group/position context from the main condition
                # since the secondary text ("2枚以上ある場合") omits the zone/group
                _inherit_condition_context(result, alt_cond)
                result["alternative_condition"] = alt_cond
            at = at.replace(sec_text, "").strip().strip("、").strip()
        result["primary_effect"] = parse_action(at)
    # When an alternative_condition exists, the base "N枚" in the primary
    # condition means "at least N" (not exactly N), since a stricter tier
    # overrides it.  Change operator from "=" to ">=".
    if "alternative_condition" in result and "condition" in result:
        cond = result["condition"]
        if cond.get("operator") == "=" and cond.get("type") == "card_count_condition":
            cond["operator"] = ">="
    return result


def _character_gain(eff, resource, count, heart_color=None):
    """A 「「X」N人は…を得る」 clause resolved to a gain_resource action.

    `heart_color` goes directly after `resource` because that is where the
    emitted JSON has always put it; appending it at the end would reorder keys
    in the generated file.
    """
    action = {"action": "gain_resource", "resource": resource}
    if heart_color:
        action["heart_color"] = heart_color
    action.update(
        {
            "count": count,
            "characters": [eff["character"]],
            "card_type": "member_card",
            "target": "self",
            "target_count": eff["count"],
        }
    )
    return action


def _try_character_specific(text):
    """「X」N人はYを、「Z」N人はWを得る — character-specific effects."""
    m = re.search(r"「([^」]+)」\d+人は(.+?)を、「([^」]+)」\d+人は(.+?)を得る", text)
    if not m:
        return None
    effects = []
    for part in text.split("、"):
        pm = re.search(r"「([^」]+)」(\d+)人は(.+?)を得る", part) or re.search(
            r"「([^」]+)」(\d+)人は(.+?)を", part
        )
        if pm:
            effects.append(
                {
                    "character": pm.group(1),
                    "count": as_int(pm.group(2)),
                    "resources": pm.group(3),
                }
            )
    if effects:
        # Build gain_resource actions per character, then group by character
        per_char_actions = []
        for eff in effects:
            char_acts = []
            resources_text = eff["resources"]
            heart_m = re.search(HEART_REF, resources_text)
            blade_count = resources_text.count("icon_blade.png")
            heart_color = heart_id(heart_m.group(1)) if heart_m else None
            if blade_count > 0:
                char_acts.append(
                    _character_gain(eff, "blade", blade_count)
                )
            if heart_color:
                heart_count = resources_text.count(heart_m.group(0)) if heart_m else 1
                char_acts.append(
                    _character_gain(eff, "heart", heart_count, heart_color=heart_color)
                )
            if len(char_acts) == 1:
                per_char_actions.append(char_acts[0])
            else:
                per_char_actions.extend(char_acts)
        if len(per_char_actions) == 1:
            result = per_char_actions[0]
        else:
            result = make_sequential({}, per_char_actions)
        return result
    return None


def _try_activation_suffix(text):
    """この能力は～場合のみ起動できる/発動する — activation condition at text end."""
    m = re.search(r"この能力は、(.+?)場合のみ(?:起動できる|発動する)", text)
    if not m:
        return None
    suffix = m.group(0).split("場合のみ")[-1]
    cond_text = "この能力は、" + m.group(1).strip() + "場合のみ" + suffix
    action_text = text.replace(cond_text, "").strip().rstrip("。")
    action = parse_effect(action_text)
    result = {"text": text}
    result.update(action)
    cond_parsed = parse_condition(m.group(1).strip() + "場合")
    if _is_real_condition(cond_parsed):
        result["activation_condition_parsed"] = cond_parsed
    return result


def _make_cost_mod_action(text_part, operation="decrease"):
    """Build a modify_cost action dict from text."""
    a = parse_action(text_part)
    a["action"] = "modify_cost"
    a["operation"] = operation
    ic = text_part.count(ENERGY_ICON)
    if ic > 0:
        a["count"] = ic
    if "グループ名" in text_part and "につき" in text_part:
        a["per_unit"] = True
        a["per_unit_type"] = "group_name"
        cm = re.search(r"(\d+)種類", text_part)
        if cm:
            a["per_unit_count"] = as_int(cm.group(1))
    return a


def _try_cost_modification(text):
    """コストは～につき～減る — cost modification with per-unit scaling.
    Handles: "action。コストは～につき～減る" (sequential) and
    "この能力を起動するためのコストは～につき～減る" (flat modify_cost)."""
    energy_count = text.count(ENERGY_ICON)
    cost_prefixes = ("コストは", "この能力を起動するためのコストは")
    if not any(p in text for p in cost_prefixes):
        return None
    # ver.1.09 (PL!N-bp8-005): the increase direction (「1枚につき、1増える」)
    # is the mirror of the reduction one — same per-unit shape, operation=add.
    increase = ("増える" in text or "増やす" in text)
    if "につき" not in text or (not increase and "減る" not in text and "少なくなる" not in text):
        return None
    if "。" in text:
        parts = text.split("。", 1)
        if len(parts) == 2:
            first, second = parts[0].strip(), parts[1].strip()
            if any(p in second for p in cost_prefixes):
                op = "subtract"
                # Parse the first part as the main effect and the second as a
                # modify_cost modifier, then combine them as sequential so both
                # are preserved in the output.
                main_effect = parse_effect(first)
                cost_mod = _make_cost_mod_action(second, op)
                if main_effect and main_effect.get("action", "custom") not in (
                    "custom",
                    "do_nothing",
                ):
                    return make_sequential(
                        {"text": text}, [main_effect, cost_mod]
                    )
                # Fallback: if main effect didn't parse, return just cost mod
                return _make_cost_mod_action(second, op)
    value_match = re.search(r"(\d+)(少なくなる|減る|増える|増やす)", text)
    value = as_int(value_match.group(1)) if value_match else energy_count
    result = {
        "action": "modify_cost",
        "operation": "add" if increase else "subtract",
        "text": text,
        "value": value,
    }
    # Location: "手札にある" → hand, and emit a condition so the engine
    # only activates this effect when the card is actually in hand.
    if "手札" in text:
        result["location"] = "hand"
        if "手札にある" in text or "手札にいる" in text:
            result["condition"] = {
                "type": "location_condition",
                "location": "hand",
                "card_type": "member_card",
                "target": "self",
                "text": "手札にある",
            }
    # Exclude self. Uses the shared detector so this site cannot invent exclude_self for a
    # 『X』以外 group exclusion the way a bare `"以外" in text` test did, and cannot miss
    # これを除く the way that same test did.
    if detect_exclude_self(text):
        result["exclude_self"] = True
    # Per-unit scaling: "X枚につき" or "X人につき"
    unit_match = re.search(r"(\d+)(枚|人)につき", text)
    if unit_match:
        result["per_unit"] = True
        result["per_unit_count"] = as_int(unit_match.group(1))
        result["per_unit_type"] = unit_match.group(2)
        # Detect when per-unit count targets stage members
        # (「ステージにいる...メンバー」) vs the effect's location
        # (e.g. "手札にある" → hand).
        if "ステージ" in text:
            result["per_unit_location"] = "stage"
        # ver.1.09 (PL!N-bp8-005): 「自分のエネルギーデッキのカード1枚につき」
        # counts the ENERGY DECK, not the effect's own location (hand).
        if "エネルギーデッキ" in text:
            result["per_unit_location"] = "energy_deck"
    return result


def _answer_choice_options(text):
    options = []
    for segment in re.split(r"(?=回答が)", text):
        segment = segment.strip()
        if not segment.startswith("回答が"):
            continue
        index = segment.find("場合、")
        if index == -1:
            continue
        answers_text = segment[len("回答が") : index].strip()
        action_text = segment[index + len("場合、") :].strip().rstrip("。")
        if not answers_text or not action_text:
            continue
        answers = [
            answer.strip().rstrip("の")
            for answer in answers_text.split("か")
            if answer.strip()
        ]
        action = parse_action(action_text)
        action["answers"] = answers
        options.append(action)
    return options


def _set_answer_choice(text, result):
    question_match = re.search(r"(.+?)(?=回答が)", text, re.DOTALL)
    if question_match:
        question = re.sub(r"[\n。]+$", "", question_match.group(1).strip())
        if question:
            result["question"] = question
    result["options"] = _answer_choice_options(text)
    result["choice_maker"] = "opponent"


def _matches_answer_choice(text):
    return "回答が" in text and bool(_answer_choice_options(text))


_try_answer_choice = EffectPattern(
    condition=_matches_answer_choice,
    action="choice",
    defaults={"choice_type": "answer_based"},
    setter=_set_answer_choice,
)


def _finish_each_time(text, trigger_text, sub):
    """Set each_time metadata and merge the 〜たび trigger condition into `sub`."""
    sub["trigger_type"] = "each_time"
    sub["text"] = text
    # Parse the trigger condition text
    trigger_cond = None
    if "か、" in trigger_text:
        or_cond = _try_or(trigger_text)
        if or_cond:
            trigger_cond = or_cond
    if trigger_cond is None:
        trigger_cond = parse_condition(trigger_text)
    if _is_real_condition(trigger_cond):
        if (
            trigger_cond.get("type") == "card_count_condition"
            and trigger_cond.get("location") in ("discard",)
            and "source" not in trigger_cond
        ):
            trigger_cond["source"] = "preceding_moved"
            if "destination" not in trigger_cond:
                trigger_cond["destination"] = trigger_cond.pop("location")
        # Merge into condition (previously trigger_condition — unified).
        # If condition already exists (from the action part), combine via compound AND.
        existing = sub.get("condition")
        if existing and isinstance(existing, dict):
            sub["condition"] = {
                "type": "compound",
                "operator": "and",
                "conditions": [existing, trigger_cond],
                "text": existing.get("text", "")
                + "、かつ、"
                + trigger_cond.get("text", ""),
            }
        else:
            sub["condition"] = trigger_cond
    return sub


def _try_each_time(text):
    """たび／〜能力が解決したとき — each-time triggers."""
    # Resolution watchers: 「（…メンバーの）X能力が解決したとき/解決するたび」.
    # The trigger clause is everything up to the marker's tense suffix;
    # したとき and するたび are equivalent triggering shapes (any per-turn
    # cap comes from ターン1回, parsed separately).
    if ABILITY_RESOLVE_MARKER in text:
        m = re.search(r"([^。、]*能力が解決(?:したとき|するたび))(?:、|$)", text)
        if m:
            rest = text[m.end() :].strip()
            sub = parse_effect(rest)
            if sub:
                # The trigger clause's positional qualifier (「センターエリアに
                # いる…」) describes WHERE THE RESOLVER SITS, not where the
                # effect moves anything. It belongs in `condition` only
                # (_finish_each_time merges it there); a `position` left on the
                # effect body would be read as a source/destination by
                # position_change execution.
                sub.pop("position", None)
                sub["watches_ability_resolution"] = True
                watched = re.search(r"\{\{[^|]+\|([^}]+)\}\}", m.group(1))
                if watched:
                    sub["watched_trigger"] = watched.group(1).strip()
                return _finish_each_time(text, m.group(1).strip(), sub)
    if EACH_TIME_MARKER not in text:
        return None
    tm = re.search(r"([^たび]+)たび", text)
    if not tm:
        return None
    trigger_text = tm.group(1).strip()
    rest = text[tm.end() :].strip().lstrip("、，")
    sub = parse_effect(rest)
    # "〜たび" bodies shaped [optional pay_energy, effect] are
    # conditional_on_optional: the player MAY pay, and paying gates the
    # effect. Reshaped here at the producer rather than as a post-parse FIX
    # block (dissolved FIX 2, formerly in the finalization pipeline).
    acts = sub.get("actions") or []
    if (
        sub.get("action") == "sequential"
        and len(acts) == 2
        and isinstance(acts[0], dict)
        and isinstance(acts[1], dict)
        and acts[0].get("action") == "pay_energy"
        and acts[0].get("optional") is True
    ):
        first, second = acts
        for leak in ("exclude_self", "group_names", "optional"):
            first.pop(leak, None)
        carried = {
            k: v
            for k, v in sub.items()
            if k not in ("text", "action", "actions")
        }
        sub = make_conditional_on_optional(
            text, first, second, **carried
        )
    return _finish_each_time(text, trigger_text, sub)


def _set_opponent_action(text, result):
    match = re.match(r"相手は[、]?(.+?)(?:。|$)", text)
    opponent_text = match.group(0)
    opponent = parse_action(match.group(1).strip())
    opponent["text"] = opponent_text
    opponent["target"] = "opponent"
    opponent["action_by"] = "opponent"
    opponent.pop("condition", None)
    opponent.pop("group_names", None)
    rest = text[len(opponent_text) :].strip()
    if rest:
        make_sequential(result, [opponent, parse_effect(rest)])
    else:
        # No rest clause: this ONE rule replaces the node with its child's
        # shape instead of wrapping it — the same rule then emits two different
        # shapes depending on the text. Kept behaviourally (the child IS the
        # whole effect), but it is now an explicit, documented exception rather
        # than an unremarked `result.clear()` (F2's policy lives in
        # make_sequential; this is the one site that opts out of it).
        result.clear()
        result.update(opponent)


def _matches_opponent_action(text):
    return text.startswith("相手は") and re.match(r"相手は[、]?(.+?)(?:。|$)", text)


_try_opponent_action = EffectPattern(
    condition=_matches_opponent_action,
    action="custom",
    setter=_set_opponent_action,
)


def _set_choose_self_opponent(text, result):
    inner = parse_effect(text[len("自分か相手を選ぶ。") :].strip())
    if isinstance(inner, dict):
        inner["action_by"] = "self"
    result["choice_options"] = ["自分", "相手"]
    result["effect_steps"] = [inner]


_try_choose_self_opponent = EffectPattern(
    match="自分か相手を選ぶ。",
    action="choose_target_player",
    setter=_set_choose_self_opponent,
)


def _matches_opponent_after_conditional(text):
    if "、相手は" not in text:
        return False
    parts = text.split("、相手は、", SPLIT_LIMIT)
    return len(parts) == 2 and re.match(r"相手は、(.+?)。", "相手は、" + parts[1])


def _set_opponent_after_conditional(text, result):
    first, second = text.split("、相手は、", SPLIT_LIMIT)
    opponent_text = "相手は、" + second
    match = re.match(r"相手は、(.+?)。", opponent_text)
    first_action = parse_action(first.replace("そうした場合、", "").strip())
    opponent_action = parse_action(match.group(1).strip())
    opponent_action["action_by"] = "opponent"
    actions = [first_action, opponent_action]
    rest = opponent_text[len(match.group(0)) :].strip()
    if rest:
        actions.append(parse_action(rest))
    make_sequential(result, actions)
    result["conditional"] = True


_try_opponent_after_conditional = EffectPattern(
    condition=_matches_opponent_after_conditional,
    action="sequential",
    setter=_set_opponent_after_conditional,
)


def _set_kore_niyori_case(text, result):
    first, second = text.split("以外の場合", 1)
    condition_part, action_part = first.strip().split("場合、", 1)
    condition_text = "これにより" + condition_part.replace("これにより", "").strip() + "場合"
    primary_text = re.sub(r"『.+』のカード$", "", action_part.strip()).strip()
    condition = parse_condition(condition_text)
    if condition and condition.get("location") == "discard":
        condition["source"] = "preceding_moved"
        condition.pop("location", None)
        condition["negation"] = True
    result["condition"] = condition
    result["primary_effect"] = parse_effect(primary_text)
    result["alternative_effect"] = parse_effect(second.lstrip("、。").strip())


def _matches_kore_niyori_case(text):
    return (
        "これにより" in text
        and "の場合" in text
        and "以外の場合" in text
        and len(text.split("以外の場合", 1)) == 2
        and "場合、" in text.split("以外の場合", 1)[0]
    )


_try_kore_niyori_case = EffectPattern(
    condition=_matches_kore_niyori_case,
    action="conditional_alternative",
    setter=_set_kore_niyori_case,
)
