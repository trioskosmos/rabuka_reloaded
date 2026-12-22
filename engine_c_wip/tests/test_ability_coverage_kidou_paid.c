/* test_ability_coverage_kidou_paid.c
 *
 * COVERAGE suite for 起動 abilities that cost ENERGY or SELF-WAIT plus a
 * discard, and whose effect touches a real zone (draw, recover, look, deck
 * bottom). Each case asserts the cost was actually paid AND the effect's
 * identity-level outcome; the negatives prove the effect is gated on the cost.
 *
 *   M. PL!HS-bp1-007-P 起動 ターン1回 EE：カードを1枚引く。
 *   N. PL!N-sd1-009-SD 起動 ターン1回 EE 手札を1枚控え室に置く：
 *        自分の控え室から『虹ヶ咲』のライブカードを1枚手札に加える。
 *   O. PL!-bp8-012-N 起動 ターン1回 このメンバーをウェイトにし、手札を2枚控え室に置く：
 *        自分の控え室から『μ's』のライブカードを1枚手札に加える。
 *   P. PL!-bp8-003-P ab#1 起動 ターン1回 このメンバーをウェイトにし、手札を1枚控え室に置く：
 *        自分のデッキの上からカードを2枚見る。その中から1枚を手札に加え、残りを控え室に置く。
 *   Q. PL!-bp8-010-N 起動 ターン1回 このメンバーをウェイトにする：
 *        自分の控え室にあるカードを2枚まで好きな順番でデッキの下に置く。
 *
 * RUST TWINS
 *   .../effects/draw/flat/energy_two_activation_draw_pl_hs_bp1_007_test.rs
 *   .../effects/recover/to_hand/ (kidou recover cluster, see test_ability_coverage_kidou_recover.c)
 *   .../effects/look_select/per_card/look_two_take_one_pl_bp8_003_test.rs
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>

/* -- assertions --------------------------------------------------------- */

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

/* -- crash harness (fork per case) -------------------------------------- */

static void on_signal(int sig)
{
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_kidou_paid\n"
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

/* -- card database / identity ------------------------------------------- */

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

static int is_waited(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
}

/* -- fixtures ----------------------------------------------------------- */

#define FILLER        "PL!-sd1-010-SD"  /* μ's member, abilityless setup card */
#define FODDER        "PL!-sd1-012-SD"  /* μ's member, discarded for costs   */
#define MUS_LIVE      "PL!-sd1-019-SD"  /* μ's live                          */
#define NIJI_LIVE     "PL!N-bp1-025-L"  /* 虹ヶ咲 live                       */
#define NIJI_MEMBER   "PL!N-sd1-011-SD" /* 虹ヶ咲 member                     */

/* -- prompt plumbing ---------------------------------------------------- */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer prompts: SelectCard takes its full count (skipped when
 * `select_cards` is 0); other prompt kinds take option 0. */
static int drain(TestGame *g, int select_cards, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            if (!select_cards) { test_select_indices(g, NULL, 0); continue; }
            int idx[8];
            int n = test_pending_choice_count(g);
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else {
            test_resume_choice(g, 0);
        }
    }
    return guard;
}

static int stage_and_fill(const char *no)
{
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    test_recalc(&tg);
    return me;
}

/* -- M. PL!HS-bp1-007-P: 起動 EE -> draw one ----------------------------- */

#define M_CARD "PL!HS-bp1-007-P"

static void case_M_energy_paid_draws(void)
{
    int me = stage_and_fill(M_CARD);
    if (me < 0) return;
    test_give_energy(&tg, 3);
    int hand_before = tg.state.p[0].hand.n;

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", M_CARD);
    if (!rc) return;
    drain(&tg, 1, 10);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before + 1, "%s: one card is drawn", M_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 1,
             "%s: exactly two energy were paid", M_CARD);
}

static void case_M_no_energy_no_draw(void)
{
    int me = stage_and_fill(M_CARD);
    if (me < 0) return;
    int hand_before = tg.state.p[0].hand.n;

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 0, "%s: without energy the 起動 is refused", M_CARD);
    drain(&tg, 1, 10);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before, "%s: nothing is drawn", M_CARD);
}

/* -- N. PL!N-sd1-009-SD: 起動 EE + discard -> recover a 虹ヶ咲 live ------- */

#define N_CARD "PL!N-sd1-009-SD"

static void case_N_recovers_niji_live(void)
{
    int me = stage_and_fill(N_CARD);
    if (me < 0) return;
    test_give_energy(&tg, 3);
    int fodder = mid(&tg, FODDER);
    int target = mid(&tg, NIJI_LIVE);
    int decoy  = mid(&tg, MUS_LIVE);
    if (fodder < 0 || target < 0 || decoy < 0) return;
    test_add_to_hand(&tg, fodder);
    test_add_to_discard(&tg, decoy);   /* decoy FIRST: filter is the discriminator */
    test_add_to_discard(&tg, target);

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", N_CARD);
    if (!rc) return;
    drain(&tg, 1, 15);

    CHECK(bag_has(&tg.state.p[0].hand, target),
          "%s: the 虹ヶ咲 live is recovered", N_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, decoy),
          "%s: the μ's live decoy stays in the waitroom", N_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", N_CARD);
    CHECK_EQ(tg.state.p[0].energy_active, 1,
             "%s: exactly two energy were paid", N_CARD);
}

/* -- O. PL!-bp8-012-N: 起動 self wait + discard 2 -> recover μ's live ---- */

#define O_CARD "PL!-bp8-012-N"

static void case_O_recovers_mus_live(void)
{
    int me = stage_and_fill(O_CARD);
    if (me < 0) return;
    int f1 = mid(&tg, FODDER);
    int f2 = mid(&tg, FODDER);
    int target = mid(&tg, MUS_LIVE);
    int decoy  = mid(&tg, NIJI_LIVE);
    if (f1 < 0 || f2 < 0 || target < 0 || decoy < 0) return;
    test_add_to_hand(&tg, f1);
    test_add_to_hand(&tg, f2);
    test_add_to_discard(&tg, decoy);
    test_add_to_discard(&tg, target);

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", O_CARD);
    if (!rc) return;
    drain(&tg, 1, 15);

    CHECK(bag_has(&tg.state.p[0].hand, target),
          "%s: the μ's live is recovered", O_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, decoy),
          "%s: the 虹ヶ咲 live decoy stays in the waitroom", O_CARD);
    CHECK(is_waited(me), "%s: the self-wait cost was paid", O_CARD);
}

/* -- P. PL!-bp8-003-P ab#1: 起動 self wait + discard -> look 2 take 1 ---- */

#define P_CARD "PL!-bp8-003-P"

static void case_P_look_two_take_one(void)
{
    int me = stage_and_fill(P_CARD);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    int a = mid(&tg, FILLER);
    int b = mid(&tg, MUS_LIVE);
    if (a < 0 || b < 0) return;
    test_insert_deck_top(&tg, 0, a);
    test_insert_deck_top(&tg, 0, b);   /* b is index 0 */

    int hand_before = tg.state.p[0].hand.n;
    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", P_CARD);
    if (!rc) return;
    drain(&tg, 1, 15);

    CHECK(bag_has(&tg.state.p[0].hand, b),
          "%s: the top looked card reaches the hand", P_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, a),
          "%s: the unpicked looked card is discarded", P_CARD);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: one discarded for the cost, one taken", P_CARD);
    CHECK(is_waited(me), "%s: the self-wait cost was paid", P_CARD);
}

/* -- Q. PL!-bp8-010-N: 起動 self wait -> up to 2 discard to deck bottom -- */

#define Q_CARD "PL!-bp8-010-N"

static void case_Q_moves_two_to_deck_bottom(void)
{
    int me = stage_and_fill(Q_CARD);
    if (me < 0) return;
    int c1 = mid(&tg, FODDER);
    int c2 = mid(&tg, MUS_LIVE);
    if (c1 < 0 || c2 < 0) return;
    test_add_to_discard(&tg, c1);
    test_add_to_discard(&tg, c2);
    int deck_before = tg.state.p[0].deck.n;

    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", Q_CARD);
    if (!rc) return;
    drain(&tg, 1, 15);

    CHECK(bag_has(&tg.state.p[0].deck, c1) &&
          bag_has(&tg.state.p[0].deck, c2),
          "%s: both chosen waitroom cards are in the deck", Q_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, c1) &&
          !bag_has(&tg.state.p[0].discard, c2),
          "%s: they left the waitroom", Q_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 2,
             "%s: the deck grew by the two returned cards", Q_CARD);
    CHECK(is_waited(me), "%s: the self-wait cost was paid", Q_CARD);
}

/* -- registry ----------------------------------------------------------- */

static void (*const CASE_FNS[])(void) = {
    case_M_energy_paid_draws,
    case_M_no_energy_no_draw,
    case_N_recovers_niji_live,
    case_O_recovers_mus_live,
    case_P_look_two_take_one,
    case_Q_moves_two_to_deck_bottom,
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
    printf("==== test_ability_coverage_kidou_paid (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== kidou_paid: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
