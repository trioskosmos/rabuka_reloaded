#!/usr/bin/env python3
"""Bake DS card fronts (the tile-engine equivalent of the 3DS atlas).

Mirrors the GBA bake (tools/bake_card_art.py): shared 240-colour master
palette (reused verbatim from the GBA bake), 8bpp palette indices packed
into 8x8 tiles, zlib-compressed per card. Two geometries:

- stage fronts: 40x56 px (5x7 tiles) — the portrait card's native
  aspect (5:7, sources measure 0.716), fit-preserved with transparent
  (index-0) padding only where the fit leaves a sub-tile remainder
- live fronts:  56x40 px (7x5 tiles) — the landscape live card's
  native aspect (7:5, sources measure 1.397), same fit rule (the old
  48x16 cover-crop band threw away the top/bottom of every live card)

Output: platforms/ds/baked/cards_fronts.bin — one NitroFS file packed
into the .nds with `ndstool -d platforms/ds/baked`. Format:

    header 32B: magic "DSF2", u32 stage_count, u32 stage_index_off,
                u32 stage_data_off, u32 live_count, u32 live_index_off,
                u32 live_data_off
    palette 512B at offset 32: 256 x rgb15 LE (entry 0 = GBA master
                magenta reserve — 8bpp index 0 is hardware-transparent
                on DS, so it is never displayed; entries 1..240 are the
                GBA MASTER_PAL colours, 241..255 black)
    index entries 40B each: u8 name_len, name[31] (normalized card_no,
                zero padded), u32 absolute_off, u32 compressed_len
    blobs: zlib streams

Index is sorted by normalized card_no for binary search at runtime.
Cards are deduped by normalized number (rarity printings share art).

The name field used to be 23 bytes, which silently truncated the longest
(25-byte) card numbers: the art was baked but the runtime binary search on the
FULL number could never match it. DSF2 widened it to 31; the loader rejects
DSF1 outright rather than misreading it.

Run:  py -3 tools/bake_ds_card_art.py
"""

import json
import struct
import sys
import zlib
from pathlib import Path

from PIL import Image

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "cards"))
from bake_deck_cards import normalize  # noqa: E402

CACHE = REPO / "web_ui" / "img" / "cards_webp"
OUT = REPO / "platforms" / "ds" / "baked" / "cards_fronts.bin"
GBA_MASTER_PAL = REPO / "platforms" / "gba" / "baked" / "card_art" / "master_pal.bin"

TILE = 8
STAGE_GRID = (5, 7)   # 40x56 portrait master (native 5:7)
LIVE_GRID = (7, 5)    # 56x40 landscape master (native 7:5)


def pack_8bpp_tiles(px, tiles_w, tiles_h):
    """Palette indices -> tiles, ty-major then tx. 64B per tile."""
    out = bytearray(tiles_w * tiles_h * 64)
    for ty in range(tiles_h):
        row_base = ty * tiles_w * 64
        for tx in range(tiles_w):
            base = row_base + tx * 64
            for rr in range(TILE):
                row_offset = rr * TILE
                for cc in range(TILE):
                    out[base + row_offset + cc] = px[tx * TILE + cc, ty * TILE + rr] & 0xFF
    return bytes(out)


def master_palette_image():
    """PIL palette image from the GBA bake's 240-colour master palette."""
    raw = GBA_MASTER_PAL.read_bytes()
    assert len(raw) == 480, f"master_pal.bin is {len(raw)}B, expected 480"
    pal = []
    for i in range(240):
        c = raw[i * 2] | (raw[i * 2 + 1] << 8)
        r = (c & 31) << 3
        g = ((c >> 5) & 31) << 3
        b = ((c >> 10) & 31) << 3
        pal += [r, g, b]
    # Pad to 256 entries (quantize expects a full palette image).
    pal += [0, 0, 0] * 16
    img = Image.new("P", (16, 16))
    img.putpalette(pal)
    return img


def fit_front(img, grid, pal_img):
    """Aspect-preserving fit into the grid*TILE canvas.

    The resized art is quantized first, then pasted into a P-mode
    canvas pre-filled with palette index 0 (hardware-transparent on
    DS sprites), so any remainder is see-through padding, never a
    coloured bar. Quantizing the art alone (not the canvas) also
    keeps dithering from speckling the padding. Returns the
    quantized P-mode canvas.
    """
    gw, gh = grid
    iw, ih = img.size
    scale = min((gw * TILE) / iw, (gh * TILE) / ih)
    nw, nh = max(1, round(iw * scale)), max(1, round(ih * scale))
    small = img.resize((nw, nh), Image.LANCZOS).quantize(
        palette=pal_img, dither=Image.Dither.FLOYDSTEINBERG)
    canvas = Image.new("P", (gw * TILE, gh * TILE), 0)
    canvas.putpalette(pal_img.getpalette())
    canvas.paste(small, ((gw * TILE - nw) // 2, (gh * TILE - nh) // 2))
    return canvas


def main():
    cards = json.loads((REPO / "cards" / "cards.json").read_text(encoding="utf-8"))
    pal_img = master_palette_image()

    # Dedupe by normalized card_no (first webp wins); load lazily.
    wanted = {}
    for v in cards.values():
        if v.get("type") == "エネルギー":
            continue
        cn = v["card_no"]
        webp = CACHE / f"{cn}.webp"
        if not webp.exists():
            continue
        key = normalize(cn)
        # Type rides along: live fronts are baked ONLY for live-type
        # cards (runtime is_live_card = present in live index; emitting
        # live fronts for every card made all hand cards take the
        # live-squeeze path and member art never showed).
        wanted.setdefault(key, (webp, v.get("type")))
    print(f"{len(wanted)} unique normalized cards with art")

    stage_blobs = {}
    live_blobs = {}
    for key in sorted(wanted):
        webp, ctype = wanted[key]
        try:
            img = Image.open(webp).convert("RGB")
        except Exception as e:
            print(f"skip {key}: {e}")
            continue
        sq = fit_front(img, STAGE_GRID, pal_img)
        stage_blobs[key] = zlib.compress(pack_8bpp_tiles(sq.load(), *STAGE_GRID), 9)
        if ctype == "ライブ":
            lq = fit_front(img, LIVE_GRID, pal_img)
            live_blobs[key] = zlib.compress(pack_8bpp_tiles(lq.load(), *LIVE_GRID), 9)

    stage_keys = sorted(stage_blobs)
    live_keys = sorted(live_blobs)
    HDR = 32
    PAL_OFF = HDR
    PAL_SIZE = 512
    # ONE entry size for the header offsets AND emit_index. The index was
    # widened to 40 bytes (31-byte name field) but the offsets below still
    # assumed the old 32, so live_index_off (which the loader READS) pointed
    # 8*stage_count bytes before the real live index.
    ENTRY = 40
    stage_index_off = PAL_OFF + PAL_SIZE
    stage_data_off = stage_index_off + ENTRY * len(stage_keys)
    stage_blob_len = sum(len(b) for b in stage_blobs.values())
    live_index_off = stage_data_off + stage_blob_len
    live_data_off = live_index_off + ENTRY * len(live_keys)

    out = bytearray()
    out += b"\x00" * HDR  # header filled at the end
    # Palette: master 240 entries verbatim (incl. index-0 magenta reserve).
    pal_raw = GBA_MASTER_PAL.read_bytes()
    out += pal_raw + b"\x00" * (PAL_SIZE - len(pal_raw))
    assert len(out) == stage_index_off

    def emit_index(blobs, keys):
        nonlocal out
        entry_size = ENTRY
        base = len(out) + entry_size * len(keys)  # data starts after this index block
        entries = []
        blob_bytes = bytearray()
        for k in keys:
            blob = blobs[k]
            entries.append((k, base + len(blob_bytes), len(blob)))
            blob_bytes += blob
        for k, off, ln in entries:
            # 31-byte name field: the longest card number is 25 bytes, and
            # truncating here made those cards unreachable at runtime.
            name = k.encode("ascii", "replace")
            if len(name) > 31:
                raise SystemExit(f"card number too long for the DS index: {k!r} ({len(name)}B)")
            out += struct.pack("<B31sII", len(name), name.ljust(31, b"\x00"), off, ln)
        out += blob_bytes

    emit_index(stage_blobs, stage_keys)
    emit_index(live_blobs, live_keys)
    struct.pack_into("<4s6I", out, 0, b"DSF2", len(stage_keys), stage_index_off,
                     stage_data_off, len(live_keys), live_index_off, live_data_off)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(bytes(out))
    total = sum(len(b) for b in stage_blobs.values()) + sum(len(b) for b in live_blobs.values())
    print(f"wrote {OUT} ({len(out)} bytes, {len(stage_keys)} stage + "
          f"{len(live_keys)} live cards, blobs {total} bytes)")


if __name__ == "__main__":
    main()
