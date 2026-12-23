#!/usr/bin/env python3
"""Bake DS top-screen texticons as 16px-tall 4bpp tile strips.

v2 (tile-cache rewrite): the top screen is a Text4bpp tile BG again
(MODE_0 BG3 — the path that has always displayed), so icons are
4bpp tiles in ONE palette bank (bank 8) with a fixed 16-colour
palette, like the GBA bake's bank-15 texticons. Each icon is
16px tall and `cells` cells wide (16px each, transparent-padded on
the right, never stretched); tiles pack per cell in TL,TR,BL,BR
order, 32B per tile. Advance = cells*16px = cells*2 halfwidth
columns — exact, no estimation.

Tokens with no PNG (blade_heart0N, heart_08) are hue-rotated from
the matching heart PNG (gold / orange), as before.

Output: platforms/ds/src/icons16_gen.rs (ICON_TILES 4bpp +
ICONS16 table + icon16_tiles() lookup). The shim sets bank 8 to
ICON_PALETTE16 below. Run: py -3 tools/bake_ds_icons16.py
"""
import colorsys
import os

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICON_DIR = os.path.join(ROOT, "web_ui", "img", "texticon")
OUT_PATH = os.path.join(ROOT, "platforms", "ds", "src", "icons16_gen.rs")

H = 16
# Fixed 16-colour icon palette (RGB888; shim converts to RGB555).
# Index 0 = transparent. Mirrored in nds_shim.c (DS_ICON_PALETTE16).
ICON_PALETTE16 = [
    (0, 0, 0),          # 0 transparent
    (255, 255, 255),    # 1 white
    (16, 20, 40),       # 2 navy (screen bg)
    (255, 64, 64),      # 3 red
    (255, 110, 180),    # 4 pink
    (255, 200, 60),     # 5 gold
    (60, 220, 255),     # 6 cyan
    (80, 230, 140),     # 7 green
    (190, 130, 255),    # 8 purple
    (255, 150, 50),     # 9 orange
    (170, 170, 180),    # 10 gray
    (95, 95, 110),      # 11 dark gray
    (255, 195, 220),    # 12 light pink
    (175, 255, 115),    # 13 lime
    (185, 125, 75),     # 14 brown
    (255, 240, 130),    # 15 yellow
]
ROOT_PNGS = [
    "center", "heart_00", "heart_01", "heart_02", "heart_03",
    "heart_04", "heart_05", "heart_06", "icon_all", "icon_b_all",
    "icon_blade", "icon_draw", "icon_energy", "icon_score", "jidou",
    "jyouji", "kidou", "leftside", "live_start", "live_success",
    "rightside", "toujyou", "turn1", "turn2",
]
GENERATED = [
    ("blade_heart01", "heart_01", 45 / 360),
    ("blade_heart02", "heart_02", 45 / 360),
    ("blade_heart03", "heart_03", 45 / 360),
    ("blade_heart04", "heart_04", 45 / 360),
    ("blade_heart05", "heart_05", 45 / 360),
    ("blade_heart06", "heart_06", 45 / 360),
    ("blade_heart08", "heart_03", 45 / 360),
    ("heart_08", "heart_01", 25 / 360),
]


def load_icon(stem, hue=None):
    im = Image.open(os.path.join(ICON_DIR, stem + ".png")).convert("RGBA")
    if hue is not None:
        px = im.load()
        w, h = im.size
        for y in range(h):
            for x in range(w):
                r, g, b, a = px[x, y]
                if a < 128:
                    continue
                hh, ss, vv = colorsys.rgb_to_hsv(r / 255, g / 255, b / 255)
                if ss < 0.15:
                    ss = 0.75
                r2, g2, b2 = colorsys.hsv_to_rgb(hue, ss, vv)
                px[x, y] = (round(r2 * 255), round(g2 * 255), round(b2 * 255), a)
    scale = H / im.size[1]
    nw = max(8, round(im.size[0] * scale))
    small = im.resize((nw, H), Image.LANCZOS)
    cells = (nw + 15) // 16
    canvas = Image.new("RGBA", (cells * 16, H), (0, 0, 0, 0))
    canvas.paste(small, (0, 0))
    return canvas, cells


def quantize(im):
    px = im.load()
    w, h = im.size
    out = bytearray(w * h)
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if a < 128:
                continue
            best, bestd = 1, 1 << 30
            for i in range(1, 16):
                pr, pg, pb = ICON_PALETTE16[i]
                d = (r - pr) ** 2 + (g - pg) ** 2 + (b - pb) ** 2
                if d < bestd:
                    best, bestd = i, d
            out[y * w + x] = best
    return bytes(out)


def pack_tiles(px, w, cells):
    """Row-major indices -> 4bpp tiles, per cell TL,TR,BL,BR."""
    out = bytearray(cells * 4 * 32)
    for cx in range(cells):
        for ty in range(2):
            for tx in range(2):
                tile = (cx * 4) + (ty * 2 + tx)
                base = tile * 32
                for rr in range(8):
                    for cc in range(8):
                        x = cx * 16 + tx * 8 + cc
                        y = ty * 8 + rr
                        v = px[y * w + x] & 0xF
                        if cc % 2 == 0:
                            out[base + rr * 4 + cc // 2] |= v
                        else:
                            out[base + rr * 4 + cc // 2] |= v << 4
    return bytes(out)


def main():
    table = []  # (token, tile_offset, cells)
    data = bytearray()

    def emit(token, stem, hue=None):
        im, cells = load_icon(stem, hue)
        packed = pack_tiles(quantize(im), im.size[0], cells)
        table.append((token, len(data) // 32, cells))
        data.extend(packed)
        print(f"{token}: {cells} cells ({len(packed) // 32} tiles)")

    for stem in ROOT_PNGS:
        emit(stem, stem)
    for token, stem, hue in GENERATED:
        emit(token, stem, hue)
    total_tiles = len(data) // 32
    print(f"total icon tiles: {total_tiles}")

    def fmt_bytes(data):
        lines = []
        for i in range(0, len(data), 16):
            lines.append(", ".join(str(b) for b in data[i:i + 16]) + ",")
        return "\n".join(lines)

    rows = "\n".join(f'    ("{t}", {o}, {c}),' for t, o, c in table)
    out = f"""// Auto-generated by tools/bake_ds_icons16.py -- do not edit.
// 16px-tall 4bpp icon tile strips (bank 8, ICON_PALETTE16 in
// nds_shim.c; index 0 = transparent). Each icon is `cells` 16px
// cells wide; tiles pack per cell as TL,TR,BL,BR (32B each).
// Advance = cells*2 halfwidth columns (exact).
#[repr(align(4))]
pub struct AlignedIconTiles16(pub [u8; {len(data)}]);
pub static ICON_TILES: AlignedIconTiles16 = AlignedIconTiles16([
{fmt_bytes(bytes(data))}
]);
/// (token stem without .png, first tile index, cells wide)
pub static ICONS16: &[(&str, u32, u8)] = &[
{rows}
];
fn find_icon16(name: &str) -> Option<(u32, u8)> {{
    ICONS16
        .iter()
        .find(|&&(n, _, _)| n == name)
        .map(|&(_, off, cells)| (off, cells))
}}

/// Token name -> (first tile offset, cells wide). Same spellings
/// the engine and baked ability texts use (`{{E}}`, `{{heart01}}`,
/// `{{icon_heart_01.png|…}}`, `{{jidou.png|…}}`) normalize onto
/// the canonical stems.
pub fn icon16_tiles(name: &str) -> Option<(u32, u8)> {{
    let bare = name.strip_suffix(".png").unwrap_or(name);
    if let Some(v) = find_icon16(bare) {{
        return Some(v);
    }}
    let alias: Option<&str> = match bare {{
        "E" => Some("icon_energy"),
        "heart" => Some("icon_all"),
        "heart01" => Some("heart_01"),
        "heart02" => Some("heart_02"),
        "heart03" => Some("heart_03"),
        "heart04" => Some("heart_04"),
        "heart05" => Some("heart_05"),
        "heart06" => Some("heart_06"),
        "heart08" => Some("heart_08"),
        _ => None,
    }};
    if let Some(a) = alias {{
        return find_icon16(a);
    }}
    if let Some(stripped) = bare.strip_prefix("icon_heart_") {{
        let cand = match stripped {{
            "00" => "heart_00",
            "01" => "heart_01",
            "02" => "heart_02",
            "03" => "heart_03",
            "04" => "heart_04",
            "05" => "heart_05",
            "06" => "heart_06",
            "08" => "heart_08",
            _ => "",
        }};
        if !cand.is_empty() {{
            return find_icon16(cand);
        }}
    }}
    None
}}
"""
    with open(OUT_PATH, "w", encoding="utf-8", newline="\n") as f:
        f.write(out)
    print(f"wrote {OUT_PATH}: {len(table)} icons, {total_tiles} tiles")


if __name__ == "__main__":
    main()
