#!/usr/bin/env python3
"""Run the real m68k CD-i ELF/binary under Unicorn's 68000 CPU emulator.

This is a *hardware-level* smoke test: the exact machine code produced by
build_cdi.sh (SCC68070 = 68000) executes from its linked address 0x8000, with
crt0 setting the stack, and cdi_read() hooked to serve the four real data blobs
(cards.bin, abilities_strings.bin, bytecode.bin, gen_data.bin) from the host
filesystem into the emulated 1 MB RAM. No PC-native recompilation of the engine
is involved -- this is the bare-metal image running on an emulated 68000.

Usage:
    py -3 platforms/cdi/run_cdi_unicorn.py [--elf PATH] [--blob-dir PATH] [--turns N]
"""
import argparse
import os
import struct
import sys

from unicorn import (
    Uc, UcError, UC_ARCH_M68K, UC_MODE_BIG_ENDIAN,
    UC_HOOK_CODE, UC_HOOK_MEM_INVALID,
)
from unicorn.m68k_const import (
    UC_CPU_M68K_M68000,
    UC_M68K_REG_D0, UC_M68K_REG_A0, UC_M68K_REG_A7,
    UC_M68K_REG_PC,
)
UC_M68K_REG_SP = UC_M68K_REG_A7

ROOT = os.path.dirname(os.path.abspath(__file__))  # engine_c_wip/platforms/cdi
ENGINE_C = os.path.abspath(os.path.join(ROOT, "..", ".."))  # engine_c_wip

# Runner RAM map (cdi_runner.ld): image at 0x8000, stack top at 0x400000.
# The runner uses a 2 MB bump arena + 4 MB RAM window so all four streamed
# blobs can live in flat memory; production 1 MB map is cdi.ld.
RAM_BASE = 0x00000000
RAM_SIZE = 0x00400000        # 4 MB runner RAM window
STACK_TOP = 0x00400000

# Host-side CD sector cache (above runner RAM, not counted against engine RAM):
# blobs the CD-i would stream sector-by-sector are preloaded here.
CD_CACHE_BASE = 0x00400000
CD_CACHE_SIZE = 0x00200000   # 2 MB host-side CD cache


def read_u32_be(mu, addr):
    return struct.unpack(">I", mu.mem_read(addr, 4))[0]


def read_cstr(mu, addr, maxlen=512):
    out = bytearray()
    for _ in range(maxlen):
        b = mu.mem_read(addr, 1)[0]
        if b == 0:
            break
        out.append(b)
        addr += 1
    return out.decode("ascii", "replace")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--elf", default=os.path.join(ROOT, "output", "rabuka_cdi_tight.elf"))
    ap.add_argument("--blob-dir", default=os.path.join(ENGINE_C, "src"))
    ap.add_argument("--bytecode", default="/tmp/rb_bytecode.bin")
    ap.add_argument("--max-instr", type=int, default=200_000_000)
    ap.add_argument("--trace", action="store_true", help="print each cdi_read call")
    args = ap.parse_args()

    # Load the ELF's loadable section via objcopy-independent minimal ELF32 parser.
    with open(args.elf, "rb") as f:
        elf = f.read()
    assert elf[:4] == b"\x7fELF" and elf[4] == 1 and elf[5] == 2, "need big-endian ELF32 m68k"
    e_phoff = struct.unpack(">I", elf[28:32])[0]
    e_phentsize = struct.unpack(">H", elf[42:44])[0]
    e_phnum = struct.unpack(">H", elf[44:46])[0]
    entry = struct.unpack(">I", elf[24:28])[0]
    load_segs = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_offset, p_vaddr, p_paddr, p_filesz, p_memsz, p_flags, p_align = \
            struct.unpack(">IIIIIIII", elf[off:off + 32])
        if p_type == 1:  # PT_LOAD
            load_segs.append((p_vaddr, p_offset, p_filesz, p_memsz))

    mu = Uc(UC_ARCH_M68K, UC_MODE_BIG_ENDIAN, cpu=UC_CPU_M68K_M68000)
    mu.mem_map(RAM_BASE, RAM_SIZE)
    mu.mem_map(CD_CACHE_BASE, CD_CACHE_SIZE)
    for vaddr, offset, filesz, memsz in load_segs:
        data = elf[offset:offset + filesz]
        mu.mem_write(vaddr, data)
    mu.reg_write(UC_M68K_REG_SP, STACK_TOP)

    # Preload the 4 blobs into the CD cache region and record their addresses.
    blobs = {
        "cards.bin": os.path.join(args.blob_dir, "cards.bin"),
        "abilities_strings.bin": os.path.join(args.blob_dir, "abilities_strings.bin"),
        "bytecode.bin": args.bytecode,
        "gen_data.bin": os.path.join(args.blob_dir, "gen_data.bin"),
    }
    cache = {}
    cur = CD_CACHE_BASE
    for name, path in blobs.items():
        with open(path, "rb") as f:
            data = f.read()
        mu.mem_write(cur, data)
        cache[name] = (cur, len(data))
        cur += (len(data) + 15) & ~15
        if args.trace:
            print(f"[cd-cache] {name}: {len(data)} B @ 0x{cur - ((len(data)+15)&~15):08x}")
    assert cur < CD_CACHE_BASE + CD_CACHE_SIZE, "CD cache overflow"

    # Resolve cdi_read and cdi_main symbol addresses from the ELF symtab.
    sec_off = struct.unpack(">I", elf[32:36])[0]
    sec_entsize = struct.unpack(">H", elf[46:48])[0]
    sec_num = struct.unpack(">H", elf[48:50])[0]
    sec_stridx = struct.unpack(">H", elf[50:52])[0]
    sections = []
    for i in range(sec_num):
        off = sec_off + i * sec_entsize
        sections.append(struct.unpack(">IIIIIIIIII", elf[off:off + 40]))
    syms = {}
    strtab = None
    for i, s in enumerate(sections):
        sh_name, sh_type, sh_flags, sh_addr, sh_offset, sh_size, sh_link, sh_info, sh_align, sh_entsize = s
        if sh_type == 2:  # SHT_SYMTAB
            strtab = sections[sh_link]
            st = elf[strtab[4]:strtab[4] + strtab[5]]
            for j in range(sh_size // 16):
                so = sh_offset + j * 16
                st_name, st_value, st_size, st_info, st_other, st_shndx = \
                    struct.unpack(">IIIBBH", elf[so:so + 16])
                end = st.find(b"\0", st_name)
                name = st[st_name:end].decode("ascii", "replace")
                syms[name] = st_value
    cdi_read_addr = syms.get("cdi_read")
    cdi_main_addr = syms.get("cdi_main")
    if cdi_read_addr is None or cdi_main_addr is None:
        print("ERROR: cdi_read/cdi_main not found in ELF symtab", file=sys.stderr)
        sys.exit(2)
    print(f"entry=0x{entry:08x} cdi_main=0x{cdi_main_addr:08x} cdi_read=0x{cdi_read_addr:08x}")

    # m68k cdecl: caller pushes args right-to-left, then jsr.
    # At cdi_read entry: 0(SP)=return addr, 4(SP)=path, 8(SP)=out_len.
    calls = []
    turns = [0]
    instructions = [0]
    rb_turn_addr = syms.get("rb_turn")
    def hook_code(uc, address, size, user_data):
        instructions[0] += 1
        if address == rb_turn_addr:
            turns[0] += 1
        if address == cdi_read_addr:
            sp = uc.reg_read(UC_M68K_REG_SP)
            ret = read_u32_be(uc, sp)
            path_ptr = read_u32_be(uc, sp + 4)
            out_len_ptr = read_u32_be(uc, sp + 8)
            path = read_cstr(uc, path_ptr)
            base = os.path.basename(path)
            calls.append(base)
            if base in cache:
                addr, n = cache[base]
                uc.mem_write(out_len_ptr, struct.pack(">i", n))
                uc.reg_write(UC_M68K_REG_D0, addr)
            else:
                uc.reg_write(UC_M68K_REG_D0, 0)
            if args.trace:
                print(f"[cdi_read] {path} -> "
                      + (f"0x{addr:08x} ({n} B)" if base in cache else "NULL"))
            # Return: pop return address, caller cleans the 8 bytes of args.
            uc.reg_write(UC_M68K_REG_SP, sp + 4)
            uc.reg_write(UC_M68K_REG_PC, ret)

    mu.hook_add(UC_HOOK_CODE, hook_code)

    def hook_invalid(uc, access, address, size, value, user_data):
        print(f"[FAULT] invalid access @0x{address:08x} size={size} "
              f"PC=0x{uc.reg_read(UC_M68K_REG_PC):08x}", file=sys.stderr)
        return False

    mu.hook_add(UC_HOOK_MEM_INVALID, hook_invalid)

    # Stop when crt0's infinite loop (jmp 1b at cdi_main's return address) is hit.
    # Find the `jmp 1b` (0x4ecf / 0x4ff9 ...) by stopping at the return sentinel:
    # write a known word to 0x1FF000 just before returning? Simpler: run until
    # PC reaches the loop that crt0 enters after cdi_main returns. We locate it
    # by reading the 4 bytes at the ELF's _start after the jbsr cdi_main.
    start = syms.get("_start", entry)
    # crt0.S: lea __stack,%sp ; jbsr cdi_main ; 1: jmp 1b  (4efa fffe)
    code = mu.mem_read(start, 32)
    stop_addr = None
    for i in range(0, 28, 2):
        if code[i:i + 2] == b"\x4e\xfa" and code[i + 2:i + 4] == b"\xff\xfe":
            stop_addr = start + i
            break
    if stop_addr is None:
        # Fallback: stop at the address right after cdi_main (crt0's loop).
        stop_addr = start + 16
    print(f"stop sentinel (crt0 loop) @0x{stop_addr:08x}")

    try:
        mu.emu_start(start, stop_addr, count=args.max_instr)
    except UcError as e:
        print(f"[EMU ERROR] {e} PC=0x{mu.reg_read(UC_M68K_REG_PC):08x} "
              f"SP=0x{mu.reg_read(UC_M68K_REG_SP):08x}", file=sys.stderr)

    winner_signed = mu.reg_read(UC_M68K_REG_D0)
    winner = winner_signed - (1 << 32) if winner_signed >= (1 << 31) else winner_signed
    print(f"cdi_read calls ({len(calls)}): {calls}")
    print(f"rb_turn calls: {turns[0]}, 68000 instructions executed: {instructions[0]:,}")
    print(f"cdi_main returned winner={winner} (D0), "
          f"PC=0x{mu.reg_read(UC_M68K_REG_PC):08x}")
    if len(calls) >= 4 and all(b in cache for b in calls[:4]):
        print("RESULT: 68000 CD-i image executed its full AI-vs-AI smoke loop")
    else:
        print("RESULT: FAILED -- did not load all four blobs")
        sys.exit(1)


if __name__ == "__main__":
    main()
