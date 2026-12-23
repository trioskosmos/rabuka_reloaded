#!/usr/bin/env python3
"""Bake DS texticon glyphs (8x8 4bpp tiles) from web_ui/img/texticon PNGs.

Ability text on DS rendered {{icon|label}} tokens as their label, so
heart requirements read "heart01" and blades read the word instead of
icons (3DS renders real inline icons). This bakes silhouette tiles:
the icon's alpha mask at 8x8, palette index 1 = ink, colored by the
per-icon palette BANK at draw time (board SUB banks 8..15 are the
tints in nds_shim.c; MAIN banks 8..15 are set to the same tints in
nds_init, so one bank number works on both screens).

Baked: hearts (their labels are compaction IDs like "heart01" that
mean nothing as text) plus the stat icons blade/energy/score/draw
and the all-icons — energy in particular read as a stray "E" letter
in ability text. Trigger/position tokens keep their readable JP
labels (登場/常時/センター…): at 8px those PNGs are word art and
collapse to blobs, while the words fit the 32-col detail lines.

Upload layout (hardware tile budget): a DS text BG tilemap entry
holds a 10-bit tile number (tiles 0..1023). The console font takes
tiles 0..~96 (solid tile at font_off+96) and JP glyphs sit at base
128 (tools/bake_ds_jp_font.py caps them at 896 tiles), so icon tiles
upload into the free gap right after the solid tile (base =
solid+1, ~97; board.rs/display.rs query it from the shim at runtime
and skip icons entirely if the gap ever stops fitting). The old
layout uploaded icons after the JP glyphs at tile ~1126, past the
10-bit space — hardware wrapped them onto blank tiles.

Output: platforms/ds/src/texticons_gen.rs (ICON_TILES + ICONS table).

Run:  py -3 tools/bake_ds_texticons.py
"""
import os
import re
import sys

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICON_DIR = os.path.join(ROOT, "web_ui", "img", "texticon")
JP_GEN = os.path.join(ROOT, "platforms", "ds", "src", "jp_font_gen.rs")
OUT_PATH = os.path.join(ROOT, "platforms", "ds", "src", "texticons_gen.rs")

# token filename -> (source png, palette bank). Banks are the shared
# SUB/MAIN tints (nds_shim.c): 0 white, 8 gray, 9 gold, 10 cyan,
# 11 pink, 14 green, 15 red. blade_heart0N tokens have no PNG of
# their own; they reuse the heart_0N silhouette in gold (blade
# heart = heart shape in blade color). heart_08 (ver.1.09 orange)
# has no PNG either; it reuses the heart silhouette in gold.
# Stat icons: blade gold (blade color), energy green (energy pips),
# score pink (live color), draw cyan.
ICON_MAP = {
    "heart_00.png": ("heart_00.png", 8),
    "heart_01.png": ("heart_01.png", 15),
    "heart_02.png": ("heart_02.png", 11),
    "heart_03.png": ("heart_03.png", 9),
    "heart_04.png": ("heart_04.png", 10),
    "heart_05.png": ("heart_05.png", 14),
    "heart_06.png": ("heart_06.png", 0),
    "heart_08.png": ("heart_01.png", 9),
    "blade_heart01.png": ("heart_01.png", 9),
    "blade_heart02.png": ("heart_02.png", 9),
    "blade_heart03.png": ("heart_03.png", 9),
    "blade_heart04.png": ("heart_04.png", 9),
    "blade_heart05.png": ("heart_05.png", 9),
    "blade_heart06.png": ("heart_06.png", 9),
    "blade_heart08.png": ("heart_03.png", 9),
    "icon_all.png": ("icon_all.png", 0),
    "icon_b_all.png": ("icon_b_all.png", 9),
    "icon_blade.png": ("icon_blade.png", 9),
    "icon_energy.png": ("icon_energy.png", 14),
    "icon_score.png": ("icon_score.png", 11),
    "icon_draw.png": ("icon_draw.png", 10),
}


def icon_mask(png_name):
    """8x8 ink mask from an icon PNG's alpha (downsampled)."""
    im = Image.open(os.path.join(ICON_DIR, png_name)).convert("RGBA")
    small = im.resize((8, 8), Image.LANCZOS)
    bmp = []
    for y in range(8):
        for x in range(8):
            r, g, b, a = small.getpixel((x, y))
            bmp.append(1 if a > 96 and max(r, g, b) > 40 else 0)
    return bmp


def pack_tile(bmp):
    tile = bytearray(32)
    for r in range(8):
        for c in range(8):
            if bmp[r * 8 + c]:
                tile[r * 4 + c // 2] |= 1 << (4 if c % 2 else 0)
    return bytes(tile)


def jp_tile_count():
    with open(JP_GEN, encoding="utf-8") as f:
        m = re.search(r"AlignedTiles\(pub \[u8; (\d+)\]\)", f.read())
    return int(m.group(1)) // 32


def preview(bmp):
    return "\n".join("".join("#" if v else "." for v in bmp[r * 8:(r + 1) * 8]) for r in range(8))


def main():
    # Icon tiles upload into the free gap after the console font's
    # solid tile (tile ~96) and before the JP base (128): at most
    # JP_TILE_BASE - 97 tiles fit there. The runtime base comes from
    # the shim's solid-tile accessor (see board.rs), which must match
    # this budget; bake coverage is asserted here.
    base = 97
    tiles = []          # unique packed tiles in first-use order
    tile_index = {}     # packed bytes -> offset
    table = []          # (token, offset, bank)
    for token in sorted(ICON_MAP):
        src, bank = ICON_MAP[token]
        bmp = icon_mask(src)
        packed = pack_tile(bmp)
        print(f"-- {token} (from {src}, bank {bank})")
        print(preview(bmp))
        if packed not in tile_index:
            tile_index[packed] = len(tiles)
            tiles.append(packed)
        table.append((token, tile_index[packed], bank))
    assert base + len(tiles) <= 128, (
        f"icon tiles overflow the free gap before JP base 128: "
        f"{base} + {len(tiles)} tiles"
    )
    assert jp_tile_count() <= 896, f"JP tiles {jp_tile_count()} > 896 budget"
    flat = b"".join(tiles)
    def fmt_bytes(data):
        lines = []
        for i in range(0, len(data), 16):
            lines.append(", ".join(str(b) for b in data[i:i + 16]) + ",")
        return "\n".join(lines)
    rows = "\n".join(f'    ("{t}", {o}, {b}),' for t, o, b in table)
    out = f"""// Auto-generated by tools/bake_ds_texticons.py -- do not edit.
// Silhouette icon tiles uploaded into the free gap after the console
// font's solid tile (runtime base = solid+1, see board.rs/display.rs;
// the gap ends at the JP base 128). The bank in each row tints the
// silhouette (shared SUB/MAIN tints).
#[repr(align(4))]
pub struct AlignedIconTiles(pub [u8; {len(flat)}]);
pub static ICON_TILES: AlignedIconTiles = AlignedIconTiles([
{fmt_bytes(flat)}
]);
/// (token filename, tile offset from the runtime icon base, palette bank)
pub static ICONS: &[(&str, u32, i32)] = &[
{rows}
];
fn find_icon(name: &str) -> Option<(u32, i32)> {{
    ICONS
        .iter()
        .find(|&&(n, _, _)| n == name)
        .map(|&(_, off, bank)| (off, bank))
}}

/// Token name -> tile. Engine/describe texts spell the same icons
/// several ways (`{{E}}`, `{{heart_01}}`, `{{icon_heart_01.png|…}}`,
/// `{{heart01|…}}`); normalize those onto the canonical table keys
/// so no spelling falls through to its text label.
pub fn icon_tile(name: &str) -> Option<(u32, i32)> {{
    if let Some(v) = find_icon(name) {{
        return Some(v);
    }}
    let alias: Option<&str> = match name {{
        "E" => Some("icon_energy.png"),
        "heart" => Some("icon_all.png"),
        "heart01" => Some("heart_01.png"),
        "heart02" => Some("heart_02.png"),
        "heart03" => Some("heart_03.png"),
        "heart04" => Some("heart_04.png"),
        "heart05" => Some("heart_05.png"),
        "heart06" => Some("heart_06.png"),
        "heart08" => Some("heart_08.png"),
        _ => None,
    }};
    if let Some(a) = alias {{
        return find_icon(a);
    }}
    if let Some(stripped) = name.strip_prefix("icon_heart_") {{
        // icon_heart_03.png -> heart_03.png (built without alloc via
        // the canonical list; lengths are tiny).
        let cand = match stripped {{
            "00.png" => "heart_00.png",
            "01.png" => "heart_01.png",
            "02.png" => "heart_02.png",
            "03.png" => "heart_03.png",
            "04.png" => "heart_04.png",
            "05.png" => "heart_05.png",
            "06.png" => "heart_06.png",
            "08.png" => "heart_08.png",
            _ => "",
        }};
        if !cand.is_empty() {{
            return find_icon(cand);
        }}
    }}
    if !name.ends_with(".png") {{
        let with_png = alloc::format!("{{}}.png", name);
        if let Some(v) = find_icon(&with_png) {{
            return Some(v);
        }}
        if let Some(stripped) = name.strip_prefix("icon_") {{
            let with_png = alloc::format!("{{}}.png", stripped);
            return find_icon(&with_png);
        }}
    }}
    None
}}
"""
    with open(OUT_PATH, "w", encoding="utf-8", newline="\n") as f:
        f.write(out)
    print(f"wrote {OUT_PATH}: {len(tiles)} unique tiles at base {base}, {len(table)} tokens")


if __name__ == "__main__":
    main()
