"""
tests/test_rebuild_carry_over.py

`cards/redownload_all.py` rebuilds every entry from the card-list API. Two fields
in cards.json do NOT come from that API, and a rebuild silently empties both:

1. `faq` — the official Q&A rulings are curated into `cards/qa_data.json` and
   attached per card in cards.json, which makes cards.json the only copy. The
   2026-10 corpus swap dropped the rulings for 415 of 2690 cards; nothing failed,
   because `faq: []` is a perfectly valid empty list.
2. Cards the list endpoint has stopped returning — PL!HS-pb1-004 … -016 as of
   2026-10 — which simply vanish if the download is treated as authoritative.

Both are now carried over from the previous corpus, and both are tested here
because the failure mode of a rebuild is "quietly less data", not "crash".

Run: python cards/ability_extraction/tests/test_rebuild_carry_over.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", ".."))

from redownload_all import carry_over_faq, carry_over_missing  # noqa: E402


def _faq(name, rel_name=None):
    return [
        {
            "title": "Q1（2026.01.01）",
            "question": "question?",
            "answer": "answer.",
            "relation": [{"card_no": name, "name": rel_name or name}],
        }
    ]


def test_faq_is_restored_when_the_rebuild_left_it_empty():
    previous = {"CARD-001": {"card_no": "CARD-001", "faq": _faq("CARD-001")}}
    entries = {"CARD-001": {"card_no": "CARD-001", "faq": []}}

    carry_over_faq(entries, previous)

    assert entries["CARD-001"]["faq"] == previous["CARD-001"]["faq"], (
        "a rebuilt entry must inherit the rulings the API cannot supply"
    )


def test_restored_faq_is_a_copy_not_a_shared_reference():
    previous = {"CARD-001": {"faq": _faq("CARD-001")}}
    entries = {"CARD-001": {"faq": []}}

    carry_over_faq(entries, previous)
    entries["CARD-001"]["faq"][0]["answer"] = "mutated"

    assert previous["CARD-001"]["faq"][0]["answer"] == "answer.", (
        "mutating the rebuilt corpus must not reach back into the previous one"
    )


def test_faq_the_download_already_produced_wins():
    previous = {"CARD-001": {"faq": _faq("OLD")}}
    entries = {"CARD-001": {"faq": _faq("NEW")}}

    carry_over_faq(entries, previous)

    assert entries["CARD-001"]["faq"][0]["relation"][0]["name"] == "NEW", (
        "the carry-over is a fallback, not an overwrite"
    )


def test_relation_names_are_refreshed_from_the_new_corpus():
    # Upstream respaced several group names (`lilywhite` -> `lily white`), so a
    # carried-over ruling can quote a name the corpus no longer uses.
    previous = {
        "CARD-001": {"faq": _faq("CARD-002", rel_name="lilywhite")},
        "CARD-002": {"name": "lilywhite"},
    }
    entries = {
        "CARD-001": {"faq": []},
        "CARD-002": {"name": "lily white"},
    }

    carry_over_faq(entries, previous)

    assert entries["CARD-001"]["faq"][0]["relation"][0]["name"] == "lily white"


def test_cards_the_api_no_longer_lists_are_carried_over():
    previous = {"GONE-001": {"card_no": "GONE-001", "name": "delisted"}}
    entries = {"STILL-001": {"card_no": "STILL-001"}}

    carried = carry_over_missing(entries, previous)

    assert carried == ["GONE-001"]
    assert entries["GONE-001"]["name"] == "delisted"


def test_carry_over_uses_the_given_corpus_not_the_file_on_disk():
    # --prev exists precisely so the carry-over source is explicit; reading
    # cards.json behind the caller's back would make the flag a lie.
    previous = {"GONE-001": {"card_no": "GONE-001"}}
    entries = {}

    carry_over_missing(entries, previous)

    assert set(entries) == {"GONE-001"}


def test_nothing_to_carry_reports_nothing():
    entries = {"CARD-001": {"faq": _faq("CARD-001")}}
    assert carry_over_faq(entries, {"CARD-001": {"faq": _faq("CARD-001")}}) == 0
    assert carry_over_missing(entries, {"CARD-001": {}}) == []


if __name__ == "__main__":
    import sys

    from _runner import run_module

    # Every other test module exits with run_module's status. Without sys.exit
    # a failure here returned 0, so CI's wire-contract loop could not fail on
    # this module at all.
    sys.exit(run_module(globals()))
