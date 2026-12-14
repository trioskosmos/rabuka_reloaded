#!/usr/bin/env python3
"""Bake DS card fronts (the tile-engine equivalent of the 3DS atlas).

Mirrors the GBA bake (tools/bake_card_art.py): shared 240-colour master
palette (reused verbatim from the GBA bake), 8bpp palette indices packed
into 8x8 tiles, zlib-compressed per card. Two geometries:

- stage fronts: 40x48 px (5x6 tiles), fit-inside + PAD_RGB bars
- live fronts:  48x16 px (6x2 tiles), cover-crop landscape band

Output: platforms/ds/baked/cards_fronts.bin — one NitroFS file packed
into the .nds with `ndstool -d platforms/ds/baked`. Format:

    header 32B: magic "DSF1", u32 stage_count, u32 stage_index_off,
                u32 stage_data_off, u32 live_count, u32 live_index_off,
                u32 live_data_off
    palette 512B at offset 32: 256 x rgb15 LE (entry 0 = GBA master
                magenta reserve — 8bpp index 0 is hardware-transparent
                on DS, so it is never displayed; entries 1..240 are the
                GBA MASTER_PAL colours, 241..255 black)
    index entries 32B each: u8 name_len, name[23] (normalized card_no,
                zero padded), u32 absolute_off, u32 compressed_len
    blobs: zlib streams

Index is sorted by normalized card_no for binary search at runtime.
Cards are deduped by normalized number (rarity printings share art).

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
PAD_RGB = (26, 35, 50)
STAGE_GRID = (4, 6)   # 32x48 (fits DS 32x64 sprites, GBA-style fronts)
LIVE_GRID = (6, 2)    # 48x16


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


def fit_front(img, grid):
    """Resize-fit into grid*TILE canvas with PAD_RGB bars, quantize."""
    gw, gh = grid
    iw, ih = img.size
    scale = min((gw * TILE) / iw, (gh * TILE) / ih)
    nw, nh = max(1, int(iw * scale)), max(1, int(ih * scale))
    small = img.resize((nw, nh), Image.LANCZOS)
    canvas = Image.new("RGB", (gw * TILE, gh * TILE), PAD_RGB)
    canvas.paste(small, ((gw * TILE - nw) // 2, (gh * TILE - nh) // 2))
    return canvas


def cover_band(img, w, h):
    """Cover-crop to w:h aspect (landscape band for live fronts)."""
    target = w / h
    iw, ih = img.size
    if iw / ih > target:
        nw = int(ih * target)
        left = (iw - nw) // 2
        return img.crop((left, 0, left + nw, ih)).resize((w, h), Image.LANCZOS)
    nh = int(iw / target)
    top = (ih - nh) // 2
    return img.crop((0, top, iw, top + nh)).resize((w, h), Image.LANCZOS)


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
        wanted.setdefault(key, webp)
    print(f"{len(wanted)} unique normalized cards with art")

    stage_blobs = {}
    live_blobs = {}
    for key in sorted(wanted):
        try:
            img = Image.open(wanted[key]).convert("RGB")
        except Exception as e:
            print(f"skip {key}: {e}")
            continue
        sq = fit_front(img, STAGE_GRID).quantize(palette=pal_img, dither=Image.Dither.FLOYDSTEINBERG)
        stage_blobs[key] = zlib.compress(pack_8bpp_tiles(sq.load(), *STAGE_GRID), 9)
        lq = cover_band(img, LIVE_GRID[0] * TILE, LIVE_GRID[1] * TILE).quantize(
            palette=pal_img, dither=Image.Dither.FLOYDSTEINBERG)
        live_blobs[key] = zlib.compress(pack_8bpp_tiles(lq.load(), *LIVE_GRID), 9)

    keys = sorted(stage_blobs)
    HDR = 32
    PAL_OFF = HDR
    PAL_SIZE = 512
    stage_index_off = PAL_OFF + PAL_SIZE
    stage_data_off = stage_index_off + 32 * len(keys)
    stage_blob_len = sum(len(b) for b in stage_blobs.values())
    live_index_off = stage_data_off + stage_blob_len
    live_data_off = live_index_off + 32 * len(keys)

    out = bytearray()
    out += b"\x00" * HDR  # header filled at the end
    # Palette: master 240 entries verbatim (incl. index-0 magenta reserve).
    pal_raw = GBA_MASTER_PAL.read_bytes()
    out += pal_raw + b"\x00" * (PAL_SIZE - len(pal_raw))
    assert len(out) == stage_index_off

    def emit_index(blobs):
        nonlocal out
        base = len(out) + 32 * len(keys)  # data starts after this index block
        entries = []
        blob_bytes = bytearray()
        for k in keys:
            blob = blobs[k]
            entries.append((k, base + len(blob_bytes), len(blob)))
            blob_bytes += blob
        for k, off, ln in entries:
            name = k.encode("ascii", "replace")[:23]
            out += struct.pack("<B23sII", len(name), name.ljust(23, b"\x00"), off, ln)
        out += blob_bytes

    emit_index(stage_blobs)
    emit_index(live_blobs)
    struct.pack_into("<4s6I", out, 0, b"DSF1", len(keys), stage_index_off,
                     stage_data_off, len(keys), live_index_off, live_data_off)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(bytes(out))
    total = sum(len(b) for b in stage_blobs.values()) + sum(len(b) for b in live_blobs.values())
    print(f"wrote {OUT} ({len(out)} bytes, {len(keys)} cards, blobs {total} bytes)")


if __name__ == "__main__":
    main()
