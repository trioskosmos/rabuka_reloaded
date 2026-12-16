"""Wire-format normalization tail (A9 split, D81).

Leaf module: imports parser_utils / parser_fields only, plus
lazy-delegate parse_condition from parser.py (X12). Band moved verbatim
from parser_finalize.py (self-appearance card_type strip, wire-enum
normalization, dead trigger-key pruning, cost-shape normalization,
and the _clean/_propagate_*/parenthetical tail helpers).
parser_finalize re-exports these names so parser.py / parser_fields /
parser_enrich / parser_perunit wiring is unchanged.
"""

import re

from parser_utils import (
    _is_real_condition,
    as_int,
    iter_dict_nodes,
)
from parser_fields import detect_note_positions

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


# Patterns whose appearance condition refers to the card's OWN debut. A
# self-appearance must stay a bare appearance with NO card_type filter, because
# the engine's self-trigger guard uses "card_type is absent" to require a real
# debut event. This is the SINGLE source of truth for that rule: it is applied
# once, over the whole effect tree, at the end of parsing.
_SELF_APPEARANCE_PATTERNS = ("このメンバーが登場", "このカードが登場")


def _strip_self_appearance_card_type(node):
    """Remove card_type from every self-appearance condition."""
    for current in iter_dict_nodes(node):
        if current.get("type") != "appearance_condition":
            continue
        text = current.get("text", "")
        if any(pattern in text for pattern in _SELF_APPEARANCE_PATTERNS):
            current.pop("card_type", None)




# ======================================================================
# Tail helpers (moved D63): wire-enum normalization, dead-key pruning,
# cost-shape normalization and parenthetical merge.
# ======================================================================


#: Closed-vocabulary wire fields whose parser output sometimes still contains the
#: printed Japanese counter instead of the engine's name. Keys are the field, the
#: values the only spellings that need rewriting. Free text (`text`,
#: `full_text`, `triggerless_text`, `question`), card names (`character`,
#: `source_character`, `cost_reference_character`) and trigger labels
#: (`trigger`, `target_trigger`, `ability_gain_trigger`) stay Japanese: the
#: engine compares trigger labels against the card's printed `triggers`.
_WIRE_ENUM_ALIASES = {
    "per_unit_type": {"人": "member", "つ": "paid_energy"},
    "unit": {"人": "member", "枚": "card"},
    "blade_type": {"紫ブレード": "purple", "青ブレード": "blue"},
    "location": {"ステージ": "stage"},
}


#: `TriggerEvent` keys the bytecode decoder does not read. They are leftovers
#: from the parser's richer event description and were skipped silently on
#: decode, so they are removed from the wire. Mirrors the fields of
#: `core/card/condition.rs::TriggerEvent`; a key added there must be dropped from
#: this set (the pipeline's wire-key check catches a mismatch).
_TRIGGER_EVENT_DEAD_KEYS = frozenset(
    {
        "event_type",
        "position",
        "appearance_source",
        "count",
        "baton_touch",
        "temporal",
        "turn_number",
    }
)


# 「…の中(に|の)ライブカード」 — a per-unit clause that counts only the LIVE cards
# among the cards an effect revealed or looked at. The `の中` anchor is what makes
# this safe: matching the bare string ライブカード would also hit the ZONE name
# 「成功ライブカード置き場」, which appears on 12 other per-unit clauses that count
# any card type.
_REVEALED_LIVE_CARD_RE = re.compile(r"の中(?:に|の)[^、。]{0,40}ライブカード")


def _normalize_wire_enums(node):
    """Rewrite printed Japanese counters to the engine's enum names, in place."""
    for current in iter_dict_nodes(node):
        # An effect is identified by `action`; a residual `type` is the old
        # cost/condition spelling leaking through and is not decoded.
        if "action" in current:
            current.pop("type", None)
        # 「N枚につき」 counts under-member cards when the filter names a member,
        # and hand/live cards otherwise — the same split the engine used to make
        # from the raw counter. Resolve it here so the wire carries the zone.
        #
        # The counter's noun says nothing about WHERE the cards are, so this
        # fallback is only safe when the clause names no zone at all. A clause that
        # names the reveal buffer (「エールにより公開された…」) must say so: deriving
        # its zone from `card_type` alone sent three abilities to the hand or to the
        # under-member stacks, i.e. the count was taken over a set the printed text
        # never mentions, and `PL!-pb2-004-PP`'s extra yell never fired because its
        # handler read the moved-cards pool instead. See docs/FINDINGS.md PUZ.
        clause = current.get("text") or ""
        if current.get("per_unit_type") == "枚":
            if "公開された" in clause:
                current["per_unit_type"] = "revealed_cards"
            else:
                current["per_unit_type"] = (
                    "under_member"
                    if current.get("card_type") == "member_card"
                    else "card"
                )
        # 「…の中(に|の)ライブカード」 restricts the count to live cards. Nothing else
        # sets `card_type` on these clauses, so the count admitted every revealed
        # card — during a yell that is usually a member, which over-granted.
        #
        # The `count("につき") == 1` guard is what keeps this off a SEQUENCE WRAPPER:
        # `PL!-bp3-022-SECL`'s outer node carries both 「メンバー1人につき、1枚公開
        # する」 and 「…の中にあるライブカード1枚につき」, so its text matches the
        # regex while its per-unit counter belongs to the FIRST clause. Stamping
        # `live_card` there would filter stage MEMBERS by live-card and zero the
        # reveal count.
        if (
            current.get("per_unit")
            and not current.get("card_type")
            and clause.count("につき") == 1
            and _REVEALED_LIVE_CARD_RE.search(clause)
        ):
            current["card_type"] = "live_card"
        for field, aliases in _WIRE_ENUM_ALIASES.items():
            value = current.get(field)
            if isinstance(value, str) and value in aliases:
                current[field] = aliases[value]
        # AFTER the alias pass, so the counter is already canonical: the raw 「人」
        # spelling is only rewritten to `member` by the loop above, and checking it
        # first meant this rule never fired.
        #
        # 「自分のステージのメンバーとエールにより公開された自分のメンバーカードの
        # 中にある、名前の異なる…」 counts a UNION of two zones. A single-zone wire
        # shape cannot express that, so the second half was silently dropped and the
        # clause counted the stage alone. See docs/FINDINGS.md PUZ.
        if (
            current.get("per_unit_type") == "member"
            and "ステージ" in clause
            and "公開された" in clause
        ):
            current["per_unit_type"] = "stage_and_revealed_cards"


def _prune_dead_event_keys(event):
    for key in _TRIGGER_EVENT_DEAD_KEYS:
        event.pop(key, None)
    for child in event.get("events") or []:
        if isinstance(child, dict):
            _prune_dead_event_keys(child)


def _dedupe_trigger_event(node):
    """Drop `trigger_event` fields that repeat the owning condition's own field.

    The engine's getters read the flat field first and only fall back to
    `trigger_event`, so an identical copy is dead weight. `type` is exempt: on
    the condition it names the condition variant, on the event the event kind.
    Keys the decoder does not read are pruned as well, including on nested
    `events` entries.
    """
    for current in iter_dict_nodes(node):
        trigger_event = current.get("trigger_event")
        if not isinstance(trigger_event, dict):
            continue
        for key in list(trigger_event):
            if key != "type" and current.get(key) == trigger_event[key]:
                del trigger_event[key]
        _prune_dead_event_keys(trigger_event)


_COST_ACTION_NAMES = frozenset(
    {
        "move_cards",
        "pay_energy",
        "change_state",
        "reveal",
        "place_energy_under_member",
        "sequential_cost",
        "choice_condition",
    }
)


def _normalize_cost_shape(cost, _is_root=True):
    """Rewrite a cost subtree into the SAME shape the engine uses for effects.

    Costs used to be a second dialect (`type` instead of `action`, `zone`
    instead of `source`, `costs`/`options` instead of `actions`, `energy`
    instead of `energy_count`) that `compile_abilities.py` translated at build
    time. Keeping that translation in one place (here, once, over the final
    tree) means the JSON a reader sees is exactly the wire format the decoder
    dispatches on, and the compiler no longer has to special-case costs.
    """
    if not isinstance(cost, dict):
        return
    # P2 fold: formerly the corpus pass `_fix_cost_card_property`. Cost
    # clauses do not run through the condition extractors, so ブレードハート
    # is read straight off the (root) cost text. Root only: the corpus pass
    # never descended into sub-costs.
    if _is_root and not cost.get("card_property"):
        ct = cost.get("text", "") or ""
        if "ブレードハート" in ct:
            cost["card_property"] = "has_blade_heart"
            if "持たない" in ct or "ない" in ct:
                cost["negation"] = True
    t = cost.get("type")
    if "action" not in cost and t in _COST_ACTION_NAMES:
        cost["action"] = t
        del cost["type"]
    if cost.get("action") not in _COST_ACTION_NAMES:
        return
    if "source" not in cost and "zone" in cost:
        cost["source"] = cost["zone"]
    cost.pop("zone", None)
    if "energy_count" not in cost and "energy" in cost:
        cost["energy_count"] = cost["energy"]
    cost.pop("energy", None)
    for list_key in ("costs", "options"):
        if list_key in cost:
            if "actions" not in cost:
                cost["actions"] = cost.pop(list_key)
            else:
                cost.pop(list_key)
    actions = cost.get("actions")
    if isinstance(actions, list):
        for item in actions:
            _normalize_cost_shape(item, _is_root=False)
    if cost.get("action") == "sequential_cost" and isinstance(actions, list):
        # 「公開し、デッキの一番下に置いてもよい」: a bare move leg after a
        # reveal moves the revealed card(s) themselves. The clause handler
        # only stamps the destination (the subject is implicit in the
        # print), so link source/count/card_type from the reveal leg —
        # the cost twin of _walk_propagate_sequential_links, which never
        # descends into cost subtrees. Without this the leg shipped with
        # no source and the engine moved nothing (absent count = ZERO).
        reveal_leg = None
        for item in actions:
            if not isinstance(item, dict):
                continue
            if item.get("action") == "reveal":
                reveal_leg = item
            elif (
                reveal_leg is not None
                and item.get("action") == "move_cards"
                and "source" not in item
            ):
                item["source"] = "revealed_cards"
                if "count" not in item and reveal_leg.get("count") is not None:
                    item["count"] = reveal_leg["count"]
                if "card_type" not in item and reveal_leg.get("card_type") is not None:
                    item["card_type"] = reveal_leg["card_type"]


def _clean(obj):
    """Recursively remove null/false/0/empty fields from dicts/lists."""
    if isinstance(obj, dict):
        return {
            k: _clean(v)
            for k, v in obj.items()
            if v is not None and v is not False and v != [] and v != {} and v != ""
        }
    if isinstance(obj, list):
        cleaned = [_clean(item) for item in obj]
        return [x for x in cleaned if x is not None and x != {}]
    return obj


def _strip_coo_child_optional(effect):
    """conditional_on_optional: the optionality belongs to the CONTAINER (the
    player's may-I choice), not its sub-actions — handlers emit optional=True
    on inner nodes from 「〜してもよい」, and leaving it there makes the engine
    double-prompt. Runs after `_propagate_optional` at parse time, replacing
    the post-parse FIX 3 sweep in the finalization pipeline."""
    if isinstance(effect, dict) and effect.get("action") == "conditional_on_optional":
        for sub_key in ("optional_action", "conditional_action"):
            sub = effect.get(sub_key)
            if isinstance(sub, dict):
                sub.pop("optional", None)
    return effect


def _propagate_ability_cap(effect, text):
    """「この能力では下にあるメンバーカードは3枚までしか数えない」 — the cap
    belongs to the WHOLE ability, not the single action whose clause carried
    the phrase. Only PL!HS-pb1-002-P＋ (村野さやか) uses this form today, but
    the leak is structural: the regex in _fill_per_unit_extras attaches
    max_repeats to whichever action's sub-text happens to contain 「N枚まで」
    (here the heart-gain leg), leaving the sibling cost leg uncapped and
    over-applying past the printed limit.
    """
    m = re.search(r"(\d+)(?:枚|回|つ)?までしか数えない", text or "")
    if not m:
        return effect
    cap = as_int(m.group(1))

    def walk(node):
        if isinstance(node, dict):
            if node.get("per_unit") and node.get("max_repeats") is None:
                node["max_repeats"] = cap
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for item in node:
                walk(item)

    walk(effect)
    return effect


def _propagate_optional(d):
    """Walk the effect tree and set optional=True where text has optional markers."""
    if isinstance(d, dict):
        if d.get("action") and "optional" not in d:
            t = d.get("text", "")
            if t and ("もよい" in t or "てもよい" in t):
                # Skip sub-actions that are gated by a condition (the condition
                # handles the optionality). Also skip sequential/choice containers
                # whose children already propagate optionality.
                if not d.get("condition") and d.get("action") not in (
                    "sequential",
                    "choice",
                    "conditional_on_result",
                    "conditional_on_optional",
                    "conditional_alternative",
                ):
                    d["optional"] = True
        for v in d.values():
            _propagate_optional(v)
    elif isinstance(d, list):
        for item in d:
            _propagate_optional(item)


def _merge_parenthetical(target, parenthetical):
    """Merge extracted parenthetical notes into target dict (handles activation conditions)."""
    if not parenthetical or "parenthetical" in target:
        return
    target["parenthetical"] = parenthetical
    for note in parenthetical:
        # 「(対戦相手のカードの効果でも発動する。)」 — structured stamp so the
        # engine never re-matches JP text at runtime (mirrors
        # watches_ability_resolution).
        if "発動する" in note and "相手" in note:
            target["fires_on_opponent_effects"] = True
        if "起動できる" in note or "発動する" in note:
            # Only parse positional conditions from parenthetical notes
            # (e.g. "センターエリアにいる場合のみ発動できる").
            # Informational notes like "対戦相手のカードの効果でも発動する"
            # are stored in text, not parsed.
            if "センター" in note or "サイド" in note or "エリアにいる場合" in note:
                # Handle "エリアにいる場合のみ" patterns (e.g. "センターエリアにいる場合のみ発動する")
                # where parse_condition returns "custom" because the text has "場合" but
                # no matching handler. Build condition directly for these.
                if "エリアにいる場合" in note:
                    detected_pos = detect_note_positions(note)
                    cond_parsed = {
                        "type": "location_condition",
                        "location": "stage",
                        "position": detected_pos[0] if len(detected_pos) == 1 else None,
                        "text": note,
                    }
                else:
                    cond_parsed = parse_condition(note)
                if _is_real_condition(cond_parsed):
                    target["activation_condition_parsed"] = cond_parsed
            # Detect all mentioned positions
            positions = detect_note_positions(note)
            if len(positions) == 1:
                target["activation_position"] = positions[0]
            elif len(positions) > 1:
                # Multiple positions (e.g. "左サイドエリアか右サイドエリア") → set as
                # comma-separated activation_position.  Also fix the condition_parsed:
                # when parse_condition created position + position_compare (treating it
                # as a cross-comparison), replace those with activation_position so the
                # engine checks "left OR right" rather than "compare left vs right".
                target["activation_position"] = ",".join(sorted(positions))
                if "activation_condition_parsed" in target:
                    acp = target["activation_condition_parsed"]
                    if acp.get("position") or acp.get("position_compare"):
                        del acp["position"]
                        del acp["position_compare"]
                        acp["activation_position"] = target["activation_position"]
                # Remove spurious "position" field when it matches activation_position.
                # The "position" field is a cross-comparison filter (expects single value
                # like "left_side"). When both positions are listed, it should be
                # activation_position instead. Keeping "position" as a comma-separated
                # string causes the engine's can_activate_effect to merge it into the
                # appearance condition, where it breaks the cross-comparison check.
                if target.get("position") == target.get("activation_position"):
                    del target["position"]
            break
