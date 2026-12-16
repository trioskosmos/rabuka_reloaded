"""Text-context/heart/link propagators (A9 split, D96).

Leaf module: imports parser_utils / parser_text / parser_vocab /
parser_walk_helpers only; no bind()-injected names are needed. Band
moved verbatim from parser_walk.py (clause separators, group-filter
acceptance, condition-text helpers, group-names-from-context,
text-context field propagation, heart-color extraction,
all/targets propagation, moved/revealed count binding, and
sequential-link propagation). parser_walk re-exports these names so
parser.py / parser_finalize wiring is unchanged.
"""

import re
from typing import List

from parser_utils import (
    HEART_HAS_REF,
    HEART_ICON,
    _ALL_KW_RE,
    check_original_value,
    detect_require_all_hearts,
)
from parser_text import _quoted_group_names, _strip_own_card_effect_cause
from parser_vocab import _count_heart_refs, _heart_ref_ids, _uniform_count
from parser_walk_helpers import _propagation_allowed


# The clause separators that may sit between a condition's text and the part
# of the action text a group can actually filter.
_CLAUSE_SEPARATORS = ("、", "場合、", "とき、", "なら、")


def _accepts_group_filter(d):
    """True when a group_names filter is meaningful on this node.

    Four kinds of node must never be group-filtered:
      - an energy change_state: energy cards are generic
      - a gain_resource that is not per-unit: a leaked group makes the engine
        hand the resource to ALL matching group members, not the one that gained
      - a non-per-unit modify_cost, for the same reason
      - a card_count_condition: the parser already handles pure group-filtered
        counts, and _walk would wrongly add a filter to inclusion-pattern
        counts ("1人を含む")
    """
    if d.get("action") == "change_state" and d.get("card_type") == "energy_card":
        return False
    if d.get("action") in ("gain_resource", "modify_cost") and not d.get("per_unit"):
        return False
    return d.get("type") != "card_count_condition"


def _condition_text(d):
    """The text of this node's attached condition, or ""."""
    cond = d.get("condition")
    return cond.get("text", "") if isinstance(cond, dict) else ""


def _text_after_condition(node_text, cond_text):
    """`node_text` trimmed to the part following the condition clause.

    A group named in the condition but not after the clause boundary belongs
    to the condition, not to the action. With no condition text there is no
    boundary to find, so the text is returned whole.
    """
    if not cond_text:
        return node_text
    for sep in _CLAUSE_SEPARATORS:
        joined = cond_text + sep
        if joined in node_text:
            return node_text.split(joined, 1)[-1]
    return node_text


def _group_names_from_context(d, d_ctx, ctx_text):
    """The group filter this node should inherit from context, or [].

    The group is read from the node's own text first, then the text context,
    then the parent context. A parent-context group reaches the node only when
    the node actually depends on that condition's clause.
    """
    if not (d.get("action") or d.get("type") or d.get("condition") or "text" in d):
        return []
    # Strip the own-card CAUSE phrase first: its 『X』 names the causer, scoped
    # on the trigger as cause_group_names, and must not be read as this node's
    # group filter (PL!-pb2-015 西木野真姫 ab#0).
    own_ctx = _strip_own_card_effect_cause(d_ctx)
    parent_ctx = _strip_own_card_effect_cause(ctx_text)
    groups = _quoted_group_names(own_ctx or "")
    from_parent = not groups and bool(parent_ctx)
    if from_parent:
        groups = _quoted_group_names(parent_ctx or "")
    if not groups or not _accepts_group_filter(d):
        return []
    # The same group may be named several times in one clause.
    groups = list(dict.fromkeys(groups))
    if from_parent:
        # Only a node that names the group itself, or that compares names
        # (sub-conditions with `distinct`, which need the group to know which
        # cards to compare), may take a parent's group. Pushing it anywhere
        # else would make e.g. "『みらくらぱーく！』" or a condition-only
        # "『Liella!』のメンバーからバトンタッチ" filter the action itself.
        named_own = any(group in (own_ctx or "") for group in groups)
        return groups if named_own or d.get("distinct") else []
    # The group may belong to the condition alone ("『スリーズブーケ』のメンバーが
    # いる場合"), so it filters the action only when the action draws on the
    # condition's cards or names the group after the clause boundary.
    node_text = _text_after_condition(d.get("text") or "", _condition_text(d))
    if d.get("source") == "those_cards" or any(g in node_text for g in groups):
        return groups
    return []


def _walk_propagate_text_context_fields(d, d_ctx, ctx_text):
    # Propagate exclude_self from text context to sub-actions.
    # "このメンバー以外" = "other than this member" → always exclude the activating card.
    # per_unit gain_resource/heart effects should receive exclude_self
    # (e.g. "ほかのメンバー1人につき" needs self excluded from the count).
    # Non-per_unit self-buffs (plain "gain_resource" without "per_unit")
    # are excluded since target="self" + exclude_self is contradictory,
    # UNLESS the text explicitly says "このメンバー以外".
    if (
        "exclude_self" not in d
        and "exclude_by_name_source" not in d
        and d_ctx
        and ("このメンバー以外" in d_ctx or "ほかの" in d_ctx or "他の" in d_ctx)
    ):
        is_per_unit = d.get("per_unit", False)
        is_self_buff = d.get("action") in (
            "set_heart_type",
            "heart_selection",
            "modify_score",
            "change_state",
        ) or (d.get("action") in ("gain_resource",) and not is_per_unit)
        if (
            "このメンバー以外" in d_ctx
            or d.get("action") == "position_change"
            or d.get("target") != "self"
        ) and not is_self_buff:
            d["exclude_self"] = True

    # Propagate distinct from text context — use string form for serde compat
    if (
        "distinct" not in d
        and d_ctx
        and ("名前の異なる" in d_ctx or "異なる名前" in d_ctx)
    ):
        d["distinct"] = "card_name"

    # Propagate original_value from text context (元々持つ for blade/heart comparisons)
    if "original_value" not in d and d_ctx and check_original_value(d_ctx):
        d["original_value"] = True

    # Propagate group_names from text context (including parent context) to any dict node
    if "group_names" not in d:
        inherited = _group_names_from_context(d, d_ctx, ctx_text)
        if inherited:
            d["group_names"] = inherited

    # Propagate shuffle from text context
    if "shuffle" not in d and d_ctx and "シャッフル" in d_ctx:
        d["shuffle"] = True


def _normalize_heart_ids(text: str) -> List[str]:
    """Deduplicated, zero-padded heart color ids from bare 'heart_N' mentions."""
    return _heart_ref_ids(text, unique=True)


def _walk_extract_heart_colors(d, d_text, ctx_text):
    # Extract heart_colors from action text for gain_resource / modify_required_hearts
    if "heart_colors" not in d and d.get("action") in (
        "gain_resource",
        "modify_required_hearts",
        "move_cards",
    ):
        # gain_resource uses the heart color selected by a
        # preceding select action (stored in conditional_choice) —
        # never inherit heart_colors from parent context.
        if d.get("action") == "gain_resource":
            search_text = d_text or ""
        else:
            # Check own text first, then parent context
            search_text = d_text or ""
            # Actions with explicit heart_color (e.g. from character_effects)
            # should not inherit aggregate heart_colors from parent context.
            # Heart color is only inherited from context when the schema allows
            # it for this action type (never for blanket/all moves or gains).
            if not re.search(HEART_HAS_REF, search_text) and ctx_text:
                if not d.get("heart_color"):
                    if _propagation_allowed("heart_colors", d, {"text": ctx_text}):
                        search_text = ctx_text
        hc = _normalize_heart_ids(search_text)
        if not hc and "heart_00" in search_text:
            hc = ["heart00"]
        if hc:
            d["heart_colors"] = hc
    # For modify_required_hearts, set value = per-color count (not total).
    # The icon sequence {heart02×3, heart03×3, ...} means 3 per color, not 12 total.
    if d.get("action") == "modify_required_hearts" and "value" not in d:
        if d.get("per_unit_heart_colors"):
            # Per-unit shapes (「heart04 1つにつき…heart04を1減らす」):
            # the decrement per unit is the numeral before 減らす/増やす
            # (default 1), NOT the icon count — the unit clause repeats
            # the same icon, so counting icons double-counts it
            # (PL!S-pb2-041-L read −10 for 5 hearts).
            m = re.search(r"(\d+)(?:つ)?(?:減らす|増やす)", d_text or "")
            d["value"] = int(m.group(1)) if m else 1
        else:
            search_val = d_text or ""
            if not re.search(HEART_HAS_REF, search_val) and ctx_text:
                search_val = ctx_text
            target_colors = d.get("heart_colors", [])
            color_counts = _count_heart_refs(search_val, target_colors or None)
            per_color = _uniform_count(color_counts)
            if per_color is not None:
                d["value"] = per_color

    # Detect possession pattern (を持つ) in gain_resource heart effects:
    # when the text says "member POSSESSING heartXX", the heart_colors
    # should act as a TARGET FILTER, not just the resource to grant.
    # Only set the filter when a heart icon appears BEFORE "を持つ"
    # (e.g. "{{heart_01.png|heart01}}を持つ"), not when the heart is
    # the thing being gained after "を持つ" (e.g. "グループ名を持つ...heart01を得る").
    if (
        d.get("action") == "gain_resource"
        and d.get("resource") in ("heart", "ハート")
        and d.get("heart_colors")
    ):
        d_text_local = d.get("text", "") or ""
        possess_pos = d_text_local.find("を持つ")
        if possess_pos >= 0:
            before = d_text_local[:possess_pos]
            if re.search(HEART_ICON, before):
                d["filter_targets_by_heart_colors"] = True

    # Extract heart_colors from the node's own text for look_and_select select_actions.
    # Uses d.get("text") instead of ctx_text to avoid inheriting heart colors
    # from unrelated parts of the parent effect (e.g. a followup condition like
    # "30以上の場合、さらにこのカードの必要ハートを{{heart_00.png|heart0}}減らす").
    node_text = d.get("text") or ""
    if "heart_colors" not in d and d.get("action") == "select_cards" and node_text:
        hc = _normalize_heart_ids(node_text)
        if hc:
            d["heart_colors"] = hc
            if detect_require_all_hearts(node_text):
                d["require_all_heart_colors"] = True


def _walk_propagate_all_and_targets(d, d_ctx):
    # Propagate all from text context (must match _fill_defaults patterns)
    if (
        "all" not in d
        and d_ctx
        and _ALL_KW_RE.search(d_ctx)
    ):
        d["all"] = True

    # Propagate multiple_targets from parent text to sub-actions
    if d_ctx and "それぞれ" in d_ctx:
        for sub_key in ("actions", "options"):
            if sub_key in d:
                for sub in d.get(sub_key, []):
                    if "multiple_targets" not in sub:
                        if (
                            "それぞれ" in sub.get("text", "")
                            or sub.get("target") == "both"
                        ):
                            sub["multiple_targets"] = True


def _bind_condition_to_moved_count(cond, prev_count):
    """Point a 「すべて/全部」 condition at the cards the previous step moved.

    「すべて」 means ALL of them, so the comparison becomes exact: count = how
    many moved, operator "=", source "preceding_moved". A card-count condition
    that already carries a real number or a non-default operator is left alone —
    the clause is then about something other than the moved set. A group
    condition has no count of its own, so it converts into one.
    """
    if cond.get("type") == "card_count_condition":
        if cond.get("count", 1) != 1 or cond.get("operator", ">=") != ">=":
            return
    elif cond.get("type") == "group_condition":
        cond["type"] = "card_count_condition"
    else:
        return
    cond["count"] = prev_count
    cond["operator"] = "="
    cond["source"] = "preceding_moved"


def _bind_condition_to_revealed_count(cond, prev_count):
    """Point a 「すべて」 condition at the cards the previous step REVEALED.

    「デッキの上から4枚公開する。それらがすべて…」 has no move: the antecedent is
    the reveal pool, not `preceding_moved`. The generic extractor gives the
    condition its default count of 1, which can never equal the four revealed
    cards, so PL!-pb2-013's whole payoff was unconditionally skip-gated.
    """
    if cond.get("type") not in ("card_count_condition", "group_condition"):
        return
    if cond.get("count", 1) not in (1, prev_count):
        return
    if cond.get("operator", "") not in (">=", "=", ""):
        return
    cond["type"] = "card_count_condition"
    cond["count"] = prev_count
    cond["operator"] = "="
    cond["location"] = "revealed_cards"
    cond.pop("source", None)


def _walk_propagate_sequential_links(d):
    """Link a sequential's conditions to the step before them.

    Two phrasings, two different conditions:
      「すべて」/「全部」  "if ALL moved cards match" → exact count over the moved
                          set, so a group condition converts into a count one
      「それらの中に」/「これにより」  "if any among moved cards match" → source
                          only, keeping the count the condition already had

    Plus a trailing rule: a bare 「2枚ある場合」 with no filter of its own
    inherits the fields of the preceding_moved condition, because it is talking
    about the same cards.
    """
    if d.get("action") == "sequential" and "actions" in d:
        acts = d["actions"]
        prev_cost_limit = None
        prev_cost_op = None
        prev_count = None
        prev_count_kind = None
        prev_pm_cond = None
        reveal_context = False
        last_gate_text = None
        for act in acts:
            clause = act.get("text") or ""
            # 「公開したカードの中から…／残りを…」 refers to the reveal pool,
            # not to whatever zone the destination happens to suggest.
            if act.get("action") == "reveal":
                reveal_context = True
            elif reveal_context and act.get("action") == "move_cards":
                if "公開したカードの中から" in clause or clause.startswith("残り"):
                    act["source"] = "revealed_cards"
            # Propagate cost_limit from select to subsequent reveal
            if act.get("action") == "select":
                prev_cost_limit = act.get("cost_limit")
                prev_cost_op = act.get("cost_limit_operator")
            elif act.get("action") == "reveal" and prev_cost_limit is not None:
                if "cost_limit" not in act:
                    act["cost_limit"] = prev_cost_limit
                if "cost_limit_operator" not in act and prev_cost_op is not None:
                    act["cost_limit_operator"] = prev_cost_op
            cond = act.get("condition", {})
            cond_text = cond.get("text", "")
            # 「場合、Aし、残りをBに置く」: the trailing sweep is inside the
            # branch that ALREADY passed its gate. Re-evaluating that gate
            # after the take shrank the pool makes it false (4 -> 3) and the
            # remainder never moves.
            if clause.startswith("残り") and cond_text and cond_text == last_gate_text:
                act.pop("condition", None)
                cond = {}
                cond_text = ""
            if (
                "すべて" in cond_text or "全部" in cond_text
            ) and prev_count is not None:
                if prev_count_kind == "reveal":
                    _bind_condition_to_revealed_count(cond, prev_count)
                else:
                    _bind_condition_to_moved_count(cond, prev_count)
            if (
                "それらの中に" in cond_text or "これにより" in cond_text
            ) and prev_count is not None:
                if cond.get("type") in (
                    "card_count_condition",
                    "location_condition",
                    "group_condition",
                ) and cond.get("source") in (None, "card", "discard"):
                    cond["type"] = "card_count_condition"
                    cond["source"] = "preceding_moved"
                    cond.pop("location", None)
                elif (
                    cond.get("type") == "comparison_condition"
                    and cond.get("card_property")
                ):
                    # 「それらの中にコスト9以上のブレードハートを持たない
                    # 『虹ヶ咲』のメンバーカードがある場合」 (PL!N-bp8-030-L) is an
                    # EXISTENCE test over the cards the preceding step moved, not
                    # a numeric comparison: 「ある場合」 = "at least one such card".
                    # It was parsed as a `comparison_condition`, which the engine
                    # evaluates with `evaluate_cost_total` — that reads a zone
                    # total and never looks at `card_property` or `negation` at
                    # all, so both filters were silently dropped and the zone was
                    # whatever the default resolved to. Convert to the count form
                    # the sibling clauses already use; the printed cost bound
                    # survives as `cost_limit` (already present).
                    cond["type"] = "card_count_condition"
                    cond["source"] = "preceding_moved"
                    cond["count"] = 1
                    cond["operator"] = ">="
                    cond.pop("location", None)
                    cond.pop("comparison_type", None)
                    cond.pop("cost_total", None)
                    # 「…を持たない」 is a property negation (∃¬prop), not the
                    # clause negation (¬∃prop) that `negation: true` encodes.
                    if (
                        cond.get("card_property") == "has_blade_heart"
                        and cond.get("negation")
                    ):
                        cond["card_property"] = "no_blade_heart"
                        cond.pop("negation", None)
            # Track the last preceding_moved condition so bare follow-up count
            # conditions ("2枚ある場合") can inherit its filter fields.
            if cond.get("source") == "preceding_moved":
                prev_pm_cond = cond
            elif (
                prev_pm_cond is not None
                and cond.get("type") == "card_count_condition"
                and cond.get("source") is None
                and "location" not in cond
                and "card_type" not in cond
                and re.search(r"^\d+枚ある場合$", cond_text.strip())
            ):
                # Bare count escalation — inherit the preceding_moved filter
                cond["source"] = "preceding_moved"
                for _key in ("card_type", "negation", "card_property"):
                    if _key in prev_pm_cond and _key not in cond:
                        cond[_key] = prev_pm_cond[_key]
            # Update the "preceding" set AFTER this step's condition has been
            # bound: a step's 「すべて」 refers to what came BEFORE it, not to
            # the move the step itself is about to perform.
            if act.get("action") == "move_cards" and act.get("count"):
                prev_count = act["count"]
                prev_count_kind = "move"
            elif act.get("action") == "reveal" and act.get("count"):
                prev_count = act["count"]
                prev_count_kind = "reveal"
            # Also look inside a nested sequential (e.g. draw+discard grouped together)
            elif act.get("action") == "sequential" and "actions" in act:
                for _sub in act["actions"]:
                    if _sub.get("action") == "move_cards" and _sub.get("count"):
                        prev_count = _sub["count"]
                        prev_count_kind = "move"
            if cond_text:
                last_gate_text = cond_text
