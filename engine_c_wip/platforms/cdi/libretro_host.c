/* Minimal native libretro host for same_cdi_libretro.dll.
 * Boots a disc, runs N frames, writes a PPM snapshot of the video output,
 * and can search system RAM for a hex marker. Built with devkitPro MSYS2 gcc.
 */
#include <stdio.h>
#include <stdarg.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <windows.h>

typedef unsigned int uint;
typedef int16_t retro_sample;

typedef struct {
    const char *library_name, *library_version, *valid_extensions;
    int need_fullpath, block_extract;
} retro_system_info;

typedef struct {
    uint base_width, base_height, max_width, max_height;
    float aspect_ratio;
} retro_game_geometry;

typedef struct {
    double fps, sample_rate;
} retro_timing;

typedef struct {
    retro_game_geometry geometry;
    retro_timing timing;
} retro_system_av_info;

typedef struct {
    const char *path;
    const void *data;
    size_t size;
    const char *meta;
} retro_game_info;

typedef struct { void (*log)(uint, const char *, ...); } retro_log_callback;
typedef struct { const char *key; const char *value; } retro_variable;
typedef struct { uint port, device, index, id; const char *description; } retro_input_descriptor;

enum {
    RETRO_ENVIRONMENT_GET_OVERSCAN = 2,
    RETRO_ENVIRONMENT_GET_CAN_DUPE = 3,
    RETRO_ENVIRONMENT_SET_MESSAGE = 6,
    RETRO_ENVIRONMENT_SHUTDOWN = 7,
    RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY = 9,
    RETRO_ENVIRONMENT_SET_PIXEL_FORMAT = 10,
    RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS = 11,
    RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE = 13,
    RETRO_ENVIRONMENT_GET_VARIABLE = 15,
    RETRO_ENVIRONMENT_SET_VARIABLES = 16,
    RETRO_ENVIRONMENT_GET_LOG_INTERFACE = 27,
    RETRO_ENVIRONMENT_GET_CORE_ASSETS_DIRECTORY = 30,
    RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY = 31,
    RETRO_ENVIRONMENT_SET_CONTROLLER_INFO = 35,
    RETRO_ENVIRONMENT_GET_DISK_CONTROL_INTERFACE_VERSION = 57,
    RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION = 52,
};

static HMODULE g_core_mod;
static LONG CALLBACK vectored_handler(PEXCEPTION_POINTERS ep) {
    void *addr = ep->ExceptionRecord->ExceptionAddress;
    fprintf(stderr, "EXCEPTION 0x%08x at %p (core base %p, delta %p)\n",
            (uint)ep->ExceptionRecord->ExceptionCode, addr, (void*)g_core_mod,
            (void*)((char*)addr - (char*)g_core_mod));
    fflush(stderr);
    return EXCEPTION_CONTINUE_SEARCH;
}

static const char *g_system_dir;
static const char *g_snap_path;
static int g_snap_frame = -1;
static int g_frames = 300;
static const char *g_marker = NULL;
static int g_button = -1, g_button_frame = 300;
static int g_frame = 0;

static void log_fn(uint level, const char *fmt, ...) {
    va_list ap;
    fprintf(stderr, "[core lvl%u] ", level);
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fflush(stderr);
}
static retro_log_callback g_log = { log_fn };

static int environ_cb(uint cmd, void *data) {
    switch (cmd) {
    case RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY:
    case RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY:
    case RETRO_ENVIRONMENT_GET_CORE_ASSETS_DIRECTORY:
        *(const char **)data = g_system_dir; return 1;
    case RETRO_ENVIRONMENT_GET_LOG_INTERFACE:
        *(retro_log_callback *)data = g_log; return 1;
    case RETRO_ENVIRONMENT_SET_PIXEL_FORMAT: return 1;
    case RETRO_ENVIRONMENT_GET_OVERSCAN: *(int *)data = 0; return 1;
    case RETRO_ENVIRONMENT_GET_CAN_DUPE: *(int *)data = 1; return 1;
    case RETRO_ENVIRONMENT_SET_MESSAGE: return 1;
    case RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION: *(uint *)data = 2; return 1;
    case RETRO_ENVIRONMENT_GET_DISK_CONTROL_INTERFACE_VERSION: *(uint *)data = 1; return 0;
    case RETRO_ENVIRONMENT_GET_VARIABLE: ((retro_variable *)data)->value = NULL; return 0;
    case RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS: {
        const retro_input_descriptor *d = (const retro_input_descriptor *)data;
        for (; d->description; d++)
            fprintf(stderr, "INPUT_DESC port=%u dev=%u idx=%u id=%u desc=%s\n",
                    d->port, d->device, d->index, d->id, d->description);
        return 1;
    }
    default: return 0;
    }
}

static void video_refresh(const void *data, uint w, uint h, size_t pitch) {
    g_frame++;
    if (data && g_snap_path && g_frame == (g_snap_frame >= 0 ? g_snap_frame : g_frames)) {
        /* Write binary PPM (RGB888 from XRGB8888) */
        FILE *f = fopen(g_snap_path, "wb");
        if (f) {
            fprintf(f, "P6\n%u %u\n255\n", w, h);
            const uint8_t *p = (const uint8_t *)data;
            for (uint y = 0; y < h; y++) {
                for (uint x = 0; x < w; x++) {
                    const uint8_t *px = p + y * pitch + x * 4;
                    uint8_t rgb[3] = { px[2], px[1], px[0] };
                    fwrite(rgb, 1, 3, f);
                }
            }
            fclose(f);
            fprintf(stderr, "snapshot %s %ux%u pitch=%u frame=%d\n", g_snap_path, w, h, (uint)pitch, g_frame);
        }
    }
}
static void audio_sample(int16_t l, int16_t r) { (void)l; (void)r; }
static size_t audio_batch(const int16_t *d, size_t n) { (void)d; return n; }
static void input_poll(void) {}
static int16_t input_state(uint port, uint device, uint index, uint id) {
    int active = (g_frame >= g_button_frame && g_frame < g_button_frame + 3);
    if (!active) return 0;
    if (port == 0 && device == 1 && index == 0 && id == (uint)g_button)
        return 1;
    /* RETRO_DEVICE_MOUSE left/right button */
    if (port == 0 && device == 2 && index == 0 && (id == 0 || id == 1))
        return 1;
    return 0;
}

typedef uint (*f_uint)(void);
typedef void (*f_void)(void);
typedef void (*f_env)(void *);
typedef void (*f_info)(retro_system_info *);
typedef void (*f_avinfo)(retro_system_av_info *);
typedef int (*f_load)(const retro_game_info *);
typedef void *(*f_memdata)(uint);
typedef size_t (*f_memsize)(uint);
#define LOAD(fn) fn = (void *)GetProcAddress(mod, #fn); if (!fn) { fprintf(stderr, "missing %s\n", #fn); return 1; }

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s <core.dll> <disc> [frames] [snap.ppm] [snapframe] [marker_hex] [button] [btnframe]\n", argv[0]);
        return 1;
    }
    const char *core_path = argv[1], *disc = argv[2];
    if (argc > 3) g_frames = atoi(argv[3]);
    if (argc > 4) g_snap_path = argv[4];
    if (argc > 5) g_snap_frame = atoi(argv[5]);
    if (argc > 6) g_marker = argv[6];
    if (argc > 7) g_button = atoi(argv[7]);
    if (argc > 8) g_button_frame = atoi(argv[8]);
    g_system_dir = "C:/Emulators/CDi/RetroArch-Win64/system";

    HMODULE mod = LoadLibraryA(core_path);
    if (!mod) { fprintf(stderr, "LoadLibrary failed %lu\n", GetLastError()); return 1; }

    f_uint retro_api_version;
    f_info retro_get_system_info;
    f_avinfo retro_get_system_av_info;
    f_env retro_set_environment, retro_set_video_refresh, retro_set_audio_sample,
          retro_set_audio_sample_batch, retro_set_input_poll, retro_set_input_state;
    f_void retro_init, retro_run;
    f_load retro_load_game;
    f_memdata retro_get_memory_data;
    f_memsize retro_get_memory_size;
    LOAD(retro_api_version); LOAD(retro_get_system_info); LOAD(retro_get_system_av_info);
    LOAD(retro_set_environment); LOAD(retro_set_video_refresh); LOAD(retro_set_audio_sample);
    LOAD(retro_set_audio_sample_batch); LOAD(retro_set_input_poll); LOAD(retro_set_input_state);
    LOAD(retro_init); LOAD(retro_run); LOAD(retro_load_game);
    LOAD(retro_get_memory_data); LOAD(retro_get_memory_size);

    fprintf(stderr, "api version %u\n", retro_api_version());
    retro_system_info si; retro_get_system_info(&si);
    fprintf(stderr, "core %s %s ext=%s\n", si.library_name, si.library_version, si.valid_extensions);
    retro_set_environment(environ_cb);
    retro_set_video_refresh(video_refresh);
    retro_set_audio_sample(audio_sample);
    retro_set_audio_sample_batch(audio_batch);
    retro_set_input_poll(input_poll);
    retro_set_input_state(input_state);
    retro_init();
    fprintf(stderr, "retro_init OK\n");

    retro_game_info gi = { disc, NULL, 0, NULL };
    int ok = retro_load_game(&gi);
    fprintf(stderr, "retro_load_game = %d\n", ok);
    if (!ok) return 2;
    retro_system_av_info av; retro_get_system_av_info(&av);
    fprintf(stderr, "geometry %ux%u fps=%g\n", av.geometry.base_width, av.geometry.base_height, av.timing.fps);
    g_core_mod = mod;
    AddVectoredExceptionHandler(1, vectored_handler);
    for (int i = 0; i < g_frames; i++) {
        retro_run();
        if ((i + 1) % 100 == 0) fprintf(stderr, "...frame %d\n", i + 1);
    }
    fprintf(stderr, "ran %d frames, video refreshes %d\n", g_frames, g_frame);

    if (g_marker) {
        size_t len = strlen(g_marker);
        uint8_t pat[64]; int n = 0;
        for (size_t i = 0; i + 1 < len && n < 64; i += 2) {
            char hex[3] = { g_marker[i], g_marker[i+1], 0 };
            pat[n++] = (uint8_t)strtoul(hex, NULL, 16);
        }
        size_t sz = retro_get_memory_size(2);
        uint8_t *mem = (uint8_t *)retro_get_memory_data(2);
        fprintf(stderr, "system RAM size=%u ptr=%p\n", (uint)sz, (void*)mem);
        if (mem && sz && n) {
            for (size_t i = 0; i + (size_t)n <= sz; i++) {
                if (!memcmp(mem + i, pat, (size_t)n)) {
                    fprintf(stderr, "marker %s FOUND @0x%x\n", g_marker, (uint)i);
                    break;
                }
            }
        }
    }
    return 0;
}
