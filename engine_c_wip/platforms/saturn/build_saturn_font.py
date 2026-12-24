#!/usr/bin/env python3
"""Bake the game's used UTF-8 glyphs into Sega Saturn VDP2 4bpp 8x8 cells.

This is the Saturn sibling of platforms/3ds/scripts/build_font.py and
tools/bake_font_tiles.py: all three take their glyph whitelist from the single
source of truth tools/font/used_chars.py (compute_used_chars), so the Saturn
font covers every string the game can display -- card names, ability text,
prompts and UI.

The Saturn VDP2 NBG0 text plane uses 8x8 4bpp cells (one 32-bit word per row,
left pixel in the high nibble, palette index in the low nibble). Palette 0
color 1 is the printf glyph color (white), color 0 is transparent, so a cell
is 32 bytes with nibble 0/1 per pixel.

Glyph geometry:
  - ASCII 0x20..0x7E: 1 cell, 8x8 pixels.
  - every other character: 2x2 cells, 16x16 pixels (4 cells, left-to-right,
    top-to-bottom). Covers kanji, kana, fullwidth punctuation and symbols.

Output:
  cd/FONT.BIN           raw concatenated cell bytes, uploaded to Jo Engine's
                        own printf cell area (0x60000, bank B1) at boot by
                        saturn_font.c
  saturn_font_gen.h     sorted codepoint -> (cell_index, cols, rows) lookup
                        plus SAT_FONT_CELL_COUNT / SAT_FONT_DATA_SIZE

The cell area shares bank B1 with Jo Engine's printf map at 0x76000, so the
baked cells must fit in [0x60000, 0x76000) = 2816 cells. Runtime-visible
characters (card names, ability text, C string literals) come first; remaining
budget is filled from the shared whitelist so the font stays reusable.

Run:  py -3 build_saturn_font.py
"""
import glob
import json
import os
import re
import sys

from PIL import Image, ImageDraw, ImageFont
from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "tools", "font"))
from used_chars import compute_used_chars  # noqa: E402

MPLUS = os.path.join(ROOT, "tools", "font", "MPLUS1-Regular.ttf")
NOTO = os.path.join(ROOT, "tools", "font", "NotoSansCJKjp-Regular.otf")
OUT_BIN = os.path.join(HERE, "cd", "FONT.BIN")
OUT_H = os.path.join(HERE, "saturn_font_gen.h")

# saturn_font.c uploads FONT.BIN to bank B0 (0x40000..0x5FFFF) = 128 KB.
# With 12-bit character numbers (PNCN0 = 0xC008), bank B0 holds 4096 cells.
MAX_CELLS = 4096


def priority_chars(root):
    """Characters the Saturn build can actually display, in priority order."""
    def walk(o):
        if isinstance(o, dict):
            for v in o.values():
                yield from walk(v)
        elif isinstance(o, list):
            for v in o:
                yield from walk(v)
        elif isinstance(o, str):
            yield o

    out = set()
    for name in ("cards/cards.json", "cards/abilities.json", "cards/qa_data.json"):
        p = os.path.join(root, name)
        if os.path.isfile(p):
            out.update("".join(walk(json.load(open(p, encoding="utf-8")))))
    for p in (glob.glob(os.path.join(root, "engine_c_wip", "platforms", "saturn", "*.c")) +
              glob.glob(os.path.join(root, "engine_c_wip", "src", "**", "*.c"), recursive=True) +
              glob.glob(os.path.join(root, "engine_c_wip", "include", "**", "*.h"), recursive=True)):
        try:
            text = open(p, encoding="utf-8").read()
        except OSError:
            continue
        for m in re.findall(r'"((?:[^"\\]|\\.)*)"', text):
            out.update(m)
    return out


def bitmap(font, ch, w, h, baseline_y):
    """Rasterize ch horizontally centered in w x h using a shared baseline,
    shifting Y only when this individual glyph's ink would leave [0, h)."""
    img = Image.new("1", (w, h), 0)
    d = ImageDraw.Draw(img)
    bbox = d.textbbox((0, baseline_y), ch, font=font, anchor="ls")
    gw = bbox[2] - bbox[0]
    x = (w - gw) // 2 - bbox[0]
    y = baseline_y
    if bbox[1] < 0:
        y += -bbox[1]
    elif bbox[3] > h:
        y -= (bbox[3] - h)
    if bbox[3] - bbox[1] > h:
        y = baseline_y - bbox[1]
    d.text((x, y), ch, font=font, fill=1, anchor="ls")
    return img


def measure_baseline(font, chars, h):
    """Pick a baseline Y for `anchor='ls'` from actual glyph ink bounds so
    every glyph in `chars` sits inside [0, h) on one shared baseline."""
    dummy = Image.new("1", (32, 32), 0)
    d = ImageDraw.Draw(dummy)
    min_top = 0
    max_bot = 0
    for ch in chars:
        bb = d.textbbox((0, 0), ch, font=font, anchor="ls")
        if bb[3] > bb[1]:
            if bb[1] < min_top:
                min_top = bb[1]
            if bb[3] > max_bot:
                max_bot = bb[3]
    ink_h = max_bot - min_top
    if ink_h <= h:
        return (h - ink_h) // 2 - min_top
    return h - max_bot


def pack_cell(img, ox, oy):
    """Pack the 8x8 region at (ox,oy) of a 1-bpp image into a 32-byte VDP2
    4bpp cell (nibble 1 = glyph color, 0 = transparent)."""
    out = bytearray()
    for row in range(8):
        pixels = [1 if img.getpixel((ox + col, oy + row)) else 0 for col in range(8)]
        for col in range(0, 8, 2):
            out.append((pixels[col] << 4) | pixels[col + 1])
    return bytes(out)


def main():
    whitelist = sorted(set(compute_used_chars(ROOT)))
    priority = priority_chars(ROOT)
    # ASCII (8x8 + 8x16) always comes first; then runtime-visible glyphs,
    # then the rest of the shared whitelist until the 4096-cell bank-B0 budget.
    ordered_ascii = [c for c in whitelist if 0x20 <= ord(c) < 0x7F]
    ordered_full = ([c for c in whitelist if ord(c) >= 0x7F and c in priority] +
                    [c for c in whitelist if ord(c) >= 0x7F and c not in priority])

    mplus_cmap = set(TTFont(MPLUS).getBestCmap())

    # Shared-baseline fonts:
    #   - 8x8 ASCII (1x1 cell) for compact 1-row bands (header/stats/footer)
    #   - 8x16 halfwidth ASCII (1x2 cells) for 2-row mixed Japanese bands
    #   - 16x16 Japanese (2x2 cells) matching the 8x16 ASCII baseline
    ascii8_font = ImageFont.truetype(MPLUS, 7)
    ascii8_noto = ImageFont.truetype(NOTO, 7)
    ascii16_font = ImageFont.truetype(MPLUS, 12)
    ascii16_noto = ImageFont.truetype(NOTO, 12)
    ja_font = ImageFont.truetype(MPLUS, 14)
    ja_noto = ImageFont.truetype(NOTO, 14)

    base8 = measure_baseline(ascii8_font, "ABab01[]()/-:gpy", 8)
    base16_ja = measure_baseline(ja_font, "あいうえお漢字陽雪黒！＆（）", 16)
    base16_asc = measure_baseline(ascii16_font, "ABab01[]()/-:gpyQj", 16)
    # Pick the common baseline that fits inside [0, 16) for both scripts.
    base16 = min(base16_ja, base16_asc)

    cells = bytearray()
    lookup = []
    ascii16_cells = {}

    # 1. 8x8 ASCII glyphs (1 cell each)
    for ch in ordered_ascii:
        cp = ord(ch)
        f = ascii8_font if cp in mplus_cmap else ascii8_noto
        img = bitmap(f, ch, 8, 8, base8)
        if not img.getbbox() and ch != " ":
            img = bitmap(ascii8_noto if f is ascii8_font else ascii8_font, ch, 8, 8, base8)
        idx = len(cells) // 32
        cells += pack_cell(img, 0, 0)
        lookup.append((cp, idx, 1, 1))

    # 2. 8x16 halfwidth ASCII glyphs (2 cells each, vertical: top then bottom)
    for ch in ordered_ascii:
        cp = ord(ch)
        f = ascii16_font if cp in mplus_cmap else ascii16_noto
        img = bitmap(f, ch, 8, 16, base16)
        if not img.getbbox() and ch != " ":
            img = bitmap(ascii16_noto if f is ascii16_font else ascii16_font, ch, 8, 16, base16)
        idx = len(cells) // 32
        cells += pack_cell(img, 0, 0)
        cells += pack_cell(img, 0, 8)
        ascii16_cells[cp] = idx

    # 3. 16x16 fullwidth glyphs (4 cells each: TL, TR, BL, BR)
    for ch in ordered_full:
        cp = ord(ch)
        if len(cells) // 32 + 4 > MAX_CELLS:
            continue
        f = ja_font if cp in mplus_cmap else ja_noto
        img = bitmap(f, ch, 16, 16, base16)
        if not img.getbbox():
            img = bitmap(ja_noto if f is ja_font else ja_font, ch, 16, 16, base16)
        idx = len(cells) // 32
        for oy in (0, 8):
            for ox in (0, 8):
                cells += pack_cell(img, ox, oy)
        lookup.append((cp, idx, 2, 2))

    lookup.sort(key=lambda e: e[0])
    ncells = len(cells) // 32
    if ncells > MAX_CELLS:
        print(f"ERROR: {ncells} cells > {MAX_CELLS} (bank B0 VRAM)", file=sys.stderr)
        sys.exit(1)

    os.makedirs(os.path.dirname(OUT_BIN), exist_ok=True)
    with open(OUT_BIN, "wb") as f:
        f.write(cells)

    with open(OUT_H, "w", encoding="utf-8") as f:
        f.write("/* Auto-generated by build_saturn_font.py -- do not edit. */\n")
        f.write("#ifndef SATURN_FONT_GEN_H\n#define SATURN_FONT_GEN_H\n")
        f.write(f"#define SAT_FONT_CELL_COUNT  {ncells}\n")
        f.write(f"#define SAT_FONT_DATA_SIZE   {len(cells)}\n")
        f.write(f"#define SAT_FONT_GLYPH_COUNT {len(lookup)}\n")
        f.write("typedef struct { unsigned int cp; unsigned short cell; unsigned char cols, rows; } SatGlyph;\n")
        f.write("static const SatGlyph sat_font_glyphs[] = {\n")
        for cp, idx, cols, rows in lookup:
            f.write(f"    {{ 0x{cp:04x}, {idx}, {cols}, {rows} }},\n")
        f.write("};\n")
        # Direct table for 8x16 halfwidth ASCII 0x20..0x7E (0xFFFF = missing)
        f.write("static const unsigned short sat_font_ascii16[95] = {\n")
        for cp in range(0x20, 0x7F):
            v = ascii16_cells.get(cp, 0xFFFF)
            f.write(f"    {v},\n")
        f.write("};\n#endif\n")

    print(f"baked {len(lookup)} glyphs (+ {len(ascii16_cells)} ascii16) -> {ncells} cells / {len(cells)} bytes")
    print("wrote", OUT_BIN)
    print("wrote", OUT_H)


if __name__ == "__main__":
    main()
