#!/usr/bin/env python3
"""Bake per-deck card INDEX tables into the main engine.

Each port's deck list is just card numbers (web_ui/decks/*.txt). The full card
database is already embedded once as `core::cards_gen::CARD_BLOB` (711 KiB), so
a deck does not need a private copy of its cards — it needs the RECORD INDICES
of its cards in that blob.

This baker resolves every deck to those indices and writes one shared table:

    engine/baked/deck_indices.bin   header + u32 offsets + u16 record indices
    engine/src/decks_cards_gen.rs   DECK_INDEX_BLOB + DECK_COUNT

`card_binary::decode_deck_cards(i)` then decodes exactly that deck's cards out
of the one blob, so all 1,267 decks together cost 74 KiB instead of 598 MiB.

HISTORY: this used to emit one full CARD-format blob per deck
(`engine/baked/decks/*.bin`, `DECK_CARD_BLOBS`). Each blob re-serialised every
card it referenced, so 1,267 decks came to 598 MB and the GBA ROM link failed
with `.rodata overflows region 'rom' by 620361448 bytes`. The per-deck blobs
existed only because the `snes` target could not embed the 711 KiB CARD_BLOB as
a single object; that target is abandoned (it cannot hold the game at all), so
the workaround is gone and indices are the only form.

Deck index order is unchanged: index 0 is the first web_ui/decks/*.txt when
sorted by filename, which is also the order platforms/*/src/decks_baked.rs
lists menus in. Both come from this script, which is what keeps them aligned.
"""

import json
import re
import struct
import sys
from pathlib import Path

MAGIC = b"DKIX"

# The engine's index table covers every deck. Console MENUS are a curated
# prefix instead: their boot code eagerly materialises `Vec<Vec<String>>` for
# every menu entry (see platforms/gba/src/bin/rabuka_gba.rs). All 1,267 decks
# would be ~91k heap Strings — impossible in the GBA's 288 KB RAM. 24 is the
# historic menu size and keeps those builds working; raising it means first
# making deck card lists lazy at pick time, not just changing this number.
MENU_DECK_LIMIT = 24


def find_repo_root() -> Path:
    candidates = [Path.cwd()]
    try:
        candidates.append(Path(__file__).resolve().parent.parent)
    except (NameError, OSError):
        pass
    for start in candidates:
        for p in [start, *start.parents]:
            if (p / "cards" / "compile_cards.py").exists():
                return p
    return candidates[0]


REPO = find_repo_root()
sys.path.insert(0, str(REPO / "cards"))


def normalize(raw: str) -> str:
    """Fold a card number to the form the deck lists use.

    Mirrors `card_binary::normalize_card_no`: uppercase ASCII, halfwidth
    punctuation (`＋`→`+`, `！`→`!`, `－`→`-`), fullwidth alnum → ASCII.
    cards.json and the blob keep raw fullwidth spellings while deck lists use
    the folded form, so the two sides only meet after folding both.
    """
    out = []
    for ch in raw:
        if "a" <= ch <= "z":
            out.append(chr(ord(ch) - 32))
        elif "\uff41" <= ch <= "\uff5a":
            out.append(chr(ord(ch) - 0xFEE0))
        elif "\uff10" <= ch <= "\uff19":
            out.append(chr(ord(ch) - 0xFEE0))
        elif ch == "\uff0b":
            out.append("+")
        elif ch == "\uff01":
            out.append("!")
        elif ch == "\uff0d":
            out.append("-")
        else:
            out.append(ch)
    return "".join(out)


def parse_deck_file(f: Path) -> list[str]:
    """Parse a deck file into an expanded card_no list (duplicates kept)."""
    card_nos = []
    for line in f.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        # Comment prose is not a card. It used to fall through to the bare
        # card-number branch, so every `//` line was fed to the resolver and a
        # comment quoting a card number would have been baked into the deck.
        if line.startswith("//") or line.startswith("#"):
            continue
        m = re.match(r"^(\d+)\s*x\s*(.+)$", line)
        if m:
            qty = int(m.group(1))
            card_nos.extend([m.group(2).strip()] * qty)
            continue
        m = re.match(r"^(.*?)\s*x\s*(\d+)$", line)
        if m:
            qty = int(m.group(2))
            card_nos.extend([m.group(1).strip()] * qty)
            continue
        card_nos.append(line)
    return card_nos


def canonical_blob_order(cards_dict: dict) -> list[str]:
    """The exact record order `compile_cards.compile_all` writes into cards.bin.

    compile_all() does `sorted(cards_dict.items(), key=lambda x: x[0])`, so
    blob record N is the Nth card number in that sort. `decode_card_from_blob`
    indexes by that position, which makes this list the authority for every
    index this script emits.
    """
    return [k for k, _ in sorted(cards_dict.items(), key=lambda x: x[0])]


def deck_card_indices(card_nos: list[str], index_by_no: dict) -> list[int]:
    """Resolve a deck to unique blob indices, first-seen order preserved.

    Duplicates collapse (a deck plays 4 copies of one card; the blob holds it
    once). Unresolvable entries are dropped here and made fatal by the caller,
    which compares the wanted set against the resolved one.
    """
    out = []
    seen = set()
    for cn in card_nos:
        n = normalize(cn)
        if n in seen:
            continue
        seen.add(n)
        idx = index_by_no.get(n)
        if idx is not None:
            out.append(idx)
    return out


def encode_index_table(deck_indices: list[list[int]]) -> bytes:
    """Serialize the deck table.

    Layout (all little-endian):
        "DKIX"          4  magic
        u16             deck count
        u16             reserved (0) — keeps the offsets u32-aligned
        u32 * (n + 1)   byte offsets into the index area, in u16 UNITS, so the
                        first is always 0 and the last is the total index count
        u16 * total     CARD_BLOB record indices

    Offsets are u16-unit based rather than byte based purely to halve them;
    they are u32 so the table can grow past 65k cards without a format change
    (1,267 decks currently hold ~61k).
    """
    count = len(deck_indices)
    offsets = [0]
    flat = []
    for indices in deck_indices:
        flat.extend(indices)
        offsets.append(len(flat))
    header = MAGIC + struct.pack("<HH", count, 0)
    offset_bytes = struct.pack(f"<{len(offsets)}I", *offsets)
    data = struct.pack(f"<{len(flat)}H", *flat) if flat else b""
    return header + offset_bytes + data


def _write_if_changed(path, data: bytes) -> None:
    """Write only when bytes differ (byte-exact compare preserves LF)."""
    try:
        if path.exists() and path.read_bytes() == data:
            return
    except OSError:
        pass
    path.write_bytes(data)


def main() -> None:
    # --engine-only: write just the engine outputs (deck_indices.bin +
    # decks_cards_gen.rs). CI's engine job needs only those; the seven
    # platform decks_baked.rs writes are for the platform builds.
    engine_only = "--engine-only" in sys.argv
    cards_dict = json.loads((REPO / "cards" / "cards.json").read_text(encoding="utf-8"))
    order = canonical_blob_order(cards_dict)
    if len(order) > 0xFFFF:
        # The blob header stores the record count as u16, so compile_cards.py
        # would already have truncated it; failing here names the real cause.
        print(f"too many cards for a u16 record count: {len(order)}", file=sys.stderr)
        sys.exit(1)

    index_by_no = {}
    for i, card_no in enumerate(order):
        index_by_no.setdefault(normalize(card_no), i)
    if len(index_by_no) != len(order):
        print(
            f"warning: {len(order) - len(index_by_no)} card numbers collide after "
            "folding; those decks resolve to the first one",
            file=sys.stderr,
        )

    deck_files = sorted((REPO / "web_ui" / "decks").glob("*.txt"))
    print(f"{len(deck_files)} deck files, {len(order)} cards in the blob")

    deck_data = []
    deck_indices = []
    unresolved = 0
    for f in deck_files:
        card_nos = parse_deck_file(f)
        indices = deck_card_indices(card_nos, index_by_no)
        wanted = {normalize(c) for c in card_nos}
        unresolved += len(wanted - {normalize(order[i]) for i in indices})
        deck_data.append((f.stem, card_nos))
        deck_indices.append(indices)
        print(f"  {f.stem:32s} {len(card_nos):4d} refs -> {len(indices):3d} unique cards")

    table = encode_index_table(deck_indices)
    total_indices = sum(len(d) for d in deck_indices)
    print(
        f"deck table: {len(table)} bytes "
        f"({len(deck_indices)} decks, {total_indices} indices, "
        f"{total_indices * 2} bytes of index data)"
    )
    if unresolved:
        # Fatal, not a note: comment lines are skipped now, so a ref that does
        # not resolve means the baked decks silently differ from the files.
        raise SystemExit(f"{unresolved} deck refs did not resolve to a blob card")

    bins_dir = REPO / "engine" / "baked"
    bins_dir.mkdir(parents=True, exist_ok=True)
    out_bin = bins_dir / "deck_indices.bin"
    _write_if_changed(out_bin, table)
    print(f"wrote {out_bin} ({len(table)} bytes)")

    src = [
        "// Auto-generated by tools/bake_deck_cards.py -- do not edit.",
        "//",
        "// Per-deck CARD_BLOB record indices. Each deck stores only the u16",
        "// indices of its unique cards, so 1,267 decks cost 74 KiB on top of",
        "// the single 711 KiB card blob instead of re-serialising every card",
        "// (that was 598 MB and broke the GBA ROM link).",
        "//",
        "// Deck index 0 is the first web_ui/decks/*.txt when sorted by name,",
        "// the same order platforms/*/src/decks_baked.rs lists menus in.",
        "//",
        "// Format: \"DKIX\" + u16 deck count + u16 reserved,",
        "//         then (count + 1) u32 offsets in u16 units,",
        "//         then the u16 indices. Parsed by",
        "//         card_binary::decode_deck_cards.",
        "//",
        "// Gated off `snes` for the same reason CARD_BLOB is: that 16-bit target",
        "// cannot represent a single >64KB object. The snes port is abandoned.",
        "",
        '#[cfg(not(feature = "snes"))]',
        'pub static DECK_INDEX_BLOB: &[u8] = include_bytes!("../baked/deck_indices.bin");',
        "",
        "/// Number of decks in [`DECK_INDEX_BLOB`].",
        "pub const DECK_COUNT: usize = "
        + str(len(deck_indices))
        + ";",
        "",
    ]
    out_rs = REPO / "engine" / "src" / "decks_cards_gen.rs"
    _write_if_changed(out_rs, ("\n".join(src)).encode("utf-8"))
    print(f"wrote {out_rs}")

    if engine_only:
        print("--engine-only: skipping platform decks_baked.rs writes")
        return

    # ---- decks_baked.rs for every platform crate ----
    # Same glob and same sort order as the table above, so menu index i always
    # corresponds to deck i. Generating these HERE (not elsewhere) is what
    # prevents the menu list and the baked data from drifting apart — that
    # drift caused "AI player has an empty deck" on every console port.
    # Only a prefix is listed: see MENU_DECK_LIMIT above for the RAM reason.
    template = """// Auto-generated by tools/bake_deck_cards.py -- do not edit.
// Deck index order is ALIGNED with engine/src/decks_cards_gen.rs
// (both come from web_ui/decks/*.txt sorted by filename). The menu lists a
// prefix of that table; see MENU_DECK_LIMIT in the baker.

pub struct DeckInfo {{
    pub name: &'static str,
    pub cards: &'static [&'static str],
}}

pub const DECKS: &[DeckInfo] = &[
{entries}
];
"""
    entries = []
    for name, card_nos in deck_data[:MENU_DECK_LIMIT]:
        cards_js = ",\n            ".join(f'"{c}"' for c in card_nos)
        entries.append(
            "    DeckInfo {\n"
            f'        name: "{name}",\n'
            "        cards: &[\n            "
            + cards_js
            + ",\n        ],\n    },"
        )
    baked_rs = template.format(entries="\n".join(entries))
    # B3: ONE canonical copy; platform crates include! it via a shim
    # (platforms/<crate>/src/decks_baked.rs). Former per-crate copies
    # (7 byte-identical files) and the stub ports cdi/genesis/ps1 are gone.
    shared = REPO / "platforms" / "shared" / "decks_baked.rs"
    shared.parent.mkdir(parents=True, exist_ok=True)
    shared.write_text(baked_rs, encoding="utf-8")
    print(f"wrote {shared}")
    shim = (
        "// Canonical deck table lives in platforms/shared/decks_baked.rs\n"
        "// (B3 centralisation); regenerate via tools/bake_deck_cards.py.\n"
        'include!("../../shared/decks_baked.rs");\n'
    )
    for crate in ("ds", "gba", "jaguar"):
        p = REPO / "platforms" / crate / "src" / "decks_baked.rs"
        if p.parent.exists() and (
            not p.exists()
            or "platforms/shared" not in p.read_text(encoding="utf-8", errors="ignore")
        ):
            p.write_text(shim, encoding="utf-8")
            print(f"wrote shim {p}")


if __name__ == "__main__":
    main()
