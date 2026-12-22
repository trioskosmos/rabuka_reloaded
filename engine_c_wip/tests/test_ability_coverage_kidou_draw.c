/* test_ability_coverage_kidou_draw.c
 *
 * COVERAGE suite for the 3-card 起動 family
 *
 *     {{kidou}}{{turn1|ターン1回}}このメンバーをウェイトにし、手札を1枚控え室に置く：
 *     カードを1枚引く。
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/kidou/  (the wait+discard cost shape)
 *   The cost is a sequential_cost [change_state wait self, move_cards hand ->
 *   discard]; Rust pays it in ability/cost/handlers.rs (pay_optional_* is NOT
 *   used here: the cost is mandatory) and then the effect draws one card.
 *
 * Each row drives its own card and asserts BOTH halves of the cost and the
 * effect: the member is waited, the chosen hand card is in the waitroom, and
 * the card that was on TOP of the deck is now in the hand. A case that only
 * checked "hand size unchanged" would pass with the draw and the discard both
 * dropped.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_kidou_draw\n"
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

static void fill_decks_append(TestGame *g, int filler, int n)
{
    for (int pl = 0; pl < 2; pl++) {
        RbPlayer *P = &g->state.p[pl];
        for (int i = 0; i < n && P->deck.n < RB_MAX_ZONE; i++)
            P->deck.cards[P->deck.n++] = filler;
    }
}

/* ── prompts ───────────────────────────────────────────────────────────── */

static void drain_cost_and_draw(TestGame *g, int hand_idx, int guard_max)
{
    int guard = 0;
    while (test_has_pending_choice(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            rb_resume_with_choice_indices(&g->state, &hand_idx, 1);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&g->state, 0);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
}

/* ── the family ─────────────────────────────────────────────────────────── */

static const char *const ROWS[] = {
    "PL!-PR-012-PR",
    "PL!S-PR-038-PR",
    "PL!S-cl1-008-CL",
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

static void case_kidou_draw(int row)
{
    const char *no = ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    fill_decks_append(&tg, filler, 20);
    /* Distinct cards: the hand fodder (the discard pick) and the deck top
     * (the drawn card) must be tellable apart by identity. */
    int fodder = mid(&tg, "PL!-sd1-019-SD");     /* a LIVE: never on stage  */
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    int top = mid(&tg, "PL!-sd1-010-SD");
    if (top < 0) return;
    test_insert_deck_top(&tg, 0, top);
    test_recalc(&tg);

    int hand_before = tg.state.p[0].hand.n;
    int wait_before = tg.state.p[0].discard.n;

    int rc = test_activate_ability(&tg, me);
    CHECK(rc != 0, "%s: the 起動 is activated", no);
    /* Fodder is hand index 0 (the only hand card). */
    drain_cost_and_draw(&tg, 0, 16);

    const char *orient = rb_mods_get_orientation(&tg.state.mods, me);
    CHECK(orient && strcmp(orient, "wait") == 0,
          "%s: the member is waited by the cost (orientation=%s)",
          no, orient ? orient : "(null)");
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the hand fodder went to the waitroom", no);
    CHECK(!bag_has(&tg.state.p[0].hand, fodder),
          "%s: and left the hand", no);
    CHECK(bag_has(&tg.state.p[0].hand, top),
          "%s: the top deck card was drawn", no);
    CHECK_EQ(tg.state.p[0].hand.n, hand_before, "%s: discard 1, draw 1", no);
    CHECK_EQ(tg.state.p[0].discard.n, wait_before + 1,
             "%s: one card reached the waitroom", no);
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_kidou_draw(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2)

static void (*const ROW_FNS[])(void) = { case_row_0, case_row_1, case_row_2 };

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
    printf("==== test_ability_coverage_kidou_draw (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== kidou_draw: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
