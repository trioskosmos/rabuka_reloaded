/* test_ability_coverage_hs_bp8.c
 *
 * COVERAGE suite for PL!HS-bp8 (蓮ノ空) cards that no other C test names.
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; negatives keep the board and break ONE gate.
 *
 * RUST TWINS (each section cites its file:line)
 *   engine/tests/test_modules/rules/bp08_sections/sayaka_test.rs   (bp8-010)
 *   engine/tests/test_modules/rules/bp08_sections/rurino_test.rs   (bp8-011)
 *   engine/tests/test_modules/rules/ver109_bp08_wave10_test.rs     (bp8-006/017/020)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_hs_bp8\n"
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

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) {
            const int one[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, one, 1);
        } else {
            rb_resume_with_choice_indices(&g->state, NULL, 0);
        }
    }
}

/* SelectCard takes its first `count` entries, SelectTarget takes `target_opt`,
 * every other prompt takes option 0. */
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

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER       "PL!-sd1-010-SD"
#define FODDER       "PL!-sd1-012-SD"
#define HASU_MEMBER  "PL!HS-bp8-010-N"   /* 蓮ノ空 member */
#define HASU_M11     "PL!HS-bp1-001-R"
#define HASU_M15     "PL!HS-bp6-007-R"
#define HASU_M4      "PL!HS-bp1-013-N"
#define MUS_HIGH_A   "PL!-PR-003-PR"
#define MUS_HIGH_B   "PL!-PR-004-PR"
#define MUS_LIVE     "PL!-bp3-020-L"
#define DOLL_LIVE    "PL!HS-bp2-023-L"
#define MIRA_LIVE    "PL!HS-bp8-021-L"
#define CHEAP        "PL!-bp6-017-N"     /* cost 2 */
#define SAME_COST    "PL!-bp3-015-N"     /* cost 4 */

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_DEBUT        "\xE7\x99\xBB\xE5\xA0\xB4"
#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_LIVE_SUCCESS "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── H1. PL!HS-bp8-010-N ライブ開始時: cost total 25, recover DOLL live ──── */
/* Ported from sayaka_test.rs:8-106. */

#define H1_CARD "PL!HS-bp8-010-N"

static void h1_live_start(int high, int pay)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, H1_CARD);
    int a = mid(&tg, high ? HASU_M11 : HASU_M4);
    int b = mid(&tg, high ? HASU_M15 : HASU_M4);
    int doll = mid(&tg, DOLL_LIVE);
    int mus  = mid(&tg, MUS_LIVE);
    if (!pin_id(me, H1_CARD) || !pin_id(doll, DOLL_LIVE) ||
        !pin_id(mus, MUS_LIVE)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[0].stage[0] = a;
    tg.state.p[0].stage[2] = b;
    test_add_to_discard(&tg, mus);    /* decoy first */
    test_add_to_discard(&tg, doll);
    test_add_to_hand(&tg, fill);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", H1_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    if (pay) {
        /* the optional one-card hand cost */
        const int one[1] = { 0 };
        if (pending(&tg)) test_select_indices(&tg, one, 1);
        drain(&tg, 0);
    } else {
        if (pending(&tg)) test_select_indices(&tg, NULL, 0);
        drain_auto(&tg);
    }

    if (high && pay)
        CHECK(bag_has(&tg.state.p[0].hand, doll),
              "%s: a DOLLCHESTRA live is recovered at cost total 30", H1_CARD);
    else
        CHECK(!bag_has(&tg.state.p[0].hand, doll) &&
              bag_has(&tg.state.p[0].discard, doll),
              "%s: no recovery (%s)", H1_CARD,
              high ? "the cost was declined" : "cost total 12 is below 25");
    CHECK(!bag_has(&tg.state.p[0].hand, mus),
          "%s: a μ's live is never recovered", H1_CARD);
}

/* ── H2. PL!HS-bp8-011-N 登場: cheaper baton touch recovers a mira live ──── */
/* Ported from rurino_test.rs:8-96. */

#define H2_CARD "PL!HS-bp8-011-N"

static void h2_debut(const char *replaced, int baton)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, H2_CARD);
    int rep = mid(&tg, replaced);
    int mira = mid(&tg, MIRA_LIVE);
    if (!pin_id(me, H2_CARD) || !pin_id(mira, MIRA_LIVE)) return;

    if (baton) tg.state.p[0].stage[1] = rep;
    test_add_to_discard(&tg, mira);
    test_add_to_hand(&tg, me);
    test_give_energy(&tg, 20);

    int r = baton ? test_play_to_stage_baton(&tg, me, 1)
                  : test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", H2_CARD);
    drain(&tg, 0);
    drain_auto(&tg);

    int cheaper = strcmp(replaced, CHEAP) == 0;
    if (baton && cheaper)
        CHECK(bag_has(&tg.state.p[0].hand, mira),
              "%s: a みらくらぱーく！ live is recovered", H2_CARD);
    else
        CHECK(!bag_has(&tg.state.p[0].hand, mira) &&
              bag_has(&tg.state.p[0].discard, mira),
              "%s: no recovery (%s)", H2_CARD,
              baton ? "the replaced member is not cheaper" : "no baton touch");
}

/* ── H3. PL!HS-bp8-006-P 登場: optional discard 蓮ノ空 -> gain one heart ── */

#define H3_CARD "PL!HS-bp8-006-P"

static void h3_debut(void)
{
    test_game_new(&tg);
    int me = mid(&tg, H3_CARD);
    int fodder = mid(&tg, HASU_MEMBER);
    if (!pin_id(me, H3_CARD) || !pin_id(fodder, HASU_MEMBER)) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", H3_CARD);
    rb_process_pending_auto_abilities(&tg.state);

    /* discard the 蓮ノ空 card, then choose option 0 (the heart), then option 0
       in the palette. */
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    int total = 0;
    for (int col = 0; col < 8; col++) total += test_get_heart_modifier(&tg, me, col);
    CHECK_EQ(total, 1, "%s: one chosen heart is gained", H3_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the 蓮ノ空 hand card was discarded", H3_CARD);
}

/* ── H5. PL!HS-bp8-020-L ライブ開始時 ───────────────────────────────────── */

#define H5_LIVE "PL!HS-bp8-020-L"

static void h5_wait_cost(int accept)
{
    test_game_new(&tg);
    int live = mid(&tg, H5_LIVE);
    int m1 = mid(&tg, HASU_M4);
    int m2 = mid(&tg, HASU_M4);
    if (!pin_id(live, H5_LIVE)) return;

    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = m1;
    tg.state.p[0].stage[2] = m2;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card_nth(&tg, live, TRIG_LIVE_START, 0),
          "%s: the first ライブ開始時 ability is queued", H5_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain(&tg, accept ? 1 : 0);
    drain_auto(&tg);

    CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 0), accept ? -3 : 0,
             "%s: %s the two-member wait cost", H5_LIVE,
             accept ? "paying it reduces required hearts by 3" : "declining leaves them");
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_h1_high_pay(void) { h1_live_start(1, 1); }
static void case_h1_low_pay(void)  { h1_live_start(0, 1); }
static void case_h1_decline(void)  { h1_live_start(1, 0); }
static void case_h2_cheap(void)    { h2_debut(CHEAP, 1); }
static void case_h2_same(void)     { h2_debut(SAME_COST, 1); }
static void case_h2_nobaton(void)  { h2_debut(CHEAP, 0); }
static void case_h3(void)          { h3_debut(); }
static void case_h5_wait_yes(void) { h5_wait_cost(1); }
static void case_h5_wait_no(void)  { h5_wait_cost(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "h1_010_high_pay",   case_h1_high_pay },
    { "h1_010_low_pay",    case_h1_low_pay },
    { "h1_010_decline",    case_h1_decline },
    { "h2_011_cheap",      case_h2_cheap },
    { "h2_011_same",       case_h2_same },
    { "h2_011_nobaton",    case_h2_nobaton },
    { "h3_006_debut",      case_h3 },
    { "h5_020_wait_yes",   case_h5_wait_yes },
    { "h5_020_wait_no",    case_h5_wait_no },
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
    printf("==== test_ability_coverage_hs_bp8 (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== hs_bp8: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
