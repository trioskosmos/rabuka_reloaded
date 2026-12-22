/* test_ability_coverage_final_s.c
 *
 * LAST-WAVE COVERAGE suite for PL!S cards no other C test names:
 *
 *   S1. PL!S-PR-046-PR 渡辺 曜  ライブ成功時:
 *       エールにより公開された相手のカードの中にライブカードがある場合、
 *       カードを1枚引く。
 *       twin: engine/tests/test_modules/effects/draw/flat/
 *             live_success_opponent_revealed_live_draw_pl_s_pr_046_pr_test.rs
 *
 *   S2. PL!S-pb1-008-P＋ 小原鞠莉 ライブ開始時:
 *       自分か相手を選ぶ。自分は、そのプレイヤーのデッキの上からカードを2枚見る。
 *       その中から好きな枚数を好きな順番でデッキの上に置き、残りを控え室に置く。
 *       twin: engine/tests/test_modules/effects/choice/target_player/
 *             chosen_player_look_two_reorder_discard_test.rs
 *
 *   S3. PL!S-pb2-042-L New Romantic Sailors ライブ開始時:
 *       名前の異なる『Guilty Kiss』のメンバー2人をウェイトにしてもよい：
 *       このカードのスコアを＋１する。その後、自分のステージにいる
 *       『Guilty Kiss』のメンバー1人が持つ登場能力1つを発動させてもよい。
 *       twin: engine/tests/test_modules/effects/state/wait_activation/
 *             new_romantic_sailors_pb2_042_wait2_activate_debut_test.rs
 *
 * Every case drives the card's own printed ability and asserts an observable
 * outcome; every negative keeps the board and breaks ONE gate.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_final_s\n"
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

static int printed_score_of(int cid)
{
    Card c;
    int v = -1;
    if (cid >= 0 && rb_decode_card_by_index((uint32_t)cid, &c)) {
        v = (int)c.score;
        rb_free_card(&c);
    }
    return v;
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void trace_prompt(const char *tag)
{
    if (!getenv("RB_COV_DEBUG")) return;
    const RbChoice *c = rb_get_pending_choice(&tg.state);
    fprintf(stderr, "[%s] kind=%d target='%s' zone='%s' count=%d allow_skip=%d\n",
            tag, c ? (int)c->kind : -1,
            c && c->target[0] ? c->target : "",
            c && c->zone[0] ? c->zone : "",
            test_pending_choice_count(&tg), c ? c->allow_skip : -1);
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER "PL!-sd1-010-SD"

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ══════════════════════════════════════════════════════════════════════════
 * S1. PL!S-PR-046-PR -- ライブ成功時: a live card among the yell reveals
 *     draws one.
 * ════════════════════════════════════════════════════════════════════════ */
#define S1_CARD "PL!S-PR-046-PR"
#define S1_LIVE "PL!-sd1-019-SD"    /* a live card */
#define S1_MEMBER "PL!-sd1-010-SD"  /* a member card */

static void s1_live_success(int with_live)
{
    test_game_new(&tg);
    int me = mid(&tg, S1_CARD);
    int live = mid(&tg, S1_LIVE);
    int member = mid(&tg, S1_MEMBER);
    int filler = mid(&tg, FILLER);
    if (!pin_id(me, S1_CARD) || !pin_id(live, S1_LIVE) ||
        !pin_id(member, S1_MEMBER)) return;
    if (!rb_card_is_live(live)) {
        checks++; failures++;
        fprintf(stderr, "SETUP BUG: %s is not a live card in this database\n", S1_LIVE);
        return;
    }

    test_fill_decks(&tg, filler);
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;

    /* The yell-revealed pool: the live under test plus a non-live decoy, so a
     * "first revealed card" shortcut cannot pass the positive by accident. */
    rb_gsc_push_revealed_card(&tg.state, with_live ? live : member);
    rb_gsc_push_revealed_card(&tg.state, member);
    test_recalc(&tg);

    int deck0 = tg.state.p[0].deck.n;
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", S1_CARD);
    int guard = 0;
    while (pending(&tg) && guard++ < 8) rb_resume_with_choice(&tg.state, 0);

    if (with_live) {
        CHECK_EQ(tg.state.p[0].deck.n, deck0 - 1,
                 "%s: a revealed live card draws one", S1_CARD);
        CHECK_EQ(tg.state.p[0].hand.n, hand0 + 1,
                 "%s: the drawn card reached the hand", S1_CARD);
    } else {
        CHECK_EQ(tg.state.p[0].deck.n, deck0,
                 "%s: no revealed live card -> no draw", S1_CARD);
        CHECK_EQ(tg.state.p[0].hand.n, hand0,
                 "%s: and nothing reached the hand", S1_CARD);
    }
}

/* ══════════════════════════════════════════════════════════════════════════
 * S2. PL!S-pb1-008-P＋ -- ライブ開始時: choose self or opponent, look at the
 *     top two of that player's deck, put any number back on top in any order,
 *     the rest to the waitroom.
 * ════════════════════════════════════════════════════════════════════════ */
#define S2_CARD "PL!S-pb1-008-P\xEF\xBC\x8B"

static void s2_live_start(int choose_opp, int keep_back)
{
    test_game_new(&tg);
    int me = mid(&tg, S2_CARD);
    int filler = mid(&tg, FILLER);
    int top1 = mid(&tg, FILLER);
    int top2 = mid(&tg, FILLER);
    if (!pin_id(me, S2_CARD)) return;

    tg.state.p[0].stage[0] = me;
    tg.state.p[0].stage_wait[0] = 0;
    for (int pl = 0; pl < 2; pl++)
        for (int i = 0; i < 12; i++) test_add_to_deck_pl(&tg, pl, filler);
    test_insert_deck_top(&tg, choose_opp ? 1 : 0, top2);
    test_insert_deck_top(&tg, choose_opp ? 1 : 0, top1);
    test_recalc(&tg);

    int pl = choose_opp ? 1 : 0;
    int deck0 = tg.state.p[pl].deck.n;
    int wait0 = tg.state.p[pl].discard.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", S2_CARD);

    int guard = 0;
    int taken = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        trace_prompt("S2");
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_TARGET) {
            /* first target prompt = self/opponent; later ones are optional
             * legs -- take option 0 (decline/skip). */
            int opt = 0;
            if (guard == 1) opt = choose_opp ? 1 : 0;
            rb_resume_with_choice(&tg.state, opt);
        } else if (c->kind == RB_CHOICE_SELECT_CARD &&
                   c->zone[0] && !strcmp(c->zone, "looked_at")) {
            /* The first answer keeps `keep_back`; the any_number re-prompt for
             * the remainder is then SKIPPED (the Rust twin's drain_choices
             * declines what it can), which is the answer that decides where the
             * unkept cards go. */
            int idx[2] = { 0, 1 };
            int n = taken ? 0 : keep_back;
            int cap = test_pending_choice_count(&tg);
            if (cap >= 0 && n > cap) n = cap;
            if (n > 2) n = 2;
            taken += n;
            rb_resume_with_choice_indices(&tg.state, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(&tg);
            int idx[4] = { 0, 1, 2, 3 };
            if (n < 1) n = 1;
            if (n > 4) n = 4;
            rb_resume_with_choice_indices(&tg.state, idx, n);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }

    /* Both top cards were looked at. `keep_back` of them return to the top
     * (in the chosen order); the rest go to the waitroom. */
    CHECK_EQ(tg.state.p[pl].deck.n, deck0 - (2 - keep_back),
             "%s: %d of the two looked cards leave the chosen deck",
             S2_CARD, 2 - keep_back);
    CHECK_EQ(tg.state.p[pl].discard.n, wait0 + (2 - keep_back),
             "%s: the unkept looked cards go to that player's waitroom", S2_CARD);
    /* The OTHER seat's deck is untouched: the choice really picks a seat. */
    CHECK_EQ(tg.state.p[choose_opp ? 0 : 1].deck.n, 12,
             "%s: the unchosen seat's deck is untouched", S2_CARD);
}

/* ══════════════════════════════════════════════════════════════════════════
 * S3. PL!S-pb2-042-L -- ライブ開始時: optional cost (wait 2 distinct-name
 *     Guilty Kiss members) -> this card's score +1 -> optionally activate one
 *     Debut ability of a Guilty Kiss member.
 * ════════════════════════════════════════════════════════════════════════ */
#define S3_LIVE  "PL!S-pb2-042-L"
#define S3_YOSHI "PL!S-pb2-015-P\xEF\xBC\x8B"  /* 津島善子, GK */
#define S3_RIKO  "PL!S-pb2-011-P\xEF\xBC\x8B"  /* 桜内梨子, GK */
#define S3_MARI  "PL!S-pb2-008-PP"             /* 小原鞠莉, GK */

static void s3_wait_cost(int pay)
{
    test_game_new(&tg);
    int live = mid(&tg, S3_LIVE);
    int yoshi = mid(&tg, S3_YOSHI);
    int riko = mid(&tg, S3_RIKO);
    int mari = mid(&tg, S3_MARI);
    int filler = mid(&tg, FILLER);
    if (!pin_id(live, S3_LIVE) || !pin_id(yoshi, S3_YOSHI) ||
        !pin_id(riko, S3_RIKO) || !pin_id(mari, S3_MARI)) return;

    test_fill_decks(&tg, filler);
    test_add_to_live(&tg, live);
    tg.state.p[0].stage[0] = yoshi;
    tg.state.p[0].stage[1] = riko;
    tg.state.p[0].stage[2] = mari;
    for (int i = 0; i < 3; i++) tg.state.p[0].stage_wait[i] = 0;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", S3_LIVE);

    int saw_pay_gate = 0;
    int waited_by_cost = 0;
    int guard = 0;
    while (pending(&tg) && guard++ < 24) {
        const RbChoice *c = choice(&tg);
        trace_prompt("S3");
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_TARGET) {
            if (strstr(c->target, "pay_optional_cost")) {
                saw_pay_gate = 1;
                rb_resume_with_choice(&tg.state, pay ? 1 : 0);
            } else {
                rb_resume_with_choice(&tg.state, 0);
            }
        } else if (c->kind == RB_CHOICE_SELECT_CARD &&
                   c->zone[0] && !strcmp(c->zone, "stage") &&
                   test_pending_choice_count(&tg) == 2) {
            const int idx[2] = { 0, 1 };
            rb_resume_with_choice_indices(&tg.state, idx, 2);
            waited_by_cost = 1;
        } else if (c->kind == RB_CHOICE_SELECT_CARD) {
            /* the optional activation pick -- decline it */
            rb_resume_with_choice_indices(&tg.state, NULL, 0);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }

    CHECK(saw_pay_gate, "%s: the optional wait-2 cost gate is offered", S3_LIVE);
    CHECK_EQ(test_get_score_modifier(&tg, live), pay ? 1 : 0,
             "%s: %s the wait-2 cost", S3_LIVE,
             pay ? "paying it scores +1" : "declining it scores nothing");

    const char *oy = rb_mods_get_orientation(&tg.state.mods, yoshi);
    const char *or_ = rb_mods_get_orientation(&tg.state.mods, riko);
    const char *om = rb_mods_get_orientation(&tg.state.mods, mari);
    int waited = (oy && !strcmp(oy, "wait")) + (or_ && !strcmp(or_, "wait")) +
                 (om && !strcmp(om, "wait"));
    if (pay) {
        CHECK(waited_by_cost,
              "%s: the cost selection asked for two stage members", S3_LIVE);
        CHECK_EQ(waited, 2,
                 "%s: exactly the two chosen members are waited by the cost", S3_LIVE);
    } else {
        CHECK_EQ(waited, 0,
                 "%s: declining the cost waits nobody", S3_LIVE);
    }
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_s1_live(void)     { s1_live_success(1); }
static void case_s1_no_live(void)  { s1_live_success(0); }
static void case_s2_self_keep2(void) { s2_live_start(0, 2); }
static void case_s2_self_keep1(void) { s2_live_start(0, 1); }
static void case_s2_opp_keep2(void)  { s2_live_start(1, 2); }
static void case_s2_opp_keep1(void)  { s2_live_start(1, 1); }
static void case_s3_pay(void)      { s3_wait_cost(1); }
static void case_s3_decline(void)  { s3_wait_cost(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "s1_046_revealed_live", case_s1_live },
    { "s1_046_no_live",       case_s1_no_live },
    { "s2_008_self_keep2",     case_s2_self_keep2 },
    { "s2_008_self_keep1",     case_s2_self_keep1 },
    { "s2_008_opp_keep2",      case_s2_opp_keep2 },
    { "s2_008_opp_keep1",      case_s2_opp_keep1 },
    { "s3_042_pay",           case_s3_pay },
    { "s3_042_decline",       case_s3_decline },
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
    printf("==== test_ability_coverage_final_s (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== final_s: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
