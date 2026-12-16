"""Action defaults / normalization for ability_extraction (P3 extraction, D49).

Leaf module: imports parser_utils / parser_text / parser_vocab /
parser_fields only. Section moved line-identical from parser.py
("CONSOLIDATED NORMALIZATION" through _fill_defaults), plus
_blade_icon_is_target_filter (its sole band caller lives here).
"""

import re
from functools import lru_cache
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    ALL_HEART_ICON,
    BLADE_ICON,
    ENERGY_ICON,
    HAS_ALL_BLADE_ICON,
    HAS_DRAW_ICON,
    HAS_SCORE_ICON,
    HEART_ICON,
    _ALL_KW_RE,
    _COUNT_PATTERNS,
    _MEMBER_QUANTIFIER_RE,
    _PLURAL_MEMBER_SUBJECT_RE,
    _UNSET,
    as_int,
    detect_position_matches,
    detect_require_all_hearts,
    extract_cost_limit,
    extract_count,
    extract_destination,
    extract_dynamic_count,
    extract_operator,
    extract_source,
    extract_target,
    make_sequential,
)
from parser_text import (
    COST_CHANGE_VERBS,
    extract_blade_limit,
    extract_heart_colors_from_text,
)
from parser_vocab import (
    _heart_count,
    _heart_ids_gained,
    _heart_label_counts,
    _uniform_count,
)
from parser_fields import apply_group_exclusions, extract_max, extract_optional

def _blade_icon_is_target_filter(text: str) -> bool:
    """True when the {{icon_blade.png|ブレード}} icon describes the TARGET member's
    blade count (e.g. "ブレードを4つ以上持つ『虹ヶ咲』のメンバー") rather than a
    resource being granted. Used to keep the concurrent heart+blade-grant split
    from mistaking a blade-count filter for a blade gain (fix D19)."""
    if "ブレードの数が" in text:
        return True
    # The blade icon sits inside a "持つ" clause that precedes the gain clause.
    gain_head = text.split("得る", 1)[0]
    return bool(re.search(r"{{icon_blade\.png\|ブレード}}[^得]*持つ", gain_head))


# ======================================================================
# COST-MODIFICATION & DYNAMIC-COUNT ACTION FIELDS
# ======================================================================
# Moved here from parser.py (and _apply_ability_filter from
# parser_cascade.py) so parser_rules.py — the _ACTION_RULES dispatch
# table — imports every helper it needs from leaf modules and never
# imports parser.py. That removes the last import cycle in the parser
# package: parser.py now imports parser_rules at module top, and the
# old call-time lazy import in parse_action is gone. Behaviour is
# verbatim; regen must stay zero-diff.
# ======================================================================


# 「{{icon.png|…}}能力を持つ」 — the trigger icon an ability-filter clause pins
# the filter to. The two forms differ: the positive one wants the icon's FILE
# name, the negative ones the text label printed beside it.
_ABILITY_ICON_NAME_RE = re.compile(r"\{\{(\w+)\.png\|")
_ABILITY_ICON_LABEL_RE = re.compile(r"\{\{([^}]+?)\.png\|([^}]+?)\}\}能力")
_ABILITY_ICON_LABEL_ALL_RE = re.compile(r"\{\{([^}]+?)\.png\|([^}]+?)\}\}能力も")


def _apply_ability_filter(d, text):
    """Read an 「…能力を持つ / 能力を持たない」 ability filter out of the text.

    The filter names a kind of ability and, when a trigger icon pins it, which
    trigger types that kind is allowed to have. 「能力も持たない」 lists several
    icons, so its filter is satisfied by any of them; an unadorned
    「能力を持たない」 is a plain no-ability filter with no trigger restriction.
    """
    if "能力を持つ" in text and "能力を持たない" not in text:
        d["ability_filter"] = "has_ability"
        icon = _ABILITY_ICON_NAME_RE.search(text)
        if icon:
            d["ability_filter_triggers"] = [icon.group(1)]
        return
    if "能力を持たない" not in text and "能力も持たない" not in text:
        return
    labelled = _ABILITY_ICON_LABEL_RE.search(text)
    if labelled:
        d["ability_filter"] = "no_ability_type"
        d["ability_filter_triggers"] = [labelled.group(2)]
        return
    if "能力も" in text:
        d["ability_filter"] = "no_ability_type"
        triggers = [label for _, label in _ABILITY_ICON_LABEL_ALL_RE.findall(text)]
        if triggers:
            d["ability_filter_triggers"] = triggers
        return
    d["ability_filter"] = "no_ability"


def _ic(t, tag):
    return t.count(tag) or None


def _handle_dynamic_count(text, action):
    """Handle dynamic count patterns in look_at actions."""
    # Check for dynamic count patterns (e.g., "スコアに2を足した数に等しい枚数")
    dynamic_count = extract_dynamic_count(text)
    if dynamic_count:
        action["dynamic_count"] = dynamic_count
    return action


# 「コストはNになる」 — the cost is SET rather than added to or subtracted from.
_COST_SET_RE = re.compile(r"コスト[はがを](\d+)になる")

# 「コストをN減る/増やす」 and 「コストを+N」 — the amount a cost change is worth.
_COST_DELTA_RE = re.compile(rf"コスト[はがを](\d+){COST_CHANGE_VERBS}")
_COST_SIGNED_RE = re.compile(r"コスト[をがは][+＋](\d+)")

# The operator a stated cost limit is qualified with. Ordered: an unqualified
# 「コスト10の」 means exactly that cost, so it is the fallback rather than a row.
_COST_LIMIT_OPERATORS = (
    ("以下", "<="),
    ("以上", ">="),
    ("未満", "<"),
    ("超", ">"),
)


def _apply_cost_operation(action, text):
    """Name what the cost change does: subtract, add, or set."""
    if "減る" in text or "減らす" in text or "マイナス" in text:
        action["operation"] = "subtract"
        return
    if "増える" in text or "増やす" in text or "プラス" in text or "コストを+" in text:
        action["operation"] = "add"
        return
    if not (_COST_SET_RE.search(text) or "コストは10になる" in text):
        return
    action["operation"] = "set"
    set_match = _COST_SET_RE.search(text)
    if set_match:
        action["value"] = as_int(set_match.group(1))
    # A hand-cost modifier is about the card being played, so the engine has to
    # read the card in hand rather than on the stage.
    if "このカード" in text or "このメンバーカード" in text:
        action["source"] = "hand"
        action["location"] = "hand"
        action["card_type"] = "member_card"


def _apply_cost_limit(action, text):
    """The cost range a modification applies to (e.g. 「コスト10の」)."""
    limit = extract_cost_limit(text)
    if limit is None:
        return
    action["cost_limit"] = limit
    for phrase, operator in _COST_LIMIT_OPERATORS:
        if phrase in text:
            action["cost_limit_operator"] = operator
            return
    action["cost_limit_operator"] = "="


def _apply_cost_value(action, text):
    """The numeric amount the cost change is worth."""
    delta = _COST_DELTA_RE.search(text)
    if delta:
        action["value"] = as_int(delta.group(1))
        return
    signed = _COST_SIGNED_RE.search(text)
    if signed:
        action["value"] = as_int(signed.group(1))


def _handle_cost_modification(text, action):
    """Handle cost modification patterns."""
    _apply_cost_operation(action, text)
    # Set location for hand-based cost reductions (手札にある/手札から)
    if "手札" in text:
        action["location"] = "hand"
    _apply_cost_limit(action, text)
    _apply_cost_value(action, text)
    icon_count = text.count(ENERGY_ICON)
    if icon_count > 0:
        action["count"] = icon_count
    # Replace コスト with energy texticon in the action text so the
    # frontend can render an icon instead of plain kanji for the bonus.
    # Also set count from value when no explicit icon count was found
    # (the +N value represents N energy units of cost bonus). Set/cost-becomes
    # modifiers (コストは10になる) do NOT get a count — only additive deltas do.
    if "value" in action and "コスト" in action.get("text", text):
        if "count" not in action and action.get("operation") != "set":
            action["count"] = action["value"]
        action["text"] = action.get("text", text).replace(
            "コスト", ENERGY_ICON, 1
        )
    # "このメンバーのコストを+Nする" → self_target (modifies only the activating card)
    if "このメンバー" in text:
        action["self_target"] = True
    # 「（トリガー）能力を持たない」 restricts WHICH cards the cost change
    # applies to. Derived at parse time rather than as a post-parse backfill
    # (dissolved FIX 7, formerly in the finalization pipeline).
    if "ability_filter" not in action and (
        "能力を持たない" in text or "能力も持たない" in text
    ):
        _apply_ability_filter(action, text)
    return action


# CONSOLIDATED NORMALIZATION
# ====================================================================
# parse_action() and _fill_defaults() — the main action parser.
# This is the fallback when no effect handler matches. It extracts
# source, destination, card_type, count and other fields from text,
# then _fill_defaults normalizes/validates the result.
# ====================================================================
# This section handles post-dispatch normalization of parsed actions,
# including card type inference, resource inference, and default filling.
#

# --- card-type vocabulary (ONE definition) -------------------------------
# Which Japanese phrase means which card type. Every card-type scan in the
# parser — `_infer_card_type`, `_fill_or_card_types`, the move_cards or/and
# expansion, the 『group』の<type> group scan — reads this table, so the
# recognised set can never drift between them.
CARD_TYPE_KEYWORDS = (
    ("live_card", "ライブカード"),
    ("member_card", "メンバーカード"),
    ("energy_card", "エネルギーカード"),
)

# Reverse lookups, named for the direction they read in.
CARD_TYPE_PHRASE = {card_type: phrase for card_type, phrase in CARD_TYPE_KEYWORDS}
CARD_TYPE_ID = {phrase: card_type for card_type, phrase in CARD_TYPE_KEYWORDS}

# The three phrases as one alternation, for building the "two card types
# joined by X" patterns below.
_CARD_TYPE_ALT = "|".join(phrase for _, phrase in CARD_TYPE_KEYWORDS)

# 「AかB」 is an either-or choice; 「AとB」 is a both-at-once requirement.
# Each is matched on the raw text to decide whether a list of card types is
# being expressed at all; `_card_types_in` then pulls the actual list out.
_OR_CARD_TYPE_PAIR_RE = re.compile(rf"({_CARD_TYPE_ALT}).*か.*({_CARD_TYPE_ALT})")
_AND_CARD_TYPE_PAIR_RE = re.compile(rf"({_CARD_TYPE_ALT}).*と.*({_CARD_TYPE_ALT})")

# 『group』のメンバーカード — which group a typed card count refers to.
_TYPED_GROUP_RE = re.compile(rf"『([^』]+)』の({_CARD_TYPE_ALT})")

# A bare typed card count (メンバーカード3枚) with no group named.
_TYPED_COUNT_RE = re.compile(rf"(?:{_CARD_TYPE_ALT})\d+枚")


def _card_types_in(text, in_text_order=False):
    """The card types named by `text`, from CARD_TYPE_KEYWORDS.

    `in_text_order` returns them in the order the phrases appear in the text
    (what 「AとB」 means); otherwise they come back in table order (what the
    either-or lists have always used).
    """
    found = [(phrase, card_type) for card_type, phrase in CARD_TYPE_KEYWORDS if phrase in text]
    if in_text_order:
        found.sort(key=lambda pair: text.index(pair[0]))
    return [card_type for _, card_type in found]


def _infer_card_type(text, action=None):
    """Infer card_type from text context."""
    # Check energy BEFORE broad メンバー match (エネルギーの下にメンバー may contain メンバー)
    if "エネルギーカード" in text:
        return "energy_card"
    # Ambiguous: text contains BOTH メンバーカード and ライブカード (e.g. "メンバーカードかライブカード")
    if "メンバーカード" in text and "ライブカード" in text:
        return "card"
    if "メンバーカード" in text or ("メンバー" in text and "エネルギー" not in text):
        return "member_card"
    if "ライブカード" in text:
        return "live_card"
    if "エネルギー" in text:
        return "energy_card"
    if "カード" in text:
        return "card"
    # Infer from source
    if action:
        src = action.get("source", "")
        if src == "stage":
            return "member_card"
        if src in (
            "deck",
            "deck_top",
            "hand",
            "discard",
            "revealed_cards",
            "revealed_remaining",
        ):
            return "card"
    return "card"


def _count_resource_icons(text):
    """Count resource icons in text (heart_XX, blade, energy)."""
    heart_count = _heart_count(text)
    blade_count = text.count(BLADE_ICON)
    energy_count = text.count(ENERGY_ICON)
    all_heart_count = text.count(ALL_HEART_ICON)
    total = heart_count + blade_count + energy_count + all_heart_count
    return total


# Which resource a gain is of, most specific first. The icon forms precede the
# word forms so 「{{icon_blade.png|ブレード}}」 reads as a blade gain, and a
# named heart icon beats a bare 「ハート」.
_RESOURCE_BY_PHRASE = (
    (BLADE_ICON, "blade"),
    (ENERGY_ICON, "energy"),
    ("{{heart_03.png|heart03}}", "heart03"),
    ("{{heart_02.png|heart02}}", "heart02"),
    ("{{heart_01.png|heart01}}", "heart01"),
    ("ブレード", "blade"),
    ("ハート", "heart"),
)


def infer_resource(d, text):
    """Infer resource type for gain_resource actions."""
    for phrase, resource in _RESOURCE_BY_PHRASE:
        if phrase in text:
            d["resource"] = resource
            return
    d["resource"] = "generic"


def _is_heart_gain(d, text):
    """True when the action is a heart (ハート) resource gain."""
    res = d.get("resource")
    if res in ("heart", "ハート"):
        return True
    if isinstance(res, str) and res.startswith("heart0"):
        return True
    if d.get("action") == "gain_resource" and "{{heart_" in text:
        return True
    return False


def _enrich_heart_gain_multiset(d, effect_text):
    """Represent a heart gain's quantity as a multiset of heart-color tokens.

    One entry is emitted per granted heart so the engine grants exactly that
    many hearts of each color. This fixes the prior behaviour where ``count``
    collapsed the ``{{heart_XX}}`` icons into a distinct set and the constant-
    ability grant path multiplied ``count`` across every color (giving N of
    EACH color instead of one of each).
    """
    # Only count heart icons that are actually GAINED. A heart icon that is
    # part of a "Xを持つ" (target HAS heart X) filter clause is a condition,
    # not a gain — otherwise e.g. "...heart06を持つメンバーはheart06×4を得る"
    # would over-count to 5.
    colors = _heart_ids_gained(effect_text)
    if colors:
        m_nts = re.search(r"(\d+)つ得る", effect_text)
        if m_nts:
            n = as_int(m_nts.group(1))
            distinct = list(dict.fromkeys(colors))
            if len(distinct) == 1:
                # "heart02を3つ得る" -> 3 tokens of heart02
                colors = [distinct[0]] * n
            # (distinct > 1 with Nつ is ambiguous; keep tokens as written)
        d["heart_colors"] = colors
        d["count"] = len(colors)
        if detect_require_all_hearts(effect_text):
            d["require_all_heart_colors"] = True
        return
    # No explicit heart icons: a color-choice / generic heart gain. Preserve an
    # explicit "Nつ" count (e.g. "選んだハートを2つ得る").
    m_nts = re.search(r"(\d+)つ得る", effect_text)
    if m_nts:
        d["count"] = as_int(m_nts.group(1))


def infer_count_from_icons(d, text):
    """Infer count for gain_resource from icon occurrences."""
    # Use only the effect portion (last segment after comma / duration)
    effect_text = text
    for sep in ("、", "まで", "は、"):
        if sep in text:
            parts = text.rsplit(sep, 1)
            if len(parts) == 2 and parts[1].strip():
                effect_text = parts[1].strip().lstrip("、")
                break
    # Heart gains use a multiset representation; handled separately so a single
    # heart icon used as a condition is not miscounted as a gain.
    if _is_heart_gain(d, effect_text):
        _enrich_heart_gain_multiset(d, effect_text)
        return
    # Issue 9: Prefer explicit numeric count (e.g. "2つ得る") over icon counting
    # so that "ハートを2つ得る" with a single heart icon correctly gets count=2
    count_match = re.search(r"(\d+)つ", effect_text)
    if count_match:
        d["count"] = as_int(count_match.group(1))
        return
    # Fix D19: a numeric count in the FULL text may belong to a blade-count
    # filter clause ("ブレードを4つ以上持つ") rather than to the resource being
    # gained. When the blade icon is a target filter, skip that count and fall
    # through to icon-based counting so the heart gain gets the right amount.
    if not _blade_icon_is_target_filter(text):
        count_match = re.search(r"(\d+)つ", text)
        if count_match:
            d["count"] = as_int(count_match.group(1))
            return
    blade_count = effect_text.count(BLADE_ICON)
    if blade_count > 0:
        d["count"] = blade_count
        return
    all_heart_count = effect_text.count(ALL_HEART_ICON)
    if all_heart_count > 0:
        d["count"] = all_heart_count
        return
    heart_count = _heart_count(effect_text)
    if heart_count > 0:
        # Check for consecutive heart icons (e.g. 4 heart06 in a row = gain 4)
        # This correctly handles "{{heart_06.png|heart06}}{{heart_06.png|heart06}}... = gain N"
        # vs "{{heart_06.png|heart06}}を持つ" (has heart06, used as condition not count)
        consecutive = re.findall(rf"(?:{HEART_ICON}){{2,}}", effect_text)
        if consecutive:
            # Use the longest consecutive run as the actual gain count
            d["count"] = max(_heart_count(run) for run in consecutive)
        else:
            d["count"] = heart_count
        return


def _fill_defaults_count_and_refine(action, text, action_text, a):
    """under_member promotion, revealed_cards defaults, count extraction, custom refinement. Returns updated action type."""
    # NOTE: unconditional promotion is LOAD-BEARING. The engine's
    # execute_place_energy_under_member special-cases source=under_member
    # with destination=energy_zone/empty_area/energy_deck (bp5-012 deck
    # deploys counted from under-member, Burn!!-style returns, member
    # deploys). Relabeling these as move_cards changes which engine path
    # runs and breaks gameplay even when the label looks wrong.
    if (
        action.get("source") == "under_member"
        and a != "place_energy_under_member"
        # Deck placements from under-member (PL!S-pb2-001-PP ab#1
        # 「…をデッキの上に置く」) are move_cards: the engine's
        # under-member resolver handles deck destinations itself.
        # Promotion exists for the energy destinations the place-energy
        # path special-cases; the one promoted non-energy corpus shape
        # (destination=discard) keeps its current label untouched.
        and action.get("destination") not in ("deck_top", "deck", "deck_bottom")
    ):
        action["action"] = "place_energy_under_member"
        a = "place_energy_under_member"
        action.setdefault("energy_count", 1)
        action.setdefault("target_member", "this_member")
        if action.get("destination") == "energy_deck":
            action["card_type"] = "energy_card"
    if (
        a == "move_cards"
        and action.get("source") in ("revealed_remaining", "revealed_cards")
        and "dynamic_count" not in action
        and "count" not in action
    ):
        action["dynamic_count"] = {
            "type": "revealed_cards",
            "reference": "previous_reveal",
        }
    if (
        a == "move_cards"
        and action.get("source") in ("revealed_card", "revealed_cards")
        and action.get("count") is None
    ):
        action["count"] = 1
    if "non_stackable" not in action and "この効果は重複しない" in text:
        action["non_stackable"] = True
    if not action.get("all") and _ALL_KW_RE.search(text):
        action["all"] = True
    # An unquantified plural subject on a group constant —
    # 「自分のステージにいる『μ's』のメンバーは、{{icon_blade.png|ブレード}}を得る」 —
    # means EVERY matching member, not one. Without this the clause carries neither
    # `all` nor a meaningful count and the engine grants the blade to nobody
    # (PL!-pb2-005 星空凛 gains exactly this shape as a 登場 ability).
    #
    # Scoped to WHOLE-STAGE clauses on purpose. 「自分のセンターエリアにいる『μ's』の
    # メンバー」 (PL!-bp4-011-N, PL!-bp4-017-N, PL!-pb2-019-N) is the same plural
    # subject but is confined to the centre area; setting `all` on those makes the
    # engine grant stage-wide (modifiers.rs:591 iterates every slot) and breaks the
    # existing centre tests. Those cards already behave correctly via `count: 1`,
    # because the centre area holds exactly one member — all-vs-one is
    # indistinguishable there. Turning a centre clause into a real `all` needs
    # `all` AND a centre restriction together; see docs/PBLL02_ABILITY_REVIEW.md.
    if (
        not action.get("all")
        and not action.get("per_unit")
        and action.get("group_names")
        and action.get("resource")
        and "ステージにいる" in text
        and "センターエリア" not in text
        and _PLURAL_MEMBER_SUBJECT_RE.search(text)
        and not _MEMBER_QUANTIFIER_RE.search(text)
    ):
        action["all"] = True
    if (
        action.get("all")
        and action.get("action") == "invalidate_ability"
        and action.get("count") == 1
    ):
        action["all"] = False
    if action.get("all"):
        action.pop("count", None)
    if "それぞれ" in text or "ずつ" in text:
        action["multiple_targets"] = True
    _infer_missing_count(action, text, action_text)
    if action.get("action") == "custom":
        _rescue_custom_action(action, text)
    return action.get("action")


# Actions that act on exactly one card by default when the text states no
# number. Naming them keeps an uncounted action from reaching the engine with
# no count at all.
_SINGLE_CARD_ACTIONS = (
    "move_cards",
    "draw_card",
    "gain_resource",
    "reveal",
    "look_at",
    "change_state",
    "restriction",
)

# 「置いた枚数[分]」 — a draw whose count is however many were just drawn.
_DRAWN_COUNT_RE = re.compile(r"置いた.*枚数")

# 「枚数…増やす/減らす」 — a `custom` action that is really a limit change.
# Increase is tested before decrease, first match wins.
_LIMIT_CHANGE_PATTERNS = (
    (re.compile(r"枚数.*\d*枚(増やす|増え)"), "increase"),
    (re.compile(r"枚数.*\d*枚(減らす|減る)"), "decrease"),
)

_SCORE_ADD_RE = re.compile(r"スコアを[+＋]\d+する")
_SIGNED_NUMBER_RE = re.compile(r"([+＋])(\d+)")


def _count_from_icons(action, action_text):
    """The count implied by the resource icons in `action_text`, or None.

    A required-heart clause counts per colour (so the colours must agree), while
    every other action counts the icons themselves.
    """
    if action.get("action") == "modify_required_hearts":
        target_colors = action.get("heart_colors", [])
        per_colour = {
            colour: n
            for colour, n in _heart_label_counts(action_text).items()
            if not target_colors or colour in target_colors
        }
        return _uniform_count(per_colour) if per_colour else None
    icon_count = _count_resource_icons(action_text)
    return icon_count if icon_count > 0 else None


def _infer_missing_count(action, text, action_text):
    """Fill an action's count when the text states none."""
    if (
        action.get("count") is not None
        or "dynamic_count" in action
        or action.get("any_number")
        or action.get("all")
    ):
        return
    extracted = extract_count(text)
    if extracted is not None:
        action["count"] = extracted
        return
    counted = _count_from_icons(action, action_text)
    if counted is not None:
        action["count"] = counted
    if action.get("count") is not None or action.get("action") not in _SINGLE_CARD_ACTIONS:
        return
    if action.get("action") == "change_state" and action.get("group_names"):
        return
    if action.get("action") == "draw_card" and _DRAWN_COUNT_RE.search(text):
        # 「これにより置いた枚数分カードを引く」 (PL!HS-bp1-005 大沢瑠璃乃) — the count
        # is how many cards were PLACED by this ability's cost, so it reads the
        # moved cards, not a previous draw. `previous_draw` made the ability draw
        # one card even when its cost was skipped entirely (QA Q343: 「手札を控え
        # 室に置くことができません。そのため、カードを引くことはできません。」).
        action["dynamic_count"] = {
            "type": "dynamic_count",
            "reference": "previous_moved_cards",
            "mode": "equals",
        }
        return
    action["count"] = 1


def _rescue_custom_action(action, text):
    """Give a `custom` action a real name when the text obviously implies one.

    The dispatch table gives up on some phrases; these are the shapes that were
    still recognisable from the text on its own.
    """
    if action.get("ability_gain"):
        action["action"] = "gain_ability"
        return
    for pattern, operation in _LIMIT_CHANGE_PATTERNS:
        if pattern.search(text):
            action["action"] = "modify_limit"
            action.setdefault("operation", operation)
            count = extract_count(text)
            if count:
                action["count"] = count
            return
    if _SCORE_ADD_RE.search(text):
        action["action"] = "modify_score"
        action.setdefault("operation", "add")
        signed = _SIGNED_NUMBER_RE.search(text)
        if signed:
            action["value"] = as_int(signed.group(2))


# 「AをBに」 with no explicit source: which zone the cards come from. Ordered,
# first match wins — それら must be tested after それらのカード, and both before
# any destination-driven fallback.
_PRONOUN_SOURCE_PHRASES = (
    (("それらのカード",), "revealed_cards"),
    (("それら",), "selected_cards"),
)

# 「〜を持つ」 — a card-property filter and whether the clause negates it.
_CARD_PROPERTY_PHRASES = (
    (("ブレードハートを持たない",), "has_blade_heart", True),
    (("ブレードハートを持つ",), "has_blade_heart", False),
    ((HAS_SCORE_ICON,), "has_score_icon", False),
    ((HAS_ALL_BLADE_ICON,), "has_all_blade", False),
    ((HAS_DRAW_ICON,), "has_draw_icon", False),
)

# 「[無2]を持つ」 — the COLOURLESS blade heart. Printed with a count (`[無1]`,
# `[無2]`, …) but `scrape_expansion.parse_blade_heart` stores EVERY colourless
# blade heart as a single `b_heart07: 1` icon, so the printed count is not
# recoverable from cards.json. The property therefore means "carries a colourless
# blade heart", not "carries exactly N of them"; it is the closest reading the
# data supports, and the alternative (no filter at all) accepted any 『Aqours』
# live. PL!S-cl1-010-CL is the only printing.
_COLOURLESS_BLADE_HEART_RE = re.compile(r"\[無\d+\]を持つ")


def _match_card_property(text):
    """`(property, negated)` for the first card-property phrase in `text`."""
    for phrases, prop, negated in _CARD_PROPERTY_PHRASES:
        if any(phrase in text for phrase in phrases):
            return prop, negated
    if _COLOURLESS_BLADE_HEART_RE.search(text):
        return "has_colourless_blade_heart", False
    return None, False

# 「メンバーのいないエリアに登場」 — a stage slot with no member in it.
_EMPTY_AREA_MARKER = "メンバーのいないエリア"

# Destinations that only exist for a card already accounted for elsewhere.
# With no source the engine has nothing to move, so these fall through to
# `custom` rather than becoming a bogus move.
_ZONE_ONLY_DESTINATIONS = ("live_card_zone", "success_live_zone", "stage")

# 「…をそのメンバーのコストにNを足した数に等しいコスト」 — a cost that tracks
# the cards a preceding action just moved.
_PREVIOUS_MOVE_COST_RE = re.compile(r"コストに(\d+)を足した数に等しいコスト")


def _infer_move_source(action, text, cached_source):
    """Fill in a move_cards source the parse did not state."""
    if "source" in action:
        return
    if cached_source:
        action["source"] = cached_source
    if action.get("source") is None and "控え室から" in text:
        action["source"] = "discard"
    # "自分のエネルギー1枚をエネルギーデッキに置く" — the engine defaults an
    # empty source to discard, which never contains energy cards, so the move
    # would silently no-op. Energy returns to the energy deck from the zone.
    if (
        action.get("source") is None
        and action.get("destination") == "energy_deck"
        and "エネルギー" in text
    ):
        action["source"] = "energy_zone"
    if "source" in action:
        return
    # 「このメンバーを控え室に置く」 (徒町小鈴 ab#1 自動): the ACTING member
    # leaves play from the stage. The generic discard fallback below would
    # decode `source: hand`, so the effect silently no-ops. This phrase is
    # unique in the corpus to that ability; the same wording as a COST
    # (さやか 起動) already carries an explicit source/self_cost and returns
    # at the guard above.
    if action.get("destination") == "discard" and "このメンバーを控え室に置く" in text:
        action["source"] = "stage"
        action["self_cost"] = True
        return
    dest = action.get("destination", "")
    for phrases, zone in _PRONOUN_SOURCE_PHRASES:
        if any(phrase in text for phrase in phrases):
            action["source"] = zone
            return
    if dest in ("deck_top", "deck_bottom", "deck"):
        # A deck-bound move that names no member and makes no choice is a
        # hand shuffle-in.
        if not any(keyword in text for keyword in ("メンバー", "選ぶ", "選び")):
            action["source"] = "hand"
    elif dest == "discard":
        if "このカード" in text:
            action["source"] = "deck_top"
        elif "そのカード" in text:
            action["source"] = "looked_at"
        elif "エネルギー" not in text:
            action["source"] = "hand"


def _apply_card_property(action, text):
    """Fill a card-property filter the parse did not state."""
    if "card_property" in action:
        return
    prop, negated = _match_card_property(text)
    if prop is None:
        return
    action["card_property"] = prop
    if negated:
        action["negation"] = True


def _apply_previous_move_cost_reference(action, text):
    """Point a same_area move's cost at the card a preceding action moved."""
    if action.get("source") != "discard" or action.get("destination") != "same_area":
        return
    if "そのメンバーのコストに" not in text:
        return
    m = _PREVIOUS_MOVE_COST_RE.search(text)
    if m:
        action["cost_reference"] = "previous_moved_card"
        action["cost_offset"] = as_int(m.group(1))
        action.setdefault("cost_limit_operator", "=")


def _redirect_to_empty_area(action):
    """Redirect 「メンバーのいないエリアに登場」 to the empty_area destination.

    Returns the destination in force afterwards.
    """
    step_text = action.get("text") or ""
    if _EMPTY_AREA_MARKER not in step_text or action.get("destination") != "stage":
        return action.get("destination")
    # 「それらの中から…を…登場」 (PL!S-pb2-007-PP): それら = the yell-revealed
    # cards named in the condition, not an earlier selection pool (empty
    # here — the pronoun default selected_cards silently no-opped).
    if "それらの中から" in step_text:
        action["source"] = "revealed_cards"
    # 「そのカード」 refers to a card from a preceding action; anything else
    # needs a real source before it can go anywhere.
    elif "そのカード" in step_text:
        action["source"] = "preceding_moved"
    elif action.get("source") is None:
        return action.get("destination")
    action["destination"] = "empty_area"
    return "empty_area"


def _needs_custom_fallback(action, destination):
    """True when a move is too under-specified for the engine to run."""
    has_source = action.get("source") is not None
    if not has_source and action.get("destination") is None:
        return True
    return destination in _ZONE_ONLY_DESTINATIONS and not has_source


def _fill_defaults_move_cards(action, text, _cached_source, _cached_dest):
    """Source/destination/card_type inference for move_cards actions. Returns updated action type."""
    a = action.get("action")
    if (
        a == "move_cards"
        and action.get("destination") == "hand"
        and "source" not in action
    ):
        action["source"] = "discard"
    if a != "move_cards":
        return a
    _infer_move_source(action, text, _cached_source)
    if "destination" not in action and _cached_dest:
        action["destination"] = _cached_dest
    _apply_previous_move_cost_reference(action, text)
    if "card_type" not in action and "or_card_types" not in action:
        card_type = _infer_card_type(text, action)
        if card_type:
            action["card_type"] = card_type
    _apply_card_property(action, text)
    if "state_change" not in action and "ウェイト状態" in text:
        action["state_change"] = "wait"
    destination = _redirect_to_empty_area(action)
    if _needs_custom_fallback(action, destination):
        action["action"] = "custom"
        return "custom"
    _expand_typed_card_move(action, text)
    return action.get("action")


@lru_cache(maxsize=None)
def _typed_group_phrase_re(group, phrase):
    """Compiled `『group』のphraseN枚?` pattern (finite group×phrase space)."""
    return re.compile(rf"『{re.escape(group)}』の{phrase}\d*枚?")


def _expand_typed_card_move(action, text):
    """Split a move that names two card types into one move per type.

    「AかB」 becomes a single move with `or_card_types`; 「AとB」 becomes a
    sequential of one fully-typed move per type. Both only apply when the move
    already has a single inferred card_type, so an explicit card_type from an
    earlier rule is never overwritten.
    """
    if not action.get("card_type"):
        return
    if _OR_CARD_TYPE_PAIR_RE.search(text):
        or_types = _or_card_types_in(text)
        if or_types:
            action["or_card_types"] = or_types
            action.pop("card_type", None)
        return
    if not _AND_CARD_TYPE_PAIR_RE.search(text):
        return
    and_types = _card_types_in(text, in_text_order=True)
    if len(and_types) < 2 or not action.get("source") or not action.get("destination"):
        return
    # 『group』のメンバーカード — each type may name its own group.
    typed_groups = {
        CARD_TYPE_ID[phrase]: group
        for group, phrase in _TYPED_GROUP_RE.findall(text)
    }
    sub_actions = []
    for card_type in and_types:
        group = typed_groups.get(card_type)
        sub_text = action.get("text", "")
        if group:
            phrase = CARD_TYPE_PHRASE[card_type]
            phrase_match = _typed_group_phrase_re(group, phrase).search(text)
            if phrase_match:
                sub_text = phrase_match.group(0)
        sub = {
            "text": sub_text,
            "action": "move_cards",
            "source": action["source"],
            "destination": action["destination"],
            "card_type": card_type,
            "count": action.get("count", 1),
            "target": action.get("target", "self"),
        }
        # A split keeps the parent move's 「まで」/up-to flag only when the print
        # actually carried one. It is NOT implicitly per-type: 「…1枚と…1枚を
        # 手札に加える」 (no まで) is a mandatory one-of-each, and stamping
        # `max` there turns each recovery into an optional "up to 1" (D19,
        # PL!HS-pb1-020-N 百生吟子).
        if action.get("max"):
            sub["max"] = True
        if group:
            sub["group_names"] = [group]
        if action.get("optional") is not None:
            sub["optional"] = action["optional"]
        sub_actions.append(sub)
    make_sequential(action, sub_actions)
    action.pop("card_type", None)
    action.pop("multiple_targets", None)


# Ordered operation phrases for modify_required_hearts: first match wins.
# Same order as the legacy if-chain (減らす-family before 増やす-family
# before になる, defaulting to decrease).
_MODIFY_HEARTS_OPERATION_RULES = (
    (("減らす", "減らし", "減る", "減って"), "decrease"),
    (("増やす", "増える", "増やし"), "increase"),
    (("になる", "にする"), "set"),
)

# Ordered source zones for select actions: first matching phrase wins.
# Same order as the legacy if-chain.
_SELECT_SOURCE_RULES = (
    (("控え室にある", "控え室の"), "discard"),
    (("手札の", "手札にある"), "hand"),
    (("ステージにいる", "ステージの"), "stage"),
    (("ライブ中の", "ライブカード置き場"), "live_card_zone"),
    (("それらの中から",), "revealed_cards"),
)


def _fill_draw_shuffle(action, text, _cached_source, _cached_dest):
    """Draw/shuffle normalization. Returns the (possibly updated) action name."""
    a = action.get("action")
    if a == "draw":
        action["action"] = "draw_card"
        a = "draw_card"
    if a == "draw_card":
        action.setdefault("source", "deck")
        action.setdefault("destination", "hand")
        return a
    # Shuffle is always combined with a move action (shuffle then place).
    # If dispatch matched shuffle but text also has a destination pattern, emit move_cards with shuffle flag.
    if a == "shuffle":
        dest = _cached_dest
        if dest:
            action["action"] = "move_cards"
            action["shuffle"] = True
            action["destination"] = dest
            # The shuffle leg's target is a ZONE word ("deck" /
            # "energy_deck" from _set_action_000), never a player. As a
            # move_cards the owner scope is the printed subject:
            # 「自分の…」→self, 「自分と相手はそれぞれ…」→both. Leaving
            # "deck" in place made the engine resolve seat 1 for every
            # activator (and only the both-players card survived, via
            # the multiple_targets+deck both-path special case).
            derived = extract_target(text)
            if derived in ("self", "opponent", "both"):
                action["target"] = derived
            elif action.get("target") in ("deck", "energy_deck"):
                action.pop("target", None)
            if "source" not in action:
                s = _cached_source
                if s:
                    action["source"] = s
            if "card_type" not in action:
                ct = _infer_card_type(text, action)
                if ct:
                    action["card_type"] = ct
            return "move_cards"
    return a


def _fill_gain_resource(action, text, action_text):
    if action.get("action") != "gain_resource":
        return
    if "resource" not in action:
        infer_resource(action, text)
    infer_count_from_icons(action, action_text)
    if action.get("count") is None:
        action["count"] = 1
    # Extract target_count from "N人" (e.g., "メンバー1人" → target_count=1)
    tc_match = re.search(r"(\d+)人", text)
    if tc_match:
        action["target_count"] = as_int(tc_match.group(1))
    # Extract distinct_card_name from "名前の異なる" (different name constraint)
    if "名前の異なる" in text:
        action["distinct"] = "card_name"


def _fill_heart_colors(action, text):
    # Heart gains already have their multiset set by infer_count_from_icons.
    # For those, do NOT re-derive heart_colors from the full text,
    # which would leak condition/requirement hearts onto the gain effect.
    if "heart_colors" not in action and not _is_heart_gain(action, text):
        hc = extract_heart_colors_from_text(text)
        if hc:
            action["heart_colors"] = hc
            if detect_require_all_hearts(text):
                action["require_all_heart_colors"] = True
    # Strip heart_colors that leak from condition/filter clauses. Only a heart
    # gain (resource heart) legitimately carries heart_colors; for non-heart
    # resources (blade/energy) it is leakage, and for heart_type="all" gains the
    # icon_all already encodes every color so the list is redundant.
    if action.get("action") == "gain_resource":
        res = action.get("resource")
        if res in ("heart", "ハート") or (
            isinstance(res, str) and res.startswith("heart0")
        ):
            if action.get("heart_type") == "all" and action.get("heart_colors"):
                action.pop("heart_colors", None)
                action.pop("require_all_heart_colors", None)
        else:
            if action.get("heart_colors"):
                action.pop("heart_colors", None)
                action.pop("require_all_heart_colors", None)


def _fill_hearts_operation(action, text):
    if action.get("action") != "modify_required_hearts" or "operation" in action:
        return
    # 減らし is the continuative (連用) form used mid-sentence: "A減らし、B増やす"
    for phrases, op in _MODIFY_HEARTS_OPERATION_RULES:
        if any(p in text for p in phrases):
            action["operation"] = op
            return
    action["operation"] = "decrease"


def _fill_exclude_groups(action, text):
    # Exclude group names: detect 『X』以外 pattern (shared helper, also
    # used by the condition extractor).
    if "以外" in text:
        apply_group_exclusions(action, text)


def _fill_per_unit_extras(action, text, a):
    if a not in (
        "modify_score",
        "gain_resource",
        "modify_cost",
        "perform_yell",
    ):
        return
    if action.get("per_unit"):
        if "色につき" in text or "色に付き" in text:
            action["per_unit_type"] = "heart_colors"
        elif "コスト" in text and "につき" in text:
            action["per_unit_type"] = "cost"
            cm = re.search(r"コスト(\d+)につき", text)
            if cm:
                action["per_unit_count"] = as_int(cm.group(1))
        # Issue 15: per_unit_source from "これにより控え室に置いたカード" pattern
        if "これにより" in text and ("置いた" in text or "置かれた" in text):
            action["per_unit_source"] = "previous_moved_cards"
    # Issue 15: max_repeats from "N枚までしか" / "N回までしか" patterns
    max_m = re.search(r"(\d+)(?:枚|回|つ)までしか", text)
    if not max_m:
        max_m = re.search(r"(\d+)までしか", text)
    if max_m:
        action["max_repeats"] = as_int(max_m.group(1))
    # Issue 6: Detect timing constraint for gain_resource
    if "このターンに登場" in text and a == "gain_resource":
        action["timing_condition"] = "appeared_this_turn"


def _fill_select_source(action, text):
    # Infer source for select actions from common location patterns.
    # When multiple zones appear in text (e.g. count reference mentions stage
    # but actual selection is from waiting room), prefer the selection source.
    for phrases, source in _SELECT_SOURCE_RULES:
        if any(p in text for p in phrases):
            action["source"] = source
            return


def _fill_select_target(action, text):
    # Fix target for select actions: when both "自分の" and "相手の" appear in text
    # (e.g., count reference mentions opponent but selection is from your waiting room),
    # extract_target may incorrectly return "both". Override to the correct player
    # based on the source zone's owner.
    src = action.get("source", "")
    zones = (("discard", "控え室"), ("stage", "ステージ"), ("hand", "手札"))
    for zone, word in zones:
        if src == zone:
            own = f"自分の{word}"
            opp = f"相手の{word}"
            if own in text and opp not in text:
                action["target"] = "self"
            elif opp in text and own not in text:
                action["target"] = "opponent"
            return


def _or_card_types_in(text):
    """Card types named by an either-or phrase, in table order.

    Returns [] unless the text names at least two — a single card type is not
    an either-or, it is just a card_type.
    """
    or_types = _card_types_in(text)
    return or_types if len(or_types) >= 2 else []


def _fill_or_card_types(action, text, pop_card_type):
    """Record 「AかB」 / 「Aのどちらか」 as `or_card_types`.

    When the member-card variant carries a cost limit, lift it onto the action
    at the same time — that clause is only ever written on the member-card
    half of the either-or.
    """
    for card_type, phrase in CARD_TYPE_KEYWORDS:
        if phrase in text and card_type == "member_card" and pop_card_type:
            cl = extract_cost_limit(text)
            if cl:
                action["cost_limit"] = cl
    or_types = _or_card_types_in(text)
    if not or_types:
        return
    action["or_card_types"] = or_types
    if pop_card_type:
        action.pop("card_type", None)


def _fill_need_heart(action, text):
    # Parse need_heart constraints like "{{heart_06.png|heart06}}を3以上含むライブカード"
    nh = re.search(r"(?:heart\d{2}|heart\d{2}[^」]*?})を(\d+)以上含む", text)
    if nh:
        # Extract the heart color from the raw text (either bare "heart06" or icon "{{heart_06.png|heart06}}")
        color_match = re.search(r"heart(\d{2})", text[: nh.end()])
        if color_match:
            action["need_heart_color"] = f"heart{as_int(color_match.group(1)):02d}"
            action["need_heart_total"] = as_int(nh.group(1))
            action["need_heart_operator"] = ">="

    # Also parse plain-text patterns like "ハートを4つ以上持つ" (without heart icon)
    nh2 = re.search(r"ハートを(\d+)つ以上持つ", text)
    if nh2:
        # Total heart icon count threshold (any colors)
        action["need_heart_total"] = as_int(nh2.group(1))

    # 「必要ハートの合計がN以上」 — the total REQUIRED-heart cost of a candidate card.
    # This is a threshold on a card's own `need_heart`, not a heart-colour filter, so
    # it lands on `need_heart_total`. Without it the bound was dropped entirely and
    # only the operator survived: PL!-pb2-008-PP 「必要ハートの合計が8以上の『μ's』の
    # ライブカード」 came out as `cost_limit_operator: ">="` with no limit, making the
    # 8 bound unenforced.
    nht = re.search(r"必要ハートの合計が(\d+)以上", text)
    if nht:
        action["need_heart_total"] = as_int(nht.group(1))
        action["need_heart_operator"] = ">="
        # A bare `cost_limit_operator` with no limit is a parse artefact; drop it so
        # nothing downstream reads a comparison against a missing bound.
        if action.get("cost_limit") is None:
            action.pop("cost_limit_operator", None)
        action["need_heart_operator"] = ">="


def _fill_defaults(action, text, _cached_source=_UNSET, _cached_dest=_UNSET):
    """Consolidated post-dispatch normalization. Fills defaults every action needs.

    Field ownership (C6): parse_action owns ALL field extraction (source,
    destination, count, card_type, target, state_change, cost_limit,
    optional, max, position and group_names). This function ONLY fills
    defaults for fields left unset (guarded by `not in action`) plus
    action-type-specific defaults, so it is safe to call on fresh
    sub-action dicts. No extraction should be added here — add it to
    parse_action instead.
    """
    if _cached_source is _UNSET:
        _cached_source = extract_source(text)
    if _cached_dest is _UNSET:
        _cached_dest = extract_destination(text)
    action_text = action.get("text", text) or text
    a = action.get("action")
    # Normalize "revealed_card" (singular) to "revealed_cards" (plural) for consistency
    if action.get("source") == "revealed_card":
        action["source"] = "revealed_cards"
    a = _fill_draw_shuffle(action, text, _cached_source, _cached_dest)

    if action.get("source") == "selected_cards":
        action.setdefault("count", 1)
    _fill_gain_resource(action, text, action_text)
    # same_name: applied to ALL action types, not just gain_resource
    if "same_name" not in action and (
        "と同じ名前" in text or ("同じ名前" in text and "持つ" in text)
    ):
        action["same_name"] = True
    _fill_heart_colors(action, text)
    _fill_hearts_operation(action, text)
    _fill_exclude_groups(action, text)
    _fill_per_unit_extras(action, text, a)
    if "original_value" not in action and ("元々持つ" in text or "元々" in text):
        action["original_value"] = True
    if "このカード" in text:
        action["self_target"] = True
    # Position from text (for ALL action types, not just appearance_condition)
    if (
        "position" not in action
        and "exclude_position" not in action
        and "source_position" not in action
    ):
        _m = detect_position_matches(text)
        if _m:
            action["position"] = _m[0][1]
    a = _fill_defaults_move_cards(action, text, _cached_source, _cached_dest)
    if (
        "cost_limit" not in action
        and "cost_total" not in action
        and "cost_limit_min" not in action
    ):
        cl = extract_cost_limit(text)
        if cl:
            action["cost_limit"] = cl
            if "cost_limit_operator" not in action:
                action["cost_limit_operator"] = extract_operator(text) or "="
    # OR card types for ALL action types (not just move_cards/select)
    if a not in ("move_cards", "select") and "or_card_types" not in action:
        if _OR_CARD_TYPE_PAIR_RE.search(text):
            _fill_or_card_types(action, text, pop_card_type=False)
    a = _fill_defaults_count_and_refine(action, text, action_text, a)

    if "optional" not in action and extract_optional(text):
        action["optional"] = True
    # Infer source for select actions from common location patterns.
    # When multiple zones appear in text (e.g. count reference mentions stage
    # but actual selection is from waiting room), prefer the selection source.
    if a == "select" and "source" not in action:
        _fill_select_source(action, text)
    # Fix target for select actions: when both "自分の" and "相手の" appear in text
    # (e.g., count reference mentions opponent but selection is from your waiting room),
    # extract_target may incorrectly return "both". Override to the correct player
    # based on the source zone's owner.
    if a == "select" and action.get("target") == "both":
        _fill_select_target(action, text)
    if "max" not in action and extract_max(text):
        action["max"] = True
    if "好きな枚数" in text or "好きな枚数まで" in text or "任意の枚数" in text:
        action["any_number"] = True
        action.pop("count", None)
    # Extract blade count limit (e.g. "ブレードの数が3つ以下" → blade_limit=3, operator=<=")
    if "blade_limit" not in action and "ブレード" in text:
        bl = extract_blade_limit(text)
        if bl:
            action.update(bl)
    # If count was incorrectly extracted from blade_limit text (e.g. "3つ以下のメンバー"),
    # remove the spurious count so change_state doesn't treat it as a selection limit.
    if action.get("blade_limit") and action.get("count") == action["blade_limit"]:
        if "ブレードの数が" in text and "枚" not in text:
            action.pop("count", None)
    # Dynamic cost from revealed card (e.g. "公開したカードのコスト以下")
    if "公開したカードのコスト" in text:
        action["cost_from_revealed"] = True
        if "以下" in text and "cost_limit_operator" not in action:
            action["cost_limit_operator"] = "<="
    if action.get("original_value") and "元々の" in text:
        cnt = extract_count(text)
        if cnt is None:
            # 「元々のスコアが4以下」 — `_COUNT_PATTERNS` only carries `N以上`,
            # so a printed SCORE bound written with 以下 came back as None and
            # `original_count` was never set. The engine's `OriginalScoreFilter`
            # then accepts every card (no threshold = no filter), so
            # PL!-bp8-001-P reduced the required hearts of EVERY 『μ's』 live in
            # the live zone instead of only the ones whose printed score is ≤4.
            # Read the bound off the clause itself; the `original_value` +
            # 「元々の」 guard keeps this from touching any other shape.
            score_bound = re.search(
                r"元々のスコアが\s*(\d+)\s*(以下|以上|未満|より大きい|より小さい)", text
            )
            if score_bound:
                cnt = as_int(score_bound.group(1))
        if cnt is not None:
            action["original_count"] = cnt
        op = extract_operator(text)
        if op:
            action["original_operator"] = op
    # 「元々持つハートの数がNつ以下」 — a bound on a card's PRINTED heart total, e.g.
    # 「相手のステージにいる元々持つハートの数が1つ以下のメンバー1人をウェイトにする」
    # (PL!-pb2-006). `original_value` alone carries no bound, so without these the
    # clause degrades to "any member" and waits over-budget members too.
    heart_total = re.search(
        r"ハートの数が\s*(\d+)\s*(?:つ|個)?\s*(以下|以上|より多い|より少ない)", text
    )
    if heart_total and "ハートの数が" in text:
        action["heart_total_limit"] = as_int(heart_total.group(1))
        action["heart_total_operator"] = {
            "以下": "<=",
            "以上": ">=",
            "より多い": ">",
            "より少ない": "<",
        }[heart_total.group(2)]
    if a == "select" and "のどちらか" in text:
        _fill_or_card_types(action, text, pop_card_type=True)
    if action.get("per_unit") and "dynamic_count" not in action:
        action["dynamic_count"] = {"type": "per_unit", "reference": "unit_count"}
        if "count" in action and action["count"] is None:
            del action["count"]
    _fill_need_heart(action, text)


# ======================================================================
# EFFECT MATCHING HANDLERS & HELPERS
# ======================================================================


# ====================================================================
# EFFECT HANDLER CASCADE
# ====================================================================
# Each handler checks a text pattern and returns a parsed effect dict.
# The first match wins. Priority ordering is CRITICAL — specific/compound
# patterns must come before generic ones.
#
# See the _STRUCTURAL_EFFECT_RULES list at the end of this section for the
# full priority-ordered cascade with tier grouping.
# ====================================================================
#
# Priority order is CRITICAL — each handler checks a text pattern and returns
# the parsed effect dict if it matches. The first match wins.
#
# Key ordering constraints:
#   - Per-unit (につき) must be first because it restructures the entire text
#     into a condition+action pattern that would confuse other handlers.
#   - Cost modification patterns must come before plain per-unit matching
#     since they also contain "につき" but with different semantics.
#   - "これにより～の場合" must precede "その中から" because the former's
#     pattern would otherwise be consumed by the latter's regex.
#   - Conditional sequential (そうした場合) must precede implicit sequential
#     (comma-separated) because "そうした場合" contains commas but has
#     special structure.
#   - "さらに" must precede other sequential patterns to correctly handle
#     multi-level "さらに" expansions.
#   - Choice marker (以下から1つを選ぶ) must precede implicit sequential
#     since choices contain bullet points, not comma-separated actions.
#   - The main conditional (場合、/とき、/なら、) must come AFTER specific
#     conditional patterns (これにより～の場合, そうした場合) that have
#     their own structure.
#
# Each _try_effect_* takes the fully prepared text (normalized, parenthetical-stripped)
# and returns a complete effect dict or None.


