/* ============================================================================
 * console_shell.h -- Shared platform-neutral console shell for C ports
 *                    (Sega Saturn, Sega Dreamcast, and future consoles).
 *
 * Owns the common match-loop UI and controller logic so each console port only
 * implements a thin hardware driver (~150-250 lines: video/font, pad polling,
 * clock, data loading, optional backup RAM / VMU trace):
 *   - D-pad edge detection + 400 ms / 80 ms auto-repeat
 *   - Mode select menu (PVP / VS AI / SOAK) and paginated deck select menu
 *   - Board rendering (header, P1/P2 stats + stage cards, rule log tail,
 *     prompt, paginated option list, page counter, status/footer)
 *   - UTF-8 cell-width fitting (Japanese font) or ASCII sanitization
 *   - Match loop: auto-advance, AI bursts, human input, stall recovery,
 *     game-over rematch / deck re-selection
 *   - AI soak loop for memory/stability testing
 * ==========================================================================*/
#ifndef RABUKA_CONSOLE_SHELL_H
#define RABUKA_CONSOLE_SHELL_H

#include <stdint.h>
#include <stddef.h>

#include "rabuka_internal.h"
#include "match_runner.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Platform-neutral button bitmask returned by poll_held(). */
enum {
    RB_BTN_UP    = 1u << 0,
    RB_BTN_DOWN  = 1u << 1,
    RB_BTN_LEFT  = 1u << 2,
    RB_BTN_RIGHT = 1u << 3,
    RB_BTN_A     = 1u << 4,
    RB_BTN_B     = 1u << 5,
    RB_BTN_START = 1u << 6,
    RB_BTN_ANY   = 1u << 7  /* any confirm button for menus */
};

/* Semantic screen bands mapped to physical coordinates by each platform. */
typedef enum {
    RB_BAND_HEADER = 0,
    RB_BAND_P1,
    RB_BAND_P1_STAGE,
    RB_BAND_P2,
    RB_BAND_P2_STAGE,
    RB_BAND_SEP1,
    RB_BAND_LOG0,
    RB_BAND_LOG1,
    RB_BAND_LOG2,
    RB_BAND_LOG3,
    RB_BAND_LOG4,
    RB_BAND_SEP2,
    RB_BAND_PROMPT,
    RB_BAND_OPT0,
    RB_BAND_OPT1,
    RB_BAND_OPT2,
    RB_BAND_OPT3,
    RB_BAND_OPT4,
    RB_BAND_OPT5,
    RB_BAND_PAGE,
    RB_BAND_MSG,
    RB_BAND_FOOT,
    RB_BAND_COUNT
} RbConsoleBand;

#define RB_CONSOLE_MAX_LOG_ROWS 5
#define RB_CONSOLE_MAX_OPT_ROWS 6
#ifdef RB_PROFILE_TIGHT
#define RB_CONSOLE_DECK_CAP     64
#else
#define RB_CONSOLE_DECK_CAP     96
#endif

typedef struct {
    uint32_t prev;
    uint32_t held_nav;
    uint32_t next_repeat_ms;
} RbConsoleInput;

typedef struct {
    const char *title;            /* e.g. "RABUKA SATURN" / "RABUKA DC" */
    int cols;                     /* visible text width in cells (40..80) */
    int opt_rows;                 /* option rows per page (1..RB_CONSOLE_MAX_OPT_ROWS) */
    int log_rows;                 /* rule log rows (1..RB_CONSOLE_MAX_LOG_ROWS) */
    int use_ja_names;             /* 1 = UTF-8 Japanese names, 0 = ASCII card_no */
    int enable_mode_menu;         /* 1 = PVP / VS AI / SOAK menu, 0 = VS AI only */
    int autoplay;                 /* 1 = unattended AI vs AI (no menus) */
    int ai_burst_steps;           /* AI steps per burst (0 => default 64) */
    int clear_on_redraw;          /* 1 = call clear() before draw_screen, 0 = overwrite bands */

    /* Deck catalog provided by the platform. */
    int num_decks;
    int first_soak_deck;          /* index of first non-test deck for SOAK */
    const char *const *deck_names;
    const int *deck_sizes;
    int (*build_deck)(void *ctx, int deck_idx, uint32_t *out, int max);

    /* Display callbacks. */
    void (*clear)(void *ctx);
    void (*draw_band)(void *ctx, RbConsoleBand band, const char *text, int highlight);
    void (*draw_menu_row)(void *ctx, int row_idx, const char *text, int highlight);
    int  (*text_width)(void *ctx, const char *utf8); /* optional; NULL => default */

    /* Input and frame pacing. */
    uint32_t (*poll_held)(void *ctx);
    uint32_t (*now_ms)(void *ctx);
    void     (*yield_frame)(void *ctx);

    /* Optional platform hooks (may be NULL). */
    void (*on_match_end)(void *ctx, const GameState *g);
    void (*on_autoplay_tick)(void *ctx, const GameState *g, uint32_t now_ms);
    void (*on_footer_extra)(void *ctx, const GameState *g, char *out, size_t cap);
    void (*on_soak_status)(void *ctx, int game_no, int d0, int d1,
                           const GameState *g, int steps, int done,
                           int p1_wins, int p2_wins, int draws,
                           int stalls, int start_fails);
    void (*trace)(void *ctx, const char *msg);

    void *ctx;
} RbConsolePlatform;

/* Poll edge-triggered buttons with 400 ms / 80 ms D-pad auto-repeat. */
uint32_t rb_console_input_poll(const RbConsolePlatform *plat, RbConsoleInput *in);

/* Cheap state fingerprint for dirty tracking and stall detection. */
unsigned rb_console_state_sig(const GameState *gs);

/* Fit UTF-8 (or sanitize to ASCII when use_ja_names == 0) into max_cells. */
void rb_console_fit_text(const RbConsolePlatform *plat, const char *src,
                         char *dst, size_t cap, int max_cells);

/* Main entry point: runs menus, matches, soak loop, and rematches forever.
   `g` and `opts` are caller-supplied (typically static .bss on consoles). */
void rb_console_run(const RbConsolePlatform *plat, GameState *g,
                    RbMatchOption *opts);

#ifdef __cplusplus
}
#endif

#endif /* RABUKA_CONSOLE_SHELL_H */
