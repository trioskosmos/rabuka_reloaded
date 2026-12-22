/* test_ability_coverage_kidou_recover.c
 *
 * COVERAGE suite for the 31-card 起動 family
 *
 *     {{kidou}}このメンバーをステージから控え室に置く：
 *     自分の控え室から<X>を1枚手札に加える。
 *
 * (self cost: move THIS member stage -> waitroom; effect: recover one card
 *  from the waitroom to hand, filtered by card type or group).
 *
 * RUST CLUSTER
 *   engine/tests/test_modules/effects/recover/to_hand/
 *     self_to_waitroom_recover_member_own_card_is_candidate_test.rs:72-131
 *       -- the sacrificed member is ITSELF a candidate (the print does not
 *          say 他の), and the live-vs-member filter is what excludes;
 *     self_to_waitroom_recover_member_q79_test.rs:30-121
 *       -- Q79: the self cost vacates the area, and with two members in the
 *          waitroom the recovery PROMPTS;
 *   engine/tests/test_modules/effects/kidou/
 *     s_cl1_003_kanan_self_cost_aqours_recovery_test.rs:34-108
 *       -- the 『Aqours』 group-filtered printing: the discriminators are
 *          staged NON-matching FIRST, so a dropped filter would take them at
 *          filtered index 0.
 *
 * Every row drives its OWN card's printed ability through the real engine
 * (rb_activate_card, the 起動 path) and asserts the OBSERVABLE outcome:
 *   - the cost vacates the stage slot and puts the member in the waitroom;
 *   - exactly one card leaves the waitroom for the hand;
 *   - it is the card that satisfies the printed filter;
 *   - the decoy that fails the filter stays in the waitroom.
 * The decoy is always seeded FIRST, so a dropped filter is what index 0
 * would take.
 *
 * A row is a behavioural case, not a mention: the table row supplies the
 * subject card, and the case runs the engine on it.
 */
#include "rabuka.h"
#include "test_game.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <unistd.h>
#include <sys/wait.h>

/* U+FF0B FULLWIDTH PLUS SIGN -- the printing suffix of two rows. */
#define FP "\xEF\xBC\x8B"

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

/* ── crash harness (fork per case, as the recover-cluster peers do) ─────── */

static void on_signal(int sig)
{
    fprintf(stderr,
            "\n*** SIGNAL %d in test_ability_coverage_kidou_recover\n"
            "*** case in flight: %s  (engine fault, not a test bug)\n"
            "*** checks so far: %ld  failures: %d\n",
            sig, current_case, checks, failures);
    fflush(stderr);
    _Exit(128 + sig);
}

#define CHILD_OK       0
#define CHILD_FAILURES 1

struct child_totals { long checks; int failures; };
static int g_pipe[2];

/* sizeof(GameState) is ~1 MB, so the TestGame must be static. Each case runs
 * in its own fork, so one slot is enough. */
static TestGame tg;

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
    if (got == (ssize_t)sizeof t) {
        checks += t.checks;
        failures += t.failures;
    }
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

static int mid(TestGame *tg, const char *no)
{
    int id = test_new_id(tg, no);
    if (id < 0) {
        checks++; setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: card \"%s\" is not in cards.json\n", no);
    }
    return id;
}

/* BYTE-EXACT identity pin (rb_card_no_eq is deliberately fuzzy). */
static int pin_id(int cid, const char *no)
{
    checks++;
    if (cid < 0) { setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: cannot resolve '%s'\n", no); return 0; }
    if (strcmp(card_no_of(cid), no) != 0) {
        setup_bugs++; failures++;
        fprintf(stderr, "SETUP BUG: identity - want '%s', resolved '%s' id=%d\n",
                no, card_no_of(cid), cid);
        return 0;
    }
    return 1;
}

static int bag_has(const RbBag *b, int cid)
{
    for (int i = 0; i < b->n; i++) if (b->cards[i] == cid) return 1;
    return 0;
}

static int hand_has(TestGame *tg, int cid) { return bag_has(&tg->state.p[0].hand, cid); }
static int wait_has(TestGame *tg, int cid) { return bag_has(&tg->state.p[0].discard, cid); }

static int stage_has(TestGame *tg, int cid)
{
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        if (tg->state.p[0].stage[i] == cid) return 1;
    return 0;
}

/* ── prompt plumbing ───────────────────────────────────────────────────── */

static int pending(TestGame *tg) { return rb_has_pending_choice(&tg->state); }

static const char *pending_type(TestGame *tg)
{
    const char *t = test_pending_choice_type(tg);
    return t ? t : "";
}

static void pick(TestGame *tg, int idx)
{
    if (!pending(tg)) return;
    const int one[1] = { idx };
    rb_resume_with_choice_indices(&tg->state, one, 1);
}

static void skip(TestGame *tg)
{
    if (!pending(tg)) return;
    rb_resume_with_choice_indices(&tg->state, NULL, 0);
}

/* Answer whatever remains: a SelectCard takes index 0, anything skippable is
 * declined, an auto-ability prompt proceeds. Capped like every peer drain. */
static int drain_choices(TestGame *tg, int guard_max)
{
    int guard = 0;
    while (pending(tg) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&tg->state);
        int skippable = c && c->allow_skip;
        if (!strcmp(pending_type(tg), "SelectAutoAbility")) skip(tg);
        else if (skippable) skip(tg);
        else pick(tg, 0);
    }
    return guard;
}

/* ── the family ─────────────────────────────────────────────────────────── */

/* What the recovery filter admits. Every one of these is the effect's
 * card_type / group_names from cards/abilities.json, read per printing. */
#define K_MEMBER 0   /* card_type: member_card                                  */
#define K_LIVE   1   /* card_type: live_card                                    */
#define K_GROUP  2   /* group_names: the printed group (card_type: card)        */

typedef struct {
    const char *card_no;   /* the SUBJECT: the card whose 起動 is driven      */
    int kind;
    const char *group;     /* K_GROUP only                                  */
} Row;

static const Row ROWS[] = {
    { "PL!-pb1-019-N",    K_MEMBER, "" },
    { "PL!-pb1-024-N",    K_LIVE,   "" },
    { "PL!-pb1-025-N",    K_MEMBER, "" },
    { "PL!-pb2-022-N",    K_MEMBER, "" },
    { "PL!-pb2-027-N",    K_MEMBER, "" },
    { "PL!-pb2-035-N",    K_LIVE,   "" },
    { "PL!HS-PR-014-PR",  K_MEMBER, "" },
    { "PL!HS-PR-026-PR",  K_LIVE,   "" },
    { "PL!HS-sd1-009-SD", K_LIVE,   "" },
    { "PL!HS-sd1-015-SD", K_MEMBER, "" },
    { "PL!N-bp4-017-N",   K_MEMBER, "" },
    { "PL!N-bp7-015-N",   K_MEMBER, "" },
    { "PL!N-bp8-017-N",   K_LIVE,   "" },
    { "PL!N-sd2-016-SD2", K_LIVE,   "" },
    { "PL!N-sd2-024-SD2", K_MEMBER, "" },
    { "PL!S-PR-026-PR",   K_LIVE,   "" },
    { "PL!S-bp6-014-N",   K_MEMBER, "" },
    { "PL!S-cl1-003-CL",  K_GROUP,  "Aqours" },
    { "PL!S-cl1-009-CL",  K_MEMBER, "" },
    { "PL!S-pb1-004-P" FP, K_LIVE,  "" },
    { "PL!S-pb2-022-N",   K_MEMBER, "" },
    { "PL!S-pb2-028-N",   K_LIVE,   "" },
    { "PL!S-pb2-029-N",   K_MEMBER, "" },
    { "PL!SP-bp1-011-P",  K_LIVE,   "" },
    { "PL!SP-bp4-015-N",  K_MEMBER, "" },
    { "PL!SP-bp4-019-N",  K_MEMBER, "" },
    { "PL!SP-pb1-021-N",  K_MEMBER, "" },
    { "PL!SP-pb2-016-P" FP, K_LIVE, "" },
    { "PL!SP-pb2-031-N",  K_MEMBER, "" },
    { "PL!SP-pb2-033-N",  K_MEMBER, "" },
    { "PL!SP-sd2-014-SD2", K_MEMBER, "" },
};
#define N_ROWS ((int)(sizeof ROWS / sizeof ROWS[0]))

/* Fixtures for the filter halves. All are real prints (cards.json):
 *   PL!-sd1-001-SD  member, μ's
 *   PL!-sd1-019-SD  live,   μ's
 *   PL!S-sd1-019-SD live,   Aqours   (the Rust kanan test's AQOURS_TARGET)
 *   PL!-sd1-010-SD  member, μ's      (the Rust kanan test's NON_AQOURS)
 */
#define F_MEMBER   "PL!-sd1-001-SD"
#define F_LIVE     "PL!-sd1-019-SD"
#define F_AQOURS   "PL!S-sd1-019-SD"
#define F_NON_AQ   "PL!-sd1-010-SD"

static void case_self_cost_recover(int row)
{
    const Row *r = &ROWS[row];
    test_game_new(&tg);

    int me = mid(&tg, r->card_no);
    if (!pin_id(me, r->card_no)) return;

    const char *target_no = F_MEMBER, *decoy_no = F_LIVE;
    if (r->kind == K_LIVE) { target_no = F_LIVE;   decoy_no = F_MEMBER; }
    if (r->kind == K_GROUP) { target_no = F_AQOURS; decoy_no = F_NON_AQ;  }

    int target = mid(&tg, target_no);
    int decoy  = mid(&tg, decoy_no);
    if (!pin_id(target, target_no)) return;
    if (!pin_id(decoy, decoy_no)) return;

    /* The Rust twin seats the member directly: stage.stage = [-1, me, -1]
     * (self_to_waitroom_recover_member_q79_test.rs:38). */
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage_wait[1] = 0;
    test_give_energy(&tg, 5);
    test_recalc(&tg);

    /* DECOY FIRST: if the printed filter were dropped, filtered index 0 is
     * the decoy (the Rust kanan test's discriminator). */
    test_add_to_discard(&tg, decoy);
    test_add_to_discard(&tg, target);

    int hand_before = tg.state.p[0].hand.n;
    int rc = test_activate_ability(&tg, me);
    CHECK(rc != 0, "%s: the 起動 is activated", r->card_no);

    /* Cost: move THIS member stage -> waitroom (q79 test :60-64). */
    CHECK(!stage_has(&tg, me), "%s: the self cost vacates the stage slot",
          r->card_no);
    CHECK(wait_has(&tg, me), "%s: the cost puts the member in the waitroom",
          r->card_no);

    if (r->kind == K_LIVE) {
        /* Exactly one live card is in the waitroom (the cost moved a MEMBER),
         * so there is nothing to choose: the recovery resolves on its own.
         * The Rust twin asserts the absence of a prompt in this shape
         * (self_to_waitroom_recover_member_own_card_is_candidate_test.rs:57-63
         * for the mirrored member-only case). */
        CHECK(!pending(&tg), "%s: one live candidate resolves without asking",
              r->card_no);
        drain_choices(&tg, 8);
    } else {
        /* Two candidates (the seeded target and the sacrificed member, which
         * is a member for K_MEMBER and an Aqours member for K_GROUP), so the
         * engine must ask (q79 test :96-100). */
        CHECK(pending(&tg), "%s: the recovery prompts", r->card_no);
        CHECK_EQ(strcmp(pending_type(&tg), "SelectCard") == 0, 1,
                 "%s: the prompt is a SelectCard", r->card_no);
        pick(&tg, 0);
        drain_choices(&tg, 8);
    }

    CHECK_EQ(tg.state.p[0].hand.n, hand_before + 1,
             "%s: exactly one card is recovered", r->card_no);
    CHECK(hand_has(&tg, target),
          "%s: the recovered card satisfies the printed filter (%s)",
          r->card_no, target_no);
    CHECK(wait_has(&tg, decoy),
          "%s: the non-matching decoy stays in the waitroom", r->card_no);
    CHECK(!wait_has(&tg, target),
          "%s: the recovered card left the waitroom", r->card_no);
}

/* One wrapper per row so run() gets a distinct function symbol per case
 * (the failure tally is per function through FLAT_VERDICT in flat suites;
 * here it is the fork verdict, but a distinct symbol still reads better). */
#define ROW_FN(n) \
    static void case_row_##n(void) { case_self_cost_recover(n); }
ROW_FN(0)  ROW_FN(1)  ROW_FN(2)  ROW_FN(3)  ROW_FN(4)  ROW_FN(5)
ROW_FN(6)  ROW_FN(7)  ROW_FN(8)  ROW_FN(9)  ROW_FN(10) ROW_FN(11)
ROW_FN(12) ROW_FN(13) ROW_FN(14) ROW_FN(15) ROW_FN(16) ROW_FN(17)
ROW_FN(18) ROW_FN(19) ROW_FN(20) ROW_FN(21) ROW_FN(22) ROW_FN(23)
ROW_FN(24) ROW_FN(25) ROW_FN(26) ROW_FN(27) ROW_FN(28) ROW_FN(29)
ROW_FN(30)

static void (*const ROW_FNS[])(void) = {
    case_row_0,  case_row_1,  case_row_2,  case_row_3,  case_row_4,
    case_row_5,  case_row_6,  case_row_7,  case_row_8,  case_row_9,
    case_row_10, case_row_11, case_row_12, case_row_13, case_row_14,
    case_row_15, case_row_16, case_row_17, case_row_18, case_row_19,
    case_row_20, case_row_21, case_row_22, case_row_23, case_row_24,
    case_row_25, case_row_26, case_row_27, case_row_28, case_row_29,
    case_row_30,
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
        fprintf(stderr, "FAIL: could not load the card database "
                        "(tried \"src\" and \"../cards/build\")\n");
        return 1;
    }

    only_case = (argc > 1) ? argv[1] : NULL;
    printf("==== test_ability_coverage_kidou_recover (%d rows) ====\n", N_ROWS);

    for (int i = 0; i < N_ROWS; i++) {
        char name[96];
        snprintf(name, sizeof name, "row_%02d", i);
        run(name, ROW_FNS[i]);
    }

    printf("\n==== kidou_recover: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
