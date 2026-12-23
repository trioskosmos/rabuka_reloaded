"""Compile cards.json into a compact binary blob + cards_gen.rs."""

import hashlib
import json
import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from build_lib import StringTable, encode_strtab, write_blob_and_offsets, compress_with_header, write_generation_manifest, sha256_short, write_bytes_if_changed

HEART_COLORS = {
    "heart00": 0,
    # `heart0` is the spelling cards.json uses in `need_heart`; the Rust side
    # declares it as an alias of Heart00 (core/card/data.rs).
    "heart0": 0,
    "heart01": 1,
    "heart02": 2,
    "heart03": 3,
    "heart04": 4,
    "heart05": 5,
    "heart06": 6,
    # 無 = COLOURLESS, deliberately index 0 (HeartColor::Heart00): it only fills
    # heart0 requirements and never a specific colour. cheer.rs reads
    # `b_heart07: N` as 2N colourless hearts.
    "heart07": 0,
    "b_all": 7,
    "draw": 8,
    "score": 9,
    "all": 10,
    # ver.1.09: b_heart08 / heart08 is the 橙 (orange) blade heart. It sits
    # outside the 8-bucket heart array on purpose (rule 2.1.1.4 / 8.3.16.1.1:
    # it can neither be chosen nor substituted by a wildcard).
    "heart08": 11,
}
CARDTYPE = {"メンバー": 0, "ライブ": 1, "エネルギー": 2}


def build_string_table(cards: list[dict]) -> StringTable:
    st = StringTable()
    for card in cards:
        st.intern(card.get("card_no", ""))
        st.intern(card.get("name", ""))
        st.intern(card.get("series", ""))
        st.intern(card.get("unit", ""))
        st.intern(card.get("img", ""))
        st.intern(card.get("product", ""))
        st.intern(card.get("rare", ""))
        st.intern(card.get("ability", ""))
    return st


def _heart_index(color_str: str) -> int:
    """Index of a heart key, refusing unknown ones.

    The old default was 0 = heart00, the colourless WILDCARD: an unknown key
    (a future printed colour, a typo like `heart1`) compiled to the most
    permissive heart instead of failing, so the card silently accepted
    requirements it cannot satisfy.
    """
    key = color_str[2:] if color_str.startswith("b_") and color_str != "b_all" else color_str
    if key not in HEART_COLORS:
        raise KeyError(
            f"unknown heart key {color_str!r} - known: {sorted(HEART_COLORS)}"
        )
    return HEART_COLORS[key]


def parse_hearts(h: dict | None) -> list[tuple[int, int]]:
    if not h:
        return []
    result = []
    for color_str, count in h.items():
        result.append((_heart_index(color_str), min(count, 255)))
    return result


def encode_card(card: dict, st: StringTable) -> bytes:
    ctype = CARDTYPE.get(card.get("type", ""), 0)
    cost = card.get("cost", 0)
    blade = card.get("blade", 0)
    score = card.get("score", 0)

    base_hearts = parse_hearts(card.get("base_heart", {}))
    blade_hearts = parse_hearts(card.get("blade_heart", {}))
    need_hearts = parse_hearts(card.get("need_heart", {}))
    special = card.get("special_heart", None)
    if special and any(v > 0 for v in special.values()):
        has_special = 1
    else:
        has_special = 0
        special = None

    has_cost = 1 if "cost" in card else 0
    has_score = 1 if "score" in card else 0
    type_flags = ctype | (has_special << 2) | (has_cost << 3) | (has_score << 4)

    nb = len(base_hearts)
    nbl = len(blade_hearts)
    nn = len(need_hearts)

    out = bytearray()
    out.extend(struct.pack("<H", st.intern(card.get("card_no", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("name", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("series", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("group", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("unit", "")) if card.get("unit") else 0xFFFF))
    out.extend(struct.pack("<H", st.intern(card.get("img", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("product", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("rare", ""))))
    out.extend(struct.pack("<H", st.intern(card.get("ability", "")) if card.get("ability") else 0xFFFF))
    out.extend(struct.pack("<B", type_flags))
    out.extend(struct.pack("<B", min(cost, 255)))
    out.extend(struct.pack("<B", min(blade, 255)))
    out.extend(struct.pack("<B", min(score, 255)))
    out.extend(struct.pack("<B", nb))
    out.extend(struct.pack("<B", nbl))
    out.extend(struct.pack("<B", nn))

    for h in base_hearts + blade_hearts + need_hearts:
        out.extend(struct.pack("<BB", h[0], min(h[1], 255)))

    if special:
        for color_str, count in special.items():
            col_idx = _heart_index(color_str)
            out.extend(struct.pack("<BB", col_idx, min(count, 255)))
            break

    return bytes(out)


def compile_all(cards_dict: dict) -> tuple[bytes, list[int], list[str]]:
    items = sorted(cards_dict.items(), key=lambda x: x[0])
    cards = [c for _, c in items]

    st = build_string_table(cards)
    strings = st.get_strings()

    lengths = []
    card_data = bytearray()
    for card in cards:
        before = len(card_data)
        card_data.extend(encode_card(card, st))
        lengths.append(len(card_data) - before)

    header = struct.pack("<4sHI", b"CARD", len(cards), sum(len(s.encode("utf-8")) + 2 for s in strings))
    strtab = encode_strtab(strings)
    length_table = struct.pack(f"<{len(lengths)}B", *lengths)

    blob = header + strtab + length_table + bytes(card_data)
    return blob, lengths, strings


def generate_cards_gen(blob: bytes, lengths: list[int], strings: list[str], build_dir: Path, write_rs: bool = True, write_bin: bool = True):
    build_dir.mkdir(parents=True, exist_ok=True)
    if write_bin:
        write_bytes_if_changed(build_dir / "cards.bin", blob)
    if not write_rs:
        # P9: the cards/build/cards_gen.rs copy had no consumer (only the
        # engine/src/core copy is compiled; the build copy's include_bytes!
        # path does not even resolve from cards/build). cards.bin is still
        # written here — the canonical engine copy includes it by path.
        return

    str_lits = ", ".join(json.dumps(s, ensure_ascii=False) for s in strings)

    src = f"""// Auto-generated by compile_cards.py

/// The full card database (all cards). The 16-bit `snes` target cannot
/// represent a single >64KB object, so this is excluded there; that port is
/// abandoned. Decks no longer carry private card copies — they index into
/// this blob via `decks_cards_gen::DECK_INDEX_BLOB`.
#[cfg(not(feature = "snes"))]
pub const CARD_BLOB: &[u8] = include_bytes!("../../../cards/build/cards.bin");

/// String table for card data. Indexed by u16 references in the blob.
pub const CARD_STRINGS: &[&str] = &[{str_lits}];
"""
    # newline="\n" (P12/A17): pin LF so Windows text mode cannot rewrite
    # the generated Rust to CRLF (the sole remaining CRLF hole, D71).
    # Byte-compare first (write_bytes_if_changed) so an unchanged
    # regeneration keeps the mtime — and a CRLF leftover still differs
    # from the LF bytes and gets rewritten.
    write_bytes_if_changed(build_dir / "cards_gen.rs", src.encode("utf-8"))


def main():
    cards_path = Path(__file__).parent / "cards.json"
    if not cards_path.exists():
        print(f"cards.json not found at {cards_path}", file=sys.stderr)
        sys.exit(1)

    cards_dict = json.loads(cards_path.read_text(encoding="utf-8"))
    print(f"Loaded {len(cards_dict)} cards from {cards_path}")

    blob, lengths, strings = compile_all(cards_dict)
    print(f"Blob size: {len(blob)} bytes")
    print(f"Cards: {len(lengths)}")
    print(f"Strings: {len(strings)}")
    avg = sum(lengths) / max(len(lengths), 1)
    print(f"Avg bytes per card: {avg:.1f}")

    build_dir = Path(__file__).parent / "build"
    generate_cards_gen(blob, lengths, strings, build_dir, write_rs=False)
    print(f"Wrote cards.bin ({len(blob)} bytes)")

    engine_dir = Path(__file__).parent.parent / "engine" / "src" / "core"
    # A17: write_bin=False — the generated cards_gen.rs includes
    # ../../../cards/build/cards.bin (written above); an engine/src/core
    # copy was a dead 729KB duplicate no path ever read.
    generate_cards_gen(blob, lengths, strings, engine_dir, write_bin=False)
    print(f"Wrote cards_gen.rs to {engine_dir}")

    compressed = compress_with_header(blob, b"CARD")
    write_bytes_if_changed(build_dir / "cards.bin.z", compressed)
    print(f"Compressed: {len(compressed)} bytes")

    write_generation_manifest(
        build_dir,
        "compiled_cards.v1",
        "cards/compile_cards.py",
        "cards/cards.json",
        sha256_short(cards_path),
        len(cards_dict),
        len(blob),
        len(compressed),
        "cards",
        # zlib output depends on the zlib BUILD, not just the level, so the same
        # cards.json compresses to different bytes under a different Python. That
        # shows up as a ~70-byte binary diff with an unchanged input hash, which is
        # indistinguishable from corruption unless it is recorded. `refresh.py
        # --check` compares these against the running interpreter.
        extra={
            # In-memory hashes (cards.bin == blob, cards.bin.z == compressed
            # by construction above) so the manifest writer need not
            # re-read the files it just wrote.
            "sha256": hashlib.sha256(blob).hexdigest()[:16],
            "compressed_sha256": hashlib.sha256(compressed).hexdigest()[:16],
            "zlib": zlib.ZLIB_VERSION,
            "python": "%d.%d.%d" % sys.version_info[:3],
        },
    )
    print("  manifest: generation_manifest.json")

    return blob, lengths, strings


if __name__ == "__main__":
    main()