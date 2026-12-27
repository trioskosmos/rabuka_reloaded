#include "rabuka_internal.h"
/* ============================================================================
 * console_shell.c -- Shared platform-neutral console shell for C ports
 *                    (Sega Saturn, Sega Dreamcast, and future consoles).
 * ==========================================================================*/
#include "console_shell.h"

#include <stdio.h>
#include <string.h>

/* ── text helpers ────────────────────────────────────────────────────────── */

static int default_text_width(const RbConsolePlatform *plat, const char *src) {
    if (!src) return 0;
    if (plat && plat->text_width) return plat->text_width(plat->ctx, src);
    const unsigned char *p = (const unsigned char *)src;
    int cells = 0;
    while (*p) {
        unsigned char b = *p;
        if (b < 0x80) { cells += 1; p += 1; }
        else if (b < 0xE0) { cells += 2; p += (p[1] ? 2 : 1); }
        else if (b < 0xF0) { cells += 2; p += (p[1] && p[2] ? 3 : 1); }
        else { cells += 2; p += (p[1] && p[2] && p[3] ? 4 : 1); }
    }
    return cells;
}

void rb_console_fit_text(const RbConsolePlatform *plat, const char *src,
                         char *dst, size_t cap, int max_cells) {
    if (!cap) return;
    dst[0] = '\0';
    if (!src || max_cells <= 0) return;

    const unsigned char *p = (const unsigned char *)src;
    size_t used = 0;
    int cells = 0;

    if (!plat || !plat->use_ja_names) {
        while (*p && used + 1 < cap && cells < max_cells) {
            unsigned char c = (unsigned char)*p;
            if (c >= 32 && c < 127) {
                dst[used++] = (char)c;
                cells++;
            } else if (c >= 0x80) {
                dst[used++] = '?';
                cells++;
                while ((unsigned char)p[1] >= 0x80 && (unsigned char)p[1] < 0xC0) p++;
            }
            p++;
        }
        dst[used] = '\0';
        return;
    }

    while (*p && used + 5 < cap) {
        int n = 1;
        int wide = 0;
        unsigned char b = p[0];
        if (b >= 0xC0 && b < 0xE0) { n = 2; wide = 1; }
        else if (b >= 0xE0 && b < 0xF0) { n = 3; wide = 1; }
        else if (b >= 0xF0) { n = 4; wide = 1; }
        if (cells + (wide ? 2 : 1) > max_cells) break;
        for (int i = 0; i < n && p[i]; i++)
            dst[used++] = (char)p[i];
        dst[used] = '\0';
        cells += wide ? 2 : 1;
        p += n;
    }
}

static void card_label_of(const RbConsolePlatform *plat, int card_index,
                          char *out, size_t cap) {
    Card c;
    out[0] = '\0';
    if (card_index < 0) {
        snprintf(out, cap, "--");
        return;
    }
    if (rb_decode_card_by_index((uint32_t)card_index, &c)) {
        if (plat && plat->use_ja_names && c.name && c.name[0]) {
            rb_console_fit_text(plat, c.name, out, cap, 12);
        } else {
            const char *no = rb_card_string(c.card_no_idx);
            snprintf(out, cap, "%s", (no && no[0]) ? no : "?");
        }
        rb_free_card(&c);
    } else {
        snprintf(out, cap, "#%d", card_index);
    }
}

static void append_card_label(const RbConsolePlatform *plat, char *line,
                              size_t cap, int card_index) {
    char nm[40];
    int used_cells = default_text_width(plat, line);
    size_t used = strlen(line);
    if (used >= cap) return;
    card_label_of(plat, card_index, nm, sizeof(nm));
    if (used_cells + default_text_width(plat, nm) + 1 > plat->cols) return;
    snprintf(line + used, cap - used, " %s", nm);
}

/* ── input with 400 ms / 80 ms D-pad auto-repeat ─────────────────────────── */

uint32_t rb_console_input_poll(const RbConsolePlatform *plat, RbConsoleInput *in) {
    uint32_t cur = plat->poll_held ? plat->poll_held(plat->ctx) : 0;
    uint32_t just = cur & ~in->prev;
    uint32_t now = plat->now_ms ? plat->now_ms(plat->ctx) : 0;
    const uint32_t NAV = RB_BTN_UP | RB_BTN_DOWN | RB_BTN_LEFT | RB_BTN_RIGHT;
    uint32_t nav = cur & NAV;

    in->prev = cur;

    if (!nav) {
        in->held_nav = 0;
    } else if (nav != in->held_nav) {
        in->held_nav = nav;
        in->next_repeat_ms = now + 400u;
    } else if (!(just & nav) && (int32_t)(now - in->next_repeat_ms) >= 0) {
        just |= nav;
        in->next_repeat_ms = now + 80u;
    }
    return just;
}

/* ── state signature ─────────────────────────────────────────────────────── */

unsigned rb_console_state_sig(const GameState *gs) {
    unsigned h = 2166136261u;
#define SIG(v) (h = (h ^ (unsigned)(v)) * 16777619u)
    SIG(gs->turn);
    SIG(gs->phase);
    SIG(gs->active);
    SIG(gs->winner);
    SIG(gs->queue.cur);
    SIG(gs->queue.n_entries);
    SIG(gs->queue.has_pending);
    SIG(gs->queue.pending.kind);
    SIG(gs->queue.pending.count);
    SIG(gs->n_selected_cards);
    for (const char *p = gs->queue.pending.target; p && *p; p++)
        SIG(*p);
    for (int pl = 0; pl < 2; pl++) {
        SIG(gs->p[pl].hand.n);
        SIG(gs->p[pl].deck.n);
        SIG(gs->p[pl].live.n);
        SIG(gs->p[pl].success.n);
        SIG(gs->p[pl].discard.n);
        SIG(gs->p[pl].score);
        SIG(gs->p[pl].energy_active);
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            SIG(gs->p[pl].stage[s] + 2);
            SIG(gs->p[pl].stage_wait[s]);
        }
    }
#undef SIG
    return h;
}

/* ── menus ───────────────────────────────────────────────────────────────── */

static void draw_menu_line(const RbConsolePlatform *plat, int row_idx,
                           const char *text, int highlight) {
    if (plat->draw_menu_row)
        plat->draw_menu_row(plat->ctx, row_idx, text ? text : "", highlight);
}

static int run_mode_menu(const RbConsolePlatform *plat, RbConsoleInput *in) {
    int sel = 0;
    int dirty = 1;
    int cleared = 0;

    for (;;) {
        if (dirty) {
            if ((!cleared || plat->clear_on_redraw) && plat->clear) {
                plat->clear(plat->ctx);
                cleared = 1;
            }
            draw_menu_line(plat, 0, plat->title ? plat->title : "RABUKA", 0);
            draw_menu_line(plat, 1,
                plat->use_ja_names ? "SELECT MODE / モード選択" : "SELECT MODE", 0);
            draw_menu_line(plat, 2, sel == 0 ? "> PVP (Control P1 & P2)" : "  PVP (Control P1 & P2)", sel == 0);
            draw_menu_line(plat, 3, sel == 1 ? "> VS AI (P1 vs CPU)"     : "  VS AI (P1 vs CPU)",     sel == 1);
            draw_menu_line(plat, 4, sel == 2 ? "> SOAK (AI Loop Test)"   : "  SOAK (AI Loop Test)",   sel == 2);
            draw_menu_line(plat, 8, "D-PAD select  A/ANY ok", 0);
            dirty = 0;
        }
        uint32_t just = rb_console_input_poll(plat, in);
        if (just & RB_BTN_UP)   { sel = (sel + 2) % 3; dirty = 1; }
        if (just & RB_BTN_DOWN) { sel = (sel + 1) % 3; dirty = 1; }
        if (just & (RB_BTN_A | RB_BTN_ANY)) {
            if (sel == 0) return 1; /* PVP */
            if (sel == 1) return 0; /* VS AI */
            return 2;               /* SOAK */
        }
        if (plat->yield_frame) plat->yield_frame(plat->ctx);
    }
}

static int run_deck_menu(const RbConsolePlatform *plat, RbConsoleInput *in,
                         const char *title) {
    int sel = 0;
    int dirty = 1;
    int last_page = -1;
    int page_rows = plat->opt_rows > 0 ? plat->opt_rows : 5;
    if (page_rows > RB_CONSOLE_MAX_OPT_ROWS) page_rows = RB_CONSOLE_MAX_OPT_ROWS;
    int n_decks = plat->num_decks > 0 ? plat->num_decks : 1;

    for (;;) {
        if (dirty) {
            int page = sel / page_rows;
            int start = page * page_rows;
            int end = start + page_rows;
            if (end > n_decks) end = n_decks;

            if ((page != last_page || plat->clear_on_redraw) && plat->clear) {
                plat->clear(plat->ctx);
                last_page = page;
            }
            draw_menu_line(plat, 0, plat->title ? plat->title : "RABUKA", 0);
            draw_menu_line(plat, 1, title ? title : "SELECT YOUR DECK", 0);
            for (int i = start; i < end; i++) {
                char line[160];
                snprintf(line, sizeof(line), "%c %s  (%d)",
                         i == sel ? '>' : ' ',
                         plat->deck_names[i],
                         plat->deck_sizes[i]);
                draw_menu_line(plat, 2 + (i - start), line, i == sel);
            }
            if (n_decks > page_rows) {
                char line[32];
                snprintf(line, sizeof(line), "page %d/%d",
                         page + 1, (n_decks + page_rows - 1) / page_rows);
                draw_menu_line(plat, 2 + page_rows, line, 0);
            }
            draw_menu_line(plat, 8, "D-PAD select  A/ANY start", 0);
            dirty = 0;
        }
        uint32_t just = rb_console_input_poll(plat, in);
        if (just & RB_BTN_UP)   { sel = (sel + n_decks - 1) % n_decks; dirty = 1; }
        if (just & RB_BTN_DOWN) { sel = (sel + 1) % n_decks; dirty = 1; }
        if (just & (RB_BTN_A | RB_BTN_ANY)) return sel;
        if (plat->yield_frame) plat->yield_frame(plat->ctx);
    }
}

/* ── board rendering ─────────────────────────────────────────────────────── */

static void draw_band(const RbConsolePlatform *plat, RbConsoleBand band,
                      const char *text, int highlight) {
    if (plat->draw_band)
        plat->draw_band(plat->ctx, band, text ? text : "", highlight);
}

static void draw_player(const RbConsolePlatform *plat, RbConsoleBand stat_band,
                        RbConsoleBand stage_band, int pl, const GameState *gs) {
    char line[160];
    char st[160];
    const RbPlayer *P = &gs->p[pl];
    int onstage = 0;

    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (P->stage[i] >= 0) onstage++;

    snprintf(line, sizeof(line),
             "P%d E%-2d H%-2d D%-2d S%d L%-2d W%-2d HE%-2d SC%-3d LF%d",
             pl + 1, P->energy_active, P->hand.n, P->deck.n, onstage,
             P->live.n, P->discard.n,
             P->hearts[RB_HEART_PINK] + P->hearts[RB_HEART_YELLOW] +
             P->hearts[RB_HEART_BLUE] + P->hearts[RB_HEART_RED] +
             P->hearts[RB_HEART_GREEN] + P->hearts[RB_HEART_PURPLE],
             P->score, P->life);
    draw_band(plat, stat_band, line, 0);

    snprintf(st, sizeof(st), "ST:");
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (P->stage[i] >= 0)
            append_card_label(plat, st, sizeof(st), P->stage[i]);
    if (strcmp(st, "ST:") == 0)
        snprintf(st + 3, sizeof(st) - 3, " (empty)");
    draw_band(plat, stage_band, st, 0);
}

/* One-line English ability preview for the highlighted option row, mirroring
 * Rust's choice_renderer.rs:288-297 ("first wrapped line of the selected card's
 * ability") and menu.rs menu_select_detailed. Uses rb_desc_effect_en on the
 * card's first ability (or the row's ability_index for UseAbility rows), so it
 * is ASCII-clean and costs one decode per cursor move, not per frame. Draws
 * into RB_BAND_MSG, which is idle during normal play. */
static void draw_option_preview(const RbConsolePlatform *plat, const GameState *g,
                                const RbMatchOption *o, int n_opts, int sel) {
#if RB_FEAT_DESC_TEXT
    if (!plat || !g || !o || n_opts <= 0 || sel < 0 || sel >= n_opts) return;
    int cid = rb_match_option_card_id(g, &o[sel]);
    if (cid < 0) return;
    int ab_idx = (o[sel].kind == 0 && o[sel].has_ability_index &&
                  o[sel].ability_index >= 0) ? o[sel].ability_index : 0;
    Ability ab;
    memset(&ab, 0, sizeof(ab));
    if (!rb_decode_card_ability((uint32_t)cid, ab_idx, &ab)) return;
    char *en = ab.effect ? rb_desc_effect_en(ab.effect) : NULL;
    const char *src = (en && en[0]) ? en : ab.full_text;
    if (src && src[0]) {
        int cols = plat->cols > 0 ? plat->cols : 40;
        if (cols > 80) cols = 80;
        char line[192];
        rb_console_fit_text(plat, src, line, sizeof(line), cols);
        if (line[0]) draw_band(plat, RB_BAND_MSG, line, 0);
    }
    rb_desc_free(en);
    rb_free_ability(&ab);
#else
    (void)plat; (void)g; (void)o; (void)n_opts; (void)sel;
#endif
}

/* Redraw only the option rows and page counter (fast path for UP/DOWN cursor). */
static void draw_options_only(const RbConsolePlatform *plat, const GameState *g,
                              const RbMatchOption *o, int n_opts, int sel) {
    char line[192];
    int cols = plat->cols > 0 ? plat->cols : 40;
    int opt_rows = plat->opt_rows > 0 ? plat->opt_rows : 5;
    int row;
    if (opt_rows > RB_CONSOLE_MAX_OPT_ROWS) opt_rows = RB_CONSOLE_MAX_OPT_ROWS;
    if (cols > 80) cols = 80;
    if (n_opts <= 0) return;
    int page = sel / opt_rows;
    int start = page * opt_rows;
    int end = start + opt_rows;
    if (end > n_opts) end = n_opts;
    for (row = 0; row < opt_rows && start + row < end; row++) {
        int i = start + row;
        char lbl[160];
        rb_console_fit_text(plat, o[i].label, lbl, sizeof(lbl), cols - 4);
        snprintf(line, sizeof(line), "%c%-2d %s",
                 i == sel ? '>' : ' ', i, lbl);
        draw_band(plat, (RbConsoleBand)(RB_BAND_OPT0 + row), line, i == sel);
    }
    for (; row < opt_rows; row++)
        draw_band(plat, (RbConsoleBand)(RB_BAND_OPT0 + row), "", 0);
    if (n_opts > opt_rows) {
        snprintf(line, sizeof(line), " page %d/%d", page + 1,
                 (n_opts + opt_rows - 1) / opt_rows);
        draw_band(plat, RB_BAND_PAGE, line, 0);
    } else {
        draw_band(plat, RB_BAND_PAGE, "", 0);
    }
    draw_option_preview(plat, g, o, n_opts, sel);
}

static void draw_screen(const RbConsolePlatform *plat, const GameState *gs,
                        const RbMatchOption *o, int n_opts, int sel,
                        int ai_p1, int pvp, int ai_busy) {
    char line[192];
    char sep[84];
    int cols = plat->cols > 0 ? plat->cols : 40;
    int opt_rows = plat->opt_rows > 0 ? plat->opt_rows : 5;
    int log_rows = plat->log_rows > 0 ? plat->log_rows : 2;
    int seat = rb_match_decision_seat(gs);
    int row;

    if (opt_rows > RB_CONSOLE_MAX_OPT_ROWS) opt_rows = RB_CONSOLE_MAX_OPT_ROWS;
    if (log_rows > RB_CONSOLE_MAX_LOG_ROWS) log_rows = RB_CONSOLE_MAX_LOG_ROWS;
    if (cols > 80) cols = 80;

    if (plat->clear_on_redraw && plat->clear)
        plat->clear(plat->ctx);

    memset(sep, '-', (size_t)cols);
    sep[cols] = '\0';

    snprintf(line, sizeof(line), "T%-2d %s %-11.11s %s",
             gs->turn,
             seat == 0 ? "P1" : (seat == 1 ? "P2" : "--"),
             rb_phase_name(gs->phase),
             ai_p1 ? "[AI]" : (pvp ? "[2P]" : "    "));
    draw_band(plat, RB_BAND_HEADER, line, 0);

    draw_player(plat, RB_BAND_P1, RB_BAND_P1_STAGE, 0, gs);
    draw_player(plat, RB_BAND_P2, RB_BAND_P2_STAGE, 1, gs);
    draw_band(plat, RB_BAND_SEP1, sep, 0);

    {
        int first = gs->n_rule_log > log_rows ? gs->n_rule_log - log_rows : 0;
        for (row = 0; row < log_rows; row++) {
            int idx = first + row;
            if (idx < gs->n_rule_log)
                rb_console_fit_text(plat, gs->rule_log[idx], line, sizeof(line), cols);
            else
                line[0] = '\0';
            draw_band(plat, (RbConsoleBand)(RB_BAND_LOG0 + row), line, 0);
        }
    }
    draw_band(plat, RB_BAND_SEP2, sep, 0);

    rb_console_fit_text(plat, rb_match_prompt(gs), line, sizeof(line), cols);
    draw_band(plat, RB_BAND_PROMPT, line, 0);

    draw_band(plat, RB_BAND_MSG, "", 0);
    draw_option_preview(plat, gs, o, n_opts, sel);

    if (n_opts <= 0) {
        draw_band(plat, RB_BAND_OPT0,
                  ai_busy ? " AI THINKING..." : " (no options - advancing)", 0);
        for (row = 1; row < opt_rows; row++)
            draw_band(plat, (RbConsoleBand)(RB_BAND_OPT0 + row), "", 0);
        draw_band(plat, RB_BAND_PAGE, "", 0);
    } else {
        int page = sel / opt_rows;
        int start = page * opt_rows;
        int end = start + opt_rows;
        if (end > n_opts) end = n_opts;
        for (row = 0; row < opt_rows && start + row < end; row++) {
            int i = start + row;
            char lbl[160];
            rb_console_fit_text(plat, o[i].label, lbl, sizeof(lbl), cols - 4);
            snprintf(line, sizeof(line), "%c%-2d %s",
                     i == sel ? '>' : ' ', i, lbl);
            draw_band(plat, (RbConsoleBand)(RB_BAND_OPT0 + row), line, i == sel);
        }
        for (; row < opt_rows; row++)
            draw_band(plat, (RbConsoleBand)(RB_BAND_OPT0 + row), "", 0);
        if (n_opts > opt_rows) {
            snprintf(line, sizeof(line), " page %d/%d", page + 1,
                     (n_opts + opt_rows - 1) / opt_rows);
            draw_band(plat, RB_BAND_PAGE, line, 0);
        } else {
            draw_band(plat, RB_BAND_PAGE, "", 0);
        }
    }

    if (n_opts > 0) {
        snprintf(line, sizeof(line), " UP/DOWN  A ok  B skip  START %s",
                 ai_p1 ? "manual" : "auto");
    } else {
        char extra[48];
        extra[0] = '\0';
        if (plat->on_footer_extra)
            plat->on_footer_extra(plat->ctx, gs, extra, sizeof(extra));
        snprintf(line, sizeof(line), "T%d %s %s", gs->turn, extra,
                 rb_match_finished(gs) ? "GAME OVER" : "");
    }
    draw_band(plat, RB_BAND_FOOT, line, 0);
}

/* Result screen, mirroring Rust's menu.rs:182 show_result: the winner enum
 * (FirstAttackerWins / SecondAttackerWins / Draw) plus each player's success
 * and waitroom counts. Reuses the prompt/option/msg bands that are idle once
 * the match is finished, so no platform driver needs a new band. */
static void draw_result(const RbConsolePlatform *plat, const GameState *g,
                        int ai_p1, int pvp) {
    char line[192];
    int cols = plat->cols > 0 ? plat->cols : 40;
    if (cols > 80) cols = 80;

    draw_screen(plat, g, NULL, 0, 0, ai_p1, pvp, 0);

    const char *result;
    if (g->winner == 2)
        result = "DRAW";
    else if (g->winner == 0)
        result = (g->first_attacker == 0) ? "P1 WINS (FIRST ATTACKER)"
                                          : "P1 WINS (SECOND ATTACKER)";
    else if (g->winner == 1)
        result = (g->first_attacker == 1) ? "P2 WINS (FIRST ATTACKER)"
                                          : "P2 WINS (SECOND ATTACKER)";
    else
        result = "GAME OVER";
    rb_console_fit_text(plat, result, line, sizeof(line), cols);
    draw_band(plat, RB_BAND_PROMPT, line, 0);

    snprintf(line, sizeof(line), "P1 success:%d wait:%d",
             g->p[0].success.n, g->p[0].discard.n);
    draw_band(plat, RB_BAND_OPT0, line, 0);
    snprintf(line, sizeof(line), "P2 success:%d wait:%d",
             g->p[1].success.n, g->p[1].discard.n);
    draw_band(plat, RB_BAND_OPT1, line, 0);
    draw_band(plat, RB_BAND_MSG, " A: new match  B: change decks", 0);
}

/* ── AI soak loop ────────────────────────────────────────────────────────── */

/* Shared deck build buffer (off-stack for 64 KB WRAM targets). */
static uint32_t s_shell_decks[2][RB_CONSOLE_DECK_CAP];

static void run_soak_loop(const RbConsolePlatform *plat, RbConsoleInput *in,
                          GameState *g) {
    uint32_t (*decks)[RB_CONSOLE_DECK_CAP] = s_shell_decks;
    int deck_n[2];
    int game_no = 0;
    int p1_wins = 0, p2_wins = 0, draws = 0, stalls = 0, start_fails = 0;
    int first_real = plat->first_soak_deck;
    if (first_real < 0 || first_real >= plat->num_decks) first_real = 0;
    int n_real = plat->num_decks - first_real;
    if (n_real <= 0) n_real = 1;

    if (plat->clear) plat->clear(plat->ctx);

    for (;;) {
        int d0_idx = first_real + (game_no % n_real);
        int d1_idx = first_real + ((game_no + 1 + (game_no / n_real)) % n_real);
        int steps = 0;
        int stall_cnt = 0;
        uint32_t seed = 0x1000u + (uint32_t)game_no * 0x1F3Du;

        game_no++;
        deck_n[0] = plat->build_deck(plat->ctx, d0_idx, decks[0], RB_CONSOLE_DECK_CAP);
        deck_n[1] = plat->build_deck(plat->ctx, d1_idx, decks[1], RB_CONSOLE_DECK_CAP);
        /* rb_match_start -> rb_game_init memsets g; release the previous
           match's heap trees first so the soak loop stays flat in RAM. */
        rb_game_destroy(g);
        rb_seed(seed);
        rb_card_copy_pool_reset();
        if (deck_n[0] <= 0 || deck_n[1] <= 0 ||
            rb_match_start(g, decks[0], deck_n[0], decks[1], deck_n[1]) != 0) {
            start_fails++;
            continue;
        }

        while (!rb_match_finished(g) && steps < 4000) {
            unsigned before = rb_console_state_sig(g);
            int took = rb_match_run_ai_seat(g, -1, 4);
            steps += took > 0 ? took : 1;
            if (rb_console_state_sig(g) == before) {
                if (++stall_cnt > 12) {
                    stalls++;
                    break;
                }
            } else {
                stall_cnt = 0;
            }
            if (plat->on_soak_status)
                plat->on_soak_status(plat->ctx, game_no, d0_idx, d1_idx, g,
                                     steps, 0, p1_wins, p2_wins, draws,
                                     stalls, start_fails);
            if (plat->yield_frame) plat->yield_frame(plat->ctx);
            if (rb_console_input_poll(plat, in) & RB_BTN_START) return;
        }

        if (rb_match_finished(g)) {
            if (g->winner == 0) p1_wins++;
            else if (g->winner == 1) p2_wins++;
            else draws++;
        } else if (steps >= 4000) {
            stalls++;
        }

        if (plat->on_soak_status)
            plat->on_soak_status(plat->ctx, game_no, d0_idx, d1_idx, g,
                                 steps, 1, p1_wins, p2_wins, draws,
                                 stalls, start_fails);
        if (plat->yield_frame) plat->yield_frame(plat->ctx);
        if (rb_console_input_poll(plat, in) & RB_BTN_START) return;
    }
}

/* ── main console match lifecycle ────────────────────────────────────────── */

static void select_mode_and_decks(const RbConsolePlatform *plat,
                                  RbConsoleInput *in, GameState *g,
                                  int *pvp, int *chosen, int *chosen2) {
    if (plat->autoplay) {
        *pvp = 0;
        *chosen = 0;
        *chosen2 = plat->num_decks > 1 ? 1 : 0;
        return;
    }
    if (plat->enable_mode_menu) {
        for (;;) {
            int mode = run_mode_menu(plat, in);
            if (mode == 2) {
                run_soak_loop(plat, in, g);
                continue;
            }
            *pvp = (mode == 1);
            break;
        }
    } else {
        *pvp = 0;
    }
    *chosen = run_deck_menu(plat, in,
        *pvp ? (plat->use_ja_names ? "P1 DECK / P1デッキ選択" : "P1 DECK")
             : (plat->use_ja_names ? "SELECT YOUR DECK / デッキ選択" : "SELECT YOUR DECK"));
    *chosen2 = *pvp
        ? run_deck_menu(plat, in,
            plat->use_ja_names ? "P2 DECK / P2デッキ選択" : "P2 DECK")
        : (*chosen + 1) % (plat->num_decks > 0 ? plat->num_decks : 1);
}

void rb_console_run(const RbConsolePlatform *plat, GameState *g,
                    RbMatchOption *opts) {
    RbConsoleInput in;
    uint32_t (*decks)[RB_CONSOLE_DECK_CAP] = s_shell_decks;
    int deck_n[2];
    int pvp = 0;
    int ai_p1 = plat->autoplay ? 1 : 0;
    int chosen = 0, chosen2 = 0;
    int sel = 0;
    int dirty = 1;
    int ai_busy = 0;
    int ai_stall = 0, ai_force = 0;
    int auto_stall = 0, auto_force = 0;
    int human_stall = 0;
    int n_opts = 0;
    int done_notified = 0;
    uint32_t seed = 0x1234u;
    int ai_burst = plat->ai_burst_steps > 0 ? plat->ai_burst_steps : 64;

    memset(&in, 0, sizeof(in));
    rb_match_set_scratch(opts, RB_MATCH_MAX_OPTIONS);

    select_mode_and_decks(plat, &in, g, &pvp, &chosen, &chosen2);

    if (plat->clear) plat->clear(plat->ctx);
    draw_band(plat, RB_BAND_HEADER, plat->title ? plat->title : "RABUKA", 0);
    draw_band(plat, RB_BAND_PROMPT,
              plat->use_ja_names ? "STARTING MATCH / 準備中..." : "STARTING MATCH...", 0);
    if (plat->yield_frame) plat->yield_frame(plat->ctx);

    deck_n[0] = plat->build_deck(plat->ctx, chosen, decks[0], RB_CONSOLE_DECK_CAP);
    deck_n[1] = plat->build_deck(plat->ctx, chosen2, decks[1], RB_CONSOLE_DECK_CAP);
    if (deck_n[0] <= 0 || deck_n[1] <= 0) {
        if (plat->clear) plat->clear(plat->ctx);
        draw_band(plat, RB_BAND_HEADER, "DECK BUILD FAILED", 0);
        for (;;)
            if (plat->yield_frame) plat->yield_frame(plat->ctx);
    }

restart:
    dirty = 1;
    ai_busy = 0;
    ai_stall = 0;
    ai_force = 0;
    auto_stall = 0;
    auto_force = 0;
    human_stall = 0;
    done_notified = 0;
    sel = 0;
    rb_game_destroy(g);
    rb_seed(seed);
    rb_card_copy_pool_reset();
    if (rb_match_start(g, decks[0], deck_n[0], decks[1], deck_n[1]) != 0) {
        if (plat->clear) plat->clear(plat->ctx);
        draw_band(plat, RB_BAND_HEADER, "MATCH START FAILED", 0);
        draw_band(plat, RB_BAND_PROMPT, "A: retry   B: change decks", 0);
        int redeck = 0;
        for (;;) {
            uint32_t w = rb_console_input_poll(plat, &in);
            if (w & RB_BTN_A) { seed += 0x1000u; break; }
            if (w & RB_BTN_B) { redeck = 1; break; }
            if (plat->yield_frame) plat->yield_frame(plat->ctx);
        }
        if (redeck) {
            select_mode_and_decks(plat, &in, g, &pvp, &chosen, &chosen2);
            deck_n[0] = plat->build_deck(plat->ctx, chosen, decks[0], RB_CONSOLE_DECK_CAP);
            deck_n[1] = plat->build_deck(plat->ctx, chosen2, decks[1], RB_CONSOLE_DECK_CAP);
        }
        goto restart;
    }
    if (plat->trace) plat->trace(plat->ctx, "START ok");

    for (;;) {
        uint32_t just = rb_console_input_poll(plat, &in);
        int seat;
        unsigned before;
        int steps;
        int n;

        if (plat->autoplay && plat->on_autoplay_tick)
            plat->on_autoplay_tick(plat->ctx, g, plat->now_ms ? plat->now_ms(plat->ctx) : 0);

        if (just & RB_BTN_START) { ai_p1 = !ai_p1; dirty = 1; }

        if (rb_match_finished(g)) {
            ai_busy = 0;
            if (!done_notified) {
                done_notified = 1;
                if (plat->on_match_end) plat->on_match_end(plat->ctx, g);
                dirty = 1;
            }
            if (dirty) {
                draw_result(plat, g, ai_p1, pvp);
                dirty = 0;
            }
            if (just & RB_BTN_A) { seed += 0x1000u; goto restart; }
            if (just & RB_BTN_B) {
                select_mode_and_decks(plat, &in, g, &pvp, &chosen, &chosen2);
                deck_n[0] = plat->build_deck(plat->ctx, chosen, decks[0], RB_CONSOLE_DECK_CAP);
                deck_n[1] = plat->build_deck(plat->ctx, chosen2, decks[1], RB_CONSOLE_DECK_CAP);
                if (deck_n[0] > 0 && deck_n[1] > 0) goto restart;
            }
            if (plat->yield_frame) plat->yield_frame(plat->ctx);
            continue;
        }

        seat = rb_match_decision_seat(g);

        if (seat < 0) {
            before = rb_console_state_sig(g);
            rb_match_advance(g);
            if (rb_console_state_sig(g) != before) {
                auto_stall = 0;
                auto_force = 0;
                dirty = 1;
            } else if (++auto_stall > 8) {
                auto_stall = 0;
                n = rb_match_options(g, opts, RB_MATCH_MAX_OPTIONS);
                if (n > 0) rb_match_choose(g, auto_force++ % n);
                else rb_match_advance(g);
                if (auto_force > 8) {
                    auto_force = 0;
                    draw_screen(plat, g, opts, n, 0, ai_p1, pvp, 0);
                    draw_band(plat, RB_BAND_MSG, " STALLED - A: restart", 0);
                    for (;;) {
                        uint32_t w = rb_console_input_poll(plat, &in);
                        if (w & RB_BTN_A) { seed += 0x1000u; goto restart; }
                        if (plat->yield_frame) plat->yield_frame(plat->ctx);
                    }
                }
                dirty = 1;
            }
            continue;
        }

        if ((seat == 1 && !pvp) || ai_p1) {
            ai_busy = 1;
            if (dirty) {
                draw_screen(plat, g, opts, 0, 0, ai_p1, pvp, 1);
                dirty = 0;
            }
            before = rb_console_state_sig(g);
            steps = rb_match_run_ai_seat(g, ai_p1 ? -1 : 1, ai_burst);
            if (steps > 0 && rb_console_state_sig(g) != before) {
                ai_stall = 0;
                ai_force = 0;
                dirty = 1;
            } else {
                ai_stall++;
            }
            if (ai_stall >= 3) {
                ai_stall = 0;
                n = rb_match_options(g, opts, RB_MATCH_MAX_OPTIONS);
                if (n > 0) rb_match_choose(g, ai_force++ % n);
                else rb_match_advance(g);
                if (ai_force > 8) {
                    ai_force = 0;
                    draw_screen(plat, g, opts, n, 0, ai_p1, pvp, 0);
                    draw_band(plat, RB_BAND_MSG, " AI STALLED - A: restart START: manual", 0);
                    for (;;) {
                        uint32_t w = rb_console_input_poll(plat, &in);
                        if (w & RB_BTN_A) { seed += 0x1000u; goto restart; }
                        if (w & RB_BTN_START) { ai_p1 = !ai_p1; dirty = 1; break; }
                        if (plat->yield_frame) plat->yield_frame(plat->ctx);
                    }
                }
            }
            if (plat->yield_frame) plat->yield_frame(plat->ctx);
            continue;
        }

        if (ai_busy) { ai_busy = 0; ai_stall = 0; dirty = 1; }

        if (dirty) {
            n_opts = rb_match_options(g, opts, RB_MATCH_MAX_OPTIONS);
            if (n_opts <= 0) {
                before = rb_console_state_sig(g);
                rb_match_advance(g);
                if (rb_console_state_sig(g) == before && ++human_stall > 8) {
                    human_stall = 0;
                    if (!rb_match_ai_step(g)) {
                        draw_screen(plat, g, opts, 0, 0, ai_p1, pvp, 0);
                        draw_band(plat, RB_BAND_MSG, " STALLED - A: restart START: toggle AI", 0);
                        for (;;) {
                            uint32_t w = rb_console_input_poll(plat, &in);
                            if (w & RB_BTN_A) { seed += 0x1000u; goto restart; }
                            if (w & RB_BTN_START) { ai_p1 = !ai_p1; dirty = 1; break; }
                            if (plat->yield_frame) plat->yield_frame(plat->ctx);
                        }
                    }
                } else if (rb_console_state_sig(g) != before) {
                    human_stall = 0;
                }
                dirty = 1;
                continue;
            }
            human_stall = 0;
            if (sel >= n_opts) sel = 0;
            draw_screen(plat, g, opts, n_opts, sel, ai_p1, pvp, 0);
            dirty = 0;
        }

        if (just & RB_BTN_UP) {
            sel = (sel + n_opts - 1) % n_opts;
            if (plat->clear_on_redraw)
                draw_screen(plat, g, opts, n_opts, sel, ai_p1, pvp, 0);
            else
                draw_options_only(plat, g, opts, n_opts, sel);
        } else if (just & RB_BTN_DOWN) {
            sel = (sel + 1) % n_opts;
            if (plat->clear_on_redraw)
                draw_screen(plat, g, opts, n_opts, sel, ai_p1, pvp, 0);
            else
                draw_options_only(plat, g, opts, n_opts, sel);
        } else if (just & RB_BTN_A) {
            rb_match_execute_option(g, &opts[sel]);
            sel = 0;
            dirty = 1;
        } else if (just & RB_BTN_B) {
            for (int i = 0; i < n_opts; i++)
                if (opts[i].kind == 2) { rb_match_execute_option(g, &opts[i]); dirty = 1; break; }
        }

        if (plat->yield_frame) plat->yield_frame(plat->ctx);
    }
}
