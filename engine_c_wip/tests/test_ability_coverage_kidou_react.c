/* test_ability_coverage_kidou_react.c
 *
 * COVERAGE suite for three cards no C test named, all driven through the real
 * 起動 / ライブ成功時 paths:
 *
 *   A. PL!-PR-022-PR  起動: wait this member. If 星空 凛 OR 小泉花陽 is on
 *      stage, draw 2 and discard 1; if BOTH are, also reactivate her.
 *   B. PL!-PR-023-PR  起動: wait one member + discard one -> draw 1. Its 自動
 *      watcher gains a blade on the wait transition.
 *   C. PL!N-bp8-011-P ライブ成功時: may put the top 5 deck cards in the waitroom.
 *
 * RUST TWINS
 *   effects/state/wait_activation/
 *     self_wait_named_gate_draw_two_discard_one_reactivate_pl_pr_022_pr_test.rs
 *   effects/state/per_card/pr_023_kidou_wait_member_discard_draw_test.rs
 *   effects/gain/blades/per_card/pr_023_each_wait_transition_grants_blade_test.rs
 *   rules/ver109_bp08_wave11_late_test.rs:348-413
 *     mia_bp8_011_live_success_may_mill_five_from_the_deck_top
 *
 * Every negative keeps the board and breaks ONE gate (a name, a use limit, or
 * the optional-cost answer), so a green negative cannot be an inert ability.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_kidou_react\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

#define FILLER "PL!-sd1-010-SD"

/* ── plumbing ──────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static const char *orientation_of(TestGame *g, int cid)
{
    const char *o = rb_mods_get_orientation(&g->state.mods, cid);
    return o ? o : "none";
}

static void fill_deck(TestGame *g, int filler, int n)
{
    for (int i = 0; i < n; i++) test_add_to_deck(g, filler);
}

/* Generic drain for the 起動 chains: a stage SelectCard takes stage slot
 * `stage_pick`, a hand SelectCard takes index 0, an auto-ability offer
 * proceeds, anything else is declined. Returns the prompts seen. */
static int drain_activate(int stage_pick)
{
    int seen = 0;
    while (pending(&tg) && seen < 30) {
        seen++;
        const RbChoice *c = choice(&tg);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&tg.state, 0);
        } else if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
                   !strcmp(c->zone, "stage")) {
            rb_resume_with_choice_indices(&tg.state, (const int[]){ stage_pick }, 1);
        } else if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
                   !strcmp(c->zone, "hand")) {
            rb_resume_with_choice_indices(&tg.state, (const int[]){ 0 }, 1);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    return seen;
}

/* ── A. PL!-PR-022-PR ──────────────────────────────────────────────────── */

#define A_MAKI   "PL!-PR-022-PR"
#define A_RIN    "PL!-pb1-023-N"
#define A_HANAYO "PL!-pb1-026-N"
#define A_FILL_A "PL!-pb1-022-N"
#define A_FILL_B "PL!-bp5-018-N"
#define A_DUO    "PL!-pb2-000-R"

static int a_setup(int slot1, int slot2)
{
    test_game_new(&tg);
    int maki = mid(&tg, A_MAKI);
    if (!pin_id(maki, A_MAKI)) return -1;
    tg.state.p[0].stage[0] = maki;
    tg.state.p[0].stage[1] = slot1;
    tg.state.p[0].stage[2] = slot2;
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage_wait[i] = 0;
    tg.state.p[0].hand.n = 0;
    int filler = mid(&tg, FILLER);
    if (filler >= 0) fill_deck(&tg, filler, 40);
    return maki;
}

static void a_run(int mode)
{
    /* mode 0: no named member; 1: Rin only; 2: Rin + Hanayo;
     * 3: three unnamed; 4: DUO alone; 5: DUO + Rin */
    int maki;
    switch (mode) {
    case 0: maki = a_setup(-1, -1); break;
    case 1: maki = a_setup(mid(&tg, A_RIN), -1); break;
    case 2: maki = a_setup(mid(&tg, A_RIN), mid(&tg, A_HANAYO)); break;
    case 3: maki = a_setup(mid(&tg, A_FILL_A), mid(&tg, A_FILL_B)); break;
    case 4: maki = a_setup(mid(&tg, A_DUO), -1); break;
    default: maki = a_setup(mid(&tg, A_DUO), mid(&tg, A_RIN)); break;
    }
    if (maki < 0) return;

    int r = test_activate_ability(&tg, maki);
    CHECK_EQ(r, 1, "%s: the 起動 is accepted", A_MAKI);
    drain_activate(1);

    int draws = (mode == 0 || mode == 3) ? 0 : 1;
    CHECK_EQ(tg.state.p[0].hand.n, draws,
             "%s: draw 2 discard 1 leaves %d in hand (mode %d)",
             A_MAKI, draws, mode);
    int reactivated = (mode == 2 || mode == 5);
    if (reactivated)
        CHECK(strcmp(orientation_of(&tg, maki), "wait") != 0,
              "%s: both named members reactivate her", A_MAKI);
    else
        CHECK(!strcmp(orientation_of(&tg, maki), "wait"),
              "%s: the wait cost stands (mode %d)", A_MAKI, mode);
}

/* ── B. PL!-PR-023-PR ──────────────────────────────────────────────────── */

#define B_ERI    "PL!-PR-023-PR"
#define B_MEMBER "PL!-sd1-010-SD"


/* PR-023 ab#0: 自動 [ターン3回] -- whenever a stage member becomes wait, gain
 * a blade until live end. Driven through the sanctioned orientation writer
 * (rb_set_orientation, rabuka.h:4243-4246 = Rust GameState::set_orientation,
 * state_changes.rs:113-149) so the state-change event is really recorded. */
static void b_watch(void)
{
    test_game_new(&tg);
    int eri = mid(&tg, B_ERI);
    int ally = mid(&tg, B_MEMBER);
    if (!pin_id(eri, B_ERI)) return;
    tg.state.p[0].stage[0] = eri;
    tg.state.p[0].stage[1] = ally;
    tg.state.p[0].stage_wait[0] = 0;
    tg.state.p[0].stage_wait[1] = 0;
    int blade0 = test_get_blade_modifier(&tg, eri);

    rb_set_orientation(&tg.state, ally, "wait");
    rb_trigger_auto_abilities_for_player(&tg.state, 0);
    rb_process_pending_auto_abilities(&tg.state);
    drain_activate(1);

    CHECK(!strcmp(orientation_of(&tg, ally), "wait"),
          "%s: the ally really became wait", B_ERI);
    CHECK_EQ(test_get_blade_modifier(&tg, eri), blade0 + 1,
             "%s: one wait transition grants one blade", B_ERI);
}

/* ── C. PL!N-bp8-011-P: optional mill five ─────────────────────────────── */

#define C_MIA "PL!N-bp8-011-P"

static void c_run(int pay)
{
    test_game_new(&tg);
    int mia = mid(&tg, C_MIA);
    int filler = mid(&tg, FILLER);
    if (!pin_id(mia, C_MIA)) return;
    tg.state.p[0].stage[1] = mia;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[0].hand.n = 0;
    fill_deck(&tg, filler, 15);

    int top[5];
    const char *nos[5] = { "PL!-sd1-001-SD", "PL!S-bp2-011-N", "PL!S-PR-015-PR",
                          "PL!HS-bp2-002-P", "PL!N-bp1-001-R" };
    for (int i = 4; i >= 0; i--) {
        int c = mid(&tg, nos[i]);
        if (c < 0) return;
        top[i] = c;
        test_insert_deck_top(&tg, 0, c);
    }
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, mia, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", C_MIA);
    if (!fired) return;

    /* First prompt is the 「置いてもよい」 gate: option 0 is SKIP, option 1
     * is PAY (test_parity_live_start_blades.c:230-252). */
    int saw_gate = 0;
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&tg.state, 0);
        } else if (c && c->target[0] && strstr(c->target, "pay_optional_cost")) {
            saw_gate = 1;
            rb_resume_with_choice(&tg.state, pay ? 1 : 0);
        } else if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            rb_resume_with_choice_indices(&tg.state, (const int[]){ 0 }, 1);
        } else {
            rb_resume_with_choice(&tg.state, 0);
        }
    }
    CHECK(saw_gate, "%s: the mill is optional and ASKS", C_MIA);

    if (pay) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - 5,
                 "%s: exactly five cards left the deck", C_MIA);
        for (int i = 0; i < 5; i++)
            CHECK(test_zone_has_id(&tg, 0, "discard", top[i]),
                  "%s: marked top card %d reached the waitroom", C_MIA, i);
    } else {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: declining mills nothing", C_MIA);
        int first5 = 1;
        for (int i = 0; i < 5; i++)
            if (tg.state.p[0].deck.cards[i] != top[i]) first5 = 0;
        CHECK(first5, "%s: the five marked cards stay on top", C_MIA);
    }
}

/* ── C2. PL!N-bp8-011-P: the 自動 refresh watcher ──────────────────────── */

/* Rust rules/ver109_bp08_wave11_late_test.rs:415-463
   mia_bp8_011_refresh_draws_two_and_discards_one: a REAL refresh (empty deck,
   waitroom recycled) is what arms the watcher -- the deck->discard mill does
   NOT, because watch.rs:161-168 classifies this ability as DECK_REFRESHED, a
   pure-push event. */
static void c_refresh(void)
{
    test_game_new(&tg);
    int mia = mid(&tg, C_MIA);
    int filler = mid(&tg, FILLER);
    if (!pin_id(mia, C_MIA)) return;
    tg.state.p[0].stage[1] = mia;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[0].hand.n = 0;
    test_add_to_hand(&tg, filler);              /* one card before */
    tg.state.p[0].deck.n = 0;
    for (int i = 0; i < 6; i++) test_add_to_discard(&tg, filler);

    rb_player_refresh(&tg.state, 0);
    CHECK(tg.state.p[0].deck_refreshed_this_turn,
          "%s: setup -- the deck really refreshed", C_MIA);
    int deck_after_refresh = tg.state.p[0].deck.n;

    rb_trigger_auto_abilities_for_player(&tg.state, 0);
    rb_process_pending_auto_abilities(&tg.state);
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_AUTO_ABILITY)
            rb_resume_with_choice(&tg.state, 0);
        else if (c && c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
                 !strcmp(c->zone, "hand"))
            rb_resume_with_choice_indices(&tg.state, (const int[]){ 0 }, 1);
        else
            rb_resume_with_choice(&tg.state, 0);
    }
    CHECK_EQ(tg.state.p[0].hand.n, 2,
             "%s: one before + two drawn - one discarded = two", C_MIA);
    CHECK_EQ(tg.state.p[0].deck.n, deck_after_refresh - 2,
             "%s: exactly two cards were drawn", C_MIA);
    CHECK_EQ(tg.state.p[0].discard.n, 1,
             "%s: exactly one card was discarded", C_MIA);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_a_none(void)  { a_run(0); }
static void case_a_one(void)   { a_run(1); }
static void case_a_both(void)  { a_run(2); }
static void case_a_three(void) { a_run(3); }
static void case_a_duo(void)   { a_run(4); }
static void case_a_duo1(void)  { a_run(5); }
static void case_c_pay(void)   { c_run(1); }
static void case_c_skip(void)  { c_run(0); }
static void case_c_refresh(void) { c_refresh(); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "a_pr_022_none",  case_a_none },
    { "a_pr_022_one",   case_a_one },
    { "a_pr_022_both",  case_a_both },
    { "a_pr_022_three", case_a_three },
    { "a_pr_022_duo",   case_a_duo },
    { "a_pr_022_duo1",  case_a_duo1 },
    { "b_pr_023_watch", b_watch },
    { "c_n_bp8_011_pay", case_c_pay },
    { "c_n_bp8_011_skip", case_c_skip },
    { "c_n_bp8_011_refresh", case_c_refresh },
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
    printf("==== test_ability_coverage_kidou_react (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== kidou_react: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
