#!/usr/bin/env python3
"""Bake the JP->EN ability-text table for the DS English UI mode.

Source: platforms/3ds/romfs/locales/ability_en.json (JP full_text -> EN).
Output: platforms/ds/baked/ability_en.bin (packed into the ROM by
ndstool -d), format "DSAB":
  header 16B: magic + entry count u32 + index offset u32 (=16) + reserved
  index: count x 16B (key_off, key_len, val_off, val_len) u32 LE,
         entries sorted by key bytes; val_* points at a zlib blob.
  keys: concatenated UTF-8 JP texts. vals: zlib-compressed EN texts.
The DS loader (platforms/ds/src/i18n.rs) binary-searches the on-disk
index, so nothing but one entry is resident at a time.
Run: py -3 tools/bake_ds_ability_en.py
"""
import json
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Canonical TRACKED source. The 3DS build copies this over
# platforms/3ds/romfs/locales/ability_en.json (a git-ignored intermediate), so
# reading the copy made a fresh clone unable to regenerate the tracked output.
SRC = os.path.join(ROOT, "web_ui/js/i18n/ability_translations.json")
OUT = os.path.join(ROOT, "platforms/ds/baked/ability_en.bin")
HEADER = 16
ENTRY = 16


def normalize(s: str) -> str:
    """Collapse whitespace runs (incl. newlines) to single spaces and
    trim — the loader normalizes lookup keys the same way, so
    reconstruction spacing drift in describe.rs full_texts still hits."""
    return " ".join(s.split())


def main():
    with open(SRC, encoding="utf-8") as f:
        table = json.load(f)
    dedup = {}
    for jp, en in table.items():
        dedup.setdefault(normalize(jp), en)
    items = sorted(dedup.items(), key=lambda kv: kv[0].encode("utf-8"))
    count = len(items)
    index_off = HEADER
    keys_off = index_off + count * ENTRY
    keys = b"".join(k.encode("utf-8") for k, _ in items)
    vals_off = keys_off + len(keys)
    index = bytearray()
    vals = bytearray()
    key_pos = keys_off
    val_pos = vals_off
    for jp, en in items:
        kb = jp.encode("utf-8")
        vb = zlib.compress(en.encode("utf-8"), 9)
        index += struct.pack("<IIII", key_pos, len(kb), val_pos, len(vb))
        key_pos += len(kb)
        vals += vb
        val_pos += len(vb)
    blob = (
        b"DSAB"
        + struct.pack("<III", count, index_off, 0)
        + bytes(index)
        + keys
        + bytes(vals)
    )
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "wb") as f:
        f.write(blob)
    print(f"wrote {OUT}: {count} entries, {len(blob)} bytes")


if __name__ == "__main__":
    main()
