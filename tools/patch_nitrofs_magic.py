#!/usr/bin/env python3
"""Write the "NitroFS!" marker after the FAT table in a packed .nds.

libnds' nitrofs_device.c verifies this 8-byte string at
fatOffset+fatSize when falling back to cartridge-command reads
(the path taken on melonDS, where argv[0] is unavailable). The
devkitPro ndstool we pack with does not write it (BlocksDS' fork
does); the bytes after the FAT are alignment padding before the
first file's data, so stamping the marker there is safe and does
not touch the header (CRC at 0x15E covers only 0x000-0x15D).

Usage: py -3 tools/patch_nitrofs_magic.py platforms/ds/output/rabuka_ds.nds
Idempotent: an existing marker is left as-is.
"""

import struct
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    path = Path(sys.argv[1])
    data = bytearray(path.read_bytes())

    def rd32(off):
        return struct.unpack_from("<I", data, off)[0]

    fat_off, fat_size = rd32(0x48), rd32(0x4C)
    if fat_off == 0 or fat_size == 0:
        print(f"{path}: no FAT (not a NitroFS ROM?) — skipping")
        return 0
    magic_at = fat_off + fat_size
    if bytes(data[magic_at:magic_at + 8]) == b"NitroFS!":
        print(f"{path}: marker already present")
        return 0
    # First file data offset bounds the free padding after the FAT.
    first_off = min(
        rd32(fat_off + fid * 8) for fid in range(fat_size // 8)
    )
    if magic_at + 8 > first_off:
        print(f"FAIL: no room for marker (fat end {magic_at:#x}, first file {first_off:#x})")
        return 1
    data[magic_at:magic_at + 8] = b"NitroFS!"
    path.write_bytes(bytes(data))
    print(f"{path}: wrote NitroFS! marker at {magic_at:#x}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
