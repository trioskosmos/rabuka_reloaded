"""
Regression gate for the parser defects in docs/PARSER_DEFECTS.md.

Each test names the card whose printed text and `abilities.json` disagreed, and
asserts the parse now matches the print. These are deliberately card-specific
rather than corpus-wide invariants: the invariant tests in
test_ability_invariants.py police general shape, while a defect here is a rule
ordering or key-propagation slip that only a named card reproduces. A general
invariant written for them would either be too weak to catch the slip or too
strong, and would start failing on unrelated cards.

Run:  python cards/ability_extraction/tests/test_parser_defects.py
"""

import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

_here = Path(__file__).resolve()
ABILITIES_JSON = None
for _parent in _here.parents:
    _candidate = _parent / "abilities.json"
    if _candidate.exists():
        ABILITIES_JSON = _candidate
        break
assert ABILITIES_JSON is not None, f"could not locate cards/abilities.json from {_here}"


def walk_nodes(obj):
    """Yield every dict node in the tree."""
    if isinstance(obj, dict):
        yield obj
        for v in obj.values():
            yield from walk_nodes(v)
    elif isinstance(obj, list):
        for item in obj:
            yield from walk_nodes(item)


def load():
    return json.loads(ABILITIES_JSON.read_text(encoding="utf-8"))


def abilities_for(data, card_prefix):
    """Every unique ability referencing a card whose id starts with `card_prefix`.

    Card ids carry a rarity suffix (PL!S-bp7-003-P, -P＋, -R, -R＋) that the
    defect notes write inconsistently, so match on the printed prefix.
    """
    out = []
    for u in data["unique_abilities"]:
        if any(c.split(" ")[0].startswith(card_prefix) for c in (u.get("cards") or [])):
            out.append(u)
    return out


def nodes_for(data, card_prefix):
    for u in abilities_for(data, card_prefix):
        yield from walk_nodes(u.get("effect"))


# ─── D1: a restriction's target must not be read off 「効果によっては」 ───


def test_d1_cannot_wait_by_effect_targets_self():
    """PL!S-bp7-003-P 松浦果南 protects HER OWN Aqours members.

    「…自分のステージにいる…『Aqours』のメンバーは、相手の効果によってはウェイトしない。」
    「相手の効果によっては」 modifies the verb ("because of the opponent's
    effects"); it is not the restriction's target. Reading a target off it
    granted the immunity to the opponent — the exact inverse of the print.
    """
    data = load()
    found = []
    for node in nodes_for(data, "PL!S-bp7-003-P"):
        if node.get("restriction_type") != "cannot_wait_by_effect":
            continue
        found.append(node)
        assert node.get("target") == "self", (
            "cannot_wait_by_effect must target self; the 「相手の効果によっては」 "
            f"phrase is a verb modifier, not a target. Got {node.get('target')!r}"
        )
    assert found, "expected a cannot_wait_by_effect restriction on PL!S-bp7-003-P"


# ─── D2: 「すべて」 must survive onto a 「その後」 follow-up ───


def test_d2_all_quantifier_survives_followup():
    """LL-bp4-001 taps ALL matching members, not 3.

    The clause 「…ブレードが3つ以下のメンバーをすべてウェイトにする」 states a
    blade bound, not a count. The parse used to emit `count: 3` and drop
    `all`, so it tapped exactly three members.
    """
    data = load()
    checked = 0
    for node in nodes_for(data, "LL-bp4-001"):
        if node.get("state_change") != "wait" or node.get("blade_limit") != 3:
            continue
        text = node.get("text", "")
        if "すべて" not in text:
            continue
        checked += 1
        assert node.get("all") is True, (
            "a 「…をすべてウェイトにする」 clause with a blade bound must carry "
            f"all=true, not a count. Got {json.dumps(node, ensure_ascii=False)}"
        )
        assert node.get("count") is None, (
            "the blade bound is blade_limit, not a member count: "
            f"{json.dumps(node, ensure_ascii=False)}"
        )
    assert checked, "expected the all-members blade-bounded wait on LL-bp4-001"


# ─── D4: an effect must not inherit its condition's area and names ───


def test_d4_effect_does_not_inherit_condition_context():
    """PL!-pb2-042-L PSYCHIC FIRE taps any low-heart opponent member.

    The effect clause 「相手のステージにいる…ハートの数が4つ以下のメンバー1人を
    ウェイトにする」 names no position and no characters. The parse leaked
    `position: center` and three quoted character names from the gating
    condition, restricting it to centre-area members of those three.
    """
    data = load()
    checked = 0
    for node in nodes_for(data, "PL!-pb2-042-L"):
        if node.get("state_change") != "wait":
            continue
        checked += 1
        assert not node.get("characters"), (
            "effect inherited character names from its condition: "
            f"{json.dumps(node, ensure_ascii=False)}"
        )
        assert node.get("position") is None, (
            "effect inherited a position from its condition: "
            f"{json.dumps(node, ensure_ascii=False)}"
        )
    assert checked, "expected the wait effect on PL!-pb2-042-L"


# ─── D5: a comparison operator with no bound left is always a parse artefact ───


def test_d5_no_dangling_cost_limit_operator():
    """A `cost_limit_operator` needs a bound to compare against.

    PL!S-pb1-013-N 黒澤ダイヤ leaked a bare `">="` from 「必要ハートにheart04を
    2以上含む」 with no `cost_limit`, which can never be compared.

    A dynamic bound counts: `cost_reference` names another card as the threshold
    (PL!N-bp1-008-P 「これにより控え室に置いたメンバーカードより、コストの低い…」 →
    `cost_reference: previous_moved_card` + `cost_limit_operator: "<"`), and
    `effects/mod.rs` resolves that pair explicitly. So the operator is only
    dangling when neither a numeric bound nor a reference is present.
    """
    data = load()
    bad = []
    for u in data["unique_abilities"]:
        for node in walk_nodes(u.get("effect")):
            if node.get("cost_limit_operator") is None:
                continue
            if node.get("cost_limit") is None and not node.get("cost_reference"):
                bad.append((u.get("cards", [""])[0], node.get("cost_limit_operator")))
    assert not bad, (
        "cost_limit_operator needs a cost_limit or a cost_reference to compare "
        f"against; drop it when neither is present: {bad[:5]}"
    )


# ─── D6: a 「代わりに」 alternative borrows its main condition's card property ───


def test_d6_alternative_condition_inherits_card_property():
    """PL!-pb1-004-P 園田海未 needs a score icon for the +2 tier too.

    「自分の成功ライブカード置き場にスコアを持つ『μ's』のカードが1枚ある場合…
    2枚以上ある場合、代わりに+2」 — 「2枚以上ある場合」 names no property of its
    own, so the alternative must test the same score-icon set. Without it two
    μ's cards with no score icon granted +2.
    """
    data = load()
    checked = 0
    for u in abilities_for(data, "PL!-pb1-004-P"):
        for node in walk_nodes(u.get("effect")):
            main = node.get("condition")
            alt = node.get("alternative_condition")
            if not isinstance(main, dict) or not isinstance(alt, dict):
                continue
            if not main.get("card_property"):
                continue
            checked += 1
            assert alt.get("card_property") == main.get("card_property"), (
                "a shorthand 「代わりに」 alternative condition must borrow the main "
                "condition's card_property; it states none of its own. "
                f"main={json.dumps(main, ensure_ascii=False)} "
                f"alt={json.dumps(alt, ensure_ascii=False)}"
            )
    assert checked, "expected a conditional_alternative with a card_property on PL!-pb1-004-P"


# ─── D7: OR branches of one clause share the clause's zone/owner/type ───


# ─── D3: an 「追加コスト」 with a 「か」 is a cost CHOICE, not two effect steps ───


def test_d3_additional_cost_choice_is_a_cost_not_effect_steps():
    """PL!-pb2-012-P＋: pay EITHER 2 hand cards OR 2 Printemps members.

    「このメンバーをウェイトにする：この能力を起動するための追加コストとして、手札を2枚
    控え室に置くか、『Printemps』のメンバーを2人ウェイトにする」 — the 追加コスト clause is
    a second COST, and its 「か」 is a choice. It arrived as the first leg of a
    `sequential` inside the effect, which was wrong twice over: it ran as an effect
    step rather than as part of paying for the activation, and the 「か」 became a
    sequence so the player had to pay BOTH payments.
    """
    data = load()
    found = 0
    for u in data["unique_abilities"]:
        text = u.get("triggerless_text") or ""
        if "追加コスト" not in text:
            continue
        found += 1
        cost = u.get("cost")
        effect = u.get("effect")
        assert isinstance(cost, dict), (
            "the 追加コスト clause must land in `cost`, not the effect: "
            f"{json.dumps(u, ensure_ascii=False)[:400]}"
        )
        assert cost.get("type") == "sequential_cost", (
            "the declared cost and the additional cost are two payments: "
            f"{json.dumps(cost, ensure_ascii=False)}"
        )
        steps = cost.get("costs") or []
        assert len(steps) == 2, f"expected 2 cost steps, got {len(steps)}: {steps!r}"
        assert steps[0].get("state_change") == "wait", (
            "step 1 is the declared 「このメンバーをウェイトにする」: "
            f"{json.dumps(steps[0], ensure_ascii=False)}"
        )
        choice = steps[1]
        assert choice.get("type") == "choice_condition", (
            "step 2 must be the CHOICE between two payments, so the 「か」 is not read as a "
            f"sequence: {json.dumps(choice, ensure_ascii=False)}"
        )
        options = choice.get("options") or []
        assert len(options) == 2, f"two printed payment options, got {options!r}"
        assert "控え室" in (options[0].get("text") or ""), (
            f"option 1 is the hand discard: {options[0]!r}"
        )
        assert "ウェイト" in (options[1].get("text") or ""), (
            f"option 2 is the member wait: {options[1]!r}"
        )
        # The two payments must not survive anywhere in the effect as steps.
        assert not isinstance(effect, dict) or effect.get("action") != "sequential", (
            "the effect must be the recover step alone; the payment options must not be "
            f"effect steps any more: {json.dumps(effect, ensure_ascii=False)[:300]}"
        )
    assert found, "expected the 追加コスト ability on PL!-pb2-012-P＋"


def test_d7_or_branches_share_zone_owner_and_card_type():
    """PL!-pb2-037-L: 「すべて『BiBi』」 is about the revealed member cards.

    「エールにより公開された自分のメンバーカードがすべて『Printemps』か、すべて
    『lily white』か、すべて『BiBi』のいずれかの場合」 — only the first leg parsed
    with a zone, so branches 2/3 degraded to "a BiBi exists anywhere".
    """
    data = load()
    checked = 0
    for node in nodes_for(data, "PL!-pb2-037-L"):
        if node.get("type") not in ("or_condition", "compound"):
            continue
        legs = [c for c in (node.get("conditions") or []) if isinstance(c, dict)]
        if len(legs) < 2 or not any(leg.get("group_names") for leg in legs):
            continue
        for key in ("location", "target", "card_type"):
            donor = next((leg.get(key) for leg in legs if leg.get(key)), None)
            if donor is None:
                continue
            checked += 1
            for leg in legs:
                assert leg.get(key) == donor, (
                    f"OR leg is missing {key}={donor!r} and would read as 'anywhere': "
                    f"{json.dumps(leg, ensure_ascii=False)}"
                )
    assert checked, "expected a grouped or_condition on PL!-pb2-037-L"


# ─── D12: a duration must not leak past the sentence that printed it ───


def test_d12_score_tier_does_not_inherit_duration():
    """PL!-bp5-021-L SUNNY DAY SONG: only the tier that printed it is scoped.

    「…2人以上いる場合、さらに…は、ライブ終了時まで、heart03を得る。3人以上おり、
    かつそれぞれ名前が異なる場合、さらにこのカードのスコアを＋１する。」 — the third
    tier prints no 「ライブ終了時まで」, so its modify_score must not carry
    duration=live_end. The structurally identical sibling PL!-bp4-021 emits no
    duration on its score tier either. The second tier, which DOES print it, must
    keep it.
    """
    data = load()
    scoped = unscoped = 0
    for u in abilities_for(data, "PL!-bp5-021-L"):
        for node in walk_nodes(u.get("effect")):
            if node.get("action") == "gain_resource" and node.get("resource") == "heart":
                if node.get("duration") == "live_end":
                    scoped += 1
            if node.get("action") == "modify_score":
                unscoped += 1
                assert node.get("duration") != "live_end", (
                    "the third tier 「さらにこのカードのスコアを＋１する」 prints no "
                    "ライブ終了時まで; its duration leaked in from the previous sentence: "
                    f"{json.dumps(node, ensure_ascii=False)}"
                )
    assert scoped == 1 and unscoped == 1, (scoped, unscoped)


def test_d12_same_action_repeat_keeps_duration():
    """PL!N-bp3-011-P: 「…についても同じことを行う」 repeats the scoped gain.

    A D12 fix that simply dropped every cross-sentence duration would wrongly strip
    this one: the repeat re-grants the very blade the first clause grants until live
    end. Both gains must stay live_end-scoped.
    """
    data = load()
    gains = 0
    for u in abilities_for(data, "PL!N-bp3-011-P"):
        for node in walk_nodes(u.get("effect")):
            if node.get("action") == "gain_resource" and node.get("resource") == "blade":
                gains += 1
                assert node.get("duration") == "live_end", (
                    "the 「同じことを行う」 repeat re-grants the live-end-scoped blade: "
                    f"{json.dumps(node, ensure_ascii=False)}"
                )
    assert gains == 2, gains


# ─── D17: 「…メンバー1人のコストを＋N」 needs the pick its 「1人」 prints ───


def test_d17_single_member_cost_emits_its_pick():
    """PL!HS-bp6-010-R 村野さやか must pick the member it boosts.

    「…自分のステージにいる『DOLLCHESTRA』のメンバー1人のコストを＋５する」 names ONE
    chosen stage member, but (unlike the sibling PL!HS-bp5-005 「…メンバー1人を選ぶ」)
    it has no 「選ぶ」 verb, so the parser emitted only the modify_cost and the
    engine then added +5 to EVERY DOLLCHESTRA member on stage. The pick the printed
    「1人」 demands must immediately precede the boost, filtered to the same group.
    """
    data = load()
    checked = 0
    for u in abilities_for(data, "PL!HS-bp6-010"):
        effect = u.get("effect")
        actions = effect.get("actions") if isinstance(effect, dict) else None
        if not actions:
            continue
        idx = next(
            (i for i, a in enumerate(actions) if a.get("action") == "modify_cost"),
            None,
        )
        assert idx is not None, "expected the cost-boost modify_cost"
        checked += 1
        assert idx > 0 and actions[idx - 1].get("action") == "select", (
            "「…メンバー1人のコストを＋５する」 prints a pick that must immediately "
            f"precede the cost boost: {json.dumps(actions, ensure_ascii=False)}"
        )
        pick = actions[idx - 1]
        assert pick.get("count") == 1, pick
        assert pick.get("group_names") == ["DOLLCHESTRA"], pick
        assert pick.get("card_type") == "member_card", pick
        assert pick.get("source") == "stage", pick
        assert pick.get("target") == "self", pick
        mod = actions[idx]
        assert mod.get("operation") == "add" and mod.get("value") == 5, mod
    assert checked, "expected the DOLLCHESTRA single-member cost boost on PL!HS-bp6-010"


def test_d17_no_pick_inserted_for_self_target_cost_boost():
    """The sibling 「このメンバーのコストを＋N」 is self_target and gets no pick.

    Guards the D17 insertion against over-firing: 村野さやか PL!HS-bp6-005 family
    prints 「このメンバーのコストを＋Nする」 with no 「1人」, so no `select` may be
    inserted before its modify_cost.
    """
    data = load()
    bad = []
    for u in data["unique_abilities"]:
        effect = u.get("effect")
        actions = effect.get("actions") if isinstance(effect, dict) else None
        if not isinstance(actions, list):
            continue
        for i in range(1, len(actions)):
            prev, cur = actions[i - 1], actions[i]
            if (
                isinstance(cur, dict)
                and cur.get("action") == "modify_cost"
                and cur.get("self_target")
                and isinstance(prev, dict)
                and prev.get("action") == "select"
            ):
                bad.append((u.get("cards", [""])[0], cur.get("text")))
    assert not bad, f"self_target cost boosts must not gain a pick: {bad[:5]}"


# ─── D18: グループ名が異なる is a group condition, not a name-distinct retrieval ───


def test_d18_group_distinct_option_does_not_set_card_name_distinct():
    """PL!N-bp5-011-AR ミア・テイラー option 2: グループ名が異なる ≠ distinct card_name.

    「自分の控え室にグループ名が異なるライブカードが3枚以上ある場合、自分の控え室から
    ライブカードを2枚手札に加える。」 — the group-distinct reading is the CONDITION; the
    retrieval itself prints no name restriction. `_post_fix_cost_and_select` matched the
    bare 「名が異なる」 inside 「グルー**プ名が異なる**」 and stamped `distinct: card_name`
    on the move, which the engine's move path uses to dedupe the retrieved pair by name.
    Option 1 (カード名が異なる) legitimately keeps its card_name distinct.
    """
    data = load()
    checked = 0
    for u in abilities_for(data, "PL!N-bp5-011-AR"):
        eff = u.get("effect")
        opts = eff.get("options") if isinstance(eff, dict) else None
        if not opts:
            continue
        for opt in opts:
            text = opt.get("text", "")
            if opt.get("action") != "move_cards" or "ライブカードを" not in text:
                continue
            checked += 1
            if "グループ名が異なる" in text:
                assert opt.get("distinct") != "card_name", (
                    "グループ名が異なる is a group-distinct CONDITION, not a name "
                    "restriction on the retrieval: "
                    f"{json.dumps(opt, ensure_ascii=False)}"
                )
                assert (
                    (opt.get("condition") or {}).get("group_reference")
                    == "different_group_names"
                ), opt.get("condition")
            elif "カード名が異なる" in text:
                assert opt.get("distinct") == "card_name", (
                    "カード名が異なる must still set distinct=card_name: "
                    f"{json.dumps(opt, ensure_ascii=False)}"
                )
    assert checked == 2, checked


def test_d18_no_group_distinct_clause_ever_sets_card_name_distinct():
    """No node may pair a グループ名が異なる clause with `distinct: card_name`.

    The bare-substring match would fire on any 「…名が異なる」 that is not a
    card-name clause; this pins that the whole corpus stays clean.
    """
    data = load()
    bad = []
    for u in data["unique_abilities"]:
        for root in (u.get("effect"), u.get("cost")):
            for node in walk_nodes(root):
                text = node.get("text")
                if not isinstance(text, str):
                    continue
                if "グループ名が異なる" in text and node.get("distinct") == "card_name":
                    bad.append((u.get("cards", [""])[0], text))
    assert not bad, (
        "a グループ名が異なる clause wrongly stamped distinct=card_name: " f"{bad[:5]}"
    )


# ─── D19: an AとB move split must inherit the parent's up-to (まで) flag ───


def _typed_split_subs(u, needle):
    """The per-card-type sub-moves of the 「AとB」 split whose parent text carries `needle`."""
    for root in (u.get("effect"), u.get("cost")):
        for node in walk_nodes(root):
            if node.get("action") != "sequential":
                continue
            if needle not in (node.get("text") or ""):
                continue
            subs = [s for s in (node.get("actions") or []) if isinstance(s, dict)]
            if len(subs) >= 2 and all(s.get("action") == "move_cards" for s in subs):
                return subs
    return None


def test_d19_typed_card_split_inherits_parent_max_flag():
    """PL!HS-pb1-020-N 百生吟子: 「…1枚と…1枚を手札に加える」 is a mandatory one-of-each.

    `_expand_typed_card_move` split the 「AとB」 move into one move per card type
    and hard-stamped `max: true` on every sub rather than inheriting the parent's
    flag. On this card the print carries no 「まで」, so that stamp made both
    recoveries up-to/optional — the engine reads `max` as a skippable ceiling
    (allow_skip), which let the player take fewer than the print requires. The
    mirror case, 日野下花帆's 「それぞれ1枚まで」, prints the まで and must keep it.
    """
    data = load()

    checked = 0
    for u in abilities_for(data, "PL!HS-pb1-020-N"):
        subs = _typed_split_subs(u, "メンバーカード1枚と")
        if subs is None:
            continue
        checked += 1
        for s in subs:
            assert s.get("max") is not True, (
                "「…1枚と…1枚を手札に加える」 prints no 「まで」: the split must not "
                f"be up-to (max): {json.dumps(s, ensure_ascii=False)}"
            )
    assert checked == 1, checked

    kept = 0
    for u in abilities_for(data, "PL!HS-bp6-017-N"):
        subs = _typed_split_subs(u, "それぞれ1枚まで")
        if subs is None:
            continue
        kept += 1
        for s in subs:
            assert s.get("max") is True, (
                "「それぞれ1枚まで」 must keep the up-to flag on each split move: "
                f"{json.dumps(s, ensure_ascii=False)}"
            )
    assert kept == 1, kept


# ─── The trigger clause must survive the condition-text strip ───

def test_effect_rule_recognises_its_own_trigger_clause():
    """bp7-022 keeps the state_change trigger that identifies its shape.

    The D4 fix trims a gating condition's clause off every node's `text` before
    the enrichment walk. Done unconditionally it also trimmed the ability's own
    trigger, leaving _try_discard_hand_reactivate_optional with an empty trigger:
    the rule stopped matching, the ability lost its `state_change` trigger, and
    the whole registry-coverage gate failed on a dead rule. A trigger-shaped
    condition (one carrying `trigger_event`) must be left alone.
    """
    data = load()
    checked = 0
    for u in data["unique_abilities"]:
        eff = u.get("effect")
        if not isinstance(eff, dict):
            continue
        if eff.get("action") != "sequential" or not eff.get("conditional"):
            continue
        text = eff.get("text", "")
        if "そのメンバーをアクティブにする" not in text:
            continue
        checked += 1
        cond = eff.get("condition")
        assert isinstance(cond, dict), "the trigger clause was stripped from effect text"
        legs = cond.get("conditions") or [cond]
        assert any(
            isinstance(leg, dict) and leg.get("type") == "state_change_condition"
            for leg in legs
        ), (
            "expected the active→wait state_change trigger to be rebuilt on the "
            f"condition: {json.dumps(cond, ensure_ascii=False)}"
        )
    assert checked, "expected the discard-then-activate ability (Shioriko bp7-022)"


# ─── D20: an own-effect wait of another member is a state-change trigger ───


def test_d20_own_effect_wait_of_opponent_member_is_state_change():
    """PL!-pb2-011-P＋ 絢瀬絵里 ab#1.

    「相手のステージにいるメンバーが自分のカードの効果によってウェイト状態に
    なるたび、このメンバーの下に置かれているカードが2枚以下の場合、…」.
    The trigger names no アクティブ状態, so `_try_state_change` bailed on the
    「効果によって」 cause marker and the clause fell through to a bare
    `location_condition`. The ability then no longer watched a state change: it
    fired on every scan. The under-count gate must also stay scoped to the
    activating member (target self), not inherit the trigger's opponent scope.
    """
    data = load()
    for u in abilities_for(data, "PL!-pb2-011"):
        cond = (u.get("effect") or {}).get("condition")
        if not isinstance(cond, dict) or cond.get("type") != "compound":
            continue
        legs = [c for c in cond.get("conditions") or [] if isinstance(c, dict)]
        state = [c for c in legs if c.get("type") == "state_change_condition"]
        assert state, (
            "the 『…自分のカードの効果によってウェイト状態になるたび』 clause must "
            f"parse as a state_change trigger, not a location: {json.dumps(cond, ensure_ascii=False)}"
        )
        te = state[0].get("trigger_event") or {}
        assert te.get("self_effect_only") is True, (
            "the wait must be scoped to the watcher's own card effects: "
            f"{json.dumps(state[0], ensure_ascii=False)}"
        )
        gate = [
            c
            for c in legs
            if c.get("type") == "card_count_condition"
            and c.get("location") == "under_member"
        ]
        assert gate, "expected the under_member ≤2 gate leg"
        assert gate[0].get("target") in (None, "self"), (
            "「このメンバーの下に置かれているカード」 is scoped to the activating "
            f"member (self), not the opponent: {json.dumps(gate[0], ensure_ascii=False)}"
        )
        return
    raise AssertionError("PL!-pb2-011 ab#1 compound condition not found")


# ─── D21: a group-qualified own-effect cause scopes the CAUSER, not the clause ───


def test_d21_group_cause_is_trigger_scoped_not_a_target_filter():
    """PL!-pb2-015-P＋ 西木野真姫 ab#0.

    「自分の『BiBi』のカードの効果によって、相手のステージにいるメンバーが
    ウェイト状態になったとき、…」. The 『BiBi』 names the CAUSING card's group, so
    it must ride the trigger as `cause_group_names` — the WAITED member is any
    opponent member, not a BiBi card. Before the cause strip it leaked into both
    `condition.group_names` and the effect-level `group_names`, filtering the
    waited card by BiBi.
    """
    data = load()
    seen = False
    for u in abilities_for(data, "PL!-pb2-015"):
        eff = u.get("effect") or {}
        cond = eff.get("condition")
        if not isinstance(cond, dict) or cond.get("type") != "state_change_condition":
            continue
        seen = True
        te = cond.get("trigger_event") or {}
        assert te.get("type") == "state_change", (
            f"expected a state_change trigger: {json.dumps(cond, ensure_ascii=False)}"
        )
        assert te.get("self_effect_only") is True, (
            "the wait must be scoped to the watcher's own card effects: "
            f"{json.dumps(cond, ensure_ascii=False)}"
        )
        assert te.get("cause_group_names") == ["BiBi"], (
            "the 『BiBi』 in 「自分の『BiBi』のカードの効果によって」 names the CAUSER "
            f"and must ride the trigger: {json.dumps(cond, ensure_ascii=False)}"
        )
        assert cond.get("target") == "opponent", (
            "the waited card is any OPPONENT member: "
            f"{json.dumps(cond, ensure_ascii=False)}"
        )
        assert "group_names" not in cond, (
            "the cause group must NOT become a filter on the waited card: "
            f"{json.dumps(cond, ensure_ascii=False)}"
        )
    assert seen, "PL!-pb2-015 state_change_condition not found"


if __name__ == "__main__":
    from _runner import run_module

    sys.exit(run_module(globals()))
