"""Character enrichment + compound propagation (A9 split, D85).

Leaf module: imports re / parser_utils / parser_walk / parser_fields
only; no bind()-injected names are needed. Band moved verbatim from
parser_finalize.py (nested-effect keys, joined-character splitting,
character enrichment, gain/per-unit cleaning, compound location
propagation, alt-inherited key tables, heart-source and baton-touch
inference). parser_finalize re-exports these names so parser.py /
parser_condh wiring is unchanged.
"""

import re

from parser_utils import iter_dict_nodes
from parser_walk import _own_clause_text
from parser_fields import _quoted_names


# Keys whose value is a nested effect/condition dict, or a list of them.
_NESTED_EFFECT_KEYS = (
    "actions",
    "options",
    "conditions",
    "condition",
    "primary_effect",
    "alternative_effect",
    "alternative_condition",
    "result_condition",
    "select_action",
    "look_action",
    "opponent_action",
    "followup_action",
    "optional_action",
    "conditional_action",
    "gained_effect",
)


def _to_joined_character_names(node):
    """The names of a 「「A」と「B」」 list in `node`'s text, if it is such a list.

    Only the と form counts. 「AかB」 is a real disjunction and must stay a single
    any-of filter; 「AとB」 names every card that must be present.
    """
    if node.get("type") != "location_condition":
        return None
    characters = node.get("characters")
    if not isinstance(characters, list) or len(characters) < 2:
        return None
    text = node.get("text") or ""
    if "」と「" not in text:
        return None
    names = _quoted_names(text)
    if len(names) != len(characters):
        return None
    if sorted(names) != sorted(characters):
        return None
    return names


def _split_to_joined_character_lists(node):
    """Turn a と-joined name list into an AND of one-name existence checks.

    `characters` is an any-of filter — `util::card_matches_characters` asks
    whether a card is ONE of the named characters — so
    「…「矢澤にこ」と「西木野真姫」と「絢瀬絵里」のメンバーカードがあり、」 parsed as
    "some revealed member is one of those three" and passed on one of them.
    PL!-pb2-042-L PSYCHIC FIRE requires all three revealed, and fired with two.

    The printed と-joined list is a conjunction, so it becomes an explicit
    `compound`/`and` of per-name checks, the same shape the engine already
    evaluates for every other AND-ed condition. Each leg keeps the clause's
    zone, owner and card type and asks only for its own name.
    """
    if isinstance(node, list):
        return [
            _split_to_joined_character_lists(item) if isinstance(item, dict) else item
            for item in node
        ]
    if not isinstance(node, dict):
        return node

    for key in _NESTED_EFFECT_KEYS:
        child = node.get(key)
        if isinstance(child, (dict, list)):
            node[key] = _split_to_joined_character_lists(child)

    names = _to_joined_character_names(node)
    if not names:
        return node
    legs = []
    for name in names:
        leg = {
            k: v
            for k, v in node.items()
            if k not in ("characters", "type", "operator", "distinct", "count", "unit")
        }
        leg["type"] = "location_condition"
        leg["characters"] = [name]
        leg["count"] = 1
        leg["operator"] = ">="
        legs.append(leg)
    return {
        "type": "compound",
        "operator": "and",
        "conditions": legs,
        "text": node.get("text"),
    }


def _enrich_characters(d):
    for current in iter_dict_nodes(d):
        if current.get("action") in (
            "sequential",
            "conditional_on_optional",
            "conditional_on_result",
            "conditional_alternative",
            "look_and_select",
        ):
            continue
        if "text" not in current:
            continue
        # Read only this node's own clause. The full "text" also contains the
        # gating condition's prefix, whose area and quoted names belong to the
        # condition — PL!-pb2-042-L leaked `position: center` and three
        # characters onto a plain wait action this way (parser defect D4).
        text = _own_clause_text(current)
        if not text:
            continue
        if not current.get("characters"):
            is_self_cost_set = (
                current.get("action") == "modify_cost"
                and current.get("operation") == "set"
                and ("このカード" in text or "このメンバーカード" in text)
            )
            # Names can be joined by 「と」 as well as 「か」/「、」:
            # 「「矢澤にこ」と「西木野真姫」と「絢瀬絵里」のメンバーカード」(PL!-pb2-042-L).
            # The old pattern allowed only か/、, so a と-joined list matched only its
            # LAST entry and the filter silently required one character instead of all
            # three.
            cm = re.search(
                r"((?:「[^」]+」\s*(?:と|か|、)?\s*)+)の(?:メンバーカード|ライブカード)", text
            )
            if cm and not is_self_cost_set:
                names = _quoted_names(cm.group(1))
                if names:
                    current["characters"] = names
        if not current.get("card_names"):
            cn = re.search(r"カード名(?:に|が)「([^」]+)」", text)
            if cn:
                current["card_names"] = [cn.group(1)]


# ====================================================================
# ====================================================================
# PROCESSING: process_abilities() & parse_ability()
# ====================================================================
# Top-level orchestration: loads abilities.json, runs post-processing
# fixes, semantic validation, and targeted patches for known parser gaps.
# Also handles gain_ability text re-parsing and the main entry point.
# ====================================================================


def _clean_gain_resource(node):
    """Remove inappropriate fields from every gain_resource action node."""
    for current in iter_dict_nodes(node):
        if current.get("action") != "gain_resource":
            continue
        res = current.get("resource")
        if res in ("blade", "ブレード"):
            current.pop("heart_colors", None)
        elif res in ("heart", "ハート") and current.get("heart_type") == "all":
            current.pop("heart_colors", None)
        current.pop("source", None)
        cond = current.get("condition", {})
        if current.get("position") and cond.get("position") == current.get("position"):
            trigger_types = (
                "movement_condition",
                "appearance_condition",
                "baton_touch",
                "state_change_condition",
            )
            is_trigger = cond.get("type") in trigger_types
            is_comparison_subject = cond.get("comparison_type") is not None
            is_highest_cost = cond.get("type") == "highest_cost_on_stage_condition"
            if is_trigger or is_comparison_subject or is_highest_cost:
                current.pop("position", None)


def _clean_per_unit_source(d):
    """Remove redundant fields on perform_yell with per_unit_source."""
    for current in iter_dict_nodes(d):
        if (
            current.get("per_unit")
            and current.get("action") == "perform_yell"
            and current.get("per_unit_source") == "previous_moved_cards"
        ):
            current.pop("per_unit_type", None)
            current.pop("count", None)


_PROPAGATE_CHILD_KEYS = (
    "condition",
    "primary_effect",
    "followup_action",
    "optional_action",
    "conditional_action",
    "alternative_effect",
    "actions",
    "options",
)


def _compound_location(conditions, context_location=None):
    """The zone a compound's bare sub-conditions should adopt, or None.

    An inherited context location wins over the compound's own first location:
    a 「AかつB」 clause is read in one zone throughout, and when an enclosing
    clause has already named that zone it is the more specific statement.
    """
    first_location = next(
        (
            sub["location"]
            for sub in conditions
            if isinstance(sub, dict) and sub.get("location")
        ),
        None,
    )
    return context_location or first_location


def _propagate_compound_locations(conditions, context_location=None, *, only_type=None):
    """Point a compound condition's bare sub-conditions at one zone.

    Four kinds of sub-condition must keep their own scope, because the zone
    would contradict what they assert:
      - one already carrying `temporal` — it is scoped to a turn or a live
      - one carrying `resource_type` — the resource reads, not the zone
      - a `comparison_type` of "score" — a score is never zone-scoped
      - one that already has a `location`

    `only_type` narrows the pass to a single sub-condition type. The three
    callers differ exactly there and nowhere else: the context walk reaches
    every bare sub-condition, the whole-tree pass reaches only the
    `temporal_condition` ones (a run over every node, so it stays narrow to
    avoid stamping the zone on unrelated bare sub-conditions).
    """
    location = _compound_location(conditions, context_location)
    if not location:
        return
    for sub in conditions:
        if not isinstance(sub, dict) or sub.get("location"):
            continue
        if only_type is not None and sub.get("type") != only_type:
            continue
        if (
            sub.get("temporal")
            or sub.get("resource_type")
            or sub.get("comparison_type") == "score"
        ):
            continue
        sub["location"] = location




# ======================================================================
# Finalize B (moved D59): alt-inherited keys, heart/baton inference,
# context propagation and the conditional-on-result corpus wrapper.
# ======================================================================


# Context a shorthand secondary condition cannot state for itself and has to
# borrow from the main one: a clause like 「2枚以上いる場合」 names no zone, no
# group and no position, so without this the engine would evaluate it against
# the whole board.
#
# The 「両方」 form additionally borrows the main condition's allowed `values`;
# the 「N枚以上」 form does not. The two tuples are listed separately and in
# this order deliberately — they are the insertion order of keys in the
# emitted JSON, so normalising them would change the generated file.
_ALT_INHERITED_KEYS = (
    "location",
    "group_names",
    "target",
    "position",
    "distinct",
    "card_type",
    "card_property",
    "negation",
    "ability_filter",
    "cost_limit",
    "cost_limit_operator",
)
_ALT_INHERITED_KEYS_WITH_VALUES = (
    "location",
    "group_names",
    "target",
    "position",
    "values",
    "distinct",
    "card_type",
    "card_property",
    "negation",
    "ability_filter",
    "cost_limit",
    "cost_limit_operator",
)



def _infer_heart_source(cond, text):
    """Set heart_source on a card_count_condition based on text mentioning
    ブレードハート in a heart-color-checking context (not 持たない/がない).
    """
    if cond.get("heart_colors") and "ブレードハート" in text:
        if "持たない" not in text and "がない" not in text:
            cond["heart_source"] = "blade"


def _infer_baton_touch(obj, text):
    """Detect バトンタッチして登場した in condition or action text and
    set baton_touch_trigger and optionally min_baton_touch_count.
    Does NOT set baton_touch_source — that field is only set by the
    existing _try_baton_touch handler which correctly distinguishes
    「X」から (character name source) vs 『X』から (group name).
    Returns True if baton_touch_trigger was added.
    """
    if "バトンタッチして登場" not in text:
        return False
    if not isinstance(obj, dict):
        return False
    # Skip compound action types — baton_touch belongs on leaf nodes only
    if obj.get("action") in ("choice", "sequential", "compound"):
        return False
    obj["baton_touch_trigger"] = True
    # Only set min_baton_touch_count on condition nodes (where count = threshold),
    # not on action nodes (where count = how many to select/target).
    if obj.get("type") in ("card_count_condition", "movement_condition", "appearance"):
        count = obj.get("count")
        if count and count > 0:
            obj["min_baton_touch_count"] = count
    return True
