"""Corpus-repair passes for ability_extraction (P3 extraction from parser.py).

Leaf module: imports only parser_utils (+ stdlib). Each pass rewrites one
ability's parsed dict in place at corpus position, after the generic parse
and before finalization. The EXECUTION ORDER contract lives with
_CORPUS_FIXES in parser.py; every pass must be safe on an ability it does
not match (comes out unchanged).
"""

import re

from parser_utils import (
    DURATION_PREFIX_MAP,
    as_int,
    iter_dict_nodes,
    normalize_fullwidth_digits,
)

# The post-parse correction pass, in EXECUTION ORDER — the order is part of the
# contract, not an implementation detail. Each entry rewrites one ability's
# parsed dict in place; `_fix_conditional_on_result` and `_propagate_context`
# sit mid-pass because later entries read the structure they produce, and the
# COR split is why _fix_dollchestra_primary_split has to follow the first of
# them. Every entry must be safe to run on a corpus that was already fully
# parsed, so an ability that no entry matches comes out unchanged.
#
# A new correction goes HERE as a named `_fix_*` above, never inline in the
# caller — that is the only way the order stays readable in one place.
def _fix_selected_vs_self_or_gate(ability, eff, t):
    """D22 — PL!N-bp3-011-P/R ミア・テイラー's two gain legs.

    1. The third leg prints TWO alternative gates in one clause:
       「それぞれのメンバーのコストが同じ場合、元々の{{icon_blade.png|ブレード}}
       の数が同じ場合についても同じことを行う」. The conditional splitter reads
       the FIRST 場合 as the leg's gate, so the leg carried only the cost
       comparison and the blade alternative was dropped — a member with an equal
       printed blade but a different cost would gain nothing. The printed
       「A場合、B場合についても」 is an OR, so wrap the two property comparisons
       in one or_condition (the shape the corpus uses for two-alternative gates).

    2. Both legs grant 「ブレードを得る」 to THIS member (「このメンバーが持つ
       ハート」, 「このメンバー」), but the legs carried no target, so the engine
       credited the blade to the SELECTED opponent member. The comparison being
       about the chosen card does not make it the gain's recipient: mark the
       legs self-targeted, which is what the printed subject says.
    """
    # Scope: the two-alternative-gate SHAPE (「A場合、B場合についても同じ
    # ことを行う」), not this card's exact phrase. Other cards use
    # reference_card conditions whose gain belongs to the SELECTED card
    # (PL!N-bp4-010-R＋ 三船栞子: 「そのカードと
    # 同じカード名…heart04を得る」 grants to the chosen live card), so
    # self-targeting is additionally gated on the printed comparison's
    # two subjects — selected (そのメンバーが持つハート) vs self
    # (このメンバーが持つハート) — both of which must appear.
    text_all = ability.get("triggerless_text") or ""
    if "場合についても同じことを行う" not in text_all:
        return
    self_subjects_present = (
        "そのメンバーが持つハート" in text_all and "このメンバーが持つハート" in text_all
    )
    for node in iter_dict_nodes(eff):
        cond = node.get("condition")
        if not isinstance(cond, dict):
            continue
        references_selected = cond.get("reference_card") == "previous_selected" or any(
            isinstance(sub, dict) and sub.get("reference_card") == "previous_selected"
            for sub in (cond.get("conditions") or [])
        )
        if not references_selected:
            continue
        # (2) the gain's recipient is this member, not the chosen one —
        # only where the printed comparison's subjects are selected-vs-self.
        if self_subjects_present:
            node.setdefault("target", "self")
            node.setdefault("self_target", True)
        blade_m = re.search(r"(元々の.+?の数が同じ場合)", node.get("text") or "")
        if (
            cond.get("type") == "comparison_condition"
            and cond.get("comparison_type") == "cost"
            and blade_m
        ):
            # (1) fold the dropped blade alternative into the gate. The
            # clause text is read from the leg's own printed text.
            blade_cond = {
                "text": blade_m.group(1),
                "type": "comparison_condition",
                "comparison_type": "blade",
                "comparison_target": "self",
                "reference_card": "previous_selected",
                "operator": "=",
                "original_value": True,
            }
            node["condition"] = {
                "type": "or_condition",
                "operator": "or",
                "text": node.get("text"),
                "conditions": [cond, blade_cond],
            }


# ---------------------------------------------------------------------------
# Wave 11 — printed clauses whose generic encoding is plausible but wrong.
# Every handler is anchored to its exact printed text and registered narrowest
# first; none of them invents a new wire type (see BP08_STATUS.md §2.1g).
# ---------------------------------------------------------------------------


def _fix_chosen_heart_or_look_choice(ability, eff, t):
    """Generic shape (first user 安養寺姫芽 PL!HS-bp8-006): 「以下から1つを
    選ぶ」 with a chosen-heart bullet and a look-and-reorder bullet — two
    mutually exclusive options.

    The generic parse merged the heart-pick into the look-and-reorder leg as
    a stray ``heart_colors`` list, so the player never chose and both halves
    ran at once. Emit the shipped ``choice`` wire: a select→gain option and
    the original look_and_select option. Colours, gain sentence, count and
    duration are read from the printed text / the stray field the generic
    parse already produced, not pinned to one card.
    """
    text = t or ""
    if "以下から1つを選ぶ" not in text or "好きな枚数を好きな順番でデッキの上に置き" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "look_and_select":
        return
    heart_colors = eff.get("heart_colors") or []
    if not heart_colors:
        return
    joined = "か".join(heart_colors)
    select_count_m = re.search(
        r"のうち(\d+)つを選ぶ", normalize_fullwidth_digits(text)
    )
    select_count = as_int(select_count_m.group(1)) if select_count_m else 1
    select_text = f"{joined}のうち、{select_count}つを選ぶ"
    gain_m = re.search(r"[^。・]*選んだハートを[^。・]*得る", text)
    gain_text = gain_m.group(0) if gain_m else "選んだハートを1つ得る"
    count_m = re.search(r"選んだハートを(\d+)つ得る", normalize_fullwidth_digits(gain_text))
    gain_count = as_int(count_m.group(1)) if count_m else 1
    duration = next(
        (v for k, v in DURATION_PREFIX_MAP.items() if gain_text.startswith(k)),
        "live_end",
    )
    heart_option = {
        "action": "sequential",
        "text": f"{select_text}。{gain_text}",
        "actions": [
            {
                "action": "select",
                "count": select_count,
                "heart_colors": heart_colors,
                "text": select_text,
            },
            {
                "action": "gain_resource",
                "resource": "heart",
                "count": gain_count,
                "duration": duration,
                "text": gain_text,
            },
        ],
    }
    look_option = {k: v for k, v in eff.items() if k != "heart_colors"}
    eff.clear()
    eff["action"] = "choice"
    eff["count"] = 1
    eff["text"] = "以下から1つを選ぶ"
    eff["options"] = [heart_option, look_option]


def _fix_cost_moved_live_two_legs(ability, eff, t):
    """Generic shape (first user 天王寺璃奈 PL!N-bp8-009): 「これにより…
    ライブカードの場合」 gates leg 1, then leg 2.

    The generic parse kept only ONE move (discard → live zone) with a
    discard-wide ``location_condition``. The printed text needs: check the
    card MOVED BY THE COST, move a score≤N <group> live from the LIVE zone
    to the deck top, and only 「そうしたとき」 put a discard live face-up
    into the live zone. All three shapes already exist in the corpus. Leg
    texts, thresholds, group and counts are read from the printed text.
    """
    text = t or ""
    if "デッキの一番下のカードを控え室に置いてもよい" not in text:
        return
    if not re.search(
        r"ライブカード\d+枚をデッキの一番上に置く", normalize_fullwidth_digits(text)
    ):
        return
    if not isinstance(eff, dict) or eff.get("action") != "move_cards":
        return
    cond = eff.get("condition") or {}
    if cond.get("type") != "location_condition":
        return
    body = text.split("：", 1)[1] if "：" in text else text
    cond_part, sep, rest = body.partition("場合、")
    if not sep:
        return
    cond_clause = cond_part + "場合"
    first_raw, sep2, second_body = rest.partition("。そうしたとき、")
    if not sep2 or not first_raw:
        return
    first_text = normalize_fullwidth_digits(first_raw)
    second_text = normalize_fullwidth_digits(
        ("そうしたとき、" + second_body).strip().rstrip("。")
    )
    score_m = re.search(r"スコア(\d+)以下", first_text)
    groups = re.findall(r"『([^』]+)』", first_text)
    if not score_m or not groups:
        return
    count_m = re.search(r"ライブカード(\d+)枚を", first_text)
    first_count = as_int(count_m.group(1)) if count_m else 1
    second_m = re.search(r"ライブカード(\d+)枚を", second_text)
    second_count = as_int(second_m.group(1)) if second_m else 1
    type_m = re.search(r"カードが(\S+?)の場合", cond_clause)
    cond_card_type = {"ライブカード": "live_card", "メンバーカード": "member_card"}.get(
        type_m.group(1) if type_m else "", "live_card"
    )
    first = {
        "action": "move_cards",
        "text": first_text,
        "source": "live_card_zone",
        "destination": "deck_top",
        "count": first_count,
        "card_type": "live_card",
        "target": "self",
        "cost_limit": as_int(score_m.group(1)),
        "cost_limit_operator": "<=",
        "group_names": groups,
        "condition": {
            "type": "card_count_condition",
            "card_type": cond_card_type,
            "count": 1,
            "operator": ">=",
            "source": "preceding_moved",
            "text": cond_clause,
        },
    }
    second = {
        "action": "move_cards",
        "text": second_text,
        "source": "discard",
        "destination": "live_card_zone",
        "count": second_count,
        "card_type": "live_card",
        "target": "self",
        "conditional": True,
    }
    # 「デッキの一番下のカードを…置いてもよい」 is singular. The generic cost
    # parse emitted no `count`, and `execute_move_cards` treats an absent count
    # as ZERO, so accepting the gate charged nothing and the 「これにより…」
    # check saw an empty preceding_moved set.
    cost = ability.get("cost")
    if isinstance(cost, dict) and cost.get("source") == "deck_bottom":
        cost["count"] = 1
    eff.clear()
    eff["action"] = "sequential"
    # Wrapper text keeps the corpus's condensed-summary form: the extracted
    # gate clause followed by the two leg destinations in plain words.
    eff["text"] = (
        f"{cond_clause}、ライブカード置き場のライブカードをデッキの上に置く。"
        "そうしたとき、控え室のライブカードをライブカード置き場に置く"
    )
    eff["actions"] = [first, second]


def _fix_selected_member_superlatives(ability, eff, t):
    """Generic shape (first user にこぷり♡女子道 PL!-bp8-025-L): three
    superlatives over the SELECTED named member.

    The generic parser turned the first clause into an anonymous
    ``location_condition`` asking whether ANY stage member exists, and the
    blade/cost clauses into ``comparison_condition{count:1}`` +
    ``gain_resource blade``. Printed: the chosen member must strictly beat
    every other member on BOTH stages on hearts, then blades, then cost,
    granting +N score for each (N read from the printed text). The wire
    already carries ``heart_greater_than_all`` / ``blade_greater_than_all``
    / ``cost_greater_than_all``; rebuild the three legs on those flags.
    """
    text = t or ""
    if "ほかのすべてのメンバーより多くのハートを持つ場合" not in text:
        return
    if "コストが高い場合についても同じことを行う" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "sequential":
        return
    actions = eff.get("actions") or []
    if not actions or not isinstance(actions[0], dict):
        return
    first = actions[0]
    if first.get("action") != "sequential" or not (first.get("actions") or []):
        return
    select = first["actions"][0]
    if not isinstance(select, dict) or select.get("action") != "select":
        return
    quoted = select.get("quoted_text") or {}
    characters = select.get("characters") or []
    name = characters[0] if characters else quoted.get("text")
    if not name:
        name_m = re.search(r"「([^」]+)」1人を選ぶ", text)
        name = name_m.group(1) if name_m else ""
    if not name:
        return
    value_m = re.search(r"スコアを\+(\d+)する", normalize_fullwidth_digits(text))
    score_value = as_int(value_m.group(1)) if value_m else 1

    def gate(flag, clause):
        return {
            "text": clause,
            "type": "comparison_condition",
            "location": "stage",
            "card_type": "member_card",
            "target": "both",
            "scope": "both",
            "operator": ">",
            "exclude_self": True,
            "all": True,
            flag: True,
        }

    def score(cond, clause):
        return {
            "text": clause,
            "condition": cond,
            "action": "modify_score",
            "value": score_value,
            "operation": "add",
            "self_target": True,
            "all": True,
        }

    hearts = f"自分のステージにいる「{name}」1人を選ぶ。自分と相手のステージの中で、そのメンバーが、ほかのすべてのメンバーより多くのハートを持つ場合"
    blades_m = re.search(r"(多くのブレードを持つ場合)", text)
    blades = blades_m.group(1) if blades_m else "多くのブレードを持つ場合"
    costs_m = re.search(r"(コストが高い場合)", text)
    costs = costs_m.group(1) if costs_m else "コストが高い場合"
    eff["actions"] = [
        {
            "action": "sequential",
            "text": hearts,
            "actions": [
                select,
                score(gate("heart_greater_than_all", hearts), hearts),
            ],
            "exclude_self": True,
            "all": True,
        },
        score(gate("blade_greater_than_all", blades), blades),
        score(gate("cost_greater_than_all", costs), costs),
    ]
    eff["text"] = f"{hearts}。その後、{blades}、{costs}についても同じことを行う"


def _fix_heart_recolour_changed_gate(ability, eff, t):
    """Generic shape (first user Solitude Rain PL!N-bp8-026-L): a
    SOURCE-selective heart recolour plus a changed-heart gate.

    The generic parser left the primary_effect as a bare `select` carrying the
    colours, and the 「Nつ以上のハートが<dst>になった」 condition counted the
    hearts ALREADY <dst>. Rebuild the primary as select → transform, and tag
    the follow-up condition to count hearts changed by that transform.
    Source/destination colours, threshold, duration and score value are all
    read from the printed text.
    """
    text = t or ""
    dst_m = re.search(r"すべて\{\{heart_\d+\.png\|(heart\d+)\}\}になる", text)
    gate_m = re.search(r"(\d+)つ以上のハートが\{\{heart_\d+\.png\|(heart\d+)\}\}になった場合", text)
    if not dst_m or not gate_m:
        return
    dst_color = dst_m.group(1)
    threshold = as_int(gate_m.group(1))
    src_m = re.search(r"持つ(.+?)は、すべて", text)
    if not src_m:
        return
    src_colors = re.findall(r"\{\{heart_\d+\.png\|(heart\d+)\}\}", src_m.group(1))
    if not src_colors:
        return
    prefix_m = re.search(r"([^。]*?)、そのメンバーが持つ", text)
    duration_prefix = prefix_m.group(1) if prefix_m else ""
    duration = DURATION_PREFIX_MAP.get(duration_prefix, "live_end")
    value_m = re.search(r"スコアを\+(\d+)する", normalize_fullwidth_digits(text))
    score_value = as_int(value_m.group(1)) if value_m else 1
    if not isinstance(eff, dict) or eff.get("action") != "conditional_on_result":
        return
    primary = eff.get("primary_effect")
    followup = eff.get("followup_action")
    if not isinstance(primary, dict) or primary.get("action") != "select":
        return
    if not isinstance(followup, dict) or followup.get("action") != "modify_score":
        return

    joined_src = "と".join(src_colors)
    gate_clause = f"これにより{threshold}つ以上のハートが{dst_color}になった場合"
    transform = {
        "text": f"{duration_prefix}、そのメンバーが持つ{joined_src}は、すべて{dst_color}になる",
        "action": "transform_heart_colors",
        "heart_colors": src_colors,
        "heart_color": dst_color,
        "target": "self",
        "duration": duration,
    }
    # NOT conditional_on_result: that compound drops `primary_effect` when a
    # select inside it suspends for a choice, so the recolour would never run.
    # A plain sequential resumes cleanly and evaluates the score gate after
    # the transform has recorded the changed-heart count.
    score = {
        "text": f"{gate_clause}、このカードのスコアを+{score_value}する",
        "action": "modify_score",
        "value": score_value,
        "operation": "add",
        "self_target": True,
        "condition": {
            "text": gate_clause,
            "type": "comparison_condition",
            "heart_colors": [dst_color],
            "count": threshold,
            "operator": ">=",
            "changed_hearts_from_recolour": True,
            "target": "self",
        },
    }
    eff.clear()
    eff["action"] = "sequential"
    eff["text"] = t
    eff["actions"] = [primary, transform, score]
