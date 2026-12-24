/* engine_c_wip/platforms/dreamcast/dreamcast_main.c -- Sega Dreamcast driver
   for the shared console shell (include/console_shell.h).

   SH-4 + KallistiOS:
     - 640x480 RGB555 text console over BIOS font (12x24 cells, 53x20 grid)
     - KOS romdisk data loading via rb_load("/rd")
     - Maple controller polling
     - VMU evidence files (RABUKA.DAT at boot, RBDONE.DAT at match end) */

#include <kos.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

#include "rabuka.h"
#include "match_runner.h"
#include "console_shell.h"
#include "dc_decks.h"

/* GameState and options in .bss, never the stack. */
static GameState g;
static RbMatchOption opts[RB_MATCH_MAX_OPTIONS];
static int s_vmu_state;

/* ── text console over the BIOS font ─────────────────────────────────────── */
#define SCREEN_W 640
#define SCREEN_H 480
#define LINE_H   24
#define NROWS    20
#define NCOLS    53

static char s_shadow[NROWS][NCOLS + 1];

static void screen_clear(void) {
    memset(s_shadow, 0, sizeof s_shadow);
    vid_clear(0, 0, 0);
}

static void screen_row(int row, const char *text) {
    if (row < 0 || row >= NROWS) return;
    char clipped[NCOLS + 1];
    int n = 0;
    if (text) for (const char *p = text; *p && n < NCOLS; p++) clipped[n++] = *p;
    clipped[n] = '\0';
    if (!strcmp(s_shadow[row], clipped)) return;
    memcpy(s_shadow[row], clipped, (size_t)n + 1);
    uint16_t *dst = vram_s + (uint32_t)row * LINE_H * SCREEN_W;
    memset(dst, 0, (size_t)SCREEN_W * LINE_H * sizeof(uint16_t));
    bfont_draw_str(dst, SCREEN_W, false, clipped);
}

/* ── VMU evidence ───────────────────────────────────────────────────────── */
static int write_vmu_file(const char *name, const char *payload) {
    vmu_pkg_t pkg;
    file_t f;
    char path[32];

    snprintf(path, sizeof path, "/vmu/a1/%s", name);
    memset(&pkg, 0, sizeof pkg);
    strncpy(pkg.desc_short, "RABUKA", sizeof pkg.desc_short - 1);
    strncpy(pkg.desc_long, "Rabuka engine run result", sizeof pkg.desc_long - 1);
    strncpy(pkg.app_id, "RABUKA", sizeof pkg.app_id - 1);
    pkg.icon_cnt = 0;
    pkg.eyecatch_type = VMUPKG_EC_NONE;

    fs_unlink(path);
    f = fs_open(path, O_WRONLY);
    if (f < 0) return -1;
    fs_write(f, payload, strlen(payload));
    fs_vmu_set_header(f, &pkg);
    fs_close(f);
    return 0;
}

/* ── RbConsolePlatform callbacks ────────────────────────────────────────── */

static int dc_build_deck(void *ctx, int deck_idx, uint32_t *out, int max) {
    int n = 0;
    (void)ctx;
    if (deck_idx < 0 || deck_idx >= DC_NUM_DECKS) return -1;
    for (int i = 0; i < k_dc_deck_sizes[deck_idx]; i++) {
        int id = rb_find_card_by_no(k_dc_decks[deck_idx][i]);
        if (id < 0) return -1;
        if (rb_card_is_energy(id)) continue;
        if (n >= max) return -1;
        out[n++] = (uint32_t)id;
    }
    return n;
}

static void dc_clear(void *ctx) {
    (void)ctx;
    screen_clear();
}

static void dc_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight) {
    static const signed char band_row[RB_BAND_COUNT] = {
        0,  /* HEADER */
        1,  /* P1 */
        2,  /* P1_STAGE */
        3,  /* P2 */
        4,  /* P2_STAGE */
        5,  /* SEP1 */
        6,  /* LOG0 */
        7,  /* LOG1 */
        8,  /* LOG2 */
        9,  /* LOG3 */
        10, /* LOG4 */
        11, /* SEP2 */
        12, /* PROMPT */
        13, /* OPT0 */
        14, /* OPT1 */
        15, /* OPT2 */
        16, /* OPT3 */
        17, /* OPT4 */
        17, /* OPT5 (unused: opt_rows=5) */
        18, /* PAGE */
        18, /* MSG */
        19  /* FOOT */
    };
    (void)ctx;
    (void)highlight;
    if (band < 0 || band >= RB_BAND_COUNT) return;
    screen_row(band_row[band], text);
}

static void dc_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight) {
    static const signed char menu_row[9] = { 0, 2, 4, 5, 6, 7, 8, 15, 18 };
    (void)ctx;
    (void)highlight;
    if (row_idx < 0 || row_idx >= 9) return;
    screen_row(menu_row[row_idx], text);
}

static uint32_t dc_poll_held(void *ctx) {
    maple_device_t *dev = maple_enum_type(0, MAPLE_FUNC_CONTROLLER);
    uint32_t cur = 0, mask = 0;
    (void)ctx;
    if (dev) {
        cont_state_t *st = (cont_state_t *)maple_dev_status(dev);
        if (st) cur = st->buttons;
    }
    if (cur & CONT_DPAD_UP)    mask |= RB_BTN_UP;
    if (cur & CONT_DPAD_DOWN)  mask |= RB_BTN_DOWN;
    if (cur & CONT_DPAD_LEFT)  mask |= RB_BTN_LEFT;
    if (cur & CONT_DPAD_RIGHT) mask |= RB_BTN_RIGHT;
    if (cur & CONT_A)          mask |= RB_BTN_A | RB_BTN_ANY;
    if (cur & CONT_B)          mask |= RB_BTN_B;
    if (cur & CONT_START)      mask |= RB_BTN_START;
    return mask;
}

static uint32_t dc_now_ms(void *ctx) {
    (void)ctx;
    return (uint32_t)timer_ms_gettime64();
}

static void dc_yield_frame(void *ctx) {
    (void)ctx;
    thd_sleep(16);
}

static void dc_on_match_end(void *ctx, const GameState *gs) {
    char payload[64];
    (void)ctx;
    snprintf(payload, sizeof payload, "RABUKA winner=%d turns=%d", gs->winner, gs->turn);
    if (write_vmu_file("RBDONE.DAT", payload) == 0)
        s_vmu_state = 1;
}

static void dc_on_footer_extra(void *ctx, const GameState *gs, char *out, size_t cap) {
    (void)ctx;
    (void)gs;
    snprintf(out, cap, "VMU:%s", s_vmu_state > 0 ? "OK" : (s_vmu_state < 0 ? "NONE" : "-"));
}

int main(int argc, char **argv) {
    RbConsolePlatform plat;
    (void)argc;
    (void)argv;

    vid_set_mode(DM_640x480, PM_RGB555);
    bfont_set_foreground_color(0x7FFF);
    bfont_set_background_color(0x0000);

    screen_clear();
    screen_row(0, "RABUKA ENGINE / DREAMCAST");
    screen_row(2, "LOADING DATA FROM ROMDISK");

    int rc = rb_load("/rd");
    if (rc != 0) {
        char b[NCOLS + 1];
        snprintf(b, sizeof b, "LOAD FAIL rc=%d", rc);
        screen_row(3, b);
        for (;;) thd_sleep(1000);
    }

    rb_ability_debug_set(1);
    s_vmu_state = write_vmu_file("RABUKA.DAT", "RABUKA stage=load-ok") == 0 ? 1 : -1;

    memset(&plat, 0, sizeof(plat));
    plat.title = "RABUKA DREAMCAST";
    plat.cols = NCOLS;
    plat.opt_rows = 5;
    plat.log_rows = 5;
    plat.use_ja_names = 0;
    plat.enable_mode_menu = 1;
    plat.autoplay = 0;
    plat.ai_burst_steps = 20000;
    plat.clear_on_redraw = 0;
    plat.num_decks = DC_NUM_DECKS;
    plat.first_soak_deck = 0;
    plat.deck_names = k_dc_deck_names;
    plat.deck_sizes = k_dc_deck_sizes;
    plat.build_deck = dc_build_deck;
    plat.clear = dc_clear;
    plat.draw_band = dc_draw_band;
    plat.draw_menu_row = dc_draw_menu_row;
    plat.poll_held = dc_poll_held;
    plat.now_ms = dc_now_ms;
    plat.yield_frame = dc_yield_frame;
    plat.on_match_end = dc_on_match_end;
    plat.on_footer_extra = dc_on_footer_extra;

    rb_console_run(&plat, &g, opts);
    return 0;
}
