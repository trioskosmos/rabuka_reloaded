/* ============================================================================
 * cdi_app_main.c -- CD-i (Philips Mono-I) frontend over the shared console
 *                   shell (include/console_shell.h), modeled on
 *                   platforms/saturn/saturn_main.c.
 *
 * Built with m68k-os9-gcc (newlib C11), linked together with the Microware
 * xcc bridge (cdi_bridge.c) into one OS-9 .APP module. All CD-i hardware calls
 * go through the zero-argument bridge functions in cdi_bridge.h.
 *
 * CLUT7 framebuffer: 384x280, 8x8 ASCII font => 48 cols x 30 visible rows.
 * ==========================================================================*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/time.h>

#include "rabuka.h"
#include "match_runner.h"
#include "console_shell.h"
#include "cdi_bridge.h"
#include "cdi_font8x8.h"
#include "saturn_decks.h"

/* OS-9 a6-relative data reaches only 64 KB (-0x8000..0x7FFF); large arrays
   are marked __attribute__((remote)) on the CD-i build so elf2mod places them
   in .remote.bss, addressed with a 32-bit a6 offset (see elf2mod.md). */
#ifndef RB_REMOTE
#define RB_REMOTE
#endif

/* ── DVC SYSRAM allocator for large boot blobs (cards/bytecode/gen_data) ─── */
void *cdi_sysram_alloc(size_t n)
{
    unsigned long p;
    if (n == 0) n = 1;
    cdi_b_in[6] = (unsigned long)n;
    cdi_b_in[7] = 1UL; /* SYSRAM */
    p = cdi_b_srqcmem();
    if (p) return (void *)p;
    return malloc(n);
}

/* ── static engine state (.bss / .remote.bss, never on the stack) ────────── */
static RB_REMOTE GameState g;
static RB_REMOTE RbMatchOption opts[RB_MATCH_MAX_OPTIONS];

/* ── framebuffer / font ──────────────────────────────────────────────────── */
#define CDI_COLS      48
#define CDI_ROWS      30
#define CDI_FB_W      384
static unsigned char *s_fb;
static unsigned long  s_pstart;      /* byte offset of first visible line */

/* Palette indices (see cdi_bridge.c s_pal):
   0 dark blue, 1 white, 2 yellow, 3 cyan, 4 blue,
   5 green, 6 red, 7 light grey. */
#define COL_TEXT      1
#define COL_HILITE    2
#define COL_ACCENT    3
#define COL_DIM       7

/* Precomputed 4-pixel packed big-endian LUT: s_nib_lut[col][nibble] maps a
   4-bit glyph nibble (bit 0 = leftmost pixel) to one 32-bit VRAM write. */
static uint32_t      s_nib_lut[8][16];
/* Double-buffered text grid: draw_row() and cdi_clear() only update s_next_*;
   flush_display() diffs s_next_* against s_cur_* once per frame and blits
   ONLY the exact cells whose final character or color actually changed. */
static char          s_cur_text[CDI_ROWS][CDI_COLS + 1];
static unsigned char s_cur_col[CDI_ROWS];
static unsigned char s_cur_len[CDI_ROWS];
static char          s_next_text[CDI_ROWS][CDI_COLS + 1];
static unsigned char s_next_col[CDI_ROWS];
static unsigned char s_next_len[CDI_ROWS];
static unsigned char s_dirty_any = 0;

static void init_glyph_lut(void)
{
    int col, nib, r;
    for (col = 0; col < 8; col++) {
        uint32_t c = (uint32_t)col;
        for (nib = 0; nib < 16; nib++) {
            uint32_t w = 0;
            if (nib & 1) w |= c << 24;
            if (nib & 2) w |= c << 16;
            if (nib & 4) w |= c << 8;
            if (nib & 8) w |= c;
            s_nib_lut[col][nib] = w;
        }
    }
    for (r = 0; r < CDI_ROWS; r++) {
        s_cur_text[r][0] = 0;
        s_cur_col[r] = 0xFF;
        s_cur_len[r] = 0;
        s_next_text[r][0] = 0;
        s_next_col[r] = 0xFF;
        s_next_len[r] = 0;
    }
    s_dirty_any = 0;
}

static void blank_cells(int cx_start, int cx_end, int cy)
{
    int y, cx;
    if (cx_start >= cx_end) return;
    for (y = 0; y < 8; y++) {
        uint32_t *row32 = (uint32_t *)(s_fb + s_pstart + ((cy * 8 + y) * CDI_FB_W)) + (cx_start * 2);
        for (cx = cx_start; cx < cx_end; cx++) {
            *row32++ = 0;
            *row32++ = 0;
        }
    }
}

static void putc_cell(int cx, int cy, unsigned char c, unsigned char col)
{
    const unsigned char *glyph;
    const uint32_t *lut;
    uint32_t *row32;
    int y;

    if (cx < 0 || cx >= CDI_COLS || cy < 0 || cy >= CDI_ROWS) return;
    if (c < 32 || c > 127) c = '?';
    glyph = cdi_font8x8[c - 32];
    lut = s_nib_lut[col & 7u];
    row32 = (uint32_t *)(s_fb + s_pstart + ((cy * 8) * CDI_FB_W) + (cx * 8));
    for (y = 0; y < 8; y++) {
        unsigned char bits = glyph[y];
        row32[0] = lut[bits & 0x0Fu];
        row32[1] = lut[bits >> 4];
        row32 += CDI_FB_W / 4;
    }
}

static void flush_display(void)
{
    int r, cx;
    if (!s_dirty_any) return;
    s_dirty_any = 0;
    for (r = 0; r < CDI_ROWS; r++) {
        int nlen = s_next_len[r];
        int clen = s_cur_len[r];
        unsigned char ncol = s_next_col[r];
        unsigned char ccol = s_cur_col[r];
        if (nlen == clen && ncol == ccol &&
            (nlen == 0 || memcmp(s_next_text[r], s_cur_text[r], (size_t)nlen) == 0)) {
            continue;
        }
        for (cx = 0; cx < nlen; cx++) {
            unsigned char ch = (unsigned char)s_next_text[r][cx];
            if (ncol != ccol || cx >= clen || (unsigned char)s_cur_text[r][cx] != ch) {
                putc_cell(cx, r, ch, ncol);
            }
            s_cur_text[r][cx] = (char)ch;
        }
        s_cur_text[r][nlen] = 0;
        if (nlen < clen) blank_cells(nlen, clen, r);
        s_cur_len[r] = (unsigned char)nlen;
        s_cur_col[r] = ncol;
    }
}

static void draw_row(int cy, const char *text, unsigned char col)
{
    int cx = 0;
    if (cy < 0 || cy >= CDI_ROWS) return;
    if (!text) text = "";
    while (text[cx] && cx < CDI_COLS) {
        s_next_text[cy][cx] = text[cx];
        cx++;
    }
    s_next_text[cy][cx] = 0;
    s_next_len[cy] = (unsigned char)cx;
    s_next_col[cy] = col;
    s_dirty_any = 1;
}

/* ── NVRAM / host-visible trace (compiled out unless CDI_TRACE/CDI_AUTOPLAY) */
#if defined(CDI_TRACE) || defined(CDI_AUTOPLAY)
static char s_trace[2048];
static int  s_trace_pos = 0;
static int  s_nv_fd = -1;

static void trace_flush(void)
{
    if (s_nv_fd >= 0 && s_trace_pos > 0) {
        (void)lseek(s_nv_fd, 0, SEEK_SET);
        (void)write(s_nv_fd, s_trace, (size_t)s_trace_pos);
    }
}

static void tracef(const char *fmt, ...)
{
    char tmp[160];
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    if (n <= 0) return;
    if (s_trace_pos + n + 1 < (int)sizeof(s_trace)) {
        memcpy(s_trace + s_trace_pos, tmp, (size_t)n);
        s_trace[s_trace_pos + n] = '\n';
        s_trace[s_trace_pos + n + 1] = 0;
        s_trace_pos += n + 1;
        trace_flush();
    }
}
#else
#define tracef(...) ((void)0)
#endif

/* ── RbConsolePlatform callbacks ─────────────────────────────────────────── */

static int cdi_band_layout(RbConsoleBand band, int *y_out)
{
    switch (band) {
        case RB_BAND_HEADER:   *y_out = 0;  return 1;
        case RB_BAND_P1:       *y_out = 1;  return 1;
        case RB_BAND_P1_STAGE: *y_out = 2;  return 1;
        case RB_BAND_P2:       *y_out = 4;  return 1;
        case RB_BAND_P2_STAGE: *y_out = 5;  return 1;
        case RB_BAND_SEP1:     *y_out = 7;  return 1;
        case RB_BAND_LOG0:     *y_out = 8;  return 1;
        case RB_BAND_LOG1:     *y_out = 9;  return 1;
        case RB_BAND_LOG2:     *y_out = 10; return 1;
        case RB_BAND_LOG3:     *y_out = 11; return 1;
        case RB_BAND_LOG4:     *y_out = 12; return 1;
        case RB_BAND_SEP2:     *y_out = 13; return 1;
        case RB_BAND_PROMPT:   *y_out = 14; return 1;
        case RB_BAND_OPT0:     *y_out = 16; return 1;
        case RB_BAND_OPT1:     *y_out = 17; return 1;
        case RB_BAND_OPT2:     *y_out = 18; return 1;
        case RB_BAND_OPT3:     *y_out = 19; return 1;
        case RB_BAND_OPT4:     *y_out = 20; return 1;
        case RB_BAND_OPT5:     *y_out = 21; return 1;
        case RB_BAND_PAGE:     *y_out = 23; return 1;
        case RB_BAND_MSG:      *y_out = 25; return 1;
        case RB_BAND_FOOT:     *y_out = 28; return 1;
        default: return 0;
    }
}

static int cdi_build_deck(void *ctx, int deck_idx, uint32_t *out, int max)
{
    int n;
    (void)ctx;
    if (deck_idx < 0 || deck_idx >= SAT_NUM_DECKS) return -1;
    n = k_sat_deck_id_counts[deck_idx];
    if (n > max) { tracef("CAP %d", n); return -1; }
    for (int i = 0; i < n; i++) out[i] = (uint32_t)k_sat_deck_ids[deck_idx][i];
    return n;
}

static void cdi_clear(void *ctx)
{
    int r;
    (void)ctx;
    for (r = 0; r < CDI_ROWS; r++) {
        s_next_text[r][0] = 0;
        s_next_len[r] = 0;
        s_next_col[r] = 0xFF;
    }
    s_dirty_any = 1;
}

static void cdi_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight)
{
    int y = 0;
    (void)ctx;
    if (!cdi_band_layout(band, &y)) return;
    draw_row(y, text, highlight ? COL_HILITE : COL_TEXT);
}

static void cdi_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight)
{
    static const unsigned char menu_y[9] = { 2, 6, 9, 11, 13, 15, 17, 20, 24 };
    (void)ctx;
    if (row_idx < 0 || row_idx >= 9) return;
    draw_row(menu_y[row_idx], text, highlight ? COL_HILITE : COL_TEXT);
}

/* CD-i pointer: pt_coord returns x/y centered at 256 and low button bits
   (0x01 = Button 1, 0x02 = Button 2, 0x03 = both / Button 3). Only re-center
   once delta crosses the deadzone so small keyboard/mouse steps accumulate
   instead of being discarded, and hold the active direction across 2 idle
   polls (matching nobelia's PT_DELAY) so held arrow keys do not stutter. */
static uint32_t s_dir_hold = 0;
static int      s_dir_idle = 0;

static uint32_t cdi_poll_held(void *ctx)
{
    uint32_t btn, dir = 0, mask = 0;
    long x, y;
    (void)ctx;
    flush_display();
    cdi_b_poll_ptr();
    btn = (uint32_t)cdi_b_out[4] & 3u;
    x = (long)cdi_b_out[5] - 256;
    y = (long)cdi_b_out[6] - 256;
    if (y <= -2) dir |= RB_BTN_UP;
    if (y >=  2) dir |= RB_BTN_DOWN;
    if (x <= -2) dir |= RB_BTN_LEFT;
    if (x >=  2) dir |= RB_BTN_RIGHT;
    if (dir) {
        s_dir_hold = dir;
        s_dir_idle = 0;
        cdi_b_ptr_center();
    } else if (s_dir_hold) {
        if (++s_dir_idle >= 2) {
            s_dir_hold = 0;
            s_dir_idle = 0;
        } else {
            dir = s_dir_hold;
        }
    }
    mask |= dir;
    if (btn == 3u) {
        mask |= RB_BTN_START | RB_BTN_ANY;              /* Button 3 (1+2) */
    } else {
        if (btn & 0x01u) mask |= RB_BTN_A | RB_BTN_ANY; /* Button 1 */
        if (btn & 0x02u) mask |= RB_BTN_B | RB_BTN_ANY; /* Button 2 */
    }
    return mask;
}

static uint32_t cdi_now_ms(void *ctx)
{
    struct timeval tv;
    (void)ctx;
    if (gettimeofday(&tv, 0) != 0) return 0;
    return (uint32_t)tv.tv_sec * 1000u + (uint32_t)(tv.tv_usec / 1000);
}

static void cdi_yield_frame(void *ctx)
{
    (void)ctx;
    flush_display();
    (void)cdi_b_wait_vbl();
}

static void cdi_on_match_end(void *ctx, const GameState *gs)
{
    (void)ctx;
    tracef("RESULT w=%d t=%d", gs->winner, gs->turn);
}

static uint32_t s_last_beat = 0;
static void cdi_on_autoplay_tick(void *ctx, const GameState *gs, uint32_t now_ms)
{
    (void)ctx;
    if (now_ms - s_last_beat >= 20000u) {
        s_last_beat = now_ms;
        tracef("BEAT t=%d ph=%d w=%d", gs->turn, gs->phase, gs->winner);
    }
}

static void cdi_trace_cb(void *ctx, const char *msg)
{
    (void)ctx;
    tracef("%s", msg);
}

/* ── entry point ─────────────────────────────────────────────────────────── */
int main(void)
{
    int vfd, pfd, rc;
    RbConsolePlatform plat;

#if defined(CDI_TRACE) || defined(CDI_AUTOPLAY)
    /* Publish a host-readable trace buffer at 0x50010 (magic + pointer). */
    {
        volatile unsigned long *pub = (volatile unsigned long *)0x50010;
        pub[0] = 0x5242414bUL;              /* "RBAK" */
        pub[1] = (unsigned long)s_trace;
        pub[2] = 0;
    }
    s_trace[0] = 0;
    s_trace_pos = 0;
    s_nv_fd = open("/nvr/rabuka.trc", O_WRONLY | O_CREAT | O_TRUNC, 0666);
#endif
    tracef("LOAD start");

    vfd = open("/vid", O_RDWR);
    pfd = open("/ptr", O_RDWR);
    tracef("open /vid=%d /ptr=%d", vfd, pfd);
    if (vfd < 0 || pfd < 0) { tracef("DEV FAIL"); goto hang; }

    cdi_b_in[0] = (unsigned long)vfd;
    cdi_b_in[1] = (unsigned long)pfd;
    cdi_b_ptr_center();
    rc = cdi_b_video_init();
    s_fb = (unsigned char *)cdi_b_out[0];
    s_pstart = cdi_b_out[1];
    tracef("video init rc=%d fb=%p pstart=%lu", rc, s_fb, s_pstart);
    if (rc != 0) { tracef("VID FAIL"); goto hang; }

    init_glyph_lut();
    draw_row(0, "RABUKA CD-I", COL_HILITE);
    draw_row(12, "LOADING DATA FROM CD", COL_TEXT);
    flush_display();

    /* Load card/ability/bytecode/gen_data from /cd (or / fallback). */
    rc = rb_load_cdi("/cd");
    if (rc == -1) rc = rb_load_cdi("");
    tracef("rb_load_cdi rc=%d cards=%u", rc, rb_num_cards());
    if (rc != 0) {
        draw_row(14, "CD DATA LOAD FAIL", 6);
        tracef("LOAD FAIL");
        goto hang;
    }
    rb_ability_debug_set(0);
    tracef("LOAD ok");

    memset(&plat, 0, sizeof(plat));
    plat.title = "RABUKA CD-I";
    plat.cols = 46;
    plat.opt_rows = 5;
    plat.log_rows = 2;
    plat.use_ja_names = 0;          /* ASCII card_no (font is ASCII only) */
    plat.enable_mode_menu = 1;
#ifdef CDI_AUTOPLAY
    plat.autoplay = 1;
#else
    plat.autoplay = 0;
#endif
    plat.ai_burst_steps = 64;
    plat.clear_on_redraw = 0;
    plat.num_decks = SAT_NUM_DECKS;
    plat.first_soak_deck = SAT_NUM_DECKS > 2 ? 2 : 0;
    plat.deck_names = k_sat_deck_names;
    plat.deck_sizes = k_sat_deck_sizes;
    plat.build_deck = cdi_build_deck;
    plat.clear = cdi_clear;
    plat.draw_band = cdi_draw_band;
    plat.draw_menu_row = cdi_draw_menu_row;
    plat.poll_held = cdi_poll_held;
    plat.now_ms = cdi_now_ms;
    plat.yield_frame = cdi_yield_frame;
    plat.on_match_end = cdi_on_match_end;
    plat.on_autoplay_tick = cdi_on_autoplay_tick;
    plat.trace = cdi_trace_cb;

    rb_console_run(&plat, &g, opts);

hang:
    for (;;) cdi_yield_frame(NULL);
    return 0;
}
