"""Generic conditional effect handlers (A9 split, D76).

Leaf module: imports parser_utils / parser_text / parser_perunit /
parser_condh only, plus lazy-delegate parse_action/parse_condition/
parse_effect from parser.py (X12). Band moved verbatim from
parser_cascade.py (choice per-unit multiplier, kore-niyori cascade,
period-conditional, the generic 場合 conditional, ability activation,
and baton-touch conditional). parser_cascade re-exports these names
so parser.py / parser_effect_rules wiring is unchanged.
"""

import re

from parser_utils import (
    COUNT_PATTERN,
    EffectPattern,
    as_int,
    extract_all_groups,
    extract_count,
    make_sequential,
    strip_suffix_period,
)
from parser_text import (
    _is_real_action,
    _parsed_to_something,
    _split_sentences_nesting,
    _strip_duration_prefix,
    split_condition_action,
)
from parser_perunit import CHOICE_MARKER
from parser_condh import CONDITION_MARKERS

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


def _set_choice_per_unit_multiplier(result, head_text):
    """「『X』のカード1枚につき、以下から1つを選ぶ」 — the choice repeats per card.

    The head clause before 以下から1つを選ぶ sets how MANY TIMES the player chooses, one
    per qualifying card. Without this the effect carries `count: 1` and is
    indistinguishable from a one-shot choice, so N qualifying cards yield one choice
    instead of N — 「同じ選択肢を2回以上選んでもよい」 becomes unsatisfiable and the rest of
    the printed effect is dropped.

    Only the 「1枚につき」 form is treated as a multiplier, and only when the clause names a
    card set the engine can count (a group, an explicit 置き場, or a card type). A clause
    like 「1回につき」 or one with no countable set is left alone rather than guessed at.
    """
    m = re.search(r"([^、。\n]*?)1枚につき", head_text)
    if not m:
        return
    scope = m.group(1).strip()
    if not scope:
        return
    # The counted set must be identifiable, otherwise the multiplier has no referent.
    zone = None
    if "成功ライブカード置き場" in scope:
        zone = "success_live_zone"
    elif "ライブカード置き場" in scope:
        zone = "live_card_zone"
    elif "控え室" in scope:
        zone = "discard"
    elif "手札" in scope:
        zone = "hand"
    else:
        zone = "success_live_zone" if "置き場" in scope else None

    groups = extract_all_groups(scope)
    if zone is None and not groups:
        return

    result["per_unit"] = True
    result["per_unit_type"] = "枚"
    result["per_unit_count"] = 1
    if groups:
        result["group_names"] = groups
    if zone is not None:
        # `location`, not `source`: the engine resolves the counted zone as
        # `location.or(per_unit_type)`, and per_unit_type only names the counter unit
        # (枚). A bare 枚 with no location resolves to the hand, which is the wrong zone
        # for every 「Aのカード1枚につき」 clause that names a 置き場.
        result["location"] = zone
    if "live_card" in scope:
        result["card_type"] = "live_card"
    elif "メンバー" in scope:
        result["card_type"] = "member_card"


def _set_kore_niyori_cascade(text, result):
    match = re.search(r"^(.*?)。これにより(.+?)場合、(.+)$", text, re.DOTALL)
    if not match:
        return
    action_text, cond_text, result_text = (
        match.group(1).strip(),
        match.group(2).strip(),
        match.group(3).strip(),
    )
    actions = [parse_action(part) for part in action_text.split("。") if part.strip()]
    if not actions:
        return
    follow = {"condition": parse_condition(cond_text + "場合")}
    follow.update(parse_effect(result_text))
    actions.append(follow)
    make_sequential(result, actions)


def _matches_kore_niyori_cascade(text):
    match = re.search(r"^(.*?)。これにより(.+?)場合、(.+)$", text, re.DOTALL)
    return bool(match and any(part.strip() for part in match.group(1).split("。")))


_try_kore_niyori_cascade = EffectPattern(
    condition=_matches_kore_niyori_cascade,
    action="sequential",
    setter=_set_kore_niyori_cascade,
)


def _try_period_conditional(text):
    """。場合、 — period-then-conditional patterns (chainable).
    Handles "<uncond_action>。<cond1>、<action1>。<cond2>、<action2>..."
    Splits on periods and processes each condition=action pair."""
    if "。" not in text or "場合" not in text:
        return None
    # Let _try_choice handle "以下からNつを選ぶ" patterns (bullet-pointed choice)
    if CHOICE_MARKER in text:
        return None
    # Don't handle patterns with "これにより" (complex condition markers) or
    # "この能力は" (activation condition suffixes) — those have their own handlers.
    if "これにより" in text or "この能力は" in text:
        return None
    parts = _split_sentences_nesting(text)
    if len(parts) < 2:
        return None
    # Find where conditional segments start (first part containing '場合')
    cond_start = None
    for i, p in enumerate(parts):
        if "場合" in p:
            cond_start = i
            break
    if cond_start is None:
        return None
    # Unconditional leading action(s)
    actions = []
    for p in parts[:cond_start]:
        fa = parse_effect(p)
        if _parsed_to_something(fa):
            actions.append(fa)
    # Each conditional segment: "条件、action"
    for p in parts[cond_start:]:
        # Split on the first occurrence of 場合、
        idx = p.find("場合、")
        if idx >= 0:
            cond_part = p[: idx + 2]  # includes "場合"
            action_part = p[idx + 3 :].strip()  # after "場合、"
            # Parse the action with its condition
            full = cond_part + "、" + action_part
            ce = _try_conditional(full)
            if ce is not None:
                ca = ce.get("actions", [])
                cond = ce.get("condition")
                if ca:
                    # Propagate condition to each sub-action so conditional
                    # gating is preserved even when the action is compound.
                    for sub in ca:
                        if cond and "condition" not in sub:
                            sub["condition"] = cond
                    actions.extend(ca)
                else:
                    # Issue 7: reference_card binding for select→conditional chain
                    if (
                        actions
                        and actions[-1].get("action") == "select"
                        and ("同じカード名" in full or "それと同じ" in full)
                    ):
                        c = ce.get("condition")
                        if c and c.get("comparison_type") == "equality":
                            c["reference_card"] = "previous_selected"
                    actions.append(ce)
    if len(actions) >= 2:
        return make_sequential({"text": text}, actions)
    return None


def _try_conditional(text):
    """場合、 / とき、 / なら、 — conditional effects (generic).
    Also handles た時、 (past tense + kanji 時) e.g., "エネルギーを選んだ時、"
    Checked LAST among conditional handlers so that specific conditional
    patterns (これにより～の場合, そうした場合) get their own structure."""
    ct, at = split_condition_action(text)
    if not ct or not at:
        t_pos = text.find("時、")
        if t_pos > 0 and "ライブ終了時まで" not in text[: t_pos + 2]:
            before_toki = text[:t_pos].strip()
            # Skip timing phrases (ライブ開始時、ライブ成功時、ターン開始時 etc.)
            # These are NOT conditions — they are temporal triggers.
            # Real conditions have action verbs like 選んだ、置いた、した.
            timing_keywords = ("開始", "成功", "終了", "勝利", "敗北")
            if any(kw in before_toki for kw in timing_keywords):
                return None
            ct = text[: t_pos + 1].strip()
            at = text[t_pos + 2 :].strip()
            cond = parse_condition(ct)
            result = {"text": text, "condition": cond}
            at = at.lstrip("、")
            at, dur = _strip_duration_prefix(at)
            at = strip_suffix_period(at)
            action = parse_effect(at)
            if dur:
                action["duration"] = dur
            result["action"] = action.get("action", "custom")
            if action.get("action") == "sequential":
                result["actions"] = action.get("actions", [])
            else:
                result.update(action)
            return result
        return None
    # If choice marker appears before the first condition marker,
    # let _try_choice handle this (the condition is part of a choice modifier)
    if CHOICE_MARKER in text:
        choice_pos = text.find(CHOICE_MARKER)
        for marker in CONDITION_MARKERS:
            cm_pos = text.find(marker)
            if cm_pos >= 0 and choice_pos < cm_pos:
                return None
    cond = parse_condition(ct)
    at = at.lstrip("、")
    at, dur = _strip_duration_prefix(at)
    at = strip_suffix_period(at)

    # Special: yell count modification
    if "エールによって公開される自分のカードの枚数が" in at:
        cm = re.search(COUNT_PATTERN, at)
        cnt = as_int(cm.group(1)) if cm else None
        result = {
            "text": text,
            "condition": cond,
            "action": "modify_yell_count",
            "operation": "subtract" if ("減る" in at or "減らす" in at) else "add",
        }
        if cnt:
            result["count"] = cnt
        if dur:
            result["duration"] = dur
        return result

    action = parse_effect(at)
    if dur:
        action["duration"] = dur
    result = {"text": text, "condition": cond}

    # Baton touch "this baton touch placed" — use recently_moved source
    # Only override if the action text explicitly says "by this baton touch"
    # (e.g. "このバトンタッチで控え室に置かれた"), not a generic discard search.
    if (
        cond.get("baton_touch_trigger")
        and action.get("action") == "move_cards"
        and action.get("source") == "discard"
        and ("このバトンタッチで" in at or "このバトンタッチにより" in at)
    ):
        action["source"] = "recently_moved"

    # "それ" / "これによって" follow-ups — the action targets the SPECIFIC card
    # the preceding sequential step moved, not any discard card. The condition
    # is a character/location check on `preceding_moved`; mirror that source on
    # the move so "それを手札に加える" moves THAT card (e.g. 小原鞠莉 ab#1
    # "それが「松浦果南」か「黒澤ダイヤ」の場合、それを手札に加える").
    if (
        action.get("action") == "move_cards"
        and action.get("source") == "discard"
        and (cond.get("source") == "preceding_moved" or at.startswith("それを手札に"))
    ):
        action["source"] = "preceding_moved"

    # Handle "条件Aの場合、または条件Bの場合、行動" — merge into OR condition
    if action.get("condition") and at.lstrip().startswith("または"):
        cond = {
            "type": "or_condition",
        "operator": "or",
            "conditions": [cond, action.pop("condition")],
            "text": text,
        }
        result["condition"] = cond

    # Save condition before result.update(action) since action may carry its own
    # phantom condition from timing phrases (e.g. "相手のライブ開始時") that should
    # not overwrite the real conditional gate.
    saved_condition = result.get("condition")
    saved_text = result.get("text")

    if action.get("action") == "sequential":
        result["action"] = "sequential"
        result["actions"] = action.get("actions", [])
        if "text" in action:
            result["text"] = action["text"]
    else:
        result.update(action)
    # Only strip exclude_self when it duplicates condition-level exclude_self.
    # Per-unit gain_resource effects need exclude_self on the action for
    # filter_subset() to correctly exclude self from counting.
    if result.get("action") in ("gain_resource", "heart_selection", "set_heart_type"):
        cond = result.get("condition", {})
        if isinstance(cond, dict) and cond.get("exclude_self"):
            result.pop("exclude_self", None)

    # Restore the outer condition — it must NOT be overwritten by timing phrases
    # or phantom conditions from the recursive parse_effect call.
    if saved_condition is not None:
        result["condition"] = saved_condition
    if saved_text is not None:
        result["text"] = saved_text

    return result if (result.get("action") or result.get("actions")) else None


def _try_ability_activation(text):
    """能力を発動させる — ability activation effects.
    Handles both simple patterns ("...能力を発動させる") and sequential
    patterns ("select card. activate its ability")."""
    # Check for compound patterns: "select card. activate its ability"
    if "。" in text:
        # Let _try_choice handle "以下からNつを選ぶ" (bullet-pointed choice)
        if CHOICE_MARKER in text:
            return None
        # Protect 「」 content from internal splitting (ability text with periods)
        clean = re.sub(r"「[^」]*」", lambda m: m.group(0).replace("。", "\x00"), text)
        parts = [p.strip() for p in clean.split("。") if p.strip()]
        # Restore protected periods
        parts = [p.replace("\x00", "。") for p in parts]
        if len(parts) >= 2:
            actions = []
            for p in parts:
                result = _try_ability_activation(p)
                if result and result.get("action") == "activate_ability":
                    actions.append(result)
                else:
                    pa = parse_action(p)
                    if _is_real_action(pa):
                        actions.append(pa)
            if len(actions) >= 2:
                return make_sequential({"text": text}, actions)
    # Simple pattern: "...能力を発動させる" or "...能力を発動させて" (te-form).
    # The verb is matched WITHOUT requiring the を particle in front of it:
    # 「その【登場】能力をコストを支払わずに発動させる」 (PL!HS-bp8-004 百生吟子 ab#1)
    # joins the verb with に (支払わずに発動させる), so an `を発動させ` pattern missed
    # the clause entirely and it fell through to the generic
    # action_062_modify_cost rule — the "fire this ability" step was decoded as a
    # cost modification and never fired (QA Q345/Q346).
    m = re.search(r"(.+?)能力.*?発動させ", text)
    if not m:
        return None
    target_raw = m.group(1).strip() + "能力"
    result = {"text": text, "action": "activate_ability"}
    # 「…能力をコストを支払わずに発動させる」 — the ability is fired with its cost
    # waived, so the activation is not paid for. That waiver is exactly what makes
    # this clause a different beast from a plain activation: 桂城泉's cost
    # (「このメンバーをウェイトにし、手札を1枚控え室に置いてもよい」) is skipped while
    # the rest of the ability still resolves (Q345), and 大沢瑠璃乃's
    # 「そうした場合」 consequence does NOT happen because its cost was never paid
    # (Q343). The engine keeps the waiver as its own queue-entry state rather
    # than as `cost_paid`, so the そうした場合 gate still sees an unpaid cost.
    if "コストを支払わずに" in text:
        result["skip_cost"] = True
        # 「その〈trigger〉能力」 here is the ability THIS member just gained from
        # the card that paid the cost (「そのカードが持つ…能力1つを得る」), not a card
        # picked by a preceding select step — Q345 pins that the fired ability's
        # 「このメンバー」 is the gaining member, not the discarded source card.
        result["source_card"] = "self_gained"
    # Detect "これにより" pattern — references the card from the cost payment
    elif "これにより" in target_raw:
        result["source_card"] = "cost_card"
    # "そのカード/そのメンバーの…能力を発動させる" / "それらが持つ…能力を発動させる" — the
    # fired ability belongs to the card(s) selected by the preceding `select` step.
    elif "その" in target_raw or "それら" in target_raw:
        result["source_card"] = "previous_selected"
    # The ability-reference phrase ("そのカードの{{toujyou.png|登場}}能力") is
    # deliberately NOT stored in `target`: `target` is a player-target field,
    # and stuffing prose into it leaked icon markup through decode and made
    # generic player-resolution fall through to player1. The trigger is
    # extracted into `target_trigger` below; the raw text remains in `text`.
    tm = re.search(r"\{\{(.+?)\}\}", target_raw)
    if tm:
        trigger_raw = tm.group(1)
        if "|" in trigger_raw:
            trigger_raw = trigger_raw.split("|")[1]
        result["target_trigger"] = trigger_raw
        result["ability_text"] = "%s_ability" % trigger_raw
    else:
        for kw in ("登場", "ライブ開始時", "ライブ成功時", "起動", "常時"):
            if kw in target_raw:
                result["target_trigger"] = kw
                result["ability_text"] = "%s_ability" % kw
                break
    # Extract count (e.g., "1つ" in "能力1つを発動させる")
    cnt = extract_count(text)
    if cnt:
        result["count"] = cnt
    # 「自分のステージにいる『G』のメンバーN人が持つ…能力を発動させる」
    # (PL!S-pb2-042-L): the member whose ability fires is CHOSEN by this
    # clause itself — no preceding select step exists to point at, and
    # without one the engine fires nobody (source_card unset). Emit the
    # idx150 shape: a stage select step feeding previous_selected.
    if "source_card" not in result:
        sm = re.search(r"ステージにいる(.+?)メンバー(\d+)人", target_raw)
        if sm:
            gm = re.search(r"『([^』]+)』", sm.group(1))
            select_step = {
                "text": f"自分のステージにいる{sm.group(1)}メンバー{sm.group(2)}人を選ぶ",
                "source": "stage",
                "count": as_int(sm.group(2)) or 1,
                "card_type": "member_card",
                "target": "self",
                "action": "select",
                "optional": True,
            }
            if gm:
                select_step["group_names"] = [gm.group(1)]
            result["source_card"] = "previous_selected"
            return make_sequential({"text": text}, [select_step, result])
    return result


def _try_baton_touch_effect(text):
    """バトンタッチ + 場合 — baton touch specific condition."""
    if "バトンタッチ" not in text or "場合" not in text:
        return None
    m = re.search(r"([^場合]+)場合", text)
    if not m:
        return None
    cond_text = m.group(0)
    action_text = text.replace(cond_text, "").strip()
    cond = parse_condition(cond_text)
    cond["type"] = "baton_touch"
    action = parse_action(action_text)
    # Baton touch "this baton touch placed" — override source to recently_moved
    # Only override if the action text explicitly says "by this baton touch"
    # (e.g. "このバトンタッチで控え室に置かれた"), not a generic discard search.
    if (
        action.get("action") == "move_cards"
        and not action.get("source")
        and "このカード" in action_text
        and "そのバトンタッチで登場した" in action_text
        and "下に置く" in action_text
    ):
        action["source"] = "discard"
    if (
        cond.get("baton_touch_trigger")
        and action.get("source") == "discard"
        and (
            "このバトンタッチで" in action_text
            or "このバトンタッチにより" in action_text
        )
    ):
        action["source"] = "recently_moved"
    result = {"text": text, "condition": cond}
    result.update(action)
    return result
