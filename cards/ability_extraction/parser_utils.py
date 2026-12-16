"""
Parser utilities for ability extraction.
This module contains pure utility functions for text processing, regex extraction,
pattern lists, and normalization used across the parsing pipeline.
Single owner for shared field/position helpers and the parser's field context.
"""

import re
import inspect
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple, Callable

# A6: swallowed parse errors (rule guards / specialized OR helpers that
# trip on a missing key) used to vanish silently. They still degrade to
# "no match" by design, but every occurrence is now counted here and the
# extractor prints the totals — a rising count is a visible regression
# signal instead of a plausible wrong parse.
_SWALLOWED_PARSE_ERRORS: Dict[str, int] = {}


def note_swallowed_parse_error(site: str) -> None:
    _SWALLOWED_PARSE_ERRORS[site] = _SWALLOWED_PARSE_ERRORS.get(site, 0) + 1


def swallowed_parse_error_counts() -> Dict[str, int]:
    return dict(_SWALLOWED_PARSE_ERRORS)

# Precompiled regex patterns for performance
#
# The counters card text counts with, in priority order: a text carrying both
# "3枚" and "2人" answers 枚, so this order IS the extract_count contract.
# parser_fields.extract_max reads the same list to recognise the "up to N"
# form, which is why the suffix characters are spelled exactly once.
COUNT_SUFFIXES = ("枚", "人", "つ", "個")  # 枚 cards, 人 members, つ counters, 個 items
COUNT_PATTERN, PEOPLE_PATTERN, COUNTER_PATTERN, ITEM_PATTERN = (
    re.compile(rf"(\d+){suffix}") for suffix in COUNT_SUFFIXES
)
GROUP_PATTERN = re.compile(r"『(.+?)』")
QUOTED_NAME_PATTERN = re.compile(r"「(.+?)」")

# Max split count for the clause separators (CHOICE_MARKER, DURATION_MARKER,
# "、相手は、", "その後、", "か、"). Every use splits on a first-occurrence
# clause delimiter, so this is always 1 — it lives here so parser.py and
# cost_parser.py cannot drift into disagreeing about the delimiter contract.
SPLIT_LIMIT = 1

# Duration prefixes (moved from parser.py, P3 extraction — the one place a
# duration phrase is spelled; parser.py and parser_corpus.py both read it).
DURATION_PREFIX_MAP = {
    "ライブ終了時まで": "live_end",
    "ライブ終了まで": "live_end",
    "このターンの間": "this_turn",
    "このライブの間": "live_end",
    "ターン終了時まで": "this_turn",
    "そのターンの間": "this_turn",
}

# ======================================================================
# HEART ICON VOCABULARY (one definition, used by every heart scan)
# ======================================================================
# A heart colour reaches the parser in three renderings:
#   {{heart_03.png|heart03}}   card-data form (underscore before the id)
#   {{heart03.png|heart03}}    icon form
#   heart_03                   the bare card-data id
# These patterns are the only place any of that is spelled, so a rendering
# change is a one-line edit rather than a sweep through two dozen ad-hoc
# regexes. They live here rather than in parser.py because the shared
# helpers below need them too.
#
# HEART_ICON       matches a rendered icon, capturing nothing
# HEART_ICON_ID    matches a rendered icon, capturing the colour number
# HEART_ICON_PAIR  matches a rendered icon, capturing both halves of the name
# HEART_REF        the `heart_NN` id on its own, capturing the colour number
# HEART_HAS_REF    the same, capturing nothing (a presence test)
# HEART_LABEL      the `|heartNN}` label half of a rendered icon
HEART_ICON = r"\{\{heart_?\d+\.png\|heart\d+\}\}"
HEART_ICON_ID = r"\{\{heart_?(\d+)\.png\|heart\d+\}\}"
HEART_ICON_PAIR = r"\{\{heart_(\d+)\.png\|heart(\d+)\}\}"
HEART_REF = r"heart_(\d+)"
HEART_HAS_REF = r"heart_\d+"
# The label half of a rendered icon: the `|heart03}` that names the colour.
HEART_LABEL = r"\|(heart\d+)\}"


def heart_id(number: str) -> str:
    """Canonical `heartNN` id for a heart-colour number captured by one of the
    HEART_* patterns above.

    The captured number comes from an icon FILENAME (`heart3.png`) while the
    engine's ids are zero-padded (`heart03`). Two call sites forgot the padding
    and emitted `heart3`, which `HeartColor::from_str` does not recognise — it
    falls through to `Heart00`, so a heart requirement silently became
    colourless. Every site must go through this.
    """
    return f"heart{number.zfill(2)}"


# ======================================================================
# RESOURCE ICON VOCABULARY (one definition, used by every icon scan)
# ======================================================================
# The icons card text writes a cost or a resource with. Whether a phrase names
# or counts a resource is a vocabulary question, so the templates live here
# once rather than being spelled out at every call site.
BLADE_ICON = "{{icon_blade.png|ブレード}}"
ENERGY_ICON = "{{icon_energy.png|E}}"
ALL_HEART_ICON = "{{icon_all.png|ハート}}"
SCORE_ICON = "{{icon_score.png|スコア}}"
ALL_BLADE_ICON = "{{icon_b_all.png|ALLブレード}}"
HAS_ALL_BLADE_ICON = f"{ALL_BLADE_ICON}を持つ"
DRAW_ICON = "{{icon_draw.png|ドロー}}"

# The same icons as match patterns, for the few scans that need a regex rather
# than a substring test.
BLADE_ICON_RE = r"\{\{icon_blade\.png\|ブレード\}\}"
BLADE_ICON_HELD_RE = re.compile(r"{{icon_blade\.png\|ブレード}}[^得]*持つ")

# Inline blade-HEART icons: `{{blade_heart03.png|b_heart03}}`. The API switched the
# three blade-recolour lives (PL!N-bp4-025-L, PL!SP-bp4-023-L/-SRL) from the
# literal `[青ブレード]` spelling to these icons, which made the recolour rule
# stop matching and cost PL!N-bp4-025-L half its ability.
#
# The index is NOT the blade-heart palette (`scrape_expansion.BLADE_HEART_IDX`,
# 桃赤黄緑青紫) — it is the BASE heart palette (桃緑青赤黄紫), the same ordering
# `heart03.png` uses. Verified against the pre-iconisation text of all three
# cards: base ordering reproduces the old colour list and target exactly
# (PL!N-bp4-025-L lists 桃赤黄緑紫 and turns them 青), the blade ordering does
# not. Do not "unify" this table with BLADE_HEART_IDX.
BLADE_HEART_ICON_RE = re.compile(r"\{\{blade_heart0(\d)\.png\|b_heart0\d\}\}")
BLADE_HEART_ICON_COLOUR = {
    "1": "桃",
    "2": "緑",
    "3": "青",
    "4": "赤",
    "5": "黄",
    "6": "紫",
    # ver.1.09 adds the 橙 blade heart. The upstream icon index for it is 08;
    # it is outside the old six-colour base palette, so keep it explicit here
    # rather than pretending it has a position in that ordering.
    "8": "橙",
}

# 「{{icon_score.png|スコア}}を持つ」 — the one fragment these sites test for.
HAS_SCORE_ICON = f"{SCORE_ICON}を持つ"

# 「{{icon_draw.png|ドロー}}を持つ」 — the same shape for the draw icon.
#
# This was MISSING, and it is not cosmetic. `PL!-pb2-001-PP` reads
# 「…ドローを持つカードがある場合、自分の控え室から『μ's』のカードを1枚手札に加える」,
# and with no phrase to match, that clause parsed as a bare
# `location_condition` — so it fired on ANY live card in the
# 成功ライブカード置き場. The parser recognised 「スコアを持つ」 and 「ALLブレードを持つ」
# on either side of it and silently dropped the requirement in the middle. The test that
# caught it is `a_card_with_none_of_the_icons_fires_nothing`: an empty zone correctly does
# nothing, but a zone holding a live with no icon does, which is only explicable by a
# missing property test.
HAS_DRAW_ICON = f"{DRAW_ICON}を持つ"


def count_icons(text, icons):
    """How many times any of `icons` appears in `text`."""
    return sum(text.count(icon) for icon in icons)


def needle_key(text):
    """Canonical comparison form of a NAME NEEDLE parsed out of printed text.

    Byte-for-byte twin of `name_key()` in `cards/scrape_expansion.py` — the two
    must never drift, because the engine compares this against `Card::name_key`
    directly. Strip every whitespace character, then fold full-width '＆' to '&',
    so that a needle and the card name it refers to land on the same string.

    Why it exists: the card side is canonicalised once at scrape time and the
    engine reads `Card::name_key` off the loaded card. The needle side used to
    be canonicalised at every comparison with `CardDatabase::normalize_name`,
    which allocates a `String` per call. Squashing needles HERE — at generation
    time, once — lets the engine drop that call entirely.

    This is a no-op on the current corpus: no name needle in `abilities.json`
    carries whitespace or '＆'. That is the point of running it as a final pass:
    a future expansion whose printed text says "南 ことり" or "嵐 千砂都＆鬼塚夏美"
    gets canonicalised on the way in instead of silently failing every match.

    NOT applied to group needles (`group_names`, `exclude_group_names`,
    `counted_by`): those are matched by `card_matches_group_str` /
    `eq_ignoring_whitespace`, which compare against the card's `unit`/`group`
    fields as printed, and squashing them would change 『lily white』 in describe
    output. NOT applied to `answers`: that is user-facing answer text, not a
    card name.
    """
    if not text:
        return text
    return re.sub(r"\s+", "", text).replace("＆", "&")


# Name needles the engine compares against `Card::name_key`. Scalar fields are
# rewritten in place; list fields have each element rewritten. Keep this list in
# sync with the `normalize_name` call sites it retires in `engine/src`.
NAME_NEEDLE_FIELDS = (
    "baton_touch_source",
    "card_names",
    "characters",
    "cost_reference_character",
    "character",
    "exclude_characters",
    "source_character",
)


def squash_name_needles(value):
    """Apply `needle_key` to every name needle in a parsed cost/effect tree.

    Walks all nested dicts, so conditions buried in `actions[].condition` and
    in cost nodes are reached too. Only string values are touched; a field
    holding a mode token (e.g. `name_constraint: "contains_all"`) is not in
    `NAME_NEEDLE_FIELDS` and is left alone.
    """
    if isinstance(value, dict):
        for key in NAME_NEEDLE_FIELDS:
            current = value.get(key)
            if isinstance(current, str):
                value[key] = needle_key(current)
            elif isinstance(current, list):
                value[key] = [
                    needle_key(item) if isinstance(item, str) else item
                    for item in current
                ]
        for child in value.values():
            squash_name_needles(child)
    elif isinstance(value, list):
        for child in value:
            squash_name_needles(child)


def strip_suffix_period(text):
    """Remove trailing period from text."""
    return text.rstrip("。")


def normalize_fullwidth_digits(text):
    """Normalize full-width digits and symbols to half-width (e.g., １ -> 1, ＋ -> +, − -> -, － -> -)."""
    # Handle both U+2212 (minus sign) and U+FF0D (fullwidth hyphen-minus)
    fullwidth = "０１２３４５６７８９＋−－"
    halfwidth = "0123456789+--"
    translation = str.maketrans(fullwidth, halfwidth)
    return text.translate(translation)


def as_int(text):
    """Parse a number that may still be in full-width form (e.g. "３" -> 3).

    Every numeric read in the parser goes through here. The card text is full
    of full-width digits, and 36 of the 38 extraction sites used to call `int()`
    on unnormalized text, so a card printing ３ where another prints 3 silently
    produced no count. Non-numeric input yields 0, which is what those sites
    already fell back to.
    """
    return int(normalize_fullwidth_digits(str(text).strip()) or 0)


_KANJI_DIGITS = {"一": 1, "二": 2, "三": 3, "四": 4, "五": 5, "六": 6, "七": 7, "八": 8, "九": 9}


def as_int_mixed(text):
    """as_int for mixed digit/kanji numerals ("4", "４", "四", "十三").

    Printed counts in this corpus are overwhelmingly Arabic/full-width
    digits, but a clause may spell a count in kanji — a digit-only regex
    then misses the clause entirely and the handler falls through to a
    generic parse with the opposite meaning. Non-numeric input yields 0,
    matching as_int's convention.
    """
    s = normalize_fullwidth_digits(str(text).strip())
    if s.isdigit():
        return int(s)
    if s == "十":
        return 10
    if "十" in s:
        tens, _, ones = s.partition("十")
        if tens and tens not in _KANJI_DIGITS:
            return 0
        if ones and ones not in _KANJI_DIGITS:
            return 0
        return _KANJI_DIGITS.get(tens, 1) * 10 + _KANJI_DIGITS.get(ones, 0)
    return _KANJI_DIGITS.get(s, 0)


# Ordered counters for extract_count: the first that appears wins. "N枚まで"
# ("up to N") is first so it outranks the bare "N枚" it contains, and the bare
# "N以上" is last because it is a fallback for text with no counter at all
# (e.g. "ブレードの合計が10以上").
_COUNT_PATTERNS: Tuple[Any, ...] = (
    re.compile(r"(\d+)枚まで"),
    COUNT_PATTERN,
    PEOPLE_PATTERN,
    COUNTER_PATTERN,
    ITEM_PATTERN,
    re.compile(r"(\d+)以上"),
)
# Every printed cost-comparison shape is read by `extract_cost_comparison`
# below; there is no second pattern list.


def extract_count(text):
    """Extract count from text (e.g., '3枚' -> 3, '2人' -> 2, '3つ' -> 3, '4個' -> 4).
    Prefers count from 'N枚まで' (up to N) over the first bare 'N枚' match.
    """
    for pattern in _COUNT_PATTERNS:
        match = pattern.search(text)
        if match:
            return int(match.group(1))
    return None


def extract_dynamic_count(text):
    """Extract dynamic count references (e.g., score-based, card-based, energy-based).
    Returns a dict with 'type' and 'details' if found, None otherwise.
    """
    if "数まで" in text:
        # Pattern: "Xの数まで" - count based on X
        count_match = re.search(r"(.+?)の数まで", text)
        if count_match:
            source = count_match.group(1).strip()
            return {"type": "dynamic_count", "reference": source, "mode": "max"}

    if "と同じ枚数" in text or "と同じ数" in text:
        # Pattern: "Xと同じ枚数/数" - count equals X
        # e.g. "これにより控え室に置いたカードと同じ枚数" → count = previously moved cards
        result = {
            "type": "dynamic_count",
            "reference": "previous_moved_cards",
            "mode": "equals",
        }
        return result

    if "その枚数に" in text and "を足した枚数" in text:
        # Pattern: "その枚数にNを足した枚数" - count based on the previous moved/discarded cards plus N
        count_match = re.search(r"その枚数に(\d+)を足した(?:枚数|数)", text)
        if count_match:
            return {
                "type": "dynamic_count",
                "reference": "previous_moved_cards",
                "mode": "equals",
                "calculation": "add",
                "calculation_value": int(count_match.group(1)),
            }

    # Pattern: "エネルギーカードの枚数にNを足した枚数" — under-member energy count + N
    if "下にあるエネルギーカードの枚数に" in text and "を足した枚数" in text:
        cm = re.search(r"下にあるエネルギーカードの枚数に(\d+)を足した枚数", text)
        if cm:
            return {
                "type": "dynamic_count",
                "reference": "energy_cards_under_this_member",
                "mode": "equals",
                "calculation": "add",
                "calculation_value": int(cm.group(1)),
            }

    if "に等しい枚数" in text or "に等しい数" in text:
        # Pattern: "Xに等しい枚数" - count equals X
        count_match = re.search(r"(.+?)に等しい(?:枚数|数)", text)
        if count_match:
            source = count_match.group(1).strip()
            if source == "そのカードのスコア":
                source = "selected_card_score"
            result = {"type": "dynamic_count", "reference": source, "mode": "equals"}
            # Check for calculation pattern like "スコアに2を足した数"
            calc_match = re.search(r"(.+?)に(\d+)を足した", source)
            if calc_match:
                calc_base = calc_match.group(1).strip()
                # Only use total_live_score for "合計スコア" patterns (Issue 8 on 穂乃果)
                if "合計スコア" in calc_base:
                    result["reference"] = "total_live_score"
                else:
                    result["reference"] = calc_base
                result["calculation"] = "add"
                result["calculation_value"] = int(calc_match.group(2))
                # Trim action description prefixes from reference (e.g.
                # "自分のデッキの上から、自分のステージにいるメンバーの数" → "自分のステージにいるメンバーの数")
                result["reference"] = _trim_reference_prefix(result["reference"])
            return result

    return None


def _trim_reference_prefix(ref):
    """Remove known action description prefixes from a dynamic count reference string."""
    prefixes = [
        "自分のデッキの上から、",
        "自分のデッキの上から",
        "デッキの上から、",
        "デッキの上から",
    ]
    for prefix in prefixes:
        if ref.startswith(prefix):
            ref = ref[len(prefix) :]
            break
    return ref.strip()


def extract_by_pattern(text: str, patterns: List[Tuple[str, str]]) -> Optional[str]:
    """Match text against a priority-ordered (pattern, value) list. Returns first match."""
    for pattern, value in patterns:
        if pattern in text:
            return value
    return None


def set_if_value(target: dict, field: str, value: Any) -> None:
    """Set a field only when an extractor produced a meaningful value."""
    if value is not None and value != "":
        target[field] = value


def matches_predicate(predicate: Any, text: str) -> bool:
    return predicate(text) if callable(predicate) else predicate in text


def apply_extractors(target: dict, text: str, extractors: List[Tuple[str, Callable]]) -> None:
    """Apply named scalar extractors to a target using one shared contract."""
    for field, extract in extractors:
        set_if_value(target, field, extract(text))


def iter_dict_nodes(value: Any, keys: Optional[Tuple[str, ...]] = None):
    """Yield dictionaries in a parser tree, optionally following selected keys."""
    if isinstance(value, dict):
        yield value
        child_keys = keys or tuple(value.keys())
        for key in child_keys:
            if key in value:
                yield from iter_dict_nodes(value[key], keys)
    elif isinstance(value, list):
        for item in value:
            yield from iter_dict_nodes(item, keys)


_WALK_HOOKS = (
    "enter",
    "leave",
    "child_context",
    "prepare_child",
    "after_child",
    "after_key",
)


def walk_dict_tree(
    value: Any,
    *,
    keys: Tuple[str, ...],
    list_keys: Optional[Tuple[str, ...]] = None,
    context: Any = None,
    **hooks: Any,
) -> None:
    """Walk parser dictionaries in child-key order with optional context hooks.

    `hooks` are the optional callbacks `enter`, `leave`, `child_context`,
    `prepare_child`, `after_child` and `after_key`; each is forwarded verbatim
    to every recursive step, so the walk's plumbing is stated once here instead
    of being re-spelled at each of the three recursion points. Unknown hook
    names still raise TypeError, so a typo cannot silently disable a callback.
    """
    unknown = set(hooks) - set(_WALK_HOOKS)
    if unknown:
        raise TypeError(
            f"walk_dict_tree() got unexpected keyword arguments: "
            f"{', '.join(sorted(unknown))}"
        )
    enter = hooks.get("enter")
    leave = hooks.get("leave")
    child_context = hooks.get("child_context")
    prepare_child = hooks.get("prepare_child")
    after_child = hooks.get("after_child")
    after_key = hooks.get("after_key")
    # Validation + hook extraction happen once here; the recursive
    # inner walk (below) carries the resolved hooks positionally
    # instead of re-validating and re-packing `**hooks` per node.
    _walk_dict_tree_inner(
        value, keys, list_keys, context,
        enter, leave, child_context, prepare_child, after_child, after_key,
    )


def _walk_dict_tree_inner(
    value, keys, list_keys, context,
    enter, leave, child_context, prepare_child, after_child, after_key,
):
    if isinstance(value, list):
        for item in value:
            _walk_dict_tree_inner(
                item, keys, list_keys, context,
                enter, leave, child_context, prepare_child, after_child, after_key,
            )
        return
    if not isinstance(value, dict):
        return

    node_context = enter(value, context) if enter else context
    for key in keys:
        child = value.get(key)
        if isinstance(child, list):
            if list_keys is not None and key not in list_keys:
                continue
            children = child
        elif isinstance(child, dict):
            children = [child]
        else:
            continue
        item_context = (
            child_context(value, node_context, key, child)
            if child_context
            else node_context
        )
        for item in children:
            if not isinstance(item, dict):
                continue
            if prepare_child:
                item = prepare_child(value, node_context, key, item)
            # NOTE: `list_keys` deliberately NOT forwarded here — the
            # original recursive call omitted it (default None), and
            # that asymmetry is preserved verbatim.
            _walk_dict_tree_inner(
                item, keys, None, item_context,
                enter, leave, child_context, prepare_child, after_child, after_key,
            )
            if after_child:
                after_child(value, context, key, item)
        if after_key:
            after_key(value, node_context, key)
    if leave:
        leave(value, context)


def transform_child_lists(
    value: Any,
    transform: Callable[[Any], Any],
    keys: Tuple[str, ...] = ("actions", "options"),
) -> Any:
    """Transform selected child lists bottom-up, then transform their parent."""
    if isinstance(value, dict):
        for key in keys:
            children = value.get(key)
            if isinstance(children, list):
                value[key] = [transform_child_lists(item, transform, keys) for item in children]
        return transform(value)
    if isinstance(value, list):
        return [transform_child_lists(item, transform, keys) for item in value]
    return value


def text_matches(
    text: str,
    *,
    match: str = "",
    match_any: Optional[List[str]] = None,
    match_all: Optional[List[str]] = None,
    exclude: str = "",
    exclude_any: Optional[List[str]] = None,
) -> bool:
    """Evaluate the common declarative text-matcher contract."""
    return (
        (not match or match in text)
        and (not match_any or any(item in text for item in match_any))
        and (not match_all or all(item in text for item in match_all))
        and (not exclude or exclude not in text)
        and (not exclude_any or all(item not in text for item in exclude_any))
    )


def _coerce_capture(value: str) -> Any:
    """Convert numeric regex captures while preserving textual captures."""
    return int(value) if value.isdigit() else value


def extract_operator(text: str) -> Optional[str]:
    """Extract comparison operator from text."""
    return extract_by_pattern(text, OPERATOR_PATTERNS)


def extract_all_groups(text):
    """Extract all group names from text (『...』 and mixed 『...」 patterns).

    Group names are read straight out of the quoted text, so nothing needs a
    hand-maintained list of the known units — that is why there is no such list
    here, and why adding one would only add a place for it to go stale.
    """
    matches = GROUP_PATTERN.findall(text)
    # Also handle mixed brackets: 『name」 (opening 『 but closing 」)
    matches += re.findall(r"『([^』」]+)」", text)
    return matches if matches else []


def extract_all_quoted_names(text):
    """Extract all quoted names from text (「...」 patterns)."""
    matches = QUOTED_NAME_PATTERN.findall(text)
    return matches if matches else []


def annotate_tree(value, text):
    """Attach source text to every parsed dict in a tree."""
    if not text or value is None:
        return value
    if isinstance(value, dict):
        value.setdefault("text", text)
        for item in value.values():
            annotate_tree(item, text)
    elif isinstance(value, list):
        for item in value:
            annotate_tree(item, text)
    return value


# ============== SHARED PATTERN LISTS ==============
# These are used by both parser.py and external tools.
# They live here so they can be imported without loading the full parser.

SOURCE_PATTERNS: List[Tuple[str, str]] = [
    # Hardcoded high-priority patterns from extract_source()
    ("デッキの一番上からカードを", "deck_top"),
    ("デッキの一番上のカードを", "deck_top"),
    ("これにより公開されたほかのすべてのカードを", "revealed_remaining"),
    ("これにより公開したカードを", "selected_cards"),
    ("公開したカードをすべて", "revealed_cards"),
    ("公開したカードを", "revealed_cards"),
    ("それらのカードの中から", "those_cards"),
    # Reference back to the cards THIS effect just placed in the waitroom
    # (「その後、これにより控え室に置いたカードの中から…」) — same
    # preceding-move pool as それらのカード.
    ("これにより控え室に置いたカードの中から", "those_cards"),
    ("そのライブカードを", "those_cards"),
    ("このカードを手札に加えてもよい", "revealed_cards"),
    ("手札にある", "hand"),
    ("エネルギー置き場にある", "energy_zone"),
    # Discard/waitroom patterns before stage patterns, since effect texts
    # may reference both stage (in count specification) and waiting room
    # (as actual card source). The waiting room should take priority.
    ("自分の控え室にある", "discard"),
    ("控え室からライブカード", "discard"),
    ("控え室を", "discard"),
    ("控え室にある", "discard"),
    ("控え室から", "discard"),
    ("相手の控え室にある", "discard"),
    ("相手の控え室から", "discard"),
    ("手札を", "hand"),
    ("手札の", "hand"),
    ("手札から", "hand"),
    ("からライブカード", "discard"),
    ("メンバー1人の下にある", "under_member"),
    ("メンバーの下にある", "under_member"),
    ("自分の成功ライブカード置き場にある", "success_live_zone"),
    ("自分のエネルギーデッキから", "energy_deck"),
    ("エネルギーデッキから", "energy_deck"),
    ("エールにより公開された", "revealed_cards"),
    ("ステージにいる", "stage"),
    ("ステージから", "stage"),
    # Standard patterns (longest-first for correct matching)
    ("デッキの一番下から", "deck_bottom"),
    ("デッキの一番下のカードを", "deck_bottom"),
    ("デッキの下から", "deck_bottom"),
    ("デッキの上から", "deck_top"),
    ("デッキから", "deck"),
    ("山札から", "deck"),
    ("エネルギー置き場から", "energy_zone"),
    ("ライブカード置き場から", "live_card_zone"),
    ("成功ライブカード置き場から", "success_live_zone"),
]


DESTINATION_PATTERNS: List[Tuple[str, str]] = [
    # Hardcoded high-priority patterns from extract_destination()
    ("デッキの一番上に置いてもよい", "deck_top"),
    ("デッキの一番上か一番下に置く", "deck_top_or_bottom"),
    ("デッキの一番上か一番下に置き", "deck_top_or_bottom"),
    ("デッキの一番上か一番下に置いて", "deck_top_or_bottom"),
    # PL!S-pb2-006-PP: 「デッキの上か下に置く」 (no 一番) — without these the
    # clause fell through to デッキの上に置く/デッキの下に置く single-end
    # patterns and the top-or-bottom choice was never emitted.
    ("デッキの上か下に置く", "deck_top_or_bottom"),
    ("デッキの上か下に置き", "deck_top_or_bottom"),
    ("デッキの上か下に置いて", "deck_top_or_bottom"),
    ("デッキの一番上から4枚目に置く", "deck_position_4"),
    ("デッキの一番上から4枚目に置き", "deck_position_4"),
    ("デッキの一番上に置く", "deck_top"),
    ("デッキの一番上に置き", "deck_top"),
    ("デッキの一番上に置いて", "deck_top"),
    ("デッキの上に置く", "deck_top"),
    ("デッキの上に置き", "deck_top"),
    ("デッキの上に置いて", "deck_top"),
    ("デッキの一番下に置く", "deck_bottom"),
    ("デッキの一番下に置いて", "deck_bottom"),
    ("デッキの一番下に置き", "deck_bottom"),
    ("デッキの下に置いてもよい", "deck_bottom"),
    ("デッキの下に置く", "deck_bottom"),
    ("デッキの下に置き", "deck_bottom"),
    ("デッキの下に置いて", "deck_bottom"),
    ("山札の上に置く", "deck_top"),
    ("山札の下に置く", "deck_bottom"),
    ("エネルギーデッキに置く", "energy_deck"),
    ("エネルギーデッキに置いてもよい", "energy_deck"),
    ("エネルギーデッキに置いて", "energy_deck"),
    ("エネルギー・デッキに置く", "energy_deck"),
    ("エネルギー・デッキに置いてもよい", "energy_deck"),
    ("エネルギー・デッキに置いて", "energy_deck"),
    ("そのメンバーの下に置く", "under_member"),
    ("メンバーの下に置く", "under_member"),
    ("メンバーの下に置いて", "under_member"),
    ("メンバーの下に置き", "under_member"),
    ("の下に置く", "under_member"),
    ("の下に置いて", "under_member"),
    ("の下に置き", "under_member"),
    ("ライブカード置き場に置いてもよい", "live_card_zone"),
    ("表向きでライブカード置き場に置く", "live_card_zone"),
    ("いたエリアに", "same_area"),
    ("置かれていたエリアに", "same_area"),
    ("控え室に送る", "discard"),
    ("デッキに戻す", "deck"),
    ("デッキに置く", "deck"),
    ("控え室に置く", "discard"),
    ("控え室に置いて", "discard"),
    ("控え室に置き", "discard"),
    ("枚控え室に置く", "discard"),
    ("枚控え室に置いて", "discard"),
    ("手札に加える", "hand"),
    ("手札に加えて", "hand"),
    ("手札に置く", "hand"),
    ("手札に戻す", "hand"),
    ("手札に戻し", "hand"),
    ("デッキの上に戻す", "deck_top"),
    ("デッキの上に戻し", "deck_top"),
    ("エネルギーデッキに戻す", "energy_deck"),
    ("ステージに置く", "stage"),
    ("ステージに登場させる", "stage"),
    ("エネルギー置き場に置く", "energy_zone"),
    ("エネルギーゾーンに置く", "energy_zone"),
    ("成功ライブカード置き場に置く", "success_live_zone"),
    ("ライブカード置き場に置く", "live_card_zone"),
    ("メンバーのいないエリア", "empty_area"),
    ("そのメンバーがいたエリア", "same_area"),
    ("このメンバーの下に置く", "under_member"),
    ("このメンバーの下に置いて", "under_member"),
    ("このメンバーの下に置き", "under_member"),
    ("登場したメンバーの下に置く", "under_member"),
    ("登場したメンバーの下に置いて", "under_member"),
    ("登場したメンバーの下に置き", "under_member"),
]

STATE_CHANGE_PATTERNS: List[Tuple[str, str]] = [
    ("ウェイトにする", "wait"),
    ("ウェイトにしてもよい", "wait"),
    ("ウェイトにし", "wait"),
    ("ウェイト状態で置く", "wait"),
    ("ウェイト状態で登場させる", "wait"),
    ("アクティブ状態で置く", "active"),
    ("アクティブ状態で登場させる", "active"),
    ("アクティブにする", "active"),
    ("アクティブにし", "active"),
    ("アクティブにしてもよい", "active"),
]

LOCATION_PATTERNS: List[Tuple[str, str]] = [
    ("成功ライブカード置き場", "success_live_card_zone"),
    ("ライブカード置き場", "live_card_zone"),
    ("控え室", "discard"),
    ("手札", "hand"),
    ("ステージ", "stage"),
    ("デッキ", "deck"),
    ("エネルギーデッキ", "energy_deck"),
    ("エネルギー置き場", "energy_zone"),
]

CARD_TYPE_PATTERNS: List[Tuple[str, str]] = [
    ("メンバーカード", "member_card"),
    ("メンバー", "member_card"),
    ("ライブカード", "live_card"),
    ("エネルギーカード", "energy_card"),
]

OPERATOR_PATTERNS: List[Tuple[str, str]] = [
    ("以上", ">="),
    ("以下", "<="),
    ("より少ない", "<"),
    ("より多い", ">"),
    ("未満", "<"),
    ("超", ">"),
]

# ============== POSITION KEYWORDS ==============
# Single source of truth for position keyword -> canonical id. parser.py owns the
# position-detection functions; this is the only copy of the map.
POSITION_KEYWORDS: Dict[str, str] = {
    "センターエリア": "center",
    "左サイドエリア": "left_side",
    "右サイドエリア": "right_side",
    "センター": "center",
    "左サイド": "left_side",
    "右サイド": "right_side",
    "正面": "front",
}

# ============== CARD TYPE PATTERNS (sorted longest-first) ==============
_CARD_TYPE_LONGEST_FIRST: List[Tuple[str, str]] = sorted(
    CARD_TYPE_PATTERNS, key=lambda x: -len(x[0])
)

# ============== PRE-COMPILED REGEXES ==============
_ALL_KW_RE = re.compile(r"すべての|全ての|全部の|全て|全員|全体|カードをすべて|をすべて")

# The plural, unquantified subject of a resource clause: 「〜のメンバーは、〜を得る」.
# Distinct from 「1人」/「N人」, which quantify, and from 「すべて」, which _ALL_KW_RE
# already catches.
_PLURAL_MEMBER_SUBJECT_RE = re.compile(r"の(?:メンバー|メンバーカード|カード)は")
# An explicit member count in the clause. Any number counts, including kanji, so
# 「1人」 and 「１人」 and 「三人」 are all excluded from the plural reading.
_MEMBER_QUANTIFIER_RE = re.compile(r"[0-9０-９一二三四五六七八九十]+\s*人")
_SHUFFLE_RE = re.compile(r"シャッフル")
_OPTIONAL_RE = re.compile(r"もよい|てもよい")


def check_original_value(text):
    """Check if text contains the 'original value' pattern (元々)."""
    return "元々" in text


def detect_require_all_hearts(text: str) -> bool:
    """Detect if heart icons in text are joined by と (AND / all required)."""
    hearts = re.findall(HEART_ICON, text)
    if len(hearts) < 2:
        return False
    for i in range(len(hearts) - 1):
        if not re.search(
            re.escape(hearts[i]) + r"\s*と\s*" + re.escape(hearts[i + 1]), text
        ):
            return False
    return True


_COST_COMPARISON_OP = {
    "以上": ">=",
    "以下": "<=",
    "超": ">",
    "より大きい": ">",
    "未満": "<",
    "より小さい": "<",
}
_COST_COMPARISON_SUFFIX = r"(以上|以下|超|より大きい|未満|より小さい)"


def extract_cost_comparison(text: str) -> Optional[dict]:
    """Read one printed cost-comparison shape, with its operator.

    Returns ``{"value", "operator", "is_original", "range"}`` or ``None``.
    Operator vocabulary is unified here: 以上 ``>=`` / 以下 ``<=`` /
    超・より大きい ``>`` / 未満・より小さい ``<``; a bare 「コストNの」 is ``=``.
    A range （「コスト4以上9以下」） carries ``range={"min", "max"}``.

    Order is most-specific first and is part of the contract.
    """
    m = re.search(r"コスト(\d+)以上(\d+)以下", text)
    if m:
        lo, hi = int(m.group(1)), int(m.group(2))
        return {
            "value": lo,
            "operator": ">=",
            "is_original": False,
            "range": {"min": lo, "max": hi},
        }
    m = re.search(rf"元々のコスト[がは](\d+){_COST_COMPARISON_SUFFIX}", text)
    if m:
        return {
            "value": int(m.group(1)),
            "operator": _COST_COMPARISON_OP[m.group(2)],
            "is_original": True,
            "range": None,
        }
    m = re.search(rf"(\d+)コスト{_COST_COMPARISON_SUFFIX}", text)
    if m:
        return {
            "value": int(m.group(1)),
            "operator": _COST_COMPARISON_OP[m.group(2)],
            "is_original": False,
            "range": None,
        }
    m = re.search(rf"コスト[がは]?(\d+){_COST_COMPARISON_SUFFIX}", text)
    if m:
        return {
            "value": int(m.group(1)),
            "operator": _COST_COMPARISON_OP[m.group(2)],
            "is_original": False,
            "range": None,
        }
    m = re.search(r"(\d+)\s*以下", text) or re.search(r"以下\s*(\d+)", text)
    if m:
        return {
            "value": int(m.group(1)),
            "operator": "<=",
            "is_original": False,
            "range": None,
        }
    # No `(\d+)\s*合計` ("N total") fallback here, deliberately. It was a latent
    # cost reader pointed at a TOTAL: the sweep flagged it for verification
    # (docs/PARSER_CONSOLIDATION_SWEEP.md §F5 item 3) and the corpus answered —
    # the form appears in zero of the 996 unique abilities' texts. Japanese
    # prints a total as 「合計N」 (the word before the number), which this regex
    # cannot match, so the branch could only ever fire on an unprinted form and
    # then misread a score/heart total as a cost. Removed 2026-10-19; corpus
    # diff 0 by construction.
    m = re.search(r"コスト(\d+)の", text)
    if m:
        return {
            "value": int(m.group(1)),
            "operator": "=",
            "is_original": False,
            "range": None,
        }
    return None


def extract_cost_limit(text: str) -> Optional[int]:
    """The cost value in `text`, or None. Thin wrapper over the one reader."""
    result = extract_cost_comparison(text)
    return result["value"] if result else None


def extract_cost_limit_with_operator(text: str) -> Optional[Tuple[int, str]]:
    """The cost value and operator, e.g. (13, '>='), or None.

    Thin wrapper over `extract_cost_comparison`.
    """
    result = extract_cost_comparison(text)
    return (result["value"], result["operator"]) if result else None


def extract_cost_values(text: str) -> Optional[List[int]]:
    """Extract a discrete set of allowed cost values joined by か (or),
    e.g. "コストが10か20のメンバーカード" → [10, 20]. Returns None if the text
    does not use the か (or) multi-value form."""
    m = re.search(r"コスト[がは](\d+か\d+)", text)
    if m:
        parts = re.findall(r"\d+", m.group(1))
        if len(parts) >= 2:
            return [int(p) for p in parts]
    return None


def detect_card_property(text: str) -> Optional[Tuple[str, bool]]:
    """Detect card property patterns from text.
    Returns (property_name, is_negated) or None.
    Only matches NEGATED patterns (持たない/がない) — positive patterns are
    handled by the text itself and don't need a card_property filter."""
    if "ブレードハートを持たない" in text or "ブレードハートがない" in text:
        return ("has_blade_heart", True)
    return None


_DECK_POSITION_RE = re.compile(r"デッキの一番上から(\d+)枚目に置(?:いてもよい|く)")
# The を-construction the literal lists miss: 「デッキを(1枚)上から/下から…」.
# Only fires when 上から/下から directly follows a デッキを phrase, so draws
# (デッキを1枚引く) are unaffected.
_DECK_FROM_TOP_RE = re.compile(r"デッキを.{0,6}?上から")
_DECK_FROM_BOTTOM_RE = re.compile(r"デッキを.{0,6}?下から")


def extract_source(text: str) -> Optional[str]:
    """Extract source location (FROM zone).

    Explicit FROM-markers (patterns containing から/からの) take priority over
    located-at descriptors (e.g. メンバーの下にある). A phrase like
    「このメンバーの下にあるエネルギーカードの枚数に1を足した枚数」 is a COUNT
    reference, not the move's origin; the real origin is the earlier
    「エネルギーデッキから」. When both kinds appear, the earliest FROM-marker
    occurrence wins. With no FROM-marker anywhere, fall back to first match.
    """
    best_value: Optional[str] = None
    best_pos = len(text)
    for pattern, value in SOURCE_PATTERNS:
        if "から" not in pattern:
            continue
        pos = text.find(pattern)
        if pos != -1 and pos < best_pos:
            best_value = value
            best_pos = pos
    if best_value is not None:
        return best_value
    if _DECK_FROM_TOP_RE.search(text):
        return "deck_top"
    if _DECK_FROM_BOTTOM_RE.search(text):
        return "deck_bottom"
    return extract_by_pattern(text, SOURCE_PATTERNS)


# Destination fallbacks for shapes DESTINATION_PATTERNS does not list, in
# priority order. Two of them answer energy_zone for different phrasings of
# the same move; they stay as separate rows because the empty-area phrase sits
# between them, and the narrower one has to win first.
_ENERGY_CARD_WAIT = "エネルギーカードを1枚ウェイト状態で置いてもよい"
_EMPTY_AREA = "メンバーのいないエリア"
_ENERGY_CARD_PLACED = "エネルギーカードを"
_WAIT_PLACE = "ウェイト状態で置く"
_PLACE_VERBS = ("置く", "置いてもよい")
_DESTINATION_FALLBACKS: Tuple[Tuple[Callable[[str], bool], str], ...] = (
    (lambda t: bool(_DECK_POSITION_RE.search(t)), "deck"),
    (lambda t: _ENERGY_CARD_WAIT in t, "energy_zone"),
    (lambda t: f"{_EMPTY_AREA}に登場させる" in t or f"{_EMPTY_AREA}にウェイト状態で登場させる" in t, "empty_area"),
    (lambda t: _WAIT_PLACE in t or (_ENERGY_CARD_PLACED in t and any(v in t for v in _PLACE_VERBS)), "energy_zone"),
    (lambda t: "登場させる" in t, "stage"),
)


def extract_destination(text: str) -> Optional[str]:
    """Extract destination location (TO zone)."""
    pattern_result = extract_by_pattern(text, DESTINATION_PATTERNS)
    if pattern_result:
        return pattern_result
    for matches, zone in _DESTINATION_FALLBACKS:
        if matches(text):
            return zone
    return None


# "both" is checked first because a phrase naming both sides also contains
# 自分の and 相手の on their own, so the single-side patterns below would
# otherwise claim it. Within that pair 相手 wins, because these read the
# original text: 「自分のカードの効果」 is stripped above so it cannot form the
# "both" test, but a text carrying it alongside 相手の is still an opponent
# target, not a self one.
_BOTH_TARGET_PHRASES = (
    "自分と相手の",
    "自分と相手は",
    "自分と対戦相手は",
    "自分と対戦相手の",
    "自分と対戦相手",
)
_SINGLE_TARGET_PATTERNS: List[Tuple[str, str]] = [
    ("相手の", "opponent"),
    ("自分の", "self"),
]
_EITHER_TARGET_PHRASE = "自分か相手の"

# 「相手は見ないで」 → the opponent picks from your hand; 「自分は見ないで」 →
# you pick from the opponent's hand.
_PICKER_PATTERNS: List[Tuple[str, str]] = [
    ("相手は見ないで", "opponent"),
    ("自分は見ないで", "self"),
]


def extract_target(text: str) -> Optional[str]:
    """Extract target (self/opponent/both/either)."""
    stripped = text.replace("自分のカードの効果", "")
    names_both_sides = (
        ("自分の" in stripped and "相手の" in stripped)
        or any(phrase in text for phrase in _BOTH_TARGET_PHRASES)
    )
    if names_both_sides:
        return "both"
    if _EITHER_TARGET_PHRASE in text:
        return "either"
    return extract_by_pattern(text, _SINGLE_TARGET_PATTERNS)


def extract_picker(text: str) -> Optional[str]:
    """Extract who performs the blind pick in a reveal effect.

    Returns 'opponent' (相手は見ないで → opponent picks from your hand),
    'self' (自分は見ないで → you pick from the opponent's hand), or None.
    """
    return extract_by_pattern(text, _PICKER_PATTERNS)


def extract_card_type(text: str) -> Optional[str]:
    """Extract card type from text."""
    return extract_by_pattern(text, _CARD_TYPE_LONGEST_FIRST)


@dataclass(frozen=True)
class FieldContext:
    text: str
    source: Optional[str]
    destination: Optional[str]
    target: Optional[str]
    card_type: Optional[str]
    count: Optional[int]
    positions: Tuple[str, ...]

    @property
    def zone(self) -> Optional[str]:
        return self.source

    def value(self, field: str) -> Any:
        if field == "position":
            return self.positions[0] if self.positions else None
        return getattr(self, field)

    def apply(self, target: dict, policy: "FieldPolicy") -> None:
        for field in policy.fields:
            if field == "position":
                if "position" in target and "position" not in policy.overwrite_fields:
                    continue
                position_fields = position_fields_from_matches(self.positions)
                if position_fields:
                    for key, value in position_fields.items():
                        if key not in target or key in policy.overwrite_fields:
                            target[key] = value
                continue
            hook = policy.hooks.get(field)
            value = hook(self) if hook is not None else self.value(field)
            if value is None or value == "":
                continue
            if field not in target or field in policy.overwrite_fields:
                target[field] = value
        if policy.after_apply is not None:
            policy.after_apply(target, self)


@dataclass(frozen=True)
class FieldPolicy:
    fields: Tuple[str, ...]
    overwrite_fields: Tuple[str, ...] = ()
    hooks: Dict[str, Callable[[FieldContext], Any]] = field(default_factory=dict)
    after_apply: Optional[Callable[[dict, FieldContext], None]] = None


def detect_position_matches(text: str) -> List[Tuple[str, str]]:
    seen = set()
    matches = []
    for keyword, position in POSITION_KEYWORDS.items():
        if position not in seen and keyword in text:
            seen.add(position)
            matches.append((keyword, position))
    return matches


def position_fields_from_matches(positions: Tuple[str, ...]) -> Dict[str, str]:
    matched = set(positions)
    if not matched:
        return {}
    if "left_side" in matched and "right_side" in matched:
        return {"position": "left_side", "position_compare": "right_side"}
    if len(matched) == 1:
        return {"position": next(iter(matched))}
    ordered = sorted(matched)
    return {"position": ordered[0], "position_compare": ordered[1]}


def extract_field_context(text: str, **extractors: Callable[[str], Any]) -> FieldContext:
    defaults = {
        "source": extract_source,
        "destination": extract_destination,
        "target": extract_target,
        "card_type": extract_card_type,
        "count": extract_count,
    }
    defaults.update(extractors)
    position_matches = detect_position_matches(text)
    return FieldContext(
        text=text,
        source=defaults["source"](text),
        destination=defaults["destination"](text),
        target=defaults["target"](text),
        card_type=defaults["card_type"](text),
        count=defaults["count"](text),
        positions=tuple(position for _, position in position_matches),
    )


ACTION_SOURCE_POLICY = FieldPolicy(
    fields=("source",),
    overwrite_fields=("source",),
)
ACTION_DESTINATION_POLICY = FieldPolicy(
    fields=("destination",),
    overwrite_fields=("destination",),
)
ACTION_CARD_FIELDS_POLICY = FieldPolicy(
    fields=("count", "card_type", "target"),
    overwrite_fields=("count", "card_type", "target"),
)
ACTION_POSITION_POLICY = FieldPolicy(fields=("position",))
COST_CARD_FIELDS_POLICY = ACTION_CARD_FIELDS_POLICY
COST_REVEAL_FIELDS_POLICY = FieldPolicy(
    fields=("card_type", "target"),
    overwrite_fields=("card_type", "target"),
)


class PriorityRegistry:
    """Priority-sorted handler registry. No fragile ordering — add handlers at any priority."""

    def __init__(self, name: str = "registry"):
        self._handlers: List[Tuple[int, str, Callable]] = []
        self._post_normalizers: Dict[str, Callable] = {}
        self._name = name
        self._sorted = False

    def register(self, priority: int, name: str, handler, post_normalize: Optional[Callable] = None) -> None:
        self._handlers.append((priority, name, handler))
        if post_normalize is not None:
            self._post_normalizers[name] = post_normalize
        self._sorted = False

    def unregister(self, name: str) -> None:
        self._handlers = [(p, n, h) for p, n, h in self._handlers if n != name]
        self._post_normalizers.pop(name, None)
        self._sorted = False

    def get_post_normalize(self, name: str) -> Optional[Callable]:
        """Return the post-normalize callback registered for `name`, or None."""
        return self._post_normalizers.get(name)

    def sorted_handlers(self):
        if not self._sorted:
            self._handlers.sort(key=lambda x: (x[0], x[1]))
            self._sorted = True
        return self._handlers

    def dispatch(
        self, text: str, ctx: Optional[dict] = None, *, default: Any = None
    ) -> Any:
        """Run handlers in priority order. First non-None return wins."""
        if ctx is None:
            ctx = {}
        for _priority, _name, handler in self.sorted_handlers():
            result = handler(text, ctx)
            if result is not None:
                return result
        return default

    def __repr__(self):
        return f"PriorityRegistry({self._name}, {len(self._handlers)} handlers)"


def _accepts_two_positional(f: Callable) -> bool:
    """True when `f` can be called with two positional args (text, action)."""
    try:
        sig = inspect.signature(f)
    except (TypeError, ValueError):
        return True  # builtins / C callables — assume permissive
    for p in sig.parameters.values():
        if p.kind is inspect.Parameter.VAR_POSITIONAL:
            return True
        if p.kind is inspect.Parameter.KEYWORD_ONLY and p.default is inspect.Parameter.empty:
            return False
    n = sum(
        1
        for p in sig.parameters.values()
        if p.kind in (inspect.Parameter.POSITIONAL_ONLY, inspect.Parameter.POSITIONAL_OR_KEYWORD)
    )
    return n >= 2


def _as_two_arg(f: Optional[Callable]) -> Optional[Callable]:
    """Normalize a 1-arg predicate/setter to the (text, action) contract.

    Registered rules historically mixed 1-arg and 2-arg lambdas; dispatch
    papered over the difference with try/except TypeError. Arity is now fixed
    once here so dispatch can call unconditionally.
    """
    if f is None or _accepts_two_positional(f):
        return f

    def wrapped(text, action=None, _f=f):
        return _f(text)

    wrapped.__name__ = getattr(f, "__name__", "wrapped")
    return wrapped


def _compile_extract(extract: Dict[str, Any]) -> Dict[str, Any]:
    """Precompile a rule's extract patterns once, at construction.

    `_apply_rule_fields` runs per matched rule per parse; compiling the
    same literal pattern strings on every call was pure overhead
    (CPython's regex cache made it a lookup, but still a lookup +
    string-key hash per field). `re.compile` on an already-compiled
    pattern returns it unchanged, so precompiled inputs are safe too.
    """
    return {name: re.compile(pat) for name, pat in extract.items()}


def _apply_rule_fields(rule, text: str, result: Dict[str, Any]) -> None:
    result["action"] = rule.action
    result.update(rule.defaults)
    compiled = getattr(rule, "_compiled_extract", None)
    if compiled is not None:
        for field_name, pat in compiled.items():
            match = pat.search(text)
            if match:
                result[field_name] = _coerce_capture(match.group(1))
    else:
        for field_name, pattern in rule.extract.items():
            match = re.search(pattern, text)
            if match:
                result[field_name] = _coerce_capture(match.group(1))


class _TextRule:
    """The shared text-match contract behind the declarative rule dataclasses.

    `ActionRule`, `EffectPattern` and `ConditionPattern` each used to declare the same
    five matcher fields — `match`, `match_any`, `match_all`, `exclude`, `exclude_any` —
    and each inlined its own copy of the `text_matches` keyword call. Three copies of that
    call is three places for the contract to drift, so it lives here.

    **How much of it each class actually declares is now measured, not assumed.** An
    `ast` pass over every registration in `parser.py` gives:

    | class | sites | `match` | `match_any` | `match_all` | `exclude` | `exclude_any` |
    |---|---|---|---|---|---|---|
    | `ActionRule` | 82 | 23 | 11 | 9 | 4 | 1 |
    | `EffectPattern` | 81 | 5 | 0 | 2 | 0 | 0 |
    | `ConditionPattern` | 44 | 0 | 0 | 0 | 0 | 0 |

    Only `ActionRule` uses the full contract. `EffectPattern` declares the two it uses and
    inherits the rest empty from `text_matches`' defaults; `ConditionPattern` declares none
    of them and does not call `matches_text` at all. An empty clause is vacuously satisfied
    (`not "" or …`), so a declared-but-unused field is not a default — it is a field that
    cannot change behaviour while reading as though it could.

    `ConditionPattern` keeps its own field order on purpose: it is constructed positionally
    as `ConditionPattern(name, tier, handler)`, so `name`, `tier`, `handler` must stay
    ahead of any inherited defaulted matcher fields.

    The five are declared HERE as class-level defaults rather than on every subclass. That
    is what lets a subclass declare only the subset it uses — `EffectPattern` declares two,
    `ConditionPattern` none — without `matches_text` needing a `getattr` to paper over the
    gap. `text_matches` only ever READS them (an empty clause is vacuously satisfied), so
    a shared mutable default is not a hazard; and because they are plain class attributes
    rather than dataclass fields, a misspelled field name on a subclass still raises
    `AttributeError` instead of silently reading a default.
    """

    match: str = ""
    match_any: List[str] = []
    match_all: List[str] = []
    exclude: str = ""
    exclude_any: List[str] = []

    def matches_text(self, text: str) -> bool:
        """True when `text` satisfies this rule's match/match_*/exclude fields."""
        return text_matches(
            text,
            match=self.match,
            match_any=self.match_any,
            match_all=self.match_all,
            exclude=self.exclude,
            exclude_any=self.exclude_any,
        )


@dataclass
class ActionRule(_TextRule):
    """Declarative action parsing rule: text pattern → action type + field defaults.

    Usage:
        ActionRule(match_any=["シャッフルする", "シャッフルして"], action="shuffle",
                   defaults={"target": "deck"})
        ActionRule(match="カードを1枚引いてもよい", action="draw_card",
                   defaults={"count": 1, "optional": True})
    """

    action: str
    match: str = ""  # simple substring check
    match_any: List[str] = field(default_factory=list)  # any of these substrings
    match_all: List[str] = field(default_factory=list)  # all of these substrings
    exclude: str = ""  # exclude if this substring found
    exclude_any: List[str] = field(
        default_factory=list
    )  # exclude if any of these found
    defaults: Dict[str, Any] = field(default_factory=dict)  # fields to merge
    extract: Dict[str, str] = field(default_factory=dict)  # field → regex
    condition: Optional[Callable] = None  # complex predicate (text, action) → bool
    setter: Optional[Callable] = None  # complex setter (text, action) → None
    extract_optional: bool = False  # auto-detect optional from "もよい"
    name: str = ""
    # Precompiled `extract` patterns (built in __post_init__); `extract`
    # itself stays the declared string dict other readers expect.
    _compiled_extract: Dict[str, Any] = field(
        default_factory=dict, repr=False, compare=False
    )

    def __post_init__(self):
        if not self.name:
            self.name = self.action
        self.condition = _as_two_arg(self.condition)
        self.setter = _as_two_arg(self.setter)
        self._compiled_extract = _compile_extract(self.extract)

    def matches(self, text: str, action: Optional[Dict] = None) -> bool:
        if not self.matches_text(text):
            return False
        if self.condition and action is not None:
            try:
                return bool(self.condition(text, action))
            except (KeyError, IndexError, AttributeError, TypeError) as e:
                # A guard that trips over a missing key is a rule that cannot
                # decide; treat it as "no match" and let the next rule answer.
                # Anything else (a bad regex, a logic error) is a real bug and
                # must reach the caller instead of silently selecting a
                # different rule and producing a plausible wrong parse.
                # Counted (A6) so the total is visible in every regen log.
                note_swallowed_parse_error(
                    f"rule-guard:{self.action}:{type(e).__name__}"
                )
                return False
        return True

    def apply(self, text: str, action: Dict) -> None:
        _apply_rule_fields(self, text, action)
        if self.setter:
            try:
                self.setter(text, action)
            except Exception as e:
                # A6: a setter bug used to print and continue with a
                # partially-mutated action — a plausible wrong parse.
                # Fail the regen loudly instead; setters must not raise
                # on corpus text.
                raise RuntimeError(
                    f"ActionRule({self.action}) setter raised on {text!r}"
                ) from e
        if self.extract_optional and ("もよい" in text or "してもよい" in text):
            action["optional"] = True


@dataclass
class EffectPattern(_TextRule):
    """Declarative effect parsing pattern: text pattern → effect dict.

    An EffectPattern is callable with (text, ctx) → dict | None, making it
    directly registerable in PriorityRegistry as a handler.

    Usage:
        EffectPattern(match="を失う", action="gain_resource",
                      defaults={"sign": "negative"})
    """

    action: str
    # Only `match` and `match_all` are live here — measured with `ast`: 5 and 2
    # registrations respectively. `match_any`, `exclude` and `exclude_any` are declared
    # by `_TextRule`'s contract but passed ZERO times for this class, so they are not
    # redeclared; `matches_text` gets them as empty from `text_matches`' own defaults,
    # which contributes nothing (an empty clause is vacuously satisfied).
    match: str = ""
    match_all: List[str] = field(default_factory=list)
    # Redeclared from _TextRule's class-level default so a subclass can pass it
    # positionally-by-keyword at construction. Appended last to keep every
    # existing positional argument's meaning. Used by the blade-same-thing rule
    # to decline the narrower blade-equal rule's text (F2: the "narrower before
    # broader" ordering, made explicit instead of name-sorted).
    exclude: str = ""
    defaults: Dict[str, Any] = field(default_factory=dict)
    extract: Dict[str, str] = field(default_factory=dict)
    condition: Optional[Callable] = None
    setter: Optional[Callable] = None
    handler: Optional[Callable] = None
    # Precompiled `extract` patterns (built in __post_init__).
    _compiled_extract: Dict[str, Any] = field(
        default_factory=dict, repr=False, compare=False
    )

    def __post_init__(self):
        self._compiled_extract = _compile_extract(self.extract)

    def matches(self, text: str) -> bool:
        if self.handler is not None:
            return True
        if not self.matches_text(text):
            return False
        if self.condition:
            return bool(self.condition(text))
        return True

    def __call__(self, text: str, ctx: Optional[dict] = None) -> Optional[Dict]:
        if self.handler is not None:
            return self.handler(text)
        if not self.matches(text):
            return None
        result: Dict = {"text": text}
        _apply_rule_fields(self, text, result)
        if self.setter:
            self.setter(text, result)
        return result


@dataclass
class ConditionPattern(_TextRule):
    """Declarative condition rule: a named, tier-ordered text → condition dict.

    Constructed positionally as `ConditionPattern(name, tier, handler)` — that is the
    call API for all 37 positional sites, so `name`, `tier`, `handler` must stay first
    and cannot be reordered.

    **It deliberately does NOT carry the five matcher fields its siblings do.** Measured
    with `ast` over every call site: 44 registrations, and `match` / `match_any` /
    `match_all` / `exclude` / `exclude_any` are passed **zero** times. The class
    inherited them from `_TextRule`, which made five fields on every instance read as
    though they were live. They were not: `text_matches` with all five empty is
    `(not "" or …) and …` — vacuously `True` — so `matches_text()` could not reject
    anything, and the `if not self.matches_text(text): return None` guard in `__call__`
    was unreachable dead code rather than a filter.

    `condition` and `setter` ARE live (3 sites each) and stay. A rule with no `handler`
    still gates on `condition` before applying `setter`.
    """

    name: str = ""
    tier: int = 0
    handler: Optional[Callable] = None
    condition: Optional[Callable] = None
    setter: Optional[Callable] = None

    def __call__(self, text: str, ctx: Optional[dict] = None) -> Optional[Dict]:
        if self.handler is not None:
            return self.handler(text)
        # No matcher to run: see the class docstring for the measurement. The guard that
        # used to live here was provably always-true.
        if self.condition and not self.condition(text):
            return None
        result: Dict = {"text": text}
        if self.setter:
            self.setter(text, result)
        return result

# ======================================================================
# CONDITION/ACTION REALITY PREDICATE + EFFECT BUILDERS (moved from
# parser.py, P3 extraction — pure functions of dicts + the helpers above)
# ======================================================================
def _is_real_condition(cond):
    """Did a condition actually parse, or did it fall through to `custom`?

    `custom` is the parser's "I did not understand this" result, so every caller
    that wants a usable condition tests against it. One place says so, instead
    of each call site re-deriving it.
    """
    return bool(cond) and cond.get("type") != "custom"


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
