/* test_ability_coverage_singles2.c
 *
 * COVERAGE suite for single cards from several sets that no other C test
 * names. Every case drives the card's own printed ability and asserts an
 * observable outcome; negatives keep the board and break ONE gate.
 *
 *   C. PL!-pb1-032-L   ライブ成功時: a μ's card in the success zone draws one.
 *   D. PL!SP-pb2-049-L ab#1: 11+ energy -> this card's score +1.
 *   F. PL!N-pb1-023-P＋ 登場: optional EE deploys a cost<=4 ミア from hand.
 *
 * RUST TWINS
 *   engine/tests/test_modules/effects/draw/flat/
 *       success_zone_group_live_success_draw_test.rs
 *   engine/tests/test_modules/effects/score/per_card/neutral_live_success_test.rs
 *   engine/tests/test_modules/effects/deploy/
 *       mia_pb1_023_optional_energy_deploy_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_singles2\n"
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

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void drain_auto(TestGame *g)
{
    int guard = 0;
    while (pending(g) && guard++ < 64) {
        const char *t = test_pending_choice_type(g);
        if (t && !strcmp(t, "SelectAutoAbility")) {
            const int one[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, one, 1);
        } else {
            rb_resume_with_choice_indices(&g->state, NULL, 0);
        }
    }
}

static void drain(TestGame *g, int target_opt)
{
    int guard = 0;
    while (pending(g) && guard++ < 48) {
        const RbChoice *c = choice(g);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int n = test_pending_choice_count(g);
            int idx[8];
            if (n < 1) n = 1;
            if (n > 8) n = 8;
            for (int i = 0; i < n; i++) idx[i] = i;
            test_select_indices(g, idx, n);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            test_resume_choice(g, target_opt);
        } else {
            test_resume_choice(g, 0);
        }
    }
}

/* ── fixtures ─────────────────────────────────────────────────────────── */

#define FILLER "PL!-sd1-010-SD"
#define FODDER "PL!-sd1-012-SD"

/* ── trigger names (UTF-8) ─────────────────────────────────────────────── */

#define TRIG_DEBUT        "\xE7\x99\xBB\xE5\xA0\xB4"
#define TRIG_LIVE_START   "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
#define TRIG_LIVE_SUCCESS "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── C. PL!-pb1-032-L ライブ成功時: μ's in the success zone draws one ──── */

#define C_LIVE "PL!-pb1-032-L"
#define C_MUS  "PL!-bp3-020-L"     /* μ's live */
#define C_OTH  "PL!HS-bp2-023-L"   /* 蓮ノ空 live */

static void c_live_success(int mus)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int live = mid(&tg, C_LIVE);
    int sz = mid(&tg, mus ? C_MUS : C_OTH);
    if (!pin_id(live, C_LIVE)) return;

    test_add_to_live(&tg, live);
    test_add_to_success(&tg, sz);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, live, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", C_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + (mus ? 1 : 0),
             "%s: success-zone group %s", C_LIVE, mus ? "matches" : "differs");
}

/* ── D. PL!SP-pb2-049-L ab#1 ライブ成功時: 11+ energy -> score +1 ──────── */

#define D_LIVE "PL!SP-pb2-049-L"

static void d_live_success(int energy)
{
    test_game_new(&tg);
    int live = mid(&tg, D_LIVE);
    if (!pin_id(live, D_LIVE)) return;
    test_add_to_live(&tg, live);
    test_give_energy(&tg, energy);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card_nth(&tg, live, TRIG_LIVE_SUCCESS, 1),
          "%s: the second ライブ成功時 ability is queued", D_LIVE);
    rb_process_pending_auto_abilities(&tg.state);
    drain_auto(&tg);

    CHECK_EQ(test_get_score_modifier(&tg, live), energy >= 11 ? 1 : 0,
             "%s: %d energy %s the 11-card gate", D_LIVE, energy,
             energy >= 11 ? "meets" : "misses");
}

/* ── F. PL!N-pb1-023-P＋ 登場: optional EE deploys a cost<=4 ミア ────────── */

#define F_CARD "PL!N-pb1-023-P＋"
#define F_MIA  "PL!N-sd1-023-SD"   /* ミア・テイラー, cost 4 */

static void f_debut(int with_mia)
{
    test_game_new(&tg);
    int fill = mid(&tg, FILLER);
    if (!pin_id(fill, FILLER)) return;
    test_fill_decks(&tg, fill);
    int me = mid(&tg, F_CARD);
    int mia = mid(&tg, F_MIA);
    if (!pin_id(me, F_CARD) || !pin_id(mia, F_MIA)) return;

    test_give_energy(&tg, 20);
    test_add_to_hand(&tg, me);
    if (with_mia) test_add_to_hand(&tg, mia);

    int r = test_play_to_stage(&tg, me, 1);
    CHECK_EQ(r, 1, "%s: the debut play succeeds", F_CARD);
    int ea0 = tg.state.p[0].energy_active;

    /* accept the optional EE cost, then pick the ミア member */
    int guard = 0;
    while (pending(&tg) && guard++ < 12) {
        const RbChoice *c = choice(&tg);
        if (c && c->kind == RB_CHOICE_SELECT_CARD) {
            const int one[1] = { 0 };
            test_select_indices(&tg, one, 1);
        } else if (c && c->kind == RB_CHOICE_SELECT_TARGET) {
            test_resume_choice(&tg, 1);
        } else {
            test_resume_choice(&tg, 0);
        }
    }

    if (with_mia) {
        CHECK(test_zone_has_id(&tg, 0, "stage", mia),
              "%s: the cost<=4 ミア is deployed from hand", F_CARD);
        CHECK_EQ(tg.state.p[0].energy_active, ea0 - 2,
                 "%s: exactly two energy were paid", F_CARD);
    } else {
        CHECK(!test_zone_has_id(&tg, 0, "stage", mia),
              "%s: nothing to deploy", F_CARD);
    }
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_c_mus(void)     { c_live_success(1); }
static void case_c_other(void)   { c_live_success(0); }
static void case_d_11(void)      { d_live_success(11); }
static void case_d_10(void)      { d_live_success(10); }
static void case_f_yes(void)     { f_debut(1); }
static void case_f_no(void)      { f_debut(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "c_pb1_032_mus",      case_c_mus },
    { "c_pb1_032_other",    case_c_other },
    { "d_sp_pb2_049_11",    case_d_11 },
    { "d_sp_pb2_049_10",    case_d_10 },
    { "f_n_pb1_023_yes",    case_f_yes },
    { "f_n_pb1_023_no",     case_f_no },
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
    printf("==== test_ability_coverage_singles2 (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== singles2: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
