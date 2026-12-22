/* test_ability_coverage_wait_opponent.c
 *
 * COVERAGE suite for 登場 / ライブ開始時 abilities that WAIT one opponent
 * member under a printed filter. Each row asserts the positive (the eligible
 * member is waited) AND, on the SAME board, that a member outside the filter
 * is not -- a wait effect that ignores its filter passes the first alone.
 *
 *   A. PL!SP-pb2-024-N  登場: 相手のステージにいるコスト2以下のメンバー1人をウェイトにする。
 *   B. PL!N-bp8-016-N   登場: 相手のステージにいる元々持つブレードの数が2つ以下の
 *                            メンバー1人をウェイトにする。
 *   C. PL!-pb2-033-N    登場/ライブ開始時: 相手のステージにいる元々持つハートの数が
 *                             3つ以下のメンバー1人をウェイトにする。
 *
 * RUST TWINS
 *   .../effects/state/wait_activation/pb2_debut_wait_opponent_blade_two_or_less_pl_pb2_029_n_test.rs
 *   .../effects/state/wait_activation/pb2_debut_wait_opponent_up_to_three_printed_hearts_pl_pb2_033_n_test.rs
 *   .../effects/state/wait_activation/mari_pb2_026_debut_wait_le2_blades_test.rs
 *   (the same filter shapes on sibling prints; the C rows drive each card's
 *    own printed text from cards/abilities.json)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_wait_opponent\n"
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

static TestGame tg;   /* ~1 MB: static; cases run in separate forks. */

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

static int is_waited(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
}

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static int drain_first(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, zero, 1);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
    return guard;
}

/* ── the family ─────────────────────────────────────────────────────────── */

#define FILLER      "PL!-sd1-010-SD"  /* 2 printed hearts, abilityless */
#define COST2       "PL!-sd1-002-SD"  /* cost 2                        */
#define COST9       "PL!-PR-005-PR"   /* cost 9                        */
#define SIX_HEARTS  "PL!-sd1-009-SD"  /* 6 printed hearts, blade 5     */

typedef struct { const char *card_no; } Row;

static const Row ROWS[] = {
    { "PL!SP-pb2-024-N" },  /* cost <= 2                       */
    { "PL!N-bp8-016-N"  },  /* printed blade <= 2              */
    { "PL!-pb2-033-N"   },  /* printed heart count <= 3        */
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

/* One case: stage `row` card for the actor, put `eligible` and `ineligible`
 * on the opponent's stage, fire 登場, then assert exactly the eligible one is
 * waited. */
static void case_wait(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);
    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    int eligible, ineligible;
    if (row == 0) {
        eligible = mid(&tg, COST2);
        ineligible = mid(&tg, COST9);
    } else if (row == 1) {
        eligible = mid(&tg, COST2);   /* cheap -> low printed blade */
        ineligible = mid(&tg, SIX_HEARTS);
    } else {
        eligible = mid(&tg, FILLER);  /* 2 printed hearts */
        ineligible = mid(&tg, SIX_HEARTS);
    }
    if (eligible < 0 || ineligible < 0) return;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[1].stage[0] = eligible;
    tg.state.p[1].stage_wait[0] = 0;
    tg.state.p[1].stage[1] = ineligible;
    tg.state.p[1].stage_wait[1] = 0;
    int f = mid(&tg, FILLER);
    if (f >= 0) for (int i = 0; i < 10; i++) test_add_to_deck(&tg, f);
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    drain_first(&tg, 10);

    CHECK(is_waited(eligible),
          "%s: the member inside the printed filter is waited", r->card_no);
    CHECK(!is_waited(ineligible),
          "%s: the member outside the printed filter is NOT waited", r->card_no);
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_wait(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2)

int main(int argc, char **argv)
{
    static void (*const FNS[])(void) = { case_row_0, case_row_1, case_row_2 };
    int n = 3;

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
    printf("==== test_ability_coverage_wait_opponent (%d rows) ====\n", N_ROWS);
    for (int i = 0; i < n; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, FNS[i]);
    }

    printf("\n==== wait_opponent: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
