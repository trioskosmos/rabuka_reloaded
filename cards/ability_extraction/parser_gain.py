"""Collapse + gain-ability finalization helpers (A9 split, D82).

Leaf module: imports parser_utils / parser_text only, plus
lazy-delegate _card_property_from_icons / parse_effect from
parser.py (X12). Band moved verbatim from parser_finalize.py
(position-change collapse, elided-condition location propagation,
gain_ability target unleak, count-as-multiple typing, replacement-
appearance typing, gained-effect enrichment). parser_finalize
re-exports these names so parser.py wiring is unchanged.
"""

import re

from parser_utils import (
    as_int_mixed,
    iter_dict_nodes,
    normalize_fullwidth_digits,
)
from parser_text import (
    _is_real_action,
    extract_location,
)

def _card_property_from_icons(*args, **kwargs):
    """Lazy delegate to parser.py's _card_property_from_icons (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import _card_property_from_icons as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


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
            # X15: typed form of the Q326 baton-discount sniff — the
            # engine's constant-cost pass reads this field instead of
            # re-matching 「コストにN足した値」 in the gained text.
            if gained.get("action") == "play_baton_touch":
                m = re.search(r"コストに(\d+)足した", gained.get("text") or "")
                if m:
                    gained["baton_discount_bonus"] = int(m.group(1))
            node["gained_effect"] = gained
