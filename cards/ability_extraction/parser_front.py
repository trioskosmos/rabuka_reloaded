"""Front-priority effect handlers for ability_extraction (P3 extraction).

Leaf module: imports only parser_utils (+ stdlib) at module level. The
handlers call parser.py's recursive entry points (parse_action /
parse_condition / parse_effect) and the _is_real_condition predicate;
those are reached through lazy delegates below (X12) — the reverse
import (this module importing parser at top) would be circular, since
parser.py imports this module at its top, so delegates resolve at
call time when parser.py is fully loaded.
Registration order is _EFFECT_FRONT_PRIORITY in parser.py (P4 bands); keep
the definitions here in the same relative order.
"""

import re

from parser_utils import (
    ConditionPattern,
    PriorityRegistry,
    _committed,
    _count_from_cards,
    _on_accept,
    _split_optional_offer,
    as_int,
    as_int_mixed,
    extract_all_groups,
    extract_all_quoted_names,
    make_conditional_on_optional,
    make_sequential,
    normalize_fullwidth_digits,
)

def parse_action(*args, **kwargs):
    """Lazy delegate to parser.py's parse_action (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_action as _impl

    return _impl(*args, **kwargs)


def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


def _is_real_condition(*args, **kwargs):
    """Lazy delegate to parser.py's _is_real_condition (X12)."""
    from parser import _is_real_condition as _impl

    return _impl(*args, **kwargs)


def deduped_groups(text):
    """Group names from 『』, deduplicated preserving first-seen order.
    (Moved from parser.py with the front-2 handlers, D46.)"""
    return list(dict.fromkeys(extract_all_groups(text)))


# ver.1.09 / BP08 — three printed abilities the generic rules mis-parsed.
# Each handler is anchored to its exact printed clause so it cannot steal a
# neighbouring ability, and emits an encoding the Rust engine executes (or
# one small documented branch added alongside it).
# ----------------------------------------------------------------------
def _try_start_ability_lock(text):
    """Generic 「…能力は起動できない」 restriction (first user PL!HS-bp8-007-P):
    「…アクティブ状態の「桂城 泉」がいるかぎり、自分と
    相手のステージにいるコスト4以下のメンバーの{{kidou.png|起動}}能力は
    起動できない」.

    The generic rule parsed this as `activate_ability` — literally the OPPOSITE
    of the printed restriction — and dropped the 「桂城 泉」 character filter,
    so ANY active member would have satisfied the gate. Encode it as a 常時
    restriction carrying the character needle; the engine re-evaluates the
    condition live in `start_ability_activation_suppressed` whenever a 起動
    action is offered or executed.
    """
    if "能力は起動できない" not in text:
        return None
    m = re.search(
        r"コスト(\d+|[一二三四五六七八九十]+)以下",
        normalize_fullwidth_digits(text),
    )
    if not m:
        return None
    result = {
        "text": text,
        "action": "restriction",
        # A distinct name on purpose: `cannot_activate` is the AUTO-activation
        # ban owned by the constants path, and `is_action_prohibited` matches
        # by substring, so reusing it would ban every ability in the game.
        "restriction_type": "block_start_abilities",
        "duration": "as_long_as",
        "conditional": True,
        "source": "stage",
        "cost_limit": as_int_mixed(m.group(1)),
        "cost_limit_operator": "<=",
        "card_type": "member_card",
        "target": "both",
    }
    if "かぎり、" in text:
        cond_text = text.split("かぎり、", 1)[0].strip() + "かぎり"
        cond = parse_condition(cond_text)
        if _is_real_condition(cond):
            cond = dict(cond)
            # `squash_name_needles` canonicalises these at generation time so
            # they match `CardDatabase::get_card_names` (「桂城 泉」→「桂城泉」).
            names = extract_all_quoted_names(cond_text)
            if names:
                cond["characters"] = names
            result["condition"] = cond
    return result


def _try_energy_under_each_of_two_hosts(text):
    """PL!N-bp8-001-P ab#0: 「このメンバーと…ほかの『虹ヶ咲』のメンバー1人の
    下に、自分のエネルギー置き場にあるエネルギーをそれぞれ1枚まで置く」.

    The generic `move_cards` parse kept only the stage-member TARGETS and threw
    away the destination, so no energy ever moved. 「それぞれ1枚まで」 is up to
    one energy per host (this member + one other matching member); the engine
    distributes the selected energy across those two hosts.
    """
    norm = normalize_fullwidth_digits(text)
    per_host_m = re.search(r"それぞれ(\d+)枚まで置く", norm)
    if not per_host_m or "エネルギー" not in text:
        return None
    if "下に" not in text:
        return None
    groups = re.findall(r"『([^』]+)』", text)
    # Hosts: this member + the counted other members (「ほかの『X』の
    # メンバーN人」); per-host cap from 「それぞれN枚まで」. Both were
    # pinned to the first user's 1 + 1.
    per_host = as_int(per_host_m.group(1))
    other_m = re.search(r"ほかの[^。]*?メンバー(\d+)人", norm)
    other_count = as_int(other_m.group(1)) if other_m else 1
    total_count = per_host * (1 + other_count)
    return {
        "text": text,
        "action": "place_energy_under_member",
        "source": "energy_zone",
        "destination": "under_member",
        "count": total_count,
        "energy_count": total_count,
        "card_type": "energy_card",
        "target": "self",
        "optional": True,
        "max": True,
        "multiple_targets": True,
        "group_names": groups,
    }


def _try_energy_return_then_draw(text):
    """Generic shape (first user PL!N-bp8-001-P ab#1): 「…メンバー1人の下に
    あるエネルギーカードN枚を、自分のエネルギー置き場にウェイト状態で置いて
    もよい。そうしたとき、カードをN枚引き、手札をN枚控え室に置く」. Counts
    are read from the printed text, not pinned to 1.

    The generic parse turned the optional move into a meaningless
    `comparison_condition` and kept only the draw/discard — the energy never
    returned and the consequence was unconditional. Reuse the exact
    `move_cards` shape Burn!! (PL!N-bp7-029-L) uses for an under-member →
    energy-zone wait return, and gate the draw/discard behind
    `sequential.conditional` (the same route DIVE! / そうしたとき optionals
    take).
    """
    marker = "そうしたとき、"
    if marker not in text:
        return None
    if "下にあるエネルギーカード" not in text or "ウェイト状態で置いてもよい" not in text:
        return None
    offer_text = text.split(marker, 1)[0].strip().rstrip("。")
    if not offer_text:
        return None
    cons_text = text.split(marker, 1)[1]
    energy_m = re.search(
        r"エネルギーカード(\d+|[一二三四五六七八九十]+)枚を",
        normalize_fullwidth_digits(offer_text),
    )
    energy_count = as_int_mixed(energy_m.group(1)) if energy_m else 1
    draw_m = re.search(
        r"カードを(\d+|[一二三四五六七八九十]+)枚引",
        normalize_fullwidth_digits(cons_text),
    )
    discard_m = re.search(
        r"手札を(\d+|[一二三四五六七八九十]+)枚控え室に置く",
        normalize_fullwidth_digits(cons_text),
    )
    draw_count = as_int_mixed(draw_m.group(1)) if draw_m else 1
    discard_count = as_int_mixed(discard_m.group(1)) if discard_m else 1
    draw_text = f"カードを{draw_count}枚引き"
    discard_text = f"手札を{discard_count}枚控え室に置く"
    move = {
        "text": offer_text,
        "action": "move_cards",
        "source": "under_member",
        "destination": "energy_zone",
        "count": energy_count,
        "card_type": "energy_card",
        "target": "self",
        "state_change": "wait",
        "optional": True,
        "energy_count": energy_count,
        "target_member": "this_member",
    }
    draw = parse_action(draw_text)
    discard = parse_action(discard_text)
    if not all(isinstance(leg, dict) for leg in (draw, discard)):
        return None
    return make_sequential(
        {"text": text},
        [move, dict(draw, text=draw_text), dict(discard, text=discard_text)],
        extras={"conditional": True},
    )


def _try_activate_named_then_wait(text):
    """PL!-bp8-020-L: 「自分のステージにいるウェイト状態の「南 ことり」1人を
    アクティブにする。そうしたとき、相手のステージにいるコスト4以下の
    メンバー1人をウェイトにする」.

    The generic parse collapsed the printed TWO-STEP into a single
    `change_state` gated by a characterless `state_condition`: the 南 ことり
    needle was dropped (so ANY waited member satisfied the gate) and the
    opponent wait fired even when nothing was activated. Split it into a
    `sequential` whose first leg activates the named member and whose second
    leg is the 「そうしたとき」 consequence — the `conditional` route already
    skips later legs when the prior leg moved or selected nothing
    (`track_sequential_post_step`).
    """
    marker = "。そうしたとき、"
    if marker not in text:
        return None
    first, second = text.split(marker, 1)
    first = first.strip()
    second = second.strip()
    if "をアクティブにする" not in first or "ウェイト状態の「" not in first:
        return None
    if "ウェイトにする" not in second:
        return None
    activate = parse_action(first)
    wait = parse_action(second)
    if not isinstance(activate, dict) or not isinstance(wait, dict):
        return None
    if activate.get("action") != "change_state" or wait.get("action") != "change_state":
        return None
    # 「メンバー1人」 — without the explicit card type the engine's member-op
    # path never runs and the activation silently does nothing.
    activate["card_type"] = "member_card"
    return make_sequential(
        {"text": text},
        [dict(activate, text=first), dict(wait, text=second)],
        extras={"conditional": True},
    )


def _try_sacrifice_then_same_area_return(text):
    """PL!HS-bp8-008-P ab#1: 「自分のステージにいるこのメンバー以外の『Edel Note』
    のメンバー1人を控え室に置く。そうしたとき、自分の控え室から、これにより
    ステージから控え室に置いたメンバーカードを1枚、そのメンバーがいたエリアに
    登場させる」.

    BOTH halves are effects, in order: sacrifice a member, then put THAT card back
    into the area it left. The generic parse demoted the sacrifice to a
    `group_condition` and kept only the return leg, which made the ability deploy
    a member straight out of the discard for free — the printed text never allows
    that, and the hand cost ended up routed onto the stage.

    `preceding_moved` + `same_area` is the engine's existing "the card I just
    moved, back where it came from" pair (same shape as PL!HS-bp1-002-RM), and
    `sequential.conditional` makes the second leg wait for the first to actually
    move something.
    """
    marker = "。そうしたとき、"
    if marker not in text:
        return None
    first, second = text.split(marker, 1)
    first = first.strip()
    second = second.strip()
    if "控え室に置く" not in first or "このメンバー以外" not in first:
        return None
    if "そのメンバーがいたエリアに登場させる" not in second:
        return None
    groups = re.findall(r"『([^』]+)』", first)
    if not groups:
        return None
    count_m = re.search(
        r"メンバー(\d+|[一二三四五六七八九十]+)人を控え室に置く",
        normalize_fullwidth_digits(first),
    )
    sacrifice_count = as_int_mixed(count_m.group(1)) if count_m else 1
    return make_sequential(
        {"text": text},
        [
            {
                "text": first,
                "action": "move_cards",
                "source": "stage",
                "destination": "discard",
                "count": sacrifice_count,
                "card_type": "member_card",
                "target": "self",
                "group_names": groups,
                "exclude_self": True,
            },
            {
                "text": second,
                "action": "move_cards",
                "source": "preceding_moved",
                "destination": "same_area",
                "count": sacrifice_count,
                "card_type": "member_card",
                "target": "self",
                # The card this leg returns is BY CONSTRUCTION the one leg 1
                # moved, so it carries leg 1's group. The filter is not
                # decoration: `selection.moved_cards` is shared with the cost
                # phase, and without it the return leg picked the discarded hand
                # card out of the waitroom instead of the sacrificed member.
                "group_names": groups,
            },
        ],
        extras={"conditional": True},
    )


# ----------------------------------------------------------------------
# ver.1.09 / BP08 wave 10 — the 蓮ノ空 lives whose printed clauses the
# generic rules could not express. Each handler is anchored to an exact
# phrase; none of them touches a shared rule, so the ~1,093 already-shipped
# unique abilities keep their encodings.
# ----------------------------------------------------------------------
def _try_self_live_return_then_discard_then_score(text):
    """Generic shape (first user PL!HS-bp8-017-L Bloom the smile, Bloom the dream!):

    > 自分のライブカード置き場にカードが2枚以上あり、かつ『蓮ノ空』のみの場合、
    > このカードを手札に戻し、手札を1枚控え室に置く。そうしたとき、
    > 自分のライブカード置き場にあるカード1枚のスコアを＋１し、
    > 必要ハートを heart00 x2 増やす。

    「このカードを手札に戻し」 has no standalone rule at all, so the generic
    `_try_conditional` recursively demoted the two printed moves to a bogus
    `comparison_condition` and kept only the score/hearts payoff — meaning the
    live card never left the live zone, no hand card was discarded, and the
    payoff was free. Cheer Mode (PL!N-bp7-030-L ab#1) already ships the exact
    wire shape for live_card_zone→hand followed by hand→discard; reuse it
    verbatim and gate the payoff behind `sequential.conditional`, the same
    「そうしたとき」 route the other BP08 two-step handlers take.
    """
    discard_m = re.search(r"このカードを手札に戻し、手札を(\d+)枚控え室に置く", text)
    if not discard_m:
        return None
    discard_count = as_int(discard_m.group(1))
    if not re.search(r"ライブカード置き場にカードが(\d+)枚以上", text):
        return None
    cond_text, sep, rest = text.partition("場合、")
    if not sep or not cond_text or not rest:
        return None
    first, sep2, payoff_text = rest.partition("。そうしたとき、")
    if not sep2 or not first or not payoff_text:
        return None
    # `partition("場合、")` eats both characters of the marker; put `場合` back
    # so `parse_condition` still sees 「のみの場合」 and emits `all_members`.
    cond = parse_condition(cond_text.strip() + "場合")
    if not isinstance(cond, dict) or not _is_real_condition(cond):
        return None
    # `_try_conditional` hoisted these onto the group leg and the parent; keep
    # them so the 「『蓮ノ空』のみ」 gate still watches the LIVE zone, not the stage.
    # (D68: any real condition qualifies, not only compound — the sole
    # corpus user is compound, so this is behaviour-identical today.)
    _subs = cond.get("conditions", []) if cond.get("type") == "compound" else [cond]
    for sub in _subs:
        if sub.get("type") == "group_condition":
            sub.setdefault("location", "live_card_zone")
            sub.setdefault("target", "self")
    groups = re.findall(r"『([^』]+)』", cond_text)
    if groups:
        cond.setdefault("group_names", [groups[0]])
    payoff = parse_effect(payoff_text.strip())
    if not isinstance(payoff, dict) or payoff.get("action") != "sequential":
        return None
    # The heart0 icons ARE the printed value. The tree post-pass derives it
    # from the parent text, but pin it here too so this node is correct on its own.
    heart_value = payoff_text.count("heart_00")
    if heart_value:
        for leg in payoff.get("actions", []):
            if leg.get("action") == "modify_required_hearts":
                leg.setdefault("value", heart_value)
    return make_sequential(
        {"text": text, "condition": cond},
        [
            {
                "text": "このカードを手札に戻し",
                "source": "live_card_zone",
                "destination": "hand",
                "card_type": "live_card",
                "action": "move_cards",
                "self_target": True,
                "count": 1,
            },
            {
                "text": f"手札を{discard_count}枚控え室に置く",
                "source": "hand",
                "destination": "discard",
                "count": discard_count,
                "action": "move_cards",
                "card_type": "card",
            },
            payoff,
        ],
        extras={"conditional": True},
    )


def _try_opponent_draw_choice(text):
    """Generic 「相手がカードをN枚引くことを選んでもよい」 shape (first user
    PL!HS-bp8-022-L トモダチになれる場所 ab#0).

    > 自分は、相手がカードを1枚引くことを選んでもよい。そうしたとき、
    > ライブ終了時まで、自分のステージにいるコスト10以上の『みらくらぱーく！』
    > のメンバー1人は、heart01を得る。

    The generic parse invented a `comparison_condition {count:1, operator:">="}`
    and dropped the opponent draw entirely, so the heart was free. 「選んでもよい」
    is a real Pay/Skip choice, so use the `conditional_on_optional` container
    (the Like a Treasure / PL!N-bp7-031-L shape) with the committed draw as the
    first step of the accepted branch. The opponent-draw wire is copied from
    HOT PASSION!! (PL!SP-bp5-027-L).
    """
    _m = re.search(
        r"相手がカードを(\d+|[一二三四五六七八九十]+)枚引くことを選んでもよい",
        normalize_fullwidth_digits(text),
    )
    if not _m:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    if not cons_text:
        return None
    consequence = parse_effect(cons_text)
    if not isinstance(consequence, dict) or consequence.get("action") != "gain_resource":
        return None
    draw = {
        "text": opt_text,
        "count": as_int_mixed(_m.group(1)),
        "action": "draw_card",
        "source": "deck",
        "destination": "hand",
        "target": "opponent",
        "action_by": "opponent",
        "optional": True,
    }
    return make_conditional_on_optional(text, draw, _on_accept(draw, consequence))


def _try_return_member_deploy_same_cost(text):
    """Generic shape (first user PL!HS-bp8-021-L みらくりえーしょん):

    > 自分のステージにいる『みらくらぱーく！』のメンバー1人を手札に戻してもよい。
    > そうしたとき、自分の手札から、これにより手札に戻したメンバーと同じコストを
    > 持つ『みらくらぱーく！』のメンバーカード1枚を、自分のステージのメンバーの
    > いないエリアに登場させる。これにより登場したメンバーの登場能力は発動しない。

    The generic parse turned the optional return into a `group_condition`, read
    「登場させる」 as a hand→hand no-op, and left the debut ban as a leg that only
    logged. Three printed facts are restored: the may-return choice, the SAME
    cost as the returned member (津島善子's `cost_reference: previous_moved_card`
    + `=`, with offset 0), and the empty-area deployment. The debut ban rides on
    the container as `suppress_debut_ability`, which `fire_debut_side_effects`
    reads before enqueuing the placed member's 登場 abilities.
    """
    if "手札に戻してもよい" not in text or "同じコストを持つ" not in text:
        return None
    if "メンバーのいないエリアに登場させる" not in text:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    deploy_text, sep, suppress_text = cons_text.partition("。これにより登場した")
    if not deploy_text:
        return None
    groups = re.findall(r"『([^』]+)』", opt_text)
    if not groups:
        return None
    return_m = re.search(
        r"メンバー(\d+|[一二三四五六七八九十]+)人",
        normalize_fullwidth_digits(opt_text),
    )
    return_count = as_int_mixed(return_m.group(1)) if return_m else 1
    deploy_m = re.search(
        r"メンバーカード(\d+|[一二三四五六七八九十]+)枚を",
        normalize_fullwidth_digits(deploy_text),
    )
    deploy_count = as_int_mixed(deploy_m.group(1)) if deploy_m else 1
    return_move = {
        "text": opt_text,
        "source": "stage",
        "destination": "hand",
        "count": return_count,
        "card_type": "member_card",
        "target": "self",
        "group_names": groups,
        "optional": True,
        "action": "move_cards",
    }
    deploy = {
        "text": deploy_text.strip().rstrip("。"),
        "source": "hand",
        "destination": "empty_area",
        "count": deploy_count,
        "card_type": "member_card",
        "target": "self",
        "group_names": groups,
        "action": "move_cards",
        "cost_reference": "previous_moved_card",
        "cost_offset": 0,
        "cost_limit_operator": "=",
    }
    # The debut ban is optional: a same-shape card without the printed
    # 「これにより登場した…発動しない」 suffix deploys with debuts live.
    legs = [_committed(return_move), deploy]
    has_suppress = False
    if sep:
        suppress = parse_action("これにより登場した" + suppress_text)
        if isinstance(suppress, dict) and suppress.get("action") == "suppress_ability_trigger":
            suppress["group_names"] = groups
            legs.append(suppress)
            has_suppress = True
    on_accept = make_sequential({}, legs)
    extra = {"suppress_debut_ability": True} if has_suppress else {}
    return make_conditional_on_optional(text, return_move, on_accept, **extra)


def _try_optional_discard_then_consequence(text):
    """「手札をN枚控え室に置いてもよい。そうしたとき、<consequence>」.

    PL!N-sd2-010-SD2 ab#1 (三船栞子): on a 『虹ヶ咲』 member waiting,
    optionally discard 1 from hand to activate it and grant blade x2.
    The generic parse dropped the discard leg entirely — the activate
    and the grant were free, on every wait event. The offer is a payment
    (your own hand card), so the container is `conditional_on_optional`
    (the Pay/Skip prompt), unlike the action-shaped
    `_try_optional_state_change_consequence`. Any trigger clause before
    the offer (「…ウェイト状態になったとき、」) is re-parsed as the
    node's condition so the handler does not eat it.
    """
    m = re.search(r"手札を(\d+)枚控え室に置いてもよい。そうしたとき、", text)
    if not m:
        return None
    cons_text = text[m.end():].strip()
    if not cons_text:
        return None
    cons = parse_effect(cons_text)
    if not isinstance(cons, dict) or cons.get("action") in (None, "custom", "do_nothing"):
        return None
    offer = {
        "text": text[m.start():m.end()],
        "action": "move_cards",
        "source": "hand",
        "destination": "discard",
        "count": as_int(m.group(1)),
        "card_type": "card",
        "target": "self",
        "optional": True,
    }
    # Engine contract: Pay runs ONLY the conditional branch — the offer
    # must be re-executed committed inside it (the opponent-draw shape),
    # or the discard never happens and the consequence is free.
    if cons.get("action") == "sequential" and isinstance(cons.get("actions"), list):
        accepted = make_sequential({}, [_committed(offer)] + list(cons["actions"]))
    else:
        accepted = make_sequential({}, [_committed(offer), cons])
    node = make_conditional_on_optional(text, offer, accepted)
    head = text[:m.start()].strip().rstrip("、")
    if head:
        cond = parse_condition(head)
        if _is_real_condition(cond):
            node["condition"] = cond
    return node


def _try_look_then_group_grant(text):
    """Look-and-select whose TAIL grants by the added card's group.

    PL!HS-sd1-002-SD ab#0 (村野さやか): look 5, add 1 member to hand;
    「これにより『蓮ノ空』のカードを手札に加えた場合、ライブ終了時まで、
    heart05+ブレードを得る」. The generic look_and_select parse swallowed
    the tail into the select FILTER (heart05/蓮ノ空 became selection
    requirements) and dropped the conditional grant entirely — the
    select matched almost nothing and the grant never existed. Encode
    as `conditional_on_result`: primary = the look on the text BEFORE
    「これにより」, result = preceding_moved carries the group,
    followup = the printed icon gains until live end. Icon counts are
    read from the printed tail, not pinned.
    """
    m = re.search(
        r"これにより『([^』]+)』のカードを手札に加えた場合、ライブ終了時まで、(.+?)を得る",
        text,
    )
    if not m or "デッキの上からカードを" not in text:
        return None
    group = m.group(1)
    tail_icons = m.group(2)
    primary_text = text[:m.start()].strip()
    primary = parse_effect(primary_text)
    if not isinstance(primary, dict) or primary.get("action") in (None, "custom", "do_nothing"):
        return None
    heart_counts = {}
    for digits in re.findall(r"heart_(\d+)\.png\|(heart\d+)", tail_icons):
        heart_counts[digits[1]] = heart_counts.get(digits[1], 0) + 1
    blade_count = tail_icons.count("icon_blade.png")
    if not heart_counts and blade_count == 0:
        return None
    gains = []
    for color, n in sorted(heart_counts.items()):
        gains.append(
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_colors": [color],
                "count": n,
                "duration": "live_end",
                "target": "self",
            }
        )
    if blade_count:
        gains.append(
            {
                "action": "gain_resource",
                "resource": "blade",
                "count": blade_count,
                "duration": "live_end",
                "target": "self",
            }
        )
    followup = gains[0] if len(gains) == 1 else make_sequential({"text": tail_icons}, gains)
    return {
        "text": text,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": {
            "type": "card_count_condition",
            "source": "preceding_moved",
            "group_names": [group],
            "card_type": "member_card",
            "count": 1,
            "operator": ">=",
        },
        "followup_action": followup,
    }


# ----------------------------------------------------------------------
# Front-2 condition handlers + effect optionals (moved from parser.py,
# D46; line-identical). Registration order: _CONDITION_FRONT_PRIORITY
# below is consumed by parser.py's condition registry; the effect
# optionals register in parser.py's structural table.
# ----------------------------------------------------------------------

def _try_placed_discard_live_or_member(text):
    """B5 近江彼方 ab#1: "…控え室に置いたカードの中に『X』のライブカードか
    ブレードハートを持たない『X』のメンバーカードがある場合".

    Among the cards just placed into the discard by the preceding cost, is there
    a group-X LIVE card OR a group-X member card without a blade heart?  Emits an
    or_condition of two card_count_conditions scoped to source:"preceding_moved".
    """
    if "の中に" not in text or "ライブカードか" not in text or "持たない" not in text:
        return None
    if not ("控え室に置いた" in text or "置いたカード" in text):
        return None
    # Group name(s) from 『』 (e.g. 『虹ヶ咲』).
    groups = deduped_groups(text)
    if not groups:
        return None
    # Only fire when the live-card alternative and the blade-heartless member
    # alternative both refer to the same group clause (the target pattern).
    if "メンバーカード" not in text:
        return None
    leg_live = {
        "type": "card_count_condition",
        "source": "preceding_moved",
        "card_type": "live_card",
        "group_names": groups,
        "count": 1,
        "operator": ">=",
    }
    leg_member = {
        "type": "card_count_condition",
        "source": "preceding_moved",
        "card_type": "member_card",
        "card_property": "has_blade_heart",
        "negation": True,
        "group_names": groups,
        "count": 1,
        "operator": ">=",
    }
    return {
        "type": "or_condition",
        "operator": "or",
        "source": "preceding_moved",
        "conditions": [leg_live, leg_member],
        "text": text,
    }


# Ahead of the whole-sentence tier-1 handlers: this clause names a specific
# 「控え室に置いたカードの中…」 shape that a generic count handler would
# otherwise absorb. It used to be registered at priority 1 AFTER the table was
# built, where it shadowed the entire tier-1 block it was written next to.
# (P4: promoted via _CONDITION_FRONT_PRIORITY at registration below — no
# runtime insert(0) reprioritization.)


def _try_cost_qualified_stage_existence(text):
    """「…のコストNの<card>がいる場合」 — an EXISTENCE check, not a comparison.

    PL!N-pb1-001-P＋ 上原歩夢 ab#0 reads
    「自分のステージにこのメンバー以外のコスト11のメンバーがいる場合、自分の控え室から
    『虹ヶ咲』のライブカードを1枚手札に加える」.

    The clause has no 「N人」 for the count extractor to read, so it fell through to
    the generic field extractor, which saw the コスト marker and typed it as
    `comparison_condition` carrying `cost_limit: 11` and NO operator.
    `compare_counts` treats a missing operator as ">=" (engine
    `ability/util.rs::compare_counts`, deliberately, so a parser gap does not
    silently disable an ability), which made the condition a tautology and her 登場
    recovery fired on every debut regardless of the board.

    Two readings the comparison type cannot express, both restored here:
      * 「〜がいる」 is EXISTENCE — at least one, not a numeric comparison.
      * 「コストNの」 with no 以上/以下/未満/より is EXACTLY N, so the bound is `=`.

    Blast radius is one card: the combination of 「のコストNの」 with 「がいる」 occurs
    nowhere else in the pool (checked against every condition/effect text in
    cards/abilities.json). The 「N人」 headcount form is left entirely alone, since
    that already parses as a card_count_condition.
    """
    m = re.search(r"のコスト(\d+)(以上|以下|未満|より多い|より少ない)?の", text)
    if not m:
        return None
    tail = text[m.end() :]
    gap = tail.find("が")
    noun_span = tail[:gap] if gap >= 0 else tail
    if not re.search(r"がいる|がある", tail):
        return None
    # 「N人」/「N枚」 HEADCOUNTS are the count extractor's business, not ours — but
    # only when the count qualifies the cost-qualified noun. Scoping the check to the
    # span between the number and 「が」 matters: this handler is also driven with
    # whole-ability text by tests/test_registry_coverage.py, where an unrelated
    # 「1枚手札に加える」 in the same sentence would otherwise make the rule look dead.
    # 「コスト10の『蓮ノ空』のメンバーが2人以上いる」 does bail, which is correct.
    if re.search(r"(\d+)\s*(人|枚|つ)(以上|以下)?", noun_span):
        return None
    suffix_to_operator = {"以上": ">=", "以下": "<=", "より少ない": "<", "より多い": ">"}
    result = {
        "type": "card_count_condition",
        "count": 1,
        "operator": ">=",
        "cost_limit": as_int(m.group(1)),
        # No 以上/以下/未満/より on the number is EXACTLY that cost.
        "cost_limit_operator": suffix_to_operator.get(m.group(2), "="),
        "text": text,
    }
    if "自分のステージ" in text:
        result["location"] = "stage"
        result["card_type"] = "member_card"
        result["target"] = "self"
    if "このメンバー以外" in text or "このカード以外" in text:
        result["exclude_self"] = True
    return result


# Ahead of the generic numeric tier: this clause is an EXISTENCE check, and the
# generic extractor's cost-comparison fallback turns it into a tautology. Inserted
# at the front alongside the discard handler above, for the same reason.
# (P4: see _CONDITION_FRONT_PRIORITY at registration below.)

# What sits BENEATH a stage member is not a location the count dispatcher can see:
# `under_member` resolves to the ACTIVATING card's under-cards (「このメンバーの下」),
# while this clause is existential over every member on the stage.
_UNDER_CARD_EXISTENCE_KINDS = (
    ("エネルギーカード", "energy"),
    ("ブレードハート", "blade_heart"),
    ("ハート", "heart"),
)


def _try_under_card_stage_existence(text):
    """「自分のステージに<card>が下にあるメンバーがいる場合」 — an EXISTENCE check.

    PL!N-bp5-013-N 上原歩夢 ab#0 reads
    「自分のステージにエネルギーカードが下にあるメンバーがいる場合、ライブ終了時まで、
    {{heart_01.png/heart01}}を得る」.

    Three separate faults stacked on this one clause, which is why the shape matters more
    than the wording:

    1. 「〜がいる」 is EXISTENCE, but there is no 「N人」 for the count extractor to read,
       so nothing set an operator and `compare_counts` read the missing operator as ">="
       (`ability/util.rs::compare_counts`, deliberately, so a parser gap does not silently
       disable an ability) — `count >= 0`, true on every board.
    2. `resource_type: energy` short-circuits the count to the ENERGY ZONE length and
       never reads the condition's `location`, so 「ステージに…が下にある」 was asking
       about the energy zone instead of the stage.
    3. `card_type` was stamped as the card BENEATH the member, but the subject of 「いる」
       is the member. `card_type: member_card` is what the counted set is; what must be
       underneath is carried by `resource_type`.

    `member_has_resource_under` is a ConditionCommon flag rather than a new Zone variant:
    the counted set is the stage, and the qualifier is a property of each card in it.
    A new `Zone` would have touched all 47 `Zone` match sites for one card.

    Blast radius is one card. 「が下にあるメンバーがいる」 with a named card kind occurs
    nowhere else in the pool (checked against every condition text in abilities.json),
    and the rule refuses anything carrying 「コスト」 or a 「N人」 headcount so it cannot
    claim the cost-qualified and headcount forms, which have their own handlers.
    """
    if not re.search(r"が下にある(?:メンバー|カード)がいる", text):
        return None
    if "コスト" in text or re.search(r"\d+\s*(?:人|枚|つ)", text):
        return None
    m = re.search(r"ステージに([^の]+(?:カード|ハート))が下にある", text)
    if not m:
        return None
    under = m.group(1)
    for needle, resource in _UNDER_CARD_EXISTENCE_KINDS:
        if needle in under:
            break
    else:
        return None
    result = {
        "type": "card_count_condition",
        "count": 1,
        "operator": ">=",
        "location": "stage",
        # The subject of 「いる」 is the member, not the card beneath it.
        "card_type": "member_card",
        "resource_type": resource,
        "member_has_resource_under": True,
        "text": text,
    }
    result["target"] = "opponent" if "相手のステージ" in text else "self"
    return result


# (P4: see _CONDITION_FRONT_PRIORITY at registration below.)

def _try_paid_own_ability_cost(text):
    """「…コストを支払うためか、…ウェイト状態になったとき」 — two EVENT branches.

    PL!-pb2-021-N 南ことり ab#0. Both halves are per-turn histories, and both used to parse
    into vacuous comparisons, which made the `or_condition` permanently true and had her 自動
    firing every turn for a free blade.

    **This rule must build the WHOLE `or` itself, and that is the subtle part.** It is
    registered at the front of the dispatch order, so it sees the full clause text before the
    「〜か、〜」 splitter gets a chance to break it apart. A rule that only recognised the cost
    half would therefore claim the entire sentence and silently drop the wait half — which is
    exactly what happened the first time this was written: the result was a single
    `comparison_condition` whose text was the whole 「Aか、B」, and the wait trigger vanished.

    The shape produced here is byte-for-byte the one the splitter used to produce, with both
    branches replaced by their event forms:

      * branch 1 -> `paid_cost_this_turn: true`, self-scoped, backed by
        `GameState::cards_paid_cost_this_turn`;
      * branch 2 -> a turn-scoped active→wait transition read from
        `GameState::turn_state_changes`.

    A standalone 「…コストを支払う」 clause with no 「か、」 is handled too, so the rule works on
    the branch text as well as the whole.
    """
    if "コストを支払う" not in text:
        return None

    def _cost_branch(t: str) -> dict:
        return {
            "type": "comparison_condition",
            "paid_cost_this_turn": True,
            "self_target": True,
            "card_type": "member_card",
            "target": "self",
            "text": t,
        }

    def _wait_branch(t: str) -> dict:
        # `from_state` / `to_state` are the field names the engine reads — the getters are
        # `get_from_state` / `get_to_state` over `ConditionCommon::from_state` /
        # `to_state`. Emitting `from` / `to` instead parses cleanly, validates cleanly, and
        # is silently IGNORED, which leaves the clause as the static 「is in wait」 state.
        return {
            "type": "state_condition",
            "state": "wait",
            "from_state": "active",
            "to_state": "wait",
            "temporal": "this_turn",
            "temporal_scope": "this_turn",
            "card_type": "member_card",
            "self_target": True,
            "target": "self",
            "text": t,
        }

    # Whole-clause form: the two branches are still joined.
    joined = re.search(
        r"^(?P<a>[^か]*コストを支払うため)か、(?P<b>.+)$", text
    )
    if joined:
        return {
            "type": "or_condition",
            "operator": "or",
            "conditions": [
                _cost_branch(joined.group("a")),
                _wait_branch(joined.group("b")),
            ],
            "text": text,
        }

    if not re.search(r"この(メンバー|カード)", text):
        return None
    return _cost_branch(text)


# Ahead of the generic numeric tier: this clause is an EVENT, and the generic extractor's
# cost-comparison fallback turns it into a tautology. Inserted at the front alongside the
# discard and existence handlers above, for the same reason.
# (P4: see _CONDITION_FRONT_PRIORITY at registration below.)


def _try_yell_revealed_area_move(text):
    """PL!HS-bp8-018-L Holiday∞Holiday.

    > エールによって公開された自分のカードが、自分のカードの効果によって
    > いずれかの領域に移動したとき、このカードのスコアを＋１する。

    `_try_movement` emits `movement: "position_change"` and relies on
    `position_change_events` — an evaluator that never reads `location`, so
    ANY stage reposition armed this live and a yell-revealed card genuinely
    moving to another zone never did. Emit the `"moves"` token instead (already
    registered as event-based in `condition_is_event_based`) and keep
    `location: "revealed_cards"` as the discriminator; the engine's new
    `evaluate_revealed_card_moved` branch matches the moved card against the
    yell-reveal buffers and requires a self-caused, effect-only movement.
    """
    if "エールによって公開された自分のカードが" not in text:
        return None
    if "自分のカードの効果によって" not in text:
        return None
    if "いずれかの領域に移動したとき" not in text:
        return None
    return {
        "type": "movement_condition",
        "text": text,
        "trigger_event": {
            "type": "area_move",
            "tense": "past",
            "self_effect_only": True,
            "watches_area_move": True,
        },
        "movement": "moves",
        "target": "self",
        "location": "revealed_cards",
    }


# Must beat `_try_movement` (tier 5): that handler keys off 「移動したとき」
# and would otherwise replace `movement` with the position-change token.
# (P4: see _CONDITION_FRONT_PRIORITY at registration below.)

# The one place conditions are registered. Registration index IS the priority.
#
# P4: the five narrow handlers below used to be promoted by five separate
# `_CONDITION_DISPATCH_ORDER.insert(0, ...)` calls scattered next to their
# definitions, so the effective front order was the REVERSE of definition
# order and invisible at the registration site. The list is now explicit
# data, in EFFECTIVE order (identical to the old insert(0) chain):
_CONDITION_FRONT_PRIORITY = [
    ("yell_revealed_area_move", ConditionPattern(handler=_try_yell_revealed_area_move)),
    ("paid_own_ability_cost", ConditionPattern(handler=_try_paid_own_ability_cost)),
    ("under_card_stage_existence", ConditionPattern(handler=_try_under_card_stage_existence)),
    ("cost_qualified_stage_existence", ConditionPattern(handler=_try_cost_qualified_stage_existence)),
    ("placed_discard_live_or_member", ConditionPattern(handler=_try_placed_discard_live_or_member)),
]


def _try_discard_live_and_member_optional(text):
    """B6 Cooking with Love ab#0:
    控え室に『虹ヶ咲』のライブカードと、ブレードハートを持たない『虹ヶ咲』の
    メンバーカードがある場合、自分の控え室にあるすべてのカードをシャッフルし、
    デッキの下に置いてもよい。そうしたとき、ライブ終了時まで、自分のステージに
    いるすべての『虹ヶ咲』のメンバーはheart01を得る。

    AND-condition (live card present AND member-without-blade-heart present in
    DISCARD) gates a してもよい shuffle-to-deck-bottom; on acceptance all group
    members on stage gain heart01. Returns a conditional_on_optional whose
    conditional_action (the "accepted" branch) is the sequential [shuffle, heart].
    """
    if "控え室" not in text or "ライブカードと" not in text or "持たない" not in text:
        return None
    if "メンバーカードがある場合" not in text or "デッキの下に置いてもよい" not in text:
        return None
    if "そうしたとき" not in text:
        return None
    groups = deduped_groups(text)
    if not groups:
        return None

    cond_live = {
        "type": "card_count_condition",
        "card_type": "live_card",
        "location": "discard",
        "group_names": groups,
        "count": 1,
        "operator": ">=",
        "target": "self",
        "text": "控え室にグループのライブカードがある場合",
    }
    cond_member = {
        "type": "card_count_condition",
        "card_type": "member_card",
        "location": "discard",
        "card_property": "has_blade_heart",
        "negation": True,
        "group_names": groups,
        "count": 1,
        "operator": ">=",
        "target": "self",
        "text": "ブレードハートを持たないグループのメンバーカードがある場合",
    }
    condition = {
        "type": "compound",
        "operator": "and",
        "conditions": [cond_live, cond_member],
        "text": "控え室にグループのライブカードとブレードハートを持たないグループのメンバーカードがある場合",
    }

    shuffle = {
        "action": "move_cards",
        "source": "discard",
        "destination": "deck_bottom",
        "all": True,
        "shuffle": True,
        "target": "self",
        "text": "自分の控え室にあるすべてのカードをシャッフルし、デッキの下に置いてもよい",
    }
    # The granted colour is printed in the clause (「…はheart01を得る」);
    # read it instead of pinning heart01 (D45).
    _hm = re.search(r"heart0\d", text)
    heart_color = _hm.group(0) if _hm else "heart01"
    heart = {
        "action": "gain_resource",
        "resource": "heart",
        "heart_colors": [heart_color],
        # "member_card", not "member": the canonical card_type vocabulary is
        # live_card / member_card / energy_card. "member" reached
        # `card_matches_type_for`'s catch-all, which then matched EVERY card on the
        # stage rather than only members. The engine now rejects unknown filters
        # outright, so the wrong token here would make the effect match nothing.
        "card_type": "member_card",
        "all": True,
        "duration": "live_end",
        "group_names": groups,
        "target": "self",
        "text": f"ライブ終了時まで、自分のステージにいるすべてのグループのメンバーは{heart_color}を得る",
    }
    return make_conditional_on_optional(
        text,
        shuffle,
        make_sequential({}, [shuffle, heart]),
        condition=condition,
    )


# Effect builders (make_sequential & friends) live in parser_utils.py
# (P3 extraction); imported at top.


# 「控え室からこのカードを手札に加える」 — the recovery an optional discard buys.
_RECOVER_SELF_FROM_DISCARD = {
    "action": "move_cards",
    "source": "discard",
    "destination": "hand",
    "count": 1,
    "card_type": "card",
    "self_target": True,
}


def _try_those_cards_add_hand_optional(text):
    """G13: 'それらのカードの中から『X』のライブカードをN枚手札に加えてもよい。
    そうしたとき、[consequence]' → conditional_on_optional. Accepting runs the
    move-to-hand AND the consequence."""
    if "それらのカードの中から" not in text or "手札に加えてもよい" not in text:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    groups = deduped_groups(opt_text)
    move_opt = {
        "action": "move_cards",
        "source": "those_cards",
        "destination": "hand",
        "card_type": "live_card" if "ライブカード" in opt_text else "card",
        "count": _count_from_cards(opt_text),
        "target": "self",
        "optional": True,
        "text": opt_text,
    }
    if groups:
        move_opt["group_names"] = groups
    return make_conditional_on_optional(
        text,
        move_opt,
        _on_accept(move_opt, parse_effect(cons_text)),
    )


def _try_discard_shuffle_to_bottom_optional(text):
    """G16 / 澁谷かのん: '自分の控え室にある…メンバーカードをN枚選び、それらを
    シャッフルし／好きな順番で、デッキの(一番)下に置いてもよい。そうしたとき、
    [consequence]' → conditional_on_optional{optional: move discard→deck_bottom
    (shuffle / any order), conditional: consequence}."""
    if "選び" not in text:
        return None
    if "シャッフル" not in text and "好きな順番で" not in text:
        return None
    if "デッキの下に置いてもよい" not in text and "デッキの一番下に置いてもよい" not in text:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    groups = deduped_groups(opt_text)
    # "それぞれ1枚ずつ" = 1 from EACH group → the total count equals the number of groups.
    per_each = "それぞれ" in opt_text or "ずつ" in opt_text
    count = len(groups) if (per_each and groups) else _count_from_cards(opt_text)
    card_type = "member_card" if "メンバーカード" in opt_text else "card"
    move_opt = {
        "action": "move_cards",
        "source": "discard",
        "destination": "deck_bottom",
        "count": count,
        "card_type": card_type,
        "target": "self",
        "placement_order": "any_order",
        "optional": True,
        "text": opt_text,
    }
    if per_each:
        move_opt["per_group"] = True
    if "シャッフル" in opt_text:
        move_opt["shuffle"] = True
    if groups:
        move_opt["group_names"] = groups

    cons = parse_effect(cons_text)
    # The consequence (e.g. "カードを1枚引く") must NOT inherit the selection's
    # group_names filter.
    if isinstance(cons, dict):
        cons.pop("group_names", None)

    # "それぞれ1枚ずつ" of several groups = one selection PER group. Model it as a
    # sequential of single-group moves so the engine's normal single-group select
    # handles each group independently (no per-group engine plumbing needed).
    if per_each and groups:
        seq_actions = [
            {
                "action": "move_cards",
                "source": "discard",
                "destination": "deck_bottom",
                "count": 1,
                "card_type": card_type,
                "target": "self",
                "placement_order": "any_order",
                "optional": True,
                "group_names": [g],
                "text": opt_text,
                **({"shuffle": True} if "シャッフル" in opt_text else {}),
            }
            for g in groups
        ]
        return make_conditional_on_optional(
            text,
            make_sequential({}, seq_actions),
            make_sequential({}, seq_actions + [cons]),
        )

    return make_conditional_on_optional(
        text,
        move_opt,
        _on_accept(move_opt, cons),
    )


_SELF_TO_DECK_BOTTOM_OFFER_RE = re.compile(r"このカードをデッキの(?:一番)?下に置いてもよい")


def _try_self_to_deck_bottom_optional(text):
    """「このカードをデッキの(一番)下に置いてもよい。そうしたとき、[consequence]」
    → conditional_on_optional{optional: move THIS card discard→deck_bottom,
    conditional: consequence}.

    Two ver.1.09 BP08 print groups print this shape, and both used to lose the
    OFFER entirely — only the consequence survived, unconditional:

    * PL!-bp8-002-P/R 絢瀬絵里 — 「…1人をウェイトにする」;
    * PL!-bp8-005-P/P＋/R＋/SEC 星空 凛 — 「控え室から…ライブカードを1枚手札に
      加え、手札を1枚控え室に置く」.

    Dropping the offer made both abilities free: the consequence fired whether
    or not the player put the card back on the deck bottom, and the デッキの一番下
    clause itself never happened at all.

    The leg is the SAME `self_cost` discard→deck_bottom move that
    PL!-bp8-006-P/R and PL!N-bp8-002-P/R use as a COST — `self_cost` means "the
    activating card is the one moved", resolved by
    `resolve_from_standard_zone`'s DISCARD_SELF_COST_RESOLVE branch — so this
    adds no new engine shape, only the container that makes it optional.
    """
    if _SELF_TO_DECK_BOTTOM_OFFER_RE.search(text) is None:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    move_opt = {
        "action": "move_cards",
        "source": "discard",
        "destination": "deck_bottom",
        "self_cost": True,
        "optional": True,
        "text": opt_text,
    }
    return make_conditional_on_optional(
        text,
        move_opt,
        _on_accept(move_opt, parse_effect(cons_text)),
    )


def _try_discard_hand_recover_self_optional(text):
    """G7 (ミア・テイラー ab#0): '手札をN枚控え室に置いてもよい。そうしたとき、
    控え室からこのカードを手札に加える' → conditional_on_optional.
    optional_action: discard N cards from hand (may). conditional_action (on
    accept): recover THIS card (self_target) from discard back to hand. The
    recover is gated on the optional actually being performed."""
    if "手札を" not in text or "控え室に置いてもよい" not in text:
        return None
    if "手札に加える" not in text:
        return None
    if "控え室から" not in text and "控え室にある" not in text:
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    discard_opt = {
        "action": "move_cards",
        "source": "hand",
        "destination": "discard",
        "count": _count_from_cards(opt_text),
        "card_type": "card",
        "target": "self",
        "optional": True,
        "text": opt_text,
    }
    cons = parse_action(cons_text)
    if not isinstance(cons, dict) or cons.get("action") != "move_cards":
        cons = parse_effect(cons_text)
    # The consequence recovers THIS card out of the discard the optional just
    # created. A parse that already produced a move gets redirected; anything
    # else is replaced with the explicit recovery.
    # The consequence recovers THIS card out of the discard the optional just
    # created. A parse that already produced a move gets redirected (keeping
    # whatever count it inferred); anything else is replaced outright.
    if isinstance(cons, dict) and cons.get("action") == "move_cards":
        cons.update(_RECOVER_SELF_FROM_DISCARD)
        cons.setdefault("count", 1)
    else:
        cons = dict(_RECOVER_SELF_FROM_DISCARD, text=cons_text)
    return make_conditional_on_optional(
        text,
        discard_opt,
        _on_accept(discard_opt, cons),
    )


def _try_discard_hand_reactivate_optional(text):
    """Shioriko bp7-022 ab#0: '<trigger>になったとき、手札をN枚控え室に置いても
    よい。そうしたとき、そのメンバーをアクティブにする' → sequential
    conditional:true with the trigger as its condition.
    optional: discard N from hand (may). On accept: activate the waited
    trigger member (Niji group hardcoded per the card-specific precedent of
    G7/G13/G16 — the group lives in the trigger clause, not this substring).
    Without this, the generic conditional path misreads the discard as a
    comparison condition and the reactivate as unconditional (free activate
    with no discard — the bp7-022 bug)."""
    if "手札を" not in text or "控え室に置いてもよい" not in text:
        return None
    if "そうしたとき" not in text:
        return None
    pre, _, post = text.partition("そうしたとき")
    # The optional clause starts at 手札を; anything before it is trigger.
    hi = pre.find("手札を")
    if hi < 0:
        return None
    trig_text = pre[:hi].strip().rstrip("、")
    opt_text = pre[hi:].strip()
    cons_text = post.strip().lstrip("、")
    if "そのメンバーをアクティブにする" not in cons_text:
        return None
    # Trigger is the "<group-wait>になったとき" clause (any phase gate was
    # stripped before parse_effect and is merged back by parse_ability).
    # It must be the group wait-watcher; anything else falls through.
    # Rebuilt as a state_change_condition (active→wait on the group member):
    # a bare group_condition would only check group PRESENCE on stage and
    # fire for any wait event regardless of who waited (the bp7-022 trigger
    # bug). Mirrors pb1-015's state_change shape.
    trig_text = trig_text.strip()
    if trig_text.endswith("になったとき"):
        trig_text = trig_text[: -len("になったとき")] + "になったとき"
    group_leg = parse_condition(trig_text)
    if (not isinstance(group_leg, dict)
            or group_leg.get("type") not in ("group_condition",
                                             "state_change_condition")
            or not group_leg.get("group_names")):
        return None
    trigger_cond = dict(group_leg)
    trigger_cond["type"] = "state_change_condition"
    trigger_cond["from_state"] = "active"
    trigger_cond["to_state"] = "wait"
    trigger_cond["trigger_event"] = {
        "type": "state_change",
        "from_state": "active",
        "to_state": "wait",
    }
    m = re.search(r"(\d+)枚", opt_text)
    count = as_int(m.group(1)) if m else 1
    discard_opt = {
        "action": "move_cards",
        "source": "hand",
        "destination": "discard",
        "count": count,
        "card_type": "card",
        "target": "self",
        "optional": True,
        "text": opt_text,
    }
    cons = {
        "action": "change_state",
        "state_change": "active",
        "count": 1,
        "card_type": "member_card",
        # The group is the trigger clause's own (parsed above and
        # guaranteed non-empty by the guard); the pre-D45 literal
        # ["虹ヶ咲"] was correct only for the sole corpus user.
        "group_names": list(trigger_cond["group_names"]),
        "target": "self",
        "text": cons_text,
    }
    node = make_sequential(
        {"text": text},
        [discard_opt, cons],
        condition=trigger_cond,
    )
    node["conditional"] = True
    return node


def _try_blade_count_set_duration(text):
    """「…がいるかぎり、このメンバーが{{icon_blade...}}の数はNつになる」
    (PL!HS-PR-044-PR): a 常時 blade-count SET gated by a かぎり clause.

    The generic かぎり duration handler (_try_duration_effect, band 3000)
    claims this sentence before the blade-count-set singleton (band 4000)
    can run, and its nested parse_action cannot reach EffectPattern rules,
    so the whole ability degraded to `custom`. Claim it here (front band)
    as a plain set_blade_count carrying the かぎり condition; the engine's
    constants path re-evaluates it while the condition holds. The guard
    requires BOTH halves, so ordinary かぎり durations are untouched.
    """
    if "かぎり" not in text:
        return None
    plain = re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", re.sub(r"\s+", "", text))
    m = re.search(r"ブレードの数[はが](\d+)つになる", plain)
    if not m:
        return None
    cond_text = text.split("かぎり", 1)[0].strip() + "かぎり"
    cond = parse_condition(cond_text)
    if not _is_real_condition(cond):
        return None
    return {
        "text": text,
        "action": "set_blade_count",
        "count": as_int(m.group(1)),
        "condition": cond,
        "duration": "as_long_as",
        "conditional": True,
    }
