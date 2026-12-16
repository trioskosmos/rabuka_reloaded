"""Furthermore/sequential handlers (A9 split, D79).

Leaf module: imports parser_utils / parser_text / parser_perunit /
parser_condh / parser_fields only, plus lazy-delegate
parse_action/parse_condition/parse_effect from parser.py (X12). Band moved
verbatim from parser_cascade.py (self-and-other targeting, reveal-
until-live, furthermore/sequential-duration, compound select,
implicit sequential) together with `_rest_to_discard_node`, the
shared reveal-until helper the band calls (cascade's look band keeps
using it via the re-export). parser_cascade re-exports these names
so parser.py / parser_effect_rules wiring is unchanged.
"""

import re
from typing import List

from parser_utils import (
    EffectPattern,
    SPLIT_LIMIT,
    _UNSET,
    as_int,
    extract_all_groups,
    make_sequential,
)
from parser_text import (
    _fold_standalone_duration,
    _ir_depth_scan,
    _is_real_action,
    _parsed_to_something,
    _quoted_group_names,
    _split_sentences_nesting,
    _strip_duration_prefix,
    split_condition_action,
    strip_parenthetical,
)
from parser_perunit import CHOICE_MARKER
from parser_condh import CONDITION_MARKERS
from parser_fields import _quoted_names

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
