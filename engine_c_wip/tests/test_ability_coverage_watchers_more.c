/* test_ability_coverage_watchers_more.c
 *
 * COVERAGE suite for PL!HS-bp8-017-L ライブ開始時, which no C test named:
 * with >= 2 live cards and all 『蓮ノ空』 in the live zone, bounce this live to
 * hand, discard one, then +1 score and +2 heart00 need on one live card in
 * the zone.
 *
 * RUST TWIN
 *   rules/ver109_bp08_wave10_test.rs:39-195  (Bloom the smile, Bloom the dream!)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_watchers_more\n"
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

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

#define FILLER "PL!-sd1-010-SD"

/* ── plumbing ──────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void resume_opt(TestGame *g, int opt)
{
    if (pending(g)) rb_resume_with_choice(&g->state, opt);
}

static void resume_idx(TestGame *g, const int *idx, int n)
{
    if (pending(g)) rb_resume_with_choice_indices(&g->state, idx, n);
}

static void fill_deck(TestGame *g, int n)
{
    int f = mid(g, FILLER);
    if (f < 0) return;
    for (int i = 0; i < n; i++) test_add_to_deck(g, f);
}

/* ── B. PL!HS-bp8-017-L: bounce, discard, +1 score / +2 heart00 need ───── */

#define B_LIVE  "PL!HS-bp8-017-L"
#define B_OTHER "PL!HS-bp6-026-L"   /* 蓮ノ空 live */
#define B_MUS   "PL!-sd1-019-SD"    /* NOT 蓮ノ空 */

static void b_run(int two_lives, int non_hasu)
{
    test_game_new(&tg);
    int live = mid(&tg, B_LIVE);
    int other = mid(&tg, B_OTHER);
    int bad = mid(&tg, B_MUS);
    int filler = mid(&tg, FILLER);
    if (!pin_id(live, B_LIVE)) return;
    tg.state.p[0].live.n = 0;
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    fill_deck(&tg, 10);
    test_add_to_live(&tg, live);
    if (two_lives) test_add_to_live(&tg, other);
    if (non_hasu) test_add_to_live(&tg, bad);
    test_add_to_hand(&tg, filler);
    test_add_to_hand(&tg, filler);

    int fired = test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", B_LIVE);
    if (!fired) return;

    if (!two_lives || non_hasu) {
        test_drain_auto_choices(&tg);
        CHECK(!pending(&tg), "%s: the gate fails -> no prompt", B_LIVE);
        CHECK(bag_has(&tg.state.p[0].live, live),
              "%s: the live stays in the live zone", B_LIVE);
        return;
    }
    int guard = 0;
    while (pending(&tg) && guard++ < 20) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
            !strcmp(c->zone, "hand"))
            resume_idx(&tg, (const int[]){ 0 }, 1);
        else if (c && c->kind == RB_CHOICE_SELECT_CARD)
            resume_idx(&tg, (const int[]){ 0 }, 1);
        else
            resume_opt(&tg, 0);
    }
    CHECK(bag_has(&tg.state.p[0].hand, live),
          "%s: 「このカードを手札に戻し」 -- the live reaches hand", B_LIVE);
    CHECK(!bag_has(&tg.state.p[0].live, live),
          "%s: and leaves the live zone", B_LIVE);
    CHECK_EQ(tg.state.p[0].discard.n, 1,
             "%s: exactly one hand card is discarded", B_LIVE);
    CHECK_EQ(test_get_score_modifier(&tg, other), 1,
             "%s: +1 score lands on a live card in the zone", B_LIVE);
    CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, other, 0), 2,
             "%s: +2 heart00 need on the same live", B_LIVE);
    CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 0), 0,
             "%s: the bounced live no longer needs the hearts", B_LIVE);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_b_pay(void)    { b_run(1, 0); }
static void case_b_one(void)    { b_run(0, 0); }
static void case_b_mixed(void)  { b_run(1, 1); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "b_hs_bp8_017_pay",  case_b_pay },
    { "b_hs_bp8_017_one",  case_b_one },
    { "b_hs_bp8_017_mixed", case_b_mixed },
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
    printf("==== test_ability_coverage_watchers_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== watchers_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
