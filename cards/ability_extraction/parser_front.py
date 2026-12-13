"""Front-priority effect handlers for ability_extraction (P3 extraction).

Leaf module: imports only parser_utils (+ stdlib) at module level. The
handlers call parser.py's recursive entry points (parse_action /
parse_condition / parse_effect) and the _is_real_condition predicate; those
are injected explicitly via bind() below, called by parser.py at import
time once those functions exist — the reverse import (this module importing
parser) would be circular, since parser.py imports this module at its top.
Registration order is _EFFECT_FRONT_PRIORITY in parser.py (P4 bands); keep
the definitions here in the same relative order.
"""

import re

from parser_utils import (
    _committed,
    _on_accept,
    _split_optional_offer,
    as_int,
    as_int_mixed,
    extract_all_quoted_names,
    make_conditional_on_optional,
    make_sequential,
    normalize_fullwidth_digits,
)

# Injected by parser.py via bind() at import time (see module docstring).
parse_action = None
parse_condition = None
parse_effect = None
_is_real_condition = None


def bind(*, parse_action_fn, parse_condition_fn, parse_effect_fn, is_real_condition_fn):
    """Inject parser.py's recursive entry points. Called once, at import,
    before _EFFECT_FRONT_PRIORITY registration completes dispatch use."""
    global parse_action, parse_condition, parse_effect, _is_real_condition
    parse_action = parse_action_fn
    parse_condition = parse_condition_fn
    parse_effect = parse_effect_fn
    _is_real_condition = is_real_condition_fn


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
    if not isinstance(cond, dict) or cond.get("type") != "compound":
        return None
    # `_try_conditional` hoisted these onto the group leg and the parent; keep
    # them so the 「『蓮ノ空』のみ」 gate still watches the LIVE zone, not the stage.
    for sub in cond.get("conditions", []):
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
