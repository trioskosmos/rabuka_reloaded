"""Walk driver + defaults/position/flags band (A9 split, D97).

Leaf module: imports parser_utils / parser_defaults / parser_fields /
parser_walk_helpers / parser_walk_propagators only; no bind()-injected
names are needed. Band moved verbatim from parser_walk.py (counted-
condition types + comparison-word tables, comparison-operator
inference, set-defaults, position/flags propagation, unqualified
group-move fix, text cleanup, walk child keys, and the `_walk`
driver). parser_walk re-exports these names so parser.py wiring is
unchanged. This was the last body band in parser_walk; that file is
now header + re-exports only.
"""

import re

from parser_utils import check_original_value, walk_dict_tree
from parser_defaults import _TYPED_COUNT_RE
from parser_fields import detect_bracket_positions
from parser_walk_helpers import (
    _clean_action_list,
    _condition_clause_prefixes,
    _has_position_keywords,
    _is_anaphoric_clause,
    _own_clause_text,
    _walk_ensure_text,
    _walk_propagate_activation_position,
)
from parser_walk_propagators import (
    _walk_extract_heart_colors,
    _walk_propagate_all_and_targets,
    _walk_propagate_sequential_links,
    _walk_propagate_text_context_fields,
)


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
