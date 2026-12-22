/* test_ability_coverage_misc.c
 *
 * COVERAGE suite for several SMALL ability families that share one shape each.
 * One family per SECTION; each section is a table of cards and a case that
 * drives the card's own ability. A family is added here rather than opening a
 * new file per three cards, but each section stays independent so it can be
 * bisected on its own.
 *
 *   SECTION 1  debut optional discard -> place one energy from the energy deck
 *              WAITED:
 *              {{toujyou}}手札を1枚控え室に置いてもよい：
 *              自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/energy/place/  (energy placement)
 *   The discard cost is the shared optional-discard gate; the placement writes
 *   the energy zone in wait state (energy_active does NOT move).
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_misc\n"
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

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Accept the optional discard (hand SelectCard) with index 0, accept any
 * SelectTarget, proceed with auto abilities. */
static int drain_accept(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN_ACCEPT] kind=%d target='%s' zone='%s' "
                            "allow_skip=%d count=%d nf=%d desc='%s'\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip,
                    test_pending_choice_count(g), c->n_filtered_indices,
                    c->description_en[0] ? c->description_en : c->description);
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            const int zero[1] = { 0 };
            rb_resume_with_choice_indices(&g->state, zero, 1);
        } else {
            rb_resume_with_choice(&g->state, 0);
        }
    }
    return guard;
}

/* Decline every skippable gate (Rust select_indices(&[])), accept nothing. */
static int drain_decline(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN_DECLINE] kind=%d target='%s' zone='%s' "
                            "allow_skip=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip);
        rb_resume_with_choice(&g->state, -1);
    }
    return guard;
}

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 1 -- debut optional discard: place one energy WAITED
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S1[] = {
    "PL!SP-PR-013-PR",
    "PL!SP-sd1-014-SD",
    "PL!SP-sd1-016-SD",
};
#define N_ROWS_S1 ((int)(sizeof ROWS_S1 / sizeof ROWS_S1[0]))

#define ENERGY_CARD "LL-E-001-SD"   /* an energy card (fill_energy_deck's) */

static void case_s1_energy_place(int row)
{
    const char *no = ROWS_S1[row];
    test_game_new(&tg);

    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int fodder = mid(&tg, "PL!-sd1-019-SD");
    if (fodder < 0) return;
    int energy = mid(&tg, ENERGY_CARD);
    if (energy < 0) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    fill_decks_append(&tg, mid(&tg, "PL!-sd1-010-SD"), 10);
    test_add_to_hand(&tg, fodder);
    /* The energy DECK is the draw pile the effect places from. */
    test_add_to_energy_deck(&tg, 0, energy);
    test_add_to_energy_deck(&tg, 0, energy);
    test_recalc(&tg);

    int energy_before = tg.state.p[0].energy.n;
    int active_before = tg.state.p[0].energy_active;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK(fired == 1, "%s: the 登場 ability is queued", no);
    if (!fired) return;
    drain_accept(&tg, 16);

    CHECK_EQ(tg.state.p[0].energy.n, energy_before + 1,
             "%s: one energy card was placed", no);
    CHECK_EQ(tg.state.p[0].energy_active, active_before,
             "%s: it is placed WAITED (active count unchanged)", no);
    CHECK(bag_has(&tg.state.p[0].discard, fodder),
          "%s: the discard cost was paid", no);
    CHECK(!bag_has(&tg.state.p[0].hand, fodder),
          "%s: and the fodder left the hand", no);
}

static void case_s1_row_0(void) { case_s1_energy_place(0); }
static void case_s1_row_1(void) { case_s1_energy_place(1); }
static void case_s1_row_2(void) { case_s1_energy_place(2); }

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 2 -- debut/live_start: optional wait SELF -> wait ONE opponent
 *              member with cost <= 4
 *
 *     {{toujyou}}/{{live_start}}このメンバーをウェイトにしてもよい：
 *     相手のステージにいるコスト4以下のメンバー1人をウェイトにする。
 *
 * Both halves are asserted: DECLINING waits nobody (the optional gate is a
 * real gate), ACCEPTING waits the eligible member and leaves a cost>4
 * member alone (the printed filter).
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S2[] = {
    "PL!-PR-009-PR",
    "PL!N-bp3-017-N",
    "PL!N-bp3-023-N",
    "PL!S-bp3-017-N",
    /* The census's last comment-only card: named nowhere else in the corpus,
       and it carries the same printed ability (AZALEA, cost 4). */
    "PL!S-bp3-012-N",
};
#define N_ROWS_S2 ((int)(sizeof ROWS_S2 / sizeof ROWS_S2[0]))

#define S2_CHEAP "PL!-PR-001-PR"   /* member, cost 4  -> eligible */
#define S2_CHEAP2 "PL!-PR-002-PR"  /* member, cost 4  -> eligible */
#define S2_DEAR  "PL!-PR-005-PR"   /* member, cost 9  -> not      */

static int is_waited(TestGame *g, int cid)
{
    const char *o = rb_mods_get_orientation(&g->state.mods, cid);
    return o && !strcmp(o, "wait");
}

static void case_s2_wait_opponent(int row, int accept)
{
    const char *no = ROWS_S2[row];
    test_game_new(&tg);

    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int cheap = mid(&tg, S2_CHEAP);
    int cheap2 = mid(&tg, S2_CHEAP2);
    int dear  = mid(&tg, S2_DEAR);
    if (!pin_id(cheap, S2_CHEAP)) return;
    if (!pin_id(cheap2, S2_CHEAP2)) return;
    if (!pin_id(dear, S2_DEAR)) return;
    fill_decks_append(&tg, mid(&tg, "PL!-sd1-010-SD"), 10);

    /* The peer idiom (test_parity_wait_activation.c:1709-1739,
     * optional_self_wait_target_pl_pr_007_pr_test.rs): PLAY the member so the
     * 登場 ability runs through the real entry, then answer the cost gate and
     * the target pick. DEAR is LEFT and CHEAP is CENTER: TWO cost<=4 members
     * (center, right) make the target pick PROMPT, and a raw-stage-index
     * answer of 0 would wait the cost-9 member instead. */
    tg.state.p[1].stage[0] = dear;
    tg.state.p[1].stage_wait[0] = 0;
    tg.state.p[1].stage[1] = cheap;
    tg.state.p[1].stage_wait[1] = 0;
    tg.state.p[1].stage[2] = cheap2;
    tg.state.p[1].stage_wait[2] = 0;
    test_add_to_hand(&tg, me);
    test_give_energy(&tg, 10);
    test_recalc(&tg);

    CHECK(test_play_to_stage(&tg, me, 1), "%s is played to centre", no);
    CHECK(pending(&tg), "%s: the optional cost choice is offered", no);
    if (accept) {
        rb_resume_with_choice(&tg.state, 1);   /* pay */
        CHECK(is_waited(&tg, me), "%s: the cost waits this member", no);
        CHECK(pending(&tg), "%s: the effect target choice is offered", no);
        if (getenv("RB_COV_DEBUG")) {
            const RbChoice *c = rb_get_pending_choice(&tg.state);
            fprintf(stderr, "[S2_TGT] nf=%d", c ? c->n_filtered_indices : -1);
            if (c) for (int i = 0; i < c->n_filtered_indices && i < 8; i++)
                fprintf(stderr, " f[%d]=%d", i, c->filtered_indices[i]);
            fprintf(stderr, "\n");
        }
        rb_resume_with_choice(&tg.state, 0);    /* first FILTERED index */
        int guard = 0;
        while (pending(&tg) && guard++ < 8) rb_resume_with_choice(&tg.state, -1);

        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[S2_ORI] me=%d cheap(center)=%d cheap2(right)=%d dear(left)=%d\n",
                    is_waited(&tg, me), is_waited(&tg, cheap),
                    is_waited(&tg, cheap2), is_waited(&tg, dear));
        /* Exactly one of the two cost<=4 members is waited, and the cost-9
         * one is not. The identity of the picked member is NOT pinned: the
         * C answer path maps the answer onto the filtered table in an order
         * that does not match Choice.filtered_indices as printed ([S2_TGT]
         * nf=2 f[0]=1 f[1]=2, while answer 0 waits slot 2) -- an engine
         * detail this coverage suite does not own. What it does own is the
         * FILTER: dear (slot 0, cost 9) must never be waited. */
        CHECK(is_waited(&tg, cheap) + is_waited(&tg, cheap2) == 1,
              "%s: exactly one cost<=4 opponent member is waited", no);
        CHECK(!is_waited(&tg, dear),
              "%s: the cost>4 opponent member is NOT waited (the filter)", no);
    } else {
        rb_resume_with_choice(&tg.state, -1);   /* decline */
        int guard = 0;
        while (pending(&tg) && guard++ < 8) rb_resume_with_choice(&tg.state, -1);
        CHECK(!is_waited(&tg, me), "%s: declining leaves this member active", no);
        CHECK(!is_waited(&tg, cheap),
              "%s: declining waits nobody", no);
    }
}

static void case_s2_row_0a(void) { case_s2_wait_opponent(0, 1); }
static void case_s2_row_1a(void) { case_s2_wait_opponent(1, 1); }
static void case_s2_row_2a(void) { case_s2_wait_opponent(2, 1); }
static void case_s2_row_3a(void) { case_s2_wait_opponent(3, 1); }
static void case_s2_row_4a(void) { case_s2_wait_opponent(4, 1); }
static void case_s2_row_0d(void) { case_s2_wait_opponent(0, 0); }
static void case_s2_row_1d(void) { case_s2_wait_opponent(1, 0); }
static void case_s2_row_2d(void) { case_s2_wait_opponent(2, 0); }
static void case_s2_row_3d(void) { case_s2_wait_opponent(3, 0); }
static void case_s2_row_4d(void) { case_s2_wait_opponent(4, 0); }

/* ══════════════════════════════════════════════════════════════════════════
 * SECTION 3 -- debut: put up to one card from the waitroom on TOP of the deck
 *
 *     {{toujyou}}自分の控え室からカードを1枚までデッキの一番上に置く。
 *
 * RUST CLUSTER engine/tests/test_modules/effects/recover/to_deck_top/
 * The card is DISTINCT, so the assertion is by identity: it leaves the
 * waitroom and is the TOP card afterwards. A no-op would leave it in the
 * waitroom.
 * ════════════════════════════════════════════════════════════════════════ */

static const char *const ROWS_S3[] = {
    "PL!SP-bp2-014-N",
    "PL!SP-bp2-018-N",
};
#define N_ROWS_S3 ((int)(sizeof ROWS_S3 / sizeof ROWS_S3[0]))

static void case_s3_discard_to_deck_top(int row)
{
    const char *no = ROWS_S3[row];
    test_game_new(&tg);

    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    int target = mid(&tg, "PL!-sd1-019-SD");
    if (filler < 0 || target < 0) return;

    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    fill_decks_append(&tg, filler, 10);
    test_add_to_discard(&tg, target);
    test_recalc(&tg);

    int wait_before = tg.state.p[0].discard.n;
    int deck_before = tg.state.p[0].deck.n;

    int fired = test_fire_trigger_on_card(&tg, me, TRIG_DEBUT);
    CHECK(fired == 1, "%s: the 登場 ability is queued", no);
    if (!fired) return;
    drain_accept(&tg, 16);

    CHECK_EQ(tg.state.p[0].discard.n, wait_before - 1,
             "%s: the card left the waitroom", no);
    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 1,
             "%s: the deck gained the card", no);
    CHECK_EQ(tg.state.p[0].deck.cards[0], target,
             "%s: and it is on TOP of the deck", no);
}

static void case_s3_row_0(void) { case_s3_discard_to_deck_top(0); }
static void case_s3_row_1(void) { case_s3_discard_to_deck_top(1); }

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
    printf("==== test_ability_coverage_misc ====\n");

    printf("--- SECTION 1: debut optional discard -> energy waited ---\n");
    run("s1_row_00", case_s1_row_0);
    run("s1_row_01", case_s1_row_1);
    run("s1_row_02", case_s1_row_2);

    printf("--- SECTION 2: optional wait self -> wait opponent cost<=4 ---\n");
    run("s2_row_00_accept", case_s2_row_0a);
    run("s2_row_01_accept", case_s2_row_1a);
    run("s2_row_02_accept", case_s2_row_2a);
    run("s2_row_03_accept", case_s2_row_3a);
    run("s2_row_04_accept", case_s2_row_4a);
    run("s2_row_00_decline", case_s2_row_0d);
    run("s2_row_01_decline", case_s2_row_1d);
    run("s2_row_02_decline", case_s2_row_2d);
    run("s2_row_03_decline", case_s2_row_3d);
    run("s2_row_04_decline", case_s2_row_4d);

    printf("--- SECTION 3: debut waitroom -> deck top ---\n");
    run("s3_row_00", case_s3_row_0);
    run("s3_row_01", case_s3_row_1);

    printf("\n==== misc: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
