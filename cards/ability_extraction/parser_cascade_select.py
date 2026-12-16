"""Select enrichment + look/followup handlers (A9 split, D80).

Leaf module: imports parser_utils / parser_text / parser_defaults /
parser_vocab / parser_fields / parser_cascade_furthermore only, plus
lazy-delegate parse_action/parse_condition/parse_effect from
parser.py (X12). Band moved verbatim from parser_cascade.py (card-property
and select-card filter enrichment, pool-filter walk, or-select
criteria, look/select builders, heart-select reveal, and the
look-action/followup machinery). This was the last body band in
parser_cascade; that file is now header + re-exports only.
parser_cascade re-exports these names so parser.py /
parser_effect_rules wiring is unchanged.
"""

import re

from parser_utils import (
    BLADE_ICON,
    EffectPattern,
    HAS_SCORE_ICON,
    HEART_ICON_ID,
    _is_real_condition,
    as_int,
    detect_require_all_hearts,
    extract_all_groups,
    extract_card_type,
    extract_cost_comparison,
    extract_cost_limit,
    extract_count,
    extract_operator,
    make_sequential,
)
from parser_text import (
    _is_real_action,
    split_condition_action,
)
from parser_defaults import (
    _OR_CARD_TYPE_PAIR_RE,
    _apply_ability_filter,
    _or_card_types_in,
)
from parser_vocab import _heart_ref_ids
from parser_fields import (
    _quoted_names,
    detect_exclude_self,
    extract_max,
    extract_optional,
)
from parser_cascade_furthermore import _rest_to_discard_node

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


def _apply_card_property_filter(d, text):
    """Extract a card-property filter (e.g. has_blade_heart) from `text`.

    "…を持たない" maps to negation=True (e.g. "ブレードハートを持たない").
    Sets nothing when the dict already carries a card_property.
    """
    if d.get("card_property"):
        return
    if "ブレードハートを持たない" in text:
        d["card_property"] = "has_blade_heart"
        d["negation"] = True
    elif "ブレードハートを持つ" in text:
        d["card_property"] = "has_blade_heart"
    elif HAS_SCORE_ICON in text:
        d["card_property"] = "has_score_icon"


def _build_reveal_leg(select_text):
    """Build the select_cards leg for 'reveal → add → discard' patterns.

    F3: this is ONE of the four reveal-and-take output shapes — the flag
    encoding (`reveal: True` + `discard_remaining: True` on a single
    select_cards node). It used to extract every take-side filter inline, which
    is exactly how defect A1 happened: heart_color_count was read everywhere
    except here, so every 「…を1枚公開して手札に加え…」 card silently accepted a
    card printing one heart04. The extraction now goes through the single
    shared _extract_select_card_filters (see F4), so a clause fixed once covers
    this leg too.

    The old `fp`/`sa_text` parameters were dead — only `select_text` was ever
    read — and the one caller passed the full post-その中から text, so the
    signature collapse is behaviour-preserving.
    """
    result = {
        "action": "select_cards",
        "destination": "hand",
        "discard_remaining": True,
        "reveal": True,
    }
    _extract_select_card_filters(result, select_text)
    return result


def _add_or_card_types_if_needed(d, text):
    """「メンバーカードか…ライブカード」 — record or_card_types, drop card_type."""
    if _OR_CARD_TYPE_PAIR_RE.search(text):
        or_types = _or_card_types_in(text)
        if or_types:
            d["or_card_types"] = or_types
            d.pop("card_type", None)


def _add_heart_color_threshold(d, text):
    """Extract heart color count threshold from patterns like 'heart05を2個以上' or 'heart05を2以上'.

    The corpus spells the counter word three ways for this one clause — 個, つ, and 枚, with
    the counter optional ('heart05を2以上'). Accepting only 個 silently dropped the count on
    every 「〜をNつ以上持つ」 card, degrading the filter to mere colour PRESENCE: a member
    printing one heart04 satisfied 「ハートにheart04を2つ以上持つ」. See
    docs/FINDINGS.md §A1.

    Stores as heart_color_count on the dict.
    """
    if "heart_color_count" in d or "heart_colors" not in d:
        return
    m = re.search(rf"{HEART_ICON_ID}を(\d+)(?:個|つ|枚)?以上", text)
    if m:
        count = as_int(m.group(2))
        if count > 0:
            d["heart_color_count"] = count


# _apply_ability_filter lives in parser_defaults.py (leaf module); imported
# at top so _handle_cost_modification there and _enrich_from_text below share
# the one implementation.


def _enrich_from_text(d, text):
    """Add common fields (count, max, card_type, heart_colors, optional, group_names, cost_limit) from text."""
    c = extract_count(text)
    if c:
        d["count"] = c
    if extract_max(text):
        d["max"] = True
    ct = extract_card_type(text)
    if ct and "or_card_types" not in d:
        d["card_type"] = ct
    hc = _heart_ref_ids(text, unique=True)
    if hc:
        d["heart_colors"] = hc
        _add_heart_color_threshold(d, text)
        if detect_require_all_hearts(text):
            d["require_all_heart_colors"] = True
    if extract_optional(text):
        d["optional"] = True
    # group_names is deliberately NOT extracted here (G1): for select legs the
    # central walk in _enrich_card_pool_filters is the one place that reads it, from
    # the leg's own text. A per-builder call here was the redundancy that made
    # "dropping one changes nothing" true — and a new clause then needed one edit per
    # builder. Non-pool callers of this helper do not exist.
    # Extract 「」-bracketed character names (e.g. 「朝香果林」のメンバーカード)
    char_names = _quoted_names(text)
    if char_names:
        d["characters"] = list(dict.fromkeys(char_names))
    cl = extract_cost_limit(text)
    if cl:
        d["cost_limit"] = cl
    op = extract_operator(text)
    if op:
        d["cost_limit_operator"] = op
    # Dynamic cost from revealed card (e.g. "公開したカードのコスト以下")
    if "公開したカードのコスト" in text:
        d["cost_from_revealed"] = True
        if "以下" in text and "cost_limit_operator" not in d:
            d["cost_limit_operator"] = "<="
    _add_score_threshold(d, text)
    _apply_ability_filter(d, text)


# ONE extraction for the take-side filters of a 「その中から」 select leg.
#
# F3: the reveal-and-take mechanic had four output shapes, and inside the
# look_and_select family the reveal leg ran its own inline extraction while the
# plain leg called _enrich_from_text — two implementations of one extraction,
# chosen per builder. That choice is the defect generator: it is how the
# reveal leg came to drop heart_color_count (A1) while the plain leg carried
# it, and nobody could tell from one card whether the other shape was also
# missing the clause. This is the union of the two; every rest-to-discard leg
# builder calls it, so the next clause has exactly one home.
#
# Union contents: _enrich_from_text (count, max, card_type, heart_colors +
# threshold + require_all, optional, group_names, characters, cost_limit +
# operator, cost_from_revealed, score threshold, ability filter), the
# card-property filter the reveal leg read inline, the per-group clause only
# the reveal leg read, and the or-card-type pair both shapes must normalise.
def _extract_select_card_filters(d, text):
    """Fill every take-side filter a select leg's text prints (idempotent)."""
    _enrich_from_text(d, text)
    _apply_card_property_filter(d, text)
    pg = re.search(r"各グループ名につき(\d+)枚ずつ", text)
    if pg:
        d["per_group"] = True
        d["per_group_count"] = as_int(pg.group(1))
    _add_or_card_types_if_needed(d, text)


# 「スコアN以上の…カード」 filters a LIVE CARD by its printed score. The engine has no
# score filter of its own, but CardFilter's cost_limit is compared against
# `c.cost.or(c.score)` (ability/util.rs), and a live card has no cost — so cost_limit is
# exactly the score comparison for a live card. Negative lookahead on 合計 keeps
# 「スコアの合計が6以上」 (an aggregate over a ZONE) out of this: that is a different
# quantity and is handled by comparison_condition, not by a per-card filter.
_SCORE_THRESHOLD_RE = re.compile(r"スコア(?!の合計)(?:[０-９]|\d)+の?以上")
_SCORE_THRESHOLD_RE_BELOW = re.compile(r"スコア(?!の合計)(?:[０-９]|\d)+の?以下")


def _add_score_threshold(d, text):
    """Map 「スコアN以上の/以下の<live card>」 onto cost_limit + cost_limit_operator.

    Only for a card_type that is a live card: a member has a cost and no score, so
    routing a スコア clause into cost_limit on a member filter would compare the wrong
    quantity. See docs/FINDINGS.md §A2.
    """
    if "cost_limit" in d:
        return
    ct = d.get("card_type") or d.get("card_types")
    if not (isinstance(ct, str) and "live" in ct):
        return
    m = _SCORE_THRESHOLD_RE.search(text)
    if m:
        digits = "".join(ch for ch in m.group(0) if ch.isdigit())
        d["cost_limit"] = int(digits.translate({ord(c): str(i) for i, c in enumerate("０１２３４５６７８９")}))
        d["cost_limit_operator"] = ">="
        return
    m = _SCORE_THRESHOLD_RE_BELOW.search(text)
    if m:
        digits = "".join(ch for ch in m.group(0) if ch.isdigit())
        d["cost_limit"] = int(digits.translate({ord(c): str(i) for i, c in enumerate("０１２３４５６７８９")}))
        d["cost_limit_operator"] = "<="


# Actions whose candidate pool is a SET OF CARDS, so any printed 「〜のカード」 clause in
# the node's own text is a filter on that pool. Nodes outside this set (move_cards from a
# known zone, position_change, gain_resource, ...) are left alone: their `text` is prose
# and running a card filter over it invents constraints the card never printed.
_CARD_POOL_ACTIONS = frozenset({
    "select", "select_cards", "look_and_select", "reveal", "reveal_until_live_card",
})

# The subset of card-pool actions whose OWN text is a take clause, so a 『X』 group in
# it is a filter on the take. look_and_select/reveal parents are excluded: their text
# is the whole effect, where a group can name the CONDITION's scope instead of the
# pool's (G1 — see _enrich_card_pool_filters).
_SELECT_POOL_ACTIONS = frozenset({"select", "select_cards"})


def _enrich_card_pool_filters(node, inherited_text=None):
    """Fill in card filters the node's text prints but its builder did not extract.

    Clause extraction used to be opt-in per builder: `_add_heart_color_threshold` had 4
    call sites, `_apply_card_property_filter` 4, `_add_or_card_types_if_needed` 4,
    `_enrich_from_text` 6 — all clustered in one family of look/select builders — while
    roughly fifty other effect rules built their own `select`/`reveal` nodes and got no
    clause extraction at all. That opt-in-ness is the structural cause of two real defects
    found on 2026-09-30: a heart-count threshold dropped on PL!S-bp5-007-AR because
    `_build_reveal_add_discard` never called the helper, and a score threshold dropped
    everywhere because the clause had no extractor until it was added at two separate
    exits. See docs/FINDINGS.md §A1/§A2 and
    docs/PARSER_CONSOLIDATION_SWEEP.md §F4.

    Walking the finished tree once removes the choice: a new clause goes in here, and every
    card-pool node gets it regardless of which rule built it.

    `inherited_text` matters. A nested pool node usually does NOT repeat the clause in its
    own `text` — the printed prose is split once and the filter is stated once, on the
    parent, with the child carrying only the mechanics. PL!S-bp5-007-AR is exactly that
    shape: the `look_and_select` node holds the full 「ハートにheart04を2つ以上持つ…」 text
    and its `select_action` child has NO `text` at all. Reading only a node's own text
    therefore skips precisely the nodes that need the help most, so a node with no text of
    its own falls back to the nearest ancestor's.

    Conservative by construction — a field is only ever ADDED, never overwritten, and only
    when the effective text actually contains the clause:

      * `heart_colors` / `heart_color_count` — 「ハートにheartNNを…持つ」
      * `card_property`            — from コストN / ブレードハート etc.
      * `exclude_self`             — via the single shared detector
      * `cost_limit`               — スコアN以上 on a live card, via _add_score_threshold
      * `group_names`              — 『X』 on a SELECT leg, from its OWN text only

    `group_names` reads the node's own text, never the inherited one: a group in an
    ancestor's prose can be the CONDITION's group (「『蓮ノ空』のメンバーがいる場合、
    …その中から1枚を手札に加え…」), and a look pool is never group-restricted — only the
    take clause's own group is a filter. Measured on the corpus: own-text reading
    reproduces all 33 builder-set values on select/select_cards legs and adds none on
    the legs that carry no group, which is what made the fold safe (see the G1 row in
    docs/FINDINGS.md). It is also why this is the one field here restricted to the
    select-like actions rather than every card-pool action.
    """
    if not isinstance(node, dict):
        return
    own_text = node.get("text") or ""
    effective = own_text or (inherited_text or "")
    if node.get("action") in _CARD_POOL_ACTIONS and effective:
        if "heart_colors" not in node:
            hc = _heart_ref_ids(effective, unique=True)
            if hc:
                node["heart_colors"] = hc
        if "heart_color_count" not in node:
            _add_heart_color_threshold(node, effective)
        if "card_property" not in node:
            _apply_card_property_filter(node, effective)
        if "exclude_self" not in node and detect_exclude_self(effective):
            node["exclude_self"] = True
        _add_score_threshold(node, effective)
        if node.get("action") in _SELECT_POOL_ACTIONS and "group_names" not in node:
            gns = extract_all_groups(own_text)
            if gns:
                node["group_names"] = gns
    for value in list(node.values()):
        if isinstance(value, dict):
            _enrich_card_pool_filters(value, effective)
        elif isinstance(value, list):
            for item in value:
                if isinstance(item, dict):
                    _enrich_card_pool_filters(item, effective)


def _apply_or_select_criteria(result, select_text):
    m = re.search(
        r"([^か。：\n]+)か([^か。：\n]+)(?=を(?:1枚|\d+枚|好きな枚数|すべて|公開|手札|デッキ|控え室|戻す))",
        select_text,
    )
    if not m:
        return
    part1, part2 = m.group(1).strip(), m.group(2).strip()

    # Clean up part1 and part2 (remove leading context fragments)
    for prefix in (
        "その中から",
        "自分のステージにいる",
        "自分の手札にある",
        "控え室にある",
    ):
        if part1.startswith(prefix):
            part1 = part1[len(prefix) :].strip()

    parts = [part1, part2]
    parsed_parts = []
    has_ability_filter = False

    for p in parts:
        p_dict = {}
        gns = extract_all_groups(p)
        if gns:
            p_dict["group_names"] = gns
        ct = extract_card_type(p)
        if ct:
            p_dict["card_type"] = ct
        if "ブレードハートを持つ" in p:
            p_dict["card_property"] = "has_blade_heart"
        elif "ブレードハートを持たない" in p:
            p_dict["card_property"] = "has_blade_heart"
            p_dict["negation"] = True

        if "能力を持たない" in p or "能力も持たない" in p:
            p_dict["ability_filter"] = "no_ability"
            has_ability_filter = True
        elif "能力を持つ" in p:
            p_dict["ability_filter"] = "has_ability_type"
            has_ability_filter = True
            trig_list = re.findall(r"【([^】]+)】", p)
            if not trig_list:
                trig_list = re.findall(r"\{\{[^|]+\|([^}]+)\}\}", p)
            if trig_list:
                p_dict["ability_filter_triggers"] = trig_list

        parsed_parts.append(p_dict)

    if has_ability_filter:
        or_filters = []
        for p_dict in parsed_parts:
            f = {}
            if "ability_filter" in p_dict:
                f["ability_filter"] = p_dict["ability_filter"]
            if "ability_filter_triggers" in p_dict:
                f["ability_filter_triggers"] = p_dict["ability_filter_triggers"]
            or_filters.append(f)
        result["or_ability_filters"] = or_filters
        # The pair defines the COMPLETE ability filter, so any single
        # ability_filter read from the same text must go. The engine ANDs the
        # top-level filter with the branches (ability/util.rs
        # check_ability_filter — the "ignored when or_ability_filters present"
        # comment there does not match the code), so a naive top-level read of
        # an OR text («能力を持たない» + «能力を持つ» both present) silently
        # kills the branch it failed to parse. PL!-bp6-002-P/R 絢瀬絵里 is
        # exactly that shape: with a top-level no_ability_type/常時 filter
        # layered on, its 「か常時能力を持つ『μ's』のカード」 half could never
        # be selected. Popping here keeps the parse equal to the printed か.
        for k in ("ability_filter", "ability_filter_triggers"):
            result.pop(k, None)
    else:
        # Only add options when parts have meaningful discriminating criteria
        # (group_names or card_property). Differences only in card_type are already
        # captured in or_card_types and don't need a separate options list.
        meaningful = any(
            "group_names" in p or "card_property" in p for p in parsed_parts
        )
        if meaningful:
            result["options"] = parsed_parts


def _build_or_destination_followup(select_text):
    """Generate a followup_action for 'debut to stage OR add to hand' pattern.

    The select_action handles the default (destination=hand). The followup
    presents an optional choice to debut the selected card to an empty stage
    area instead, using a move from hand → stage.
    """
    result = {
        "action": "choice",
        "optional": True,
        "text": select_text,
        "options": [
            {
                "action": "move_cards",
                "source": "hand",
                "destination": "stage",
                "card_type": "member_card",
                "count": 1,
                "text": "自分のステージのメンバーのいないエリアに登場させる",
            }
        ],
    }
    return result


def _build_look_select_actions(select_text):
    res = _build_look_select_actions_inner(select_text)
    if isinstance(res, dict):
        _apply_or_select_criteria(res, select_text)
    return res


def _build_look_select_with_followup(select_text, effect_result):
    """Build select_action and promote followup_action to the effect level."""
    sa = _build_look_select_actions(select_text) or {}
    effect_result["select_action"] = sa
    if isinstance(sa, dict) and "followup_action" in sa:
        effect_result["followup_action"] = sa.pop("followup_action")


# 「好きな枚数を好きな順番で…」 — take any number, in any order, onto the deck.
# Each row is the pair of phrases that identify the shape, the destination the
# selected cards go to, and any extra fields the shape needs (non-empty only
# for the one that routes the rest somewhere other than the discard). Tested in
# order, first match wins.
_ANY_NUMBER_DECK_MODES = (
    (
        ("好きな枚数を好きな順番でデッキの上に置き", "残りを控え室に置く"),
        "deck_top",
        {},
    ),
    (
        # C7 黒澤ダイヤ ab#1
        ("好きな枚数を好きな順番でデッキの下に置き", "残りを控え室に置く"),
        "deck_bottom",
        {},
    ),
    (
        # C8: to the top, the rest to the bottom (小原鞠莉 ab#0)
        (
            "好きな枚数を好きな順番でデッキの上に置き",
            "残りを好きな順番でデッキの下に置く",
        ),
        "deck_top",
        {
            "remainder_destination": "deck_bottom",
            "remainder_placement_order": "any_order",
        },
    ),
)

# Where a selected card goes when the text does not spell it out. deck_top is
# tested first because a select clause usually names BOTH 「デッキの上に置く」 (the
# selected card) and 「残りを控え室に置く」 (the rest), and the first is the one
# that describes the selection.
_SELECT_DESTINATION_PHRASES = (
    # ver.1.09 (LL-bp8-001-R＋ ab#0): 「メンバーカードを1枚公開し、このメンバー
    # の下に置いてもよい。残りを控え室に置く」 — the SELECTED card goes under
    # this member and only the REMAINDER is discarded. This phrase must be
    # tested before 「控え室に置く」 because one select clause names both.
    (("このメンバーの下に置",), "under_member"),
    (("デッキの上に置く", "デッキの上に", "デッキの一番上に"), "deck_top"),
    (("手札に加える", "手札に加え"), "hand"),
    (("控え室に置く",), "discard"),
)


def _try_any_number_to_deck(result, select_text):
    """Fill in the 「好きな枚数を好きな…」 shape. True when it matched."""
    for phrases, destination, extra in _ANY_NUMBER_DECK_MODES:
        if not all(phrase in select_text for phrase in phrases):
            continue
        result["destination"] = destination
        result["placement_order"] = "any_order"
        result["any_number"] = True
        result["reveal"] = False
        if extra:
            result.pop("discard_remaining", None)
            result.update(extra)
        return True
    return False


def _fill_select_count_and_type(result, text):
    """The card count and card type a select clause states."""
    count = extract_count(text)
    if count:
        result["count"] = count
    card_type = extract_card_type(text)
    if card_type:
        result["card_type"] = card_type


def _build_look_select_actions_inner(select_text):
    """Build the select_action for その中から patterns."""
    result = {"action": "select_cards", "discard_remaining": True}
    result["text"] = select_text

    # Pattern: reveal → add → discard. ONE builder for the leg (F3): the
    # filters come from the shared _extract_select_card_filters, not from a
    # private inline copy — defect A1 was the inline copy missing a clause.
    if "手札に加え" in select_text and "残りを控え室に置く" in select_text:
        parts = re.split(r"[、。]", select_text)
        if len(parts) >= 2:
            first_part = parts[0].strip()
            if "公開し" in first_part:
                return _build_reveal_leg(select_text)
            if "公開し" not in first_part:
                result["destination"] = "hand"
                _fill_select_count_and_type(result, select_text)
                _extract_select_card_filters(result, select_text)
                if extract_optional(select_text):
                    result["optional"] = True
                # 「カードを…エリアに登場させるか、手札に加える」 — an either-or
                # between appearing and adding.
                if "登場させる" in select_text:
                    followup = _build_or_destination_followup(select_text)
                    if followup:
                        result["followup_action"] = followup
                return result

    if _try_any_number_to_deck(result, select_text):
        return result

    # Issue 12: hand + deck_top remainder ("1枚を手札に加え、残りをデッキの上に戻す")
    if "手札に加え" in select_text and "残りをデッキの上" in select_text:
        result["destination"] = "hand"
        result["reveal"] = False
        result.pop("discard_remaining", None)
        result["remainder_destination"] = "deck_top"
        _fill_select_count_and_type(result, select_text)
        _enrich_from_text(result, select_text)
        _add_or_card_types_if_needed(result, select_text)
        return result

    # Default: detect destination from text
    for phrases, destination in _SELECT_DESTINATION_PHRASES:
        if any(phrase in select_text for phrase in phrases):
            result["destination"] = destination
            break
    # 「公開し、このメンバーの下に置いてもよい」 reveals the selected card.
    # Scoped to the under_member leg so the other default legs keep their
    # historical unrevealed encoding exactly as before.
    result["reveal"] = result.get("destination") == "under_member" and "公開し" in select_text

    # Propagate selection criteria
    _enrich_from_text(result, select_text)

    # A heart-coloured clause with no stated destination is a hand gain.
    if result.get("destination") is None and (
        "{{heart_" in select_text or "ハートに" in select_text
    ):
        result["destination"] = "hand"

    _apply_card_property_filter(result, select_text)

    return result


def _try_heart_select_reveal(text):
    """好きなハートの色を指定 + 公開 + その中から — choose heart, reveal, select from revealed.

    Handles the Maki bp6 pattern:
      "好きなハートの色を1つ指定する。その後、デッキの上からカードをN枚公開する。
       公開されたカードの中に...条件...合計N枚含まれる場合、その中から..."
    → sequential [specify_heart_color, conditional_on_result(reveal→cond→followup), cleanup]
    """
    if "好きなハートの色" not in text or "公開" not in text or "その中から" not in text:
        return None
    # Split on "その中から"
    parts = text.split("その中から", 1)
    before = parts[0].strip()
    after = parts[1].strip() if len(parts) > 1 else ""
    # Extract heart color selection and reveal from before-text
    # "好きなハートの色を1つ指定する。その後、..."
    if "その後、" in before:
        _, rest = before.split("その後、", 1)
    else:
        rest = before
    # Extract reveal instruction: "自分のデッキの上からカードを5枚公開する"
    reveal_m = re.search(r"デッキの上からカードを(\d+)枚公開", rest)
    if not reveal_m:
        return None
    reveal_count = as_int(reveal_m.group(1))
    # Parse the "合計N枚含まれる場合" condition from the before-text
    # "公開されたカードの中に...合計N枚含まれる場合"
    heart_match_condition = None
    cond_m = re.search(
        r"公開されたカードの中に.+?合計(\d+)枚含まれる場合",
        before,
    )
    if cond_m:
        cond_count = as_int(cond_m.group(1))
        heart_match_condition = {
            "type": "all_revealed_match_heart_color",
            "count": cond_count,
            "operator": ">=",
            "cache": True,
            "text": f"公開されたカードの中に指定した色に合致するカードが合計{cond_count}枚含まれる場合",
        }
    # Parse the after-text for the followup actions
    # after = "『μ's』のカードを1枚手札に加え、...公開した残りのカードを控え室に置く"
    select_actions = _build_look_select_actions(after) or {}
    # Check if gain_resource is already nested in select_actions or needs standalone handling
    has_blade = BLADE_ICON in after or "ブレード" in after
    blade_count = after.count(BLADE_ICON)
    if blade_count == 0 and has_blade:
        m = re.search(r"ブレード", after)
        blade_count = len(re.findall(r"ブレード", after))
    seq = []
    # Step 1: specify heart color
    seq.append(
        {
            "action": "specify_heart_color",
            "choice": True,
            "target": "self",
            "text": "好きなハートの色を1つ指定する",
        }
    )
    # Step 2: reveal + conditional_on_result wrapping the followup actions
    # The condition lives ONLY on the conditional_on_result wrapper —
    # select_cards and gain_resource inside have NO conditions so they
    # never get re-evaluated against stale state (revealed_cards was
    # modified by select_cards filtering).
    cond_on_result = {
        "action": "conditional_on_result",
        "text": f"自分のデッキの上からカードを{reveal_count}枚公開する",
        "primary_effect": {
            "action": "reveal",
            "source": "deck_top",
            "count": reveal_count,
            "target": "self",
            "text": f"自分のデッキの上からカードを{reveal_count}枚公開する",
        },
    }
    if heart_match_condition:
        cond_on_result["result_condition"] = heart_match_condition
    followup_actions = []
    if select_actions.get("action") == "select_cards":
        # `text` is the take clause, carried so the central passes
        # (_enrich_card_pool_filters / _walk_propagate_text_context_fields) can
        # reach this hand-built node: it selects from `revealed_cards`, so a
        # 『X』 in its clause is a filter on the take, and a node with no text is
        # invisible to every central mechanism. G1.
        sel = {
            "action": "select_cards",
            "source": "revealed_cards",
            "text": select_actions.get("text") or after,
            "count": select_actions.get("count", 1),
            "destination": select_actions.get("destination", "hand"),
        }
        if select_actions.get("group_names"):
            sel["group_names"] = select_actions["group_names"]
        if select_actions.get("card_type"):
            sel["card_type"] = select_actions["card_type"]
        if select_actions.get("card_property"):
            sel["card_property"] = select_actions["card_property"]
        if select_actions.get("negation") is not None:
            sel["negation"] = select_actions["negation"]
        followup_actions.append(sel)
    if blade_count > 0:
        gr = {
            "action": "gain_resource",
            "resource": "blade",
            "count": blade_count,
            "duration": "live_end",
            "text": "ブレードを得る",
        }
        followup_actions.append(gr)
    if followup_actions:
        cond_on_result["followup_action"] = make_sequential({}, followup_actions)
    seq.append(cond_on_result)
    # Step 3: discard remaining revealed cards (unconditional cleanup)
    seq.append(
        {
            "action": "move_cards",
            "source": "revealed_cards",
            "destination": "discard",
            "count": 0,
            "all": True,
            "text": "公開した残りのカードを控え室に置く",
        }
    )
    return make_sequential({"text": text}, seq)


# Zones a look_action reads from. The stage and the hand are never named as a
# look source, so a condition mentioning them does not say where to look.
_LOOK_SOURCE_EXCLUDED_ZONES = ("stage", "hand")

# 「その後」 — the clause after it runs once the look_and_select has resolved.
_SONOGO_SPLIT_RE = re.compile(r"[。、]?\s*その後[、。]?\s*")

# A trailing 「。N以上の場合、…」 / 「。そうした場合、…」 is a followup action,
# not part of the select filter.
_COND_FOLLOWUP_RE = re.compile(r"[。]\s*(?:(\d+以上の場合、)|(そうした場合、))")

# A shorthand followup condition ("30以上の場合") names no comparison type,
# group, location, card type or aggregate, so it borrows them from the parent.
_FOLLOWUP_INHERITED_FIELDS = (
    "comparison_type",
    "group_names",
    "location",
    "card_type",
    "aggregate",
)


def _look_action_for(result, text):
    """Build the look half of a 「…その中から…」 effect.

    A condition naming a zone becomes the look source, so the engine looks
    where the condition was about rather than at a default (「ライブカード置き場に
    カードが2枚以上ある場合、その从中から…」 looks at the live-card zone). A
    condition with no zone, or an unparseable look clause, falls back to
    whatever the look text parses to on its own.
    """
    prefix = re.search(r"(.+?)その中から", text)
    if not prefix:
        return
    cond_text, action_text = split_condition_action(prefix.group(1).strip())
    cond = parse_condition(cond_text) if cond_text else None
    if _is_real_condition(cond):
        result["condition"] = cond
        zone = cond.get("location")
        if zone and zone not in _LOOK_SOURCE_EXCLUDED_ZONES:
            if action_text:
                parsed = parse_action(action_text)
                if _is_real_action(parsed):
                    parsed.setdefault("source", zone)
                    result["look_action"] = parsed
            else:
                look = {"action": "look_at", "source": zone, "target": "self"}
                if zone == "live_card_zone":
                    look["all"] = True
                result["look_action"] = look
    if "look_action" not in result and action_text:
        parsed = parse_action(action_text)
        if _is_real_action(parsed):
            result["look_action"] = parsed


def _split_cond_followup(select_text):
    """Peel a trailing conditional clause off the select text.

    Returns (select_text, followup_text_or_None).
    """
    split = _COND_FOLLOWUP_RE.search(select_text)
    if not split:
        return select_text, None
    followup = select_text[split.start() + 1 :].strip()  # skip the period
    if followup.startswith("そうした場合、"):
        followup = followup[len("そうした場合、") :].strip()
    return select_text[: split.start()].strip(), followup


def _build_select_with_followup(result, select_text):
    """Build the select half, plus any 「その後」 followup it names."""
    parts = _SONOGO_SPLIT_RE.split(select_text, maxsplit=1)
    if len(parts) == 1:
        _build_look_select_with_followup(select_text, result)
        return
    _build_look_select_with_followup(parts[0].strip(), result)
    followup_text = parts[1].strip()
    if not followup_text:
        return
    parsed = parse_effect(followup_text)
    if parsed:
        result["followup_action"] = parsed


def _apply_conditional_followup(result, cond_followup):
    """Attach a trailing 「…の場合、…」 clause as the followup action."""
    if not cond_followup:
        return
    parsed = parse_effect(cond_followup)
    if not parsed or parsed.get("action") == "custom":
        return
    parent_cond = result.get("condition")
    if isinstance(parent_cond, dict):
        follow_cond = parsed.get("condition") or {}
        if follow_cond.get("type") == "comparison_condition":
            for field in _FOLLOWUP_INHERITED_FIELDS:
                if field in parent_cond and field not in follow_cond:
                    follow_cond[field] = parent_cond[field]
            # cost_total is special: it comes from the followup's own count (the
            # threshold in "N以上"), not from the parent's.
            if "cost_total" in parent_cond and "cost_total" not in follow_cond:
                follow_cond["cost_total"] = follow_cond.get(
                    "count", parent_cond["cost_total"]
                )
    # A その後 followup may already be there, so the conditional runs after it.
    existing = result.get("followup_action")
    result["followup_action"] = (
        make_sequential({}, [existing, parsed]) if existing else parsed
    )


def _try_look_and_select(text):
    """その中から — look_at + select + action."""
    if "その中から" not in text:
        return None
    # When "その中から" follows a zone+count condition (e.g. "ライブカード置き場に
    # カードが2枚以上ある場合、その中から..."), the selection operates directly
    # on that zone's cards — not on a previously looked-at set. Skip this handler
    # so the text falls through to _try_conditional_sequential which correctly
    # extracts the condition and produces a non-look-based sequential output.
    if re.search(r"にカードが\d+枚以上ある場合", text.split("その中から")[0]):
        return None
    result = {"text": text, "action": "look_and_select"}
    _look_action_for(result, text)
    select_clause = re.search(r"その中から(.+)", text)
    if select_clause:
        # Issue 12: split off a trailing period-separated conditional
        # ("...戻す。N以上の場合、さらに...") so it becomes a separate followup
        # action rather than part of the select filter.
        select_text, cond_followup = _split_cond_followup(
            select_clause.group(1).strip()
        )
        _build_select_with_followup(result, select_text)
        _apply_conditional_followup(result, cond_followup)
    return result


# `_rest_to_discard_node` moved with the furthermore band to
# parser_cascade_furthermore.py (A9/D79); re-exported at the imports.
def _set_reveal_until_chosen_card(text, result):
    cost_match = extract_cost_comparison(text)
    first = {
        "action": "select",
        "or_card_types": ["live_card", "member_card"],
        "count": 1,
        "all": False,
    }
    if cost_match:
        first["cost_limit"] = cost_match["value"]
        first["cost_limit_operator"] = cost_match["operator"]
    make_sequential(
        result,
        [
            first,
            {
                "action": "reveal",
            "source": "deck_top",
            "count": 1,
            "multiple_targets": True,
            "all": False,
        },
        {
            "action": "move_cards",
            "source": "looked_at",
            "destination": "hand",
            "count": 1,
            "all": False,
        },
        _rest_to_discard_node(),
    ]
)


_try_reveal_until_chosen_card = EffectPattern(
    condition=lambda t: "ライブカードか" in t
    and "メンバーカードのどちらか" in t
    and "選んだカードが公開されるまで" in t,
    action="sequential",
    setter=_set_reveal_until_chosen_card,
)
