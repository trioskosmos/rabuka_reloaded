/*
** Rabuka Reloaded - Sega Saturn port (C engine + Jo Engine).
**
** Hardware driver for the shared console shell (include/console_shell.h):
**   - VDP2 NBG0 UTF-8 text console (saturn_font.c / cd/FONT.BIN)
**   - SMPC controller polling
**   - CD-ROM data loading via rb_load_mem() (CARDS.BIN + ABSTR.BIN)
**   - jo_malloc() heap shims + 36 KB master stack reservation
**   - Optional backup-RAM trace (SATURN_TRACE / SATURN_AUTOPLAY)
*/

#include <jo/jo.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "rabuka.h"
#include "match_runner.h"
#include "console_shell.h"
#include "saturn_decks.h"
#include "saturn_font.h"

/* ── newlib / Jo Engine runtime shims ─────────────────────────────────────── */

char *getenv(const char *name)
{
    (void)name;
    return 0;
}

int fprintf(FILE *stream, const char *fmt, ...)
{
    (void)stream;
    (void)fmt;
    return 0;
}

/* Route every allocation through jo_malloc(), which owns low work RAM and the
   4 MB DRAM cartridge, instead of newlib's sbrk (which collides with Jo Engine
   and the master stack). */
void *malloc(size_t n)
{
    return jo_malloc((unsigned int)n);
}

void free(void *p)
{
    jo_free(p);
}

void *calloc(size_t count, size_t size)
{
    unsigned int total = (unsigned int)(count * size);
    void *p = jo_malloc(total);

    if (p != JO_NULL)
        jo_memset(p, 0, total);
    return p;
}

void *realloc(void *p, size_t n)
{
    return jo_realloc(p, (unsigned int)n);
}

int setjmp(jmp_buf env)
{
    (void)env;
    return 0;
}

void longjmp(jmp_buf env, int val)
{
    (void)env;
    (void)val;
    for (;;)
        jo_core_run_frame();
}

/* ── backup-RAM trace (diagnostics / SATURN_AUTOPLAY) ─────────────────────── */

static void tracef(const char *fmt, ...)
{
#ifdef SATURN_TRACE
    static int n = 0;
    char buf[64];
    char fname[13];
    va_list ap;

    if (n >= 64)
        return;
    jo_snprintf(fname, sizeof(fname), "R%02d", n++);
    va_start(ap, fmt);
    jo_vsnprintf(buf, sizeof(buf), fmt, ap);
    va_end(ap);
    jo_backup_save_file_contents(JoInternalMemoryBackup, fname, "trace",
                                 buf, (unsigned int)jo_strlen(buf) + 1);
#else
    (void)fmt;
#endif
}

#ifdef SATURN_TRACE
void sat_trace(const char *msg)
{
    tracef("%s", msg);
}
#endif

/* ── static engine state (.bss, never the 36 KB stack) ────────────────────── */

static GameState g;
static RbMatchOption opts[RB_MATCH_MAX_OPTIONS];
static unsigned int s_base_free_slow;

/* ── VDP2 band layout: 28 cell rows = 320x224 visible screen ─────────────── */

static int sat_band_layout(RbConsoleBand band, int *y_out, int *h_out)
{
    switch (band)
    {
        case RB_BAND_HEADER:   *y_out = 0;  *h_out = 1; return 1;
        case RB_BAND_P1:       *y_out = 1;  *h_out = 1; return 1;
        case RB_BAND_P1_STAGE: *y_out = 2;  *h_out = 2; return 1;
        case RB_BAND_P2:       *y_out = 4;  *h_out = 1; return 1;
        case RB_BAND_P2_STAGE: *y_out = 5;  *h_out = 2; return 1;
        case RB_BAND_SEP1:     *y_out = 7;  *h_out = 1; return 1;
        case RB_BAND_LOG0:     *y_out = 8;  *h_out = 2; return 1;
        case RB_BAND_LOG1:     *y_out = 10; *h_out = 2; return 1;
        case RB_BAND_SEP2:     *y_out = 12; *h_out = 1; return 1;
        case RB_BAND_PROMPT:   *y_out = 13; *h_out = 2; return 1;
        case RB_BAND_OPT0:     *y_out = 15; *h_out = 2; return 1;
        case RB_BAND_OPT1:     *y_out = 17; *h_out = 2; return 1;
        case RB_BAND_OPT2:     *y_out = 19; *h_out = 2; return 1;
        case RB_BAND_OPT3:     *y_out = 21; *h_out = 2; return 1;
        case RB_BAND_OPT4:     *y_out = 23; *h_out = 2; return 1;
        case RB_BAND_PAGE:     *y_out = 25; *h_out = 1; return 1;
        case RB_BAND_MSG:      *y_out = 26; *h_out = 1; return 1;
        case RB_BAND_FOOT:     *y_out = 27; *h_out = 1; return 1;
        default: return 0;
    }
}

/* ── RbConsolePlatform callbacks ─────────────────────────────────────────── */

static int sat_build_deck(void *ctx, int deck_idx, uint32_t *out, int max)
{
    int n;

    (void)ctx;
    if (deck_idx < 0 || deck_idx >= SAT_NUM_DECKS)
        return -1;
    n = k_sat_deck_id_counts[deck_idx];
    if (n > max)
    {
        tracef("CAP %d", n);
        return -1;
    }
    for (int i = 0; i < n; i++)
        out[i] = (uint32_t)k_sat_deck_ids[deck_idx][i];
    return n;
}

static void sat_clear(void *ctx)
{
    (void)ctx;
    sat_font_clear();
}

static void sat_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight)
{
    int y = 0, h = 1;

    (void)ctx;
    if (!sat_band_layout(band, &y, &h))
        return;
    sat_font_row(y, text, highlight ? 2 : 0, h);
}

static void sat_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight)
{
    static const unsigned char menu_y[9] = { 2, 6, 9, 11, 13, 15, 17, 20, 24 };

    (void)ctx;
    if (row_idx < 0 || row_idx >= 9)
        return;
    sat_font_row(menu_y[row_idx], text, highlight ? 2 : 0, 2);
}

static int sat_text_width(void *ctx, const char *utf8)
{
    (void)ctx;
    return sat_font_width(utf8);
}

static uint32_t sat_poll_held(void *ctx)
{
    uint32_t mask = 0;

    (void)ctx;
    if (!jo_is_pad1_available())
        return 0;
    if (jo_is_pad1_key_pressed(JO_KEY_A))     mask |= RB_BTN_A | RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_B))     mask |= RB_BTN_B | RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_C))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_X))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_Y))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_Z))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_L))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_R))     mask |= RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_START)) mask |= RB_BTN_START | RB_BTN_ANY;
    if (jo_is_pad1_key_pressed(JO_KEY_UP))    mask |= RB_BTN_UP;
    if (jo_is_pad1_key_pressed(JO_KEY_DOWN))  mask |= RB_BTN_DOWN;
    return mask;
}

static uint32_t sat_now_ms(void *ctx)
{
    (void)ctx;
    /* 60 Hz VBLANK -> ~16.67 ms per tick */
    return (uint32_t)jo_core_get_vblank_count() * 17u;
}

static void sat_yield_frame(void *ctx)
{
    (void)ctx;
    jo_core_run_frame();
}

static void sat_on_match_end(void *ctx, const GameState *gs)
{
    (void)ctx;
    tracef("RESULT w=%d t=%d", gs->winner, gs->turn);
}

static void sat_on_autoplay_tick(void *ctx, const GameState *gs, uint32_t now_ms)
{
    static uint32_t last_beat = 0;

    (void)ctx;
    if (now_ms - last_beat >= 20000u)
    {
        last_beat = now_ms;
        tracef("BEAT t=%d ph=%d w=%d", gs->turn, gs->phase, gs->winner);
    }
}

static void sat_on_soak_status(void *ctx, int game_no, int d0, int d1,
                               const GameState *gs, int steps, int done,
                               int p1_wins, int p2_wins, int draws,
                               int stalls, int start_fails)
{
    static int s_last_heap_ok = 1;
    char line[160];
    unsigned int free_slow = jo_malloc_largest_free_block(JO_MALLOC_SLOW_MEMORY);
    unsigned int free_all = jo_malloc_largest_free_block(JO_MALLOC_ALL_MEMORY);

    (void)ctx;
    if (done) {
        s_last_heap_ok = jo_malloc_check() ? 1 : 0;
        if ((game_no % 5) == 0 || game_no <= 3)
            tracef("SOAK #%d w=%d t=%d d=%d/%d S=%uK",
                   game_no, gs->winner, gs->turn, d0, d1, free_slow / 1024u);
    }

    sat_font_row(2, "RABUKA SATURN - SOAK MODE", 0, 2);
    if (done)
        snprintf(line, sizeof(line), "Game #%d DONE (w=%d t=%d)",
                 game_no, gs->winner, gs->turn);
    else
        snprintf(line, sizeof(line), "Game #%d  %s vs %s",
                 game_no, k_sat_deck_names[d0], k_sat_deck_names[d1]);
    sat_font_row(5, line, 2, 2);
    snprintf(line, sizeof(line), "T=%d ph=%d (%s) st=%d",
             gs->turn, gs->phase, rb_phase_name(gs->phase), steps);
    sat_font_row(8, line, 0, 2);
    snprintf(line, sizeof(line), "W1:%d W2:%d D:%d St:%d F:%d",
             p1_wins, p2_wins, draws, stalls, start_fails);
    sat_font_row(12, line, 0, 2);
    snprintf(line, sizeof(line), "SlowRAM: %uK (base %uK)",
             free_slow / 1024u, s_base_free_slow / 1024u);
    sat_font_row(16, line, 0, 2);
    snprintf(line, sizeof(line), "MaxBlock: %uK heap:%s",
             free_all / 1024u, s_last_heap_ok ? "OK" : "CORRUPT");
    sat_font_row(19, line, 0, 2);
    sat_font_row(24, "Press START to exit", 0, 2);
}

static void sat_trace_cb(void *ctx, const char *msg)
{
    (void)ctx;
    tracef("%s", msg);
}

/* ── boot ────────────────────────────────────────────────────────────────── */

void jo_main(void)
{
    unsigned char *cards;
    unsigned char *strs;
    int cards_len = 0;
    int strs_len = 0;
    int rc;
    RbConsolePlatform plat;

    jo_core_init(JO_COLOR_Black);
    jo_backup_mount(JoInternalMemoryBackup);

    /* Reserve free high work RAM so the master stack has ~36 KB headroom;
       heap allocations go to low work RAM + 4 MB DRAM cartridge instead. */
    {
        unsigned int free_high =
            jo_malloc_largest_free_block(JO_MALLOC_HIGH_WORK_RAM);
        if (free_high)
            (void)jo_malloc(free_high);
    }

    if (!sat_font_load())
    {
        jo_set_printf_color_index(0);
        jo_printf(0, 0, "FONT.BIN LOAD FAIL");
        for (;;)
            jo_core_run_frame();
    }

    sat_font_clear();
    sat_font_row(0, "RABUKA ENGINE / SATURN", 0, 1);
    sat_font_row(13, "LOADING DATA FROM CD / 読込中", 0, 2);

    cards = (unsigned char *)jo_fs_read_file("CARDS.BIN", &cards_len);
    strs = (unsigned char *)jo_fs_read_file("ABSTR.BIN", &strs_len);
    if (cards == JO_NULL || strs == JO_NULL)
    {
        sat_font_row(8, "CD READ FAIL", 0, 2);
        for (;;)
            jo_core_run_frame();
    }

    /* Load with properly NUL-terminated string arenas (no RB_ROM_STRINGS).
       ABSTR.BIN is copied into its contiguous arena and freed immediately. */
    rc = rb_load_mem(cards, cards_len, strs, strs_len);
    jo_free(strs);
    if (rc != 0)
    {
        sat_font_row(8, "LOAD FAIL", 0, 2);
        for (;;)
            jo_core_run_frame();
    }

    s_base_free_slow = jo_malloc_largest_free_block(JO_MALLOC_SLOW_MEMORY);
    tracef("LOAD ok");
    rb_ability_debug_set(0);

    memset(&plat, 0, sizeof(plat));
    plat.title = "RABUKA SATURN";
    plat.cols = 40;
    plat.opt_rows = 5;
    plat.log_rows = 2;
    plat.use_ja_names = 1;
    plat.enable_mode_menu = 1;
#ifdef SATURN_AUTOPLAY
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
    plat.build_deck = sat_build_deck;
    plat.clear = sat_clear;
    plat.draw_band = sat_draw_band;
    plat.draw_menu_row = sat_draw_menu_row;
    plat.text_width = sat_text_width;
    plat.poll_held = sat_poll_held;
    plat.now_ms = sat_now_ms;
    plat.yield_frame = sat_yield_frame;
    plat.on_match_end = sat_on_match_end;
    plat.on_autoplay_tick = sat_on_autoplay_tick;
    plat.on_soak_status = sat_on_soak_status;
    plat.trace = sat_trace_cb;

    rb_console_run(&plat, &g, opts);
}
