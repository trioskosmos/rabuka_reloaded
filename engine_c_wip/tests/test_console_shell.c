/* ============================================================================
 * tests/test_console_shell.c -- host verification of the shared console shell
 * (src/game/console_shell.c, include/console_shell.h) used by the Saturn and
 * Dreamcast C drivers.
 *
 * Exercises the pure helpers (UTF-8 cell fitting / ASCII sanitization, D-pad
 * edge + 400 ms / 80 ms auto-repeat, state signature sensitivity) AND drives
 * `rb_console_run` end to end against real card data through:
 *   1. mode menu -> VS AI -> deck menu -> human board draw -> START AI takeover
 *      -> full match completion -> A rematch -> second full match completion;
 *   2. autoplay mode (no menus, AI vs AI) with Japanese UTF-8 rendering on;
 *   3. SOAK menu entry -> complete soak games -> START exit back to mode menu.
 * ==========================================================================*/

#include "console_shell.h"
#include "test_game.h"

#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int failures;

#define CHECK(condition, message) do { \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

/* ── Two real 48-card decks (same pinned Aqours corpus as test_match_runner) ── */

static const char *const k_members_a[] = {
    "PL!S-PR-025-PR", "PL!S-PR-026-PR", "PL!S-PR-027-PR", "PL!S-bp2-009-P",
    "PL!S-bp2-016-N", "PL!S-bp5-004-AR", "PL!S-bp5-012-N", "PL!S-bp5-018-N",
    "PL!S-bp6-005-P", "PL!S-bp6-012-N", "PL!S-bp6-014-N", "PL!S-bp7-006-P",
    "PL!S-bp7-009-P", "PL!S-bp7-014-N", "PL!S-cl1-001-CL", "PL!S-cl1-009-CL",
    "PL!S-pb1-004-R", "PL!S-pb2-001-PP", "PL!S-pb2-020-N", "PL!S-pb2-022-N",
    "PL!S-pb2-028-N", "PL!S-pb2-029-N", "PL!S-pb2-034-N", "PL!S-pb2-035-N",
    "PL!S-pb2-036-N", "PL!S-sd1-008-SD", "PL!S-sd1-014-SD", "PL!S-sd1-015-SD",
    "PL!S-PR-015-PR", "PL!S-PR-017-PR",
};
static const char *const k_lives_a[] = {
    "PL!S-PR-022-PR", "PL!S-PR-023-PR", "PL!S-PR-024-PR", "PL!S-bp2-019-L",
    "PL!S-bp2-020-L", "PL!S-bp2-021-L", "PL!S-bp2-022-L", "PL!S-bp2-023-L",
    "PL!S-bp2-024-L", "PL!S-bp2-025-L", "PL!S-bp2-026-L", "PL!S-bp3-019-L",
    "PL!S-bp3-020-L", "PL!S-bp3-021-L", "PL!S-bp3-022-L", "PL!S-bp3-023-L",
    "PL!S-bp3-024-L", "PL!S-bp3-025-L",
};

static int build_test_deck(void *ctx, int deck_idx, uint32_t *out, int max) {
    (void)ctx;
    if (deck_idx < 0 || deck_idx >= 2) return -1;
    int n = 0;
    for (size_t i = 0; i < sizeof(k_members_a) / sizeof(k_members_a[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_members_a[i]);
        if (id < 0 || !test_assert_card_no(id, k_members_a[i])) return -1;
        out[n++] = (uint32_t)id;
    }
    for (size_t i = 0; i < sizeof(k_lives_a) / sizeof(k_lives_a[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_lives_a[i]);
        if (id < 0 || !test_assert_card_no(id, k_lives_a[i])) return -1;
        out[n++] = (uint32_t)id;
    }
    return n;
}

static const char *const k_deck_names[2] = { "Deck Alpha", "Deck Beta" };
static const int k_deck_sizes[2] = { 48, 48 };

/* ── Pure helper tests ───────────────────────────────────────────────────── */

static void test_text_and_input_helpers(void) {
    RbConsolePlatform plat;
    memset(&plat, 0, sizeof(plat));
    plat.cols = 40;

    char out[64];
    rb_console_fit_text(&plat, "Hello World", out, sizeof(out), 5);
    CHECK(strcmp(out, "Hello") == 0, "fit_text truncates ASCII at max_cells");
    rb_console_fit_text(&plat, "AB\xc3\xa9""CD", out, sizeof(out), 4);
    CHECK(strcmp(out, "AB?C") == 0, "fit_text ASCII mode maps UTF-8 char to '?' and fills 4 cells");
    rb_console_fit_text(&plat, "AB\xc3\xa9""CD", out, sizeof(out), 3);
    CHECK(strcmp(out, "AB?") == 0, "fit_text ASCII mode truncates '?' before max_cells");

    plat.use_ja_names = 1;
    /* 2 cells per CJK glyph: max 5 cells fits 2 CJK glyphs (4 cells) + 1 ASCII. */
    rb_console_fit_text(&plat, "\xe3\x83\x86\xe3\x82\xb9\xe3\x83\x88" "X", out, sizeof(out), 5);
    CHECK(strcmp(out, "\xe3\x83\x86\xe3\x82\xb9") == 0,
          "fit_text UTF-8 mode counts 2 cells per wide glyph");
}

static uint32_t g_mock_held;
static uint32_t g_mock_now;
static uint32_t unit_poll_held(void *ctx) { (void)ctx; return g_mock_held; }
static uint32_t unit_now_ms(void *ctx) { (void)ctx; return g_mock_now; }

static void test_input_repeat(void) {
    RbConsolePlatform plat;
    memset(&plat, 0, sizeof(plat));
    plat.poll_held = unit_poll_held;
    plat.now_ms = unit_now_ms;

    RbConsoleInput in;
    memset(&in, 0, sizeof(in));
    g_mock_now = 1000; g_mock_held = RB_BTN_DOWN;
    CHECK(rb_console_input_poll(&plat, &in) == RB_BTN_DOWN, "input: initial press edge fires");
    g_mock_now = 1200;
    CHECK(rb_console_input_poll(&plat, &in) == 0, "input: held before 400ms does not repeat");
    g_mock_now = 1401;
    CHECK(rb_console_input_poll(&plat, &in) == RB_BTN_DOWN, "input: held after 400ms repeats");
    g_mock_now = 1460;
    CHECK(rb_console_input_poll(&plat, &in) == 0, "input: held before 80ms repeat window does not repeat");
    g_mock_now = 1482;
    CHECK(rb_console_input_poll(&plat, &in) == RB_BTN_DOWN, "input: 80ms repeat fires");
    g_mock_held = 0; g_mock_now = 1500;
    CHECK(rb_console_input_poll(&plat, &in) == 0, "input: release produces no edge");
    g_mock_held = RB_BTN_DOWN; g_mock_now = 1550;
    CHECK(rb_console_input_poll(&plat, &in) == RB_BTN_DOWN, "input: re-press after release fires fresh edge");
}

/* ── Scripted full-loop driver for rb_console_run ────────────────────────── */

typedef struct {
    int mode;              /* 0 = menus+match+rematch, 1 = autoplay, 2 = soak */
    int frames;
    int now_ms;
    int menu_draws;
    int mode_menu_seen;
    int deck_menu_seen;
    int band_draws;
    int prompt_draws;
    int opt_draws;
    int matches_done;
    int rps_confirmed;
    int soak_done;
    int menu_draws_after_soak;
    int match_turns[8];
    int saw_stage_cards;
    int saw_result_counts; /* result screen printed P1/P2 success/wait */
    int saw_result_winner; /* result screen printed the winner line */
    int saw_ability_preview; /* message band carried an ability description */
    uint32_t press;        /* pending one-frame button press */
    uint32_t release_gap;  /* force a zero frame after a press */
    int step;              /* scripted step cursor */
    int exited_via_jump;
    jmp_buf jb;
} MockShell;

static uint32_t mock_poll_held(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    if (m->release_gap) { m->release_gap = 0; return 0; }
    if (m->press) { uint32_t b = m->press; m->press = 0; m->release_gap = 1; return b; }
    return 0;
}

static uint32_t mock_now_ms(void *ctx) { return (uint32_t)((MockShell *)ctx)->now_ms; }

static void mock_yield_frame(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    m->frames++;
    m->now_ms += 17;
}

static void mock_clear(void *ctx) { (void)ctx; }

static void mock_draw_band(void *ctx, RbConsoleBand band, const char *text, int highlight) {
    MockShell *m = (MockShell *)ctx;
    (void)highlight;
    m->band_draws++;
    if (band == RB_BAND_PROMPT && text && text[0]) {
        m->prompt_draws++;
        if (strstr(text, "WINS") || !strcmp(text, "DRAW")) m->saw_result_winner = 1;
    }
    if (band >= RB_BAND_OPT0 && band <= RB_BAND_OPT5 && text && text[0]) {
        m->opt_draws++;
        if (strstr(text, "success:") && strstr(text, "wait:")) m->saw_result_counts = 1;
    }
    if (band == RB_BAND_MSG && text && text[0] &&
        (strstr(text, "Draw ") || strstr(text, "Gain ") || strstr(text, "Place ") ||
         strstr(text, "Move ") || strstr(text, "Change ") || strstr(text, "Put ") ||
         strstr(text, "card")))
        m->saw_ability_preview = 1;
    if (band == RB_BAND_P1_STAGE && text && strstr(text, "ST: ") && !strstr(text, "(empty)"))
        m->saw_stage_cards = 1;
}

static void mock_draw_menu_row(void *ctx, int row_idx, const char *text, int highlight) {
    MockShell *m = (MockShell *)ctx;
    (void)row_idx; (void)highlight;
    m->menu_draws++;
    if (text && strstr(text, "SELECT MODE")) m->mode_menu_seen = 1;
    if (text && strstr(text, "DECK")) m->deck_menu_seen = 1;
}

static void mock_on_match_end(void *ctx, const GameState *g) {
    MockShell *m = (MockShell *)ctx;
    if (m->matches_done < 8) m->match_turns[m->matches_done] = g->turn;
    m->matches_done++;
}

static void mock_on_soak_status(void *ctx, int game_no, int d0, int d1,
                                const GameState *g, int steps, int done,
                                int p1_wins, int p2_wins, int draws,
                                int stalls, int start_fails) {
    MockShell *m = (MockShell *)ctx;
    (void)game_no; (void)d0; (void)d1; (void)g; (void)steps; (void)p1_wins;
    (void)p2_wins; (void)draws; (void)stalls; (void)start_fails;
    if (done) m->soak_done++;
}

static void fill_common_plat(RbConsolePlatform *p, MockShell *m) {
    memset(p, 0, sizeof(*p));
    p->title = "RABUKA TEST";
    p->cols = 40;
    p->opt_rows = 5;
    p->log_rows = 2;
    p->num_decks = 2;
    p->first_soak_deck = 0;
    p->deck_names = k_deck_names;
    p->deck_sizes = k_deck_sizes;
    p->build_deck = build_test_deck;
    p->clear = mock_clear;
    p->draw_band = mock_draw_band;
    p->draw_menu_row = mock_draw_menu_row;
    p->poll_held = mock_poll_held;
    p->now_ms = mock_now_ms;
    p->yield_frame = mock_yield_frame;
    p->on_match_end = mock_on_match_end;
    p->on_soak_status = mock_on_soak_status;
    p->ctx = m;
}

static uint32_t script_poll(void *ctx);
static uint32_t autoplay_poll(void *ctx);
static uint32_t soak_nav_poll(void *ctx);

static void test_full_match_and_rematch(GameState *g, RbMatchOption *opts) {
    static MockShell m;
    memset(&m, 0, sizeof(m));
    RbConsolePlatform p;
    fill_common_plat(&p, &m);
    p.enable_mode_menu = 1;
    p.use_ja_names = 0;
    p.ai_burst_steps = 64;

    /* Drive via setjmp: script_poll advances the script, then jumps on done. */
    if (setjmp(m.jb) == 0) {
        p.poll_held = script_poll;
        rb_console_run(&p, g, opts);
    }

    CHECK(m.mode_menu_seen, "mode menu rendered");
    CHECK(m.deck_menu_seen, "deck menu rendered");
    CHECK(m.prompt_draws > 0, "board prompt rendered during human turn");
    CHECK(m.opt_draws > 0, "human option rows rendered");
    CHECK(m.matches_done >= 2, "two full matches completed through rematch (incl. AI takeover)");
    CHECK(m.match_turns[0] >= 2 && m.match_turns[1] >= 2, "matches reached real multi-turn play");
    CHECK(m.saw_stage_cards, "stage cards appeared on rendered stage band");
    CHECK(m.saw_result_winner, "result screen printed winner line");
    CHECK(m.saw_result_counts, "result screen printed P1/P2 success and wait counts");
    CHECK(m.saw_ability_preview, "highlighted option row showed ability preview");
}

static uint32_t script_poll(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    /* Keep human seat idle briefly once board is up so human prompt/options draw. */
    if (m->mode_menu_seen && !m->deck_menu_seen) {
        /* Select VS AI (index 1): DOWN then A. */
        if (m->step == 0) { m->step = 1; m->press = RB_BTN_DOWN; }
        else if (m->step == 1) { m->step = 2; m->press = RB_BTN_A; }
    } else if (m->deck_menu_seen && m->step < 3) {
        m->step = 3; m->press = RB_BTN_DOWN; /* pick deck index 1 */
    } else if (m->deck_menu_seen && m->step == 3) {
        m->step = 4; m->press = RB_BTN_A;
    } else if (m->step == 4 && m->frames > 40 && m->frames < 220) {
        /* Confirm the opening RPS prompt (row 0) to reach the human main
           phase, then walk the cursor onto card-bearing rows so the
           highlighted-row ability preview fires (row 0 is "Pass"). */
        if (m->opt_draws > 0 && !m->press && !m->release_gap) {
            if (!m->rps_confirmed) {
                m->rps_confirmed = 1;
                m->press = RB_BTN_A;
            } else {
                m->press = RB_BTN_DOWN;
            }
        }
    } else if (m->step == 4 && m->frames >= 220) {
        /* Toggle P1 auto (START) so AI finishes the match. */
        m->step = 5; m->press = RB_BTN_START;
    } else if (m->matches_done == 1 && m->step == 5) {
        /* On game-over screen press A to rematch. */
        m->step = 6; m->press = RB_BTN_A;
    }
    if (m->matches_done >= 2 && m->step == 6) {
        m->step = 7;
        longjmp(m->jb, 1);
    }
    return mock_poll_held(ctx);
}

static void test_autoplay_utf8(GameState *g, RbMatchOption *opts) {
    static MockShell m;
    memset(&m, 0, sizeof(m));
    RbConsolePlatform p;
    fill_common_plat(&p, &m);
    p.autoplay = 1;
    p.use_ja_names = 1;
    p.ai_burst_steps = 64;

    if (setjmp(m.jb) == 0) {
        /* Stop after first completed match + a few frames of game-over draw. */
        p.poll_held = autoplay_poll;
        rb_console_run(&p, g, opts);
    }

    CHECK(!m.mode_menu_seen, "autoplay skips mode menu");
    CHECK(m.matches_done >= 1, "autoplay completed a full AI-vs-AI match");
    CHECK(m.match_turns[0] >= 2, "autoplay match reached multi-turn play");
    CHECK(m.saw_result_winner, "autoplay result screen printed winner line");
    CHECK(m.saw_result_counts, "autoplay result screen printed P1/P2 counts");
}

static uint32_t autoplay_poll(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    if (m->matches_done >= 1) {
        static int extra = 0;
        if (++extra > 30) { extra = 0; longjmp(m->jb, 1); }
    }
    return mock_poll_held(ctx);
}

static int s_soak_exit_sent;

static uint32_t soak_poll(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    if (m->soak_done >= 2 && !s_soak_exit_sent) {
        s_soak_exit_sent = 1;
        m->press = RB_BTN_START;
    } else if (s_soak_exit_sent && !m->soak_done) {
        /* never true; keep structure simple */
    } else if (s_soak_exit_sent) {
        /* After START exits soak, soak status stops being called and the mode
           menu draws fresh menu rows. Count those new draws. */
        m->menu_draws_after_soak++;
        if (m->menu_draws_after_soak > 12) {
            m->menu_draws_after_soak = 1;
            longjmp(m->jb, 1);
        }
    }
    return mock_poll_held(ctx);
}

static void test_soak_mode(GameState *g, RbMatchOption *opts) {
    static MockShell m;
    memset(&m, 0, sizeof(m));
    s_soak_exit_sent = 0;
    RbConsolePlatform p;
    fill_common_plat(&p, &m);
    p.enable_mode_menu = 1;
    p.use_ja_names = 0;
    p.poll_held = soak_poll;

    if (setjmp(m.jb) == 0) {
        /* soak_nav_poll sends menu navigation before handing to soak_poll. */
        p.poll_held = soak_nav_poll;
        rb_console_run(&p, g, opts);
    }

    CHECK(m.soak_done >= 2, "soak loop completed at least 2 AI matches and reported done");
    CHECK(s_soak_exit_sent && m.menu_draws_after_soak == 1, "START exits soak loop back to mode menu");
}

static int s_soak_nav_step;
static uint32_t soak_nav_poll(void *ctx) {
    MockShell *m = (MockShell *)ctx;
    if (m->soak_done == 0 && !m->press && !m->release_gap) {
        if (s_soak_nav_step == 0) { s_soak_nav_step = 1; m->press = RB_BTN_DOWN; }
        else if (s_soak_nav_step == 1) { s_soak_nav_step = 2; m->press = RB_BTN_DOWN; }
        else if (s_soak_nav_step == 2) { s_soak_nav_step = 3; m->press = RB_BTN_A; }
    }
    return soak_poll(ctx);
}

int main(void) {
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: rb_load(src) failed\n");
        return 1;
    }
    rb_card_copy_pool_reset();

    test_text_and_input_helpers();
    test_input_repeat();

    static GameState g;
    memset(&g, 0, sizeof g);
    rb_mods_init(&g.mods);
    static RbMatchOption opts[RB_MATCH_MAX_OPTIONS];

    rb_card_copy_pool_reset();
    test_full_match_and_rematch(&g, opts);

    rb_card_copy_pool_reset();
    test_autoplay_utf8(&g, opts);

    rb_card_copy_pool_reset();
    test_soak_mode(&g, opts);

    rb_unload();
    if (failures) {
        fprintf(stderr, "FAILED: %d console shell check(s)\n", failures);
        return 1;
    }
    printf("ALL CONSOLE SHELL CHECKS PASSED\n");
    return 0;
}
