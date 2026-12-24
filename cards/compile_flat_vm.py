#!/usr/bin/env python3
"""Phase 3B — Flat Suspendable VM bytecode compiler (docs/FLAT_VM_ISA.md).

Reads `cards/abilities.json`, reuses `compile_abilities.compile_all()` to obtain
the exact normalized binary-TLV ability trees, and lowers them to a *numeric
ordinal* bytecode (`cards/build/flat_bytecode.bin`) plus a generated Rust table
(`engine/src/ability/flat_bytecode_gen.rs`).

Why this is a distinct artifact from `abilities.bin` (shared with the C port):

  * `abilities.bin` interns ALL 7,007 strings (keys + control values + 4,518
    Japanese description strings) into one 858 KB table and indexes them with
    frequency-ordered u8+escape ordinals. Decoding still dispatches on string
    keys via `get_string()` + `match key: &str` (strcmp-style).
  * `flat_bytecode.bin` splits the vocabulary on the control/display boundary:
      - FLAT_KEYS        : 244 field keys, frequency-ordered -> all fit in u8
                           (<0xFE), so key dispatch becomes a dense u8 ordinal.
      - FLAT_CTRL_STRINGS: 368 control strings (7.7 KB) closed vocabulary that
                           drives 100% of gameplay control flow (actions, zones,
                           operators, durations, card types, ...).
      - display strings  : 4,518 description strings, 819 KB, NEVER consulted by
                           control flow — gated by RB_FEAT_DESC_TEXT / desc flags.
    The control path is therefore a ~8 KB closed ordinal vocabulary, which is
    the precondition for replacing strcmp AST dispatch with numeric opcodes
    (Phase 3C) and for porting to C with match-local uint8_t card IDs (3D).

The encoding is byte-compatible with `engine/src/ability/vm.rs::BcReader` so
`flat_vm::get_ability_flat(idx)` can reuse the existing generated effect and
condition decoders unchanged — proving 1,143/1,143 lossless decode equivalence
against `vm::get_ability(idx)` before any opcode semantics change.

Run: `py -3 cards/compile_flat_vm.py` (from the repo root).
"""

import collections
import json
import struct
import sys
from pathlib import Path

CARDS_DIR = Path(__file__).resolve().parent
ROOT = CARDS_DIR.parent
sys.path.insert(0, str(CARDS_DIR))

import compile_abilities as ca  # noqa: E402

MAGIC = b"RBFV"
VERSION = 1

# Display-only fields: their strings are never read by control flow.
DISPLAY_KEYS = {"text", "full_text", "triggerless_text", "quoted_text"}


def ridx(b: bytes, p: int):
    """Read a BcReader-compatible index (u8, 0xFE -> u16)."""
    x = b[p]
    p += 1
    if x == 0xFE:
        return struct.unpack_from("<H", b, p)[0], p + 2
    return x, p


def rlen(b: bytes, p: int):
    return ridx(b, p)


def decode_val(b: bytes, p: int, strings):
    """Decode one compacted binary-TLV value from `compile_abilities.compile_all`."""
    t = b[p]
    p += 1
    if t in (0x00, 0x01, 0x02):
        return (None if t == 0x00 else t == 0x02), p
    if t == 0x03:
        n = b[p]
        p += 1
        if n == 0xFF:
            return struct.unpack_from("<I", b, p)[0], p + 4
        return n, p
    if t == 0x04:
        return struct.unpack_from("<d", b, p)[0], p + 8
    if t == 0x06:
        idx, p = ridx(b, p)
        return strings[idx], p
    if t == 0x07:
        n, p = rlen(b, p)
        arr = []
        for _ in range(n):
            v, p = decode_val(b, p, strings)
            arr.append(v)
        return arr, p
    if t in (0x08, 0x09):
        vtag = None
        if t == 0x09:
            vtag = b[p]
            p += 1
        n, p = rlen(b, p)
        obj = {}
        for _ in range(n):
            ki, p = ridx(b, p)
            v, p = decode_val(b, p, strings)
            obj[strings[ki]] = v
        return ("obj", vtag, obj), p
    raise ValueError(f"unknown TLV tag {t:#x} at byte {p - 1}")


def collect_vocab(objs):
    """Collect frequency-ranked key and control/display string vocabularies."""
    key_freq = collections.Counter()
    ctrl_freq = collections.Counter()
    disp_freq = collections.Counter()

    def walk(node, field=None):
        if isinstance(node, tuple) and node and node[0] == "obj":
            _, vtag, obj = node
            for k, v in obj.items():
                key_freq[k] += 1
                walk(v, k)
        elif isinstance(node, list):
            for x in node:
                walk(x, field)
        elif isinstance(node, str):
            if field in DISPLAY_KEYS or field is None:
                disp_freq[node] += 1
            else:
                ctrl_freq[node] += 1

    for o in objs:
        walk(o)
    # Deterministic order: descending frequency, then lexicographic.
    keys = [k for k, _ in sorted(key_freq.items(), key=lambda kv: (-kv[1], kv[0]))]
    ctrl = [s for s, _ in sorted(ctrl_freq.items(), key=lambda kv: (-kv[1], kv[0]))]
    disp = [s for s, _ in sorted(disp_freq.items(), key=lambda kv: (-kv[1], kv[0]))]
    return keys, ctrl, disp


def write_idx(out: bytearray, idx: int):
    if idx < 0xFE:
        out.append(idx)
    else:
        out.append(0xFE)
        out.extend(struct.pack("<H", idx))


def write_int(out: bytearray, v: int):
    out.append(0x03)
    if 0 <= v <= 0xFD:
        out.append(v)
    elif 0 <= v <= 0xFFFF:
        out.append(0xFE)
        out.extend(struct.pack("<H", v))
    else:
        out.append(0xFF)
        out.extend(struct.pack("<I", v & 0xFFFFFFFF))


def encode_val(node, out: bytearray, key_ord, str_ord):
    if node is None:
        out.append(0x00)
    elif node is False:
        out.append(0x01)
    elif node is True:
        out.append(0x02)
    elif isinstance(node, int):
        write_int(out, node)
    elif isinstance(node, float):
        out.append(0x04)
        out.extend(struct.pack("<d", node))
    elif isinstance(node, str):
        out.append(0x06)
        write_idx(out, str_ord[node])
    elif isinstance(node, list):
        out.append(0x07)
        write_idx(out, len(node))
        for x in node:
            encode_val(x, out, key_ord, str_ord)
    elif isinstance(node, tuple) and node and node[0] == "obj":
        _, vtag, obj = node
        if vtag is None:
            out.append(0x08)
        else:
            out.append(0x09)
            out.append(vtag)
        write_idx(out, len(obj))
        for k, v in obj.items():
            write_idx(out, key_ord[k])
            encode_val(v, out, key_ord, str_ord)
    else:
        raise TypeError(f"cannot encode {type(node)}")


def rust_str(b: bytes) -> str:
    """Escape bytes as a Rust string literal body."""
    return (
        b.replace(b"\\", b"\\\\")
        .replace(b'"', b'\\"')
        .replace(b"\n", b"\\n")
        .replace(b"\r", b"\\r")
        .replace(b"\t", b"\\t")
        .decode("utf-8")
    )


def main():
    with open(CARDS_DIR / "abilities.json", encoding="utf-8") as f:
        data = json.load(f)
    abilities = data["unique_abilities"]
    comp = ca.compile_all(abilities)

    # Decode the exact normalized trees the Rust vm.rs decodes.
    objs = []
    for i in range(len(abilities)):
        o, p = decode_val(comp.bytecode, comp.offsets[i], comp.strings)
        assert p == comp.offsets[i + 1], (i, p, comp.offsets[i + 1])
        objs.append(o)

    keys, ctrl, disp = collect_vocab(objs)
    assert len(keys) < 0xFE, f"key ordinals exceed u8 fast path: {len(keys)}"
    # Control strings come FIRST so ordinals 0..len(ctrl)-1 are the closed
    # gameplay vocabulary; display strings follow.
    all_strings = ctrl + disp
    key_ord = {k: i for i, k in enumerate(keys)}
    str_ord = {s: i for i, s in enumerate(all_strings)}

    flat = bytearray()
    deltas = []
    for o in objs:
        start = len(flat)
        encode_val(o, flat, key_ord, str_ord)
        deltas.append(len(flat) - start)
        assert len(flat) - start <= 0xFFFF

    build = CARDS_DIR / "build"
    build.mkdir(parents=True, exist_ok=True)
    blob = bytearray()
    str_offsets = []
    for s in all_strings:
        str_offsets.append(len(blob))
        blob.extend(s.encode("utf-8"))
    str_offsets.append(len(blob))

    (build / "flat_strings.bin").write_bytes(blob)
    (build / "flat_bytecode.bin").write_bytes(MAGIC + struct.pack("<I", VERSION) + flat)

    off_str = ", ".join(str(d) for d in deltas)
    str_off_str = ", ".join(str(x) for x in str_offsets)
    keys_str = ", ".join('"' + rust_str(k.encode("utf-8")) + '"' for k in keys)
    # Rust source uses a raw byte blob + offsets for strings (Japanese UTF-8),
    # and a &[&str] table for the 244 field keys (ASCII).
    src = f"""// Auto-generated by cards/compile_flat_vm.py (Phase 3B) — DO NOT EDIT.
//
// Flat Suspendable VM numeric ordinal bytecode (docs/FLAT_VM_ISA.md).
// Control/display split: {len(ctrl)} control strings ({sum(len(s.encode('utf-8')) for s in ctrl)} B)
// drive 100% of gameplay; {len(disp)} display strings ({sum(len(s.encode('utf-8')) for s in disp)} B)
// are description text only and never consulted by control flow.

pub const FLAT_MAGIC: &[u8; 4] = b"RBFV";
pub const FLAT_VERSION: u32 = {VERSION};
pub const NUM_FLAT_ABILITIES: usize = {len(deltas)};
pub const FLAT_CTRL_COUNT: usize = {len(ctrl)};
pub const FLAT_KEY_COUNT: usize = {len(keys)};

/// Field keys, frequency-ordered; all fit in a 1-byte ordinal (<0xFE).
pub const FLAT_KEYS: &[&str] = &[{keys_str}];

/// Every interned string (control first, then display), as UTF-8 bytes.
pub const FLAT_STRINGS_BLOB: &[u8] =
    include_bytes!("../../../cards/build/flat_strings.bin");
pub const FLAT_STRINGS_OFFSETS: &[u32] = &[{str_off_str}];

/// The flat ordinal bytecode for ability `idx` is
/// `FLAT_BYTECODE[FLAT_OFFSET[idx]..FLAT_OFFSET[idx+1]]` (excluding the 8-byte
/// header). Used by flat_vm::get_ability_flat as a lossless BcReader source,
/// and by the Phase 3C suspendable executor as the opcode stream.
pub const FLAT_BYTECODE: &[u8] =
    include_bytes!("../../../cards/build/flat_bytecode.bin");
pub const FLAT_HEADER_LEN: usize = 8;
pub const FLAT_OFFSET_DELTAS: &[u16] = &[{off_str}];

#[inline]
pub fn flat_offset_of(idx: usize) -> usize {{
    let mut off = FLAT_HEADER_LEN;
    for d in &FLAT_OFFSET_DELTAS[..idx] {{
        off += *d as usize;
    }}
    off
}}

#[inline]
pub fn get_flat_key(ord: usize) -> Option<&'static str> {{
    FLAT_KEYS.get(ord).copied()
}}

#[inline]
pub fn get_flat_string(ord: usize) -> Option<&'static str> {{
    if ord + 1 >= FLAT_STRINGS_OFFSETS.len() {{ return None; }}
    let start = FLAT_STRINGS_OFFSETS[ord] as usize;
    let end = FLAT_STRINGS_OFFSETS[ord + 1] as usize;
    unsafe {{ Some(core::str::from_utf8_unchecked(&FLAT_STRINGS_BLOB[start..end])) }}
}}

#[inline]
pub fn is_ctrl_string(ord: usize) -> bool {{
    ord < FLAT_CTRL_COUNT
}}
"""
    engine_gen = ROOT / "engine" / "src" / "ability" / "flat_bytecode_gen.rs"
    engine_gen.write_text(src, encoding="utf-8")

    print(f"abilities: {len(objs)}")
    print(f"FLAT_KEYS: {len(keys)}")
    print(f"FLAT_CTRL_STRINGS: {len(ctrl)} ({sum(len(s.encode('utf-8')) for s in ctrl)} B)")
    print(f"display strings: {len(disp)} ({sum(len(s.encode('utf-8')) for s in disp)} B)")
    print(f"flat_bytecode.bin: {len(flat)} B (vs abilities.bin {len(comp.bytecode)} B)")
    print(f"flat_strings.bin:  {len(blob)} B (vs abilities_strings.bin 858 KB)")
    print(f"wrote {engine_gen}")


if __name__ == "__main__":
    main()
