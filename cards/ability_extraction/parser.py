"""
Parser for ability extraction -- converts raw Japanese card ability text into
structured JSON consumed by the Rust engine and analysis tooling.

Architecture overview:
  cards.json (raw text)
    → extract_card_abilities.py (splits by newline, extracts trigger icons)
      → parser.py (this file):
          1. parse_cost()         - cost before colon (：)
          2. parse_effect()       - effect after colon, dispatched through handler cascade
          3. parse_condition()    - trigger conditions (場合/とき/たび)
          4. parse_action()       - individual actions (move, gain, etc.)
      → abilities.json (structured output consumed by Rust engine)

=== HOW TO ADD A PHRASE ===
Every parse layer is a data table now. Adding a new phrase = adding one rule
row in the right table, then validating (see below).

  Action phrases  →  _ACTION_RULES section (module-level, above parse_action).
                      Add one ActionRule row with a stable name and explicit
                      priority. The first match wins.
  Cost phrases    →  _COST_HANDLERS section (module-level, above parse_cost).
                     Append a @_register_cost handler (text, cost) -> dict|None.
  Effect phrases  →  _EFFECT_RULES section (module-level, above _STRUCTURAL_EFFECT_RULES).
                     Append an EffectPattern(...) row; these are dispatched
                     before every legacy _try_* handler.
  Condition phrases → CONDITION_PATTERNS list (each (name, tier, handler)).

After adding a rule, regenerate + validate:
  cd cards/ability_extraction && python extract_card_abilities.py
  cd ../../engine && cargo test --test run_all   # gameplay is the proof
  python cards/ability_extraction/tests/test_ability_compiler.py   # wire contract only

Parse-shape unit tests were deliberately pruned: they asserted the JSON the parser
happened to emit, not that the card plays correctly. Correct gameplay follows from
the parser being expressed correctly, and the engine suite pins the outcome.

=== FILE STRUCTURE ===
  Imports / config / shared constants
  parse_complex_condition, _extract_basic_cost_fields, _try_duration_prefix
  parse_ability
  COST RULE REGISTRY (_COST_HANDLERS) + parse_cost
  parse_effect (dispatches _EFFECT_RULES then _STRUCTURAL_EFFECT_RULES)
  parse_condition (dispatches _condition_registry)
  ACTION RULE REGISTRY (_ACTION_RULES) + parse_action
  Condition handler functions (_try_* for conditions)
  CONDITION_PATTERNS + _condition_registry
  _extract_generic_fields, _infer_condition_type, _enrich_* helpers
  Action utility helpers, _fill_defaults
  Effect handler functions (_try_effect_*) + _EFFECT_RULES + _STRUCTURAL_EFFECT_RULES
  _walk, _normalize_parsed_effect, process_abilities (post-hoc fixes)
  _propagate_optional, _merge_parenthetical
  Validation helpers + semantic validation
  __main__ (--list-rules dumps every registered rule)

Condition types produced (type field in condition dict):
  complex                - nested compound conditions (AかつBかつC)
  compound               - "AかつB" / "Aあり、B" → {operator: "and", conditions: [...]}
  compound (or)          - "Aか、Bか" → {operator: "or", conditions: [...]}
  location_condition     - location-based count with optional distinct/card_type filters
  card_count_condition   - "N枚以上" / "N人以上" → {count, operator, card_type}
  card_blade_condition   - "ブレードがNつ以上" → {count, operator}
  comparison_condition   - cost/resource comparisons → {comparison_target, ...}
  highest_cost_on_stage_condition - "センターにいるメンバーが最も大きいコストを持つ"
  both_condition         - "それらが両方ある"
  temporal_condition     - "このターン" / live during / phase-gate → {temporal, phase}
  movement_condition     - "エリアを移動" / "このターン中にエリアを移動した"
  appearance             - "登場した" / "場に出た" → {type: "appearance"}
  zone_placement         - zone-to-zone movement (discard → waitroom, etc.)
  state_change_condition - "アクティブ状態からウェイト状態になった"
  energy_state           - energy <= N / >= N → {resource_type: "energy", count, operator}
  member_state           - "アクティブ状態" / "ウェイト状態" → {member_state}
  revealed_condition     - revealed card matching
  opponent_choice        - opponent-driven selection condition
  position_condition     - position check (センター/左サイド/右サイド)
  position_change_condition - "ポジションチェンジ"
  ability_filter_condition - "能力を持たない" / "能力も持たない"
  otherwise_condition    - "それ以外の場合"
  temporal_during_live   - "ライブ中" (without count) → {temporal: "during_live"}
  custom                 - fallback when no handler matches

"""

import re
import copy
import sys
from typing import Callable, Dict, Any, NamedTuple, Optional, Tuple, List


from parser_utils import (
    extract_dynamic_count,
    COUNT_PATTERN,
    SPLIT_LIMIT,
    normalize_fullwidth_digits,
    as_int,
    squash_name_needles,
    strip_suffix_period,
    extract_by_pattern,
    extract_cost_values,
    extract_all_quoted_names,
    extract_all_groups,
    extract_field_context,
    detect_position_matches,
    position_fields_from_matches,
    FieldContext,
    ACTION_CARD_FIELDS_POLICY,
    ACTION_DESTINATION_POLICY,
    ACTION_POSITION_POLICY,
    ACTION_SOURCE_POLICY,
    HEART_ICON,
    HEART_ICON_ID,
    HEART_ICON_PAIR,
    HEART_REF,
    HEART_HAS_REF,
    HEART_LABEL,
    ALL_HEART_ICON,
    BLADE_ICON,
    BLADE_ICON_HELD_RE,
    BLADE_ICON_RE,
    BLADE_HEART_ICON_RE,
    BLADE_HEART_ICON_COLOUR,
    ENERGY_ICON,
    HAS_SCORE_ICON,
    HAS_ALL_BLADE_ICON,
    HAS_DRAW_ICON,
    count_icons,
    extract_count,
    extract_source,
    extract_destination,
    extract_target,
    extract_card_type,
    extract_operator,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_cost_comparison,
    extract_picker,
    detect_require_all_hearts,
    check_original_value,
    detect_card_property,
    LOCATION_PATTERNS,
    POSITION_KEYWORDS,
    heart_id,
    _ALL_KW_RE,
    _PLURAL_MEMBER_SUBJECT_RE,
    _MEMBER_QUANTIFIER_RE,
    iter_dict_nodes,
    transform_child_lists,
    walk_dict_tree,
    PriorityRegistry,
    ActionRule,
    ConditionPattern,
    EffectPattern,
)

from cost_parser import (
    _COST_HANDLERS,
    _COST_FLAG_RULES,
    _COST_BATON_TOUCH_PATTERNS,
    _register_cost,
    _cost_verb_choice,
    _cost_energy,
    _cost_sequential,
    _cost_reveal,
    _cost_choice_comma,
    _classify_cost,
    _extract_basic_cost_fields,
    _fill_cost_source,
    _fill_cost_destination,
    _infer_destination_from_source,
    _mark_discard_all_hand,
    _mark_self_cost,
    parse_cost,
)
from parser_fields import (
    apply_group_exclusions,
    detect_note_positions,
    detect_positions,
    detect_icon_positions,
    detect_bracket_positions,
    set_cross_position_fields,
    extract_state_change,
    extract_optional,
    extract_max,
    _quoted_names,
    _has_shuffle,
    detect_exclude_self,
)

# ============== CONFIGURATION CONSTANTS ==============
# SPLIT_LIMIT is defined in parser_utils (shared with cost_parser).


# ============== POSITION FIELD SEMANTICS ==============
# The parser outputs three different position-related fields. They have different
# meanings and the Rust engine interprets them differently:
#
# "position" — Target card filter (single value only).
#   Used by: conditions (where must the target be?), actions (which cards to target?).
#   Engine check: compares against a specific stage slot. Expects ONE position
#   like "left_side" or "center". A comma-separated string here WILL BREAK
#   the engine's appearance condition cross-comparison check.
#
# "position_compare" — Second position for cross-comparison (single value only).
#   Used by: conditions that compare values at two positions
#   (e.g. "compare left vs right blade count"). Only set alongside "position".
#
# "activation_position" — Where the activating card must be (comma-separated OR).
#   Used by: effects to gate ability activation. "left_side,right_side" means
#   the ability works on EITHER side. The engine splits on comma and checks
#   if the card is at any listed position. This is the ONLY field that should
#   contain comma-separated multi-position values.
#
# RULE: When multi-position detection finds both left and right, set
#   activation_position = "left_side,right_side"
# Do NOT set position to "left_side,right_side" — that will break the engine.

# ============== POSITION KEYWORDS ==============


# ============== POSITION RESOLUTION (single owner) ==============
# Position/area logic lives in parser_fields (single owner for the keyword map,
# icon map, and every detector).

# ============== TEMPORAL CONDITION PATTERNS ==============
TEMPORAL_PATTERNS = [
    ("移動していない", "not_moved"),
    ("移動している", "has_moved"),
    ("ライブを成功させていた", "opponent_live_success"),
    ("余剰ハートを持たない", "no_excess_heart"),
]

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


# ============== CONDITION MARKERS ==============
CONDITION_MARKERS = ["場合、", "とき、", "なら、"]

# ============== STRUCTURAL MARKERS ==============
SEQUENTIAL_MARKER = "その後、"
CONDITIONAL_SEQUENTIAL_MARKER = "そうした場合"
CHOICE_MARKER = "以下から1つを選ぶ"
DURATION_MARKER = "かぎり"
COMPOUND_OPERATOR = "かつ"
PER_UNIT_MARKER = "につき"
EACH_TIME_MARKER = "たび"
# 「…（ライブ開始時/ライブ成功時）能力が解決したとき/解決するたび」 — resolution
# watchers (Dancing stars on me! PL!-bp6-020-L, Victory Road PL!N-bp5-030-L).
# Same each_time semantics as 〜たび: the trigger is an ability RESOLUTION
# event, not a board state query. Marker is stem-agnostic (解決) so both
# したとき (stem+た) and するたび (dictionary+たび) match.
ABILITY_RESOLVE_MARKER = "能力が解決"
ALTERNATIVE_MARKER = "代わりに"

# ============== DURATION PREFIXES ==============
DURATION_PREFIX_MAP = {
    "ライブ終了時まで": "live_end",
    "ライブ終了まで": "live_end",
    "このターンの間": "this_turn",
    "このライブの間": "live_end",
    "ターン終了時まで": "this_turn",
    "そのターンの間": "this_turn",
}

# ======================================================================
# HEART ICON VOCABULARY + HELPERS
# ======================================================================
# The patterns themselves live in parser_utils (see HEART_ICON there) because
# the shared helpers need them too. The parser-side readers that turn
# rendered icons into heart-colour lists live in parser_vocab — a leaf
# module, so the only code that spells heart-icon markup is there and
# parser_utils, not scattered through the cascades below.
from parser_vocab import (
    _heart_icons,
    _heart_count,
    _heart_id_list,
    _heart_ids,
    _heart_ids_in_order,
    _heart_ids_gained,
    _heart_label_counts,
    _heart_ref_ids,
    _count_heart_refs,
    _uniform_count,
)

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


def deduped_groups(text):
    """Group names from 『』, deduplicated preserving first-seen order."""
    return list(dict.fromkeys(extract_all_groups(text)))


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


def _is_real_condition(cond):
    """Did a condition actually parse, or did it fall through to `custom`?

    `custom` is the parser's "I did not understand this" result, so every caller
    that wants a usable condition tests against it. One place says so, instead
    of each call site re-deriving it.
    """
    return bool(cond) and cond.get("type") != "custom"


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


def parse_ability(triggerless_text: str) -> Dict[str, Any]:
    """Parse a complete ability text."""
    triggerless_text = normalize_multiline(triggerless_text.strip())

    ability: Dict[str, Any] = {
        "triggerless_text": triggerless_text,
    }

    # Extract phase gate as its own condition BEFORE splitting cost/effect.
    # The gate is a pure pre-check: "only during X phase" — no point
    # evaluating anything else if the phase is wrong.
    phase_gate, remaining_text = extract_phase_gate(triggerless_text)

    # Split cost and effect on the text with the phase prefix removed
    cost_text, effect_text = split_cost_effect(remaining_text)

    # Parse cost
    if cost_text:
        ability["cost"] = parse_cost(cost_text)

    # Extract activation_position from cost text (e.g. {{center.png|センター}})
    # This must be set before parse_effect so the effect gets the position.
    cost_icons = detect_icon_positions(triggerless_text)
    extra_pos_from_cost = cost_icons[0] if cost_icons else None

    # Parse effect
    effect = None
    if effect_text:
        effect = parse_effect(effect_text)
        if isinstance(effect, dict) and "cost" in effect:
            ability["cost"] = effect.pop("cost")

        effect = _normalize_parsed_effect(effect, triggerless_text)
        if not isinstance(effect, dict):
            effect = {}

        # Fill a missing condition from the text. Scan ONLY the effect
        # text (never the cost) and ONLY when the effect handler did not already
        # produce a condition — otherwise this pass would double-gate or
        # re-derive a worse copy of an existing condition.
        #
        # This runs AFTER normalization on purpose. The effect node's "text"
        # deliberately keeps its whole clause, condition prefix included, because
        # the text-driven rules inside `_normalize_parsed_effect` read it to
        # recover `distinct`, `baton_touch_trigger`, `exclude_self` and friends
        # for the effect. Trimming that text to hide the condition from the
        # enrichment walks instead costs ~280 abilities those fields.
        # `_own_clause_text` lets the two enrichment walks skip the condition
        # prefix without rewriting what every other rule sees.
        if not effect.get("condition"):
            if effect.get("action") == "sequential":
                # Sequential gating is handled by the そうした場合 executor.
                pass
            else:
                # Nothing to merge: attach the gate the text states, else
                # promote the first sub-action's own condition.
                gate = _leading_gate_condition(effect_text) or _sub_action_condition(
                    effect
                )
                if gate is not None:
                    effect["condition"] = copy.deepcopy(gate)

        # Apply activation_position from cost text to the effect
        if extra_pos_from_cost and "activation_position" not in effect:
            effect["activation_position"] = extra_pos_from_cost

        _fix_sequential_chain(effect)
        _fix_both_characters_condition(effect)
        effect = _clean(effect)
        _validate_effect(effect, triggerless_text[:40])
        ability["effect"] = effect

    if (
        isinstance(effect, dict)
        and effect.get("action") == "sequential"
        and effect.get("conditional") is True
        and ability.get("cost")
        and "そうした場合、これにより公開したカード" in triggerless_text
    ):
        effect.pop("conditional", None)
        ability["effect"] = effect

    _demote_partial_group_names(effect)

    # Both halves are attached by this point, so the cost/select_action fixes — which
    # the effect-only normalisers cannot reach — can run over the whole ability. The
    # child-location strip must also run here: earlier, the child clauses had not yet
    # been given their location, so it silently did nothing.
    _post_fix_cost_and_select(ability)
    _fix_reference_name_distinction(ability)
    _fix_member_selection_target(ability)
    _drop_unsupported_child_location(ability)
    _propagate_compound_branch_context(ability)
    if isinstance(ability.get("effect"), dict):
        ability["effect"] = _split_to_joined_character_lists(ability["effect"])


    # Merge phase gate into effect["condition"] (not ability["condition"])
    # so the Rust Ability struct picks it up via AbilityEffect.condition.
    if phase_gate and ability.get("effect") and isinstance(ability["effect"], dict):
        existing_cond = ability["effect"].get("condition")
        if existing_cond and isinstance(existing_cond, dict):
            ability["effect"]["condition"] = {
                "type": "compound",
                "operator": "and",
                "conditions": [phase_gate, existing_cond],
            }
        else:
            ability["effect"]["condition"] = phase_gate

    # Promote self-cost reduction clauses onto the cost (see helper docstring).
    _promote_self_cost_reduction(ability)

    # Clean cost too
    if "cost" in ability:
        ability["cost"] = _clean(ability["cost"])

    return ability


# ======================================================================
# COST RULE REGISTRY - ADD A COST PHRASE HERE
# Each handler (text, cost) -> Optional[dict] is tried in list order; the
# first non-None return wins and becomes the parsed cost. Recursive sub-cost
# parsing (choice/sequential) calls parse_cost itself. Handlers that merely
# set fields instead return None and fall through to the generic field
# accumulation + type classification at the bottom of parse_cost.
# ======================================================================
_DURATION_PROPAGATED_ACTIONS = frozenset(
    ("gain_resource", "modify_score", "change_state", "set_blade_count")
)


def _propagate_effect_duration(result: Dict[str, Any], duration: Optional[str]) -> None:
    if not duration:
        return
    action = result.get("action")
    if action in ("sequential", "conditional_alternative"):
        for child in result.get("actions", []):
            if "duration" not in child and child.get("action") in _DURATION_PROPAGATED_ACTIONS:
                child["duration"] = duration
        for key in ("primary_effect", "alternative_effect"):
            child = result.get(key)
            if (
                child
                and "duration" not in child
                and child.get("action") in _DURATION_PROPAGATED_ACTIONS
            ):
                child["duration"] = duration
    elif action == "choice":
        for child in result.get("options", []):
            if "duration" not in child and child.get("action") in _DURATION_PROPAGATED_ACTIONS:
                child["duration"] = duration
    elif action == "conditional_on_result":
        for key in ("primary_effect", "followup_action"):
            child = result.get(key)
            if child and "duration" not in child:
                child["duration"] = duration


def _apply_shared_finalize_hooks(result: Dict[str, Any], text: str) -> Dict[str, Any]:
    """The hooks both finalize paths share (P5): the fallback path in
    `parse_effect` used to carry its own copy ("fallback-path twin") that
    had to be kept in sync by hand. Order follows `_finalize_effect`;
    the fallback's `_add_score_threshold`-before-`_strip_coo_child_optional`
    ordering commuted because neither hook reads the other's fields
    (verified by byte-identical regen)."""
    result = _strip_coo_child_optional(result)
    _add_score_threshold(result, text)
    _enrich_card_pool_filters(result)
    _propagate_ability_cap(result, text)
    return result


def _finalize_effect(
    result: Dict[str, Any],
    prefix_effect: Dict[str, Any],
    parenthetical: List[str],
    activation_condition: Optional[Dict[str, Any]],
    activation_position: Optional[str],
) -> Dict[str, Any]:
    _merge_parenthetical(result, parenthetical)
    if "duration" in prefix_effect and "duration" not in result:
        result["duration"] = prefix_effect["duration"]
    _propagate_effect_duration(result, result.get("duration"))

    if result.get("action") not in ("choice", "conditional_on_result"):
        if activation_condition and "activation_condition_parsed" not in result:
            result["activation_condition_parsed"] = activation_condition
        if activation_position and "activation_position" not in result:
            result["activation_position"] = activation_position
    _propagate_optional(result)
    # 「スコアN以上のライブカード」 filters a card by its printed score. No handler used
    # to carry that clause, so the filter was simply dropped and any live card in the
    # zone qualified. Routed through the central finalizer rather than each builder —
    # see docs/FINDINGS.md §A2.
    result = _apply_shared_finalize_hooks(
        result, result.get("text") or prefix_effect.get("text") or ""
    )
    # 「これにより控え室に置いたカードがコスト13以下の『蓮ノ空』のメンバーカードの
    # 場合」 — the condition is about the ONE card this ability's cost moved, not
    # about every card in the zone. Left as `location: discard` the engine read it
    # as an aggregate over the whole waitroom: a second 『蓮ノ空』 member sitting
    # there (which Q346's scenario guarantees, since the cost card goes to the
    # waitroom alongside whatever was already there) changed the verdict of a
    # clause about a single card.
    #
    # Scoped to the COST comparison on purpose. The other 「これにより控え室に置いた
    # カードが…」 conditions (card_count / group / or shapes) already resolve
    # correctly through their zone reads and are covered by their own tests; only
    # the cost-limit shape was summing a zone's worth of costs, so only it moves.
    cond = result.get("condition")
    if (
        isinstance(cond, dict)
        and cond.get("comparison_type") == "cost"
        and "これにより" in (cond.get("text") or "")
    ):
        result["condition"] = _resolve_preceding_moved_condition(
            cond, cond.get("text") or ""
        )
    return result


def parse_effect(text: str) -> Dict[str, Any]:
    """Parse an effect text. Tries handlers in priority order, then falls back to single action."""
    text = normalize_fullwidth_digits(text).strip()

    # Handle duration prefix — strip and mark
    dur_result = _try_duration_prefix(text)
    had_duration = dur_result is not None
    if had_duration:
        text = dur_result["_rest"]
        effect: Dict[str, Any] = dur_result
    else:
        effect: Dict[str, Any] = {"text": text}

    # Extract parenthetical notes (e.g. "（この能力は...）")
    parenthetical = extract_parenthetical(text)
    text = strip_parenthetical(text)
    # Strip trailing period AFTER removing parenthetical, so main-clause
    # "。" at the end is properly removed (fixes _try_implicit_sequential splitting).
    text = strip_suffix_period(text)

    # Also check the full original text for activation condition patterns (e.g.
    # "（この能力はセンターエリアに登場している場合のみ起動できる。）") that
    # may have been in parenthetical notes. Extract them early so they can be
    # propagated to the effect even if _merge_parenthetical fails.
    extra_activation_cond = None
    extra_activation_pos = None
    if parenthetical:
        for note in parenthetical:
            if "起動できる" in note or "発動する" in note:
                if "センター" in note or "サイド" in note or "エリアにいる場合" in note:
                    cond_parsed = parse_condition(note)
                    if _is_real_condition(cond_parsed):
                        extra_activation_cond = cond_parsed
                # detect_note_positions is the single owner of the note
                # position vocabulary. This was an inline re-implementation
                # whose centre test only matched the FULL form
                # ("センターエリア"), while its left/right tests accepted both
                # forms and the helper accepts the short form for all three —
                # so a note reading 「センターに登場した場合のみ発動する」 set
                # activation_position here but not at the other two call sites.
                positions = detect_note_positions(note)
                if positions:
                    extra_activation_pos = ",".join(positions)

    # Also check the full_text/cost_text for position icon patterns
    # (e.g. {{center.png|センター}} in the cost/effect text)
    if extra_activation_pos is None:
        _icon_positions = detect_icon_positions(text)
        if _icon_positions:
            extra_activation_pos = ",".join(_icon_positions)

    # Try all handlers in priority order
    for _priority, hn, handler in _effect_registry.sorted_handlers():
        result = handler(text)
        if result is not None:
            _post = _effect_registry.get_post_normalize(hn)
            if _post is not None:
                result = _post(text, result)
            return _finalize_effect(
                result, effect, parenthetical, extra_activation_cond, extra_activation_pos
            )

    # No handler matched: fallback to parse_action
    effect.pop("_rest", None)
    fallback_text = text

    action = parse_action(fallback_text)
    effect.update(action)

    _merge_parenthetical(effect, parenthetical)
    if extra_activation_cond and "activation_condition_parsed" not in effect:
        effect["activation_condition_parsed"] = extra_activation_cond
    if extra_activation_pos and "activation_position" not in effect:
        effect["activation_position"] = extra_activation_pos
    _propagate_optional(effect)

    # Post-fallback disambiguation overrides. NOTE: their position AFTER
    # parse_action is their semantics — they override wrong registry
    # decisions using normalized pattern_text. Do not fold these into the
    # main registry (dispatch order would change).
    normalized = re.sub(r"\s+", "", fallback_text)
    pattern_text = re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", normalized)

    # Ensure action field
    if "action" not in effect and "actions" not in effect:
        effect["action"] = "custom"
    if "actions" in effect and not effect["actions"]:
        del effect["actions"]

    # Fallback per_unit action inference
    if effect.get("per_unit") and "action" not in effect:
        if "ブレードを得る" in fallback_text or "選んだブレード" in fallback_text:
            effect["action"] = "gain_resource"
            effect["resource"] = "blade"
            ic = fallback_text.count(BLADE_ICON)
            if ic > 0:
                effect["count"] = ic
        elif "ハートを得る" in fallback_text or "選んだハート" in fallback_text:
            effect["action"] = "gain_resource"
            effect["resource"] = "heart"
        elif "引く" in fallback_text:
            effect["action"] = "draw_card"

    # Shared finalize hooks (P5): this clause (「スコアN以上のライブカードを1枚
    # 手札に加える」) reaches the engine through parse_action, not the handler
    # registry, so it never sees _finalize_effect — it calls the same helper.
    # See docs/FINDINGS.md §A2.
    effect = _apply_shared_finalize_hooks(effect, effect.get("text") or fallback_text)
    return effect


def _enrich_condition_common(d: Dict[str, Any], text: str) -> None:
    """Apply shared enrichments that both the handler path and fallthrough path need."""
    if "scope" not in d and "自分と相手" in text:
        d["scope"] = "both"
    if "position" not in d and "positions_characters" not in d:
        # A bracketed marker 「[センター]」/「[左サイド]」/「[右サイド]」 restricts where
        # the ACTIVATING member must stand; it is not a "count cards at this area"
        # filter. The generic scan below matches センター anywhere, so it used to
        # stamp the restriction into `position` — a single value the counter reads
        # as an inert filter without `position_compare` — and the gate was silently
        # dropped (PL!S-cl1-004-CL fired off-centre). Route it to the field the
        # engine actually enforces (`activation_position`, condition/mod.rs).
        bracket_pos = detect_bracket_positions(text)
        if bracket_pos and "activation_position" not in d:
            d["activation_position"] = ",".join(bracket_pos)
        else:
            set_cross_position_fields(d, text)
    elif (
        "position_compare" not in d
        and d.get("comparison_type") == "equality"
    ):
        matched = {pos for _, pos in detect_position_matches(text)}
        matched.discard(d.get("position"))
        if matched:
            d["position_compare"] = sorted(matched)[0]
    if d.get("position") and d.get("position_compare"):
        if re.search(
            r"(?:センターエリア|左サイドエリア|右サイドエリア|センター|左サイド|右サイド).*にいる",
            text,
        ):
            d["require_position_cards"] = True
    _enrich_or_location(d, text)
    _enrich_heart_content(d, text)


def _enrich_condition_result(result: Dict[str, Any], text: str) -> Dict[str, Any]:
    if "cost_limit" not in result and "cost_limit_operator" not in result:
        cost_limit = extract_cost_limit_with_operator(text)
        if cost_limit:
            result["cost_limit"], result["cost_limit_operator"] = cost_limit
    # A 「AかB」 disjunction owns its qualifiers PER LEG, so `detect_card_property` must
    # not lift one leg's qualifier onto the parent. Both cards below printed a plain OR
    # whose leg-level negation carried the whole meaning, yet the hoist put an equivalent
    # `card_property` + `negation` on the parent too — and the engine's Compound path
    # returns before its negation post-processing, so that parent copy was dead weight
    # that would have inverted the entire OR if the early return were ever fixed:
    #   * PL!S-bp3-019-L MIRACLE WAVE
    #     「…ブレードハートを持たないカードが0枚の場合**か**、または余剰ハートを2つ以上…」
    #   * PL!N-bp7-006-P 近江彼方
    #     「…『虹ヶ咲』のライブカード**か**ブレードハートを持たない『虹ヶ咲』のメンバー…」
    # Keeping the qualifier on the leg it belongs to is also what lets the engine honour a
    # genuine top-level negation on a compound if one is ever printed.
    if "card_property" not in result and result.get("type") not in (
        "compound",
        "or_condition",
    ):
        card_property = detect_card_property(text)
        if card_property:
            result["card_property"] = card_property[0]
            if card_property[1]:
                result["negation"] = True
    if "aggregate" not in result and "合計" in text:
        result["aggregate"] = "total"
    _enrich_condition_common(result, text)
    if "より多くの" in text and "ブレード" in text and "持つ" in text:
        result["blade_greater_than_all"] = True
    # 「『X』のメンバーをN人ウェイトにしてもよい」 — N is a PRECONDITION on the
    # clause, not a count of the effect. This lives in the shared enrichment rather
    # than `_extract_group_scope` because high-priority handlers (`distinct` claims
    # this exact text) short-circuit the generic extractor, where group scope is
    # normally read. Without the count the condition degrades to "any X member is
    # present": PL!-pb2-012-P＋ 南ことり granted its −2 with ONE Printemps ally on
    # stage, and the 2人 and 名前の異なる filters were never actually checked.
    if result.get("group_names") and result.get("count") is None:
        headcount = re.search(r"『[^』]+』の(?:メンバー|メンバーカード)を(\d+)人", text)
        if headcount:
            result["count"] = as_int(headcount.group(1))
            result.setdefault("operator", ">=")
    # 「このメンバーのコストが20以上の場合」 (PL!HS-bp8-002-P 村野さやか ab#1):
    # Mark the activating card as the subject so the engine routes to
    # `evaluate_activating_cost` instead of summing empty `revealed_cards`.
    if (
        result.get("type") in (None, "comparison_condition")
        and result.get("comparison_type") == "cost"
        and "location" not in result
        and "position" not in result
        and "reference_card" not in result
        and "source" not in result
        and "cost_total" not in result
        and re.search(r"この(?:メンバー|カード)のコストが", text)
    ):
        result["location"] = "activating_card"
        result.setdefault("target", "self")
    return result


# D22: the property-comparison clause shapes of PL!N-bp3-011-P/R's 登場, in the
# order they are tested. See parse_condition for why these cannot go through
# the generic extractors.
_SELECTED_VS_SELF_PROPERTY_PATTERNS = (
    (
        "そのメンバーが持つハートと、このメンバーが持つハートの中に同じ色のハートがある場合",
        "hearts",
        False,
    ),
    ("それぞれのメンバーのコストが同じ場合", "cost", False),
    ("元々の{{icon_blade.png|ブレード}}の数が同じ場合", "blade", True),
)


def _selected_vs_self_property_condition(text: str):
    """The D22 property-comparison condition, or None when `text` is not one.

    The comparison is between the card chosen by the ability's own select
    (`reference_card: "previous_selected"`) and the member the ability belongs
    to (`comparison_target: "self"`). 「元々の」 (printed/original) is carried on
    the blade form so the engine reads the printed count, not a modified one.
    """
    for phrase, prop, is_original in _SELECTED_VS_SELF_PROPERTY_PATTERNS:
        if phrase in text:
            condition = {
                "text": text,
                "type": "comparison_condition",
                "comparison_type": prop,
                "comparison_target": "self",
                "reference_card": "previous_selected",
                "operator": "=",
            }
            if is_original:
                condition["original_value"] = True
            return condition
    return None


def _selected_number_condition(text: str):
    """「（コストが）選んだ数以上/以下の場合」 — a comparison against the number
    picked by a preceding `select_number` step (PL!HS-pb1-005-P＋/R 徒町小鈴).

    The subject (the top-of-deck revealed member's cost) is carried over from
    the sibling clause 「公開したカードがメンバーカードで、かつコストが選んだ数
    以上の場合」, so the bare form names neither a zone nor a card type. The
    generic extractor therefore emitted a `comparison_condition` with no
    `location`, and the engine's revealed-card fallback read the top card's
    cost with no member filter — a revealed ライブ (no cost → 0) satisfied
    「選んだ数以下」 and granted the blades the card's own parenthetical
    (「公開したカードがメンバーカード以外の場合、何も起こらない。」) forbids.

    Emit the same shape the sibling clause already resolves to
    (`comparison_type: cost`, `location: revealed_cards`, `card_type:
    member_card`). With `card_type` + `location` set, the engine's
    revealed-cards guard (`condition/comparison.rs`) fails the comparison for a
    non-member, and `comparison_target_count` still reads the chosen number as
    the threshold. The clause shape appears on this card only.
    """
    if "選んだ数" not in text:
        return None
    # The full 「…メンバーカードで、かつコストが選んだ数以上の場合」 is a compound
    # owned by `_try_compound`; only the elliptical bare follow-up is ours.
    if "かつ" in text:
        return None
    if "以上" in text:
        operator = ">="
    elif "以下" in text:
        operator = "<="
    else:
        return None
    return {
        "text": text,
        "operator": operator,
        "comparison_type": "cost",
        "type": "comparison_condition",
        "location": "revealed_cards",
        "target": "self",
        "card_type": "member_card",
    }


def parse_condition(text: str) -> Dict[str, Any]:
    """Parse a condition text using priority-ordered handler cascade.

    Priority tiers:
      Tier 1 - Complex/compound patterns (most specific):
        complex, compound, distinct, dual_distinct
      Tier 2 - State changes & OR triggers (event-based):
        state_change, or, blade_count
      Tier 3 - Card counts & cost comparisons (broad numeric patterns):
        card_count, cost_override_condition, both
      Tier 4 - Temporal constraints:
        temporal_this_turn, temporal_turn_phase, baton_touch, temporal_count
      Tier 5 - Target/location/zone patterns:
        either_target, appear_or_move, movement, appearance, zone_placement
      Tier 6 - State/resource checks:
        energy_state, state, revealed, opponent_choice, unless_pay
      Tier 7 - Position, ability, and other filters:
        position_change, position, ability_filter, otherwise,
        heart_possession, live_mid
    """
    text = strip_parenthetical(text)
    # D22: three clause shapes compare a PROPERTY of the previously chosen
    # member against THIS member (PL!N-bp3-011-P/R ミア・テイラー's 登場):
    #   「そのメンバーが持つハートと、このメンバーが持つハートの中に同じ色の
    #    ハートがある場合」              → hearts (any printed colour in common)
    #   「それぞれのメンバーのコストが同じ場合」 → cost equality
    #   「元々の{{icon_blade.png|ブレード}}の数が同じ場合」 → printed blade equality
    # The generic extractors read the 「同じ」 as `comparison_type: "equality"`
    # with no property, a comparison the engine cannot evaluate — the gate fell
    # through to a trivially-true count and the blade was granted
    # unconditionally. Emit the shape the engine DOES evaluate:
    # comparison_condition + reference_card=previous_selected +
    # comparison_target=self + the property. Measured on the corpus: these
    # shapes appear on this card only — the 「コストが同じ場合」 on
    # PL!S-bp5-002 桜内梨子 is position-based (右/左サイドエリア) and is claimed
    # by the position handler before this.
    selected_vs_self = _selected_vs_self_property_condition(text)
    if selected_vs_self is not None:
        return _enrich_condition_result(selected_vs_self, text)
    # 「それらのメンバーが同じ色のハートを持つ場合」 — a property of the SET of members the
    # sibling clause selected, not a per-card count. The generic extractors read
    # 「同じ」 as comparison equality and emit `card_count_condition count=1
    # operator="="`, which the engine evaluates as "the stage holds exactly ONE
    # member": the gate could never pass and PL!S-cl1-011-CL's ライブ成功時 never fired.
    # The dedicated shape lets the engine intersect the members' base-heart colours.
    if "同じ色のハート" in text and ("それらの" in text or "これらの" in text):
        shared = {
            "type": "stage_members_share_heart_colour",
            "text": text,
            "target": "self",
            "location": "stage",
            "card_type": "member_card",
        }
        # The clause almost always rides with a count on the same set
        # (「…が3人以上おり、かつ、それらのメンバーが…」). Fold that count in rather
        # than letting the early return drop it: the evaluator requires at least
        # `count` matching members before intersecting their colours.
        count_m = re.search(r"(\d+)人以上", text)
        if count_m:
            shared["count"] = int(count_m.group(1))
            shared["operator"] = ">="
        groups = deduped_groups(text)
        if groups:
            shared["group_names"] = groups
        return _enrich_condition_result(shared, text)
    # 「（コストが）選んだ数以上/以下の場合」 — the select_number follow-up clauses.
    selected_number = _selected_number_condition(text)
    if selected_number is not None:
        return _enrich_condition_result(selected_number, text)
    # Try early-return handlers (most specific first).
    for _priority, name, handler in _condition_registry.sorted_handlers():
        result = handler(text)
        if result is not None:
            _post = _condition_registry.get_post_normalize(name)
            if _post is not None:
                result = _post(text, result)
            return _enrich_condition_result(result, text)

    # Fall-through: generic field extraction + type inference
    condition: Dict[str, Any] = {"text": text}
    _extract_generic_fields(condition, text)
    _enrich_condition_result(condition, text)
    return _infer_condition_type(condition, text)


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


def _per_unit_effect(text, info):
    """What the per-unit clause grants, and for how long.

    A 「〜につき」 clause can introduce one of three things — a blade, a heart, or
    a draw — and all three take the same duration, so the duration is read once
    here instead of in each branch.
    """
    gains_blade = "ブレードを得る" in text or "選んだブレード" in text
    gains_heart = bool(re.search(r"ハート.*得る", text)) or "選んだハート" in text
    if gains_blade:
        info["action"] = "gain_resource"
        info["resource"] = "blade"
        icon_count = text.count(BLADE_ICON)
        if icon_count > 0:
            info["count"] = icon_count
            info["resource_icon_count"] = icon_count
    elif gains_heart:
        info["action"] = "gain_resource"
        info["resource"] = "heart"
    elif "引く" in text:
        info["action"] = "draw_card"
    else:
        return False
    if "ライブ終了時まで" in text:
        info["duration"] = "live_end"
    return True


def _extract_per_unit_info_from_text(text):
    """Extract per-unit info from text. Returns (per_unit_info_dict or None, cleaned_text)."""
    per_unit_match = re.search(r"(.*?)につき", text)
    if not per_unit_match:
        return None, text
    per_unit_text = per_unit_match.group(1).strip()
    if "。" in per_unit_text:
        return None, text
    count_match = re.search(r"(\d+)(?:人|枚|つ)", per_unit_text)
    per_unit_count = as_int(count_match.group(1)) if count_match else 1
    per_unit_type = None
    if "成功ライブカード置き場" in per_unit_text:
        per_unit_type = "success_live_card_zone"
    elif (
        "ライブ中のカード" in per_unit_text
        or "ライブ中のライブカード" in per_unit_text
        or "ライブカード置き場" in per_unit_text
    ):
        per_unit_type = "live_card_zone"
    elif "メンバー" in per_unit_text:
        per_unit_type = "member"
    elif "カード" in per_unit_text:
        per_unit_type = "card"
    info: Dict[str, Any] = {"per_unit": True, "per_unit_count": per_unit_count}
    if per_unit_type:
        info["per_unit_type"] = per_unit_type
    if "メンバーの下" in per_unit_text:
        info["location"] = "under_member"
    if "ステージ" in per_unit_text:
        info["per_unit_location"] = "stage"
    if "エネルギーカード" in per_unit_text:
        info["card_type"] = "energy_card"
        if "エネルギーデッキ" in text:
            info["per_unit_type"] = "energy_deck"
    elif "メンバーカード" in per_unit_text:
        info["card_type"] = "member_card"
    if "ブレードハートを持たない" in per_unit_text:
        info["card_property"] = "has_blade_heart"
        info["negation"] = True
    elif "ブレードハートを持つ" in per_unit_text:
        info["card_property"] = "has_blade_heart"
    elif HAS_SCORE_ICON in per_unit_text:
        # 「{{icon_score}}を持つ『μ's』のカード1枚につき」 — the per-unit clause also
        # filters on the スコア icon, exactly as the blade-heart clauses filter on
        # their own icon. Without this the count takes every card in the zone.
        info["card_property"] = "has_score_icon"
    _per_unit_effect(text, info)
    cleaned = text.replace(per_unit_match.group(0), "").strip()
    return info, cleaned


def _check_ability_gain_from_text(text, action):
    """Check for ability gain pattern. Returns True if gain_ability (with early return)."""
    quoted_text = extract_all_quoted_names(text)
    is_ability_gain = False
    if "を得る" in text and "能力" in text and quoted_text:
        is_ability_gain = True
    elif "を得る" in text and quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["abilities"]:
            is_ability_gain = True
        elif any(
            kw in text
            for kw in ("常時", "登場", "起動", "ライブ成功時", "ライブ開始時", "ライブ中")
        ):
            is_ability_gain = True
    if not is_ability_gain:
        return False
    action["action"] = "gain_ability"
    if "これによ" in text:
        action["anaphora"] = "cost_waited"
    if quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["abilities"]:
            trigger_match = re.search(r"\{\{[^|]+\|([^}]+)\}\}", categorized["abilities"][0])
            if trigger_match:
                action["ability_gain_trigger"] = trigger_match.group(1)
            action["ability_gain"] = _strip_icon_annotations(categorized["abilities"][0])
        elif categorized["characters"]:
            if len(categorized["characters"]) == 1:
                action["quoted_text"] = {"text": categorized["characters"][0], "quoted_type": "character"}
    # Fill defaults from the OUTER clause only. The quoted text is the ability being
    # GAINED, not this action's own target, so running _fill_defaults over the full
    # string leaks the inner clause's vocabulary onto the outer gain_ability node:
    # 「…{{center}}ライブ終了時まで、「{{jyouji}}自分のステージにいる『μ's』のメンバーは、
    # {{icon_blade}}を得る。」を得る」 (PL!-pb2-005) gave the OUTER node
    # source=stage / card_type=member_card / group_names=[μ's], and the engine reads
    # exactly that combination as "grant to chosen stage members" — so it prompted
    # for targets instead of granting the ability to the card that gained it. The
    # inner text is where those fields belong, and `gained_effect` carries them.
    outer_text = text
    for quoted in quoted_text:
        outer_text = outer_text.replace(quoted, "")
    _fill_defaults(action, outer_text)
    # 「自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを
    # 持つメンバーは…を得る」 (PL!N-bp8-031-L Eutopia). The recipients are NOT
    # "all members": `all: true` here means "each member that satisfies the
    # superlative", i.e. the UNIQUE member with strictly more hearts than every
    # OTHER member on both stages. The superlative itself was being dropped
    # entirely, so the engine bound the gain to the activating live card.
    # `picker` is the effect's existing "how targets are picked" field; the
    # gain_ability executor reads `most_hearts` as a selector over both stages.
    if "ほかのすべてのメンバーより多くのハートを持つ" in outer_text:
        action["picker"] = "most_hearts"
    # The node's own `text` is the outer clause, and stays that way: later
    # normalisation passes read it to derive the node's target/filter fields, and
    # with the quoted ability still in place they pick up the INNER clause's
    # vocabulary. For PL!-pb2-005 that meant `source: stage` + `card_type:
    # member_card` on the outer gain_ability, which the engine reads as "prompt to
    # pick stage members to gain this" (ability_ops.rs `stage_member_targeting`)
    # instead of granting the ability to the card that gained it.
    #
    # Cut at the opening bracket rather than stripping the quoted text out, so the
    # 「…」 delimiters and the trailing 「…を得る」 go with it. Nothing is lost: the
    # quoted text is preserved verbatim in `ability_gain` and structured in
    # `gained_effect`.
    quoted_ability = (categorized["abilities"] or [None])[0]
    if quoted_ability:
        cut = text.find(quoted_ability)
        if cut > 0:
            bracket = text.rfind("「", 0, cut)
            head = text[: bracket if bracket > 0 else cut]
            if head.strip():
                action["text"] = head
    return True


def _check_heart_blade_split_from_text(text, action):
    """Check for heart+blade concurrent grant → sequential. Returns result dict or None."""
    all_heart_count = text.count(ALL_HEART_ICON)
    if (
        BLADE_ICON not in text
        or ("{{heart" not in text and all_heart_count == 0)
        or "得る" not in text
        or "N人が" in text
        or _blade_icon_is_target_filter(text)
    ):
        return None
    blade_count = text.count(BLADE_ICON)
    heart_colors = _heart_ids_gained(text)
    actions = []
    if blade_count:
        actions.append({"action": "gain_resource", "resource": "blade", "count": blade_count})
    if all_heart_count:
        actions.append(
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_type": "all",
                "count": all_heart_count,
            }
        )
    if heart_colors:
        actions.append(
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_colors": heart_colors,
                "count": len(heart_colors),
            }
        )
    if not actions:
        return None
    tc_match = re.search(r"(\d+)人", text)
    target_count = as_int(tc_match.group(1)) if tc_match else None
    is_same_name = "と同じ名前" in text or ("同じ名前" in text and "持つ" in text)
    card_type = _infer_card_type(text, action)
    for sub in actions:
        if target_count is not None:
            sub["target_count"] = target_count
        if is_same_name:
            sub["same_name"] = True
        if card_type:
            sub["card_type"] = card_type
        _fill_defaults(sub, text)
    result = make_sequential({"text": text}, actions)
    _fill_defaults(result, text)
    return result


# ======================================================================
# ACTION PARSER
# ======================================================================

# Effect constraints (最小/最大/N未満にはならない/N以上にはならない) for
# parse_action. Keyed by the phrase that selects the rule; the pattern pulls
# out the bound. First match wins, so a more specific phrase listed earlier
# wins over a later one.
ACTION_CONSTRAINT_PATTERNS = (
    ("最小", "min", r"最小(\d+)"),
    ("最大", "max", r"最大(\d+)"),
    ("未満にはならない", "min", r"(\d+)未満にはならない"),
    ("以上にはならない", "max", r"(\d+)以上にはならない"),
)


def _split_period_before_per_unit(text):
    """「…。〜につき…」 — two sentences, so two actions.

    A period before the first 「につき」 means the per-unit clause belongs to a
    LATER sentence, so the two are split rather than parsed as one clause.

    When the first action counts from the discard (a baton touch replaced the
    member and put it in the waitroom) and a later action has a per-unit type
    that came from generic keyword matching ("メンバー" → "member"), the later
    one inherits the discard type: both sentences describe the same cards.
    Returns None when the text is a single clause.
    """
    first_period = text.find("。")
    first_perunit = text.find(PER_UNIT_MARKER)
    if not (0 <= first_period < first_perunit):
        return None
    parts = [part.strip().rstrip("。") for part in text.split("。") if part.strip()]
    actions = [parse_action(part) for part in parts]
    if actions and actions[0].get("per_unit_type") == "discard":
        for sub in actions[1:]:
            if sub.get("per_unit") and sub.get("per_unit_type") in ("member", "枚"):
                sub["per_unit_type"] = "discard"
    return make_sequential({"text": text}, actions)


def _condition_clause_prefixes(condition) -> list:
    """The text of every *gating* condition clause, in tree order.

    A condition carrying `trigger_event` is the ability's own trigger rather
    than a gate. Its clause is part of the printed sentence the effect rules
    read, and dropping it cost bp7-022 its `state_change` trigger — the rule
    `_try_discard_hand_reactivate_optional` needs the trigger text to recognise
    its own shape.
    """
    prefixes = []

    def collect(c):
        if not isinstance(c, dict):
            return
        if c.get("trigger_event"):
            return
        t = c.get("text")
        if isinstance(t, str) and t:
            prefixes.append(t)
        for sub in c.get("conditions", []) or []:
            collect(sub)

    collect(condition)
    return prefixes


def _own_clause_text(node):
    """`node["text"]` with a leading gating-condition clause removed.

    An effect node's "text" is its whole printed clause, condition prefix
    included, and the text-driven rules inside `_normalize_parsed_effect` rely
    on that: trimming it to stop an enrichment pass from reading the condition
    silently cost ~280 abilities their `distinct`, `baton_touch_trigger`,
    `exclude_self` and `group_reference` fields.

    Only the enrichment passes need the narrower view. PL!-pb2-042-L PSYCHIC
    FIRE is the case in point — its effect is 「相手のステージにいる…ハートが4つ
    以下のメンバー1人をウェイトにする」 and states no position and no names, but
    the condition prefix names the センターエリア and 「矢澤にこ」と「西木野真姫」と
    「絢瀬絵里」, so reading the full text pinned all of that onto the action.
    Reading only the node's own clause is the fix, and it changes nothing else.
    """
    text = node.get("text")
    if not isinstance(text, str) or not text:
        return text
    for prefix in _condition_clause_prefixes(node.get("condition")):
        if text.startswith(prefix):
            return text[len(prefix):].lstrip("、。 、")
    return text


# An effect whose own clause names its subject with a pronoun is talking about the
# very set the condition just described, area included, so it keeps the
# condition's positional context.
#
#   「自分のステージの左サイドエリアにいる『Liella!』のメンバーがheart02を3つ以上
#     持つ場合、**そのメンバーは**、ライブ終了時まで、ブレードを得る」
#     (PL!SP-bp4-024-L) — the blade goes to those left-side members and no others,
#     so the effect must carry `position: left_side` even though its own clause
#     names no area.
#
# This is the opposite of PL!-pb2-042-L, where the effect names a fresh subject
# (「相手のステージにいる…メンバー1人をウェイトにする」) and must NOT inherit. So the
# test is not "did the condition mention an area" but "whose members is this
# clause about".
_ANAPHORIC_SUBJECT_MARKERS = ("その", "それら", " thereof")


def _is_anaphoric_clause(text) -> bool:
    """Does this clause's subject refer back to the condition's set?"""
    if not isinstance(text, str) or not text:
        return False
    return any(marker in text for marker in _ANAPHORIC_SUBJECT_MARKERS)


def parse_action(text: str, *, stated_move: bool = True) -> Dict[str, Any]:
    """Parse an action text."""
    # Deferred circular import (P3): parser_rules imports helpers from this
    # module at its top, so _ACTION_RULES can only be imported after this
    # module is fully loaded — i.e. at call time, not at module top/bottom.
    from parser_rules import _ACTION_RULES
    # (The "カードを1枚引いてもよい" optional-draw phrase is handled by the
    # _ACTION_RULES registry dispatch below; no dedicated early-return needed.)

    # Strip parenthetical notes first (before any other processing)
    text = strip_parenthetical(text)

    # A period before the first 「につき」 means the per-unit reference belongs to
    # a later sentence: split into a sequential so the earlier sentence (e.g. a
    # draw effect) is not consumed by the per-unit match.
    if "。" in text and PER_UNIT_MARKER in text:
        sequential = _split_period_before_per_unit(text)
        if sequential:
            return sequential

    per_unit_info = None
    if PER_UNIT_MARKER in text:
        per_unit_info, text = _extract_per_unit_info_from_text(text)

    # Strip duration prefixes
    text, dur_code = _strip_duration_prefix(text)
    action: Dict[str, Any] = {"text": text}
    if dur_code:
        action["duration"] = dur_code
    # Also check for duration keywords embedded in text (as opposed to
    # stripped as a prefix by _strip_duration_prefix above). Same vocabulary:
    # DURATION_PREFIX_MAP is the one place a duration phrase is spelled.
    if "duration" not in action:
        for _dur_phrase, _dur_code in DURATION_PREFIX_MAP.items():
            if _dur_phrase in text:
                action["duration"] = _dur_code
                break

    # Shared extraction context owns one scan for the common action fields.
    field_context = extract_field_context(
        text,
        source=extract_source,
        destination=extract_destination,
        target=extract_target,
        card_type=extract_card_type,
        count=extract_count,
    )
    count = field_context.count
    target = field_context.target
    card_type = field_context.card_type
    state_change = extract_state_change(text)

    if per_unit_info is not None:
        action.update(per_unit_info)

    # Extract effect constraints (最小/最大/N未満にはならない/N以上にはならない)
    constraint_text = normalize_fullwidth_digits(text)
    for keyword, constraint_type, pattern in ACTION_CONSTRAINT_PATTERNS:
        if keyword in constraint_text:
            constraint_match = re.search(pattern, constraint_text)
            if constraint_match:
                action["effect_constraint"] = (
                    f"{constraint_type}:{constraint_match.group(1)}"
                )
            break

    # Extract source - handle "手札を" pattern for discard
    if "手札を" in text and "控え室に置く" in text:
        action["source"] = "hand"
    # Handle source description patterns: "この[X]で控え室に置かれた[Y]"
    # Extract the description of which cards from the source are being targeted
    source_desc_match = re.search(r"この([^で]+)で控え室に置かれた", text)
    if source_desc_match:
        action["source"] = "discard"
    # Check for under_member source (e.g., "下に置かれているエネルギーカード")
    if "下に置かれているエネルギーカード" in text:
        action["source"] = "under_member"
        action["card_type"] = "energy_card"

    source = field_context.source
    if source:
        action["source"] = source
        # Special case: if source is deck_top and no count was extracted, default to 1
        if source == "deck_top" and "count" not in action:
            action["count"] = 1
        # Special case: if source is revealed_remaining, use dynamic_count
        elif source == "revealed_remaining" and "count" not in action:
            action["dynamic_count"] = {
                "type": "revealed_cards",
                "reference": "previous_reveal",
            }
        # Special case: if source is revealed_cards and no count was extracted, use dynamic_count
        elif source == "revealed_cards" and "count" not in action:
            action["dynamic_count"] = {
                "type": "revealed_cards",
                "reference": "previous_reveal",
            }
        # Special case: if source is revealed_card(s) and no count was extracted, set to 1
        elif source in ("revealed_card", "revealed_cards") and "count" not in action:
            action["count"] = 1

    # 「このメンバーの下に置かれているすべての…を…に置く」 (PL!S-pb2-001-PP
    # ab#1): the source is the activating member's own under-cards.
    # extract_source has no phrase for the non-energy form (the check at
    # the top of this block is energy-only), so the leg parsed
    # source-less and the engine resolved nothing.
    if "メンバーの下に置かれているすべての" in text:
        action["source"] = "under_member"

    destination = field_context.destination
    if destination:
        action["destination"] = destination
    # Check for "好きな順番で" (in any order) placement
    if "好きな順番で" in text:
        action["placement_order"] = "any_order"
    # Extract deck position (Q226: 一番上から4枚目)
    deck_position = extract_deck_position_for_action(text)
    if deck_position:
        action.update(deck_position)
        # "デッキの上からN番目に置く" — inserting at position N of the deck top.
        # The engine reads effect.position for the DeckTop insert index.
        if "destination" not in action and re.search(r"(デッキ|山札)の上から\d+[枚番]目", text):
            action["destination"] = "deck_top"

    # Extract cost limit specifically for move_cards actions
    cost_range = extract_cost_range(text)
    if cost_range:
        action["cost_limit_min"] = cost_range["min"]
        action["cost_limit_max"] = cost_range["max"]
    else:
        cost_limit = extract_cost_limit(text)
        if cost_limit:
            # 合計 = total/sum → use cost_total instead of cost_limit
            is_total = "合計" in text
            op = "cost_total_operator" if is_total else "cost_limit_operator"
            key = "cost_total" if is_total else "cost_limit"
            action[key] = cost_limit
            # Extract operator: 以下(<=), 以上(>=), exact(=), 未満(<), 超(>)
            action[op] = extract_operator(text) or "="

    # Check for card name matching constraints (Q236/Q237 - 日野下花帆 pattern)
    # Pattern: "これにより公開したカードのカード名がすべて含まれる"
    if "カード名がすべて含まれる" in text or "カード名が含まれる" in text:
        action["name_constraint"] = "contains_all"
        action["name_constraint_source"] = "revealed_card"

    # Check for distinct card name constraints (Q118). Deliberately still the
    # explicit form: broadening this to bare `名前の異なる` changed the effect path for
    # existing cards (`PL!SP-bp2-005-P＋` Mia, the Q118 pair) whose text uses the
    # shorter phrase with different intent. The cost/select form is handled separately
    # in _post_fix_cost_and_select, which is where PL!-pb2-018-P＋ actually needs it.
    if "カード名の異なる" in text:
        action["distinct"] = "card_name"

    if state_change:
        action["state_change"] = state_change
        # When putting a member into wait, check if the text requires the member
        # to currently be in active state (アクティブ状態のメンバーをウェイトにする).
        # Emit state: "active" so the engine only targets currently-active members.
        # Without this, already-waited members become candidates and the effect
        # can softlock when the opponent has no active members to choose.
        if state_change == "wait" and "アクティブ状態" in text:
            action["state"] = "active"

    # Apply the common fields at their original insertion points. These
    # policies intentionally overwrite rule fields to preserve parse ordering.
    if not count and "これにより引いた枚数と同じ枚数を" in text:
        action["dynamic_count"] = {"type": "drawn_cards", "reference": "previous_draw"}
    else:
        dynamic_count = extract_dynamic_count(text) if not count else None
        if dynamic_count:
            action["dynamic_count"] = dynamic_count
            if (
                action.get("action") == "place_energy_under_member"
                and "energy_count" in action
            ):
                del action["energy_count"]
    field_context.apply(action, ACTION_CARD_FIELDS_POLICY)

    # Extract position restrictions (e.g., "センター", "センターエリア")
    # Also detect cross-position patterns (e.g. "右サイドエリアと左サイドエリア")
    field_context.apply(action, ACTION_POSITION_POLICY)

    # Extract exclude_self for actions (e.g., "このメンバー以外の" or "「character name」以外")
    # Only for filtering actions, NOT for gain_resource/select (self-buffs)
    if detect_exclude_self(text) and action.get("action") not in ("gain_resource", "select", "heart_selection"):
        action["exclude_self"] = True
    # Also check for specific character name exclusions like "「鬼塚冬毬」以外"
    if re.search(r"「.+」以外", text):
        action["exclude_self"] = True
        # NOTE: the quoted names themselves are NOT captured here — a previous
        # revision computed categorize_quoted_text(...) and dropped the result.
        # If an effect ever needs structured exclusion lists, capture them here.

    # Extract group names from 『』 brackets
    group_names = extract_all_groups(text)
    if group_names:
        action["group_names"] = group_names
        # Re-apply exclude_group_names if already set (line 2143 may have set it
        # but group_names extraction above may re-add the excluded groups)
        exc_gns = action.get("exclude_group_names")
        if exc_gns:
            action["group_names"] = [
                g for g in action["group_names"] if g not in exc_gns
            ]

    # Check for ability gain pattern - early return
    if _check_ability_gain_from_text(text, action):
        return action
    # Extract quoted text from 「」 for other contexts
    quoted_text = extract_all_quoted_names(text)
    if quoted_text:
        categorized = categorize_quoted_text(quoted_text)
        if categorized["characters"]:
            # Set characters list for filtering (used by engine for targeting)
            action["characters"] = categorized["characters"]
            # Also set quoted_text for single character (Rust expects QuotedText struct)
            if len(categorized["characters"]) == 1:
                action["quoted_text"] = {
                    "text": categorized["characters"][0],
                    "quoted_type": "character",
                }

    # Extract target count (e.g., "1人は" → target_count=1)
    tc_match = re.search(r"(\d+)(人|枚)は", text)
    if tc_match:
        action["target_count"] = as_int(tc_match.group(1))

    # Extract deck position
    position = extract_deck_position_constraint(text)
    if position:
        if isinstance(position, dict):
            action.update(position)
        else:
            # Output as PositionInfo struct format
            action["position"] = {"position": position}

    # Extract optional flag
    if extract_optional(text):
        action["optional"] = True

    # Check for multiple targets pattern (ずつ or それぞれ)
    if "ずつ" in text or "それぞれ" in text:
        action["multiple_targets"] = True

    # Extract max flag
    if extract_max(text):
        action["max"] = True

    # Heart+blade concurrent grant → sequential
    hb_result = _check_heart_blade_split_from_text(text, action)
    if hb_result:
        return hb_result

    # DISPATCH TABLE
    action["action"] = "custom"
    for entry in _ACTION_RULES:
        if entry.matches(text, action):
            entry.apply(text, action)
            break

    # 「（トリガー）能力を持たない」 on selection actions filters WHAT may be
    # selected. Derived at parse time rather than as a post-parse backfill
    # (dissolved FIX 7b, formerly in the finalization pipeline).
    if (
        "ability_filter" not in action
        and action.get("action") in ("select", "select_cards")
        and ("能力を持たない" in text or "能力も持たない" in text)
    ):
        _apply_ability_filter(action, text)

    # Rule 11.10.1: a position change MUST move to a different area — exclude
    # the member's current position for single-target moves (not "メンバー1人を"
    # player selection or "それぞれ" formation change). Derived at parse time
    # rather than as a post-parse backfill (dissolved FIX 15).
    if (
        action.get("action") == "position_change"
        and "source_position" not in action
        and not action.get("exclude_self")
        and "それぞれ" not in text
        and not _is_whole_stage_formation_change(text)
        and not ("メンバー" in text and ("1人" in text or "N人" in text))
    ):
        action["exclude_self"] = True

    _fill_defaults(action, text, _cached_source=source, _cached_dest=destination)

    # 「自分の控え室にあるライブカードを3枚まで選び、自分のデッキの上に好きな順番で
    # 置く」 — the action rules are first-match-wins, and `action_035_move_cards` is
    # disqualified by 「選び」, so `action_046_select` wins and the 置く clause would be
    # dropped (no destination, cards never leave the waitroom). Split into the select
    # plus the move the text states — the same shape `_select_move_step` already
    # builds for the conditional form.
    #
    # `stated_move=False` from `_try_conditional_sequential`: that path splits the
    # text itself and inserts ITS OWN move step, so wrapping here would nest the pair
    # inside a second sequential (百生吟子 PL!HS-PR-035-PR, 黒澤ダイヤ
    # PL!S-bp6-004-P).
    if stated_move:
        move_step = _select_move_step(action, text)
        if move_step:
            return make_sequential({"text": text}, [action, move_step])
    return action


# ======================================================================
# CONDITION MATCHING HANDLERS & HELPERS
# ======================================================================


# ====================================================================
# COMPONENT PARSING: CONDITION HANDLER CASCADE
# ====================================================================
# The condition parser (parse_condition) dispatches through the
# CONDITION_PATTERNS registry in priority order. Each handler tries to
# match a specific Japanese pattern (e.g. "N枚以上" → card_count_condition,
# "エリアを移動" → movement_condition). The first match wins. If no handler
# matches, generic field extraction runs and _infer_condition_type assigns
# the most likely type.
#
# Priority ordering is CRITICAL — more specific patterns must come first
# to prevent generic matchers from catching them incorrectly.
# ====================================================================


#
# Priority order is CRITICAL — each handler checks a text pattern and returns
# the parsed condition dict if it matches. The first match wins. Handlers are
# ordered from most specific (narrow text patterns) to most generic.
#
# Some patterns MUST precede others to prevent false matches:
#   - Compound (かつ/あり、) must come before count patterns like "1枚以上ある"
#     which would match part of a compound text and miss the full structure.
#   - Distinct names (名前が異なる) must come before count conditions since
#     both can appear in the same text ("名前が異なるメンバーが3人以上いる").
#   - Temporal count conditions ("このターン、～3回登場した") must precede
#     plain appearance conditions (登場) to extract time+count info.
#   - OR (か、) must precede movement conditions since "か、" also contains "移動".
#   - Position change must precede position keywords (センター etc) since it's
#     a more specific pattern about the change action, not position queries.
#
# Each _try_* function takes (text) and returns a complete condition dict or None.


def _try_this_turn_opponent_live_success(text):
    """「このターン、相手もライブを成功している場合」 — compound of this_turn + opponent success.
    Also handles bare 「相手もライブを成功している場合」 (without このターン、)."""
    if "相手もライブを成功している場合" in text:
        has_this_turn = "このターン" in text
        if has_this_turn:
            return {
                "type": "compound",
                "operator": "and",
                "conditions": [
                    {
                        "type": "temporal_condition",
                        "temporal": "this_turn",
                        "text": "このターン",
                        "trigger_event": {"type": "temporal", "temporal": "this_turn"},
                    },
                    {
                        "type": "opponent_live_success",
                        "text": "相手もライブを成功している場合",
                        "trigger_event": {"type": "opponent_live_success"},
                    },
                ],
                "text": text,
            }
        else:
            return {
                "type": "opponent_live_success",
                "text": text,
                "trigger_event": {"type": "opponent_live_success"},
            }
    return None


def _try_complex(text):
    return parse_complex_condition(text)


def _try_character_each(text):
    """「A」と「B」と「C」の...メンバーカードをそれぞれ1枚ずつ...控え室に置いた場合
    — "one of EACH named character placed into the discard". Emits a compound
    AND of one per-character location_condition so the engine requires ≥1 of
    every name, not merely 1 card matching any name.
    """
    if "それぞれ" not in text or "1枚ずつ" not in text:
        return None
    # Names joined by と/、 before のメンバーカード / のカード
    name_part = re.search(
        r"((?:「[^」]+」[と、]? ?)+)(?:」?の)?(?:メンバーカード|カード)", text
    )
    if not name_part:
        return None
    names = _quoted_names(name_part.group(1))
    if len(names) < 2:
        return None
    # Only for placement-to-zone conditions (手札から...控え室/下に置いた)
    if "控え室" not in text and "の下に置" not in text:
        return None
    # Location the cards were placed into (default discard / waitroom)
    location = "discard"
    if "デッキ" in text:
        location = "deck"
    subs = []
    for name in names:
        sub = {
            "type": "location_condition",
            "characters": [name],
            "location": location,
            "count": 1,
            "operator": ">=",
            "target": "self",
            # Short text WITHOUT "手札から" so the engine treats this as a
            # state-based discard check, not an event-based recent-move check.
            "text": "「{}」のメンバーカードが控え室にある".format(name),
        }
        subs.append(sub)
    result = {"type": "compound", "operator": "and", "conditions": subs, "text": text}
    if "控え室" in text:
        result["location"] = "discard"
    return result


def _try_compound(text):
    COMPOUND_OPERATOR_ALT = "あり、"
    if COMPOUND_OPERATOR not in text and COMPOUND_OPERATOR_ALT not in text:
        return None
    op = COMPOUND_OPERATOR if COMPOUND_OPERATOR in text else COMPOUND_OPERATOR_ALT
    parts = [p.strip() for p in text.split(op) if p.strip()]
    if len(parts) < 2:
        return None
    parsed = [parse_condition(p) for p in parts]
    if len(parsed) < 2:
        return None
    result = {"type": "compound", "operator": "and", "conditions": parsed, "text": text}
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    # Post-parse enrichment: convert bare comparison_condition to card_count_condition
    # when sub-condition text contains a people counter ('人')
    for sub in parsed:
        if sub.get("type") == "comparison_condition" and sub.get("count"):
            sub_text = sub.get("text", "")
            if "人" in sub_text:
                sub["type"] = "card_count_condition"
                sub["unit"] = "人"
                sub["card_type"] = "member_card"
    # Propagate distinct flag from sub-conditions to parent
    for sub in parsed:
        if sub.get("distinct"):
            result["distinct"] = sub.get("distinct")
            break
    # Also check compound text directly for distinct keywords
    if "コストがそれぞれ異なる" in text:
        result["distinct"] = "cost"
    elif any(kw in text for kw in ["名前が異なる", "名前の異なる", "カード名が異なる"]):
        result["distinct"] = "card_name"
    elif "グループ名が異なる" in text:
        result["distinct"] = "group_name"
    # Propagate location from first sub-condition to subsequent ones that
    # reference "その中に" (among those) — e.g. "ライブ中のカードが3枚以上あり、
    # その中に『虹ヶ咲』のライブカードを1枚以上含む" → both sub-conditions
    # should use live_card_zone.
    first_loc = None
    for sub in parsed:
        if not first_loc:
            first_loc = sub.get("location")
        elif (
            first_loc
            and not sub.get("location")
            and "その中に" in (sub.get("text") or "")
        ):
            sub["location"] = first_loc
    return result


def _try_dual_distinct(text):
    """Detect dual-distinct condition 'AとBが両方ともそれぞれ異なる' with count.

    e.g., "名前とコストが両方ともそれぞれ異なるメンバーが3人以上いる場合"
    Creates a compound (AND) condition with two card_count_condition sub-conditions,
    one for each attribute with the appropriate distinct flag.
    """
    ATTR_PAIRS = [
        ("名前", "コスト"),
        ("コスト", "名前"),
        ("名前", "グループ名"),
        ("グループ名", "名前"),
    ]
    ATTR_MAP = {
        "名前": "card_name",
        "コスト": "cost",
        "グループ名": "group_name",
        "ユニット名": "group_name",
    }
    for attr1, attr2 in ATTR_PAIRS:
        if f"{attr1}と{attr2}が両方ともそれぞれ異なる" not in text:
            continue
        cm = re.search(r"(\d+)人以上", text)
        if not cm:
            continue
        count = as_int(cm.group(1))
        dist1 = ATTR_MAP.get(attr1)
        dist2 = ATTR_MAP.get(attr2)
        if not dist1 or not dist2:
            continue

        def mk_sub(d):
            return {
                "type": "card_count_condition",
                "count": count,
                "operator": ">=",
                "unit": "人",
                "card_type": "member_card",
                "location": "stage",
                "target": "self",
                "distinct": d,
                "text": text,
            }

        result = {
            "type": "compound",
            "operator": "and",
            "conditions": [mk_sub(dist1), mk_sub(dist2)],
            "text": text,
        }
        tgt = extract_target(text)
        if tgt:
            result["target"] = tgt
        loc = extract_location(text)
        if loc:
            result["location"] = loc
        return result
    return None


def _try_distinct(text):
    if (
        "名前が異なる" not in text
        and "名前の異なる" not in text
        and "ユニット名がそれぞれ異なる" not in text
        and "グループ名がそれぞれ異なる" not in text
    ):
        return None
    locs = extract_locations(text)
    dist_val = "card_name"
    if "ユニット名" in text or "グループ名" in text:
        dist_val = "group_name"
    result = {
        "type": "location_condition",
        "target": "self",
        "distinct": dist_val,
        "text": text,
    }
    # 「メンバーがN人(以上)いる」 restricts the counted cards to members;
    # without this a group live card (e.g. Hasunosora live in the waitroom,
    # PL!HS-pb1-026-L) satisfies 「蓮ノ空のメンバー」 via its series name.
    if "メンバー" in text:
        result["card_type"] = "member_card"
    if locs:
        result["locations"] = locs
    else:
        result["location"] = "stage"
    # Override to revealed_cards for yell/reveal context
    if "エールにより公開された" in text or "これにより公開された" in text:
        result["location"] = "revealed_cards"
    if "エリアすべて" in text:
        result["all_areas"] = True
    m = re.search(r"(\d+)(人|枚|つ)以上(?:いる|ある)", text)
    if not m:
        m = re.search(r"(\d+)(人|枚|つ)以上", text)
    if not m:
        m = re.search(r"(\d+)人以上", text)
    if not m:
        # "名前の異なる『X』のメンバーが2人いる場合" — no 以上, exact people count.
        m = re.search(r"(\d+)人(?:いる|ある)", text)
    if m:
        result["count"] = as_int(m.group(1))
        result["operator"] = ">="
        result["unit"] = m.group(2) if len(m.groups()) >= 2 and m.group(2) else "人"
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    # Extract 「』-bracketed character names from のうち patterns
    cm = re.search(r"((?:「[^」]+」[とか、]? ?)+)(?:」?がいる|」?のうち)", text)
    if cm:
        names = _quoted_names(cm.group(1))
        if names:
            result["characters"] = names
    return result


def _blade_count_match(text):
    clean = re.sub(r"\{\{.*?\|([^}]+)\}\}", r"\1", text)
    for pattern, operator in (
        (r"ブレードが(\d+)つ以上", ">="),
        (r"ブレードの数が(\d+)以上", ">="),
        (r"ブレードが(\d+)より多い", ">"),
        (r"ブレードが(\d+)つ", ">="),
        (r"ブレードの数が(\d+)つ以上", ">="),
    ):
        match = re.search(pattern, clean)
        if match:
            return match, operator
    return None, None


def _set_blade_count_condition(text, result):
    match, operator = _blade_count_match(text)
    if match:
        result.update(
            {
                "type": "card_blade_condition",
                "count": as_int(match.group(1)),
                "operator": operator,
                "source": "selected_cards",
            }
        )


def _matches_blade_count_condition(text):
    match, _operator = _blade_count_match(text)
    return match is not None


_try_blade_count = ConditionPattern(
    condition=_matches_blade_count_condition,
    setter=_set_blade_count_condition,
)


def _infer_heart_source(cond, text):
    """Set heart_source on a card_count_condition based on text mentioning
    ブレードハート in a heart-color-checking context (not 持たない/がない).
    """
    if cond.get("heart_colors") and "ブレードハート" in text:
        if "持たない" not in text and "がない" not in text:
            cond["heart_source"] = "blade"


def _infer_baton_touch(obj, text):
    """Detect バトンタッチして登場した in condition or action text and
    set baton_touch_trigger and optionally min_baton_touch_count.
    Does NOT set baton_touch_source — that field is only set by the
    existing _try_baton_touch handler which correctly distinguishes
    「X」から (character name source) vs 『X』から (group name).
    Returns True if baton_touch_trigger was added.
    """
    if "バトンタッチして登場" not in text:
        return False
    if not isinstance(obj, dict):
        return False
    # Skip compound action types — baton_touch belongs on leaf nodes only
    if obj.get("action") in ("choice", "sequential", "compound"):
        return False
    obj["baton_touch_trigger"] = True
    # Only set min_baton_touch_count on condition nodes (where count = threshold),
    # not on action nodes (where count = how many to select/target).
    if obj.get("type") in ("card_count_condition", "movement_condition", "appearance"):
        count = obj.get("count")
        if count and count > 0:
            obj["min_baton_touch_count"] = count
    return True


def _enrich_card_count_condition(result, text):
    """Post-match enrichment for card_count_condition: extracts all filter fields
    from the raw text (exclude_self, negation, character names, cost limits,
    heart colors, location, target, etc.).
    """
    # Heart colors leaked from effect text into condition are incorrect.
    # The condition text "恰好で2人" has no heart icons; heart05 belongs only
    # in the effect's gain_resource. If condition text has no {{heart_ icons
    # but heart_colors is set, strip it — this is effect metadata, not a filter.
    hc = result.get("heart_colors")
    if hc and "{{heart_" not in text:
        del result["heart_colors"]
    # Unit → card_type inference
    u = result.get("unit", "")
    if u == "人":
        result["card_type"] = "member_card"
    # Extract exclude_self for "このメンバー以外" pattern
    if detect_exclude_self(text):
        result["exclude_self"] = True
        result["card_type"] = "member_card"
    # Detect negation
    if "ない" in text or "いない" in text or re.search(r"がなく", text):
        result["negation"] = True
    # Detect distinct card name constraint
    if "カード名の異なる" in text or "カード名が異なる" in text:
        result["distinct"] = "card_name"
    # Extract character names
    char_m = re.search(r"「([^」]+)」の(?:メンバーカード|ライブカード)", text)
    if char_m:
        result["characters"] = [char_m.group(1)]
    elif "characters" not in result:
        bracketed = _quoted_names(text)
        if bracketed:
            result["characters"] = bracketed
    # Same name constraint
    if "同じ名前" in text:
        result["same_name"] = True
    # Distinct cost constraint
    if "コストがそれぞれ異なる" in text:
        result["distinct"] = "cost"
    # Surplus heart → comparison_condition
    if "余剰ハート" in text:
        result["type"] = "comparison_condition"
        result["resource_type"] = "surplus_heart"
        if "相手" in text:
            result["target"] = "opponent"
        if "失っている" in text and "これにより" in text:
            result["delta"] = True
    # ALL blade property
    if "ALLブレード" in text or "{{icon_b_all.png" in text:
        result["card_property"] = "has_all_blade"
    # Revealed cards context
    if "エールにより" in text and "公開" in text:
        result["location"] = "revealed_cards"
    elif "これにより公開" in text:
        result["location"] = "revealed_cards"
    # Generic card_type/location/target (don't re-add if or_card_types is already set)
    ct = extract_card_type(text)
    if ct and "or_card_types" not in result:
        zone_keywords = ["置き場", "ゾーン"]
        if not any(kw in text for kw in zone_keywords):
            result["card_type"] = ct
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    # Comparison targets: a literal phrase first, else a 「<noun>より」 phrasing.
    cmp_target = _contiguous_comparison_target(text) or _noun_comparison_target(text)
    if cmp_target:
        result["comparison_target"] = cmp_target
    # Fix: when target=both AND comparison_target is set, the comparison_target
    # already handles the opponent side, so target should be self
    if result.get("target") == "both" and result.get("comparison_target"):
        result["target"] = "self"
    # Live card zone
    if "ライブ中の" in text and not result.get("location"):
        result["location"] = "live_card_zone"
    # Under member takes priority when both "下" and "エネルギー" appear
    if "メンバーの下" in text or "このメンバーの下" in text:
        if not result.get("location") and not result.get("resource_type"):
            result["location"] = "under_member"
    # 「このメンバーの下に置かれているカードがN枚以下」 is scoped to the
    # ACTIVATING card. Make that explicit so a compound sibling clause scoped to
    # the opponent (e.g. the trigger of PL!-pb2-011-P＋ 絢瀬絵里 ab#1: 相手の
    # ステージにいるメンバーが…ウェイト状態になるたび) cannot bleed
    # `target: opponent` onto it via _propagate_compound_branch_context and read
    # the count off the wrong stage.
    if (
        result.get("location") == "under_member"
        and not result.get("target")
        and "この" in text
    ):
        result["target"] = "self"
    # Energy zone
    if (
        "エネルギー" in text
        and not result.get("location")
        and not result.get("resource_type")
    ):
        result["location"] = "energy_zone"
    # Either target
    either_result = _try_either_target(text)
    if either_result:
        if "target" in either_result:
            result["target"] = either_result["target"]
        if "location" in either_result:
            result["location"] = either_result["location"]
    # Group names
    gns = extract_all_groups(text)
    if gns and "を含む" not in text:
        result["group_names"] = gns
    # Cost limit
    cl_op = extract_cost_limit_with_operator(text)
    if cl_op:
        result["cost_limit"] = cl_op[0]
        result["cost_limit_operator"] = cl_op[1]
    # Heart colors
    colors = _heart_ids(text)
    if colors:
        if not result.get("check_self"):
            result["heart_colors"] = colors
    elif "heart_colors" in result:
        del result["heart_colors"]
    # Heart source: blade (ブレードハート) vs base (default)
    _infer_heart_source(result, text)
    # Type enumerations that list {{icon_all}} count ALL as one of the
    # types (idx 101 Ayumu: 「…{{icon_all}}のうち、3種類以上」). _heart_ids
    # only reads heart_NN icons, so the ALL entry must be appended
    # explicitly: "b_all" for blade-sourced conditions (the BAll blade
    # type), "all" for base-sourced ones.
    if result.get("unit") == "types" and "icon_all" in text:
        hc = result.get("heart_colors") or []
        all_entry = "b_all" if result.get("heart_source") == "blade" else "all"
        if all_entry not in hc:
            result["heart_colors"] = hc + [all_entry]
    # A blade-heart ICON immediately followed by 「を持つ」 is a check on the
    # card's BLADE hearts, not on its base-heart pool. `card_matches_heart_colors`
    # reads `base_heart`, so leaving `b_heart05` in the plain `heart_colors`
    # channel would test the wrong pool — and the failure mode is a silent PASS,
    # because a card with any base heart satisfies it.
    #
    # Emitted as a blade-sourced entry instead, so the engine counts cards
    # holding that blade heart (printed, or granted: Snow halation ab#0 hands
    # b_heart08 to cost<=4 members with no blade heart).
    #
    # Narrow on purpose — only the 「…を持つ」 shape. The same icons appear in
    # `set_blade_type` lists (「…は、すべて{{blade_heart05.png|b_heart05}}になる」,
    # PL!-bp8-005-P), which are not counts and do not reach this function.
    #
    # Was hardcoded to `{{blade_heart08.png` only, so 「{{blade_heart05.png|
    # b_heart05}}を持つカードが5枚以上」 (PL!-bp8-022-L) parsed to a bare
    # `card_count_condition` with NO filter at all: it counted every revealed
    # card, printed or not, blade heart or not.
    icon = re.search(r"\{\{blade_heart0(\d)\.png\|b_heart0(\d)\}\}を持つ", text)
    if icon and icon.group(1) == icon.group(2):
        result["heart_colors"] = ["b_heart0" + icon.group(1)]
        result["heart_source"] = "blade"
    # Baton touch trigger (ターンにバトンタッチして登場した)
    _infer_baton_touch(result, text)
    # State (wait/active)
    if "ウェイト状態" in text:
        result["state"] = "wait"
    elif "アクティブ状態" in text:
        result["state"] = "active"
    # Phase restriction: 自分のメインフェイズ / 相手のメインフェイズ
    _apply_phase_restriction(text, "main", result)


def _try_hand_count_compound(result, text):
    """Detect 手札がN枚以下 (hand ≤ N cards) pattern within a card_count_condition
    and promote to a compound AND condition: [original_condition, hand_count_condition].
    Returns the compound condition, or None if no hand count pattern found.
    """
    hand_m = re.search(r"手札が(\d+)枚以下(の|の場)", text)
    if not hand_m:
        return None
    hand_count = as_int(hand_m.group(1))
    split_pos = hand_m.start()
    for marker in ["とき、", "場合、", "なら、"]:
        pos = text.rfind(marker, 0, hand_m.start())
        if pos >= 0:
            split_pos = pos + len(marker)
            break
    first_text = text[:split_pos].strip()
    second_text = text[split_pos:].rstrip("、。，").strip()
    hand_cond = {
        "type": "comparison_condition",
        "resource_type": "hand_count",
        "location": "hand",
        "count": hand_count,
        "operator": "<=",
        "text": second_text,
    }
    full_text = text
    if first_text and first_text != text:
        first_cond = parse_condition(first_text)
        if first_cond and first_cond.get("type") not in ("custom", None):
            result = first_cond
        else:
            result["text"] = first_text
            for k in (
                "card_type",
                "location",
                "target",
                "group_names",
                "card_property",
                "exclude_self",
            ):
                result.pop(k, None)
            _extract_generic_fields(result, first_text)
    return {
        "type": "compound",
        "operator": "and",
        "conditions": [result, hand_cond],
        "text": full_text,
    }


def _try_card_count(text):
    """Card count condition: N枚以上, N人以上, etc.
    Matches numeric count patterns, then enriches with filter fields.
    Also detects hand-count sub-conditions and promotes to compound.
    """
    for pat, op, unit in [
        (r"(\d+)枚以下の場合", "<=", None),
        (r"(\d+)枚以下の", "<=", None),
        (r"(\d+)枚以下", "<=", None),
        (r"(\d+)つ以上ある", ">=", None),
        (r"(\d+)枚以上ある", ">=", None),
        (r"(\d+)種類以上ある", ">=", "types"),
        (r"(\d+)種類以上の.+?色がある場合", ">=", "types"),
        (r"(\d+)枚ある", "=", None),
        (r"(\d+)枚以上", ">=", None),
        (r"(\d+)人以上", ">=", "人"),
        (r"(\d+)(人|枚|つ)以上いる", ">=", None),
    ]:
        m = re.search(pat, text)
        if m:
            result = {
                "type": "card_count_condition",
                "count": as_int(m.group(1)),
                "operator": op,
                "text": text,
            }
            if unit:
                result["unit"] = unit
            elif len(m.groups()) >= 2 and m.group(2):
                result["unit"] = m.group(2)
            # G18: "それらのメンバーカードの中に…色がある場合" — the color diversity
            # is counted among the cards just moved (preceding_moved), not the stage.
            if "それらの" in text and "色がある" in text:
                result["source"] = "preceding_moved"
            _enrich_card_count_condition(result, text)
            compound = _try_hand_count_compound(result, text)
            return compound or result
    return None


def _try_cost_override_condition(text):
    # Pattern: "相手のXにいるすべてのメンバーのそれぞれの[属性]より[属性]が[高い/低い]メンバーが自分のYにいる"
    # Semantics: exists self member such that self[attr] > every opponent[attr]
    # (universal comparison over opponent individuals, existential over self)
    m = re.search(
        r"相手の(.+?)にいる(?:すべての|全ての)?(?:メンバー|カード)のそれぞれの(.+?)より\2が(高い|大きい|低い|小さい)(?:メンバー|カード)が自分の(.+?)にいる",
        text,
    )
    if not m:
        return None
    opp_location = m.group(1)
    comp_type_raw = m.group(2)
    self_location = m.group(4)
    op_text = m.group(3)

    comp_type_map = {
        "コスト": "cost",
        "レベル": "level",
        "スコア": "score",
    }
    comparison_type = comp_type_map.get(comp_type_raw, comp_type_raw)

    operator = ">" if op_text in ("高い", "大きい") else "<"

    return {
        "type": "all_cost_comparison_condition",
        "comparison_source": "opponent",
        "comparison_target": "self",
        "comparison_type": comparison_type,
        "operator": operator,
        "location": self_location,
        "card_type": "member_card",
        "text": text,
    }


# The stage-area spellings, derived from the single source of truth rather than
# re-declared. `POSITION_KEYWORDS` also holds 正面 -> front, which is a
# different concept and must NOT match this pattern, so the subset is selected by
# canonical id instead of being a second hand-written list.
_STAGE_POSITION_IDS = ("center", "left_side", "right_side")
_STAGE_AREA_KEYWORDS: Tuple[str, ...] = tuple(
    k for k, v in POSITION_KEYWORDS.items() if v in _STAGE_POSITION_IDS
)
_HIGHEST_COST_ON_STAGE_RE = re.compile(
    "(" + "|".join(_STAGE_AREA_KEYWORDS) + r")(?:エリア)?にいる(?:メンバー|カード)が最も大きいコストを持つ"
)


def _try_highest_cost_on_stage(text):
    """Detect 'positionにいるメンバーが最も大きいコストを持つ' (member at position has the highest cost among stage members)."""
    m = _HIGHEST_COST_ON_STAGE_RE.search(text)
    if not m:
        return None
    pos_raw = m.group(1)
    # Lookup via the canonical map. The previous local `pos_map` was a 6-entry
    # duplicate of POSITION_KEYWORDS that would silently go stale if the real map
    # changed.
    position = POSITION_KEYWORDS.get(pos_raw.strip())
    if not position:
        return None
    return {
        "type": "highest_cost_on_stage_condition",
        "position": position,
        "operator": ">",
        "location": "stage",
        "target": "self",
        "card_type": "member_card",
        "text": text,
    }


def _try_both(text):
    if "それらが両方ある" not in text:
        return None
    return {"type": "both_condition", "text": text}


def _mark_activated_this_turn(result, text):
    """Tag 「このターン中に…アクティブにしていた」 as a per-turn HISTORY clause.

    Not a state filter: those members were IN WAIT and have been ACTIVATED earlier
    this turn, by one of my named cards' effects. Left to the generic path it
    degraded to `state: "wait"` on a per-unit count — "members currently in wait",
    a different set of cards — which is why PL!-pb2-010-P＋ and PL!-pb2-040-L always
    counted zero. The marker is what the engine reads
    `GameState::cards_activated_this_turn` against.
    """
    if "このターン中に" in text and "アクティブにしていた" in text:
        result["activated_this_turn"] = True
        # The members are ACTIVE now, so the `state: wait` the generic path attached
        # would make the clause unsatisfiable. Drop it.
        result.pop("state", None)
    return result


def _try_self_became_wait(text):
    """"[このメンバーが,]自分のカードの効果によってウェイト状態になったとき".

    A 自動 condition on a state CHANGE, not a count. PL!-pb2-021-N 絢瀬絵里 reads
    「このメンバーが、自分のカードの能力のコストを支払うため**か**、自分のカードの効果
    によってウェイト状態になったとき」 — the two branches of the `or_condition` are
    "paid a cost" and "became wait". Only the second is handled here; the first is
    left to the generic comparison path.

    Emitting this as a `state_condition` is what stops the `or` from being vacuous.
    """
    if "ウェイト状態になった" not in text:
        return None
    if not any(marker in text for marker in ("自分のカード", "このカード")):
        return None
    result = {
        "type": "state_condition",
        "state": "wait",
        "target": "self",
        "text": text,
    }
    # The subject is the card itself in both phrasings: 「このメンバーが…」 states it
    # outright, and 「自分のカードの効果によって…」 refers to the same card. Without
    # `self_target` the clause is read as "SOME stage member is waited", so a 自動
    # would fire for a wait it had nothing to do with.
    if "このメンバー" in text or "このカード" in text or "自分のカード" in text:
        result["self_target"] = True
    if "このメンバー" in text:
        result["card_type"] = "member_card"
    return result


def _try_temporal_this_turn(text):
    if "このターン" not in text:
        return None
    for pattern, cond_type in TEMPORAL_PATTERNS:
        if pattern in text:
            result = {
                "type": "temporal_condition",
                "temporal": "this_turn",
                "condition": {"type": cond_type},
                "text": text,
                "trigger_event": {"type": "temporal", "event_type": cond_type},
            }
            ct = extract_card_type(text)
            if ct:
                result["card_type"] = ct
            gns = extract_all_groups(text)
            if gns:
                result["group_names"] = gns
            if (
                "余剰のハートを持たずに" in text
                or "余剰ハートを持たない" in text
                or "余剰ハート" in text
            ):
                result["condition"]["no_excess_heart"] = True
            return result
    return None


def _try_phase_gate(text):
    """Simple phase gate: Xフェイズの場合/の間/に — restricts activation to a specific phase.

    Single owner: delegates to extract_phase_gate (same regex, phase map,
    turn-number/phase-target extraction, and consequence-skip for 次の/来
    references). The condition-registry path previously duplicated all of
    this with subtly different behavior."""
    gate, remaining = extract_phase_gate(text)
    if not gate:
        return None
    return gate


def _try_temporal_turn_phase(text):
    if (
        "このゲームの" not in text
        or "ターン目" not in text
        or "ライブフェイズ" not in text
    ):
        return None
    result = {
        "type": "temporal_condition",
        "phase": "live_phase",
        "text": text,
        "trigger_event": {"type": "temporal", "scope": "game", "phase": "live_phase"},
    }
    tm = re.search(r"(\d+)ターン目", text)
    if tm:
        result["turn_number"] = as_int(tm.group(1))
        result["trigger_event"]["turn_number"] = as_int(tm.group(1))
    return result


def _try_baton_touch(text):
    is_teita = (
        "とバトンタッチしていた" in text
        or "とバトンタッチしていて" in text
        or "バトンタッチしていた" in text
    )
    if not (
        "バトンタッチして登場した" in text
        or "バトンタッチして登場しており" in text
        # 「このターン…バトンタッチして登場している場合」 (PL!S-pb2-000
        # ab#2) is a LiveStart STATE check, not a debut event. The bare
        # debut form 「…からバトンタッチして登場している場合」
        # (PL!SP-bp4-004-P ab#1) keeps its appearance_condition shape —
        # the movement evaluator does not check the centre position the
        # appearance evaluator enforces, so widening to that form would
        # silently drop the position gate.
        or ("バトンタッチして登場している" in text and "このターン" in text)
        or "バトンタッチして控え室に置か" in text
        or is_teita
    ):
        return None
    is_to_stage = (
        "バトンタッチして登場した" in text
        or ("バトンタッチして登場している" in text and "このターン" in text)
    )
    te_data: Dict[str, Any] = {"type": "baton_touch", "tense": "past"}
    result = {
        "type": "movement_condition",
        "movement": "baton_touch",
        "target": "self",
        "baton_touch_trigger": True,
        "text": text,
        "trigger_event": te_data,
    }
    if is_to_stage:
        te_data["location"] = "stage"
    else:
        te_data["location"] = "discard"
    # から-form: used with "baton touch FROM" (arriving member's perspective)
    # と-form: used with "baton touch WITH" (departing member's perspective)
    sep = "と" if is_teita else "から"
    # ver.1.09 (PL!HS-bp8-004-P ab#0): 「「日野下花帆」とバトンタッチして登場した
    # 場合」 is a と-form clause that still describes a STAGE arrival, so
    # `is_teita` is false and the old `sep = から` guess made the name regex
    # miss entirely — the extra draw fired after a baton touch with ANYONE.
    # Read the particle actually printed after the quoted name instead of
    # inferring it from the clause ending.
    printed_sep = re.search(r"「([^」]+)」(から|と)バトンタッチ", text)
    if printed_sep:
        sep = printed_sep.group(2)
    m = re.search(rf"「([^」]+)」{sep}バトンタッチ", text)
    if m:
        result["characters"] = [m.group(1)]
        te_data["source_character"] = m.group(1)
    # 「名」以外の...から/とバトンタッチ — exclude this character
    m = re.search(rf"「([^」]+)」以外の.*{sep}バトンタッチ", text)
    if m:
        result["exclude_characters"] = [m.group(1)]
        te_data["exclude_characters"] = [m.group(1)]
    m = re.search(rf"『([^』」]+)』{sep}バトンタッチ", text)
    if m:
        te_data["source_group"] = m.group(1)
        # Also add to characters if not yet set
        if "characters" not in result:
            result["characters"] = [m.group(1)]
    # と-form: also try 『X』のメンバーとバトンタッチ (group name before の)
    if is_teita:
        gns = extract_all_groups(text)
        if gns:
            result["group_names"] = gns
            if "characters" not in result:
                result["characters"] = gns[:1]
    count_m = re.search(rf"(\d+)人{sep}バトンタッチ", text)
    if count_m:
        te_data["min_count"] = as_int(count_m.group(1))
    # Extract cost limit (e.g., "コスト10以上" → cost_limit=10, cost_limit_operator=">=")
    cl_op = extract_cost_limit_with_operator(text)
    if cl_op:
        result["cost_limit"] = cl_op[0]
        result["cost_limit_operator"] = cl_op[1]
    else:
        # Exact cost like "コスト7のメンバーから" → cost 7, operator ==
        # Parser previously missed this because extract_cost_limit_with_operator requires 以上/以下
        cl = extract_cost_limit(text)
        if cl is not None and "コスト" in text and "メンバーから" in text and "バトンタッチ" in text:
            result["cost_limit"] = cl
            result["cost_limit_operator"] = "=="
    # Extract group_names (for から-form, this is handled below)
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    # Extract card_property
    cp = detect_card_property(text)
    if cp:
        result["card_property"] = cp[0]
        if cp[1]:
            result["negation"] = True
    # Extract cost comparison (e.g. "コストが低い" → comparison_type=cost, operator=<)
    if "コスト" in text and ("低い" in text or "高い" in text):
        te_data["cost_comparison"] = {
            "operator": "<" if "低い" in text else ">",
            "relative_to": "activating",
        }
    if detect_exclude_self(text):
        result["exclude_self"] = True
    if "能力を持たない" in text or "能力も持たない" in text:
        result["ability_filter"] = "no_ability"
    return result


def _try_temporal_count(text):
    if not (
        ("このターン" in text or "ターン目" in text)
        and ("回" in text or "登場" in text)
    ):
        return None
    result = {
        "type": "temporal_condition",
        "temporal": "this_turn",
        "text": text,
        "trigger_event": {"type": "temporal_count"},
    }
    m = re.search(r"(\d+)回", text)
    if m:
        result["count"] = as_int(m.group(1))
        result["trigger_event"]["count"] = as_int(m.group(1))
    elif "登場" in text and "回" not in text:
        result["count"] = 1
    if "ライブフェイズ" in text:
        result["phase"] = "live_phase"
    else:
        _apply_phase_restriction(text, "main_phase", result, result["trigger_event"])
    loc = extract_location(text)
    if loc:
        result["location"] = loc
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    if "エリアすべて" in text:
        result["all_areas"] = True
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    return result


def _try_or(text):
    # Delegate to the specialized OR helpers first — they build richer
    # movement/live_success legs than a generic split can. Falls back to the
    # generic split (handles compound triggers like this B4/かのん pattern).
    for specialized in (
        _try_live_success_or_move,
        _try_appear_or_move,
    ):
        try:
            specialized_result = specialized(text)
        except (KeyError, IndexError):
            specialized_result = None
        if specialized_result is not None:
            return specialized_result
    # OR trigger patterns: "A あるか、B" / "A するか、B" / "A たか、B" / "A か、B"
    # Split candidates from most-specific marker to generic "か、".
    # Only accept when every part parses into a real condition (guards against
    # generic "か、" that appears inside single clauses, e.g. "できるか、できないか").
    markers = ["あるか、", "するか、", "たか、", "か、"]
    for marker in markers:
        if marker not in text:
            continue
        parts = [p.strip() for p in text.split(marker) if p.strip()]
        if len(parts) < 2:
            continue
        # Restore "ある" suffix lost during split on "あるか、"
        if marker == "あるか、":
            parts = [
                p + "ある" if i < len(parts) - 1 else p
                for i, p in enumerate(parts)
            ]
        parsed = [parse_condition(p) for p in parts]
        if len(parsed) < 2 or any(
            p is None or p.get("type") in ("custom",) for p in parsed
        ):
            continue
        result = {
            "type": "or_condition",
            "operator": "or",
            "conditions": parsed,
            "text": text,
        }
        result = _fix_distributed_baton_arrival(result, text)
        leg_events = []
        for leg in result.get("conditions", []):
            event = leg.get("trigger_event")
            if event and event not in leg_events:
                leg_events.append(event)
        if leg_events:
            result["trigger_event"] = {
                "type": "or",
                "events": leg_events,
            }
        return result
    return None


def _fix_distributed_baton_arrival(result, text):
    """Fix "このメンバーか、ほかのメンバーがバトンタッチして登場(したとき)".

    The baton-touch arrival distributes over BOTH disjuncts (self arrival OR
    other-member arrival). The generic か、 split above misreads the first leg
    as a static presence check ("このメンバー" on stage — always true once
    staged), so the ability fires on any trigger scan, e.g. a plain debut.
    Rewrite that leg as the self-arrival movement leg; the engine's
    baton_touch evaluator (replaced-in-own-waitroom gate) handles the rest.
    """
    if result.get("type") != "or_condition":
        return result
    if "このメンバーか、" not in text or "バトンタッチして登場" not in text:
        return result
    conds = result.get("conditions", [])
    if len(conds) < 2:
        return result
    last = conds[-1]
    if not (last.get("type") == "movement_condition"
            and last.get("movement") == "baton_touch"):
        return result
    fixed = False
    new_conds = []
    for leg in conds[:-1]:
        if (leg.get("type") == "location_condition"
                and "このメンバー" in leg.get("text", "")
                and leg.get("trigger_event") is None):
            new_conds.append({
                "type": "movement_condition",
                "movement": "baton_touch",
                "target": leg.get("target", "self"),
                "baton_touch_trigger": True,
                "text": text,
                "trigger_event": {
                    "type": "baton_touch",
                    "tense": "past",
                    "location": "stage",
                },
            })
            fixed = True
        else:
            new_conds.append(leg)
    if not fixed:
        return result
    new_conds.append(last)
    result = dict(result)
    result["conditions"] = new_conds
    return result


def _extract_place_restriction_destination(text):
    """Extract the destination zone for a "cannot_place" restriction.

    Looks for patterns like:
      "成功ライブカード置き場に置くことができない" -> "success_live_zone"
      "ライブカード置き場に置くことができない" -> "live_card_zone"
      "控え室に置くことができない" -> "discard"
      "手札に置くことができない" -> "hand"
      "ステージに置くことができない" -> "stage"
      "エネルギー置き場に置くことができない" -> "energy_zone"
    """
    if "成功ライブカード置き場" in text:
        return "success_live_zone"
    if "ライブカード置き場" in text:
        return "live_card_zone"
    if "控え室" in text:
        return "discard"
    if "手札" in text:
        return "hand"
    if "エネルギー置き場" in text:
        return "energy_zone"
    if "ステージ" in text:
        return "stage"
    return None


def _try_either_target(text):
    if "自分か相手の" not in text:
        return None
    m = re.search(r"自分か相手の(.+?)(?:に|が|にある)", text)
    if not m:
        return None
    loc_text = m.group(1).strip()
    LOC_MAP = {
        "成功ライブカード置き場": "success_live_zone",
        "ライブカード置き場": "live_card_zone",
        "控え室": "discard",
        "手札": "hand",
        "ステージ": "stage",
        "エネルギー置き場": "energy_zone",
    }
    for kw, code in LOC_MAP.items():
        if kw in loc_text:
            result = {
                "type": "location_condition",
                "location": code,
                "target": "either",
                "text": text,
            }
            cl = extract_cost_limit(text)
            if cl:
                result["cost_limit"] = cl
            op = extract_operator(text)
            if op:
                result["cost_limit_operator"] = op
            return result
    return None


def _try_movement(text):
    """Area movement event: member moved between areas on stage.
    E.g. このメンバーがエリアを移動したとき (this member moved areas).
    Also handles G17: "エネルギーが置かれたとき" (energy placed into the zone,
    no から/source) — an event-based auto trigger that must fire only on the
    actual placement. e.g. "自分のカードの効果によって、自分のエネルギー置き場に
    エネルギーが置かれたとき". "から...に置かれた" (zone_change) is handled by
    _try_zone_placement.

    **The non-past 「〜が置かれるたび」 form is an EVENT too, and was excluded here
    deliberately until 2026-10-04.** Hazuki `PL!SP-bp4-016-N` reads
    「カードの効果によって自分のエネルギー置き場にエネルギーカードが置かれるたび」;
    「たび」 is habitual-present, so it does not carry 「置かれた」, the rule bailed, and
    the clause fell through to the generic extractor as a `comparison_condition` with
    **no operator and no count** — `compare_counts` reads a missing operator as `>=`, so
    it evaluated as `count >= 0` and was true on every board. The comment in
    `own_effect_energy_placed_each_time_gain_heart06_test.rs` recorded this honestly
    ("Condition: compares count of energy cards >= 0") and worked around it by seeding an
    energy card in every fixture, because the positive passes identically either way.

    What actually gated her was never the condition: it was the `each_time`
    movement-event scan guard. So the exclusion bought nothing and cost the clause its
    own meaning — a reader of the parse could not tell 「when energy is in the zone」
    (a state) from 「each time energy is placed there」 (an event), which is the whole
    difference the card is about. Accepting it here gives the identical shape its sibling
    already produces (`PL!SP-bp5-004-P`, 「〜置き場にエネルギーが置かれたとき」 →
    `movement_condition` + `trigger_event.energy_placed`), so the two clauses stop
    disagreeing about the same Japanese.

    The non-past form requires the energy card to be the grammatical SUBJECT
(「〜が置かれる」), which is what makes it a placement that happened rather than a
destination being described; a destination reads 「〜に置かれる」. Do NOT gate this on
「たび」/「とき」: those words live in the EFFECT text, not the condition clause —
`split_condition_action` strips them before dispatch, so 葉月恋's clause arrives here
already ending at 「置かれる」. Corpus blast radius is exactly one clause (葉月恋),
checked against every condition text in abilities.json.
    Sets trigger_event.watches_area_move=True when the text also watches an
    area move (absent otherwise — the normalizer strips False).
    """
    # G17: energy placed INTO the zone, no source zone. Past-tense 置かれた always; the
    # habitual-present 置かれる only with an event marker, per the docstring above.
    habitual_energy_placed = (
        "エネルギー" in text
        and "が置かれる" in text
        and "から" not in text
    )
    is_energy_placed = (
        ("エネルギー" in text and "置かれた" in text and "から" not in text)
        or habitual_energy_placed
    )
    if not (
        is_energy_placed
        or "移動した" in text
        or "移動している" in text
        or "移動する" in text
    ):
        return None
    tense = (
        "past"
        if (is_energy_placed or "移動した" in text or "移動している" in text)
        else "nonpast"
    )
    te_data: Dict[str, Any] = {
        "type": "energy_placed" if is_energy_placed else "area_move",
        "tense": tense,
    }
    if "たび" in text:
        te_data["recurrence"] = "each_time"
    is_future = (
        "移動する" in text and "移動した" not in text and "移動している" not in text
    )
    result = {
        "type": "movement_condition",
        "text": text,
        "trigger_event": te_data,
        "movement": "moves"
        if (is_future or is_energy_placed)
        else None,  # placeholder, set after generic fields
    }
    _extract_generic_fields(result, text)
    # Override movement: _extract_generic_fields may set "moved" from "置かれた"
    # patterns, but _try_movement handles area moves / energy placement, not
    # generic zone placements. Energy-placed and future area moves use "moves".
    result["movement"] = (
        "moves" if (is_future or is_energy_placed) else "position_change"
    )
    # Extract position (センター/左サイド/右サイド) and direction.
    # "センターエリアにいるメンバーがエリアを移動" → position=center, area_direction=from
    # "メンバーがセンターエリアに移動"               → position=center, area_direction=to
    if "position" not in result:
        _m = detect_position_matches(text)
        if _m:
            kw, pos = _m[0]
            result["position"] = pos
            if f"{kw}にいる" in text or f"{kw}にいて" in text:
                result["area_direction"] = "from"
        matched = {pos for _, pos in _m}
        if len(matched) > 1:
            positions_list = sorted(matched)
            result["position_compare"] = (
                positions_list[1]
                if positions_list[0] == result["position"]
                else positions_list[0]
            )
    if "position" in result:
        te_data["position"] = result["position"]
    if "移動していない" in text:
        result["negation"] = True
    # Extract "自分のカードの効果" (own card effect) constraint
    if "自分のカードの効果" in text:
        te_data["self_effect_only"] = True
    # Whether the text ALSO watches an area move (〜エリアを移動 / 移動した…).
    # Pure energy-placement texts (e.g. Ren bp7-005 ab#1:
    # "エネルギー置き場にエネルギーが置かれたとき") carry no move language,
    # while 〜か compounds (e.g. Sumire bp5-004 ab#0:
    # "このメンバーがエリアを移動するか…" ) do. The engine uses this to
    # decide whether the area-move disjunct applies; without it every S1
    # energy watcher also fires on its own area moves. True is persisted;
    # False is dropped by the pipeline normalizer, so absent means False.
    if re.search(r"エリアを移動|移動した|移動している|移動する", text):
        te_data["watches_area_move"] = True
    # Extract "エネルギーが置かれ" (energy placed) trigger. The placement verb
    # may be separated from エネルギー by a location phrase ("エネルギーが...メンバーの下に置かれた"),
    # so match on the energy subject + the 置かれ/置かれた placement verb.
    if re.search(r"エネルギー(?:カード)?が.*?(置かれ|置かれる)", text):
        te_data["energy_placed"] = True
        # "エネルギーが...メンバーの下に置かれた" → placed UNDER a member.
        if "メンバーの下に" in text:
            te_data["destination"] = "under_member"
            result["destination"] = "under_member"
    # Phase restriction: 自分のメインフェイズ / 相手のメインフェイズ
    _apply_phase_restriction(text, "main", te_data)
    return result


# 「AからBに…」 — the verbs a zone-change clause ends with.
_ZONE_CHANGE_VERBS = "置かれ|加えられ|加わる|移され|送られ"
# Same clause, with and without the destination captured. The bare form is the
# gate (it also matches when nothing sits between から and に) and the
# capturing form names the zone.
_ZONE_CHANGE_RE = re.compile(rf"から(.+?)に(?:{_ZONE_CHANGE_VERBS})")
_ZONE_CHANGE_PRESENT_RE = re.compile(rf"から.*?に(?:{_ZONE_CHANGE_VERBS})")

# Which zone a movement clause names, per direction. Both lists are ordered
# and first-match-wins because the phrases overlap — 「エネルギーデッキ」 contains
# 「デッキ」, 「エネルギー置き場」 contains 「置き場」 — and the overlap that has
# to win differs by direction: a source reads more specific energy zones
# first, a destination lists the bare zones first.
_ZONE_FROM_PHRASES = (
    (("控え室",), "discard"),
    (("ライブカード置き場",), "live_card_zone"),
    (("エネルギーデッキ",), "energy_deck"),
    (("エネルギー置き場",), "energy_zone"),
    (("デッキ",), "deck"),
    (("手札", "手元"), "hand"),
    (("ステージ",), "stage"),
)
_ZONE_TO_PHRASES = (
    (("控え室",), "discard"),
    (("手札", "手元"), "hand"),
    (("ステージ",), "stage"),
    (("ライブカード置き場",), "live_card_zone"),
    (("エネルギーデッキ",), "energy_deck"),
    (("デッキ",), "deck"),
)


def _zone_named(fragment, phrases):
    """The zone `fragment` names, or None when it names none."""
    for keywords, zone in phrases:
        if any(keyword in fragment for keyword in keywords):
            return zone
    return None


def _try_zone_placement(text):
    """Zone change event: card moves from one zone to another.
    E.g. このカードが控え室から手札に加えられた (this card added from discard to hand).

    Sets flat `source`/`destination` fields on the condition for the engine's
    `evaluate_card_count_condition` routing, plus keeps `trigger_event` for
    documentary use by `movement_condition` and phase-gate evaluation.
    """
    if not _ZONE_CHANGE_PRESENT_RE.search(text) or "バトンタッチ" in text:
        return None
    result = {
        "type": "card_count_condition",
        "count": 1,
        "operator": ">=",
        "text": text,
        "trigger_event": {
            "type": "zone_change",
        },
    }
    _extract_generic_fields(result, text)
    # The FROM zone is whatever precedes から; the TO zone is what sits between
    # から and the placement verb. Both are mirrored onto `trigger_event`.
    from_at = text.find("から")
    src = _zone_named(text[:from_at], _ZONE_FROM_PHRASES) if from_at >= 0 else None
    if src:
        result["source"] = src
        result["trigger_event"]["source"] = src
    dest_match = _ZONE_CHANGE_RE.search(text)
    dest = _zone_named(dest_match.group(1), _ZONE_TO_PHRASES) if dest_match else None
    if dest:
        result["destination"] = dest
        result["trigger_event"]["destination"] = dest
    # Phase restriction: 自分のメインフェイズに / 相手のメインフェイズに
    _apply_phase_restriction(text, "main", result["trigger_event"])
    # Remove location/locations — source+destination carry the zone info
    result.pop("location", None)
    result.pop("locations", None)
    return result


def _try_live_success_or_move(text):
    if "ライブが成功するか、" not in text or "エリアを移動" not in text:
        return None
    tense = "past" if "移動した" in text else "nonpast"
    return {
        "type": "or_condition",
        "operator": "or",
        "conditions": [
            {
                "type": "movement_condition",
                "movement": "live_success",
                "text": text,
                "trigger_event": {"type": "live_success", "tense": "past"},
                "self_target": True,
            },
            {
                "type": "movement_condition",
                "movement": "position_change",
                "text": text,
                "trigger_event": {"type": "area_move", "tense": tense},
                "self_target": True,
            },
        ],
        "text": text,
        "trigger_event": {
            "type": "or",
            "events": [
                {"type": "live_success", "tense": "past"},
                {"type": "area_move", "tense": tense},
            ],
        },
    }


def _try_appear_or_move(text):
    if "登場か、エリアを移動" not in text:
        return None
    tense = "past" if "移動した" in text else "nonpast"
    return {
        "type": "or_condition",
        "operator": "or",
        "conditions": [
            {
                "type": "appearance_condition",
                "appearance": True,
                "location": "stage",
                "text": text,
                "trigger_event": {"type": "appearance"},
            },
            {
                "type": "movement_condition",
                "movement": "moves",
                "text": text,
                "trigger_event": {"type": "area_move", "tense": tense},
            },
        ],
        "text": text,
        "trigger_event": {
            "type": "or",
            "events": [
                {"type": "appearance"},
                {"type": "area_move", "tense": tense},
            ],
        },
    }


def _try_appearance(text):
    if "登場" not in text:
        return None
    result = {
        "type": "appearance_condition",
        "appearance": True,
        "text": text,
        "trigger_event": {"type": "appearance", "location": "stage"},
    }
    # Default to stage since abilities almost always check member appearance
    result["location"] = "stage"
    # Detect "appeared from waiting room" (控え室から登場)
    if "控え室から" in text:
        result["appearance_source"] = "discard"
        result["trigger_event"]["appearance_source"] = "discard"
    # Detect "appeared from outside the hand" (手札以外から登場) — a member
    # played from the hand also 「登場」s, so this shape must exclude it.
    # `non_hand` is matched specially by evaluate_appearance_stage.
    if "手札以外から" in text:
        result["appearance_source"] = "non_hand"
        result["trigger_event"]["appearance_source"] = "non_hand"
    # Extract subject character (the one before が/を登場)
    # Pattern: 「X」が登場 → X is the subject
    # Pattern: 「A」よりコストの(大きい|高い)「B」が登場 → B is the subject
    subject = None
    m = re.search(r"「([^」]+)」[がを]登場", text)
    if m:
        subject = m.group(1)
    else:
        # Try to find the last quoted name before 登場 (the subject)
        quoted = _quoted_names(text[: text.find("登場")])
        if quoted:
            subject = quoted[-1]
    # Detect cost comparison: 「A」よりコストの(大きい|高い)「B」
    # Extract reference character A that B's cost is compared against.
    cost_ref_m = re.search(r"「([^」]+)」よりコストの(大きい|高い)", text)
    if cost_ref_m and subject:
        result["cost_reference_character"] = cost_ref_m.group(1)
        result["cost_reference_operator"] = (
            ">" if "大きい" in cost_ref_m.group(2) else ">"
        )
        # (comparison dimension is always cost — no type field emitted)
    if subject:
        # Detect position-specific character assignments (e.g.
        # "右サイドエリアに「大沢瑠璃乃」が、左サイドエリアに「安養寺姫芽」が")
        pos_char_pairs = re.findall(
            r"(右サイドエリア|左サイドエリア|センターエリア)に「([^」]+)」", text
        )
        if pos_char_pairs:
            result["positions_characters"] = [
                {"position": POSITION_KEYWORDS[pos], "character": char}
                for pos, char in pos_char_pairs
            ]
        all_quoted = _quoted_names(text)
        if all_quoted:
            result["characters"] = list(dict.fromkeys(all_quoted))
        else:
            result["characters"] = [subject]
        # Remove cost reference character from characters — it's not the one appearing
        if "cost_reference_character" in result:
            ref = result["cost_reference_character"]
            result["characters"] = [c for c in result["characters"] if c != ref]
    if "エリアすべて" in text:
        result["all_areas"] = True
    # Exclude self
    if detect_exclude_self(text):
        result["exclude_self"] = True
    gns = extract_all_groups(text)
    if gns:
        result["group_names"] = gns
    if "バトンタッチ" in text:
        result["baton_touch_trigger"] = True
        result["trigger_event"]["baton_touch"] = True
        bts = re.search(r"「([^」]+)」からバトンタッチ", text)
        if bts:
            result["baton_touch_source"] = bts.group(1)
            result["trigger_event"]["source_character"] = bts.group(1)
        # 「名」以外の...からバトンタッチ — exclude this character
        bte = re.search(r"「([^」]+)」以外の.*からバトンタッチ", text)
        if bte:
            result["exclude_characters"] = [bte.group(1)]
        count_m = re.search(r"(\d+)人からバトンタッチ", text)
        if count_m:
            result["min_baton_touch_count"] = as_int(count_m.group(1))
        # 「バトンタッチして登場していないかぎり、…する」 gates the action on
        # the event NOT having happened — encode the polarity explicitly.
        if re.search(r"バトンタッチ[^。]*?していない", text):
            result["negation"] = True
    # Propagate target from text
    tgt = extract_target(text)
    if tgt:
        result["target"] = tgt
    # Extract cost limit (e.g. コスト10の → cost_limit=10)
    cl = extract_cost_limit(text)
    if cl is not None:
        result["cost_limit"] = cl
    # Extract card type (e.g. メンバー → member_card)
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct
    # Extract position (左サイド/右サイド/センター) — skip when
    # positions_characters already encodes per-position character mappings.
    if "positions_characters" not in result:
        set_cross_position_fields(result, text)
    if "position" in result:
        result["trigger_event"]["position"] = result["position"]
    return result


def _set_energy_state_condition(text, result):
    result["type"] = "energy_state_condition"
    if "エネルギーがない" in text:
        result["negation"] = True
    if "アクティブ状態" in text:
        result["energy_state"] = "active"


def _matches_energy_state_condition(text):
    return "エネルギーがある" in text or "エネルギーがない" in text


_try_energy_state = ConditionPattern(
    condition=_matches_energy_state_condition,
    setter=_set_energy_state_condition,
)


def _set_state_condition(text, result):
    state = None
    for patterns, candidate in (
        (["ウェイト状態である", "ウェイト状態にある", "ウェイト状態の"], "wait"),
        (
            ["アクティブ状態である", "アクティブ状態にある", "アクティブ状態の"],
            "active",
        ),
    ):
        if any(pattern in text for pattern in patterns):
            state = candidate
            break
    if state is None:
        return
    result["type"] = "state_condition"
    result["state"] = state
    if state == "active" and "エネルギー" in text:
        result["resource_type"] = "energy"
    if "すべて" in text:
        result["all"] = True
    target = extract_target(text)
    if target:
        result["target"] = target
    location = extract_location(text)
    if location:
        result["location"] = location
    elif "ステージ" in text:
        result["location"] = "stage"
    card_type = extract_card_type(text)
    if card_type:
        result["card_type"] = card_type
    elif "メンバー" in text:
        result["card_type"] = "member_card"
    if "いる場合" in text or "いる" in text:
        result["count"] = 1
        result["operator"] = ">="
    groups = extract_all_groups(text)
    if groups:
        result["group_names"] = groups
    if re.search(r"この(メンバー|カード)[がは]", text) and "以外" not in text:
        result["self_target"] = True


def _matches_state_condition(text):
    return any(
        pattern in text
        for pattern in (
            "ウェイト状態である",
            "ウェイト状態にある",
            "ウェイト状態の",
            "アクティブ状態である",
            "アクティブ状態にある",
            "アクティブ状態の",
        )
    )


_try_state = ConditionPattern(
    condition=_matches_state_condition,
    setter=_set_state_condition,
)


# Comparatives that happen to CONTAIN 「ない」. Only 「少ない」 does today, but the
# set is named so the next one is a one-line addition rather than a rerun of the
# bug where 「より少ない」 set `negation: true` and made a card's ability
# permanently unsatisfiable.
_COMPARATIVE = re.compile(r"少ない|多い|長い|短い")

# Own-count vs opponent-count phrases, longest first so a shorter operator that
# appears inside a longer one cannot shadow it.
_REVEAL_COMPARATORS = (
    ("より少ない", "<"),
    ("より多い", ">"),
    ("と等しい", "="),
    ("と同じ", "="),
    ("以上", ">="),
    ("以下", "<="),
    ("未満", "<"),
)


def _try_revealed(text):
    if "エールにより公開された" not in text and "エールした" not in text:
        return None
    # 「ない」 marks a negation, but a COMPARATIVE contains it as a substring:
    # 「より少ない」 (PL!S-bp3-005-R) is "fewer", not "there is none". Without
    # stripping those, the card's two-sided count comparison arrived at the
    # engine as `negation: true` on a bare zone count — unsatisfiable in every
    # configuration, so its ライブ成功時 could never draw.
    has_negation = "ない" in _COMPARATIVE.sub("", text)
    result = {
        "type": "location_condition",
        "location": "revealed_cards",
        "target": "self",
        "text": text,
    }
    # 「エールしたとき」 (when you yell) vs 「エールにより公開された」 (when cards revealed by yell).
    # 「エールしたとき」 requires that a yell actually occurred (total_blade > 0 after modifiers).
    # If no yell was performed (e.g. all members wait), the ability should not trigger (Q264).
    if "エールしたとき" in text and "エールにより公開された" not in text:
        result["yell_trigger"] = True
    if has_negation:
        result["negation"] = True
    # TWO-SIDED count differential: 「自分の…枚数が、相手が…公開したカードの枚数より
    # 少ない場合」. The LEFT operand is this player's count in `location`; the RIGHT is
    # the OPPONENT'S count, another count rather than a literal — a shape the
    # one-sided `cost_limit`/`operator` pair cannot express. `comparison_target`
    # supplies that second side (Q153: an opponent who never live'd counts as 0
    # revealed). Exactly one card in the pool prints it.
    if "相手" in text and "公開" in text:
        for phrase, op in _REVEAL_COMPARATORS:
            if phrase in text:
                result["operator"] = op
                result["comparison_target"] = "opponent"
                # A comparison is never a negation, whatever the 少ない tail did.
                result.pop("negation", None)
                break
    # 「エールにより公開された自分のカードがすべて『G』の場合」
    # (PL!S-pb2-007-PP, PL!SP-bp7-028-L): ALL revealed cards must be in
    # the group — the generic のみ-based marking in _extract_group_scope
    # never runs on this handler's early return, so without this the
    # clause read as "any one revealed card is in the group".
    if "がすべて『" in text:
        result["all_members"] = True
    if "ブレードハートを持つ" in text or "ブレードハートを持たない" in text:
        result["card_property"] = "has_blade_heart"
    if HAS_SCORE_ICON in text:
        result["card_property"] = "has_score_icon"
    # "持たないカードが0枚" = cards WITHOUT property = 0.
    # This means NOT(at least 1 card has the property).
    # Set count:1 with operator >= so negation → false only when ≥1 match.
    if "0枚" in text:
        result["count"] = 1
        result["operator"] = ">="
    ct = extract_card_type(text)
    if ct:
        zone_keywords = ["置き場", "ゾーン"]
        if not any(kw in text for kw in zone_keywords):
            result["card_type"] = ct
    return result


def _try_opponent_choice(text):
    if "相手は" not in text or "てもよい" not in text or "そうしなかった" not in text:
        return None
    result = {
        "type": "opponent_choice_condition",
        "target": "opponent",
        "optional": True,
        "negation": True,
        "text": text,
    }
    if "手札を1枚控え室に置いてもよい" in text or "控え室に置いてもよい" in text:
        result["action"] = "discard_card"
        result["count"] = 1
        result["source"] = "hand"
        result["destination"] = "discard"
    return result


def _try_unless_pay(text):
    if "支払わないかぎり" not in text:
        return None
    result = {"type": "comparison_condition", "negation": True, "text": text}
    ec = text.count(ENERGY_ICON)
    if ec > 0:
        result["resource_type"] = "energy"
        result["count"] = ec
        result["operator"] = ">="
    return result


def _try_position_change(text):
    if (
        "ポジションチェンジしてもよい" not in text
        and "ポジションチェンジさせてもよい" not in text
        and "ポジションチェンジする" not in text
        and "フォーメーションチェンジ" not in text
    ):
        return None
    result = {
        "type": "position_change_condition",
        "action": "position_change",
        "optional": "してもよい" in text
        or "フォーメーションチェンジしてもよい" in text,
        "text": text,
    }
    if "自分と相手" in text or "相手は" in text:
        result["target"] = "both"
    if "センターエリア以外" in text:
        result["exclude_position"] = "center"
    if "センターにいる" in text:
        result["source_position"] = "center"
    # "メンバー1人をポジションチェンジ" = pick a member, don't auto-target this_member
    if "メンバー" in text and ("1人を" in text or "1人" in text):
        # Any count-based member selection implies the player chooses the target
        result["target_member"] = "select"
    return result


def _handle_position_change_fields(text, action):
    """Set position-related fields for a position_change action.

    Distinguishes three cases:
    1. Exclude:   "センターエリア以外に" → exclude_position='center'
    2. Source:    "センターにいる" → source_position='center'
    3. Destination: default → position='center'

    Clears pre-set 'position' from the keyword loop when setting source
    or exclude, to avoid ambiguity in the engine.

    Also sets exclude_self for single-target position changes per Rule 11.10.1:
    "ポジションチェンジするとは、そのメンバーを今いるエリア以外のエリアに移動させることである。"
    """
    if "センターエリア以外" in text or "センター以外" in text:
        action["exclude_position"] = "center"
        action.pop("position", None)
    elif "センター" in text:
        if "センターにいる" in text or "センターにある" in text:
            action["source_position"] = "center"
            action.pop("position", None)
        else:
            action["position"] = "center"

    # Rule 11.10.1: Position change MUST move to a different area.
    # Exclude the member's current position for single-target moves.
    # NOT for "メンバー1人を" (where the player selects a target first)
    # and NOT for formation change ("それぞれ" / multiple_targets).
    #
    # The "それぞれ" guard alone is not enough: on
    # 「自分のステージにいるメンバーをフォーメーションチェンジしてよい」 the only
    # 「それぞれ」 sits inside the parenthesised gloss, and parse_effect strips
    # parentheticals (line ~1407) BEFORE this rule runs. So the check passed and
    # exclude_self was set on 5 formation-change cards whose text never excludes
    # anyone. _is_whole_stage_formation_change recognises the printed shape directly.
    if (
        "それぞれ" not in text
        and not _is_whole_stage_formation_change(text)
        and "source_position" not in action
        and not ("メンバー" in text and ("1人" in text or "N人" in text))
    ):
        action["exclude_self"] = True


def _is_whole_stage_formation_change(text: str) -> bool:
    """True for a 「フォーメーションチェンジ」 — a reorder of your WHOLE stage.

    A formation change covers every member you control, which necessarily INCLUDES the
    activating card, so such an effect never excludes itself. Keying on the phrase alone
    is deliberate: the earlier attempt required 「自分のステージにいる」 and missed
    PL!S-bp7-012-N, whose text reads 「自分のステージに『Aqours』か『SaintSnow』の
    メンバーのみがいる場合、フォーメーションチェンジしてもよい」 — a whole-stage
    reordering stated only as 「フォーメーションチェンジ」.

    Distinct from 「このメンバーをポジションチェンジ」, which is single-target and keeps the
    exclude_self default. (ポジションチェンジ and フォーメーションチェンジ are separate
    strings; neither contains the other.)
    """
    if "フォーメーションチェンジ" not in text:
        return False
    if "このメンバー以外" in text or "このカード以外" in text:
        return False
    return True


def _try_position(text):
    # If the text has condition markers or duration markers, let the fall-through handle it
    if (
        any(m in text for m in CONDITION_MARKERS)
        or "場合" in text
        or "とき" in text
        or "なら" in text
        or DURATION_MARKER in text
    ):
        return None
    if detect_positions(text):
        return {"type": "position_condition", "text": text}
    return None


def _try_ability_filter(text):
    if "能力も持たない" not in text and "能力を持たない" not in text:
        return None
    result = {
        "type": "ability_filter_condition",
        "text": text,
        "ability_filter": "no_ability",
    }
    # Check for specific trigger type exclusions: "能力も...能力も持たない"
    # e.g., {{live_start.png|ライブ開始時}}能力も{{live_success.png|ライブ成功時}}能力も持たない
    if "能力も" in text:
        result["ability_filter"] = "no_ability_type"
        # Capture the JA alt-text (icon label), NOT the filename: the engine
        # matches these against stored trigger strings ("ライブ開始時"...).
        triggers = re.findall(r"\{\{\w+\.png\|([^}]+)\}\}能力も", text)
        if triggers:
            result["ability_filter_triggers"] = triggers
    if "ライブ" in text:
        # 「自分のライブ中のライブカードに…」 — the scanned zone is the
        # live-card zone, not the stage default.
        result["location"] = "live_card_zone"
    return result


def _try_state_change(text):
    """State change event: member transitions between active/wait.
    E.g. アクティブ状態からウェイト状態になった (member went from active to wait).

    Also covers a transition into wait with NO stated starting state
    (「自分か相手のステージにいるメンバーがウェイト状態になるたび」, PL!-PR-023-PR):
    stage members are active unless marked wait, so the effective start is
    active. A cause-attributed transition whose SUBJECT is the activating card
    itself is owned by _try_self_became_wait — leave those alone. A transition
    of ANOTHER member caused by an own-card effect is a real state-change
    trigger: it carries self_effect_only (and, for a group-qualified causer
    「自分の『X』のカードの効果」, cause_group_names) below — exactly the
    scoping _try_self_became_wait cannot express. See PL!-pb2-011-P＋ 絢瀬絵里
    ab#1 (plain) and PL!-pb2-015-P＋ 西木野真姫 ab#0 (BiBi-qualified).
    """
    named_active = "アクティブ状態からウェイト状態になった" in text or (
        "アクティブ状態" in text and "ウェイト状態" in text
    )
    becomes_wait = "ウェイト状態になる" in text or "ウェイト状態になった" in text
    # Own-card cause, optionally group-qualified: 「自分のカードの効果」 or
    # 「自分の『X』のカードの効果」. The captured group (None for the plain
    # form) is the GROUP the CAUSING card must belong to, recorded below as
    # cause_group_names — distinct from the transitioned card's own filters.
    cause_match = re.search(r"自分の(?:『([^』]+)』の)?カードの効果", text)
    if not named_active:
        if not becomes_wait:
            return None
        if any(
            k in text for k in ("効果によって", "効果で", "コストを支払うため")
        ):
            # _try_self_became_wait owns the self-card subject (「このメンバー
            # が…ウェイト状態になった」); only bail for that subject. Otherwise
            # proceed only for an own-card cause — plain or group-qualified —
            # which self_effect_only / cause_group_names scope.
            if "このメンバー" in text or "このカード" in text:
                return None
            if not cause_match:
                return None
    result = {
        "type": "state_change_condition",
        "text": text,
        "trigger_event": {"type": "state_change"},
    }

    # Detect direction
    if "ウェイト状態にな" in text or "アクティブ状態から" in text:
        result["trigger_event"]["from_state"] = "active"
        result["trigger_event"]["to_state"] = "wait"
    else:
        # Wait → active (e.g. ウェイト状態の...アクティブ状態になった)
        result["trigger_event"]["from_state"] = "wait"
        result["trigger_event"]["to_state"] = "active"

    # Extract "自分のカードの効果" (own card effect) constraint, e.g. Maki
    # pb1-015 ab#1: 自分のカードの効果によって、相手のステージにいる...
    # メンバーがウェイト状態になったとき. Absent means False (the pipeline
    # normalizer strips False). A group-qualified causer (西木野真姫
    # PL!-pb2-015 ab#0: 自分の『BiBi』のカードの効果によって…) additionally
    # scopes the cause to that group.
    if cause_match:
        result["trigger_event"]["self_effect_only"] = True
        cause_group = cause_match.group(1)
        if cause_group:
            result["trigger_event"]["cause_group_names"] = [cause_group]

    _apply_phase_restriction(text, "main", result["trigger_event"])

    # Extract target (self/opponent/both). Strip the cause phrase first: it
    # names the SEAT/group that caused the event, not the clause's subject, so
    # 「自分の『BiBi』のカードの効果によって、相手の…」 must read opponent.
    target_text = re.sub(r"自分の(?:『[^』]+』の)?カードの効果", "", text)
    tgt = extract_target(target_text)
    if tgt:
        result["target"] = tgt

    # Extract count (e.g. "3人以上" or "2枚以上")
    for pat, op, unit in [
        (r"(\d+)人以上", ">=", "人"),
        (r"(\d+)枚以上", ">=", None),
        (r"(\d+)人", "=", "人"),
        (r"(\d+)枚", "=", None),
    ]:
        m = re.search(pat, text)
        if m:
            result["count"] = as_int(m.group(1))
            result["operator"] = op
            if unit:
                result["unit"] = unit
            break

    # Extract generic fields (cost_limit, position, card_type, blade_limit,
    # etc.) from the cause-stripped text: the cause phrase 「自分の『X』のカード
    # の効果」 names the causer, not the transitioned member, so it must not
    # leak the causer's group into `group_names` (which filters the WAITED card)
    # nor flip `target` to both.
    _extract_generic_fields(result, target_text)

    return result


def _try_otherwise(text):
    """それ以外の場合 — else/otherwise condition."""
    if "それ以外の場合" not in text:
        return None
    return {"type": "otherwise_condition", "text": text}


def _card_property_from_icons(text):
    """Map 「…{{icon}}を持つ」 onto `(card_property, negated)`, or None.

    Thin wrapper over _CARD_PROPERTY_PHRASES so the icon table keeps exactly one
    definition.
    """
    for phrases, prop, negated in _CARD_PROPERTY_PHRASES:
        if any(phrase in text for phrase in phrases):
            return (prop, negated)
    return None


# A heart icon immediately before を持つ / 持たない. Covers the bare
# `{{heart_04.png|heart04}}` form, the `{{icon_heart_03.png|…}}` form, and the
# ALL-hearts `{{icon_all.png|ハート}}` form — and deliberately NOT
# `{{icon_score.png|スコア}}` or `{{icon_b_all.png|ALLブレード}}`.
_HEART_ICON_HELD_RE = re.compile(
    r"(?:{{[^}]*heart_\d\d[^}]*}}|{{icon_all\.png\|[^}]*}})(?:[^持]*)(?:持たない|を持つ)"
)


def _try_zone_card_property(text):
    """"<zone>にある…カードの中に、{{icon_X}}を持つ" — a card in a named zone, further
    filtered by a printed icon.

    Covers 「自分の成功ライブカード置き場に{{icon_score.png|スコア}}を持つ『μ's』の
    カードがある場合」 (PL!-pb2-004 園田海未) and the 「…の中に…」 phrasing on
    PL!-pb2-001 高坂穂乃果. Previously this text fell through to the generic
    extractor, which produced an unsupported `custom` type and — via
    _try_heart_possession — a member_card/stage condition that could never be true.
    """
    if "{{" not in text or "を持つ" not in text:
        return None
    prop = _card_property_from_icons(text)
    if not prop:
        return None
    card_property, negated = prop
    location = extract_location(text)
    if not location:
        return None
    result: Dict[str, Any] = {
        "type": "location_condition",
        "location": location,
        "text": text,
    }
    if "ライブカード" in text:
        result["card_type"] = "live_card"
    elif "メンバーカード" in text or "メンバー" in text:
        result["card_type"] = "member_card"
    groups = extract_all_groups(text)
    if groups:
        result["group_names"] = groups
    result["card_property"] = card_property
    if negated:
        result["negation"] = True
    return result


def _try_heart_possession(text):
    if "余剰ハート" in text:
        return None
    # 「それらがすべて{{heart_04.png|heart04}}を持つメンバーカードの場合」 (PL!HS-PR-019
    # 銀子) is ANAPHORIC: それら refers to the cards a preceding step moved, so the
    # test belongs to the generic extractor, which builds the `preceding_moved`
    # `card_count_condition` it needs. Claiming it here froze the subject to the
    # stage and the condition went true for the wrong reason.
    if re.search(r"それら|それらの|それがすべて|それらが", text):
        return None
    # The icon branch must name a HEART icon specifically.
    #
    # It used to accept any `{{icon_*}}` marker, so 「{{icon_score.png|スコア}}を
    # 持つ『μ's』のカード」 was claimed here and frozen into
    # `card_type: member_card, location: stage` — a condition that can never be
    # true, because a member card carries no スコア icon and the text names the
    # SUCCESS LIVE ZONE. That silently disabled PL!-pb2-005 星空凛, whose gained
    # 常時 is gated on exactly that clause.
    #
    # Heart icons print as `{{heart_04.png|heart04}}` (no `icon_` prefix) or
    # `{{icon_heart_03.png|…}}`, and ALL-hearts as `{{icon_all.png|ハート}}`. The
    # pattern has to keep covering all three: dropping the prefix coverage
    # regressed PL!HS-PR-019 銀子, whose 「それらがすべて{{heart_04.png|heart04}}
    # を持つメンバーカードの場合」 is an anaphoric `card_count_condition` over the
    # previously moved cards and must NOT be claimed here.
    if not _HEART_ICON_HELD_RE.search(text) and not (
        "ハート" in text and ("持たない" in text or "を持つ" in text)
    ):
        return None
    result = {
        "type": "location_condition",
        "card_type": "member_card",
        "text": text,
    }
    # Prefer the location the text actually names. "stage" is the right guess for a
    # bare 「ハートを持つ」, but not for 「成功ライブカード置き場にあるハートを持つ」.
    result["location"] = extract_location(text) or "stage"
    if text.strip().startswith("それが") and not extract_location(text):
        result.pop("location")
        result.update(
            type="card_count_condition",
            source="preceding_moved",
            count=1,
            operator=">=",
        )
    if "持たない" in text:
        result["negation"] = True
    if "icon_all" in text:
        result["heart_type"] = "all"
    # "元々持つハートの数より多い" → compare current hearts > base hearts per member
    if "元々" in text and "ハート" in text and "より多い" in text:
        result["original_value"] = True
        result["operator"] = ">"
        result["count"] = 1
    # Exclude self
    if detect_exclude_self(text):
        result["exclude_self"] = True
    return result


def _try_live_mid(text):
    if "ライブ中" not in text:
        return None
    result = {"text": text}
    score_match = re.search(r"スコア([0-9０-９]+)以下のライブカード", text)
    count_match = re.search(r"([0-9０-９]+)枚以上", text)
    if score_match:
        result["type"] = "card_count_condition"
        result["count"] = 1
        result["operator"] = ">="
        result["card_type"] = "live_card"
        result["location"] = "live_card_zone"
        result["cost_limit"] = as_int(score_match.group(1))
        result["cost_limit_operator"] = "<="
    elif count_match:
        result["type"] = "card_count_condition"
        result["count"] = as_int(count_match.group(1))
        result["operator"] = ">="
        result["card_type"] = "live_card"
        result["temporal"] = "during_live"
        if "ライブ中の" in text:
            result["location"] = "live_card_zone"
    else:
        result["type"] = "temporal_condition"
        result["temporal"] = "during_live"
    if "手札にある" in text:
        result["location"] = "hand"
    elif "ステージにいる" in text:
        result["location"] = "stage"
    # Also extract generic fields (target, location from full patterns, etc.)
    tgt = extract_target(text)
    if tgt and "target" not in result:
        result["target"] = tgt
    loc = extract_location(text)
    if loc and "location" not in result:
        result["location"] = loc
    return result


# ====================================================================
# CONDITION HANDLER REGISTRY (priority-ordered)
# ====================================================================
# Each entry: (name, priority_tier, handler_function).
# Priority tiers match the order in parse_condition's docstring.
# Handlers earlier in the list take precedence over later ones.
# Annotations show representative Japanese text → JSON type produced.
CONDITION_PATTERNS = [
    ConditionPattern("this_turn_opponent_live_success", 1, _try_this_turn_opponent_live_success),
    ConditionPattern("complex", 1, _try_complex),
    ConditionPattern("character_each", 1, _try_character_each),
    ConditionPattern("compound", 1, _try_compound),
    ConditionPattern("distinct", 1, _try_distinct),
    ConditionPattern("dual_distinct", 1, _try_dual_distinct),
    ConditionPattern("state_change", 2, _try_state_change),
    ConditionPattern("or", 2, _try_or),
    ConditionPattern("blade_count", 2, _try_blade_count),
    ConditionPattern("card_count", 3, _try_card_count),
    ConditionPattern("highest_cost_on_stage", 3, _try_highest_cost_on_stage),
    ConditionPattern("cost_override_condition", 3, _try_cost_override_condition),
    ConditionPattern("both", 3, _try_both),
    ConditionPattern("temporal_this_turn", 4, _try_temporal_this_turn),
    # 「自分のカードの効果によってウェイト状態になったとき」 — a STATE CHANGE, not a
    # count. Without this it fell through to a bare `comparison_condition` with
    # `count >= 1` and no type or location, which is VACUOUS: the enclosing
    # `or_condition` was therefore always satisfied, and PL!-pb2-021-N granted its
    # blade even when the member had neither paid a cost nor been waited.
    ConditionPattern("self_became_wait", 3, _try_self_became_wait),
    ConditionPattern("phase_gate", 4, _try_phase_gate),
    ConditionPattern("temporal_turn_phase", 4, _try_temporal_turn_phase),
    ConditionPattern("baton_touch", 4, _try_baton_touch),
    ConditionPattern("temporal_count", 4, _try_temporal_count),
    ConditionPattern("either_target", 5, _try_either_target),
    ConditionPattern("live_success_or_move", 5, _try_live_success_or_move),
    ConditionPattern("appear_or_move", 5, _try_appear_or_move),
    ConditionPattern("movement", 5, _try_movement),
    ConditionPattern("appearance", 5, _try_appearance),
    ConditionPattern("zone_placement", 5, _try_zone_placement),
    ConditionPattern("energy_state", 6, _try_energy_state),
    ConditionPattern("state", 6, _try_state),
    ConditionPattern("revealed", 6, _try_revealed),
    ConditionPattern("opponent_choice", 6, _try_opponent_choice),
    ConditionPattern("unless_pay", 6, _try_unless_pay),
    ConditionPattern("position_change", 7, _try_position_change),
    ConditionPattern("position", 7, _try_position),
    ConditionPattern("ability_filter", 7, _try_ability_filter),
    ConditionPattern("otherwise", 7, _try_otherwise),
    ConditionPattern("zone_card_property", 7, _try_zone_card_property),
    ConditionPattern("heart_possession", 7, _try_heart_possession),
    ConditionPattern("live_mid", 7, _try_live_mid),
]

# Conditions are ordered by TIER, not by list position: tier 1 clauses are the
# whole-sentence shapes, tier 7 the narrow fragments. The table is already in
# tier order, so registration index is the priority and the `tier` argument is
# documentation. (It used to drive `tier * 100 + index`, which silently breaks
# the tiering the moment the table passes 100 rows.)
#
# Rules whose clause shape must beat the whole-sentence handlers append to
# _CONDITION_DISPATCH_ORDER below; register all of them in one pass further
# down, once every handler is defined.
_CONDITION_DISPATCH_ORDER: List[Tuple[str, ConditionPattern]] = [
    (_rule.name, _rule) for _rule in CONDITION_PATTERNS
]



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
_condition_registry = PriorityRegistry("condition_rules")
for _ci, (_name, _rule) in enumerate(_CONDITION_FRONT_PRIORITY + _CONDITION_DISPATCH_ORDER):
    _condition_registry.register(_ci, _name, _rule)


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
    heart = {
        "action": "gain_resource",
        "resource": "heart",
        "heart_colors": ["heart01"],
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
        "text": "ライブ終了時まで、自分のステージにいるすべてのグループのメンバーはheart01を得る",
    }
    return make_conditional_on_optional(
        text,
        shuffle,
        make_sequential({}, [shuffle, heart]),
        condition=condition,
    )


def make_conditional_on_optional(
    text, optional_action, conditional_action, *, negation=False, **extra
):
    """Single constructor for every してもよい/そうしたとき-style container.

    The optionality belongs to the CONTAINER (the player's may-I choice);
    sub-actions keep their own fields untouched. Extra context (condition,
    etc.) rides in via **extra so all builders share one shape contract.
    """
    node = {
        "text": text,
        "action": "conditional_on_optional",
        "optional_action": optional_action,
        "conditional_action": conditional_action,
    }
    if negation:
        node["conditional_negation"] = True
    node.update(extra)
    return node


# Sentinel for "argument not passed" (distinct from None, which several
# sequential producers legitimately pass through). Defined before the builders
# that use it as a default.
_UNSET = object()


# The ONE place a `sequential` node is assembled (F2). A `sequential` used to be
# a bag: 24 producers each decided for themselves which fields ride on the
# wrapper — target/multiple_targets on one, a hoisted condition on another, a
# cleared node adopting a child's shape on a third — so the engine had to
# special-case each producer and nobody could read the shape's contract.
#
# The policy, decided once here:
#
# * Structural fields are `action` + `actions`. Anything else a producer needs
#   on the wrapper arrives through `extras` (today: target /
#   multiple_targets), so "what may a sequential carry" is one readable list.
# * A `condition` — passed here or already on `result` — gates the WHOLE
#   sequence and belongs to the PARENT. A leg keeps its own condition when it
#   gates only that leg. A leg condition IDENTICAL to the parent's is a
#   duplicate hoist and is dropped: the parent gate already covers every leg,
#   and carrying both is what made parent and child disagree about ownership
#   (measured: exactly one card duplicated the gate — PL!SP-pb2-000-DUO ab#1).
def _dedupe_sequential_leg_conditions(result):
    """Drop any leg condition that merely re-states the wrapper's own gate.

    This is the F2 parent-condition ownership policy, split out so it can run
    as a post-pass as well as at build time. A parent condition gates the WHOLE
    sequence, so a leg carrying the identical gate is a duplicate hoist. It has
    to run after every per-field propagation: `_try_per_unit` copies the wrapper
    condition into each leg (to satisfy the per-unit contract) AFTER
    `make_sequential` has already deduped, which is how `PL!SP-pb2-000-DUO` ab#1
    ended up with the gate on the parent and both legs.
    """
    parent_cond = result.get("condition")
    actions = result.get("actions")
    if not isinstance(parent_cond, dict) or not isinstance(actions, list):
        return result
    result["actions"] = [
        {k: v for k, v in leg.items() if not (k == "condition" and v == parent_cond)}
        if isinstance(leg, dict)
        else leg
        for leg in actions
    ]
    return result


def _dedupe_sequential_leg_conditions_tree(effect):
    """Apply the parent-condition dedupe to every sequential in a finished tree.

    Field propagation inside handlers (notably `_try_per_unit`) stamps a
    wrapper's gate onto its legs after the builder ran, so the build-time check
    alone cannot see it. One walk over the assembled effect closes that window;
    it is a no-op on every sequential whose legs carry their own distinct gate
    (the corpus' two-level gates).
    """
    if not isinstance(effect, dict):
        return effect
    for node in iter_dict_nodes(effect):
        if node.get("action") == "sequential":
            _dedupe_sequential_leg_conditions(node)
    return effect


def make_sequential(result, legs, *, condition=_UNSET, extras=None):
    """Attach the sequential wrapper to `result` in place and return it."""
    result["action"] = "sequential"
    result["actions"] = legs
    if condition is not _UNSET:
        result["condition"] = condition
    _dedupe_sequential_leg_conditions(result)
    if extras:
        result.update(extras)
    return result


# --- the shared shape of every 「〜もよい。そうしたとき、〜」 offer ----------
_OPTIONAL_CONSEQUENCE_MARKER = "そうしたとき"


def _split_optional_offer(text):
    """Split 「<optional clause>そうしたとき、<consequence>」.

    Returns (optional_text, consequence_text), or None when `text` is not an
    optional offer. The leading 「、」 on the consequence is dropped here so no
    handler has to remember to strip it.
    """
    if _OPTIONAL_CONSEQUENCE_MARKER not in text:
        return None
    opt_text, _, cons_text = text.partition(_OPTIONAL_CONSEQUENCE_MARKER)
    return opt_text.strip(), cons_text.strip().lstrip("、")


def _count_from_cards(text, default=1):
    """The card count in `text` (枚/人/つ/個/まで), or `default` when unstated.

    Delegates to `extract_count` so 人-counts are not silently read as the
    default; a local `(\\d+)枚` regex used to return `default` for them.
    """
    n = extract_count(text)
    return n if n is not None else default


def _committed(action):
    """`action` with the optional flag cleared — what runs on acceptance."""
    done = dict(action)
    done["optional"] = False
    return done


def _on_accept(optional_action, consequence):
    """The sequential that runs when the player accepts the optional offer."""
    return make_sequential({}, [_committed(optional_action), consequence])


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
        "group_names": ["虹ヶ咲"],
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


# ====================================================================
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
            phrase_match = re.search(rf"『{re.escape(group)}』の{phrase}\d*枚?", text)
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


def _per_unit_gate(result, per_text):
    """Strip a leading gate (場合 / とき、 / 時、) off the per-unit reference,
    parse it onto result["condition"], and return the remaining per_text."""
    # Extract condition from per_text if present
    # Pattern: "条件場合、per_unit_reference" e.g.
    # "自分のセンターエリアに『μ's』のメンバーがいる場合、そのメンバーが持つheart03 2つ"
    cond_part, remaining = split_condition_action(per_text)
    if cond_part and remaining:
        parsed_cond = parse_condition(cond_part)
        if _is_real_condition(parsed_cond):
            result["condition"] = parsed_cond
            per_text = remaining  # Use remaining for per-unit extraction
    # Also check for とき、/時、pattern not inside ライブ終了時まで
    if "condition" not in result:
        for mark in ("とき、", "時、"):
            t_pos = per_text.find(mark)
            if t_pos > 0:
                before = per_text[: t_pos + 2]
                if "ライブ終了時まで" not in before:
                    cond_text = per_text[: t_pos + 2].rstrip("、").strip()
                    remaining = per_text[t_pos + len(mark) :].strip()
                    if cond_text and remaining:
                        cond = parse_condition(cond_text)
                        if _is_real_condition(cond):
                            result["condition"] = cond
                        per_text = remaining
                    break
    # Also check for 時、pattern (any form, kanji) at a position not inside ライブ終了時まで
    if "condition" not in result:
        t_pos = per_text.find("時、")
        if t_pos > 0 and "ライブ終了時まで" not in per_text[: t_pos + 2]:
            cond_text = per_text[: t_pos + 1].strip()  # Include 時
            remaining = per_text[t_pos + 2 :].strip()
            if cond_text and remaining:
                cond = parse_condition(cond_text)
                if _is_real_condition(cond):
                    result["condition"] = cond
                per_text = remaining

    return per_text


def _per_unit_count_type(result, text, per_text):
    """Resolve per_unit_count / per_unit_type from reference + full text."""
    # Plain 「自分のエネルギーN枚につき」 names the ENERGY ZONE as the counted
    # reservoir; N is the GROUP SIZE (a divisor), not a multiplier on the tally.
    # This owns the branch BEFORE the generic 「N枚」 counter below: that counter
    # only records the printed noun 枚, which `_normalize_wire_enums` later maps
    # to `card` (Hand), and the engine would then multiply by N. PL!SP-sd1-001-SD
    # drew 0 at every energy count with an empty hand under that reading (S15).
    energy_group = re.search(
        r"自分のエネルギー\s*([0-9０-９]+)\s*枚(?:につき|ごとに)", text
    )
    if energy_group:
        result["per_unit_count"] = as_int(energy_group.group(1))
        result["per_unit_type"] = "energy"
    else:
        pm = re.search(r"(\d+)(人|枚|つ)(につき|ごとに)", text)
        if pm:
            result["per_unit_count"] = as_int(pm.group(1))
            result["per_unit_type"] = pm.group(2)
            if "ライブ中のカード" in text or "ライブ中のライブカード" in text:
                result["per_unit_type"] = "live_card_zone"
        else:
            # Handle "コストNにつき" (cost-based scaling without explicit counter unit)
            cm = re.search(r"コスト(\d+)(につき|ごとに)", text)
            if cm:
                result["per_unit_count"] = as_int(cm.group(1))
                result["per_unit_type"] = "cost"
            else:
                # Ownership: the keyword loop below is a FALLBACK for clauses whose
                # unit is an unqualified noun (「メンバー1人につき」…). 「このメンバーの
                # コスト5につき」 already resolved to `cost` above; running the loop
                # anyway let 「メンバー」 (first keyword) overwrite it with `member`,
                # which made the engine count stage members instead of the host's
                # cost (PL!HS-bp8-002-P 村野さやか). The numeric コストN reading is
                # strictly more specific than any bare keyword, so it wins.
                for kw, t in [
                    ("メンバー", "member"),
                    ("人", "member"),
                    ("カード", "card"),
                    ("枚", "card"),
                    ("ブレード", "blade"),
                    ("ハート", "heart"),
                    ("スコア", "score"),
                    ("コスト", "cost"),
                ]:
                    if kw in per_text:
                        result["per_unit_type"] = t
                        break

    # "控え室に置いた" (active) / "控え室に置かれた" (passive) = placed in waitroom → count in discard
    if "控え室に置" in per_text:
        result["per_unit_type"] = "discard"

    # "これによって置いたエネルギーカード" = energy cards placed by this effect
    # → count from recently_moved_cards (energy_deck destination)
    if "これによって置いた" in per_text and "エネルギーカード" in per_text:
        result["per_unit_type"] = "energy_deck"

    # 「…のスコアの合計Nにつき」 — the unit is a POINTS total, not a card count.
    # 「合計5」 matches none of the 人/枚/つ/コスト patterns above, so per_unit_count
    # stays at its default of 1 and the effect silently becomes "one blade per card
    # in the zone" regardless of what those cards are worth. The zone the per-unit
    # clause names is unchanged; only the measured quantity differs, so the
    # aggregate is recorded separately from per_unit_type (which stays the zone
    # selector the keyword loop above already resolved).
    score_total = re.search(r"スコアの合計\s*(\d+)", per_text or text)
    if score_total:
        result["per_unit_count"] = as_int(score_total.group(1))
        result["per_unit_aggregate"] = "score"

    # 「元々持つハートの数がNつ以下/つ以上」 — a bound on a card's PRINTED heart
    # total. The phrase is only ever about printed hearts, so it always pairs with
    # original_value and needs no current-heart counterpart.
    heart_total = re.search(r"ハートの数が\s*(\d+)\s*(つ|個)?\s*(以下|以上|より多い|より少ない)", per_text or text)
    if heart_total:
        result["heart_total_limit"] = as_int(heart_total.group(1))
        result["heart_total_operator"] = {
            "以下": "<=",
            "以上": ">=",
            "より多い": ">",
            "より少ない": "<",
        }[heart_total.group(3)]


def _per_unit_filters(result, text, per_text):
    """Filter fields from the per-unit reference: excluded/included groups,
    counted heart colors, distinct, card_property, exclude_self, cost_limit,
    timing_condition, state, this-cost-waited source, target, card_type,
    location."""
    # Check for excluded groups: 『group』以外
    exc_gns = re.findall(r"『([^』]+)』以外", per_text)
    if exc_gns:
        result["exclude_group_names"] = exc_gns
    # Extract exclude_heart_colors from per_text
    # Pattern: "{{heart_01.png|heart01}}と{{heart_06.png|heart06}}以外の色のハートを持つ"
    if "以外" in per_text:
        before_igai = per_text.split("以外")[0]
        excluded = _heart_ref_ids(before_igai, unique=True)
        if excluded:
            result["exclude_heart_colors"] = excluded
    # Extract included groups only (groups NOT followed by 以外)
    remaining_per_text = re.sub(r"『[^』]+』以外", "", per_text)
    gm = re.search(r"『([^』]+)』", remaining_per_text)
    if gm:
        result["group_names"] = [gm.group(1)]
    # Extract heart colors from per_text for per-unit counting (e.g. heart03 from "そのメンバーが持つ{{heart_03.png|heart03}}2つ")
    # Exclude heart colors in exclusion patterns (e.g. "heart01とheart06以外の色" — those are excluded colors, not counted)
    counted_colors = _counted_per_unit_colors(per_text)
    if counted_colors:
        result["per_unit_heart_colors"] = counted_colors

    if "名前の異なる" in per_text or "カード名の異なる" in per_text:
        result["distinct"] = "card_name"

    # Extract card_property from per_text (e.g. "ブレードハートを持たない")
    if "ブレードハートを持たない" in per_text:
        result["card_property"] = "has_blade_heart"
        result["negation"] = True
    elif "ブレードハートを持つ" in per_text:
        result["card_property"] = "has_blade_heart"

    # Extract exclude_self from per_text ("other" self-referential patterns). All the
    # forms it used to enumerate inline are now in detect_exclude_self.
    if detect_exclude_self(per_text):
        result["exclude_self"] = True

    # Extract cost_limit from per-text (e.g., "コスト4以上")
    cl = extract_cost_limit(per_text)
    if cl:
        result["cost_limit"] = cl
        op = extract_operator(per_text)
        if op:
            result["cost_limit_operator"] = op

    if "このターン中に登場" in per_text and "エリアを移動した" in per_text:
        result["timing_condition"] = "appeared_or_moved_this_turn"
    elif "このターン中に登場" in per_text:
        result["timing_condition"] = "appeared_this_turn"
    elif "エリアを移動した" in per_text:
        result["timing_condition"] = "moved_this_turn"

    if "ウェイト状態" in per_text:
        result["state"] = "wait"
    elif "アクティブ状態" in per_text:
        result["state"] = "active"

    # Issue 15: 「これにより…ウェイト（状態）にしたメンバー1人につき」 counts
    # members newly waited BY THIS ABILITY'S COST, not all currently-waited
    # members on stage (Q183). The engine resolves this via the cost-wait
    # tracker (GameState::last_cost_waited_members) instead of a stage scan.
    if (
        "これにより" in text
        and ("ウェイト状態にした" in per_text or "ウェイトにした" in per_text)
    ):
        result["per_unit_source"] = "this_cost_waited"

    # Extract target from per_text
    tgt = extract_target(per_text)
    if tgt:
        result["target"] = tgt

    # Extract card_type from per_text
    if "エネルギーカード" in per_text:
        result["card_type"] = "energy_card"
    elif "メンバーカード" in per_text:
        result["card_type"] = "member_card"
    # "そのメンバー" (that member) targets a stage member, not energy cards.
    # Override card_type to member_card for targeting — per_unit counting
    # uses per_unit_type (e.g. "energy_deck") independently.
    if per_text.startswith("そのメンバー"):
        result["card_type"] = "member_card"

    for kw, loc in [
        ("成功ライブカード置き場にある", "success_live_zone"),
        ("メンバーの下に置かれている", "under_member"),
        ("メンバーの下にある", "under_member"),
        ("ステージにいる", "stage"),
        ("控え室にある", "discard"),
        ("ライブカード置き場にある", "live_card_zone"),
        ("手札にある", "hand"),
        ("デッキにある", "deck"),
    ]:
        if kw in per_text:
            result["location"] = loc
            break


def _try_per_unit(text):
    # Defer to the choice handler for the REPEATABLE choice pattern. The marker
    # 「以下からつを選ぶ」 on its own does not justify taking over: on a plain one-shot
    # choice the per-unit reading of an option is the better shape —
    # PL!S-bp3-024-L (Deep Resonance) loses option 0's member-selection target when
    # the choice handler wins. What makes PL!-pb2-016-P＋ different is
    # 「同じ選択肢を2回以上選んでもいい」: the same option may be taken repeatedly, so the three
    # bulleted options ARE the whole effect and must not be read as a per-unit clause
    # (which collapsed all three into one mashed-together draw_card).
    if CHOICE_MARKER in text and "同じ選択肢" in text:
        return None

    """Check for per-unit scaling (Xにつき) effects."""
    excludes = (
        "各グループ名につき",
        "グループ名につき",
        "グループ名",
        "グループ名1種類につき",
    )
    if not ("につき" in text or "ごとに" in text):
        return None
    if any(e in text for e in excludes):
        return None
    if "この能力を起動するためのコストは" in text:
        return None
    if "コストは" in text and ("減る" in text or "少なくなる" in text):
        return None

    m = re.search(r"(.+?)(につき|ごとに)", text)
    if not m:
        return None
    per_text = m.group(1).strip()
    # If per_text contains a sentence boundary (。), the structure is likely
    # "choice/action。per_unit_effect" — defer to sequential/choice handlers
    if "。" in per_text:
        return None
    result = {"text": text, "per_unit": True}

    per_text = _per_unit_gate(result, per_text)

    # Extract duration from per_text (e.g., "ライブ終了時まで、カード1枚につき")
    per_text, duration = _strip_duration_prefix(per_text)
    if duration:
        result["duration"] = duration

    _per_unit_count_type(result, text, per_text)
    _per_unit_filters(result, text, per_text)

    action_text = text.split("につき", 1)[1].strip().lstrip("、")

    # A per-unit effect can itself chain two actions. その後 is left to
    # _try_per_unit_sono_ato below, or its conditional tail would be shredded
    # into bogus per-comma actions.
    if "、" in action_text and "し" in action_text and "その後" not in action_text:
        actions = _per_unit_comma_chain(result, action_text)
        if actions:
            return make_sequential({"text": text}, actions)
    if "して" in action_text:
        steps = _per_unit_te_form_chain(result, action_text)
        if steps:
            return make_sequential({"text": text}, steps)

    action = parse_action(action_text)
    # Per-unit look-and-select (「…1人につき、デッキの上からN枚見る。
    # その中から1枚を手札に加える。残りを控え室に置く。」
    # PL!S-pb2-015-P＋): the generic move_cards reading drops the look
    # entirely (and never executes). Rebuild the look_and_select node
    # and carry the per-unit fields onto both legs.
    if (
        action.get("action") == "move_cards"
        and action.get("source") == "deck_top"
        and "その中から" in action_text
        and "見る" in action_text
    ):
        look_sel = _try_look_and_select(action_text)
        if look_sel and look_sel.get("action") == "look_and_select":
            look_action = look_sel.get("look_action") or {}
            for k in (
                "per_unit",
                "per_unit_count",
                "per_unit_type",
                "per_unit_aggregate",
                "distinct",
                "state",
                "location",
                "group_names",
                "exclude_self",
            ):
                if k in result:
                    look_action[k] = result[k]
            action = look_sel
    _propagate(result, action)
    # Propagate resource_icon_count from the parsed action back to result,
    # so it reaches sub-actions via the sequential propagation below.
    if (
        "resource_icon_count" not in result
        and action.get("count")
        and action.get("action") in ("gain_resource", "gain_heart")
    ):
        result["resource_icon_count"] = action["count"]
    # When action is a sequential, propagate per-unit config into each sub-action
    # so the engine can resolve per-unit counts for each sub-action individually.
    if action.get("action") == "sequential":
        steps = action.get("actions", [])
        for sub in steps:
            _propagate(result, sub, skip_existing=True)
        _share_discard_per_unit_type(
            steps, next((s for s in steps if s.get("per_unit_type")), None)
        )

    # Detect cost reduction per unit patterns (コストが～につき～少なくなる/減る)
    if (
        action.get("action") == "custom"
        and result.get("location") == "hand"
        and result.get("per_unit_type") in ("member", "人", "枚")
    ):
        if "少なくなる" in action_text or "減る" in action_text:
            action["action"] = "modify_cost"
            action["operation"] = "subtract"

    if "その後" in action_text:
        return _per_unit_sono_ato(result, text, action_text)

    # Issue 15: Extract per_unit_source from "これにより控え室に置いた" patterns
    if "これにより" in text and ("置いた" in text or "置かれた" in text):
        action["per_unit_source"] = "previous_moved_cards"
    # Issue 15: Extract max_repeats from "N枚/回/つまでしか" patterns
    max_m = _MAX_REPEATS_RE.search(text)
    if max_m:
        action["max_repeats"] = as_int(max_m.group(1))

    action["text"] = text
    return action


# 「N(枚|回|つ)までしか」 — a cap on how many times an effect may repeat.
_MAX_REPEATS_RE = re.compile(r"(\d+)(?:枚|回|つ)?までしか")


def _icon_pair_colors(text):
    """The heart colours `text` names, from the two-capture icon form."""
    return sorted({f"heart{m.zfill(2)}" for _, m in re.findall(HEART_ICON_PAIR, text)})


def _counted_per_unit_colors(per_text):
    """The heart colours a 「〜につき」 clause counts, excluding 「以外」 ones.

    「heart01とheart06以外の色」 names two colours it does NOT count, so the
    colours before 以外 are dropped rather than counted.
    """
    colors = _icon_pair_colors(per_text)
    if not colors:
        return []
    excluded = (
        set(_icon_pair_colors(per_text.split("以外")[0]))
        if "以外" in per_text
        else set()
    )
    return [colour for colour in colors if colour not in excluded]


def _per_unit_comma_chain(result, action_text):
    """「Aし、B」 split on commas — a per-unit effect chaining two actions."""
    parts = [part.strip().rstrip("、") for part in action_text.split("、")]
    if len(parts) < 2 or "し" not in parts[0]:
        return None
    actions = []
    for part in parts:
        parsed = parse_action(part)
        if _is_real_action(parsed):
            _propagate(result, parsed)
            actions.append(parsed)
    return actions if len(actions) >= 2 else None


def _per_unit_te_form_chain(result, action_text):
    """「AしてB」 — the same chain with no comma (コストを+4してheart05を得る)."""
    index = action_text.find("して")
    left = action_text[:index].rstrip()
    right = action_text[index + 2 :].strip().lstrip("、")
    if not left or not right:
        return None
    steps = [parse_action(left), parse_action(right)]
    if any(step.get("action", "custom") in _INERT_ACTIONS for step in steps):
        return None
    for step in steps:
        _propagate(result, step)
    return steps


def _share_discard_per_unit_type(steps, first):
    """Give later per-unit steps the first step's discard-based counting.

    When the first per-unit step counts from the discard (a card replaced by a
    baton touch → placed in the waitroom), the later ones are counting the same
    set of cards.
    """
    if first is None or first.get("per_unit_type") != "discard":
        return
    for sub in steps:
        if (
            sub is not first
            and sub.get("per_unit")
            and sub.get("per_unit_type") in ("member", "枚")
        ):
            sub["per_unit_type"] = "discard"


def _per_unit_sono_ato(result, text, action_text):
    """「…」 then 「その後、Y」 — the per-unit effect plus its tail.

    The tail is a whole sentence and is often conditional
    ("…が9以上の場合、スコアを+1する"), so it is parsed as an effect: parse_action
    would misread the condition fragment as a bogus action of its own.
    """
    before, _, tail_text = action_text.partition("その後")
    head_text = before.strip()
    tail_text = tail_text.strip().lstrip("、")
    # A "。" inside the head means another per-unit（につき) clause follows, so
    # the head is a compound of sub-effects (e.g. reveal + per-unit score).
    compound = "。" in head_text
    if compound:
        steps = [
            parsed
            for parsed in (
                parse_effect(part.strip())
                for part in head_text.split("。")
                if part.strip()
            )
            if _is_real_action(parsed) or parsed.get("actions")
        ]
        for step in steps:
            _propagate(result, step, skip_existing=True)
        if len(steps) >= 2:
            head = make_sequential({}, steps)
        elif len(steps) == 1 and steps[0].get("action") == "sequential":
            # One "。"-sentence that itself parsed as a nested sequential
            # (e.g. "A減らし、B増やす" → two mrh actions). Use it directly rather
            # than re-parsing the whole head, which would collapse it into one
            # wrong action.
            head = steps[0]
        else:
            head = parse_action(head_text)
    else:
        head = parse_action(head_text)
    _propagate(result, head, skip_existing=compound)
    tail = parse_effect(tail_text)
    if tail.get("action") == "custom":
        tail = parse_action(tail_text)
    return make_sequential({"text": text}, [head, tail])


_PROPAGATE_FIELDS = (
    "per_unit",
    "per_unit_count",
    "per_unit_type",
    "per_unit_aggregate",
    "per_unit_heart_colors",
    "heart_total_limit",
    "heart_total_operator",
    "per_unit_source",
    "card_type",
    "group_names",
    "exclude_group_names",
    "exclude_heart_colors",
    "distinct",
    "timing_condition",
    "state",
    "location",
    "cost_limit",
    "cost_limit_operator",
    "duration",
    "condition",
    "target",
    "exclude_self",
    "card_property",
    "negation",
    "resource_icon_count",
)


def _propagate(src, dst, skip_existing=False):
    """Copy common per-unit fields from src to dst.

    If skip_existing is True, only copy fields not already present in dst.
    """
    for k in _PROPAGATE_FIELDS:
        if k not in src or (skip_existing and k in dst):
            continue
        if k in ("group_names", "exclude_group_names"):
            own_text = str(dst.get("text", ""))
            groups = src[k] or []
            if (
                not any(str(group) in own_text for group in groups)
                and not dst.get("per_unit")
                and not dst.get("per_unit_type")
            ):
                continue
        dst[k] = src[k]


_try_yell_source_modifier = EffectPattern(
    condition=lambda t: "エール" in t
    and "代わりに" in t
    and "行う" in t
    and ("デッキの上から" in t or "デッキの下から" in t)
    and re.search(r"エール.*?代わりに.*?(デッキの[上下]から|山札の[上下]から).*?行う", t)
    is not None,
    action="modify_yell_source",
    setter=lambda t, r: r.update(
        {
            "yell_source": "deck_bottom"
            if "デッキの下から" in t or "山札の下から" in t
            else "deck_top"
        }
    ),
)


def _try_activation_history_tiers(text):
    """このターン…アクティブにしていた場合 tiers (Q203 Cara Tesoro).

    「このターン、自分の『G』のカードの効果によってウェイト状態の自分の
    エネルギーをアクティブにしていた場合、E1。さらに、…メンバーもアクティブに
    していた場合、代わりにE2。」

    The clauses are HISTORICAL conditions over this turn's activations — not
    state checks. Emitted as from/to state_change conditions with turn scope
    and source-group attribution; the engine evaluates them against
    GameState::turn_state_changes (see evaluate_state_change_condition).
    """
    if "アクティブにしていた場合" not in text or "さらに" not in text:
        return None

    def activation_cond(clause):
        gm = re.search(r"『([^』]+)』のカードの効果によって", clause)
        kind = "energy_card" if "エネルギー" in clause else "member_card"
        body = clause if clause.startswith("このターン") else "このターン、" + clause
        cond = {
            "type": "state_condition",
            "state": "active",
            "from_state": "wait",
            "to_state": "active",
            "temporal": "this_turn",
            "card_type": kind,
            "target": "self",
            "text": body,
        }
        if gm:
            cond["group_names"] = [gm.group(1)]
        else:
            return None
        return cond

    parts = [p.strip() for p in text.split("。") if p.strip()]
    if len(parts) < 2 or "さらに" not in parts[1]:
        return None

    m1 = re.match(r"^(.*?アクティブにしていた場合)、?(.*)$", parts[0])
    if not m1:
        return None
    cond1 = activation_cond(m1.group(1))
    if cond1 is None:
        return None
    effect1_text = m1.group(2).strip().lstrip("、")
    e1 = parse_effect(effect1_text)
    if e1.get("action") in ("custom", "do_nothing", None):
        return None

    second = parts[1]
    if second.startswith("さらに、"):
        second = second[len("さらに、"):]
    elif second.startswith("さらに"):
        second = second[len("さらに"):]
    m2 = re.match(r"^(.*?アクティブにしていた場合)、?(.*)$", second)
    if not m2:
        return None
    cond2 = activation_cond(m2.group(1))
    if cond2 is None:
        return None
    effect2_text = m2.group(2).strip().lstrip("、")
    if effect2_text.startswith("代わりに"):
        effect2_text = effect2_text[len("代わりに"):]
    e2 = parse_effect(effect2_text)
    if e2.get("action") in ("custom", "do_nothing", None):
        return None

    # Tier 2 requires BOTH activations: energy AND member.
    return {
        "text": text,
        "action": "conditional_alternative",
        "condition": cond1,
        "primary_effect": dict(e1, text=effect1_text),
        "alternative_condition": {
            "type": "compound",
            "operator": "and",
            "conditions": [cond1, cond2],
            "text": "さらに、" + m2.group(1),
        },
        "alternative_effect": dict(e2, text=effect2_text),
    }


def _try_energy_ahead_alternative(text):
    """〜置いてもよい。そうしたとき、相手のエネルギーが自分よりN1枚多い場合、E1。
    N2枚以上多い場合、代わりにE2。 — tiered relative-energy alternative
    (bp7-023-L family). The optional move gates the tiered comparison:
    「そうしたとき」 means E1/E2 only apply if the move was made."""
    if "そうしたとき" not in text or "相手のエネルギーが自分より" not in text:
        return None
    pre, sep, rest = text.partition("そうしたとき、")
    if not sep:
        return None
    m = re.search(
        r"相手のエネルギーが自分より(\d+)枚多い場合、([^。]+)。(\d+)枚以上多い場合、代わりに([^。]+)",
        rest,
    )
    if not m:
        return None
    n1, eff1_text, n2, eff2_text = m.group(1), m.group(2), m.group(3), m.group(4)
    move_text = pre.strip().rstrip("。")
    ct, at = split_condition_action(move_text)
    move = parse_action(at or move_text)
    if not isinstance(move, dict):
        return None
    primary = parse_action(eff1_text)
    alternative = parse_action(eff2_text)
    if not isinstance(primary, dict) or not isinstance(alternative, dict):
        return None
    inner = {
        "text": "そうしたとき、" + m.group(0),
        "action": "conditional_alternative",
        "condition": {
            "type": "comparison_condition",
            "comparison_type": "energy_relative",
            "count": as_int(n1),
            "operator": "==",
            "target": "self",
            "text": f"相手のエネルギーが自分より{n1}枚多い場合",
        },
        "primary_effect": primary,
        "alternative_condition": {
            "type": "comparison_condition",
            "comparison_type": "energy_relative",
            "count": as_int(n2),
            "operator": ">=",
            "target": "self",
            "text": f"{n2}枚以上多い場合",
        },
        "alternative_effect": alternative,
    }
    result = make_sequential({"text": text}, [move, inner])
    if ct:
        cond = parse_condition(ct)
        if _is_real_condition(cond):
            result["condition"] = cond
    return result


def _try_cost_set_from_reference(text):
    """「…を選ぶ。ライブ終了時まで、このメンバーのコストは、選んだメンバーが
    元々持つコストよりN低い/高い値に等しくなる。これによりこのカードのコストが
    M以上になった場合、…を得る。」 — cost mirror from a selected member plus an
    optional threshold followup (bp5-005-R 徒町小鈴 family)."""
    key = "のコストは、選んだメンバーが元々持つコストより"
    if key not in text:
        return None
    head, sep, tail = text.partition("これにより")
    m = re.search(
        r"^(?P<sel>[^。]*を選ぶ)。"
        r"(?P<dur>ライブ終了時まで|このターン中)?、?"
        r"この(?:メンバー|カード)のコストは、"
        r"選んだメンバーが元々持つコストより(?P<n>\d+)(?P<dir>低い|高い)値に等しくなる",
        head.strip(),
    )
    if not m:
        return None
    select_part = parse_action(m.group("sel"))
    if not isinstance(select_part, dict):
        return None
    n = as_int(m.group("n"))
    offset = -n if m.group("dir") == "低い" else n
    dur_txt = m.group("dur") or "ライブ終了時まで"
    duration = "live_end" if "ライブ" in dur_txt else "this_turn"
    modify = {
        "action": "modify_cost",
        "operation": "set_from_reference",
        "cost_reference": "previous_moved_card",
        "cost_offset": offset,
        "duration": duration,
        "card_type": "member_card",
        "target": "self",
        "text": m.group(0)[len(m.group("sel")) + 1 :],
    }
    result = {
        "action": "conditional_on_result",
        "primary_effect": make_sequential({}, [select_part, modify]),
    }
    if sep:
        mt = re.match(r"このカードのコストが(\d+)以上になった場合、(.*)", tail.strip().rstrip("。"))
        if mt:
            result["result_condition"] = {
                "type": "comparison_condition",
                "comparison_type": "cost",
                # Explicit subject marker: compare THE ACTIVATING CARD's current
                # effective cost. Distinguishes from Rina-style 「合計コストがN」
                # conditions (no location), which sum moved-card costs.
                "location": "activating_card",
                "count": as_int(mt.group(1)),
                "operator": ">=",
                "target": "self",
                "text": f"これによりこのカードのコストが{mt.group(1)}以上になった場合",
            }
            followup = parse_action(mt.group(2))
            if isinstance(followup, dict):
                result["followup_action"] = followup
    return result


# Context a shorthand secondary condition cannot state for itself and has to
# borrow from the main one: a clause like 「2枚以上いる場合」 names no zone, no
# group and no position, so without this the engine would evaluate it against
# the whole board.
#
# The 「両方」 form additionally borrows the main condition's allowed `values`;
# the 「N枚以上」 form does not. The two tuples are listed separately and in
# this order deliberately — they are the insertion order of keys in the
# emitted JSON, so normalising them would change the generated file.
_ALT_INHERITED_KEYS = (
    "location",
    "group_names",
    "target",
    "position",
    "distinct",
    "card_type",
    "card_property",
    "negation",
    "ability_filter",
    "cost_limit",
    "cost_limit_operator",
)
_ALT_INHERITED_KEYS_WITH_VALUES = (
    "location",
    "group_names",
    "target",
    "position",
    "values",
    "distinct",
    "card_type",
    "card_property",
    "negation",
    "ability_filter",
    "cost_limit",
    "cost_limit_operator",
)


def _inherit_condition_context(result, alt_cond, keys=_ALT_INHERITED_KEYS):
    """Let a shorthand secondary condition borrow context from the main one."""
    main_cond = result.get("condition")
    if not main_cond:
        return
    for key in keys:
        if key in main_cond and key not in alt_cond:
            alt_cond[key] = main_cond[key]


def _try_conditional_alternative(text):
    """代わりに — conditional alternative effects."""
    if ALTERNATIVE_MARKER not in text:
        return None
    # If choice marker is present before the alternative marker,
    # the choice handler should handle this text instead
    if CHOICE_MARKER in text and text.find(CHOICE_MARKER) < text.find(
        ALTERNATIVE_MARKER
    ):
        return None
    # If 代わりに is inside quoted text that ends with 」を得る (gain_ability
    # pattern), skip — the inline gain_ability handler in parse_action will
    # process it and the inner effect will be parsed from the quoted text.
    alt_pos = text.find(ALTERNATIVE_MARKER)
    qs = text.rfind("「", 0, alt_pos)
    qe = text.find("」", qs) if qs >= 0 else -1
    if qs >= 0 and qe >= 0 and alt_pos > qs and alt_pos < qe:
        after = text[qe + 1 :].strip()
        if after.startswith("を得る") or after.startswith("を得る。"):
            return None
    parts = text.split(ALTERNATIVE_MARKER, 1)
    if len(parts) != 2:
        return None
    primary_text = parts[0].strip()
    result = {
        "text": text,
        "action": "conditional_alternative",
        "alternative_effect": parse_action(parts[1].strip()),
    }
    ct, at = split_condition_action(primary_text)
    if ct:
        if "成功ライブカード置き場に置く" in ct:
            result["condition"] = {
                "type": "location_condition",
                "location": "success_live_card_zone",
                "card_type": "live_card",
                "text": ct,
            }
            # The alternative replaces the original placement, so it lands in
            # the SAME zone. Without an explicit destination the engine's move
            # would have nowhere to put the card.
            alt = result.get("alternative_effect")
            if isinstance(alt, dict) and not alt.get("destination"):
                alt["destination"] = "success_live_zone"
        else:
            cond = parse_condition(ct)
            if _is_real_condition(cond):
                result["condition"] = cond
    if at:
        # Check for secondary condition in action text (e.g. "2枚以上いる場合")
        # This handles the "代わりに" (instead of) pattern where a stricter
        # tiered condition qualifies the alternative effect.
        # Also handle "それらが両方ある場合" (both exist) pattern.
        if "両方" in at:
            sec_text = "それらが両方ある場合"
            alt_cond = parse_condition(sec_text)
            if _is_real_condition(alt_cond):
                _inherit_condition_context(
                    result, alt_cond, _ALT_INHERITED_KEYS_WITH_VALUES
                )
                result["alternative_condition"] = alt_cond
            at = at.replace(sec_text, "").strip().strip("、").strip()
        secondary_m = re.search(r"([^、。]*\d+)枚以上[いあ]る場合", at)
        if secondary_m:
            sec_text = secondary_m.group(0)
            alt_cond = parse_condition(sec_text)
            if _is_real_condition(alt_cond):
                # Inherit location/group/position context from the main condition
                # since the secondary text ("2枚以上ある場合") omits the zone/group
                _inherit_condition_context(result, alt_cond)
                result["alternative_condition"] = alt_cond
            at = at.replace(sec_text, "").strip().strip("、").strip()
        result["primary_effect"] = parse_action(at)
    # When an alternative_condition exists, the base "N枚" in the primary
    # condition means "at least N" (not exactly N), since a stricter tier
    # overrides it.  Change operator from "=" to ">=".
    if "alternative_condition" in result and "condition" in result:
        cond = result["condition"]
        if cond.get("operator") == "=" and cond.get("type") == "card_count_condition":
            cond["operator"] = ">="
    return result


def _character_gain(eff, resource, count, heart_color=None):
    """A 「「X」N人は…を得る」 clause resolved to a gain_resource action.

    `heart_color` goes directly after `resource` because that is where the
    emitted JSON has always put it; appending it at the end would reorder keys
    in the generated file.
    """
    action = {"action": "gain_resource", "resource": resource}
    if heart_color:
        action["heart_color"] = heart_color
    action.update(
        {
            "count": count,
            "characters": [eff["character"]],
            "card_type": "member_card",
            "target": "self",
            "target_count": eff["count"],
        }
    )
    return action


def _try_character_specific(text):
    """「X」N人はYを、「Z」N人はWを得る — character-specific effects."""
    m = re.search(r"「([^」]+)」\d+人は(.+?)を、「([^」]+)」\d+人は(.+?)を得る", text)
    if not m:
        return None
    effects = []
    for part in text.split("、"):
        pm = re.search(r"「([^」]+)」(\d+)人は(.+?)を得る", part) or re.search(
            r"「([^」]+)」(\d+)人は(.+?)を", part
        )
        if pm:
            effects.append(
                {
                    "character": pm.group(1),
                    "count": as_int(pm.group(2)),
                    "resources": pm.group(3),
                }
            )
    if effects:
        # Build gain_resource actions per character, then group by character
        per_char_actions = []
        for eff in effects:
            char_acts = []
            resources_text = eff["resources"]
            heart_m = re.search(HEART_REF, resources_text)
            blade_count = resources_text.count("icon_blade.png")
            heart_color = heart_id(heart_m.group(1)) if heart_m else None
            if blade_count > 0:
                char_acts.append(
                    _character_gain(eff, "blade", blade_count)
                )
            if heart_color:
                char_acts.append(
                    _character_gain(eff, "heart", 1, heart_color=heart_color)
                )
            if len(char_acts) == 1:
                per_char_actions.append(char_acts[0])
            else:
                per_char_actions.extend(char_acts)
        if len(per_char_actions) == 1:
            result = per_char_actions[0]
        else:
            result = make_sequential({}, per_char_actions)
        return result
    return None


def _try_activation_suffix(text):
    """この能力は～場合のみ起動できる/発動する — activation condition at text end."""
    m = re.search(r"この能力は、(.+?)場合のみ(?:起動できる|発動する)", text)
    if not m:
        return None
    suffix = m.group(0).split("場合のみ")[-1]
    cond_text = "この能力は、" + m.group(1).strip() + "場合のみ" + suffix
    action_text = text.replace(cond_text, "").strip().rstrip("。")
    action = parse_effect(action_text)
    result = {"text": text}
    result.update(action)
    cond_parsed = parse_condition(m.group(1).strip() + "場合")
    if _is_real_condition(cond_parsed):
        result["activation_condition_parsed"] = cond_parsed
    return result


def _make_cost_mod_action(text_part, operation="decrease"):
    """Build a modify_cost action dict from text."""
    a = parse_action(text_part)
    a["action"] = "modify_cost"
    a["operation"] = operation
    ic = text_part.count(ENERGY_ICON)
    if ic > 0:
        a["count"] = ic
    if "グループ名" in text_part and "につき" in text_part:
        a["per_unit"] = True
        a["per_unit_type"] = "group_name"
        cm = re.search(r"(\d+)種類", text_part)
        if cm:
            a["per_unit_count"] = as_int(cm.group(1))
    return a


def _try_cost_modification(text):
    """コストは～につき～減る — cost modification with per-unit scaling.
    Handles: "action。コストは～につき～減る" (sequential) and
    "この能力を起動するためのコストは～につき～減る" (flat modify_cost)."""
    energy_count = text.count(ENERGY_ICON)
    cost_prefixes = ("コストは", "この能力を起動するためのコストは")
    if not any(p in text for p in cost_prefixes):
        return None
    # ver.1.09 (PL!N-bp8-005): the increase direction (「1枚につき、1増える」)
    # is the mirror of the reduction one — same per-unit shape, operation=add.
    increase = ("増える" in text or "増やす" in text)
    if "につき" not in text or (not increase and "減る" not in text and "少なくなる" not in text):
        return None
    if "。" in text:
        parts = text.split("。", 1)
        if len(parts) == 2:
            first, second = parts[0].strip(), parts[1].strip()
            if any(p in second for p in cost_prefixes):
                op = "subtract"
                # Parse the first part as the main effect and the second as a
                # modify_cost modifier, then combine them as sequential so both
                # are preserved in the output.
                main_effect = parse_effect(first)
                cost_mod = _make_cost_mod_action(second, op)
                if main_effect and main_effect.get("action", "custom") not in (
                    "custom",
                    "do_nothing",
                ):
                    return make_sequential(
                        {"text": text}, [main_effect, cost_mod]
                    )
                # Fallback: if main effect didn't parse, return just cost mod
                return _make_cost_mod_action(second, op)
    value_match = re.search(r"(\d+)(少なくなる|減る|増える|増やす)", text)
    value = as_int(value_match.group(1)) if value_match else energy_count
    result = {
        "action": "modify_cost",
        "operation": "add" if increase else "subtract",
        "text": text,
        "value": value,
    }
    # Location: "手札にある" → hand, and emit a condition so the engine
    # only activates this effect when the card is actually in hand.
    if "手札" in text:
        result["location"] = "hand"
        if "手札にある" in text or "手札にいる" in text:
            result["condition"] = {
                "type": "location_condition",
                "location": "hand",
                "card_type": "member_card",
                "target": "self",
                "text": "手札にある",
            }
    # Exclude self. Uses the shared detector so this site cannot invent exclude_self for a
    # 『X』以外 group exclusion the way a bare `"以外" in text` test did, and cannot miss
    # これを除く the way that same test did.
    if detect_exclude_self(text):
        result["exclude_self"] = True
    # Per-unit scaling: "X枚につき" or "X人につき"
    unit_match = re.search(r"(\d+)(枚|人)につき", text)
    if unit_match:
        result["per_unit"] = True
        result["per_unit_count"] = as_int(unit_match.group(1))
        result["per_unit_type"] = unit_match.group(2)
        # Detect when per-unit count targets stage members
        # (「ステージにいる...メンバー」) vs the effect's location
        # (e.g. "手札にある" → hand).
        if "ステージ" in text:
            result["per_unit_location"] = "stage"
        # ver.1.09 (PL!N-bp8-005): 「自分のエネルギーデッキのカード1枚につき」
        # counts the ENERGY DECK, not the effect's own location (hand).
        if "エネルギーデッキ" in text:
            result["per_unit_location"] = "energy_deck"
    return result


def _answer_choice_options(text):
    options = []
    for segment in re.split(r"(?=回答が)", text):
        segment = segment.strip()
        if not segment.startswith("回答が"):
            continue
        index = segment.find("場合、")
        if index == -1:
            continue
        answers_text = segment[len("回答が") : index].strip()
        action_text = segment[index + len("場合、") :].strip().rstrip("。")
        if not answers_text or not action_text:
            continue
        answers = [
            answer.strip().rstrip("の")
            for answer in answers_text.split("か")
            if answer.strip()
        ]
        action = parse_action(action_text)
        action["answers"] = answers
        options.append(action)
    return options


def _set_answer_choice(text, result):
    question_match = re.search(r"(.+?)(?=回答が)", text, re.DOTALL)
    if question_match:
        question = re.sub(r"[\n。]+$", "", question_match.group(1).strip())
        if question:
            result["question"] = question
    result["options"] = _answer_choice_options(text)
    result["choice_maker"] = "opponent"


def _matches_answer_choice(text):
    return "回答が" in text and bool(_answer_choice_options(text))


_try_answer_choice = EffectPattern(
    condition=_matches_answer_choice,
    action="choice",
    defaults={"choice_type": "answer_based"},
    setter=_set_answer_choice,
)


def _finish_each_time(text, trigger_text, sub):
    """Set each_time metadata and merge the 〜たび trigger condition into `sub`."""
    sub["trigger_type"] = "each_time"
    sub["text"] = text
    # Parse the trigger condition text
    trigger_cond = None
    if "か、" in trigger_text:
        or_cond = _try_or(trigger_text)
        if or_cond:
            trigger_cond = or_cond
    if trigger_cond is None:
        trigger_cond = parse_condition(trigger_text)
    if _is_real_condition(trigger_cond):
        if (
            trigger_cond.get("type") == "card_count_condition"
            and trigger_cond.get("location") in ("discard",)
            and "source" not in trigger_cond
        ):
            trigger_cond["source"] = "preceding_moved"
            if "destination" not in trigger_cond:
                trigger_cond["destination"] = trigger_cond.pop("location")
        # Merge into condition (previously trigger_condition — unified).
        # If condition already exists (from the action part), combine via compound AND.
        existing = sub.get("condition")
        if existing and isinstance(existing, dict):
            sub["condition"] = {
                "type": "compound",
                "operator": "and",
                "conditions": [existing, trigger_cond],
                "text": existing.get("text", "")
                + "、かつ、"
                + trigger_cond.get("text", ""),
            }
        else:
            sub["condition"] = trigger_cond
    return sub


def _try_each_time(text):
    """たび／〜能力が解決したとき — each-time triggers."""
    # Resolution watchers: 「（…メンバーの）X能力が解決したとき/解決するたび」.
    # The trigger clause is everything up to the marker's tense suffix;
    # したとき and するたび are equivalent triggering shapes (any per-turn
    # cap comes from ターン1回, parsed separately).
    if ABILITY_RESOLVE_MARKER in text:
        m = re.search(r"([^。、]*能力が解決(?:したとき|するたび))(?:、|$)", text)
        if m:
            rest = text[m.end() :].strip()
            sub = parse_effect(rest)
            if sub:
                # The trigger clause's positional qualifier (「センターエリアに
                # いる…」) describes WHERE THE RESOLVER SITS, not where the
                # effect moves anything. It belongs in `condition` only
                # (_finish_each_time merges it there); a `position` left on the
                # effect body would be read as a source/destination by
                # position_change execution.
                sub.pop("position", None)
                sub["watches_ability_resolution"] = True
                return _finish_each_time(text, m.group(1).strip(), sub)
    if EACH_TIME_MARKER not in text:
        return None
    tm = re.search(r"([^たび]+)たび", text)
    if not tm:
        return None
    trigger_text = tm.group(1).strip()
    rest = text[tm.end() :].strip().lstrip("、，")
    sub = parse_effect(rest)
    # "〜たび" bodies shaped [optional pay_energy, effect] are
    # conditional_on_optional: the player MAY pay, and paying gates the
    # effect. Reshaped here at the producer rather than as a post-parse FIX
    # block (dissolved FIX 2, formerly in the finalization pipeline).
    acts = sub.get("actions") or []
    if (
        sub.get("action") == "sequential"
        and len(acts) == 2
        and isinstance(acts[0], dict)
        and isinstance(acts[1], dict)
        and acts[0].get("action") == "pay_energy"
        and acts[0].get("optional") is True
    ):
        first, second = acts
        for leak in ("exclude_self", "group_names", "optional"):
            first.pop(leak, None)
        carried = {
            k: v
            for k, v in sub.items()
            if k not in ("text", "action", "actions")
        }
        sub = make_conditional_on_optional(
            text, first, second, **carried
        )
    return _finish_each_time(text, trigger_text, sub)


def _set_opponent_action(text, result):
    match = re.match(r"相手は[、]?(.+?)(?:。|$)", text)
    opponent_text = match.group(0)
    opponent = parse_action(match.group(1).strip())
    opponent["text"] = opponent_text
    opponent["target"] = "opponent"
    opponent["action_by"] = "opponent"
    opponent.pop("condition", None)
    opponent.pop("group_names", None)
    rest = text[len(opponent_text) :].strip()
    if rest:
        make_sequential(result, [opponent, parse_effect(rest)])
    else:
        # No rest clause: this ONE rule replaces the node with its child's
        # shape instead of wrapping it — the same rule then emits two different
        # shapes depending on the text. Kept behaviourally (the child IS the
        # whole effect), but it is now an explicit, documented exception rather
        # than an unremarked `result.clear()` (F2's policy lives in
        # make_sequential; this is the one site that opts out of it).
        result.clear()
        result.update(opponent)


def _matches_opponent_action(text):
    return text.startswith("相手は") and re.match(r"相手は[、]?(.+?)(?:。|$)", text)


_try_opponent_action = EffectPattern(
    condition=_matches_opponent_action,
    action="custom",
    setter=_set_opponent_action,
)


def _set_choose_self_opponent(text, result):
    inner = parse_effect(text[len("自分か相手を選ぶ。") :].strip())
    if isinstance(inner, dict):
        inner["action_by"] = "self"
    result["choice_options"] = ["自分", "相手"]
    result["effect_steps"] = [inner]


_try_choose_self_opponent = EffectPattern(
    match="自分か相手を選ぶ。",
    action="choose_target_player",
    setter=_set_choose_self_opponent,
)


def _matches_opponent_after_conditional(text):
    if "、相手は" not in text:
        return False
    parts = text.split("、相手は、", SPLIT_LIMIT)
    return len(parts) == 2 and re.match(r"相手は、(.+?)。", "相手は、" + parts[1])


def _set_opponent_after_conditional(text, result):
    first, second = text.split("、相手は、", SPLIT_LIMIT)
    opponent_text = "相手は、" + second
    match = re.match(r"相手は、(.+?)。", opponent_text)
    first_action = parse_action(first.replace("そうした場合、", "").strip())
    opponent_action = parse_action(match.group(1).strip())
    opponent_action["action_by"] = "opponent"
    actions = [first_action, opponent_action]
    rest = opponent_text[len(match.group(0)) :].strip()
    if rest:
        actions.append(parse_action(rest))
    make_sequential(result, actions)
    result["conditional"] = True


_try_opponent_after_conditional = EffectPattern(
    condition=_matches_opponent_after_conditional,
    action="sequential",
    setter=_set_opponent_after_conditional,
)


def _set_kore_niyori_case(text, result):
    first, second = text.split("以外の場合", 1)
    condition_part, action_part = first.strip().split("場合、", 1)
    condition_text = "これにより" + condition_part.replace("これにより", "").strip() + "場合"
    primary_text = re.sub(r"『.+』のカード$", "", action_part.strip()).strip()
    condition = parse_condition(condition_text)
    if condition and condition.get("location") == "discard":
        condition["source"] = "preceding_moved"
        condition.pop("location", None)
        condition["negation"] = True
    result["condition"] = condition
    result["primary_effect"] = parse_effect(primary_text)
    result["alternative_effect"] = parse_effect(second.lstrip("、。").strip())


def _matches_kore_niyori_case(text):
    return (
        "これにより" in text
        and "の場合" in text
        and "以外の場合" in text
        and len(text.split("以外の場合", 1)) == 2
        and "場合、" in text.split("以外の場合", 1)[0]
    )


_try_kore_niyori_case = EffectPattern(
    condition=_matches_kore_niyori_case,
    action="conditional_alternative",
    setter=_set_kore_niyori_case,
)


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


# The explicit-node encoding of 「残りを控え室に置く」 — ONE definition, shared
# by the reveal-until sequentials (F3). The flag encoding
# (`discard_remaining: True`) belongs to the look_and_select family, where the
# rest set is exactly the unselected cards of a fixed look count; these two
# shapes reveal an unbounded number of cards until a match, so the rest is a
# real move_cards node over the remaining revealed pool.
def _rest_to_discard_node(text=None):
    node = {
        "action": "move_cards",
        "source": "looked_at_remaining",
        "destination": "discard",
        "all": True,
    }
    if text:
        node["text"] = text
    return node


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


def _try_self_and_other(text):
    """このメンバーと...ほかの...メンバーN人 — sequential self + other targeting.
    Detects patterns like "このメンバーと自分のステージにいるほかの『Liella!』のメンバー1人は..."
    and splits into sequential actions: self-target first, other-target second."""
    if "このメンバーと" not in text or "ほかの" not in text:
        return None
    # Ensure there's actually a member/group reference after ほかの
    if not re.search(r"ほかの.+?メンバー", text):
        return None
    # Extract condition prefix (e.g. "自分のエネルギーが7枚以上ある場合、") that
    # gates the entire self+other effect.
    cond_text, action_text = split_condition_action(text)
    condition = None
    if cond_text:
        condition = parse_condition(cond_text)
        if condition and condition.get("type") == "custom":
            condition = None
    # Extract the resource/effect portion (after the target description, typically before "は")
    # The text after "このメンバーと...メンバーN人は" contains the actual effect
    m = re.search(r"このメンバーと(.+?)(?:は|が)", action_text)
    if not m:
        return None
    other_part = m.group(1)
    effect_part = action_text[m.end() :].strip()
    # Determine count of other targets
    tc_match = re.search(r"(\d+)人", other_part)
    other_count = as_int(tc_match.group(1)) if tc_match else 1
    # Extract group names from the other-target part
    other_groups = extract_all_groups(other_part)
    # Extract duration prefix
    effect_clean, duration = _strip_duration_prefix(effect_part)
    # Parse the effect action
    action = parse_action(effect_clean)
    if action.get("action") == "custom":
        return None
    # Build self action (targets this card/member)
    self_action = {"target": "self", "count": action.get("count", 1)}
    if "resource" in action:
        self_action["resource"] = action["resource"]
    if "duration" in action:
        self_action["duration"] = action["duration"]
    if "heart_colors" in action:
        self_action["heart_colors"] = action["heart_colors"]
    # Propagate action type and resource fields
    for k in ("action", "operation", "value", "card_type", "self_target"):
        if k in action:
            self_action[k] = action[k]
    # Build other action (targets other members)
    other_action = dict(action)
    other_action["exclude_self"] = True
    other_action["target_count"] = other_count
    other_action["card_type"] = "member_card"
    if other_groups:
        other_action["group_names"] = other_groups
    if duration:
        self_action["duration"] = duration
        other_action["duration"] = duration
    result = make_sequential(
        {"text": text},
        [self_action, other_action],
        condition=condition if condition else _UNSET,
    )
    return result


def _set_reveal_until_live(text, result):
    make_sequential(
        result,
        [
            {
                "action": "reveal_until_live_card",
            "source": "deck_top",
            "target": "self",
        },
        {
            "action": "move_cards",
            "source": "looked_at",
            "destination": "hand",
            "card_type": "live_card",
            "count": 1,
            "text": "そのライブカードを手札に加え",
        },
        _rest_to_discard_node("これにより公開されたほかのすべてのカードを控え室に置く"),
    ]
)


_try_reveal_until_live = EffectPattern(
    match="ライブカードが公開されるまで",
    action="sequential",
    setter=_set_reveal_until_live,
)


def _split_furthermore_depth0(text: str) -> List[str]:
    """Split on top-level さらに, dropping the connective itself.

    Sentence splitting only breaks on 。, so an ability whose clauses are all
    「、」-separated — the shape 星空 凛&小泉花陽 (PL!-pb2-000-DUO) uses, e.g.
    「自分の控え室にある『μ's』のライブカードを1枚手札に加え、さらに、…」 —
    produced a single part, さらに never split anything, and the first clause was
    swallowed into the trailing condition. Splitting on the connective itself is what
    the rule means and works regardless of the separating punctuation.
    """
    parts: List[str] = []
    start = 0
    marker = "さらに"
    for i, ch, depth in _ir_depth_scan(text):
        if depth != 0 or ch != marker[0]:
            continue
        if not text.startswith(marker, i):
            continue
        seg = text[start:i].strip()
        if seg:
            parts.append(seg)
        start = i + len(marker)
    seg = text[start:].strip()
    if seg:
        parts.append(seg)
    return parts


def _furthermore_parts(text: str):
    """Return the clause list to parse for a さらに rule, or None.

    Sentence splitting (on 。) is tried first and kept when it applies, so cards that
    already split cleanly are unaffected. Otherwise split on a top-level さらに — the
    connective itself, since a 、-separated sentence never splits (PL!-pb2-000-DUO).

    The marker split is only used when EVERY segment parses to a real action. A segment
    that does not is a bare gate rather than a clause — 「30以上の場合、さらに…」 in
    Proof (PL!HS-bp6-029-L) — and the gate needs the surrounding context (group,
    location) to build its condition, which only the unsplit parse has. Splitting there
    would replace a correct single node with an action-less step.
    """
    parts = _split_sentences_nesting(text)
    if len(parts) >= 2 and any("さらに" in part for part in parts[1:]):
        return parts
    # Narrow scope. The marker path is only for a さらに that sits INSIDE the first
    # 。-sentence, where a 、-separated clause list is the whole effect — the shape
    # PL!-pb2-000-DUO uses, whose waitroom clause was being swallowed whole. A さらに
    # in any later sentence is already reachable through the sentence split, and
    # taking it here instead re-binds clauses that the per-unit and follow-up handlers
    # above already own.
    first_stop = text.find("。")
    first_furthermore = text.find("さらに")
    if first_furthermore < 0:
        return None
    if 0 <= first_stop < first_furthermore:
        return None
    marker_parts = _split_furthermore_depth0(text)
    if len(marker_parts) != 2:
        return None
    stripped = [p.replace("さらに", "", 1).strip() for p in marker_parts]

    # The clause BEFORE さらに must be an action, not a gate or a bare connective.
    # 「8枚以上あるかぎり、さらに…」 and 「…場合、さらに…」 are a condition plus its
    # effect, and 「その後、…」 is a lead-in: splitting those turns a condition into a
    # sibling step and the engine applies the effect unconditionally. The final clause
    # of the pre-さらに segment decides which it is.
    head = stripped[0].rstrip("、,。 ").rstrip()
    gate_tail = ("場合", "かぎり", "なら", "とき", "時", "的话", "その後", "その場合")
    if any(head.endswith(t) for t in gate_tail):
        return None
    if len(head) <= 2:
        return None

    for part in stripped:
        if not part:
            return None
        if parse_effect(part).get("action") in (None, "custom"):
            return None
    return stripped


def _set_furthermore(text, result):
    parts = _furthermore_parts(text)
    if parts is None:
        return
    make_sequential(result, [parse_effect(part) for part in parts if part.strip()])

    # A leading trigger gate scopes the WHOLE ability, not just the first clause.
    # 「『μ's』のメンバー2人からバトンタッチして登場した場合、A、さらに、B」 is read
    # as "if you debuted this way, do A and B", so the gate belongs on the sequential.
    # Only a real trigger gate is hoisted: a plain 「〜場合」 in front of the first
    # clause can just as legitimately gate that clause alone, and moving it would
    # silently widen it. The gate MOVES (popped from the leg), so parent and leg
    # never both carry it — the ownership rule make_sequential enforces.
    if result["actions"]:
        first_cond = result["actions"][0].get("condition")
        # Safe to hoist unconditionally here: the marker path above only fires for a
        # さらに inside the first 。-sentence with exactly two clause-action segments, so
        # a leading trigger gate is the sentence's own gate, not a sibling's. A later
        # 「〜場合」 in the second segment is an ADDITIONAL gate under さらに, and leaving
        # the two stacked is the printed structure.
        if isinstance(first_cond, dict) and first_cond.get("trigger_event"):
            result["condition"] = result["actions"][0].pop("condition")


def _matches_furthermore(text):
    return _furthermore_parts(text) is not None


_try_furthermore = EffectPattern(
    condition=_matches_furthermore,
    action="sequential",
    setter=_set_furthermore,
)


def _matches_sequential_duration(text):
    return (
        "その後、" in text
        and "かぎり、" in text
        and len(text.split("その後、", SPLIT_LIMIT)) == 2
        and "かぎり、" in text.split("その後、", SPLIT_LIMIT)[1]
    )


def _set_sequential_duration(text, result):
    first, second = text.split("その後、", SPLIT_LIMIT)
    condition_text, action_text = second.strip().split("かぎり、", 1)
    second_action = parse_action(action_text.strip())
    second_action["condition"] = parse_condition(condition_text.strip())
    second_action["duration"] = "unless"
    make_sequential(result, [parse_action(first.strip()), second_action])


_try_sequential_duration = EffectPattern(
    condition=_matches_sequential_duration,
    action="sequential",
    setter=_set_sequential_duration,
)


def _try_compound_select(text):
    """Aのうちのメンバー1人と、これにより選んだメンバー以外のBのメンバー1人は — compound selection."""
    if "のうちの" not in text or "これにより選んだメンバー以外" not in text:
        return None
    # Extract character names from the first group 「」
    char_names = _quoted_names(text)
    if len(char_names) < 2:
        return None
    # Extract second group from 『』
    group_names = _quoted_group_names(text)
    # Determine duration
    dur = "live_end" if "ライブ終了まで" in text else None
    # Build actions
    actions = []
    # First select: from named characters
    actions.append(
        {
            "action": "select",
            "count": 1,
            "card_type": "member_card",
            "characters": char_names,
        }
    )
    # Second select: from group excluding first selection
    sel2 = {
        "action": "select",
        "count": 1,
        "card_type": "member_card",
        "exclude_selected": True,
    }
    if group_names:
        sel2["group_names"] = group_names
    actions.append(sel2)
    # Check if the action is gain_resource
    action_text = text.split("は、")[-1].strip() if "は、" in text else text
    gain = parse_action(action_text)
    if _is_real_action(gain):
        actions.append(gain)
    result = make_sequential({"text": text}, actions)
    if dur:
        result["duration"] = dur
    return result


def _try_implicit_sequential(text):
    """、— comma-separated actions (implicit sequential).
    Also handles 。(period-separated) patterns.
    Checked AFTER そうした場合 and conditional patterns to prevent
    mis-parsing actions that happen to contain commas."""
    if "、" not in text and "。" not in text:
        return None
    if any(m in text for m in CONDITION_MARKERS):
        return None
    if CHOICE_MARKER in text:
        return None
    # Prefer 。as separator when present (sentence boundaries).
    # _split_sentences_nesting handles 「」/（）/{{}} natively — no \x00 tricks.
    if "。" in text:
        # Drop segments that are only parenthetical notes
        # (e.g. （対戦相手のカードの効果でも発動する）) so they don't become do_nothing.
        parts = [p for p in _split_sentences_nesting(text) if strip_parenthetical(p)]
    else:
        parts = [p for p in text.split("、") if p.strip()]
    # A duration phrase stranded as its own segment is not an effect; it states
    # the duration of the one that follows it.
    parts = _fold_standalone_duration(parts)
    # Merge fragments ending with conjunction particle "と" with the next fragment
    # e.g. "これによりアクティブにしたメンバーと" + "このメンバーは" → single fragment
    # Replace the comma with a space to prevent re-splitting by parse_effect.
    merged = []
    for p in parts:
        if (
            merged
            and merged[-1].rstrip("、").endswith("と")
            and not p.startswith("それぞれ")
        ):
            merged[-1] = merged[-1].rstrip("、") + " " + p
        else:
            merged.append(p)
    parts = merged
    if len(parts) < 2:
        return None
    actions = []
    for p in parts:
        cp = p.strip().lstrip("、")
        if cp.endswith("その後"):
            cp = cp[: -len("その後")].strip()
        elif cp.endswith("その後。"):
            cp = cp[: -len("その後。")].strip()
        a = parse_effect(cp)
        if _parsed_to_something(a) and a.get("action") != "do_nothing":
            actions.append(a)
    if len(actions) >= 2:
        return make_sequential({"text": text}, actions)
    return None


def _split_select_and_energy_payment(fa, fp, restate_text):
    """Split a leading 「select, pay E」 pair into a select plus a payment step.

    「ライブカードを1枚選び、そのカードのスコアに等しい数のEを支払ってもよい」
    reaches the engine as one clause, but it has to run as two steps.

    `restate_text` mirrors an existing asymmetry and must be passed in rather
    than decided here: when the clause carried its own condition the re-parsed
    select is given an explicit `text`, and when it did not, it is not.
    """
    if fa.get("action") != "select" or ENERGY_ICON not in fp:
        return fa, None
    if "支払う" not in fp and "支払って" not in fp:
        return fa, None
    segments = fp.split("、")
    if len(segments) < 2 or "選び" not in segments[0] or ENERGY_ICON not in segments[1]:
        return fa, None
    payment = parse_action(segments[1])
    if payment.get("action") != "pay_energy":
        # Not a payment after all — keep the select unsplit.
        return fa, None
    select_text = segments[0] + "、"
    select = parse_action(select_text)
    if restate_text:
        select["text"] = select_text
    return select, payment


# 「…を選び、デッキの一番上に置いてもよい」 — the select clause names where the
# chosen card goes, so the engine needs an explicit move between the select and
# the followup. Each row is (phrase, destination, placement_order or None).
# First match wins.
_SELECT_STATED_DESTINATIONS = (
    ("デッキの一番上", "deck_top", None),
    ("デッキの下", "deck_bottom", "any_order"),
    # 「自分のデッキの上に好きな順番で置く」 (PL!S-PR-048-PR / PL!SP-PR-027-PR) —
    # 「デッキの上から」 is a SOURCE phrase, so the 「に」 is what makes this a
    # destination. Listed last so the more specific rows keep first match.
    ("デッキの上に", "deck_top", None),
)


def _select_move_step(fa, fp):
    """The move step a select-with-stated-destination needs, or None."""
    if fa.get("action") != "select" or ("置く" not in fp and "置いて" not in fp):
        return None
    for phrase, destination, placement_order in _SELECT_STATED_DESTINATIONS:
        if phrase in fp:
            fa["destination"] = destination
            if placement_order:
                fa.setdefault("placement_order", placement_order)
            break
    if not fa.get("destination"):
        return None
    step = {
        "action": "move_cards",
        "source": "selected_cards",
        "destination": fa.pop("destination"),
        "count": 0,
        "all": True,
        "target": fa.get("target", "self"),
    }
    # 「好きな順番で置く」 — the ORDER choice belongs to the move, not the select.
    if "好きな順番で" in fp:
        step["placement_order"] = "any_order"
    return step


def _try_conditional_sequential(text):
    """そうした場合 — conditional sequential actions."""
    if CONDITIONAL_SEQUENTIAL_MARKER not in text:
        return None
    parts = _split_marker_depth0(text, CONDITIONAL_SEQUENTIAL_MARKER)
    if parts is None:
        return None
    fp = parts[0].strip()
    sp = parts[1].strip()

    # Check for condition in first part
    fc, fat = split_condition_action(fp)
    if fc and fat:
        fa = parse_action(fat, stated_move=False)
        fa["text"] = fat
        cond = parse_condition(fc)
        # Propagate the condition's zone to the action's source when the
        # action text no longer mentions the zone explicitly (e.g. the
        # condition says "ライブカード置き場" but the action only says
        # "その中から" — the zone is implied by the condition).
        if cond and cond.get("location") and "source" not in fa:
            fa["source"] = cond["location"]
    else:
        fa = parse_action(fp, stated_move=False)
        cond = None

    # Fix 9c: Handle "select + energy payment" pattern where both appear
    # before the conditional follow-up. E.g.:
    # "ライブカードを1枚選び、そのカードのスコアに等しい数のEを支払ってもよい。そうした場合、..."
    # Split into select + pay_energy(dynamic) + conditional_move
    fa, middle_pay = _split_select_and_energy_payment(fa, fp, bool(fc and fat))

    # Process second part — use parse_effect to handle sequential sub-actions
    clean = sp.replace(CONDITIONAL_SEQUENTIAL_MARKER, "").strip().lstrip("、")
    sa = parse_effect(clean)
    # selected_cards reference from select action
    # opponent-targeted sub-actions use source="selected_cards" directly
    # (no opponent_action wrapper needed — target+action_by fields suffice).
    if fa.get("action") == "select":
        if isinstance(sa, dict) and "actions" in sa:
            for sub in sa.get("actions", []):
                if sub.get("action") == "move_cards":
                    sub["source"] = "selected_cards"
                if sub.get("action_by") == "opponent":
                    sub.setdefault("source", "selected_cards")
        elif isinstance(sa, dict):
            if sa.get("action_by") == "opponent":
                sa.setdefault("source", "selected_cards")
            else:
                # Stamp the selection reference only when the follow-up clause
                # does NOT scope its own objects with an existence qualifier.
                # A clause like 「そうした場合、相手のステージにいる…メンバー
                # 1人をウェイトにする」 (百生吟子 PL!HS-PR-035-PR) resolves
                # against the members IN that zone; forcing
                # source="selected_cards" made the engine look for the chosen
                # cards on the stage (they were just placed under the deck)
                # and silently no-op. Backreference verbs like
                # 「そのライブカードを手札に加える」 (桜坂しずく
                # PL!N-bp5-003-R) must keep the stamp, so destination phrases
                # (手札に加える) do NOT count — only 〜にいる／〜にある do.
                names_own_zone = any(
                    k in clean
                    for k in (
                        "ステージにい",
                        "控え室にある",
                        "控え室にい",
                        "デッキにある",
                        "手札にある",
                    )
                )
                if not names_own_zone:
                    sa["source"] = "selected_cards"

    # For select actions with an explicit destination in the first-part text
    # (e.g. "選び、デッキの一番上に置いてもよい"), insert a move_cards step
    # between the select and the followup so the selected card actually moves.
    move_step = _select_move_step(fa, fp)

    # NOTE: Returning `conditional_on_optional` would be semantically cleaner
    # (optional_action = do X, conditional_action = if done, do Y), but the
    # engine's `execute_conditional_on_optional` handler treats optional_action
    # as a COST (presenting "Skip/Pay" choice, then running conditional_action
    # on Pay). Action-based optionals (like DIVE! where the optional IS the
    # effect) must remain as `sequential` + `conditional: true` for the engine
    # to handle them correctly via the sequential pipeline.
    actions = [fa, middle_pay, sa] if middle_pay else [fa, sa]
    if move_step:
        actions.insert(1, move_step)
    result = make_sequential(
        {"text": text},
        actions,
        condition=cond or _UNSET,
    )
    result["conditional"] = True
    return result


def _try_sequential(text):
    """此后、 — sequential marker. Must be checked BEFORE _try_conditional
    so that 条件→行動。此后、条件→行動 patterns are split correctly
    (moved from position 17 to position 12 in _STRUCTURAL_EFFECT_RULES)."""
    if SEQUENTIAL_MARKER not in text:
        return None
    parts = _split_marker_depth0(text, SEQUENTIAL_MARKER)
    if parts is None:
        return None
    fa = parse_effect(parts[0].strip())
    sp = parts[1].strip().lstrip("、")
    if sp.startswith("此后"):
        sp = sp[len("此后") :].strip()
    sa = parse_effect(sp)
    # Reduce unnecessary nesting: if sa is a sequential wrapping a single
    # conditional action (場合、action), flatten it by pulling the condition
    # onto the action directly instead of double-wrapping.
    if (
        sa.get("action") == "sequential"
        and sa.get("condition")
        and not sa.get("actions")
    ):
        # sa is {action: sequential, condition: X, ...action_fields}
        # This means _try_conditional produced a conditional sequential.
        # Keep as-is since the condition gate is meaningful.
        pass
    elif sa.get("action") == "sequential" and len(sa.get("actions", [])) == 1:
        inner = sa["actions"][0]
        if inner.get("condition") and not inner.get("actions"):
            # Inner is a single conditional action — flatten
            sa = inner
    return make_sequential({"text": text}, [fa, sa])


def _resolve_preceding_moved_condition(cond, src_text):
    """Post-process a choice condition to detect preceding_moved references.

    When the condition text contains "これにより" + "置い" (referring to a
    card placed/discarded by the preceding cost action), unwrap any
    complex_condition wrapping and set source: "preceding_moved" so the
    engine checks the recently-moved card rather than a static zone.
    """
    if "これにより" in src_text and ("置いた" in src_text or "置かれ" in src_text):
        if cond.get("type") == "complex_condition":
            effect = cond.get("effect", {})
            if effect:
                effect["source"] = "preceding_moved"
                effect.pop("location", None)
                if effect.get("type") in ("location_condition",):
                    effect["type"] = "card_count_condition"
                return effect
        elif cond:
            cond["source"] = "preceding_moved"
            cond.pop("location", None)
            if cond.get("type") in ("location_condition",):
                cond["type"] = "card_count_condition"
    return cond


def _try_choice(text):
    """以下から1つを選ぶ — choice effects."""
    if CHOICE_MARKER not in text:
        return None
    parts = text.split(CHOICE_MARKER, SPLIT_LIMIT)
    if len(parts) <= 1:
        return None

    # Parse bullet options and optional condition modifier
    lines = [l.strip() for l in parts[1].strip().split("\n") if l.strip()]
    opts, cond_mod, in_opts = [], None, False
    for line in lines:
        if line.startswith("・"):
            in_opts = True
            opts.append(line[1:].strip())
        elif in_opts:
            opts[-1] += " " + line
        elif not cond_mod:
            cond_mod = line

    result = {"text": text, "action": "choice"}
    if cond_mod and cond_mod not in ("。", "."):
        # The raw modifier sentence is deliberately NOT emitted: the
        # structured choice_condition / alternative_condition /
        # alternative_count_type fields below carry everything the engine's
        # tiered-choice evaluation reads.
        cond = parse_condition(cond_mod)
        cond = _resolve_preceding_moved_condition(cond, cond_mod)
        if _is_real_condition(cond):
            result["choice_condition"] = cond

    options = []
    for ot in opts:
        oc, oa = split_condition_action(ot)
        po = parse_effect(oa) if oc and oa else parse_action(ot)
        if oc and oa:
            po["condition"] = parse_condition(oc)
        # Check for compound option: text with multiple actions split by "、"
        if po.get("action") and po.get("action") != "sequential":
            sub_texts = [
                s.strip().rstrip("。、") for s in re.split(r"[。、]", ot) if s.strip()
            ]
            if len(sub_texts) >= 2:
                sub_actions = [parse_action(t) for t in sub_texts]
                sub_actions = [
                    a
                    for a in sub_actions
                    if a.get("action")
                    and a.get("action") not in ("custom", "do_nothing")
                ]
                if len(sub_actions) >= 2:
                    po = make_sequential({"text": ot}, sub_actions)
        po["text"] = ot
        options.append(po)
    if not options:
        return None

    # Conditional alternative in choice modifier: "代わりに"
    # Emit a single choice with alternative_condition so the engine can
    # pick count=1 vs any_number based on the condition, without duplicating
    # the entire options list.
    if cond_mod and ALTERNATIVE_MARKER in cond_mod:
        alt_parts = cond_mod.split(ALTERNATIVE_MARKER, 1)
        if len(alt_parts) == 2:
            before = alt_parts[0].strip().rstrip("、。")
            after = alt_parts[1].strip().rstrip("。")
            # Extract the actual condition part from the before text.
            # The before text includes stuff like "1つを選ぶ。" prefix.
            alt_cond = parse_condition(before)
            alt_cond = _resolve_preceding_moved_condition(alt_cond, before)
            if _is_real_condition(alt_cond):
                result["alternative_condition"] = alt_cond
            # Count becomes 1 by default (pick exactly one).
            # If the alternative is "1つ以上" (one or more), use any_number.
            if "以上" in after:
                result["alternative_count_type"] = "any_number"
            else:
                ac = extract_count(after)
                if ac:
                    result["alternative_count"] = ac

    result["options"] = options
    result["count"] = 1
    _set_choice_per_unit_multiplier(result, parts[0])
    return result


def _set_choice_per_unit_multiplier(result, head_text):
    """「『X』のカード1枚につき、以下から1つを選ぶ」 — the choice repeats per card.

    The head clause before 以下から1つを選ぶ sets how MANY TIMES the player chooses, one
    per qualifying card. Without this the effect carries `count: 1` and is
    indistinguishable from a one-shot choice, so N qualifying cards yield one choice
    instead of N — 「同じ選択肢を2回以上選んでもよい」 becomes unsatisfiable and the rest of
    the printed effect is dropped.

    Only the 「1枚につき」 form is treated as a multiplier, and only when the clause names a
    card set the engine can count (a group, an explicit 置き場, or a card type). A clause
    like 「1回につき」 or one with no countable set is left alone rather than guessed at.
    """
    m = re.search(r"([^、。\n]*?)1枚につき", head_text)
    if not m:
        return
    scope = m.group(1).strip()
    if not scope:
        return
    # The counted set must be identifiable, otherwise the multiplier has no referent.
    zone = None
    if "成功ライブカード置き場" in scope:
        zone = "success_live_zone"
    elif "ライブカード置き場" in scope:
        zone = "live_card_zone"
    elif "控え室" in scope:
        zone = "discard"
    elif "手札" in scope:
        zone = "hand"
    else:
        zone = "success_live_zone" if "置き場" in scope else None

    groups = extract_all_groups(scope)
    if zone is None and not groups:
        return

    result["per_unit"] = True
    result["per_unit_type"] = "枚"
    result["per_unit_count"] = 1
    if groups:
        result["group_names"] = groups
    if zone is not None:
        # `location`, not `source`: the engine resolves the counted zone as
        # `location.or(per_unit_type)`, and per_unit_type only names the counter unit
        # (枚). A bare 枚 with no location resolves to the hand, which is the wrong zone
        # for every 「Aのカード1枚につき」 clause that names a 置き場.
        result["location"] = zone
    if "live_card" in scope:
        result["card_type"] = "live_card"
    elif "メンバー" in scope:
        result["card_type"] = "member_card"


def _set_kore_niyori_cascade(text, result):
    match = re.search(r"^(.*?)。これにより(.+?)場合、(.+)$", text, re.DOTALL)
    if not match:
        return
    action_text, cond_text, result_text = (
        match.group(1).strip(),
        match.group(2).strip(),
        match.group(3).strip(),
    )
    actions = [parse_action(part) for part in action_text.split("。") if part.strip()]
    if not actions:
        return
    follow = {"condition": parse_condition(cond_text + "場合")}
    follow.update(parse_effect(result_text))
    actions.append(follow)
    make_sequential(result, actions)


def _matches_kore_niyori_cascade(text):
    match = re.search(r"^(.*?)。これにより(.+?)場合、(.+)$", text, re.DOTALL)
    return bool(match and any(part.strip() for part in match.group(1).split("。")))


_try_kore_niyori_cascade = EffectPattern(
    condition=_matches_kore_niyori_cascade,
    action="sequential",
    setter=_set_kore_niyori_cascade,
)


def _try_period_conditional(text):
    """。場合、 — period-then-conditional patterns (chainable).
    Handles "<uncond_action>。<cond1>、<action1>。<cond2>、<action2>..."
    Splits on periods and processes each condition=action pair."""
    if "。" not in text or "場合" not in text:
        return None
    # Let _try_choice handle "以下からNつを選ぶ" patterns (bullet-pointed choice)
    if CHOICE_MARKER in text:
        return None
    # Don't handle patterns with "これにより" (complex condition markers) or
    # "この能力は" (activation condition suffixes) — those have their own handlers.
    if "これにより" in text or "この能力は" in text:
        return None
    parts = _split_sentences_nesting(text)
    if len(parts) < 2:
        return None
    # Find where conditional segments start (first part containing '場合')
    cond_start = None
    for i, p in enumerate(parts):
        if "場合" in p:
            cond_start = i
            break
    if cond_start is None:
        return None
    # Unconditional leading action(s)
    actions = []
    for p in parts[:cond_start]:
        fa = parse_effect(p)
        if _parsed_to_something(fa):
            actions.append(fa)
    # Each conditional segment: "条件、action"
    for p in parts[cond_start:]:
        # Split on the first occurrence of 場合、
        idx = p.find("場合、")
        if idx >= 0:
            cond_part = p[: idx + 2]  # includes "場合"
            action_part = p[idx + 3 :].strip()  # after "場合、"
            # Parse the action with its condition
            full = cond_part + "、" + action_part
            ce = _try_conditional(full)
            if ce is not None:
                ca = ce.get("actions", [])
                cond = ce.get("condition")
                if ca:
                    # Propagate condition to each sub-action so conditional
                    # gating is preserved even when the action is compound.
                    for sub in ca:
                        if cond and "condition" not in sub:
                            sub["condition"] = cond
                    actions.extend(ca)
                else:
                    # Issue 7: reference_card binding for select→conditional chain
                    if (
                        actions
                        and actions[-1].get("action") == "select"
                        and ("同じカード名" in full or "それと同じ" in full)
                    ):
                        c = ce.get("condition")
                        if c and c.get("comparison_type") == "equality":
                            c["reference_card"] = "previous_selected"
                    actions.append(ce)
    if len(actions) >= 2:
        return make_sequential({"text": text}, actions)
    return None


def _try_conditional(text):
    """場合、 / とき、 / なら、 — conditional effects (generic).
    Also handles た時、 (past tense + kanji 時) e.g., "エネルギーを選んだ時、"
    Checked LAST among conditional handlers so that specific conditional
    patterns (これにより～の場合, そうした場合) get their own structure."""
    ct, at = split_condition_action(text)
    if not ct or not at:
        t_pos = text.find("時、")
        if t_pos > 0 and "ライブ終了時まで" not in text[: t_pos + 2]:
            before_toki = text[:t_pos].strip()
            # Skip timing phrases (ライブ開始時、ライブ成功時、ターン開始時 etc.)
            # These are NOT conditions — they are temporal triggers.
            # Real conditions have action verbs like 選んだ、置いた、した.
            timing_keywords = ("開始", "成功", "終了", "勝利", "敗北")
            if any(kw in before_toki for kw in timing_keywords):
                return None
            ct = text[: t_pos + 1].strip()
            at = text[t_pos + 2 :].strip()
            cond = parse_condition(ct)
            result = {"text": text, "condition": cond}
            at = at.lstrip("、")
            at, dur = _strip_duration_prefix(at)
            at = strip_suffix_period(at)
            action = parse_effect(at)
            if dur:
                action["duration"] = dur
            result["action"] = action.get("action", "custom")
            if action.get("action") == "sequential":
                result["actions"] = action.get("actions", [])
            else:
                result.update(action)
            return result
        return None
    # If choice marker appears before the first condition marker,
    # let _try_choice handle this (the condition is part of a choice modifier)
    if CHOICE_MARKER in text:
        choice_pos = text.find(CHOICE_MARKER)
        for marker in CONDITION_MARKERS:
            cm_pos = text.find(marker)
            if cm_pos >= 0 and choice_pos < cm_pos:
                return None
    cond = parse_condition(ct)
    at = at.lstrip("、")
    at, dur = _strip_duration_prefix(at)
    at = strip_suffix_period(at)

    # Special: yell count modification
    if "エールによって公開される自分のカードの枚数が" in at:
        cm = re.search(COUNT_PATTERN, at)
        cnt = as_int(cm.group(1)) if cm else None
        result = {
            "text": text,
            "condition": cond,
            "action": "modify_yell_count",
            "operation": "subtract" if ("減る" in at or "減らす" in at) else "add",
        }
        if cnt:
            result["count"] = cnt
        if dur:
            result["duration"] = dur
        return result

    action = parse_effect(at)
    if dur:
        action["duration"] = dur
    result = {"text": text, "condition": cond}

    # Baton touch "this baton touch placed" — use recently_moved source
    # Only override if the action text explicitly says "by this baton touch"
    # (e.g. "このバトンタッチで控え室に置かれた"), not a generic discard search.
    if (
        cond.get("baton_touch_trigger")
        and action.get("action") == "move_cards"
        and action.get("source") == "discard"
        and ("このバトンタッチで" in at or "このバトンタッチにより" in at)
    ):
        action["source"] = "recently_moved"

    # "それ" / "これによって" follow-ups — the action targets the SPECIFIC card
    # the preceding sequential step moved, not any discard card. The condition
    # is a character/location check on `preceding_moved`; mirror that source on
    # the move so "それを手札に加える" moves THAT card (e.g. 小原鞠莉 ab#1
    # "それが「松浦果南」か「黒澤ダイヤ」の場合、それを手札に加える").
    if (
        action.get("action") == "move_cards"
        and action.get("source") == "discard"
        and (cond.get("source") == "preceding_moved" or at.startswith("それを手札に"))
    ):
        action["source"] = "preceding_moved"

    # Handle "条件Aの場合、または条件Bの場合、行動" — merge into OR condition
    if action.get("condition") and at.lstrip().startswith("または"):
        cond = {
            "type": "or_condition",
        "operator": "or",
            "conditions": [cond, action.pop("condition")],
            "text": text,
        }
        result["condition"] = cond

    # Save condition before result.update(action) since action may carry its own
    # phantom condition from timing phrases (e.g. "相手のライブ開始時") that should
    # not overwrite the real conditional gate.
    saved_condition = result.get("condition")
    saved_text = result.get("text")

    if action.get("action") == "sequential":
        result["action"] = "sequential"
        result["actions"] = action.get("actions", [])
        if "text" in action:
            result["text"] = action["text"]
    else:
        result.update(action)
    # Only strip exclude_self when it duplicates condition-level exclude_self.
    # Per-unit gain_resource effects need exclude_self on the action for
    # filter_subset() to correctly exclude self from counting.
    if result.get("action") in ("gain_resource", "heart_selection", "set_heart_type"):
        cond = result.get("condition", {})
        if isinstance(cond, dict) and cond.get("exclude_self"):
            result.pop("exclude_self", None)

    # Restore the outer condition — it must NOT be overwritten by timing phrases
    # or phantom conditions from the recursive parse_effect call.
    if saved_condition is not None:
        result["condition"] = saved_condition
    if saved_text is not None:
        result["text"] = saved_text

    return result if (result.get("action") or result.get("actions")) else None


def _try_ability_activation(text):
    """能力を発動させる — ability activation effects.
    Handles both simple patterns ("...能力を発動させる") and sequential
    patterns ("select card. activate its ability")."""
    # Check for compound patterns: "select card. activate its ability"
    if "。" in text:
        # Let _try_choice handle "以下からNつを選ぶ" (bullet-pointed choice)
        if CHOICE_MARKER in text:
            return None
        # Protect 「」 content from internal splitting (ability text with periods)
        clean = re.sub(r"「[^」]*」", lambda m: m.group(0).replace("。", "\x00"), text)
        parts = [p.strip() for p in clean.split("。") if p.strip()]
        # Restore protected periods
        parts = [p.replace("\x00", "。") for p in parts]
        if len(parts) >= 2:
            actions = []
            for p in parts:
                result = _try_ability_activation(p)
                if result and result.get("action") == "activate_ability":
                    actions.append(result)
                else:
                    pa = parse_action(p)
                    if _is_real_action(pa):
                        actions.append(pa)
            if len(actions) >= 2:
                return make_sequential({"text": text}, actions)
    # Simple pattern: "...能力を発動させる" or "...能力を発動させて" (te-form).
    # The verb is matched WITHOUT requiring the を particle in front of it:
    # 「その【登場】能力をコストを支払わずに発動させる」 (PL!HS-bp8-004 百生吟子 ab#1)
    # joins the verb with に (支払わずに発動させる), so an `を発動させ` pattern missed
    # the clause entirely and it fell through to the generic
    # action_062_modify_cost rule — the "fire this ability" step was decoded as a
    # cost modification and never fired (QA Q345/Q346).
    m = re.search(r"(.+?)能力.*?発動させ", text)
    if not m:
        return None
    target_raw = m.group(1).strip() + "能力"
    result = {"text": text, "action": "activate_ability"}
    # 「…能力をコストを支払わずに発動させる」 — the ability is fired with its cost
    # waived, so the activation is not paid for. That waiver is exactly what makes
    # this clause a different beast from a plain activation: 桂城泉's cost
    # (「このメンバーをウェイトにし、手札を1枚控え室に置いてもよい」) is skipped while
    # the rest of the ability still resolves (Q345), and 大沢瑠璃乃's
    # 「そうした場合」 consequence does NOT happen because its cost was never paid
    # (Q343). The engine keeps the waiver as its own queue-entry state rather
    # than as `cost_paid`, so the そうした場合 gate still sees an unpaid cost.
    if "コストを支払わずに" in text:
        result["skip_cost"] = True
        # 「その〈trigger〉能力」 here is the ability THIS member just gained from
        # the card that paid the cost (「そのカードが持つ…能力1つを得る」), not a card
        # picked by a preceding select step — Q345 pins that the fired ability's
        # 「このメンバー」 is the gaining member, not the discarded source card.
        result["source_card"] = "self_gained"
    # Detect "これにより" pattern — references the card from the cost payment
    elif "これにより" in target_raw:
        result["source_card"] = "cost_card"
    # "そのカード/そのメンバーの…能力を発動させる" / "それらが持つ…能力を発動させる" — the
    # fired ability belongs to the card(s) selected by the preceding `select` step.
    elif "その" in target_raw or "それら" in target_raw:
        result["source_card"] = "previous_selected"
    # The ability-reference phrase ("そのカードの{{toujyou.png|登場}}能力") is
    # deliberately NOT stored in `target`: `target` is a player-target field,
    # and stuffing prose into it leaked icon markup through decode and made
    # generic player-resolution fall through to player1. The trigger is
    # extracted into `target_trigger` below; the raw text remains in `text`.
    tm = re.search(r"\{\{(.+?)\}\}", target_raw)
    if tm:
        trigger_raw = tm.group(1)
        if "|" in trigger_raw:
            trigger_raw = trigger_raw.split("|")[1]
        result["target_trigger"] = trigger_raw
        result["ability_text"] = "%s_ability" % trigger_raw
    else:
        for kw in ("登場", "ライブ開始時", "ライブ成功時", "起動", "常時"):
            if kw in target_raw:
                result["target_trigger"] = kw
                result["ability_text"] = "%s_ability" % kw
                break
    # Extract count (e.g., "1つ" in "能力1つを発動させる")
    cnt = extract_count(text)
    if cnt:
        result["count"] = cnt
    # 「自分のステージにいる『G』のメンバーN人が持つ…能力を発動させる」
    # (PL!S-pb2-042-L): the member whose ability fires is CHOSEN by this
    # clause itself — no preceding select step exists to point at, and
    # without one the engine fires nobody (source_card unset). Emit the
    # idx150 shape: a stage select step feeding previous_selected.
    if "source_card" not in result:
        sm = re.search(r"ステージにいる(.+?)メンバー(\d+)人", target_raw)
        if sm:
            gm = re.search(r"『([^』]+)』", sm.group(1))
            select_step = {
                "text": f"自分のステージにいる{sm.group(1)}メンバー{sm.group(2)}人を選ぶ",
                "source": "stage",
                "count": as_int(sm.group(2)) or 1,
                "card_type": "member_card",
                "target": "self",
                "action": "select",
                "optional": True,
            }
            if gm:
                select_step["group_names"] = [gm.group(1)]
            result["source_card"] = "previous_selected"
            return make_sequential({"text": text}, [select_step, result])
    return result


def _try_baton_touch_effect(text):
    """バトンタッチ + 場合 — baton touch specific condition."""
    if "バトンタッチ" not in text or "場合" not in text:
        return None
    m = re.search(r"([^場合]+)場合", text)
    if not m:
        return None
    cond_text = m.group(0)
    action_text = text.replace(cond_text, "").strip()
    cond = parse_condition(cond_text)
    cond["type"] = "baton_touch"
    action = parse_action(action_text)
    # Baton touch "this baton touch placed" — override source to recently_moved
    # Only override if the action text explicitly says "by this baton touch"
    # (e.g. "このバトンタッチで控え室に置かれた"), not a generic discard search.
    if (
        action.get("action") == "move_cards"
        and not action.get("source")
        and "このカード" in action_text
        and "そのバトンタッチで登場した" in action_text
        and "下に置く" in action_text
    ):
        action["source"] = "discard"
    if (
        cond.get("baton_touch_trigger")
        and action.get("source") == "discard"
        and (
            "このバトンタッチで" in action_text
            or "このバトンタッチにより" in action_text
        )
    ):
        action["source"] = "recently_moved"
    result = {"text": text, "condition": cond}
    result.update(action)
    return result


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
        mm = re.search(re.escape(marker) + r"(.+?)" + m, text)
        if mm:
            cond_marker = m
            break
    if cond_marker is None:
        return None
    m = re.search(re.escape(marker) + r"(.+?)" + cond_marker, text)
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
_INERT_ACTIONS = ("custom", "do_nothing")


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


def _set_global_modifier_fields(text, result):
    result["operation"] = "increase" if "多くなる" in text else "decrease"
    target_match = re.search(r"([^は]+)は", text)
    if target_match:
        raw_target = target_match.group(1).strip()
        result["target"] = "opponent" if "相手の" in raw_target else raw_target
    if "すべて" in text:
        result["all"] = True
    # 「…ライブカード1枚は…」 — the effect scopes to a fixed NUMBER of cards, as
    # opposed to 「すべてのライブカード」 (the constant form, which sets `all` and
    # leaves this unset). Captured when the text names 「<n>枚は」 right before the
    # 必要ハート clause; without it the engine cannot tell "one card" from "every
    # card" and over-applies (PL!S-bp5-010-N / PL!S-bp5-011-N).
    count_match = re.search(r"ライブカード(\d+)枚", text)
    if count_match is not None and "すべて" not in text:
        result["count"] = as_int(count_match.group(1))
    heart_match = re.search(HEART_ICON_ID, text)
    if heart_match:
        result["heart_colors"] = [f"heart{heart_match.group(1).zfill(2)}"]
    value_match = re.search(r"(\d+)つ多", text)
    result["value"] = as_int(value_match.group(1)) if value_match else 1
    # 「相手のライブ開始時、相手のライブカード置き場にあるライブカード1枚は…」
    # (PL!S-bp5-010-N / PL!S-bp5-011-N). The timing phrase is not a phantom
    # condition: it defers the heart penalty to the opponent's NEXT LiveStart,
    # so a live card they set AFTER this 登場 must still be counted. Keep it as
    # a separate wire field; the engine applies the effect at that timing while
    # the printed condition is still evaluated now.
    if "相手のライブ開始時" in text:
        result["timing_condition"] = "opponent_live_start"


_try_play_baton_touch = EffectPattern(
    match_all=["プレイに際し", "バトンタッチ"],
    action="play_baton_touch",
    extract={"count": r"(\d+)人のメンバーとバトンタッチ"},
)


def _try_duration_effect(text):
    """かぎり — duration effects.
    If the condition is an "unless pay N energy" pattern (negation + energy resource),
    convert to an optional cost instead of a conditional effect (Q92: player chooses)."""
    if DURATION_MARKER not in text:
        return None
    parts = text.split(DURATION_MARKER, SPLIT_LIMIT)
    ct = parts[0].strip() + DURATION_MARKER
    at = parts[1].strip().lstrip("、")
    cond = parse_condition(ct)
    action = parse_action(at)

    # Detect "unless pay N energy": negated condition with energy resource type
    if (
        cond.get("negation")
        and cond.get("resource_type") == "energy"
        and cond.get("count")
        and cond.get("operator") == ">="
    ):
        energy_count = cond["count"]
        # Restructure as optional cost + unconditional effect
        result = {"text": text, "action": action.get("action", "custom")}
        result["cost"] = {
            "type": "pay_energy",
            "energy": energy_count,
            "optional": True,
        }
        if action.get("action") == "sequential":
            result["actions"] = action.get("actions", [])
        else:
            result.update(action)
        return result

    result = {"text": text, "condition": cond, "duration": "as_long_as"}
    if cond:
        result["conditional"] = True
    result.update(action)
    # Restore outer condition — must not be overwritten by action's own condition
    if cond:
        result["condition"] = cond
    return result


def _set_blade_conversion(text, result):
    """「…は、すべて[青ブレード]になる」 → blade_type=青ブレード.

    Two spellings of the target, both live in the corpus: the literal
    `[青ブレード]` and the iconised `{{blade_heart03.png|b_heart03}}` (see
    `BLADE_HEART_ICON_RE` for why the icon index is the BASE palette).
    """
    match = re.search(r"すべて\[([^\]]+)\]", text)
    if match:
        result["blade_type"] = match.group(1)
    else:
        icon = re.search(r"すべて\{\{blade_heart0(\d)\.png\|", text)
        if not icon:
            return
        result["blade_type"] = BLADE_HEART_ICON_COLOUR[icon.group(1)] + "ブレード"
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"


def _set_blade_equal_gain(text, result):
    result["resource"] = "blade"
    icon_count = text.count(BLADE_ICON)
    if icon_count:
        result["count"] = icon_count


def _set_blade_same_thing_gain(text, result):
    result["resource"] = "blade"
    icon_count = text.count(BLADE_ICON)
    result["count"] = icon_count or 1
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"


def _set_blade_count_set(text, result):
    normalized = re.sub(r"\s+", "", text)
    pattern_text = re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", normalized)
    match = re.search(r"(\d+)つになる", pattern_text) or re.search(
        r"(\d+)になる", pattern_text
    )
    if match:
        result["count"] = as_int(match.group(1))
    if "ライブ終了時まで" in pattern_text:
        result["duration"] = "live_end"


def _try_cannot_play(text):
    """ver.1.09 (PL!HS-bp8-005 徒町小鈴): 「…いないかぎり、このカードを
    プレイできない」 — a standing cannot-play restriction gated by a live
    condition. The engine re-evaluates the condition at play time
    (util::is_constant_cannot_play), so only the card id is parked.

    Runs at the TOP of the dispatch order: the generic かぎり duration rule
    would otherwise claim the sentence, parse the tail 「このカードをプレイ
    できない」 as a custom action, and lose the restriction typing."""
    if "このカードをプレイできない" not in text:
        return None
    result = {
        "text": text,
        "action": "restriction",
        "restriction_type": "cannot_play",
        "target": "self",
        "conditional": True,
        "duration": "as_long_as",
    }
    marker = "、このカードをプレイできない"
    if marker in text:
        cond_text = text.split(marker, 1)[0].strip().rstrip("、。") + ("" if text.split(marker, 1)[0].strip().rstrip("、。").endswith("かぎり") else "かぎり")
        cond = parse_condition(cond_text)
        if _is_real_condition(cond):
            result["condition"] = cond
    return result


def _set_cannot_play_fields(text, result):
    """ver.1.09 (PL!HS-bp8-005 徒町小鈴): 「…いないかぎり、このカードを
    プレイできない」 — a standing cannot-play restriction gated by a live
    condition. The engine re-evaluates the condition at play time
    (util::is_constant_cannot_play), so only the card id is parked."""
    result["restriction_type"] = "cannot_play"
    result["target"] = "self"
    result["conditional"] = True
    result["duration"] = "as_long_as"
    marker = "、このカードをプレイできない"
    if marker in text:
        cond_text = text.split(marker, 1)[0].strip().rstrip("、。") + ("" if text.split(marker, 1)[0].strip().rstrip("、。").endswith("かぎり") else "かぎり")
        cond = parse_condition(cond_text)
        if _is_real_condition(cond):
            result["condition"] = cond


def _set_grant_blade_heart_fields(text, result):
    """ver.1.09 (PL!-bp8-023 Snow halation ab#0): 「エールによって公開される
    自分のコスト4以下のブレードハートを持たないメンバーカードは
    {{blade_heart08.png|b_heart08}}を持つ」 — a CONTINUOUS grant evaluated
    lazily at yell time (the revealed set does not exist at trigger time)."""
    result["blade_type"] = "b_heart08"
    result["target"] = "self"
    if "ライブ終了時まで" in text:
        result["duration"] = "live_end"
    cl = extract_cost_limit_with_operator(text)
    if cl:
        result["cost_limit"], result["cost_limit_operator"] = cl
    ct = extract_card_type(text)
    if ct:
        result["card_type"] = ct


def _try_success_zone_score_ref(text):
    """ver.1.09 (PL!-bp8-013-N 園田海未 ab#0): 「自分のカードの効果によって
    成功ライブカード置き場にあるライブカードのスコアの合計を参照するとき、
    自分の成功ライブカード置き場にカードがあるかぎり、その合計の値を＋２する」

    Not a live-score bonus: the +2 re-prices what OTHER effects read when
    they reference the success-zone score total, so it is a modify_score
    with target="success_zone_score_ref" (consumed by
    count_for_player_target's success-zone branch)."""
    idx = text.find("その合計の値を")
    if idx < 0 or "成功ライブカード置き場" not in text:
        return None
    m = re.search(r"その合計の値を[＋+]?\s*(\d+)", text)
    if not m:
        return None
    result = {
        "text": text,
        "action": "modify_score",
        "value": as_int(m.group(1)),
        "operation": "add",
        "target": "success_zone_score_ref",
        "conditional": True,
    }
    cond = parse_condition(text[:idx].strip().rstrip("、。"))
    if _is_real_condition(cond):
        result["condition"] = cond
    return result


def _set_restriction_fields(text, result):
    has_wait = "ウェイトしない" in text
    has_active = "アクティブにならない" in text or "アクティブにしない" in text
    result["restriction_type"] = (
        "cannot_wait_by_effect"
        if has_wait and "効果によっては" in text
        else "cannot_activate_by_effect"
        if has_active and "効果によっては" in text
        else "cannot_wait"
        if has_wait
        else "cannot_activate"
    )
    if "アクティブフェイズ" in text:
        result["phase"] = "active_phase"
    stripped = text.replace("相手の効果によっては", "").replace("自分の効果によっては", "").replace("効果によっては", "")
    if "自分と相手の" in stripped:
        result["target"] = "both"
    elif "自分の" in stripped:
        result["target"] = "self"
    elif "相手の" in stripped:
        result["target"] = "opponent"
    if "このターン" in text:
        result["duration"] = "this_turn"
    if "ライブ終了時まで" in text or "ライブ終了まで" in text:
        result["duration"] = "live_end"
    # 「次のターンのアクティブフェイズにアクティブにならない」 applies ONCE, at
    # the NEXT active phase — that is the `delayed` per-card flag in
    # effects/restriction.rs, keyed on the members this ability just waited
    # (HS-PR-038 ab#1). A bare 「アクティブにならない」 stays a standing
    # restriction, which the constants path (game_state/modifiers.rs) owns.
    if "次のターン" in text and "アクティブ" in text:
        result["delayed"] = True
    if "メンバー" in text:
        result["card_type"] = "member_card"
    if "エネルギー" in text:
        result["card_type"] = "energy_card"
    if has_wait:
        blade_limit = extract_blade_limit(text)
        if blade_limit:
            result.update(blade_limit)
        group_names = extract_all_groups(text)
        if group_names:
            result["group_names"] = group_names
        if "元々" in text:
            result["original_value"] = True


def _set_both_discard_until(text, result):
    first_text, second_text = re.split(r"その後[、。]?", text, maxsplit=1)
    first = {
        "text": first_text.strip(),
        "action": "discard_until_count",
        "target": "both",
        "multiple_targets": True,
    }
    count_match = re.search(r"(\d+)枚になるまで", first["text"])
    if count_match:
        first["target_count"] = as_int(count_match.group(1))
    # The wrapper's target/multiple_targets are the only non-structural fields a
    # sequential may carry, and they arrive through the one assembly point so the
    # policy stays readable (F2). The first leg's own target/multiple_targets are
    # the leg's, unchanged.
    make_sequential(
        result,
        [first, parse_effect(second_text.strip())],
        extras={"target": "both", "multiple_targets": True},
    )


def _matches_both_discard_until(text):
    return (
        "自分と相手はそれぞれ" in text
        and "枚になるまで" in text
        and ("控え室に置き" in text or "控え室に置く" in text)
        and len(re.split(r"その後[、。]?", text, maxsplit=1)) == 2
    )


_try_both_discard_until = EffectPattern(
    condition=_matches_both_discard_until,
    action="sequential",
    setter=_set_both_discard_until,
)


def _set_re_yell(text, result):
    actions = []
    source_text = text
    if "。" in text:
        preceding, source_text = text.rsplit("。", 1)
        preceding = preceding.strip()
        if preceding:
            parsed = parse_effect(preceding)
            if isinstance(parsed, dict):
                actions.extend(
                    parsed.get("actions", [])
                    if parsed.get("action") == "sequential"
                    else [parsed]
                )
        source_text = source_text.strip().lstrip("、")
    promoted_condition = None
    if actions and isinstance(actions[0].get("condition"), dict):
        promoted_condition = actions[0].pop("condition")
    actions.extend(
        [
            {
                "text": "ブレードハートを失い",
                "action": "re_yell",
                "lose_blade_hearts": True,
                "target": "self",
            },
            {
                "text": "もう一度エールを行う",
                "action": "perform_yell",
                "operation": "replace",
                "count": 1,
                "target": "self",
            },
        ]
    )
    result["text"] = source_text
    # The promoted condition gates the WHOLE re-yell sequence, so it rides on the
    # wrapper through the one assembly point (F2's parent-field policy).
    make_sequential(result, actions, condition=promoted_condition or _UNSET)


_try_re_yell = EffectPattern(
    condition=lambda t: "もう一度エールを行う" in t and "ブレードハートを失い" in t,
    action="sequential",
    setter=_set_re_yell,
)


def _try_heart_choice(text):
    """XXのうち、選んだYつ — choice between heart requirement options.
    e.g. "必要ハートは、heart01...か、heart04...か、heart05...のうち、選んだ1つにしてもよい"
    Each option is modify_required_hearts with the specific heart pattern."""
    if "のうち、選んだ" not in text and "のうち選んだ" not in text:
        return None
    at = text
    cond = None
    for marker in ("場合、", "場合"):
        if marker in text:
            parts = text.split(marker, 1)
            if len(parts) == 2:
                cond_text = parts[0].strip() + marker.rstrip("、")
                at = parts[1].strip().lstrip("、")
                cond = parse_condition(cond_text)
                break
    marker = "のうち、選んだ" if "のうち、選んだ" in at else "のうち選んだ"
    idx = at.find(marker)
    if idx < 0:
        return None
    options_text = at[:idx].strip()
    count = 1
    cm = re.search(r"選んだ(\d+)つ", at[idx:])
    if cm:
        count = as_int(cm.group(1))
    optional = "してもよい" in at or "てもよい" in at
    operation = "set"
    if "減らす" in at or "減る" in at:
        operation = "decrease"
    elif "増やす" in at or "増える" in at:
        operation = "increase"
    raw_options = re.split(r"か[、，]?", options_text)
    options = []
    icon_pat = HEART_ICON_ID
    for ro in raw_options:
        ro = ro.strip().rstrip("、，").strip()
        if not ro:
            continue
        hm = re.search(icon_pat, ro)
        if hm:
            ro = ro[hm.start() :].strip()
        if not ro:
            continue
        per_color = {}
        per_color_text = {}
        for m in re.finditer(icon_pat, ro):
            full = m.group(0)
            key = f"heart{m.group(1).zfill(2)}"
            per_color[key] = per_color.get(key, 0) + 1
            per_color_text.setdefault(key, "")
            per_color_text[key] += full
        sub_actions = []
        for color_str, color_count in per_color.items():
            icon_text = per_color_text.get(color_str, "")
            sub = {
                "text": icon_text if icon_text else f"{color_str}×{color_count}",
                "action": "modify_required_hearts",
                "heart_colors": [color_str],
                "operation": operation,
                "self_target": True,
                "count": color_count,
            }
            sub_actions.append(sub)
        if len(sub_actions) == 1:
            opt = sub_actions[0]
            opt["text"] = ro
        else:
            opt = make_sequential({"text": ro}, sub_actions)
        options.append(opt)
    if not options:
        return None
    result = {"text": text, "action": "choice", "options": options}
    if _is_real_condition(cond):
        result["condition"] = cond
    result["count"] = count
    if optional:
        result["optional"] = True
    return result


# ====================================================================
# EFFECT HANDLER DEFINITIONS & DISPATCH
# ====================================================================
# The _STRUCTURAL_EFFECT_RULES list defines the priority-ordered effect rules.
# Each EffectPattern takes raw effect text and returns a parsed dict or None.
# The first match wins — ordering is CRITICAL.
#
# Key constraints:
#   - Per-unit (につき) must be checked early because it restructures text
#   - Conditional shapes (場合/そうした場合) must be checked before single actions
#   - Sequential patterns (その後) must be checked before _try_conditional
# ====================================================================


def _set_timing_condition_gain(text, result):
    match = re.search(
        r"このターン中にエリアを移動した(?:(?:全て|すべて)の)?(?:(.+?)の)?メンバー[は、]+(.+?)を得る",
        text,
    )
    if not match:
        return
    resource_text = match.group(2)
    blade_count = resource_text.count(BLADE_ICON)
    result["text"] = resource_text + "を得る"
    result["resource"] = "blade"
    result["count"] = blade_count
    result["card_type"] = "member_card"
    result["timing_condition"] = "moved_this_turn"
    result["target"] = "self"
    if re.search(r"このターン中にエリアを移動した(?:全て|すべて)の", text):
        result["all"] = True
    if match.group(1):
        result["group_names"] = [
            match.group(1).strip("｢「『　 ").rstrip("｣」』　 ")
        ]


_try_timing_condition_gain = EffectPattern(
    condition=lambda t: re.search(
        r"このターン中にエリアを移動した(?:(?:全て|すべて)の)?(?:(.+?)の)?メンバー[は、]+(.+?)を得る",
        t,
    )
    is not None
    and t.count(BLADE_ICON) > 0,
    action="gain_resource",
    setter=_set_timing_condition_gain,
)


def _parse_place_under_heart_copy(text):
    """The two legs of 「…下に置く。そうしたとき、元々持つハートと同じになる」.

    Returns (move, heart_text) when both legs are present and the placement
    really does parse as a move; None otherwise. Matcher and setter share this
    so "does this phrase match?" and "build the effect" can never disagree.
    """
    if "同じになる" not in text or "そうしたとき" not in text:
        return None
    separator = "そうしたとき、" if "そうしたとき、" in text else "そうしたとき"
    place_text, _, heart_text = text.partition(separator)
    place_text = place_text.strip()
    heart_text = heart_text.strip().lstrip("、")
    if "このメンバーの下に置く" not in place_text:
        return None
    if "元々持つハート" not in heart_text or "と同じになる" not in heart_text:
        return None
    move = parse_action(place_text)
    if not move or move.get("action") != "move_cards":
        move = parse_effect(place_text)
    if not isinstance(move, dict) or move.get("action") != "move_cards":
        return None
    return move, heart_text


def _matches_place_under_heart_copy(text):
    return _parse_place_under_heart_copy(text) is not None


def _set_place_under_heart_copy(text, result):
    move, heart_text = _parse_place_under_heart_copy(text)
    move.setdefault("destination", "under_member")
    move.setdefault("count", 1)
    make_sequential(
        result,
        [
            move,
            {
                "text": heart_text,
                "action": "set_heart_type",
                "heart_type": None,
                "ref_value": "placed_under",
                "original_value": True,
                "self_target": True,
                "card_type": "member_card",
                "duration": "live_end",
            },
        ],
    )
    result["conditional"] = True


_try_place_under_heart_copy = EffectPattern(
    condition=_matches_place_under_heart_copy,
    action="sequential",
    setter=_set_place_under_heart_copy,
)


_STRUCTURAL_EFFECT_RULES = [
    EffectPattern(action="custom", handler=_try_timing_condition_gain),
    EffectPattern(action="custom", handler=_try_self_and_other),
    # Cost modification BEFORE _try_per_unit: both rules want 「…につき」
    # texts, but only the cost one can type them (ver.1.09 PL!N-bp8-005
    # 「コストは…1枚につき、1増える」 used to fall out as a custom per-unit
    # node). No non-cost text can match its コストは/減る/増える guard.
    EffectPattern(action="custom", handler=_try_cost_modification),
    EffectPattern(action="custom", handler=_try_per_unit),
    EffectPattern(action="custom", handler=_try_yell_source_modifier),
    EffectPattern(action="custom", handler=_try_activation_history_tiers),
    EffectPattern(action="custom", handler=_try_cost_set_from_reference),
    EffectPattern(action="custom", handler=_try_energy_ahead_alternative),
    EffectPattern(action="custom", handler=_try_conditional_alternative),
    EffectPattern(action="custom", handler=_try_character_specific),
    EffectPattern(action="custom", handler=_try_activation_suffix),
    EffectPattern(action="custom", handler=_try_kore_niyori_case),
    EffectPattern(action="custom", handler=_try_heart_select_reveal),
    EffectPattern(action="custom", handler=_try_choose_self_opponent),
    EffectPattern(action="custom", handler=_try_look_and_select),
    EffectPattern(action="custom", handler=_try_answer_choice),
    EffectPattern(action="custom", handler=_try_each_time),
    EffectPattern(action="custom", handler=_try_those_cards_add_hand_optional),
    EffectPattern(action="custom", handler=_try_discard_shuffle_to_bottom_optional),
    # 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」 — the offer
    # must be a conditional_on_optional, not a bare consequence, and it has to be
    # claimed BEFORE _try_conditional_sequential / _try_sequential turn the two
    # clauses into an unconditional sequence (which is what made
    # PL!-bp8-002-P/R and PL!-bp8-005-* free).
    EffectPattern(action="custom", handler=_try_self_to_deck_bottom_optional),
    EffectPattern(action="custom", handler=_try_discard_hand_recover_self_optional),
    EffectPattern(action="custom", handler=_try_discard_hand_reactivate_optional),
    EffectPattern(action="custom", handler=_try_discard_live_and_member_optional),
    EffectPattern(action="custom", handler=_try_unless_effect),
    EffectPattern(action="custom", handler=_try_opponent_action),
    EffectPattern(action="custom", handler=_try_opponent_after_conditional),
    EffectPattern(action="custom", handler=_try_reveal_until_chosen_card),
    EffectPattern(action="custom", handler=_try_reveal_until_live),
    EffectPattern(action="custom", handler=_try_furthermore),
    EffectPattern(action="custom", handler=_try_kore_niyori_result),
    EffectPattern(action="custom", handler=_try_sequential_duration),
    _try_place_under_heart_copy,
    EffectPattern(action="custom", handler=_try_conditional_sequential),
    EffectPattern(action="custom", handler=_try_sequential),
    EffectPattern(action="custom", handler=_try_duration_effect),
    EffectPattern(action="custom", handler=_try_sou_shinakatta),
    EffectPattern(action="custom", handler=_try_period_conditional),
    EffectPattern(action="custom", handler=_try_compound_select),
    EffectPattern(action="custom", handler=_try_shi_sequential),
    EffectPattern(action="custom", handler=_try_te_sequential),
    EffectPattern(action="custom", handler=_try_re_yell),
    EffectPattern(action="custom", handler=_try_implicit_sequential),
    EffectPattern(action="custom", handler=_try_conditional),
    EffectPattern(action="custom", handler=_try_ability_activation),
    EffectPattern(action="custom", handler=_try_heart_choice),
    EffectPattern(action="custom", handler=_try_choice),
    EffectPattern(action="custom", handler=_try_kore_niyori_cascade),
    EffectPattern(action="custom", handler=_try_baton_touch_effect),
    EffectPattern(action="custom", handler=_try_play_baton_touch),
    EffectPattern(action="custom", handler=_try_both_discard_until),
]

# ======================================================================
# EFFECT RULE REGISTRY (ADD NEW EFFECT PHRASES HERE)
# Each EffectPattern(...) row is dispatched before structural handlers. Rows use
# the same contract as every other effect rule. Keep rows narrow so they only
# fire on their phrase and do not shadow longer structural text.
# ======================================================================
_EFFECT_RULES: List[Any] = []


def _register_effect_rule(rule: EffectPattern) -> EffectPattern:
    _EFFECT_RULES.append(rule)
    return rule


# --- example rows: simple phrase → shape (proven identical to legacy output) ---
# Each setter calls _fill_defaults so the row's output carries the same
# source/destination enrichment as the structural effect rules. The condition
# matches the exact phrase (post-normalization) so a row never shadows longer
# structural text.
def _exact_effect_phrase(phrase: str):
    return lambda t: t.strip().rstrip("。") == phrase


_register_effect_rule(
    EffectPattern(
        condition=_exact_effect_phrase("カードを1枚引く"),
        action="draw_card",
        defaults={"count": 1},
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
_register_effect_rule(
    EffectPattern(
        condition=_exact_effect_phrase("カードを3枚引く"),
        action="draw_card",
        defaults={"count": 3},
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
# C5: dynamic blade-limit wait — "元々持つブレードの数がこのメンバーの下にある
# エネルギーカードの枚数に1を足した数以下のメンバー1人をウェイトにする".
# The limit is computed at resolution time as (energy cards under this member) + 1.
_register_effect_rule(
    EffectPattern(
        match="の下にあるエネルギーカードの枚数に1を足した数以下",
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_energy_under": True,
            "blade_limit_offset": 1,
            "blade_limit_operator": "<=",
            "source": None,
        },
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
# Relative blade-limit wait referenced to the ACTIVATING member
# (PL!S-pb2-011-P＋): 「相手のステージにいる、このメンバーより少ない数の
# ブレードを持つメンバー1人をウェイトにする」. Limit = (activating
# member's printed blade) − 1, computed at resolution time. Without
# this row the clause parsed as target=self with no limit at all —
# the 「相手の」evidence the clause linter requires was never emitted.
_register_effect_rule(
    EffectPattern(
        match_all=[
            "相手のステージにいる",
            "このメンバーより少ない数",
            "ウェイトにする",
        ],
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_activating_member": True,
            "blade_limit_offset": 1,
            "blade_limit_operator": "<=",
        },
        setter=lambda t, r: _fill_defaults(r, t),
    )
)
# Q266: dynamic blade-limit wait referenced to the COSTED member —
# "元々持つブレードの数がこれによりウェイトにしたメンバーが元々持つブレードの数より2つ以上
# 少ないメンバー1人をウェイトにする". Limit = (original blade of the member paid as the wait
# cost) − 2, computed at resolution time. "2つ以上少ない" = at most that many fewer → <=.
_register_effect_rule(
    EffectPattern(
        match_all=[
            "これによりウェイトにしたメンバー",
            "より",
            "以上少ないメンバー",
        ],
        action="change_state",
        defaults={
            "state_change": "wait",
            "count": 1,
            "card_type": "member_card",
            "target": "opponent",
            "original_value": True,
            "blade_limit_from_cost_member": True,
            "blade_limit_offset": 2,
            "blade_limit_operator": "<=",
            "source": None,
        },
        setter=lambda t, r: _fill_defaults(r, t),
    )
)


def _set_both_hand_keep_shuffle_under(t: str, r: Dict[str, Any]) -> None:
    """C6: 自分と相手はそれぞれ、手札のカードをN枚まで選び、選んだカード以外を
    シャッフルして自身のデッキの下に置く。その後、それぞれカードをN枚引く。
      select (hand, both, count=N, max, keep_shuffle_under)  keep up to N,
              shuffle the REST under own deck (handled by the engine)
      draw   (deck -> hand, both, count=N)
    """
    cm = re.search(r"カードを(\d+)枚まで選び", t)
    count = as_int(cm.group(1)) if cm else 1
    cm2 = re.search(r"その後、[^。]*カードを(\d+)枚引く", t)
    draw_count = as_int(cm2.group(1)) if cm2 else count
    actions = [
        {
            "text": t,
            "action": "select",
            "source": "hand",
            "count": count,
            "max": True,
            "keep_shuffle_under": True,
            "target": "both",
            "multiple_targets": True,
        },
        {
            "text": t,
            "action": "draw_card",
            "source": "deck",
            "destination": "hand",
            "count": draw_count,
            "target": "both",
            "multiple_targets": True,
        },
    ]
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        match="選んだカード以外のカードをシャッフルし",
        action="sequential",
        setter=_set_both_hand_keep_shuffle_under,
    )
)


def _set_both_draw_then_discard(t: str, r: Dict[str, Any]) -> None:
    """「自分と相手はカードをN枚引き、手札を1枚控え室に置く」 (idx294 SUNNY
    DAY SONG): ONE printed clause whose subject 「自分と相手は」 spans
    BOTH verbs. Splitting it into legs stamped `target: both` only on
    the draw leg, leaving the discard leg untargeted — the engine then
    discarded for one player only. Both legs are `both` here
    (move_cards carries multiple_targets, the corpus both-shape).
    Anchored at the clause start so the condition-prefixed full text
    does not fire this early and swallow its condition; the
    conditional-sequential handler strips the prefix and recurses.
    """
    m1 = re.search(r"カードを(\d+)枚引き", t)
    m2 = re.search(r"手札を(\d+)枚控え室に置く", t)
    draw_count = as_int(m1.group(1)) if m1 else 1
    discard_count = as_int(m2.group(1)) if m2 else 1
    actions = [
        {
            "text": f"自分と相手はカードを{draw_count}枚引く",
            "action": "draw_card",
            "source": "deck",
            "destination": "hand",
            "count": draw_count,
            "target": "both",
        },
        {
            "text": f"手札を{discard_count}枚控え室に置く",
            "action": "move_cards",
            "source": "hand",
            "destination": "discard",
            "count": discard_count,
            "card_type": "card",
            "target": "both",
            "multiple_targets": True,
        },
    ]
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分と相手はカードを\d+枚引き、手札を\d+枚控え室に置く", t.strip()
        )
        is not None,
        action="sequential",
        setter=_set_both_draw_then_discard,
    )
)


def _set_waitroom_to_deck_bottom_followup(t: str, r: Dict[str, Any]) -> None:
    """「自分の控え室からコストN以下の『G』のメンバーカードを1枚デッキの
    一番下に置いてもよい。そうしたとき、これによりデッキに置かれた
    メンバーカードが持つ{{heart}}1つにつき、必要ハートを減らす」
    (PL!S-pb2-041-L Amazing Travel DNA): the generic split collapses
    this to the trailing modify_required_hearts leg alone, losing the
    optional placement (and with it the deck-bottom destination the
    clause linter requires). Mirror the idx610 conditional_on_result
    shape: optional move waitroom->deck_bottom (group+cost filtered),
    preceding_moved result condition, per-heart followup counted over
    the moved cards (per_unit_source previous_moved_cards).
    """
    gm = re.search(r"『([^』]+)』のメンバーカードを1枚デッキの一番下に置いてもよい", t)
    group = gm.group(1) if gm else ""
    cm = re.search(r"コスト(\d+)以下", t)
    cost_limit = as_int(cm.group(1)) if cm else None
    hm = re.search(r"\{\{heart_(\d+)\.png\|(heart\d+)\}\}", t)
    heart_color = hm.group(2) if hm else "heart04"
    heart_icon = hm.group(0) if hm else "{{heart_04.png|heart04}}"
    split_at = t.find("。そうしたとき、")
    leg1 = t[:split_at].strip() if split_at >= 0 else t
    leg2 = t[split_at + len("。そうしたとき、"):].strip() if split_at >= 0 else ""
    primary = {
        "text": leg1,
        "action": "move_cards",
        "source": "discard",
        "destination": "deck_bottom",
        "count": 1,
        "card_type": "member_card",
        "target": "self",
        "group_names": [group] if group else [],
        "optional": True,
    }
    if cost_limit is not None:
        primary["cost_limit"] = cost_limit
        primary["cost_limit_operator"] = "<="
    followup = {
        "text": leg2,
        "action": "modify_required_hearts",
        "heart_colors": [heart_color],
        "operation": "decrease",
        "self_target": True,
        "count": 1,
        "per_unit": True,
        "per_unit_count": 1,
        "per_unit_heart_colors": [heart_color],
        "per_unit_source": "previous_moved_cards",
        "card_type": "member_card",
    }
    conditional = {
        "text": t,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": {
            "type": "card_count_condition",
            "source": "preceding_moved",
            "card_type": "member_card",
            "count": 1,
            "operator": ">=",
            "text": leg2,
        },
        "followup_action": followup,
    }
    r.clear()
    r.update(make_sequential({"text": t}, [conditional]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分の控え室からコスト\d+以下の『[^』]+』のメンバーカードを1枚デッキの一番下に置いてもよい。そうしたとき、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_waitroom_to_deck_bottom_followup,
    )
)


def _set_both_totals_score_and_heart(t: str, r: Dict[str, Any]) -> None:
    """「自分と相手の手札の枚数の合計がN枚以上あるなら、スコアを+1して
    必要ハートを増やし、自分と相手のエネルギーの合計がM枚以上あるなら、
    スコアを+1して必要ハートを増やす」 (PL!S-pb2-040-L Braveheart
    Coaster): two independent both-players-total legs under the outer
    condition. The generic split kept only the trailing hearts leg —
    both totals conditions and both score legs were lost, and the
    「相手の」evidence the linter requires never emitted. Conditions
    are card_count_condition with resource hand_count/energy at
    target/scope both (engine sums both players for those).
    """
    hm = re.search(r"\{\{heart_(\d+)\.png\|(heart\d+)\}\}", t)
    heart_color = hm.group(2) if hm else "heart02"
    heart_icon = hm.group(0) if hm else "{{heart_02.png|heart02}}"
    parts = t.split("、自分と相手のエネルギーの合計が", 1)
    leg_texts = [parts[0]]
    if len(parts) > 1:
        leg_texts.append("自分と相手のエネルギーの合計が" + parts[1])

    def make_leg(leg_text: str, resource: str, threshold: int) -> Dict[str, Any]:
        cond_end = leg_text.find("なら、")
        cond_text = leg_text[: cond_end + 2] if cond_end >= 0 else leg_text
        return {
            "text": cond_text,
            "condition": {
                "type": "card_count_condition",
                "resource_type": resource,
                "target": "both",
                "scope": "both",
                "aggregate": "total",
                "count": threshold,
                "operator": ">=",
                "text": cond_text,
            },
            "action": "sequential",
            "actions": [
                {
                    "text": "このカードのスコアを+1して",
                    "action": "modify_score",
                    "value": 1,
                    "operation": "add",
                    "self_target": True,
                },
                {
                    "text": f"必要ハートを{heart_icon}増やす",
                    "action": "modify_required_hearts",
                    "heart_colors": [heart_color],
                    "operation": "increase",
                    "self_target": True,
                    "count": 1,
                },
            ],
        }

    actions = []
    m_hand = re.search(r"手札の枚数の合計が(\d+)枚以上あるなら", t)
    m_en = re.search(r"エネルギーの合計が(\d+)枚以上あるなら", t)
    if m_hand:
        actions.append(make_leg(leg_texts[0], "hand_count", as_int(m_hand.group(1))))
    if m_en and len(leg_texts) > 1:
        actions.append(make_leg(leg_texts[1], "energy", as_int(m_en.group(1))))
    r.clear()
    r.update(make_sequential({"text": t}, actions))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分と相手の手札の枚数の合計が\d+枚以上あるなら、.*自分と相手のエネルギーの合計が\d+枚以上あるなら、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_both_totals_score_and_heart,
    )
)


def _set_chosen_member_max_heart_look(t: str, r: Dict[str, Any]) -> None:
    """「自分のステージにいる『G』のメンバー1人を選ぶ。そのメンバーが持つ
    ハートの中で、最も数が多い色1つの数と等しい枚数だけ、自分のデッキの
    上からカードを見る。その中からカードを1枚手札に加える。残りを控え室
    に置く」 (PL!S-pb2-004-PP): the generic parse looked a fixed 1 card
    and never asked which member — the look count is the CHOSEN member's
    largest single-colour printed heart count. Shape: select the stage
    member first, then look_and_select whose look count is the new
    `selected_member_max_heart` dynamic reference.
    """
    gm = re.search(r"『([^』]+)』のメンバー1人を選ぶ", t)
    group = gm.group(1) if gm else ""
    parts = t.split("。")
    leg_choose = parts[0].strip() if parts else t
    leg_look = parts[1].strip() if len(parts) > 1 else ""
    leg_take = "。".join(p.strip() for p in parts[2:] if p.strip())
    groups = [group] if group else []
    select_step = {
        "text": leg_choose,
        "action": "select",
        "source": "stage",
        "count": 1,
        "card_type": "member_card",
        "target": "self",
        "group_names": groups,
    }
    look_step = {
        "text": t,
        "action": "look_and_select",
        "look_action": {
            "text": leg_look,
            "action": "look_at",
            "source": "deck_top",
            "dynamic_count": {
                "type": "dynamic_count",
                "reference": "selected_member_max_heart",
                "mode": "equals",
            },
            "card_type": "member_card",
            "target": "self",
            "group_names": groups,
        },
        "select_action": {
            "action": "select_cards",
            "discard_remaining": True,
            "text": leg_take,
            "destination": "hand",
            "count": 1,
        },
        "group_names": groups,
    }
    r.clear()
    r.update(make_sequential({"text": t}, [select_step, look_step]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^自分のステージにいる『[^』]+』のメンバー1人を選ぶ。そのメンバーが持つハートの中で、最も数が多い色1つの数と等しい枚数だけ、自分のデッキの上からカードを見る。その中からカードを1枚手札に加える。残りを控え室に置く",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_chosen_member_max_heart_look,
    )
)


def _set_named_bottom_mill_followup(t: str, r: Dict[str, Any]) -> None:
    """「『G』のメンバーの名前を1つ選ぶ。その後、自分のデッキの一番下の
    カードを控え室に置く。これにより選んだ名前を持つメンバーカードが
    控え室に置かれた場合、そのカードを手札に加え、…ブレードを得る」
    (PL!S-pb2-003-PP): the generic parse invented a `select` from
    deck_bottom (no such zone for the select executor — the pool was
    empty and the whole ability no-opped) and lost the name-match
    condition. Correct shape: select any G member in deck (the name
    choice), mill deck-bottom unconditionally, name-match result
    condition, followup moves THE moved card to hand + blades.
    """
    gm = re.search(r"『([^』]+)』のメンバーの名前を1つ選ぶ", t)
    group = gm.group(1) if gm else ""
    blade_count = t.count("icon_blade") or 1
    parts = t.split("。", 2)
    leg_select = parts[0].strip() if parts else t
    leg_mill = parts[1].strip() if len(parts) > 1 else ""
    cond_text = parts[2].strip() if len(parts) > 2 else ""
    primary = {
        "text": leg_select + "。" + leg_mill,
        "action": "sequential",
        "actions": [
            {
                "text": leg_select,
                "action": "select",
                "source": "deck",
                "count": 1,
                "card_type": "member_card",
                "target": "self",
                "group_names": [group] if group else [],
                "distinct": "card_name",
            },
            {
                "text": leg_mill,
                "action": "move_cards",
                "source": "deck_bottom",
                "destination": "discard",
                "count": 1,
                "card_type": "card",
                "target": "self",
            },
        ],
    }
    conditional = {
        "text": t,
        "action": "conditional_on_result",
        "primary_effect": primary,
        "result_condition": {
            "type": "comparison_condition",
            "comparison_type": "name",
            "reference_card": "previous_selected",
            "source": "preceding_moved",
            "text": cond_text,
        },
        "followup_action": {
            "text": cond_text,
            "action": "sequential",
            "actions": [
                {
                    "text": "そのカードを手札に加え",
                    "action": "move_cards",
                    "source": "preceding_moved",
                    "destination": "hand",
                    "count": 1,
                    "card_type": "card",
                    "target": "self",
                },
                {
                    "text": "{{icon_blade.png|ブレード}}を得る",
                    "action": "gain_resource",
                    "resource": "blade",
                    "count": blade_count,
                    "duration": "live_end",
                },
            ],
        },
    }
    if group:
        conditional["group_names"] = [group]
    r.clear()
    r.update(make_sequential({"text": t}, [conditional]))


_register_effect_rule(
    EffectPattern(
        condition=lambda t: re.search(
            r"^『[^』]+』のメンバーの名前を1つ選ぶ。その後、自分のデッキの一番下のカードを控え室に置く。これにより選んだ名前を持つメンバーカードが控え室に置かれた場合、",
            t.strip(),
        )
        is not None,
        action="sequential",
        setter=_set_named_bottom_mill_followup,
    )
)
# Trailing effect rules. Named constants so the dispatch list below can hold
# them in order without burying the order in register() calls.
_EFFECT_BLADE_CONVERSION = EffectPattern(
    condition=lambda t: ("すべて[" in t and "]になる" in t)
    or ("すべて{{blade_heart0" in t and "になる" in t),
    action="set_blade_type",
    setter=_set_blade_conversion,
)
# This rule and _EFFECT_BLADE_EQUAL_GAIN both accept PL!N-bp3-011-P/R's full text
# (「…コストが同じ場合…同じことを行う」), with different parses — the overlap that
# docs/PARSER_CONSOLIDATION_SWEEP.md §F2 warns resolves "purely by registration
# index". Here the index is doing real work and the order is deliberate:
#
# * That card's effect is split into legs BEFORE effect dispatch, and the leg
#   「元々のブレードの数が同じ場合についても同じことを行う」 contains neither
#   を得る nor コストが同じ — only THIS rule reads it. It was deleted once on the
#   theory that the overlap made it shadowed; the golden diff caught it
#   immediately (the leg fell to `custom`, losing resource/count/duration).
# * The two rules read DIFFERENT clauses of one multi-clause text, so at
#   full-text level whichever wins is then re-split anyway — the overlap is
#   real but never decides a shipped parse for this card. Ordering the narrower
#   repeat-clause rule first keeps the framework's "narrower before broader"
#   rule true of the list itself, and tests/test_rule_shadowing.py checks every
#   REAL dispatch input (not full texts) for overlaps that would change a parse.
_EFFECT_BLADE_SAME_THING_GAIN = EffectPattern(
    match="同じことを行う",
    action="gain_resource",
    setter=_set_blade_same_thing_gain,
)
_EFFECT_BLADE_EQUAL_GAIN = EffectPattern(
    condition=lambda t: "を得る" in t and "コストが同じ" in t,
    action="gain_resource",
    setter=_set_blade_equal_gain,
)
_EFFECT_BLADE_COUNT_SET = EffectPattern(
    condition=lambda t: re.search(
        r"ブレードの数は(\d+)つになる",
        re.sub(r"\{\{[^|]+\|([^}]+)\}\}", r"\1", re.sub(r"\s+", "", t)),
    )
    is not None,
    action="set_blade_count",
    setter=_set_blade_count_set,
)
_EFFECT_RESTRICTION = EffectPattern(
    condition=lambda t: "ウェイトしない" in t
    or "アクティブにならない" in t
    or "アクティブにしない" in t,
    action="restriction",
    setter=_set_restriction_fields,
)
# ver.1.09 (PL!HS-bp8-005): 「このカードをプレイできない」 — standing play
# restriction, condition re-evaluated at play time.
_EFFECT_CANNOT_PLAY = EffectPattern(
    match="このカードをプレイできない",
    action="restriction",
    setter=_set_cannot_play_fields,
)
# ver.1.09 (PL!-bp8-023 ab#0): the orange blade heart grant. Requires BOTH
# halves of the sentence — 「ブレードハートを持たない」 (the grant's own
# filter) and the granted icon — so an ordinary 「Xを持つ」 text cannot hit it.
_EFFECT_GRANT_BLADE_HEART = EffectPattern(
    match_all=["ブレードハートを持たない", "blade_heart08.png"],
    action="grant_blade_heart",
    defaults={"blade_type": "b_heart08"},
    setter=_set_grant_blade_heart_fields,
)
_EFFECT_GLOBAL_MODIFIER = EffectPattern(
    condition=lambda t: re.search(r".+は、.+", t)
    is not None
    and "ある場合" not in t
    and "必要ハート" in t
    and ("多くなる" in t or "少なくなる" in t),
    action="modify_required_hearts_global",
    setter=_set_global_modifier_fields,
)


def _try_play_time_cost_set(text):
    """「このカードのプレイに際し、<move>。そうしたとき、このカードのコストはNになる。」

    Play-time alternative cost (rule 7.x): <move> is an optional payment
    made when playing the card; if paid, this card's play cost becomes N.
    Generic handler for any card with this template — replaces the former
    LL-bp7-001-specific override.

    Shape contract with the engine's play-time cost hook:
      effect = {action: modify_cost, operation: set, value: N,
                source/location: hand, characters, count, optional}
      cost   = the move itself (move_cards, per_character) — embedded as
               effect["cost"]; parse_ability lifts it to ability level.
    """
    if "プレイに際し" not in text:
        return None
    vm = re.search(r"このカードのコストは(\d+)になる", text)
    mm = re.search(r"プレイに際し、(.+?)。そうしたとき、", text)
    if not vm or not mm:
        return None
    move_text = mm.group(1)
    characters = extract_all_quoted_names(move_text)
    # 控え室に置く / 置いて / 置き — any placement form
    if not characters or "控え室に置" not in move_text:
        return None
    optional = extract_optional(move_text)
    effect = {
        "text": text,
        "action": "modify_cost",
        "operation": "set",
        "value": as_int(vm.group(1)),
        "source": "hand",
        "location": "hand",
        "card_type": "member_card",
        "characters": characters,
        "count": len(characters),
        "optional": optional,
        # Embedded play-time payment; parse_ability lifts this to
        # ability["cost"].
        "cost": {
            "text": move_text,
            "type": "move_cards",
            "source": "hand",
            "zone": "hand",
            "destination": "discard",
            "card_type": "member_card",
            "characters": characters,
            "count": 1,
            "per_character": True,
            "optional": optional,
        },
    }
    return effect


# ======================================================================
# EFFECT DISPATCH — the one place the effect rules are registered, in the
# order they fire. Registration index IS the priority, so the order is read
# off this one list instead of inferred from scattered magic numbers.
#
# This reproduces the previous priorities exactly, which encoded:
#   -10  play_time_cost_set  (most specific shape; must win before the
#                             generic handlers mis-parse a play-time cost)
#    0..4   _EFFECT_RULES
#  100..147 _STRUCTURAL_EFFECT_RULES
# 10000..10005 the six trailing rules
#
# Ordering rule, if you add a rule: a NARROWER phrase must come before a
# broader one that would otherwise swallow it. Narrowest first.
# ======================================================================
def _try_two_step_zone_move(text):
    """「<zone>にあるカードをN枚<dest>に加える。そうしたとき、これにより<...>」

    A MANDATORY two-step effect, gated by 「そうしたとき」 on the second leg. 星空 凛
    `PL!-pb2-014-P＋` (登場):

    > 手札の『lily white』のライブカードを1枚公開してもよい：
    > (1) 自分の成功ライブカード置き場にあるカードを1枚手札に加える。
    > (2) そうしたとき、これにより公開したカードを自分の成功ライブカード置き場に置く。

    The 「してもよい」 belongs to the COST (the optional reveal), so the EFFECT text is
    the plain two-step sentence above — and this is **not** the shape the existing
    「そうしたとき」 family handles. Every one of those splits 「<optional>そうしたとき、
    <consequence>」 and builds a `conditional_on_optional`; here both legs are mandatory
    and the marker only means "if leg (1) happened".

    What went wrong without this rule: the generic path kept only leg (2) — the
    `selected_cards` → `success_live_zone` move — and DROPPED leg (1), the take from the
    success zone to hand. It then tried to express 「そうしたとき」 as a condition and
    produced `{ locations: [success_live_card_zone, hand], count: 1, operator: "=" }`: a
    card-count comparison with `=` and no value, which decides nothing. So the card took
    one card out of the success zone and put nothing into hand.

    The gate on leg (2) is `source: "preceding_moved"` with `count: 1, operator: ">="` —
    "at least one card moved by the step before". That is the engine's existing spelling
    for a preceding-step result (`condition::is_moved_source`), so no new vocabulary.

    Scoped tightly: both legs must parse as `move_cards`, and the marker must be the
    sentence-initial 「。そうしたとき、」 that follows a complete clause — not the
    「してもよい」 offers the conditional family owns. A 「N人に/枚」 headcount or 「以下」
    bound in leg (1) is refused so it cannot claim the `previous_moved_cards` batch forms
    the generic `preceding_moved` handling already covers.
    """
    if "そうしたとき" not in text or "してもよい" in text:
        return None
    marker = "。そうしたとき、"
    if marker not in text:
        return None
    first, _, rest = text.partition(marker)
    first = first.strip()
    rest = rest.strip()
    if not first or not rest:
        return None
    # Both legs are card moves out of a named zone.
    if ".Success_Live" not in text and "成功ライブカード置き場" not in text:
        return None
    if re.search(r"\d+\s*(?:人|名)以上", first) or "以下" in first:
        return None
    leg_a = parse_action(first)
    leg_b = parse_action(rest)
    if not isinstance(leg_a, dict) or not isinstance(leg_b, dict):
        return None
    if leg_a.get("action") != "move_cards" or leg_b.get("action") != "move_cards":
        return None
    # 「そうしたとき」 gates the second leg on the first having moved something.
    leg_b = dict(leg_b)
    leg_b["condition"] = {
        "type": "card_count_condition",
        "source": "preceding_moved",
        "count": 1,
        "operator": ">=",
        "text": "そうしたとき",
    }
    return make_sequential(
        {"text": text},
        [
            dict(leg_a, text=first),
            dict(leg_b, text=rest),
        ],
        # This one node historically carried a stray `type` duplicating its
        # action; preserved so the migration is output-neutral. It is the only
        # such node in the corpus — an effect is typed by `action`, so `type`
        # here is a leftover worth deleting separately if anything ever reads it.
        extras={"type": "sequential"},
    )


def _try_optional_state_change_consequence(text):
    """「〜のメンバーをN人まで(状態)にしてもよい。そうしたとき、…」

    矢澤にこ `PL!-pb2-018-P＋`/`-R` (登場):

    > 相手のステージにいるウェイト状態のメンバーを3人までアクティブにしてもよい。
    > そうしたとき、これによりアクティブにしたメンバー1人につき、カードを1枚引く。

    The offer is the effect the player MAY take — waking members on the opponent's stage
    — not a payment. So this must NOT be `conditional_on_optional`: the engine's
    `execute_conditional_on_optional` presents that shape as a Skip/Pay CHOICE and runs
    the consequence on Pay, which is a cost-shaped contract. Action-shaped optionals go
    through `sequential` + `conditional: True`, the same route DIVE! takes (see the NOTE
    above `_try_conditional`'s caller). Misfiling this as a cost would let a player
    "pay" by waking nobody.

    **What the parse did before this rule:** the whole sentence collapsed to a bare
    `draw_card` behind a condition `{ state: wait, count: 1, operator: ">=" }`. So the
    「3人まで」 cap was lost, the 「てもよい」 was lost, and she drew 1 even when the player
    woke nobody — the consequence no longer depended on the offer at all.

    The offer node is handed to `parse_action` with the optionality stripped, so the
    existing `change_state` rules own the 「アクティブにする」/「ウェイトにする」/「能源にする」
    vocabulary and this rule owns only the optionality and the 「そうしたとき」 wiring.

    Scoped tightly: the offer must parse to `change_state`, and the consequence must be
    present. 「〜してもよい。そうしたとき、」 clauses whose offer is a payment or a move are
    already claimed by the `make_conditional_on_optional` family (ミア, 花帆, 澁谷かのん),
    and those must keep that shape — so a non-`change_state` offer is refused here rather
    than re-filed.
    """
    if "そうしたとき" not in text or "にしてもよい" not in text:
        return None
    if not re.search(r"(?:人|枚)まで", text):
        return None
    split = _split_optional_offer(text)
    if split is None:
        return None
    opt_text, cons_text = split
    # 「N人までアクティブにする」 — drop the optionality and let parse_action own the verb.
    offer_text = opt_text.replace("にしてもよい", "にする").strip()
    offer = parse_action(offer_text)
    if not isinstance(offer, dict) or offer.get("action") != "change_state":
        return None
    offer = dict(offer)
    offer["text"] = opt_text
    # 「N人まで」 is a CAP on the offer, not its count: waking fewer is allowed.
    m = re.search(r"(\d+)(?:人|枚)まで", opt_text)
    if m:
        offer["count"] = as_int(m.group(1))
        offer["max"] = True
    offer["optional"] = True
    cons = parse_effect(cons_text)
    if not isinstance(cons, dict) or not _parsed_to_something(cons):
        return None
    node = make_sequential({"text": text}, [offer, cons])
    node["conditional"] = True
    return node


# ----------------------------------------------------------------------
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
    m = re.search(r"コスト(\d+)以下", text)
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
        "cost_limit": as_int(m.group(1)),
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
    if "それぞれ1枚まで置く" not in text or "エネルギー" not in text:
        return None
    if "下に" not in text:
        return None
    groups = re.findall(r"『([^』]+)』", text)
    return {
        "text": text,
        "action": "place_energy_under_member",
        "source": "energy_zone",
        "destination": "under_member",
        "count": 2,
        "energy_count": 2,
        "card_type": "energy_card",
        "target": "self",
        "optional": True,
        "max": True,
        "multiple_targets": True,
        "group_names": groups,
    }


def _try_bp8_energy_return_then_draw(text):
    """PL!N-bp8-001-P ab#1: 「…メンバー1人の下にあるエネルギーカード1枚を、
    自分のエネルギー置き場にウェイト状態で置いてもよい。そうしたとき、
    カードを1枚引き、手札を1枚控え室に置く」.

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
    move = {
        "text": offer_text,
        "action": "move_cards",
        "source": "under_member",
        "destination": "energy_zone",
        "count": 1,
        "card_type": "energy_card",
        "target": "self",
        "state_change": "wait",
        "optional": True,
        "energy_count": 1,
        "target_member": "this_member",
    }
    draw = parse_action("カードを1枚引き")
    discard = parse_action("手札を1枚控え室に置く")
    if not all(isinstance(leg, dict) for leg in (draw, discard)):
        return None
    return make_sequential(
        {"text": text},
        [move, dict(draw, text="カードを1枚引き"), dict(discard, text="手札を1枚控え室に置く")],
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
    return make_sequential(
        {"text": text},
        [
            {
                "text": first,
                "action": "move_cards",
                "source": "stage",
                "destination": "discard",
                "count": 1,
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
                "count": 1,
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
def _try_bp8_live_return_then_discard_then_score(text):
    """PL!HS-bp8-017-L Bloom the smile, Bloom the dream!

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
    if "このカードを手札に戻し、手札を1枚控え室に置く" not in text:
        return None
    if "ライブカード置き場にカードが2枚以上" not in text:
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
    cond.setdefault("group_names", ["蓮ノ空"])
    payoff = parse_effect(payoff_text.strip())
    if not isinstance(payoff, dict) or payoff.get("action") != "sequential":
        return None
    # The two heart0 icons ARE the printed value. The tree post-pass derives it
    # from the parent text, but pin it here too so this node is correct on its own.
    for leg in payoff.get("actions", []):
        if leg.get("action") == "modify_required_hearts":
            leg.setdefault("value", 2)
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
                "text": "手札を1枚控え室に置く",
                "source": "hand",
                "destination": "discard",
                "count": 1,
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
    _m = re.search(r"相手がカードを(\d+)枚引くことを選んでもよい", text)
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
        "count": as_int(_m.group(1)),
        "action": "draw_card",
        "source": "deck",
        "destination": "hand",
        "target": "opponent",
        "action_by": "opponent",
        "optional": True,
    }
    return make_conditional_on_optional(text, draw, _on_accept(draw, consequence))


def _try_bp8_return_member_deploy_same_cost(text):
    """PL!HS-bp8-021-L みらくりえーしょん.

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
    if not sep or not deploy_text:
        return None
    groups = re.findall(r"『([^』]+)』", opt_text)
    if not groups:
        return None
    return_move = {
        "text": opt_text,
        "source": "stage",
        "destination": "hand",
        "count": 1,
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
        "count": 1,
        "card_type": "member_card",
        "target": "self",
        "group_names": groups,
        "action": "move_cards",
        "cost_reference": "previous_moved_card",
        "cost_offset": 0,
        "cost_limit_operator": "=",
    }
    suppress = parse_action("これにより登場した" + suppress_text)
    if not isinstance(suppress, dict) or suppress.get("action") != "suppress_ability_trigger":
        return None
    suppress["group_names"] = groups
    on_accept = make_sequential({}, [_committed(return_move), deploy, suppress])
    return make_conditional_on_optional(
        text, return_move, on_accept, suppress_debut_ability=True
    )


# P4: named priority bands. Registration priority = band base + 10*index,
# so inserting a rule renumbers only its own band (and not even that, if
# inserted at a gap) instead of shifting every later rule's priority.
# Band 1000: narrow front handlers (explicit list order = priority order).
_EFFECT_FRONT_PRIORITY = [
    # Most specific: play-time costs must beat the generic cost/effect
    # handlers, which would otherwise mis-type 「プレイに際し…」.
    EffectPattern(action="custom", handler=_try_play_time_cost_set),
    # ver.1.09 (PL!HS-bp8-005): the cannot-play restriction. Top priority —
    # the generic かぎり duration rule would steal the sentence.
    EffectPattern(action="custom", handler=_try_cannot_play),
    # ver.1.09 (PL!-bp8-013-N): the success-zone score-total reference bonus.
    # Most specific — the generic score/modify handlers would claim
    # 「その合計の値を＋２する」 without the reference semantics.
    EffectPattern(action="custom", handler=_try_success_zone_score_ref),
    # ver.1.09 (PL!HS-bp8-007-P / PL!N-bp8-001-P): three BP08 sentences the
    # generic rules invert (起動できない → activate_ability) or silently drop
    # (under-member energy placement/return). Narrowest-first, ahead of the
    # generic move / restriction / activate_ability rules.
    EffectPattern(action="custom", handler=_try_start_ability_lock),
    EffectPattern(action="custom", handler=_try_energy_under_each_of_two_hosts),
    EffectPattern(action="custom", handler=_try_bp8_energy_return_then_draw),
    # ver.1.09 (PL!-bp8-020-L): a two-step 「Aする。そうしたとき、Bする」 whose
    # first leg the generic change_state rule collapses into a condition gate,
    # losing both the named character and the conditional second leg.
    EffectPattern(action="custom", handler=_try_activate_named_then_wait),
    # ver.1.09 (PL!HS-bp8-008-P ab#1): the sacrifice is an EFFECT leg, not a
    # condition. Must precede `_try_two_step_zone_move`, which claims every
    # 「Aする。そうしたとき、Bする」 sentence and would keep only the return.
    EffectPattern(action="custom", handler=_try_sacrifice_then_same_area_return),
    # ver.1.09 wave 10: the four parser-blocked 蓮ノ空 lives. All three effect
    # handlers must precede `_try_conditional` (p=57), `_try_shi_sequential`
    # (p=53) and `_try_implicit_sequential` (p=56), which would otherwise drop
    # the printed legs. Guards are exact printed phrases, so narrowest-first.
    EffectPattern(action="custom", handler=_try_bp8_live_return_then_discard_then_score),
    EffectPattern(action="custom", handler=_try_opponent_draw_choice),
    EffectPattern(action="custom", handler=_try_bp8_return_member_deploy_same_cost),
    # Ahead of every move handler: it owns a TWO-leg sentence the single-move
    # rules would otherwise claim, keeping the second leg and losing the first.
    EffectPattern(action="custom", handler=_try_two_step_zone_move),
    # Ahead of the generic conditional: the offer is an ACTION, so the generic
    # handler turns it into a gate and the consequence stops depending on it.
    EffectPattern(action="custom", handler=_try_optional_state_change_consequence),
]

# Band 4000: singleton rules after the structural table.
_EFFECT_SINGLETONS = [
    _EFFECT_BLADE_CONVERSION,
    _EFFECT_BLADE_SAME_THING_GAIN,
    _EFFECT_BLADE_EQUAL_GAIN,
    _EFFECT_BLADE_COUNT_SET,
    _EFFECT_RESTRICTION,
    # ver.1.09 additions: cannot-play restriction and the Snow halation
    # orange blade heart grant. Both sit after the generic restriction
    # pattern because their texts cannot reach it (no ウェイト/アクティブ
    # markers), and both would be stolen by broader rules if placed later.
    _EFFECT_CANNOT_PLAY,
    _EFFECT_GRANT_BLADE_HEART,
    _EFFECT_GLOBAL_MODIFIER,
]

# Band 2000 = *_EFFECT_RULES, band 3000 = *_STRUCTURAL_EFFECT_RULES.
_EFFECT_DISPATCH_ORDER = [
    *_EFFECT_FRONT_PRIORITY,
    *_EFFECT_RULES,
    *_STRUCTURAL_EFFECT_RULES,
    *_EFFECT_SINGLETONS,
]

# Stable, searchable name for a registered rule, in descending order of how
# well it identifies the phrase:
#   handler — structural rules are `EffectPattern(handler=_try_x)` wrappers,
#             so the phrase they recognise lives on the HANDLER's __name__;
#             asking the wrapper alone left 49 of 50 named `structural_rule_N`.
#   setter  — declarative rules are identified by the field-populator they
#             delegate to, which is unique per rule where the action is not.
#   action  — last resort before a positional index, so no rule is ever
#             identified only by where it happens to sit in the list.
def _rule_name(rule, fallback: str) -> str:
    for candidate in (
        getattr(rule, "handler", None),
        getattr(rule, "setter", None),
        rule,
    ):
        name = getattr(candidate, "__name__", None)
        # `<lambda>` identifies nothing; keep looking.
        if name and name != "<lambda>":
            return name
    action = getattr(rule, "action", None)
    return f"{action}#{fallback}" if action else fallback


_effect_registry = PriorityRegistry("effect_rules")
for _band_base, _band in (
    (1000, _EFFECT_FRONT_PRIORITY),
    (2000, _EFFECT_RULES),
    (3000, _STRUCTURAL_EFFECT_RULES),
    (4000, _EFFECT_SINGLETONS),
):
    for _bi, _rule in enumerate(_band):
        _prio = _band_base + 10 * _bi
        _effect_registry.register(_prio, _rule_name(_rule, f"effect_rule_{_prio}"), _rule)

# ======================================================================
# POST-PROCESSING NORMALIZERS & CHAINING
# ======================================================================


def _has_position_keywords(text):
    positions = detect_positions(text)
    if not positions and "center" in text.lower():
        return "center"
    return ",".join(positions) if positions else None




# ─────────────────────────────────────────────────────────────────────────
# Field-propagation schema (single source of truth)
# ─────────────────────────────────────────────────────────────────────────
# The walkers below copy fields from parent context onto nested sub-actions
# without knowing each action's semantics. That is fine for generic fields
# (target, position, duration) but several fields are type-specific and must
# only ever land on an action whose own text says so — otherwise they silently
# change what the action targets (e.g. heart_colors on a move filters to one
# color; card_type/group_names on gain_resource redirects to group members).
#
# _CONTEXT_FIELDS        : the generic fields we propagate from parent context.
# _BLOCKED_FOR_ACTION    : action -> fields NEVER copied from context.
# _OWN_TEXT_REQUIRED     : (action, field) -> the sub-action must mention the
#                          field's subject in its own text, or the field is
#                          dropped (parent-context inheritance would be wrong).
#                          A callable value gets (sub, field_value) and returns
#                          whether to allow propagation.
# These tables are consulted by _clean_action_list AND _walk_extract_heart_colors
# so a single edit fixes every propagation path (no more ad-hoc scattered guards).
_CONTEXT_FIELDS = (
    "exclude_self",
    "exclude_by_name_source",
    "all",
    "target",
    "position",
    "activation_position",
    "source_position",
    "exclude_position",
    "group_names",
    "exclude_group_names",
    "heart_colors",
    "shuffle",
    "optional",
    "duration",
    "count",
)

_BLOCKED_FOR_ACTION = {
    # A gain's heart color is chosen by a preceding select; never inherit it.
    # card_type also never propagates onto a gain (only when text targets it).
    "gain_resource": {"heart_colors", "card_type"},
    # Heart color on a move means "move cards OF this color"; never from context.
    "move_cards": {"heart_colors"},
}


def _propagation_allowed(f, sub, parent_effect):
    """Return True if parent field `f` may be copied onto sub-action `sub`."""
    sub_action = sub.get("action")
    # exclude_self never lands on self-targeting / resource-grant actions.
    if f == "exclude_self" and (
        sub.get("target") == "self"
        or sub_action in ("gain_resource", "set_heart_type", "heart_selection", "modify_score")
    ):
        return False
    if f == "group_names" and sub_action == "change_state":
        if sub.get("card_type") == "energy_card":
            return False
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "group_names" and sub_action in (
        "draw_card",
        "move_cards",
        "modify_score",
        "sequential",
    ):
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "group_names" and sub_action == "gain_resource":
        return False
    # group_names on specify_heart_color / reveal: no group filtering.
    if f == "group_names" and sub_action in ("specify_heart_color", "reveal"):
        return False
    # group_names on modify_cost only for per-unit (needs the count filter).
    if (
        f == "group_names"
        and sub_action == "modify_cost"
        and not sub.get("per_unit")
    ):
        return False
    # group_names / heart_colors on move_cards only if the move's own text
    # mentions the subject (parent-context inheritance would mis-target the move).
    if f == "group_names" and sub_action == "move_cards":
        sub_text = sub.get("text", "")
        return any(g in sub_text for g in parent_effect[f])
    if f == "heart_colors" and sub_action == "move_cards":
        sub_text = sub.get("text", "")
        return "heart" in sub_text or "ハート" in sub_text or "色" in sub_text
    if f in _BLOCKED_FOR_ACTION.get(sub_action, set()):
        return False
    return True


def _clean_action_list(actions, parent_effect=None, parent_text=""):
    if not actions:
        return actions
    # Remove do_nothing actions
    cleaned = []
    for a in actions:
        if a.get("action") == "do_nothing":
            continue
        cleaned.append(a)
    if not cleaned:
        return actions[-1:] if actions else []
    # Propagate fields from parent to each sub-action (schema-driven).
    if parent_effect:
        for f in _CONTEXT_FIELDS:
            if f in parent_effect:
                for sub in cleaned:
                    if f not in sub and _propagation_allowed(f, sub, parent_effect):
                        sub[f] = parent_effect[f]
        # Propagate card_type from parent to sub-actions that don't have it
        pt = parent_effect.get("card_type")
        if pt:
            for sub in cleaned:
                if "card_type" not in sub and _propagation_allowed("card_type", sub, parent_effect):
                    sub["card_type"] = pt
        # Propagate cost_limit from parent to sub-actions
        cl = parent_effect.get("cost_limit")
        if cl:
            for sub in cleaned:
                if "cost_limit" not in sub:
                    sub["cost_limit"] = cl
        # Also propagate cost_limit_operator
        clo = parent_effect.get("cost_limit_operator")
        if clo and cl:
            for sub in cleaned:
                if "cost_limit_operator" not in sub:
                    sub["cost_limit_operator"] = clo
    return cleaned


def _walk_ensure_text(d, ctx_text, full_text):
    # Ensure every condition/effect dict has a text field
    if "text" not in d and ("type" in d or "action" in d):
        if ctx_text:
            d["text"] = ctx_text
        elif full_text:
            d["text"] = full_text


def _walk_propagate_activation_position(d, original_text, full_text):
    # Check activation position if not set — first from parenthetical notes,
    # then from position icons ({{center.png}}, {{leftside.png}}, {{rightside.png}})
    # in the original text (e.g. {{leftside.png|左サイド}} after a trigger).
    if "activation_position" not in d:
        parenthetical = d.get("parenthetical", [])
        for note in (
            parenthetical if isinstance(parenthetical, list) else [parenthetical]
        ):
            if "起動できる" in note or "発動する" in note:
                pos = _has_position_keywords(note)
                if pos:
                    d["activation_position"] = pos
                    break

    if "activation_position" not in d:
        raw = original_text or full_text
        positions = detect_icon_positions(raw)
        if positions:
            d["activation_position"] = ",".join(positions)


# The clause separators that may sit between a condition's text and the part
# of the action text a group can actually filter.
_CLAUSE_SEPARATORS = ("、", "場合、", "とき、", "なら、")


def _accepts_group_filter(d):
    """True when a group_names filter is meaningful on this node.

    Four kinds of node must never be group-filtered:
      - an energy change_state: energy cards are generic
      - a gain_resource that is not per-unit: a leaked group makes the engine
        hand the resource to ALL matching group members, not the one that gained
      - a non-per-unit modify_cost, for the same reason
      - a card_count_condition: the parser already handles pure group-filtered
        counts, and _walk would wrongly add a filter to inclusion-pattern
        counts ("1人を含む")
    """
    if d.get("action") == "change_state" and d.get("card_type") == "energy_card":
        return False
    if d.get("action") in ("gain_resource", "modify_cost") and not d.get("per_unit"):
        return False
    return d.get("type") != "card_count_condition"


def _condition_text(d):
    """The text of this node's attached condition, or ""."""
    cond = d.get("condition")
    return cond.get("text", "") if isinstance(cond, dict) else ""


def _text_after_condition(node_text, cond_text):
    """`node_text` trimmed to the part following the condition clause.

    A group named in the condition but not after the clause boundary belongs
    to the condition, not to the action. With no condition text there is no
    boundary to find, so the text is returned whole.
    """
    if not cond_text:
        return node_text
    for sep in _CLAUSE_SEPARATORS:
        joined = cond_text + sep
        if joined in node_text:
            return node_text.split(joined, 1)[-1]
    return node_text


def _group_names_from_context(d, d_ctx, ctx_text):
    """The group filter this node should inherit from context, or [].

    The group is read from the node's own text first, then the text context,
    then the parent context. A parent-context group reaches the node only when
    the node actually depends on that condition's clause.
    """
    if not (d.get("action") or d.get("type") or d.get("condition") or "text" in d):
        return []
    # Strip the own-card CAUSE phrase first: its 『X』 names the causer, scoped
    # on the trigger as cause_group_names, and must not be read as this node's
    # group filter (PL!-pb2-015 西木野真姫 ab#0).
    own_ctx = _strip_own_card_effect_cause(d_ctx)
    parent_ctx = _strip_own_card_effect_cause(ctx_text)
    groups = _quoted_group_names(own_ctx or "")
    from_parent = not groups and bool(parent_ctx)
    if from_parent:
        groups = _quoted_group_names(parent_ctx or "")
    if not groups or not _accepts_group_filter(d):
        return []
    # The same group may be named several times in one clause.
    groups = list(dict.fromkeys(groups))
    if from_parent:
        # Only a node that names the group itself, or that compares names
        # (sub-conditions with `distinct`, which need the group to know which
        # cards to compare), may take a parent's group. Pushing it anywhere
        # else would make e.g. "『みらくらぱーく！』" or a condition-only
        # "『Liella!』のメンバーからバトンタッチ" filter the action itself.
        named_own = any(group in (own_ctx or "") for group in groups)
        return groups if named_own or d.get("distinct") else []
    # The group may belong to the condition alone ("『スリーズブーケ』のメンバーが
    # いる場合"), so it filters the action only when the action draws on the
    # condition's cards or names the group after the clause boundary.
    node_text = _text_after_condition(d.get("text") or "", _condition_text(d))
    if d.get("source") == "those_cards" or any(g in node_text for g in groups):
        return groups
    return []


def _walk_propagate_text_context_fields(d, d_ctx, ctx_text):
    # Propagate exclude_self from text context to sub-actions.
    # "このメンバー以外" = "other than this member" → always exclude the activating card.
    # per_unit gain_resource/heart effects should receive exclude_self
    # (e.g. "ほかのメンバー1人につき" needs self excluded from the count).
    # Non-per_unit self-buffs (plain "gain_resource" without "per_unit")
    # are excluded since target="self" + exclude_self is contradictory,
    # UNLESS the text explicitly says "このメンバー以外".
    if (
        "exclude_self" not in d
        and "exclude_by_name_source" not in d
        and d_ctx
        and ("このメンバー以外" in d_ctx or "ほかの" in d_ctx or "他の" in d_ctx)
    ):
        is_per_unit = d.get("per_unit", False)
        is_self_buff = d.get("action") in (
            "set_heart_type",
            "heart_selection",
            "modify_score",
            "change_state",
        ) or (d.get("action") in ("gain_resource",) and not is_per_unit)
        if (
            "このメンバー以外" in d_ctx
            or d.get("action") == "position_change"
            or d.get("target") != "self"
        ) and not is_self_buff:
            d["exclude_self"] = True

    # Propagate distinct from text context — use string form for serde compat
    if (
        "distinct" not in d
        and d_ctx
        and ("名前の異なる" in d_ctx or "異なる名前" in d_ctx)
    ):
        d["distinct"] = "card_name"

    # Propagate original_value from text context (元々持つ for blade/heart comparisons)
    if "original_value" not in d and d_ctx and check_original_value(d_ctx):
        d["original_value"] = True

    # Propagate group_names from text context (including parent context) to any dict node
    if "group_names" not in d:
        inherited = _group_names_from_context(d, d_ctx, ctx_text)
        if inherited:
            d["group_names"] = inherited

    # Propagate shuffle from text context
    if "shuffle" not in d and d_ctx and "シャッフル" in d_ctx:
        d["shuffle"] = True


def _normalize_heart_ids(text: str) -> List[str]:
    """Deduplicated, zero-padded heart color ids from bare 'heart_N' mentions."""
    return _heart_ref_ids(text, unique=True)


def _walk_extract_heart_colors(d, d_text, ctx_text):
    # Extract heart_colors from action text for gain_resource / modify_required_hearts
    if "heart_colors" not in d and d.get("action") in (
        "gain_resource",
        "modify_required_hearts",
        "move_cards",
    ):
        # gain_resource uses the heart color selected by a
        # preceding select action (stored in conditional_choice) —
        # never inherit heart_colors from parent context.
        if d.get("action") == "gain_resource":
            search_text = d_text or ""
        else:
            # Check own text first, then parent context
            search_text = d_text or ""
            # Actions with explicit heart_color (e.g. from character_effects)
            # should not inherit aggregate heart_colors from parent context.
            # Heart color is only inherited from context when the schema allows
            # it for this action type (never for blanket/all moves or gains).
            if not re.search(HEART_HAS_REF, search_text) and ctx_text:
                if not d.get("heart_color"):
                    if _propagation_allowed("heart_colors", d, {"text": ctx_text}):
                        search_text = ctx_text
        hc = _normalize_heart_ids(search_text)
        if not hc and "heart_00" in search_text:
            hc = ["heart00"]
        if hc:
            d["heart_colors"] = hc
    # For modify_required_hearts, set value = per-color count (not total).
    # The icon sequence {heart02×3, heart03×3, ...} means 3 per color, not 12 total.
    if d.get("action") == "modify_required_hearts" and "value" not in d:
        if d.get("per_unit_heart_colors"):
            # Per-unit shapes (「heart04 1つにつき…heart04を1減らす」):
            # the decrement per unit is the numeral before 減らす/増やす
            # (default 1), NOT the icon count — the unit clause repeats
            # the same icon, so counting icons double-counts it
            # (PL!S-pb2-041-L read −10 for 5 hearts).
            m = re.search(r"(\d+)(?:つ)?(?:減らす|増やす)", d_text or "")
            d["value"] = int(m.group(1)) if m else 1
        else:
            search_val = d_text or ""
            if not re.search(HEART_HAS_REF, search_val) and ctx_text:
                search_val = ctx_text
            target_colors = d.get("heart_colors", [])
            color_counts = _count_heart_refs(search_val, target_colors or None)
            per_color = _uniform_count(color_counts)
            if per_color is not None:
                d["value"] = per_color

    # Detect possession pattern (を持つ) in gain_resource heart effects:
    # when the text says "member POSSESSING heartXX", the heart_colors
    # should act as a TARGET FILTER, not just the resource to grant.
    # Only set the filter when a heart icon appears BEFORE "を持つ"
    # (e.g. "{{heart_01.png|heart01}}を持つ"), not when the heart is
    # the thing being gained after "を持つ" (e.g. "グループ名を持つ...heart01を得る").
    if (
        d.get("action") == "gain_resource"
        and d.get("resource") in ("heart", "ハート")
        and d.get("heart_colors")
    ):
        d_text_local = d.get("text", "") or ""
        possess_pos = d_text_local.find("を持つ")
        if possess_pos >= 0:
            before = d_text_local[:possess_pos]
            if re.search(HEART_ICON, before):
                d["filter_targets_by_heart_colors"] = True

    # Extract heart_colors from the node's own text for look_and_select select_actions.
    # Uses d.get("text") instead of ctx_text to avoid inheriting heart colors
    # from unrelated parts of the parent effect (e.g. a followup condition like
    # "30以上の場合、さらにこのカードの必要ハートを{{heart_00.png|heart0}}減らす").
    node_text = d.get("text") or ""
    if "heart_colors" not in d and d.get("action") == "select_cards" and node_text:
        hc = _normalize_heart_ids(node_text)
        if hc:
            d["heart_colors"] = hc
            if detect_require_all_hearts(node_text):
                d["require_all_heart_colors"] = True


def _walk_propagate_all_and_targets(d, d_ctx):
    # Propagate all from text context (must match _fill_defaults patterns)
    if (
        "all" not in d
        and d_ctx
        and _ALL_KW_RE.search(d_ctx)
    ):
        d["all"] = True

    # Propagate multiple_targets from parent text to sub-actions
    if d_ctx and "それぞれ" in d_ctx:
        for sub_key in ("actions", "options"):
            if sub_key in d:
                for sub in d.get(sub_key, []):
                    if "multiple_targets" not in sub:
                        if (
                            "それぞれ" in sub.get("text", "")
                            or sub.get("target") == "both"
                        ):
                            sub["multiple_targets"] = True


def _bind_condition_to_moved_count(cond, prev_count):
    """Point a 「すべて/全部」 condition at the cards the previous step moved.

    「すべて」 means ALL of them, so the comparison becomes exact: count = how
    many moved, operator "=", source "preceding_moved". A card-count condition
    that already carries a real number or a non-default operator is left alone —
    the clause is then about something other than the moved set. A group
    condition has no count of its own, so it converts into one.
    """
    if cond.get("type") == "card_count_condition":
        if cond.get("count", 1) != 1 or cond.get("operator", ">=") != ">=":
            return
    elif cond.get("type") == "group_condition":
        cond["type"] = "card_count_condition"
    else:
        return
    cond["count"] = prev_count
    cond["operator"] = "="
    cond["source"] = "preceding_moved"


def _bind_condition_to_revealed_count(cond, prev_count):
    """Point a 「すべて」 condition at the cards the previous step REVEALED.

    「デッキの上から4枚公開する。それらがすべて…」 has no move: the antecedent is
    the reveal pool, not `preceding_moved`. The generic extractor gives the
    condition its default count of 1, which can never equal the four revealed
    cards, so PL!-pb2-013's whole payoff was unconditionally skip-gated.
    """
    if cond.get("type") not in ("card_count_condition", "group_condition"):
        return
    if cond.get("count", 1) not in (1, prev_count):
        return
    if cond.get("operator", "") not in (">=", "=", ""):
        return
    cond["type"] = "card_count_condition"
    cond["count"] = prev_count
    cond["operator"] = "="
    cond["location"] = "revealed_cards"
    cond.pop("source", None)


def _walk_propagate_sequential_links(d):
    """Link a sequential's conditions to the step before them.

    Two phrasings, two different conditions:
      「すべて」/「全部」  "if ALL moved cards match" → exact count over the moved
                          set, so a group condition converts into a count one
      「それらの中に」/「これにより」  "if any among moved cards match" → source
                          only, keeping the count the condition already had

    Plus a trailing rule: a bare 「2枚ある場合」 with no filter of its own
    inherits the fields of the preceding_moved condition, because it is talking
    about the same cards.
    """
    if d.get("action") == "sequential" and "actions" in d:
        acts = d["actions"]
        prev_cost_limit = None
        prev_cost_op = None
        prev_count = None
        prev_count_kind = None
        prev_pm_cond = None
        reveal_context = False
        last_gate_text = None
        for act in acts:
            clause = act.get("text") or ""
            # 「公開したカードの中から…／残りを…」 refers to the reveal pool,
            # not to whatever zone the destination happens to suggest.
            if act.get("action") == "reveal":
                reveal_context = True
            elif reveal_context and act.get("action") == "move_cards":
                if "公開したカードの中から" in clause or clause.startswith("残り"):
                    act["source"] = "revealed_cards"
            # Propagate cost_limit from select to subsequent reveal
            if act.get("action") == "select":
                prev_cost_limit = act.get("cost_limit")
                prev_cost_op = act.get("cost_limit_operator")
            elif act.get("action") == "reveal" and prev_cost_limit is not None:
                if "cost_limit" not in act:
                    act["cost_limit"] = prev_cost_limit
                if "cost_limit_operator" not in act and prev_cost_op is not None:
                    act["cost_limit_operator"] = prev_cost_op
            cond = act.get("condition", {})
            cond_text = cond.get("text", "")
            # 「場合、Aし、残りをBに置く」: the trailing sweep is inside the
            # branch that ALREADY passed its gate. Re-evaluating that gate
            # after the take shrank the pool makes it false (4 -> 3) and the
            # remainder never moves.
            if clause.startswith("残り") and cond_text and cond_text == last_gate_text:
                act.pop("condition", None)
                cond = {}
                cond_text = ""
            if (
                "すべて" in cond_text or "全部" in cond_text
            ) and prev_count is not None:
                if prev_count_kind == "reveal":
                    _bind_condition_to_revealed_count(cond, prev_count)
                else:
                    _bind_condition_to_moved_count(cond, prev_count)
            if (
                "それらの中に" in cond_text or "これにより" in cond_text
            ) and prev_count is not None:
                if cond.get("type") in (
                    "card_count_condition",
                    "location_condition",
                    "group_condition",
                ) and cond.get("source") in (None, "card", "discard"):
                    cond["type"] = "card_count_condition"
                    cond["source"] = "preceding_moved"
                    cond.pop("location", None)
                elif (
                    cond.get("type") == "comparison_condition"
                    and cond.get("card_property")
                ):
                    # 「それらの中にコスト9以上のブレードハートを持たない
                    # 『虹ヶ咲』のメンバーカードがある場合」 (PL!N-bp8-030-L) is an
                    # EXISTENCE test over the cards the preceding step moved, not
                    # a numeric comparison: 「ある場合」 = "at least one such card".
                    # It was parsed as a `comparison_condition`, which the engine
                    # evaluates with `evaluate_cost_total` — that reads a zone
                    # total and never looks at `card_property` or `negation` at
                    # all, so both filters were silently dropped and the zone was
                    # whatever the default resolved to. Convert to the count form
                    # the sibling clauses already use; the printed cost bound
                    # survives as `cost_limit` (already present).
                    cond["type"] = "card_count_condition"
                    cond["source"] = "preceding_moved"
                    cond["count"] = 1
                    cond["operator"] = ">="
                    cond.pop("location", None)
                    cond.pop("comparison_type", None)
                    cond.pop("cost_total", None)
                    # 「…を持たない」 is a property negation (∃¬prop), not the
                    # clause negation (¬∃prop) that `negation: true` encodes.
                    if (
                        cond.get("card_property") == "has_blade_heart"
                        and cond.get("negation")
                    ):
                        cond["card_property"] = "no_blade_heart"
                        cond.pop("negation", None)
            # Track the last preceding_moved condition so bare follow-up count
            # conditions ("2枚ある場合") can inherit its filter fields.
            if cond.get("source") == "preceding_moved":
                prev_pm_cond = cond
            elif (
                prev_pm_cond is not None
                and cond.get("type") == "card_count_condition"
                and cond.get("source") is None
                and "location" not in cond
                and "card_type" not in cond
                and re.search(r"^\d+枚ある場合$", cond_text.strip())
            ):
                # Bare count escalation — inherit the preceding_moved filter
                cond["source"] = "preceding_moved"
                for _key in ("card_type", "negation", "card_property"):
                    if _key in prev_pm_cond and _key not in cond:
                        cond[_key] = prev_pm_cond[_key]
            # Update the "preceding" set AFTER this step's condition has been
            # bound: a step's 「すべて」 refers to what came BEFORE it, not to
            # the move the step itself is about to perform.
            if act.get("action") == "move_cards" and act.get("count"):
                prev_count = act["count"]
                prev_count_kind = "move"
            elif act.get("action") == "reveal" and act.get("count"):
                prev_count = act["count"]
                prev_count_kind = "reveal"
            # Also look inside a nested sequential (e.g. draw+discard grouped together)
            elif act.get("action") == "sequential" and "actions" in act:
                for _sub in act["actions"]:
                    if _sub.get("action") == "move_cards" and _sub.get("count"):
                        prev_count = _sub["count"]
                        prev_count_kind = "move"
            if cond_text:
                last_gate_text = cond_text


# Condition kinds that carry a count and therefore need an operator.
_COUNTED_CONDITION_TYPES = ("comparison_condition", "card_count_condition", "location_condition")

# 「高い/多い/大きい」 and 「低い/少ない/小さい」 — a comparison that is not
# written with a numeric 以上/以下.
_GREATER_WORDS = ("高い", "多い", "大きい")
_LESSER_WORDS = ("低い", "少ない", "小さい")


def _infer_comparison_operator(d, text):
    """Fill the comparison operator a count condition leaves unstated.

    「以下」 is tested before 「以上」 so a compound like 「1枚以上公開…2枚以下の
    場合」 picks ≤2 (the real condition) rather than ≥1 (the trigger clause).
    """
    if d.get("count") is None or d.get("comparison_target"):
        return
    # Always override a pre-set operator for an explicit 以上/以下.
    if "以下" in text:
        d["operator"] = "<="
    elif "以上" in text:
        d["operator"] = ">="
    elif "operator" not in d:
        d["operator"] = "="


def _infer_unbounded_comparison_operator(d, text):
    """Fill the operator for a comparison that names no count at all."""
    if "operator" in d:
        return
    if d.get("values"):
        d["operator"] = "in"
    elif d.get("comparison_target"):
        if any(word in text for word in _GREATER_WORDS):
            d["operator"] = ">"
        elif any(word in text for word in _LESSER_WORDS):
            d["operator"] = "<"


def _walk_set_defaults(d, d_text, ct):
    # Default target to "self" for location_conditions if missing
    if d.get("type") == "location_condition" and "target" not in d:
        d["target"] = "self"

    if ct in _COUNTED_CONDITION_TYPES:
        text = d.get("text", "")
        # A cost_limit already states the number, so the count must not
        # override it with the text's own 以上/以下.
        if not (ct == "card_count_condition" and "cost_limit" in d):
            _infer_comparison_operator(d, text)
        _infer_unbounded_comparison_operator(d, text)

    # Infer count from cost_limit for comparison_conditions (non-cost comparisons)
    if (
        ct == "comparison_condition"
        and "count" not in d
        and d.get("cost_limit") is not None
        and d.get("comparison_type") != "cost"
    ):
        d["count"] = d["cost_limit"]

    # Default per_unit_count to 1 when missing
    if d.get("per_unit") and "per_unit_count" not in d:
        d["per_unit_count"] = 1


def _walk_propagate_position(d, d_ctx, d_text):
    # Propagate position from text context (for condition+action splits)
    # Don't set position if source_position or exclude_position already set,
    # or if positions_characters already encodes per-position mappings.
    # Also don't set position when multiple positions are detected (comma-separated):
    # "left_side,right_side" belongs in activation_position, not position.
    # The position field is a cross-comparison filter expecting a single value.
    #
    # If the merged condition ALREADY carries the positional qualifier
    # (e.g. each_time resolution watchers: 「センターエリアにいる…能力が
    # 解決したとき、そのメンバーをポジションチェンジする」), the qualifier
    # describes the TRIGGER context — duplicating it onto the action body
    # would make position_change read it as a source/destination.
    cond = d.get("condition")
    if (
        d.get("trigger_type") == "each_time"
        and isinstance(cond, dict)
        and cond.get("position")
    ):
        return
    if (
        "position" not in d
        and "source_position" not in d
        and "exclude_position" not in d
        and "positions_characters" not in d
        and d_ctx
    ):
        # A bracketed marker 「[センター]」/「[左サイド]」/「[右サイド]」 is a
        # RESTRICTION on where the activating member must stand. It belongs in
        # `activation_position` (the engine's gate, condition/mod.rs), NOT in
        # `position`, whose single-value form is a "count cards AT this area"
        # filter and is inert without position_compare. The keyword scan below
        # matches センター anywhere, so without this branch the restriction was
        # stamped into `position` and silently dropped — PL!S-cl1-004-CL fired
        # off-centre.
        bracket_pos = detect_bracket_positions(d_ctx)
        if bracket_pos:
            if "activation_position" not in d:
                d["activation_position"] = ",".join(bracket_pos)
        else:
            pos = _has_position_keywords(d_ctx)
            if pos and "," not in pos:
                d["position"] = pos
            elif pos:
                # Multi-position: set activation_position instead
                if "activation_position" not in d:
                    d["activation_position"] = pos

    # Strip {{center.png|センター}} etc from text when extracted as position
    if d.get("position") and d_text:
        d["text"] = re.sub(
            r"\{\{.+?\.png\|(?:センター|左サイド|右サイド)\}\}", "", d_text
        ).strip()

    # Mark original_value flag for 元々持つ patterns
    if "original_value" not in d and d_text and check_original_value(d_text):
        d["original_value"] = True

    # Operator ownership for original-value conditions: the operator is
    # consumed per-card (current vs original hearts/blade). 「元々…より多い」
    # is a STRICT comparison; ">=" here would make every unboosted member
    # qualify. The outer member-count threshold stays >= engine-side.
    if (
        d.get("original_value")
        and "blade_limit" not in d
        and d.get("operator") == ">="
        and d_text
        and ("より多い" in d_text or "より多く" in d_text)
    ):
        d["operator"] = ">"


def _walk_propagate_flags(d, d_ctx):
    # Mark group_reference for non-bracket group name patterns (safe string field)
    if "group_reference" not in d and d_ctx:
        if "同じグループ名" in d_ctx:
            d["group_reference"] = "same_group_name"
        elif (
            "グループ名が異なる" in d_ctx
            or "グループ名がそれぞれ異なる" in d_ctx
            or "異なるグループ名" in d_ctx
        ):
            d["group_reference"] = "different_group_names"

    # Set same_unit_name for cost text containing '同じユニット名'
    if "same_unit_name" not in d and "同じユニット名" in (d.get("text", "") or ""):
        d["same_unit_name"] = True

    # Propagate same_name from text context — "と同じ名前" / "同じ名前"
    if (
        "same_name" not in d
        and d_ctx
        and ("相同的名前" in d_ctx or ("同じ名前" in d_ctx and "持つ" in d_ctx))
    ):
        d["same_name"] = True
    if "same_name" not in d and "相同的名前" in (d.get("text", "") or ""):
        d["same_name"] = True





def _fix_unqualified_group_card_move(d):
    if d.get("action") != "move_cards":
        return
    if d.get("group_reference") != "different_group_names":
        return
    if d.get("source") != "discard" or d.get("destination") != "hand":
        return
    text = d.get("text") or ""
    if not re.search(r"カード\d+枚", text):
        return
    if _TYPED_COUNT_RE.search(text):
        return
    d["card_type"] = "card"
    d["all"] = False
    d["count"] = 1


def _walk_cleanup_text(d, d_text):
    # Strip leading comma from text artifacts (e.g. "、{{icon_energy.png|E}}支払ってもよい")
    if d_text and (d_text.startswith("、") or d_text.startswith("，")):
        d["text"] = d_text.lstrip("、，").strip()


_WALK_CHILD_KEYS = (
    "actions",
    "options",
    "conditions",
    "condition",
    "primary_effect",
    "alternative_effect",
    "select_action",
    "look_action",
    "opponent_action",
    "followup_action",
    "optional_action",
    "conditional_action",
)


def _walk(d, full_text, original_text, ctx_text=None):
    if not isinstance(d, dict):
        return d

    def enter(node, parent_text):
        d_ctx = node.get("text") or parent_text or full_text
        d_text = node.get("text") or ""
        # Position is read off the node's own clause, not the whole sentence:
        # an effect's `text` carries its gating condition's prefix, and that
        # prefix's 「センターエリア」 describes where the CONDITION looks, not
        # where the action may act. PL!-pb2-042-L PSYCHIC FIRE's effect states
        # no area at all, but 「自分のセンターエリアにコスト11以上の『BiBi』の
        # メンバーがいる場合」 in front of it stamped `position: center` onto the
        # wait, restricting it to centre-area members (parser defect D4).
        #
        # An anaphoric clause is the exception: 「… 경우、**そのメンバーは**、〜を
        # 得る」 is about the condition's own set, so it keeps the full context.
        own_ctx = _own_clause_text(node) or d_ctx
        if _is_anaphoric_clause(own_ctx) and _condition_clause_prefixes(
            node.get("condition")
        ):
            own_ctx = d_ctx
        ct = node.get("condition_type") or node.get("type")
        _walk_ensure_text(node, parent_text, full_text)
        _walk_propagate_activation_position(node, original_text, full_text)
        _walk_propagate_text_context_fields(node, d_ctx, parent_text)
        _walk_extract_heart_colors(node, d_text, parent_text)
        _walk_propagate_all_and_targets(node, d_ctx)
        _walk_propagate_sequential_links(node)
        _walk_set_defaults(node, d_text, ct)
        _walk_propagate_position(node, own_ctx, d_text)
        _walk_propagate_flags(node, d_ctx)
        _fix_unqualified_group_card_move(node)
        _walk_cleanup_text(node, d_text)
        if isinstance(node.get("actions"), list):
            node["actions"] = _clean_action_list(node["actions"], node, d_ctx)
        return d_ctx

    def leave(node, _parent_text):
        if node.get("action") == "sequential" and not node.get("actions"):
            node.pop("action", None)

    walk_dict_tree(
        d,
        keys=_WALK_CHILD_KEYS,
        context=ctx_text,
        enter=enter,
        leave=leave,
        child_context=lambda node, node_context, _key, _child: node_context,
    )
    return d


def _mark_under_card_gain(effect, text):
    """CLEAN-G3: '…メンバーカードが下に置かれている『X』のメンバーは、…を得る' —
    a constant gain whose subject is only members that HAVE a member card under
    them. Mark it all-targeting + requires_under_card so the engine filters."""
    if not isinstance(effect, dict):
        return
    if "メンバーカードが下に置かれている" in text and effect.get("action") == "gain_resource":
        effect["all"] = True
        effect["requires_under_card"] = True


def _fix_select_self_and_other(effect):
    """CLEAN-G19:「このメンバーと…ほかの『X』のメンバー1人を選ぶ」 — select and follow-up activation include this member."""
    if not isinstance(effect, dict):
        return
    root_text = effect.get("text", "") or ""
    has_self_and = "このメンバーと" in root_text and "を選ぶ" in root_text
    if not has_self_and:
        return
    for node in iter_dict_nodes(effect):
        if node.get("action") in ("select", "activate_ability"):
            node.pop("exclude_self", None)
            if node.get("action") == "select":
                node["count"] = 2


def _mark_live_total_score(node):
    """Mark score effects that modify the player's live total."""
    for current in iter_dict_nodes(node):
        if current.get("action") != "modify_score":
            continue
        text = current.get("text") or ""
        if ("合計スコア" in text or "ライブのスコア" in text) and current.get(
            "target"
        ) not in ("opponent", "相手"):
            current["target"] = "live_total"


def _mark_live_total_clamp(node, original_text: str = ""):
    """Stamp the printed per-effect live-total score floor on the whole tree."""
    source = original_text or node.get("text", "") or ""
    has_clamp_phrase = ("この効果では" in source and "未満にはならない" in source) or (
        "この効果では" in node.get("text", "")
        and "未満にはならない" in node.get("text", "")
    )
    if not has_clamp_phrase:
        has_clamp_phrase = any(
            isinstance(v, str)
            and "この効果では" in v
            and "未満にはならない" in v
            for v in node.values()
        )
    if not has_clamp_phrase or "0未満" not in source.replace("０", "0"):
        return

    for current in iter_dict_nodes(node):
        if current.get("action") == "sequential":
            current["effect_constraint"] = "min:0"
            current["score_floor"] = 0
        elif current.get("action") == "modify_score":
            current["effect_constraint"] = "min:0"
            current["score_floor"] = 0


def _state_energy_is_object(txt: str) -> bool:
    """True when エネルギー is the OBJECT of a state change (activate/wait),
    not merely mentioned (e.g. as an under-member count reference)."""
    return bool(
        re.search(
            r"エネルギー(?:[0-9０-９一二三四五六]+枚)?を(?:すべて?)?(?:アクティブ|ウェイト)"
            r"|エネルギーを[0-9０-９]*枚*(?:アクティブ|ウェイト)"
            r"|すべてのエネルギーを"
            r"|エネルギー[0-9０-９]*枚?か",
            txt,
        )
    )


def _fw_int(txt: str, pattern: str) -> int:
    """First integer capture of `pattern` in `txt`, full-width normalized."""
    m = re.search(pattern, txt.translate(str.maketrans("０１２３４５６７８９", "0123456789")))
    return as_int(m.group(1)) if m else 1


def _energy_state_option(state, count, text):
    """The 「エネルギーN枚を<state>にする」 half of a …か… choice."""
    return {
        "action": "change_state",
        "state_change": state,
        "card_type": "energy_card",
        "count": count,
        "target": "self",
        "text": text,
    }


def _split_mixed_state_change(node):
    """Split change_state steps whose OBJECT spans two card kinds.

    - 「…メンバーと、…エネルギーをアクティブにする」 (AND) → sequential of a
      member step and an energy step.
    - 「エネルギー1枚か『虹ヶ咲』のメンバー1人をアクティブにする」 (OR) →
      choice with one option per kind, so the PLAYER picks a side (rules:
      either/or wording never resolves both).

    The engine consumes plain change_state steps afterwards — no effect-text
    sniffing. Steps where エネルギー appears only as a count reference
    (「…の下にあるエネルギーカードの枚数…」) match no pattern and stay intact.
    """
    if not isinstance(node, dict) or node.get("action") != "change_state":
        return node
    txt = node.get("text") or ""
    sc = node.get("state_change") or "active"

    # ── AND: 「メンバーと、エネルギー…」 ──
    if "メンバーと、" in txt and _state_energy_is_object(txt):
        grp = re.search(r"『([^』]+)』のメンバー", txt)
        member_txt = txt.split("と、")[0]
        member_step = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "member_card",
            "count": 0,  # 0 = all matching (すべての)
            "target": node.get("target") or "self",
            "text": member_txt,
        }
        if grp:
            member_step["group_names"] = [grp.group(1)]
        energy_step = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "energy_card",
            "count": 0,
            "target": "self",
            "text": "自分のすべてのエネルギーをアクティブにする"
            if sc == "active"
            else f"自分のすべてのエネルギーを{sc}にする",
        }
        seq = make_sequential(
            {"text": txt},
            [member_step, energy_step],
            condition=node.get("condition", _UNSET),
        )
        return seq

    # ── OR: 「AかB」 ──
    if not ("か" in txt and _state_energy_is_object(txt)):
        return node

    def member_option(member_txt: str) -> dict:
        grp = re.search(r"『([^』]+)』", member_txt)
        opt = {
            "action": "change_state",
            "state_change": sc,
            "card_type": "member_card",
            "count": _fw_int(member_txt, r"メンバー([0-9]+)人"),
            "target": node.get("target") or "self",
            "text": member_txt,
        }
        if grp:
            opt["group_names"] = [grp.group(1)]
        return opt

    energy_n = _fw_int(txt, r"エネルギー([0-9]+)枚")
    m = re.search(r"エネルギー[0-9]+枚か(.+)", txt)
    if m:
        # energy-first ordering
        energy_text = (
            f"エネルギー{energy_n}枚をアクティブにする"
            if sc == "active"
            else f"エネルギー{energy_n}枚を{sc}にする"
        )
        options = [
            _energy_state_option(sc, energy_n, energy_text),
            member_option(m.group(1)),
        ]
    else:
        m2 = re.search(r"(.+?)か、エネルギー(?:([0-9]+)枚)?を(アクティブ|ウェイト)にする", txt)
        m2b = None
        if not m2:
            m2b = re.search(
                r"(.+?)か、エネルギーを([0-9]+)枚(アクティブ|ウェイト)", txt
            )
            if not m2b:
                return node
        if m2b:
            energy_n = as_int(m2b.group(2))
            options = [
                member_option(m2b.group(1)),
                _energy_state_option(
                    sc,
                    energy_n,
                    f"エネルギーを{energy_n}枚{m2b.group(3)}にする",
                ),
            ]
        else:
            energy_n = as_int(m2.group(2)) if m2.group(2) else 1
            options = [
                member_option(m2.group(1)),
                {
                    "action": "change_state",
                    "state_change": sc,
                    "card_type": "energy_card",
                    "count": energy_n,
                    "target": "self",
                    "text": f"エネルギー{energy_n}枚を{m2.group(3)}にする",
                },
            ]
    choice = {"action": "choice", "text": txt, "count": 1, "options": options}
    if node.get("condition"):
        choice["condition"] = node["condition"]
    return choice


def _walk_split_mixed(node):
    return transform_child_lists(node, _split_mixed_state_change)


def _mark_success_pile_difference(node):
    """Canonicalize success-pile card-count differences throughout the tree."""
    for current in iter_dict_nodes(node):
        dc = current.get("dynamic_count")
        cond = current.get("condition") or {}
        if not (isinstance(dc, dict) and dc.get("reference") == "その差"):
            continue
        # P2 fold (formerly the corpus pass `_fix_bp8_hand_shortfall_blades`):
        # 「手札がN枚より少ないかぎり、その差に等しい数」のブレード (大沢瑠璃乃).
        # The 差 is the HAND shortfall against N, not the success-pile
        # difference the blade arm below would stamp — the engine already has
        # `hand_size_below_base` (base_reference holds the threshold), so
        # pre-empt that retag here, where the reference is still 「その差」.
        cond_text = cond.get("text") or ""
        node_text = current.get("text") or ""
        hm = re.search(r"手札が(\d+)枚より少ない", cond_text) or re.search(
            r"手札が(\d+)枚より少ない", node_text
        )
        if hm and ("その差に等しい数" in cond_text or "その差に等しい数" in node_text):
            dc["reference"] = "hand_size_below_base"
            dc["base_reference"] = hm.group(1)
            dc.pop("count", None)
        elif cond.get("location") == "success_live_card_zone" or current.get(
            "resource"
        ) == "blade":
            dc["reference"] = "success_pile_count_difference"


def _split_gain_ability_heart(node):
    """「{{heart_05}}と、「【自動】…」を得る」is TWO grants (heart + ability).

    _fill_defaults stamps the outer clause's heart_colors onto the
    gain_ability node, where the engine ignores them — the heart leg
    silently vanished (PL!S-pb2-017-P＋). Split heart-bearing
    gain_ability nodes into sequential [gain_resource heart,
    gain_ability] keeping every other field on the ability leg.
    """
    for current in list(iter_dict_nodes(node)):
        if current.get("action") != "gain_ability" or not current.get("heart_colors"):
            continue
        heart_leg = {
            "action": "gain_resource",
            "resource": "heart",
            "heart_colors": current["heart_colors"],
            "count": current.get("count", len(current["heart_colors"])),
            "target": "self",
            "text": current.get("text", ""),
        }
        if current.get("duration"):
            heart_leg["duration"] = current["duration"]
        ability_leg = dict(current)
        ability_leg.pop("heart_colors", None)
        ability_leg.pop("count", None)
        text = current.get("text", "")
        current.clear()
        current.update(
            {"action": "sequential", "actions": [heart_leg, ability_leg], "text": text}
        )


def _restore_chosen_heart_gain(node):
    """「…を選ぶ。…選んだハートを1つ得る」inside a CONDITIONAL leg.

    The conditional-sequential handler keeps only the select sentence
    and drops the gain sentence (PL!S-pb2-020-N: same-unit-name gate +
    heart choice), leaving a bare select step whose answer converts
    hearts instead of gaining one. Precedent shapes (idx30 etc.) parse
    [select, gain_resource] and are untouched: only select steps with
    heart_colors and NO following heart gain get the leg restored.
    """
    for current in iter_dict_nodes(node):
        if current.get("action") != "sequential":
            continue
        actions = current.get("actions") or []
        for idx, step in enumerate(actions):
            if step.get("action") != "select" or not step.get("heart_colors"):
                continue
            # Any existing heart-gain step anywhere in this sequential
            # (not just the next one) means the leg already exists.
            if any(
                s.get("action") == "gain_resource" and s.get("resource") == "heart"
                for s in actions
            ):
                continue
            parent_text = current.get("text", "")
            m = re.search(r"(ライブ終了時まで、)?選んだハートを1つ得る", parent_text)
            if not m:
                continue
            gain = {
                "action": "gain_resource",
                "resource": "heart",
                "count": 1,
                "text": "選んだハートを1つ得る",
            }
            if m.group(1):
                gain["duration"] = "live_end"
            actions.insert(idx + 1, gain)
            break


def _restore_distinct_names_condition(node):
    """「それらのメンバーの名前がそれぞれ異なる場合」second-leg conditions.

    The anaphoric clause (referring to the same-unit trio named by the
    preceding leg) degraded to a bare ">=1 member on stage" count, so
    the followup fired even for a same-name trio or with no trio at
    all (PL!S-pb2-039-L leg 2). Rewrite it to the group_condition the
    first leg uses, plus distinct=card_name: the largest same-unit
    bucket must hold `count` DISTINCT printed names.
    """
    for current in iter_dict_nodes(node):
        if current.get("action") != "sequential":
            continue
        actions = current.get("actions") or []
        for idx, step in enumerate(actions):
            cond = step.get("condition") if isinstance(step, dict) else None
            if not isinstance(cond, dict):
                continue
            if "名前がそれぞれ異なる" not in str(cond.get("text", "")):
                continue
            trio_count = 3
            for prev in actions[:idx]:
                pc = prev.get("condition") if isinstance(prev, dict) else None
                if isinstance(pc, dict) and pc.get("same_unit_name"):
                    trio_count = pc.get("count", 3)
                    break
            groups = current.get("group_names") or step.get("group_names") or []
            cond.clear()
            cond.update(
                {
                    "type": "group_condition",
                    "text": "それらのメンバーの名前がそれぞれ異なる場合",
                    "group_names": groups,
                    "target": "self",
                    "location": "stage",
                    "card_type": "member_card",
                    "count": trio_count,
                    "operator": ">=",
                    "same_unit_name": True,
                    "distinct": "card_name",
                }
            )


def _canonicalize_dynamic_counts(node):
    """Replace raw dynamic_count references with engine-dispatchable tokens."""
    for current in iter_dict_nodes(node):
        dc = current.get("dynamic_count")
        if not isinstance(dc, dict):
            continue
        ref = str(dc.get("reference") or "")
        if (
            ("ブレード}}の合計" in ref or "ブレードの合計" in ref)
            and "ウェイト状態" in ref
            and "サイドエリア" in ref
            and "相手" not in ref
        ):
            # 「自分のステージの右サイドエリアと左サイドエリアにいる
            # ウェイト状態の『Aqours』のメンバーが持つブレードの合計」
            # (PL!S-pb2-011-P＋): blade TOTAL of own waited side members.
            # The group rides in base_reference for the engine arm.
            dc["reference"] = "own_waited_side_blade_total"
            gm = re.search(r"『([^』]+)』", ref)
            if gm:
                dc["base_reference"] = gm.group(1)
            current.pop("count", None)
        elif (
            "ウェイト状態" in ref
            and "ステージ" in ref
            and "メンバー" in ref
            and "相手" in ref
        ):
            dc["reference"] = "opponent_waited_member_count"
        elif (
            ("その差" in ref and "デッキ" in ref)
            or ref == "その差"
            or "その差に等しい枚数" in ref
        ):
            cond = current.get("condition") or {}
            if (
                ref == "その差"
                and cond.get("resource_type") == "energy"
                and cond.get("operator") in (">", ">=")
                and isinstance(cond.get("count"), int)
            ):
                # G6 (folded from the former `_fix_energy_difference_dynamic_count`
                # normalize pass, P2): 「エネルギーがN枚より多いかぎり、その差に
                # 等しい数」 — engine computes energy - N from base_reference.
                dc["reference"] = "energy_difference"
                dc["base_reference"] = str(cond["count"])
            elif "控え室" in str(cond.get("text", "")):
                dc["reference"] = "waitroom_count_below_base"
                match = re.search(r"(\d+)枚未満", str(cond.get("text", "")))
                dc["base_reference"] = match.group(1) if match else "8"
                current.pop("count", None)
        elif "これにより控え室に置いた" in ref:
            dc["reference"] = "these_waitroom_placed_count"
        elif "手札の枚数を引いた数" in ref:
            # 「10から自分の手札の枚数を引いた数に等しい枚数のカードを見る」
            # — a look count of N − hand size. N lives in base_reference so the
            # engine can dispatch it; the prose reference was unresolvable and
            # silently resolved to 0 (no cards looked at).
            match = re.search(r"(\d+)から自分の手札の枚数を引いた数", ref)
            if match:
                dc["reference"] = "hand_size_below_base"
                dc["base_reference"] = match.group(1)
                dc.pop("count", None)
        elif "ステージ" in ref and "メンバー" in ref:
            dc["reference"] = (
                "opponent_stage_member_count"
                if "相手" in ref
                else "stage_member_count"
            )


def _split_look_three_way(node):
    """「その中から1枚を手札に加え、1枚をデッキの上に置き、1枚を控え室に置く」
    needs THREE destinations from one look — look_and_select only carries one
    select destination plus a remainder, so the hand leg was silently dropped.
    Decompose into look_at + explicit selects/move over the looked-at pool."""
    if not isinstance(node, dict) or node.get("action") != "look_and_select":
        return node
    sa = node.get("select_action") or {}
    t = str(sa.get("text") or "")
    if not ("手札に加え" in t and "デッキの上に置き" in t and "控え室に置く" in t):
        return node
    look = node.get("look_action") or {
        "action": "look_at",
        "source": "deck_top",
        "count": 3,
        "target": "self",
    }

    def sel(dest, txt):
        return {
            "action": "select_cards",
            "source": "looked_at",
            "destination": dest,
            "count": 1,
            # Each leg takes exactly one card; leftovers stay in the looked-at
            # pool for the NEXT leg instead of being swept to one destination.
            "discard_remaining": False,
            "remainder_destination": "looked_at",
            "target": node.get("target") or "self",
            "text": txt,
        }

    return make_sequential(
        {"text": node.get("text")},
        [
            look,
            sel("hand", "1枚を手札に加え"),
            # Last leg: its native remainder sweep places the final card into
            # the waitroom — no separate move step needed.
            {
                "action": "select_cards",
                "source": "looked_at",
                "destination": "deck_top",
                "count": 1,
                "discard_remaining": True,
                "target": node.get("target") or "self",
                "text": "1枚をデッキの上に置き、1枚を控え室に置く",
            },
        ],
    )


def _walk_split_look(node):
    return transform_child_lists(node, _split_look_three_way)


def _stamp_mid_sentence_duration(node, root_text):
    """Stamp duration on temp actions whose own text carries the phrase mid-sentence.
    No text is mutated. Choice options inherit nothing (local phrase only)."""
    TEMP = {
        "gain_resource", "modify_score", "change_state",
        "set_blade_count", "restriction", "gain_ability",
        "modify_cost", "modify_required_hearts",
    }
    if not isinstance(node, dict):
        return
    if node.get("action") == "choice":
        for opt in node.get("options", []):
            if isinstance(opt, dict) and "duration" not in opt:
                code = detect_duration_code(opt.get("text", "") or "")
                if code:
                    opt["duration"] = code
        return
    local = None
    txt = node.get("text", "") or ""
    if txt:
        local = detect_duration_code(txt)
    if local and node.get("action") in TEMP and "duration" not in node:
        node["duration"] = local
    # A duration phrase scopes only its own sentence. On a multi-sentence node —
    # most importantly the root effect, whose text is the WHOLE ability — a
    # phrase printed in one clause must not leak onto an unrelated later clause:
    # PL!-bp5-021-L's third tier 「さらに…スコアを＋１する」 never printed
    # 「ライブ終了時まで」 (D12). It DOES still carry to a later clause that
    # repeats the very action that printed the phrase (「…についても同じことを
    # 行う」, PL!N-bp3-011), so when the phrase sits on a SIBLING clause,
    # cross-sentence propagation is limited to siblings of that same action. When
    # the phrase is only on this node's own text (a clause spanning its children,
    # e.g. a 代わりに alternative) every child still inherits it as before.
    prop = node.get("duration") or local
    phrase_actions = None
    if node.get("duration") is None and local is not None and "。" in txt:
        phrase_actions = {
            child.get("action")
            for key in ("actions", "options")
            for child in (node.get(key) or [])
            if isinstance(child, dict)
            and detect_duration_code(child.get("text", "") or "") == local
        } or None

    def _may_stamp(child):
        return phrase_actions is None or child.get("action") in phrase_actions

    for key in ("actions", "options", "conditions"):
        arr = node.get(key)
        if isinstance(arr, list):
            for child in arr:
                if isinstance(child, dict):
                    if (
                        prop
                        and child.get("action") in TEMP
                        and "duration" not in child
                        and _may_stamp(child)
                    ):
                        child["duration"] = prop
                    _stamp_mid_sentence_duration(child, root_text)
    for key in ("condition", "primary_effect", "alternative_effect",
                "followup_action", "optional_action", "conditional_action",
                "gained_effect", "select_action", "look_action"):
        ch = node.get(key)
        if isinstance(ch, dict):
            if (
                prop
                and ch.get("action") in TEMP
                and "duration" not in ch
                and _may_stamp(ch)
            ):
                ch["duration"] = prop
            _stamp_mid_sentence_duration(ch, root_text)
    if (node.get("action") in ("conditional_alternative", "conditional_on_result")
            and node.get("primary_effect")):
        pd = node["primary_effect"].get("duration")
        for key in ("alternative_effect", "followup_action"):
            alt = node.get(key)
            if pd and isinstance(alt, dict) and "duration" not in alt:
                if alt.get("action") in TEMP:
                    alt["duration"] = pd


def _infer_baton_placement_source(effect):
    if isinstance(effect, dict):
        text = effect.get("text", "") or ""
        if (
            effect.get("action") == "move_cards"
            and not effect.get("source")
            and "このカード" in text
            and "そのバトンタッチで登場した" in text
            and "下に置く" in text
        ):
            effect["source"] = "discard"
        for value in effect.values():
            _infer_baton_placement_source(value)
    elif isinstance(effect, list):
        for item in effect:
            _infer_baton_placement_source(item)
    return effect


def _fold_select_shuffle_deck_bottom(effect):
    """Fold 「…を選ぶ。それらをシャッフルし、デッキの(一番)下に置く」 into the canonical
    select → shuffled-move shape.

    The clause splitter cuts that text into `[select, shuffle]` and
    `[move(hand→deck_bottom), …]`, and two things are wrong with the pair: the
    standalone shuffle node's own fragment has no zone word, so the shuffle rule
    defaults it to the ENERGY deck; and the move leg's source is the hand instead
    of the selected cards. The established encoding for this mechanic is ONE move
    of the selected cards carrying `shuffle: true` (the builder for
    「シャッフルし…デッキの下に置いてもよい」 emits exactly that), so fold the pair
    into it. PL!S-cl1-013-CL is the first non-optional printing of the mechanic.
    """
    def fold_node(node):
        acts = node.get("actions")
        if node.get("action") != "sequential" or not isinstance(acts, list):
            return
        for i, leg in enumerate(acts):
            if not isinstance(leg, dict):
                continue
            inner = leg.get("actions")
            if (
                leg.get("action") != "sequential"
                or not isinstance(inner, list)
                or len(inner) != 2
                or not isinstance(inner[0], dict)
                or inner[0].get("action") != "select"
                or not isinstance(inner[1], dict)
                or inner[1].get("action") != "shuffle"
            ):
                continue
            for j in range(i + 1, len(acts)):
                nxt = acts[j]
                if not isinstance(nxt, dict):
                    continue
                move = None
                holder = None
                if nxt.get("action") == "move_cards":
                    move = nxt
                elif nxt.get("action") == "sequential" and isinstance(
                    nxt.get("actions"), list
                ):
                    for k, child in enumerate(nxt["actions"]):
                        if isinstance(child, dict) and child.get("action") == "move_cards":
                            move, holder = child, (nxt, k)
                            break
                if move is None or move.get("destination") not in (
                    "deck_bottom",
                    "deck_top",
                ):
                    continue
                # Only fold a move that is about the SELECTED cards: an explicit
                # hand source with nothing else qualifying it, or no source at all.
                if move.get("source") not in (None, "hand"):
                    continue
                move["source"] = "selected_cards"
                move["all"] = True
                move["shuffle"] = True
                move.pop("count", None)
                if holder is not None:
                    holder[0]["actions"].pop(holder[1])
                    # Removing the move can leave a child-less sequential behind;
                    # unwrap it rather than emitting a no-op dispatch node.
                    if not holder[0]["actions"]:
                        acts.pop(j)
                leg["actions"] = [inner[0], move]
                return
    for node in list(iter_dict_nodes(effect)):
        fold_node(node)
    return effect


def _fold_discard_shuffle_deck_bottom(effect):
    """Fold 「控え室にあるすべての(条件)をシャッフルし、デッキの下に置く」 into ONE
    move_cards (source=discard, destination=deck_bottom, shuffle=true).

    The clause splitter cuts the text into `[shuffle(discard→?), move(→deck_bottom)]`;
    the shuffle leg's missing zone word defaults its target to the ENERGY deck and
    the move leg's source defaults to the hand — both wrong. The canonical shape
    (used by the optional builder) is a single move carrying `shuffle: true`.
    PL!N-bp8-E05-PE is the first printing without a 選び step, so the
    select-based fold above never matches."""
    def fold_node(node):
        acts = node.get("actions")
        if node.get("action") != "sequential" or not isinstance(acts, list):
            return
        for i, leg in enumerate(acts):
            if (
                not isinstance(leg, dict)
                or leg.get("action") != "shuffle"
                or not leg.get("source")
            ):
                continue
            for j in range(i + 1, len(acts)):
                nxt = acts[j]
                if not isinstance(nxt, dict) or nxt.get("action") != "move_cards":
                    continue
                if nxt.get("destination") not in ("deck_bottom", "deck_top"):
                    continue
                if nxt.get("source") not in (None, "hand"):
                    continue
                move = {
                    "action": "move_cards",
                    "source": leg["source"],
                    "destination": nxt["destination"],
                    "shuffle": True,
                    "text": leg.get("text") or nxt.get("text"),
                }
                for key in (
                    "all",
                    "count",
                    "card_type",
                    "cost_limit",
                    "cost_limit_operator",
                    "group_names",
                    "optional",
                ):
                    if key in leg:
                        move[key] = leg[key]
                    elif key in nxt:
                        move[key] = nxt[key]
                # 「すべて」 makes the count meaningless; the shuffle leg's
                # energy-deck target was a zone-word default, not data.
                if move.get("all"):
                    move.pop("count", None)
                if move.get("target") == "energy_deck":
                    move.pop("target", None)
                acts[i] = move
                acts.pop(j)
                if not acts:
                    node.clear()
                    node.update(move)
                return

    for node in list(iter_dict_nodes(effect)):
        fold_node(node)
    return effect


def _split_parallel_picks(effect):
    """「A1枚までと B1枚までと C1枚までを選び」 — one select PER pick.

    The select builder runs once on the merged clause and keeps only the FIRST
    property phrase it finds, so PL!S-cl1-010-CL's three distinct picks
    (score icon / ALL blade / [無2]) arrived as ONE select carrying only
    `has_score_icon`. The other two filters were dropped, and the merged node also
    inherited the trailing clause's `position: "center"`, which scoped the 控え室
    scan to the centre area and made the ability do nothing at all.

    Each 「〜1枚まで」 clause becomes its own select with its own property; the
    following move (`source: selected_cards`) then moves the union, which is what
    「それらを…置く」 means.
    """
    def property_for(clause):
        return _match_card_property(clause)

    def split_node(node):
        if node.get("action") != "select":
            return
        text = node.get("text") or ""
        if text.count("枚まで") < 2 or "と" not in text:
            return
        parts = [
            p.strip()
            for p in re.split(r"1枚までと、?\s*", text)
            if p.strip()
        ]
        if len(parts) < 2:
            return
        # The split consumed 「1枚まで」 from every clause but the last; put it back
        # so each leg's text still reads 「…1枚まで」.
        parts = [
            p if i == len(parts) - 1 else f"{p}1枚まで"
            for i, p in enumerate(parts)
        ]
        groups = node.get("group_names")
        if groups:
            # The merge accumulated one copy per clause; the filter is the same
            # group, so keep a single entry.
            seen = []
            for g in groups:
                if g not in seen:
                    seen.append(g)
            groups = seen
        legs = []
        for part in parts:
            prop, negated = property_for(part)
            leg = {
                "text": part,
                "action": "select",
                "source": node.get("source", "discard"),
                "count": 1,
                "card_type": node.get("card_type", "live_card"),
                "target": node.get("target", "self"),
                "max": True,
            }
            if groups:
                leg["group_names"] = list(groups)
            if prop:
                leg["card_property"] = prop
                if negated:
                    leg["negation"] = True
            legs.append(leg)
        node.clear()
        node["text"] = text
        node["action"] = "sequential"
        node["actions"] = legs

    for node in list(iter_dict_nodes(effect)):
        split_node(node)
    return effect


def _type_position_target_member_gains(effect):
    """A gain targeting 「…エリアにいる…のメンバー」 must say `card_type: member_card`.

    PL!S-cl1-010-CL's trailing clause is 「自分のセンターエリアにいる『Aqours』の
    メンバーは、…ブレードを得る」. The gain node carried `position: "center"` and the
    group filter but NO card_type, so the engine's blade-target resolution built an
    empty candidate list and fell back to granting the activating card — the centre
    member never received the blades.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "gain_resource":
            continue
        if node.get("card_type"):
            continue
        if not node.get("position"):
            continue
        # The wording must be a GRANT target (「…エリアにいる…メンバーは」), not a
        # trigger-context phrase that leaked from the condition. PL!SP-pb2-022's
        # 「…エリアに移動したとき…を得る」 says "when a member MOVED to the area" —
        # the recipient is the ability card itself, and stamping member_card onto
        # the grant re-targeted it to the moved members.
        if "エリアにいる" not in (node.get("text") or ""):
            continue
        if "メンバー" not in (node.get("text") or ""):
            continue
        node["card_type"] = "member_card"
    return effect


_MEMBER_COUNT_GRANT_RE = re.compile(r"ステージ[^、。]*メンバー(\d+)人は")


def _type_member_count_gain_target(effect):
    """「自分のステージのメンバーN人は、…を得る」 — N stage members receive it.

    `_fill_gain_resource` derives `target_count` from 「N人」, but for a per-unit
    gain the text it is handed is only the tail AFTER 「につき」 (「ブレードを
    得る」), so the count never arrived and the node kept no target at all.

    The engine resolves resource recipients from `card_type` / `group_names` /
    `target_count` / `position`. With all four absent (PL!HS-sd1-020-SD) the
    candidate list is empty and the empty-list fallback hands the resource to
    `activating_card_id` — for a ライブ ability, the LIVE CARD. With only the
    group present (PL!S-cl1-013-CL) the missing `target_count` lets `use_raw`
    take the preceding 控え室 selection as the recipient set, so the hearts land
    on cards in the wrong zone and nobody gains anything.

    Deliberately excluded: 「このメンバーと…ほかの…メンバー1人は…」
    (PL!SP-sd2-020-SD2). There the 「1人」 counts only the OTHERS while the
    activating card is a recipient too, so `target_count: 1` would drop it.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "gain_resource":
            continue
        if node.get("target_count") is not None:
            continue
        text = node.get("text") or ""
        if "このメンバー" in text:
            continue
        m = _MEMBER_COUNT_GRANT_RE.search(text)
        if not m:
            continue
        node["target_count"] = as_int(m.group(1))
        node.setdefault("card_type", "member_card")
    return effect


def _mark_same_name_success_zone_selects(effect):
    """「成功ライブカード置き場にある…の各ライブカードにつき、…そのカードと同じカード名を
    持つ…を1枚まで選び」 — flag the select so the engine can resolve the DYNAMIC names.

    The name filter cannot be written statically (`name_fragments` would have to know
    which lives sit in the success zone at resolution time), so the node carries a flag
    instead and the engine derives the names from the success zone. PL!S-cl1-012-CL is
    the only printing.
    """
    for node in list(iter_dict_nodes(effect)):
        if node.get("action") != "select":
            continue
        if "同じカード名" not in (node.get("text") or ""):
            continue
        if node.get("location") != "success_live_zone":
            continue
        node["same_name_from_success_zone"] = True
    return effect


def _fold_reveal_remainder_sweep(effect):
    """Q300 — 「公開した残りのカードを控え室に置く」 after a revealed-card pick.

    The generic builder emits a trailing `move_cards {source: revealed_cards,
    destination: discard, count: 0, all: true}` leg. By the time that leg
    resolves, the select has already consumed the reveal buffer, so it sweeps
    nothing and the four unselected cards stay on top of the deck. The wire
    already has `discard_remaining` on the select for exactly this clause; use
    it and drop the dead trailing leg instead of inventing a new action.
    """
    for node in iter_dict_nodes(effect):
        if node.get("action") != "sequential":
            continue
        acts = node.get("actions")
        if not isinstance(acts, list) or len(acts) < 2:
            continue
        tail = acts[-1]
        if not (
            isinstance(tail, dict)
            and tail.get("action") == "move_cards"
            and tail.get("source") == "revealed_cards"
            and tail.get("destination") == "discard"
            and tail.get("all") is True
            and tail.get("count") == 0
        ):
            continue
        # The pick can sit inside a conditional_on_result followup, so search
        # the whole subtree, not only adjacent siblings.
        def find_pick(n):
            if isinstance(n, dict):
                if (
                    n.get("action") == "select_cards"
                    and n.get("source") == "revealed_cards"
                    and "残りのカードを控え室に置く" in (n.get("text") or "")
                ):
                    return n
                for v in n.values():
                    found = find_pick(v)
                    if found is not None:
                        return found
            elif isinstance(n, list):
                for v in n:
                    found = find_pick(v)
                    if found is not None:
                        return found
            return None
        pick = find_pick(acts[:-1])
        if pick is not None:
            pick["discard_remaining"] = True
            acts.pop()
            return


def _normalize_parsed_effect(effect, original_text=None):
    # P2 — ORDER IS LOAD-BEARING. The steps below run in this sequence and
    # later steps consume earlier steps' output (typing before enrichment,
    # splits before folds, restores after splits, baton-touch attach last
    # among the text-keyed steps). Reordering silently undoes an earlier
    # pass; there is no structural guard. When adding a step, insert it at
    # its phase below and update this list in the same change:
    #   1. walk/collapse, leaked-group strip, replacement/count typing
    #   2. gain enrichment + gain-target unleak, live-total marking
    #   3. gain-heart split + chosen-heart/distinct-name restores
    #   4. dynamic-count canonicalize, walk-splits, shuffle folds
    #   5. parallel-pick split, position/member-count typing
    #   6. character enrichment, same-name/activated marking, resource clean
    #   7. mid-sentence duration stamp, under-card gain mark
    #   8. baton-touch-from-group condition attach (text-keyed, late)
    #   9. placement-source inference, implicit cost pick, sono-member bind,
    #      property-negation split, sequential-leg dedupe
    if not effect or not isinstance(effect, dict):
        return effect
    _full_text = effect.get("text") or original_text or ""
    effect = _walk(effect, _full_text, original_text, original_text)
    effect = _collapse_position_changes(effect)
    # Strip leaked group from draw that doesn't contain the group in its own text.
    # Exception: per_unit_type="discard" draws (「バトンタッチによって控え室に置かれた
    # 『X』のメンバーカード1枚につき、カードを1枚引く」, Q-pb2-000). Their text is
    # stored as the tail AFTER「につき」, so the group can never appear in it —
    # yet the group legitimately defines WHICH discarded cards count.
    def _strip_leaked_draw_g(node):
        for current in iter_dict_nodes(node):
            if (
                current.get("action") == "draw_card"
                and current.get("group_names")
                and current.get("per_unit_type") != "discard"
            ):
                txt = current.get("text") or ""
                if not any(g in txt for g in current["group_names"]):
                    current.pop("group_names", None)
    # P2: the step sequence as DATA. Order is load-bearing (see the phase
    # list at the function head); modes: "inplace" mutates in place,
    # "walk" returns the new tree, "src1"/"src2" take the source-text
    # snapshot captured at the marked points (the original code recomputed
    # `src` exactly twice — before the duration/under-card stamps, and
    # again before the baton-touch attach — and the snapshots are kept).
    _src1 = original_text or effect.get("text", "") or ""
    _steps = [
        ("strip_leaked_draw_g", _strip_leaked_draw_g, "inplace"),
        ("type_replacement_appearance", _type_replacement_appearance, "inplace"),
        ("type_count_as_multiple", _type_count_as_multiple, "inplace"),
        ("enrich_gain_abilities", _enrich_gain_abilities, "inplace"),
        ("unleak_gain_ability_target", _unleak_gain_ability_target, "inplace"),
        ("propagate_elided_condition_location", _propagate_elided_condition_location, "inplace"),
        ("mark_live_total_score", _mark_live_total_score, "inplace"),
        ("mark_live_total_clamp", _mark_live_total_clamp, "src1"),
        ("mark_success_pile_difference", _mark_success_pile_difference, "inplace"),
        ("split_gain_ability_heart", _split_gain_ability_heart, "inplace"),
        ("restore_chosen_heart_gain", _restore_chosen_heart_gain, "inplace"),
        ("restore_distinct_names_condition", _restore_distinct_names_condition, "inplace"),
        ("canonicalize_dynamic_counts", _canonicalize_dynamic_counts, "inplace"),
        ("walk_split_mixed", _walk_split_mixed, "walk"),
        ("walk_split_look", _walk_split_look, "walk"),
        ("fold_select_shuffle_deck_bottom", _fold_select_shuffle_deck_bottom, "walk"),
        ("fold_discard_shuffle_deck_bottom", _fold_discard_shuffle_deck_bottom, "walk"),
        ("split_parallel_picks", _split_parallel_picks, "walk"),
        ("type_position_target_member_gains", _type_position_target_member_gains, "walk"),
        ("type_member_count_gain_target", _type_member_count_gain_target, "walk"),
        ("mark_same_name_success_zone_selects", _mark_same_name_success_zone_selects, "walk"),
        ("enrich_characters", _enrich_characters, "inplace"),
        ("mark_activated_this_turn_nodes", _mark_activated_this_turn_nodes, "inplace"),
        ("clean_gain_resource", _clean_gain_resource, "inplace"),
        ("fix_select_self_and_other", _fix_select_self_and_other, "inplace"),
        ("stamp_mid_sentence_duration", _stamp_mid_sentence_duration, "src1"),
        ("mark_under_card_gain", _mark_under_card_gain, "src1"),
        ("attach_baton_touch_from_group_condition", _attach_baton_touch_from_group_condition, "src2"),
        ("infer_baton_placement_source", _infer_baton_placement_source, "inplace"),
        ("insert_implicit_single_member_cost_pick", _insert_implicit_single_member_cost_pick, "inplace"),
        ("bind_sono_member_condition", _bind_sono_member_condition, "inplace"),
        ("split_property_negation", _split_property_negation, "inplace"),
        ("dedupe_sequential_leg_conditions_tree", _dedupe_sequential_leg_conditions_tree, "inplace"),
    ]
    for _step_name, _step_fn, _step_mode in _steps:
        if _step_mode == "walk":
            effect = _step_fn(effect)
        elif _step_mode == "src1":
            _step_fn(effect, _src1)
        elif _step_mode == "src2":
            _src2 = original_text or effect.get("text", "") or ""
            # baton-touch attach (late, text-keyed): "attach as gating
            # condition, strip leaked trigger/group off action steps".
            if "からバトンタッチして登場した場合" in _src2:
                _step_fn(effect, _src2)
        else:
            _step_fn(effect)
    return effect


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
        weight = re.search(r"(\d+)\s*枚として扱う", text)
        node["action"] = "count_as_multiple"
        node["count_as"] = as_int(weight.group(1)) if weight else 2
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


def _propagate_context(node, ctx=None, *, t="", eff_root=None):
    def enter(current, parent_ctx):
        context = {} if parent_ctx is None else parent_ctx
        action = current.get("action")
        child_ctx = dict(context)
        for field in (
            "location",
            "target",
            "card_type",
            "duration",
            "timing_condition",
            "all",
        ):
            if field in current:
                child_ctx[field] = current[field]

        if current.get("type") == "compound" and "conditions" in current:
            _propagate_compound_locations(
                current["conditions"], child_ctx.get("location")
            )
            walk_dict_tree(
                current["conditions"],
                keys=_PROPAGATE_CHILD_KEYS,
                list_keys=("actions", "options"),
                context=child_ctx,
                enter=enter,
                leave=leave,
                child_context=lambda _node, node_ctx, _key, _child: node_ctx,
                after_child=lambda _node, _ctx, _key, _child: None,
            )

        if action == "sequential" and not child_ctx.get("duration") and t:
            if "ライブ終了時まで" in t:
                for act in current.get("actions", []):
                    if isinstance(act, dict) and act.get("action") in (
                        "gain_resource",
                        "change_state",
                        "move_cards",
                    ):
                        if act.get("duration") is None and "得る" in (
                            act.get("text", "") or ""
                        ):
                            act["duration"] = "live_end"
        return child_ctx

    def after_child(current, context, key, child):
        if key not in ("actions", "options"):
            if "location" in child and "location" not in current and "location" not in context:
                context["location"] = child["location"]
            if "location" not in child and "location" in context:
                child["location"] = context["location"]
        if (
            current.get("action") == "conditional_on_result"
            and key == "primary_effect"
            and eff_root
        ):
            outer_cond = eff_root.get("condition", {})
            if isinstance(outer_cond, dict) and outer_cond.get("card_type"):
                nested_cond = child.get("condition", {})
                if isinstance(nested_cond, dict) and not nested_cond.get("card_type"):
                    nested_cond["card_type"] = outer_cond["card_type"]

    def leave(current, _context):
        _infer_baton_touch(current, current.get("text", "") or "")

        nested = current.get("condition")
        if current.get("type") == "card_count_condition" and current is not nested:
            text = current.get("text", "")
            if "ブレードハートを持たない" in text or "ブレードハートがない" in text:
                if not current.get("card_property"):
                    current["card_property"] = "has_blade_heart"
            if HAS_SCORE_ICON in text and not current.get("card_property"):
                current["card_property"] = "has_score_icon"
            _infer_heart_source(current, text)
            _infer_baton_touch(current, text)

        if current.get("type") == "compound" and "conditions" in current:
            _propagate_compound_locations(
                current["conditions"], _context.get("location")
            )
            for sub in current["conditions"]:
                if isinstance(sub, dict) and isinstance(sub.get("parenthetical"), list):
                    sub.pop("parenthetical", None)

        nested = current.get("condition")
        if (
            current.get("type") == "temporal_condition"
            and isinstance(nested, dict)
            and not nested.get("location")
            and "location" in _context
        ):
            nested["location"] = _context["location"]

        nested = current.get("condition")
        if isinstance(nested, dict) and nested.get("type") == "movement_condition":
            if nested.get("ability_filter") and not nested.get("card_type"):
                nested["card_type"] = "member_card"

        nested = current.get("condition")
        if (
            isinstance(nested, dict)
            and nested.get("type") == "temporal_condition"
            and nested.get("aggregate") == "total"
            and "必要ハート" in (nested.get("text", "") or "")
            and "成功" not in (nested.get("text", "") or "")
            and not nested.get("location")
        ):
            colors = nested.get("heart_colors") or []
            if len(colors) >= 6 or "{{icon_all.png" in (nested.get("text", "") or ""):
                nested["location"] = "live_card_zone"

        if (
            isinstance(eff_root, dict)
            and eff_root.get("action") == "gain_resource"
            and not eff_root.get("target")
            and eff_root.get("resource") == "heart"
        ):
            root_condition = eff_root.get("condition")
            if isinstance(root_condition, dict) and root_condition.get("target"):
                target = root_condition["target"]
                eff_root["target"] = "self" if target == "both" else target

    walk_dict_tree(
        node,
        keys=_PROPAGATE_CHILD_KEYS,
        list_keys=("actions", "options"),
        context={} if ctx is None else ctx,
        enter=enter,
        leave=leave,
        child_context=lambda current, child_ctx, _key, _child: child_ctx,
        after_child=after_child,
    )


def _apply_recursive_fixes(d):
    for current in iter_dict_nodes(d):
        if current.get("type") == "compound" and current.get("conditions"):
            # Whole-tree pass, so it stays narrowed to temporal sub-conditions;
            # the context walk in _propagate_context reaches the rest.
            _propagate_compound_locations(
                current["conditions"], only_type="temporal_condition"
            )

        if current.get("type") == "appearance_condition" and "控え室から" in current.get(
            "text", ""
        ):
            if "appearance_source" not in current:
                current["appearance_source"] = "discard"

        if current.get("type") == "appearance_condition" and "手札以外から" in current.get(
            "text", ""
        ):
            if "appearance_source" not in current:
                current["appearance_source"] = "non_hand"

        if current.get("action") == "move_cards":
            t = current.get("text", "")
            if "これにより控え室に置いた" in t and "より" in t and "コストの低い" in t:
                if "cost_reference" not in current:
                    current["cost_reference"] = "previous_moved_card"
                    current["cost_limit_operator"] = "<"

        if (
            current.get("action") == "modify_score"
            and current.get("per_unit_type") == "member"
            and current.get("heart_colors")
        ):
            t = current.get("text", "")
            if "色につき" in t:
                current["per_unit_type"] = "heart_colors"


# The action each kind of chain step is recognised by. A step that opens one
# of these chains hands its cards to the move that follows: a selection hands
# over the selected cards, a look_at the looked-at ones, a baton touch the
# cards that arrived.
_CHAIN_KIND_BY_ACTION = {
    "select_cards": "select",
    "look_and_select": "select",
    "select": "select",
    "look_at": "look_at",
    "play_baton_touch": "baton_touch",
}

# 「それらを好きな順番でデッキの上に置く」 — a look-at chain that moves ALL of
# them, in any order, rather than a stated number.
_ALL_LOOKED_CARDS_ON_DECK_RE = re.compile(
    r"それら(?:のカード)?を好きな順番でデッキの上に置く[。]?"
)


def _infer_missing_action(sub):
    """Name the action of a chain step that only describes a shape."""
    if sub.get("source") and sub.get("destination"):
        sub["action"] = "move_cards"
    elif sub.get("actions"):
        sub["action"] = "sequential"


def _adopt_looked_at_source(sub):
    """A move straight after a look_at moves the cards that were looked at."""
    if sub.get("source") != "looked_at":
        sub["source"] = "looked_at"
    if _ALL_LOOKED_CARDS_ON_DECK_RE.fullmatch(sub.get("text", "").strip()):
        sub["all"] = True
        sub.pop("count", None)
    if sub.get("destination") == "discard" and sub.get("discard_remaining") is not False:
        sub["discard_remaining"] = False


def _adopt_selected_source(sub):
    """A move straight after a selection moves the selected cards."""
    if sub.get("source") != "selected_cards":
        sub["source"] = "selected_cards"
    if sub.get("count") is not None and "count" not in sub.get("text", ""):
        sub.pop("count", None)


def _adopt_baton_touch_source(sub, eff):
    """A move straight after a baton touch moves the cards that arrived."""
    if sub.get("source") != "those_cards":
        sub["source"] = "those_cards"
    if not sub.get("group_names") and eff.get("group_names"):
        sub["group_names"] = eff["group_names"]


def _fix_sequential_chain(eff):
    """Propagate card_type, infer missing actions, chain select/look_at → move_cards sources."""
    if eff.get("action") != "sequential":
        return
    parent_card_type = eff.get("card_type")
    # Which kind of chain step ran last. A move_cards clears the flag it
    # consumed and leaves the others alone: a select followed by a look_at
    # leaves the select flag set, so a later heart gain can still see it.
    chain = {"select": False, "look_at": False, "baton_touch": False}
    prev_source = None
    for sub in eff.get("actions", []):
        if not isinstance(sub, dict):
            for kind in chain:
                chain[kind] = False
            continue
        if not sub.get("card_type") and parent_card_type:
            sub["card_type"] = parent_card_type
        if not sub.get("action"):
            _infer_missing_action(sub)
        action = sub.get("action")
        opener = _CHAIN_KIND_BY_ACTION.get(action)
        if opener is not None:
            for kind in chain:
                chain[kind] = kind == opener
        elif action == "move_cards" and chain["look_at"]:
            _adopt_looked_at_source(sub)
            chain["look_at"] = False
        elif action == "move_cards" and chain["select"]:
            _adopt_selected_source(sub)
            chain["select"] = False
        elif action == "move_cards" and chain["baton_touch"]:
            _adopt_baton_touch_source(sub, eff)
            chain["baton_touch"] = False
        elif (
            action == "gain_resource"
            and sub.get("resource") == "heart"
            and chain["select"]
        ):
            sub_text = sub.get("text", "")
            if "選んだカードが持つ色" in sub_text or "これにより選んだカード" in sub_text:
                sub["heart_colors_from_selected_card"] = True
            chain["select"] = False
        else:
            for kind in chain:
                chain[kind] = False
        # Track source for empty_area propagation (e.g. "メンバーのいないエリアに登場")
        if sub.get("source"):
            prev_source = sub["source"]
        elif (
            action == "move_cards"
            and sub.get("destination") == "empty_area"
            and prev_source
        ):
            sub["source"] = prev_source


def _fix_both_characters_condition(eff):
    """「2人ともいる場合」 — the NAMED members, not N strangers off the zone.

    The generic 「N人…場合」 rule emits a bare `count >= N` over the location, so
    西木野真姫 (PL!-PR-022-PR) reactivated off three unnamed stage members. The
    names are the ones the preceding clause just named (「「星空 凛」か「小泉花陽」
    がいる場合」); rebuild the gate as an AND over one existence check per name —
    exactly the two the text says are *both* there.
    """
    if eff.get("action") != "sequential":
        return
    named = None
    for sub in eff.get("actions", []):
        if not isinstance(sub, dict):
            continue
        cond = sub.get("condition")
        if not isinstance(cond, dict):
            continue
        chars = cond.get("characters")
        if chars:
            named = list(chars)
            continue
        text = (cond.get("text") or "").strip()
        m = re.fullmatch(r"(\d+)人とも(?:いる|ある)?場合", text)
        if not m or not named:
            continue
        want = int(m.group(1))
        if len(named) < want:
            continue
        cond.clear()
        cond.update(
            {
                "type": "compound",
                "operator": "and",
                "text": text,
                "target": "self",
                "location": "stage",
                "card_type": "member_card",
                "conditions": [
                    {
                        "type": "location_condition",
                        "text": f"自分のステージに「{name}」がいる場合",
                        "characters": [name],
                        "target": "self",
                        "location": "stage",
                        "card_type": "member_card",
                    }
                    for name in named[:want]
                ],
            }
        )


def _fix_condition_enrichment(eff, t):
    """FIX 8/8e/8f: condition card_property, temporal aggregate, need_heart_total."""
    cond = eff.get("condition")
    if isinstance(cond, dict):
        ct = cond.get("text", "") or t
        if cond.get("type") == "card_count_condition":
            if "ブレードハート" in ct:
                cond["card_property"] = "has_blade_heart"
                if "持たない" in ct or "ない" in ct:
                    cond["negation"] = True
            if HAS_SCORE_ICON in ct and not cond.get(
                "card_property"
            ):
                cond["card_property"] = "has_score_icon"
            _infer_heart_source(cond, ct)
            _infer_baton_touch(cond, ct)
        if cond.get("type") == "temporal_condition":
            changed = False
            has_req_heart = "必要ハート" in ct
            has_aggregate_keyword = "含まれ" in ct or "のうち" in ct
            has_total_or_each = "合計" in ct or "それぞれ" in ct
            if has_req_heart and has_aggregate_keyword and has_total_or_each:
                cond["aggregate"] = "total"
                changed = True
            if not cond.get("heart_colors"):
                found = _heart_ids(cond.get("text", "") or ct)
                if found:
                    cond["heart_colors"] = found
                    changed = True
            ct2 = cond.get("text", "") or ct
            if not cond.get("count"):
                cm = re.search(r"(\d+)以上", ct2)
                if cm:
                    cond["count"] = as_int(cm.group(1))
                    changed = True
    if HAS_SCORE_ICON in t:
        # The スコア icon filters any effect that picks or counts cards: a move, a
        # selection, or a per-unit 「〜につき」 count. A per-unit count is the case
        # that reads as a bare location filter without this, and then every card in
        # the zone is counted instead of only the ones carrying the icon.
        counts_cards = eff.get("action") in ("move_cards", "select") or bool(
            eff.get("per_unit")
        )
        if counts_cards and not eff.get("card_property"):
            eff["card_property"] = "has_score_icon"
        cond = eff.get("condition")
        # Only a LEAF condition can take the icon from the sentence as a whole. On a
        # compound the icon belongs to one leg — PL!SP-pb2-004-PP 平安名すみれ stamps
        # `has_score_icon` onto an `or_condition` whose other leg is 「元々のスコアより高い
        # スコアのライブカードがある」 and has no icon at all, and PL!SP-bp5-023-L
        # Shooting Voice!! does the same to an `and` whose first leg is a bare count. Read
        # on the parent it asserts the icon for every leg, which is the opposite of the
        # printed 「AかB」 / 「AかつB」 split. Those three cards are the regression guard.
        if (
            isinstance(cond, dict)
            and not cond.get("card_property")
            and not (
                isinstance(cond.get("conditions"), list) and len(cond["conditions"]) >= 2
            )
        ):
            cond["card_property"] = "has_score_icon"
    if (
        eff.get("per_unit")
        and not eff.get("need_heart_total")
        and not eff.get("dynamic_count")
    ):
        nh = re.search(r"ハートを(\d+)つ以上持つ", t)
        if nh:
            eff["need_heart_total"] = as_int(nh.group(1))
            eff["need_heart_operator"] = ">="
    # P2 fold: formerly the separate finalization pass
    # `_propagate_late_alternative_card_property`. It must run AFTER the
    # enrichment above because `card_property` is only attached here, so a
    # 「代わりに」 alternative can only borrow its main condition's property
    # afterwards (PL!-pb1-004-P 園田海未). Only `card_property` is propagated:
    # it is the one inherited key derived late; re-running the full
    # `_ALT_INHERITED_KEYS` pass would also fill keys deliberately left out
    # when the alternative node was built.
    for node in iter_dict_nodes(eff):
        alt = node.get("alternative_condition")
        main = node.get("condition")
        if not isinstance(alt, dict) or not isinstance(main, dict):
            continue
        prop = main.get("card_property")
        if prop and not alt.get("card_property"):
            alt["card_property"] = prop
    # P2 fold: formerly the corpus pass `_fix_leaked_condition_heart_colors`.
    # Strip heart_colors that leaked from the effect onto a pure-count
    # condition: heart_colors on a condition means "only count cards with
    # this heart color", so if the condition text carries no {{heart_ icon
    # (and no blade-heart icon — a deliberate blade-sourced count filter,
    # e.g. PL!-bp8-022-L / Snow halation ab#1) it is effect metadata, not a
    # count filter. Runs last here so the enrichment above (which may set
    # heart_colors from icons in the text) is already applied.
    cond = eff.get("condition")
    if isinstance(cond, dict) and cond.get("heart_colors"):
        ct = cond.get("text") or ""
        if "{{heart_" not in ct and not re.search(r"\{\{blade_heart0\d\.png\|", ct):
            del cond["heart_colors"]
    # P2 fold: formerly the corpus pass `_fix_collective_heart_color_presence`.
    # 「heart02、heart04、heart05を持つ …カードがそれぞれある場合」 is collective:
    # existence clauses over the named set (one revealed member may carry all
    # three, or three different members one each), marked with
    # `all_heart_colors_present` — NOT `require_all_heart_colors`, which is a
    # per-card filter used by select legs.
    cond = eff.get("condition")
    if isinstance(cond, dict) and cond.get("type") == "location_condition":
        colors = cond.get("heart_colors") or []
        if len(colors) >= 2:
            ct = cond.get("text") or t or ""
            if "それぞれある場合" in ct or "それぞれある" in ct:
                cond["all_heart_colors_present"] = True


def _prefix_condition_reparse(ability, eff, cond):
    """Re-parse condition texts to pick up newer parser fields (cost_limit
    etc.), merging missing fields without overwriting existing values."""
    if not (isinstance(cond, dict) and cond.get("text")):
        return
    cond_text = cond["text"]
    reparse = parse_condition(cond_text)
    if reparse:
        # Merge missing fields — never overwrite existing values.
        for key in ("cost_limit", "cost_limit_operator"):
            if key in reparse and key not in cond:
                cond[key] = reparse[key]
        # Merge movement and direction fields.
        if "movement" in reparse and reparse["movement"] != cond.get("movement"):
            cond["movement"] = reparse["movement"]
        if "area_direction" in reparse and "area_direction" not in cond:
            cond["area_direction"] = reparse["area_direction"]
    # Fix missing yell_trigger for "エールにより公開された" cards.
    # Only applies to auto abilities (自動) — not ライブ成功時 etc.
    # Skip when the condition checks for a specific card_type with negation
    # (e.g. "no live card among revealed") — yell_trigger would short-circuit
    # to "did a yell happen?" instead of checking the actual revealed cards.
    if ability.get("triggers") == "自動":
        has_yell_text = (
            "エールしたとき" in cond_text or "エールにより公開された" in cond_text
        )
        has_specific_type_check = cond.get("card_type") and cond.get("negation")
        if (
            cond.get("yell_trigger") is None
            and has_yell_text
            and not has_specific_type_check
        ):
            cond["yell_trigger"] = True


# Ordered action inference for effects with no action: first field-set
# present wins. Same order as the legacy if-chain.
_ACTION_INFERENCE_RULES = (
    (("source", "destination"), "move_cards"),
    (("actions",), "sequential"),
    (("opponent_action",), "opponent_action"),
)


def _infer_effect_action(eff):
    if not eff.get("action"):
        for fields, action in _ACTION_INFERENCE_RULES:
            if all(f in eff for f in fields):
                eff["action"] = action
                return


def _fix_both_target_to_self(condition):
    # A `both` comparison target with a named comparison_target is read by the
    # engine as the SELF side; `both` unscoped would count opponent cards too.
    if (
        isinstance(condition, dict)
        and condition.get("target") == "both"
        and condition.get("comparison_target")
    ):
        condition["target"] = "self"


def _stamp_allow_occupied_stage(eff):
    """Q76 rule: a stage-bound move may place on occupied areas.

    P2 fold of the former corpus passes `_fix_self_revival_allow_occupied_
    stage` + `_fix_occupied_stage_by_text`. Both were root-effect stamps:
    (a) discard→stage self-revival (`self_target`), and (b) the printed
    text form 「既にメンバーがいるエリア」 (incl. parenthetical). Root-only,
    exactly as the corpus passes scoped it.
    """
    if eff.get("action") != "move_cards" or eff.get("destination") != "stage":
        return
    if (
        eff.get("source") == "discard"
        and eff.get("self_target") is True
    ):
        eff["allow_occupied_stage"] = True
        return
    text = eff.get("text", "")
    parenthetical = " ".join(eff.get("parenthetical", []) or [])
    if "既にメンバーがいるエリア" in text + parenthetical:
        eff["allow_occupied_stage"] = True


def _fix_primary_negation(eff):
    # FIX 10: Primary effect fixes — negation condition
    pe = eff.get("primary_effect")
    if not isinstance(pe, dict):
        return
    pet = pe.get("text", "") or ""
    # Negation condition from text — extract just the condition part (before first 、after とき)
    if (
        not pe.get("condition")
        and ("ない" in pet or "いない" in pet)
        and "とき" in pet
    ):
        idx = pet.find("とき")
        if idx > 0:
            rest = pet[idx + 2 :]
            comma = rest.find("、")
            if comma > 0:
                neg_text = pet[: idx + 2 + comma]
            else:
                neg_text = pet
        else:
            neg_text = pet
        neg_text = neg_text.rstrip("。")
        neg_cond = {
            "type": "location_condition",
            "location": "revealed_cards",
            "target": "self",
            "text": neg_text,
            "negation": True,
        }
        pe["condition"] = neg_cond
        pe["card_type"] = "card"
        pe.pop("target", None)
    # all:false on single-target primary when parent has all:true
    if eff.get("all") and "all" not in pe and pe.get("count") == 1:
        pe["all"] = False
    # P2 fold: formerly the corpus pass `_fix_primary_effect_trailing_period`.
    if isinstance(pe.get("text"), str) and pe["text"].endswith("。"):
        pe["text"] = pe["text"].rstrip("。")


def _fix_compound_gain_split(eff, cond, t):
    # FIX 12: compound condition → split gain_resource into sequential with two actions
    if not (isinstance(cond, dict) and cond.get("type") == "compound"):
        return
    if eff.get("action") != "gain_resource":
        return
    et = eff.get("text", "") or t
    if ALL_HEART_ICON in et and BLADE_ICON in et:
        blade_count = et.count(BLADE_ICON)
        heart_count = et.count(ALL_HEART_ICON)
        actions = [
            {
                "action": "gain_resource",
                "resource": "blade",
                "count": blade_count,
                "text": et,
            },
            {
                "action": "gain_resource",
                "resource": "heart",
                "heart_type": "all",
                "count": heart_count,
                "text": et,
            },
        ]
        make_sequential(eff, actions)
        eff.pop("resource", None)
        eff.pop("count", None)
        # Propagate group_names from condition or any sub-condition
        if isinstance(cond, dict):
            gns = cond.get("group_names")
            if not gns:
                for sc in cond.get("conditions", []):
                    if isinstance(sc, dict) and sc.get("group_names"):
                        gns = sc["group_names"]
                        break
            if gns:
                eff["group_names"] = gns


def _fix_spurious_sequential_change_state(eff):
    # FIX 13: Remove spurious change_state actions inside sequential containers.
    # When _try_implicit_sequential splits "これによりアクティブにしたメンバーと、このメンバーは"
    # the conjunction phrase "これにより...と" is incorrectly parsed as change_state.
    # This pollutes selected_cards with wrong members. Remove the spurious change_state
    # so the subsequent gain_resource with multiple_targets targets correctly.
    if eff.get("action") != "sequential":
        return
    new_actions = []
    for sub in eff.get("actions", []):
        if isinstance(sub, dict) and sub.get("action") == "sequential":
            inner_acts = sub.get("actions", [])
            filtered = [
                a
                for a in inner_acts
                if not (
                    isinstance(a, dict)
                    and a.get("action") == "change_state"
                    and "これにより" in a.get("text", "")
                    and "と" in a.get("text", "")
                )
            ]
            if len(filtered) < len(inner_acts):
                if len(filtered) == 1:
                    new_actions.append(filtered[0])
                else:
                    sub["actions"] = filtered
                    new_actions.append(sub)
            else:
                new_actions.append(sub)
        else:
            new_actions.append(sub)
    if new_actions != eff.get("actions", []):
        eff["actions"] = new_actions


def _fix_auto_condition(ability, eff, t):
    # FIX 13: Auto abilities with no condition — extract from text
    if (
        ability.get("triggers") == "自動"
        and isinstance(eff, dict)
        and not eff.get("condition")
    ):
        for sep in ["とき、", "場合、", "たび、", "なら、"]:
            idx = t.find(sep)
            if idx >= 0:
                ct = t[: idx + 2]
                tc = parse_condition(ct)
                if tc and tc.get("type") not in (None, "custom"):
                    eff["condition"] = copy.deepcopy(tc)
                    break


def _fix_cor_restructure(eff, t):
    """Restructure sequential+そうした場合 into conditional_on_result."""

    # "ウェイト状態のメンバー1人をアクティブにする。これにより相手の…アクティブに
    # した場合、…" — the primary has no explicit owner, so ANY player's waited
    # member may be chosen. Without a target the engine defaults to self and
    # never offers the opponent's members, making the 相手 branch unreachable.
    prim = eff.get("primary_effect")
    rc = eff.get("result_condition")
    if (
        eff.get("action") == "conditional_on_result"
        and isinstance(prim, dict)
        and prim.get("action") == "change_state"
        and not prim.get("target")
        and isinstance(rc, dict)
        and rc.get("target") == "opponent"
    ):
        prim["target"] = "both"

    _acts_pre = eff.get("actions", [])
    _has_blade_heart_seq = (
        eff.get("action") == "sequential"
        and len(_acts_pre) >= 2
        and any(
            a.get("resource") == "blade" for a in _acts_pre if isinstance(a, dict)
        )
        and any(
            a.get("resource") == "heart" for a in _acts_pre if isinstance(a, dict)
        )
    )
    if not (
        eff.get("action") == "sequential"
        and "これにより" in t
        and not _has_blade_heart_seq
    ):
        return
    acts = eff.get("actions", [])
    result_idx = -1
    for i, act in enumerate(acts):
        if isinstance(act, dict):
            c1 = act.get("condition")
            cond_text = c1.get("text", "") if isinstance(c1, dict) else ""
            if "これにより" in cond_text:
                result_idx = i
                break
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*", act_text)
            if m:
                result_idx = i
                break
    if result_idx < 0:
        for i, act in enumerate(acts):
            if not isinstance(act, dict):
                continue
            act_text = act.get("text", "") or ""
            m = re.match(r"^(これにより.+?場合)[、，]?\s*(.*)$", act_text)
            if m:
                cond_text = m.group(1)
                action_text = m.group(2)
                cond_dict = {
                    "text": cond_text,
                    "type": "comparison_condition",
                }
                count_m = re.search(r"(\d+)", cond_text)
                if count_m:
                    cond_dict["count"] = as_int(count_m.group(1))
                cond_dict["operator"] = ">="
                if "余剰ハート" in cond_text:
                    cond_dict["resource_type"] = "surplus_heart"
                if cond_dict.get("resource_type"):
                    act["condition"] = cond_dict
                    act["text"] = action_text
                break
    if result_idx < 0:
        return
    if result_idx > 0:
        primary_acts = acts[:result_idx]
        if len(primary_acts) == 1:
            primary = dict(primary_acts[0])
            if "text" not in primary:
                primary["text"] = primary_acts[0].get("text", t)
        else:
            primary = make_sequential(
                {"text": primary_acts[0].get("text", t)},
                [dict(a) for a in primary_acts],
            )
    else:
        primary = {"action": "do_nothing"}
    result_act = acts[result_idx]
    c1 = result_act.get("condition", {})
    result_cond = dict(c1)
    if c1.get("type") == "location_condition":
        result_cond["type"] = "card_count_condition"
        result_cond.pop("locations", None)
        result_cond["source"] = "preceding_moved"
    result_cond.pop("location", None)
    rct = result_cond.get("text", "")
    if "ブレードハートを持たない" in rct or "ブレードハートがない" in rct:
        result_cond["card_property"] = "has_blade_heart"
    if re.search(r"\d+枚以上", rct) or re.search(r"以上", rct):
        if "operator" not in result_cond:
            result_cond["operator"] = ">="
        if "count" not in result_cond:
            result_cond["count"] = 1
    if "source" not in result_cond:
        result_cond["source"] = "preceding_moved"
    _cp = result_cond.get("card_property")
    followup_acts = []
    first_fa = dict(result_act)
    full_text_r = first_fa.get("text", "")
    rct2 = rct
    if rct2 and full_text_r.startswith(rct2):
        action_text = full_text_r[len(rct2) :].lstrip("、").lstrip("。")
        idx = t.find(rct2)
        if idx >= 0 and t[idx + len(rct2) :].lstrip("、，").startswith(
            "さらに"
        ):
            if not action_text.startswith("さらに"):
                action_text = "さらに" + action_text
        first_fa["text"] = action_text
    first_fa.pop("condition", None)
    followup_acts.append(first_fa)
    remaining = acts[result_idx + 1 :]
    _repeat_procedure = None
    if remaining:
        for rem in remaining:
            if isinstance(rem, dict) and rem.get("action") in (
                "repeat_procedure",
            ):
                _repeat_procedure = dict(rem)
            else:
                followup_acts.append(dict(rem))
    if len(followup_acts) == 1:
        followup = followup_acts[0]
    else:
        combined_text = followup_acts[0].get("text", "")
        for fa in followup_acts[1:]:
            ft = fa.get("text", "")
            if ft:
                combined_text = (
                    (combined_text.rstrip("。").rstrip("、")) + "。" + ft
                )
        followup = make_sequential({"text": combined_text}, followup_acts)
        if _cp:
            for _fa in followup_acts:
                _fc = _fa.get("condition", {})
                if isinstance(_fc, dict) and "card_property" not in _fc:
                    if (
                        _fc.get("source") == "preceding_moved"
                        or _fc.get("negation") is not None
                    ):
                        _fc["card_property"] = _cp
    if eff.get("activation_position") and not followup.get(
        "activation_position"
    ):
        followup["activation_position"] = eff["activation_position"]
    if _repeat_procedure:
        _cor = {
            "action": "conditional_on_result",
            "primary_effect": primary,
            "result_condition": result_cond,
            "followup_action": followup,
        }
        _cor_txt = eff.get("text", "")
        if _cor_txt:
            _cor["text"] = _cor_txt
        make_sequential(eff, [_cor, _repeat_procedure])
        for k in ("primary_effect", "result_condition", "followup_action"):
            eff.pop(k, None)
    else:
        eff["action"] = "conditional_on_result"
        eff["primary_effect"] = primary
        eff["result_condition"] = result_cond
        eff["followup_action"] = followup
        eff.pop("actions", None)


def _fix_conditional_on_result(eff, t):
    """COR restructuring, then its two former corpus successors in order.

    P2 fold: `_fix_dollchestra_primary_split` and `_fix_surplus_heart_
    revert` were the two corpus passes immediately after this one; both
    are sequenced here so they run on every path (the restructuring's
    early returns must not skip them — they guard on the container shape
    themselves).
    """
    _fix_cor_restructure(eff, t)

    # Former `_fix_dollchestra_primary_split`: a DOLLCHESTRA-type
    # primary_effect (select carrying original_value) splits into
    # sequential [select, modify_cost]. Only fires on a conditional
    # container, i.e. after the restructuring above.
    if eff.get("action") in ("conditional_on_result", "conditional_alternative"):
        pe = eff.get("primary_effect")
        if (
            isinstance(pe, dict)
            and pe.get("action") == "select"
            and pe.get("original_value") is True
        ):
            pe_text = pe.get("text") or ""
            parts = pe_text.split("。")
            if len(parts) >= 2:
                text_select = parts[0]
                text_cost = "。".join(parts[1:]).lstrip("。")
                pe["action"] = "sequential"
                pe["actions"] = [
                    {
                        "text": text_select,
                        "source": pe.get("source"),
                        "count": pe.get("count", 1),
                        "card_type": pe.get("card_type"),
                        "target": pe.get("target"),
                        "group_names": pe.get("group_names"),
                        "action": "select",
                    },
                    {
                        "text": text_cost,
                        "duration": "live_end",
                        "card_type": pe.get("card_type"),
                        "action": "modify_cost",
                        "group_names": pe.get("group_names"),
                        "original_value": True,
                    },
                ]
                for k in ("source", "count", "duration", "card_type", "target"):
                    pe.pop(k, None)

    # Former `_fix_surplus_heart_revert`: revert over-eager
    # conditional_on_result to sequential (surplus_heart), keeping the
    # result_condition as a condition on the followup_action.
    if eff.get("action") == "conditional_on_result":
        pe = eff.get("primary_effect", {})
        if isinstance(pe, dict) and pe.get("resource") == "surplus_heart":
            actions = [pe]
            fa = eff.get("followup_action")
            rc = eff.get("result_condition")
            if isinstance(fa, dict):
                if isinstance(rc, dict):
                    fa["condition"] = rc
                actions.append(fa)
            if actions:
                make_sequential(eff, actions)
                eff.pop("primary_effect", None)
                eff.pop("result_condition", None)
                eff.pop("followup_action", None)

    # Former `_fix_cor_followup_self_cost_pass`: self_cost on a
    # このメンバー change_state inside a conditional_on_result. FIX 9b in
    # `_apply_recursive_fixes` runs before COR restructuring creates the
    # followup_action, so this stamps it last, once the structure is final
    # (including sequential-wrapped CORs).
    def _stamp_self_cost(cor_eff):
        fa = cor_eff.get("followup_action")
        if isinstance(fa, dict) and fa.get("action") == "change_state":
            if "このメンバー" in fa.get("text", ""):
                if fa.get("self_cost") is None:
                    fa["self_cost"] = True

    if eff.get("action") == "conditional_on_result":
        _stamp_self_cost(eff)
    elif eff.get("action") == "sequential":
        for act in eff.get("actions", []):
            if isinstance(act, dict) and act.get("action") == "conditional_on_result":
                _stamp_self_cost(act)

    # Former corpus pass `_fix_propagate_context`: re-propagate inherited
    # context over the restructured tree (the parse-time pass in
    # `_apply_recursive_fixes` ran before COR created this shape).
    _propagate_context(eff, t=t, eff_root=eff)


def _fix_conditional_on_result_pass(ability, eff, t):
    """_repair_corpus entry with the uniform (ability, effect, text) signature."""
    _fix_conditional_on_result(eff, t)


def _fix_live_card_set_phase_misparse(ability, eff, t):
    """Parser misclassifies 「ライブカードセットフェイズ…」 as set_card_identity
    because 「セット」 matches. Re-classify to reduce_live_card_set_limit."""
    if eff.get("action") != "sequential":
        return
    for sub in eff.get("actions", []):
        if isinstance(sub, dict) and sub.get("action") == "set_card_identity":
            act_text = sub.get("text", "")
            if (
                "ライブカードセットフェイズ" in act_text
                and ("上限" in act_text or "枚数" in act_text)
                and ("減る" in act_text or "減らす" in act_text)
            ):
                sub["action"] = "reduce_live_card_set_limit"
                sub.pop("card_type", None)


# The post-parse correction pass, in EXECUTION ORDER — the order is part of the
# contract, not an implementation detail. Each entry rewrites one ability's
# parsed dict in place; `_fix_conditional_on_result` and `_propagate_context`
# sit mid-pass because later entries read the structure they produce, and the
# COR split is why _fix_dollchestra_primary_split has to follow the first of
# them. Every entry must be safe to run on a corpus that was already fully
# parsed, so an ability that no entry matches comes out unchanged.
#
# A new correction goes HERE as a named `_fix_*` above, never inline in the
# caller — that is the only way the order stays readable in one place.
def _fix_selected_vs_self_or_gate(ability, eff, t):
    """D22 — PL!N-bp3-011-P/R ミア・テイラー's two gain legs.

    1. The third leg prints TWO alternative gates in one clause:
       「それぞれのメンバーのコストが同じ場合、元々の{{icon_blade.png|ブレード}}
       の数が同じ場合についても同じことを行う」. The conditional splitter reads
       the FIRST 場合 as the leg's gate, so the leg carried only the cost
       comparison and the blade alternative was dropped — a member with an equal
       printed blade but a different cost would gain nothing. The printed
       「A場合、B場合についても」 is an OR, so wrap the two property comparisons
       in one or_condition (the shape the corpus uses for two-alternative gates).

    2. Both legs grant 「ブレードを得る」 to THIS member (「このメンバーが持つ
       ハート」, 「このメンバー」), but the legs carried no target, so the engine
       credited the blade to the SELECTED opponent member. The comparison being
       about the chosen card does not make it the gain's recipient: mark the
       legs self-targeted, which is what the printed subject says.
    """
    # Scope: THIS card's shape only. The printed subject of its gains is
    # 「このメンバー」 — but other cards use reference_card conditions whose gain
    # belongs to the SELECTED card (PL!N-bp4-010-R＋ 三船栞子: 「そのカードと
    # 同じカード名…heart04を得る」 grants to the chosen live card), and
    # self-targeting those breaks them. The gate-1 clause is unique to this card
    # in the corpus, so it identifies the shape unambiguously.
    if "そのメンバーが持つハートと、このメンバーが持つハート" not in (
        ability.get("triggerless_text") or ""
    ):
        return
    for node in iter_dict_nodes(eff):
        cond = node.get("condition")
        if not isinstance(cond, dict):
            continue
        references_selected = cond.get("reference_card") == "previous_selected" or any(
            isinstance(sub, dict) and sub.get("reference_card") == "previous_selected"
            for sub in (cond.get("conditions") or [])
        )
        if not references_selected:
            continue
        # (2) the gain's recipient is this member, not the chosen one.
        node.setdefault("target", "self")
        node.setdefault("self_target", True)
        if (
            cond.get("type") == "comparison_condition"
            and cond.get("comparison_type") == "cost"
            and "ブレード}}の数が同じ場合" in (node.get("text") or "")
        ):
            # (1) fold the dropped blade alternative into the gate.
            blade_cond = {
                "text": "元々の{{icon_blade.png|ブレード}}の数が同じ場合",
                "type": "comparison_condition",
                "comparison_type": "blade",
                "comparison_target": "self",
                "reference_card": "previous_selected",
                "operator": "=",
                "original_value": True,
            }
            node["condition"] = {
                "type": "or_condition",
                "operator": "or",
                "text": node.get("text"),
                "conditions": [cond, blade_cond],
            }


def _fix_named_character_exclusion(ability, eff, t):
    """「「X」以外のメンバー」 is an EXCLUSION, not an inclusion.

    The generic quoted-name extraction put the named character into
    `characters`, which the engine reads as "candidates must be X" — so
    PL!N-bp3-011-P/R's 「相手のステージにいる「ミア・テイラー」以外のメンバーを
    1人選ぶ」 had NO candidate at all (the only ミア on stage is the activator,
    which `exclude_self` already removes). With no selection, every
    `reference_card: "previous_selected"` gate downstream failed closed.
    Move it to `exclude_characters`, which is what the printed 以外 means.
    Measured: this is the only node in the corpus where a `characters` entry is
    named with 「…」以外 in its own text.
    """
    for node in iter_dict_nodes(eff):
        chars = node.get("characters")
        text = node.get("text") or ""
        if not isinstance(chars, list) or not chars:
            continue
        excluded = [c for c in chars if f"「{c}」以外" in text]
        if not excluded:
            continue
        node["exclude_characters"] = excluded
        remaining = [c for c in chars if c not in excluded]
        if remaining:
            node["characters"] = remaining
        else:
            node.pop("characters", None)


def _fix_surplus_heart_per_unit(ability, eff, t):
    """「自分が持つ余剰ハートの{heart02}2つにつき」 counts SURPLUS HEARTS, not
    energy paid for a cost.

    `_per_unit_count_type` reads the counter 「2つ」 and the wire-enum pass turns
    「つ」 into `paid_energy`. The engine then asks `last_cost_energy_count` —
    zero for a costless ライブ成功時 ability — so the printed 「＋１ per 2
    hearts」 became +0 for every board. Surplus hearts are not cards either, so
    no zone tally can recover them: the effect needs its own discriminator and
    the engine reads the per-colour surplus from `performance_snapshots`, the
    same source `count_surplus_heart` already uses (Q174).

    Anchor on the reference clause BEFORE the first 「につき」 so this cannot fire
    on a card that merely LOSES surplus hearts later in the same sentence. In
    the whole corpus only PL!N-bp8-029-L has a 余剰ハート per-unit reference.
    """
    per_clause = (t or "").split("につき", 1)[0]
    if "余剰ハート" not in per_clause:
        return
    for node in iter_dict_nodes(eff):
        if not node.get("per_unit"):
            continue
        # At corpus-fix time the counter is still raw 「つ」; accept the
        # normalised spelling too so the fix does not depend on pass ordering.
        if node.get("per_unit_type") not in ("つ", "paid_energy"):
            continue
        if not node.get("per_unit_heart_colors"):
            continue
        node["per_unit_type"] = "surplus_heart"


def _fix_score_increase_cap(ability, eff, t):
    """「この能力ではスコアは＋3までしか増えない」 caps the SCORE leg, not the
    leg whose sub-text happens to carry the trailing sentence.

    The generic `N(枚|回|つ)?までしか` pass writes `max_repeats` on whatever
    action text contains the phrase. Inside a その後 sequential that is the
    SECOND leg — here 「余剰ハートをすべて失う」 — so the surplus-loss action was
    capped at 3 while the score leg stayed uncapped: the exact inverse of the
    printed rule. `capped_units` reads `max_repeats` (decoded as
    `repeat_limit`) on the per-unit `modify_score`, so move the cap there.
    Cards whose cap already lives on the score leg (PL!SP-pb2-008-*) are
    unchanged — pop and re-set is a no-op for them.
    """
    if "までしか増えない" not in (t or ""):
        return
    cap = None
    for node in iter_dict_nodes(eff):
        if "までしか増えない" in (node.get("text") or "") and isinstance(
            node.get("max_repeats"), int
        ):
            cap = node.pop("max_repeats")
            break
    if cap is None:
        return
    for node in iter_dict_nodes(eff):
        if node.get("action") == "modify_score" and node.get("per_unit"):
            node["max_repeats"] = cap
            return


def _fix_distinct_cost_per_unit(ability, eff, t):
    """「コストの異なるメンバーカード1枚につき」 counts DISTINCT COSTS, not cards.

    The generic per-unit pass sees 「…メンバーカード1枚につき」 and emits a plain
    `under_member` card tally, so three stacked cards sharing one cost were
    three units. The distinctness template is the same one 「名前の異なる…
    1枚につき」 uses; the corpus already has a `distinct: "cost"` wire value
    for CONDITIONS (`count_distinct_cost`), but that field on an EFFECT only
    decodes `card_name`/`true`/`distinct`, so it cannot carry "cost".

    `per_unit_aggregate` is the existing free-form field for "the per-unit
    counter is an aggregate over the matching cards, not a tally of them"
    (`"score"` = sum of printed scores). `"distinct_cost"` = number of distinct
    effective costs. No new wire field and no decoder regeneration needed.

    Anchor on BOTH the distinctness phrase and the under-member zone; in the
    whole corpus this is exactly one unique ability (the four 矢澤にこ printings).
    """
    text = t or ""
    if "コストの異なる" not in text or "下に置かれている" not in text:
        return
    for node in iter_dict_nodes(eff):
        if not node.get("per_unit"):
            continue
        if node.get("per_unit_type") != "under_member" and node.get("location") != "under_member":
            continue
        node["per_unit_aggregate"] = "distinct_cost"
        # 「メンバーカード」 — a live/energy card stacked here has no cost and
        # must never become a phantom unit.
        node["card_type"] = "member_card"


def _fix_single_member_cost_pick_without_target(ability, eff, t):
    """「『DOLLCHESTRA』のメンバー1人のコストを＋５する」 names ONE member but
    carries no 「自分の」, so `target` stays absent — and
    `_insert_implicit_single_member_cost_pick` requires `target == "self"`.

    Without the pick, `execute_modify_cost` applies the +5 to EVERY matching
    『DOLLCHESTRA』 member on stage. The card is アイシイ PL!HS-bp8-020-L ab#1;
    its sibling clause 「…メンバー1人のコストを＋Nする」 (村野さやか
    PL!HS-bp6-010-R) states the target and gets the pick.

    Fill the implied "your own stage" target, then re-run the pick insertion
    (idempotent — it skips a node already preceded by a `select`). Anchored on
    the exact structural shape; in the whole corpus this is one unique ability.
    """
    def visit(node):
        if isinstance(node, dict):
            for child in node.get("actions") or []:
                if not isinstance(child, dict):
                    continue
                if (
                    child.get("action") == "modify_cost"
                    and child.get("count") == 1
                    and not child.get("target")
                    and not child.get("self_target")
                    and not child.get("per_unit")
                    and child.get("card_type") == "member_card"
                    and (child.get("group_names") or child.get("characters"))
                    and "1人" in (child.get("text") or "")
                ):
                    child["target"] = "self"
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(eff)
    _insert_implicit_single_member_cost_pick(eff)


def _fix_cost_waited_delayed_restriction(ability, eff, t):
    """「これによりウェイトにしたメンバーは、次のターンのアクティブフェイズに
    アクティブしない」 is a RESTRICTION on the members the COST already waited —
    not a second wait.

    The clause splitter sees 「これによりウェイトにしたメンバーは」 and reads the
    noun phrase as a fresh `change_state` target, producing

        sequential[
            change_state{state_change: wait, count: 1},   <- WRONG: waits a 3rd member
            restriction{cannot_activate, delayed: true}
        ]

    Every other card that prints the same trailing sentence (Guilty Night G,
    葉月 恋, 米女メイ, 桜小路きな子 …) encodes it as a single sibling
    `restriction` node. The engine's delayed-restriction arm keys its flags on
    `last_cost_waited_members` when the effect carries
    `anaphora: "cost_waited"` — the same field the gain_ability path already
    uses for 「これによってウェイト状態になったメンバー」 (PL!S-bp3-001-R＋).

    Anchored on BOTH the anaphora phrase and the delayed-restriction wording;
    in the whole corpus this is exactly one unique ability (アイシイ).
    """
    text = t or ""
    if "これによりウェイトにしたメンバー" not in text:
        return
    if "アクティブフェイズにアクティブしない" not in text:
        return

    def rewrite(container):
        for key in ("actions", "options"):
            items = container.get(key)
            if not isinstance(items, list):
                continue
            for idx, node in enumerate(items):
                if not isinstance(node, dict):
                    continue
                subs = node.get("actions")
                if (
                    node.get("action") == "sequential"
                    and isinstance(subs, list)
                    and len(subs) == 2
                ):
                    first, second = subs
                    if (
                        isinstance(first, dict)
                        and isinstance(second, dict)
                        and first.get("action") == "change_state"
                        and "これによりウェイトにしたメンバー" in (first.get("text") or "")
                        and second.get("action") == "restriction"
                        and second.get("restriction_type") == "cannot_activate"
                    ):
                        replacement = dict(second)
                        # `count` described the bogus wait, not the restriction.
                        replacement.pop("count", None)
                        replacement["anaphora"] = "cost_waited"
                        replacement["text"] = (
                            "これによりウェイトにしたメンバーは、"
                            "次のターンのアクティブフェイズにアクティブしない"
                        )
                        items[idx] = replacement
                        continue
                rewrite(node)

    rewrite(eff)


def _fix_member_with_energy_under_per_unit(ability, eff, t):
    """「エネルギーカードが下にある…メンバー1人につき」 counts MEMBERS HOLDING an
    energy card — a unit no existing `per_unit_type` expressed.

    PL!N-bp8-025-L 虹色Passions！ prints 「自分のステージにいるエネルギーカードが
    下にある『虹ヶ咲』のメンバー1人につき、カードを1枚引く」. It parsed to
    `per_unit_type: "member"` **plus** `card_type: "energy_card"`, and both halves
    are wrong in opposite directions: `member` counts every staged member and
    ignores the stack entirely, while `card_type` is read by the draw path as a
    filter on the cards BEING DRAWN — so the effect would draw only energy cards
    when the printed text draws any card.

    Narrow on purpose: requires 「エネルギーカードが下にある」 AND 「人につき」 in
    the same ability text. The other three cards that print 「エネルギーカードが
    下にある」 use it as a CONDITION (「…メンバーがいる場合」, PL!N-bp5-013-N /
    PL!N-bp8-007-*) and must not be touched.
    """
    text = t or ""
    if "エネルギーカードが下にある" not in text or "人につき" not in text:
        return

    def visit(node):
        if isinstance(node, dict):
            # `per_unit_type` still holds the PRINTED counter at this point
            # (`"人"` here, normalised to `"member"` by a later pass), so the
            # guard must not name the engine's spelling — the text anchor plus
            # `card_type: "energy_card"` already pin this to the one clause
            # shape that exists in the corpus.
            if node.get("per_unit") and node.get("card_type") == "energy_card":
                node["per_unit_type"] = "member_with_energy_under"
                # The card_type was the UNIT's filter, never the drawn card's.
                node.pop("card_type", None)
                # P2 fold (formerly `_fix_bp8_energy_under_gain_not_location`):
                # on a GAIN the clause's 「自分のステージにいる」 also lands as a
                # `location`, and `calculate_gain_multiplier` prefers
                # `location` over `per_unit_type`, replacing the energy-under
                # tally with a plain stage-member count (優木せつ菜). Drop it
                # here, where the unit is retagged, so the printed unit wins.
                if node.get("action") == "gain_resource":
                    node.pop("location", None)
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(eff)


# ---------------------------------------------------------------------------
# Wave 11 — printed clauses whose generic encoding is plausible but wrong.
# Every handler is anchored to its exact printed text and registered narrowest
# first; none of them invents a new wire type (see BP08_STATUS.md §2.1g).
# ---------------------------------------------------------------------------


def _fix_revealed_to_bottom_then_look(ability, eff, t):
    """The revealed COST card goes to the deck bottom, then look N.

    Shape-generic (promoted from the bp8 one-off
    `_fix_bp8_reveal_to_bottom_then_look`, P5): the generic rule fused
    「これにより公開したカードを…一番下に置く」 into the look_action as
    ``move_cards { deck_top → deck_bottom }``. The engine expands
    look_and_select into its look_action + select_action steps, so those
    looked-at cards were physically reordered and the select saw an empty
    ``looked_at`` pool. Split into an explicit ``selected_cards →
    deck_bottom`` move followed by a plain ``look_at`` + the shipped
    select. The look count is read from the fused look_action (the old
    bp8 guard's 「5枚見る」 text needle was the only card-specific part).
    """
    text = t or ""
    if "これにより公開したカードを自分のデッキの一番下に置く" not in text:
        return
    if not isinstance(eff, dict):
        return
    if eff.get("action") != "look_and_select":
        return
    look_action = eff.get("look_action") or {}
    if look_action.get("action") != "move_cards" or look_action.get("source") != "deck_top":
        return
    select_action = eff.get("select_action")
    if not isinstance(select_action, dict):
        return
    look_n = look_action.get("count", 5)
    move = {
        "action": "move_cards",
        "source": "selected_cards",
        "destination": "deck_bottom",
        "count": 1,
        "card_type": "card",
        "text": "これにより公開したカードを自分のデッキの一番下に置く",
    }
    look = {
        "action": "look_at",
        "source": "deck_top",
        "count": look_n,
        "target": "self",
        "text": f"自分のデッキの上からカードを{look_n}枚見る",
    }
    tail = {
        k: v
        for k, v in eff.items()
        if k not in ("action", "text", "look_action", "select_action")
    }
    follow = {"action": "look_and_select", "look_action": look, "select_action": select_action}
    follow.update(tail)
    eff.clear()
    eff["action"] = "sequential"
    eff["text"] = f"これにより公開したカードをデッキの一番下に置く。その後、自分のデッキの上からカードを{look_n}枚見る"
    eff["actions"] = [move, follow]


def _fix_bp8_hime_two_options(ability, eff, t):
    """安養寺姫芽: 「以下から1つを選ぶ」 has two mutually exclusive options.

    The generic parse merged the heart-pick into the look-and-reorder leg as
    a stray ``heart_colors`` list, so the player never chose and both halves
    ran at once. Emit the shipped ``choice`` wire: a select→gain option and
    the original look_and_select option.
    """
    text = t or ""
    if "以下から1つを選ぶ" not in text or "好きな枚数を好きな順番でデッキの上に置き" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "look_and_select":
        return
    heart_colors = eff.get("heart_colors") or []
    if set(heart_colors) != {"heart01", "heart04", "heart05", "heart06"}:
        return
    heart_option = {
        "action": "sequential",
        "text": "heart01かheart04かheart05かheart06のうち、1つを選ぶ。ライブ終了時まで、選んだハートを1つ得る",
        "actions": [
            {
                "action": "select",
                "count": 1,
                "heart_colors": heart_colors,
                "text": "heart01かheart04かheart05かheart06のうち、1つを選ぶ",
            },
            {
                "action": "gain_resource",
                "resource": "heart",
                "count": 1,
                "duration": "live_end",
                "text": "ライブ終了時まで、選んだハートを1つ得る",
            },
        ],
    }
    look_option = {k: v for k, v in eff.items() if k != "heart_colors"}
    eff.clear()
    eff["action"] = "choice"
    eff["count"] = 1
    eff["text"] = "以下から1つを選ぶ"
    eff["options"] = [heart_option, look_option]


def _fix_bp8_rina_live_start_two_legs(ability, eff, t):
    """天王寺璃奈: 「これにより…ライブカードの場合」 gates leg 1, then leg 2.

    The generic parse kept only ONE move (discard → live zone) with a
    discard-wide ``location_condition``. The printed text needs: check the
    card MOVED BY THE COST, move a score≤2 虹ヶ咲 live from the LIVE zone to
    the deck top, and only 「そうしたとき」 put a discard live face-up into
    the live zone. All three shapes already exist in the corpus.
    """
    text = t or ""
    if "デッキの一番下のカードを控え室に置いてもよい" not in text:
        return
    if "ライブカード1枚をデッキの一番上に置く" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "move_cards":
        return
    cond = eff.get("condition") or {}
    if cond.get("type") != "location_condition":
        return
    first = {
        "action": "move_cards",
        "text": "自分のライブカード置き場にあるスコア2以下の『虹ヶ咲』のライブカード1枚をデッキの一番上に置く",
        "source": "live_card_zone",
        "destination": "deck_top",
        "count": 1,
        "card_type": "live_card",
        "target": "self",
        "cost_limit": 2,
        "cost_limit_operator": "<=",
        "group_names": ["虹ヶ咲"],
        "condition": {
            "type": "card_count_condition",
            "card_type": "live_card",
            "count": 1,
            "operator": ">=",
            "source": "preceding_moved",
            "text": "これにより控え室に置いたカードがライブカードの場合",
        },
    }
    second = {
        "action": "move_cards",
        "text": "そうしたとき、自分の控え室からライブカード1枚を表向きでライブカード置き場に置く",
        "source": "discard",
        "destination": "live_card_zone",
        "count": 1,
        "card_type": "live_card",
        "target": "self",
        "conditional": True,
    }
    # 「デッキの一番下のカードを…置いてもよい」 is singular. The generic cost
    # parse emitted no `count`, and `execute_move_cards` treats an absent count
    # as ZERO, so accepting the gate charged nothing and the 「これにより…」
    # check saw an empty preceding_moved set.
    cost = ability.get("cost")
    if isinstance(cost, dict) and cost.get("source") == "deck_bottom":
        cost["count"] = 1
    eff.clear()
    eff["action"] = "sequential"
    eff["text"] = "これにより控え室に置いたカードがライブカードの場合、ライブカード置き場のライブカードをデッキの上に置く。そうしたとき、控え室のライブカードをライブカード置き場に置く"
    eff["actions"] = [first, second]


def _fix_bp8_nico_superlative(ability, eff, t):
    """にこぷり♡女子道: three superlatives over the SELECTED 矢澤にこ.

    The generic parser turned the first clause into an anonymous
    ``location_condition`` asking whether ANY stage member exists, and the
    blade/cost clauses into ``comparison_condition{count:1}`` +
    ``gain_resource blade``. Printed: the chosen member must strictly beat
    every other member on BOTH stages on hearts, then blades, then cost,
    granting +1 score for each. The wire already carries
    ``heart_greater_than_all`` / ``blade_greater_than_all`` /
    ``cost_greater_than_all``; rebuild the three legs on those flags.
    """
    text = t or ""
    if "ほかのすべてのメンバーより多くのハートを持つ場合" not in text:
        return
    if "コストが高い場合についても同じことを行う" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "sequential":
        return
    actions = eff.get("actions") or []
    if not actions or not isinstance(actions[0], dict):
        return
    first = actions[0]
    if first.get("action") != "sequential" or not (first.get("actions") or []):
        return
    select = first["actions"][0]
    if not isinstance(select, dict) or select.get("action") != "select":
        return

    def gate(flag, clause):
        return {
            "text": clause,
            "type": "comparison_condition",
            "location": "stage",
            "card_type": "member_card",
            "target": "both",
            "scope": "both",
            "operator": ">",
            "exclude_self": True,
            "all": True,
            flag: True,
        }

    def score(cond, clause):
        return {
            "text": clause,
            "condition": cond,
            "action": "modify_score",
            "value": 1,
            "operation": "add",
            "self_target": True,
            "all": True,
        }

    hearts = "自分のステージにいる「矢澤にこ」1人を選ぶ。自分と相手のステージの中で、そのメンバーが、ほかのすべてのメンバーより多くのハートを持つ場合"
    blades = "多くのブレードを持つ場合"
    costs = "コストが高い場合"
    eff["actions"] = [
        {
            "action": "sequential",
            "text": hearts,
            "actions": [
                select,
                score(gate("heart_greater_than_all", hearts), hearts),
            ],
            "exclude_self": True,
            "all": True,
        },
        score(gate("blade_greater_than_all", blades), blades),
        score(gate("cost_greater_than_all", costs), costs),
    ]
    eff["text"] = f"{hearts}。その後、{blades}、{costs}についても同じことを行う"


def _fix_included_heart_colors_intersection(ability, eff, t):
    """「含まれるハートの色1つにつき」 is a set intersection.

    Shape-generic (promoted from the bp8 one-off
    `_fix_bp8_dress_code_intersection`, P5). The `つ → paid_energy` alias
    made the reduction count energy cards, and the
    `location_condition{all:true}` had no colour-inclusion meaning.
    Gate on the moved member's colour set being a subset of the stage set and
    count the included colours as the per-unit.
    """
    text = t or ""
    if "その含まれるハートの色1つにつき" not in text:
        return
    if "すべて含まれる場合" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "conditional_on_result":
        return
    follow = eff.get("followup_action")
    cond = eff.get("result_condition")
    if not isinstance(follow, dict) or follow.get("action") != "modify_required_hearts":
        return
    if not isinstance(cond, dict):
        return
    eff["result_condition"] = {
        "text": cond.get("text", ""),
        "type": "compound",
        "operator": "and",
        "conditions": [
            cond,
            {
                "text": "そのメンバーカードが持つハートの色が、自分のステージにいるすべてのメンバーが持つハートの色の中にすべて含まれる場合",
                "type": "card_count_condition",
                "source": "preceding_moved",
                "target": "self",
                "all_moved_heart_colors_included": True,
            },
        ],
    }
    follow["per_unit_type"] = "included_heart_colors"
    follow.pop("condition", None)
    follow.pop("group_names", None)


def _fix_bp8_solitude_rain_recolour(ability, eff, t):
    """Solitude Rain: a SOURCE-selective heart recolour plus a changed-heart gate.

    The generic parser left the primary_effect as a bare `select` carrying the
    colours, and the 「5つ以上のハートがheart06になった」 condition counted the
    hearts ALREADY heart06. Rebuild the primary as select → transform, and tag
    the follow-up condition to count hearts changed by that transform.
    """
    text = t or ""
    if "すべて{{heart_06.png|heart06}}になる" not in text:
        return
    if "5つ以上のハートが{{heart_06.png|heart06}}になった場合" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "conditional_on_result":
        return
    primary = eff.get("primary_effect")
    followup = eff.get("followup_action")
    if not isinstance(primary, dict) or primary.get("action") != "select":
        return
    if not isinstance(followup, dict) or followup.get("action") != "modify_score":
        return

    transform = {
        "text": "ライブ終了時まで、そのメンバーが持つheart02とheart05は、すべてheart06になる",
        "action": "transform_heart_colors",
        "heart_colors": ["heart02", "heart05"],
        "heart_color": "heart06",
        "target": "self",
        "duration": "live_end",
    }
    # NOT conditional_on_result: that compound drops `primary_effect` when a
    # select inside it suspends for a choice, so the recolour would never run.
    # A plain sequential resumes cleanly and evaluates the score gate after
    # the transform has recorded the changed-heart count.
    score = {
        "text": "これにより5つ以上のハートがheart06になった場合、このカードのスコアを+1する",
        "action": "modify_score",
        "value": 1,
        "operation": "add",
        "self_target": True,
        "condition": {
            "text": "これにより5つ以上のハートがheart06になった場合",
            "type": "comparison_condition",
            "heart_colors": ["heart06"],
            "count": 5,
            "operator": ">=",
            "changed_hearts_from_recolour": True,
            "target": "self",
        },
    }
    eff.clear()
    eff["action"] = "sequential"
    eff["text"] = t
    eff["actions"] = [primary, transform, score]


def _fix_chosen_colour_absence_gate(ability, eff, t):
    """「それらのメンバーが持つハートの中にその色のハートがない場合」.

    Shape-generic (promoted from the bp8 one-off
    `_fix_bp8_setsuna_chosen_colour_absence`, P5). The chosen colour is
    produced at runtime by `specify_heart_color`, so the generic negation
    came out as a colourless "no members on stage" gate — permanently
    false next to the printed 3-or-more members. Tag the arm with
    `no_heart_color_from_choice`; the gain_resource leg already picks the
    chosen colour up from `conditional_choice`. The group bound is read
    from the arm being replaced (the old pass hardcoded it).
    """
    text = t or ""
    if "それらのメンバーが持つハートの中にその色のハートがない場合" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "sequential":
        return
    actions = eff.get("actions") or []
    if len(actions) < 2 or actions[0].get("action") != "specify_heart_color":
        return
    payoff = actions[1]
    cond = payoff.get("condition")
    if not isinstance(cond, dict) or cond.get("type") != "compound":
        return
    arms = cond.get("conditions") or []
    if len(arms) < 2:
        return
    arms[1] = {
        "text": arms[1].get("text", "それらのメンバーが持つハートの中にその色のハートがない場合"),
        "type": "card_count_condition",
        "target": "self",
        "location": "stage",
        "card_type": "member_card",
        "group_names": arms[1].get("group_names", ["虹ヶ咲"]),
        "count": 1,
        "operator": ">=",
        "no_heart_color_from_choice": True,
    }


def _fix_different_name_selected_exclusion(ability, eff, t):
    """「そのメンバーと名前の異なるメンバー1人につき」 is not ``distinct``.

    Shape-generic (promoted from the bp8 one-off `_fix_bp8_sunny_day_
    different_name`, P5): ``distinct: card_name`` dedupes the OPPONENT's
    members and leaves the blades on the opponent's side. The printed
    recipient is the SELECTED member; the exclusion is the selected
    member's NAME. Both fields already exist on the wire
    (``target_from_selection`` / ``exclude_by_name_source``).

    Stays a corpus pass, not a `_clean_gain_resource` fold: popping the
    gain leg's ``group_names`` at normalize time would also remove the
    copy propagated onto the sequential parent, changing the wire.
    """
    text = t or ""
    if "そのメンバーと名前の異なるメンバー1人につき" not in text:
        return
    if not isinstance(eff, dict) or eff.get("action") != "sequential":
        return
    for node in eff.get("actions") or []:
        if (
            isinstance(node, dict)
            and node.get("action") == "gain_resource"
            and node.get("resource") == "blade"
            and node.get("per_unit")
        ):
            node["exclude_by_name_source"] = "selected"
            node["target_from_selection"] = True
            node.pop("distinct", None)
            node.pop("group_names", None)


_CORPUS_FIXES = (
    _fix_conditional_on_result_pass,
    _fix_live_card_set_phase_misparse,
    _fix_selected_vs_self_or_gate,
    _fix_named_character_exclusion,
    _fix_surplus_heart_per_unit,
    _fix_score_increase_cap,
    _fix_distinct_cost_per_unit,
    _fix_cost_waited_delayed_restriction,
    _fix_single_member_cost_pick_without_target,
    _fix_member_with_energy_under_per_unit,
    _fix_revealed_to_bottom_then_look,
    _fix_bp8_hime_two_options,
    _fix_bp8_rina_live_start_two_legs,
    _fix_different_name_selected_exclusion,
    _fix_bp8_nico_superlative,
    _fix_chosen_colour_absence_gate,
    _fix_bp8_solitude_rain_recolour,
    _fix_included_heart_colors_intersection,
)


def _repair_corpus(data: Dict[str, Any]) -> None:
    """Post-processing: recursive fixes, action inference & engine compat fixes, post-hoc fixes."""
    _apply_recursive_fixes(data["unique_abilities"])

    for ability in data["unique_abilities"]:
        eff = ability.get("effect")
        if not isinstance(eff, dict):
            continue
        t = ability.get("triggerless_text", "")
        for fix in _CORPUS_FIXES:
            fix(ability, eff, t)

    # Card-specific post-hoc fixes (e.g. PL!S-bp2-008 gain_ability) live in
    # card_overrides.py and are applied by the pipeline.


# Patterns whose appearance condition refers to the card's OWN debut. A
# self-appearance must stay a bare appearance with NO card_type filter, because
# the engine's self-trigger guard uses "card_type is absent" to require a real
# debut event. This is the SINGLE source of truth for that rule: it is applied
# once, over the whole effect tree, at the end of parsing.
_SELF_APPEARANCE_PATTERNS = ("このメンバーが登場", "このカードが登場")


def _strip_self_appearance_card_type(node):
    """Remove card_type from every self-appearance condition."""
    for current in iter_dict_nodes(node):
        if current.get("type") != "appearance_condition":
            continue
        text = current.get("text", "")
        if any(pattern in text for pattern in _SELF_APPEARANCE_PATTERNS):
            current.pop("card_type", None)


class _FinalizationPipeline:
    def _apply_card_specific_overrides(self, data):
        from card_overrides import apply_card_overrides

        apply_card_overrides(data)

    def _validate_structured_output(self, data):
        for ability in data.get("unique_abilities", []):
            effect = ability.get("effect")
            if isinstance(effect, dict):
                _validate_effect(effect, ability.get("full_text", ""))
                _strip_self_appearance_card_type(effect)

    def _normalize_generated_metadata(self, data):
        data["_warning"] = (
            "DO NOT EDIT THIS MANUALLY. Run cards/ability_extraction/parser.py to regenerate."
        )
        _clean_per_unit_source(data["unique_abilities"])
        # Run last, over the FINAL tree, so no later pass can re-add what it strips.
        # PL!-pb2-042-L's centre clause had inherited `location: revealed_cards`
        # from the clause before it; the earlier in-parse call sites ran before the
        # child clauses were given their location and so did nothing.
        for ability in data["unique_abilities"]:
            _drop_unsupported_child_location(ability)
        # AFTER every fix-up and override, so a needle written by a late pass is
        # squashed too. Canonicalises name needles once, here, so the engine can
        # compare them against `Card::name_key` with no runtime normalisation.
        # No-op on the current corpus; see `squash_name_needles`.
        squash_name_needles(data["unique_abilities"])
        # Last, like the other wire-shape passes: emit costs in the effect
        # dialect so the compiler's cost-alias rewrite has nothing to do.
        for ability in data["unique_abilities"]:
            _normalize_cost_shape(ability.get("cost"))
            _normalize_wire_enums(ability.get("cost"))
            _normalize_wire_enums(ability.get("effect"))
            _dedupe_trigger_event(ability.get("cost"))
            _dedupe_trigger_event(ability.get("effect"))

    def run(self, data):
        # P2: the per-ability finalization sequence as DATA (mirrors the
        # `_steps` table in `_normalize_parsed_effect`). Order is load-bearing:
        # condition enrichment must attach `card_property` before the
        # negation/split fixes read it, and the gain split must precede the
        # spurious-sequential cleanup. Each step takes
        # (ability, effect, condition, triggerless_text).
        _steps = (
            (
                "prefix_condition_reparse",
                lambda ab, eff, cond, tt: _prefix_condition_reparse(ab, eff, cond),
            ),
            ("both_target_to_self", lambda ab, eff, cond, tt: _fix_both_target_to_self(cond)),
            ("infer_effect_action", lambda ab, eff, cond, tt: _infer_effect_action(eff)),
            (
                "fix_condition_enrichment",
                lambda ab, eff, cond, tt: _fix_condition_enrichment(eff, tt),
            ),
            ("fix_primary_negation", lambda ab, eff, cond, tt: _fix_primary_negation(eff)),
            (
                "fix_compound_gain_split",
                lambda ab, eff, cond, tt: _fix_compound_gain_split(eff, cond, tt),
            ),
            (
                "fix_spurious_sequential_change_state",
                lambda ab, eff, cond, tt: _fix_spurious_sequential_change_state(eff),
            ),
            ("fix_auto_condition", lambda ab, eff, cond, tt: _fix_auto_condition(ab, eff, tt)),
            (
                "stamp_allow_occupied_stage",
                lambda ab, eff, cond, tt: _stamp_allow_occupied_stage(eff),
            ),
        )
        for ability in data["unique_abilities"]:
            effect = ability.get("effect")
            if isinstance(effect, dict):
                condition = effect.get("condition")
                triggerless_text = ability.get("triggerless_text", "")
                for _step_name, _step_fn in _steps:
                    _step_fn(ability, effect, condition, triggerless_text)
        _repair_corpus(data)
        self._apply_card_specific_overrides(data)
        self._validate_structured_output(data)
        self._normalize_generated_metadata(data)
        return data


def process_abilities(data: Dict[str, Any]) -> Dict[str, Any]:
    return _FinalizationPipeline().run(data)


#: Closed-vocabulary wire fields whose parser output sometimes still contains the
#: printed Japanese counter instead of the engine's name. Keys are the field, the
#: values the only spellings that need rewriting. Free text (`text`,
#: `full_text`, `triggerless_text`, `question`), card names (`character`,
#: `source_character`, `cost_reference_character`) and trigger labels
#: (`trigger`, `target_trigger`, `ability_gain_trigger`) stay Japanese: the
#: engine compares trigger labels against the card's printed `triggers`.
_WIRE_ENUM_ALIASES = {
    "per_unit_type": {"人": "member", "つ": "paid_energy"},
    "unit": {"人": "member", "枚": "card"},
    "blade_type": {"紫ブレード": "purple", "青ブレード": "blue"},
    "location": {"ステージ": "stage"},
}


#: `TriggerEvent` keys the bytecode decoder does not read. They are leftovers
#: from the parser's richer event description and were skipped silently on
#: decode, so they are removed from the wire. Mirrors the fields of
#: `core/card/condition.rs::TriggerEvent`; a key added there must be dropped from
#: this set (the pipeline's wire-key check catches a mismatch).
_TRIGGER_EVENT_DEAD_KEYS = frozenset(
    {
        "event_type",
        "position",
        "appearance_source",
        "count",
        "baton_touch",
        "temporal",
        "turn_number",
    }
)


# 「…の中(に|の)ライブカード」 — a per-unit clause that counts only the LIVE cards
# among the cards an effect revealed or looked at. The `の中` anchor is what makes
# this safe: matching the bare string ライブカード would also hit the ZONE name
# 「成功ライブカード置き場」, which appears on 12 other per-unit clauses that count
# any card type.
_REVEALED_LIVE_CARD_RE = re.compile(r"の中(?:に|の)[^、。]{0,40}ライブカード")


def _normalize_wire_enums(node):
    """Rewrite printed Japanese counters to the engine's enum names, in place."""
    for current in iter_dict_nodes(node):
        # An effect is identified by `action`; a residual `type` is the old
        # cost/condition spelling leaking through and is not decoded.
        if "action" in current:
            current.pop("type", None)
        # 「N枚につき」 counts under-member cards when the filter names a member,
        # and hand/live cards otherwise — the same split the engine used to make
        # from the raw counter. Resolve it here so the wire carries the zone.
        #
        # The counter's noun says nothing about WHERE the cards are, so this
        # fallback is only safe when the clause names no zone at all. A clause that
        # names the reveal buffer (「エールにより公開された…」) must say so: deriving
        # its zone from `card_type` alone sent three abilities to the hand or to the
        # under-member stacks, i.e. the count was taken over a set the printed text
        # never mentions, and `PL!-pb2-004-PP`'s extra yell never fired because its
        # handler read the moved-cards pool instead. See docs/FINDINGS.md PUZ.
        clause = current.get("text") or ""
        if current.get("per_unit_type") == "枚":
            if "公開された" in clause:
                current["per_unit_type"] = "revealed_cards"
            else:
                current["per_unit_type"] = (
                    "under_member"
                    if current.get("card_type") == "member_card"
                    else "card"
                )
        # 「…の中(に|の)ライブカード」 restricts the count to live cards. Nothing else
        # sets `card_type` on these clauses, so the count admitted every revealed
        # card — during a yell that is usually a member, which over-granted.
        #
        # The `count("につき") == 1` guard is what keeps this off a SEQUENCE WRAPPER:
        # `PL!-bp3-022-SECL`'s outer node carries both 「メンバー1人につき、1枚公開
        # する」 and 「…の中にあるライブカード1枚につき」, so its text matches the
        # regex while its per-unit counter belongs to the FIRST clause. Stamping
        # `live_card` there would filter stage MEMBERS by live-card and zero the
        # reveal count.
        if (
            current.get("per_unit")
            and not current.get("card_type")
            and clause.count("につき") == 1
            and _REVEALED_LIVE_CARD_RE.search(clause)
        ):
            current["card_type"] = "live_card"
        for field, aliases in _WIRE_ENUM_ALIASES.items():
            value = current.get(field)
            if isinstance(value, str) and value in aliases:
                current[field] = aliases[value]
        # AFTER the alias pass, so the counter is already canonical: the raw 「人」
        # spelling is only rewritten to `member` by the loop above, and checking it
        # first meant this rule never fired.
        #
        # 「自分のステージのメンバーとエールにより公開された自分のメンバーカードの
        # 中にある、名前の異なる…」 counts a UNION of two zones. A single-zone wire
        # shape cannot express that, so the second half was silently dropped and the
        # clause counted the stage alone. See docs/FINDINGS.md PUZ.
        if (
            current.get("per_unit_type") == "member"
            and "ステージ" in clause
            and "公開された" in clause
        ):
            current["per_unit_type"] = "stage_and_revealed_cards"


def _prune_dead_event_keys(event):
    for key in _TRIGGER_EVENT_DEAD_KEYS:
        event.pop(key, None)
    for child in event.get("events") or []:
        if isinstance(child, dict):
            _prune_dead_event_keys(child)


def _dedupe_trigger_event(node):
    """Drop `trigger_event` fields that repeat the owning condition's own field.

    The engine's getters read the flat field first and only fall back to
    `trigger_event`, so an identical copy is dead weight. `type` is exempt: on
    the condition it names the condition variant, on the event the event kind.
    Keys the decoder does not read are pruned as well, including on nested
    `events` entries.
    """
    for current in iter_dict_nodes(node):
        trigger_event = current.get("trigger_event")
        if not isinstance(trigger_event, dict):
            continue
        for key in list(trigger_event):
            if key != "type" and current.get(key) == trigger_event[key]:
                del trigger_event[key]
        _prune_dead_event_keys(trigger_event)


_COST_ACTION_NAMES = frozenset(
    {
        "move_cards",
        "pay_energy",
        "change_state",
        "reveal",
        "place_energy_under_member",
        "sequential_cost",
        "choice_condition",
    }
)


def _normalize_cost_shape(cost, _is_root=True):
    """Rewrite a cost subtree into the SAME shape the engine uses for effects.

    Costs used to be a second dialect (`type` instead of `action`, `zone`
    instead of `source`, `costs`/`options` instead of `actions`, `energy`
    instead of `energy_count`) that `compile_abilities.py` translated at build
    time. Keeping that translation in one place (here, once, over the final
    tree) means the JSON a reader sees is exactly the wire format the decoder
    dispatches on, and the compiler no longer has to special-case costs.
    """
    if not isinstance(cost, dict):
        return
    # P2 fold: formerly the corpus pass `_fix_cost_card_property`. Cost
    # clauses do not run through the condition extractors, so ブレードハート
    # is read straight off the (root) cost text. Root only: the corpus pass
    # never descended into sub-costs.
    if _is_root and not cost.get("card_property"):
        ct = cost.get("text", "") or ""
        if "ブレードハート" in ct:
            cost["card_property"] = "has_blade_heart"
            if "持たない" in ct or "ない" in ct:
                cost["negation"] = True
    t = cost.get("type")
    if "action" not in cost and t in _COST_ACTION_NAMES:
        cost["action"] = t
        del cost["type"]
    if cost.get("action") not in _COST_ACTION_NAMES:
        return
    if "source" not in cost and "zone" in cost:
        cost["source"] = cost["zone"]
    cost.pop("zone", None)
    if "energy_count" not in cost and "energy" in cost:
        cost["energy_count"] = cost["energy"]
    cost.pop("energy", None)
    for list_key in ("costs", "options"):
        if list_key in cost:
            if "actions" not in cost:
                cost["actions"] = cost.pop(list_key)
            else:
                cost.pop(list_key)
    actions = cost.get("actions")
    if isinstance(actions, list):
        for item in actions:
            _normalize_cost_shape(item, _is_root=False)


def _clean(obj):
    """Recursively remove null/false/0/empty fields from dicts/lists."""
    if isinstance(obj, dict):
        return {
            k: _clean(v)
            for k, v in obj.items()
            if v is not None and v is not False and v != [] and v != {} and v != ""
        }
    if isinstance(obj, list):
        cleaned = [_clean(item) for item in obj]
        return [x for x in cleaned if x is not None and x != {}]
    return obj


def _strip_coo_child_optional(effect):
    """conditional_on_optional: the optionality belongs to the CONTAINER (the
    player's may-I choice), not its sub-actions — handlers emit optional=True
    on inner nodes from 「〜してもよい」, and leaving it there makes the engine
    double-prompt. Runs after `_propagate_optional` at parse time, replacing
    the post-parse FIX 3 sweep in the finalization pipeline."""
    if isinstance(effect, dict) and effect.get("action") == "conditional_on_optional":
        for sub_key in ("optional_action", "conditional_action"):
            sub = effect.get(sub_key)
            if isinstance(sub, dict):
                sub.pop("optional", None)
    return effect


def _propagate_ability_cap(effect, text):
    """「この能力では下にあるメンバーカードは3枚までしか数えない」 — the cap
    belongs to the WHOLE ability, not the single action whose clause carried
    the phrase. Only PL!HS-pb1-002-P＋ (村野さやか) uses this form today, but
    the leak is structural: the regex in _fill_per_unit_extras attaches
    max_repeats to whichever action's sub-text happens to contain 「N枚まで」
    (here the heart-gain leg), leaving the sibling cost leg uncapped and
    over-applying past the printed limit.
    """
    m = re.search(r"(\d+)(?:枚|回|つ)?までしか数えない", text or "")
    if not m:
        return effect
    cap = as_int(m.group(1))

    def walk(node):
        if isinstance(node, dict):
            if node.get("per_unit") and node.get("max_repeats") is None:
                node["max_repeats"] = cap
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for item in node:
                walk(item)

    walk(effect)
    return effect


def _propagate_optional(d):
    """Walk the effect tree and set optional=True where text has optional markers."""
    if isinstance(d, dict):
        if d.get("action") and "optional" not in d:
            t = d.get("text", "")
            if t and ("もよい" in t or "てもよい" in t):
                # Skip sub-actions that are gated by a condition (the condition
                # handles the optionality). Also skip sequential/choice containers
                # whose children already propagate optionality.
                if not d.get("condition") and d.get("action") not in (
                    "sequential",
                    "choice",
                    "conditional_on_result",
                    "conditional_on_optional",
                    "conditional_alternative",
                ):
                    d["optional"] = True
        for v in d.values():
            _propagate_optional(v)
    elif isinstance(d, list):
        for item in d:
            _propagate_optional(item)


def _merge_parenthetical(target, parenthetical):
    """Merge extracted parenthetical notes into target dict (handles activation conditions)."""
    if not parenthetical or "parenthetical" in target:
        return
    target["parenthetical"] = parenthetical
    for note in parenthetical:
        # 「(対戦相手のカードの効果でも発動する。)」 — structured stamp so the
        # engine never re-matches JP text at runtime (mirrors
        # watches_ability_resolution).
        if "発動する" in note and "相手" in note:
            target["fires_on_opponent_effects"] = True
        if "起動できる" in note or "発動する" in note:
            # Only parse positional conditions from parenthetical notes
            # (e.g. "センターエリアにいる場合のみ発動できる").
            # Informational notes like "対戦相手のカードの効果でも発動する"
            # are stored in text, not parsed.
            if "センター" in note or "サイド" in note or "エリアにいる場合" in note:
                # Handle "エリアにいる場合のみ" patterns (e.g. "センターエリアにいる場合のみ発動する")
                # where parse_condition returns "custom" because the text has "場合" but
                # no matching handler. Build condition directly for these.
                if "エリアにいる場合" in note:
                    detected_pos = detect_note_positions(note)
                    cond_parsed = {
                        "type": "location_condition",
                        "location": "stage",
                        "position": detected_pos[0] if len(detected_pos) == 1 else None,
                        "text": note,
                    }
                else:
                    cond_parsed = parse_condition(note)
                if _is_real_condition(cond_parsed):
                    target["activation_condition_parsed"] = cond_parsed
            # Detect all mentioned positions
            positions = detect_note_positions(note)
            if len(positions) == 1:
                target["activation_position"] = positions[0]
            elif len(positions) > 1:
                # Multiple positions (e.g. "左サイドエリアか右サイドエリア") → set as
                # comma-separated activation_position.  Also fix the condition_parsed:
                # when parse_condition created position + position_compare (treating it
                # as a cross-comparison), replace those with activation_position so the
                # engine checks "left OR right" rather than "compare left vs right".
                target["activation_position"] = ",".join(sorted(positions))
                if "activation_condition_parsed" in target:
                    acp = target["activation_condition_parsed"]
                    if acp.get("position") or acp.get("position_compare"):
                        del acp["position"]
                        del acp["position_compare"]
                        acp["activation_position"] = target["activation_position"]
                # Remove spurious "position" field when it matches activation_position.
                # The "position" field is a cross-comparison filter (expects single value
                # like "left_side"). When both positions are listed, it should be
                # activation_position instead. Keeping "position" as a comma-separated
                # string causes the engine's can_activate_effect to merge it into the
                # appearance condition, where it breaks the cross-comparison check.
                if target.get("position") == target.get("activation_position"):
                    del target["position"]
            break


# Required field validators per action type.
# Only list fields the engine cannot default: count falls back to
# count_or(1)/dynamic_count/all paths, and modify_required_hearts reads
# value_or_count (value OR count), so requiring "count" there was a false
# positive that drowned the real signals.
_VALIDATORS = {
    "gain_resource": {"required": ["resource"]},
    "move_cards": {"required": ["source", "destination"]},
    "modify_score": {"required": ["operation", "value"]},
    "modify_required_hearts": {"required": ["heart_colors"]},
    "change_state": {"required": ["state_change"]},
}

# Known action names that the Rust engine and bytecode compiler accept.
# Anything not in this set will trigger a warning during extraction.
_KNOWN_ACTIONS = {
    "activate_ability",
    "change_state",
    "choose_target_player",
    "conditional_on_optional",
    "replacement_appear_wait",
    "count_as_multiple",
    "conditional_on_result",
    "discard_until_count",
    "do_nothing",
    "draw_card",
    "draw_until_count",
    "gain_ability",
    "gain_ability_from_source",
    "gain_resource",
    # ver.1.09 (PL!-bp8-023 Snow halation): ActionType::GrantBladeHeart is
    # implemented by execute_grant_blade_heart / dispatch.rs; leaving it out of
    # the whitelist made every extraction print a spurious "Unknown action type".
    "grant_blade_heart",
    "invalidate_ability",
    "look_at",
    "modify_cost",
    "modify_required_hearts",
    "modify_required_hearts_global",
    "modify_score",
    "modify_yell_count",
    "modify_yell_source",
    "move_cards",
    "pay_energy",
    "perform_yell",
    "place_energy_under_member",
    "play_baton_touch",
    "position_change",
    "re_yell",
    "reduce_live_card_set_limit",
    "repeat_procedure",
    "restriction",
    "reveal",
    "reveal_until_live_card",
    "select",
    "select_cards",
    "select_number",
    "set_blade_count",
    "set_blade_type",
    "set_card_identity",
    "set_heart_type",
    "transform_heart_colors",
    "specify_heart_color",
    "suppress_ability_trigger",
    "conditional_alternative",
    # Compound / structural types
    "sequential",
    "choice",
    "look_and_select",
    # Legacy / alias names accepted by the engine
    "draw",
    "look",
    "reveal_effect",
    "modify_required_hearts_success",
    "set_cost",
    "set_cost_to_use",
    "activation_cost",
    "activation_restriction",
    "all_blade_timing",
    "shuffle",
    "custom",
    # Special / internal
    "conditional_optional",
    "set_card_identity_all_regions",
}

# Known condition types that the Rust engine and bytecode compiler accept.
_KNOWN_CONDITIONS = {
    "card_count_condition",
    "location_condition",
    "comparison_condition",
    "group_condition",
    "movement_condition",
    "temporal_condition",
    "appearance_condition",
    "state_condition",
    "energy_state_condition",
    "position_condition",
    "or_condition",
    "and_condition",
    "end_condition",
    "highest_cost_on_stage_condition",
    "state_change_condition",
    "card_blade_condition",
    "all_cost_comparison_condition",
    "ability_filter_condition",
    "has_moved",
    "not_moved",
    "opponent_live_success",
    "no_excess_heart",
    # Compound / structural
    "compound",
    "or_condition",
    # Legacy / alias names
    "both_condition",
    "complex_condition",
    "otherwise_condition",
    "action_success_condition",
    "revealed_condition",
    "member_state",
    "zone_placement_condition",
    "position_change_condition",
    "opponent_choice_condition",
    "any_of_condition",
    "all_revealed_match_heart_color",
    "stage_members_share_heart_colour",
    "score_threshold_condition",
    "choice_condition",
}


def _validate_condition_types(cond, context=""):
    """Recursively validate condition types."""
    if not isinstance(cond, dict):
        return
    ctype = cond.get("type", "")
    if not ctype or ctype not in _KNOWN_CONDITIONS:
        raise ValueError(
            f"Unsupported condition type {ctype!r} in {context or '(root)'}"
        )
    for key in ("cause", "condition"):
        nested = cond.get(key)
        if nested is not None:
            if isinstance(nested, list):
                for sub in nested:
                    _validate_condition_types(sub, context)
            else:
                _validate_condition_types(nested, context)
    for sub in cond.get("conditions", []):
        _validate_condition_types(sub, context)


def _validate_effect(eff, context=""):
    """Check required fields, known action names, and condition types. Non-fatal warnings."""
    import logging

    _log = logging.getLogger("parser")
    if not isinstance(eff, dict):
        return
    action = eff.get("action", eff.get("type", ""))
    if action and action not in _KNOWN_ACTIONS:
        _log.warning("Unknown action type '%s' in %s", action, context or "(root)")

    rules = _VALIDATORS.get(action)
    if rules:
        for field in rules["required"]:
            if field not in eff or eff[field] is None:
                _log.warning(
                    "Action '%s' missing required field '%s' in %s",
                    action,
                    field,
                    context or "(root)",
                )

    cond = eff.get("condition")
    if cond is not None:
        _validate_condition_types(cond, context)
    # Also check alternative_condition, choice_condition
    for cond_key in (
        "alternative_condition",
        "choice_condition",
        "result_condition",
        "activation_condition_parsed",
    ):
        sub_cond = eff.get(cond_key)
        if isinstance(sub_cond, dict):
            _validate_condition_types(sub_cond, context)

    for sub_key in (
        "actions",
        "options",
        "primary_effect",
        "followup_action",
        "optional_action",
        "conditional_action",
        "look_action",
        "select_action",
        "opponent_action",
    ):
        sub = eff.get(sub_key)
        if isinstance(sub, dict):
            _validate_effect(sub, context)
        elif isinstance(sub, list):
            for item in sub:
                _validate_effect(item, context)


def _enrich_effect_type(effect, triggerless=""):
    """Extract heart colors from ability text after parsing.
    This is called by the extraction pipeline (extract_card_abilities.py)
    to patch a parser gap: heart_colors not propagated to conditions."""
    if effect is None:
        return
    heart_colors = _heart_ids_in_order(triggerless)
    # Never patch heart_colors onto a gain_resource effect. Heart-gain colors
    # must come from the parser's multiset logic (one token per granted heart);
    # the full-text heart icons here belong to a CONDITION/requirement clause
    # (e.g. "heart01..06がすべてある場合、ブレードを得る") and would otherwise
    # leak onto the gain.
    if (
        heart_colors
        and "heart_colors" not in effect
        and effect.get("action") != "gain_resource"
    ):
        effect["heart_colors"] = heart_colors
    if "heart_colors" in effect and "condition" in effect:
        cond = effect["condition"]
        if (
            isinstance(cond, dict)
            and cond.get("type") == "location_condition"
            and "heart_colors" not in cond
            and not cond.get("check_self")
        ):
            cond["heart_colors"] = effect["heart_colors"]


def _json_has(obj, pred):
    """Recursively check if any nested dict/list satisfies pred."""
    if isinstance(obj, dict):
        if pred(obj):
            return True
        for v in obj.values():
            if _json_has(v, pred):
                return True
    elif isinstance(obj, list):
        for item in obj:
            if _json_has(item, pred):
                return True
    return False


def _json_has_action(obj, action_str):
    return _json_has(
        obj, lambda d: isinstance(d, dict) and d.get("action") == action_str
    )


def _json_has_field(obj, field, value=None):
    def check(d):
        if not isinstance(d, dict):
            return False
        if field not in d:
            return False
        if value is not None:
            return d[field] == value
        return True

    return _json_has(obj, check)


def _match_in_quotes(text, m):
    """Matched text inside 「」 quotes is probably an ability name, not effect context."""
    start = text.rfind("「", 0, m.start())
    end = text.find("」", m.end())
    return start != -1 and end != -1 and m.start() > start and m.end() < end


def _match_in_parens(text, m):
    """Matched text inside parenthetical clauses ( ... ) is game-rule reminder
    text, not actual card effect. Checks both ASCII and full-width parens."""
    for o, c in [("(", ")"), ("（", "）")]:
        before = text[: m.start()]
        after = text[m.end() :]
        last_open = before.rfind(o)
        if last_open == -1:
            continue
        between = before[last_open + 1 :]
        if c in between:
            continue
        next_close = after.find(c)
        if next_close != -1:
            return True
    return False


def _report_semantic_issue(all_issues, seen_by_rule, rule_name, cards, i, trigger, snippet, desc):
    """Append a semantic issue with per-rule+cards dedup.

    Unifies the dozen copy-pasted `dedup_key` blocks across the structural
    checks and the regex-rule loop below."""
    dedup_key = (rule_name, frozenset(cards) if cards else i)
    if dedup_key not in seen_by_rule:
        seen_by_rule[dedup_key] = True
        all_issues.append((rule_name, cards, trigger, snippet, desc))


def _check_change_state_energy_type(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # change_state: energy needs card_type=energy_card
    if (
        eff.get("action") == "change_state"
        and "エネルギー" in t
        and "メンバー" not in t
    ):
        if eff.get("card_type") != "energy_card":
            all_issues.append(
                (
                    "energy_card_type",
                    cards,
                    trigger,
                    t[
                        max(0, t.find("エネルギー") - 10) : t.find("エネルギー")
                        + 30
                    ],
                    "energy change_state without card_type=energy_card",
                ),
            )


def _check_move_cards_cost_limit(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # move_cards: cost_limit in text but not in effect
    if eff.get("action") == "move_cards" and re.search(r"コスト\d+", t):
        has_cl = (
            eff.get("cost_limit") is not None
            or eff.get("cost_limit_min") is not None
            or eff.get("cost_limit_max") is not None
            or eff.get("cost_limit_operator") is not None
        )
        if not has_cl:
            cond = eff.get("condition") or {}
            has_cl = (
                cond.get("cost_limit") is not None
                or cond.get("cost_limit_min") is not None
                or cond.get("cost_limit_max") is not None
            )
        if not has_cl:
            _report_semantic_issue(
                all_issues,
                seen_by_rule,
                "cost_limit",
                cards,
                i,
                trigger,
                t[max(0, t.find("コスト") - 10) : t.find("コスト") + 30],
                "'コスト' referenced in text but no cost_limit in effect or condition",
            )


def _check_look_select_reveal_hearts(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    # look_and_select: heart_colors on select parent but not on reveal sub-action
    if eff.get("action") == "look_and_select":
        sa = eff.get("select_action")
        if sa and isinstance(sa, dict):
            for act in sa.get("actions", []):
                if (
                    isinstance(act, dict)
                    and act.get("action") == "reveal"
                    and not act.get("heart_colors")
                ):
                    if sa.get("heart_colors"):
                        _report_semantic_issue(
                            all_issues,
                            seen_by_rule,
                            "reveal_heart_colors",
                            cards,
                            i,
                            trigger,
                            t[:60],
                            "heart_colors on select parent but not on reveal sub-action",
                        )


def _check_sequential_sub_patterns(sub, j, acts, cards, i, trigger, all_issues, seen_by_rule):
    if sub.get("action") in ("specify_heart_color", "reveal"):
        if sub.get("group_names"):
            dedup_key = (
                f"leaked_group_names[{j}]",
                frozenset(cards) if cards else i,
            )
            if dedup_key not in seen_by_rule:
                seen_by_rule[dedup_key] = True
                all_issues.append(
                    (
                        "leaked_group_names",
                        cards,
                        trigger,
                        f"[{j}] action={sub['action']} group_names={sub['group_names']}",
                        f"sub-action '{sub['action']}' has leaked group_names={sub['group_names']}",
                    ),
                )
    if sub.get("action") == "select_cards" and sub.get("discard_remaining"):
        for k in range(j + 1, len(acts)):
            if (
                isinstance(acts[k], dict)
                and acts[k].get("action") == "move_cards"
            ):
                dedup_key = (
                    f"discard_remaining_conflict[{j},{k}]",
                    frozenset(cards) if cards else i,
                )
                if dedup_key not in seen_by_rule:
                    seen_by_rule[dedup_key] = True
                    all_issues.append(
                        (
                            "discard_remaining_conflict",
                            cards,
                            trigger,
                            f"[{j}] select_cards discard_remaining + [{k}] move_cards",
                            f"select_cards with discard_remaining=True conflicts with explicit move_cards at [{k}]",
                        ),
                    )
                    break
    if sub.get("condition") and j > 0:
        prev = acts[j - 1]
        if isinstance(prev, dict) and prev.get("condition"):
            prev_text = prev["condition"].get("text")
            cur_text = sub["condition"].get("text")
            if prev_text and cur_text and prev_text == cur_text:
                if not sub["condition"].get("cache"):
                    # shared_condition_no_cache is an optimization hint, not a correctness issue
                    pass


def _check_sequential_patterns(eff, cards, i, trigger, all_issues, seen_by_rule):
    # Structural validation: sequential action patterns
    if eff.get("action") == "sequential":
        acts = eff.get("actions", [])
        for j, sub in enumerate(acts):
            if not isinstance(sub, dict):
                continue
            _check_sequential_sub_patterns(sub, j, acts, cards, i, trigger, all_issues, seen_by_rule)


def _check_structural_semantics(eff, t, cards, i, trigger, all_issues, seen_by_rule):
    """Non-regex structural checks for one ability entry.

    The dispatcher for every structural check, so adding one is a line here
    rather than a fourth argument list to remember at the call site.
    """
    _check_change_state_energy_type(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_move_cards_cost_limit(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_look_select_reveal_hearts(eff, t, cards, i, trigger, all_issues, seen_by_rule)
    _check_sequential_patterns(eff, cards, i, trigger, all_issues, seen_by_rule)


class SemanticRule(NamedTuple):
    """One "did the parser actually handle this phrase?" check.

    `pattern` matches the ability text; a hit outside quotes and parentheses is
    a candidate mechanic. `handled` receives (ability_entry, effect) and returns
    True when the parsed JSON already represents it — False is the reportable
    case, and means the phrase survived parsing with nothing standing for it.
    """

    name: str
    pattern: str
    handled: Callable[[dict, dict], bool]
    description: str


def _validate_semantic(abilities):
    """Validate parsed JSON against text patterns to find missing mechanics.

    Returns a list of issues: (rule_name, cards, trigger, snippet, desc).
    """
    # The rules are grouped by what they are about rather than by where the
    # phrase sits in the text, so a mechanic can be found by its family. The
    # order of this tuple does not affect the report: _print_semantic_report
    # groups hits by rule name and prints in its own priority order.
    RULES: Tuple[SemanticRule, ...] = (
        # ═══ Counting, selection and repetition ═══
        # Scaling sense only ("…1枚/1人/1つにつき"); "各グループ名につき" is
        # per-group selection inside look_and_select, not a count multiplier.
        SemanticRule(
            "per_unit",
            r"[枚人つ個]につき",
            lambda e, eff: _json_has_field(eff, "per_unit", True)
            or _json_has_field(eff, "dynamic_count")
            or _json_has_field(eff, "type", "dynamic_count"),
            "Per-unit scaling (につき) but no per_unit/dynamic_count structure",
        ),
        SemanticRule(
            "select_number",
            r"(数を選ん|[数数字]を[選選え])",
            lambda e, eff: _json_has_action(eff, "select_number")
            or _json_has_field(eff, "action", "select"),
            "Text says 'choose a number' but no select_number action found",
        ),
        SemanticRule(
            "distinct_name",
            r"(カード名の異なる|カード名が異なる|名前の異なる|名前が異なる|異なるカード名)",
            # 「名前の異なる」 frequently modifies the COST, not the effect:
            # PL!-pb2-018-P＋ 矢澤にこ is
            # 「手札の名前の異なる『BiBi』のメンバーカードを3枚控え室に置いてもよい：…」 — the
            # `distinct: "card_name"` lives on the cost node and the effect is the 「…」 that
            # follows. Reading only the effect reported a missing mechanic that was in fact
            # expressed (and unenforced) on the cost.
            lambda e, eff: _json_has_field(eff, "distinct", "card_name")
            or _json_has_field(e.get("cost") or {}, "distinct", "card_name")
            # 「このメンバーと名前の異なる」 is satisfied by naming the source
            # instead of the set (Q281/Q282 米女メイ): copies count, same-name
            # cards do not. See _REFERENCE_NAME_MARKERS.
            or _json_has_field(eff, "exclude_by_name_source", "activating_card")
            or _json_has_field(
                e.get("cost") or {}, "exclude_by_name_source", "activating_card"
            ),
            "Distinct card names required but no distinct field on the effect or cost",
        ),
        SemanticRule(
            "reveal_until",
            r"(公開するまで|まで公開し続け|現れるまで)",
            lambda e, eff: _json_has_action(eff, "reveal_until_live_card")
            or _json_has_action(eff, "reveal_until_chosen_card"),
            "Reveal until condition but no reveal_until action",
        ),
        SemanticRule(
            "repeat_procedure",
            r"(繰り返す|まで繰り返|もう一度行う|再度)",
            lambda e, eff: _json_has_action(eff, "repeat_procedure")
            or _json_has_field(eff, "repeat_limit"),
            "Repeat/loop described but no repeat_procedure or repeat_limit",
        ),
        SemanticRule(
            "discard_until",
            r"(枚になるまで.*捨て|枚になるまで.*トラッシュ|枚になるまで.*墓地|になるまで捨て|になるまでトラッシュ)",
            lambda e, eff: _json_has_action(eff, "discard_until_count"),
            "Discard until hand size but no discard_until_count",
        ),
        SemanticRule(
            "draw_until_hand",
            r"(枚になるまで|になるまで)",
            lambda e, eff: _json_has_action(eff, "draw_until_count")
            or _json_has_action(eff, "discard_until_count"),
            "Until-hand-size action but no draw_until_count or discard_until_count",
        ),
        SemanticRule(
            "multiple_targets",
            r"(?:枚|人|体)(?:まで|.{0,15}?まで)",
            lambda e, eff: _json_has_field(eff, "multiple_targets")
            or _json_has_field(eff, "max")
            or _json_has_field(eff, "count")
            or _json_has_field(e.get("condition", {}), "operator")
            or _json_has_field(e.get("cost", {}), "max")
            or _json_has_field(e.get("cost", {}), "count"),
            "Multiple target count but no multiple_targets or max/count field",
        ),
        # ═══ Cost and payment ═══
        SemanticRule(
            "pay_energy_cost",
            r"(エネルギーを.*支払|エネルギー.*払う)",
            lambda e, eff: _json_has_action(eff, "pay_energy"),
            "Pay energy described but no pay_energy action",
        ),
        SemanticRule(
            "set_cost",
            r"(コストを.*変更|コストを.*増や|コストを.*減ら|コスト.*変え|支払うコスト)",
            lambda e, eff: _json_has_action(eff, "set_cost")
            or _json_has_action(eff, "modify_cost"),
            "Cost modification but no set_cost or modify_cost",
        ),
        SemanticRule(
            "state_change",
            r"(ウェイト|レスト|スタンド)(状態)?(にす|にで)(る|き)",
            lambda e, eff: _json_has_field(eff, "state_change")
            or _json_has_field(e.get("cost", {}), "state_change"),
            "State change described but no state_change field",
        ),
        SemanticRule(
            "shuffle",
            r"(シャッフルする|シャッフルして)",
            lambda e, eff: _json_has_action(eff, "shuffle")
            or _json_has_field(eff, "shuffle")
            or _json_has_field(e.get("cost", {}), "shuffle"),
            "Shuffle described but no shuffle action or flag",
        ),
        # ═══ Restrictions and negation ═══
        SemanticRule(
            "cannot_restriction",
            r"できない",
            lambda e, eff: _json_has_field(eff, "restriction_type")
            or _json_has_field(eff, "negation")
            or _json_has_field(eff, "conditional_negation")
            or _json_has_action(eff, "restriction"),
            "できない but no restriction/negation structure",
        ),
        SemanticRule(
            "restriction",
            r"(?<!支払)(?:ことが|を)?できない",
            lambda e, eff: _json_has_action(eff, "restriction")
            or _json_has_field(eff, "max_repeats"),
            "Restriction/cannot described but no restriction action or max_repeats",
        ),
        SemanticRule(
            "conditional_alt",
            r"(なかった場合|なければ|ない場合|なけれ|以外の場合)",
            lambda e, eff: _json_has_action(eff, "conditional_alternative")
            or _json_has_action(eff, "conditional_on_result")
            or _json_has_action(eff, "conditional_on_optional")
            or _json_has_field(eff, "negation")
            or _json_has_action(eff, "choice")
            or _json_has_field(
                (e.get("effect") or {}).get("condition") or {}, "operator"
            )
            or _json_has_field(eff, "no_excess_heart")
            or _json_has_action(eff, "position_change")
            or _json_has_field(eff, "otherwise_condition")
            # 「～の中にその色のハートがない場合」 is a negative CONDITION,
            # not a fallback action. 優木せつ菜 (PL!N-bp8-019-N) encodes it in a
            # nested compound condition inside a sequential step, so the old
            # top-level-only `condition.operator` probe missed it and reported
            # a phantom conditional_alternative regression.
            or _json_has_field(eff, "no_heart_color_from_choice")
            or _json_has_field(eff, "conditional_negation"),
            "Fallback/alternative (if not) but no conditional_alternative",
        ),
        SemanticRule(
            "invalidate_ability",
            r"(無効|発動しな|発動を防|無効にす|能力を.*失)",
            lambda e, eff: _json_has_action(eff, "invalidate_ability")
            or _json_has_action(eff, "suppress_ability_trigger"),
            "Ability nullification but no invalidate_ability or suppress_ability_trigger",
        ),
        # ═══ Card movement and zones ═══
        SemanticRule(
            "under_member",
            r"(?:この)?メンバーの下(?:に置|にあ|から|に置かれ)",
            lambda e, eff: _json_has_field(eff, "source", "under_member")
            or _json_has_field(eff, "destination", "under_member")
            or _json_has_action(eff, "place_energy_under_member")
            or _json_has_field(eff, "per_unit_source", "under_member")
            or _json_has_field(eff, "location", "under_member")
            or _json_has_field(eff, "source_location", "under_member")
            or _json_has_field(e.get("cost", {}), "destination", "under_member")
            or _json_has_field(e.get("cost", {}), "location", "under_member"),
            "Under-member operation but no under_member source/destination",
        ),
        SemanticRule(
            "energy_deck_to_zone",
            r"(エネルギー置き場|エネルギーデッキ)",
            lambda e, eff: _json_has_field(eff, "source", "energy_deck")
            or _json_has_field(eff, "destination", "energy_zone")
            or _json_has_field(eff, "destination", "energy_deck")
            or _json_has_action(eff, "place_energy_under_member")
            # Costs discriminate on `action`, never on `type` (289/289 of the
            # corpus). This branch used to test `cost["type"]`, so it could not
            # match anything and the 5 abilities whose ONLY energy-zone reference
            # is the activation cost (PL!N-bp5-012/-008, -bp7-004/-010,
            # -pb1-011) were reported as regressions on every run.
            or _json_has_action(e.get("cost", {}), "place_energy_under_member")
            or _json_has_field(e.get("cost", {}), "destination", "energy_deck")
            or _json_has_field(e.get("cost", {}), "source", "energy_zone")
            or _json_has_field(
                (e.get("effect") or {}).get("condition") or {},
                "location",
                "energy_zone",
            )
            # ver.1.09 (PL!N-bp8-005-P): a per-card cost aura scaled by the
            # ENERGY DECK encodes the zone as per_unit_location, not as a
            # source/destination. The engine reads it in compute_play_cost.
            or _json_has_field(eff, "per_unit_location", "energy_deck")
            or _json_has_field(eff, "per_unit_location", "energy_zone"),
            "Energy deck/zone operation but no energy_deck/energy_zone field",
        ),
        SemanticRule(
            "placement_order",
            r"(好きな順番|任意の順番|好きな順序|任意の順|好きな順)",
            lambda e, eff: _json_has_field(eff, "placement_order")
            or _json_has_field(e.get("cost", {}), "placement_order"),
            "Any-order placement but no placement_order field",
        ),
        # Energy returned to the energy deck must come from the zone. Covers both
        # effect moves and activation costs (エネルギーN枚を…デッキに置く：).
        # Engine defaults an empty source to discard, which never holds energy,
        # so a missing source makes the move silently no-op.
        SemanticRule(
            "energy_to_deck_source",
            r"エネルギー\d*枚をエネルギーデッキに置",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("action") == "move_cards"
                and d.get("destination") == "energy_deck"
                and bool(d.get("source")),
            )
            or _json_has(
                e.get("cost") or {},
                lambda d: isinstance(d, dict)
                and d.get("destination") == "energy_deck"
                and bool(d.get("source")),
            ),
            "Energy-to-energy-deck move but move/cost has no source "
            "(engine defaults empty source to discard, which never holds energy)",
        ),
        SemanticRule(
            "replacement_destination",
            r"成功ライブカード置き場に置く場合、代わりに",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("action") == "move_cards"
                and d.get("destination") == "success_live_zone",
            ),
            "Replacement effect but alternative move has no "
            "destination=success_live_zone",
        ),
        SemanticRule(
            "or_location",
            r"(?:成功)?ライブカード置き場(?:か(?!ら)|又は)",
            # Search the WHOLE condition tree, not just the top level. A 「AかB」 zone
            # clause is very often one leg of an AND — PL!-pb2-038-L 嵐のなかの恋だから is
            # 「このカードが自分のライブカード置き場か成功ライブカード置き場にあり、**かつ**
            # 自分のステージに2人の『μ's』のメンバーがいる場合」 — so the `locations` array
            # lives on a sub-condition and a top-level-only read reports a false positive.
            lambda e, eff: _json_has(
                eff.get("condition") or {},
                lambda d: isinstance(d, dict)
                and isinstance(d.get("locations"), list)
                and len(d["locations"]) >= 2,
            ),
            "OR location pattern but fewer than 2 locations anywhere in the condition",
        ),
        # ═══ Types, identity and conversion ═══
        SemanticRule(
            "blade_type",
            r"ブレード(?:として扱|とみな|treat)",
            lambda e, eff: _json_has_action(eff, "set_blade_type"),
            "Blade type conversion but no set_blade_type",
        ),
        SemanticRule(
            "heart_type",
            r"ハート(?:として扱|とみな|treat)",
            lambda e, eff: _json_has_action(eff, "set_heart_type")
            or _json_has_action(eff, "all_blade_timing"),
            "Heart type conversion but no set_heart_type",
        ),
        SemanticRule(
            "card_identity",
            r"(としても扱|として扱う|同一として扱|として見な)",
            # `count_as_multiple` is the correct mechanic for 「このカードは2枚として扱う」 —
            # it states the counting weight AND the card set it weights, where
            # `set_card_identity` would only swap group/heart identity. PL!-pb2-041-L
            # 春情ロマンティック parses to `count_as_multiple` with
            # `counted_by: ["lily white"]`, which is strictly more precise than the
            # alternative, so demanding `set_card_identity` here reports a false positive.
            lambda e, eff: _json_has_action(eff, "set_card_identity")
            or _json_has_action(eff, "all_blade_timing")
            or _json_has_action(eff, "set_heart_type")
            or _json_has_action(eff, "count_as_multiple"),
            "Card identity/card name treated as but no set_card_identity/count_as_multiple",
        ),
        SemanticRule(
            "all_blade",
            r"(ALLブレード|全てのブレード|任意の色のブレード|ALL blade)",
            lambda e, eff: _json_has_field(eff, "all_blade_timing")
            or _json_has_action(eff, "all_blade_timing")
            or _json_has_action(eff, "set_blade_type")
            or _json_has_field(eff, "card_property", "has_all_blade"),
            "ALL blade / any-color handling but no all_blade_timing",
        ),
        SemanticRule(
            "baton_touch",
            r"バトンタッチして登場",
            lambda e, eff: _json_has_field(eff, "baton_touch_trigger")
            or _json_has_field(eff, "baton_touch_source"),
            "Baton touch but no baton_touch_trigger or baton_touch_source",
        ),
        SemanticRule(
            "non_stackable",
            r"重複しない",
            lambda e, eff: _json_has_field(eff, "non_stackable"),
            "Non-stackable described but no non_stackable flag",
        ),
        # ═══ Card properties and filters ═══
        SemanticRule(
            "card_property",
            r"(ブレードハートを持|ブレードハートがない|スコアを持つ)",
            lambda e, eff: _json_has_field(eff, "card_property")
            or _json_has_field(e.get("cost", {}), "card_property")
            # ver.1.09 (PL!-bp8-023 Snow halation): a GRANT of a blade heart
            # is encoded as blade_type, not as a card_property filter. The
            # engine's execute_grant_blade_heart consumes it at yell time.
            or _json_has_field(eff, "blade_type"),
            "Card property (blade heart / score icon) but no card_property field",
        ),
        SemanticRule(
            "same_name",
            r"同じ名前",
            lambda e, eff: _json_has_field(eff, "same_name")
            or _json_has_field(eff.get("condition", {}), "same_name"),
            "Same name required but no same_name field",
        ),
        SemanticRule(
            "heart_content",
            rf"必要ハートに含まれる{HEART_ICON}が\d+",
            lambda e, eff: _json_has_field(eff, "heart_colors")
            and _json_has_field(eff, "count"),
            "Heart content pattern but missing heart_colors or count",
        ),
        SemanticRule(
            "exclude_self",
            r"(自分以外|自身以外|このカード以外|このメンバー以外|自分を除く)",
            lambda e, eff: _json_has_field(eff, "exclude_self")
            or _json_has_field(e.get("cost", {}), "exclude_self"),
            "Exclude self described but no exclude_self field",
        ),
        # ═══ Targeting, choice and turn state ═══
        SemanticRule(
            "both_targets",
            r"(お互い|両プレイヤー|相手と自分(?!の)|自分と相手(?!の)|両方(?!(?:とも|ある)))",
            lambda e, eff: _json_has_field(eff, "target", "both")
            or _json_has_field(eff, "comparison_target"),
            "Both players affected but no target='both'",
        ),
        SemanticRule(
            "opponent_choice",
            r"相手[はが].*[選選え]ぶ",
            lambda e, eff: _json_has_field(eff, "action_by", "opponent"),
            "Opponent chooses but no action_by: opponent",
        ),
        SemanticRule(
            "additional_yell",
            r"(追加で.*エール|エール.*追加|もう一度.*エール|さらに.*エール|追エール)",
            lambda e, eff: _json_has_action(eff, "perform_yell")
            or _json_has_action(eff, "re_yell")
            or _json_has_action(eff, "modify_yell_count"),
            "Additional Yell but no perform_yell or re_yell",
        ),
        SemanticRule(
            "per_group",
            r"各グループ",
            lambda e, eff: _json_has_field(eff, "per_group")
            or _json_has_field(eff, "per_group_count")
            or _json_has_field(eff, "per_unit_type"),
            "Per-group described but no per_group/per_group_count/per_unit_type field",
        ),
        SemanticRule(
            "look_at",
            r"(見てもよい|見ることができる|(?<!必要ハートを)確認する)",
            lambda e, eff: _json_has_action(eff, "look_at"),
            "Look at cards described but no look_at action",
        ),
        SemanticRule(
            "lose_resource",
            r"失う",
            lambda e, eff: _json_has_field(eff, "sign", "negative"),
            "Lose resource described but no sign: negative",
        ),
        # "ALL of the antecedent cards match" is either the moved set
        # (source=preceding_moved) or, when the preceding step REVEALED them,
        # the reveal pool (location=revealed_cards). Both use operator "=".
        SemanticRule(
            "all_preceding_match",
            r"それらがすべて",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and d.get("operator") == "="
                and (
                    (
                        d.get("type") == "card_count_condition"
                        and (
                            d.get("source") == "preceding_moved"
                            or d.get("location") == "revealed_cards"
                        )
                    )
                    # PL!S-pb2-020-N: 「それらがすべて同じユニット名を
                    # 持つカード」 is a comparison_condition over the
                    # preceding moved batch (distinct-unit count == 1).
                    or (
                        d.get("type") == "comparison_condition"
                        and d.get("source") == "preceding_moved"
                        and d.get("same_unit_name") is True
                    )
                ),
            ),
            "'それらがすべて' (all preceding cards match) but no "
            "card_count_condition with source=preceding_moved or "
            "location=revealed_cards + operator='='",
        ),
        # Engine evaluates temporal=this_turn + location=deck as
        # deck_refreshed_this_turn — anything else loses the mechanic.
        SemanticRule(
            "refresh_condition",
            r"リフレッシュし(?:ていた|た)場合",
            lambda e, eff: _json_has(
                eff.get("condition") or {},
                lambda d: isinstance(d, dict)
                and d.get("location") == "deck"
                and d.get("temporal") == "this_turn",
            ),
            "Deck-refresh condition but condition is not "
            "{location: deck, temporal: this_turn}",
        ),
        SemanticRule(
            "exact_count",
            r"ちょうど\d+(人|枚|つ)",
            lambda e, eff: _json_has(
                eff,
                lambda d: isinstance(d, dict)
                and (
                    (
                        d.get("operator") in ("=", "==")
                        and d.get("count") is not None
                    )
                    # blade-count filters encode ちょうど as blade_limit + "=="
                    or d.get("blade_limit_operator") in ("=", "==")
                ),
            ),
            "'ちょうどN' (exactly N) but no condition with operator '='",
        ),
        # 「この効果ではライブの合計スコアは０未満にならない」 → represented as
        # score_floor:0 / effect_constraint:"min:0" on the parent and on each
        # modify_score child.
        SemanticRule(
            "effect_self_clamp",
            r"この効果では.{0,20}ない",
            lambda e, eff: _json_has_field(eff, "score_floor", 0)
            or _json_has_field(eff, "effect_constraint", "min:0"),
            "Self-referential effect clamp (この効果では…) has no structural representation",
        ),
    )

    seen_by_rule = {}  # rule_name -> set of frozenset(cards)
    all_issues = []  # (rule_name, cards, trigger, snippet, desc)

    for i, entry in enumerate(abilities):
        t = entry.get("triggerless_text", "") or entry.get("full_text", "")
        eff = entry.get("effect") or {}
        if not t or not isinstance(eff, dict):
            continue
        cards = entry.get("cards", [])
        trigger = entry.get("triggers", "")

        for rule in RULES:
            for m in re.finditer(rule.pattern, t):
                # Skip matches inside quoted ability names (「」) — those are text
                # references, not actual mechanic descriptions.
                if _match_in_quotes(t, m):
                    continue
                # Skip matches inside parenthetical clauses ( ) / （） — those
                # are game-rule reminder text, not card effect descriptions.
                if _match_in_parens(t, m):
                    continue
                # Report the phrase only when the JSON has nothing standing for it.
                if not rule.handled(entry, eff):
                    start = max(0, m.start() - 20)
                    end = min(len(t), m.end() + 30)
                    _report_semantic_issue(
                        all_issues,
                        seen_by_rule,
                        rule.name,
                        cards,
                        i,
                        trigger,
                        t[start:end],
                        rule.description,
                    )

        # ─── Structural checks (not regex-based) ─────────────────────────
        _check_structural_semantics(eff, t, cards, i, trigger, all_issues, seen_by_rule)

    _print_semantic_report(all_issues, len(abilities))
    return all_issues


def _print_semantic_report(all_issues, total_abilities):
    """Print the grouped missing-mechanics report. Extracted from
    `_validate_semantic` so the validator reads as collect → report."""
    # Group by rule
    by_rule = {}
    for r in all_issues:
        by_rule.setdefault(r[0], []).append(r)

    print("=" * 80)
    print("MISSING MECHANICS ANALYSIS")
    print("=" * 80)
    print(f"\nTotal abilities checked: {total_abilities}")
    print(f"Total mismatches found: {len(all_issues)}")
    print(f"Unique rule types triggered: {len(by_rule)}")
    print()

    priority_order = [
        "select_number",
        "distinct_name",
        "opponent_choice",
        "reveal_until",
        "repeat_procedure",
        "discard_until",
        "draw_until_hand",
        "additional_yell",
        "under_member",
        "baton_touch",
        "non_stackable",
        "placement_order",
        "multiple_targets",
        "energy_deck_to_zone",
        "conditional_alt",
        "both_targets",
        "blade_type",
        "set_cost",
        "heart_type",
        "card_identity",
        "invalidate_ability",
        "exclude_self",
        "pay_energy_cost",
        "all_blade",
        "energy_card_type",
        "cost_limit",
        "shuffle",
        "restriction",
        "look_at",
        "per_group",
        "lose_resource",
        "same_name",
        "card_property",
        "reveal_heart_colors",
        "leaked_group_names",
        "discard_remaining_conflict",
    ]

    SEP = "-" * 60
    listed = set(priority_order)

    # Priority rules first, in the order above; anything that triggered but is
    # not listed follows, sorted by name. The two groups differ only in how
    # many example cards they show, so they print through one path.
    ordered = [(name, 10) for name in priority_order if name in by_rule]
    ordered += [(name, 5) for name in sorted(by_rule) if name not in listed]

    for rule_name, sample_size in ordered:
        entries = by_rule[rule_name]
        print(f"\n{SEP}")
        print(f">> {rule_name}  ({len(entries)} abilities)")
        print(f"   {entries[0][4]}")
        print(SEP)
        for _, cards, trigger, snippet, _ in entries[:sample_size]:
            card_str = cards[0] if cards else "(no card)"
            print(f"\n  CARD: {card_str}")
            if trigger:
                print(f"  TRIGGER: {trigger}")
            print(f"  TEXT: ...{snippet}...")

    print(f"\n\n{'=' * 80}")
    print("END OF MISSING MECHANICS REPORT")
    print(f"{'=' * 80}")

    print(f"  Validation complete: {len(all_issues)} issues found")


def _list_rules() -> None:
    """Dump every registered rule across all four parse layers. Useful for
    seeing the whole phrase → shape mapping at once."""
    from parser_rules import _ACTION_RULES  # deferred circular import (see parse_action)
    sep = "=" * 80
    print(sep)
    print("ACTION RULES  (_ACTION_RULES — first match wins, so LIST ORDER is the priority)")
    print(sep)
    for i, entry in enumerate(_ACTION_RULES):
        desc = (
            f"name={entry.name!r} match={entry.match!r} "
            f"match_any={entry.match_any} action={entry.action!r}"
        )
        print(f"  {i:3}  {desc}")
    print(sep)
    print("COST HANDLERS  (_COST_HANDLERS — order = priority)")
    print(sep)
    for i, h in enumerate(_COST_HANDLERS):
        print(f"  {i:3}  {getattr(h, '__name__', h)}")
    print(sep)
    print("EFFECT RULES  (_effect_registry — EFFECTIVE dispatch order, first match wins)")
    print(sep)
    for i, (_p, name, _r) in enumerate(_effect_registry.sorted_handlers()):
        rule = _r
        detail = (
            f"match={getattr(rule, 'match', None)!r} "
            f"match_any={getattr(rule, 'match_any', None)} "
            f"action={getattr(rule, 'action', None)!r}"
        )
        print(f"  {i:3}  {name:34} {detail}")
    print(sep)
    print("CONDITION RULES  (_condition_registry — EFFECTIVE dispatch order, first match wins)")
    print(sep)
    for i, (_p, name, rule) in enumerate(_condition_registry.sorted_handlers()):
        print(
            f"  {i:3}  {name:34} tier={getattr(rule, 'tier', 0)} "
            f"{getattr(getattr(rule, 'handler', None), '__name__', rule)}"
        )


# NOTE (P3): `_ACTION_RULES` is imported lazily inside `parse_action` /
# `_list_rules` (call time), not at module top or bottom. parser_rules
# imports helpers from this module at its top, so any module-level import
# here either fails (top: names not yet defined) or imposes a fragile
# bottom-of-file ordering covenant (the old arrangement).

if __name__ == "__main__":
    if "--list-rules" in sys.argv:
        _list_rules()
        sys.exit(0)
    from extract_card_abilities import main

    main()
