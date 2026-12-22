/* test_ability_coverage_s_pb2.c
 *
 * COVERAGE suite for the PL!S-pb2 wave (PBLS02), driven card by card from
 * the printed ability.  Each case is a fork; each assertion is an observable
 * outcome (zone move, modifier value, energy count), never a prompt alone.
 *
 * RUST TWINS (consulted for fixtures; every case cites its file)
 *   engine/tests/test_modules/effects/.../pb2_*_test.rs
 *
 * Identity: test_new_id() gives a DISTINCT copy; the card number of every
 * staged fixture is pinned with pin_id().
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_s_pb2\n"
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

static int is_waited(TestGame *g, int cid)
{
    const char *o = rb_mods_get_orientation(&g->state.mods, cid);
    return o && !strcmp(o, "wait");
}

/* ── trigger keywords, byte exact ──────────────────────────────────────── */
/* 登場 */
#define TRIG_DEBUT \
    "\xE7\x99\xBB\xE5\xA0\xB4"
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

/* ── prompts ───────────────────────────────────────────────────────────── */

static int pending(TestGame *g) { return rb_has_pending_choice(&g->state); }

/* Answer the standing prompt with option 0 (SelectCard -> first index). */
static void answer_zero(TestGame *g)
{
    const RbChoice *c = rb_get_pending_choice(&g->state);
    if (!c) return;
    if (c->kind == RB_CHOICE_SELECT_CARD) {
        const int zero[1] = { 0 };
        rb_resume_with_choice_indices(&g->state, zero, 1);
    } else {
        rb_resume_with_choice(&g->state, 0);
    }
}

/* Drain: take option 0 on anything that is not skippable, decline the rest.
 * This is Rust's drain_choices idiom: answer what cannot be declined. */
static int drain_accept(TestGame *g, int guard_max)
{
    int guard = 0;
    while (pending(g) && guard++ < guard_max) {
        const RbChoice *c = rb_get_pending_choice(&g->state);
        if (!c) break;
        if (getenv("RB_COV_DEBUG"))
            fprintf(stderr, "[DRAIN] kind=%d target='%s' zone='%s' skip=%d nf=%d\n",
                    (int)c->kind, c->target[0] ? c->target : "",
                    c->zone[0] ? c->zone : "", c->allow_skip,
                    c->n_filtered_indices);
        answer_zero(g);
    }
    return guard;
}

/* ══════════════════════════════════════════════════════════════════════════
 * 030 -- 起動E: gain heart04 x2 until live end
 *   twin: effects/gain/hearts/per_card/kanan_pb2_030_activation_heart04x2_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_030(void)
{
    const char *no = "PL!S-pb2-030-N";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_give_energy(&tg, 3);
    test_recalc(&tg);

    CHECK(test_activate_ability(&tg, me), "%s: activation accepted", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].energy_active, 2, "%s: exactly one energy paid", no);
    CHECK_EQ(test_get_heart_modifier(&tg, me, RB_HEART_BLUE), 2,
             "%s: gains heart04 x2", no);
    CHECK_EQ(test_get_heart_modifier(&tg, me, RB_HEART_YELLOW), 0,
             "%s: only heart04 is granted", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 019 -- 登場: opponent draws 2, gain heart02 x3
 *   twin: effects/draw/flat/chika_pb2_019_debut_opp_draws_two_heart02x3_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_019(void)
{
    const char *no = "PL!S-pb2-019-N";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_recalc(&tg);

    int opp_hand_before = tg.state.p[1].hand.n;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[1].hand.n, opp_hand_before + 2,
             "%s: the opponent draws 2", no);
    CHECK_EQ(test_get_heart_modifier(&tg, me, RB_HEART_YELLOW), 3,
             "%s: gains heart02 x3", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 008 -- 登場: if success fewer OR hand fewer, gain heart02 x2
 *   twin: effects/gain/hearts/per_card/mari_pb2_008_debut_heart02_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_008(int fewer)
{
    const char *no = "PL!S-pb2-008-PP";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;

    test_add_to_hand(&tg, filler);
    if (!fewer) {
        test_add_to_hand(&tg, mid(&tg, "PL!-sd1-011-SD"));
        test_add_to_hand(&tg, mid(&tg, "PL!-sd1-012-SD"));
    }
    /* own hand 1 (or 3) vs opponent hand 3: the hand leg is strictly fewer
     * only in the first case. */
    for (int i = 0; i < 3; i++)
        tg.state.p[1].hand.cards[tg.state.p[1].hand.n++] = filler;
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_heart_modifier(&tg, me, RB_HEART_YELLOW), fewer ? 2 : 0,
             "%s: hand leg %s -> heart02 x2", no, fewer ? "fewer" : "equal");
}

static void case_008_fewer(void) { case_008(1); }
static void case_008_equal(void) { case_008(0); }

/* ══════════════════════════════════════════════════════════════════════════
 * 032 -- 登場 optional discard 1: look 5, take a blade-heart-less Aqours
 *        member, rest to the waitroom
 *   twin: effects/look_select/you_pb2_032_look_no_blade_heart_aqours_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_032(void)
{
    const char *no = "PL!S-pb2-032-N";
    /* Twin fixtures (you_pb2_032_look_no_blade_heart_aqours_test.rs):
     * NO_BH is an Aqours member with no blade heart, WITH_BH has one,
     * MUS_NO_BH is the group decoy. */
    const char *good = "PL!S-PR-013-PR";
    const char *bh_decoy = "PL!S-PR-014-PR";
    const char *group_decoy = "PL!-sd1-001-SD";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int fodder = mid(&tg, "PL!-sd1-013-SD");
    int good_id = mid(&tg, good);
    int bh = mid(&tg, bh_decoy);
    int decoy = mid(&tg, group_decoy);
    if (!pin_id(good_id, good)) return;
    if (fodder < 0 || decoy < 0 || bh < 0) return;

    fill_decks_append(&tg, fodder, 10);
    /* looked-at pool: blade-heart decoy, match, group decoy, fillers */
    tg.state.p[0].deck.cards[0] = bh;
    tg.state.p[0].deck.cards[1] = good_id;
    tg.state.p[0].deck.cards[2] = decoy;
    tg.state.p[0].deck.cards[3] = fodder;
    tg.state.p[0].deck.cards[4] = fodder;

    tg.state.p[0].stage[1] = me;
    test_add_to_hand(&tg, fodder);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    CHECK(pending(&tg), "%s: the optional discard is offered", no);
    const int hand0[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, hand0, 1);  /* discard one */
    CHECK(pending(&tg), "%s: the look prompt follows", no);
    const int one[1] = { 0 };
    rb_resume_with_choice_indices(&tg.state, one, 1);
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, good_id),
          "%s: the eligible Aqours member reached the hand", no);
    CHECK(bag_has(&tg.state.p[0].discard, bh),
          "%s: the blade-heart member was discarded", no);
    CHECK(bag_has(&tg.state.p[0].discard, decoy),
          "%s: the μ's decoy was discarded (group filter)", no);
    CHECK(!bag_has(&tg.state.p[0].discard, good_id),
          "%s: the taken member was not discarded", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 037 -- ライブ開始時: activate ALL your cost<=4 members
 *   twin: effects/state/wait_activation/wake_challenger_pb2_037_activate_cost4_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_037(void)
{
    const char *no = "PL!S-pb2-037-L";
    const char *cheap = "PL!-PR-001-PR";   /* cost 4 -> eligible */
    const char *dear  = "PL!-PR-005-PR";   /* cost 9 -> not     */
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int c1 = mid(&tg, cheap);
    int c2 = mid(&tg, cheap);
    int d1 = mid(&tg, dear);
    if (!pin_id(c1, cheap) || !pin_id(d1, dear)) return;
    if (c2 < 0) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);

    tg.state.p[0].stage[0] = c1;
    tg.state.p[0].stage[1] = me;
    tg.state.p[0].stage[2] = c2;
    tg.state.p[1].stage[1] = d1;
    rb_mods_set_orientation(&tg.state.mods, c1, "wait");
    rb_mods_set_orientation(&tg.state.mods, c2, "wait");
    rb_mods_set_orientation(&tg.state.mods, d1, "wait");
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(is_waited(&tg, c1), 0, "%s: cost-4 member 1 activated", no);
    CHECK_EQ(is_waited(&tg, c2), 0, "%s: cost-4 member 2 activated", no);
    CHECK_EQ(is_waited(&tg, d1), 1,
             "%s: cost-9 member untouched (the cost filter)", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 005 -- ライブ成功時: if your yell revealed 10+, draw 1
 *   twin: jidou/yell/you_pb2_005_revealed_ten_draw_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_005(int revealed)
{
    const char *no = "PL!S-pb2-005-PP";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    if (filler < 0) return;
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    for (int i = 0; i < revealed; i++)
        rb_gsc_push_revealed_card(&tg.state, mid(&tg, "PL!-sd1-013-SD"));
    test_recalc(&tg);

    int hand_before = tg.state.p[0].hand.n;
    int deck_before = tg.state.p[0].deck.n;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand_before + (revealed >= 10 ? 1 : 0),
             "%s: %d revealed -> %s draw", no, revealed,
             revealed >= 10 ? "a" : "no");
    CHECK_EQ(tg.state.p[0].deck.n, deck_before - (revealed >= 10 ? 1 : 0),
             "%s: deck lost exactly the drawn card", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 012 -- 登場: recover a cost<=2 member from the waitroom
 *   twin: effects/recover/to_hand/dia_pb2_013_azalea_heart04_ten_recover_test.rs
 *         (same shape; the printed clause is 控え室からコスト2以下のメンバー
 *          カードを1枚手札に加える)
 * ════════════════════════════════════════════════════════════════════════ */
static void case_012(void)
{
    const char *no = "PL!S-pb2-012-P＋";
    const char *cheap = "PL!S-pb2-001-R";  /* cost 2 -> eligible  */
    const char *dear  = "PL!S-pb2-002-R";  /* cost 7 -> excluded */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int c = mid(&tg, cheap);
    int d = mid(&tg, dear);
    if (!pin_id(me, no) || !pin_id(c, cheap) || !pin_id(d, dear)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_discard(&tg, d);
    test_add_to_discard(&tg, c);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    /* Exactly one eligible card in the waitroom -> the engine auto-resolves
     * the pick (no prompt), which is why only the OUTCOME is asserted. */
    drain_accept(&tg, 8);

    CHECK(bag_has(&tg.state.p[0].hand, c),
          "%s: the cost<=2 member was recovered", no);
    CHECK(bag_has(&tg.state.p[0].discard, d),
          "%s: the cost-7 decoy stays in the waitroom", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 002 -- 起動: put up to 2 Aqours lives from the waitroom on the deck
 *        bottom; activate 1 energy per card placed
 *   twin: effects/compound/per_card/riko_pb2_002_deck_bottom_energy_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_002(void)
{
    const char *no = "PL!S-pb2-002-PP";
    const char *la = "PL!S-sd1-020-SD";   /* Aqours live */
    const char *lb = "PL!S-sd1-021-SD";   /* Aqours live */
    const char *decoy = "PL!-sd1-020-SD"; /* μ's live    */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int a = mid(&tg, la);
    int b = mid(&tg, lb);
    int d = mid(&tg, decoy);
    if (!pin_id(me, no) || !pin_id(a, la) || !pin_id(b, lb) || !pin_id(d, decoy))
        return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_discard(&tg, a);
    test_add_to_discard(&tg, d);
    test_add_to_discard(&tg, b);
    test_give_energy(&tg, 6);
    test_set_energy_active(&tg, 0, 1);
    test_recalc(&tg);

    int deck_before = tg.state.p[0].deck.n;
    CHECK(test_activate_ability(&tg, me), "%s: activation accepted", no);
    CHECK(pending(&tg), "%s: the deck-bottom cost is offered", no);
    const int two[2] = { 0, 1 };
    rb_resume_with_choice_indices(&tg.state, two, 2);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].deck.n, deck_before + 2,
             "%s: two cards reached the deck bottom", no);
    CHECK(bag_has(&tg.state.p[0].discard, d),
          "%s: the μ's decoy stays in the waitroom", no);
    CHECK_EQ(tg.state.p[0].energy_active, 3,
             "%s: 1 energy per placed card (1 -> 3)", no);
}

/* ══════════════════════════════════════════════════════════════════════════
 * 014 -- 登場: if another CYaRon member is on stage, BOTH seats put one
 *        energy from their energy deck WAITED
 *   twin: effects/energy/place/you_pb2_014_both_place_wait_energy_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_014(int other_present)
{
    const char *no = "PL!S-pb2-014-P＋";
    const char *other = "PL!S-pb2-001-R"; /* CYaRon！ member */
    test_game_new(&tg);
    int me = mid(&tg, no);
    int o = mid(&tg, other);
    if (!pin_id(me, no)) return;
    if (other_present && !pin_id(o, other)) return;
    int energy = mid(&tg, "LL-E-001-SD");
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    if (other_present) tg.state.p[0].stage[0] = o;
    test_add_to_energy_deck(&tg, 0, energy);
    test_add_to_energy_deck(&tg, 0, energy);
    test_add_to_energy_deck(&tg, 1, energy);
    test_add_to_energy_deck(&tg, 1, energy);
    test_recalc(&tg);

    int e0 = tg.state.p[0].energy.n;
    int e1 = tg.state.p[1].energy.n;
    int a0 = tg.state.p[0].energy_active;
    int a1 = tg.state.p[1].energy_active;
    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_DEBUT),
          "%s: the 登場 ability is queued", no);
    drain_accept(&tg, 8);

    if (other_present) {
        CHECK_EQ(tg.state.p[0].energy.n, e0 + 1,
                 "%s: own energy placed", no);
        CHECK_EQ(tg.state.p[1].energy.n, e1 + 1,
                 "%s: the OPPONENT also places one (自分と相手)", no);
        CHECK_EQ(tg.state.p[0].energy_active, a0,
                 "%s: it is placed WAITED", no);
        CHECK_EQ(tg.state.p[1].energy_active, a1,
                 "%s: the opponent's is placed WAITED too", no);
    } else {
        CHECK_EQ(tg.state.p[0].energy.n, e0,
                 "%s: no other CYaRon member -> nothing placed", no);
        CHECK_EQ(tg.state.p[1].energy.n, e1,
                 "%s: and nothing for the opponent", no);
    }
}

/* ══════════════════════════════════════════════════════════════════════════
 * 023 -- ライブ開始時: a CYaRon! card in the live zone -> 3 blades
 *   twin: effects/gain/blades/live_start/you_pb2_023_cyaron_live_zone_blades_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_023(int with_live)
{
    const char *no = "PL!S-pb2-023-N";
    const char *cy = "PL!S-bp6-022-L";    /* CYaRon! live */
    const char *mus = "PL!-sd1-020-SD";   /* μ's live decoy */
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int live = mid(&tg, with_live ? cy : mus);
    if (!pin_id(live, with_live ? cy : mus)) return;
    int filler = mid(&tg, "PL!-sd1-010-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[1] = me;
    test_add_to_live(&tg, live);
    test_recalc(&tg);

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_START),
          "%s: the ライブ開始時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(test_get_blade_modifier(&tg, me), with_live ? 3 : 0,
             "%s: %s live -> %s", no, with_live ? "CYaRon!" : "μ's",
             with_live ? "3 blades" : "no blades");
}

/* ══════════════════════════════════════════════════════════════════════════
 * 038 -- ライブ成功時: Aqours live revealed -> draw 1; 2+ Aqours members
 *        without blade heart revealed -> this card scores +1
 *   twin: effects/score/per_card/heroes_pb2_038_two_leg_draw_score_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_038(int live_leg, int score_leg)
{
    const char *no = "PL!S-pb2-038-L";
    const char *aq_live = "PL!S-sd1-020-SD";
    const char *aq_nobh = "PL!S-PR-013-PR";
    const char *aq_nobh2 = "PL!S-PR-016-PR";
    const char *mus_live = "PL!-sd1-020-SD";
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    test_add_to_live(&tg, me);
    test_recalc(&tg);
    rb_gsc_push_revealed_card(&tg.state, mid(&tg, live_leg ? aq_live : mus_live));
    if (score_leg) {
        rb_gsc_push_revealed_card(&tg.state, mid(&tg, aq_nobh));
        rb_gsc_push_revealed_card(&tg.state, mid(&tg, aq_nobh2));
    }
    int hand0 = tg.state.p[0].hand.n;
    int deck0 = tg.state.p[0].deck.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    drain_accept(&tg, 8);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + (live_leg ? 1 : 0),
             "%s: Aqours live revealed -> %s draw", no, live_leg ? "a" : "no");
    CHECK_EQ(tg.state.p[0].deck.n, deck0 - (live_leg ? 1 : 0),
             "%s: deck lost exactly the drawn card", no);
    CHECK_EQ(test_get_score_modifier(&tg, me), score_leg ? 1 : 0,
             "%s: two Aqours no-blade-heart members -> %s score", no,
             score_leg ? "+1" : "no");
}

/* ══════════════════════════════════════════════════════════════════════════
 * 039 -- ライブ成功時: 3 same-unit Aqours members on stage -> draw 1;
 *        all different names -> also recover an Aqours card
 *   twin: effects/draw/flat/hop_step_warai_pb2_039_same_unit_draw_recover_test.rs
 * ════════════════════════════════════════════════════════════════════════ */
static void case_039(void)
{
    const char *no = "PL!S-pb2-039-L";
    const char *chika = "PL!S-PR-013-PR";   /* CYaRon! 高海千歌 */
    const char *you   = "PL!S-PR-017-PR";   /* CYaRon! 渡辺 曜   */
    const char *ruby  = "PL!S-PR-021-PR";   /* CYaRon! 黒澤ルビィ */
    const char *wr    = "PL!S-PR-019-PR";   /* Aqours waitroom card */
    test_game_new(&tg);
    int me = mid(&tg, no);
    if (!pin_id(me, no)) return;
    int c = mid(&tg, chika);
    int y = mid(&tg, you);
    int r = mid(&tg, ruby);
    int w = mid(&tg, wr);
    int filler = mid(&tg, "PL!-sd1-013-SD");
    fill_decks_append(&tg, filler, 10);
    tg.state.p[0].stage[0] = c;
    tg.state.p[0].stage[1] = y;
    tg.state.p[0].stage[2] = r;
    test_add_to_discard(&tg, w);
    test_add_to_live(&tg, me);
    test_recalc(&tg);
    int hand0 = tg.state.p[0].hand.n;

    CHECK(test_fire_trigger_on_card(&tg, me, TRIG_LIVE_SUCCESS),
          "%s: the ライブ成功時 ability is queued", no);
    drain_accept(&tg, 12);

    CHECK_EQ(tg.state.p[0].hand.n, hand0 + 2,
             "%s: same-unit trio draws 1 and distinct names recovers 1", no);
    CHECK(!bag_has(&tg.state.p[0].discard, w),
          "%s: the Aqours waitroom card left the waitroom", no);
}

/* ══════════════════════════════════════════════════════════════════════════ */

static void case_005_ten(void)  { case_005(10); }
static void case_005_nine(void) { case_005(9); }
static void case_014_yes(void)  { case_014(1); }
static void case_014_no(void)   { case_014(0); }
static void case_023_yes(void)  { case_023(1); }
static void case_023_no(void)   { case_023(0); }
static void case_038_both(void) { case_038(1, 1); }
static void case_038_none(void) { case_038(0, 0); }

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
    printf("==== test_ability_coverage_s_pb2 ====\n");

    run("c030_kidou_heart04", case_030);
    run("c019_debut_opp_draw_heart02", case_019);
    run("c008_hand_fewer_heart02",  case_008_fewer);
    run("c008_hand_equal_control", case_008_equal);
    run("c032_look_take_aqours",  case_032);
    run("c037_activate_cost4",    case_037);
    run("c005_ten_revealed_draw", case_005_ten);
    run("c005_nine_revealed_control", case_005_nine);
    run("c012_recover_cost2",     case_012);
    run("c002_bottom_energy",     case_002);
    run("c014_both_energy",       case_014_yes);
    run("c014_no_other_control",  case_014_no);
    run("c023_cyaron_live_blades", case_023_yes);
    run("c023_mus_live_control",  case_023_no);
    run("c038_both_legs",         case_038_both);
    run("c038_neither_leg_control", case_038_none);
    run("c039_same_unit_recover", case_039);

    printf("\n==== s_pb2: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
