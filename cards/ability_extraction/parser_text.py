"""Text extraction & utility helpers for ability_extraction (P3 extraction, D47).

Leaf module: imports parser_utils + stdlib only. parse_complex_condition /
_leading_gate_condition call parser.py's parse_condition through the lazy
delegate below (X12: replaced bind() injection — parser.py is fully
loaded by the time any handler runs, so the circular import resolves
at call time). Section moved line-identical from parser.py
("TEXT EXTRACTION & UTILITY HELPERS").
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    BLADE_ICON_RE,
    COUNT_PATTERN,
    DURATION_PREFIX_MAP,
    GROUP_PATTERN,
    LOCATION_PATTERNS,
    QUOTED_NAME_PATTERN,
    _is_real_condition,
    as_int,
    extract_all_groups,
    extract_by_pattern,
    extract_cost_comparison,
    extract_target,
    iter_dict_nodes,
    normalize_fullwidth_digits,
)
from parser_fields import _quoted_names
from parser_vocab import _heart_ids, _heart_ids_in_order

# Moved from parser.py top constants (D47): used by
# _leading_gate_condition below; parser.py re-imports it.
SEQUENTIAL_MARKER = "その後、"

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: the shim resolves the circular import at call
    time, when parser.py is fully loaded)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


# ======================================================================
# TEXT EXTRACTION & UTILITY HELPERS
# ======================================================================


def _strip_duration_prefix(text):
    """Strip duration prefix from start of text. Returns (rest_text, code_or_None)."""
    for pat, code in DURATION_PREFIX_MAP.items():
        if text.startswith(pat):
            rest = text[len(pat) :].lstrip("、，").strip()
            return rest, code
    return text, None


# ============== COST MODIFICATION PATTERNS ==============
# The four verbs a cost change can take, spelled once. The three places that
# need them differ ONLY in which case particle they accept, and that difference
# is deliberate — do not "fix" one to match another:
#   COST_MODIFICATION_PATTERNS  コストはN…   (は)
#   _COST_DELTA_RE              コスト[はがを]N… (extraction, widest)
#   _ACTION_RULES action_014    コスト[はが]N…  (dispatch guard, narrowest)
# The guard is deliberately narrower than the extractor: it decides whether the
# clause is a cost modification AT ALL, so it must not claim forms the
# extraction path would then mis-type.
COST_CHANGE_VERBS = r"(減る|減らす|増える|増やす)"

# Single source for every cost-modification pattern. The two threshold entries
# also populate cost_threshold/threshold_operator (see extract_cost_modification);
# they are NOT re-coded as a second hardcoded regex there. The four +/- rows are
# COST_CHANGE_VERBS in table form, one row per mod_type.
COST_MODIFICATION_PATTERNS = [
    (r"元々持つコストより(\d+)低い値に等しくなる", "decrease_by"),
    (r"元々持つコストより(\d+)高い値に等しくなる", "increase_by"),
    (r"コストが(\d+)以上になった場合", "cost_threshold"),
    (r"コストが(\d+)以下になった場合", "cost_threshold_below"),
    (r"コストは(\d+)減る", "decrease_by"),
    (r"コストは(\d+)減らす", "decrease_by"),
    (r"コストは(\d+)増える", "increase_by"),
    (r"コストは(\d+)増やす", "increase_by"),
]

# mod_type -> threshold operator produced when that pattern matches.
COST_THRESHOLD_TYPES = {"cost_threshold": ">=", "cost_threshold_below": "<="}

# ============== COMPLEX CONDITION PATTERNS ==============
COMPLEX_CONDITION_MARKERS = ["これにより", "その結果"]

# ============== REGEX PATTERNS ==============
# Count/name/deck-position regexes are owned by parser_utils (COUNT_PATTERN,
# QUOTED_NAME_PATTERN, GROUP_PATTERN, ...); no second copy lives here.

# ====================================================================
# UTILITY FUNCTIONS
# ====================================================================
# Zone/type/target extraction helpers used throughout the parser.
# These extract single fields from raw Japanese text via pattern matching.
# ====================================================================


def extract_location(text: str) -> Optional[str]:
    """Extract location (general)."""
    return extract_by_pattern(text, LOCATION_PATTERNS)


def is_zone_disjunction(text: str) -> bool:
    """True when two zone names in `text` are joined by 「か」/「または」…

    Distinguishes 「AかBにあり」 (either zone satisfies the condition) from
    「AをBに」 (a move, where only the destination counts). Both name two zones and
    both populate `locations`, so the caller has to mark which one it is.
    """
    markers = []
    for pattern, _name in LOCATION_PATTERNS:
        pos = text.find(pattern)
        if pos >= 0:
            markers.append((pos, len(pattern)))
    if len(markers) < 2:
        return False
    markers.sort()
    (lo, lo_len), (hi, _hi_len) = markers[0], markers[1]
    if lo_len == 0 or hi <= lo:
        return False
    between = text[lo + lo_len : hi]
    return any(w in between for w in ("か", "または", "もしくは", "いずれ", "及び", "および"))


def extract_locations(text: str) -> Optional[List[str]]:
    """Extract multiple locations connected by 'と' (e.g. 'ステージと控え室')."""
    locs = []
    for pattern, loc_name in LOCATION_PATTERNS:
        if pattern in text:
            locs.append(loc_name)
    if "success_live_card_zone" in locs and "live_card_zone" in locs:
        # Two ways to see both zones here, and they must be told apart.
        #
        # Artefact: 成功ライブカード置き場 CONTAINS the substring ライブカード置き場, so a
        # single mention matches both patterns. Dropping the bare zone is right.
        #
        # Real disjunction: 「自分のライブカード置き場**か**成功ライブカード置き場にあり」
        # (PL!-pb2-038-L) genuinely names two zones joined by 「か」. The old
        # unconditional drop discarded it, so the effect only ever fired from the
        # success zone and never from the live card zone — the first half of a 「か」.
        pos_success = text.find("成功ライブカード置き場")
        pos_live = text.find("ライブカード置き場")
        joined = False
        if pos_success >= 0 and pos_live >= 0 and pos_success != pos_live:
            lo, hi = sorted((pos_success, pos_live))
            between = text[lo : hi + len("ライブカード置き場")]
            joined = any(
                w in between for w in ("か", "または", "もしくは", "いずれ", "及び", "および")
            )
        if joined:
            # Mark it so the engine does not read this as a move (source→destination),
            # where only locs[1] counts. 「AかB」 is symmetric: being in EITHER zone
            # satisfies it.
            locs = sorted(set(locs))
        else:
            locs = [l for l in locs if l != "live_card_zone"]
    if len(locs) >= 2:
        return locs
    return None




def extract_cost_range(text: str) -> Optional[Dict[str, int]]:
    """The range in 'コスト4以上9以下' as {"min", "max"}, or None.

    Delegates to `extract_cost_comparison`; the range regex lives there.
    """
    result = extract_cost_comparison(text)
    return result["range"] if result else None


# Single source for blade-count-limit matching. Each entry is (regex, operator_kind)
# where operator_kind is "captured" (the operator word is group 2) or "==". Tried in
# order; the regexes are not re-coded anywhere else.
_BLADE_LIMIT_PATTERNS = [
    (r"ブレードが(\d+)[つ個](以下|以上|未満|超)のメンバー", "captured"),
    (r"ブレード[の]数[がは](\d+)[つ個](以下|以上|未満|超)", "captured"),
    (r"ブレード[の]数[がは](\d+)(以下|以上|未満|超)", "captured"),
    (r"ブレード[の]数[がは]ちょうど(\d+)[つ個]", "=="),
    (r"ブレード[の]数[がは](\d+)[つ個](?!になる)", "=="),
    # "ブレードを4つ以上持つ" / "ブレードを4つ持つ" — the icon form of a member
    # blade-count filter (e.g. Fire Bird "ブレードを4つ以上持つ『虹ヶ咲』のメンバー").
    (r"ブレード[をが](\d+)[つ個](以上|以下|未満|超)持つ", "captured"),
    (r"ブレード[をが]ちょうど(\d+)[つ個]持つ", "=="),
    (r"ブレード[をが](\d+)[つ個]持つ", "=="),
]

_BLADE_LIMIT_OPERATORS = {"以下": "<=", "以上": ">=", "未満": "<", "超": ">"}


def extract_blade_limit(text: str) -> Optional[Dict[str, Any]]:
    """Extract blade count limit from text like 'ブレードの数が3つ以下' (<=3 blades)."""
    normalized = re.sub(BLADE_ICON_RE, "ブレード", text)
    for pattern, op_kind in _BLADE_LIMIT_PATTERNS:
        m = re.search(pattern, normalized)
        if not m:
            continue
        result: Dict[str, Any] = {"blade_limit": as_int(m.group(1))}
        if op_kind == "captured":
            result["blade_limit_operator"] = _BLADE_LIMIT_OPERATORS[m.group(2)]
        else:
            result["blade_limit_operator"] = "=="
        return result
    return None


_DECK_POSITION_PATTERNS = [
    r"一番上から(\d+)[枚番]目",
    r"上から(\d+)[枚番]目",
]


def extract_deck_position(text: str) -> Optional[int]:
    """Extract deck position from text like '一番上から4枚目' / 'デッキの上から4番目'."""
    # Tried in order; single source for the deck-position regexes.
    for pattern in _DECK_POSITION_PATTERNS:
        match = re.search(pattern, text)
        if match:
            return as_int(match.group(1))
    return None


def extract_deck_position_for_action(text: str) -> Optional[Dict[str, Any]]:
    """Extract deck position for action, returns PositionInfo format."""
    pos = extract_deck_position(text)
    if pos:
        return {"position": {"position": str(pos)}}
    return None


def extract_deck_position_constraint(text: str) -> Optional[Dict[str, Any]]:
    """Extract deck-position requirement (e.g. Q226: 一番上から4枚目) with target."""
    result = {}

    # Extract target
    target = extract_target(text)
    if target:
        result["target"] = target

    # Check for both players effect (自分と相手はそれぞれ) - override target
    if "自分と相手はそれぞれ" in text:
        result["target"] = "both"

    # Extract deck position (Q226: 一番上から4枚目)
    deck_pos = extract_deck_position(text)
    if deck_pos:
        result["position"] = {"position": str(deck_pos)}

    # Note: Position field removed to avoid deserialization errors
    # Rust expects PositionInfo struct, not string

    return result if result else None


def extract_heart_types(text: str) -> List[str]:
    """The heart colours `text` names, as `heartNN` ids in first-appearance order."""
    return _heart_ids_in_order(text)



# Single source for full-width （） and ASCII () parentheses.
_PAREN_PATTERNS = [r"（([^）]+)）", r"\(([^)]+)\)"]


def extract_parenthetical(text: str) -> List[str]:
    """Extract all text within （） or () parentheses."""
    results: List[str] = []
    for pattern in _PAREN_PATTERNS:
        results += re.findall(pattern, text)
    return results


def strip_parenthetical(text: str) -> str:
    """Remove parenthetical notes from text (both full-width （） and ASCII ())."""
    for pattern in _PAREN_PATTERNS:
        text = re.sub(pattern, "", text)
    return text.strip()


def categorize_quoted_text(quoted_text: List[str]) -> Dict[str, List[str]]:
    """Categorize quoted text into character names and ability texts."""
    result = {"characters": [], "abilities": []}
    for q in quoted_text:
        if "{{" in q and "}}" in q:
            result["abilities"].append(q)
        else:
            result["characters"].append(q)
    return result


def _quoted_group_names(text: str) -> List[str]:
    """All group names in `text`.

    Delegates to `extract_all_groups` (parser_utils) so the 25 `extract_all_groups`
    call sites and this context-walk helper cannot disagree. A previous local regex
    here only matched 『…』 and silently dropped the mixed-bracket 『…」 form.
    """
    return extract_all_groups(text)


_OWN_CARD_EFFECT_CAUSE_RE = re.compile(r"自分の(?:『[^』]+』の)?カードの効果")


def _strip_own_card_effect_cause(text: str) -> str:
    """Remove the own-card cause phrase from `text`.

    「自分の『X』のカードの効果によって…」 names the GROUP of the CAUSING card,
    not the group of anything the clause targets. The engine carries that group
    on the trigger as `cause_group_names`; leaving it in the clause text makes
    every group-name extractor (target filter, `group_names` propagation) treat
    the CAUSER's group as a filter on the clause's own cards — which is how
    PL!-pb2-015 西木野真姫 ab#0 grew a spurious `group_names: [BiBi]` that then
    filtered the WAITED opponent member.
    """
    return _OWN_CARD_EFFECT_CAUSE_RE.sub("", text or "")


_SPACED_DIGIT_RE = re.compile(r"(?<=[^\x00-\x7f]) +(?=\d)|(?<=\d) +(?=[^\x00-\x7f])")


def _despace_digits(text: str) -> str:
    """「コスト 10 以上」 -> 「コスト10以上」; leaves 「渡辺 曜」 alone.

    Exactly one card in the 2700-card pool (PL!HS-sd1-001-SD) is served with
    spaces around its numeral, so this is a one-off upstream typo rather than a
    format change. It still needs handling: every number reader in the corpus
    was written against the unspaced form, and the miss is SILENT — that card
    lost its `cost_limit: 10` / `cost_limit_operator: ">="` gate outright,
    turning a conditional trigger into an unconditional one, with no `custom`
    fallback and no warning. Normalising once here covers every regex at once
    instead of patching them one by one.

    Only spaces that touch a digit are removed, so a name reference keeps its
    spacing — and names are compared through `name_key`, which drops all
    whitespace anyway.
    """
    return _SPACED_DIGIT_RE.sub("", text)


def normalize(text: str) -> str:
    """Canonicalize variant patterns before parsing."""
    text = re.sub(r"'([^']{1,10})'", r"『\1』", text)
    text = text.replace("ライブ終了まで", "ライブ終了時まで")
    text = normalize_fullwidth_digits(text)
    text = re.sub(r"\s+", " ", text).strip()
    return _despace_digits(text)


def normalize_multiline(text: str) -> str:
    """Like normalize(), but preserves line structure.

    Choice bullets are delimited by newlines (「\\n・」); collapsing all
    whitespace would break the choice parser's bullet splitting.
    """
    text = re.sub(r"'([^']{1,10})'", r"『\1』", text)
    text = text.replace("ライブ終了まで", "ライブ終了時まで")
    text = normalize_fullwidth_digits(text)
    lines = [re.sub(r"[ \t\u3000]+", " ", ln).strip() for ln in text.splitlines()]
    return "\n".join(_despace_digits(ln) for ln in lines if ln).strip()


def extract_name_exclusions(text):
    """Extract name inclusion/exclusion from 「X」以外 patterns.
    Returns (include_names, exclude_names) as lists.
    """
    includes = _quoted_names(text)
    excludes = re.findall(r"「([^」]+)」以外", text)
    # Remove excluded from included
    includes = [n for n in includes if n not in excludes]
    return includes, excludes


_ICON_SUB_RE = re.compile(r"\{\{([^|]+)\|([^}]+)\}\}")


def _strip_icon_annotations(text):
    """Turn {{icon|label}} markers into 【label】 and drop「」brackets."""
    return _ICON_SUB_RE.sub(r"【\2】", text).replace("「", "").replace("」", "").strip()


def extract_cost_modification(text: str) -> Optional[Dict[str, Any]]:
    """Extract cost modification patterns from text."""
    result = {}

    # Single pass over COST_MODIFICATION_PATTERNS (the only copy of these regexes).
    # modification_type/value come from the FIRST match; the threshold entries also
    # populate cost_threshold/threshold_operator regardless of which pattern matched
    # first, so a text containing both e.g. "コストは2減る" and "コストが3以上になった場合"
    # keeps both fields (as the previous independent inline check did).
    for pattern, mod_type in COST_MODIFICATION_PATTERNS:
        match = re.search(pattern, text)
        if not match:
            continue
        if "modification_type" not in result:
            result["modification_type"] = mod_type
            if match.groups():
                result["value"] = as_int(match.group(1))
        if mod_type in COST_THRESHOLD_TYPES:
            result["cost_threshold"] = as_int(match.group(1))
            result["threshold_operator"] = COST_THRESHOLD_TYPES[mod_type]

    return result if result else None


def extract_heart_colors_from_text(text: str) -> list:
    """Extract heart color list from {{heart_XX.png|heartXX}} icon patterns."""
    return _heart_ids(text)


def detect_duration_code(text: str) -> Optional[str]:
    """Detect duration patterns and return the duration code, or None."""
    for pat, code in DURATION_PREFIX_MAP.items():
        if pat in text:
            return code
    return None


# ====================================================================
# STRUCTURAL PARSING
# ====================================================================
# split_cost_effect, split_condition_action, and related helpers that
# break raw ability text into structural segments before parsing.
# ====================================================================


def split_cost_effect(text: str) -> Tuple[str, str]:
    """Split text into cost and effect parts, skipping colons inside brackets/templates."""
    if "：" not in text:
        return "", text
    paren_depth = 0  # （） and ()
    bracket_depth = 0  # 「」『』
    template_depth = 0  # {{ }}
    split_index = -1
    i = 0
    while i < len(text):
        if text[i : i + 2] == "{{":
            template_depth += 1
            i += 2
            continue
        if text[i : i + 2] == "}}":
            template_depth = max(0, template_depth - 1)
            i += 2
            continue
        c = text[i]
        if c in ("（", "("):
            paren_depth += 1
        elif c in ("）", ")"):
            paren_depth = max(0, paren_depth - 1)
        elif c in ("「", "『"):
            bracket_depth += 1
        elif c in ("」", "』"):
            bracket_depth = max(0, bracket_depth - 1)
        elif c == "：":
            if paren_depth == 0 and bracket_depth == 0 and template_depth == 0:
                split_index = i
                break
        i += 1
    if split_index >= 0:
        cost = text[:split_index].strip()
        effect = text[split_index + 1 :].strip()
        return _extend_cost_with_additional_clause(cost, effect)
    else:
        return "", text


# 「この能力を起動するための追加コストとして、…」 names a COST, not an effect, and
# it is not separable from the printed sentence by the 「：」 that opens the effect.
_ADDITIONAL_COST_MARKER = "追加コストとして、"


def _extend_cost_with_additional_clause(cost: str, effect: str):
    """Pull a 「追加コストとして」 clause out of the effect and into the cost.

    The 「：」 convention puts everything after it in the effect, so an additional
    cost stated there read as an effect step. PL!-pb2-012-P＋ 南ことり's 起動 is
    the case (D3): 「このメンバーをウェイトにする：この能力を起動するための追加コスト
    として、手札を2枚控え室に置くか、『Printemps』のメンバーを2人ウェイトにする。自分の
    控え室から『Printemps』のライブカードを1枚手札に加える。」 — the OR of two payments
    became the first leg of a `sequential` INSIDE the effect, so it both ran as an
    effect step (after the card's own cost, and in sequence rather than as a
    choice) and never appeared in `cost` at all.

    The additional-cost clause runs from the marker to the first depth-0 「。」,
    which is the end of the sentence that states it. The marker is kept in the
    cost text so the printed wording survives into `cost.text`.
    """
    marker_at = _find_depth0(effect, _ADDITIONAL_COST_MARKER)
    if marker_at < 0:
        return cost, effect
    end = -1
    for i, ch, depth in _ir_depth_scan(effect):
        if i > marker_at and ch == "。" and depth == 0:
            end = i
            break
    if end < 0:
        return cost, effect
    clause = effect[marker_at:end].strip()
    rest = effect[end + 1 :].strip()
    if not clause or not rest:
        # Without a real effect left over there is nothing to separate, and
        # claiming the whole sentence as cost would swallow the ability.
        return cost, effect
    return f"{cost}：{clause}".strip(), rest


def split_condition_action(text: str) -> Tuple[str, str]:
    """Split text into condition and action parts.
    The condition keyword (場合/とき/なら) is kept with the condition text.
    Markers are located with nesting-aware depth-0 search so a 場合/とき
    inside 「」 quotes or （） notes never acts as the split point."""
    for keyword in ["場合", "とき", "なら"]:
        pattern = keyword + "、"
        keyword_idx = _find_depth0(text, pattern)
        if keyword_idx >= 0:
            comma_idx = keyword_idx + len(keyword)
            condition = text[:comma_idx].strip()
            action = text[comma_idx + 1 :].strip()
            return condition, action
    return "", text




def _ir_depth_scan(text: str):
    """Yield (index, char, depth_after) for each position, tracking
    bracket/template nesting. Depth 0 = top-level structure."""
    depth = 0
    i = 0
    n = len(text)
    while i < n:
        if text.startswith("{{", i):
            depth += 1
            i += 2
            continue
        if text.startswith("}}", i):
            depth = max(0, depth - 1)
            i += 2
            continue
        ch = text[i]
        if ch in "「『（(":
            depth += 1
        elif ch in "」』）)":
            depth = max(0, depth - 1)
        yield i, ch, depth
        i += 1


def _split_sentences_nesting(text: str) -> List[str]:
    """Split on 。 at nesting depth 0. Drops the 。 and empty segments."""
    sentences = []
    start = 0
    for i, ch, depth in _ir_depth_scan(text):
        if ch == "。" and depth == 0:
            seg = text[start:i].strip()
            if seg:
                sentences.append(seg)
            start = i + 1
    rest = text[start:].strip()
    if rest:
        sentences.append(rest)
    return sentences


def _find_depth0(text: str, marker: str) -> int:
    """First index where `marker` occurs at nesting depth 0, or -1."""
    n = len(text)
    for i, ch, depth in _ir_depth_scan(text):
        if depth == 0 and text.startswith(marker, i):
            return i
    return -1


def _split_marker_depth0(text: str, marker: str):
    """Split on the first top-level `marker` occurrence. Returns
    (before, after) or None when the marker only occurs inside brackets."""
    idx = _find_depth0(text, marker)
    if idx < 0:
        return None
    return text[:idx], text[idx + len(marker) :]




# Which card type a 「～がない」 clause is talking about, most specific first.
_NEGATION_CARD_TYPES = (("ライブカード", "live_card"), ("メンバーカード", "member_card"))


def _refine_custom_effect(effect_condition, effect_text):
    """Read a specific fact out of a これにより clause the parser could not shape.

    A cause-effect tail that only parses as `custom` still names something
    concrete — an ability it cancelled, a card type it denies. Naming it beats
    passing `custom` to the engine.
    """
    if "無効にした" in effect_text or "無効に" in effect_text:
        effect_condition["action"] = "invalidate_ability"
        effect_condition["optional"] = (
            "もよい" in effect_text or "してもよい" in effect_text
        )
        return
    if "ない" not in effect_text or "カード" not in effect_text:
        return
    effect_condition["negation"] = True
    for phrase, card_type in _NEGATION_CARD_TYPES:
        if phrase in effect_text:
            effect_condition["card_type"] = card_type
            break
    if "公開された" in effect_text:
        effect_condition["location"] = "revealed_cards"


def parse_complex_condition(text: str) -> Optional[Dict[str, Any]]:
    """Parse complex conditions with cause-effect relationships (e.g., これにより)."""
    # "かつこれにより" is an AND compound, not a complex cause-effect
    if "かつこれにより" in text:
        return None
    for marker in COMPLEX_CONDITION_MARKERS:
        if marker not in text:
            continue
        cause_text, effect_text = (part.strip() for part in text.split(marker, 1))
        # The marker needs real content before it, and must not be the opening
        # of a conditional phrase like "これにより～場合".
        if not cause_text or effect_text.startswith("場合"):
            continue
        effect_condition = parse_condition(effect_text)
        if effect_condition.get("type") == "custom":
            _refine_custom_effect(effect_condition, effect_text)
        return {
            "type": "complex_condition",
            "cause": parse_condition(cause_text),
            "effect": effect_condition,
            "text": text,
        }
    return None


# Independent cost-flag rules. Each entry is (test, field, value) where `test` is
# either a substring to look for in the text or a callable returning truthy when
# the flag applies. These do not depend on other cost fields, so they are applied
# in one pass instead of being re-coded inline below.
def _try_duration_prefix(text):
    """ライブ終了時まで / ターン終了時まで / そのターンの間 — strip prefix and mark duration.
    Only matches if the pattern is at the very start of the text,
    not embedded within sub-effects/options."""
    rest, code = _strip_duration_prefix(text)
    if code:
        return {"text": rest, "duration": code, "_rest": rest}
    return None


# ======================================================================
# CORE PARSING ENTRY POINTS
# ======================================================================


_PHASE_GATE_RE = re.compile(
    r"(?:このゲームの\d+ターン目の)?"
    r"(?:自分の|相手の)?"
    r"(?:メイン|ライブ|セット|エール|アクティブ)フェイズ"
    r"(?:の場合|の間|に)"
)

_PHASE_MAP = {
    "メイン": "main",
    "ライブ": "live_phase",
    "セット": "set_phase",
    "エール": "yell_phase",
    "アクティブ": "active_phase",
}


# A segment that is nothing but a duration phrase (「ライブ終了時まで、」) is not
# an effect of its own — it states the duration of the one that follows it.
#
# This is DURATION_PREFIX_MAP without the two turn-scoped 「〜終了時まで」 phrases,
# which are never written as a standalone segment. Listed separately because
# the two sets are genuinely different; the assert keeps them from drifting.
_STANDALONE_DURATION_SEGMENTS = (
    "ライブ終了時まで",
    "ライブ終了まで",
    "このターンの間",
    "このライブの間",
)
assert set(_STANDALONE_DURATION_SEGMENTS) <= set(DURATION_PREFIX_MAP)
_DURATION_ONLY_SEGMENT_RE = re.compile(
    r"^(" + "|".join(re.escape(p) for p in _STANDALONE_DURATION_SEGMENTS) + r")[、，]?$"
)


def _fold_standalone_duration(parts):
    """Prepend each stranded duration segment to the part that follows it."""
    folded = []
    stash = None
    for part in parts:
        m = _DURATION_ONLY_SEGMENT_RE.match(part)
        if m:
            stash = m.group(1)
            continue
        if stash:
            part = stash + part
            stash = None
        folded.append(part)
    return folded


# _is_real_condition lives in parser_utils.py (P3 extraction); imported at top.


def _is_real_action(action):
    """Did an action actually parse, or did it fall through to `custom`?"""
    return bool(action) and action.get("action") != "custom"


def _parsed_to_something(action):
    """As _is_real_action, but a node with no `action` key at all counts as
    `custom` rather than as a real action.

    The two spellings disagree only for that missing key; the surrounding code
    picked one of them, so keep whichever it assumed.
    """
    return action.get("action", "custom") != "custom"


def _phase_target_of(text):
    """Whose phase `text` names: "self" for 自分の, "opponent" for 相手の.

    自分の outranks 相手の — a clause naming both is still about the player's
    own phase.
    """
    if "自分の" in text:
        return "self"
    if "相手の" in text:
        return "opponent"
    return None


def _apply_phase_restriction(text, code, *targets):
    """Record a 「…メインフェイズに」 restriction on every dict in `targets`.

    `code` is the phase name that layer expects — the temporal conditions use
    "main_phase" while the card-count router uses "main". `phase_target` is
    filled in only when the clause says whose phase it is; an unqualified
    「メインフェイズに」 restricts to neither player. Returns True when the text
    names a main phase at all, so a caller can use it as its own condition.
    """
    if "メインフェイズ" not in text:
        return False
    owner = _phase_target_of(text)
    for target in targets:
        target["phase"] = code
        if owner:
            target["phase_target"] = owner
    return True


def extract_phase_gate(text: str) -> Tuple[Optional[Dict[str, Any]], str]:
    """Extract a phase gate from ability text.

    Returns (gate_condition, remaining_text) or (None, original_text) if no
    phase gate is found or the match is a consequence (next-phase reference).
    """
    m = _PHASE_GATE_RE.search(text)
    if not m:
        return None, text

    # Skip consequence references (次のターンのXフェイズに)
    before = text[: m.start()]
    if "次の" in before or "来" in before:
        return None, text

    gate_phrase = m.group(0)
    remaining = text[: m.start()] + text[m.end() :]
    # Clean leading/trailing commas and orphaned particles
    remaining = re.sub(r"^[、，]\s*", "", remaining)
    remaining = re.sub(r"\s+$", "", remaining)

    # Determine phase
    phase_name = re.search(r"(メイン|ライブ|セット|エール|アクティブ)", gate_phrase)
    phase = _PHASE_MAP.get(phase_name.group(1)) if phase_name else None
    if not phase:
        return None, text

    gate: Dict[str, Any] = {
        "type": "temporal_condition",
        "phase": phase,
        "text": gate_phrase,
        "trigger_event": {"type": "temporal", "phase": phase},
    }

    # Phase target
    if gate_phrase.startswith(("自分の", "相手の")):
        owner = _phase_target_of(gate_phrase)
        gate["phase_target"] = owner
        gate["trigger_event"]["phase_target"] = owner

    # Turn number (e.g. このゲームの1ターン目のライブフェイズの場合)
    turn_m = re.search(r"(\d+)ターン目", gate_phrase)
    if turn_m:
        gate["turn_number"] = as_int(turn_m.group(1))
        gate["trigger_event"]["turn_number"] = as_int(turn_m.group(1))

    return gate, remaining


def _attach_baton_touch_from_group_condition(effect, triggerless_text):
    """Attach the baton-touch-source-group gate condition for "『X』のメンバーから
    バトンタッチして登場した場合", and strip the leaked baton_touch_trigger/group_names
    off the effect and every action step (they are a gate, not a target filter)."""
    gm = re.search(r"『([^』]+)』のメンバーからバトンタッチして登場した場合", triggerless_text)
    if not gm:
        return
    groups = [gm.group(1)]
    cond = {
        "type": "movement_condition",
        "movement": "baton_touch",
        "target": "self",
        "baton_touch_trigger": True,
        "group_names": groups,
        "text": gm.group(0),
        "trigger_event": {"type": "baton_touch", "tense": "past", "location": "stage"},
    }
    if not isinstance(effect, dict):
        return
    if not effect.get("condition"):
        effect["condition"] = cond

    def _strip(node):
        if isinstance(node, dict):
            if "action" in node:
                node.pop("baton_touch_trigger", None)
                # Only the gate group itself is a condition leak; other 『Y』
                # groups in an action's own clause are legitimate target
                # filters (e.g. 控え室から『蓮ノ空』のライブカードを加える).
                gn = node.get("group_names")
                if isinstance(gn, list):
                    remaining = [g for g in gn if g not in groups]
                    if remaining:
                        node["group_names"] = remaining
                    else:
                        node.pop("group_names", None)
            for v in node.values():
                _strip(v)
        elif isinstance(node, list):
            for item in node:
                _strip(item)

    _strip(effect)


def _find_modify_cost_nodes(obj):
    """Collect modify_cost sub-action nodes (self-cost reduction clauses)."""
    return [
        node
        for node in iter_dict_nodes(obj)
        if node.get("action") == "modify_cost"
    ]


def _find_pay_energy_steps(obj):
    """Collect pay_energy cost steps from a cost tree."""
    return [
        node
        for node in iter_dict_nodes(obj, ("costs", "options", "actions"))
        if node.get("type") == "pay_energy" or node.get("action") == "pay_energy"
    ]


def _remove_nodes(tree, kill_ids):
    """Drop dict nodes (by identity) from nested action/option lists."""
    if isinstance(tree, dict):
        for key in list(tree.keys()):
            value = tree[key]
            if isinstance(value, list):
                tree[key] = [v for v in value if not (isinstance(v, dict) and id(v) in kill_ids)]
                for v in tree[key]:
                    _remove_nodes(v, kill_ids)
            elif isinstance(value, dict):
                _remove_nodes(value, kill_ids)
    elif isinstance(tree, list):
        for v in tree:
            _remove_nodes(v, kill_ids)


def _promote_self_cost_reduction(ability: Dict[str, Any]) -> None:
    """Promote a self-cost energy reduction clause onto the ability's own
    pay_energy cost as `cost_reduction_per_group`.

    e.g. 海未 bp5-004: "この能力を起動するためのコストは自分のステージにいる
    メンバーの中のグループ名1種類につき、{{E}}減る。" — the clause parses as
    a modify_cost effect step with per_unit metadata; affordability decisions
    need it attached to the cost itself so the printed energy is treated as an
    upper bound. Only group-name-per-unit ENERGY reductions qualify; other
    cards' continuous deploy-cost modifiers and non-energy reductions
    (e.g. pb1-007's hand-count reduction) are untouched.
    """
    cost = ability.get("cost")
    effect = ability.get("effect")
    if not isinstance(cost, dict) or not isinstance(effect, dict):
        return
    promoted = []
    for node in _find_modify_cost_nodes(effect):
        if node.get("operation") != "subtract":
            continue
        if node.get("per_unit_type") != "group_name":
            continue
        amount = node.get("per_unit_count") or node.get("count")
        if not isinstance(amount, int) or amount <= 0:
            continue
        for pay in _find_pay_energy_steps(cost):
            pay.setdefault("cost_reduction_per_group", amount)
        promoted.append(node)
    if promoted:
        # The same reduction also lingering as an effect step double-dips it:
        # affordability reads it off the cost, then the step applies it again
        # after the ability resolves (D9).
        _remove_nodes(effect, set(map(id, promoted)))


# The gate markers that can introduce an ability-level trigger condition,
# in the order they are tried. Shared with card_overrides, which re-derives the
# condition for the same gate when a generic parse misses it.
TRIGGER_GATE_SEPARATORS = ("とき、", "場合、", "たび、", "なら、")

# A gate marker appearing after one of these belongs to a later clause, not
# to the whole ability.
_CLAUSE_BREAKS = ("。", "・", "\n")

# The effect keys that may carry a condition on a sub-action.
_SUB_ACTION_KEYS = ("actions", "primary_effect", "conditional_action")


def _leading_gate_condition(effect_text):
    """The ability-level trigger condition in `effect_text`, or None.

    Gate markers are located with a nesting-aware depth-0 search, so a 場合/とき
    inside 「」 quotes or （） notes never creates a bogus gate. Only a LEADING
    gate qualifies: the marker must sit in the first sentence, before any
    clause break, or it belongs to a sub-action or a later bullet.
    """
    txt = effect_text
    if SEQUENTIAL_MARKER in txt:
        txt = txt.split(SEQUENTIAL_MARKER)[-1].lstrip("、").strip()
    for sep in TRIGGER_GATE_SEPARATORS:
        idx = _find_depth0(txt, sep)
        if idx < 0:
            continue
        if any(brk in txt[:idx] for brk in _CLAUSE_BREAKS):
            continue
        cond = parse_condition(txt[: idx + len(sep)])
        if cond and cond.get("type") not in (None, "custom"):
            return cond
    return None


def _sub_action_condition(node):
    """The first condition carried by a sub-action of `node`, or None.

    The engine reads an ability's gate from `effect["condition"]`. When the
    effect handler attached the condition to a child instead, lifting the first
    one found gives the ability a gate without inventing a new one.
    """
    for key in _SUB_ACTION_KEYS:
        sub = node.get(key)
        if isinstance(sub, dict):
            cond = sub.get("condition")
            if isinstance(cond, dict) and cond:
                return cond
        elif isinstance(sub, list):
            for item in sub:
                cond = item.get("condition") if isinstance(item, dict) else None
                if isinstance(cond, dict) and cond:
                    return cond
    return None


def _demote_partial_group_names(effect):
    """Drop a sequential's own group filter when only some children share it.

    A parent `group_names` that some child contradicts is worse than none: the
    engine would then apply a filter the children do not agree with.
    """
    if not isinstance(effect, dict) or effect.get("action") != "sequential":
        return
    actions = effect.get("actions")
    if not isinstance(actions, list):
        return
    per_child = [
        isinstance(child, dict) and bool(child.get("group_names")) for child in actions
    ]
    if any(per_child) and not all(per_child):
        effect.pop("group_names", None)
