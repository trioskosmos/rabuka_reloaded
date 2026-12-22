/* test_ability_coverage_debut_ports.c
 *
 * COVERAGE suite for four 登場 (debut) abilities no C test named, each ported
 * from its Rust twin with the twin's discriminating arms:
 *
 *   A. PL!N-bp5-011-AR  choose one: 3+ name-distinct lives in the waitroom ->
 *      add 1 live; 3+ GROUP-distinct lives -> add 2 lives (the 2 are NOT
 *      deduped by name -- the distinctness belongs to the condition only).
 *   B. PL!S-pb2-006-PP  opponent hand 6+ -> THEY put 2 hand cards on the top
 *      or the bottom of their deck (never split).
 *   C. PL!S-pb2-015-P＋  per OTHER 『Guilty Kiss』 stage member: look 2, take 1,
 *      discard the rest (look scales, take does not -- Q362).
 *   D. LL-bp8-001-R＋     look 6: may reveal a MEMBER and put it under this
 *      member; the rest go to the waitroom.
 *
 * RUST TWINS
 *   effects/choice/per_card/mia_bp5_011_group_distinct_live_two_to_hand_test.rs
 *   effects/move_cards/yoshiko_pb2_006_debut_top_or_bottom_test.rs
 *   effects/look_select/per_card/yoshiko_pb2_015_per_gk_look_two_take_one_test.rs
 *     + q362_yoshiko_two_others_look_four_take_one_test.rs
 *   effects/look_select/per_card/ll_bp8_001_ab0_look_reveal_under_member_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_debut_ports\n"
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

/* ── trigger keyword, byte exact ───────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT "\xE7\x99\xBB\xE5\xA0\xB4"

#define FILLER "PL!-sd1-010-SD"

/* ── plumbing ──────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

static const RbChoice *choice(TestGame *g) { return rb_get_pending_choice(&g->state); }

static void resume_opt(TestGame *g, int opt)
{
    if (pending(g)) rb_resume_with_choice(&g->state, opt);
}

static void resume_idx(TestGame *g, const int *idx, int n)
{
    if (pending(g)) rb_resume_with_choice_indices(&g->state, idx, n);
}

/* ── A. PL!N-bp5-011-AR ────────────────────────────────────────────────── */

#define A_MIA     "PL!N-bp5-011-AR"
#define A_MUSE    "PL!-sd1-019-SD"    /* μ's live      */
#define A_NIJI    "PL!N-sd1-028-SD"   /* 虹ヶ咲 live    */
#define A_LIELLA  "PL!SP-bp1-023-L"   /* Liella! live  */

static void a_run(void)
{
    test_game_new(&tg);
    int mia = mid(&tg, A_MIA);
    int muse = mid(&tg, A_MUSE);
    int muse2 = mid(&tg, A_MUSE);
    int niji = mid(&tg, A_NIJI);
    int liella = mid(&tg, A_LIELLA);
    int filler = mid(&tg, FILLER);
    if (!pin_id(mia, A_MIA) || !pin_id(muse, A_MUSE) ||
        !pin_id(niji, A_NIJI) || !pin_id(liella, A_LIELLA)) return;

    /* 3 distinct group names (μ's, 虹ヶ咲, Liella!), two μ's copies sharing a
     * name: option 2's group-distinct condition holds. */
    test_add_to_discard(&tg, muse);
    test_add_to_discard(&tg, muse2);
    test_add_to_discard(&tg, niji);
    test_add_to_discard(&tg, liella);
    test_add_to_hand(&tg, mia);
    test_add_to_hand(&tg, filler);
    test_give_energy(&tg, 20);

    int r = test_play_to_stage(&tg, mia, 1);
    CHECK_EQ(r, 1, "%s: the member is played", A_MIA);
    CHECK(pending(&tg), "%s: the 登場 choice is offered", A_MIA);
    if (!pending(&tg)) return;
    CHECK(choice(&tg)->kind == RB_CHOICE_SELECT_TARGET,
          "%s: the choice is a SelectTarget", A_MIA);
    int hand_before = tg.state.p[0].hand.n;
    resume_opt(&tg, 1);          /* the group-distinct branch */

    CHECK(pending(&tg), "%s: the two-live pick is offered", A_MIA);
    if (pending(&tg)) {
        CHECK(choice(&tg)->kind == RB_CHOICE_SELECT_CARD,
              "%s: the pick is a SelectCard", A_MIA);
        const int two[2] = { 0, 1 };
        resume_idx(&tg, two, 2);
    }
    int guard = 0;
    while (pending(&tg) && guard++ < 10) resume_opt(&tg, 0);

    int gained = tg.state.p[0].hand.n - hand_before;
    CHECK_EQ(gained, 2,
             "%s: the group branch adds BOTH chosen lives even with one name",
             A_MIA);
    CHECK(!bag_has(&tg.state.p[0].discard, muse) &&
          !bag_has(&tg.state.p[0].discard, muse2),
          "%s: both same-named μ's lives left the waitroom", A_MIA);
}

/* ── B. PL!S-pb2-006-PP ────────────────────────────────────────────────── */

#define B_YOSHIKO "PL!S-pb2-006-PP"

static void b_run(int opp_n, int pick_opt, int reverse)
{
    test_game_new(&tg);
    int yoshi = mid(&tg, B_YOSHIKO);
    int filler = mid(&tg, FILLER);
    if (!pin_id(yoshi, B_YOSHIKO)) return;
    tg.state.p[0].hand.n = 0;
    tg.state.p[1].hand.n = 0;
    tg.state.p[0].deck.n = 0;
    tg.state.p[1].deck.n = 0;
    for (int i = 0; i < 40; i++) test_add_to_deck(&tg, filler);
    for (int i = 0; i < 40; i++) test_add_to_deck_pl(&tg, 1, filler);
    test_add_to_hand(&tg, yoshi);
    test_give_energy(&tg, 20);

    int markers[2] = { -1, -1 };
    for (int i = 0; i < opp_n; i++) {
        int id = mid(&tg, FILLER);
        if (i < 2) markers[i] = id;
        test_add_to_hand_for(&tg, 1, id);
    }
    CHECK_EQ(tg.state.p[1].hand.n, opp_n, "opponent hand fixture size");
    int top_before = tg.state.p[1].deck.cards[0];
    int bottom_before = tg.state.p[1].deck.cards[tg.state.p[1].deck.n - 1];
    int opp_deck_before = tg.state.p[1].deck.n;

    int r = test_play_to_stage(&tg, yoshi, 1);
    CHECK_EQ(r, 1, "%s: the member is played", B_YOSHIKO);

    int saw_hand = 0, saw_tb = 0, guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
            !strcmp(c->zone, "hand")) {
            saw_hand = 1;
            int order[2] = { reverse ? 1 : 0, reverse ? 0 : 1 };
            int pos[2]; int np = 0;
            for (int k = 0; k < 2; k++) {
                int marker = markers[order[k]];
                int found = -1;
                for (int j = 0; j < c->n_filtered_indices && found < 0; j++)
                    if (tg.state.p[1].hand.cards[c->filtered_indices[j]] == marker)
                        found = j;
                if (found >= 0) pos[np++] = found;
            }
            CHECK_EQ(np, 2, "%s: both markers are offered", B_YOSHIKO);
            resume_idx(&tg, pos, np);
        } else if (c->kind == RB_CHOICE_SELECT_TARGET && c->is_deck_placement) {
            /* Rust raises this placement as SelectTarget with target
               "position|destination" (move/position.rs:428-528); the C carries
               the same label and marks the choice is_deck_placement
               (rabuka.h RbChoice). Pinning the old C-only literal
               "deck_top_or_bottom" made this arm unreachable once the label
               matched Rust, and the generic else answered the prompt as an
               ordinary target. */
            saw_tb = 1;
            resume_opt(&tg, pick_opt);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            resume_opt(&tg, 0);
        } else {
            resume_opt(&tg, 0);
        }
    }

    if (opp_n >= 6) {
        CHECK(saw_hand, "%s: the opponent hand pick is offered at 6+", B_YOSHIKO);
        CHECK(saw_tb, "%s: the top-or-bottom prompt appears", B_YOSHIKO);
        CHECK_EQ(tg.state.p[1].hand.n, opp_n - 2,
                 "%s: two cards left the opponent hand", B_YOSHIKO);
        CHECK_EQ(tg.state.p[1].deck.n, opp_deck_before + 2,
                 "%s: both cards reached the deck, not the waitroom", B_YOSHIKO);
        if (pick_opt == 0) {
            CHECK_EQ(tg.state.p[1].deck.cards[0], markers[reverse ? 1 : 0],
                     "%s: top pick puts the first-named marker on top", B_YOSHIKO);
            CHECK_EQ(tg.state.p[1].deck.cards[tg.state.p[1].deck.n - 1],
                     bottom_before, "%s: deck bottom unchanged on a top pick",
                     B_YOSHIKO);
        } else {
            RbBag *d = &tg.state.p[1].deck;
            CHECK_EQ(d->cards[d->n - 2], markers[reverse ? 1 : 0],
                     "%s: bottom segment keeps the named order", B_YOSHIKO);
            CHECK_EQ(d->cards[d->n - 1], markers[reverse ? 0 : 1],
                     "%s: second-named below the first", B_YOSHIKO);
            CHECK_EQ(d->cards[0], top_before,
                     "%s: deck top unchanged on a bottom pick", B_YOSHIKO);
        }
        for (int i = 0; i < 2; i++)
            CHECK(!bag_has(&tg.state.p[1].hand, markers[i]) &&
                  !bag_has(&tg.state.p[1].discard, markers[i]),
                  "%s: marker %d was placed, not held or discarded",
                  B_YOSHIKO, i);
    } else {
        CHECK(!saw_hand && !saw_tb,
              "%s: hand below 6 -> no placement prompts", B_YOSHIKO);
        CHECK_EQ(tg.state.p[1].hand.n, opp_n,
                 "%s: opponent hand untouched", B_YOSHIKO);
        CHECK_EQ(tg.state.p[1].deck.n, opp_deck_before,
                 "%s: opponent deck untouched", B_YOSHIKO);
    }
}

/* ── C. PL!S-pb2-015-P＋ ───────────────────────────────────────────────── */

#define C_YOSHIKO "PL!S-pb2-015-P\xEF\xBC\x8B"   /* fullwidth plus */
#define C_RIKO    "PL!S-PR-014-PR"   /* Guilty Kiss */
#define C_MARI    "PL!S-PR-020-PR"   /* Guilty Kiss */
#define C_MUS     "PL!-sd1-001-SD"   /* not Guilty Kiss */

static void c_run(int mode)
{
    /* mode 0: one other GK; 1: two others; 2: none; 3: one non-GK */
    test_game_new(&tg);
    int yoshi = mid(&tg, C_YOSHIKO);
    if (!pin_id(yoshi, C_YOSHIKO)) return;
    tg.state.p[0].stage[1] = yoshi;
    tg.state.p[0].stage_wait[1] = 0;
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    int others = (mode == 0) ? 1 : (mode == 1) ? 2 : (mode == 2) ? 0 : 1;
    int other_ids[2] = { -1, -1 };
    for (int i = 0; i < others; i++) {
        const char *no = (mode == 3) ? C_MUS : (i == 0 ? C_RIKO : C_MARI);
        other_ids[i] = mid(&tg, no);
        tg.state.p[0].stage[i == 0 ? 0 : 2] = other_ids[i];
        tg.state.p[0].stage_wait[i == 0 ? 0 : 2] = 0;
    }
    int filler = mid(&tg, FILLER);
    if (filler < 0) return;
    tg.state.p[0].deck.n = 0;
    int top[4];
    for (int i = 0; i < 4; i++) { top[i] = mid(&tg, FILLER); }
    for (int i = 3; i >= 0; i--) test_insert_deck_top(&tg, 0, top[i]);
    for (int i = 0; i < 10; i++) test_add_to_deck(&tg, filler);

    int fired = test_fire_trigger_on_card(&tg, yoshi, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", C_YOSHIKO);
    if (!fired) return;

    int saw = 0, options = -1, guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
            !strcmp(c->zone, "looked_at")) {
            saw = 1;
            if (options < 0) options = c->n_filtered_indices;
            int picks[8]; int np = c->count > 0 ? c->count : 1;
            if (np > 8) np = 8;
            for (int i = 0; i < np; i++) picks[i] = i;
            resume_idx(&tg, picks, np);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            resume_opt(&tg, 0);
        } else {
            resume_opt(&tg, 0);
        }
    }

    if (mode == 0) {
        CHECK(saw, "%s: the looked-at prompt appears with 1 other GK", C_YOSHIKO);
        CHECK_EQ(options, 2, "%s: exactly 2 cards looked at", C_YOSHIKO);
        CHECK(bag_has(&tg.state.p[0].hand, top[0]),
              "%s: first looked-at card is taken", C_YOSHIKO);
        CHECK(bag_has(&tg.state.p[0].discard, top[1]),
              "%s: the other looked-at card is discarded", C_YOSHIKO);
        CHECK(!bag_has(&tg.state.p[0].hand, top[2]) &&
              !bag_has(&tg.state.p[0].discard, top[2]),
              "%s: the third deck card was never looked at", C_YOSHIKO);
        CHECK_EQ(tg.state.p[0].deck.cards[0], top[2],
                 "%s: deck top is the first unlooked card", C_YOSHIKO);
    } else if (mode == 1) {
        CHECK(saw, "%s: the looked-at prompt appears with 2 others", C_YOSHIKO);
        CHECK_EQ(options, 4, "%s: look count scales 2 per other GK", C_YOSHIKO);
        CHECK_EQ(tg.state.p[0].hand.n, 1,
                 "%s: Q362 -- the take does NOT scale", C_YOSHIKO);
        for (int i = 1; i < 4; i++)
            CHECK(bag_has(&tg.state.p[0].discard, top[i]),
                  "%s: every other looked-at card is discarded", C_YOSHIKO);
    } else {
        CHECK(!saw, "%s: no qualifying other GK -> no look", C_YOSHIKO);
        CHECK_EQ(tg.state.p[0].hand.n, 0, "%s: nothing taken", C_YOSHIKO);
        CHECK_EQ(tg.state.p[0].deck.cards[0], top[0], "%s: deck untouched",
                 C_YOSHIKO);
    }
}

/* ── D. LL-bp8-001-R＋ ────────────────────────────────────────────────── */

#define D_JOINT "LL-bp8-001-R\xEF\xBC\x8B"
#define D_MEMBER "PL!HS-PR-007-PR"
#define D_LIVE   "PL!-sd1-020-SD"

static void d_run(int memberless)
{
    test_game_new(&tg);
    int joint = mid(&tg, D_JOINT);
    int member = mid(&tg, D_MEMBER);
    int live = mid(&tg, D_LIVE);
    int filler = mid(&tg, FILLER);
    if (!pin_id(joint, D_JOINT)) return;
    tg.state.p[0].stage[0] = joint;
    tg.state.p[0].stage_wait[0] = 0;
    tg.state.p[0].hand.n = 0;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;

    int window[6];
    for (int i = 0; i < 6; i++)
        window[i] = memberless ? live : (i == 0 ? member : filler);
    for (int i = 5; i >= 0; i--) test_insert_deck_top(&tg, 0, window[i]);

    int fired = test_fire_trigger_on_card(&tg, joint, TRIG_DEBUT);
    CHECK_EQ(fired, 1, "%s: the 登場 ability is queued", D_JOINT);
    if (!fired) return;

    int guard = 0;
    while (pending(&tg) && guard++ < 100) {
        const RbChoice *c = choice(&tg);
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            if (memberless) resume_idx(&tg, NULL, 0);
            else            resume_idx(&tg, (const int[]){ 0 }, 1);
        } else {
            resume_opt(&tg, 0);
        }
    }

    if (memberless) {
        CHECK(tg.state.p[0].under_cards[0].n == 0,
              "%s: no member in the window -> nothing under the card", D_JOINT);
        int drained = 0;
        for (int i = 0; i < tg.state.p[0].discard.n; i++)
            if (tg.state.p[0].discard.cards[i] == live) drained++;
        CHECK_EQ(drained, 6, "%s: all six non-members reach the waitroom", D_JOINT);
    } else {
        CHECK(test_zone_has_id(&tg, 0, "under0", member),
              "%s: the revealed member is placed under the joint card", D_JOINT);
        CHECK(!bag_has(&tg.state.p[0].discard, member),
              "%s: the pick is not also drained to the waitroom", D_JOINT);
        int drained = 0;
        for (int i = 0; i < tg.state.p[0].discard.n; i++)
            if (tg.state.p[0].discard.cards[i] == filler) drained++;
        CHECK(drained >= 5, "%s: the five unselected cards are discarded", D_JOINT);
    }
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_a(void)       { a_run(); }
static void case_b_top(void)   { b_run(6, 0, 0); }
static void case_b_bot(void)   { b_run(6, 1, 0); }
static void case_b_rev(void)   { b_run(6, 1, 1); }
static void case_b_five(void)  { b_run(5, 0, 0); }
static void case_b_seven(void) { b_run(7, 0, 0); }
static void case_c_one(void)   { c_run(0); }
static void case_c_two(void)   { c_run(1); }
static void case_c_none(void)  { c_run(2); }
static void case_c_nongk(void){ c_run(3); }
static void case_d_take(void)  { d_run(0); }
static void case_d_none(void)  { d_run(1); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "a_n_bp5_011_two_lives", case_a },
    { "b_s_pb2_006_top",       case_b_top },
    { "b_s_pb2_006_bottom",    case_b_bot },
    { "b_s_pb2_006_reversed",  case_b_rev },
    { "b_s_pb2_006_five",      case_b_five },
    { "b_s_pb2_006_seven",     case_b_seven },
    { "c_s_pb2_015_one",       case_c_one },
    { "c_s_pb2_015_two",       case_c_two },
    { "c_s_pb2_015_none",      case_c_none },
    { "c_s_pb2_015_non_gk",    case_c_nongk },
    { "d_ll_bp8_001_take",     case_d_take },
    { "d_ll_bp8_001_none",     case_d_none },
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
    printf("==== test_ability_coverage_debut_ports (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== debut_ports: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
