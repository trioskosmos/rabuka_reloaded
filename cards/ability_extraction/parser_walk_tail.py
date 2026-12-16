"""Post-walk fixup band (A9 split, D94).

Leaf module: imports parser_utils / parser_text / parser_defaults
only; no bind()-injected names are needed. Band moved verbatim from
parser_walk.py (under-card/live-total marks, mixed state-change
split, success-pile difference marking, gain-ability heart split,
chosen-heart/distinct-names restores, dynamic-count canonicalization,
three-way look split, mid-sentence duration stamping, baton-placement
source inference, shuffle folds, parallel picks, and gain-target
typing). parser_walk re-exports these names so parser.py wiring is
unchanged.
"""

import re

from parser_utils import (
    _UNSET,
    as_int,
    as_int_mixed,
    extract_target,
    iter_dict_nodes,
    make_sequential,
    normalize_fullwidth_digits,
    transform_child_lists,
)
from parser_text import detect_duration_code
from parser_defaults import _match_card_property


def _mark_under_card_gain(effect, text):
    """CLEAN-G3: '…メンバーカードが下に置かれている『X』のメンバーは、…を得る' —
    a constant gain whose subject is only members that HAVE a member card under
    them. Mark it all-targeting + requires_under_card so the engine filters."""
    if not isinstance(effect, dict):
        return
    if "メンバーカードが下に置かれている" in text and effect.get("action") == "gain_resource":
        effect["all"] = True
        effect["requires_under_card"] = True


def _fix_select_self_and_other(effect):
    """CLEAN-G19:「このメンバーと…ほかの『X』のメンバー1人を選ぶ」 — select and follow-up activation include this member."""
    if not isinstance(effect, dict):
        return
    root_text = effect.get("text", "") or ""
    has_self_and = "このメンバーと" in root_text and "を選ぶ" in root_text
    if not has_self_and:
        return
    for node in iter_dict_nodes(effect):
        if node.get("action") in ("select", "activate_ability"):
            node.pop("exclude_self", None)
            if node.get("action") == "select":
                node["count"] = 2


def _mark_live_total_score(node):
    """Mark score effects that modify the player's live total."""
    for current in iter_dict_nodes(node):
        if current.get("action") != "modify_score":
            continue
        text = current.get("text") or ""
        if ("合計スコア" in text or "ライブのスコア" in text) and current.get(
            "target"
        ) not in ("opponent", "相手"):
            current["target"] = "live_total"


def _mark_live_total_clamp(node, original_text: str = ""):
    """Stamp the printed per-effect live-total score floor on the whole tree."""
    source = original_text or node.get("text", "") or ""
    has_clamp_phrase = ("この効果では" in source and "未満にはならない" in source) or (
        "この効果では" in node.get("text", "")
        and "未満にはならない" in node.get("text", "")
    )
    if not has_clamp_phrase:
        has_clamp_phrase = any(
            isinstance(v, str)
            and "この効果では" in v
            and "未満にはならない" in v
            for v in node.values()
        )
    if not has_clamp_phrase or "0未満" not in source.replace("０", "0"):
        return

    for current in iter_dict_nodes(node):
        if current.get("action") == "sequential":
            current["effect_constraint"] = "min:0"
            current["score_floor"] = 0
        elif current.get("action") == "modify_score":
            current["effect_constraint"] = "min:0"
            current["score_floor"] = 0


def _state_energy_is_object(txt: str) -> bool:
    """True when エネルギー is the OBJECT of a state change (activate/wait),
    not merely mentioned (e.g. as an under-member count reference)."""
    return bool(
        re.search(
            r"エネルギー(?:[0-9０-９一二三四五六]+枚)?を(?:すべて?)?(?:アクティブ|ウェイト)"
            r"|エネルギーを[0-9０-９]*枚*(?:アクティブ|ウェイト)"
            r"|すべてのエネルギーを"
            r"|エネルギー[0-9０-９]*枚?か",
            txt,
        )
    )


def _fw_int(txt: str, pattern: str) -> int:
    """First integer capture of `pattern` in `txt`, full-width normalized."""
    m = re.search(pattern, txt.translate(str.maketrans("０１２３４５６７８９", "0123456789")))
    return as_int(m.group(1)) if m else 1


def _energy_state_option(state, count, text):
    """The 「エネルギーN枚を<state>にする」 half of a …か… choice."""
    return {
        "action": "change_state",
        "state_change": state,
        "card_type": "energy_card",
        "count": count,
        "target": "self",
        "text": text,
    }


def _split_mixed_state_change(node):
    """Split change_state steps whose OBJECT spans two card kinds.

    - 「…メンバーと、…エネルギーをアクティブにする」 (AND) → sequential of a
      member step and an energy step.
    - 「エネルギー1枚か『虹ヶ咲』のメンバー1人をアクティブにする」 (OR) →
      choice with one option per kind, so the PLAYER picks a side (rules:
      either/or wording never resolves both).

    The engine consumes plain change_state steps afterwards — no effect-text
    sniffing. Steps where エネルギー appears only as a count reference
    (「…の下にあるエネルギーカードの枚数…」) match no pattern and stay intact.
    """
    if not isinstance(node, dict) or node.get("action") != "change_state":
        return node
    txt = node.get("text") or ""
    sc = node.get("state_change") or "active"

    # ── AND: 「メンバーと、エネルギー…」 ──
    if "メンバーと、" in txt and _state_energy_is_object(txt):
        grp = re.search(r"『([^』]+)』のメンバー", txt)
        member_txt = txt.split("と、")[0]
        member_step = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "member_card",
            "count": 0,  # 0 = all matching (すべての)
            "target": node.get("target") or "self",
            "text": member_txt,
        }
        if grp:
            member_step["group_names"] = [grp.group(1)]
        energy_step = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "energy_card",
            "count": 0,
            "target": "self",
            "text": "自分のすべてのエネルギーをアクティブにする"
            if sc == "active"
            else f"自分のすべてのエネルギーを{sc}にする",
        }
        seq = make_sequential(
            {"text": txt},
            [member_step, energy_step],
            condition=node.get("condition", _UNSET),
        )
        return seq

    # ── OR: 「AかB」 ──
    if not ("か" in txt and _state_energy_is_object(txt)):
        return node

    def member_option(member_txt: str) -> dict:
        grp = re.search(r"『([^』]+)』", member_txt)
        opt = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "member_card",
            "count": _fw_int(member_txt, r"メンバー([0-9]+)人"),
            "target": node.get("target") or "self",
            "text": member_txt,
        }
        if grp:
            opt["group_names"] = [grp.group(1)]
        return opt

    energy_n = _fw_int(txt, r"エネルギー([0-9]+)枚")
    m = re.search(r"エネルギー[0-9]+枚か(.+)", txt)
    if m:
        # energy-first ordering
        energy_text = (
            f"エネルギー{energy_n}枚をアクティブにする"
            if sc == "active"
            else f"エネルギー{energy_n}枚を{sc}にする"
        )
        options = [
            _energy_state_option(sc, energy_n, energy_text),
            member_option(m.group(1)),
        ]
    else:
        m2 = re.search(r"(.+?)か、エネルギー(?:([0-9]+)枚)?を(アクティブ|ウェイト)にする", txt)
        m2b = None
        if not m2:
            m2b = re.search(
                r"(.+?)か、エネルギーを([0-9]+)枚(アクティブ|ウェイト)", txt
            )
            if not m2b:
                return node
        if m2b:
            energy_n = as_int(m2b.group(2))
            options = [
                member_option(m2b.group(1)),
                _energy_state_option(
                    sc,
                    energy_n,
                    f"エネルギーを{energy_n}枚{m2b.group(3)}にする",
                ),
            ]
        else:
            energy_n = as_int(m2.group(2)) if m2.group(2) else 1
            options = [
                member_option(m2.group(1)),
                {
                    "action": "change_state",
                    "state_change": sc,
                    "card_type": "energy_card",
                    "count": energy_n,
                    "target": "self",
                    "text": f"エネルギー{energy_n}枚を{m2.group(3)}にする",
                },
            ]
    choice = {"action": "choice", "text": txt, "count": 1, "options": options}
    if node.get("condition"):
        choice["condition"] = node["condition"]
    return choice


def _walk_split_mixed(node):
    return transform_child_lists(node, _split_mixed_state_change)


def _mark_success_pile_difference(node):
    """Canonicalize success-pile card-count differences throughout the tree."""
    for current in iter_dict_nodes(node):
        dc = current.get("dynamic_count")
        cond = current.get("condition") or {}
        if not (isinstance(dc, dict) and dc.get("reference") == "その差"):
            continue
        # P2 fold (formerly the corpus pass `_fix_bp8_hand_shortfall_blades`):
        # 「手札がN枚より少ないかぎり、その差に等しい数」のブレード (大沢瑠璃乃).
        # The 差 is the HAND shortfall against N, not the success-pile
        # difference the blade arm below would stamp — the engine already has
        # `hand_size_below_base` (base_reference holds the threshold), so
        # pre-empt that retag here, where the reference is still 「その差」.
        cond_text = cond.get("text") or ""
        node_text = current.get("text") or ""
        hm = re.search(r"手札が(\d+)枚より少ない", cond_text) or re.search(
            r"手札が(\d+)枚より少ない", node_text
        )
        if hm and ("その差に等しい数" in cond_text or "その差に等しい数" in node_text):
            dc["reference"] = "hand_size_below_base"
            dc["base_reference"] = hm.group(1)
            dc.pop("count", None)
        elif cond.get("location") == "success_live_card_zone" or current.get(
            "resource"
        ) == "blade":
            dc["reference"] = "success_pile_count_difference"


def _split_gain_ability_heart(node):
    """「{{heart_05}}と、「【自動】…」を得る」is TWO grants (heart + ability).

    _fill_defaults stamps the outer clause's heart_colors onto the
    gain_ability node, where the engine ignores them — the heart leg
    silently vanished (PL!S-pb2-017-P＋). Split heart-bearing
    gain_ability nodes into sequential [gain_resource heart,
    gain_ability] keeping every other field on the ability leg.
    """
    for current in list(iter_dict_nodes(node)):
        if current.get("action") != "gain_ability" or not current.get("heart_colors"):
            continue
        heart_leg = {
            "action": "gain_resource",
            "resource": "heart",
            "heart_colors": current["heart_colors"],
            "count": current.get("count", len(current["heart_colors"])),
            "target": "self",
            "text": current.get("text", ""),
        }
        if current.get("duration"):
            heart_leg["duration"] = current["duration"]
        ability_leg = dict(current)
        ability_leg.pop("heart_colors", None)
        ability_leg.pop("count", None)
        text = current.get("text", "")
        current.clear()
        current.update(
            {"action": "sequential", "actions": [heart_leg, ability_leg], "text": text}
        )


def _restore_chosen_heart_gain(node):
    """「…を選ぶ。…選んだハートを1つ得る」inside a CONDITIONAL leg.

    The conditional-sequential handler keeps only the select sentence
    and drops the gain sentence (PL!S-pb2-020-N: same-unit-name gate +
    heart choice), leaving a bare select step whose answer converts
    hearts instead of gaining one. Precedent shapes (idx30 etc.) parse
    [select, gain_resource] and are untouched: only select steps with
    heart_colors and NO following heart gain get the leg restored.
    """
    for current in iter_dict_nodes(node):
        if current.get("action") != "sequential":
            continue
        actions = current.get("actions") or []
        for idx, step in enumerate(actions):
            if step.get("action") != "select" or not step.get("heart_colors"):
                continue
            # Any existing heart-gain step anywhere in this sequential
            # (not just the next one) means the leg already exists.
            if any(
                s.get("action") == "gain_resource" and s.get("resource") == "heart"
                for s in actions
            ):
                continue
            parent_text = current.get("text", "")
            m = re.search(
                r"(ライブ終了時まで、)?選んだハートを(\d+|[一二三四五六七八九十]+)つ得る",
                normalize_fullwidth_digits(parent_text),
            )
            if not m:
                continue
            gain_count = as_int_mixed(m.group(2))
            gain = {
                "action": "gain_resource",
                "resource": "heart",
                "count": gain_count,
                "text": f"選んだハートを{gain_count}つ得る",
            }
            if m.group(1):
                gain["duration"] = "live_end"
            actions.insert(idx + 1, gain)
            break


def _restore_distinct_names_condition(node):
    """「それらのメンバーの名前がそれぞれ異なる場合」second-leg conditions.

    The anaphoric clause (referring to the same-unit trio named by the
    preceding leg) degraded to a bare ">=1 member on stage" count, so
    the followup fired even for a same-name trio or with no trio at
    all (PL!S-pb2-039-L leg 2). Rewrite it to the group_condition the
    first leg uses, plus distinct=card_name: the largest same-unit
    bucket must hold `count` DISTINCT printed names.
    """
    for current in iter_dict_nodes(node):
        if current.get("action") != "sequential":
            continue
        actions = current.get("actions") or []
        for idx, step in enumerate(actions):
            cond = step.get("condition") if isinstance(step, dict) else None
            if not isinstance(cond, dict):
                continue
            if "名前がそれぞれ異なる" not in str(cond.get("text", "")):
                continue
            trio_count = 3
            for prev in actions[:idx]:
                pc = prev.get("condition") if isinstance(prev, dict) else None
                if isinstance(pc, dict) and pc.get("same_unit_name"):
                    trio_count = pc.get("count", 3)
                    break
            groups = current.get("group_names") or step.get("group_names") or []
            cond.clear()
            cond.update(
                {
                    "type": "group_condition",
                    "text": "それらのメンバーの名前がそれぞれ異なる場合",
                    "group_names": groups,
                    "target": "self",
                    "location": "stage",
                    "card_type": "member_card",
                    "count": trio_count,
                    "operator": ">=",
                    "same_unit_name": True,
                    "distinct": "card_name",
                }
            )


def _canonicalize_dynamic_counts(node):
    """Replace raw dynamic_count references with engine-dispatchable tokens."""
    for current in iter_dict_nodes(node):
        dc = current.get("dynamic_count")
        if not isinstance(dc, dict):
            continue
        ref = str(dc.get("reference") or "")
        if (
            ("ブレード}}の合計" in ref or "ブレードの合計" in ref)
            and "ウェイト状態" in ref
            and "サイドエリア" in ref
            and "相手" not in ref
        ):
            # 「自分のステージの右サイドエリアと左サイドエリアにいる
            # ウェイト状態の『Aqours』のメンバーが持つブレードの合計」
            # (PL!S-pb2-011-P＋): blade TOTAL of own waited side members.
            # The group rides in base_reference for the engine arm.
            dc["reference"] = "own_waited_side_blade_total"
            gm = re.search(r"『([^』]+)』", ref)
            if gm:
                dc["base_reference"] = gm.group(1)
            current.pop("count", None)
        elif (
            "ウェイト状態" in ref
            and "ステージ" in ref
            and "メンバー" in ref
            and "相手" in ref
        ):
            dc["reference"] = "opponent_waited_member_count"
        elif (
            ("その差" in ref and "デッキ" in ref)
            or ref == "その差"
            or "その差に等しい枚数" in ref
        ):
            cond = current.get("condition") or {}
            if (
                ref == "その差"
                and cond.get("resource_type") == "energy"
                and cond.get("operator") in (">", ">=")
                and isinstance(cond.get("count"), int)
            ):
                # G6 (folded from the former `_fix_energy_difference_dynamic_count`
                # normalize pass, P2): 「エネルギーがN枚より多いかぎり、その差に
                # 等しい数」 — engine computes energy - N from base_reference.
                dc["reference"] = "energy_difference"
                dc["base_reference"] = str(cond["count"])
            elif "控え室" in str(cond.get("text", "")):
                dc["reference"] = "waitroom_count_below_base"
                match = re.search(r"(\d+)枚未満", str(cond.get("text", "")))
                dc["base_reference"] = match.group(1) if match else "8"
                current.pop("count", None)
        elif "これにより控え室に置いた" in ref:
            dc["reference"] = "these_waitroom_placed_count"
        elif "手札の枚数を引いた数" in ref:
            # 「10から自分の手札の枚数を引いた数に等しい枚数のカードを見る」
            # — a look count of N − hand size. N lives in base_reference so the
            # engine can dispatch it; the prose reference was unresolvable and
            # silently resolved to 0 (no cards looked at).
            match = re.search(r"(\d+)から自分の手札の枚数を引いた数", ref)
            if match:
                dc["reference"] = "hand_size_below_base"
                dc["base_reference"] = match.group(1)
                dc.pop("count", None)
        elif "ステージ" in ref and "メンバー" in ref:
            dc["reference"] = (
                "opponent_stage_member_count"
                if "相手" in ref
                else "stage_member_count"
            )


def _split_look_three_way(node):
    """「その中から1枚を手札に加え、1枚をデッキの上に置き、1枚を控え室に置く」
    needs THREE destinations from one look — look_and_select only carries one
    select destination plus a remainder, so the hand leg was silently dropped.
    Decompose into look_at + explicit selects/move over the looked-at pool."""
    if not isinstance(node, dict) or node.get("action") != "look_and_select":
        return node
    sa = node.get("select_action") or {}
    t = str(sa.get("text") or "")
    if not ("手札に加え" in t and "デッキの上に置き" in t and "控え室に置く" in t):
        return node
    look = node.get("look_action") or {
        "action": "look_at",
        "source": "deck_top",
        "count": 3,
        "target": "self",
    }

    def sel(dest, txt):
        return {
            "action": "select_cards",
            "source": "looked_at",
            "destination": dest,
            "count": 1,
            # Each leg takes exactly one card; leftovers stay in the looked-at
            # pool for the NEXT leg instead of being swept to one destination.
            "discard_remaining": False,
            "remainder_destination": "looked_at",
            "target": node.get("target") or "self",
            "text": txt,
        }

    return make_sequential(
        {"text": node.get("text")},
        [
            look,
            sel("hand", "1枚を手札に加え"),
            # Last leg: its native remainder sweep places the final card into
            # the waitroom — no separate move step needed.
            {
                "action": "select_cards",
                "source": "looked_at",
                "destination": "deck_top",
                "count": 1,
                "discard_remaining": True,
                "target": node.get("target") or "self",
                "text": "1枚をデッキの上に置き、1枚を控え室に置く",
            },
        ],
    )


def _walk_split_look(node):
    return transform_child_lists(node, _split_look_three_way)


def _stamp_mid_sentence_duration(node, root_text):
    """Stamp duration on temp actions whose own text carries the phrase mid-sentence.
    No text is mutated. Choice options inherit nothing (local phrase only)."""
    TEMP = {
        "gain_resource", "modify_score", "change_state",
        "set_blade_count", "restriction", "gain_ability",
        "modify_cost", "modify_required_hearts",
    }
    if not isinstance(node, dict):
        return
    if node.get("action") == "choice":
        for opt in node.get("options", []):
            if isinstance(opt, dict) and "duration" not in opt:
                code = detect_duration_code(opt.get("text", "") or "")
                if code:
                    opt["duration"] = code
        return
    local = None
    txt = node.get("text", "") or ""
    if txt:
        local = detect_duration_code(txt)
    if local and node.get("action") in TEMP and "duration" not in node:
        node["duration"] = local
    # A duration phrase scopes only its own sentence. On a multi-sentence node —
    # most importantly the root effect, whose text is the WHOLE ability — a
    # phrase printed in one clause must not leak onto an unrelated later clause:
    # PL!-bp5-021-L's third tier 「さらに…スコアを＋１する」 never printed
    # 「ライブ終了時まで」 (D12). It DOES still carry to a later clause that
    # repeats the very action that printed the phrase (「…についても同じことを
    # 行う」, PL!N-bp3-011), so when the phrase sits on a SIBLING clause,
    # cross-sentence propagation is limited to siblings of that same action. When
    # the phrase is only on this node's own text (a clause spanning its children,
    # e.g. a 代わりに alternative) every child still inherits it as before.
    prop = node.get("duration") or local
    phrase_actions = None
    if node.get("duration") is None and local is not None and "。" in txt:
        phrase_actions = {
            child.get("action")
            for key in ("actions", "options")
            for child in (node.get(key) or [])
            if isinstance(child, dict)
            and detect_duration_code(child.get("text", "") or "") == local
        } or None

    def _may_stamp(child):
        return phrase_actions is None or child.get("action") in phrase_actions

    for key in ("actions", "options", "conditions"):
        arr = node.get(key)
        if isinstance(arr, list):
            for child in arr:
                if isinstance(child, dict):
                    if (
                        prop
                        and child.get("action") in TEMP
                        and "duration" not in child
                        and _may_stamp(child)
                    ):
                        child["duration"] = prop
                    _stamp_mid_sentence_duration(child, root_text)
    for key in ("condition", "primary_effect", "alternative_effect",
                "followup_action", "optional_action", "conditional_action",
                "gained_effect", "select_action", "look_action"):
        ch = node.get(key)
        if isinstance(ch, dict):
            if (
                prop
                and ch.get("action") in TEMP
                and "duration" not in ch
                and _may_stamp(ch)
            ):
                ch["duration"] = prop
            _stamp_mid_sentence_duration(ch, root_text)
    if (node.get("action") in ("conditional_alternative", "conditional_on_result")
            and node.get("primary_effect")):
        pd = node["primary_effect"].get("duration")
        for key in ("alternative_effect", "followup_action"):
            alt = node.get(key)
            if pd and isinstance(alt, dict) and "duration" not in alt:
                if alt.get("action") in TEMP:
                    alt["duration"] = pd


def _infer_baton_placement_source(effect):
    if isinstance(effect, dict):
        text = effect.get("text", "") or ""
        if (
            effect.get("action") == "move_cards"
            and not effect.get("source")
            and "このカード" in text
            and "そのバトンタッチで登場した" in text
            and "下に置く" in text
        ):
            effect["source"] = "discard"
        for value in effect.values():
            _infer_baton_placement_source(value)
    elif isinstance(effect, list):
        for item in effect:
            _infer_baton_placement_source(item)
    return effect


def _fold_select_shuffle_deck_bottom(effect):
    """Fold 「…を選ぶ。それらをシャッフルし、デッキの(一番)下に置く」 into the canonical
    select → shuffled-move shape.

    The clause splitter cuts that text into `[select, shuffle]` and
    `[move(hand→deck_bottom), …]`, and two things are wrong with the pair: the
    standalone shuffle node's own fragment has no zone word, so the shuffle rule
    defaults it to the ENERGY deck; and the move leg's source is the hand instead
    of the selected cards. The established encoding for this mechanic is ONE move
    of the selected cards carrying `shuffle: true` (the builder for
    「シャッフルし…デッキの下に置いてもよい」 emits exactly that), so fold the pair
    into it. PL!S-cl1-013-CL is the first non-optional printing of the mechanic.
    """
    def fold_node(node):
        acts = node.get("actions")
        if node.get("action") != "sequential" or not isinstance(acts, list):
            return
        for i, leg in enumerate(acts):
            if not isinstance(leg, dict):
                continue
            inner = leg.get("actions")
            if (
                leg.get("action") != "sequential"
                or not isinstance(inner, list)
                or len(inner) != 2
                or not isinstance(inner[0], dict)
                or inner[0].get("action") != "select"
                or not isinstance(inner[1], dict)
                or inner[1].get("action") != "shuffle"
            ):
                continue
            for j in range(i + 1, len(acts)):
                nxt = acts[j]
                if not isinstance(nxt, dict):
                    continue
                move = None
                holder = None
                if nxt.get("action") == "move_cards":
                    move = nxt
                elif nxt.get("action") == "sequential" and isinstance(
                    nxt.get("actions"), list
                ):
                    for k, child in enumerate(nxt["actions"]):
                        if isinstance(child, dict) and child.get("action") == "move_cards":
                            move, holder = child, (nxt, k)
                            break
                if move is None or move.get("destination") not in (
                    "deck_bottom",
                    "deck_top",
                ):
                    continue
                # Only fold a move that is about the SELECTED cards: an explicit
                # hand source with nothing else qualifying it, or no source at all.
                if move.get("source") not in (None, "hand"):
                    continue
                move["source"] = "selected_cards"
                move["all"] = True
                move["shuffle"] = True
                move.pop("count", None)
                if holder is not None:
                    holder[0]["actions"].pop(holder[1])
                    # Removing the move can leave a child-less sequential behind;
                    # unwrap it rather than emitting a no-op dispatch node.
                    if not holder[0]["actions"]:
                        acts.pop(j)
                leg["actions"] = [inner[0], move]
                return
    for node in list(iter_dict_nodes(effect)):
        fold_node(node)
    return effect


def _fold_discard_shuffle_deck_bottom(effect):
    """Fold 「控え室にあるすべての(条件)をシャッフルし、デッキの下に置く」 into ONE
    move_cards (source=discard, destination=deck_bottom, shuffle=true).

    The clause splitter cuts the text into `[shuffle(discard→?), move(→deck_bottom)]`;
    the shuffle leg's missing zone word defaults its target to the ENERGY deck and
    the move leg's source defaults to the hand — both wrong. The canonical shape
    (used by the optional builder) is a single move carrying `shuffle: true`.
    PL!N-bp8-E05-PE is the first printing without a 選び step, so the
    select-based fold above never matches."""
    def fold_node(node):
        acts = node.get("actions")
        if node.get("action") != "sequential" or not isinstance(acts, list):
            return
        for i, leg in enumerate(acts):
            if (
                not isinstance(leg, dict)
                or leg.get("action") != "shuffle"
                or not leg.get("source")
            ):
                continue
            for j in range(i + 1, len(acts)):
                nxt = acts[j]
                if not isinstance(nxt, dict) or nxt.get("action") != "move_cards":
                    continue
                if nxt.get("destination") not in ("deck_bottom", "deck_top"):
                    continue
                if nxt.get("source") not in (None, "hand"):
                    continue
                move = {
                    "action": "move_cards",
                    "source": leg["source"],
                    "destination": nxt["destination"],
                    "shuffle": True,
                    "text": leg.get("text") or nxt.get("text"),
                }
                for key in (
                    "all",
                    "count",
                    "card_type",
                    "cost_limit",
                    "cost_limit_operator",
                    "group_names",
                    "optional",
                ):
                    if key in leg:
                        move[key] = leg[key]
                    elif key in nxt:
                        move[key] = nxt[key]
                # 「すべて」 makes the count meaningless; the shuffle leg's
                # energy-deck target was a zone-word default, not data.
                if move.get("all"):
                    move.pop("count", None)
                if move.get("target") == "energy_deck":
                    move.pop("target", None)
                # Owner scope from the printed subject (「自分の…」 /
                # 「自分と相手はそれぞれ…」). The shuffle leg's "deck"
                # target is its DESTINATION zone word, never a player:
                # leaving it in made the engine resolve seat 1 for every
                # activator.
                derived = extract_target(move.get("text") or "")
                if derived in ("self", "opponent", "both"):
                    move["target"] = derived
                elif move.get("target") in ("deck", "energy_deck"):
                    move.pop("target", None)
                acts[i] = move
                acts.pop(j)
                if not acts:
                    node.clear()
                    node.update(move)
                return

    for node in list(iter_dict_nodes(effect)):
        fold_node(node)
    return effect


def _split_parallel_picks(effect):
    """「A1枚までと B1枚までと C1枚までを選び」 — one select PER pick.

    The select builder runs once on the merged clause and keeps only the FIRST
    property phrase it finds, so PL!S-cl1-010-CL's three distinct picks
    (score icon / ALL blade / [無2]) arrived as ONE select carrying only
    `has_score_icon`. The other two filters were dropped, and the merged node also
    inherited the trailing clause's `position: "center"`, which scoped the 控え室
    scan to the centre area and made the ability do nothing at all.

    Each 「〜1枚まで」 clause becomes its own select with its own property; the
    following move (`source: selected_cards`) then moves the union, which is what
    「それらを…置く」 means.
    """
    def property_for(clause):
        return _match_card_property(clause)

    def split_node(node):
        if node.get("action") != "select":
            return
        text = node.get("text") or ""
        if text.count("枚まで") < 2 or "と" not in text:
            return
        parts = [
            p.strip()
            for p in re.split(r"1枚までと、?\s*", text)
            if p.strip()
        ]
        if len(parts) < 2:
            return
        # The split consumed 「1枚まで」 from every clause but the last; put it back
        # so each leg's text still reads 「…1枚まで」.
        parts = [
            p if i == len(parts) - 1 else f"{p}1枚まで"
            for i, p in enumerate(parts)
        ]
        groups = node.get("group_names")
        if groups:
            # The merge accumulated one copy per clause; the filter is the same
            # group, so keep a single entry.
            seen = []
            for g in groups:
                if g not in seen:
                    seen.append(g)
            groups = seen
        legs = []
        for part in parts:
            prop, negated = property_for(part)
            leg = {
                "text": part,
                "action": "select",
                "source": node.get("source", "discard"),
                "count": 1,
                "card_type": node.get("card_type", "live_card"),
                "target": node.get("target", "self"),
                "max": True,
            }
            if groups:
                leg["group_names"] = list(groups)
            if prop:
                leg["card_property"] = prop
                if negated:
                    leg["negation"] = True
            legs.append(leg)
        node.clear()
        node["text"] = text
        node["action"] = "sequential"
        node["actions"] = legs

    for node in list(iter_dict_nodes(effect)):
        split_node(node)
    return effect


def _type_position_target_member_gains(effect):
    """A gain targeting 「…エリアにいる…のメンバー」 must say `card_type: member_card`.

    PL!S-cl1-010-CL's trailing clause is 「自分のセンターエリアにいる『Aqours』の
    メンバーは、…ブレードを得る」. The gain node carried `position: "center"` and the
    group filter but NO card_type, so the engine's blade-target resolution built an
    empty candidate list and fell back to granting the activating card — the centre
    member never received the blades.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "gain_resource":
            continue
        if node.get("card_type"):
            continue
        if not node.get("position"):
            continue
        # The wording must be a GRANT target (「…エリアにいる…メンバーは」), not a
        # trigger-context phrase that leaked from the condition. PL!SP-pb2-022's
        # 「…エリアに移動したとき…を得る」 says "when a member MOVED to the area" —
        # the recipient is the ability card itself, and stamping member_card onto
        # the grant re-targeted it to the moved members.
        if "エリアにいる" not in (node.get("text") or ""):
            continue
        if "メンバー" not in (node.get("text") or ""):
            continue
        node["card_type"] = "member_card"
    return effect


_MEMBER_COUNT_GRANT_RE = re.compile(r"ステージ[^、。]*メンバー(\d+)人は")


def _type_member_count_gain_target(effect):
    """「自分のステージのメンバーN人は、…を得る」 — N stage members receive it.

    `_fill_gain_resource` derives `target_count` from 「N人」, but for a per-unit
    gain the text it is handed is only the tail AFTER 「につき」 (「ブレードを
    得る」), so the count never arrived and the node kept no target at all.

    The engine resolves resource recipients from `card_type` / `group_names` /
    `target_count` / `position`. With all four absent (PL!HS-sd1-020-SD) the
    candidate list is empty and the empty-list fallback hands the resource to
    `activating_card_id` — for a ライブ ability, the LIVE CARD. With only the
    group present (PL!S-cl1-013-CL) the missing `target_count` lets `use_raw`
    take the preceding 控え室 selection as the recipient set, so the hearts land
    on cards in the wrong zone and nobody gains anything.

    Deliberately excluded: 「このメンバーと…ほかの…メンバー1人は…」
    (PL!SP-sd2-020-SD2). There the 「1人」 counts only the OTHERS while the
    activating card is a recipient too, so `target_count: 1` would drop it.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "gain_resource":
            continue
        if node.get("target_count") is not None:
            continue
        text = node.get("text") or ""
        if "このメンバー" in text:
            continue
        m = _MEMBER_COUNT_GRANT_RE.search(text)
        if not m:
            continue
        node["target_count"] = as_int(m.group(1))
        node.setdefault("card_type", "member_card")
    return effect


def _mark_same_name_success_zone_selects(effect):
    """「成功ライブカード置き場にある…の各ライブカードにつき、…そのカードと同じカード名を
    持つ…を1枚まで選び」 — flag the select so the engine can resolve the DYNAMIC names.

    The name filter cannot be written statically (`name_fragments` would have to know
    which lives sit in the success zone at resolution time), so the node carries a flag
    instead and the engine derives the names from the success zone. PL!S-cl1-012-CL is
    the only printing.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "select":
            continue
        if "同じカード名" not in (node.get("text") or ""):
            continue
        if node.get("location") != "success_live_zone":
            continue
        node["same_name_from_success_zone"] = True
    return effect
