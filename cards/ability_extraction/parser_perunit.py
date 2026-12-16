"""Per-unit (「〜につき」) effect handlers for ability_extraction (P3, D57).

Leaf module: imports parser_utils / parser_text / parser_vocab /
parser_fields only, plus lazy-delegate recursive entries
(parse_action/parse_condition/parse_effect, _try_look_and_select,
_normalize_wire_enums) from parser.py. Band moved line-identical
from parser.py; CHOICE_MARKER/_INERT_ACTIONS moved with it.
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    HEART_ICON_PAIR,
    _is_real_condition,
    as_int,
    extract_cost_limit,
    extract_operator,
    extract_target,
    make_sequential,
)
from parser_text import _is_real_action, _strip_duration_prefix, split_condition_action
from parser_vocab import _heart_ref_ids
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


def _try_look_and_select(*args, **kwargs):
    """Lazy delegate to parser.py's _try_look_and_select (X12)."""
    from parser import _try_look_and_select as _impl

    return _impl(*args, **kwargs)


def _normalize_wire_enums(*args, **kwargs):
    """Lazy delegate to parser.py's _normalize_wire_enums (X12)."""
    from parser import _normalize_wire_enums as _impl

    return _impl(*args, **kwargs)


CHOICE_MARKER = "以下から1つを選ぶ"
_INERT_ACTIONS = ("custom", "do_nothing")


# ====================================================================
def _per_unit_gate(result, per_text):
    """Strip a leading gate (場合 / とき、 / 時、) off the per-unit reference,
    parse it onto result["condition"], and return the remaining per_text."""
    # Extract condition from per_text if present
    # Pattern: "条件場合、per_unit_reference" e.g.
    # "自分のセンターエリアに『μ's』のメンバーがいる場合、そのメンバーが持つheart03 2つ"
    cond_part, remaining = split_condition_action(per_text)
    if cond_part and remaining:
        parsed_cond = parse_condition(cond_part)
        if _is_real_condition(parsed_cond):
            result["condition"] = parsed_cond
            per_text = remaining  # Use remaining for per-unit extraction
    # Also check for とき、/時、pattern not inside ライブ終了時まで
    if "condition" not in result:
        for mark in ("とき、", "時、"):
            t_pos = per_text.find(mark)
            if t_pos > 0:
                before = per_text[: t_pos + 2]
                if "ライブ終了時まで" not in before:
                    cond_text = per_text[: t_pos + 2].rstrip("、").strip()
                    remaining = per_text[t_pos + len(mark) :].strip()
                    if cond_text and remaining:
                        cond = parse_condition(cond_text)
                        if _is_real_condition(cond):
                            result["condition"] = cond
                        per_text = remaining
                    break
    # Also check for 時、pattern (any form, kanji) at a position not inside ライブ終了時まで
    if "condition" not in result:
        t_pos = per_text.find("時、")
        if t_pos > 0 and "ライブ終了時まで" not in per_text[: t_pos + 2]:
            cond_text = per_text[: t_pos + 1].strip()  # Include 時
            remaining = per_text[t_pos + 2 :].strip()
            if cond_text and remaining:
                cond = parse_condition(cond_text)
                if _is_real_condition(cond):
                    result["condition"] = cond
                per_text = remaining

    return per_text


def _per_unit_count_type(result, text, per_text):
    """Resolve per_unit_count / per_unit_type from reference + full text."""
    # Plain 「自分のエネルギーN枚につき」 names the ENERGY ZONE as the counted
    # reservoir; N is the GROUP SIZE (a divisor), not a multiplier on the tally.
    # This owns the branch BEFORE the generic 「N枚」 counter below: that counter
    # only records the printed noun 枚, which `_normalize_wire_enums` later maps
    # to `card` (Hand), and the engine would then multiply by N. PL!SP-sd1-001-SD
    # drew 0 at every energy count with an empty hand under that reading (S15).
    energy_group = re.search(
        r"自分のエネルギー\s*([0-9０-９]+)\s*枚(?:につき|ごとに)", text
    )
    if energy_group:
        result["per_unit_count"] = as_int(energy_group.group(1))
        result["per_unit_type"] = "energy"
    else:
        pm = re.search(r"(\d+)(人|枚|つ)(につき|ごとに)", text)
        if pm:
            result["per_unit_count"] = as_int(pm.group(1))
            result["per_unit_type"] = pm.group(2)
            if "ライブ中のカード" in text or "ライブ中のライブカード" in text:
                result["per_unit_type"] = "live_card_zone"
        else:
            # Handle "コストNにつき" (cost-based scaling without explicit counter unit)
            cm = re.search(r"コスト(\d+)(につき|ごとに)", text)
            if cm:
                result["per_unit_count"] = as_int(cm.group(1))
                result["per_unit_type"] = "cost"
            else:
                # Ownership: the keyword loop below is a FALLBACK for clauses whose
                # unit is an unqualified noun (「メンバー1人につき」…). 「このメンバーの
                # コスト5につき」 already resolved to `cost` above; running the loop
                # anyway let 「メンバー」 (first keyword) overwrite it with `member`,
                # which made the engine count stage members instead of the host's
                # cost (PL!HS-bp8-002-P 村野さやか). The numeric コストN reading is
                # strictly more specific than any bare keyword, so it wins.
                for kw, t in [
                    ("メンバー", "member"),
                    ("人", "member"),
                    ("カード", "card"),
                    ("枚", "card"),
                    ("ブレード", "blade"),
                    ("ハート", "heart"),
                    ("スコア", "score"),
                    ("コスト", "cost"),
                ]:
                    if kw in per_text:
                        result["per_unit_type"] = t
                        break

    # "控え室に置いた" (active) / "控え室に置かれた" (passive) = placed in waitroom → count in discard
    if "控え室に置" in per_text:
        result["per_unit_type"] = "discard"

    # "これによって置いたエネルギーカード" = energy cards placed by this effect
    # → count from recently_moved_cards (energy_deck destination)
    if "これによって置いた" in per_text and "エネルギーカード" in per_text:
        result["per_unit_type"] = "energy_deck"

    # 「…のスコアの合計Nにつき」 — the unit is a POINTS total, not a card count.
    # 「合計5」 matches none of the 人/枚/つ/コスト patterns above, so per_unit_count
    # stays at its default of 1 and the effect silently becomes "one blade per card
    # in the zone" regardless of what those cards are worth. The zone the per-unit
    # clause names is unchanged; only the measured quantity differs, so the
    # aggregate is recorded separately from per_unit_type (which stays the zone
    # selector the keyword loop above already resolved).
    score_total = re.search(r"スコアの合計\s*(\d+)", per_text or text)
    if score_total:
        result["per_unit_count"] = as_int(score_total.group(1))
        result["per_unit_aggregate"] = "score"

    # 「元々持つハートの数がNつ以下/つ以上」 — a bound on a card's PRINTED heart
    # total. The phrase is only ever about printed hearts, so it always pairs with
    # original_value and needs no current-heart counterpart.
    heart_total = re.search(r"ハートの数が\s*(\d+)\s*(つ|個)?\s*(以下|以上|より多い|より少ない)", per_text or text)
    if heart_total:
        result["heart_total_limit"] = as_int(heart_total.group(1))
        result["heart_total_operator"] = {
            "以下": "<=",
            "以上": ">=",
            "より多い": ">",
            "より少ない": "<",
        }[heart_total.group(3)]


def _per_unit_filters(result, text, per_text):
    """Filter fields from the per-unit reference: excluded/included groups,
    counted heart colors, distinct, card_property, exclude_self, cost_limit,
    timing_condition, state, this-cost-waited source, target, card_type,
    location."""
    # Check for excluded groups: 『group』以外
    exc_gns = re.findall(r"『([^』]+)』以外", per_text)
    if exc_gns:
        result["exclude_group_names"] = exc_gns
    # Extract exclude_heart_colors from per_text
    # Pattern: "{{heart_01.png|heart01}}と{{heart_06.png|heart06}}以外の色のハートを持つ"
    if "以外" in per_text:
        before_igai = per_text.split("以外")[0]
        excluded = _heart_ref_ids(before_igai, unique=True)
        if excluded:
            result["exclude_heart_colors"] = excluded
    # Extract included groups only (groups NOT followed by 以外)
    remaining_per_text = re.sub(r"『[^』]+』以外", "", per_text)
    gm = re.search(r"『([^』]+)』", remaining_per_text)
    if gm:
        result["group_names"] = [gm.group(1)]
    # Extract heart colors from per_text for per-unit counting (e.g. heart03 from "そのメンバーが持つ{{heart_03.png|heart03}}2つ")
    # Exclude heart colors in exclusion patterns (e.g. "heart01とheart06以外の色" — those are excluded colors, not counted)
    counted_colors = _counted_per_unit_colors(per_text)
    if counted_colors:
        result["per_unit_heart_colors"] = counted_colors

    if "名前の異なる" in per_text or "カード名の異なる" in per_text:
        result["distinct"] = "card_name"

    # Extract card_property from per_text (e.g. "ブレードハートを持たない")
    if "ブレードハートを持たない" in per_text:
        result["card_property"] = "has_blade_heart"
        result["negation"] = True
    elif "ブレードハートを持つ" in per_text:
        result["card_property"] = "has_blade_heart"

    # Extract exclude_self from per_text ("other" self-referential patterns). All the
    # forms it used to enumerate inline are now in detect_exclude_self.
    if detect_exclude_self(per_text):
        result["exclude_self"] = True

    # Extract cost_limit from per-text (e.g., "コスト4以上")
    cl = extract_cost_limit(per_text)
    if cl:
        result["cost_limit"] = cl
        op = extract_operator(per_text)
        if op:
            result["cost_limit_operator"] = op

    if "このターン中に登場" in per_text and "エリアを移動した" in per_text:
        result["timing_condition"] = "appeared_or_moved_this_turn"
    elif "このターン中に登場" in per_text:
        result["timing_condition"] = "appeared_this_turn"
    elif "エリアを移動した" in per_text:
        result["timing_condition"] = "moved_this_turn"

    if "ウェイト状態" in per_text:
        result["state"] = "wait"
    elif "アクティブ状態" in per_text:
        result["state"] = "active"

    # Issue 15: 「これにより…ウェイト（状態）にしたメンバー1人につき」 counts
    # members newly waited BY THIS ABILITY'S COST, not all currently-waited
    # members on stage (Q183). The engine resolves this via the cost-wait
    # tracker (GameState::last_cost_waited_members) instead of a stage scan.
    if (
        "これにより" in text
        and ("ウェイト状態にした" in per_text or "ウェイトにした" in per_text)
    ):
        result["per_unit_source"] = "this_cost_waited"

    # Extract target from per_text
    tgt = extract_target(per_text)
    if tgt:
        result["target"] = tgt

    # Extract card_type from per_text
    if "エネルギーカード" in per_text:
        result["card_type"] = "energy_card"
    elif "メンバーカード" in per_text:
        result["card_type"] = "member_card"
    # "そのメンバー" (that member) targets a stage member, not energy cards.
    # Override card_type to member_card for targeting — per_unit counting
    # uses per_unit_type (e.g. "energy_deck") independently.
    if per_text.startswith("そのメンバー"):
        result["card_type"] = "member_card"

    for kw, loc in [
        ("成功ライブカード置き場にある", "success_live_zone"),
        ("メンバーの下に置かれている", "under_member"),
        ("メンバーの下にある", "under_member"),
        ("ステージにいる", "stage"),
        ("控え室にある", "discard"),
        ("ライブカード置き場にある", "live_card_zone"),
        ("手札にある", "hand"),
        ("デッキにある", "deck"),
    ]:
        if kw in per_text:
            result["location"] = loc
            break


def _try_per_unit(text):
    # Defer to the choice handler for the REPEATABLE choice pattern. The marker
    # 「以下からつを選ぶ」 on its own does not justify taking over: on a plain one-shot
    # choice the per-unit reading of an option is the better shape —
    # PL!S-bp3-024-L (Deep Resonance) loses option 0's member-selection target when
    # the choice handler wins. What makes PL!-pb2-016-P＋ different is
    # 「同じ選択肢を2回以上選んでもいい」: the same option may be taken repeatedly, so the three
    # bulleted options ARE the whole effect and must not be read as a per-unit clause
    # (which collapsed all three into one mashed-together draw_card).
    if CHOICE_MARKER in text and "同じ選択肢" in text:
        return None

    """Check for per-unit scaling (Xにつき) effects."""
    excludes = (
        "各グループ名につき",
        "グループ名につき",
        "グループ名",
        "グループ名1種類につき",
    )
    if not ("につき" in text or "ごとに" in text):
        return None
    if any(e in text for e in excludes):
        return None
    if "この能力を起動するためのコストは" in text:
        return None
    if "コストは" in text and ("減る" in text or "少なくなる" in text):
        return None

    m = re.search(r"(.+?)(につき|ごとに)", text)
    if not m:
        return None
    per_text = m.group(1).strip()
    # If per_text contains a sentence boundary (。), the structure is likely
    # "choice/action。per_unit_effect" — defer to sequential/choice handlers
    if "。" in per_text:
        return None
    result = {"text": text, "per_unit": True}

    per_text = _per_unit_gate(result, per_text)

    # Extract duration from per_text (e.g., "ライブ終了時まで、カード1枚につき")
    per_text, duration = _strip_duration_prefix(per_text)
    if duration:
        result["duration"] = duration

    _per_unit_count_type(result, text, per_text)
    _per_unit_filters(result, text, per_text)

    action_text = text.split("につき", 1)[1].strip().lstrip("、")

    # A per-unit effect can itself chain two actions. その後 is left to
    # _try_per_unit_sono_ato below, or its conditional tail would be shredded
    # into bogus per-comma actions.
    if "、" in action_text and "し" in action_text and "その後" not in action_text:
        actions = _per_unit_comma_chain(result, action_text)
        if actions:
            return make_sequential({"text": text}, actions)
    if "して" in action_text:
        steps = _per_unit_te_form_chain(result, action_text)
        if steps:
            return make_sequential({"text": text}, steps)

    action = parse_action(action_text)
    # Per-unit look-and-select (「…1人につき、デッキの上からN枚見る。
    # その中から1枚を手札に加える。残りを控え室に置く。」
    # PL!S-pb2-015-P＋): the generic move_cards reading drops the look
    # entirely (and never executes). Rebuild the look_and_select node
    # and carry the per-unit fields onto both legs.
    if (
        action.get("action") == "move_cards"
        and action.get("source") == "deck_top"
        and "その中から" in action_text
        and "見る" in action_text
    ):
        look_sel = _try_look_and_select(action_text)
        if look_sel and look_sel.get("action") == "look_and_select":
            look_action = look_sel.get("look_action") or {}
            for k in (
                "per_unit",
                "per_unit_count",
                "per_unit_type",
                "per_unit_aggregate",
                "distinct",
                "state",
                "location",
                "group_names",
                "exclude_self",
            ):
                if k in result:
                    look_action[k] = result[k]
            action = look_sel
    _propagate(result, action)
    # Propagate resource_icon_count from the parsed action back to result,
    # so it reaches sub-actions via the sequential propagation below.
    if (
        "resource_icon_count" not in result
        and action.get("count")
        and action.get("action") in ("gain_resource", "gain_heart")
    ):
        result["resource_icon_count"] = action["count"]
    # When action is a sequential, propagate per-unit config into each sub-action
    # so the engine can resolve per-unit counts for each sub-action individually.
    if action.get("action") == "sequential":
        steps = action.get("actions", [])
        for sub in steps:
            _propagate(result, sub, skip_existing=True)
        _share_discard_per_unit_type(
            steps, next((s for s in steps if s.get("per_unit_type")), None)
        )

    # Detect cost reduction per unit patterns (コストが～につき～少なくなる/減る)
    if (
        action.get("action") == "custom"
        and result.get("location") == "hand"
        and result.get("per_unit_type") in ("member", "人", "枚")
    ):
        if "少なくなる" in action_text or "減る" in action_text:
            action["action"] = "modify_cost"
            action["operation"] = "subtract"

    if "その後" in action_text:
        return _per_unit_sono_ato(result, text, action_text)

    # Issue 15: Extract per_unit_source from "これにより控え室に置いた" patterns
    if "これにより" in text and ("置いた" in text or "置かれた" in text):
        action["per_unit_source"] = "previous_moved_cards"
    # Issue 15: Extract max_repeats from "N枚/回/つまでしか" patterns
    max_m = _MAX_REPEATS_RE.search(text)
    if max_m:
        action["max_repeats"] = as_int(max_m.group(1))

    action["text"] = text
    return action


# 「N(枚|回|つ)までしか」 — a cap on how many times an effect may repeat.
_MAX_REPEATS_RE = re.compile(r"(\d+)(?:枚|回|つ)?までしか")


def _icon_pair_colors(text):
    """The heart colours `text` names, from the two-capture icon form."""
    return sorted({f"heart{m.zfill(2)}" for _, m in re.findall(HEART_ICON_PAIR, text)})


def _counted_per_unit_colors(per_text):
    """The heart colours a 「〜につき」 clause counts, excluding 「以外」 ones.

    「heart01とheart06以外の色」 names two colours it does NOT count, so the
    colours before 以外 are dropped rather than counted.
    """
    colors = _icon_pair_colors(per_text)
    if not colors:
        return []
    excluded = (
        set(_icon_pair_colors(per_text.split("以外")[0]))
        if "以外" in per_text
        else set()
    )
    return [colour for colour in colors if colour not in excluded]


def _per_unit_comma_chain(result, action_text):
    """「Aし、B」 split on commas — a per-unit effect chaining two actions."""
    parts = [part.strip().rstrip("、") for part in action_text.split("、")]
    if len(parts) < 2 or "し" not in parts[0]:
        return None
    actions = []
    for part in parts:
        parsed = parse_action(part)
        if _is_real_action(parsed):
            _propagate(result, parsed)
            actions.append(parsed)
    return actions if len(actions) >= 2 else None


def _per_unit_te_form_chain(result, action_text):
    """「AしてB」 — the same chain with no comma (コストを+4してheart05を得る)."""
    index = action_text.find("して")
    left = action_text[:index].rstrip()
    right = action_text[index + 2 :].strip().lstrip("、")
    if not left or not right:
        return None
    steps = [parse_action(left), parse_action(right)]
    if any(step.get("action", "custom") in _INERT_ACTIONS for step in steps):
        return None
    for step in steps:
        _propagate(result, step)
    return steps


def _share_discard_per_unit_type(steps, first):
    """Give later per-unit steps the first step's discard-based counting.

    When the first per-unit step counts from the discard (a card replaced by a
    baton touch → placed in the waitroom), the later ones are counting the same
    set of cards.
    """
    if first is None or first.get("per_unit_type") != "discard":
        return
    for sub in steps:
        if (
            sub is not first
            and sub.get("per_unit")
            and sub.get("per_unit_type") in ("member", "枚")
        ):
            sub["per_unit_type"] = "discard"


def _per_unit_sono_ato(result, text, action_text):
    """「…」 then 「その後、Y」 — the per-unit effect plus its tail.

    The tail is a whole sentence and is often conditional
    ("…が9以上の場合、スコアを+1する"), so it is parsed as an effect: parse_action
    would misread the condition fragment as a bogus action of its own.
    """
    before, _, tail_text = action_text.partition("その後")
    head_text = before.strip()
    tail_text = tail_text.strip().lstrip("、")
    # A "。" inside the head means another per-unit（につき) clause follows, so
    # the head is a compound of sub-effects (e.g. reveal + per-unit score).
    compound = "。" in head_text
    if compound:
        steps = [
            parsed
            for parsed in (
                parse_effect(part.strip())
                for part in head_text.split("。")
                if part.strip()
            )
            if _is_real_action(parsed) or parsed.get("actions")
        ]
        for step in steps:
            _propagate(result, step, skip_existing=True)
        if len(steps) >= 2:
            head = make_sequential({}, steps)
        elif len(steps) == 1 and steps[0].get("action") == "sequential":
            # One "。"-sentence that itself parsed as a nested sequential
            # (e.g. "A減らし、B増やす" → two mrh actions). Use it directly rather
            # than re-parsing the whole head, which would collapse it into one
            # wrong action.
            head = steps[0]
        else:
            head = parse_action(head_text)
    else:
        head = parse_action(head_text)
    _propagate(result, head, skip_existing=compound)
    tail = parse_effect(tail_text)
    if tail.get("action") == "custom":
        tail = parse_action(tail_text)
    return make_sequential({"text": text}, [head, tail])


_PROPAGATE_FIELDS = (
    "per_unit",
    "per_unit_count",
    "per_unit_type",
    "per_unit_aggregate",
    "per_unit_heart_colors",
    "heart_total_limit",
    "heart_total_operator",
    "per_unit_source",
    "card_type",
    "group_names",
    "exclude_group_names",
    "exclude_heart_colors",
    "distinct",
    "timing_condition",
    "state",
    "location",
    "cost_limit",
    "cost_limit_operator",
    "duration",
    "condition",
    "target",
    "exclude_self",
    "card_property",
    "negation",
    "resource_icon_count",
)


def _propagate(src, dst, skip_existing=False):
    """Copy common per-unit fields from src to dst.

    If skip_existing is True, only copy fields not already present in dst.
    """
    for k in _PROPAGATE_FIELDS:
        if k not in src or (skip_existing and k in dst):
            continue
        if k in ("group_names", "exclude_group_names"):
            own_text = str(dst.get("text", ""))
            groups = src[k] or []
            if (
                not any(str(group) in own_text for group in groups)
                and not dst.get("per_unit")
                and not dst.get("per_unit_type")
            ):
                continue
        dst[k] = src[k]

