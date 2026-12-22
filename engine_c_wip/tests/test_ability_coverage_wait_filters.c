/* test_ability_coverage_wait_filters.c
 *
 * COVERAGE suite for abilities that WAIT one (or two) opponent members under a
 * printed filter and a gate on our own board. Every case asserts the POSITIVE
 * (the member inside the filter is waited) and, on the SAME board, the NEGATIVE
 * (a member just outside it is not). A wait effect that ignores its filter
 * passes the positive alone, which is why the pair is mandatory.
 *
 *   H. PL!-pb2-006-PP 起動 ターン1回 このメンバーをウェイトにし、手札を1枚控え室に置く：
 *        相手のステージにいる元々持つハートの数が1つ以下のメンバー1人をウェイトにする。
 *   I. PL!-pb2-024-N ライブ開始時 自分のステージにいるメンバーが『BiBi』のみの場合、
 *        相手のステージにいるコスト2以下のメンバー1人をウェイトにする。
 *   J. PL!-pb2-029-N 登場/ライブ開始時 自分のステージにいるメンバーが『μ's』のみの場合、
 *        相手のステージにいる元々持つブレードの数が2つ以下のメンバー1人をウェイトにする。
 *   K. PL!-bp8-011-N ライブ開始時 自分の成功ライブカード置き場にあるカードのスコアの合計が
 *        6以上の場合、相手のステージにいる元々持つブレードの数が3つ以下のメンバー1人をウェイトにする。
 *   L. PL!N-bp4-005-P 登場 任意:手札を1枚控え室に置く：相手のステージにいるコスト4以下の
 *        メンバーを2人までウェイトにする。
 *
 * RUST TWINS
 *   .../effects/state/wait_activation/pb2_live_start_wait_opponent_low_printed_hearts_pl_pb2_006_pp_test.rs
 *   .../effects/state/wait_activation/pb2_live_start_bibi_only_waits_opponent_cost_two_pl_pb2_024_n_test.rs
 *   .../effects/state/wait_activation/live_start_wait_opponent_low_blade_mus_only_pl_pb2_029_n_test.rs
 *   .../effects/state/wait_activation/pb2_debut_wait_opponent_blade_two_or_less_pl_pb2_029_n_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_wait_filters\n"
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

/* -- trigger keywords, byte exact --------------------------------------- */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"

/* -- fixtures ----------------------------------------------------------- */

#define FILLER        "PL!-sd1-010-SD"  /* μ's member, 2 hearts, cost 4, blade 1 */
#define LOW_HEARTS    "PL!-sd1-002-SD"  /* BiBi, 1 heart, cost 2, blade 1         */
#define HIGH_HEARTS   "PL!-sd1-009-SD"  /* BiBi, 6 hearts, cost 15, blade 5       */
#define MUS_BLADE3    "PL!-sd1-001-SD"  /* μ's member, blade 3                   */
#define NONMUS_MEMBER "PL!N-sd1-011-SD" /* not μ's                              */
#define SCORE6_LIVE   "PL!-bp3-021-L"   /* live, score 6                        */

/* -- prompt plumbing ---------------------------------------------------- */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer prompts: a SelectCard takes its full count (or skips when the
 * matching `select_*` flag is 0); a pay_optional_cost gate pays when `pay` is
 * set (option 1) and skips otherwise (option 0); other kinds take option 0.
 * Hand-zone selects and all other selects are controlled separately because
 * an optional discard cost and the effect's own target are both SelectCard. */
static int drain(TestGame *g, int pay, int select_hand, int select_cards,
                 int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int want = (c->zone[0] && !strcmp(c->zone, "hand"))
                       ? select_hand : select_cards;
            if (!want) { test_select_indices(g, NULL, 0); continue; }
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

/* Fresh game; stage `own` at center; opponent stage from `theirs`. */
static int setup_board(const char *own, const char *const *theirs, int n_theirs,
                       int *their_ids)
{
    test_game_new(&tg);
    int me = mid(&tg, own);
    if (!pin_id(me, own)) return -1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    int filler = mid(&tg, FILLER);
    if (filler < 0) return -1;
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);
    for (int i = 0; i < n_theirs; i++) {
        their_ids[i] = mid(&tg, theirs[i]);
        if (their_ids[i] < 0) return -1;
        tg.state.p[1].stage[i] = their_ids[i];
        tg.state.p[1].stage_wait[i] = 0;
    }
    test_recalc(&tg);
    return me;
}

/* -- H. PL!-pb2-006-PP: 起動 wait a 1-or-fewer-printed-heart opponent ---- */

#define H_CARD "PL!-pb2-006-PP"

static int setup_H(int *low, int *high)
{
    const char *theirs[2] = { HIGH_HEARTS, LOW_HEARTS };  /* low at index 1 */
    int ids[2];
    int me = setup_board(H_CARD, theirs, 2, ids);
    if (me < 0) return -1;
    *high = ids[0];
    *low = ids[1];
    int fodder = mid(&tg, FILLER);
    if (fodder < 0) return -1;
    test_add_to_hand(&tg, fodder);
    return me;
}

static void case_H_waits_low_heart_member(void)
{
    int low, high;
    int me = setup_H(&low, &high);
    if (me < 0) return;
    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", H_CARD);
    if (!rc) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(is_waited(low), "%s: the 1-heart member is waited", H_CARD);
    CHECK(!is_waited(high), "%s: the 6-heart member is NOT waited", H_CARD);
    CHECK(is_waited(me), "%s: the self-wait cost was paid", H_CARD);
}

static void case_H_no_low_heart_member_no_prompt(void)
{
    const char *theirs[1] = { HIGH_HEARTS };
    int ids[1];
    int me = setup_board(H_CARD, theirs, 1, ids);
    if (me < 0) return;
    int fodder = mid(&tg, FILLER);
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    int rc = test_activate_ability(&tg, me);
    CHECK_EQ(rc, 1, "%s: the 起動 ability is accepted", H_CARD);
    if (!rc) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(!is_waited(ids[0]), "%s: no eligible target -> nobody is waited", H_CARD);
    CHECK(!pending(&tg), "%s: no target prompt survives", H_CARD);
}

/* -- I. PL!-pb2-024-N: live start, all-BiBi gate, wait cost<=2 ---------- */

#define I_CARD "PL!-pb2-024-N"

static int setup_I(int with_non_bibi, int *cheap, int *dear)
{
    const char *theirs[2] = { FILLER, LOW_HEARTS };  /* cheap at index 1 */
    int ids[2];
    int me = setup_board(I_CARD, theirs, 2, ids);
    if (me < 0) return -1;
    *dear = ids[0];
    *cheap = ids[1];
    int buddy = mid(&tg, with_non_bibi ? NONMUS_MEMBER : LOW_HEARTS);
    if (buddy < 0) return -1;
    tg.state.p[0].stage[0] = buddy;
    tg.state.p[0].stage_wait[0] = 0;
    test_recalc(&tg);
    return me;
}

static void case_I_all_bibi_waits_cheap(void)
{
    int cheap, dear;
    int me = setup_I(0, &cheap, &dear);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", I_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(is_waited(cheap), "%s: the cost-2 opponent is waited", I_CARD);
    CHECK(!is_waited(dear), "%s: the cost-4 opponent is NOT waited", I_CARD);
}

static void case_I_non_bibi_blocks(void)
{
    int cheap, dear;
    int me = setup_I(1, &cheap, &dear);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", I_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(!is_waited(cheap), "%s: a non-BiBi ally blocks the wait", I_CARD);
    CHECK(!is_waited(dear), "%s: and the over-cost one stays up too", I_CARD);
}

/* -- J. PL!-pb2-029-N: debut, all-μ's gate, wait printed blade<=2 ------- */

#define J_CARD "PL!-pb2-029-N"

static int setup_J(int with_non_mus, int *low_blade, int *high_blade)
{
    const char *theirs[2] = { MUS_BLADE3, LOW_HEARTS };  /* low blade idx 1 */
    int ids[2];
    int me = setup_board(J_CARD, theirs, 2, ids);
    if (me < 0) return -1;
    *high_blade = ids[0];
    *low_blade = ids[1];
    int buddy = mid(&tg, with_non_mus ? NONMUS_MEMBER : FILLER);
    if (buddy < 0) return -1;
    tg.state.p[0].stage[0] = buddy;
    tg.state.p[0].stage_wait[0] = 0;
    test_recalc(&tg);
    return me;
}

static void case_J_all_mus_waits_low_blade(void)
{
    int low_blade, high_blade;
    int me = setup_J(0, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", J_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(is_waited(low_blade), "%s: the blade-1 opponent is waited", J_CARD);
    CHECK(!is_waited(high_blade), "%s: the blade-3 opponent is NOT waited", J_CARD);
}

static void case_J_non_mus_blocks(void)
{
    int low_blade, high_blade;
    int me = setup_J(1, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", J_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(!is_waited(low_blade), "%s: a non-μ's ally blocks the wait", J_CARD);
    CHECK(!is_waited(high_blade), "%s: nobody is waited", J_CARD);
}

/* -- K. PL!-bp8-011-N: live start, success score sum>=6, wait blade<=3 -- */

#define K_CARD "PL!-bp8-011-N"

static int setup_K(int with_success, int *low_blade, int *high_blade)
{
    const char *theirs[2] = { HIGH_HEARTS, MUS_BLADE3 };  /* blade3 idx 1 */
    int ids[2];
    int me = setup_board(K_CARD, theirs, 2, ids);
    if (me < 0) return -1;
    *high_blade = ids[0];
    *low_blade = ids[1];
    if (with_success) {
        int live = mid(&tg, SCORE6_LIVE);
        if (live < 0) return -1;
        test_add_to_success(&tg, live);
    }
    test_recalc(&tg);
    return me;
}

static void case_K_score_sum_waits_blade3(void)
{
    int low_blade, high_blade;
    int me = setup_K(1, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", K_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(is_waited(low_blade), "%s: the blade-3 opponent is waited", K_CARD);
    CHECK(!is_waited(high_blade), "%s: the blade-5 opponent is NOT waited", K_CARD);
}

static void case_K_low_success_score_blocks(void)
{
    int low_blade, high_blade;
    int me = setup_K(0, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", K_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 15);

    CHECK(!is_waited(low_blade), "%s: success score sum < 6 blocks the wait", K_CARD);
    CHECK(!is_waited(high_blade), "%s: nobody is waited", K_CARD);
}

/* -- L. PL!N-bp4-005-P: debut optional discard, wait up to 2 cost<=4 --- */

#define L_CARD "PL!N-bp4-005-P"

static int setup_L(int *c2, int *c4, int *c9)
{
    const char *theirs[3] = { HIGH_HEARTS, LOW_HEARTS, FILLER };
    /* HIGH_HEARTS cost 15 (ineligible), LOW_HEARTS cost 2, FILLER cost 4 */
    int ids[3];
    int me = setup_board(L_CARD, theirs, 3, ids);
    if (me < 0) return -1;
    *c9 = ids[0];
    *c2 = ids[1];
    *c4 = ids[2];
    int fodder = mid(&tg, MUS_BLADE3);
    if (fodder < 0) return -1;
    test_add_to_hand(&tg, fodder);
    return me;
}

static void case_L_waits_two_cheap(void)
{
    int c2, c4, c9;
    int me = setup_L(&c2, &c4, &c9);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", L_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 20);

    CHECK(is_waited(c2), "%s: cost-2 opponent waited", L_CARD);
    CHECK(is_waited(c4), "%s: cost-4 opponent waited (the '2人まで' half)", L_CARD);
    CHECK(!is_waited(c9), "%s: cost-15 opponent is NOT waited", L_CARD);
}

static void case_L_declined_cost_waits_nobody(void)
{
    int c2, c4, c9;
    int me = setup_L(&c2, &c4, &c9);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", L_CARD);
    if (!fired) return;
    drain(&tg, 0, 0, 1, 20);   /* decline the optional discard */

    CHECK(!is_waited(c2), "%s: declining the cost waits nobody", L_CARD);
    CHECK(!is_waited(c4), "%s: declining the cost waits nobody", L_CARD);
    CHECK(!is_waited(c9), "%s: declining the cost waits nobody", L_CARD);
}

/* -- M2. PL!S-pb2-026-N: debut, 3 distinct-name Guilty Kiss members from
 * discard to deck bottom -> wait opponent printed blade<=2 ----------------- */

#define M2_CARD "PL!S-pb2-026-N"
#define GK_A "PL!S-PR-018-PR"  /* 津島善子 */
#define GK_B "PL!S-PR-014-PR"  /* 桜内梨子 */
#define GK_C "PL!S-PR-020-PR"  /* 小原鞠莉 */

static int setup_M2(int n_gk, int *low_blade, int *high_blade)
{
    const char *theirs[2] = { MUS_BLADE3, LOW_HEARTS };  /* blade3 idx 0 */
    int ids[2];
    int me = setup_board(M2_CARD, theirs, 2, ids);
    if (me < 0) return -1;
    *high_blade = ids[0];
    *low_blade = ids[1];
    const char *gk[3] = { GK_A, GK_B, GK_C };
    for (int i = 0; i < n_gk; i++) {
        int id = mid(&tg, gk[i]);
        if (id < 0) return -1;
        test_add_to_discard(&tg, id);
    }
    return me;
}

static void case_M2_paid_cost_waits_blade2(void)
{
    int low_blade, high_blade;
    int me = setup_M2(3, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", M2_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 20);

    CHECK(is_waited(low_blade), "%s: the blade-1 opponent is waited", M2_CARD);
    CHECK(!is_waited(high_blade), "%s: the blade-3 opponent is NOT waited", M2_CARD);
}

static void case_M2_short_cost_waits_nobody(void)
{
    int low_blade, high_blade;
    int me = setup_M2(2, &low_blade, &high_blade);
    if (me < 0) return;
    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", M2_CARD);
    if (!fired) return;
    drain(&tg, 1, 1, 1, 20);

    CHECK(!is_waited(low_blade), "%s: only 2 GK members -> cost unpaid", M2_CARD);
    CHECK(!is_waited(high_blade), "%s: nobody is waited", M2_CARD);
}

/* -- registry ----------------------------------------------------------- */

static void (*const CASE_FNS[])(void) = {
    case_H_waits_low_heart_member,
    case_H_no_low_heart_member_no_prompt,
    case_I_all_bibi_waits_cheap,
    case_I_non_bibi_blocks,
    case_J_all_mus_waits_low_blade,
    case_J_non_mus_blocks,
    case_K_score_sum_waits_blade3,
    case_K_low_success_score_blocks,
    case_L_waits_two_cheap,
    case_L_declined_cost_waits_nobody,
    case_M2_paid_cost_waits_blade2,
    case_M2_short_cost_waits_nobody,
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
    printf("==== test_ability_coverage_wait_filters (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) {
        char name[96];
        snprintf(name, sizeof name, "case_%02d", i);
        run(name, CASE_FNS[i]);
    }

    printf("\n==== wait_filters: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
