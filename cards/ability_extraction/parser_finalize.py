"""Finalization helpers A for ability_extraction (P3 extraction, D58).

Leaf module: imports parser_utils / parser_text / parser_defaults /
parser_walk / parser_fields only, plus bind()-injected entries from
parser.py (parse_ability/parse_effect/_normalize_parsed_effect and the
condition-handler helpers _card_property_from_icons /
_check_ability_gain_from_text / _mark_activated_this_turn). Band moved
line-identical from parser.py (post-_normalize_parsed_effect helpers
through _propagate_context's predecessor).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    as_int,
    as_int_mixed,
    iter_dict_nodes,
    normalize_fullwidth_digits,
)
from parser_text import _is_real_action, _strip_icon_annotations, extract_location
from parser_defaults import _fill_defaults
from parser_walk import _own_clause_text
from parser_fields import _quoted_names

parse_ability = None
parse_effect = None
_normalize_parsed_effect = None
_card_property_from_icons = None
_check_ability_gain_from_text = None
_mark_activated_this_turn = None


def bind(
    *,
    parse_ability_fn,
    parse_effect_fn,
    normalize_parsed_effect_fn,
    card_property_from_icons_fn,
    check_ability_gain_from_text_fn,
    mark_activated_this_turn_fn,
):
    """Inject parser.py's entries/helpers. Called once, at import,
    after _normalize_parsed_effect exists."""
    global parse_ability, parse_effect, _normalize_parsed_effect
    global _card_property_from_icons, _check_ability_gain_from_text
    global _mark_activated_this_turn
    parse_ability = parse_ability_fn
    parse_effect = parse_effect_fn
    _normalize_parsed_effect = normalize_parsed_effect_fn
    _card_property_from_icons = card_property_from_icons_fn
    _check_ability_gain_from_text = check_ability_gain_from_text_fn
    _mark_activated_this_turn = mark_activated_this_turn_fn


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

