"""Conditional-sequential + choice handlers (A9 split, D78).

Leaf module: imports parser_utils / parser_text / parser_perunit /
parser_cascade_conditional / parser_conditional_effects only, plus
lazy-delegate parse_action/parse_condition/parse_effect from
parser.py (X12). Band moved verbatim from parser_cascade.py (select+energy
split, conditional sequentials, sequential marker, preceding-moved
condition resolution, and the bullet choice handler).
parser_cascade re-exports these names so parser.py /
parser_effect_rules wiring is unchanged.
"""

import re

from parser_utils import (
    ENERGY_ICON,
    SPLIT_LIMIT,
    _UNSET,
    _is_real_condition,
    extract_count,
    iter_dict_nodes,
    make_sequential,
)
from parser_text import (
    SEQUENTIAL_MARKER,
    _split_marker_depth0,
    split_condition_action,
)
from parser_perunit import CHOICE_MARKER
from parser_cascade_conditional import (
    ALTERNATIVE_MARKER,
    CONDITIONAL_SEQUENTIAL_MARKER,
)
from parser_conditional_effects import _set_choice_per_unit_multiplier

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


def _split_select_and_energy_payment(fa, fp, restate_text):
    """Split a leading 「select, pay E」 pair into a select plus a payment step.

    「ライブカードを1枚選び、そのカードのスコアに等しい数のEを支払ってもよい」
    reaches the engine as one clause, but it has to run as two steps.

    `restate_text` mirrors an existing asymmetry and must be passed in rather
    than decided here: when the clause carried its own condition the re-parsed
    select is given an explicit `text`, and when it did not, it is not.
    """
    if fa.get("action") != "select" or ENERGY_ICON not in fp:
        return fa, None
    if "支払う" not in fp and "支払って" not in fp:
        return fa, None
    segments = fp.split("、")
    if len(segments) < 2 or "選び" not in segments[0] or ENERGY_ICON not in segments[1]:
        return fa, None
    payment = parse_action(segments[1])
    if payment.get("action") != "pay_energy":
        # Not a payment after all — keep the select unsplit.
        return fa, None
    select_text = segments[0] + "、"
    select = parse_action(select_text)
    if restate_text:
        select["text"] = select_text
    return select, payment


# 「…を選び、デッキの一番上に置いてもよい」 — the select clause names where the
# chosen card goes, so the engine needs an explicit move between the select and
# the followup. Each row is (phrase, destination, placement_order or None).
# First match wins.
_SELECT_STATED_DESTINATIONS = (
    ("デッキの一番上", "deck_top", None),
    ("デッキの下", "deck_bottom", "any_order"),
    # 「自分のデッキの上に好きな順番で置く」 (PL!S-PR-048-PR / PL!SP-PR-027-PR) —
    # 「デッキの上から」 is a SOURCE phrase, so the 「に」 is what makes this a
    # destination. Listed last so the more specific rows keep first match.
    ("デッキの上に", "deck_top", None),
)


def _select_move_step(fa, fp):
    """The move step a select-with-stated-destination needs, or None."""
    if fa.get("action") != "select" or ("置く" not in fp and "置いて" not in fp):
        return None
    for phrase, destination, placement_order in _SELECT_STATED_DESTINATIONS:
        if phrase in fp:
            fa["destination"] = destination
            if placement_order:
                fa.setdefault("placement_order", placement_order)
            break
    if not fa.get("destination"):
        return None
    step = {
        "action": "move_cards",
        "source": "selected_cards",
        "destination": fa.pop("destination"),
        "count": 0,
        "all": True,
        "target": fa.get("target", "self"),
    }
    # 「好きな順番で置く」 — the ORDER choice belongs to the move, not the select.
    if "好きな順番で" in fp:
        step["placement_order"] = "any_order"
    return step


def _try_conditional_sequential(text):
    """そうした場合 — conditional sequential actions."""
    if CONDITIONAL_SEQUENTIAL_MARKER not in text:
        return None
    parts = _split_marker_depth0(text, CONDITIONAL_SEQUENTIAL_MARKER)
    if parts is None:
        return None
    fp = parts[0].strip()
    sp = parts[1].strip()

    # Check for condition in first part
    fc, fat = split_condition_action(fp)
    if fc and fat:
        fa = parse_action(fat, stated_move=False)
        fa["text"] = fat
        cond = parse_condition(fc)
        # Propagate the condition's zone to the action's source when the
        # action text no longer mentions the zone explicitly (e.g. the
        # condition says "ライブカード置き場" but the action only says
        # "その中から" — the zone is implied by the condition).
        if cond and cond.get("location") and "source" not in fa:
            fa["source"] = cond["location"]
    else:
        fa = parse_action(fp, stated_move=False)
        cond = None

    # Fix 9c: Handle "select + energy payment" pattern where both appear
    # before the conditional follow-up. E.g.:
    # "ライブカードを1枚選び、そのカードのスコアに等しい数のEを支払ってもよい。そうした場合、..."
    # Split into select + pay_energy(dynamic) + conditional_move
    fa, middle_pay = _split_select_and_energy_payment(fa, fp, bool(fc and fat))

    # Process second part — use parse_effect to handle sequential sub-actions
    clean = sp.replace(CONDITIONAL_SEQUENTIAL_MARKER, "").strip().lstrip("、")
    sa = parse_effect(clean)
    # selected_cards reference from select action
    # opponent-targeted sub-actions use source="selected_cards" directly
    # (no opponent_action wrapper needed — target+action_by fields suffice).
    if fa.get("action") == "select":
        if isinstance(sa, dict) and "actions" in sa:
            for sub in sa.get("actions", []):
                if sub.get("action") == "move_cards":
                    sub["source"] = "selected_cards"
                if sub.get("action_by") == "opponent":
                    sub.setdefault("source", "selected_cards")
        elif isinstance(sa, dict):
            if sa.get("action_by") == "opponent":
                sa.setdefault("source", "selected_cards")
            else:
                # Stamp the selection reference only when the follow-up clause
                # does NOT scope its own objects with an existence qualifier.
                # A clause like 「そうした場合、相手のステージにいる…メンバー
                # 1人をウェイトにする」 (百生吟子 PL!HS-PR-035-PR) resolves
                # against the members IN that zone; forcing
                # source="selected_cards" made the engine look for the chosen
                # cards on the stage (they were just placed under the deck)
                # and silently no-op. Backreference verbs like
                # 「そのライブカードを手札に加える」 (桜坂しずく
                # PL!N-bp5-003-R) must keep the stamp, so destination phrases
                # (手札に加える) do NOT count — only 〜にいる／〜にある do.
                names_own_zone = any(
                    k in clean
                    for k in (
                        "ステージにい",
                        "控え室にある",
                        "控え室にい",
                        "デッキにある",
                        "手札にある",
                    )
                )
                if not names_own_zone:
                    sa["source"] = "selected_cards"

    # For select actions with an explicit destination in the first-part text
    # (e.g. "選び、デッキの一番上に置いてもよい"), insert a move_cards step
    # between the select and the followup so the selected card actually moves.
    move_step = _select_move_step(fa, fp)

    # NOTE: Returning `conditional_on_optional` would be semantically cleaner
    # (optional_action = do X, conditional_action = if done, do Y), but the
    # engine's `execute_conditional_on_optional` handler treats optional_action
    # as a COST (presenting "Skip/Pay" choice, then running conditional_action
    # on Pay). Action-based optionals (like DIVE! where the optional IS the
    # effect) must remain as `sequential` + `conditional: true` for the engine
    # to handle them correctly via the sequential pipeline.
    actions = [fa, middle_pay, sa] if middle_pay else [fa, sa]
    if move_step:
        actions.insert(1, move_step)
    result = make_sequential(
        {"text": text},
        actions,
        condition=cond or _UNSET,
    )
    result["conditional"] = True
    return result


def _try_sequential(text):
    """此后、 — sequential marker. Must be checked BEFORE _try_conditional
    so that 条件→行動。此后、条件→行動 patterns are split correctly
    (moved from position 17 to position 12 in _STRUCTURAL_EFFECT_RULES)."""
    if SEQUENTIAL_MARKER not in text:
        return None
    parts = _split_marker_depth0(text, SEQUENTIAL_MARKER)
    if parts is None:
        return None
    fa = parse_effect(parts[0].strip())
    sp = parts[1].strip().lstrip("、")
    if sp.startswith("此后"):
        sp = sp[len("此后") :].strip()
    sa = parse_effect(sp)
    # Reduce unnecessary nesting: if sa is a sequential wrapping a single
    # conditional action (場合、action), flatten it by pulling the condition
    # onto the action directly instead of double-wrapping.
    if (
        sa.get("action") == "sequential"
        and sa.get("condition")
        and not sa.get("actions")
    ):
        # sa is {action: sequential, condition: X, ...action_fields}
        # This means _try_conditional produced a conditional sequential.
        # Keep as-is since the condition gate is meaningful.
        pass
    elif sa.get("action") == "sequential" and len(sa.get("actions", [])) == 1:
        inner = sa["actions"][0]
        if inner.get("condition") and not inner.get("actions"):
            # Inner is a single conditional action — flatten
            sa = inner
    return make_sequential({"text": text}, [fa, sa])


def _resolve_preceding_moved_condition(cond, src_text):
    """Post-process a choice condition to detect preceding_moved references.

    When the condition text contains "これにより" + "置い" (referring to a
    card placed/discarded by the preceding cost action), unwrap any
    complex_condition wrapping and set source: "preceding_moved" so the
    engine checks the recently-moved card rather than a static zone.
    """
    if "これにより" in src_text and ("置いた" in src_text or "置かれ" in src_text):
        if cond.get("type") == "complex_condition":
            effect = cond.get("effect", {})
            if effect:
                effect["source"] = "preceding_moved"
                effect.pop("location", None)
                if effect.get("type") in ("location_condition",):
                    effect["type"] = "card_count_condition"
                return effect
        elif cond:
            cond["source"] = "preceding_moved"
            cond.pop("location", None)
            if cond.get("type") in ("location_condition",):
                cond["type"] = "card_count_condition"
    return cond


def _try_choice(text):
    """以下から1つを選ぶ — choice effects."""
    if CHOICE_MARKER not in text:
        return None
    parts = text.split(CHOICE_MARKER, SPLIT_LIMIT)
    if len(parts) <= 1:
        return None

    # Parse bullet options and optional condition modifier
    lines = [l.strip() for l in parts[1].strip().split("\n") if l.strip()]
    opts, cond_mod, in_opts = [], None, False
    for line in lines:
        if line.startswith("・"):
            in_opts = True
            opts.append(line[1:].strip())
        elif in_opts:
            opts[-1] += " " + line
        elif not cond_mod:
            cond_mod = line

    result = {"text": text, "action": "choice"}
    if cond_mod and cond_mod not in ("。", "."):
        # The raw modifier sentence is deliberately NOT emitted: the
        # structured choice_condition / alternative_condition /
        # alternative_count_type fields below carry everything the engine's
        # tiered-choice evaluation reads.
        cond = parse_condition(cond_mod)
        cond = _resolve_preceding_moved_condition(cond, cond_mod)
        if _is_real_condition(cond):
            result["choice_condition"] = cond

    options = []
    for ot in opts:
        oc, oa = split_condition_action(ot)
        po = parse_effect(oa) if oc and oa else parse_action(ot)
        if oc and oa:
            po["condition"] = parse_condition(oc)
        # Check for compound option: text with multiple actions split by "、"
        if po.get("action") and po.get("action") != "sequential":
            sub_texts = [
                s.strip().rstrip("。、") for s in re.split(r"[。、]", ot) if s.strip()
            ]
            if len(sub_texts) >= 2:
                sub_actions = [parse_action(t) for t in sub_texts]
                sub_actions = [
                    a
                    for a in sub_actions
                    if a.get("action")
                    and a.get("action") not in ("custom", "do_nothing")
                ]
                if len(sub_actions) >= 2:
                    po = make_sequential({"text": ot}, sub_actions)
        po["text"] = ot
        # A restriction option printed with 「ライブ終了時まで」 carries its
        # duration explicitly (idx147): the restriction setters read it
        # from the clause they matched, which for bullet options is a
        # fragment (and the option may have been rebuilt as a sequential
        # of sub-actions), so derive it from the printed option text here.
        if "ライブ終了時まで" in ot:
            for _node in iter_dict_nodes(po):
                if _node.get("action") == "restriction":
                    # Direct assignment: the restriction setters stamp an
                    # explicit null duration when their clause fragment
                    # lacked the phrase, so setdefault would no-op.
                    _node["duration"] = "live_end"
        options.append(po)
    if not options:
        return None

    # Conditional alternative in choice modifier: "代わりに"
    # Emit a single choice with alternative_condition so the engine can
    # pick count=1 vs any_number based on the condition, without duplicating
    # the entire options list.
    if cond_mod and ALTERNATIVE_MARKER in cond_mod:
        alt_parts = cond_mod.split(ALTERNATIVE_MARKER, 1)
        if len(alt_parts) == 2:
            before = alt_parts[0].strip().rstrip("、。")
            after = alt_parts[1].strip().rstrip("。")
            # Extract the actual condition part from the before text.
            # The before text includes stuff like "1つを選ぶ。" prefix.
            alt_cond = parse_condition(before)
            alt_cond = _resolve_preceding_moved_condition(alt_cond, before)
            if _is_real_condition(alt_cond):
                result["alternative_condition"] = alt_cond
            # Count becomes 1 by default (pick exactly one).
            # If the alternative is "1つ以上" (one or more), use any_number.
            if "以上" in after:
                result["alternative_count_type"] = "any_number"
            else:
                ac = extract_count(after)
                if ac:
                    result["alternative_count"] = ac

    result["options"] = options
    result["count"] = 1
    _set_choice_per_unit_multiplier(result, parts[0])
    return result
