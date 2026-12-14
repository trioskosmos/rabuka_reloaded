"""Condition enrichment for ability_extraction (P3 extraction, D48).

Leaf module: imports parser_utils / parser_text / parser_fields only.
Section moved line-identical from parser.py (comparison-target helpers +
_extract_*/_infer_*/_enrich_* condition enrichment + _CONDITION_TYPE_RULES),
plus the COMPARISON_TARGETS/OPERATORS/TYPES tables (moved verbatim below).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    HEART_HAS_REF,
    HEART_ICON_ID,
    LOCATION_PATTERNS,
    as_int,
    detect_card_property,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_count,
    extract_operator,
    extract_target,
    normalize_fullwidth_digits,
)
from parser_text import (
    extract_blade_limit,
    extract_cost_modification,
    extract_deck_position_constraint,
    extract_heart_colors_from_text,
    extract_location,
    extract_locations,
    is_zone_disjunction,
)
from parser_fields import (
    _quoted_names,
    apply_group_exclusions,
    detect_bracket_positions,
    detect_exclude_self,
)

# ============== COMPARISON TARGETS ==============
COMPARISON_TARGETS = {
    "相手より": "opponent",
    "自分より": "self",
    "このメンバーより": "self",
}

# ============== COMPARISON OPERATORS ==============
COMPARISON_OPERATORS = {
    # Continuative forms (used before かつ/、 in compound conditions)
    "高く": ">",
    "低く": "<",
    "多く": ">",
    "少なく": "<",
    "大きく": ">",
    "小さく": "<",
    # Plain/dictionary forms
    "高い": ">",
    "低い": "<",
    "少ない": "<",
    "多い": ">",
    "大きい": ">",
    "小さい": "<",
}

# ============== COMPARISON TYPES ==============
COMPARISON_TYPES = {"スコア": "score", "コスト": "cost"}


# 「N枚より」 — a plain numeric threshold, not a comparison against a noun.
_NUMERIC_MORE_RE = re.compile(r"\d+[枚人個種類つ]?より")


def _contiguous_comparison_target(text):
    """The comparison target named literally in `text`, or None."""
    for phrase, target in COMPARISON_TARGETS.items():
        if phrase in text:
            return target
    return None


def _noun_comparison_target(text, reject_numeric=False):
    """The comparison target from a 「<noun>より」 phrasing, or None.

    `reject_numeric` skips 「N枚より」-style thresholds, which are a number
    rather than another thing being compared against.
    """
    for phrase, target in COMPARISON_TARGETS.items():
        if not (phrase.endswith("より") and len(phrase) >= 4):
            continue
        noun = phrase[:-2]
        if noun not in text or "より" not in text:
            continue
        noun_pos = text.find(noun)
        if text.find("より", noun_pos + len(noun)) <= noun_pos:
            continue
        if reject_numeric and _NUMERIC_MORE_RE.search(text):
            continue
        return target
    return None


def _extract_comparison_fields(condition, text):
    """Extract comparison_target, comparison_type, aggregate, operator from text."""
    target = _contiguous_comparison_target(text) or _noun_comparison_target(
        text, reject_numeric=True
    )
    if target:
        condition["comparison_target"] = target
    # The comparison already covers the opponent side, so a "both" target would
    # double-count it.
    if condition.get("target") == "both" and condition.get("comparison_target"):
        condition["target"] = "self"
    for op_text, op in COMPARISON_OPERATORS.items():
        if op_text in text:
            condition["operator"] = op
            break
    for kw, ct in COMPARISON_TYPES.items():
        if kw in text:
            condition["comparison_type"] = ct
            break
    if condition.get("comparison_type") == "score":
        _extract_score_threshold(condition, text)
    if "合計" in text:
        condition["aggregate"] = "total"
    if "自分と相手の" in text and "合計" in text and "同じ" in text:
        condition["target"] = "self"
        condition["comparison_target"] = "opponent"
        if "成功ライブカード" in text:
            condition["location"] = "success_live_zone"
        elif "ライブカード" in text or "ライブ" in text:
            condition["location"] = "live_card_zone"
        if "スコア" in text:
            condition["comparison_type"] = "score"
            condition["resource_type"] = "score"
        elif "コスト" in text:
            condition["resource_type"] = "cost"
    if "ちょうど" in text or "同じ" in text:
        condition["operator"] = "="
        if "同じ" in text and condition.get("comparison_type") != "score":
            condition["comparison_type"] = "equality"
            condition["type"] = "comparison_condition"


def _extract_score_threshold(condition, text):
    """Read 「スコアがN」 as the compared count, unless it is only an option.

    「スコアが3か5の場合」 lists alternatives rather than setting the threshold,
    so the digits there are not the count to compare against.
    """
    score_text = normalize_fullwidth_digits(text)
    match = re.search(r"スコア(?:が|は)\s*(\d+)", score_text)
    if not match:
        return
    if re.match(r"\s*(?:か|または|や|のいずれか)", score_text[match.end() :]):
        return
    condition["count"] = as_int(match.group(1))
    condition.setdefault("operator", "=")


def _extract_heart_resource(condition, text):
    if not ("heart" in text and (
        "つ以上持つ" in text or "枚持つ" in text or "つ持つ" in text
    )):
        return
    hc = extract_count(text)
    if hc:
        condition["count"] = hc
        if re.search(rf"{HEART_HAS_REF}.*?{HEART_HAS_REF}", text):
            hts = []
            for i in range(1, 7):
                if f"heart_0{i}" in text:
                    hts.append(f"heart_0{i}")
            if hts:
                condition["resource_type"] = "heart"
                condition["heart_types"] = hts
                tm = re.search(r"合計(\d+)種類以上", text)
                if tm:
                    condition["types_count"] = as_int(tm.group(1))
                    condition["operator"] = ">="
        else:
            for pat, rt in [
                ("heart_01", "heart_01"),
                ("heart_02", "heart_02"),
                ("heart_06", "heart_06"),
            ]:
                if pat in text:
                    condition["resource_type"] = rt
                    break
            else:
                condition["resource_type"] = "heart"


def _extract_energy_resource(condition, text):
    if "エネルギー" in text:
        condition["resource_type"] = "energy"
        ec = extract_count(text)
        if ec:
            condition["count"] = ec


def _extract_surplus_resource(condition, text):
    # 「自分が余剰ハートを持たない場合」 (三船栞子 `PL!N-bp5-010-*` ab#0) reaches here
    # with no number. The engine DOES honour `negation` for
    # comparison conditions (comparison.rs ordinary path), so the
    # clause needs its explicit threshold: NOT(surplus >= 1) == "has
    # none". Without count/operator the comparison defaulted to
    # count 0, making the negated branch false on every board (the
    # +1 never fired) — landed together with the engine-side
    # negation support; see PARSER_NOTES.md.
    if "余剰ハート" in text:
        condition["resource_type"] = "surplus_heart"
        sc = extract_count(text)
        if sc:
            condition["count"] = sc
        elif condition.get("negation") or "余剰ハートを持たない" in text:
            # Negation is stamped by the caller AFTER this extractor
            # runs, so detect the 「持たない」 shape from the text too.
            condition["count"] = 1
            condition["operator"] = ">="


def _extract_resource_fields(condition, text):
    """Extract heart count, heart_colors, energy, surplus_heart from text."""
    _extract_heart_resource(condition, text)
    hc = extract_heart_colors_from_text(text)
    if hc:
        condition["heart_colors"] = hc
    _extract_energy_resource(condition, text)
    _extract_surplus_resource(condition, text)


# Ordered movement markers for conditions: first match wins.
# Same order as the legacy if-chain.
_CONDITION_MOVEMENT_RULES = (
    ("移動した", "moved"),
    ("移動する", "moves"),
)

# Ordered distinct markers for conditions: first match wins.
# Same order as the legacy if-chain.
_DISTINCT_MARKER_RULES = (
    (("コストがそれぞれ異なる",), "cost"),
    (("名前が異なる", "名前の異なる", "カード名が異なる"), "card_name"),
    (("グループ名が異なる", "グループ名がそれぞれ異なる"), "group_name"),
)


def _extract_character_names(condition, text):
    # Character names: 「A」か「B」か「C」がいる, 「A」と「B」がいる,
    # 「A」、「B」、「C」のうち (any number of names with か/と/、 separators)
    cm = re.search(r"((?:「[^」]+」[とか、]? ?)+)(?:」?がいる|」?のうち)", text)
    if cm:
        names = _quoted_names(cm.group(1))
        if names:
            condition["characters"] = names
    else:
        # 「A」か「B」の場合 / 「A」か「B」を...した場合 (character-name condition
        # in a conditional / result-condition phrase, e.g. "それが「松浦果南」か
        # 「黒澤ダイヤ」の場合" or "これによって「津島善子」か「黒澤ルビィ」を
        # 手札に加えた場合"). Any bracketed names in a condition context are
        # character filters for the counted/referenced card.
        cm2 = re.search(r"「([^」]+)」\s*(?:か|と|、)\s*「([^」]+)」", text)
        if cm2:
            condition["characters"] = list(cm2.groups())
            more = re.search(
                r"「([^」]+)」\s*(?:か|と|、)\s*「([^」]+)」\s*(?:か|と|、)?\s*「([^」]+)」",
                text,
            )
            if more:
                condition["characters"] = list(more.groups())


def _extract_condition_card_names(condition, text):
    # Card name filter: カード名に「DreamBelievers」を含む
    cn = re.search(r"カード名に「([^」]+)」を含む", text)
    if cn:
        condition["card_names"] = [cn.group(1)]

    # Card name exact: カード名が「EMOTION」のカード
    cn_exact = re.search(r"カード名が「([^」]+)」のカード", text)
    if cn_exact:
        condition["card_names"] = [cn_exact.group(1)]


def _extract_target_location(condition, text):
    # Use positional check for non-contiguous comparison patterns
    # Target
    tgt = extract_target(text)
    if tgt:
        condition["target"] = tgt

    # Location (single or multiple via 'と' conjunction)
    loc = extract_location(text)
    if loc:
        condition["location"] = loc
    locs = extract_locations(text)
    if locs:
        condition["locations"] = locs
        # A 「か」-joined pair of zones is a symmetric disjunction, not a move. The
        # engine's multi-location path otherwise treats locs[1] as the sole
        # destination (the 「AをBに」 move shape) and would accept only that one.
        if is_zone_disjunction(text):
            condition["any_location"] = True

    # If location mentions "公開" (revealed cards), prefer revealed_cards
    # over default "stage" that some handlers set
    if "公開した" in text or "公開された" in text or "公開する" in text:
        condition["location"] = "revealed_cards"

    # Under-member scope: "…の下に置かれているかぎり" / "…の下に置かれている"
    # (e.g. 澁谷かのん ab#0 「このカードが『Liella!』のメンバーの下に置かれて
    # いるかぎり」). The subject card being under a member is an `under_member`
    # location, not expressible via the zone-name LOCATION_PATTERNS above.
    if condition.get("location") is None and (
        "の下に置かれている" in text or "の下に置かれていて" in text
    ):
        condition["location"] = "under_member"
    # 「このメンバーの下に置かれているカードがN枚以下」 is scoped to the
    # ACTIVATING card. Make that explicit so a compound sibling clause scoped to
    # the opponent (e.g. the trigger of PL!-pb2-011-P＋ 絢瀬絵里 ab#1: 相手の
    # ステージにいるメンバーが…ウェイト状態になるたび) cannot bleed
    # `target: opponent` onto it via _propagate_compound_branch_context and read
    # the count off the wrong stage. `extract_location` may have set
    # `under_member` above, so this is checked on the location, not on the branch.
    if (
        condition.get("location") == "under_member"
        and condition.get("target") is None
        and "この" in text
    ):
        condition["target"] = "self"


def _extract_ability_filter(condition, text):
    # Ability filter: has ability / no ability
    if "能力を持つ" in text and "能力を持たない" not in text:
        condition["ability_filter"] = "has_ability"
        trig_match = re.search(r"\{\{(\w+)\.png\|([^}]+?)\}\}", text)
        if trig_match:
            condition["ability_filter_triggers"] = [trig_match.group(2)]
    elif "能力を持たない" in text or "能力も持たない" in text:
        trig_match = re.search(r"\{\{([^}]+?)\.png\|([^}]+?)\}\}能力", text)
        if trig_match:
            condition["ability_filter"] = "no_ability_type"
            condition["ability_filter_triggers"] = [trig_match.group(2)]
        elif "能力も" in text:
            condition["ability_filter"] = "no_ability_type"
            triggers = re.findall(r"\{\{([^}]+?)\.png\|([^}]+?)\}\}能力も", text)
            if triggers:
                condition["ability_filter_triggers"] = [t[1] for t in triggers]
        else:
            condition["ability_filter"] = "no_ability"


def _extract_self_markers(condition, text):
    # Self-location check: "このカードが...にある" — condition checks if THIS SPECIFIC
    # CARD is in the zone, not just "any card". Set check_self = True to distinguish
    # from generic presence checks.
    if "このカードが" in text and re.search(r"に(ある|いる)", text):
        condition["check_self"] = True
    # check_self conditions check a specific card's location — heart_colors on
    # the condition is effect metadata leaked by the parser. Strip it here.
    if condition.get("check_self") and "heart_colors" in condition:
        del condition["heart_colors"]

    # Self-target: "このメンバーが" / "このメンバーは" / "このカードが" / "このカードは"
    # (without "以外") means the condition refers to this specific card.
    # Uses self_target (distinct from target="self" which can come from
    # extract_target's "自分の" zone-reference match).
    if re.search(r"この(メンバー|カード)[がは]", text) and "以外" not in text:
        condition["self_target"] = True

    # Includes
    if "含む" in text and "その中に" in text:
        condition["includes"] = True
        condition["includes_pattern"] = "nested"


def _extract_movement_marker(condition, text):
    # Movement
    for phrase, movement in _CONDITION_MOVEMENT_RULES:
        if phrase in text:
            condition["movement"] = movement
            break
    # "置かれた" (was placed) — single-location self_target triggers
    # (multi-location "置かれた" like discard-from-stage use the engine's
    # 2-locations mechanism and should NOT get movement:"moved")
    if "置かれた" in text and "locations" not in condition:
        condition["movement"] = "moved"


def _extract_distinct_marker(condition, text):
    # Distinct flags
    for phrases, distinct in _DISTINCT_MARKER_RULES:
        if any(kw in text for kw in phrases):
            condition["distinct"] = distinct
            return


def _extract_group_scope(condition, text):
    # Group
    gns = extract_all_groups(text)
    if gns:
        condition["group_names"] = gns
    # Exclude group (以外)
    apply_group_exclusions(condition, text)
    # Detect "のみ" (only/all members must match the group)
    if gns:
        if "のみの場合" in text or (
            "のみ" in text
            and ("ステージ" in text or "メンバー" in text or "カードが" in text)
        ):
            condition["all_members"] = True
        # 「エールにより公開された自分のカードがすべて『G』の場合」
        # (PL!S-pb2-007-PP, PL!SP-bp7-028-L): ALL revealed cards must be
        # in the group, not merely one of them.
        if "エールにより公開された" in text and "がすべて『" in text:
            condition["all_members"] = True
        # 「自分のライブカード置き場にあるカードがすべて『G』であるかぎり」
        # (PL!S-pb2-011-P＋): the same universal over the live zone.
        if "ライブカード置き場にあるカードがすべて『" in text:
            condition["all_members"] = True
    # 「『X』のメンバーをN人ウェイトにしてもよい」 — the N is a PRECONDITION on the
    # clause, not a count of the effect. Without it the condition reads as "any X
    # member is present", so a single staged member already qualifies: PL!-pb2-012-P
    # 南ことり granted its −2 with one Printemps ally on stage, and the
    # differently-named / group filters were never actually checked.
    if gns and condition.get("count") is None:
        headcount = re.search(r"『[^』]+』の(?:メンバー|メンバーカード)を(\d+)人", text)
        if headcount:
            condition["count"] = as_int(headcount.group(1))
            condition["operator"] = ">="


def _extract_generic_fields(condition, text):
    """Extract all generic fields from text into condition dict (no early return)."""
    _extract_character_names(condition, text)
    _extract_condition_card_names(condition, text)

    # Group/unit names: 『虹ヶ咲』 etc. (reconciled with exclusions later in
    # _extract_group_scope; this early pass feeds the middle blocks below)
    gns = extract_all_groups(text)
    if gns:
        condition["group_names"] = gns

    _extract_target_location(condition, text)
    _extract_ability_filter(condition, text)

    # Delta tracking for surplus heart loss ("これにより失っている場合")
    if "失っている" in text and "これにより" in text:
        condition["delta"] = True

    _extract_resource_fields(condition, text)

    # Card type, count, operator
    ct = extract_card_type(text)
    # Self-appearance ("このメンバーが登場"/"このカードが登場") card_type is
    # stripped centrally by _strip_self_appearance_card_type in
    # process_abilities — do not add per-site guards here.
    if ct:
        condition["card_type"] = ct
    cnt = extract_count(text)
    if cnt is not None:
        condition["count"] = cnt
    op = extract_operator(text)
    if op:
        condition["operator"] = op

    _extract_comparison_fields(condition, text)

    # Negation (〜がない / 〜がなく / 〜が〜ない / 〜いない / 〜を持たない)
    if (
        re.search(r"がない", text)
        or re.search(r"がなく", text)
        or re.search(r"が\d*ない", text)
        or "いない" in text
        or "を持たない" in text
    ):
        condition["negation"] = True

    _extract_self_markers(condition, text)
    _extract_movement_marker(condition, text)

    # Cost limit (e.g., "コスト10以上" → cost_limit=10, cost_limit_operator=">=")
    cl_op = extract_cost_limit_with_operator(text)
    if cl_op:
        condition["cost_limit"] = cl_op[0]
        condition["cost_limit_operator"] = cl_op[1]

    # Card property
    cp = detect_card_property(text)
    if cp:
        condition["card_property"] = cp[0]
        if cp[1]:
            condition["negation"] = True

    # Temporal scope
    for kw, tmp in [("このターン", "this_turn"), ("このライブ", "this_live")]:
        if kw in text:
            condition["temporal"] = tmp
            condition["temporal_scope"] = tmp
            break

    # Distinct flags
    _extract_distinct_marker(condition, text)

    # All areas
    if "エリアすべて" in text:
        condition["all_areas"] = True

    # Exclude self
    if detect_exclude_self(text):
        condition["exclude_self"] = True

    # Exclude specific card names (e.g. 「MY舞☆TONIGHT」以外)
    quoted_exclusions = re.findall(r"「([^」]+)」以外", text)
    if quoted_exclusions:
        condition["exclude_characters"] = quoted_exclusions

    # Any_of values
    if "いずれか" in text:
        vm = re.search(r"(\d+)(?:、(\d+))+(?:のいずれか)", text)
        if vm:
            condition["values"] = [as_int(v) for v in re.findall(r"\d+", vm.group(0))]
    # Also handle "1か5" pattern (score is 1 or 5)
    vm = re.search(r"(\d+)[か](\d+)", text)
    if vm:
        condition["values"] = [as_int(v) for v in re.findall(r"\d+", vm.group(0))]

    _extract_group_scope(condition, text)

    # Cost limit
    cl = extract_cost_limit(text)
    if cl:
        condition["cost_limit"] = cl

    # Position
    # A bracketed marker 「[センター]」 is an ACTIVATION restriction on the
    # activating member's own area, not a "count cards at this area" constraint:
    # it goes to `activation_position`, which the engine enforces as a gate
    # (condition/mod.rs). The generic センター scan would otherwise put it in
    # `position`, where a bare value means nothing to the counter and the
    # restriction is silently dropped. Only PL!S-cl1-004-CL uses this notation.
    bracket_pos = detect_bracket_positions(text)
    if bracket_pos:
        condition["activation_position"] = ",".join(bracket_pos)
    else:
        pos = extract_deck_position_constraint(text)
        if pos:
            if isinstance(pos, dict):
                condition.update(pos)
            else:
                condition["position"] = {"position": pos}

    # Blade count limit for condition nodes
    if "blade_limit" not in condition and "ブレード" in text:
        bl = extract_blade_limit(text)
        if bl:
            condition.update(bl)

    # G11: "…ほかのすべてのメンバーより多くのブレードを持つ場合" — the referenced
    # member has strictly MORE blade than every other stage member on both sides.
    # Emits a dedicated flag the engine resolves as a max-comparison
    # (see evaluate_blade_greater_than_all). Distinct from a plain blade count limit.
    if "より多くの" in text and "ブレード" in text and "持つ" in text:
        condition["blade_greater_than_all"] = True


def _infer_comparison_target_type(condition, text):
    condition["type"] = "comparison_condition"


def _infer_comparison_kind_type(condition, text):
    condition["type"] = "comparison_condition"
    # A value list 「10、20、30…のいずれか」 is an exact-set comparison; a scalar
    # count/cost_total derived from its first member would narrow it. The engine
    # keys on `values`, so leave the scalar out (D10).
    has_values = bool(condition.get("values"))
    # Only set cost_total for sum-total cost comparisons (合計), not per-card checks
    if (
        not has_values
        and condition.get("comparison_type") == "cost"
        and condition.get("count")
    ):
        if "合計" in text:
            condition["cost_total"] = condition["count"]
    # Issue 2: Extract count and operator from "合計が、N" patterns when
    # comparison_type is "cost" and aggregate is "total". This branch fires
    # BEFORE the aggregate-only branch below, so we must extract here too.
    if (
        condition.get("comparison_type") == "cost"
        and condition.get("aggregate") == "total"
    ):
        condition.setdefault("operator", "=")
        if not has_values:
            cm = re.search(r"合計が、?(\d+)", text)
            if cm:
                condition["count"] = as_int(cm.group(1))
                condition["cost_total"] = as_int(cm.group(1))


def _infer_resource_type(condition, text):
    if (
        condition.get("resource_type") == "blade"
        and condition.get("aggregate") == "total"
    ):
        condition["type"] = "resource_condition"
    else:
        condition["type"] = "comparison_condition"


def _infer_group_type(condition, text):
    condition["type"] = "group_condition"
    # 「ハートの総数がN以上」 — aggregate over group members' heart totals,
    # not a member-count. Engine dispatches via get_group_card_count's
    # aggregate branch (sum_group_hearts_in_stage).
    if "ハートの総数" in text or ("ハート" in text and "総数" in text):
        condition["aggregate"] = "total"
    if "コスト" in text and ("低い" in text or "高い" in text):
        condition["comparison_type"] = "cost"
        condition["operator"] = "<" if "低い" in text else ">"
        cm = extract_cost_modification(text)
        if cm:
            condition.update(cm)


def _infer_location_card_type(condition, text):
    condition["type"] = "location_condition"
    # 「（デッキの下に置いた）メンバーカードが持つハートの総数がN以上」 — the
    # comparison is over a HEART TOTAL, not a card count. The engine reads
    # aggregate=total on a deck-location condition as the heart sum of the
    # cards just moved by the optional cost (PL!N-PR-037 ab#0).
    if "ハートの総数" in text or ("ハート" in text and "総数" in text):
        condition["aggregate"] = "total"


def _infer_location_position_type(condition, text):
    condition["type"] = "position_condition"


def _infer_operator_target_type(condition, text):
    condition["type"] = "comparison_condition"


def _infer_aggregate_total_type(condition, text):
    if "コスト" in text or "合計が" in text:
        # "コストの合計がN" or "合計がN" → cost comparison, not score threshold
        condition["type"] = "comparison_condition"
        condition["comparison_type"] = "cost"
        condition["operator"] = "="
        # A value list is an exact-set comparison; the scalar derived from its
        # first member would narrow it. The engine keys on `values` (D10).
        if condition.get("values"):
            return
        # Extract the number from "合計がN" or "合計が、N", remembering any
        # quantifier that follows it.
        cm = re.search(r"合計が、?(\d+)\s*(以上|以下|未満|超|未満)?", text)
        quantifier = None
        if cm:
            condition["count"] = as_int(cm.group(1))
            quantifier = cm.group(2)
        # cost_total mirrors count for the EXACT-total shape ("合計が8の場合"),
        # not only the ones that spell out コスト. Follow-up branches of a
        # multi-reward sequential drop the noun and say only "合計が8の場合" /
        # "合計が25の場合" (PL!N-bp3-009-R＋ ライブ開始時); the engine reads the
        # threshold from cost_total, so gating it on "コスト" left those
        # branches permanently false — the card printed three rewards and only
        # the first could fire.
        # A quantifier is deliberately excluded: "必要ハート…合計が12以上" is a
        # lower bound on a heart sum, not a cost total, and giving it a
        # cost_total would make the engine compare zone costs against 12.
        if condition.get("count") and quantifier is None:
            condition["cost_total"] = condition["count"]
    else:
        condition["type"] = "score_threshold_condition"
        # 「このカードの必要ハートに含まれるheart02が9以上」
        # (PL!SP-pb2-048-L ディストーション). Without this flag the engine's
        # aggregate-total heart path sums EVERY live/success card, so an
        # unrelated live card (or a card left in the success zone from an
        # earlier live) could close a gate the print scopes to this card.
        if "このカードの必要ハート" in text:
            condition["self_target"] = True


def _infer_location_target_type(condition, text):
    condition["type"] = "location_condition"


def _infer_location_operator_type(condition, text):
    condition.setdefault("target", "self")
    condition["type"] = "location_condition"


def _infer_card_type_only(condition, text):
    condition.setdefault("count", 1)
    condition.setdefault("operator", ">=")
    condition["type"] = "card_count_condition"


_CONDITION_TYPE_FALLBACK_KEYS = (
    "operator",
    "count",
    "location",
    "card_type",
    "target",
    "comparison_type",
    "group_names",
)


def _infer_fielded_fallback_type(condition, text):
    condition.setdefault("count", 1)
    condition.setdefault("operator", ">=")
    condition.setdefault("target", "self")
    condition["type"] = "comparison_condition"


def _infer_characters_type(condition, text):
    # "それが「X」か「Y」の場合" — a character-name filter on the card just
    # placed/moved by the preceding step. Counts that card(s) in the
    # preceding move filtered by character.
    condition.setdefault("source", "preceding_moved")
    condition.setdefault("count", 1)
    condition.setdefault("operator", ">=")
    condition.setdefault("target", "self")
    condition["type"] = "location_condition"


def _infer_custom_type(condition, text):
    condition["type"] = "custom"


# Priority-ordered type-inference rules for `_infer_condition_type`:
# (predicate, apply), first match wins. Same order and bodies as the
# legacy if/elif chain:
# - comparison_target (directional: self vs opponent) takes priority over
#   location/card_type; comparison_type "equality" does NOT override — the
#   engine handles equality in location_condition via target="both" logic.
# - bare-text custom is last; empty text falls through every row.
_CONDITION_TYPE_RULES = [
    (lambda c, t: bool(c.get("comparison_target")), _infer_comparison_target_type),
    (
        lambda c, t: bool(c.get("comparison_type"))
        and c.get("comparison_type") != "equality",
        _infer_comparison_kind_type,
    ),
    (lambda c, t: bool(c.get("resource_type")), _infer_resource_type),
    (lambda c, t: bool(c.get("group_names")), _infer_group_type),
    (
        lambda c, t: bool(c.get("location") and c.get("card_type")),
        _infer_location_card_type,
    ),
    (
        lambda c, t: bool(c.get("location") and c.get("position")),
        _infer_location_position_type,
    ),
    (
        lambda c, t: bool(c.get("operator") and c.get("target")),
        _infer_operator_target_type,
    ),
    (
        lambda c, t: c.get("aggregate") == "total",
        _infer_aggregate_total_type,
    ),
    (
        lambda c, t: bool(c.get("location") and c.get("target")),
        _infer_location_target_type,
    ),
    (
        lambda c, t: bool(c.get("location") and c.get("operator")),
        _infer_location_operator_type,
    ),
    (lambda c, t: bool(c.get("card_type")), _infer_card_type_only),
    (
        lambda c, t: bool(t.strip())
        and any(k in c for k in _CONDITION_TYPE_FALLBACK_KEYS),
        _infer_fielded_fallback_type,
    ),
    (lambda c, t: bool(c.get("characters")), _infer_characters_type),
    (lambda c, t: bool(t.strip()), _infer_custom_type),
]


def _infer_condition_type(condition, text):
    """Determine condition type from extracted fields (mutates condition in place)."""
    # "それが…の場合" / "それらが…の場合" refer to the card(s) moved or
    # selected by the PRECEDING sequential step ("それ" = that card), NOT to a
    # zone state. Tag them so the engine evaluates them against moved_cards
    # (the character-name variant further down already does this in its own
    # branch; this covers the group/score/cost/card-type variants).
    stripped = text.strip()
    if (
        stripped.startswith(("それが", "それらが"))
        and not condition.get("location")
        and not condition.get("locations")
    ):
        condition.setdefault("source", "preceding_moved")

    for pred, apply in _CONDITION_TYPE_RULES:
        if pred(condition, text):
            apply(condition, text)
            break
    else:
        return None
    return condition


def _enrich_or_location(cond, text):
    """Detect zone1かzone2 pattern and add locations array."""
    or_m = re.search(
        r"((?:成功)?ライブカード置き場|エネルギー置き場)(?:か(?!ら)|又は).{0,30}?(?:ライブ中|エネルギー置き場)",
        text,
    )
    if or_m and cond.get("location") and "locations" not in cond:
        zone1 = or_m.group(1)
        # Extract both zone names
        full = or_m.group(0)
        parts = re.split(r"[か又は]", full)
        zones_seen = []
        for p in parts:
            p = p.strip()
            if "成功" in p:
                zones_seen.append("success_live_card_zone")
            elif "ライブカード置き場" in p:
                zones_seen.append("live_card_zone")
            elif "エネルギー置き場" in p:
                zones_seen.append("energy_zone")
            elif "ライブ中" in p:
                zones_seen.append("live_card_zone")
        if len(zones_seen) >= 2:
            cond["locations"] = zones_seen


def _enrich_heart_content(cond, text):
    """Detect 必要ハートに含まれるheartXXがN and add heart_colors + count + group_names."""
    hc_m = re.search(rf"必要ハートに含まれる{HEART_ICON_ID}が(\d+)", text)
    if hc_m:
        heart_color = f"heart{hc_m.group(1).zfill(2)}"
        heart_count = as_int(hc_m.group(2))
        # 必要ハート lives on the live card — the engine's aggregate-total
        # evaluator reads need_heart from live_card_zone (+success zone).
        # Without location the condition can't be routed to that evaluator;
        # without aggregate="total" it counts cards instead of summing hearts.
        if "location" not in cond:
            cond["location"] = "live_card_zone"
        if "aggregate" not in cond:
            cond["aggregate"] = "total"
        # Add heart_colors to the condition if not already present
        if "heart_colors" not in cond:
            cond["heart_colors"] = [heart_color]
        elif heart_color not in cond["heart_colors"]:
            cond["heart_colors"].append(heart_color)
        # Add count if not already present and operator is "="
        # (heart content = N is an exact match, not >=)
        if "count" not in cond:
            cond["count"] = heart_count
        # Extract group name from 『X』 pattern (e.g. 『虹ヶ咲』のライブカード)
        gn_m = re.search(r"『([^』]+)』", text)
        if gn_m and "group_names" not in cond:
            cond["group_names"] = [gn_m.group(1)]
