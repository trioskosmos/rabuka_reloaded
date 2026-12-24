/* engine_c/platforms/genesis/genesis_main.c -- Sega Mega Drive / Genesis
   driver for the shared console shell (include/console_shell.h), built on
   SGDK (research/SGDK): its boot, VDP, font, joypad, VBlank clock, SRAM and
   heap provide the hardware layer. All game/menu logic lives in the shared
   shell; this file is only a thin RbConsolePlatform adapter, exactly like
   Saturn / Dreamcast / Amiga / CD-i.

   Under RB_ROM_STRINGS all card/ability/string data is const ROM data
   (gen_rom_strings.h + rom_*.bin) indexed directly -- no runtime load. */
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "sgdk_glue.h"

#include "rabuka.h"
#include "match_runner.h"
#include "console_shell.h"
#include "genesis_decks.h"

/* Static .bss (never the stack). */
static GameState g;
static RbMatchOption opts[RB_MATCH_MAX_OPTIONS];

/* ── RbConsolePlatform callbacks ────────────────────────────────────────── */

static int gen_build_deck(void *ctx, int deck_idx, uint32_t *out, int max) {
    int n;
    (void)ctx;
    if (deck_idx < 0 || deck_idx >= GEN_NUM_DECKS) return -1;
    n = k_gen_deck_id_counts[deck_idx];
    if (n > max) return -1;
    for (int i = 0; i < n; i++) out[i] = (uint32_t)k_gen_deck_ids[deck_idx][i];
    return n;
}

static void gen_clear(void *ctx) {
    (void)ctx;
    VDP_clearTextArea(0, 0, 40, 28);
}

/* 28 visible text rows; map the semantic bands onto them 1:1. */
static int gen_band_row(RbConsoleBand band) {
    switch (band) {
        case RB_BAND_HEADER:   return 0;
        case RB_BAND_P1:       return 1;
        case RB_BAND_P1_STAGE: return 2;
        case RB_BAND_P2:       return 3;
        case RB_BAND_P2_STAGE: return 4;
        case RB_BAND_SEP1:     return 5;
        case RB_BAND_LOG0:     return 6;
        case RB_BAND_LOG1:     return 7;
        case RB_BAND_SEP2:     return 8;
        case RB_BAND_PROMPT:   return 9;
        case RB_BAND_OPT0:     return 10;
        case RB_BAND_OPT1:     return 11;
        case RB_BAND_OPT2:     return 12;
        case RB_BAND_OPT3:     return 13;
        case RB_BAND_OPT4:     return 14;
        case RB_BAND_OPT5:     return 15;
        case RB_BAND_PAGE:     return 16;
        case RB_BAND_MSG:      return 17;
        case RB_BAND_FOOT:     return 27;
        default:               return -1;
    }
}

static void gen_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight) {
    int row = gen_band_row(band);
    (void)ctx;
    if (row >= 0) {
        VDP_setTextPalette(highlight ? PAL1 : PAL0);
        VDP_drawText(text, 0, (uint16_t)row);
        VDP_setTextPalette(PAL0);
    }
}

/* Mode / deck-select menus use 9 rows spread across the screen. */
static void gen_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight) {
    static const signed char menu_row[9] = { 0, 3, 6, 8, 10, 12, 14, 16, 20 };
    (void)ctx;
    if (row_idx < 0 || row_idx >= 9) return;
    VDP_setTextPalette(highlight ? PAL1 : PAL0);
    VDP_drawText(text, 2, (uint16_t)menu_row[row_idx]);
    VDP_setTextPalette(PAL0);
}

static uint32_t gen_poll_held(void *ctx) {
    (void)ctx;
    uint16_t j = JOY_readJoypad(JOY_1);
    uint32_t mask = 0;
    if (j & BUTTON_UP)    mask |= RB_BTN_UP;
    if (j & BUTTON_DOWN)  mask |= RB_BTN_DOWN;
    if (j & BUTTON_LEFT)  mask |= RB_BTN_LEFT;
    if (j & BUTTON_RIGHT) mask |= RB_BTN_RIGHT;
    if (j & BUTTON_A)     mask |= RB_BTN_A | RB_BTN_ANY;
    if (j & BUTTON_B)     mask |= RB_BTN_B | RB_BTN_ANY;
    if (j & BUTTON_C)     mask |= RB_BTN_ANY;
    if (j & BUTTON_START) mask |= RB_BTN_START | RB_BTN_ANY;
    return mask;
}

static uint32_t gen_now_ms(void *ctx) {
    (void)ctx;
    return getTick() * 17u;   /* getTick ~ 60 Hz -> ~16.7 ms/tick */
}

static void gen_yield_frame(void *ctx) {
    (void)ctx;
    SYS_doVBlankProcess();
}

static void gen_on_match_end(void *ctx, const GameState *gs) {
    (void)ctx;
    SRAM_enable();
    SRAM_writeByte(0, (uint8_t)(gs->winner & 0xFF));
    SRAM_writeByte(2, (uint8_t)(gs->turn & 0xFF));
    SRAM_writeByte(4, 0x04);   /* match-end marker */
}

int main(int hardReset) {
    RbConsolePlatform plat;
    (void)hardReset;

    JOY_init();
    VDP_drawText("RABUKA ENGINE / GENESIS", 0, 0);

    /* Direct-ROM profile: data tables are compiled into ROM; load is a no-op. */
    if (rb_load_rom(NULL, 0, NULL, 0) != 0) {
        VDP_drawText("LOAD FAIL", 0, 2);
        SRAM_enable();
        SRAM_writeByte(4, 0xFE);
        for (;;) SYS_doVBlankProcess();
    }
    SRAM_enable();
    SRAM_writeByte(4, 0x02);   /* ROM data OK */

    memset(&plat, 0, sizeof(plat));
    plat.title = "RABUKA GENESIS";
    plat.cols = 40;
    plat.opt_rows = 6;
    plat.log_rows = 2;
    plat.use_ja_names = 0;       /* ASCII card numbers (SGDK Latin font) */
    plat.enable_mode_menu = 1;   /* PVP / VS AI / SOAK */
    plat.autoplay = 0;           /* show menus, let the player drive */
    plat.ai_burst_steps = 64;
    plat.clear_on_redraw = 0;
    plat.num_decks = GEN_NUM_DECKS;
    plat.first_soak_deck = 2;    /* first 2 decks are test decks */
    plat.deck_names = k_gen_deck_names;
    plat.deck_sizes = k_gen_deck_sizes;
    plat.build_deck = gen_build_deck;
    plat.clear = gen_clear;
    plat.draw_band = gen_draw_band;
    plat.draw_menu_row = gen_draw_menu_row;
    plat.poll_held = gen_poll_held;
    plat.now_ms = gen_now_ms;
    plat.yield_frame = gen_yield_frame;
    plat.on_match_end = gen_on_match_end;

    rb_console_run(&plat, &g, opts);
    return 0;
}
