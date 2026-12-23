"""Context propagation + recursive fixes (A9 split, D86).

Leaf module: imports re / parser_utils / parser_vocab /
parser_characters only; no bind()-injected names are needed. Band
moved verbatim from parser_finalize.py (context propagation walk,
recursive fixes, sequential-chain source adoption, both-characters
condition rebuild, and condition enrichment). parser_finalize
re-exports these names so parser.py wiring is unchanged.
"""

import re

from parser_utils import (
    HAS_SCORE_ICON,
    as_int,
    iter_dict_nodes,
    walk_dict_tree,
)
from parser_vocab import _heart_ids
from parser_characters import (
    _PROPAGATE_CHILD_KEYS,
    _infer_baton_touch,
    _infer_heart_source,
    _propagate_compound_locations,
)


def _propagate_context(node, ctx=None, *, t="", eff_root=None):
    def enter(current, parent_ctx):
        context = {} if parent_ctx is None else parent_ctx
        action = current.get("action")
        child_ctx = dict(context)
        for field in (
            "location",
            "target",
            "card_type",
            "duration",
            "timing_condition",
            "all",
        ):
            if field in current:
                child_ctx[field] = current[field]

        if current.get("type") == "compound" and "conditions" in current:
            _propagate_compound_locations(
                current["conditions"], child_ctx.get("location")
            )
            walk_dict_tree(
                current["conditions"],
                keys=_PROPAGATE_CHILD_KEYS,
                list_keys=("actions", "options"),
                context=child_ctx,
                enter=enter,
                leave=leave,
                child_context=lambda _node, node_ctx, _key, _child: node_ctx,
                after_child=lambda _node, _ctx, _key, _child: None,
            )

        if action == "sequential" and not child_ctx.get("duration") and t:
            if "ライブ終了時まで" in t:
                for act in current.get("actions", []):
                    if isinstance(act, dict) and act.get("action") in (
                        "gain_resource",
                        "change_state",
                        "move_cards",
                    ):
                        if act.get("duration") is None and "得る" in (
                            act.get("text", "") or ""
                        ):
                            act["duration"] = "live_end"
        return child_ctx

    def after_child(current, context, key, child):
        if key not in ("actions", "options"):
            if "location" in child and "location" not in current and "location" not in context:
                context["location"] = child["location"]
            if "location" not in child and "location" in context:
                child["location"] = context["location"]
        if (
            current.get("action") == "conditional_on_result"
            and key == "primary_effect"
            and eff_root
        ):
            outer_cond = eff_root.get("condition", {})
            if isinstance(outer_cond, dict) and outer_cond.get("card_type"):
                nested_cond = child.get("condition", {})
                if isinstance(nested_cond, dict) and not nested_cond.get("card_type"):
                    nested_cond["card_type"] = outer_cond["card_type"]

    def leave(current, _context):
        _infer_baton_touch(current, current.get("text", "") or "")

        nested = current.get("condition")
        if current.get("type") == "card_count_condition" and current is not nested:
            text = current.get("text", "")
            if "ブレードハートを持たない" in text or "ブレードハートがない" in text:
                if not current.get("card_property"):
                    current["card_property"] = "has_blade_heart"
            if HAS_SCORE_ICON in text and not current.get("card_property"):
                current["card_property"] = "has_score_icon"
            _infer_heart_source(current, text)
            _infer_baton_touch(current, text)

        if current.get("type") == "compound" and "conditions" in current:
            _propagate_compound_locations(
                current["conditions"], _context.get("location")
            )
            for sub in current["conditions"]:
                if isinstance(sub, dict) and isinstance(sub.get("parenthetical"), list):
                    sub.pop("parenthetical", None)

        nested = current.get("condition")
        if (
            current.get("type") == "temporal_condition"
            and isinstance(nested, dict)
            and not nested.get("location")
            and "location" in _context
        ):
            nested["location"] = _context["location"]

        nested = current.get("condition")
        if isinstance(nested, dict) and nested.get("type") == "movement_condition":
            if nested.get("ability_filter") and not nested.get("card_type"):
                nested["card_type"] = "member_card"

        nested = current.get("condition")
        if (
            isinstance(nested, dict)
            and nested.get("type") == "temporal_condition"
            and nested.get("aggregate") == "total"
            and "必要ハート" in (nested.get("text", "") or "")
            and "成功" not in (nested.get("text", "") or "")
            and not nested.get("location")
        ):
            colors = nested.get("heart_colors") or []
            if len(colors) >= 6 or "{{icon_all.png" in (nested.get("text", "") or ""):
                nested["location"] = "live_card_zone"

        if (
            isinstance(eff_root, dict)
            and eff_root.get("action") == "gain_resource"
            and not eff_root.get("target")
            and eff_root.get("resource") == "heart"
        ):
            root_condition = eff_root.get("condition")
            if isinstance(root_condition, dict) and root_condition.get("target"):
                target = root_condition["target"]
                eff_root["target"] = "self" if target == "both" else target

    walk_dict_tree(
        node,
        keys=_PROPAGATE_CHILD_KEYS,
        list_keys=("actions", "options"),
        context={} if ctx is None else ctx,
        enter=enter,
        leave=leave,
        child_context=lambda current, child_ctx, _key, _child: child_ctx,
        after_child=after_child,
    )


def _apply_recursive_fixes(d):
    for current in iter_dict_nodes(d):
        if current.get("type") == "compound" and current.get("conditions"):
            # Whole-tree pass, so it stays narrowed to temporal sub-conditions;
            # the context walk in _propagate_context reaches the rest.
            _propagate_compound_locations(
                current["conditions"], only_type="temporal_condition"
            )

        if current.get("type") == "appearance_condition" and "控え室から" in current.get(
            "text", ""
        ):
            if "appearance_source" not in current:
                current["appearance_source"] = "discard"

        if current.get("type") == "appearance_condition" and "手札以外から" in current.get(
            "text", ""
        ):
            if "appearance_source" not in current:
                current["appearance_source"] = "non_hand"

        if current.get("action") == "move_cards":
            t = current.get("text", "")
            if "これにより控え室に置いた" in t and "より" in t and "コストの低い" in t:
                if "cost_reference" not in current:
                    current["cost_reference"] = "previous_moved_card"
                    current["cost_limit_operator"] = "<"

        if (
            current.get("action") == "modify_score"
            and current.get("per_unit_type") == "member"
            and current.get("heart_colors")
        ):
            t = current.get("text", "")
            if "色につき" in t:
                current["per_unit_type"] = "heart_colors"


# The action each kind of chain step is recognised by. A step that opens one
# of these chains hands its cards to the move that follows: a selection hands
# over the selected cards, a look_at the looked-at ones, a baton touch the
# cards that arrived.
_CHAIN_KIND_BY_ACTION = {
    "select_cards": "select",
    "look_and_select": "select",
    "select": "select",
    "look_at": "look_at",
    "play_baton_touch": "baton_touch",
}

# 「それらを好きな順番でデッキの上に置く」 — a look-at chain that moves ALL of
# them, in any order, rather than a stated number.
_ALL_LOOKED_CARDS_ON_DECK_RE = re.compile(
    r"それら(?:のカード)?を好きな順番でデッキの上に置く[。]?"
)


def _infer_missing_action(sub):
    """Name the action of a chain step that only describes a shape."""
    if sub.get("source") and sub.get("destination"):
        sub["action"] = "move_cards"
    elif sub.get("actions"):
        sub["action"] = "sequential"


def _adopt_looked_at_source(sub):
    """A move straight after a look_at moves the cards that were looked at."""
    if sub.get("source") != "looked_at":
        sub["source"] = "looked_at"
    if _ALL_LOOKED_CARDS_ON_DECK_RE.fullmatch(sub.get("text", "").strip()):
        sub["all"] = True
        sub.pop("count", None)
    if sub.get("destination") == "discard" and sub.get("discard_remaining") is not False:
        sub["discard_remaining"] = False


def _adopt_selected_source(sub):
    """A move straight after a selection moves the selected cards."""
    if sub.get("source") != "selected_cards":
        sub["source"] = "selected_cards"
    if sub.get("count") is not None and "count" not in sub.get("text", ""):
        sub.pop("count", None)


def _adopt_baton_touch_source(sub, eff):
    """A move straight after a baton touch moves the cards that arrived."""
    if sub.get("source") != "those_cards":
        sub["source"] = "those_cards"
    if not sub.get("group_names") and eff.get("group_names"):
        sub["group_names"] = eff["group_names"]


def _fix_sequential_chain(eff):
    """Propagate card_type, infer missing actions, chain select/look_at → move_cards sources."""
    if eff.get("action") != "sequential":
        return
    parent_card_type = eff.get("card_type")
    # Which kind of chain step ran last. A move_cards clears the flag it
    # consumed and leaves the others alone: a select followed by a look_at
    # leaves the select flag set, so a later heart gain can still see it.
    chain = {"select": False, "look_at": False, "baton_touch": False}
    prev_source = None
    for sub in eff.get("actions", []):
        if not isinstance(sub, dict):
            for kind in chain:
                chain[kind] = False
            continue
        if not sub.get("card_type") and parent_card_type:
            sub["card_type"] = parent_card_type
        if not sub.get("action"):
            _infer_missing_action(sub)
        action = sub.get("action")
        opener = _CHAIN_KIND_BY_ACTION.get(action)
        if opener is not None:
            for kind in chain:
                chain[kind] = kind == opener
        elif action == "move_cards" and chain["look_at"]:
            _adopt_looked_at_source(sub)
            chain["look_at"] = False
        elif action == "move_cards" and chain["select"]:
            _adopt_selected_source(sub)
            chain["select"] = False
        elif action == "move_cards" and chain["baton_touch"]:
            _adopt_baton_touch_source(sub, eff)
            chain["baton_touch"] = False
        elif (
            action == "gain_resource"
            and sub.get("resource") == "heart"
            and chain["select"]
        ):
            sub_text = sub.get("text", "")
            if "選んだカードが持つ色" in sub_text or "これにより選んだカード" in sub_text:
                sub["heart_colors_from_selected_card"] = True
            chain["select"] = False
        else:
            for kind in chain:
                chain[kind] = False
        # Track source for empty_area propagation (e.g. "メンバーのいないエリアに登場")
        if sub.get("source"):
            prev_source = sub["source"]
        elif (
            action == "move_cards"
            and sub.get("destination") == "empty_area"
            and prev_source
        ):
            sub["source"] = prev_source


def _fix_both_characters_condition(eff):
    """「2人ともいる場合」 — the NAMED members, not N strangers off the zone.

    The generic 「N人…場合」 rule emits a bare `count >= N` over the location, so
    西木野真姫 (PL!-PR-022-PR) reactivated off three unnamed stage members. The
    names are the ones the preceding clause just named (「「星空 凛」か「小泉花陽」
    がいる場合」); rebuild the gate as an AND over one existence check per name —
    exactly the two the text says are *both* there.
    """
    if eff.get("action") != "sequential":
        return
    named = None
    for sub in eff.get("actions", []):
        if not isinstance(sub, dict):
            continue
        cond = sub.get("condition")
        if not isinstance(cond, dict):
            continue
        chars = cond.get("characters")
        if chars:
            named = list(chars)
            continue
        text = (cond.get("text") or "").strip()
        m = re.fullmatch(r"(\d+)人とも(?:いる|ある)?場合", text)
        if not m or not named:
            continue
        want = int(m.group(1))
        if len(named) < want:
            continue
        cond.clear()
        cond.update(
            {
                "type": "compound",
                "operator": "and",
                "text": text,
                "target": "self",
                "location": "stage",
                "card_type": "member_card",
                "conditions": [
                    {
                        "type": "location_condition",
                        "text": f"自分のステージに「{name}」がいる場合",
                        "characters": [name],
                        "target": "self",
                        "location": "stage",
                        "card_type": "member_card",
                    }
                    for name in named[:want]
                ],
            }
        )


def _fix_condition_enrichment(eff, t):
    """FIX 8/8e/8f: condition card_property, temporal aggregate, need_heart_total."""
    cond = eff.get("condition")
    if isinstance(cond, dict):
        ct = cond.get("text", "") or t
        if cond.get("type") == "card_count_condition":
            if "ブレードハート" in ct:
                cond["card_property"] = "has_blade_heart"
                if "持たない" in ct or "ない" in ct:
                    cond["negation"] = True
            if HAS_SCORE_ICON in ct and not cond.get(
                "card_property"
            ):
                cond["card_property"] = "has_score_icon"
            _infer_heart_source(cond, ct)
            _infer_baton_touch(cond, ct)
        if cond.get("type") == "temporal_condition":
            changed = False
            has_req_heart = "必要ハート" in ct
            has_aggregate_keyword = "含まれ" in ct or "のうち" in ct
            has_total_or_each = "合計" in ct or "それぞれ" in ct
            if has_req_heart and has_aggregate_keyword and has_total_or_each:
                cond["aggregate"] = "total"
                changed = True
            if not cond.get("heart_colors"):
                found = _heart_ids(cond.get("text", "") or ct)
                if found:
                    cond["heart_colors"] = found
                    changed = True
            ct2 = cond.get("text", "") or ct
            if not cond.get("count"):
                cm = re.search(r"(\d+)以上", ct2)
                if cm:
                    cond["count"] = as_int(cm.group(1))
                    changed = True
    if HAS_SCORE_ICON in t:
        # The スコア icon filters any effect that picks or counts cards: a move, a
        # selection, or a per-unit 「〜につき」 count. A per-unit count is the case
        # that reads as a bare location filter without this, and then every card in
        # the zone is counted instead of only the ones carrying the icon.
        counts_cards = eff.get("action") in ("move_cards", "select") or bool(
            eff.get("per_unit")
        )
        if counts_cards and not eff.get("card_property"):
            eff["card_property"] = "has_score_icon"
        cond = eff.get("condition")
        # Only a LEAF condition can take the icon from the sentence as a whole. On a
        # compound the icon belongs to one leg — PL!SP-pb2-004-PP 平安名すみれ stamps
        # `has_score_icon` onto an `or_condition` whose other leg is 「元々のスコアより高い
        # スコアのライブカードがある」 and has no icon at all, and PL!SP-bp5-023-L
        # Shooting Voice!! does the same to an `and` whose first leg is a bare count. Read
        # on the parent it asserts the icon for every leg, which is the opposite of the
        # printed 「AかB」 / 「AかつB」 split. Those three cards are the regression guard.
        if (
            isinstance(cond, dict)
            and not cond.get("card_property")
            and not (
                isinstance(cond.get("conditions"), list) and len(cond["conditions"]) >= 2
            )
        ):
            cond["card_property"] = "has_score_icon"
    if (
        eff.get("per_unit")
        and not eff.get("need_heart_total")
        and not eff.get("dynamic_count")
    ):
        nh = re.search(r"ハートを(\d+)つ以上持つ", t)
        if nh:
            eff["need_heart_total"] = as_int(nh.group(1))
            eff["need_heart_operator"] = ">="
    # P2 fold: formerly the separate finalization pass
    # `_propagate_late_alternative_card_property`. It must run AFTER the
    # enrichment above because `card_property` is only attached here, so a
    # 「代わりに」 alternative can only borrow its main condition's property
    # afterwards (PL!-pb1-004-P 園田海未). Only `card_property` is propagated:
    # it is the one inherited key derived late; re-running the full
    # `_ALT_INHERITED_KEYS` pass would also fill keys deliberately left out
    # when the alternative node was built.
    for node in iter_dict_nodes(eff):
        alt = node.get("alternative_condition")
        main = node.get("condition")
        if not isinstance(alt, dict) or not isinstance(main, dict):
            continue
        prop = main.get("card_property")
        if prop and not alt.get("card_property"):
            alt["card_property"] = prop
    # P2 fold: formerly the corpus pass `_fix_leaked_condition_heart_colors`.
    # Strip heart_colors that leaked from the effect onto a pure-count
    # condition: heart_colors on a condition means "only count cards with
    # this heart color", so if the condition text carries no {{heart_ icon
    # (and no blade-heart icon — a deliberate blade-sourced count filter,
    # e.g. PL!-bp8-022-L / Snow halation ab#1) it is effect metadata, not a
    # count filter. Runs last here so the enrichment above (which may set
    # heart_colors from icons in the text) is already applied.
    cond = eff.get("condition")
    if isinstance(cond, dict) and cond.get("heart_colors"):
        ct = cond.get("text") or ""
        if "{{heart_" not in ct and not re.search(r"\{\{blade_heart0\d\.png\|", ct):
            del cond["heart_colors"]
    # P2 fold: formerly the corpus pass `_fix_collective_heart_color_presence`.
    # 「heart02、heart04、heart05を持つ …カードがそれぞれある場合」 is collective:
    # existence clauses over the named set (one revealed member may carry all
    # three, or three different members one each), marked with
    # `all_heart_colors_present` — NOT `require_all_heart_colors`, which is a
    # per-card filter used by select legs.
    cond = eff.get("condition")
    if isinstance(cond, dict) and cond.get("type") == "location_condition":
        colors = cond.get("heart_colors") or []
        if len(colors) >= 2:
            ct = cond.get("text") or t or ""
            if "それぞれある場合" in ct or "それぞれある" in ct:
                cond["all_heart_colors_present"] = True


def _fix_paid_energy_per_unit(eff):
    """「支払ったEにつき」 is a per-unit payoff over the energy PAID for the cost.

    The per-unit node carried no `per_unit_type`, so the engine's multiplier fell
    back to 1 and the card granted one blade no matter how much energy was paid
    (PL!SP-bp4-022-N: 2 paid → 1 blade, 0 paid → 1 blade). The wire alias only
    maps an explicit 「つ」 to `paid_energy`; this text spells the counter out.
    """
    for node in iter_dict_nodes(eff):
        if not node.get("per_unit") or node.get("per_unit_type"):
            continue
        text = node.get("text") or ""
        if "支払った" in text and ("エネルギー" in text or "icon_energy" in text):
            node["per_unit_type"] = "paid_energy"


def _fix_reveal_per_unit_sentence(eff, t):
    """Referents lost when a per-unit clause splits one sentence.

    PL!-bp3-022-L ユメノトビラ: 「自分のデッキの上から、自分と相手のステージに
    いるメンバー1人につき、1枚公開する。それらの中にあるライブカード1枚につき、
    このカードのスコアを＋１する。その後、これにより公開したカードを控え室に置く。」

    The reveal verb sits in a sub-clause with none of the sentence's context, so
    three referents were dropped (all measured on that card):

      * the reveal defaulted to `source: hand` (nothing revealed - the deck
        source is stated once, at the front of the sentence);
      * the score counted live cards ON STAGE (its own sub-clause says
        「それらの中にある」 = among the revealed cards, not the stage);
      * the cleanup moved `count: 1` from `selected_cards` instead of every
        revealed card (「これにより公開したカード」).

    Each guard is narrow: a reveal is retyped only when the sentence names the
    deck and not the hand, the score only when its own text says それらの中にある,
    and the cleanup only for the literal 「これにより公開したカードを控え室に置く」.
    """
    if not any(n.get("action") == "reveal" for n in iter_dict_nodes(eff)):
        return
    if "デッキの上" in t and "手札" not in t:
        for node in iter_dict_nodes(eff):
            if node.get("action") == "reveal" and node.get("source") == "hand":
                node["source"] = "deck_top"
                # 「自分と相手のステージにいるメンバー1人につき、1枚公開する」:
                # the reveal reads the ACTIVATING player's deck once, while the
                # COUNT spans both stages. `target` is the action's seat, so the
                # count scope rides on `count_target` instead - target both made
                # the engine reveal twice (once per seat) and the following
                # score counted the growing pool.
                if node.get("per_unit"):
                    node["count_target"] = "both"
                    node["target"] = "self"
    for node in iter_dict_nodes(eff):
        action = node.get("action")
        text = node.get("text") or ""
        if action == "modify_score" and node.get("per_unit") and "それらの中にある" in text:
            node["location"] = "revealed_cards"
        elif action == "move_cards" and "これにより公開したカードを控え室に置く" in text:
            node["source"] = "revealed_cards"
            node["all"] = True
            node["dynamic_count"] = {
                "type": "revealed_cards",
                "reference": "previous_reveal",
            }
            node.pop("count", None)
        elif action == "sequential" and node.get("per_unit"):
            # The sentence-level per_unit is scoped to the reveal (and to the
            # 「それら」 count that follows), never to a repetition of the whole
            # block: the reveal child carries it already. Left on the parent,
            # the resolver ran [reveal, score] once PER MEMBER - measured on
            # PL!-bp3-022-L: 3 members -> 3 iterations, 6 cards revealed and the
            # score applied three times instead of one.
            kids = node.get("actions") or []
            if any(
                isinstance(k, dict)
                and k.get("action") == "reveal"
                and k.get("per_unit")
                for k in kids
            ):
                # `target`/`location` on the wrapper make the engine expand the
                # WHOLE block once per seat (measured: reveal ran twice, the
                # second time from the opponent's deck, and the score counted
                # the growing pool). The children carry their own seat data.
                for key in (
                    "per_unit",
                    "per_unit_count",
                    "per_unit_type",
                    "target",
                    "location",
                ):
                    node.pop(key, None)

