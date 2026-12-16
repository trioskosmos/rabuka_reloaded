"""Condition-enrichment tail fixes (A9 split, D84).

Leaf module: imports copy / parser_utils only, plus lazy-delegate
parse_condition from parser.py (X12). Band moved verbatim from
parser_finalize.py (prefix condition reparse, action inference,
both-target normalization, allow-occupied stamp, primary negation,
compound gain split, spurious sequential cleanup, auto-condition
extraction). parser_finalize re-exports these names so parser.py
wiring is unchanged.
"""

import copy

from parser_utils import (
    ALL_HEART_ICON,
    BLADE_ICON,
    make_sequential,
)

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def _prefix_condition_reparse(ability, eff, cond):
    """Re-parse condition texts to pick up newer parser fields (cost_limit
    etc.), merging missing fields without overwriting existing values."""
    if not (isinstance(cond, dict) and cond.get("text")):
        return
    cond_text = cond["text"]
    reparse = parse_condition(cond_text)
    if reparse:
        # Merge missing fields — never overwrite existing values.
        for key in ("cost_limit", "cost_limit_operator"):
            if key in reparse and key not in cond:
                cond[key] = reparse[key]
        # Merge movement and direction fields.
        if "movement" in reparse and reparse["movement"] != cond.get("movement"):
            cond["movement"] = reparse["movement"]
        if "area_direction" in reparse and "area_direction" not in cond:
            cond["area_direction"] = reparse["area_direction"]
    # Fix missing yell_trigger for "エールにより公開された" cards.
    # Only applies to auto abilities (自動) — not ライブ成功時 etc.
    # Skip when the condition checks for a specific card_type with negation
    # (e.g. "no live card among revealed") — yell_trigger would short-circuit
    # to "did a yell happen?" instead of checking the actual revealed cards.
    if ability.get("triggers") == "自動":
        has_yell_text = (
            "エールしたとき" in cond_text or "エールにより公開された" in cond_text
        )
        has_specific_type_check = cond.get("card_type") and cond.get("negation")
        if (
            cond.get("yell_trigger") is None
            and has_yell_text
            and not has_specific_type_check
        ):
            cond["yell_trigger"] = True


# Ordered action inference for effects with no action: first field-set
# present wins. Same order as the legacy if-chain.
_ACTION_INFERENCE_RULES = (
    (("source", "destination"), "move_cards"),
    (("actions",), "sequential"),
    (("opponent_action",), "opponent_action"),
)


def _infer_effect_action(eff):
    if not eff.get("action"):
        for fields, action in _ACTION_INFERENCE_RULES:
            if all(f in eff for f in fields):
                eff["action"] = action
                return


def _fix_both_target_to_self(condition):
    # A `both` comparison target with a named comparison_target is read by the
    # engine as the SELF side; `both` unscoped would count opponent cards too.
    if (
        isinstance(condition, dict)
        and condition.get("target") == "both"
        and condition.get("comparison_target")
    ):
        condition["target"] = "self"


def _stamp_allow_occupied_stage(eff):
    """Q76 rule: a stage-bound move may place on occupied areas.

    P2 fold of the former corpus passes `_fix_self_revival_allow_occupied_
    stage` + `_fix_occupied_stage_by_text`. Both were root-effect stamps:
    (a) discard→stage self-revival (`self_target`), and (b) the printed
    text form 「既にメンバーがいるエリア」 (incl. parenthetical). Root-only,
    exactly as the corpus passes scoped it.
    """
    if eff.get("action") != "move_cards" or eff.get("destination") != "stage":
        return
    if (
        eff.get("source") == "discard"
        and eff.get("self_target") is True
    ):
        eff["allow_occupied_stage"] = True
        return
    text = eff.get("text", "")
    parenthetical = " ".join(eff.get("parenthetical", []) or [])
    if "既にメンバーがいるエリア" in text + parenthetical:
        eff["allow_occupied_stage"] = True


def _fix_primary_negation(eff):
    # FIX 10: Primary effect fixes — negation condition
    pe = eff.get("primary_effect")
    if not isinstance(pe, dict):
        return
    pet = pe.get("text", "") or ""
    # Negation condition from text — extract just the condition part (before first 、after とき)
    if (
        not pe.get("condition")
        and ("ない" in pet or "いない" in pet)
        and "とき" in pet
    ):
        idx = pet.find("とき")
        if idx > 0:
            rest = pet[idx + 2 :]
            comma = rest.find("、")
            if comma > 0:
                neg_text = pet[: idx + 2 + comma]
            else:
                neg_text = pet
        else:
            neg_text = pet
        neg_text = neg_text.rstrip("。")
        neg_cond = {
            "type": "location_condition",
            "location": "revealed_cards",
            "target": "self",
            "text": neg_text,
            "negation": True,
        }
        pe["condition"] = neg_cond
        pe["card_type"] = "card"
        pe.pop("target", None)
    # all:false on single-target primary when parent has all:true
    if eff.get("all") and "all" not in pe and pe.get("count") == 1:
        pe["all"] = False
    # P2 fold: formerly the corpus pass `_fix_primary_effect_trailing_period`.
    if isinstance(pe.get("text"), str) and pe["text"].endswith("。"):
        pe["text"] = pe["text"].rstrip("。")


def _fix_compound_gain_split(eff, cond, t):
    # FIX 12: compound condition → split gain_resource into sequential with two actions
    if not (isinstance(cond, dict) and cond.get("type") == "compound"):
        return
    if eff.get("action") != "gain_resource":
        return
    et = eff.get("text", "") or t
    if ALL_HEART_ICON in et and BLADE_ICON in et:
        blade_count = et.count(BLADE_ICON)
        heart_count = et.count(ALL_HEART_ICON)
        actions = [
            {
                "action": "gain_resource",
                "resource": "blade",
                "count": blade_count,
                "text": et,
            },
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_type": "all",
                "count": heart_count,
                "text": et,
            },
        ]
        make_sequential(eff, actions)
        eff.pop("resource", None)
        eff.pop("count", None)
        # Propagate group_names from condition or any sub-condition
        if isinstance(cond, dict):
            gns = cond.get("group_names")
            if not gns:
                for sc in cond.get("conditions", []):
                    if isinstance(sc, dict) and sc.get("group_names"):
                        gns = sc["group_names"]
                        break
            if gns:
                eff["group_names"] = gns


def _fix_spurious_sequential_change_state(eff):
    # FIX 13: Remove spurious change_state actions inside sequential containers.
    # When _try_implicit_sequential splits "これによりアクティブにしたメンバーと、このメンバーは"
    # the conjunction phrase "これにより...と" is incorrectly parsed as change_state.
    # This pollutes selected_cards with wrong members. Remove the spurious change_state
    # so the subsequent gain_resource with multiple_targets targets correctly.
    if eff.get("action") != "sequential":
        return
    new_actions = []
    for sub in eff.get("actions", []):
        if isinstance(sub, dict) and sub.get("action") == "sequential":
            inner_acts = sub.get("actions", [])
            filtered = [
                a
                for a in inner_acts
                if not (
                    isinstance(a, dict)
                    and a.get("action") == "change_state"
                    and "これにより" in a.get("text", "")
                    and "と" in a.get("text", "")
                )
            ]
            if len(filtered) < len(inner_acts):
                if len(filtered) == 1:
                    new_actions.append(filtered[0])
                else:
                    sub["actions"] = filtered
                    new_actions.append(sub)
            else:
                new_actions.append(sub)
        else:
            new_actions.append(sub)
    if new_actions != eff.get("actions", []):
        eff["actions"] = new_actions


def _fix_auto_condition(ability, eff, t):
    # FIX 13: Auto abilities with no condition — extract from text
    if (
        ability.get("triggers") == "自動"
        and isinstance(eff, dict)
        and not eff.get("condition")
    ):
        for sep in ["とき、", "場合、", "たび、", "なら、"]:
            idx = t.find(sep)
            if idx >= 0:
                ct = t[: idx + 2]
                tc = parse_condition(ct)
                if tc and tc.get("type") not in (None, "custom"):
                    eff["condition"] = copy.deepcopy(tc)
                    break
