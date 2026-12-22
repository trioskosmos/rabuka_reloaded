/* test_ability_coverage_baton.c
 *
 * COVERAGE suite for the baton-displaced watcher family:
 *
 *     {{jidou}}このメンバーがステージから控え室に置かれたとき、
 *     このメンバーがコスト<N>以上のメンバーとバトンタッチしていた場合、
 *     ライブ終了時まで、そのバトンタッチで登場したメンバーはブレードを2つ得る。
 *
 * RUST CLUSTERS
 *   engine/tests/test_modules/jidou/leaves_stage/
 *     baton_displaced_cost_gate_blades_arriver_pl_pr_025_test.rs
 *       -- cost 9 gate, shared by PL!-PR-025-PR / PL!HS-PR-040-PR / PL!S-PR-047-PR
 *   engine/tests/test_modules/abilities/new_pr_cards/promo_pr_abilities_test.rs:82-97
 *       -- cost 11 gate for PL!N-PR-038-PR / PL!SP-PR-034-PR
 *
 * The subject is the REPLACED member (she reaches the waitroom), the printed
 * cost gate describes the ARRIVING member, and the blades go to that arriver.
 * Each row asserts the positive, and the paired control asserts a cost just
 * outside the gate on the SAME board.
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
            fprintf(stderr, "  (got %ld, expected %ld)  [%s]\\n",    \
                    a_, e_, current_case);                           \
        }                                                            \
    } while (0)

/* ── crash harness (fork per case) ─────────────────────────────────────── */

static void on_signal(int sig)
{
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_baton\n"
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

static int bag_has(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer every prompt: SelectCard takes index 0, auto abilities proceed,
 * everything else takes option 0. */
static int drain_all(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN] kind=%d target='%s' zone='%s' allow_skip=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip);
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

/* gate: 9 = 「コスト9以上」 (blades if arriver cost >= 9)
 * gate: 11 = 「コスト11以下」 (blades if arriver cost <= 11) */
typedef struct { const char *card_no; int gate; } Row;

static const Row ROWS[] = {
    { "PL!-PR-025-PR",   9 },
    { "PL!HS-PR-040-PR", 9 },
    { "PL!S-PR-047-PR",  9 },
    { "PL!N-PR-038-PR",  11 },
    { "PL!SP-PR-034-PR", 11 },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

#define FILLER      "PL!-sd1-010-SD"  /* cost 4, abilityless */
#define HI_ARRIVER  "PL!-sd1-014-SD"  /* cost 9  -- clears both gates */
#define MID_ARRIVER "PL!-sd1-001-SD"  /* cost 11 -- clears both gates */
#define LO_ARRIVER  "PL!-bp3-016-N"   /* cost 7  -- fails the cost-9 gate */
#define TOO_HI      "PL!-sd1-009-SD"  /* cost 15 -- fails the cost-11 gate */

static void case_baton(int row, int positive)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);
    int left  = mid(&tg, FILLER);
    int right = mid(&tg, FILLER);
    int subject = mid(&tg, r->card_no);
    if (!pin_id(subject, r->card_no)) return;
    tg.state.p[0].stage[0] = left;
    tg.state.p[0].stage[1] = subject;
    tg.state.p[0].stage[2] = right;

    const char *arriver_no;
    if (r->gate == 9) arriver_no = positive ? HI_ARRIVER : LO_ARRIVER;
    else              arriver_no = positive ? MID_ARRIVER : TOO_HI;
    int arriver = mid(&tg, arriver_no);
    if (!pin_id(arriver, arriver_no)) return;
    test_add_to_hand(&tg, arriver);
    test_give_energy(&tg, 25);
    test_recalc(&tg);

    CHECK(test_play_to_stage_baton(&tg, arriver, 1),
          "%s: the baton play succeeds", r->card_no);
    drain_all(&tg, 20);

    CHECK_EQ(tg.state.p[0].stage[1], arriver,
             "%s: arriver occupies center after the baton", r->card_no);
    CHECK(bag_has(&tg.state.p[0].discard, subject),
          "%s: the replaced subject reaches the waitroom -- that is the trigger",
          r->card_no);
    int want = positive ? 2 : 0;
    CHECK_EQ(test_get_blade_modifier(&tg, arriver), want,
             "%s: cost gate %d -> %d blade on the arriver", r->card_no,
             r->gate, want);
    CHECK_EQ(test_get_blade_modifier(&tg, subject), 0,
             "%s: the replaced member gains nothing herself", r->card_no);
    CHECK_EQ(test_get_blade_modifier(&tg, left), 0,
             "%s: bystanders gain nothing", r->card_no);
}

static void case_b0_pos(void) { case_baton(0, 1); }
static void case_b0_neg(void) { case_baton(0, 0); }
static void case_b1_pos(void) { case_baton(1, 1); }
static void case_b2_pos(void) { case_baton(2, 1); }
static void case_b3_pos(void) { case_baton(3, 1); }
static void case_b3_neg(void) { case_baton(3, 0); }
static void case_b4_pos(void) { case_baton(4, 1); }

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IOLBF, 0);
    signal(SIGSEGV, on_signal);
    signal(SIGBUS, on_signal);
    signal(SIGABRT, on_signal);

    static void (*const FNS[])(void) = {
        case_b0_pos, case_b0_neg, case_b1_pos, case_b2_pos,
        case_b3_pos, case_b3_neg, case_b4_pos,
    };
    static const char *const NAMES[] = {
        "b0_pr025_cost9_pos", "b0_pr025_cost7_neg", "b1_hs040_cost9_pos",
        "b2_s047_cost9_pos", "b3_n038_cost11_pos", "b3_n038_cost15_neg",
        "b4_sp034_cost11_pos",
    };
    int n = (int)(sizeof FNS / sizeof FNS[0]);

    if (pipe(g_pipe) != 0) {
        fprintf(stderr, "FAIL: could not create the child-report pipe\n");
        return 1;
    }
    if (load_card_db() != 0) {
        fprintf(stderr, "FAIL: could not load the card database\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_baton (%d cases) ====\n", n);
    for (int i = 0; i < n; i++) run(NAMES[i], FNS[i]);

    printf("\n==== baton: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
