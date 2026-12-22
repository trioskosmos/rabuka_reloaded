/* test_ability_coverage_deck_order_more.c
 *
 * COVERAGE suite for abilities that move cards between the waitroom and the
 * deck / hand, with a printed filter that the outcome can see. Each positive
 * puts an INELIGIBLE card first in the source zone, so "the eligible one was
 * moved" is only true if the filter really ran; each negative keeps the same
 * board with only ineligible cards and proves nothing moves.
 *
 *   V. PL!HS-bp8-009-N 登場 コスト9以下のメンバーカード1枚を控え室からデッキの一番上に置いてもよい。
 *   W. PL!-bp8-014-N  登場 ブレードハートを持たない『μ's』のメンバーカード2枚を好きな順番で
 *                      デッキの下に置いてもよい：カードを1枚引く。
 *   X. PL!N-bp5-022-N 登場 任意:手札を1枚控え室に置く：
 *                      自分の控え室から『虹ヶ咲』のライブカードを1枚手札に加える。
 *   Y. PL!HS-bp8-016-N ライブ成功時 任意:手札を2枚控え室に置く：
 *                      自分の控え室からスコア3以下の『蓮ノ空』のライブカード1枚を手札に加える。
 *
 * RUST TWINS
 *   .../rules/ver109_bp08_wave11_test.rs            (PL!HS-bp8-009)
 *   .../rules/ver109_bp08_wave9_test.rs             (PL!-bp8-014)
 *   .../rules/ver109_bp08_sections26_37_test.rs     (PL!HS-bp8-016)
 *   .../effects/recover/to_hand/ (kidou recover cluster idiom)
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_deck_order_more\n"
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

/* -- trigger keywords, byte exact --------------------------------------- */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* -- fixtures ----------------------------------------------------------- */

#define FILLER        "PL!-sd1-010-SD"  /* μ's member, cost 4, HAS blade heart */
#define FODDER        "PL!-sd1-012-SD"  /* μ's member, no blade heart          */
#define MUS_NB_2      "PL!-sd1-016-SD"  /* μ's member, no blade heart          */
#define COST15        "PL!-sd1-009-SD"  /* member, cost 15                     */
#define COST4         "PL!N-PR-004-PR"  /* member, cost 4                      */
#define NIJI_LIVE     "PL!N-bp1-025-L"  /* 虹ヶ咲 live                         */
#define MUS_LIVE      "PL!-sd1-019-SD"  /* μ's live                            */
#define HS_LIVE_1     "PL!HS-bp1-019-L" /* 蓮ノ空 live, score 1                */
#define HS_LIVE_7     "PL!HS-bp5-018-L" /* 蓮ノ空 live, score 7                */

/* -- prompt plumbing ---------------------------------------------------- */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Pay/skip gates take option 1 (PAY); SelectCard takes its full count;
 * everything else takes option 0. */
static int drain(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int idx[8];
            int n = test_pending_choice_count(g);
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET &&
                   strstr(c->target, "pay_optional_cost")) {
            test_resume_choice(g, 1);  /* 0=SKIP 1=PAY */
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

/* -- V. PL!HS-bp8-009-N: put a cost<=9 member from discard on deck top ---- */

#define V_CARD "PL!HS-bp8-009-N"

static void case_V_cost9_to_deck_top(void)
{
    int me = stage_and_fill(V_CARD);
    if (me < 0) return;
    int over = mid(&tg, COST15);
    int under = mid(&tg, COST4);
    if (over < 0 || under < 0) return;
    test_add_to_discard(&tg, over);    /* invalid FIRST: filter is the discriminator */
    test_add_to_discard(&tg, under);
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", V_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK(bag_has(&tg.state.p[0].discard, over),
          "%s: the cost-15 member stays in the waitroom", V_CARD);
    CHECK(!bag_has(&tg.state.p[0].discard, under),
          "%s: the cost-4 member left the waitroom", V_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 1,
             "%s: the member went to the deck", V_CARD);
    CHECK_EQ(tg.state.p[0].deck.cards[0], under,
             "%s: it landed on TOP of the deck", V_CARD);
}

static void case_V_no_cheap_member_no_prompt(void)
{
    int me = stage_and_fill(V_CARD);
    if (me < 0) return;
    int over = mid(&tg, COST15);
    if (over < 0) return;
    test_add_to_discard(&tg, over);
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", V_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK(bag_has(&tg.state.p[0].discard, over),
          "%s: nothing eligible -> the member stays in the waitroom", V_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before,
             "%s: nothing is put on the deck", V_CARD);
}

/* -- W. PL!-bp8-014-N: two blade-less μ's members to the bottom, draw 1 --- */

#define W_CARD "PL!-bp8-014-N"

static void case_W_two_members_draw(void)
{
    int me = stage_and_fill(W_CARD);
    if (me < 0) return;
    int with_blade = mid(&tg, FILLER);
    int nb1 = mid(&tg, FODDER);
    int nb2 = mid(&tg, MUS_NB_2);
    if (with_blade < 0 || nb1 < 0 || nb2 < 0) return;
    test_add_to_discard(&tg, with_blade);  /* ineligible FIRST */
    test_add_to_discard(&tg, nb1);
    test_add_to_discard(&tg, nb2);
    int hand_before = tg.state.p[0].hand.n;
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", W_CARD);
    if (!fired) return;
    drain(&tg, 20);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before + 1,
             "%s: one card is drawn after paying", W_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 1,
             "%s: two members to the bottom, one card drawn", W_CARD);
    CHECK(bag_has(&tg.state.p[0].deck, nb1) && bag_has(&tg.state.p[0].deck, nb2),
          "%s: both blade-less μ's members are in the deck", W_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, with_blade),
          "%s: the blade-heart member stays in the waitroom", W_CARD);
}

static void case_W_no_eligible_no_draw(void)
{
    int me = stage_and_fill(W_CARD);
    if (me < 0) return;
    int with_blade = mid(&tg, FILLER);
    if (with_blade < 0) return;
    test_add_to_discard(&tg, with_blade);
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", W_CARD);
    if (!fired) return;
    drain(&tg, 20);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: the optional cost was declined -> no draw", W_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, with_blade),
          "%s: the ineligible member stays put", W_CARD);
}

/* -- X. PL!N-bp5-022-N: optional discard -> recover a 虹ヶ咲 live --------- */

#define X_CARD "PL!N-bp5-022-N"

static void case_X_recovers_niji_live(void)
{
    int me = stage_and_fill(X_CARD);
    if (me < 0) return;
    int fodder = mid(&tg, FODDER);
    int target = mid(&tg, NIJI_LIVE);
    int decoy  = mid(&tg, MUS_LIVE);
    if (fodder < 0 || target < 0 || decoy < 0) return;
    test_add_to_hand(&tg, fodder);
    test_add_to_discard(&tg, decoy);   /* decoy FIRST */
    test_add_to_discard(&tg, target);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", X_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK(bag_has(&tg.state.p[0].hand, target),
          "%s: the 虹ヶ咲 live is recovered", X_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, decoy),
          "%s: the μ's live decoy stays in the waitroom", X_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", X_CARD);
}

static void case_X_no_hand_card_no_recover(void)
{
    int me = stage_and_fill(X_CARD);
    if (me < 0) return;
    int target = mid(&tg, NIJI_LIVE);
    if (target < 0) return;
    test_add_to_discard(&tg, target);
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", X_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: no discard cost, the recoverable live is not taken", X_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, target),
          "%s: it stays in the waitroom", X_CARD);
}

/* -- Y. PL!HS-bp8-016-N: discard 2 -> recover score<=3 蓮ノ空 live -------- */

#define Y_CARD "PL!HS-bp8-016-N"

static void case_Y_recovers_low_score_hs_live(void)
{
    int me = stage_and_fill(Y_CARD);
    if (me < 0) return;
    int f1 = mid(&tg, FODDER);
    int f2 = mid(&tg, MUS_NB_2);
    int high = mid(&tg, HS_LIVE_7);
    int low  = mid(&tg, HS_LIVE_1);
    if (f1 < 0 || f2 < 0 || high < 0 || low < 0) return;
    test_add_to_live(&tg, me);
    test_add_to_hand(&tg, f1);
    test_add_to_hand(&tg, f2);
    test_add_to_discard(&tg, high);   /* ineligible FIRST */
    test_add_to_discard(&tg, low);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Y_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK(bag_has(&tg.state.p[0].hand, low),
          "%s: the score<=3 蓮ノ空 live is recovered", Y_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, high),
          "%s: the score-7 蓮ノ空 live stays in the waitroom", Y_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, f1) &&
          bag_has(&tg.state.p[0].discard, f2),
          "%s: both discard-cost cards were paid", Y_CARD);
}

static void case_Y_declined_no_recover(void)
{
    int me = stage_and_fill(Y_CARD);
    if (me < 0) return;
    int high = mid(&tg, HS_LIVE_7);
    if (high < 0) return;
    test_add_to_live(&tg, me);
    test_add_to_discard(&tg, high);
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Y_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before,
             "%s: no fodder in hand -> the cost is unpaid, nothing recovered",
             Y_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, high),
          "%s: the score-7 live stays in the waitroom", Y_CARD);
}

/* -- Y2. PL!HS-bp8-022-L ab#1: live success recover a 蓮ノ空 live -------- */

#define Y2_CARD "PL!HS-bp8-022-L"

static void case_Y2_recovers_hs_live(void)
{
    test_game_new(&tg);
    int me = mid(&tg, Y2_CARD);
    if (!pin_id(me, Y2_CARD)) return;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    test_add_to_live(&tg, me);
    int decoy = mid(&tg, MUS_LIVE);
    int target = mid(&tg, HS_LIVE_1);
    if (decoy < 0 || target < 0) return;
    test_add_to_discard(&tg, decoy);   /* wrong group FIRST */
    test_add_to_discard(&tg, target);
    test_recalc(&tg);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", Y2_CARD);
    if (!fired) return;
    drain(&tg, 15);

    CHECK(bag_has(&tg.state.p[0].hand, target),
          "%s: the 蓮ノ空 live is recovered", Y2_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, decoy),
          "%s: the μ's live decoy stays in the waitroom", Y2_CARD);
}

/* -- registry ----------------------------------------------------------- */

static void (*const CASE_FNS[])(void) = {
    case_V_cost9_to_deck_top,
    case_V_no_cheap_member_no_prompt,
    case_W_two_members_draw,
    case_W_no_eligible_no_draw,
    case_X_recovers_niji_live,
    case_X_no_hand_card_no_recover,
    case_Y_recovers_low_score_hs_live,
    case_Y_declined_no_recover,
    case_Y2_recovers_hs_live,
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
    printf("==== test_ability_coverage_deck_order_more (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== deck_order_more: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
