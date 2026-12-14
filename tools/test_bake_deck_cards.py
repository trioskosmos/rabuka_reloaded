"""Tests for the per-deck card index bake (tools/bake_deck_cards.py).

The baker used to emit one full CARD-format blob per deck. That cost 598 MB
across 1,267 decks (each blob re-serialised every card it referenced) and broke
the GBA ROM link. It now emits a single u16 index table pointing into the one
shared `cards.bin`, so these tests pin the two things that can silently go
wrong: the indices must address the *right* records, and deck order must match
the order `platforms/*/src/decks_baked.rs` lists menus in.
"""

import struct
import sys
import unittest
from pathlib import Path

# `from tools import ...` only resolves when the repo root is importable, which it is
# not by default when this file is run directly (`python tools/test_bake_deck_cards.py`).
# Put the repo root on sys.path so the test runs the same way the other suites do.
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from tools import bake_deck_cards as bake


def decode_blob_card_nos(blob: bytes) -> list[str]:
    """card_no of every record in a CARD-format blob, in record order."""
    magic, count, strtab_len = struct.unpack_from("<4sHI", blob)
    assert magic == b"CARD", magic
    length_start = 10 + strtab_len
    data_start = length_start + count
    out = []
    pos = data_start
    for i in range(count):
        length = blob[length_start + i]
        record = blob[pos:pos + length]
        pos += length
        str_idx = struct.unpack_from("<H", record, 0)[0]
        p = 10
        for _ in range(str_idx):
            n = struct.unpack_from("<H", blob, p)[0]
            p += 2 + n
        n = struct.unpack_from("<H", blob, p)[0]
        p += 2
        out.append(blob[p:p + n].decode("utf-8"))
    return out


class IndexTableTests(unittest.TestCase):
    def decode_table(self, table: bytes) -> list[list[int]]:
        """Split the baked table into one index list per deck."""
        self.assertEqual(table[:4], bake.MAGIC)
        count, reserved = struct.unpack_from("<HH", table, 4)
        self.assertEqual(reserved, 0)
        offsets_start = 8
        data_start = offsets_start + (count + 1) * 4
        offsets = struct.unpack_from(f"<{count + 1}I", table, offsets_start)
        self.assertEqual(offsets[0], 0)
        self.assertEqual(offsets[-1] * 2, len(table) - data_start)
        return [
            list(struct.unpack_from(f"<{offsets[i + 1] - offsets[i]}H",
                                    table, data_start + offsets[i] * 2))
            for i in range(count)
        ]

    def test_round_trip_preserves_deck_order_and_dedup(self):
        decks = [[5, 1, 5, 9], [], [0], [2, 3]]
        table = bake.encode_index_table(decks)
        self.assertEqual(self.decode_table(table), decks)

    def test_header_records_deck_count(self):
        table = bake.encode_index_table([[1], [2], [3]])
        self.assertEqual(struct.unpack_from("<H", table, 4)[0], 3)

    def test_empty_table_is_header_only(self):
        table = bake.encode_index_table([])
        self.assertEqual(len(table), 8 + 4)
        self.assertEqual(self.decode_table(table), [])


class ResolveTests(unittest.TestCase):
    def setUp(self):
        self.cards = {"A-1": {}, "B-2": {}, "Ｃ-3": {}}
        self.order = bake.canonical_blob_order(self.cards)
        self.index_by_no = {bake.normalize(k): i for i, k in enumerate(self.order)}

    def test_canonical_order_is_sorted_by_key(self):
        # compile_cards.compile_all sorts cards_dict.items() by key; blob record
        # N must be the Nth key in that sort or every index below is wrong.
        self.assertEqual(self.order, sorted(self.cards))

    def test_resolution_folds_case_and_width(self):
        # Must fold exactly like `card_binary::normalize_card_no`; a Python-only
        # extra fold would bake indices the engine could never resolve itself.
        self.cards = {"A-1": {}, "B-2": {}, "ｃ-3": {}, "D＋4": {}}
        self.order = bake.canonical_blob_order(self.cards)
        self.index_by_no = {bake.normalize(k): i for i, k in enumerate(self.order)}
        idx = bake.deck_card_indices(["a-1", "b-2", "ｃ-3", "d+4"], self.index_by_no)
        # Deck order is first-seen order, so compare against the lookup, not
        # against blob order (ASCII sorts before the fullwidth key).
        self.assertEqual(idx, [self.index_by_no[bake.normalize(k)]
                               for k in ("A-1", "B-2", "ｃ-3", "D＋4")])

    def test_duplicates_collapse_and_unresolved_drop(self):
        idx = bake.deck_card_indices(
            ["A-1", "a-1", "A-1", "// comment x4", "missing"], self.index_by_no
        )
        self.assertEqual(idx, [0])

    def test_first_seen_order_is_kept(self):
        idx = bake.deck_card_indices(["B-2", "A-1"], self.index_by_no)
        self.assertEqual(idx, [1, 0])


class BakedDataTests(unittest.TestCase):
    """Checks the committed table against the committed cards.bin."""

    def test_committed_table_addresses_matching_cards(self):
        repo = bake.REPO
        cards_bin = repo / "cards" / "build" / "cards.bin"
        table_path = repo / "engine" / "baked" / "deck_indices.bin"
        if not cards_bin.exists() or not table_path.exists():
            self.skipTest("baked data not generated; run tools/bake_deck_cards.py")

        blob_cards = decode_blob_card_nos(cards_bin.read_bytes())
        decks = IndexTableTests.decode_table(self, table_path.read_bytes())
        deck_files = sorted((repo / "web_ui" / "decks").glob("*.txt"))

        # The table is generated from this exact glob order, and decks_baked.rs
        # uses the same one — if they ever diverge, menu index i loads deck j.
        self.assertEqual(len(decks), len(deck_files))

        blob_set = {bake.normalize(c) for c in blob_cards}
        for path, indices in zip(deck_files, decks):
            self.assertTrue(indices, f"{path.stem} resolved to no cards")
            self.assertEqual(len(indices), len(set(indices)), f"{path.stem} has dupes")
            for i in indices:
                self.assertLess(i, len(blob_cards))
            # Every card the deck file names must be present, and nothing else.
            wanted = {bake.normalize(c) for c in bake.parse_deck_file(path)}
            got = {bake.normalize(blob_cards[i]) for i in indices}
            self.assertEqual(got, wanted & blob_set)


if __name__ == "__main__":
    unittest.main()
