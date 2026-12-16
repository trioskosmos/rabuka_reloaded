"""Result-conditional + connector-sequential handlers (A9 split, D77).

Leaf module: imports parser_utils / parser_text / parser_perunit /
parser_condh / parser_finalize only, plus lazy-delegate
parse_action/parse_condition/parse_effect from parser.py (X12). Band moved
verbatim from parser_cascade.py (placement-condition fix,
kore-niyori result conditionals, sou-shinakatta, unless-pay effects,
and the shi/te connector sequentials). parser_cascade re-exports
these names so parser.py / parser_effect_rules wiring is unchanged.
"""

import re
from functools import lru_cache

from parser_utils import (
    ENERGY_ICON,
    EffectPattern,
    HAS_SCORE_ICON,
    as_int,
    make_conditional_on_optional,
    make_sequential,
)
from parser_text import (
    _is_real_action,
    _split_marker_depth0,
)
from parser_perunit import CHOICE_MARKER, _INERT_ACTIONS
from parser_condh import CONDITION_MARKERS
from parser_finalize import _infer_baton_touch, _infer_heart_source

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


@lru_cache(maxsize=None)
def _result_marker_re(marker, suffix):
    """Compiled `<marker>(.+?)<suffix>` pattern (3 markers × 2 suffixes)."""
    return re.compile(re.escape(marker) + r"(.+?)" + suffix)


PLACEMENT_MARKERS = ("置いた", "置かれ", "置いて", "置く")


def _fix_placement_condition(cond, cp):
    """Issue 11 helper: placement-referencing conditions (置いた/置かれ/置いて/置く)
    refer to preceding_moved, not the whole zone. For compound (AかつB) only the
    placement half is fixed (e.g. Burn!! first half energy_card置いており→preceding_moved,
    second half total>=10 stays energy_zone)."""
    if not cond or not any(m in cp for m in PLACEMENT_MARKERS):
        return cond
    if cond.get("type") == "compound" and cond.get("conditions"):
        for sub in cond["conditions"]:
            sub_text = sub.get("text", "")
            if any(m in sub_text for m in PLACEMENT_MARKERS):
                sub["source"] = "preceding_moved"
                sub.pop("location", None)
                if sub.get("type") in ("location_condition",):
                    sub["type"] = "card_count_condition"
        cond.pop("location", None)
        cond.pop("source", None)
    else:
        cond["source"] = "preceding_moved"
        cond.pop("location", None)
        if cond.get("type") in ("location_condition",):
            cond["type"] = "card_count_condition"
    return cond


def _try_kore_niyori_result(text):
    """これにより/これによって～した場合/とき — conditional on result (invalidation follow-up, discard follow-up, etc.)."""
    marker = None
    for m in ("これにより", "これによって", "この効果によって"):
        if m in text:
            marker = m
            break
    if marker is None:
        return None
    # If the text contains a choice marker (以下から1つを選ぶ), the choice handler
    # should process this instead — this is a "choose from options with conditional
    # count upgrade" pattern, not a "do X, then if result condition Y, do Z" pattern.
    if CHOICE_MARKER in text:
        return None
    # Support both 場合 and とき as condition markers
    cond_marker = None
    for m in ["場合", "とき"]:
        mm = _result_marker_re(marker, m).search(text)
        if mm:
            cond_marker = m
            break
    if cond_marker is None:
        return None
    m = _result_marker_re(marker, cond_marker).search(text)
    if not m:
        return None
    parts = text.split(marker, 1)
    sp = marker + parts[1].strip()
    if cond_marker not in sp:
        return None
    cp, fp = sp.split(cond_marker, 1)
    cond_raw = cp.strip() + cond_marker
    cond = parse_condition(cond_raw)
    # Infer location from context: "公開された" means revealed_cards
    if cond and "公開された" in cp and not cond.get("location"):
        cond["location"] = "revealed_cards"
    cond = _fix_placement_condition(cond, cp)
    # Extract character names from 「X」のメンバーカード/ライブカード patterns
    if cond and isinstance(cond, dict) and not cond.get("characters"):
        char_m = re.search(r"「([^」]+)」の(?:メンバーカード|ライブカード)", cond_raw)
        if char_m:
            cond["characters"] = [char_m.group(1)]
    # "custom" type conditions can't be evaluated by the engine — skip them.
    # However, detect known action result patterns and convert them.
    if cond and cond.get("type") == "custom":
        # Issue 1: "無効にした場合" → action_success_condition for invalidation
        if "無効にし" in cp:
            cond = {
                "type": "action_success_condition",
                "text": cond_raw,
                "action_reference": "invalidate_ability",
            }
        else:
            cond = None
    # Result-condition property enrichment, done at the producer rather than
    # as a post-parse backfill (dissolved FIX 9, formerly in the finalization pipeline).
    if isinstance(cond, dict) and not cond.get("card_property"):
        cond_text = cond.get("text", "")
        if "ブレードハート" in cond_text:
            cond["card_property"] = "has_blade_heart"
            if "持たない" in cond_text or "ない" in cond_text:
                cond["negation"] = True
        if HAS_SCORE_ICON in cond_text:
            cond["card_property"] = "has_score_icon"
        _infer_heart_source(cond, cond_text)
        _infer_baton_touch(cond, cond_text)
    primary_text = parts[0].strip()
    # Skip empty/trivial primary text (e.g. cost text already consumed, or just bracket fragments)
    if not primary_text or re.match(r"^[\s）」）』」、。]*$", primary_text):
        return None
    primary = parse_action(primary_text)
    # If the primary carries a leading gate condition ("…場合、"/"…とき、"), only
    # parse_effect attaches it to the action (e.g. 果南 ab#0 "…のみがいる場合、
    # フォーメーションチェンジしてもよい"). For plain primaries (no gate) keep
    # parse_action's exact structure so other conditional_on_result abilities
    # (e.g. c8 百生吟子) are unchanged.
    if re.search(r"(?:場合|とき)、", primary_text):
        pe = parse_effect(primary_text)
        if isinstance(pe, dict):
            primary = pe
    followup = parse_effect(fp.strip())
    # "このメンバー" in a これにより followup acts on the activating card
    # itself. Derived at the producer rather than as a post-parse backfill
    # (dissolved FIX 9b, formerly in the finalization pipeline).
    if isinstance(followup, dict) and "このメンバー" in followup.get("text", ""):
        if not followup.get("target") and followup.get("self_target") is None:
            followup["self_target"] = True
        # For change_state, also set self_cost so the Rust handler restricts
        # targets to the activating card and skips when the card is already in
        # the target state (e.g. already wait).
        if (
            followup.get("action") == "change_state"
            and followup.get("self_cost") is None
        ):
            followup["self_cost"] = True
    return {
        "text": text,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": cond,
        "followup_action": followup,
    }


def _set_sou_shinakatta(text, result):
    parts = _split_marker_depth0(text, "そうしなかった場合")
    if parts is None:
        return
    optional_text = parts[0].strip()
    first = parse_action(optional_text)
    if optional_text.startswith("相手は"):
        first["target"] = "opponent"
    alternative = parse_effect(parts[1].strip().lstrip("、"))
    result.update(make_conditional_on_optional(text, first, alternative, negation=True))


def _matches_sou_shinakatta(text):
    return "そうしなかった場合" in text and _split_marker_depth0(
        text, "そうしなかった場合"
    ) is not None


_try_sou_shinakatta = EffectPattern(
    condition=_matches_sou_shinakatta,
    action="conditional_on_optional",
    setter=_set_sou_shinakatta,
)


def _try_unless_effect(text):
    """しないかぎり/ないかぎり — unless-pay effect pattern.
    E.g. "{{E}}{{E}}支払わないかぎり、自分の手札を2枚控え室に置く。"
    → optional_action: pay 2 energy to AVOID the effect
    → conditional_action: discard 2 from hand (fires when cost NOT paid)

    Also handles non-energy unless effects like:
    "手札を1枚控え室に置かないかぎり、自分のエネルギー1枚をエネルギーデッキに置く。"
    → optional_action: discard 1 from hand
    → conditional_action: place 1 energy to energy deck
    """

    if "しないかぎり" not in text and "ないかぎり" not in text:
        return None
    kw = "しないかぎり" if "しないかぎり" in text else "ないかぎり"
    parts = text.split(kw + "、", 1)
    if len(parts) < 2:
        return None
    unless_text = parts[0].strip()
    eff_text = parts[1].strip()

    # Energy-based unless (existing): pay energy to avoid effect
    if ENERGY_ICON in unless_text:
        ec = unless_text.count(ENERGY_ICON)
        fa = {"action": "pay_energy", "energy": ec, "count": ec, "target": "self"}
        aa = parse_effect(eff_text)
        return make_conditional_on_optional(
            text, fa, aa, negation=True
        )

    # Non-energy unless: detect "手札をN枚控え室に置かないかぎり" pattern
    # (unless you discard N from hand to waitroom). The split leaves the
    # imperfective stem (e.g. "置か" from 置かない), so we reconstruct
    # the action manually.
    m = re.search(r"手札を(\d+)枚控え室に置", unless_text)
    if m:
        count = as_int(m.group(1))
        fa = {
            "action": "move_cards",
            "source": "hand",
            "destination": "discard",
            "count": count,
            "target": "self",
        }
        aa = parse_effect(eff_text)
        # When the conditional action is "place energy to energy deck", fix both
        # the source (energy_zone, not hand) and the destination (energy_deck, not deck).
        if aa.get("card_type") == "energy_card" and aa.get("destination") in ("deck", "energy_deck"):
            aa["source"] = "energy_zone"
            aa["destination"] = "energy_deck"
        if _is_real_action(aa):
            return make_conditional_on_optional(
                text, fa, aa, negation=True
            )

    return None


# 「Aし、B」 and 「Aを得て、B」 — two effects joined by a connector. The
# matcher has to parse both legs to decide whether this is the pattern, and
# the setter needs the very same two parses, so each connector gets one
# splitter instead of the work being written twice.
_SHI_SEQUENTIAL_MARKER = "し、"
_TE_SEQUENTIAL_MARKER = "を得て、"

# A leg that parses to one of these carries no effect, so the connector was
# not joining two effects after all.


def _split_shi_sequential(text):
    """Both parsed legs of 「Aし、B」, or None when either leg is inert."""
    index = text.find(_SHI_SEQUENTIAL_MARKER)
    if index < 0:
        return None
    legs = [
        parse_effect(text[: index + 1]),
        parse_effect(text[index + 2 :].strip().lstrip("、")),
    ]
    if any(leg.get("action", "custom") in _INERT_ACTIONS for leg in legs):
        return None
    return legs


def _matches_shi_sequential(text):
    if _SHI_SEQUENTIAL_MARKER not in text or CHOICE_MARKER in text:
        return False
    if any(marker in text for marker in CONDITION_MARKERS):
        return False
    return _split_shi_sequential(text) is not None


def _set_shi_sequential(text, result):
    make_sequential(result, _split_shi_sequential(text))


_try_shi_sequential = EffectPattern(
    condition=_matches_shi_sequential,
    action="sequential",
    setter=_set_shi_sequential,
)


def _split_te_sequential(text):
    """Both parsed legs of 「Aを得て、B」, or None when either leg is inert.

    The left leg lost its verb to the connector, so 「…を得て」 becomes
    「…を得る」 before parsing.
    """
    if _TE_SEQUENTIAL_MARKER not in text:
        return None
    left, right = text.split(_TE_SEQUENTIAL_MARKER, 1)
    legs = [
        parse_action(left.strip() + "を得る"),
        parse_action(right.strip()),
    ]
    if any(leg.get("action") == "custom" for leg in legs):
        return None
    return legs


def _matches_te_sequential(text):
    if _TE_SEQUENTIAL_MARKER not in text or "を得る" not in text:
        return False
    return _split_te_sequential(text) is not None


def _set_te_sequential(text, result):
    make_sequential(result, _split_te_sequential(text))


_try_te_sequential = EffectPattern(
    condition=_matches_te_sequential,
    action="sequential",
    setter=_set_te_sequential,
)
