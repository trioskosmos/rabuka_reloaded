"""Post-parse fixups: member selection + compound context (A9 split, D83).

Leaf module: imports parser_utils only, plus lazy-delegate
_mark_activated_this_turn from parser.py (X12). Band moved verbatim from
parser_finalize.py (member-selection target fix, reference-name
distinction, cost/select post-fixes, activated-this-turn marking with
elliptical-history inheritance, unsupported child-location drop, and
compound branch context propagation). parser_finalize re-exports
these names so parser.py / parser_condh / parser_enrich wiring is
unchanged.
"""

import re

from parser_utils import (
    as_int,
    iter_dict_nodes,
)

def _mark_activated_this_turn(*args, **kwargs):
    """Lazy delegate to parser.py's _mark_activated_this_turn (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import _mark_activated_this_turn as _impl

    return _impl(*args, **kwargs)


def _fix_member_selection_target(ability):
    """A 「〜ステージにいる〜メンバーN人を〜にする」 target is a CHOSEN member.

    「自分のステージにいる『BiBi』のメンバー1人をアクティブにする」 names a member
    the player picks, so `target: "self"` is wrong twice over: the engine resolves
    "self" to the activating card, and `change_state` then auto-selects it via its
    `is_self_target` shortcut instead of prompting. The effect silently applies to the
    wrong card (PL!-pb2-015-P＋, PL!-pb2-016-P＋).

    「このメンバー」 really is the activating card and is left alone. Dropping `target`
    entirely lets the engine prompt over the stage, which is the printed behaviour.
    """
    effects = []

    def walk(node):
        if isinstance(node, dict):
            if node.get("action") == "change_state":
                effects.append(node)
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk(ability.get("effect"))

    for eff in effects:
        if eff.get("target") != "self":
            continue
        text = eff.get("text") or ""
        if "このメンバー" in text or "このカード" in text:
            continue
        # A counted member is being changed: 「メンバー1人」/「メンバー2人」, and the
        # clause locates them on a stage. A bare 「〜メンバーをウェイトにする」 with no
        # count is the whole-stage reading and is left as-is.
        if not re.search(r"メンバー[0-9０-９一二三四五六七八九十]+人", text):
            continue
        if "ステージ" not in text:
            continue
        eff.pop("target", None)


# 「このメンバーと名前の異なる『X』のメンバー」 is NOT the ordinary
# 「名前の異なる」 (which `distinct: card_name` answers by deduplicating the
# counted set by name): the phrase names the comparison target — THIS card.
# Q281/Q282 (米女メイ PL!SP-pb2-018-R / -P＋) pin the reading down:
#   Q281② 澁谷かのん ×2 and Q281③ 澁谷かのん 001-R + 012-R are TWO members
#   (copies are counted, so `distinct` would be wrong), and
#   Q282② a second 米女メイ print is not a member at all (same name).
# `exclude_by_name_source: "activating_card"` states exactly that.
_REFERENCE_NAME_MARKERS = ("このメンバーと名前の異なる", "このメンバーと名前が異なる")


def _fix_reference_name_distinction(ability):
    """Rewrite 「このメンバーと名前の異なる」 from `distinct` to a source-name
    exclusion.

    Runs after `_normalize_parsed_effect`, whose text-context walk would
    otherwise put `distinct` straight back (it matches the bare 「名前の異なる」).
    Scoped to effect steps: a condition node has no `action` and its decoder
    does not read this field.
    """
    for root in (ability.get("effect"), ability.get("cost")):
        if not isinstance(root, dict):
            continue
        for node in iter_dict_nodes(root):
            text = node.get("text")
            if not isinstance(text, str) or not text:
                continue
            if not any(marker in text for marker in _REFERENCE_NAME_MARKERS):
                continue
            if "action" not in node:
                continue
            node.pop("distinct", None)
            node["exclude_by_name_source"] = "activating_card"


def _post_fix_cost_and_select(ability):
    """Fixes that must reach every node — effect steps, costs and select_actions alike.

    Three clauses were being dropped because the relevant builder is not the one the
    text flows through, so the fixes are applied as a post-pass over the whole ability:

    * 「名前の異なる」 on a COST. `PL!-pb2-018-P＋` pays 「手札の名前の異なる『BiBi』の
      メンバーカードを3枚控え室に置いてもよい」; the effect builder set `distinct` but
      the cost builder did not, so two prints of one character satisfied a three-card
      cost.
    * 「必要ハートの合計がN以上」. `PL!-pb2-008-PP` produced an operator with no limit —
      `cost_limit_operator: ">="` and nothing to compare against — so the 8 bound was
      unenforced and the bare operator had to go.
    """
    for root in (ability.get("effect"), ability.get("cost")):
        if not isinstance(root, dict):
            continue
        for node in iter_dict_nodes(root):
            text = node.get("text")
            if not isinstance(text, str) or not text:
                continue
            # Scoped to COSTS and select/look actions only. The effect builder keeps
            # its stricter `カード名の異なる` rule, because the bare `名前の異なる`
            # phrase appears on effect steps of existing cards with different intent.
            cost_like = root is ability.get("cost") or node.get("action") in (
                "select_cards",
                "look_and_select",
                "move_cards",
            )
            # 「グループ名が異なる」 is a group-distinct clause, not a
            # card-name-distinct one. The bare 「名が異なる」 substring inside it
            # must not stamp `distinct: card_name` on the retrieval: `PL!N-bp5-011-AR`
            # option 2 (グループ名が異なる…ライブカードを2枚手札に加える) already carries the
            # group-distinct reading on its own `condition` (group_reference:
            # different_group_names); the retrieval itself has no name restriction.
            group_name_distinct = (
                "グループ名が異なる" in text or "グループ名の異なる" in text
            )
            if (
                cost_like
                and not node.get("distinct")
                and ("名前の異なる" in text or "名が異なる" in text)
                and not group_name_distinct
            ):
                node["distinct"] = "card_name"
            nht = re.search(r"必要ハートの合計が(\d+)以上", text)
            # Skip when the bound is ALREADY expressed the existing way.
            # `PL!SP-bp5-012-N` 澁谷かのん reads 「必要ハートの合計が8以上の『Liella!』の
            # ライブカード」 and already carries `aggregate: total` + `count: 8` +
            # `operator: ">="`. Adding `need_heart_total` there is a duplicate encoding
            # the condition decoder does not recognise, which showed up as a silent
            # decode fallback. `PL!-pb2-008-PP` has no `aggregate`, so it still gets
            # the field, which is the case that needed it.
            if nht and node.get("aggregate") != "total":
                node["need_heart_total"] = as_int(nht.group(1))
                node["need_heart_operator"] = ">="
                if node.get("cost_limit") is None:
                    node.pop("cost_limit_operator", None)
            # A bare cost_limit_operator with no cost_limit is a parse artefact
            # (e.g. 「必要ハートにheart04を2以上含む」 leaking ">="); nothing can
            # compare against a missing bound. (D5)
            #
            # A DYNAMIC bound is not bare: `cost_reference` names the card the
            # comparison is made against and `effects/mod.rs` resolves the pair.
            # PL!S-bp3-006-R＋  Yoshiko states 「そのメンバーのコストに2を足した数に
            # 等しいコスト」 — operator "=" against `previous_moved_card` with
            # `cost_offset: 2` — and PL!N-bp1-008-P states 「…より、コストの低い…」.
            # Dropping the operator there left both moves unrestricted.
            if (
                node.get("cost_limit") is None
                and not node.get("cost_reference")
                and node.get("cost_limit_operator") is not None
            ):
                node.pop("cost_limit_operator", None)


def _mark_activated_this_turn_nodes(effect):
    """Apply the per-turn-history tag to every condition node in the tree."""
    for node in iter_dict_nodes(effect):
        if "text" in node and isinstance(node.get("text"), str):
            _mark_activated_this_turn(node, node["text"])
    _inherit_elliptical_history_steps(effect)


def _is_elliptical_count_step(txt):
    """True for a bare 「N以上…」 continuation clause that names no subject of its own.

    Matches the shape used by PL!-pb2-040-L: 「2人以上いる場合」. The subject was given
    once, by the step before it, and the continuation does not repeat it.
    """
    t = (txt or "").strip()
    return bool(t) and t[0].isdigit() and "以上" in t


def _inherit_elliptical_history_steps(effect):
    """Carry the per-turn-history tag across an elliptical 「N以上いる場合」 step.

    `_mark_activated_this_turn` only tags a node whose OWN text contains
    「このターン中に」 and 「アクティブにしていた」. PL!-pb2-040-L reads:

        …が1人以上いる場合、-3。2人以上いる場合、さらに-2。3人以上いる場合、さらに-1。

    Only the first clause states the population; the 2人/3人 clauses are elliptical and
    name no subject, so they were left untagged. That is not cosmetic: the engine reads
    the tag per condition, with no inheritance from the parent `sequential`
    (`core/card.rs:4079-4081` — `self.common().and_then(|c| c.activated_this_turn)`), so
    those steps fell through to the location-count branch at
    `ability/condition/card.rs:2401` and counted ANY members on the stage. Staging three
    Printemps and activating none produced the full -6, where the printed card gives 0.

    ONLY `activated_this_turn` is carried. `group_names` is deliberately not: on a
    continuation step the group can legitimately belong to the branch ACTION (the target)
    rather than to the count condition — see the SUNNY DAY SONG case,
    where 「さらに自分のステージにいる『μ's』のメンバー1人は…」 needs the group on the
    action and not on the count. Copying it onto the condition would silently add a
    group filter to that count and change the card. The group half of this population is
    therefore left alone on purpose.
    """
    for node in iter_dict_nodes(effect):
        actions = node.get("actions")
        if not isinstance(actions, list) or len(actions) < 2:
            continue
        prev_cond = None
        for act in actions:
            if not isinstance(act, dict):
                prev_cond = None
                continue
            cond = act.get("condition")
            if not isinstance(cond, dict):
                prev_cond = None
                continue
            if (
                prev_cond is not None
                and prev_cond.get("activated_this_turn") is True
                and _is_elliptical_count_step(cond.get("text"))
                and cond.get("activated_this_turn") is not True
            ):
                cond["activated_this_turn"] = True
            prev_cond = cond


def _drop_unsupported_child_location(effect):
    """A compound's child must not inherit a `location` its own text contradicts.

    PL!-pb2-042-L reads 「…「矢澤にこ」と「西木野真姫」と「絢瀬絵里」のメンバーカード
    があり、**かつ自分のセンターエリアに**コスト11以上の『BiBi』のメンバーがいる場合」.
    The first clause names the revealed cards; the second names the CENTRE. The
    revealed-card location was being carried onto the centre clause, which then looked
    for an 11-cost BiBi member among the cards the yell revealed rather than on the
    stage — a condition that is not what the card says and is satisfied by the wrong
    cards.

    Narrow by design: only a child that names a stage area is stripped, and only of a
    location it does not itself mention.
    """
    zone_markers = ("センター", "左サイド", "右サイド", "ステージ")
    for node in iter_dict_nodes(effect):
        if node.get("type") not in (
            "compound",
            "compound_condition",
            "or_condition",
            "and_condition",
        ):
            continue
        for child in node.get("conditions") or []:
            if not isinstance(child, dict):
                continue
            text = child.get("text") or ""
            # 「〜がすべて『X』」 … ALL of the named group, not any. PL!-pb2-037-L
            # reads 「…がすべて『Printemps』か、すべて『lily white』か、すべて『BiBi』
            # のいずれかの場合」 and the すべて was dropped from every branch, leaving
            # three bare "is in this group" tests — an ANY reading of what the card
            # states as a three-way ALL-of-one-group choice. Checked BEFORE the
            # location guard so a branch with no location is not skipped.
            if "すべて" in text:
                child.setdefault("all_members", True)
            loc = child.get("location")
            if not loc:
                continue
            names_a_stage_area = any(m in text for m in zone_markers)
            if names_a_stage_area and loc not in ("stage",):
                child.pop("location", None)


def _propagate_compound_branch_context(effect):
    """Copy zone/owner/card-type from one OR/AND branch to its siblings.

    「…がすべて『Printemps』か、すべて『lily white』か、すべて『BiBi』のいずれかの
    場合」 — branch 1 was parsed with location/target/card_type, branches 2/3 got
    only the group name, so the engine evaluated "a BiBi exists anywhere" instead
    of "all revealed member cards are BiBi" (PL!-pb2-037-L, D7). A branch that
    names no zone of its own inherits the sibling's context.

    `position` is deliberately NOT propagated. A compound leg states a zone and
    an area as two independent things, and the two legs often differ in both:
    PL!-pb2-042-L is 「…revealed_cards に「矢澤にこ」と…があり、**かつ** 自分の
    センターエリアにコスト11以上の『BiBi』のメンバーがいる場合」 — leg 1 is about
    revealed cards and leg 2 about the centre area, so handing leg 1 the centre
    `position` made it demand a centre-area revealed card and the whole clause
    stopped firing. The same copy made a left_side-gated compound satisfy for a
    centre member (`condition_evaluation_test::left_side_heart_meets_threshold_...`).
    Area is inherited by `_drop_unsupported_child_location` / the parser's own
    position detection, not by borrowing it across legs.
    """
    for node in iter_dict_nodes(effect):
        if node.get("type") not in (
            "compound",
            "compound_condition",
            "or_condition",
            "and_condition",
        ):
            continue
        children = [c for c in node.get("conditions") or [] if isinstance(c, dict)]
        if len(children) < 2:
            continue
        for key in ("location", "target", "card_type"):
            donor = next((c.get(key) for c in children if c.get(key)), None)
            if donor is None:
                continue
            for child in children:
                if child.get(key):
                    continue
                # A score comparison is never zone-scoped: 「ライブの合計
                # スコアが相手より高く、かつ自分のステージに『蓮ノ空』の
                # メンバーがいる場合」 (PL!HS-bp1-023-L) — the score leg
                # names no zone (success-zone totals, engine default) and
                # must not inherit the group leg's `stage`, which made the
                # engine sum STAGE scores (0 > 0 false) and the printed
                # ライブ成功時 never fired. Same exclusion as
                # `_propagate_compound_locations`.
                if key == "location" and child.get("comparison_type") == "score":
                    continue
                own = child.get("text") or ""
                # Do not overwrite a child that names a different zone.
                if key == "location" and any(
                    m in own for m in ("ステージ", "控え室", "デッキ", "手札", "センター", "サイド")
                ):
                    continue
                if key == "target" and ("相手" in own or "自分" in own):
                    continue
                # Nor one that names a different card type. 「…成功ライブカード
                # 置き場にカードが2枚以上あり、**かつ** 自分のステージに…メンバーが
                # 3人以上いる場合」 (PL!N-bp5-027-L MIRACLE STAY TUNE!) counts LIVE
                # cards in the first leg; borrowing the second leg's
                # `card_type: member_card` made it count zero and the score never
                # applied. 「自分のステージのメンバーが『Liella!』のみで、**かつ**
                # 自分のエネルギーが7枚以上ある場合」 (PL!SP-bp4-001-R) is the same
                # leak on a count, and its clause says エネルギー with no カード —
                # so the markers are the bare type nouns, not the suffixed forms.
                if key == "card_type" and any(
                    m in own
                    for m in (
                        # A bare 「カード」 is the "ANY card" case: 「自分のデッキに
                        # カードが35枚以上ある場合」 (PL!HS-bp8-019-L) counts every
                        # card in the deck. The sibling leg's
                        # `card_type: member_card` (from 「…のメンバーがおり」) used
                        # to leak in here, so the count read only the member cards
                        # and the score never applied on a deck with lives in it.
                        # A clause that names a type explicitly is caught by the
                        # suffixed markers below; a clause that names only
                        # 「カード」 is NOT elliptical and must not inherit one.
                        "カード",
                        "メンバーカード",
                        "ライブカード",
                        "エネルギーカード",
                        "サポートカード",
                        "ciesoカード",
                        "Educatorカード",
                        "エネルギー",
                        "cieso",
                        "Educator",
                    )
                ):
                    continue
                child[key] = donor
