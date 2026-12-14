"""Finalization helpers A for ability_extraction (P3 extraction, D58).

Leaf module: imports parser_utils / parser_text / parser_defaults /
parser_walk / parser_fields only, plus bind()-injected entries from
parser.py (parse_ability/parse_effect/_normalize_parsed_effect and the
condition-handler helpers _card_property_from_icons /
_check_ability_gain_from_text / _mark_activated_this_turn). Band moved
line-identical from parser.py (post-_normalize_parsed_effect helpers
through _propagate_context's predecessor).
"""

import copy
import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    ALL_HEART_ICON,
    BLADE_ICON,
    HAS_SCORE_ICON,
    _is_real_condition,
    as_int,
    as_int_mixed,
    iter_dict_nodes,
    make_sequential,
    normalize_fullwidth_digits,
    walk_dict_tree,
)
from parser_text import (
    _is_real_action,
    _strip_icon_annotations,
    extract_location,
    normalize,
)
from parser_defaults import _fill_defaults, _fill_per_unit_extras
from parser_walk import _own_clause_text, _walk_propagate_sequential_links
from parser_fields import _quoted_names, detect_note_positions
from parser_validate import _validate_effect
from parser_vocab import _heart_ids
from parser_perunit import _per_unit_count_type, _per_unit_filters
from parser_corpus import (
    _fix_chosen_heart_or_look_choice,
    _fix_cost_moved_live_two_legs,
    _fix_heart_recolour_changed_gate,
    _fix_selected_member_superlatives,
    _fix_selected_vs_self_or_gate,
)

parse_ability = None
parse_action = None
parse_effect = None
parse_condition = None
_normalize_parsed_effect = None
_card_property_from_icons = None
_check_ability_gain_from_text = None
_mark_activated_this_turn = None
_try_implicit_sequential = None


def bind(
    *,
    parse_ability_fn,
    parse_effect_fn,
    normalize_parsed_effect_fn,
    card_property_from_icons_fn,
    check_ability_gain_from_text_fn,
    mark_activated_this_turn_fn,
    parse_condition_fn=None,
    try_implicit_sequential_fn=None,
    parse_action_fn=None,
):
    """Inject parser.py's entries/helpers. Called once, at import,
    after _normalize_parsed_effect exists. Finalize-B additions
    (parse_condition/_try_implicit_sequential) and the tail's
    parse_action are optional kwargs so earlier call shapes keep
    working."""
    global parse_ability, parse_effect, _normalize_parsed_effect
    global _card_property_from_icons, _check_ability_gain_from_text
    global _mark_activated_this_turn, parse_condition, _try_implicit_sequential
    global parse_action
    parse_ability = parse_ability_fn
    parse_action = parse_action_fn
    parse_effect = parse_effect_fn
    _normalize_parsed_effect = normalize_parsed_effect_fn
    _card_property_from_icons = card_property_from_icons_fn
    _check_ability_gain_from_text = check_ability_gain_from_text_fn
    _mark_activated_this_turn = mark_activated_this_turn_fn
    parse_condition = parse_condition_fn
    _try_implicit_sequential = try_implicit_sequential_fn


# 「…を持たない…が0枚」 — a COUNT negation stacked on top of a property negation.
_PROPERTY_NEGATION_ZERO_RE = re.compile(r"が\s*0\s*枚")


def _split_property_negation(effect):
    """Separate a negated PROPERTY from a negated CLAUSE.

    Both used to collapse onto `card_property: has_blade_heart` + `negation: true`,
    but they are different claims, and the engine's `check_card_property` reads
    `negation` as "no such card exists":

      「…を**持たない**…が**ある**」   exists(card that lacks it)   -> no_blade_heart,
                                                                    negation dropped
      「…を**持たない**…が**0枚**」    count(cards that lack it)==0 -> no_blade_heart,
                                                                    negation kept
      「…を**持つ**…が**ない**」      no card has it                -> has_blade_heart,
                                                                    negation kept (unchanged)

    Only `location_condition` nodes are rewritten. The same wire pair also appears on
    select-filter actions and on the baton-touch `movement_condition`, where the
    consumers (`util::CardFilter`, `SelectionFilter`, `check_baton_touch`) already
    read `negation` as property polarity — rewriting those would be a regression.
    See docs/FINDINGS.md NEG.
    """
    for node in iter_dict_nodes(effect):
        if node.get("type") != "location_condition":
            continue
        if node.get("card_property") != "has_blade_heart":
            continue
        if not node.get("negation"):
            continue
        txt = node.get("text") or ""
        if "ブレードハートを持たない" not in txt:
            continue
        node["card_property"] = "no_blade_heart"
        if not _PROPERTY_NEGATION_ZERO_RE.search(txt):
            node.pop("negation", None)


_SONO_MEMBER_COST_COND_RE = re.compile(
    r"^そのメンバーのコストが\d+(以上|以下|未満|より大きい|より小さい)の場合"
)


def _bind_sono_member_condition(effect):
    """「そのメンバーのコストが15以上の場合」 — the subject is the member the
    PRECEDING sequential step chose, not the activating card.

    Only PL!N-PR-036-PR (one of the two ability cards the 2026-10 re-download
    ADDED) prints this shape. Its first step picks 1 『虹ヶ咲』 member and grants
    heart03; the second grants one more when THAT member's cost is 15+. With no
    subject on the condition, the engine fell through to the generic numeric path
    and compared the ACTIVATING card's cost (2) against 15, so the bonus never
    applied and the card granted half of what it prints.

    `reference_card: "previous_selected"` is the existing flag for "the card an
    earlier leg selected" — `sequential.rs` threads `resolver.selection.cards`
    into `ConditionContext::selected_card_ids` for exactly this.
    """

    def visit(node):
        if isinstance(node, dict):
            actions = node.get("actions")
            if isinstance(actions, list):
                for index, child in enumerate(actions):
                    if index and isinstance(child, dict):
                        cond = child.get("condition")
                        if (
                            isinstance(cond, dict)
                            and cond.get("comparison_type") == "cost"
                            and _SONO_MEMBER_COST_COND_RE.match(cond.get("text") or "")
                        ):
                            cond["reference_card"] = "previous_selected"
                    visit(child)
            for key, value in node.items():
                if key != "actions":
                    visit(value)
        elif isinstance(node, list):
            for value in node:
                visit(value)

    visit(effect)


def _insert_implicit_single_member_cost_pick(effect):
    """Give 「…メンバー1人のコストを＋Nする」 the pick its 「1人」 requires.

    The clause names ONE chosen stage member but, unlike the sibling
    PL!HS-bp5-005 (「…メンバー1人を選ぶ。…コストは…」), it carries no 「選ぶ」
    verb, so the parser emitted no `select` and the engine's
    execute_modify_cost then applied the delta to EVERY matching member
    (村野さやか PL!HS-bp6-010-R: +5 hit every DOLLCHESTRA member on stage).

    Insert the pick the printed 「1人」 demands, mirroring the explicit form's
    node exactly (source/target/card_type/group filters copied from the
    modify_cost it precedes), so the engine can restrict the delta to the
    chosen member. Matches only an `add`/`subtract` modify_cost that states
    「1人」, targets your own stage, and is neither `self_target` (this card)
    nor `per_unit` (N per copy) — the same signature the engine keys on.
    """
    def visit(node):
        if isinstance(node, dict):
            actions = node.get("actions")
            if isinstance(actions, list):
                rebuilt = []
                for child in actions:
                    if (
                        isinstance(child, dict)
                        and child.get("action") == "modify_cost"
                        and child.get("operation") in ("add", "subtract")
                        and child.get("count") == 1
                        and child.get("target") == "self"
                        and not child.get("self_target")
                        and not child.get("per_unit")
                        and child.get("card_type") == "member_card"
                        and (child.get("group_names") or child.get("characters"))
                        and "1人" in (child.get("text") or "")
                        and not (
                            isinstance(rebuilt[-1] if rebuilt else None, dict)
                            and rebuilt[-1].get("action") == "select"
                        )
                    ):
                        # The pick's own text reads 「…メンバー1人を選ぶ」. Derive it
                        # from the boost's text by cutting the cost clause that
                        # follows 「…1人」 (「の{E}を+5する」) and appending the verb;
                        # fall back to the boost text unchanged if the shape is
                        # unexpected.
                        pick_text = child.get("text", "")
                        head = pick_text.split("の{{icon_", 1)[0]
                        if head != pick_text:
                            pick_text = head + "を選ぶ"
                        pick = {
                            "text": pick_text,
                            "source": child.get("source", "stage"),
                            "count": 1,
                            "card_type": "member_card",
                            "target": "self",
                            "action": "select",
                        }
                        for key in (
                            "group_names",
                            "characters",
                            "exclude_group_names",
                            "exclude_characters",
                        ):
                            if child.get(key):
                                pick[key] = child[key]
                        rebuilt.append(pick)
                    rebuilt.append(child)
                node["actions"] = rebuilt
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(effect)


# Fields a collapsed step inherits from the step it absorbed, when it has
# none of its own.
_COLLAPSE_FIELDS = ("duration", "all", "card_type", "target")


def _inherit_missing_fields(target, source, fields=_COLLAPSE_FIELDS, default_target=False):
    """Copy `fields` from `source` into `target`, but only where absent.

    `default_target` fills in "self" for an absent target as well, which the
    position-change collapse needs (a gain that states no target is always the
    player's own cards) and the sequential collapse does not.
    """
    for field in fields:
        if target.get(field):
            continue
        if source.get(field):
            target[field] = source[field]
        elif field == "target" and default_target:
            target["target"] = "self"


def _collapse_position_change_into_gain(act, gain):
    """Fold 「…ポジションチェンジする。その後その中获得」 into one timed gain."""
    gr = dict(gain)
    gr["timing_condition"] = "moved_this_turn"
    _inherit_missing_fields(
        gr, act, ("card_type", "all", "target"), default_target=True
    )
    return gr


def _collapsed_steps(actions):
    """The step list with the collapsible pairs folded together."""
    collapsed = []
    skip_next = False
    for i, act in enumerate(actions):
        if skip_next:
            skip_next = False
            continue
        if isinstance(act, dict) and act.get("action") == "position_change":
            nxt = actions[i + 1] if i + 1 < len(actions) else None
            if isinstance(nxt, dict) and nxt.get("action") == "gain_resource":
                collapsed.append(_collapse_position_change_into_gain(act, nxt))
                skip_next = True
                continue
        if isinstance(act, dict) and act.get("action") == "sequential":
            steps = act.get("actions", [])
            if len(steps) == 1:
                item = dict(steps[0])
                _inherit_missing_fields(item, act)
                collapsed.append(item)
                continue
        collapsed.append(act)
    return collapsed


def _collapse_position_changes(node):
    """Fold position_change → gain_resource and single-step sequentials away.

    Both shapes are two steps the engine can execute in one: a position change
    immediately followed by a gain of what moved, and a sequential wrapping a
    lone step. Running the two steps separately is what the engine would
    otherwise have to special-case.
    """
    if isinstance(node, dict):
        for v in node.values():
            _collapse_position_changes(v)
        if node.get("action") == "sequential":
            node["actions"] = _collapsed_steps(node.get("actions", []))
    elif isinstance(node, list):
        for item in node:
            _collapse_position_changes(item)
    return node


def _collect_gain(d, nodes):
    nodes.extend(
        current
        for current in iter_dict_nodes(d)
        if current.get("action") == "gain_ability" and current.get("ability_gain")
    )


# The icon labels that can appear inside a gained ability, and the `{{file|label}}`
# form each becomes. `ability_gain` is built by `_strip_icon_annotations`, which
# collapses `{{file|label}}` down to 【label】 for display, so re-parsing it needs this
# to walk the icons back. Only the labels a nested ability can actually print are
# listed; anything unrecognised is left as bare text rather than guessed at.
_GAIN_ICON_LABELS = {
    "ブレード": "{{icon_blade.png|ブレード}}",
    "ハート": "{{icon_all.png|ハート}}",
    "スコア": "{{icon_score.png|スコア}}",
    "ドロー": "{{icon_draw.png|ドロー}}",
    "E": "{{icon_energy.png|E}}",
    "ALLブレード": "{{icon_b_all.png|ALLブレード}}",
    "センター": "{{center.png|センター}}",
    "左サイド": "{{leftside.png|左サイド}}",
    "右サイド": "{{rightside.png|右サイド}}",
    "ターン1回": "{{turn1.png|ターン1回}}",
    "ターン2回": "{{turn2.png|ターン2回}}",
    "ターン3回": "{{turn3.png|ターン3回}}",
}


def _propagate_elided_condition_location(effect):
    """Carry a zone from a sibling condition to branches that elide it.

    PL!-pb2-001 高坂穂乃果 states its ライブ開始時 as one sentence with three
    branches, and only the FIRST names the subject:

        自分の成功ライブカード置き場にある『μ's』のカードの中に、{{icon_score}}を持つ
        カードがある場合、…／{{icon_b_all}}を持つカードがある場合、…／
        {{icon_draw}}を持つカードがある場合、…

    The second and third drop the subject entirely, so their conditions carry no
    location at all and used to end up as an unsupported `custom` type. They mean
    "…also among those same cards", so the zone and group are inherited.

    Deliberately narrow: only a condition whose own text names NO zone, and whose
    subject is the elided 「…を持つカード」 form, inherits — and only from a
    sibling. Two     independently-worded conditions are left alone.
    """

    def fix_siblings(nodes):
        donor = None
        for node in nodes:
            cond = node.get("condition") if isinstance(node, dict) else None
            if (
                isinstance(cond, dict)
                and cond.get("type") == "location_condition"
                and cond.get("location")
            ):
                donor = cond
                break
        if not donor:
            return
        inherited_loc = donor["location"]
        inherited_ct = donor.get("card_type")
        for node in nodes:
            cond = node.get("condition") if isinstance(node, dict) else None
            if not isinstance(cond, dict):
                continue
            txt = cond.get("text") or ""
            if "を持つカード" not in txt:
                continue
            if cond.get("type") == "custom":
                # An elided branch parses to `custom` because the sentence names no
                # zone of its own. It is the same subject as the donor, so adopt the
                # donor's shape rather than leaving an unsupported type behind.
                cond["type"] = "location_condition"
            elif cond.get("type") != "location_condition":
                continue
            if cond.get("location"):
                continue
            # ONLY the zone is inherited. Each branch filters on its OWN icon —
            # PL!-pb2-001's three branches test {{icon_score}}, {{icon_b_all}} and
            # {{icon_draw}} respectively — so copying `card_property` from the donor
            # would make all three branches test the first branch's icon.
            cond["location"] = inherited_loc
            if inherited_ct and not cond.get("card_type"):
                cond["card_type"] = inherited_ct
            own = _card_property_from_icons(txt)
            if own and not cond.get("card_property"):
                cond["card_property"] = own[0]
                if own[1]:
                    cond["negation"] = True

    def walk(node):
        if isinstance(node, list):
            for item in node:
                walk(item)
            return
        if not isinstance(node, dict):
            return
        for key in ("actions", "options", "sequential", "conditions", "effects"):
            value = node.get(key)
            if isinstance(value, list):
                fix_siblings(value)
                walk(value)
            elif isinstance(value, dict):
                walk(value)
        for value in node.values():
            if isinstance(value, (dict, list)):
                walk(value)

    walk(effect)


def _unleak_gain_ability_target(effect):
    """Stop a gain_ability node inheriting the GAINED ability's target/filter.

    The quoted clause 「「{{jyouji}}自分のステージにいる『μ's』のメンバーは、
    {{icon_blade}}を得る。」を得る」 is the ability being granted, not the outer
    action's own subject. Several parse paths build the gain_ability node and then
    run `_fill_defaults` over the FULL text, so the inner clause's vocabulary lands
    on the outer node as `source: stage` + `card_type: member_card`. The engine reads
    exactly that pair as "prompt the player to pick stage members to gain this"
    (ability_ops.rs `stage_member_targeting`) rather than granting the ability to
    the card that gained it, so PL!-pb2-005 星空凛 gained nothing.

    `_check_ability_gain_from_text` already derives these fields from the outer
    clause, but it is not the only path that produces a gain_ability node, so this
    runs as a post-pass over every such node. Only fields the OUTER clause cannot
    account for are dropped: a zone word, or a card noun.
    """
    for node in iter_dict_nodes(effect):
        if node.get("action") != "gain_ability" or not node.get("ability_gain"):
            continue
        text = node.get("text") or ""
        trigger = node.get("ability_gain_trigger") or ""
        # Locate the trigger icon that opens the gained ability. Reconstructing the
        # inner text from `ability_gain` does not work: it is stored in display form
        # (【常時】…【ブレード】…) while `text` still carries the {{icon}} form, so
        # stripping the brackets yields a string that appears nowhere in the text.
        anchor = None
        if trigger:
            for m in re.finditer(r"\{\{[^|]+\|([^}]+)\}\}", text):
                if m.group(1).strip() == trigger.strip():
                    anchor = m.start()
                    break
        if anchor is None or anchor <= 0:
            continue
        bracket = text.rfind("「", 0, anchor)
        head = text[: bracket if bracket > 0 else anchor]
        node["text"] = head
        if not head.strip():
            continue
        # The subject is the tail after the last condition boundary
        # (「場合、」/「まで、」/「：」). A head that opens with a
        # condition clause names that clause's zone first —
        # PL!S-bp6-007-R's condition names the success live card
        # zone while its subject, 「自分のステージにいる『Aqours』の
        # メンバー2人までは」, names the stage — and the gain's
        # `source` is the SUBJECT's zone, so scanning the whole head
        # overrode a genuine `source: stage` with the condition's
        # zone and the grant landed on the wrong target.
        subject_start = 0
        for boundary in ("場合、", "まで、", "："):
            pos = head.rfind(boundary)
            if pos >= 0 and pos + len(boundary) > subject_start:
                subject_start = pos + len(boundary)
        outer_loc = extract_location(head[subject_start:])
        # Only correct a LEAK. When the outer clause genuinely names the stage —
        # 「…自分のステージにいる『Aqours』のメンバー2人までは…」 (PL!S-bp6-007-R) —
        # `source: stage` is the real subject and must survive. A leaked value shows
        # up as `source: stage` on a node whose own clause names a different zone.
        if node.get("source") == "stage" and outer_loc and outer_loc != "stage":
            node["source"] = outer_loc
        elif not node.get("source") and not outer_loc:
            node.pop("destination", None)
        if not re.search(r"メンバー|カード", head):
            node.pop("card_type", None)


def _type_count_as_multiple(effect):
    """Type 「…の植物の数を数えるとき、このカードはN枚として扱う」.

    PL!-pb2-041-L 春情ロマンチック is a counting WEIGHT: it changes
    how another card's effect computes a number, which is why no action pattern claims
    it and it fell through to `custom`.

    `counted_by` are the effects that SEE the weight (「自分の『体のカードの効果によって」), not a
    filter on the card being counted, so the node's own `group_names` moves to
    `counted_by` and the group is cleared — otherwise the engine reads it as a card
    filter. `count_as` is the weight, read by
    `GameState::count_as_multiple_weight`.
    """
    for node in iter_dict_nodes(effect):
        if node.get("action") != "custom":
            continue
        text = node.get("text") or ""
        if "枚として扱う" not in text:
            continue
        weight = re.search(
            r"(\d+|[一二三四五六七八九十]+)\s*枚として扱う",
            normalize_fullwidth_digits(text),
        )
        node["action"] = "count_as_multiple"
        node["count_as"] = as_int_mixed(weight.group(1)) if weight else 2
        if node.get("group_names"):
            node["counted_by"] = list(node["group_names"])
            node.pop("group_names", None)
        # The weight only applies while the card is in the zone it counts.
        if node.get("location"):
            node["card_property"] = None
            node.pop("card_property", None)


def _type_replacement_appearance(effect):
    """Type 「このメンバーの正面のエリアには、…のメンバーは、ウェイト状態で登場する」.

    A REPLACEMENT rule: it changes how other cards APPEAR rather than firing on an
    event, so no action pattern claims it and it fell through to `custom`.

    PL!-pb2-002-PP 絢瀬絵里 is 「このメンバーの正面のエリアには、元々持つハートの数が
    4つ以下のメンバーは、ウェイト状態で登場する」. The heart bound is already on the
    node (`heart_total_limit`, from the shared rule), so only the action name is
    missing. Guarded on `custom` so a real rule's claim is never overridden.

    NOTE: this rule used to also write `node["replacement"] = "appear_wait"`.
    Nothing reads that key — the engine keys the appearance rule off the ACTION
    name (`ReplacementAppearWait`, dispatch.rs) and the success-zone registry
    keys off `effect_type == "replacement"` (`effects/replacement.rs`), so the
    extra field reached the bytecode as an unknown effect field, was warned
    about on every decode of the card, and made `pipeline_report.py` exit 1 on
    an undeclared emitted key. It is deliberately not restored.
    """
    for node in iter_dict_nodes(effect):
        if node.get("action") != "custom":
            continue
        text = node.get("text") or ""
        if "ウェイト状態で登場する" not in text:
            continue
        if not node.get("heart_total_limit") and not node.get("blade_limit"):
            continue
        node["action"] = "replacement_appear_wait"
        if "正面のエリア" in text and node.get("position") in (None, "front"):
            # 正面 is the area in front of this member. The engine reads it as the
            # CENTRE slot; see docs/PBLL02_ABILITY_REVIEW.md for why that reading is
            # recorded rather than assumed silently.
            node["position"] = "center"


def _enrich_gain_abilities(effect):
    gain_nodes = []
    _collect_gain(effect, gain_nodes)
    for node in gain_nodes:
        if "gained_effect" in node:
            continue
        raw = node["ability_gain"]
        # Strip only the LEADING trigger bracket (【常時】 / 【ライブ開始時】 …).
        # The previous code removed every 【…】, which also deleted resource icons
        # and turned 「【常時】…【ブレード】を得る。」 into 「…、を得る。」 — a
        # `custom` action that was then rejected, so the card gained an ability the
        # engine could not execute and no `gained_effect` was ever written.
        clean_gain = re.sub(r"^【[^】]+】", "", raw).strip()
        for label, template in _GAIN_ICON_LABELS.items():
            clean_gain = clean_gain.replace(f"【{label}】", template)
        gained = parse_effect(clean_gain)
        if gained and gained.get("action") and _is_real_action(gained):
            node["gained_effect"] = gained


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


def _prefix_condition_reparse(ability, eff, cond):
    """Re-parse condition texts to pick up newer parser fields (cost_limit
    etc.), merging missing fields without overwriting existing values."""
    if not (isinstance(cond, dict) and cond.get("text")):
        return
    cond_text = cond["text"]
    reparse = parse_condition(cond_text)
    if reparse:
        # Merge missing fields — never overwrite existing values.
        for key in ("cost_limit", "cost_limit_operator"):
            if key in reparse and key not in cond:
                cond[key] = reparse[key]
        # Merge movement and direction fields.
        if "movement" in reparse and reparse["movement"] != cond.get("movement"):
            cond["movement"] = reparse["movement"]
        if "area_direction" in reparse and "area_direction" not in cond:
            cond["area_direction"] = reparse["area_direction"]
    # Fix missing yell_trigger for "エールにより公開された" cards.
    # Only applies to auto abilities (自動) — not ライブ成功時 etc.
    # Skip when the condition checks for a specific card_type with negation
    # (e.g. "no live card among revealed") — yell_trigger would short-circuit
    # to "did a yell happen?" instead of checking the actual revealed cards.
    if ability.get("triggers") == "自動":
        has_yell_text = (
            "エールしたとき" in cond_text or "エールにより公開された" in cond_text
        )
        has_specific_type_check = cond.get("card_type") and cond.get("negation")
        if (
            cond.get("yell_trigger") is None
            and has_yell_text
            and not has_specific_type_check
        ):
            cond["yell_trigger"] = True


# Ordered action inference for effects with no action: first field-set
# present wins. Same order as the legacy if-chain.
_ACTION_INFERENCE_RULES = (
    (("source", "destination"), "move_cards"),
    (("actions",), "sequential"),
    (("opponent_action",), "opponent_action"),
)


def _infer_effect_action(eff):
    if not eff.get("action"):
        for fields, action in _ACTION_INFERENCE_RULES:
            if all(f in eff for f in fields):
                eff["action"] = action
                return


def _fix_both_target_to_self(condition):
    # A `both` comparison target with a named comparison_target is read by the
    # engine as the SELF side; `both` unscoped would count opponent cards too.
    if (
        isinstance(condition, dict)
        and condition.get("target") == "both"
        and condition.get("comparison_target")
    ):
        condition["target"] = "self"


def _stamp_allow_occupied_stage(eff):
    """Q76 rule: a stage-bound move may place on occupied areas.

    P2 fold of the former corpus passes `_fix_self_revival_allow_occupied_
    stage` + `_fix_occupied_stage_by_text`. Both were root-effect stamps:
    (a) discard→stage self-revival (`self_target`), and (b) the printed
    text form 「既にメンバーがいるエリア」 (incl. parenthetical). Root-only,
    exactly as the corpus passes scoped it.
    """
    if eff.get("action") != "move_cards" or eff.get("destination") != "stage":
        return
    if (
        eff.get("source") == "discard"
        and eff.get("self_target") is True
    ):
        eff["allow_occupied_stage"] = True
        return
    text = eff.get("text", "")
    parenthetical = " ".join(eff.get("parenthetical", []) or [])
    if "既にメンバーがいるエリア" in text + parenthetical:
        eff["allow_occupied_stage"] = True


def _fix_primary_negation(eff):
    # FIX 10: Primary effect fixes — negation condition
    pe = eff.get("primary_effect")
    if not isinstance(pe, dict):
        return
    pet = pe.get("text", "") or ""
    # Negation condition from text — extract just the condition part (before first 、after とき)
    if (
        not pe.get("condition")
        and ("ない" in pet or "いない" in pet)
        and "とき" in pet
    ):
        idx = pet.find("とき")
        if idx > 0:
            rest = pet[idx + 2 :]
            comma = rest.find("、")
            if comma > 0:
                neg_text = pet[: idx + 2 + comma]
            else:
                neg_text = pet
        else:
            neg_text = pet
        neg_text = neg_text.rstrip("。")
        neg_cond = {
            "type": "location_condition",
            "location": "revealed_cards",
            "target": "self",
            "text": neg_text,
            "negation": True,
        }
        pe["condition"] = neg_cond
        pe["card_type"] = "card"
        pe.pop("target", None)
    # all:false on single-target primary when parent has all:true
    if eff.get("all") and "all" not in pe and pe.get("count") == 1:
        pe["all"] = False
    # P2 fold: formerly the corpus pass `_fix_primary_effect_trailing_period`.
    if isinstance(pe.get("text"), str) and pe["text"].endswith("。"):
        pe["text"] = pe["text"].rstrip("。")


def _fix_compound_gain_split(eff, cond, t):
    # FIX 12: compound condition → split gain_resource into sequential with two actions
    if not (isinstance(cond, dict) and cond.get("type") == "compound"):
        return
    if eff.get("action") != "gain_resource":
        return
    et = eff.get("text", "") or t
    if ALL_HEART_ICON in et and BLADE_ICON in et:
        blade_count = et.count(BLADE_ICON)
        heart_count = et.count(ALL_HEART_ICON)
        actions = [
            {
                "action": "gain_resource",
                "resource": "blade",
                "count": blade_count,
                "text": et,
            },
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_type": "all",
                "count": heart_count,
                "text": et,
            },
        ]
        make_sequential(eff, actions)
        eff.pop("resource", None)
        eff.pop("count", None)
        # Propagate group_names from condition or any sub-condition
        if isinstance(cond, dict):
            gns = cond.get("group_names")
            if not gns:
                for sc in cond.get("conditions", []):
                    if isinstance(sc, dict) and sc.get("group_names"):
                        gns = sc["group_names"]
                        break
            if gns:
                eff["group_names"] = gns


def _fix_spurious_sequential_change_state(eff):
    # FIX 13: Remove spurious change_state actions inside sequential containers.
    # When _try_implicit_sequential splits "これによりアクティブにしたメンバーと、このメンバーは"
    # the conjunction phrase "これにより...と" is incorrectly parsed as change_state.
    # This pollutes selected_cards with wrong members. Remove the spurious change_state
    # so the subsequent gain_resource with multiple_targets targets correctly.
    if eff.get("action") != "sequential":
        return
    new_actions = []
    for sub in eff.get("actions", []):
        if isinstance(sub, dict) and sub.get("action") == "sequential":
            inner_acts = sub.get("actions", [])
            filtered = [
                a
                for a in inner_acts
                if not (
                    isinstance(a, dict)
                    and a.get("action") == "change_state"
                    and "これにより" in a.get("text", "")
                    and "と" in a.get("text", "")
                )
            ]
            if len(filtered) < len(inner_acts):
                if len(filtered) == 1:
                    new_actions.append(filtered[0])
                else:
                    sub["actions"] = filtered
                    new_actions.append(sub)
            else:
                new_actions.append(sub)
        else:
            new_actions.append(sub)
    if new_actions != eff.get("actions", []):
        eff["actions"] = new_actions


def _fix_auto_condition(ability, eff, t):
    # FIX 13: Auto abilities with no condition — extract from text
    if (
        ability.get("triggers") == "自動"
        and isinstance(eff, dict)
        and not eff.get("condition")
    ):
        for sep in ["とき、", "場合、", "たび、", "なら、"]:
            idx = t.find(sep)
            if idx >= 0:
                ct = t[: idx + 2]
                tc = parse_condition(ct)
                if tc and tc.get("type") not in (None, "custom"):
                    eff["condition"] = copy.deepcopy(tc)
                    break


def _fix_cor_restructure(eff, t):
    """Restructure sequential+そうした場合 into conditional_on_result."""

    # "ウェイト状態のメンバー1人をアクティブにする。これにより相手の…アクティブに
    # した場合、…" — the primary has no explicit owner, so ANY player's waited
    # member may be chosen. Without a target the engine defaults to self and
    # never offers the opponent's members, making the 相手 branch unreachable.
    prim = eff.get("primary_effect")
    rc = eff.get("result_condition")
    if (
        eff.get("action") == "conditional_on_result"
        and isinstance(prim, dict)
        and prim.get("action") == "change_state"
        and not prim.get("target")
        and isinstance(rc, dict)
        and rc.get("target") == "opponent"
    ):
        prim["target"] = "both"

    _acts_pre = eff.get("actions", [])
    _has_blade_heart_seq = (
        eff.get("action") == "sequential"
        and len(_acts_pre) >= 2
        and any(
            a.get("resource") == "blade" for a in _acts_pre if isinstance(a, dict)
        )
        and any(
            a.get("resource") == "heart" for a in _acts_pre if isinstance(a, dict)
        )
    )
    if not (
        eff.get("action") == "sequential"
        and "これにより" in t
        and not _has_blade_heart_seq
    ):
        return
    acts = eff.get("actions", [])
    result_idx = -1
    for i, act in enumerate(acts):
        if isinstance(act, dict):
            c1 = act.get("condition")
            cond_text = c1.get("text", "") if isinstance(c1, dict) else ""
            if "これにより" in cond_text:
                result_idx = i
                break
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*", act_text)
            if m:
                result_idx = i
                break
    if result_idx < 0:
        for i, act in enumerate(acts):
            if not isinstance(act, dict):
                continue
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*(.*)$", act_text)
            if m:
                cond_text = m.group(1)
                action_text = m.group(2)
                cond_dict = {
                    "text": cond_text,
                    "type": "comparison_condition",
                }
                count_m = re.search(r"(\d+)", cond_text)
                if count_m:
                    cond_dict["count"] = as_int(count_m.group(1))
                cond_dict["operator"] = ">="
                if "余剰ハート" in cond_text:
                    cond_dict["resource_type"] = "surplus_heart"
                if cond_dict.get("resource_type"):
                    act["condition"] = cond_dict
                    act["text"] = action_text
                break
    if result_idx < 0:
        return
    if result_idx > 0:
        primary_acts = acts[:result_idx]
        if len(primary_acts) == 1:
            primary = dict(primary_acts[0])
            if "text" not in primary:
                primary["text"] = primary_acts[0].get("text", t)
        else:
            primary = make_sequential(
                {"text": primary_acts[0].get("text", t)},
                [dict(a) for a in primary_acts],
            )
    else:
        primary = {"action": "do_nothing"}
    result_act = acts[result_idx]
    c1 = result_act.get("condition", {})
    result_cond = dict(c1)
    if c1.get("type") == "location_condition":
        result_cond["type"] = "card_count_condition"
        result_cond.pop("locations", None)
        result_cond["source"] = "preceding_moved"
    result_cond.pop("location", None)
    rct = result_cond.get("text", "")
    if "ブレードハートを持たない" in rct or "ブレードハートがない" in rct:
        result_cond["card_property"] = "has_blade_heart"
    if re.search(r"\d+枚以上", rct) or re.search(r"以上", rct):
        if "operator" not in result_cond:
            result_cond["operator"] = ">="
        if "count" not in result_cond:
            result_cond["count"] = 1
    if "source" not in result_cond:
        result_cond["source"] = "preceding_moved"
    _cp = result_cond.get("card_property")
    followup_acts = []
    first_fa = dict(result_act)
    full_text_r = first_fa.get("text", "")
    rct2 = rct
    if rct2 and full_text_r.startswith(rct2):
        action_text = full_text_r[len(rct2) :].lstrip("、").lstrip("。")
        idx = t.find(rct2)
        if idx >= 0 and t[idx + len(rct2) :].lstrip("、，").startswith(
            "さらに"
        ):
            if not action_text.startswith("さらに"):
                action_text = "さらに" + action_text
        first_fa["text"] = action_text
    first_fa.pop("condition", None)
    followup_acts.append(first_fa)
    remaining = acts[result_idx + 1 :]
    _repeat_procedure = None
    if remaining:
        for rem in remaining:
            if isinstance(rem, dict) and rem.get("action") in (
                "repeat_procedure",
            ):
                _repeat_procedure = dict(rem)
            else:
                followup_acts.append(dict(rem))
    if len(followup_acts) == 1:
        followup = followup_acts[0]
    else:
        combined_text = followup_acts[0].get("text", "")
        for fa in followup_acts[1:]:
            ft = fa.get("text", "")
            if ft:
                combined_text = (
                    (combined_text.rstrip("。").rstrip("、")) + "。" + ft
                )
        followup = make_sequential({"text": combined_text}, followup_acts)
        if _cp:
            for _fa in followup_acts:
                _fc = _fa.get("condition", {})
                if isinstance(_fc, dict) and "card_property" not in _fc:
                    if (
                        _fc.get("source") == "preceding_moved"
                        or _fc.get("negation") is not None
                    ):
                        _fc["card_property"] = _cp
    if eff.get("activation_position") and not followup.get(
        "activation_position"
    ):
        followup["activation_position"] = eff["activation_position"]
    if _repeat_procedure:
        _cor = {
            "action": "conditional_on_result",
            "primary_effect": primary,
            "result_condition": result_cond,
            "followup_action": followup,
        }
        _cor_txt = eff.get("text", "")
        if _cor_txt:
            _cor["text"] = _cor_txt
        make_sequential(eff, [_cor, _repeat_procedure])
        for k in ("primary_effect", "result_condition", "followup_action"):
            eff.pop(k, None)
    else:
        eff["action"] = "conditional_on_result"
        eff["primary_effect"] = primary
        eff["result_condition"] = result_cond
        eff["followup_action"] = followup
        eff.pop("actions", None)


def _fix_named_character_exclusion(eff):
    """「「X」以外のメンバー」 is an EXCLUSION, not an inclusion — the generic
    quoted-name extraction put the named character into `characters`
    (read by the engine as "candidates must be X"). Move 「X」以外
    entries to `exclude_characters`. (Former corpus pass, folded into
    `_normalize_parsed_effect` at D65.)"""
    for node in iter_dict_nodes(eff):
        chars = node.get("characters")
        text = node.get("text") or ""
        if not isinstance(chars, list) or not chars:
            continue
        excluded = [c for c in chars if f"「{c}」以外" in text]
        if not excluded:
            continue
        node["exclude_characters"] = excluded
        remaining = [c for c in chars if c not in excluded]
        if remaining:
            node["characters"] = remaining
        else:
            node.pop("characters", None)


def _fix_surplus_heart_per_unit(eff, t):
    """「余剰ハートの{heart02}2つにつき」 counts SURPLUS HEARTS, not energy paid
    for a cost (`_per_unit_count_type` reads 「2つ」 and the wire-enum pass
    would turn 「つ」 into `paid_energy`). Anchor on the reference clause
    BEFORE the first 「につき」 so this cannot fire on a card that merely
    LOSES surplus hearts later in the same sentence. At this point the
    counter is still raw 「つ」; accept the normalised spelling too so the
    fold does not depend on pass ordering. (Former corpus pass, folded
    into `_normalize_parsed_effect` at D66.)"""
    per_clause = (t or "").split("につき", 1)[0]
    if "余剰ハート" in per_clause:
        for node in iter_dict_nodes(eff):
            if not node.get("per_unit"):
                continue
            if node.get("per_unit_type") not in ("つ", "paid_energy"):
                continue
            if not node.get("per_unit_heart_colors"):
                continue
            node["per_unit_type"] = "surplus_heart"


def _fix_score_increase_cap(eff, t):
    """「この能力ではスコアは＋3までしか増えない」 caps the SCORE leg, not the
    leg whose sub-text happens to carry the trailing sentence. The generic
    `N(枚|回|つ)?までしか` pass writes `max_repeats` on whatever action text
    contains the phrase; move it onto the per-unit modify_score (pop and
    re-set is a no-op for cards whose cap already lives there).
    (Former corpus pass, folded at D66.)"""
    if "までしか増えない" in (t or ""):
        cap = None
        for node in iter_dict_nodes(eff):
            if "までしか増えない" in (node.get("text") or "") and isinstance(
                node.get("max_repeats"), int
            ):
                cap = node.pop("max_repeats")
                break
        if cap is not None:
            for node in iter_dict_nodes(eff):
                if node.get("action") == "modify_score" and node.get("per_unit"):
                    node["max_repeats"] = cap
                    break


def _fix_distinct_cost_per_unit(eff, t):
    """「コストの異なるメンバーカード1枚につき」 counts DISTINCT COSTS, not cards.
    The generic per-unit pass emits a plain `under_member` tally, so three
    stacked cards sharing one cost were three units. `per_unit_aggregate`
    is the existing free-form aggregate field; `"distinct_cost"` = number
    of distinct effective costs. Anchor on BOTH the distinctness phrase
    and the under-member zone. (Former corpus pass, folded at D66.)"""
    if "コストの異なる" in (t or "") and "下に置かれている" in (t or ""):
        for node in iter_dict_nodes(eff):
            if not node.get("per_unit"):
                continue
            if node.get("per_unit_type") != "under_member" and node.get("location") != "under_member":
                continue
            node["per_unit_aggregate"] = "distinct_cost"
            # 「メンバーカード」 — a live/energy card stacked here has no cost
            # and must never become a phantom unit.
            node["card_type"] = "member_card"


def _fix_conditional_on_result(eff, t):
    """COR restructuring, then its two former corpus successors in order.

    P2 fold: `_fix_dollchestra_primary_split` and `_fix_surplus_heart_
    revert` were the two corpus passes immediately after this one; both
    are sequenced here so they run on every path (the restructuring's
    early returns must not skip them — they guard on the container shape
    themselves).
    """
    _fix_cor_restructure(eff, t)

    # Former `_fix_dollchestra_primary_split`: a DOLLCHESTRA-type
    # primary_effect (select carrying original_value) splits into
    # sequential [select, modify_cost]. Only fires on a conditional
    # container, i.e. after the restructuring above.
    if eff.get("action") in ("conditional_on_result", "conditional_alternative"):
        pe = eff.get("primary_effect")
        if (
            isinstance(pe, dict)
            and pe.get("action") == "select"
            and pe.get("original_value") is True
        ):
            pe_text = pe.get("text") or ""
            parts = pe_text.split("。")
            if len(parts) >= 2:
                text_select = parts[0]
                text_cost = "。".join(parts[1:]).lstrip("。")
                pe["action"] = "sequential"
                pe["actions"] = [
                    {
                        "text": text_select,
                        "source": pe.get("source"),
                        "count": pe.get("count", 1),
                        "card_type": pe.get("card_type"),
                        "target": pe.get("target"),
                        "group_names": pe.get("group_names"),
                        "action": "select",
                    },
                    {
                        "text": text_cost,
                        "duration": "live_end",
                        "card_type": pe.get("card_type"),
                        "action": "modify_cost",
                        "group_names": pe.get("group_names"),
                        "original_value": True,
                    },
                ]
                for k in ("source", "count", "duration", "card_type", "target"):
                    pe.pop(k, None)

    # Former `_fix_surplus_heart_revert`: revert over-eager
    # conditional_on_result to sequential (surplus_heart), keeping the
    # result_condition as a condition on the followup_action.
    if eff.get("action") == "conditional_on_result":
        pe = eff.get("primary_effect", {})
        if isinstance(pe, dict) and pe.get("resource") == "surplus_heart":
            actions = [pe]
            fa = eff.get("followup_action")
            rc = eff.get("result_condition")
            if isinstance(fa, dict):
                if isinstance(rc, dict):
                    fa["condition"] = rc
                actions.append(fa)
            if actions:
                make_sequential(eff, actions)
                eff.pop("primary_effect", None)
                eff.pop("result_condition", None)
                eff.pop("followup_action", None)

    # Former `_fix_cor_followup_self_cost_pass`: self_cost on a
    # このメンバー change_state inside a conditional_on_result. FIX 9b in
    # `_apply_recursive_fixes` runs before COR restructuring creates the
    # followup_action, so this stamps it last, once the structure is final
    # (including sequential-wrapped CORs).
    def _stamp_self_cost(cor_eff):
        fa = cor_eff.get("followup_action")
        if isinstance(fa, dict) and fa.get("action") == "change_state":
            if "このメンバー" in fa.get("text", ""):
                if fa.get("self_cost") is None:
                    fa["self_cost"] = True

    if eff.get("action") == "conditional_on_result":
        _stamp_self_cost(eff)
    elif eff.get("action") == "sequential":
        for act in eff.get("actions", []):
            if isinstance(act, dict) and act.get("action") == "conditional_on_result":
                _stamp_self_cost(act)

    # Former corpus pass `_fix_propagate_context`: re-propagate inherited
    # context over the restructured tree (the parse-time pass in
    # `_apply_recursive_fixes` ran before COR created this shape).
    _propagate_context(eff, t=t, eff_root=eff)

    # `_fix_named_character_exclusion` folded into
    # `_normalize_parsed_effect` (D65): it runs there, after
    # enrich_characters, on the same nodes this wrapper used to visit.

    # `_fix_surplus_heart_per_unit`, `_fix_score_increase_cap` and
    # `_fix_distinct_cost_per_unit` folded into
    # `_normalize_parsed_effect` as src1 steps (D66).

    # Former corpus pass `_fix_cost_waited_delayed_restriction`:
    # 「これによりウェイトにしたメンバーは、次のターンのアクティブフェイズに
    # アクティブしない」 is a RESTRICTION on the members the COST already
    # waited — not a second wait. The clause splitter reads the anaphora as
    # a fresh change_state target; rewrite that bogus pair into the single
    # sibling restriction tagged anaphora=cost_waited. Anchored on BOTH the
    # anaphora phrase and the delayed-restriction wording.
    if "これによりウェイトにしたメンバー" in (t or "") and "アクティブフェイズにアクティブしない" in (t or ""):

        def _rewrite_cost_waited(container):
            for key in ("actions", "options"):
                items = container.get(key)
                if not isinstance(items, list):
                    continue
                for idx, node in enumerate(items):
                    if not isinstance(node, dict):
                        continue
                    subs = node.get("actions")
                    if (
                        node.get("action") == "sequential"
                        and isinstance(subs, list)
                        and len(subs) == 2
                    ):
                        first, second = subs
                        if (
                            isinstance(first, dict)
                            and isinstance(second, dict)
                            and first.get("action") == "change_state"
                            and "これによりウェイトにしたメンバー" in (first.get("text") or "")
                            and second.get("action") == "restriction"
                            and second.get("restriction_type") == "cannot_activate"
                        ):
                            replacement = dict(second)
                            # `count` described the bogus wait, not the restriction.
                            replacement.pop("count", None)
                            replacement["anaphora"] = "cost_waited"
                            replacement["text"] = (
                                "これによりウェイトにしたメンバーは、"
                                "次のターンのアクティブフェイズにアクティブしない"
                            )
                            items[idx] = replacement
                            continue
                    _rewrite_cost_waited(node)

        _rewrite_cost_waited(eff)

    # Former corpus pass `_fix_single_member_cost_pick_without_target`:
    # 「『DOLLCHESTRA』のメンバー1人のコストを＋５する」 names ONE member but
    # carries no 「自分の」, so `target` stays absent — and
    # `_insert_implicit_single_member_cost_pick` requires `target == "self"`.
    # Fill the implied "your own stage" target on the exact structural shape,
    # then re-run the pick insertion (idempotent).
    def _visit_single_member_pick(node):
        if isinstance(node, dict):
            for child in node.get("actions") or []:
                if not isinstance(child, dict):
                    continue
                if (
                    child.get("action") == "modify_cost"
                    and child.get("count") == 1
                    and not child.get("target")
                    and not child.get("self_target")
                    and not child.get("per_unit")
                    and child.get("card_type") == "member_card"
                    and (child.get("group_names") or child.get("characters"))
                    and "1人" in (child.get("text") or "")
                ):
                    child["target"] = "self"
            for value in node.values():
                _visit_single_member_pick(value)
        elif isinstance(node, list):
            for item in node:
                _visit_single_member_pick(item)

    _visit_single_member_pick(eff)
    _insert_implicit_single_member_cost_pick(eff)

    # Former corpus pass `_fix_member_with_energy_under_per_unit`:
    # 「エネルギーカードが下にある…メンバー1人につき」 counts MEMBERS HOLDING an
    # energy card — a unit no existing `per_unit_type` expressed. It parsed to
    # `per_unit_type: "member"` plus `card_type: "energy_card"` (the drawn
    # cards' filter) — retag here, where the unit is set, and drop both
    # misleading fields. Narrow on purpose: requires 「エネルギーカードが
    # 下にある」 AND 「人につき」 in the same ability text; the other cards
    # printing 「エネルギーカードが下にある」 use it as a CONDITION and must
    # not be touched. (A pure parse-handler fold is not possible here:
    # `card_type` is stamped by `_per_unit_filters` after
    # `_per_unit_count_type`, and the gain `location` even later.)
    if "エネルギーカードが下にある" in (t or "") and "人につき" in (t or ""):

        def _visit_energy_under(node):
            if isinstance(node, dict):
                # `per_unit_type` still holds the PRINTED counter at this
                # point (`"人"` here, normalised to `"member"` by a later
                # pass), so the guard must not name the engine's spelling —
                # the text anchor plus `card_type: "energy_card"` already
                # pin this to the one clause shape that exists in the corpus.
                if node.get("per_unit") and node.get("card_type") == "energy_card":
                    node["per_unit_type"] = "member_with_energy_under"
                    # The card_type was the UNIT's filter, never the drawn card's.
                    node.pop("card_type", None)
                    # On a GAIN the clause's 「自分のステージにいる」 also lands
                    # as a `location`, and `calculate_gain_multiplier` prefers
                    # `location` over `per_unit_type` (優木せつ菜). Drop it
                    # here, where the unit is retagged, so the printed unit wins.
                    if node.get("action") == "gain_resource":
                        node.pop("location", None)
                for value in node.values():
                    _visit_energy_under(value)
            elif isinstance(node, list):
                for item in node:
                    _visit_energy_under(item)

        _visit_energy_under(eff)

    # Former corpus pass `_fix_revealed_to_bottom_then_look`: the revealed
    # COST card goes to the deck bottom, then look N. The generic rule fused
    # 「これにより公開したカードを…一番下に置く」 into the look_action as
    # move_cards {deck_top → deck_bottom}, so the looked-at cards were
    # physically reordered and the select saw an empty looked_at pool. Split
    # into an explicit selected_cards → deck_bottom move followed by a plain
    # look_at + the shipped select. Look count read from the fused
    # look_action (the old bp8 guard's 「5枚見る」 text needle was the only
    # card-specific part).
    if "これにより公開したカードを自分のデッキの一番下に置く" in (t or ""):
        if eff.get("action") == "look_and_select":
            _look_action = eff.get("look_action") or {}
            _select_action = eff.get("select_action")
            if (
                _look_action.get("action") == "move_cards"
                and _look_action.get("source") == "deck_top"
                and isinstance(_select_action, dict)
            ):
                _look_n = _look_action.get("count", 5)
                _move = {
                    "action": "move_cards",
                    "source": "selected_cards",
                    "destination": "deck_bottom",
                    "count": 1,
                    "card_type": "card",
                    "text": "これにより公開したカードを自分のデッキの一番下に置く",
                }
                _look = {
                    "action": "look_at",
                    "source": "deck_top",
                    "count": _look_n,
                    "target": "self",
                    "text": f"自分のデッキの上からカードを{_look_n}枚見る",
                }
                _tail = {
                    k: v
                    for k, v in eff.items()
                    if k not in ("action", "text", "look_action", "select_action")
                }
                _follow = {
                    "action": "look_and_select",
                    "look_action": _look,
                    "select_action": _select_action,
                }
                _follow.update(_tail)
                eff.clear()
                eff["action"] = "sequential"
                eff["text"] = (
                    f"これにより公開したカードをデッキの一番下に置く。"
                    f"その後、自分のデッキの上からカードを{_look_n}枚見る"
                )
                eff["actions"] = [_move, _follow]

    # Former corpus pass `_fix_different_name_selected_exclusion`:
    # 「そのメンバーと名前の異なるメンバー1人につき」 is not `distinct`
    # (that dedupes the OPPONENT's members and leaves the blades on the
    # opponent's side). The printed recipient is the SELECTED member; the
    # exclusion is the selected member's NAME. Stays at corpus position —
    # a normalize-time fold into `_clean_gain_resource` would also pop the
    # propagated top-level `group_names` (the reverted sunny-day attempt).
    if "そのメンバーと名前の異なるメンバー1人につき" in (t or ""):
        if eff.get("action") == "sequential":
            for _node in eff.get("actions") or []:
                if (
                    isinstance(_node, dict)
                    and _node.get("action") == "gain_resource"
                    and _node.get("resource") == "blade"
                    and _node.get("per_unit")
                ):
                    _node["exclude_by_name_source"] = "selected"
                    _node["target_from_selection"] = True
                    _node.pop("distinct", None)
                    _node.pop("group_names", None)

    # Former corpus pass `_fix_chosen_colour_absence_gate`:
    # 「それらのメンバーが持つハートの中にその色のハートがない場合」. The chosen
    # colour is produced at runtime by `specify_heart_color`, so the generic
    # negation came out as a colourless "no members on stage" gate. Tag the
    # arm with `no_heart_color_from_choice`; the group bound is read from
    # the arm being replaced.
    if "それらのメンバーが持つハートの中にその色のハートがない場合" in (t or ""):
        if eff.get("action") == "sequential":
            _actions = eff.get("actions") or []
            if len(_actions) >= 2 and _actions[0].get("action") == "specify_heart_color":
                _payoff = _actions[1]
                _cond = _payoff.get("condition")
                if isinstance(_cond, dict) and _cond.get("type") == "compound":
                    _arms = _cond.get("conditions") or []
                    if len(_arms) >= 2:
                        _arms[1] = {
                            "text": _arms[1].get(
                                "text",
                                "それらのメンバーが持つハートの中にその色のハートがない場合",
                            ),
                            "type": "card_count_condition",
                            "target": "self",
                            "location": "stage",
                            "card_type": "member_card",
                            "group_names": _arms[1].get("group_names", ["虹ヶ咲"]),
                            "count": 1,
                            "operator": ">=",
                            "no_heart_color_from_choice": True,
                        }

    # Former corpus pass `_fix_included_heart_colors_intersection`:
    # 「含まれるハートの色1つにつき」 is a set intersection. The `つ →
    # paid_energy` alias made the reduction count energy cards, and the
    # `location_condition{all:true}` had no colour-inclusion meaning. Gate
    # on the moved member's colour set being a subset of the stage set and
    # count the included colours as the per-unit.
    if "その含まれるハートの色1つにつき" in (t or "") and "すべて含まれる場合" in (t or ""):
        if eff.get("action") == "conditional_on_result":
            _follow = eff.get("followup_action")
            _cond = eff.get("result_condition")
            if (
                isinstance(_follow, dict)
                and _follow.get("action") == "modify_required_hearts"
                and isinstance(_cond, dict)
            ):
                eff["result_condition"] = {
                    "text": _cond.get("text", ""),
                    "type": "compound",
                    "operator": "and",
                    "conditions": [
                        _cond,
                        {
                            "text": "そのメンバーカードが持つハートの色が、自分のステージにいるすべてのメンバーが持つハートの色の中にすべて含まれる場合",
                            "type": "card_count_condition",
                            "source": "preceding_moved",
                            "target": "self",
                            "all_moved_heart_colors_included": True,
                        },
                    ],
                }
                _follow["per_unit_type"] = "included_heart_colors"
                _follow.pop("condition", None)
                _follow.pop("group_names", None)


def _fix_conditional_on_result_pass(ability, eff, t):
    """_repair_corpus entry with the uniform (ability, effect, text) signature."""
    _fix_conditional_on_result(eff, t)


# Corpus-repair passes live in parser_corpus.py (P3 extraction);
# imported at top. THIS tuple is the execution-order contract — the one
# place the order is readable (`parser.py --list-rules` prints it).
# Order is load-bearing where a later pass reads structure an earlier
# pass produced; every pass must also be a no-op on abilities it does
# not match. The first entry is finalize-local (wrapped by
# _fix_conditional_on_result_pass above); the rest are corpus passes.


_CORPUS_FIXES = (
    _fix_conditional_on_result_pass,
    _fix_selected_vs_self_or_gate,
    _fix_chosen_heart_or_look_choice,
    _fix_cost_moved_live_two_legs,
    _fix_selected_member_superlatives,
    _fix_heart_recolour_changed_gate,
)


def _repair_corpus(data: Dict[str, Any]) -> None:
    """Post-processing: recursive fixes, action inference & engine compat fixes, post-hoc fixes."""
    _apply_recursive_fixes(data["unique_abilities"])

    for ability in data["unique_abilities"]:
        eff = ability.get("effect")
        if not isinstance(eff, dict):
            continue
        t = ability.get("triggerless_text", "")
        for fix in _CORPUS_FIXES:
            fix(ability, eff, t)

    # Card-specific post-hoc fixes (e.g. PL!S-bp2-008 gain_ability) live in
    # card_overrides.py and are applied by the pipeline.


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


# Validation tables + _validate_effect moved to parser_validate.py (P3).



