#!/usr/bin/env python3
"""Bake GBA card art from original WebP sources — using include_bytes! binary files.

For each card:
- Detail view: 8bpp tiles (96x144 = 13824 bytes) against the shared MASTER_PAL
- Fronts (hand/stage/live/waited): 8bpp shared 240-colour MASTER_PAL

Every blob is written as a ZLIB (RFC1950/deflate) stream and inflated at
runtime by miniz_oxide, which the engine already links in for the ability
bytecode. This replaced the BIOS LZ77 (SWI 0x11) format the bake used to emit.

=== WHY DEFLATE, NOT BIOS LZ77 ===
Measured over all 1809 baked cards (baked/card_art, before this change):

    kind   raw            BIOS LZ77    deflate-9    zstd-19
    tiles  25,007,616     18,240,121   13,834,806   13,285,852
    stage   3,473,280      3,222,938    2,430,153    2,421,124
    front   1,389,312      1,413,043    1,066,393    1,062,393
    wait    1,389,312      1,375,317    1,056,608    1,052,477
    live      694,656        642,496      515,717      503,306
    pal       868,320        985,905        (dropped)  (dropped)
    TOTAL   32,822,496     25,879,820   18,904,157   18,325,632

Two independent reasons LZ77 lost:

1. The art is dithered, so its order-0 entropy is 6.41 bits/symbol — nearly
   flat. LZ77 is a dictionary matcher with no entropy stage, so it has nothing
   to work with. (BIOS Huffman would be worse still: at 6.41 bits/symbol its
   floor is ~512KB for 553KB of input, i.e. an expansion.) Deflate pairs LZ77
   with Huffman, which is exactly the stage the data needs.
2. The BIOS window is 4KB and applied per blob, so no card can ever match
   another even though all 1809 share one 240-colour palette.

zstd-19 is ~3% better than deflate but needs a new ~40KB no_std decoder
(ruzstd) and is ~3.5x slower to decode on a 16.78MHz ARM7. deflate reuses
miniz_oxide, which is already in this ROM. That trade is worth 570KB.

=== PALETTES ===
`pal_*.bin` used to be written once per card — 1809 byte-identical copies of
MASTER_PAL, 985,905 bytes of ROM, and the runtime never read `CardArt.palette`
at all (it builds all 16 OBJ palettes from MASTER_PAL in display.rs). The field
and the blobs are gone; the struct keeps only what is read.

Emits platforms/gba/src/card_art_gen.rs with:
    pub static MASTER_PAL: [u8; 480] = *include_bytes!("../baked/card_art/master_pal.bin");
    pub static CARD_ART: &[CardArt] = &[ CardArt { card_no: "PL!-BP1-001-R",
        tiles: include_bytes!("../baked/card_art/tiles_PL!-BP1-001-R.bin") }, ... ];
    pub static CARD_FRONTS: &[CardFront] = &[ CardFront { card_no: "...", tiles: include_bytes!(...) }, ... ];

Run:  py -3 tools/bake_card_art.py
"""

import json
import os
import random
import re
import sys
import time
import zlib
from concurrent.futures import ProcessPoolExecutor, as_completed
from pathlib import Path
from functools import lru_cache

from PIL import Image, ImageFilter

REPO = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(REPO / "cards"))
from bake_deck_cards import normalize  # noqa: E402

# Pre-compile regex patterns
RE_COUNT_X = re.compile(r"^(\d+)\s*x\s*(.+)$")
RE_X_COUNT = re.compile(r"^(.*?)\s*x\s*(\d+)$")


def compress_detail(data: bytes) -> bytes:
    """Detail portrait (96x144) -> zlib (RFC1950/deflate) stream, level 9.

    Detail art is 13,824 B/card and 73% of the ROM, so this is where the
    compression actually has to pay. Level 9 rather than zlib's default 6: it
    runs once per blob at bake time and never on the console, so the extra CPU
    is free. Measured on 300 real detail tiles, 9 is 3.41% smaller than 6
    (79,503 B on that sample), ~500KB across all 1905 cards. Level 1 for
    reference is 37% larger than 9.
    """
    if not data:
        return zlib.compress(b"", 9)
    return zlib.compress(data, 9)


def compress_front(data: bytes) -> bytes:
    """Board/menu fronts and UI -> LZ77, not deflate.

    These blobs are the ones decoded most often: every board/menu front is a
    sprite-cache miss when the screen changes. `CardSpriteCache` keeps them
    resident in a steady frame, so this is NOT a per-frame cost - a claim this
    docstring used to make while attributing the decode to the GBA BIOS SWI
    (native ARM). It does not: platforms/gba/src/display.rs calls the in-tree
    software decoder `lz77_decompress_wram`, a bounds-checked copy loop. LZ77
    still wins because that loop is far cheaper than miniz_oxide inflate on a
    16.78MHz ARM7 with no cache. Measured cost of getting this wrong: the
    all-deflate build could not finish a main-phase frame and presented
    half-drawn BGs after the mulligan screen, which is light enough to keep up.

    LZ77 is a bad *ratio* choice (see the module docstring) but these blobs are
    small (384-1920 B) so the absolute loss is modest, and they are the ones
    that must be fast. Detail art, which is huge but only decompressed when a
    card is actually opened, takes the good ratio and pays the slow decode
    once.
    """
    return lz77_compress_bios_if_smaller(data)


# GBA BIOS LZ77 (LZSS) compression - hash-based for speed
# Header: 32-bit little-endian
#   bits 0-3: reserved (0)
#   bits 4-7: compression type (1 = LZ77/LZ10)
#   bits 8-31: decompressed size
# Data: LZSS format with 4096-byte sliding window, min match 3, max match 18
# Flag byte: 1 bit per item (1=literal, 0=match), 8 items per flag byte

def lz77_compress_bios(data: bytes) -> bytes:
    """Compress data to GBA BIOS LZ77 (LZSS) format using hash-based search.
    
    Returns: header (4 bytes) + compressed data
    Header: type=1 (LZ77) in bits 4-7, decompressed size in bits 8-31
    """
    if not data:
        return b'\x10\x00\x00\x00'  # type=1, size=0
    
    window_size = 4096
    min_match = 3
    max_match = 18
    
    # Hash table for 3-byte sequences - use array for speed
    HASH_BITS = 16
    HASH_SIZE = 1 << HASH_BITS
    HASH_MASK = HASH_SIZE - 1
    
    # Use array for hash chain (stores previous index for each position)
    import array
    hash_chain = array.array('H', [0xFFFF] * len(data))
    # Use array of ints for hash table - initialize with 0xFFFF (sentinel for -1)
    hash_table = array.array('H', [0xFFFF] * HASH_SIZE)
    
    def hash3(pos: int) -> int:
        """Hash 3 bytes at position."""
        if pos + 3 > len(data):
            return 0
        return ((data[pos] << 8) | (data[pos + 1] << 4) | data[pos + 2]) & HASH_MASK
    
    output = bytearray()
    # Pre-allocate approximate size (worst case: all literals + flag bytes)
    output.extend(b'\x00' * (len(data) * 2 + 100))
    i = 0
    flag_byte = 0
    flag_bit = 0
    # BIOS layout: flag byte FIRST, then its 8 items. The placeholder
    # lives at index 0 (a previous revision started items at index 2,
    # leaving a stray zero that shifted the whole stream).
    flag_pos = 0
    output[0] = 0  # placeholder for first flag byte
    output_len = 1
    
    while i < len(data):
        # Search for best match using hash table
        best_len = 0
        best_dist = 0
        
        if i + min_match <= len(data):
            h = hash3(i)
            # Walk hash chain to find matches
            j = hash_table[h]
            search_end = max(0, i - 4096)
            
            while j != 0xFFFF and j >= search_end:
                # Quick check: first 3 bytes match (hash collision handled by verification)
                match_len = 0
                # Unroll loop for common case
                max_possible = min(max_match, len(data) - i)
                while match_len < max_possible and data[j + match_len] == data[i + match_len]:
                    match_len += 1
                
                if match_len >= 3 and match_len > best_len:
                    best_len = match_len
                    best_dist = i - j
                    if best_len == 18:  # max match, stop searching
                        break
                
                # Move to next in chain
                j = hash_chain[j] if j < len(hash_chain) and hash_chain[j] != 0xFFFF else 0xFFFF
        
        # Add current position to hash table
        if i + min_match <= len(data):
            h = hash3(i)
            hash_chain[i] = hash_table[h]  # Store previous index
            hash_table[h] = i
        
        if best_len >= 3:
            # Match: set the flag bit for this slot, then the 2-byte token with
            # length in the HIGH nibble: ((len-3) << 4) | ((dist-1) >> 8),
            # ((dist-1) & 0xFF).
            #
            # Flag bits run LSB-FIRST: bit 0 describes the FIRST item after the
            # flag byte, bit 7 the eighth. This had `1 << (7 - flag_bit)` --
            # MSB-first -- which is the single defect that made every baked
            # front unreadable. A decoder reading LSB-first then saw the eight
            # item kinds in reverse: it treated the encoder's first literal as
            # a 2-byte back-reference whose offset pointed far outside the
            # handful of bytes emitted so far. On the GBA that reached the BIOS
            # SWI, which faulted (`Bad BIOS Load16` in mGBA); with a bounds-
            # checked decoder it silently truncated, which left every UI tile
            # transparent and the screen black. The reference decoder used to
            # validate these blobs is tools/check_lz77.py.
            flag_byte |= (1 << flag_bit)
            dist_minus1 = best_dist - 1
            len_minus3 = best_len - 3
            output[output_len] = ((len_minus3 & 0xF) << 4) | ((dist_minus1 >> 8) & 0xF)
            output[output_len + 1] = dist_minus1 & 0xFF
            output_len += 2
            i += best_len
        else:
            # Literal: flag bit stays 0, raw byte follows.
            output[output_len] = data[i]
            output_len += 1
            i += 1
        
        flag_bit += 1
        if flag_bit == 8:
            output[flag_pos] = flag_byte
            flag_pos = output_len
            output[output_len] = 0  # placeholder for next flag byte
            output_len += 1
            flag_byte = 0
            flag_bit = 0
    
    if flag_bit > 0:
        output[flag_pos] = flag_byte
    
    # Truncate to actual length
    output = output[:output_len]
    
    decompressed_size = len(data)
    # Standard BIOS header: type byte 0x10 exactly, then the full 24-bit
    # LE size. (A previous revision OR-ed the size low byte into the type
    # byte, producing 0x90/0xD0 headers the BIOS rejects — every file
    # whose size wasn't a multiple of 256 decoded as garbage.)
    assert decompressed_size < (1 << 24), "LZ77 size must fit 24 bits"
    header = bytes([
        0x10,
        decompressed_size & 0xFF,
        (decompressed_size >> 8) & 0xFF,
        (decompressed_size >> 16) & 0xFF,
    ])
    
    return header + bytes(output)


def lz77_decompress_bios(data: bytes) -> bytes:
    """Reference decoder for BIOS LZ77, mirroring
    platforms/gba/src/card_art_gen.rs::lz77_decompress_wram.

    Used to self-check the encoder below. Flag bits are LSB-first: bit 0
    describes the first item after the flag byte.
    """
    assert data[0] == 0x10, "bad LZ77 type byte 0x%02x" % data[0]
    declared = data[1] | (data[2] << 8) | (data[3] << 16)
    out = bytearray()
    si, di = 4, 0
    while di < declared:
        flags = data[si]
        si += 1
        for bit in range(8):
            if di >= declared:
                break
            if not (flags >> bit) & 1:
                out.append(data[si])
                si += 1
                di += 1
            else:
                b0, b1 = data[si], data[si + 1]
                si += 2
                length = (b0 >> 4) + 3
                offset = (((b0 & 0x0F) << 8) | b1) + 1
                # A valid stream never points before the start of the output.
                # This assert is what caught the MSB-first flag polarity.
                assert offset <= di, (
                    "invalid LZ77: offset %d exceeds %d bytes emitted" % (offset, di))
                for _ in range(length):
                    if di >= declared:
                        break
                    out.append(out[di - offset])
                    di += 1
    assert len(out) == declared, "LZ77 produced %d of %d bytes" % (len(out), declared)
    return bytes(out)


def lz77_compress_bios_if_smaller(data: bytes) -> bytes:
    """Compress with LZ77, ALWAYS returning a standard BIOS stream.

    Historical note: this used to return the input raw (with a 4-byte LE
    length header) when compression didn't pay, and the LZ77 header OR-ed
    the size low byte into the type byte. Both broke the runtime, which
    feeds every .bin straight to BIOS SWI 0x11: files whose size low byte
    wasn't zero (stage/live/back/UI) have an invalid type byte, and raw
    files decode as garbage. The uniform contract now: every .bin written
    by write_compressed is a standard stream (0x10 + 3-byte LE size), even
    when a few bytes larger than raw. Costs ~tens of KB of ROM; buys a
    runtime with zero format sniffing.
    """
    if len(data) == 0:
        return b'\x10\x00\x00\x00'
    blob = lz77_compress_bios(data)
    # Self-check every single blob. A malformed stream is invisible here and
    # catastrophic on the GBA: the BIOS SWI faults on it, and the runtime's
    # bounds-checked decoder just truncates, leaving tiles transparent and the
    # screen black. That happened because the encoder set flag bits MSB-first
    # while every decoder reads them LSB-first. One assert per blob, at the
    # point of encoding, is the cheapest possible guard against a repeat.
    assert lz77_decompress_bios(blob) == data, (
        "LZ77 round-trip failed for a %d-byte blob" % len(data))
    return blob

ART_W = 96
ART_H = 144
N_COLORS = 256  # 8bpp detail art (256 colors), shared MASTER_PAL
DETAIL_BPP = 8
TILE = 8

# Front geometries (all use shared 8bpp MASTER_PAL now)
FRONT_W = 24
FRONT_H = 32
FRONT_GRID = (3, 4)
STAGE_W = 34
STAGE_H = 48
STAGE_GRID = (5, 6)
LIVE_W = 22
LIVE_H = 16
LIVE_GRID = (3, 2)
WAIT_W = 32
WAIT_H = 24
WAIT_GRID = (4, 3)
FRONT_COLORS = 16

DUMMY_RGB = (255, 0, 255)
PAD_RGB = (26, 35, 50)

BACK_PNG = REPO / "web_ui" / "img" / "texticon" / "lltcg-back.png"
BACK_GRID = (3, 2)

CACHE = REPO / "web_ui" / "img" / "cards_webp"
OUT_RS = REPO / "platforms" / "gba" / "src" / "card_art_gen.rs"
BIN_DIR = REPO / "platforms" / "gba" / "baked" / "card_art"
MAX_WORKERS = max(1, (os.cpu_count() or 4) - 1)  # Leave one core free

# Fixed seed for the master-palette sample. Makes every bake of the
# same source byte-identical (see main); any constant works.
BAKE_SEED = 0x5EED

# Global image cache for palette building (loaded once, reused)
_image_cache: dict[str, Image.Image] = {}

def load_image_cached(card_no: str) -> Image.Image | None:
    """Load a single image on demand with caching."""
    if card_no in _image_cache:
        return _image_cache[card_no]
    webp = CACHE / f"{card_no}.webp"
    if webp.exists():
        img = Image.open(webp).convert("RGB")
        _image_cache[card_no] = img
        return img
    return None


def clear_image_cache():
    """Clear the image cache to free memory."""
    global _image_cache
    _image_cache.clear()


def is_energy_card(card: dict) -> bool:
    """Check if card is energy type (Japanese 'エネルギー')."""
    return card.get('type') == 'エネルギー'


def all_non_energy_card_nos() -> set:
    """ALL non-energy card_nos from cards.json (for full card set)."""
    cards_dict = json.loads((REPO / "cards" / "cards.json").read_text(encoding="utf-8"))
    used = set()
    for k, v in cards_dict.items():
        if not is_energy_card(v):
            used.add(v["card_no"])
    return used


def deck_card_nos() -> set:
    """Union of normalized cards.json card_nos used by all decks (excludes energy)."""
    cards_dict = json.loads((REPO / "cards" / "cards.json").read_text(encoding="utf-8"))
    by_no = {}
    for k, v in cards_dict.items():
        by_no.setdefault(normalize(k), v)
    used = set()
    for f in sorted((REPO / "web_ui" / "decks").glob("*.txt")):
        for line in f.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line:
                continue
            m = RE_COUNT_X.match(line)
            if m:
                n = normalize(m.group(2).strip())
                if n in by_no and not is_energy_card(by_no[n]):
                    used.add(by_no[n]["card_no"])
                continue
            m = RE_X_COUNT.match(line)
            if m:
                n = normalize(m.group(1).strip())
                if n in by_no and not is_energy_card(by_no[n]):
                    used.add(by_no[n]["card_no"])
                continue
            # Bare card_no
            n = normalize(line)
            if n in by_no and not is_energy_card(by_no[n]):
                used.add(by_no[n]["card_no"])
    return used


def to_rgb15(r, g, b):
    return ((r >> 3) & 31) | (((g >> 3) & 31) << 5) | (((b >> 3) & 31) << 10)


def pack_8bpp_tiles(px, w, h, tiles_w, tiles_h):
    """Pack 8bpp palette indices into tiles, ty-major then tx. 64B per tile."""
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


def pack_4bpp_tiles(px, w, h, tiles_w, tiles_h):
    """Pack 4bpp palette indices into tiles, ty-major then tx. 32B per tile (2 pixels per byte)."""
    out = bytearray(tiles_w * tiles_h * 32)
    for ty in range(tiles_h):
        row_base = ty * tiles_w * 32
        for tx in range(tiles_w):
            base = row_base + tx * 32
            for rr in range(TILE):
                half_row = rr * (TILE // 2)
                for cc in range(0, TILE, 2):
                    v0 = px[tx * TILE + cc, ty * TILE + rr] & 0x0F
                    v1 = px[tx * TILE + cc + 1, ty * TILE + rr] & 0x0F
                    out[base + half_row + cc // 2] = v0 | (v1 << 4)
    return bytes(out)


def palette_bytes_16(pal, n=16):
    """First n entries of a PIL palette as rgb15 little-endian bytes."""
    out = bytearray(n * 2)
    idx = 0
    for i in range(n):
        r, g, b = pal[i * 3], pal[i * 3 + 1], pal[i * 3 + 2]
        c = to_rgb15(r, g, b)
        out[idx] = c & 0xFF
        out[idx + 1] = c >> 8
        idx += 2
    return bytes(out)


def palette_bytes_240(pal):
    """240 entries of a PIL palette as rgb15 little-endian bytes."""
    return palette_bytes_16(pal, 240)


def build_palette(thumbs, colors=240):
    """Build shared 240-colour palette from thumbnails."""
    if not thumbs:
        # Fallback palette
        q = Image.new("RGB", (16, 16))
        q.putpalette([i for i in range(256)] * 3)
        return q, q.getpalette()
    contact = Image.new("RGB", (sum(t.width for t in thumbs), max(t.height for t in thumbs)))
    x = 0
    for t in thumbs:
        contact.paste(t, (x, 0))
        x += t.width
    q = contact.quantize(colors=colors, method=Image.Quantize.MAXCOVERAGE)
    return q, q.getpalette()


def bake_with_palette(img, w, h, palette_q, grid=None, dither=Image.Dither.FLOYDSTEINBERG, sharpen=False):
    """Resize + quantize to w,h using given palette."""
    if sharpen:
        try:
            img = img.filter(ImageFilter.UnsharpMask(radius=0.5, percent=30, threshold=1))
        except Exception:
            pass
    gw, gh = grid if grid else (w // TILE, h // TILE)
    iw, ih = img.size
    scale = min((gw * TILE) / iw, (gh * TILE) / ih)
    nw, nh = max(1, int(iw * scale)), max(1, int(ih * scale))
    small = img.resize((nw, nh), Image.LANCZOS)
    canvas = Image.new("RGB", (gw * TILE, gh * TILE), PAD_RGB)
    canvas.paste(small, ((gw * TILE - nw) // 2, (gh * TILE - nh) // 2))
    q = canvas.quantize(palette=palette_q, dither=dither)
    px = q.load()
    return pack_8bpp_tiles(px, gw * TILE, gh * TILE, gw, gh)


def maybe_upright(img):
    """Live-card art is landscape; rotate 90° CCW for portrait boxes."""
    if img.width > img.height:
        return img.rotate(90, expand=True), True
    return img, False


def make_thumb(img, w, h):
    """Cover-crop + resize to wxh for palette sampling."""
    target = w / h
    iw, ih = img.size
    if iw / ih > target:
        nw = int(ih * target)
        left = (iw - nw) // 2
        return img.crop((left, 0, left + nw, ih))
    else:
        nh = int(iw / target)
        top = (ih - nh) // 2
        return img.crop((0, top, iw, top + nh))


def bake_detail(img, palette_q, palette_bytes):
    """96x144 8bpp detail view (240 colors)."""
    img, _ = maybe_upright(img)
    iw, ih = img.size
    scale = min(ART_W / iw, ART_H / ih)
    nw, nh = max(1, int(iw * scale)), max(1, int(ih * scale))
    small = img.resize((nw, nh), Image.LANCZOS)
    canvas = Image.new("RGB", (ART_W, ART_H), (0, 0, 0))
    canvas.paste(small, ((ART_W - nw) // 2, (ART_H - nh) // 2))
    q = canvas.quantize(palette=palette_q, dither=Image.Dither.FLOYDSTEINBERG)
    px = q.load()
    tiles = pack_8bpp_tiles(px, ART_W, ART_H, ART_W // TILE, ART_H // TILE)
    return bytes(palette_bytes), tiles


def bake_back_front(master_q):
    """Card back at live-slot geometry."""
    img = Image.open(BACK_PNG).convert("RGB")
    return bake_with_palette(img, LIVE_W, LIVE_H, master_q, BACK_GRID, dither=Image.Dither.ORDERED)


def bake_ui_tiles():
    """Shared board UI tiles (bank-15 palette): 6 tiles x 32 bytes = 192 bytes.

    4bpp-packed (2 pixels/byte, low nibble first) to match the FourBpp
    TileSets in display.rs. A previous revision emitted 64 raw bytes per
    solid tile (288 total), which decodes as stripes, not solids.
    """
    tiles = bytearray()

    # 0: solid gray empty zone fill (color 2)
    tiles.extend([0x22] * 32)

    # 1: gold diamond actionable badge (color 4 on transparent 0)
    badge = [[0] * 8 for _ in range(8)]
    for y in range(8):
        d = abs(y - 3.5)
        for x in range(8):
            if abs(x - 3.5) + d <= 3:
                badge[y][x] = 4
    for y in range(8):
        for x in range(0, 8, 2):
            tiles.append(badge[y][x] | (badge[y][x + 1] << 4))

    # 2: white right-pointing triangle focus marker (color 1)
    marker = [[0] * 8 for _ in range(8)]
    for y in range(8):
        for x in range(8):
            if x <= 3 + abs(y - 3.5) * 1.4:
                marker[y][x] = 1
    for y in range(8):
        for x in range(0, 8, 2):
            tiles.append(marker[y][x] | (marker[y][x + 1] << 4))

    # 3: solid gold (color 4) for hand cursor border
    tiles.extend([0x44] * 32)

    # 4: fully transparent (color 0) for clearing front text BG
    tiles.extend([0x00] * 32)

    # 5: edge badge - gold diamond nudged right
    edge = [[0] * 8 for _ in range(8)]
    for y in range(8):
        d = abs(y - 3.5)
        for x in range(8):
            if abs(x - 6.5) + d <= 3:
                edge[y][x] = 4
    for y in range(8):
        for x in range(0, 8, 2):
            tiles.append(edge[y][x] | (edge[y][x + 1] << 4))

    return bytes(tiles)  # 6 tiles x 32 bytes = 192 bytes


def sanitize_filename(card_no: str) -> str:
    """Convert card_no to safe filename."""
    return card_no.replace("!", "").replace("+", "p").replace("＋", "p").replace("-", "_")


def sanitize_ident(card_no: str) -> str:
    """Convert card_no to a safe Rust identifier fragment (for AL_* statics)."""
    return "".join(
        c if (c.isascii() and (c.isalnum() or c == "_")) else "_"
        for c in sanitize_filename(card_no)
    )


def build_master_palette(card_nos: list[str], sample_size: int = 500) -> tuple:
    """Build master palette from a representative sample of cards."""
    if len(card_nos) <= sample_size:
        sample = card_nos
    else:
        # Use random.sample without importing random again
        import random
        sample = random.sample(card_nos, sample_size)
    
    thumbs = []
    for card_no in sample:
        img = load_image_cached(card_no)
        if img is None:
            continue
        for w, h, grid in [
            (FRONT_W, FRONT_H, FRONT_GRID),
            (STAGE_W, STAGE_H, STAGE_GRID),
            (LIVE_W, LIVE_H, LIVE_GRID),
            (WAIT_W, WAIT_H, WAIT_GRID),
        ]:
            thumb = make_thumb(img, w, h).resize((grid[0]*TILE, grid[1]*TILE), Image.LANCZOS)
            thumbs.append(thumb)
    if BACK_PNG.exists():
        thumbs.append(
            Image.open(BACK_PNG).convert("RGB").resize((LIVE_W, LIVE_H), Image.LANCZOS)
        )
    master_q, master_pal = build_palette(thumbs, colors=240)
    # Reserve palette index 0 as magenta (255,0,255): index 0 is the
    # hardware-transparent index on OBJ sprites, and the runtime treats
    # every 0 byte as gutter (see upload_part). Before this reservation,
    # index 0 held near-white and up to ~24% of some cards' pixels
    # quantized to it — rendering as black holes. Magenta never occurs
    # in real art, so forcing it here keeps every natural pixel opaque.
    # (A genuinely magenta pixel would still land on 0; no card in the
    # current set does — the bake audit below would print it.)
    master_pal[0:3] = [255, 0, 255]
    master_q.putpalette(master_pal)
    master_pal_bytes = palette_bytes_240(master_pal)
    r, g, b = master_pal[0], master_pal[1], master_pal[2]
    assert (r, g, b) == (255, 0, 255)
    print(f"master palette: 240 colours from {len(thumbs)} thumbs (sample of {len(sample)} cards), index 0 reserved magenta")
    return master_q, master_pal_bytes


def process_card(card_no: str, master_q, master_pal_bytes):
    """Process a single card - returns all baked data, COMPRESSED.

    No per-card palette is returned or written: every card quantizes against
    the one shared MASTER_PAL, so the old `pal_<card>.bin` files were 1809
    byte-identical copies of it (985,905 bytes of ROM) and nothing ever read
    `CardArt.palette` — display.rs builds all 16 OBJ palettes from MASTER_PAL.

    Compression runs HERE, in the worker, not in the sequential write phase:
    deflate-9 on the 13,824B detail portrait and the pure-Python BIOS LZ77
    (with its round-trip self-check) on the four fronts are the whole cost of
    `write_gen`, and they are independent per card. Doing them in the pool
    turns ~200s of serial compression into a few seconds of parallel work.
    The codecs are deterministic, so the emitted .bin bytes are identical to
    compressing them later — only the placement moved.
    """
    img = load_image_cached(card_no)
    if img is None:
        return card_no, None
    up, rotated = maybe_upright(img)
    _pal, tiles = bake_detail(img, master_q, master_pal_bytes)
    ftiles = bake_with_palette(up, FRONT_W, FRONT_H, master_q, FRONT_GRID, dither=Image.Dither.FLOYDSTEINBERG, sharpen=True)
    stiles = bake_with_palette(up, STAGE_W, STAGE_H, master_q, STAGE_GRID, dither=Image.Dither.FLOYDSTEINBERG)
    ltiles = bake_with_palette(img, LIVE_W, LIVE_H, master_q, LIVE_GRID, dither=Image.Dither.ORDERED, sharpen=True)
    # Waited (tapped) fronts mirror the 3DS tapped path: the portrait card
    # rotated 90° CCW so its dimensions swap and it fills the landscape
    # 32x24 slot. (Contain-fitting the unrotated portrait here used to bake
    # a shrunken upright card floating in padding — no visible wait state.)
    wtiles = bake_with_palette(up.rotate(90, expand=True), WAIT_W, WAIT_H, master_q, WAIT_GRID, dither=Image.Dither.ORDERED, sharpen=True)
    # Index-0 audit runs on the UNCOMPRESSED tiles (a 0 byte in the packed
    # grid is a hardware-transparent hole on an OBJ sprite). Computed here,
    # before compression, so the write phase never has to inflate again.
    total = len(tiles) + len(ftiles) + len(stiles) + len(ltiles) + len(wtiles)
    zeros = tiles.count(0) + ftiles.count(0) + stiles.count(0) + ltiles.count(0) + wtiles.count(0)
    return card_no, (
        compress_detail(tiles),
        compress_front(ftiles),
        compress_front(stiles),
        compress_front(ltiles),
        compress_front(wtiles),
        rotated,
        zeros,
        total,
    )


# The runtime LZ77 decoder emitted into card_art_gen.rs. Pure Rust
# and bounds-checked: the previous revision emitted a hand-rolled
# `asm!("swi 0x11", ..., options(nostack, preserves_flags))`, which
# is undefined behavior -- the GBA BIOS LZ77 routine modifies the
# flags register, so `preserves_flags` is a lie to the compiler
# (agb's own syscall.rs uses `clobber_abi("C")` for every SWI for
# exactly this reason) -- and it was not bounds-checked (it writes
# the header-declared size, so a malformed blob overflows `dst`).
# `tools/check_lz77_roundtrip.py` mirrors this decoder exactly and
# round-trips every blob the baker emits, so the two cannot drift.
LZ77_DECOMPRESS_SRC = r'''/// Decompress a BIOS LZ77 stream (type 0x10) into `dst`.
///
/// Pure Rust and bounds-checked: no SWI, no alignment requirement, no
/// register-clobber risk. This is the runtime decoder for every
/// per-frame art blob (fronts, stage, waited, live, back, board UI);
/// `tools/check_lz77_roundtrip.py` mirrors it exactly and round-trips
/// every blob the baker emits, so a re-bake can never ship an
/// unreadable blob.
///
/// The stream is `[0x10, size_lo, size_mid, size_hi, ...]` with
/// LSB-first flag bytes: a 0 bit is a literal byte, a 1 bit is a
/// `(length, offset)` back-reference (`length = (b0>>4)+3`,
/// `offset = (((b0&0x0F)<<8)|b1)+1`). `dst` is sized from the grid
/// (`grid_w * grid_h * 64`), which the baker also writes into the
/// header, so a well-formed blob fills it exactly.
///
/// A malformed blob (wrong type, truncated, or a back-reference past
/// the output produced so far) zeroes `dst` instead of leaving
/// half-decoded garbage on screen — a blank card beats a corrupt one.
pub fn lz77_decompress_wram(src: &[u8], dst: &mut [u8]) {
    if src.len() < 4 || src[0] != 0x10 {
        dst.fill(0);
        return;
    }
    let declared =
        (src[1] as usize) | ((src[2] as usize) << 8) | ((src[3] as usize) << 16);
    // The header size is blob-controlled: clamp it to `dst` so a blob
    // claiming more than its grid can never write past the buffer.
    let out_len = declared.min(dst.len());
    let mut si = 4usize;
    let mut di = 0usize;
    let mut ok = true;
    'outer: while di < out_len {
        if si >= src.len() {
            ok = false;
            break;
        }
        let flags = src[si];
        si += 1;
        for bit in 0..8 {
            if di >= out_len {
                break 'outer;
            }
            if (flags >> bit) & 1 == 0 {
                // Literal byte.
                if si >= src.len() {
                    ok = false;
                    break 'outer;
                }
                dst[di] = src[si];
                si += 1;
                di += 1;
            } else {
                // Back-reference: 2 bytes, length 3..=18, offset 1..=4096.
                if si + 1 >= src.len() {
                    ok = false;
                    break 'outer;
                }
                let b0 = src[si];
                let b1 = src[si + 1];
                si += 2;
                let length = ((b0 >> 4) as usize) + 3;
                let offset = (((b0 & 0x0F) as usize) << 8 | b1 as usize) + 1;
                if offset > di {
                    // Reference before the start of the output: malformed.
                    ok = false;
                    break 'outer;
                }
                for _ in 0..length {
                    if di >= out_len {
                        break;
                    }
                    // Byte-by-byte so overlapping runs (offset < length)
                    // replicate, matching the BIOS decoder.
                    let b = dst[di - offset];
                    dst[di] = b;
                    di += 1;
                }
            }
        }
    }
    if !ok || di != out_len {
        dst.fill(0);
    }
}

'''


def write_gen(entries, fronts, stage_fronts, live_fronts, waited_fronts, back_front, ui_tiles, master_pal_bytes):
    """Generate card_art_gen.rs with include_bytes! references (zlib deflate).

    Every per-card blob arrives already compressed (see `process_card`),
    so this phase is file I/O and source emission only — the deflate-9
    and BIOS LZ77 work happens in the parallel pool. `back_front` and
    `ui_tiles` are the two blobs baked sequentially in `main`, so they
    are compressed here (two blobs, negligible).
    """
    BIN_DIR.mkdir(parents=True, exist_ok=True)

    # Helper to write pre-compressed data (records sizes for the 4-aligned
    # static declarations emitted below).
    written = set()
    blob_sizes = {}

    def write_blob(path: Path, data: bytes):
        with open(path, "wb") as f:
            f.write(data)
        written.add(path.name)
        blob_sizes[path.name] = len(data)

    # Write binary files.
    # NOTE: master_pal stays RAW — display.rs indexes it directly as
    # rgb15 pairs (`MASTER_PAL[i*2]`), and the generated static demands
    # exactly 480 bytes. Compressing it breaks the type AND the palette
    # parse. Everything else is already a compressed stream.
    with open(BIN_DIR / "master_pal.bin", "wb") as f:
        f.write(master_pal_bytes)
    written.add("master_pal.bin")

    back_front = compress_front(back_front)
    ui_tiles = compress_front(ui_tiles)

    for card_no, tiles, _f, _s, _l, _w in entries:
        safe = sanitize_filename(card_no)
        write_blob(BIN_DIR / f"tiles_{safe}.bin", tiles)

    for card_no, tiles in fronts:
        safe = sanitize_filename(card_no)
        write_blob(BIN_DIR / f"front_{safe}.bin", tiles)

    for card_no, tiles in stage_fronts:
        safe = sanitize_filename(card_no)
        write_blob(BIN_DIR / f"stage_{safe}.bin", tiles)

    for card_no, tiles in live_fronts:
        safe = sanitize_filename(card_no)
        write_blob(BIN_DIR / f"live_{safe}.bin", tiles)

    for card_no, tiles in waited_fronts:
        safe = sanitize_filename(card_no)
        write_blob(BIN_DIR / f"wait_{safe}.bin", tiles)

    write_blob(BIN_DIR / "back_front.bin", back_front)
    write_blob(BIN_DIR / "board_ui.bin", ui_tiles)

    # Generate Rust source with include_bytes! + runtime decompression
    with open(OUT_RS, "w", encoding="utf-8") as f:
        f.write("// Auto-generated by tools/bake_card_art.py -- do not edit.\n")
        f.write("// CardArt: 8bpp detail art (96x144 = 13824 bytes), shared MASTER_PAL\n")
        f.write("// Card fronts: 8bpp shared MASTER_PAL (4bpp on GBA via palette bank)\n")
        f.write("//\n")
        f.write("// TWO CODECS, deliberately:\n")
        f.write("//   front/stage/wait/live/back/board_ui -> BIOS LZ77, decoded by the\n")
        f.write("//       pure-Rust lz77_decompress_wram below (bounds-checked, no SWI).\n")
        f.write("//       Decode runs on sprite-cache misses (screen transitions), never\n")
        f.write("//       in a steady frame, so the software decode cost is off the\n")
        f.write("//       frame budget.\n")
        f.write("//   tiles_* (the detail portrait)          -> zlib deflate, inflated by\n")
        f.write("//       miniz_oxide. 13,824B/card and 73% of the art, so this is where\n")
        f.write("//       the ratio has to win; decompressed only when a card is opened,\n")
        f.write("//       not once per frame.\n")
        f.write("// Compressing everything as deflate reached 18.9MB but the main-phase\n")
        f.write("// frame could not finish decoding it at 16.78MHz and presented\n")
        f.write("// half-drawn BGs after the (light) mulligan screen.\n")
        f.write("#![allow(non_upper_case_globals)]\n")
        f.write("// (AL_* statics mirror card numbers in mixed case so art\n")
        f.write("// blobs stay grep-able from panic messages and debug logs.)\n\n")

        f.write("pub static MASTER_PAL: [u8; 480] = *include_bytes!(\"../baked/card_art/master_pal.bin\");\n\n")

        f.write("pub struct CardArt {\n")
        f.write("    pub card_no: &'static str,\n")
        f.write("    pub tiles: &'static [u8],\n")
        f.write("}\n\n")

        f.write("pub struct CardFront {\n")
        f.write("    pub card_no: &'static str,\n")
        f.write("    pub tiles: &'static [u8],\n")
        f.write("}\n\n")

        f.write("/// Alignment wrapper kept for the blob statics. Neither decoder reads\n")
        f.write("/// the stream word-wise (both are byte-wise), so alignment is not\n")
        f.write("/// required for correctness; the wrapper just gives the ~40k blob\n")
        f.write("/// statics a stable 4-byte-aligned layout.\n")
        f.write("#[repr(align(4))]\n")
        f.write("pub struct AlignedBlob<const N: usize>(pub [u8; N]);\n\n")

        # LZ77 decompressor for the per-frame art (pure Rust,
        # bounds-checked; see LZ77_DECOMPRESS_SRC above).
        f.write(LZ77_DECOMPRESS_SRC)

        # 4-aligned blob statics (one per .bin; tables below borrow `&AL_x.0`).
        def emit_blob(var: str, name: str):
            n = blob_sizes[name]
            f.write(f"pub static {var}: AlignedBlob<{n}> = AlignedBlob(*include_bytes!(\"../baked/card_art/{name}\"));\n")

        for card_no, _tiles, _f, _s, _l, _w in entries:
            safe = sanitize_filename(card_no)
            ident = sanitize_ident(card_no)
            emit_blob(f"AL_tiles_{ident}", f"tiles_{safe}.bin")
        for card_no, _tiles in fronts:
            safe = sanitize_filename(card_no)
            ident = sanitize_ident(card_no)
            emit_blob(f"AL_front_{ident}", f"front_{safe}.bin")
        for card_no, _tiles in stage_fronts:
            safe = sanitize_filename(card_no)
            ident = sanitize_ident(card_no)
            emit_blob(f"AL_stage_{ident}", f"stage_{safe}.bin")
        for card_no, _tiles in live_fronts:
            safe = sanitize_filename(card_no)
            ident = sanitize_ident(card_no)
            emit_blob(f"AL_live_{ident}", f"live_{safe}.bin")
        for card_no, _tiles in waited_fronts:
            safe = sanitize_filename(card_no)
            ident = sanitize_ident(card_no)
            emit_blob(f"AL_wait_{ident}", f"wait_{safe}.bin")
        emit_blob("AL_back_front", "back_front.bin")
        emit_blob("AL_board_ui", "board_ui.bin")
        f.write("\n")

        # CARD_ART
        f.write("pub static CARD_ART: &[CardArt] = &[\n")
        for card_no, _tiles, _f, _s, _l, _w in entries:
            ident = sanitize_ident(card_no)
            f.write(f"    CardArt {{\n")
            f.write(f'        card_no: "{card_no}",\n')
            f.write(f'        tiles: &AL_tiles_{ident}.0,\n')
            f.write("    },\n")
        f.write("];\n\n")

        # CARD_FRONTS (hand)
        f.write("pub static CARD_FRONTS: &[CardFront] = &[\n")
        for card_no, _tiles in fronts:
            ident = sanitize_ident(card_no)
            f.write(f"    CardFront {{ card_no: \"{card_no}\",\n")
            f.write(f'        tiles: &AL_front_{ident}.0,\n')
            f.write("    },\n")
        f.write("];\n\n")

        # STAGE_FRONTS
        f.write("pub static STAGE_FRONTS: &[CardFront] = &[\n")
        for card_no, _tiles in stage_fronts:
            ident = sanitize_ident(card_no)
            f.write(f"    CardFront {{ card_no: \"{card_no}\",\n")
            f.write(f'        tiles: &AL_stage_{ident}.0,\n')
            f.write("    },\n")
        f.write("];\n\n")

        # LIVE_FRONTS
        f.write("pub static LIVE_FRONTS: &[CardFront] = &[\n")
        for card_no, _tiles in live_fronts:
            ident = sanitize_ident(card_no)
            f.write(f"    CardFront {{ card_no: \"{card_no}\",\n")
            f.write(f'        tiles: &AL_live_{ident}.0,\n')
            f.write("    },\n")
        f.write("];\n\n")

        # WAITED_FRONTS
        f.write("pub static WAITED_FRONTS: &[CardFront] = &[\n")
        for card_no, _tiles in waited_fronts:
            ident = sanitize_ident(card_no)
            f.write(f"    CardFront {{ card_no: \"{card_no}\",\n")
            f.write(f'        tiles: &AL_wait_{ident}.0,\n')
            f.write("    },\n")
        f.write("];\n\n")

        f.write("pub static BACK_FRONT: &[u8] = &AL_back_front.0;\n\n")
        f.write(f"pub static BOARD_UI: &[u8] = &AL_board_ui.0;\n")

    # Prune stale files (cards removed/renamed since the last bake).
    # Stale .bins are invisible to the build (only referenced files embed)
    # but they pile up and confuse every future audit — 4,302 of them
    # accumulated before this step existed.
    for stale in BIN_DIR.glob("*.bin"):
        if stale.name not in written:
            stale.unlink()

    # Print the number this bake exists to control. A 32MB cart is the hard
    # ceiling and the art is ~95% of the ROM, so a silent regression here is
    # the difference between a bootable ROM and one that will not fit. Broken
    # out per kind because detail art is 73% of it and is the thing that
    # moves when the card count changes.
    per_kind: dict[str, int] = {}
    for name, size in blob_sizes.items():
        kind = name.split("_", 1)[0]
        per_kind[kind] = per_kind.get(kind, 0) + size
    total = sum(per_kind.values()) + len(master_pal_bytes)
    budget = 32 * 1024 * 1024
    print("baked art size (this is what embeds into the ROM):")
    for kind, size in sorted(per_kind.items(), key=lambda kv: -kv[1]):
        print(f"    {kind:<10} {size:>12,}B")
    print(f"    {'masterpal':<10} {len(master_pal_bytes):>12,}B")
    print(f"    {'TOTAL':<10} {total:>12,}B  ({total/1024/1024:.2f} MB, "
          f"{total/budget:.1%} of a 32MB cart)")


def _process_card_worker(args):
    """Worker function for multiprocessing - takes tuple of (card_no, master_q, master_pal_bytes)"""
    return process_card(*args)


def main():
    start_total = time.time()
    # Bake ALL non-energy cards (no second-class citizens)
    used = all_non_energy_card_nos()
    card_list = sorted(used)
    print(f"{len(card_list)} unique non-energy cards to bake")

    # Deterministic builds. The master palette is quantized from a
    # random 500-card sample, and the parallel pool returns cards in
    # completion order — both varied run-to-run, so two bakes of the
    # same source produced different ROMs (different card colours,
    # different table order) and no baker change could be verified
    # against a fixed reference. A fixed seed makes the sample (and
    # therefore every quantized pixel) reproducible; the per-kind
    # tables are sorted by card_no below so the emitted source is
    # byte-stable too. Runtime lookups are unaffected: display.rs
    # already binary-searches a card_no-sorted index (front_order),
    # so table order never reached the console.
    random.seed(BAKE_SEED)

    # Build master palette from a representative sample (much faster)
    print("Building master palette...")
    start = time.time()
    master_q, master_pal_bytes = build_master_palette(card_list)
    print(f"Palette build: {time.time() - start:.2f}s")

    # Process all cards in parallel using ProcessPoolExecutor for true parallelism
    entries = []
    fronts = []
    stage_fronts = []
    live_fronts = []
    waited_fronts = []
    missing = []
    # Index-0 audit, collected inline from the workers (see the
    # result loop below): (zeros/total, card_no, zeros, total).
    worst = []

    print("Processing cards...")
    start = time.time()
    processed = 0
    
    # Prepare arguments for workers
    worker_args = [(card_no, master_q, master_pal_bytes) for card_no in card_list]
    
    with ProcessPoolExecutor(max_workers=MAX_WORKERS) as executor:
        # Submit all tasks
        futures = {executor.submit(_process_card_worker, args): args[0] for args in worker_args}
        
        for fut in as_completed(futures):
            processed += 1
            if processed % 100 == 0:
                elapsed = time.time() - start
                print(f"  Processed {processed}/{len(card_list)} cards ({elapsed:.1f}s, {processed/elapsed:.1f} cards/s)")
            card_no, result = fut.result()
            if result is None:
                missing.append(card_no)
                continue
            # Blobs arrive already compressed; `zeros`/`total` are the
            # index-0 audit numbers computed on the uncompressed grids
            # inside the worker (see process_card).
            tiles, ftiles, stiles, ltiles, wtiles, rotated, zeros, total = result
            if rotated:
                print(f"  upright: {card_no}")
            if zeros:
                worst.append((zeros / total, card_no, zeros, total))
            entries.append((card_no, tiles, ftiles, stiles, ltiles, wtiles))
            fronts.append((card_no, ftiles))
            stage_fronts.append((card_no, stiles))
            live_fronts.append((card_no, ltiles))
            waited_fronts.append((card_no, wtiles))

    elapsed = time.time() - start
    print(f"Processed {len(entries)} cards in {elapsed:.1f}s ({len(entries)/elapsed:.1f} cards/s)")
    if missing:
        print(f"missing: {missing[:20]}")

    # The pool returns cards in completion order, which varies
    # run-to-run. Sort every per-kind table by card_no so the
    # emitted source (and the .bin write order) is byte-stable
    # across bakes. Runtime lookups are order-independent (they
    # binary-search a card_no-sorted index), so this is purely
    # build reproducibility.
    entries.sort(key=lambda e: e[0])
    fronts.sort(key=lambda e: e[0])
    stage_fronts.sort(key=lambda e: e[0])
    live_fronts.sort(key=lambda e: e[0])
    waited_fronts.sort(key=lambda e: e[0])

    # Audit: index 0 is hardware-transparent, so any art pixel quantized
    # to 0 renders as a hole. With magenta reserved at 0 this must be ~0
    # everywhere; print the worst offenders either way. (Collected inline
    # above, on the uncompressed grids, while the worker still had them.)
    worst.sort(reverse=True)
    if worst:
        print(f"index-0 pixels: {len(worst)} cards affected, worst:")
        for pct, no, z, total in worst[:10]:
            print(f"  {pct:.1%} {no} ({z}/{total})")
    else:
        print("index-0 pixels: none (all art opaque)")

    # Clear image cache to free memory before final write
    clear_image_cache()

    # These are fast, do sequentially
    print("Baking UI tiles...")
    ui_tiles = bake_ui_tiles()
    print("Baking back front...")
    back_front = bake_back_front(master_q)
    
    print("Writing output...")
    start = time.time()
    write_gen(entries, fronts, stage_fronts, live_fronts, waited_fronts, back_front, ui_tiles, master_pal_bytes)
    print(f"Write gen: {time.time() - start:.2f}s")
    print(f"Total time: {time.time() - start_total:.1f}s")
    print(f"wrote {OUT_RS}")


if __name__ == "__main__":
    main()