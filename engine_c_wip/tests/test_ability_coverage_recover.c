/* test_ability_coverage_recover.c
 *
 * COVERAGE suite for waitroom -> hand recovery abilities, each ported from its
 * Rust twin.
 *
 *   A. PL!-PR-018-PR  登場: 自分の控え室から、スコア6以上のライブカードを1枚手札に加える。
 *      Twin: .../effects/recover/to_hand/
 *            debut_score6_plus_recover_live_from_waitroom_pl_pr_018_pr_test.rs
 *      「スコア6以上」 is a PRINTED-SCORE filter: a score-5 live must not be
 *      offered even when it is the only card in the zone, and no prompt may
 *      survive when nothing qualifies.
 *
 *   B. LL-bp7-001-R＋ (joint card)
 *        ab#0 登場:       自分の控え室からライブカードを1枚手札に加える。
 *        ab#1 ライブ成功時: 自分の控え室からメンバーカードを1枚手札に加える。
 *      Twin: .../effects/recover/to_hand/joint_ll_bp7_001_type_filtered_recovery_test.rs
 *      The pool holds BOTH types, so each recovery's TYPE filter is visible.
 *
 *   C. LL-bp1-001-R＋ 登場: 自分の控え室からメンバーカードを1枚手札に加える。
 *      Twin: .../effects/recover/to_hand/debut_recover_one_member_ll_bp1_001_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_recover\n"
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

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Take index 0 of every SelectCard and proceed with auto abilities. */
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

/* ── A. PL!-PR-018-PR: score>=6 live from the waitroom ─────────────────── */

#define NOZOMI "PL!-PR-018-PR"
#define SCORE_6 "PL!-bp3-021-L"   /* score 6 -- the exact bound */
#define SCORE_5 "PL!S-PR-024-PR"  /* score 5 -- one below       */

static int setup_pr018(int with_six, int *six_out, int *five_a, int *five_b)
{
    test_game_new(&tg);
    int nozomi = mid(&tg, NOZOMI);
    if (!pin_id(nozomi, NOZOMI)) return -1;
    int f = mid(&tg, "PL!-sd1-010-SD");
    if (f >= 0) for (int i = 0; i < 20; i++) test_add_to_deck(&tg, f);
    int six = -1;
    if (with_six) {
        six = mid(&tg, SCORE_6);
        if (!pin_id(six, SCORE_6)) return -1;
        test_add_to_discard(&tg, six);
    }
    *five_a = mid(&tg, SCORE_5);
    *five_b = mid(&tg, SCORE_5);
    if (!pin_id(*five_a, SCORE_5) || !pin_id(*five_b, SCORE_5)) return -1;
    test_add_to_discard(&tg, *five_a);
    test_add_to_discard(&tg, *five_b);
    *six_out = six;
    tg.state.p[0].stage[1] = nozomi;
    tg.state.p[0].stage_wait[1] = 0;
    test_recalc(&tg);
    return nozomi;
}

static void case_pr018_takes_exact_bound(void)
{
    int six, five_a, five_b;
    int nozomi = setup_pr018(1, &six, &five_a, &five_b);
    if (nozomi < 0) return;
    int fired = test_fire_trigger_on_card(&tg, nozomi, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", NOZOMI);
    if (!fired) return;
    drain_first(&tg, 10);
    CHECK(bag_has(&tg.state.p[0].hand, six),
          "%s: a live printing exactly 6 satisfies スコア6以上", NOZOMI);
    CHECK(!bag_has(&tg.state.p[0].hand, five_a) &&
          !bag_has(&tg.state.p[0].hand, five_b),
          "%s: score-5 lives are below the bound", NOZOMI);
}

static void case_pr018_rejects_below_bound(void)
{
    int six, five_a, five_b;
    int nozomi = setup_pr018(0, &six, &five_a, &five_b);
    if (nozomi < 0) return;
    (void)six;
    int fired = test_fire_trigger_on_card(&tg, nozomi, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", NOZOMI);
    if (!fired) return;
    drain_first(&tg, 10);
    /* Zero candidates must be a SILENT no-op, not a pending pick. */
    CHECK(!pending(&tg),
          "%s: no score-6+ live -> the recovery resolves silently", NOZOMI);
    CHECK_EQ(tg.state.p[0].discard.n, 2,
             "%s: both score-5 lives stay in the waitroom", NOZOMI);
    CHECK(!bag_has(&tg.state.p[0].hand, five_a),
          "%s: a sub-6 live is never recovered", NOZOMI);
}

/* ── B. LL-bp7-001-R＋: type-filtered joint recovery ───────────────────── */

#define JOINT7 "LL-bp7-001-R\xEF\xBC\x8B"
#define LIVE_CARD "PL!-sd1-020-SD"
#define MEMBER_CARD "PL!-sd1-010-SD"

static int setup_joint(const char *no, int *live_out, int *member_out)
{
    test_game_new(&tg);
    int joint = mid(&tg, no);
    if (!pin_id(joint, no)) return -1;
    tg.state.p[0].stage[1] = joint;
    tg.state.p[0].stage_wait[1] = 0;
    int live = mid(&tg, LIVE_CARD);
    int member = mid(&tg, MEMBER_CARD);
    if (live < 0 || member < 0) return -1;
    test_add_to_discard(&tg, live);
    test_add_to_discard(&tg, member);
    test_recalc(&tg);
    *live_out = live;
    *member_out = member;
    return joint;
}

static void case_joint7_debut_takes_live(void)
{
    int live, member;
    int joint = setup_joint(JOINT7, &live, &member);
    if (joint < 0) return;
    int fired = test_fire_trigger_on_card(&tg, joint, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", JOINT7);
    if (!fired) return;
    drain_first(&tg, 10);
    CHECK(bag_has(&tg.state.p[0].hand, live),
          "%s: the debut recovers a LIVE", JOINT7);
    CHECK(bag_has(&tg.state.p[0].discard, member),
          "%s: the member stays in the waitroom", JOINT7);
}

static void case_joint7_live_success_takes_member(void)
{
    int live, member;
    int joint = setup_joint(JOINT7, &live, &member);
    if (joint < 0) return;
    int fired = test_fire_trigger_on_card(&tg, joint, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", JOINT7);
    if (!fired) return;
    drain_first(&tg, 10);
    CHECK(bag_has(&tg.state.p[0].hand, member),
          "%s: ライブ成功時 recovers a MEMBER", JOINT7);
    CHECK(bag_has(&tg.state.p[0].discard, live),
          "%s: the live stays in the waitroom", JOINT7);
}

/* ── C. LL-bp1-001-R＋: debut recovers one member ──────────────────────── */

#define JOINT1 "LL-bp1-001-R\xEF\xBC\x8B"

static void case_joint1_debut_takes_member(void)
{
    int live, member;
    int joint = setup_joint(JOINT1, &live, &member);
    if (joint < 0) return;
    int fired = test_fire_trigger_on_card(&tg, joint, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", JOINT1);
    if (!fired) return;
    drain_first(&tg, 10);
    CHECK(bag_has(&tg.state.p[0].hand, member),
          "%s: the debut recovers a MEMBER", JOINT1);
    CHECK(bag_has(&tg.state.p[0].discard, live),
          "%s: the live is not a member-card pick", JOINT1);
}

/* ── registry ──────────────────────────────────────────────────────────── */

static void (*const CASE_FNS[])(void) = {
    case_pr018_takes_exact_bound,
    case_pr018_rejects_below_bound,
    case_joint7_debut_takes_live,
    case_joint7_live_success_takes_member,
    case_joint1_debut_takes_member,
};
#define N_CASES ((int)(sizeof CASE_FNS / sizeof CASE_FNS[0]))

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
    printf("==== test_ability_coverage_recover (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== recover: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
