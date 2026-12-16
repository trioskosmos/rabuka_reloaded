"""COR restructure + corpus-repair entry (A9 split, D87).

Leaf module: imports parser_utils / parser_propagate / parser_corpus
only; no bind()-injected names are needed. Bands moved verbatim from
parser_finalize.py: B1 (property-negation split, sono-member condition
binding, implicit single-member cost pick) co-moved because the COR
single-member-cost-pick pass calls it, and B7 (COR restructure,
named-character exclusion, per-unit folds, the ten _cor_* tail
helpers, the conditional-on-result wrapper, _CORPUS_FIXES and
_repair_corpus). parser_finalize re-exports these names so parser.py
wiring is unchanged.
"""

import re
from typing import Any, Dict

from parser_utils import (
    as_int,
    iter_dict_nodes,
    make_sequential,
)
from parser_propagate import (
    _apply_recursive_fixes,
    _propagate_context,
)
from parser_corpus import (
    _fix_chosen_heart_or_look_choice,
    _fix_cost_moved_live_two_legs,
    _fix_heart_recolour_changed_gate,
    _fix_selected_member_superlatives,
    _fix_selected_vs_self_or_gate,
)


# 「…を持たない…が0枚」 — a COUNT negation stacked on top of a property negation.
_PROPERTY_NEGATION_ZERO_RE = re.compile(r"が\s*0\s*枚")


def _split_property_negation(effect):
    """Separate a negated PROPERTY from a negated CLAUSE.

    Both used to collapse onto `card_property: has_blade_heart` + `negation: true`,
    but they are different claims, and the engine's `check_card_property` reads
    `negation` as "no such card exists":

      「…を**持たない**…が**ある**」   exists(card that lacks it)   -> no_blade_heart,
                                                                    negation dropped
      「…を**持たない**…が**0枚**」    count(cards that lack it)==0 -> no_blade_heart,
                                                                    negation kept
      「…を**持つ**…が**ない**」      no card has it                -> has_blade_heart,
                                                                    negation kept (unchanged)

    Only `location_condition` nodes are rewritten. The same wire pair also appears on
    select-filter actions and on the baton-touch `movement_condition`, where the
    consumers (`util::CardFilter`, `SelectionFilter`, `check_baton_touch`) already
    read `negation` as property polarity — rewriting those would be a regression.
    See docs/FINDINGS.md NEG.
    """
    for node in iter_dict_nodes(effect):
        if node.get("type") != "location_condition":
            continue
        if node.get("card_property") != "has_blade_heart":
            continue
        if not node.get("negation"):
            continue
        txt = node.get("text") or ""
        if "ブレードハートを持たない" not in txt:
            continue
        node["card_property"] = "no_blade_heart"
        if not _PROPERTY_NEGATION_ZERO_RE.search(txt):
            node.pop("negation", None)


_SONO_MEMBER_COST_COND_RE = re.compile(
    r"^そのメンバーのコストが\d+(以上|以下|未満|より大きい|より小さい)の場合"
)


def _bind_sono_member_condition(effect):
    """「そのメンバーのコストが15以上の場合」 — the subject is the member the
    PRECEDING sequential step chose, not the activating card.

    Only PL!N-PR-036-PR (one of the two ability cards the 2026-10 re-download
    ADDED) prints this shape. Its first step picks 1 『虹ヶ咲』 member and grants
    heart03; the second grants one more when THAT member's cost is 15+. With no
    subject on the condition, the engine fell through to the generic numeric path
    and compared the ACTIVATING card's cost (2) against 15, so the bonus never
    applied and the card granted half of what it prints.

    `reference_card: "previous_selected"` is the existing flag for "the card an
    earlier leg selected" — `sequential.rs` threads `resolver.selection.cards`
    into `ConditionContext::selected_card_ids` for exactly this.
    """

    def visit(node):
        if isinstance(node, dict):
            actions = node.get("actions")
            if isinstance(actions, list):
                for index, child in enumerate(actions):
                    if index and isinstance(child, dict):
                        cond = child.get("condition")
                        if (
                            isinstance(cond, dict)
                            and cond.get("comparison_type") == "cost"
                            and _SONO_MEMBER_COST_COND_RE.match(cond.get("text") or "")
                        ):
                            cond["reference_card"] = "previous_selected"
                    visit(child)
            for key, value in node.items():
                if key != "actions":
                    visit(value)
        elif isinstance(node, list):
            for value in node:
                visit(value)

    visit(effect)


def _insert_implicit_single_member_cost_pick(effect):
    """Give 「…メンバー1人のコストを＋Nする」 the pick its 「1人」 requires.

    The clause names ONE chosen stage member but, unlike the sibling
    PL!HS-bp5-005 (「…メンバー1人を選ぶ。…コストは…」), it carries no 「選ぶ」
    verb, so the parser emitted no `select` and the engine's
    execute_modify_cost then applied the delta to EVERY matching member
    (村野さやか PL!HS-bp6-010-R: +5 hit every DOLLCHESTRA member on stage).

    Insert the pick the printed 「1人」 demands, mirroring the explicit form's
    node exactly (source/target/card_type/group filters copied from the
    modify_cost it precedes), so the engine can restrict the delta to the
    chosen member. Matches only an `add`/`subtract` modify_cost that states
    「1人」, targets your own stage, and is neither `self_target` (this card)
    nor `per_unit` (N per copy) — the same signature the engine keys on.
    """
    def visit(node):
        if isinstance(node, dict):
            actions = node.get("actions")
            if isinstance(actions, list):
                rebuilt = []
                for child in actions:
                    if (
                        isinstance(child, dict)
                        and child.get("action") == "modify_cost"
                        and child.get("operation") in ("add", "subtract")
                        and child.get("count") == 1
                        and child.get("target") == "self"
                        and not child.get("self_target")
                        and not child.get("per_unit")
                        and child.get("card_type") == "member_card"
                        and (child.get("group_names") or child.get("characters"))
                        and "1人" in (child.get("text") or "")
                        and not (
                            isinstance(rebuilt[-1] if rebuilt else None, dict)
                            and rebuilt[-1].get("action") == "select"
                        )
                    ):
                        # The pick's own text reads 「…メンバー1人を選ぶ」. Derive it
                        # from the boost's text by cutting the cost clause that
                        # follows 「…1人」 (「の{E}を+5する」) and appending the verb;
                        # fall back to the boost text unchanged if the shape is
                        # unexpected.
                        pick_text = child.get("text", "")
                        head = pick_text.split("の{{icon_", 1)[0]
                        if head != pick_text:
                            pick_text = head + "を選ぶ"
                        pick = {
                            "text": pick_text,
                            "source": child.get("source", "stage"),
                            "count": 1,
                            "card_type": "member_card",
                            "target": "self",
                            "action": "select",
                        }
                        for key in (
                            "group_names",
                            "characters",
                            "exclude_group_names",
                            "exclude_characters",
                        ):
                            if child.get(key):
                                pick[key] = child[key]
                        rebuilt.append(pick)
                    rebuilt.append(child)
                node["actions"] = rebuilt
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(effect)


def _fix_cor_restructure(eff, t):
    """Restructure sequential+そうした場合 into conditional_on_result."""

    # "ウェイト状態のメンバー1人をアクティブにする。これにより相手の…アクティブに
    # した場合、…" — the primary has no explicit owner, so ANY player's waited
    # member may be chosen. Without a target the engine defaults to self and
    # never offers the opponent's members, making the 相手 branch unreachable.
    prim = eff.get("primary_effect")
    rc = eff.get("result_condition")
    if (
        eff.get("action") == "conditional_on_result"
        and isinstance(prim, dict)
        and prim.get("action") == "change_state"
        and not prim.get("target")
        and isinstance(rc, dict)
        and rc.get("target") == "opponent"
    ):
        prim["target"] = "both"

    _acts_pre = eff.get("actions", [])
    _has_blade_heart_seq = (
        eff.get("action") == "sequential"
        and len(_acts_pre) >= 2
        and any(
            a.get("resource") == "blade" for a in _acts_pre if isinstance(a, dict)
        )
        and any(
            a.get("resource") == "heart" for a in _acts_pre if isinstance(a, dict)
        )
    )
    if not (
        eff.get("action") == "sequential"
        and "これにより" in t
        and not _has_blade_heart_seq
    ):
        return
    acts = eff.get("actions", [])
    result_idx = -1
    for i, act in enumerate(acts):
        if isinstance(act, dict):
            c1 = act.get("condition")
            cond_text = c1.get("text", "") if isinstance(c1, dict) else ""
            if "これにより" in cond_text:
                result_idx = i
                break
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*", act_text)
            if m:
                result_idx = i
                break
    if result_idx < 0:
        for i, act in enumerate(acts):
            if not isinstance(act, dict):
                continue
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*(.*)$", act_text)
            if m:
                cond_text = m.group(1)
                action_text = m.group(2)
                cond_dict = {
                    "text": cond_text,
                    "type": "comparison_condition",
                }
                count_m = re.search(r"(\d+)", cond_text)
                if count_m:
                    cond_dict["count"] = as_int(count_m.group(1))
                cond_dict["operator"] = ">="
                if "余剰ハート" in cond_text:
                    cond_dict["resource_type"] = "surplus_heart"
                if cond_dict.get("resource_type"):
                    act["condition"] = cond_dict
                    act["text"] = action_text
                break
    if result_idx < 0:
        return
    if result_idx > 0:
        primary_acts = acts[:result_idx]
        if len(primary_acts) == 1:
            primary = dict(primary_acts[0])
            if "text" not in primary:
                primary["text"] = primary_acts[0].get("text", t)
        else:
            primary = make_sequential(
                {"text": primary_acts[0].get("text", t)},
                [dict(a) for a in primary_acts],
            )
    else:
        primary = {"action": "do_nothing"}
    result_act = acts[result_idx]
    c1 = result_act.get("condition", {})
    result_cond = dict(c1)
    if c1.get("type") == "location_condition":
        result_cond["type"] = "card_count_condition"
        result_cond.pop("locations", None)
        result_cond["source"] = "preceding_moved"
    result_cond.pop("location", None)
    rct = result_cond.get("text", "")
    if "ブレードハートを持たない" in rct or "ブレードハートがない" in rct:
        result_cond["card_property"] = "has_blade_heart"
    if re.search(r"\d+枚以上", rct) or re.search(r"以上", rct):
        if "operator" not in result_cond:
            result_cond["operator"] = ">="
        if "count" not in result_cond:
            result_cond["count"] = 1
    if "source" not in result_cond:
        result_cond["source"] = "preceding_moved"
    _cp = result_cond.get("card_property")
    followup_acts = []
    first_fa = dict(result_act)
    full_text_r = first_fa.get("text", "")
    rct2 = rct
    if rct2 and full_text_r.startswith(rct2):
        action_text = full_text_r[len(rct2) :].lstrip("、").lstrip("。")
        idx = t.find(rct2)
        if idx >= 0 and t[idx + len(rct2) :].lstrip("、，").startswith(
            "さらに"
        ):
            if not action_text.startswith("さらに"):
                action_text = "さらに" + action_text
        first_fa["text"] = action_text
    first_fa.pop("condition", None)
    followup_acts.append(first_fa)
    remaining = acts[result_idx + 1 :]
    _repeat_procedure = None
    if remaining:
        for rem in remaining:
            if isinstance(rem, dict) and rem.get("action") in (
                "repeat_procedure",
            ):
                _repeat_procedure = dict(rem)
            else:
                followup_acts.append(dict(rem))
    if len(followup_acts) == 1:
        followup = followup_acts[0]
    else:
        combined_text = followup_acts[0].get("text", "")
        for fa in followup_acts[1:]:
            ft = fa.get("text", "")
            if ft:
                combined_text = (
                    (combined_text.rstrip("。").rstrip("、")) + "。" + ft
                )
        followup = make_sequential({"text": combined_text}, followup_acts)
        if _cp:
            for _fa in followup_acts:
                _fc = _fa.get("condition", {})
                if isinstance(_fc, dict) and "card_property" not in _fc:
                    if (
                        _fc.get("source") == "preceding_moved"
                        or _fc.get("negation") is not None
                    ):
                        _fc["card_property"] = _cp
    if eff.get("activation_position") and not followup.get(
        "activation_position"
    ):
        followup["activation_position"] = eff["activation_position"]
    if _repeat_procedure:
        _cor = {
            "action": "conditional_on_result",
            "primary_effect": primary,
            "result_condition": result_cond,
            "followup_action": followup,
        }
        _cor_txt = eff.get("text", "")
        if _cor_txt:
            _cor["text"] = _cor_txt
        make_sequential(eff, [_cor, _repeat_procedure])
        for k in ("primary_effect", "result_condition", "followup_action"):
            eff.pop(k, None)
    else:
        eff["action"] = "conditional_on_result"
        eff["primary_effect"] = primary
        eff["result_condition"] = result_cond
        eff["followup_action"] = followup
        eff.pop("actions", None)


def _fix_named_character_exclusion(eff):
    """「「X」以外のメンバー」 is an EXCLUSION, not an inclusion — the generic
    quoted-name extraction put the named character into `characters`
    (read by the engine as "candidates must be X"). Move 「X」以外
    entries to `exclude_characters`. (Former corpus pass, folded into
    `_normalize_parsed_effect` at D65.)"""
    for node in iter_dict_nodes(eff):
        chars = node.get("characters")
        text = node.get("text") or ""
        if not isinstance(chars, list) or not chars:
            continue
        excluded = [c for c in chars if f"「{c}」以外" in text]
        if not excluded:
            continue
        node["exclude_characters"] = excluded
        remaining = [c for c in chars if c not in excluded]
        if remaining:
            node["characters"] = remaining
        else:
            node.pop("characters", None)


def _fix_surplus_heart_per_unit(eff, t):
    """「余剰ハートの{heart02}2つにつき」 counts SURPLUS HEARTS, not energy paid
    for a cost (`_per_unit_count_type` reads 「2つ」 and the wire-enum pass
    would turn 「つ」 into `paid_energy`). Anchor on the reference clause
    BEFORE the first 「につき」 so this cannot fire on a card that merely
    LOSES surplus hearts later in the same sentence. At this point the
    counter is still raw 「つ」; accept the normalised spelling too so the
    fold does not depend on pass ordering. (Former corpus pass, folded
    into `_normalize_parsed_effect` at D66.)"""
    per_clause = (t or "").split("につき", 1)[0]
    if "余剰ハート" in per_clause:
        for node in iter_dict_nodes(eff):
            if not node.get("per_unit"):
                continue
            if node.get("per_unit_type") not in ("つ", "paid_energy"):
                continue
            if not node.get("per_unit_heart_colors"):
                continue
            node["per_unit_type"] = "surplus_heart"


def _fix_score_increase_cap(eff, t):
    """「この能力ではスコアは＋3までしか増えない」 caps the SCORE leg, not the
    leg whose sub-text happens to carry the trailing sentence. The generic
    `N(枚|回|つ)?までしか` pass writes `max_repeats` on whatever action text
    contains the phrase; move it onto the per-unit modify_score (pop and
    re-set is a no-op for cards whose cap already lives there).
    (Former corpus pass, folded at D66.)"""
    if "までしか増えない" in (t or ""):
        cap = None
        for node in iter_dict_nodes(eff):
            if "までしか増えない" in (node.get("text") or "") and isinstance(
                node.get("max_repeats"), int
            ):
                cap = node.pop("max_repeats")
                break
        if cap is not None:
            for node in iter_dict_nodes(eff):
                if node.get("action") == "modify_score" and node.get("per_unit"):
                    node["max_repeats"] = cap
                    break


def _fix_distinct_cost_per_unit(eff, t):
    """「コストの異なるメンバーカード1枚につき」 counts DISTINCT COSTS, not cards.
    The generic per-unit pass emits a plain `under_member` tally, so three
    stacked cards sharing one cost were three units. `per_unit_aggregate`
    is the existing free-form aggregate field; `"distinct_cost"` = number
    of distinct effective costs. Anchor on BOTH the distinctness phrase
    and the under-member zone. (Former corpus pass, folded at D66.)"""
    if "コストの異なる" in (t or "") and "下に置かれている" in (t or ""):
        for node in iter_dict_nodes(eff):
            if not node.get("per_unit"):
                continue
            if node.get("per_unit_type") != "under_member" and node.get("location") != "under_member":
                continue
            node["per_unit_aggregate"] = "distinct_cost"
            # 「メンバーカード」 — a live/energy card stacked here has no cost
            # and must never become a phantom unit.
            node["card_type"] = "member_card"


def _cor_cost_waited_delayed_restriction(eff, t):
    """Former corpus pass `_fix_cost_waited_delayed_restriction`:
    「これによりウェイトにしたメンバーは、次のターンのアクティブフェイズに
    アクティブしない」 is a RESTRICTION on the members the COST already
    waited — not a second wait. The clause splitter reads the anaphora as
    a fresh change_state target; rewrite that bogus pair into the single
    sibling restriction tagged anaphora=cost_waited. Anchored on BOTH the
    anaphora phrase and the delayed-restriction wording.
    Extracted verbatim from the COR wrapper (D73)."""
    if "これによりウェイトにしたメンバー" in (t or "") and "アクティブフェイズにアクティブしない" in (t or ""):

        def _rewrite_cost_waited(container):
            for key in ("actions", "options"):
                items = container.get(key)
                if not isinstance(items, list):
                    continue
                for idx, node in enumerate(items):
                    if not isinstance(node, dict):
                        continue
                    subs = node.get("actions")
                    if (
                        node.get("action") == "sequential"
                        and isinstance(subs, list)
                        and len(subs) == 2
                    ):
                        first, second = subs
                        if (
                            isinstance(first, dict)
                            and isinstance(second, dict)
                            and first.get("action") == "change_state"
                            and "これによりウェイトにしたメンバー" in (first.get("text") or "")
                            and second.get("action") == "restriction"
                            and second.get("restriction_type") == "cannot_activate"
                        ):
                            replacement = dict(second)
                            # `count` described the bogus wait, not the restriction.
                            replacement.pop("count", None)
                            replacement["anaphora"] = "cost_waited"
                            replacement["text"] = (
                                "これによりウェイトにしたメンバーは、"
                                "次のターンのアクティブフェイズにアクティブしない"
                            )
                            items[idx] = replacement
                            continue
                    _rewrite_cost_waited(node)

        _rewrite_cost_waited(eff)


def _cor_single_member_cost_pick(eff, t):
    """Former corpus pass `_fix_single_member_cost_pick_without_target`:
    「『DOLLCHESTRA』のメンバー1人のコストを＋５する」 names ONE member but
    carries no 「自分の」, so `target` stays absent — and
    `_insert_implicit_single_member_cost_pick` requires `target == "self"`.
    Fill the implied "your own stage" target on the exact structural shape,
    then re-run the pick insertion (idempotent).
    Extracted verbatim from the COR wrapper (D73)."""

    def _visit_single_member_pick(node):
        if isinstance(node, dict):
            for child in node.get("actions") or []:
                if not isinstance(child, dict):
                    continue
                if (
                    child.get("action") == "modify_cost"
                    and child.get("count") == 1
                    and not child.get("target")
                    and not child.get("self_target")
                    and not child.get("per_unit")
                    and child.get("card_type") == "member_card"
                    and (child.get("group_names") or child.get("characters"))
                    and "1人" in (child.get("text") or "")
                ):
                    child["target"] = "self"
            for value in node.values():
                _visit_single_member_pick(value)
        elif isinstance(node, list):
            for item in node:
                _visit_single_member_pick(item)

    _visit_single_member_pick(eff)
    _insert_implicit_single_member_cost_pick(eff)


def _cor_member_with_energy_under(eff, t):
    """Former corpus pass `_fix_member_with_energy_under_per_unit`:
    「エネルギーカードが下にある…メンバー1人につき」 counts MEMBERS HOLDING an
    energy card — a unit no existing `per_unit_type` expressed. It parsed to
    `per_unit_type: "member"` plus `card_type: "energy_card"` (the drawn
    cards' filter) — retag here, where the unit is set, and drop both
    misleading fields. Narrow on purpose: requires 「エネルギーカードが
    下にある」 AND 「人につき」 in the same ability text; the other cards
    printing 「エネルギーカードが下にある」 use it as a CONDITION and must
    not be touched. (A pure parse-handler fold is not possible here:
    `card_type` is stamped by `_per_unit_filters` after
    `_per_unit_count_type`, and the gain `location` even later.)
    Extracted verbatim from the COR wrapper (D73)."""
    if "エネルギーカードが下にある" in (t or "") and "人につき" in (t or ""):

        def _visit_energy_under(node):
            if isinstance(node, dict):
                # `per_unit_type` still holds the PRINTED counter at this
                # point (`"人"` here, normalised to `"member"` by a later
                # pass), so the guard must not name the engine's spelling —
                # the text anchor plus `card_type: "energy_card"` already
                # pin this to the one clause shape that exists in the corpus.
                if node.get("per_unit") and node.get("card_type") == "energy_card":
                    node["per_unit_type"] = "member_with_energy_under"
                    # The card_type was the UNIT's filter, never the drawn card's.
                    node.pop("card_type", None)
                    # On a GAIN the clause's 「自分のステージにいる」 also lands
                    # as a `location`, and `calculate_gain_multiplier` prefers
                    # `location` over `per_unit_type` (優木せつ菜). Drop it
                    # here, where the unit is retagged, so the printed unit wins.
                    if node.get("action") == "gain_resource":
                        node.pop("location", None)
                for value in node.values():
                    _visit_energy_under(value)
            elif isinstance(node, list):
                for item in node:
                    _visit_energy_under(item)

        _visit_energy_under(eff)


def _cor_split_primary_select_cost(eff, t):
    """Former `_fix_dollchestra_primary_split`: a DOLLCHESTRA-type
    primary_effect (select carrying original_value) splits into
    sequential [select, modify_cost]. Only fires on a conditional
    container, i.e. after the restructuring above.
    Extracted verbatim from the COR wrapper (D73)."""
    if eff.get("action") in ("conditional_on_result", "conditional_alternative"):
        pe = eff.get("primary_effect")
        if (
            isinstance(pe, dict)
            and pe.get("action") == "select"
            and pe.get("original_value") is True
        ):
            pe_text = pe.get("text") or ""
            parts = pe_text.split("。")
            if len(parts) >= 2:
                text_select = parts[0]
                text_cost = "。".join(parts[1:]).lstrip("。")
                pe["action"] = "sequential"
                pe["actions"] = [
                    {
                        "text": text_select,
                        "source": pe.get("source"),
                        "count": pe.get("count", 1),
                        "card_type": pe.get("card_type"),
                        "target": pe.get("target"),
                        "group_names": pe.get("group_names"),
                        "action": "select",
                    },
                    {
                        "text": text_cost,
                        "duration": "live_end",
                        "card_type": pe.get("card_type"),
                        "action": "modify_cost",
                        "group_names": pe.get("group_names"),
                        "original_value": True,
                    },
                ]
                for k in ("source", "count", "duration", "card_type", "target"):
                    pe.pop(k, None)


def _cor_surplus_heart_revert(eff, t):
    """Former `_fix_surplus_heart_revert`: revert over-eager
    conditional_on_result to sequential (surplus_heart), keeping the
    result_condition as a condition on the followup_action.
    Extracted verbatim from the COR wrapper (D73)."""
    if eff.get("action") == "conditional_on_result":
        pe = eff.get("primary_effect", {})
        if isinstance(pe, dict) and pe.get("resource") == "surplus_heart":
            actions = [pe]
            fa = eff.get("followup_action")
            rc = eff.get("result_condition")
            if isinstance(fa, dict):
                if isinstance(rc, dict):
                    fa["condition"] = rc
                actions.append(fa)
            if actions:
                make_sequential(eff, actions)
                eff.pop("primary_effect", None)
                eff.pop("result_condition", None)
                eff.pop("followup_action", None)


def _cor_followup_self_cost_pass(eff, t):
    """Former `_fix_cor_followup_self_cost_pass`: self_cost on a
    このメンバー change_state inside a conditional_on_result. FIX 9b in
    `_apply_recursive_fixes` runs before COR restructuring creates the
    followup_action, so this stamps it last, once the structure is final
    (including sequential-wrapped CORs).
    Extracted verbatim from the COR wrapper (D73)."""

    def _stamp_self_cost(cor_eff):
        fa = cor_eff.get("followup_action")
        if isinstance(fa, dict) and fa.get("action") == "change_state":
            if "このメンバー" in fa.get("text", ""):
                if fa.get("self_cost") is None:
                    fa["self_cost"] = True

    if eff.get("action") == "conditional_on_result":
        _stamp_self_cost(eff)
    elif eff.get("action") == "sequential":
        for act in eff.get("actions", []):
            if isinstance(act, dict) and act.get("action") == "conditional_on_result":
                _stamp_self_cost(act)


def _cor_different_name_selected_exclusion(eff, t):
    """Former corpus pass `_fix_different_name_selected_exclusion`:
    「そのメンバーと名前の異なるメンバー1人につき」 is not `distinct`
    (that dedupes the OPPONENT's members and leaves the blades on the
    opponent's side). The printed recipient is the SELECTED member; the
    exclusion is the selected member's NAME. Stays at corpus position —
    a normalize-time fold into `_clean_gain_resource` would also pop the
    propagated top-level `group_names` (the reverted sunny-day attempt).
    Extracted verbatim from the COR wrapper (D73)."""
    if "そのメンバーと名前の異なるメンバー1人につき" in (t or ""):
        if eff.get("action") == "sequential":
            for _node in eff.get("actions") or []:
                if (
                    isinstance(_node, dict)
                    and _node.get("action") == "gain_resource"
                    and _node.get("resource") == "blade"
                    and _node.get("per_unit")
                ):
                    _node["exclude_by_name_source"] = "selected"
                    _node["target_from_selection"] = True
                    _node.pop("distinct", None)
                    _node.pop("group_names", None)


def _cor_chosen_colour_absence_gate(eff, t):
    """Former corpus pass `_fix_chosen_colour_absence_gate`:
    「それらのメンバーが持つハートの中にその色のハートがない場合」. The chosen
    colour is produced at runtime by `specify_heart_color`, so the generic
    negation came out as a colourless "no members on stage" gate. Tag the
    arm with `no_heart_color_from_choice`; the group bound is read from
    the arm being replaced. Extracted verbatim from the COR wrapper (D73)."""
    if "それらのメンバーが持つハートの中にその色のハートがない場合" in (t or ""):
        if eff.get("action") == "sequential":
            _actions = eff.get("actions") or []
            if len(_actions) >= 2 and _actions[0].get("action") == "specify_heart_color":
                _payoff = _actions[1]
                _cond = _payoff.get("condition")
                if isinstance(_cond, dict) and _cond.get("type") == "compound":
                    _arms = _cond.get("conditions") or []
                    if len(_arms) >= 2:
                        _arms[1] = {
                            "text": _arms[1].get(
                                "text",
                                "それらのメンバーが持つハートの中にその色のハートがない場合",
                            ),
                            "type": "card_count_condition",
                            "target": "self",
                            "location": "stage",
                            "card_type": "member_card",
                            "group_names": _arms[1].get("group_names", ["虹ヶ咲"]),
                            "count": 1,
                            "operator": ">=",
                            "no_heart_color_from_choice": True,
                        }


def _cor_included_heart_colors_intersection(eff, t):
    """Former corpus pass `_fix_included_heart_colors_intersection`:
    「含まれるハートの色1つにつき」 is a set intersection. The `つ →
    paid_energy` alias made the reduction count energy cards, and the
    `location_condition{all:true}` had no colour-inclusion meaning. Gate
    on the moved member's colour set being a subset of the stage set and
    count the included colours as the per-unit.
    Extracted verbatim from the COR wrapper (D73)."""
    if "その含まれるハートの色1つにつき" in (t or "") and "すべて含まれる場合" in (t or ""):
        if eff.get("action") == "conditional_on_result":
            _follow = eff.get("followup_action")
            _cond = eff.get("result_condition")
            if (
                isinstance(_follow, dict)
                and _follow.get("action") == "modify_required_hearts"
                and isinstance(_cond, dict)
            ):
                eff["result_condition"] = {
                    "text": _cond.get("text", ""),
                    "type": "compound",
                    "operator": "and",
                    "conditions": [
                        _cond,
                        {
                            "text": "そのメンバーカードが持つハートの色が、自分のステージにいるすべてのメンバーが持つハートの色の中にすべて含まれる場合",
                            "type": "card_count_condition",
                            "source": "preceding_moved",
                            "target": "self",
                            "all_moved_heart_colors_included": True,
                        },
                    ],
                }
                _follow["per_unit_type"] = "included_heart_colors"
                _follow.pop("condition", None)
                _follow.pop("group_names", None)


def _cor_revealed_to_bottom_then_look(eff, t):
    """Former corpus pass `_fix_revealed_to_bottom_then_look`: the revealed
    COST card goes to the deck bottom, then look N. The generic rule fused
    「これにより公開したカードを…一番下に置く」 into the look_action as
    move_cards {deck_top → deck_bottom}, so the looked_at cards were
    physically reordered and the select saw an empty looked_at pool. Split
    into an explicit selected_cards → deck_bottom move followed by a plain
    look_at + the shipped select. Look count read from the fused
    look_action (the old bp8 guard's 「5枚見る」 text needle was the only
    card-specific part). Extracted verbatim from the COR wrapper (D73)."""
    if "これにより公開したカードを自分のデッキの一番下に置く" in (t or ""):
        if eff.get("action") == "look_and_select":
            _look_action = eff.get("look_action") or {}
            _select_action = eff.get("select_action")
            if (
                _look_action.get("action") == "move_cards"
                and _look_action.get("source") == "deck_top"
                and isinstance(_select_action, dict)
            ):
                _look_n = _look_action.get("count", 5)
                _move = {
                    "action": "move_cards",
                    "source": "selected_cards",
                    "destination": "deck_bottom",
                    "count": 1,
                    "card_type": "card",
                    "text": "これにより公開したカードを自分のデッキの一番下に置く",
                }
                _look = {
                    "action": "look_at",
                    "source": "deck_top",
                    "count": _look_n,
                    "target": "self",
                    "text": f"自分のデッキの上からカードを{_look_n}枚見る",
                }
                _tail = {
                    k: v
                    for k, v in eff.items()
                    if k not in ("action", "text", "look_action", "select_action")
                }
                _follow = {
                    "action": "look_and_select",
                    "look_action": _look,
                    "select_action": _select_action,
                }
                _follow.update(_tail)
                eff.clear()
                eff["action"] = "sequential"
                eff["text"] = (
                    f"これにより公開したカードをデッキの一番下に置く。"
                    f"その後、自分のデッキの上からカードを{_look_n}枚見る"
                )
                eff["actions"] = [_move, _follow]


def _fix_conditional_on_result(eff, t):
    """COR restructuring, then its two former corpus successors in order.

    P2 fold: `_fix_dollchestra_primary_split` and `_fix_surplus_heart_
    revert` were the two corpus passes immediately after this one; both
    are sequenced here so they run on every path (the restructuring's
    early returns must not skip them — they guard on the container shape
    themselves).
    """
    _fix_cor_restructure(eff, t)

    _cor_split_primary_select_cost(eff, t)
    _cor_surplus_heart_revert(eff, t)

    _cor_followup_self_cost_pass(eff, t)

    # Former corpus pass `_fix_propagate_context`: re-propagate inherited
    # context over the restructured tree (the parse-time pass in
    # `_apply_recursive_fixes` ran before COR created this shape).
    _propagate_context(eff, t=t, eff_root=eff)

    # `_fix_named_character_exclusion` folded into
    # `_normalize_parsed_effect` (D65): it runs there, after
    # enrich_characters, on the same nodes this wrapper used to visit.

    # `_fix_surplus_heart_per_unit`, `_fix_score_increase_cap` and
    # `_fix_distinct_cost_per_unit` folded into
    # `_normalize_parsed_effect` as src1 steps (D66).

    _cor_cost_waited_delayed_restriction(eff, t)

    _cor_single_member_cost_pick(eff, t)

    _cor_member_with_energy_under(eff, t)

    _cor_revealed_to_bottom_then_look(eff, t)

    _cor_different_name_selected_exclusion(eff, t)

    _cor_chosen_colour_absence_gate(eff, t)

    _cor_included_heart_colors_intersection(eff, t)


def _fix_conditional_on_result_pass(ability, eff, t):
    """_repair_corpus entry with the uniform (ability, effect, text) signature."""
    _fix_conditional_on_result(eff, t)


# Corpus-repair passes live in parser_corpus.py (P3 extraction);
# imported at top. THIS tuple is the execution-order contract — the one
# place the order is readable (`parser.py --list-rules` prints it).
# Order is load-bearing where a later pass reads structure an earlier
# pass produced; every pass must also be a no-op on abilities it does
# not match. The first entry is finalize-local (wrapped by
# _fix_conditional_on_result_pass above); the rest are corpus passes.


_CORPUS_FIXES = (
    _fix_conditional_on_result_pass,
    _fix_selected_vs_self_or_gate,
    _fix_chosen_heart_or_look_choice,
    _fix_cost_moved_live_two_legs,
    _fix_selected_member_superlatives,
    _fix_heart_recolour_changed_gate,
)


def _repair_corpus(data: Dict[str, Any]) -> None:
    """Post-processing: recursive fixes, action inference & engine compat fixes, post-hoc fixes."""
    _apply_recursive_fixes(data["unique_abilities"])

    for ability in data["unique_abilities"]:
        eff = ability.get("effect")
        if not isinstance(eff, dict):
            continue
        t = ability.get("triggerless_text", "")
        for fix in _CORPUS_FIXES:
            fix(ability, eff, t)

    # Card-specific post-hoc fixes (e.g. PL!S-bp2-008 gain_ability) live in
    # card_overrides.py and are applied by the pipeline.
