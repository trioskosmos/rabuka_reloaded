"""Clause-text helpers + field-propagation schema (A9 split, D95).

Leaf module: imports parser_fields only; no bind()-injected names are
needed. Band moved verbatim from parser_walk.py (condition-clause
prefixes, own-clause text, anaphoric markers, position keywords,
context-field/blocked-action tables, propagation gate, action-list
cleaning, text ensuring, activation-position propagation).
parser_walk re-exports these names so parser.py / parser_finalize
wiring is unchanged.
"""

from parser_fields import detect_icon_positions, detect_positions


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
