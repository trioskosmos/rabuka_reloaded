"""
tests/test_cost_comparison.py

The merged cost reader `extract_cost_comparison` — ONE function, one vocabulary,
tested against every printed shape the sweep measured the four old
implementations on (docs/PARSER_CONSOLIDATION_SWEEP.md §F5 item 4).

Why these seven: the sweep found four implementations that no two of agreed on
all six shapes — `extract_cost_limit` missed 「より大きい」,
`extract_cost_limit_with_operator` missed 「コスト3の」 and 「3コスト以上」, the
inline regex matched only 以上, and the range regex was a fourth concept. The
divergent forms appear on 0 cards in the corpus, so no gameplay test could
separate the implementations; only a direct table on the reader can. Each row
below is a shape at least one old implementation got wrong or dropped.

Run: python cards/ability_extraction/tests/test_cost_comparison.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from parser_utils import (
    extract_cost_comparison,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_cost_values,
    extract_operator,
)

# (text, full expected comparison, plus the wrapper answers the sweep tabulated)
CASES = [
    # コストN以上 — the common shape. All four old implementations agreed.
    ("コスト3以上のメンバー", {"value": 3, "operator": ">=", "is_original": False, "range": None}),
    # A bare 「コスト3の」 is an EQUALITY, not "no operator". The old primary
    # returned a bare value and the old secondary returned None, so callers
    # paired them with `extract_operator(text) or "="` and disagreed.
    ("コスト3のメンバー", {"value": 3, "operator": "=", "is_original": False, "range": None}),
    # 元々のコスト — is_original is first-class, so the one corpus card using it
    # (PL!-bp6-019-L Music S.T.A.R.T!!, cost 17) keeps its three fields in one read.
    ("元々のコストが3以上のメンバー", {"value": 3, "operator": ">=", "is_original": True, "range": None}),
    # より大きい — the shape the old PRIMARY reader missed entirely. Latent on 0
    # cards, which is exactly why it needs a direct test.
    ("コスト3より大きいメンバー", {"value": 3, "operator": ">", "is_original": False, "range": None}),
    # より小さい — the other latent operator class.
    ("コスト3より小さいメンバー", {"value": 3, "operator": "<", "is_original": False, "range": None}),
    # 未満 — spelled without コスト immediately before the number in some texts.
    ("コスト3未満のメンバー", {"value": 3, "operator": "<", "is_original": False, "range": None}),
    # Nコスト以上 — the count-first spelling the old secondary missed.
    ("3コスト以上のメンバー", {"value": 3, "operator": ">=", "is_original": False, "range": None}),
    # A range is a first-class return, not a fourth concept.
    (
        "コスト3以上5以下のメンバー",
        {"value": 3, "operator": ">=", "is_original": False, "range": {"min": 3, "max": 5}},
    ),
]


def test_seven_shapes_read_as_one_vocabulary():
    for text, expected in CASES:
        got = extract_cost_comparison(text)
        assert got == expected, f"{text!r}: expected {expected}, got {got}"


def test_wrappers_agree_with_the_reader():
    """extract_cost_limit / _with_operator stay thin wrappers over the reader."""
    for text, expected in CASES:
        assert extract_cost_limit(text) == expected["value"], text
        assert extract_cost_limit_with_operator(text) == (
            expected["value"],
            expected["operator"],
        ), text
    # The 元々 form is the one where the old operator helper could disagree with
    # the value helper: the pair must read is_original together or not at all.
    assert extract_operator("元々のコストが3以上のメンバー") == ">="
    assert extract_operator("コスト3以上5以下のメンバー") == ">="


def test_bare_cost_is_equality_only_in_the_merged_reader():
    """「コスト3の」 is "=" — but only extract_cost_comparison says so.

    extract_operator reads the comparison suffixes (以上/以下/より大きい/…); a
    bare 「コスト3の」 carries no suffix, so it stays None there. The equality is
    decided by the one reader, which is what the pair helper returns; a caller
    asking extract_operator alone is asking about a suffix that is not printed.
    """
    assert extract_cost_comparison("コスト3のメンバー")["operator"] == "="
    assert extract_operator("コスト3のメンバー") is None
    # The pair helper still answers the equality, so no caller has to re-derive it.
    assert extract_cost_limit_with_operator("コスト3のメンバー") == (3, "=")


def test_range_wrapper_carries_both_bounds():
    """A range is a first-class return, not a fourth concept."""
    got = extract_cost_comparison("コスト3以上5以下のメンバー")
    assert got["range"] == {"min": 3, "max": 5}, got
    assert got["value"] == 3 and got["operator"] == ">=", got
    # A non-range shape must not invent a range.
    assert extract_cost_comparison("コスト3以上のメンバー")["range"] is None


def test_discrete_value_list_is_a_separate_reader():
    """「コストが10か20の」 is a discrete set, not a range — kept distinct on purpose."""
    assert extract_cost_values("コストが10か20のメンバーカード") == [10, 20]
    # A range text is not a value list.
    assert extract_cost_values("コスト3以上5以下のメンバー") is None


def test_unreadable_text_is_none_not_zero():
    """A clause with no cost comparison must read as absent, not as cost 0."""
    for text in ("メンバーを1人選ぶ", "『μ's』のカードを1枚手札に加える", ""):
        assert extract_cost_comparison(text) is None, text
        assert extract_cost_limit(text) is None, text
        assert extract_cost_limit_with_operator(text) is None, text


if __name__ == "__main__":
    from _runner import run_module

    sys.exit(run_module(globals()))
