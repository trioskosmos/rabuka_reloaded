#!/usr/bin/env python3
"""
Extract card abilities from cards.json.
Splits abilities by newline and extracts triggers.

This script generates: ../abilities.json (then regenerates the bytecode
and Rust decoders via ../compile_abilities.py and the decoder generators)

Source: ../cards.json

Entry point: py -3 cards/ability_extraction/extract_card_abilities.py
(run from anywhere; paths are resolved from this file's location)
"""

import collections
import json
import logging
import re
import subprocess
import sys
import io
import argparse
from pathlib import Path

logging.basicConfig(
    level=logging.WARNING,
    format="%(levelname)s: %(message)s",
)

# Ensure stdout can handle Unicode (cp932 is the default on Windows Japanese).
# `reconfigure` mutates the stream in place. The old
# `io.TextIOWrapper(sys.stdout.buffer, ...)` took OWNERSHIP of the buffer and
# closed it when the wrapper was collected - under pytest, sys.stdout is the
# capture object, so that closed pytest's capture file and it crashed at
# teardown. Never replace a stream we do not own.
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, io.UnsupportedOperation):
    pass


def _encode_safe(text):
    """Encode text safely for the terminal encoding."""
    enc = sys.stdout.encoding or "utf-8"
    return text.encode(enc, errors="replace").decode(enc, errors="replace")


# Add parent directory to path for imports
sys.path.append(str(Path(__file__).parent.parent))

from parser import (
    parse_ability,
    process_abilities,
    _enrich_effect_type,
    _validate_semantic,
)
from parser_fields import BRACKET_POSITION_MARKERS
from parser_utils import swallowed_parse_error_counts

TRIGGER_PATTERN = re.compile(r"\{\{([^|]+)\|([^}]+)\}\}")
# Also match patterns with / prefix like /{{...}}
SLASH_TRIGGER_PATTERN = re.compile(r"/\{\{([^|]+)\|([^}]+)\}\}")


def icon_markup(icon_file: str, icon_text: str) -> str:
    """The icon as it appears in card text: `{{icon_file|icon_text}}`."""
    return f"{{{{{icon_file}|{icon_text}}}}}"


def extract_trigger(text: str) -> tuple[list, int | None, str]:
    """Extract triggers and use limits from ability text and return (triggers, use_limit, effect)."""
    # Cost icon patterns to exclude from triggers.
    # IMPORTANT: Only filter as cost AFTER a trigger has been found.
    # If at the very start of text, treat as position/activation requirement,
    # not as a cost (e.g. {{live_start.png|ライブ開始時}}{{center.png|センター}}).
    cost_icon_patterns = [
        "icon_energy",
        "heart",
        "icon_blade",
        "icon_b_all",
        "icon_score",
    ]

    # Position icons that should NOT prevent trigger extraction.
    # These appear after trigger icons like {{live_start.png|ライブ開始時}}{{center.png|センター}}.
    # They are NOT costs -- they are activation position requirements.
    position_icon_patterns = ["center", "left", "right"]

    # Known trigger icon patterns (for debugging/validation)
    trigger_icon_patterns = [
        "kidou",
        "jidou",
        "toujyou",
        "live_start",
        "live_success",
        "live_end",
        "turn",
        "center",  # center can be both cost, trigger, and position requirement
    ]

    # Use limit patterns (turn restrictions)
    use_limit_patterns = ["turn", "ターン"]

    triggers = []
    use_limit = None
    # Strip leading/trailing quote chars that may be JSON artifacts
    text = text.strip().lstrip('"').lstrip("\u201c").lstrip("\u201d").strip()
    effect = text

    # Handle ［ターン1回］ bracket format (non-icon turn limit notation).
    # The corpus also prints the halfwidth form with a number, e.g.
    # PL!-PR-023-PR's bare "[ターン3回]" — both shapes are the same limit.
    bracket_turn_match = re.search(r"[［\[]ターン(\d+)回[］\]]", effect)
    if bracket_turn_match:
        use_limit = int(bracket_turn_match.group(1))
        effect = (
            effect[: bracket_turn_match.start()] + effect[bracket_turn_match.end() :]
        ).strip()

    # First, remove / prefix trigger patterns
    slash_matches = SLASH_TRIGGER_PATTERN.findall(text)
    for match in slash_matches:
        icon_file, icon_text = match[0], match[1]
        effect = effect.replace(f"/{icon_markup(icon_file, icon_text)}", "", 1)
        triggers.append(icon_text)

    # Find all trigger patterns
    trigger_matches = TRIGGER_PATTERN.findall(text)

    # Only consider triggers at the very start (before any non-trigger,
    # non-whitespace text).
    pos = 0
    for match in trigger_matches:
        icon_file, icon_text = match[0], match[1]
        # The icon markup as it appears in the text, e.g. `{{turn1.png|ターン1回}}`.
        # Built once per iteration: every branch below needs it, and rebuilding
        # the same nested f-string eight times is both noise and somewhere for
        # one copy to drift from the others.
        markup = icon_markup(icon_file, icon_text)
        match_start = text.find(markup, pos)

        # Check if there's any non-trigger text before this match
        before = text[pos:match_start]
        if before.strip() and before.strip() != "：":
            before_stripped = before.strip()
            # If the only non-trigger text is a slash prefix (from /{{trigger}}), skip it
            if before_stripped == "/":
                pos = match_start + len(markup)
                continue
            # Bracketed position markers 「[センター]」/「[左サイド]」/「[右サイド]」 are an
            # ACTIVATION RESTRICTION that legitimately sits between the trigger and
            # the turn cap — not effect body text. Fall through and process THIS
            # icon normally: the match under the marker may be the
            # {{turn1.png|ターン1回}} itself (PL!S-cl1-004-CL — a `continue` here
            # skipped the use-limit branch and use_limit stayed None).
            if before_stripped not in BRACKET_POSITION_MARKERS:
                # Found non-trigger text, stop here
                break

        # Check if this is a cost icon (not a trigger).
        # BUT: if we already found a trigger, don't skip subsequent position icons
        # like {{center.png|センター}} -- they are activation position requirements,
        # not costs. Only skip actual cost resources (energy, heart, blade, score).
        if any(cost_pattern in icon_file for cost_pattern in cost_icon_patterns):
            pos = match_start + len(markup)
            continue

        # Position icons (center, left, right) at the start should be skipped
        # only if no trigger has been found yet AND no other trigger icon precedes.
        # If they appear after a trigger icon, they're position requirements, not costs.
        if triggers and any(p in icon_file for p in position_icon_patterns):
            pos = match_start + len(markup)
            continue

        # Check if this is a use limit (turn restriction)
        if any(
            use_limit_pattern in icon_text for use_limit_pattern in use_limit_patterns
        ):
            use_limit_text = icon_text
            # Convert Japanese turn limit text to integer
            if use_limit_text == "ターン1回":
                use_limit = 1
            elif use_limit_text == "ターン2回":
                use_limit = 2
            elif use_limit_text == "ターン3回":
                use_limit = 3
            else:
                # Try to extract any number from text like "ターンN回"
                num_match = re.match(r"ターン(\d+)回", use_limit_text)
                use_limit = int(num_match.group(1)) if num_match else use_limit_text
            # Remove use limit from effect
            effect = effect.replace(markup, "", 1)
            pos = match_start + len(markup)
            continue

        # Check if we're inside quoted text
        # Count quotes before this position
        quote_count = text[:match_start].count("「") - text[:match_start].count("」")
        if quote_count > 0:
            # We're inside quoted text, skip
            pos = match_start + len(markup)
            continue

        # Skip if this trigger was already extracted (e.g. via slash prefix)
        if icon_text in triggers:
            pos = match_start + len(markup)
            continue
        triggers.append(icon_text)
        # Remove this trigger icon from effect
        effect = effect.replace(markup, "", 1)
        pos = match_start + len(markup)

    effect = effect.strip()

    return triggers, use_limit, effect


# Icons that can OPEN an ability — the line-start triggers seen in the corpus.
ABILITY_TRIGGER_ICONS = (
    "toujyou",
    "live_start",
    "kidou",
    "jyouji",
    "live_success",
    "jidou",
)


def _split_concatenated_abilities(text: str) -> str:
    """Put an ability that follows a sentence end onto its own line.

    Most cards separate abilities with a newline, but a couple were scraped as one
    continuous line (e.g. PL!S-PR-013-PR: 登場 then ライブ開始時). Splitting on
    "\\n" alone then produced ONE ability whose trigger was read from the first
    icon, so the second trigger vanished and the card looked like it had no such
    ability at all.

    The boundary is deliberately `。<trigger icon>`: a mid-line trigger icon is
    almost always a quoted reference (「{{jyouji.png|常時}}…」を得る) or the slash
    form `{{toujyou.png|登場}}/{{live_start.png|ライブ開始時}}`, neither of which
    starts a new ability. Requiring the sentence end keeps those intact.
    """
    for icon in ABILITY_TRIGGER_ICONS:
        marker = "\u3002{{" + icon + ".png|"
        while marker in text:
            text = text.replace(marker, "\u3002\n{{" + icon + ".png|", 1)
    return text


def extract_abilities_from_card(card_id: str, card: dict) -> list:
    """Extract all abilities from a single card."""
    abilities = []

    ability_text = card.get("ability", "")
    if not ability_text:
        return abilities

    # Break apart abilities that were scraped onto a single line (see helper).
    ability_text = _split_concatenated_abilities(ability_text)

    # Split by newline for multiple abilities
    ability_lines = ability_text.split("\n")

    for i, line in enumerate(ability_lines):
        line = line.strip()
        if not line:
            continue

        # Check if this is a continuation line (starts with ・)
        if line.startswith("・"):
            # Append to previous ability
            if abilities:
                abilities[-1]["full_text"] += "\n" + line
                abilities[-1]["triggerless_text"] += "\n" + line
            continue

        # Check if this is a parenthetical note (wrapped in parentheses)
        # These should be appended to the previous ability
        if (line.startswith("(") and line.endswith(")")) or (
            line.startswith("（") and line.endswith("）")
        ):
            if abilities:
                abilities[-1]["full_text"] += "\n" + line
                abilities[-1]["triggerless_text"] += "\n" + line
            else:
                # Standalone parenthetical note - not an ability, just explanatory
                # (e.g. "(必要ハートを確認する時、エールで出たALLブレードは…)" or
                # "(エールで出たスコア1つにつき…)" ) — no trigger icon, so not an ability.
                abilities.append(
                    {
                        "card_id": card_id,
                        "full_text": line,
                        "triggerless_text": "",
                        "use_limit": None,
                        "triggers": [],
                        "trigger_count": 0,
                        "ability_index": i,
                        "is_null": True,
                    }
                )
            continue

        # Check if this line starts with a trigger pattern (new ability)
        # If it doesn't have a trigger but the previous ability had one, it might be a continuation
        triggers, use_limit, effect = extract_trigger(line)

        # Check if this is a continuation of a previous ability (no trigger, but previous had trigger)
        # This handles cases like "回答がチョコミントの場合、..." which are conditional outcomes
        if not triggers and abilities and abilities[-1]["trigger_count"] > 0:
            # Check if this looks like a conditional outcome (starts with "回答が" or similar patterns)
            if line.startswith("回答が") or line.startswith("場合") or "の場合" in line:
                # Append to previous ability
                abilities[-1]["full_text"] += "\n" + line
                abilities[-1]["triggerless_text"] += "\n" + line
                continue
            # Check if this is a fragment continuation (starts with "とき、" or similar)
            # This handles cases where abilities are split incorrectly across newlines
            if (
                line.startswith("とき、")
                or line.startswith("なら、")
                or line.startswith("場合、")
            ):
                # Append to previous ability
                abilities[-1]["full_text"] += line
                abilities[-1]["triggerless_text"] += line
                continue

        # If this line has no trigger at all, treat it as a note (is_null: True)
        # Only parse as regular ability if it has trigger brackets
        if not triggers:
            abilities.append(
                {
                    "card_id": card_id,
                    "full_text": line,
                    "triggerless_text": "",
                    "use_limit": None,
                    "triggers": [],
                    "trigger_count": 0,
                    "ability_index": i,
                    "is_null": True,
                }
            )
        else:
            abilities.append(
                {
                    "card_id": card_id,
                    "full_text": line,
                    "triggerless_text": effect,
                    "use_limit": use_limit,
                    "once_per_turn": use_limit == 1 if use_limit else False,
                    "triggers": triggers,
                    "trigger_count": len(triggers),
                    "ability_index": i,
                }
            )

    return abilities


# Japanese color → heartXX mapping (matches BladeColor enum order 0-5 = heart01-06)
_JP_HEART_MAP = {
    "\u6843": "01",  # 桃 → heart01
    "\u8d64": "02",  # 赤 → heart02
    "\u9ec4": "03",  # 黄 → heart03
    "\u7dd1": "04",  # 緑 → heart04
    "\u9752": "05",  # 青 → heart05
    "\u7d2b": "06",  # 紫 → heart06
}
_JP_HEART_PATTERN = (
    r"\uff3b([\u6843\u8d64\u9ec4\u7dd1\u9752\u7d2b])\u30cf\u30fc\u30c8\uff3d"
)
_JP_HEART_RE = re.compile(_JP_HEART_PATTERN)


def _normalize_heart_notation(text: str) -> str:
    """Replace ［色名ハート］ with {{heart_XX.png|heartXX}}."""

    def _repl(m):
        color = m.group(1)
        num = _JP_HEART_MAP.get(color)
        if num:
            return f"{{{{heart_{num}.png|heart{num}}}}}"
        return m.group(0)

    return _JP_HEART_RE.sub(_repl, text)


def _parse_sample(sample):
    """Parse one grouped ability into its (cost, effect) pair.

    Single parsing owner: parser.parse_ability handles phase-gate extraction,
    cost/effect split, condition back-fill, activation position, tree
    normalization, and cost promotion.

    A crash means the ability would silently do nothing in game, so it is
    surfaced loudly and re-raised rather than baked into bytecode unnoticed.
    """
    try:
        parsed = parse_ability(sample["triggerless_text"])
    except Exception:
        print("ERROR: parse_ability crashed — ability would be a no-op!")
        print(f"  text: {sample['triggerless_text'][:120]}")
        raise
    effect = parsed.get("effect", {})
    if isinstance(effect, dict) and "actions" in effect and not effect.get("actions"):
        print(
            f"Warning: Effect parsed with empty actions: "
            f"{sample['triggerless_text'][:100]}"
        )
        print(f"Effect dict: {effect}")
    _enrich_effect_type(effect, triggerless=sample["triggerless_text"])
    return parsed.get("cost"), effect


def _repository_root() -> Path:
    return Path(__file__).parent.parent.parent


def extract_all_abilities(cards_file: Path) -> dict:
    """Extract all abilities from cards.json."""
    with open(cards_file, encoding="utf-8") as f:
        cards = json.load(f)

    # Handle both dict and list formats
    cards_dict = (
        {card.get("card_no", str(i)): card for i, card in enumerate(cards)}
        if isinstance(cards, list)
        else cards
    )

    # Group by full_text. The first ability to claim a text is the one that
    # gets parsed, so the sample is captured as the group is formed. Looking it
    # up afterwards meant rescanning every ability collected so far, once per
    # group.
    groups: dict = {}
    total_abilities = 0
    for card_id, card in cards_dict.items():
        for ability in extract_abilities_from_card(card_id, card):
            ability["full_text"] = _normalize_heart_notation(ability["full_text"])
            ability["triggerless_text"] = _normalize_heart_notation(
                ability["triggerless_text"]
            )
            total_abilities += 1
            example = f"{card_id} | {card.get('name', '')} (ab#{ability['ability_index']})"
            full_text = ability["full_text"]
            if full_text in groups:
                groups[full_text]["cards"].append(example)
            else:
                groups[full_text] = {"sample": ability, "cards": [example]}

    unique_abilities = []
    for group in groups.values():
        sample = group["sample"]
        card_examples = group["cards"]
        # Notes without triggers are recorded as-is and never parsed.
        is_null = bool(sample.get("is_null", False))
        cost, effect = (None, None) if is_null else _parse_sample(sample)
        unique_abilities.append(
            {
                "full_text": sample["full_text"],
                "triggerless_text": sample["triggerless_text"],
                "card_count": len(card_examples),
                "cards": card_examples,
                "triggers": ", ".join(sample["triggers"])
                if sample["triggers"]
                else None,
                "use_limit": sample["use_limit"],
                "is_null": is_null,
                "cost": cost,
                "effect": effect,
            }
        )

    # Sort by card count
    unique_abilities.sort(key=lambda x: -x["card_count"])

    # Compute repository-relative source path
    try:
        rel_source = cards_file.relative_to(_repository_root()).as_posix()
    except ValueError:
        rel_source = cards_file.as_posix()

    # No generated_at/engine_commit stamps here (B4): they made every
    # regen dirty. Provenance lives in cards/build/generation_manifest.json.
    return {
        "schema": "extracted_abilities.v1",
        "generated_by": "cards/ability_extraction/extract_card_abilities.py",
        "source_file": rel_source,
        "parser_version": "1.0",
        "statistics": {
            "total_cards": len(cards_dict),
            "cards_with_abilities": sum(
                1 for c in cards_dict.values() if c.get("ability")
            ),
            "total_abilities": total_abilities,
            "unique_abilities": len(unique_abilities),
        },
        "unique_abilities": unique_abilities,
    }


def _count_issues(semantic_issues, group_filter_issues):
    """Per-rule issue counts for baseline comparison."""
    counts = {}
    for rule_name, *_ in semantic_issues:
        counts[rule_name] = counts.get(rule_name, 0) + 1
    if group_filter_issues:
        counts["group_filters"] = len(group_filter_issues)
    return counts


def main():
    ap = argparse.ArgumentParser(description="Extract card abilities from cards.json")
    ap.add_argument(
        "--check",
        action="store_true",
        help="Fail (exit 1) if validation issues exceed the baseline in "
        "validation_baseline.json",
    )
    ap.add_argument(
        "--update-baseline",
        action="store_true",
        help="Rewrite validation_baseline.json with current issue counts",
    )
    ap.add_argument(
        "--validate-only",
        action="store_true",
        help="Extract and validate WITHOUT writing abilities.json or "
        "regenerating bytecode/decoders (for CI round-trip checks)",
    )
    args = ap.parse_args()

    cards_file = Path(__file__).parent.parent / "cards.json"
    output_file = Path(__file__).parent.parent / "abilities.json"
    baseline_file = Path(__file__).parent / "validation_baseline.json"

    print(f"Extracting abilities from {cards_file}...")
    result = extract_all_abilities(cards_file)

    print(
        f"Found {result['statistics']['total_abilities']} abilities across {result['statistics']['cards_with_abilities']} cards"
    )
    print(f"Unique abilities: {result['statistics']['unique_abilities']}")

    # Post-process: infer actions, apply targeted fixes
    result = process_abilities(result)

    # Parser-owned condition routes (§2.2): stamp the evaluator discriminant
    # onto every Location/Comparison/Resource/State condition once on the IR so
    # the engine dispatches on the emitted route instead of re-deriving
    # precedence from sibling field presence.
    from parser_routes import missing_or_invalid_routes, stamp_condition_routes

    for _ab in result["unique_abilities"]:
        stamp_condition_routes(_ab)
    _route_issues = []
    for _ab in result["unique_abilities"]:
        _route_issues.extend(missing_or_invalid_routes(_ab))
    if _route_issues:
        print(
            f"CONDITION ROUTE GATE: {len(_route_issues)} route-family condition(s) "
            "without a valid parser-emitted condition_route (hard failure):"
        )
        for issue in _route_issues[:40]:
            print(f"  {issue}")
        sys.exit(1)

    # Parser-owned per-unit counting modes (§5.2): stamp the counting-branch
    # discriminant onto every per-unit effect once on the IR so the engine's
    # gain/constant/draw chains dispatch on the emitted mode instead of
    # re-deriving precedence from sibling fields.
    from parser_per_unit import missing_or_invalid_modes, stamp_per_unit_modes

    for _ab in result["unique_abilities"]:
        stamp_per_unit_modes(_ab)
    _mode_issues = []
    for _ab in result["unique_abilities"]:
        _mode_issues.extend(missing_or_invalid_modes(_ab))
    if _mode_issues:
        print(
            f"PER-UNIT MODE GATE: {len(_mode_issues)} per-unit effect(s) "
            "without a valid parser-emitted per_unit_mode (hard failure):"
        )
        for issue in _mode_issues[:40]:
            print(f"  {issue}")
        sys.exit(1)

    # Parser-owned energy placement shape (R9): stamp the runtime branch
    # discriminant onto every `place_energy_under_member` effect once on the IR
    # so neither engine re-derives it from source/destination/state_change.
    from parser_energy import missing_or_invalid_shapes, stamp_energy_place_shapes

    for _ab in result["unique_abilities"]:
        stamp_energy_place_shapes(_ab)
    _shape_issues = []
    for _ab in result["unique_abilities"]:
        _shape_issues.extend(missing_or_invalid_shapes(_ab))
    if _shape_issues:
        print(
            f"ENERGY PLACE SHAPE GATE: {len(_shape_issues)} energy placement "
            "effect(s) without a valid parser-emitted energy_place_shape "
            "(hard failure):"
        )
        for issue in _shape_issues[:40]:
            print(f"  {issue}")
        sys.exit(1)

    # Parser-owned `自動` watch-event subscription: stamp once on the IR so
    # neither Rust nor C re-derives event families from condition field shape.
    from parser_watch import classify_watch_tags

    for _ab in result["unique_abilities"]:
        _ab.update(classify_watch_tags(_ab))

    # Clause-to-IR gate. The checks below only see keys that were emitted; this
    # one sees a printed qualifier that produced no field at all.
    from clause_linter import lint_clauses, lint_residual_keywords, load_baseline

    clause_issues = lint_clauses(result["unique_abilities"])
    # Reverse direction: high-risk printed qualifiers with no plausible IR
    # field. Known-benign pairs live in a reviewed baseline; a NEW pair is a
    # candidate parser drop and fails the same hard gate as the forward rules.
    residual_issues = lint_residual_keywords(
        result["unique_abilities"], load_baseline()
    )
    clause_issues.extend(residual_issues)
    if clause_issues:
        print(
            f"CLAUSE LINTER: {len(clause_issues)} printed-clause/IR mismatches "
            "(hard failure):"
        )
        for issue in clause_issues:
            print(f"  [{issue['rule']}] {issue['card']}: {issue['detail']}")
            print(f"      {issue['text']}")
        sys.exit(1)
    print("Clause linter: 0 printed-clause/IR mismatches; 0 new residual qualifiers.")

    # Custom-action gate: an untyped clause must fail extraction, not ship
    # as a silent in-game no-op (the engine's Custom arm logs and does
    # nothing; "custom" is no longer whitelisted by the validator either).
    def _find_custom(node, trail=""):
        hits = []
        if isinstance(node, dict):
            if node.get("action") == "custom":
                hits.append(trail)
            for k, v in node.items():
                hits.extend(_find_custom(v, f"{trail}/{k}"))
        elif isinstance(node, list):
            for i, v in enumerate(node):
                hits.extend(_find_custom(v, f"{trail}[{i}]"))
        return hits

    custom_hits = []
    for _i, _ab in enumerate(result["unique_abilities"]):
        for _trail in _find_custom(_ab):
            custom_hits.append(f"idx {_i} {_ab.get('cards')}{_trail}")
    if custom_hits:
        print(
            f"CUSTOM GATE: {len(custom_hits)} untyped (custom) action node(s) "
            "— hard failure (add a parser handler for the clause shape):"
        )
        for h in custom_hits:
            print(f"  {h}")
        sys.exit(1)
    print("Custom gate: 0 untyped action nodes.")
    _swallowed = swallowed_parse_error_counts()
    if _swallowed:
        print("Swallowed parse errors (counted, A6):")
        for _site, _n in sorted(_swallowed.items()):
            print(f"  {_site}: {_n}")

    if not args.validate_only:
        # newline="\n" (P12): without it, Windows text mode rewrites every
        # \n json.dump emits to CRLF; gitattributes normalizes on commit, but
        # the working file then differs byte-for-byte from the committed one.
        with open(output_file, "w", encoding="utf-8", newline="\n") as f:
            json.dump(result, f, ensure_ascii=False, indent=2)

        print(f"Output written to {output_file}")
    else:
        print("--validate-only: abilities.json left untouched.")

    # Run basic validation: check for known gap patterns
    semantic_issues = _validate_semantic(result["unique_abilities"])
    group_filter_issues = _validate_group_filters(result["unique_abilities"])
    print("Validation complete.")

    current = _count_issues(semantic_issues, group_filter_issues)
    if args.update_baseline:
        with open(baseline_file, "w", encoding="utf-8", newline="\n") as f:
            json.dump(current, f, indent=2, sort_keys=True)
            f.write("\n")
        print(f"Baseline written to {baseline_file}")
    elif args.check:
        if not baseline_file.exists():
            print(f"ERROR: {baseline_file} missing. Run with --update-baseline first.")
            sys.exit(1)
        with open(baseline_file, encoding="utf-8") as f:
            baseline = json.load(f)
        regressions = {
            rule: (base, current.get(rule, 0))
            for rule, base in baseline.items()
            if current.get(rule, 0) > base
        }
        improvements = {
            rule: (base, current[rule])
            for rule, base in baseline.items()
            if current.get(rule, 0) < base
        }
        new_rules = sorted(set(current) - set(baseline))
        for rule in new_rules:
            regressions[rule] = (0, current[rule])
        if regressions:
            print("VALIDATION REGRESSIONS (current > baseline):")
            for rule in sorted(regressions):
                base, now = regressions[rule]
                print(f"  {rule}: {base} -> {now}")
            print("Fix the parser or refresh the baseline with --update-baseline.")
            sys.exit(1)
        if improvements:
            print("Validation improved (counts lower than baseline):")
            for rule in sorted(improvements):
                base, now = improvements[rule]
                print(f"  {rule}: {base} -> {now}")
            print("Consider refreshing the baseline with --update-baseline.")
        print("--check passed: no validation regressions.")

    if args.validate_only:
        return

    # Auto-regenerate bytecode so abilities_gen.rs stays in sync.
    # compile_abilities.py unconditionally rewrites build/abilities.bin, so
    # there is nothing to invalidate first. Do NOT delete it afterwards: the
    # `gba` feature include_bytes!s that path, so removing it breaks the build.
    compile_script = Path(__file__).parent.parent / "compile_abilities.py"
    if not compile_script.exists():
        # A6: silently skipping bytecode regen left stale artifacts that
        # looked fresh. A missing compiler is a hard failure.
        sys.exit(f"ERROR: compile_abilities.py not found at {compile_script}.")
    if compile_script.exists():
        result = subprocess.run(
            [sys.executable, str(compile_script)],
            cwd=compile_script.parent,
        )
        if result.returncode != 0:
            sys.exit(
                f"ERROR: compile_abilities.py failed ({result.returncode}); "
                "bytecode and decoders are now stale."
            )
        print("Bytecode regenerated.")
        for line in (result.stdout or "").splitlines()[-5:]:
            print(f"  {line}")

    # Auto-regenerate the Rust decoders so a NEW field added to
    # engine/src/core/card/{condition,effect}.rs is picked up without a separate
    # manual step. These are generated FROM the card module, so they only change
    # when it does.
    decoder_scripts = [
        compile_script.parent / "generate_effect_decoder.py",
        compile_script.parent / "generate_condition_decoder.py",
    ]
    for dec in decoder_scripts:
        if not dec.exists():
            sys.exit(f"ERROR: decoder generator not found at {dec}.")
        if dec.exists():
            dr = subprocess.run([sys.executable, str(dec)], cwd=dec.parent)
            if dr.returncode != 0:
                # A6: decoders are the ground truth for wire-key validation
                # below — validating against stale decoders is worse than
                # not validating. Hard-fail like the compile step.
                sys.exit(
                    f"ERROR: {dec.name} failed ({dr.returncode}); "
                    "decoders are stale — refusing to validate against them."
                )

    # Decoders are current now, so they are the ground truth for which keys the
    # engine will actually read. Anything else is skipped silently at runtime.
    _validate_wire_keys(
        compile_script.parent / "abilities.json", compile_script.parent
    )




def _validate_wire_keys(abilities_path: Path, cards_dir: Path) -> None:
    """Fail when abilities.json carries a key the Rust decoder does not recognise.

    The recognised sets are read back from the generated decoders and the
    hand-written ability/trigger-event decoders, so they cannot drift from the
    structs: a field the engine gains is accepted as soon as its decoder arm
    exists, and a key the parser invents is rejected here instead of being
    skipped silently at runtime (the decoders' catch-all drops unknown keys).
    """
    import compile_abilities

    engine_src = cards_dir.parent / "engine" / "src" / "ability"
    effect_src = (engine_src / "effect_decoder_gen.rs").read_text(encoding="utf-8")
    cond_src = (engine_src / "condition_decoder_gen.rs").read_text(encoding="utf-8")
    vm_src = (engine_src / "vm.rs").read_text(encoding="utf-8")

    # Effect fields dispatch either to a core local (`effect.field = …` for
    # AbilityEffect's own fields, `compound.field = …` for CompoundBranch,
    # `ek.some_field = …` for the EffectFilter accumulator); `action` is read
    # by the caller and `text` is a core local, so both are covered explicitly.
    effect_keys = set(
        re.findall(
            r'"([a-z0-9_]+)" => \{ (?:\*[a-z_]|ek\.|effect\.|compound\.)',
            effect_src,
        )
    )
    effect_keys |= {"action"}
    cond_keys = set(re.findall(r'"([a-z0-9_]+)" => \{ l\.', cond_src))
    cond_keys |= {"text", "trigger_event", "type"}

    def vm_block(start: str, end: str) -> str:
        i = vm_src.index(start)
        return vm_src[i : vm_src.index(end, i)]

    ability_keys = set(
        re.findall(
            r'"([a-z0-9_]+)" =>',
            vm_block("fn decode_ability(", "\nfn decode_ability_cost("),
        )
    )
    trigger_event_keys = set(
        re.findall(
            r'"([a-z0-9_]+)" =>',
            vm_block("fn read_trigger_event_value(", "\n    }\n"),
        )
    )

    data = json.loads(abilities_path.read_text(encoding="utf-8"))
    condition_types = set(compile_abilities.COND_TO_VARIANT_TAG)
    unknown = collections.Counter()
    example = {}

    def check(node, allowed, kind, where):
        for key in node:
            if key not in allowed:
                unknown[(kind, key)] += 1
                example.setdefault((kind, key), where)

    def check_trigger_event(event, where):
        check(event, trigger_event_keys, "trigger_event", where)
        for i, child in enumerate(event.get("events") or []):
            if isinstance(child, dict):
                check_trigger_event(child, f"{where}.events[{i}]")

    def walk(value, where):
        if isinstance(value, dict):
            for key, child in value.items():
                if key == "trigger_event":
                    if isinstance(child, dict):
                        check_trigger_event(child, f"{where}.trigger_event")
                    continue
                walk(child, f"{where}.{key}")
            if "action" in value:
                check(value, effect_keys, "effect", where)
            elif value.get("type") in condition_types:
                check(value, cond_keys, "condition", where)
        elif isinstance(value, list):
            for i, child in enumerate(value):
                walk(child, f"{where}[{i}]")

    for i, ability in enumerate(data["unique_abilities"]):
        where = f"unique_abilities[{i}]"
        check(
            ability,
            ability_keys | {"cards", "card_count"},
            "ability",
            where,
        )
        walk(
            {k: v for k, v in ability.items() if k not in ("cards", "card_count")},
            where,
        )

    if unknown:
        print(
            "\n  UNKNOWN WIRE KEYS (the decoder would skip these silently):"
        )
        for (kind, key), count in sorted(unknown.items()):
            print(
                _encode_safe(
                    f"  {kind}.{key}: {count} (e.g. {example[(kind, key)]})"
                )
            )
        sys.exit(1)
    print("    Every ability/effect/condition key is recognised by the Rust decoder.")


BRACKET_RE = re.compile(r"[『「]([^』」]+)[』」]")
FILTER_FIELDS = {
    "group_names",
    "exclude_group_names",
    "characters",
    "exclude_characters",
    "card_names",
    # `counted_by` names the groups whose effects observe a `count_as_multiple`
    # weight — 「自分の『lily white』のカードの効果によって」 (PL!-pb2-041-L). It is not
    # a card filter, so it must never be used as one, but a 『X』 in the text IS
    # accounted for by it and the validator below should not report it as unfiltered.
    "counted_by",
}


def _walk_filters(obj):
    """Recursively walk JSON and return all (value, field_name) pairs from filter fields.
    Excludes 'text' keys since those are raw descriptions, not structured filters."""
    filters = set()
    if isinstance(obj, dict):
        for key, value in obj.items():
            if key == "text":
                continue
            if key in FILTER_FIELDS and isinstance(value, list):
                for item in value:
                    if isinstance(item, str):
                        filters.add((item, key))
            if isinstance(value, (dict, list)):
                filters.update(_walk_filters(value))
    elif isinstance(obj, list):
        for item in obj:
            if isinstance(item, (dict, list)):
                filters.update(_walk_filters(item))
    return filters


def _validate_group_filters(abilities):
    """Check that every bracketed 『X』 name in ability text has a corresponding
    group_names/characters filter somewhere in the JSON structure."""
    issues = []
    for a in abilities:
        text = a.get("full_text", "") + a.get("triggerless_text", "")
        bracketed = set(BRACKET_RE.findall(text))
        if not bracketed:
            continue

        # Normalize variants
        def variants(name):
            v = {name}
            # Character names are PRINTED with a space (「渡辺 曜」) but stored
            # normalized without one ("渡辺曜"), so the bracket text never
            # equals the filter value unless the stripped form is a variant
            # too. Without this every spaced name was a false positive, which
            # is worse than no check: it buries real gaps in noise.
            ws = "".join(name.split())
            if ws != name:
                v.add(ws)
            if "!" in name:
                v.add(name.replace("!", "！"))
            if "！" in name:
                v.add(name.replace("！", "!"))
            if "µ" in name:
                v.add(name.replace("µ", "μ"))
            if "μ" in name:
                v.add(name.replace("μ", "µ"))
            return v

        filter_values = {fv for fv, _ in _walk_filters(a)}

        for name in bracketed:
            if "{{" in name:
                continue  # skip template/ability text, not a card/group name
            # Skip card names introduced with カード名が/カード名は — they're not group/character filters
            # Both 『』 and 「」 bracket styles are used in card texts
            card_name_ctx = re.search(
                rf"カード名(?:が|は)[『「]{re.escape(name)}[』」]", text
            )
            if card_name_ctx:
                continue
            if not (variants(name) & filter_values):
                card_list = a.get("cards", [])
                text_preview = a.get("full_text", "")[:80]
                issues.append(
                    f'  『{name}』 in "{text_preview}…" — {card_list[0] if card_list else "?"}'
                )
                break  # one report per ability

    if issues:
        print(
            f"\n  GROUP FILTER ISSUES ({len(issues)} abilities with missing group_names):"
        )
        for issue in issues:
            print(_encode_safe(issue))
    else:
        print("    All bracketed names have matching filter fields.")
    return issues


if __name__ == "__main__":
    main()
