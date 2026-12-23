#!/usr/bin/env python3
"""Bake the DS board layer's Japanese glyph subset (8x8 4bpp tiles).

The DS console font is ASCII-only, so Japanese text rendered blank.
This mirrors tools/bake_font_tiles.py (GBA) but at DS tile size:
8x8 cells, 1 tile per glyph, palette index 1 = foreground, 0 =
transparent (board text tints per bank like the ASCII font).

Glyph set is DS-SPECIFIC (deliberately narrower than the repo-wide
tools/font/used_chars.py set the GBA/3DS fonts use): a DS text BG
tilemap entry holds a 10-bit tile number, so tiles 0..1023 are the
whole addressable space. With the console font at tiles 0..~96 and
the JP base at 128, only 896 JP tiles fit; the repo-wide set (998)
overflowed into tile wrap (glyphs past tile 1023 rendered as ASCII
punctuation, and texticons past them rendered blank). The DS set is
every non-ASCII char the DS port can actually display:
- platforms/ds/src, platforms/nitro_shared/src, engine/src .rs
  sources (UI chrome, engine menu/describe/log strings; comments
  over-approximate on purpose),
- baked-deck card names (cards.json) and JP ability full_texts
  (cards/abilities.json unique_abilities for baked-deck bases),
- platforms/3ds/romfs/locales/ability_en.json values (EN mode).
Identical 8x8 bitmaps are deduplicated (several chars share a tile);
JP_GLYPHS stays codepoint-sorted for the binary search in board.rs,
tile indices may repeat. The script asserts the 896-tile budget so
corpus growth fails loudly here instead of wrapping on hardware.

Output: platforms/ds/src/jp_font_gen.rs (JP_TILES + JP_GLYPHS lookup).
Tiles are uploaded by the shim at JP tile base 128 in the board
font's VRAM_C slot (see nds_board_upload_jp + board.rs JP_TILE_BASE).

Run:  py -3 tools/bake_ds_jp_font.py
"""
import json
import os
import re
import sys

from PIL import Image, ImageDraw, ImageFont
from fontTools.ttLib import TTFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONT_PATH = "platforms/gba/assets/yoster_ja.ttf"
NOTO_PATH = "tools/font/NotoSansCJKjp-Regular.otf"
OUT_PATH = "platforms/ds/src/jp_font_gen.rs"
CELL = 8
PX = 8
JP_TILE_BASE = 128
MAX_JP_TILES = 1024 - JP_TILE_BASE  # 10-bit tile numbers: 0..1023


def fold(s):
    """Mirror rabuka_nitro_shared::normalize_card_no."""
    out = []
    for ch in s:
        if "a" <= ch <= "z":
            out.append(ch.upper())
        elif "ａ" <= ch <= "ｚ":
            out.append(chr(ord(ch) - ord("ａ") + ord("A")))
        elif "０" <= ch <= "９":
            out.append(chr(ord(ch) - ord("０") + ord("0")))
        elif ch == "＋":
            out.append("+")
        elif ch == "！":
            out.append("!")
        elif ch in "－ー":
            out.append("-")
        else:
            out.append(ch)
    return "".join(out)


def card_base(s):
    """Base card number (prefix + set + number), rarity suffix dropped."""
    parts = fold(s).split("-")
    return "-".join(parts[:3]) if len(parts) >= 3 else fold(s)


def ds_used_chars():
    chars = set()

    def add_text(t):
        for ch in t:
            if ord(ch) > 127:
                chars.add(ch)

    skip = {"jp_font_gen.rs", "texticons_gen.rs"}
    for base in ("platforms/ds/src", "platforms/nitro_shared/src", "engine/src"):
        for dp, _dns, fns in os.walk(os.path.join(ROOT, base)):
            for fn in fns:
                if fn.endswith(".rs") and fn not in skip:
                    with open(os.path.join(dp, fn), encoding="utf-8", errors="ignore") as f:
                        add_text(f.read())

    # Baked-deck universe (the only cards a DS match can contain).
    with open(os.path.join(ROOT, "platforms/ds/src/decks_baked.rs"), encoding="utf-8") as f:
        deck_bases = {
            card_base(c)
            for c in re.findall(r'"([^"]+)"', f.read())
            if "-" in c
        }

    with open(os.path.join(ROOT, "cards/cards.json"), encoding="utf-8") as f:
        cards = json.load(f)
    entries = []

    def collect(o):
        if isinstance(o, dict):
            if "card_no" in o:
                entries.append(o)
            for v in o.values():
                collect(v)
        elif isinstance(o, list):
            for v in o:
                collect(v)

    collect(cards)
    for e in entries:
        if card_base(str(e.get("card_no", ""))) in deck_bases:
            add_text(str(e.get("name", "")))

    with open(os.path.join(ROOT, "cards/abilities.json"), encoding="utf-8") as f:
        abilities = json.load(f)
    for u in abilities.get("unique_abilities", []):
        for cs in u.get("cards", []):
            no = cs.split("|")[0].strip()
            if card_base(no) in deck_bases:
                add_text(u.get("full_text", ""))
                if "|" in cs:
                    add_text(cs.split("|", 1)[1])
                break

    # Canonical tracked source (the 3DS romfs copy is git-ignored build
    # output). No existence guard: silently baking a smaller DS glyph set when
    # the copy was absent is worse than failing - the canonical file is always
    # there on a clone.
    en_path = os.path.join(ROOT, "web_ui/js/i18n/ability_translations.json")
    with open(en_path, encoding="utf-8") as f:
        for v in json.load(f).values():
            add_text(v)
    return chars


def char_bitmap(font, c, cell=8):
    """Rasterize char centered/clamped into an 8x8 monochrome bitmap."""
    img = Image.new("1", (cell, cell), 0)
    d = ImageDraw.Draw(img)
    bbox = d.textbbox((0, 0), c, font=font)
    w = bbox[2] - bbox[0]
    h = bbox[3] - bbox[1]
    x = (cell - w) // 2 - bbox[0]
    y = (cell - h) // 2 - bbox[1]
    if w <= cell and h <= cell:
        x = max(0, min(x, cell - w))
        y = max(0, min(y, cell - h))
    d.text((x, y), c, font=font, fill=1)
    bmp = [0] * (cell * cell)
    data = img.tobytes()
    for i, byte in enumerate(data):
        for bit in range(8):
            if byte & (0x80 >> bit):
                bmp[i * 8 + bit] = 1
    return bmp


def pack_tile(bmp):
    """8x8 bitmap -> 32-byte 4bpp tile (index1 fg, index0 transparent)."""
    tile = bytearray(32)
    for r in range(8):
        for c in range(8):
            if bmp[r * 8 + c]:
                byte = r * 4 + c // 2
                shift = 0 if c % 2 == 0 else 4
                tile[byte] |= (1 << shift)
    return bytes(tile)


def main():
    used = ds_used_chars()
    chars = sorted({c for c in used if ord(c) > 127})
    print("baking", len(chars), "DS-used non-ASCII glyphs at 8x8")

    font8 = ImageFont.truetype(os.path.join(ROOT, FONT_PATH), PX)
    noto8 = ImageFont.truetype(os.path.join(ROOT, NOTO_PATH), PX)
    y_cmap = set(TTFont(os.path.join(ROOT, FONT_PATH)).getBestCmap())
    noto_cmap = set(TTFont(os.path.join(ROOT, NOTO_PATH)).getBestCmap())

    def pick(ch):
        return font8 if ord(ch) in y_cmap else noto8

    tiles = []          # unique packed tiles, first-use order
    tile_index = {}     # packed bytes -> tile index (dedup)
    lookup = []
    missing = []
    for c in chars:
        fnt = pick(c)
        bmp = char_bitmap(fnt, c, CELL)
        if not any(bmp):
            other = noto8 if fnt is font8 else font8
            bmp = char_bitmap(other, c, CELL)
        cmap = y_cmap if fnt is font8 else noto_cmap
        if ord(c) not in cmap:
            missing.append(c)
        packed = pack_tile(bmp)
        if packed not in tile_index:
            tile_index[packed] = len(tiles)
            tiles.append(packed)
        lookup.append((c, tile_index[packed]))

    flat = b"".join(tiles)
    print("total unique tiles:", len(tiles), "bytes:", len(flat),
          "missing-from-font:", len(missing))
    assert len(tiles) <= MAX_JP_TILES, (
        f"JP tile budget exceeded: {len(tiles)} unique tiles > {MAX_JP_TILES} "
        f"(tile base {JP_TILE_BASE} + tiles must stay < 1024)"
    )

    with open(os.path.join(ROOT, OUT_PATH), "w", encoding="utf-8") as f:
        f.write("// Auto-generated by tools/bake_ds_jp_font.py -- do not edit.\n")
        f.write("#[repr(align(4))]\n")
        f.write(f"pub struct AlignedTiles(pub [u8; {len(flat)}]);\n")
        f.write("pub static JP_TILES: AlignedTiles = AlignedTiles([\n")
        for i in range(0, len(flat), 16):
            f.write("    " + ", ".join(str(b) for b in flat[i:i + 16]) + ",\n")
        f.write("]);\n")
        f.write("pub const JP_GLYPHS: &[(char, u32)] = &[\n")
        for c, idx in lookup:
            f.write(f"    ('\\u{{{ord(c):04x}}}', {idx}),\n")
        f.write("];\n")
    print("wrote", OUT_PATH)


if __name__ == "__main__":
    main()
