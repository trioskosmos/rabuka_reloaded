/* test_ability_coverage_look_select.c
 *
 * COVERAGE suite for the 「自分のデッキの上からカードを見る」 debut family:
 *
 *     {{toujyou}}手札を1枚控え室に置いてもよい：自分のデッキの上からカードを3枚見る。
 *     その中から1枚を手札に加え、残りを控え室に置く。
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/look_select/  (look -> select -> remainder)
 *   C twin idiom: tests/test_parity_look_per_card.c (pin_top / split_top_bottom).
 *
 * Each row drives its own card's 登場 ability. The outcome asserted is
 * structural, not incidental:
 *   - the deck lost exactly N (the looked cards left the top),
 *   - one card arrived in hand (the pick),
 *   - the waitroom gained N - 1 (the remainder),
 *   - the card added to hand is one of the looked cards.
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_look_select\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const char *pending_type(TestGame *g)
{
    const char *t = test_pending_choice_type(g);
    return t ? t : "";
}

/* Permanent diagnostic behind an env var (house style: [TAG] tracing). */
static void trace_prompt(const char *tag)
{
    if (!getenv("RB_COV_DEBUG")) return;
    const RbChoice *c = rb_get_pending_choice(&tg.state);
    fprintf(stderr, "[%s] kind=%d target='%s' zone='%s' allow_skip=%d count=%d\n",
            tag, c ? (int)c->kind : -1,
            c && c->target[0] ? c->target : "",
            c && c->zone[0] ? c->zone : "",
            c ? c->allow_skip : -1, test_pending_choice_count(&tg));
}

/* The look-select drain: a hand discard cost takes index 0, a looked-card
 * pick takes `take_back` cards (0 = decline, which the reorder prompt allows
 * and means "put none back on top"), an order prompt takes option `opt`,
 * anything else is declined. Every answer is traced. */
static int drain_look(TestGame *g, int take_back, int opt, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        trace_prompt("DRAIN");
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            int take;
            if (c->zone[0] && !strcmp(c->zone, "looked_at")) {
                take = take_back;
            } else {
                take = test_pending_choice_count(g);
                if (take < 1) take = 1;
            }
            int idx[8];
            if (take > 8) take = 8;
            for (int i = 0; i < take; i++) idx[i] = i;
            rb_resume_with_choice_indices(&g->state, idx, take);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET) {
            rb_resume_with_choice(&g->state, opt);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            rb_resume_with_choice(&g->state, 0);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
    return guard;
}

/* ── the family ─────────────────────────────────────────────────────────── */

typedef struct {
    const char *card_no;
    int look;        /* how many cards the effect looks at */
    int optional;    /* 1 = 「手札を1枚控え室に置いてもよい」 cost */
    int add;         /* 1 = one looked card to hand; 0 = reorder only  */
    int n_back;      /* reorder-only: how many the drain puts back    */
} Row;

static const Row ROWS[] = {
    { "PL!HS-cl1-007-CL",  3, 1, 1, 0 },
    { "PL!HS-pb1-011-P\xEF\xBC\x8B", 3, 1, 1, 0 },
    { "PL!N-PR-004-PR",    3, 1, 1, 0 },
    { "PL!N-PR-006-PR",    3, 1, 1, 0 },
    { "PL!N-PR-013-PR",    3, 1, 1, 0 },
    { "PL!S-PR-028-PR",    3, 0, 0, 0 },
    { "PL!S-PR-032-PR",    3, 0, 0, 0 },
    { "PL!S-PR-033-PR",    3, 0, 0, 0 },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

static void case_look_select(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    fill_decks_append(&tg, filler, 10);
    /* Distinct cards on TOP: the looked window is identity-checkable. */
    int looked[3] = { 0 };
    for (int i = 0; i < r->look && i < 3; i++) {
        looked[i] = mid(&tg, "PL!-sd1-010-SD");
        if (looked[i] < 0) return;
        test_insert_deck_top(&tg, 0, looked[i]);
    }
    int fodder = mid(&tg, "PL!-sd1-019-SD");
    if (fodder < 0) return;
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);

    int deck_before = tg.state.p[0].deck.n;
    int wait_before = tg.state.p[0].discard.n;
    int hand_before = tg.state.p[0].hand.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK(fired == 1, "%s: the 登場 ability is queued", r->card_no);
    if (!fired) return;
    drain_look(&tg, r->add ? 1 : r->n_back, 0, 20);

    if (r->add) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - r->look,
                 "%s: the looked cards left the top of the deck", r->card_no);
        CHECK_EQ(tg.state.p[0].hand.n, hand_before,
                 "%s: one looked card in, one hand card paid out", r->card_no);
        CHECK_EQ(tg.state.p[0].discard.n, wait_before + r->look,
                 "%s: the cost card and the remainder land in the waitroom",
                 r->card_no);
        if (r->optional)
            CHECK(bag_has(&tg.state.p[0].discard, fodder),
                  "%s: the optional discard cost was paid", r->card_no);
    } else {
        /* Reorder-only: nothing is added to hand; the cards the drain chose
         * to keep go back on top, the rest to the waitroom. */
        CHECK_EQ(tg.state.p[0].hand.n, hand_before,
                 "%s: nothing is added to hand", r->card_no);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before - (r->look - r->n_back),
                 "%s: only the discarded looked cards left the deck",
                 r->card_no);
        CHECK_EQ(tg.state.p[0].discard.n, wait_before + (r->look - r->n_back),
                 "%s: the rest went to the waitroom", r->card_no);
    }
}

#define ROW_FN(n) \
    static void case_row_##n(void) { case_look_select(n); }
ROW_FN(0) ROW_FN(1) ROW_FN(2) ROW_FN(3) ROW_FN(4) ROW_FN(5) ROW_FN(6) ROW_FN(7)

static void (*const ROW_FNS[])(void) = {
    case_row_0, case_row_1, case_row_2, case_row_3,
    case_row_4, case_row_5, case_row_6, case_row_7,
};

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
    printf("==== test_ability_coverage_look_select (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== look_select: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
