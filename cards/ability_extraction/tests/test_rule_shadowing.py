"""
tests/test_rule_shadowing.py

The "which splitter wins must not matter" invariant (F2 item 4).

The effect registry is first-match-wins with the order fixed by the dispatch
list's indices (docs/PARSER_CONSOLIDATION_SWEEP.md §F2: "a NARROWER phrase must
come before a broader one"). This test turns that hand-maintained invariant
into a checked one: for every text that ACTUALLY reaches effect dispatch, if
more than one declared matcher rule accepts it, the FULL dispatched parse must
be identical no matter which of the tied rules is placed first.

Why "actually reaches dispatch" matters — measured, not assumed. Sampling each
ability's full triggerless text (the obvious surface) found exactly one
double-matched text and would have deleted a rule over it. Sampling the
surface dispatch really sees found the same text — it IS re-parsed whole at
least once — plus every leg text, 1558 in all. On that surface:

* no text is matched by two declared rules any more. The one that used to be
  (PL!N-bp3-011-P/R's 「…コストが同じ場合…同じことを行う」, by
  _set_blade_same_thing_gain and the now-retired _set_blade_equal_gain) was
  resolved by narrowing the broader blade-gain matcher, and since that matcher
  then matched no real dispatch input it was deleted outright (the registry
  coverage test forbids dead effect rules). The two raw parses also differed
  (one carried `duration: live_end`), so relying on the pipeline to equalize
  them was the fragile part this test was written to police.

That is exactly the distinction this test exists to police: the raw rules
disagree, and only the pipeline makes them agree. If a future change makes the
pipeline stop equalizing them, the rotation below fails and the overlap has to
be resolved by narrowing a matcher, not by hoping the order holds. The rule
pair's story, including the deletion that the golden diff reverted, is in the
comment where _EFFECT_BLADE_SAME_THING_GAIN is defined.

Run: python cards/ability_extraction/tests/test_rule_shadowing.py
(Takes ~a minute: it re-extracts the corpus once to record the dispatch
surface. That is the point — a data-free approximation of the surface is what
made the first version of this test wrong.)
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import parser as P

ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
CORPUS_PATH = os.path.join(ROOT, "abilities.json")
CARDS_PATH = os.path.join(ROOT, "cards.json")


def _declared_rules():
    """(name, handler) for every matcher rule — handler fallbacks excluded.

    Handler fallbacks accept EVERY text by design (`matches` returns True when a
    handler is set), so counting them would make every text look shadowed.
    """
    return [
        (name, h)
        for _prio, name, h in P._effect_registry.sorted_handlers()
        if getattr(h, "handler", None) is None
    ]


def _real_dispatch_surface():
    """Every text `parse_effect` received while extracting the whole corpus."""
    seen = []
    orig = P.parse_effect

    def spy(text, *args, **kwargs):
        if isinstance(text, str):
            seen.append(text)
        return orig(text, *args, **kwargs)

    from extract_card_abilities import extract_all_abilities

    P.parse_effect = spy
    try:
        result = extract_all_abilities(Path(CARDS_PATH))
        P.process_abilities(result)
    finally:
        P.parse_effect = orig
    return seen


def test_shadowed_rules_do_not_change_the_parse():
    reg = P._effect_registry
    hs = reg.sorted_handlers()
    declared = _declared_rules()
    orig_sorted = reg.sorted_handlers

    surface = sorted(set(_real_dispatch_surface()))
    checked = 0
    try:
        for t in surface:
            matched = [(n, h) for n, h in declared if h.matches(t)]
            if len(matched) < 2:
                continue
            checked += 1
            real = P.parse_effect(t)
            names = {n for n, _ in matched}
            for i in range(1, len(matched)):
                # Rotate the i-th tied rule to the front of the matched group,
                # leaving every other handler (declared or fallback) in place.
                order = list(hs)
                pos = [j for j, (_p, n, _h) in enumerate(order) if n in names]
                group = [order[j] for j in pos]
                rotated = [group[i]] + [g for k, g in enumerate(group) if k != i]
                new_order = order[: pos[0]] + rotated + order[pos[-1] + 1 :]
                reg.sorted_handlers = lambda _o=new_order: _o
                try:
                    shadow = P.parse_effect(t)
                finally:
                    reg.sorted_handlers = orig_sorted
                assert shadow == real, (
                    f"rule order changed the parse of {t[:60]!r}: "
                    f"{matched[0][0]} first -> {json.dumps(real, ensure_ascii=False)[:120]}; "
                    f"{matched[i][0]} first -> {json.dumps(shadow, ensure_ascii=False)[:120]}"
                )
    finally:
        reg.sorted_handlers = orig_sorted
    print(
        f"shadow check: {len(surface)} real dispatch texts, {checked} multi-matched"
    )


def test_declared_rules_are_the_matchers_only():
    """The declared/handler split the shadow check relies on stays as measured.

    Handler fallbacks accept EVERY text by design, so counting them as matchers
    would make the shadow check vacuous (everything overlaps everything). 19
    declared matcher rules today (recounted 2026-12-27 after retiring the dead
    blade-equal-gain matcher; the pin had drifted before too): 5 early
    effect_rule_* / blade-limit matchers (2 draw-card, 1 change-state, 2 blade
    limit), 7 structural _set_* singletons (blade conversion ×3 — conversion,
    repeat-clause gain, count set — restriction, cannot-play,
    grant-blade-heart, global modifier), and 7 card-anchored narrow _set_*
    guards (both-players hand keep/shuffle, both draw-then-discard,
    waitroom→deck-bottom followup, both-totals score+heart, chosen-member
    max-heart look, named bottom-mill followup, place-under heart copy). A
    change here means someone added a matcher or converted one to a handler,
    and the shadow check's scope moved with it.
    """
    declared = _declared_rules()
    all_rules = P._effect_registry.sorted_handlers()
    assert len(declared) == 19, f"declared matcher rules changed: {len(declared)}"
    assert len(all_rules) > len(declared), "handler fallbacks vanished?"


if __name__ == "__main__":
    from _runner import run_module

    sys.exit(run_module(globals()))
