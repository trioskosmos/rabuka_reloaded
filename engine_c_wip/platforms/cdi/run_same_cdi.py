#!/usr/bin/env python3
"""Minimal libretro host for same_cdi_libretro.dll (scriptable CD-i boot test).

Loads the Same CDi core via ctypes, feeds it a disc image, runs N frames, writes
PNG snapshots of the video output, and can search system RAM for a marker.
Used to verify our mastered Green Book disc + OS-9 .APP actually boots and runs.
"""

import argparse
import ctypes as C
import os
import sys

# libretro constants
RETRO_API_VERSION = 1
RETRO_PIXEL_FORMAT_XRGB8888 = 2
RETRO_MEMORY_SYSTEM_RAM = 2
RETRO_ENVIRONMENT_GET_OVERSCAN = 2
RETRO_ENVIRONMENT_GET_CAN_DUPE = 3
RETRO_ENVIRONMENT_SET_MESSAGE = 6
RETRO_ENVIRONMENT_SHUTDOWN = 7
RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY = 9
RETRO_ENVIRONMENT_SET_PIXEL_FORMAT = 10
RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS = 11
RETRO_ENVIRONMENT_GET_VARIABLE = 15
RETRO_ENVIRONMENT_SET_VARIABLES = 16
RETRO_ENVIRONMENT_GET_LOG_INTERFACE = 27
RETRO_ENVIRONMENT_GET_CORE_ASSETS_DIRECTORY = 30
RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY = 31
RETRO_ENVIRONMENT_SET_CONTROLLER_INFO = 35
RETRO_ENVIRONMENT_GET_USERNAME = 38

RETRO_DEVICE_JOYPAD = 1
RETRO_DEVICE_ID_JOYPAD_B = 1
RETRO_DEVICE_ID_JOYPAD_Y = 2
RETRO_DEVICE_ID_JOYPAD_SELECT = 4
RETRO_DEVICE_ID_JOYPAD_START = 5
RETRO_DEVICE_ID_JOYPAD_UP = 6
RETRO_DEVICE_ID_JOYPAD_DOWN = 7
RETRO_DEVICE_ID_JOYPAD_LEFT = 8
RETRO_DEVICE_ID_JOYPAD_RIGHT = 9
RETRO_DEVICE_ID_JOYPAD_A = 0
RETRO_DEVICE_ID_JOYPAD_X = 3


class retro_game_info(C.Structure):
    _fields_ = [("path", C.c_char_p), ("data", C.c_void_p),
                ("size", C.c_size_t), ("meta", C.c_char_p)]


class retro_log_callback(C.Structure):
    _fields_ = [("log", C.CFUNCTYPE(None, C.c_uint, C.c_char_p))]


class retro_system_info(C.Structure):
    _fields_ = [("library_name", C.c_char_p), ("library_version", C.c_char_p),
                ("valid_extensions", C.c_char_p), ("need_fullpath", C.c_bool),
                ("block_extract", C.c_bool)]


class retro_system_av_info(C.Structure):
    _fields_ = [
        ("geometry", C.c_int * 7),  # max_width,.. base_width/height via ints below
    ]


# Use explicit geometry/timing structs to avoid padding ambiguity
class retro_game_geometry(C.Structure):
    _fields_ = [("base_width", C.c_uint), ("base_height", C.c_uint),
                ("max_width", C.c_uint), ("max_height", C.c_uint),
                ("aspect_ratio", C.c_float)]


class retro_timing(C.Structure):
    _fields_ = [("fps", C.c_double), ("sample_rate", C.c_double)]


class retro_system_av_info2(C.Structure):
    _fields_ = [("geometry", retro_game_geometry), ("timing", retro_timing)]


def save_png_rgb(path, data, width, height, stride):
    """Write an RGB888 buffer (stride bytes per row) as PNG without PIL."""
    import struct, zlib
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        row = data[y * stride:y * stride + width * 4]
        # XRGB8888 -> RGB
        rgb = bytearray(width * 3)
        for x in range(width):
            rgb[3 * x] = row[4 * x + 2]
            rgb[3 * x + 1] = row[4 * x + 1]
            rgb[3 * x + 2] = row[4 * x]
        raw += rgb
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 6))
    png += chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--core", default="C:/Emulators/CDi/RetroArch-Win64/cores/same_cdi_libretro.dll")
    ap.add_argument("--system", default="C:/Emulators/CDi/RetroArch-Win64/system")
    ap.add_argument("--disc", required=True)
    ap.add_argument("--frames", type=int, default=600)
    ap.add_argument("--snap", default="C:/Users/trios/AppData/Local/Temp/cdi_snap.png")
    ap.add_argument("--snap-frame", type=int, default=-1)
    ap.add_argument("--marker", default=None, help="hex byte sequence to search in system RAM")
    ap.add_argument("--button", type=int, default=-1, help="retro joypad button id to hold")
    ap.add_argument("--button-frame", type=int, default=300)
    args = ap.parse_args()

    core = C.CDLL(args.core)
    # declare prototypes
    core.retro_api_version.restype = C.c_uint
    core.retro_get_system_info.argtypes = [C.POINTER(retro_system_info)]
    core.retro_get_system_av_info.argtypes = [C.POINTER(retro_system_av_info2)]
    core.retro_set_environment.argtypes = [C.c_void_p]
    core.retro_set_video_refresh.argtypes = [C.c_void_p]
    core.retro_set_audio_sample.argtypes = [C.c_void_p]
    core.retro_set_audio_sample_batch.argtypes = [C.c_void_p]
    core.retro_set_input_poll.argtypes = [C.c_void_p]
    core.retro_set_input_state.argtypes = [C.c_void_p]
    core.retro_init.restype = None
    core.retro_load_game.argtypes = [C.POINTER(retro_game_info)]
    core.retro_load_game.restype = C.c_bool
    core.retro_run.restype = None
    core.retro_get_memory_data.argtypes = [C.c_uint]
    core.retro_get_memory_data.restype = C.c_void_p
    core.retro_get_memory_size.argtypes = [C.c_uint]
    core.retro_get_memory_size.restype = C.c_size_t

    logcb_t = C.CFUNCTYPE(None, C.c_uint, C.c_char_p)
    def logfn(level, msg):
        s = msg.decode("utf-8", "replace").rstrip()
        if level <= 1 or "error" in s.lower() or "bios" in s.lower():
            print("[core lvl%d] %s" % (level, s))
    c_logcb = logcb_t(logfn)
    log_cb = retro_log_callback(c_logcb)
    sysdir = args.system.encode("utf-8")

    def environ_cb(cmd, data):
        print("  env cmd=%d data=%s" % (cmd, hex(data) if data else "NULL"))
        if cmd == RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY:
            C.cast(data, C.POINTER(C.c_char_p)).contents.value = sysdir
            return True
        if cmd == RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY or cmd == RETRO_ENVIRONMENT_GET_CORE_ASSETS_DIRECTORY:
            C.cast(data, C.POINTER(C.c_char_p)).contents.value = sysdir
            return True
        if cmd == RETRO_ENVIRONMENT_GET_LOG_INTERFACE:
            return False
        if cmd == RETRO_ENVIRONMENT_SET_PIXEL_FORMAT:
            return True
        if cmd == RETRO_ENVIRONMENT_GET_OVERSCAN:
            C.cast(data, C.POINTER(C.c_bool)).contents.value = False
            return True
        if cmd == RETRO_ENVIRONMENT_GET_CAN_DUPE:
            C.cast(data, C.POINTER(C.c_bool)).contents.value = True
            return True
        if cmd == RETRO_ENVIRONMENT_SET_MESSAGE:
            return True
        return False
    c_environ = C.CFUNCTYPE(C.c_int, C.c_uint, C.c_void_p)(environ_cb)

    state = {"frames": 0, "last": None, "w": 0, "h": 0, "stride": 0}
    def video_refresh(data, w, h, pitch):
        state["frames"] += 1
        state["w"], state["h"], state["stride"] = w, h, pitch
        snap_at = args.snap_frame if args.snap_frame >= 0 else args.frames
        if data and state["frames"] == snap_at:
            buf = C.string_at(data, pitch * h)
            save_png_rgb(args.snap, buf, w, h, pitch)
            print("saved snapshot %s (%dx%d pitch=%d) at frame %d" % (args.snap, w, h, pitch, state["frames"]))
    c_video = C.CFUNCTYPE(None, C.c_void_p, C.c_uint, C.c_uint, C.c_size_t)(video_refresh)
    c_audio = C.CFUNCTYPE(None, C.c_int16, C.c_int16)(lambda a, b: None)
    c_audio_batch = C.CFUNCTYPE(C.c_size_t, C.POINTER(C.c_int16), C.c_size_t)(lambda d, n: n)
    c_poll = C.CFUNCTYPE(None)(lambda: None)

    def input_state(port, device, index, id_):
        if port == 0 and device == RETRO_DEVICE_JOYPAD and index == 0 and id_ == args.button:
            if state["frames"] >= args.button_frame:
                return 1
        return 0
    c_input = C.CFUNCTYPE(C.c_int16, C.c_uint, C.c_uint, C.c_uint, C.c_uint)(input_state)

    core.retro_set_environment(c_environ)
    core.retro_set_video_refresh(c_video)
    core.retro_set_audio_sample(c_audio)
    core.retro_set_audio_sample_batch(c_audio_batch)
    core.retro_set_input_poll(c_poll)
    core.retro_set_input_state(c_input)

    si = retro_system_info()
    core.retro_get_system_info(C.byref(si))
    print("core: %s %s ext=%s fullpath=%s" % (si.library_name, si.library_version,
          si.valid_extensions, si.need_fullpath))
    core.retro_init()
    gi = retro_game_info()
    gi.path = os.path.abspath(args.disc).encode("utf-8")
    gi.size = 0
    ok = core.retro_load_game(C.byref(gi))
    print("retro_load_game(%s) = %s" % (gi.path.decode(), ok))
    if not ok:
        return 1
    av = retro_system_av_info2()
    core.retro_get_system_av_info(C.byref(av))
    print("geometry %dx%d fps=%g" % (av.geometry.base_width, av.geometry.base_height, av.timing.fps))

    for i in range(args.frames):
        core.retro_run()
    print("ran %d frames; video refreshes=%d last=%dx%d" %
          (args.frames, state["frames"], state["w"], state["h"]))

    if args.marker:
        pat = bytes.fromhex(args.marker)
        sz = core.retro_get_memory_size(RETRO_MEMORY_SYSTEM_RAM)
        ptr = core.retro_get_memory_data(RETRO_MEMORY_SYSTEM_RAM)
        print("system RAM: size=%d ptr=%s" % (sz, hex(ptr) if ptr else "NULL"))
        if ptr and sz:
            mem = C.string_at(ptr, sz)
            idx = mem.find(pat)
            print("marker %s: %s" % (args.marker, ("FOUND @0x%x" % idx) if idx >= 0 else "not found"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
