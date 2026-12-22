/* test_ability_coverage_bp8_extra.c
 *
 * COVERAGE suite for PL!-bp8 (μ's) cards that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; negatives keep the board and break ONE gate.
 *
 * RUST TWINS (each section cites its file:line)
 *   engine/tests/test_modules/effects/state/per_card/
 *       eri_leaves_stage_optional_deck_bottom_wait_test.rs   (bp8-002)
 *   engine/tests/test_modules/rules/ver109_bp08_*_test.rs    (the rest)
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>

/* ── assertions ─────────────────────────────────────────────────────────── */

static long checks;
static int failures;
static int setup_bugs;
static int n_ok, n_failed, n_crashed;
static const char *current_case = "(none)";
static const char *only_case;

#define CHECK(condition, ...) do {                                   \
        checks++;                                                    \
        if (!(condition)) {                                          \
            failures++;                                              \
            fprintf(stderr, "FAIL: ");                                \
            fprintf(stderr, __VA_ARGS__);                             \
            fprintf(stderr, "   [%s]\n", current_case);              \
        }                                                            \
    } while (0)

#define CHECK_EQ(actual, expected, ...) do {                          \
        checks++;                                                    \
        long a_ = (long)(actual);                                     \
        long e_ = (long)(expected);                                   \
        if (a_ != e_) {                                              \
            failures++;                                              \
            fprintf(stderr, "FAIL: ");                                \
            fprintf(stderr, __VA_ARGS__);                             \
            fprintf(stderr, "  (got %ld, expected %ld)  [%s]\n",     \
                    a_, e_, current_case);                           \
        }                                                            \
    } while (0)

/* ── crash harness (fork per case) ─────────────────────────────────────── */

static void on_signal(int sig)
{
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_bp8_extra\n"
                    "*** case in flight: %s\n*** checks: %ld failures: %d\n",
            sig, current_case, checks, failures);
    fflush(stderr);
    _Exit(128 + sig);
}

#define CHILD_OK       0
#define CHILD_FAILURES 1

struct child_totals { long checks; int failures; };
static int g_pipe[2];

static void run(const char *name, void (*fn)(void))
{
    if (only_case && !strstr(name, only_case)) return;
    fflush(stdout);
    fflush(stderr);

    pid_t pid = fork();
    if (pid < 0) {
        long c0 = checks;
        int f0 = failures;
        current_case = name;
        fn();
        if (failures > f0) n_failed++; else n_ok++;
        printf("%-8s %s  [%ld checks]\n", failures > f0 ? "FAILED" : "ok",
               name, checks - c0);
        fflush(stdout);
        return;
    }
    if (pid == 0) {
        long c0 = checks;
        int f0 = failures;
        current_case = name;
        fn();
        struct child_totals t = { checks - c0, failures - f0 };
        ssize_t ignored = write(g_pipe[1], &t, sizeof t);
        (void)ignored;
        fflush(stdout);
        fflush(stderr);
        _Exit(failures > f0 ? CHILD_FAILURES : CHILD_OK);
    }

    int status = 0;
    waitpid(pid, &status, 0);
    struct child_totals t;
    memset(&t, 0, sizeof t);
    ssize_t got = read(g_pipe[0], &t, sizeof t);
    if (got == (ssize_t)sizeof t) { checks += t.checks; failures += t.failures; }
    if (WIFSIGNALED(status)) {
        n_crashed++;
        printf("%-8s %s  <-- CRASHED on signal %d (engine fault)\n",
               "CRASH", name, WTERMSIG(status));
    } else if (!WIFEXITED(status)) {
        n_crashed++;
        printf("%-8s %s  <-- abnormal exit\n", "CRASH", name);
    } else if (WEXITSTATUS(status) == CHILD_OK) {
        n_ok++;
        printf("%-8s %s\n", "ok", name);
    } else if (WEXITSTATUS(status) == CHILD_FAILURES) {
        n_failed++;
        printf("%-8s %s\n", "FAILED", name);
    } else {
        n_crashed++;
        printf("%-8s %s  <-- unexpected child exit %d\n", "CRASH", name,
               WEXITSTATUS(status));
    }
    fflush(stdout);
}

/* ── card database / identity ──────────────────────────────────────────── */

static TestGame tg;

static int load_card_db(void)
{
    if (rb_load("src") == 0) return 0;
    if (rb_load("../cards/build") == 0) return 0;
    return -1;
}

static const char *card_no_of(int cid)
{
    static char buf[160];
    Card c;
    buf[0] = 0;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) {
        const char *s = rb_card_string(c.card_no_idx);
        if (s) snprintf(buf, sizeof buf, "%s", s);
        rb_free_card(&c);
    }
    return buf;
}

static int mid(TestGame *g, const char *no)
{
    int id = test_new_id(g, no);
    if (id < 0) {
        checks++; setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: card \"%s\" is not in cards.json\n", no);
    }
    return id;
}

static int pin_id(int cid, const char *no)
{
    checks++;
    if (cid < 0) { setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: cannot resolve '%s'\n", no); return 0; }
    if (strcmp(card_no_of(cid), no) != 0) {
        setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: identity - want '%s', resolved '%s'\n",
                no, card_no_of(cid));
        return 0;
    }
    return 1;
}

static int bag_has(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void skip(TestGame *g)
{
    if (!pending(g)) return;
    rb_resume_with_choice_indices(&g->state, NULL, 0);
}

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) {
            const int one[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, one, 1);
        } else skip(g);
    }
}

/* SelectCard takes its first `count` entries, SelectTarget takes option
 * `target_opt`, every other prompt takes option 0. */
static void drain(TestGame *g, int target_opt)
{
    int guard = 0;
    while (pending(g) && guard++ < 48) {
        const RbChoice *c = choice(g);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(g);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            test_resume_choice(g, target_opt);
        } else {
            test_resume_choice(g, 0);
        }
    }
}

static void tas(TestGame *g, int pl)
{
    rb_queue_trigger_abilities(&g->state, pl, RB_TSTR_AUTO);
    rb_process_pending_auto_abilities(&g->state);
    rb_drain_ability_queue(&g->state);
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER  "PL!-sd1-010-SD"
#define FODDER  "PL!-sd1-012-SD"
#define ENERGY  "LL-E-001-SD"

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_LIVE_SUCCESS "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"
#define TRIG_AUTO         "\xE8\x87\xAA\xE5\x8B\x95"

/* ── B1. PL!-bp8-001-P 常時: success score total >= 6 reduces need hearts ── */

#define B1_CARD "PL!-bp8-001-P"
#define B1_LIVE "PL!-bp8-019-L"   /* μ's live, original score 1 <= 4 */
#define B1_SIX  "PL!-bp3-021-L"   /* live, score 6 */
#define B1_ONE  "PL!-bp8-020-L"   /* live, score 1 */

static void b1_constant(int success_six)
{
    test_game_new(&tg);
    int me = mid(&tg, B1_CARD);
    int live = mid(&tg, B1_LIVE);
    int sz = mid(&tg, success_six ? B1_SIX : B1_ONE);
    if (!pin_id(me, B1_CARD) || !pin_id(live, B1_LIVE) ||
        !pin_id(sz, success_six ? B1_SIX : B1_ONE)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_live(&tg, live);
    test_add_to_success(&tg, sz);
    test_recalc(&tg);

    CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 0),
             success_six ? -1 : 0,
             "%s: success score total %d %s the heart00 reduction",
             B1_CARD, success_six ? 6 : 1, success_six ? "meets" : "misses");
}

/* ── B2. PL!-bp8-002-P 自動: leaving the stage, optional deck bottom ─────── */
/* Ported from eri_leaves_stage_optional_deck_bottom_wait_test.rs:21-140. */

#define B2_CARD   "PL!-bp8-002-P"
#define B2_ARRIVE "PL!-sd1-002-SD"
#define B2_VICT4  "PL!-bp5-017-N"   /* 4 printed hearts (inclusive boundary) */
#define B2_VICT5  "PL!-pb2-036-N"   /* 5 printed hearts (above the bound) */

static void b2_leave(int pay, int five)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, B2_CARD);
    int arrive = mid(&tg, B2_ARRIVE);
    int victim = mid(&tg, five ? B2_VICT5 : B2_VICT4);
    if (!pin_id(me, B2_CARD) || !pin_id(arrive, B2_ARRIVE) ||
        !pin_id(victim, five ? B2_VICT5 : B2_VICT4)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_set_opp_stage(&tg, 0, victim);
    test_give_energy(&tg, 30);
    test_add_to_hand(&tg, arrive);
    int deck0 = tg.state.p[0].deck.n;

    int r = test_play_to_stage_baton(&tg, arrive, 1);
    CHECK_EQ(r, 1, "%s: the baton play succeeds", B2_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, me),
          "%s: fixture -- the baton touch put the card in the waitroom", B2_CARD);
    tas(&tg, 0);

    if (pending(&tg)) test_resume_choice(&tg, pay ? 1 : 0);
    drain(&tg, 0);

    if (!pay) {
        CHECK_EQ(tg.state.p[0].deck.n, deck0,
                 "%s: declining moves nothing to the deck", B2_CARD);
        CHECK(bag_has(&tg.state.p[0].discard, me),
              "%s: on decline the card stays in the waitroom", B2_CARD);
        CHECK(!(rb_mods_get_orientation(&tg.state.mods, victim) &&
                !strcmp(rb_mods_get_orientation(&tg.state.mods, victim), "wait")),
              "%s: no payment, no wait (そうしたとき)", B2_CARD);
        return;
    }
    CHECK_EQ(tg.state.p[0].deck.n, deck0 + 1,
             "%s: exactly one card returned to the deck", B2_CARD);
    CHECK(bag_has(&tg.state.p[0].deck, me),
          "%s: the card itself went to the deck bottom", B2_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, me),
          "%s: and left the waitroom", B2_CARD);
    const char *o = rb_mods_get_orientation(&tg.state.mods, victim);
    if (five)
        CHECK(!(o && !strcmp(o, "wait")),
              "%s: 5 printed hearts is above 「4つ以下」", B2_CARD);
    else
        CHECK(o && !strcmp(o, "wait"),
              "%s: 「4つ以下」 includes the boundary -- 4 hearts waited", B2_CARD);
}

/* ── B3. PL!-bp8-005-P 自動: leave stage, recover a heart03 live ─────────── */

#define B3_CARD   "PL!-bp8-005-P"
#define B3_ARRIVE "PL!-sd1-002-SD"
#define B3_LIVE   "PL!-bp4-026-L"   /* need_heart includes heart03 */

static void b3_leave(void)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, B3_CARD);
    int arrive = mid(&tg, B3_ARRIVE);
    int live = mid(&tg, B3_LIVE);
    int fodder = mid(&tg, FODDER);
    if (!pin_id(me, B3_CARD) || !pin_id(arrive, B3_ARRIVE) ||
        !pin_id(live, B3_LIVE) || !pin_id(fodder, FODDER)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_discard(&tg, live);
    test_add_to_hand(&tg, fodder);
    test_give_energy(&tg, 30);
    test_add_to_hand(&tg, arrive);

    int r = test_play_to_stage_baton(&tg, arrive, 1);
    CHECK_EQ(r, 1, "%s: the baton play succeeds", B3_CARD);
    tas(&tg, 0);

    if (pending(&tg)) test_resume_choice(&tg, 1);   /* pay the optional */
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            if (!strcmp(c->zone, "discard") && !c->card_type[0]) {
                /* which discard card takes the self-cost move: name `me` */
                int idx = -1;
                for (int i = 0; i < tg.state.p[0].discard.n; i++)
                    if (tg.state.p[0].discard.cards[i] == me) { idx = i; break; }
                const int one[1] = { idx };
                test_select_indices(&tg, one, 1);
            } else {
                const int one[1] = { 0 };
                test_select_indices(&tg, one, 1);
            }
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    CHECK(bag_has(&tg.state.p[0].hand, live),
          "%s: a live card with heart03 in its required hearts is recovered", B3_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, live),
          "%s: it left the waitroom", B3_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: one hand card was discarded after the recover", B3_CARD);
}

/* ── B5. PL!-bp8-020-L ライブ開始時: activate ことり, then wait opp ──────── */

#define B5_LIVE "PL!-bp8-020-L"
#define B5_KOTORI "PL!-bp8-003-P"    /* 南ことり */
#define B5_OPP  "PL!-bp8-007-P"      /* cost 2, <= 4 */

static void b5_live_start(int with_kotori)
{
    test_game_new(&tg);
    int live = mid(&tg, B5_LIVE);
    int kotori = mid(&tg, B5_KOTORI);
    int opp = mid(&tg, B5_OPP);
    if (!pin_id(live, B5_LIVE) || !pin_id(kotori, B5_KOTORI) ||
        !pin_id(opp, B5_OPP)) return;

    test_add_to_live(&tg, live);
    if (with_kotori) {
        tg.state.p[0].stage[0] = kotori;
        rb_mods_set_orientation(&tg.state.mods, kotori, "wait");
        tg.state.p[0].stage_wait[0] = 1;
    }
    test_set_opp_stage(&tg, 0, opp);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", B5_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    const char *ko = rb_mods_get_orientation(&tg.state.mods, kotori);
    const char *oo = rb_mods_get_orientation(&tg.state.mods, opp);
    if (with_kotori) {
        CHECK(!(ko && !strcmp(ko, "wait")),
              "%s: the waited 南ことり is activated", B5_LIVE);
        CHECK(oo && !strcmp(oo, "wait"),
              "%s: then a cost<=4 opponent member is waited", B5_LIVE);
    } else {
        CHECK(!(oo && !strcmp(oo, "wait")),
              "%s: without 南ことり nothing is waited", B5_LIVE);
    }
}

/* ── B6. PL!-bp8-021-L 自動: success-zone look 4, take a μ's member ──────── */

#define B6_LIVE "PL!-bp8-021-L"
#define B6_MEM  "PL!-bp8-010-N"    /* μ's member */
#define B6_MEM2 "PL!N-sd1-021-PR"  /* 虹ヶ咲 member -- not μ's */

static void b6_auto(void)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int live = mid(&tg, B6_LIVE);
    int mem = mid(&tg, B6_MEM);
    int mem2 = mid(&tg, B6_MEM2);
    if (!pin_id(live, B6_LIVE) || !pin_id(mem, B6_MEM) ||
        !pin_id(mem2, B6_MEM2)) return;

    test_add_to_success(&tg, live);       /* success zone holds only it */
    test_insert_deck_top(&tg, 0, mem2);
    test_insert_deck_top(&tg, 0, mem);
    int deck0 = tg.state.p[0].deck.n;
    int hand0 = tg.state.p[0].hand.n;
    int disc0 = tg.state.p[0].discard.n;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_AUTO),
          "%s: the 自動 ability is queued", B6_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, 0);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1,
             "%s: one looked-at card is taken", B6_LIVE);
    CHECK(bag_has(&tg.state.p[0].hand, mem),
          "%s: only the μ's member is offered", B6_LIVE);
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - 4,
             "%s: four cards were looked at", B6_LIVE);
    CHECK_EQ(tg.state.p[0].discard.n, disc0 + 3,
             "%s: the rest went to the waitroom", B6_LIVE);
}

/* ── B7. PL!-bp8-023-L ライブ成功時: 6+ revealed b_heart08 -> score +2 ───── */

#define B7_LIVE "PL!-bp8-023-L"

static void b7_live_success(int n)
{
    test_game_new(&tg);
    int live = mid(&tg, B7_LIVE);
    int h8 = mid(&tg, B7_LIVE);   /* itself prints b_heart08 */
    if (!pin_id(live, B7_LIVE) || !pin_id(h8, B7_LIVE)) return;

    test_add_to_live(&tg, live);
    for (int i = 0; i < n; i++) rb_gsc_push_revealed_card(&tg.state, h8);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", B7_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(test_get_score_modifier(&tg, live), n >= 6 ? 2 : 0,
             "%s: %d revealed b_heart08 cards", B7_LIVE, n);
}

/* ── B8. PL!-bp8-024-L ライブ開始時: blade per differently-named opp ────── */

#define B8_LIVE "PL!-bp8-024-L"
#define B8_MINE "PL!-bp8-003-P"   /* 南ことり */
#define B8_SAME "PL!-bp8-012-N"   /* 南ことり, the same name */
#define B8_DIFF "PL!-bp8-010-N"   /* 高坂穂乃果 */

static void b8_live_start(int with_diff)
{
    test_game_new(&tg);
    int live = mid(&tg, B8_LIVE);
    int mine = mid(&tg, B8_MINE);
    int same = mid(&tg, B8_SAME);
    int diff = mid(&tg, B8_DIFF);
    if (!pin_id(live, B8_LIVE) || !pin_id(mine, B8_MINE) ||
        !pin_id(same, B8_SAME) || !pin_id(diff, B8_DIFF)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = mine;
    test_set_opp_stage(&tg, 0, same);
    test_set_opp_stage(&tg, 1, with_diff ? diff : same);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", B8_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, 0);

    CHECK_EQ(test_get_blade_modifier(&tg, mine), with_diff ? 1 : 0,
             "%s: one blade per opponent member with a DIFFERENT name", B8_LIVE);
}

/* ── B9. PL!-bp8-025-L ライブ開始時: にこ superlatives ──────────────────── */

#define B9_LIVE "PL!-bp8-025-L"
#define B9_NICO "PL!-bp8-009-P"   /* 矢澤にこ, 4 hearts / 4 blades / cost 11 */
#define B9_LOW  "PL!-pb2-025-N"   /* 1 heart / 1 blade / cost 2 */
#define B9_HIGH "PL!-pb2-001-PP"  /* 7 hearts / 9 blades / cost 22 */

static void b9_live_start(int most)
{
    test_game_new(&tg);
    int live = mid(&tg, B9_LIVE);
    int nico = mid(&tg, B9_NICO);
    int opp = mid(&tg, most ? B9_LOW : B9_HIGH);
    if (!pin_id(live, B9_LIVE) || !pin_id(nico, B9_NICO) ||
        !pin_id(opp, most ? B9_LOW : B9_HIGH)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = nico;
    test_set_opp_stage(&tg, 0, opp);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", B9_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);
    drain(&tg, 0);

    /* hearts, then blades, then cost: three separate +1s. */
    CHECK_EQ(test_get_score_modifier(&tg, live), most ? 3 : 0,
             "%s: most hearts/blades/cost -> three score +1s", B9_LIVE);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_b1_six(void)     { b1_constant(1); }
static void case_b1_low(void)     { b1_constant(0); }
static void case_b2_pay(void)     { b2_leave(1, 0); }
static void case_b2_decline(void) { b2_leave(0, 0); }
static void case_b2_five(void)    { b2_leave(1, 1); }
static void case_b3(void)         { b3_leave(); }
static void case_b5_with(void)    { b5_live_start(1); }
static void case_b5_without(void) { b5_live_start(0); }
static void case_b6(void)         { b6_auto(); }
static void case_b7_six(void)     { b7_live_success(6); }
static void case_b7_five(void)    { b7_live_success(5); }
static void case_b8_with(void)    { b8_live_start(1); }
static void case_b9_most(void)    { b9_live_start(1); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "b1_001_success6",    case_b1_six },
    { "b1_001_success_low", case_b1_low },
    { "b2_002_pay",         case_b2_pay },
    { "b2_002_decline",     case_b2_decline },
    { "b2_002_victim5",     case_b2_five },
    { "b3_005_auto",        case_b3 },
    { "b5_020_with",        case_b5_with },
    { "b5_020_without",     case_b5_without },
    { "b6_021_auto",        case_b6 },
    { "b7_023_six",         case_b7_six },
    { "b7_023_five",        case_b7_five },
    { "b8_024_diff",        case_b8_with },
    { "b9_025_most",        case_b9_most },
};
#define N_CASES ((int)(sizeof CASES / sizeof CASES[0]))

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IOLBF, 0);
    signal(SIGSEGV, on_signal);
    signal(SIGBUS, on_signal);
    signal(SIGABRT, on_signal);

    if (pipe(g_pipe) != 0) {
        fprintf(stderr, "FAIL: could not create the child-report pipe\n");
        return 1;
    }
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: could not load the card database\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_bp8_extra (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== bp8_extra: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
