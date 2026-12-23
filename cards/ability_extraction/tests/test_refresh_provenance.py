"""
Provenance gate: same payload from a different zlib build is not drift.

`cards.bin.z` was committed from CPython 3.14 (zlib-ng); CI and the default
Python 3.13 use plain zlib, so a byte-for-byte comparison of the compressed
stream makes `refresh.py --check` fail on a perfectly good corpus. The gate
must compare the DECOMPRESSED payload instead, while still catching a stale
or corrupt blob — those are the two failures this module pins.

Run: python cards/ability_extraction/tests/test_refresh_provenance.py
"""

import contextlib
import json
import os
import sys
import tempfile
import zlib
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", ".."))

import compile_cards
import refresh

from _runner import run_module


@contextlib.contextmanager
def sandbox(blob):
    """Point refresh at a temp corpus holding exactly one compressed blob."""
    previous = refresh.CARDS
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        build = root / "build"
        build.mkdir()
        (root / "cards.json").write_text("{}", encoding="utf-8")
        (build / "cards.bin.z").write_bytes(blob)
        (build / "generation_manifest.json").write_text(
            json.dumps({"compilers": {"cards": {"output": {"zlib": "1.3.1.zlib-ng"}}}}),
            encoding="utf-8",
        )
        refresh.CARDS = root
        try:
            yield root
        finally:
            refresh.CARDS = previous


def fresh_blob():
    """The compressed stream this interpreter would write for the temp corpus."""
    payload, _, _ = compile_cards.compile_all({})
    return compile_cards.compress_with_header(payload, b"CARD")


def test_exact_compression_passes():
    with sandbox(fresh_blob()):
        assert refresh.provenance() is True


def test_different_zlib_build_same_payload_passes():
    # Level 1 vs the writer's level 9 is the same data with different bytes —
    # the exact situation that made CI red when the blob came from zlib-ng.
    want = fresh_blob()
    payload = zlib.decompress(want)
    with sandbox(zlib.compress(payload, level=1)):
        assert refresh.provenance() is True


def test_truncated_stream_fails():
    with sandbox(fresh_blob()[:12]):
        assert refresh.provenance() is False


def test_stale_payload_fails():
    want = fresh_blob()
    payload = bytearray(zlib.decompress(want))
    payload[-1] ^= 0xFF
    with sandbox(zlib.compress(bytes(payload), level=9)):
        assert refresh.provenance() is False


if __name__ == "__main__":
    run_module(globals())
