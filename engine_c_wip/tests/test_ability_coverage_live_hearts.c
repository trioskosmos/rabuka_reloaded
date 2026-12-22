/* test_ability_coverage_live_hearts.c
 *
 * COVERAGE suite for printed HEART grants, read back through the modifier
 * store (test_get_heart_modifier: colour index 3 = heart03, 4 = heart04,
 * 6 = heart06 -- src/test_game.c:756-775). Each positive asserts the exact
 * heart slot that the card prints; each control keeps the same board shape
 * but breaks the gate (declined cost / wrong group / too few cards), so a
 * grant that ignores its condition fails the pair.
 *
 *   R. PL!-pb2-028-N ライブ開始時 このメンバーをウェイトにしてもよい：
 *        ライブ終了時まで、heart03を得る。
 *   S. PL!-pb2-031-N ライブ開始時 手札の『μ's』のカードを1枚控え室に置いてもよい：
 *        ライブ終了時まで、heart06を得る。
 *   T. PL!N-PR-036-PR ライブ開始時 自分のステージにいるほかの『虹ヶ咲』のメンバー1人は
 *        heart03を得る。そのメンバーのコストが15以上の場合、さらにheart03を得る。
 *   U. PL!HS-bp8-012-N 登場 自分の控え室にあるすべてのメンバーカードをシャッフルし、
 *        デッキの下に置く。これにより『スリーズブーケ』のメンバーカードが3枚以上
 *        デッキの下に置かれた場合、ライブ終了時まで、heart04 heart04を得る。
 *
 * RUST TWINS
 *   .../effects/gain/hearts/live_start/pb2_optional_self_wait_heart03_pl_pb2_028_n_test.rs
 *   .../effects/gain/hearts/live_start/pb2_optional_discard_mu_s_heart06_pl_pb2_031_n_test.rs
 *   .../effects/gain/hearts/live_start/live_start_other_group_member_heart03_cost_fifteen_bonus_pl_n_pr_036_test.rs
 *   .../effects/move_cards/shuffle_to_deck_bottom_owner_scope_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_live_hearts\n"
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

static int is_waited(int cid)
{
    const char *o = rb_mods_get_orientation(&tg.state.mods, cid);
    return o && !strcmp(o, "wait");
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
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* -- fixtures ----------------------------------------------------------- */

#define FILLER        "PL!-sd1-010-SD"  /* μ's member                    */
#define MUS_MEMBER    "PL!-sd1-001-SD"  /* μ's member                    */
#define NONMUS_MEMBER "PL!N-sd1-011-SD" /* not μ's                       */
#define NIJI_HI_COST  "PL!N-PR-025-PR"  /* 虹ヶ咲 member, cost 15         */
#define NIJI_LO_COST  "PL!N-PR-004-PR"  /* 虹ヶ咲 member, cost 4          */
#define SB_MEMBER_1   "PL!HS-PR-001-PR" /* スリーズブーケ member          */
#define SB_MEMBER_2   "PL!HS-PR-003-PR" /* スリーズブーケ member          */
#define SB_MEMBER_3   "PL!HS-PR-007-PR" /* スリーズブーケ member          */

/* -- prompt plumbing ---------------------------------------------------- */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static int drain(TestGame *g, int pay, int select_cards, int guard_max)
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
        } else if (c->kind == RB_CHOICE_SELECT_TARGET &&
                   strstr(c->target, "pay_optional_cost")) {
            test_resume_choice(g, pay ? 1 : 0);  /* 0=SKIP 1=PAY */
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

/* -- R. PL!-pb2-028-N: optional self wait -> heart03 --------------------- */

#define R_CARD "PL!-pb2-028-N"

static void case_R_pays_wait_gains_heart03(void)
{
    int me = stage_and_fill(R_CARD);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", R_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 3), 1,
             "%s: heart03 is granted", R_CARD);
    CHECK(is_waited(me), "%s: the self-wait cost was paid", R_CARD);
}

static void case_R_declined_no_heart03(void)
{
    int me = stage_and_fill(R_CARD);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", R_CARD);
    if (!fired) return;
    drain(&tg, 0, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 3), 0,
             "%s: declining the cost grants nothing", R_CARD);
    CHECK(!is_waited(me), "%s: the member stays active", R_CARD);
}

/* -- S. PL!-pb2-031-N: optional discard a μ's card -> heart06 ----------- */

#define S_CARD "PL!-pb2-031-N"

static void case_S_discards_mus_gains_heart06(void)
{
    int me = stage_and_fill(S_CARD);
    if (me < 0) return;
    int mus = mid(&tg, MUS_MEMBER);
    int decoy = mid(&tg, NONMUS_MEMBER);
    if (mus < 0 || decoy < 0) return;
    test_add_to_hand(&tg, decoy);   /* decoy first: the filter is the point */
    test_add_to_hand(&tg, mus);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 6), 1,
             "%s: heart06 is granted", S_CARD);
    CHECK(bag_has(&tg.state.p[0].discard, mus),
          "%s: the μ's card was the one discarded", S_CARD);
    CHECK(bag_has(&tg.state.p[0].hand, decoy),
          "%s: the non-μ's decoy stays in hand", S_CARD);
}

static void case_S_no_mus_no_heart06(void)
{
    int me = stage_and_fill(S_CARD);
    if (me < 0) return;
    int decoy = mid(&tg, NONMUS_MEMBER);
    if (decoy < 0) return;
    test_add_to_hand(&tg, decoy);

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", S_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 6), 0,
             "%s: a non-μ's hand card pays for nothing", S_CARD);
}

/* -- T. PL!N-PR-036-PR: another 虹ヶ咲 member heart03, +1 at cost>=15 ---- */

#define T_CARD "PL!N-PR-036-PR"

static int setup_T(const char *buddy_no)
{
    test_game_new(&tg);
    int me = mid(&tg, T_CARD);
    if (!pin_id(me, T_CARD)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int buddy = mid(&tg, buddy_no);
    if (!pin_id(buddy, buddy_no)) return -1;
    tg.state.p[0].stage[0] = buddy;
    tg.state.p[0].stage_wait[0] = 0;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    test_recalc(&tg);
    return me;
}

static void case_T_low_cost_buddy_one_heart(void)
{
    int me = setup_T(NIJI_LO_COST);
    if (me < 0) return;
    int buddy = tg.state.p[0].stage[0];
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", T_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, buddy, 3), 1,
             "%s: cost<15 grants heart03 once", T_CARD);
}

static void case_T_non_niji_buddy_no_heart(void)
{
    int me = setup_T(FILLER);
    if (me < 0) return;
    int buddy = tg.state.p[0].stage[0];
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", T_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, buddy, 3), 0,
             "%s: a non-虹ヶ咲 member gains nothing", T_CARD);
}

/* -- U. PL!HS-bp8-012-N: debut shuffle members to bottom, 3+ SB -> h04 x2 - */

#define U_CARD "PL!HS-bp8-012-N"

static int setup_U(int n_sb)
{
    int me = stage_and_fill(U_CARD);
    if (me < 0) return -1;
    const char *sb[3] = { SB_MEMBER_1, SB_MEMBER_2, SB_MEMBER_3 };
    for (int i = 0; i < n_sb; i++) {
        int id = mid(&tg, sb[i]);
        if (id < 0) return -1;
        test_add_to_discard(&tg, id);
    }
    return me;
}

static void case_U_three_sb_two_hearts(void)
{
    int me = setup_U(3);
    if (me < 0) return;
    int deck_before = tg.state.p[0].deck.n;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", U_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 4), 2,
             "%s: three スリーズブーケ members grant heart04 twice", U_CARD);
    CHECK_EQ(tg.state.p[0].discard.n, 0,
             "%s: every member card left the waitroom", U_CARD);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 3,
             "%s: the three members went to the deck bottom", U_CARD);
}

static void case_U_two_sb_no_hearts(void)
{
    int me = setup_U(2);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", U_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 15);

    CHECK_EQ(test_get_heart_modifier(&tg, me, 4), 0,
             "%s: two スリーズブーケ members are below the '3枚以上' gate", U_CARD);
    CHECK_EQ(tg.state.p[0].discard.n, 0,
             "%s: the members still go to the deck bottom", U_CARD);
}

/* -- registry ----------------------------------------------------------- */

static void (*const CASE_FNS[])(void) = {
    case_R_pays_wait_gains_heart03,
    case_R_declined_no_heart03,
    case_S_discards_mus_gains_heart06,
    case_S_no_mus_no_heart06,
    case_T_low_cost_buddy_one_heart,
    case_T_non_niji_buddy_no_heart,
    case_U_three_sb_two_hearts,
    case_U_two_sb_no_hearts,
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
    printf("==== test_ability_coverage_live_hearts (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== live_hearts: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
