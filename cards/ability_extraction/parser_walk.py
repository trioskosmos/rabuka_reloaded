"""Post-processing walkers/normalizers for ability_extraction (P3, D56).

Leaf module: imports parser_utils / parser_text / parser_defaults /
parser_vocab / parser_fields only. Moved line-identical from parser.py:
the clause-text helpers (_condition_clause_prefixes/_own_clause_text/
_is_anaphoric_clause) and the "POST-PROCESSING NORMALIZERS & CHAINING"
band (_walk* propagators, split/restore/collapse normalizers).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    HEART_HAS_REF,
    HEART_ICON,
    _ALL_KW_RE,
    _UNSET,
    as_int,
    as_int_mixed,
    check_original_value,
    detect_require_all_hearts,
    extract_target,
    iter_dict_nodes,
    make_sequential,
    normalize_fullwidth_digits,
    transform_child_lists,
    walk_dict_tree,
)
from parser_text import (
    _quoted_group_names,
    _strip_own_card_effect_cause,
    detect_duration_code,
    normalize,
)
from parser_defaults import (
    _TYPED_COUNT_RE,
    _fill_defaults,
    _fill_gain_resource,
    _match_card_property,
)
from parser_vocab import _count_heart_refs, _heart_ref_ids, _uniform_count
from parser_fields import (
    detect_bracket_positions,
    detect_icon_positions,
    detect_positions,
)

def _condition_clause_prefixes(condition) -> list:
    """The text of every *gating* condition clause, in tree order.

    A condition carrying `trigger_event` is the ability's own trigger rather
    than a gate. Its clause is part of the printed sentence the effect rules
    read, and dropping it cost bp7-022 its `state_change` trigger — the rule
    `_try_discard_hand_reactivate_optional` needs the trigger text to recognise
    its own shape.
    """
    prefixes = []

    def collect(c):
        if not isinstance(c, dict):
            return
        if c.get("trigger_event"):
            return
        t = c.get("text")
        if isinstance(t, str) and t:
            prefixes.append(t)
        for sub in c.get("conditions", []) or []:
            collect(sub)

    collect(condition)
    return prefixes


def _own_clause_text(node):
    """`node["text"]` with a leading gating-condition clause removed.

    An effect node's "text" is its whole printed clause, condition prefix
    included, and the text-driven rules inside `_normalize_parsed_effect` rely
    on that: trimming it to stop an enrichment pass from reading the condition
    silently cost ~280 abilities their `distinct`, `baton_touch_trigger`,
    `exclude_self` and `group_reference` fields.

    Only the enrichment passes need the narrower view. PL!-pb2-042-L PSYCHIC
    FIRE is the case in point — its effect is 「相手のステージにいる…ハートが4つ
    以下のメンバー1人をウェイトにする」 and states no position and no names, but
    the condition prefix names the センターエリア and 「矢澤にこ」と「西木野真姫」と
    「絢瀬絵里」, so reading the full text pinned all of that onto the action.
    Reading only the node's own clause is the fix, and it changes nothing else.
    """
    text = node.get("text")
    if not isinstance(text, str) or not text:
        return text
    for prefix in _condition_clause_prefixes(node.get("condition")):
        if text.startswith(prefix):
            return text[len(prefix):].lstrip("、。 、")
    return text


# An effect whose own clause names its subject with a pronoun is talking about the
# very set the condition just described, area included, so it keeps the
# condition's positional context.
#
#   「自分のステージの左サイドエリアにいる『Liella!』のメンバーがheart02を3つ以上
#     持つ場合、**そのメンバーは**、ライブ終了時まで、ブレードを得る」
#     (PL!SP-bp4-024-L) — the blade goes to those left-side members and no others,
#     so the effect must carry `position: left_side` even though its own clause
#     names no area.
#
# This is the opposite of PL!-pb2-042-L, where the effect names a fresh subject
# (「相手のステージにいる…メンバー1人をウェイトにする」) and must NOT inherit. So the
# test is not "did the condition mention an area" but "whose members is this
# clause about".
_ANAPHORIC_SUBJECT_MARKERS = ("その", "それら", " thereof")


def _is_anaphoric_clause(text) -> bool:
    """Does this clause's subject refer back to the condition's set?"""
    if not isinstance(text, str) or not text:
        return False
    return any(marker in text for marker in _ANAPHORIC_SUBJECT_MARKERS)



# ======================================================================
# POST-PROCESSING NORMALIZERS & CHAINING
# ======================================================================


def _has_position_keywords(text):
    positions = detect_positions(text)
    if not positions and "center" in text.lower():
        return "center"
    return ",".join(positions) if positions else None




# ─────────────────────────────────────────────────────────────────────────
# Field-propagation schema (single source of truth)
# ─────────────────────────────────────────────────────────────────────────
# The walkers below copy fields from parent context onto nested sub-actions
# without knowing each action's semantics. That is fine for generic fields
# (target, position, duration) but several fields are type-specific and must
# only ever land on an action whose own text says so — otherwise they silently
# change what the action targets (e.g. heart_colors on a move filters to one
# color; card_type/group_names on gain_resource redirects to group members).
#
# _CONTEXT_FIELDS        : the generic fields we propagate from parent context.
# _BLOCKED_FOR_ACTION    : action -> fields NEVER copied from context.
# _OWN_TEXT_REQUIRED     : (action, field) -> the sub-action must mention the
#                          field's subject in its own text, or the field is
#                          dropped (parent-context inheritance would be wrong).
#                          A callable value gets (sub, field_value) and returns
#                          whether to allow propagation.
# These tables are consulted by _clean_action_list AND _walk_extract_heart_colors
# so a single edit fixes every propagation path (no more ad-hoc scattered guards).
_CONTEXT_FIELDS = (
    "exclude_self",
    "exclude_by_name_source",
    "all",
    "target",
    "position",
    "activation_position",
    "source_position",
    "exclude_position",
    "group_names",
    "exclude_group_names",
    "heart_colors",
    "shuffle",
    "optional",
    "duration",
    "count",
)

_BLOCKED_FOR_ACTION = {
    # A gain's heart color is chosen by a preceding select; never inherit it.
    # card_type also never propagates onto a gain (only when text targets it).
    "gain_resource": {"heart_colors", "card_type"},
    # Heart color on a move means "move cards OF this color"; never from context.
    "move_cards": {"heart_colors"},
}


def _propagation_allowed(f, sub, parent_effect):
    """Return True if parent field `f` may be copied onto sub-action `sub`."""
    sub_action = sub.get("action")
    # exclude_self never lands on self-targeting / resource-grant actions.
    if f == "exclude_self" and (
        sub.get("target") == "self"
        or sub_action in ("gain_resource", "set_heart_type", "heart_selection", "modify_score")
    ):
        return False
    if f == "group_names" and sub_action == "change_state":
        if sub.get("card_type") == "energy_card":
            return False
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "group_names" and sub_action in (
        "draw_card",
        "move_cards",
        "modify_score",
        "sequential",
    ):
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "group_names" and sub_action == "gain_resource":
        return False
    # group_names on specify_heart_color / reveal: no group filtering.
    if f == "group_names" and sub_action in ("specify_heart_color", "reveal"):
        return False
    # group_names on modify_cost only for per-unit (needs the count filter).
    if (
        f == "group_names"
        and sub_action == "modify_cost"
        and not sub.get("per_unit")
    ):
        return False
    # group_names / heart_colors on move_cards only if the move's own text
    # mentions the subject (parent-context inheritance would mis-target the move).
    if f == "group_names" and sub_action == "move_cards":
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "heart_colors" and sub_action == "move_cards":
        sub_text = sub.get("text", "")
        return "heart" in sub_text or "ハート" in sub_text or "色" in sub_text
    if f in _BLOCKED_FOR_ACTION.get(sub_action, set()):
        return False
    return True


def _clean_action_list(actions, parent_effect=None, parent_text=""):
    if not actions:
        return actions
    # Remove do_nothing actions
    cleaned = []
    for a in actions:
        if a.get("action") == "do_nothing":
            continue
        cleaned.append(a)
    if not cleaned:
        return actions[-1:] if actions else []
    # Propagate fields from parent to each sub-action (schema-driven).
    if parent_effect:
        for f in _CONTEXT_FIELDS:
            if f in parent_effect:
                for sub in cleaned:
                    if f not in sub and _propagation_allowed(f, sub, parent_effect):
                        sub[f] = parent_effect[f]
        # Propagate card_type from parent to sub-actions that don't have it
        pt = parent_effect.get("card_type")
        if pt:
            for sub in cleaned:
                if "card_type" not in sub and _propagation_allowed("card_type", sub, parent_effect):
                    sub["card_type"] = pt
        # Propagate cost_limit from parent to sub-actions
        cl = parent_effect.get("cost_limit")
        if cl:
            for sub in cleaned:
                if "cost_limit" not in sub:
                    sub["cost_limit"] = cl
        # Also propagate cost_limit_operator
        clo = parent_effect.get("cost_limit_operator")
        if clo and cl:
            for sub in cleaned:
                if "cost_limit_operator" not in sub:
                    sub["cost_limit_operator"] = clo
    return cleaned


def _walk_ensure_text(d, ctx_text, full_text):
    # Ensure every condition/effect dict has a text field
    if "text" not in d and ("type" in d or "action" in d):
        if ctx_text:
            d["text"] = ctx_text
        elif full_text:
            d["text"] = full_text


def _walk_propagate_activation_position(d, original_text, full_text):
    # Check activation position if not set — first from parenthetical notes,
    # then from position icons ({{center.png}}, {{leftside.png}}, {{rightside.png}})
    # in the original text (e.g. {{leftside.png|左サイド}} after a trigger).
    if "activation_position" not in d:
        parenthetical = d.get("parenthetical", [])
        for note in (
            parenthetical if isinstance(parenthetical, list) else [parenthetical]
        ):
            if "起動できる" in note or "発動する" in note:
                pos = _has_position_keywords(note)
                if pos:
                    d["activation_position"] = pos
                    break

    if "activation_position" not in d:
        raw = original_text or full_text
        positions = detect_icon_positions(raw)
        if positions:
            d["activation_position"] = ",".join(positions)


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


# Condition kinds that carry a count and therefore need an operator.
_COUNTED_CONDITION_TYPES = ("comparison_condition", "card_count_condition", "location_condition")

# 「高い/多い/大きい」 and 「低い/少ない/小さい」 — a comparison that is not
# written with a numeric 以上/以下.
_GREATER_WORDS = ("高い", "多い", "大きい")
_LESSER_WORDS = ("低い", "少ない", "小さい")


def _infer_comparison_operator(d, text):
    """Fill the comparison operator a count condition leaves unstated.

    「以下」 is tested before 「以上」 so a compound like 「1枚以上公開…2枚以下の
    場合」 picks ≤2 (the real condition) rather than ≥1 (the trigger clause).
    """
    if d.get("count") is None or d.get("comparison_target"):
        return
    # Always override a pre-set operator for an explicit 以上/以下.
    if "以下" in text:
        d["operator"] = "<="
    elif "以上" in text:
        d["operator"] = ">="
    elif "operator" not in d:
        d["operator"] = "="


def _infer_unbounded_comparison_operator(d, text):
    """Fill the operator for a comparison that names no count at all."""
    if "operator" in d:
        return
    if d.get("values"):
        d["operator"] = "in"
    elif d.get("comparison_target"):
        if any(word in text for word in _GREATER_WORDS):
            d["operator"] = ">"
        elif any(word in text for word in _LESSER_WORDS):
            d["operator"] = "<"


def _walk_set_defaults(d, d_text, ct):
    # Default target to "self" for location_conditions if missing
    if d.get("type") == "location_condition" and "target" not in d:
        d["target"] = "self"

    if ct in _COUNTED_CONDITION_TYPES:
        text = d.get("text", "")
        # A cost_limit already states the number, so the count must not
        # override it with the text's own 以上/以下.
        if not (ct == "card_count_condition" and "cost_limit" in d):
            _infer_comparison_operator(d, text)
        _infer_unbounded_comparison_operator(d, text)

    # Infer count from cost_limit for comparison_conditions (non-cost comparisons)
    if (
        ct == "comparison_condition"
        and "count" not in d
        and d.get("cost_limit") is not None
        and d.get("comparison_type") != "cost"
    ):
        d["count"] = d["cost_limit"]

    # Default per_unit_count to 1 when missing
    if d.get("per_unit") and "per_unit_count" not in d:
        d["per_unit_count"] = 1


def _walk_propagate_position(d, d_ctx, d_text):
    # Propagate position from text context (for condition+action splits)
    # Don't set position if source_position or exclude_position already set,
    # or if positions_characters already encodes per-position mappings.
    # Also don't set position when multiple positions are detected (comma-separated):
    # "left_side,right_side" belongs in activation_position, not position.
    # The position field is a cross-comparison filter expecting a single value.
    #
    # If the merged condition ALREADY carries the positional qualifier
    # (e.g. each_time resolution watchers: 「センターエリアにいる…能力が
    # 解決したとき、そのメンバーをポジションチェンジする」), the qualifier
    # describes the TRIGGER context — duplicating it onto the action body
    # would make position_change read it as a source/destination.
    cond = d.get("condition")
    if (
        d.get("trigger_type") == "each_time"
        and isinstance(cond, dict)
        and cond.get("position")
    ):
        return
    if (
        "position" not in d
        and "source_position" not in d
        and "exclude_position" not in d
        and "positions_characters" not in d
        and d_ctx
    ):
        # A bracketed marker 「[センター]」/「[左サイド]」/「[右サイド]」 is a
        # RESTRICTION on where the activating member must stand. It belongs in
        # `activation_position` (the engine's gate, condition/mod.rs), NOT in
        # `position`, whose single-value form is a "count cards AT this area"
        # filter and is inert without position_compare. The keyword scan below
        # matches センター anywhere, so without this branch the restriction was
        # stamped into `position` and silently dropped — PL!S-cl1-004-CL fired
        # off-centre.
        bracket_pos = detect_bracket_positions(d_ctx)
        if bracket_pos:
            if "activation_position" not in d:
                d["activation_position"] = ",".join(bracket_pos)
        else:
            pos = _has_position_keywords(d_ctx)
            if pos and "," not in pos:
                d["position"] = pos
            elif pos:
                # Multi-position: set activation_position instead
                if "activation_position" not in d:
                    d["activation_position"] = pos

    # Strip {{center.png|センター}} etc from text when extracted as position
    if d.get("position") and d_text:
        d["text"] = re.sub(
            r"\{\{.+?\.png\|(?:センター|左サイド|右サイド)\}\}", "", d_text
        ).strip()

    # Mark original_value flag for 元々持つ patterns
    if "original_value" not in d and d_text and check_original_value(d_text):
        d["original_value"] = True

    # Operator ownership for original-value conditions: the operator is
    # consumed per-card (current vs original hearts/blade). 「元々…より多い」
    # is a STRICT comparison; ">=" here would make every unboosted member
    # qualify. The outer member-count threshold stays >= engine-side.
    if (
        d.get("original_value")
        and "blade_limit" not in d
        and d.get("operator") == ">="
        and d_text
        and ("より多い" in d_text or "より多く" in d_text)
    ):
        d["operator"] = ">"


def _walk_propagate_flags(d, d_ctx):
    # Mark group_reference for non-bracket group name patterns (safe string field)
    if "group_reference" not in d and d_ctx:
        if "同じグループ名" in d_ctx:
            d["group_reference"] = "same_group_name"
        elif (
            "グループ名が異なる" in d_ctx
            or "グループ名がそれぞれ異なる" in d_ctx
            or "異なるグループ名" in d_ctx
        ):
            d["group_reference"] = "different_group_names"

    # Set same_unit_name for cost text containing '同じユニット名'
    if "same_unit_name" not in d and "同じユニット名" in (d.get("text", "") or ""):
        d["same_unit_name"] = True

    # Propagate same_name from text context — "と同じ名前" / "同じ名前"
    if (
        "same_name" not in d
        and d_ctx
        and ("相同的名前" in d_ctx or ("同じ名前" in d_ctx and "持つ" in d_ctx))
    ):
        d["same_name"] = True
    if "same_name" not in d and "相同的名前" in (d.get("text", "") or ""):
        d["same_name"] = True





def _fix_unqualified_group_card_move(d):
    if d.get("action") != "move_cards":
        return
    if d.get("group_reference") != "different_group_names":
        return
    if d.get("source") != "discard" or d.get("destination") != "hand":
        return
    text = d.get("text") or ""
    if not re.search(r"カード\d+枚", text):
        return
    if _TYPED_COUNT_RE.search(text):
        return
    d["card_type"] = "card"
    d["all"] = False
    d["count"] = 1


def _walk_cleanup_text(d, d_text):
    # Strip leading comma from text artifacts (e.g. "、{{icon_energy.png|E}}支払ってもよい")
    if d_text and (d_text.startswith("、") or d_text.startswith("，")):
        d["text"] = d_text.lstrip("、，").strip()


_WALK_CHILD_KEYS = (
    "actions",
    "options",
    "conditions",
    "condition",
    "primary_effect",
    "alternative_effect",
    "select_action",
    "look_action",
    "opponent_action",
    "followup_action",
    "optional_action",
    "conditional_action",
)


def _walk(d, full_text, original_text, ctx_text=None):
    if not isinstance(d, dict):
        return d

    def enter(node, parent_text):
        d_ctx = node.get("text") or parent_text or full_text
        d_text = node.get("text") or ""
        # Position is read off the node's own clause, not the whole sentence:
        # an effect's `text` carries its gating condition's prefix, and that
        # prefix's 「センターエリア」 describes where the CONDITION looks, not
        # where the action may act. PL!-pb2-042-L PSYCHIC FIRE's effect states
        # no area at all, but 「自分のセンターエリアにコスト11以上の『BiBi』の
        # メンバーがいる場合」 in front of it stamped `position: center` onto the
        # wait, restricting it to centre-area members (parser defect D4).
        #
        # An anaphoric clause is the exception: 「… 경우、**そのメンバーは**、〜を
        # 得る」 is about the condition's own set, so it keeps the full context.
        own_ctx = _own_clause_text(node) or d_ctx
        if _is_anaphoric_clause(own_ctx) and _condition_clause_prefixes(
            node.get("condition")
        ):
            own_ctx = d_ctx
        ct = node.get("condition_type") or node.get("type")
        _walk_ensure_text(node, parent_text, full_text)
        _walk_propagate_activation_position(node, original_text, full_text)
        _walk_propagate_text_context_fields(node, d_ctx, parent_text)
        _walk_extract_heart_colors(node, d_text, parent_text)
        _walk_propagate_all_and_targets(node, d_ctx)
        _walk_propagate_sequential_links(node)
        _walk_set_defaults(node, d_text, ct)
        _walk_propagate_position(node, own_ctx, d_text)
        _walk_propagate_flags(node, d_ctx)
        _fix_unqualified_group_card_move(node)
        _walk_cleanup_text(node, d_text)
        if isinstance(node.get("actions"), list):
            node["actions"] = _clean_action_list(node["actions"], node, d_ctx)
        return d_ctx

    def leave(node, _parent_text):
        if node.get("action") == "sequential" and not node.get("actions"):
            node.pop("action", None)

    walk_dict_tree(
        d,
        keys=_WALK_CHILD_KEYS,
        context=ctx_text,
        enter=enter,
        leave=leave,
        child_context=lambda node, node_context, _key, _child: node_context,
    )
    return d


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


def _fold_reveal_remainder_sweep(effect):
    """Q300 — 「公開した残りのカードを控え室に置く」 after a revealed-card pick.

    The generic builder emits a trailing `move_cards {source: revealed_cards,
    destination: discard, count: 0, all: true}` leg. By the time that leg
    resolves, the select has already consumed the reveal buffer, so it sweeps
    nothing and the four unselected cards stay on top of the deck. The wire
    already has `discard_remaining` on the select for exactly this clause; use
    it and drop the dead trailing leg instead of inventing a new action.
    """
    for node in iter_dict_nodes(effect):
        if node.get("action") != "sequential":
            continue
        acts = node.get("actions")
        if not isinstance(acts, list) or len(acts) < 2:
            continue
        tail = acts[-1]
        if not (
            isinstance(tail, dict)
            and tail.get("action") == "move_cards"
            and tail.get("source") == "revealed_cards"
            and tail.get("destination") == "discard"
            and tail.get("all") is True
            and tail.get("count") == 0
        ):
            continue
        # The pick can sit inside a conditional_on_result followup, so search
        # the whole subtree, not only adjacent siblings.
        def find_pick(n):
            if isinstance(n, dict):
                if (
                    n.get("action") == "select_cards"
                    and n.get("source") == "revealed_cards"
                    and "残りのカードを控え室に置く" in (n.get("text") or "")
                ):
                    return n
                for v in n.values():
                    found = find_pick(v)
                    if found is not None:
                        return found
            elif isinstance(n, list):
                for v in n:
                    found = find_pick(v)
                    if found is not None:
                        return found
            return None
        pick = find_pick(acts[:-1])
        if pick is not None:
            pick["discard_remaining"] = True
            acts.pop()
            return


