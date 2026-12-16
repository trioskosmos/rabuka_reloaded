"""Effect field-setters + tail handlers for ability_extraction (A9 split, D74).

Leaf module: imports parser_utils / parser_text / parser_condh only,
plus lazy-delegate parse_action/parse_condition/parse_effect from
parser.py (X12). Band moved verbatim from parser_cascade.py (the
_set_*_fields setters, duration/cannot-play/heart-choice handlers, and
the D63 dispatch tail: two-step zone move, optional state-change
consequence, _rule_name). parser_cascade re-exports these names so
parser.py / parser_effect_rules wiring is unchanged.
"""

import re

from parser_utils import (
    BLADE_HEART_ICON_COLOUR,
    BLADE_ICON,
    EffectPattern,
    HEART_ICON_ID,
    SPLIT_LIMIT,
    _UNSET,
    _is_real_condition,
    _split_optional_offer,
    as_int,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit_with_operator,
    make_sequential,
    normalize_fullwidth_digits,
)
from parser_text import (
    _parsed_to_something,
    extract_blade_limit,
)
from parser_condh import DURATION_MARKER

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


def _set_global_modifier_fields(text, result):
    result["operation"] = "increase" if "多くなる" in text else "decrease"
    target_match = re.search(r"([^は]+)は", text)
    if target_match:
        raw_target = target_match.group(1).strip()
        result["target"] = "opponent" if "相手の" in raw_target else raw_target
    if "すべて" in text:
        result["all"] = True
    # 「…ライブカード1枚は…」 — the effect scopes to a fixed NUMBER of cards, as
    # opposed to 「すべてのライブカード」 (the constant form, which sets `all` and
    # leaves this unset). Captured when the text names 「<n>枚は」 right before the
    # 必要ハート clause; without it the engine cannot tell "one card" from "every
    # card" and over-applies (PL!S-bp5-010-N / PL!S-bp5-011-N).
    count_match = re.search(r"ライブカード(\d+)枚", text)
    if count_match is not None and "すべて" not in text:
        result["count"] = as_int(count_match.group(1))
    heart_match = re.search(HEART_ICON_ID, text)
    if heart_match:
        result["heart_colors"] = [f"heart{heart_match.group(1).zfill(2)}"]
    value_match = re.search(r"(\d+)つ多", text)
    result["value"] = as_int(value_match.group(1)) if value_match else 1
    # 「相手のライブ開始時、相手のライブカード置き場にあるライブカード1枚は…」
    # (PL!S-bp5-010-N / PL!S-bp5-011-N). The timing phrase is not a phantom
    # condition: it defers the heart penalty to the opponent's NEXT LiveStart,
    # so a live card they set AFTER this 登場 must still be counted. Keep it as
    # a separate wire field; the engine applies the effect at that timing while
    # the printed condition is still evaluated now.
    if "相手のライブ開始時" in text:
        result["timing_condition"] = "opponent_live_start"


_try_play_baton_touch = EffectPattern(
    match_all=["プレイに際し", "バトンタッチ"],
    action="play_baton_touch",
    extract={"count": r"(\d+)人のメンバーとバトンタッチ"},
)


def _try_duration_effect(text):
    """かぎり — duration effects.
    If the condition is an "unless pay N energy" pattern (negation + energy resource),
    convert to an optional cost instead of a conditional effect (Q92: player chooses)."""
    if DURATION_MARKER not in text:
        return None
    parts = text.split(DURATION_MARKER, SPLIT_LIMIT)
    ct = parts[0].strip() + DURATION_MARKER
    at = parts[1].strip().lstrip("、")
    cond = parse_condition(ct)
    action = parse_action(at)

    # Detect "unless pay N energy": negated condition with energy resource type
    if (
        cond.get("negation")
        and cond.get("resource_type") == "energy"
        and cond.get("count")
        and cond.get("operator") == ">="
    ):
        energy_count = cond["count"]
        # Restructure as optional cost + unconditional effect
        result = {"text": text, "action": action.get("action", "custom")}
        result["cost"] = {
            "type": "pay_energy",
            "energy": energy_count,
            "optional": True,
        }
        if action.get("action") == "sequential":
            result["actions"] = action.get("actions", [])
        else:
            result.update(action)
        return result

    result = {"text": text, "condition": cond, "duration": "as_long_as"}
    if cond:
        result["conditional"] = True
    result.update(action)
    # Restore outer condition — must not be overwritten by action's own condition
    if cond:
        result["condition"] = cond
    return result


def _set_blade_conversion(text, result):
    """「…は、すべて[青ブレード]になる」 → blade_type=青ブレード.

    Two spellings of the target, both live in the corpus: the literal
    `[青ブレード]` and the iconised `{{blade_heart03.png|b_heart03}}` (see
    `BLADE_HEART_ICON_RE` for why the icon index is the BASE palette).
    """
    match = re.search(r"すべて\[([^\]]+)\]", text)
    if match:
        result["blade_type"] = match.group(1)
    else:
        icon = re.search(r"すべて\{\{blade_heart0(\d)\.png\|", text)
        if not icon:
            return
        result["blade_type"] = BLADE_HEART_ICON_COLOUR[icon.group(1)] + "ブレード"
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"


def _set_blade_equal_gain(text, result):
    result["resource"] = "blade"
    icon_count = text.count(BLADE_ICON)
    if icon_count:
        result["count"] = icon_count


def _set_blade_same_thing_gain(text, result):
    result["resource"] = "blade"
    icon_count = text.count(BLADE_ICON)
    result["count"] = icon_count or 1
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"


def _set_blade_count_set(text, result):
    normalized = re.sub(r"\s+", "", text)
    pattern_text = re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", normalized)
    match = re.search(r"(\d+)つになる", pattern_text) or re.search(
        r"(\d+)になる", pattern_text
    )
    if match:
        result["count"] = as_int(match.group(1))
    if "ライブ終了時まで" in pattern_text:
        result["duration"] = "live_end"


def _try_cannot_play(text):
    """ver.1.09 (PL!HS-bp8-005 徒町小鈴): 「…いないかぎり、このカードを
    プレイできない」 — a standing cannot-play restriction gated by a live
    condition. The engine re-evaluates the condition at play time
    (util::is_constant_cannot_play), so only the card id is parked.

    Runs at the TOP of the dispatch order: the generic かぎり duration rule
    would otherwise claim the sentence, parse the tail 「このカードをプレイ
    できない」 as a custom action, and lose the restriction typing."""
    if "このカードをプレイできない" not in text:
        return None
    result = {
        "text": text,
        "action": "restriction",
        "restriction_type": "cannot_play",
        "target": "self",
        "conditional": True,
        "duration": "as_long_as",
    }
    marker = "、このカードをプレイできない"
    if marker in text:
        cond_text = text.split(marker, 1)[0].strip().rstrip("、。") + ("" if text.split(marker, 1)[0].strip().rstrip("、。").endswith("かぎり") else "かぎり")
        cond = parse_condition(cond_text)
        if _is_real_condition(cond):
            result["condition"] = cond
    return result


def _set_cannot_play_fields(text, result):
    """ver.1.09 (PL!HS-bp8-005 徒町小鈴): 「…いないかぎり、このカードを
    プレイできない」 — a standing cannot-play restriction gated by a live
    condition. The engine re-evaluates the condition at play time
    (util::is_constant_cannot_play), so only the card id is parked."""
    result["restriction_type"] = "cannot_play"
    result["target"] = "self"
    result["conditional"] = True
    result["duration"] = "as_long_as"
    marker = "、このカードをプレイできない"
    if marker in text:
        cond_text = text.split(marker, 1)[0].strip().rstrip("、。") + ("" if text.split(marker, 1)[0].strip().rstrip("、。").endswith("かぎり") else "かぎり")
        cond = parse_condition(cond_text)
        if _is_real_condition(cond):
            result["condition"] = cond


def _set_grant_blade_heart_fields(text, result):
    """ver.1.09 (PL!-bp8-023 Snow halation ab#0): 「エールによって公開される
    自分のコスト4以下のブレードハートを持たないメンバーカードは
    {{blade_heart08.png|b_heart08}}を持つ」 — a CONTINUOUS grant evaluated
    lazily at yell time (the revealed set does not exist at trigger time)."""
    blade_m = re.search(r"blade_heart(\d+)\.png\|(b_heart\d+)", text)
    if not blade_m:
        # Fail loud at regen (D67): the gate now admits any blade-heart
        # icon, so a miss here is a spelling variant to teach, not a
        # silent b_heart08 stamp.
        raise ValueError(f"_set_grant_blade_heart_fields: no blade icon in text: {text[:80]!r}")
    result["blade_type"] = blade_m.group(2)
    result["target"] = "self"
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"
    cl = extract_cost_limit_with_operator(text)
    if cl:
        result["cost_limit"], result["cost_limit_operator"] = cl
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct


def _try_success_zone_score_ref(text):
    """ver.1.09 (PL!-bp8-013-N 園田海未 ab#0): 「自分のカードの効果によって
    成功ライブカード置き場にあるライブカードのスコアの合計を参照するとき、
    自分の成功ライブカード置き場にカードがあるかぎり、その合計の値を＋２する」

    Not a live-score bonus: the +2 re-prices what OTHER effects read when
    they reference the success-zone score total, so it is a modify_score
    with target="success_zone_score_ref" (consumed by
    count_for_player_target's success-zone branch)."""
    idx = text.find("その合計の値を")
    if idx < 0 or "成功ライブカード置き場" not in text:
        return None
    m = re.search(
        r"その合計の値を([＋+－-]?)(\d+)",
        normalize_fullwidth_digits(text),
    )
    if not m:
        return None
    result = {
        "text": text,
        "action": "modify_score",
        "value": as_int(m.group(2)),
        "operation": "subtract" if m.group(1) == "-" else "add",
        "target": "success_zone_score_ref",
        "conditional": True,
    }
    cond = parse_condition(text[:idx].strip().rstrip("、。"))
    if _is_real_condition(cond):
        result["condition"] = cond
    return result


def _set_restriction_fields(text, result):
    has_wait = "ウェイトしない" in text
    has_active = "アクティブにならない" in text or "アクティブにしない" in text
    result["restriction_type"] = (
        "cannot_wait_by_effect"
        if has_wait and "効果によっては" in text
        else "cannot_activate_by_effect"
        if has_active and "効果によっては" in text
        else "cannot_wait"
        if has_wait
        else "cannot_activate"
    )
    if "アクティブフェイズ" in text:
        result["phase"] = "active_phase"
    stripped = text.replace("相手の効果によっては", "").replace("自分の効果によっては", "").replace("効果によっては", "")
    if "自分と相手の" in stripped:
        result["target"] = "both"
    elif "自分の" in stripped:
        result["target"] = "self"
    elif "相手の" in stripped:
        result["target"] = "opponent"
    if "このターン" in text:
        result["duration"] = "this_turn"
    if "ライブ終了時まで" in text or "ライブ終了まで" in text:
        result["duration"] = "live_end"
    # 「次のターンのアクティブフェイズにアクティブにならない」 applies ONCE, at
    # the NEXT active phase — that is the `delayed` per-card flag in
    # effects/restriction.rs, keyed on the members this ability just waited
    # (HS-PR-038 ab#1). A bare 「アクティブにならない」 stays a standing
    # restriction, which the constants path (game_state/modifiers.rs) owns.
    if "次のターン" in text and "アクティブ" in text:
        result["delayed"] = True
    if "メンバー" in text:
        result["card_type"] = "member_card"
    if "エネルギー" in text:
        result["card_type"] = "energy_card"
    if has_wait:
        blade_limit = extract_blade_limit(text)
        if blade_limit:
            result.update(blade_limit)
        group_names = extract_all_groups(text)
        if group_names:
            result["group_names"] = group_names
        if "元々" in text:
            result["original_value"] = True


def _set_both_discard_until(text, result):
    first_text, second_text = re.split(r"その後[、。]?", text, maxsplit=1)
    first = {
        "text": first_text.strip(),
        "action": "discard_until_count",
        "target": "both",
        "multiple_targets": True,
    }
    count_match = re.search(r"(\d+)枚になるまで", first["text"])
    if count_match:
        first["target_count"] = as_int(count_match.group(1))
    # The wrapper's target/multiple_targets are the only non-structural fields a
    # sequential may carry, and they arrive through the one assembly point so the
    # policy stays readable (F2). The first leg's own target/multiple_targets are
    # the leg's, unchanged.
    make_sequential(
        result,
        [first, parse_effect(second_text.strip())],
        extras={"target": "both", "multiple_targets": True},
    )


def _matches_both_discard_until(text):
    return (
        "自分と相手はそれぞれ" in text
        and "枚になるまで" in text
        and ("控え室に置き" in text or "控え室に置く" in text)
        and len(re.split(r"その後[、。]?", text, maxsplit=1)) == 2
    )


_try_both_discard_until = EffectPattern(
    condition=_matches_both_discard_until,
    action="sequential",
    setter=_set_both_discard_until,
)


def _set_re_yell(text, result):
    actions = []
    source_text = text
    if "。" in text:
        preceding, source_text = text.rsplit("。", 1)
        preceding = preceding.strip()
        if preceding:
            parsed = parse_effect(preceding)
            if isinstance(parsed, dict):
                actions.extend(
                    parsed.get("actions", [])
                    if parsed.get("action") == "sequential"
                    else [parsed]
                )
        source_text = source_text.strip().lstrip("、")
    promoted_condition = None
    if actions and isinstance(actions[0].get("condition"), dict):
        promoted_condition = actions[0].pop("condition")
    actions.extend(
        [
            {
                "text": "ブレードハートを失い",
                "action": "re_yell",
                "lose_blade_hearts": True,
                "target": "self",
            },
            {
                "text": "もう一度エールを行う",
                "action": "perform_yell",
                "operation": "replace",
                "count": 1,
                "target": "self",
            },
        ]
    )
    result["text"] = source_text
    # The promoted condition gates the WHOLE re-yell sequence, so it rides on the
    # wrapper through the one assembly point (F2's parent-field policy).
    make_sequential(result, actions, condition=promoted_condition or _UNSET)


_try_re_yell = EffectPattern(
    condition=lambda t: "もう一度エールを行う" in t and "ブレードハートを失い" in t,
    action="sequential",
    setter=_set_re_yell,
)


def _try_heart_choice(text):
    """XXのうち、選んだYつ — choice between heart requirement options.
    e.g. "必要ハートは、heart01...か、heart04...か、heart05...のうち、選んだ1つにしてもよい"
    Each option is modify_required_hearts with the specific heart pattern."""
    if "のうち、選んだ" not in text and "のうち選んだ" not in text:
        return None
    at = text
    cond = None
    for marker in ("場合、", "場合"):
        if marker in text:
            parts = text.split(marker, 1)
            if len(parts) == 2:
                cond_text = parts[0].strip() + marker.rstrip("、")
                at = parts[1].strip().lstrip("、")
                cond = parse_condition(cond_text)
                break
    marker = "のうち、選んだ" if "のうち、選んだ" in at else "のうち選んだ"
    idx = at.find(marker)
    if idx < 0:
        return None
    options_text = at[:idx].strip()
    count = 1
    cm = re.search(r"選んだ(\d+)つ", at[idx:])
    if cm:
        count = as_int(cm.group(1))
    optional = "してもよい" in at or "てもよい" in at
    operation = "set"
    if "減らす" in at or "減る" in at:
        operation = "decrease"
    elif "増やす" in at or "増える" in at:
        operation = "increase"
    raw_options = re.split(r"か[、，]?", options_text)
    options = []
    icon_pat = HEART_ICON_ID
    for ro in raw_options:
        ro = ro.strip().rstrip("、，").strip()
        if not ro:
            continue
        hm = re.search(icon_pat, ro)
        if hm:
            ro = ro[hm.start() :].strip()
        if not ro:
            continue
        per_color = {}
        per_color_text = {}
        for m in re.finditer(icon_pat, ro):
            full = m.group(0)
            key = f"heart{m.group(1).zfill(2)}"
            per_color[key] = per_color.get(key, 0) + 1
            per_color_text.setdefault(key, "")
            per_color_text[key] += full
        sub_actions = []
        for color_str, color_count in per_color.items():
            icon_text = per_color_text.get(color_str, "")
            sub = {
                "text": icon_text if icon_text else f"{color_str}×{color_count}",
                "action": "modify_required_hearts",
                "heart_colors": [color_str],
                "operation": operation,
                "self_target": True,
                "count": color_count,
            }
            sub_actions.append(sub)
        if len(sub_actions) == 1:
            opt = sub_actions[0]
            opt["text"] = ro
        else:
            opt = make_sequential({"text": ro}, sub_actions)
        options.append(opt)
    if not options:
        return None
    result = {"text": text, "action": "choice", "options": options}
    if _is_real_condition(cond):
        result["condition"] = cond
    result["count"] = count
    if optional:
        result["optional"] = True
    return result




# ======================================================================
# Dispatch handlers (moved D63): two-step zone move, optional
# state-change consequence, and the rule-naming helper.
# ======================================================================


def _try_two_step_zone_move(text):
    """「<zone>にあるカードをN枚<dest>に加える。そうしたとき、これにより<...>」

    A MANDATORY two-step effect, gated by 「そうしたとき」 on the second leg. 星空 凛
    `PL!-pb2-014-P＋` (登場):

    > 手札の『lily white』のライブカードを1枚公開してもよい：
    > (1) 自分の成功ライブカード置き場にあるカードを1枚手札に加える。
    > (2) そうしたとき、これにより公開したカードを自分の成功ライブカード置き場に置く。

    The 「してもよい」 belongs to the COST (the optional reveal), so the EFFECT text is
    the plain two-step sentence above — and this is **not** the shape the existing
    「そうしたとき」 family handles. Every one of those splits 「<optional>そうしたとき、
    <consequence>」 and builds a `conditional_on_optional`; here both legs are mandatory
    and the marker only means "if leg (1) happened".

    What went wrong without this rule: the generic path kept only leg (2) — the
    `selected_cards` → `success_live_zone` move — and DROPPED leg (1), the take from the
    success zone to hand. It then tried to express 「そうしたとき」 as a condition and
    produced `{ locations: [success_live_card_zone, hand], count: 1, operator: "=" }`: a
    card-count comparison with `=` and no value, which decides nothing. So the card took
    one card out of the success zone and put nothing into hand.

    The gate on leg (2) is `source: "preceding_moved"` with `count: 1, operator: ">="` —
    "at least one card moved by the step before". That is the engine's existing spelling
    for a preceding-step result (`condition::is_moved_source`), so no new vocabulary.

    Scoped tightly: both legs must parse as `move_cards`, and the marker must be the
    sentence-initial 「。そうしたとき、」 that follows a complete clause — not the
    「してもよい」 offers the conditional family owns. A 「N人に/枚」 headcount or 「以下」
    bound in leg (1) is refused so it cannot claim the `previous_moved_cards` batch forms
    the generic `preceding_moved` handling already covers.
    """
    if "そうしたとき" not in text or "してもよい" in text:
        return None
    marker = "。そうしたとき、"
    if marker not in text:
        return None
    first, _, rest = text.partition(marker)
    first = first.strip()
    rest = rest.strip()
    if not first or not rest:
        return None
    # Both legs are card moves out of a named zone.
    if ".Success_Live" not in text and "成功ライブカード置き場" not in text:
        return None
    if re.search(r"\d+\s*(?:人|名)以上", first) or "以下" in first:
        return None
    leg_a = parse_action(first)
    leg_b = parse_action(rest)
    if not isinstance(leg_a, dict) or not isinstance(leg_b, dict):
        return None
    if leg_a.get("action") != "move_cards" or leg_b.get("action") != "move_cards":
        return None
    # 「そうしたとき」 gates the second leg on the first having moved something.
    leg_b = dict(leg_b)
    leg_b["condition"] = {
        "type": "card_count_condition",
        "source": "preceding_moved",
        "count": 1,
        "operator": ">=",
        "text": "そうしたとき",
    }
    return make_sequential(
        {"text": text},
        [
            dict(leg_a, text=first),
            dict(leg_b, text=rest),
        ],
        # This one node historically carried a stray `type` duplicating its
        # action; preserved so the migration is output-neutral. It is the only
        # such node in the corpus — an effect is typed by `action`, so `type`
        # here is a leftover worth deleting separately if anything ever reads it.
        extras={"type": "sequential"},
    )


def _try_optional_state_change_consequence(text):
    """「〜のメンバーをN人まで(状態)にしてもよい。そうしたとき、…」

    矢澤にこ `PL!-pb2-018-P＋`/`-R` (登場):

    > 相手のステージにいるウェイト状態のメンバーを3人までアクティブにしてもよい。
    > そうしたとき、これによりアクティブにしたメンバー1人につき、カードを1枚引く。

    The offer is the effect the player MAY take — waking members on the opponent's stage
    — not a payment. So this must NOT be `conditional_on_optional`: the engine's
    `execute_conditional_on_optional` presents that shape as a Skip/Pay CHOICE and runs
    the consequence on Pay, which is a cost-shaped contract. Action-shaped optionals go
    through `sequential` + `conditional: True`, the same route DIVE! takes (see the NOTE
    above `_try_conditional`'s caller). Misfiling this as a cost would let a player
    "pay" by waking nobody.

    **What the parse did before this rule:** the whole sentence collapsed to a bare
    `draw_card` behind a condition `{ state: wait, count: 1, operator: ">=" }`. So the
    「3人まで」 cap was lost, the 「てもよい」 was lost, and she drew 1 even when the player
    woke nobody — the consequence no longer depended on the offer at all.

    The offer node is handed to `parse_action` with the optionality stripped, so the
    existing `change_state` rules own the 「アクティブにする」/「ウェイトにする」/「能源にする」
    vocabulary and this rule owns only the optionality and the 「そうしたとき」 wiring.

    Scoped tightly: the offer must parse to `change_state`, and the consequence must be
    present. 「〜してもよい。そうしたとき、」 clauses whose offer is a payment or a move are
    already claimed by the `make_conditional_on_optional` family (ミア, 花帆, 澁谷かのん),
    and those must keep that shape — so a non-`change_state` offer is refused here rather
    than re-filed.
    """
    if "そうしたとき" not in text or "にしてもよい" not in text:
        return None
    if not re.search(r"(?:人|枚)まで", text):
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    # 「N人までアクティブにする」 — drop the optionality and let parse_action own the verb.
    offer_text = opt_text.replace("にしてもよい", "にする").strip()
    offer = parse_action(offer_text)
    if not isinstance(offer, dict) or offer.get("action") != "change_state":
        return None
    offer = dict(offer)
    offer["text"] = opt_text
    # 「N人まで」 is a CAP on the offer, not its count: waking fewer is allowed.
    m = re.search(r"(\d+)(?:人|枚)まで", opt_text)
    if m:
        offer["count"] = as_int(m.group(1))
        offer["max"] = True
    offer["optional"] = True
    cons = parse_effect(cons_text)
    if not isinstance(cons, dict) or not _parsed_to_something(cons):
        return None
    node = make_sequential({"text": text}, [offer, cons])
    node["conditional"] = True
    return node


def _rule_name(rule, fallback: str) -> str:
    for candidate in (
        getattr(rule, "handler", None),
        getattr(rule, "setter", None),
        rule,
    ):
        name = getattr(candidate, "__name__", None)
        # `<lambda>` identifies nothing; keep looking.
        if name and name != "<lambda>":
            return name
    action = getattr(rule, "action", None)
    return f"{action}#{fallback}" if action else fallback
