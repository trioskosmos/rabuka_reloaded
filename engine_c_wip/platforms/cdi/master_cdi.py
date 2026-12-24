#!/usr/bin/env python3
"""Master a bootable Green Book / CD-RTOS CD-i disc image (Mode 2 Form 1).

Byte layout is mirrored from a real, verified bootable CD-i disc
(CD-i'nterlink, ICDIA) so CD-RTOS's own CDFM/boot code accepts it:

  * 2352-byte sectors: 12 sync + 4 MSF/mode + 8 subheader (4 bytes repeated
    twice) + 2048 data + 288 EDC/ECC.
  * MSF = bcd(lbn + 150)  (CD-i LBN 0 == MSF 00:02:00).
  * submode bit 0x20 = FORM (1 => Form 2 / 2324 bytes, 0 => Form 1 / 2048);
    Form 1 data sectors therefore do NOT set 0x20.  Submode bits:
      0x80 EOF, 0x40 RT, 0x20 FORM, 0x10 TRIGGER, 0x08 DATA, 0x04 AUDIO,
      0x02 VIDEO, 0x01 EOR.
  * LBN 16: Primary Volume Descriptor
      +0   01 'CD-I ' 01 00   (NOT ISO 'CD001')
      +8   system id   'CD-RTOS' (32)
      +40  volume id   (32)
      +84  volume space size (BE32; +80 is the LE slot = 0 on real disc)
      +130 logical block size (BE16 = 2048)
      +136 path table size (BE32 = 10 bytes)
      +144 path table LBN LE slot (0)
      +148 path table LBN (BE32)
      +190 game/volume name (128)
      +574 main module name (128)  <- boot .APP
      +702/+739/+776 copyright/abstract/bibliographic (37 each)
      +881 file structure version 1
  * LBN 17: Volume Descriptor Terminator: ff 'CD-I ' 01 00 ...
  * Path table: 1 entry, namelen=1, name=0, root LBN (BE32), parent=1.
  * Root directory: '.' and '..' (both name byte 0x00 on real CD-i, fnum=0,
    flags=0, attr 0x8111) + file records (fnum=1, flags=0):
      BE extent LBN (+6), BE size (+14, exact unpadded record byte count for
      the dir itself), date, flags/unit/gap,
      vol seq 0, name (+pad if nlen even), owner 4B, OS-9 protection 2B
      (0x0555 for .APP, 0x0111 for data), 2B reserved, fileNumber(1),
      reserved(1).  Directory sectors: fnum=0 chan=0 submode 0x08 (last 0x89);
      file sectors: fnum=1 chan=1 submode 0x08 (last 0x88).
  * CUE uses TRACK 01 MODE2/2352 — MAME's CUE parser rejects a disc with no
    TRACK 01 ("ERROR: track 1 is missing INDEX 01 marker") and boots empty.

Emits <out>.bin + <out>.cue (TRACK 01 MODE2/2352) accepted by MAME cdimono1 /
Same CDi (libretro) and CeDImu.
"""

import argparse
import os
import struct

SECTOR = 2352
DATA = 2048
SYNC = b"\x00\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\x00"

# Green Book submode bits
SM_EOF = 0x80
SM_RT = 0x40
SM_FORM = 0x20  # 1 = Form 2 (2324 B), 0 = Form 1 (2048 B)
SM_TRIGGER = 0x10
SM_DATA = 0x08
SM_AUDIO = 0x04
SM_VIDEO = 0x02
SM_EOR = 0x01


def bcd(n):
    return ((n // 10) << 4) | (n % 10)


def msf(lbn):
    """LBN -> minute/second/frame BCD (75 sectors/sec, 2-sec offset)."""
    s = lbn + 150
    frame = s % 75
    s //= 75
    sec = s % 60
    minute = s // 60
    return bytes((bcd(minute), bcd(sec), bcd(frame)))


def sector(lbn, file_number, channel, submode, data, coding=0):
    assert len(data) <= DATA
    buf = bytearray(SECTOR)
    buf[0:12] = SYNC
    buf[12:15] = msf(lbn)
    buf[15] = 2  # Mode 2
    # Green Book 8-byte subheader = 4-byte subheader repeated twice.
    sub = bytes((file_number & 0xFF, channel & 0xFF, submode, coding))
    buf[16:20] = sub
    buf[20:24] = sub
    buf[24:24 + len(data)] = data
    return bytes(buf)


def pad_str(s, width, pad=b" "):
    b = s.encode("ascii") if isinstance(s, str) else s
    assert len(b) <= width, (b, width)
    return b + pad * (width - len(b))


def dir_record(lbn, size, name, protection, file_number=1, is_dir=False):
    """Build one CD-i directory record matching the real Green Book layout.

    Offsets (relative to record start):
      0      record length
      1      extended attribute record length
      2..5   extent LBN (LE, 0)
      6..9   extent LBN (BE)
      10..13 data size (LE, 0)
      14..17 data size (BE)
      18..24 recording date/time
      25     file flags (0 on real CD-i, even for dirs; dir bit is in 0x8111 prot),
             26 unit size, 27 interleave gap
      28..31 volume sequence number (0)
      32     file identifier length
      33..   file identifier (+1 pad byte if nlen is even, i.e. next field even)
      +4     owner ID
      +2     OS-9 protection / attributes (0x0555 app, 0x0111 data, 0x8111 dir)
      +2     reserved
      +1     file number (subheader; 0 for '.'/'..', 1 for files on real disc)
      +1     reserved
    """
    ident = name.encode("ascii") if isinstance(name, str) else name
    nlen = len(ident)
    id_bytes = ident + (b"\x00" if nlen % 2 == 0 else b"")
    rec = bytearray()
    rec += b"\x00"                        # 0: length placeholder
    rec += b"\x00"                        # 1: xattr len
    rec += struct.pack("<I", 0)           # 2..5: LBN LE (0)
    rec += struct.pack(">I", lbn)         # 6..9: LBN BE
    rec += struct.pack("<I", 0)           # 10..13: size LE (0)
    rec += struct.pack(">I", size)        # 14..17: size BE
    rec += bytes((0x5E, 0x0C, 0x01, 0x01, 0x2E, 0x00, 0x00))  # 18..24: date
    rec += bytes((0, 0, 0))                                   # 25..27: flags/unit/gap
    rec += struct.pack(">I", 0)           # 28..31: volume sequence = 0
    rec += bytes((nlen,)) + id_bytes      # 32..: name + pad
    rec += b"\x00\x00\x00\x00"            # owner ID
    rec += struct.pack(">H", protection)  # attributes / protection
    rec += b"\x00\x00"                    # reserved
    rec += bytes((file_number & 0xFF, 0x00))
    rec[0] = len(rec)
    return bytes(rec)


def build_disc(files, volume="RABUKA", app_file=None, out_bin="rabuka.bin", out_cue="rabuka.cue"):
    """files: list of (name, data_bytes). app_file names the boot module."""
    if app_file is None:
        app_file = files[0][0]

    # LBN allocation: mirror real disc (16 PVD, 17 VDT, 18 path table,
    # 20 root directory, files from 22).
    LBN_PVD = 16
    LBN_TERM = 17
    LBN_PATH = 18
    LBN_ROOT = 20
    LBN_FILES = 22

    placed = []
    lbn = LBN_FILES
    for idx, (name, data) in enumerate(files, start=1):
        nsec = max(1, (len(data) + DATA - 1) // DATA)
        placed.append({"name": name, "data": data, "lbn": lbn, "nsec": nsec,
                       "fnum": idx})
        lbn += nsec
    total_lbn = lbn

    # ---- Primary Volume Descriptor (LBN 16) ----
    pvd = bytearray(DATA)
    pvd[0:8] = b"\x01CD-I \x01\x00"
    pvd[8:40] = pad_str("CD-RTOS", 32)
    pvd[40:72] = pad_str(volume, 32)
    struct.pack_into(">I", pvd, 84, total_lbn)          # volume space size BE32 (+80 LE = 0)
    struct.pack_into(">H", pvd, 122, 1)                 # volume set size BE16
    struct.pack_into(">H", pvd, 126, 1)                 # volume seq size BE16
    struct.pack_into(">H", pvd, 130, DATA)              # logical block size BE16 = 2048
    struct.pack_into(">I", pvd, 136, 10)                # path table size (10-byte entry)
    struct.pack_into(">I", pvd, 140, 0)
    struct.pack_into(">I", pvd, 144, 0)                 # path table LE slot = 0 on real disc
    struct.pack_into(">I", pvd, 148, LBN_PATH)          # address of path table (BE32)
    pvd[190:318] = pad_str(volume, 128)                 # game / volume name
    pvd[318:446] = pad_str("RABUKA", 128)               # publisher
    pvd[446:574] = pad_str("RABUKA", 128)               # preparer
    pvd[574:702] = pad_str(app_file, 128)               # main module (.APP)
    pvd[702:739] = pad_str("copyright.txt", 37, b"\x00")
    pvd[739:776] = pad_str("abstract.txt", 37, b"\x00")
    pvd[776:813] = pad_str("bibliographic.txt", 37, b"\x00")
    pvd[813:830] = pad_str("1994120205382600", 17, b"\x00")
    pvd[830:847] = pad_str("0000000000000000", 17, b"\x00")
    pvd[847:864] = pad_str("0000000000000000", 17, b"\x00")
    pvd[864:881] = pad_str("0000000000000000", 17, b"\x00")
    pvd[881] = 1                                        # file structure version

    # ---- Volume Descriptor Terminator (LBN 17) ----
    term = bytearray(DATA)
    term[0:8] = b"\xffCD-I \x01\x00"

    # ---- Path table (LBN 18) ----
    # namelen=1, xattr=0, LBN(BE32)=root, parent(BE16)=1, name=0, pad=0
    pt = struct.pack(">BBIHBB", 1, 0, LBN_ROOT, 1, 0, 0)
    assert len(pt) == 10
    pt = pt.ljust(DATA, b"\x00")

    # ---- Root directory (LBN 20..) ----
    rootdata = bytearray()
    rootdata += dir_record(LBN_ROOT, 0, b"\x00", 0x8111, file_number=0, is_dir=True)
    rootdata += dir_record(LBN_ROOT, 0, b"\x00", 0x8111, file_number=0, is_dir=True)
    for f in placed:
        # OS-9 protection: executable .APP 0x0555, data blobs 0x0111.
        prot = 0x0555 if f["name"].upper().endswith(".APP") or f["name"] == app_file else 0x0111
        rootdata += dir_record(f["lbn"], len(f["data"]), f["name"], prot,
                               file_number=1)
    root_size = len(rootdata)  # exact unpadded byte count (real disc: 4924)
    root_nsec = max(1, (root_size + DATA - 1) // DATA)
    # Backpatch '.'/'..' size to root_size, mirroring real disc.
    rootdata[14:18] = struct.pack(">I", root_size)
    rootdata[44 + 14:44 + 18] = struct.pack(">I", root_size)
    rootdata = bytes(rootdata).ljust(root_nsec * DATA, b"\x00")

    # Advance file LBNs past any extra root directory sectors.
    extra_root = LBN_ROOT + root_nsec
    if extra_root > LBN_ROOT + 2:
        raise SystemExit("root dir too large for reserved LBN window (increase LBN_FILES)")
    total_lbn = max(total_lbn, LBN_ROOT + root_nsec + 1)

    # ---- Assemble sectors ----
    img = bytearray(total_lbn * SECTOR)

    def put(lbn_idx, sec_bytes):
        img[lbn_idx * SECTOR:(lbn_idx + 1) * SECTOR] = sec_bytes

    # Empty/filler sectors carry submode 0x20 and their OWN MSF header.
    for lbn_idx in range(0, LBN_PVD):
        put(lbn_idx, sector(lbn_idx, 0, 0, SM_FORM, bytes(DATA)))
    put(LBN_PVD, sector(LBN_PVD, 0, 0, SM_DATA | SM_EOR, pvd))
    put(LBN_TERM, sector(LBN_TERM, 0, 0, SM_EOF | SM_DATA | SM_EOR, term))
    for lbn_idx in range(LBN_TERM + 1, LBN_PATH):
        put(lbn_idx, sector(lbn_idx, 0, 0, SM_FORM, bytes(DATA)))
    put(LBN_PATH, sector(LBN_PATH, 0, 0, SM_EOF | SM_DATA | SM_EOR, pt))
    for lbn_idx in range(LBN_PATH + 1, LBN_ROOT):
        put(lbn_idx, sector(lbn_idx, 0, 0, SM_FORM, bytes(DATA)))
    for k in range(root_nsec):
        last = (k == root_nsec - 1)
        sub = SM_DATA | (SM_EOF | SM_EOR if last else 0)
        chunk = rootdata[k * DATA:(k + 1) * DATA]
        put(LBN_ROOT + k, sector(LBN_ROOT + k, 0, 0, sub, chunk))
    for lbn_idx in range(LBN_ROOT + root_nsec, LBN_FILES):
        put(lbn_idx, sector(lbn_idx, 0, 0, SM_FORM, bytes(DATA)))

    for f in placed:
        data = f["data"]
        for k in range(f["nsec"]):
            chunk = data[k * DATA:(k + 1) * DATA].ljust(DATA, b"\x00")
            sub = SM_DATA | (SM_EOF if k == f["nsec"] - 1 else 0)
            # Real CD-i: fnum=1, chan=1 in every file sector's subheader, and
            # fileNumber=1 in every file's directory record (matches CDFM).
            put(f["lbn"] + k, sector(f["lbn"] + k, 1, 1, sub, chunk))

    with open(out_bin, "wb") as fp:
        fp.write(img)
    cue_name = os.path.basename(out_bin)
    with open(out_cue, "w", encoding="ascii") as fp:
        fp.write('FILE "%s" BINARY\n' % cue_name)
        fp.write("  TRACK 01 MODE2/2352\n")
        fp.write("    INDEX 01 00:00:00\n")

    print("Mastered %s (%d sectors, %d bytes)" % (out_bin, total_lbn, len(img)))
    print("  PVD@%d VDT@%d PATH@%d ROOT@%d app=%r" %
          (LBN_PVD, LBN_TERM, LBN_PATH, LBN_ROOT, app_file))
    for f in placed:
        print("  %-28s fnum=%d lbn=%d size=%d sectors=%d" %
              (f["name"], f["fnum"], f["lbn"], len(f["data"]), f["nsec"]))
    return placed


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="rabuka")
    ap.add_argument("--volume", default="RABUKA")
    ap.add_argument("--app", default=None, help="boot .APP filename (default: first file)")
    ap.add_argument("files", nargs="+", help="NAME=PATH pairs")
    args = ap.parse_args()
    files = []
    for spec in args.files:
        name, path = spec.split("=", 1)
        with open(path, "rb") as fp:
            files.append((name, fp.read()))
    build_disc(files, volume=args.volume, app_file=args.app,
               out_bin=args.out + ".bin", out_cue=args.out + ".cue")


if __name__ == "__main__":
    main()
