/* test_ability_coverage_aqours_live_start.c
 *
 * COVERAGE suite for five 『Aqours』 live abilities no C test named, each
 * ported from its Rust twin:
 *
 *   A. PL!S-cl1-012-CL  ライブ開始時: per 『Aqours』 live in the success zone,
 *      take the SAME-NAME live from the waitroom to the deck TOP.
 *   B. PL!S-cl1-013-CL  ライブ開始時: pick up to 6 『Aqours』 members without a
 *      blade heart from the waitroom, shuffle them to the deck bottom, then one
 *      stage 『Aqours』 member gains heart05 x2 per 2 placed cards.
 *   C. PL!S-cl1-010-CL  ライブ開始時: three filtered picks from the waitroom
 *      (score icon / ALL blade / [無2]), to the deck bottom, then the centre
 *      『Aqours』 member gains a blade per placed card.
 *   D. PL!S-pb2-041-L  ライブ開始時: if the stage is all 『AZALEA』, may put a
 *      cost<=20 『AZALEA』 member from the waitroom on the deck bottom; reduce
 *      this live's heart04 need by the placed member's heart04 count.
 *   E. PL!S-pb2-004-PP  ライブ成功時: pick an 『Aqours』 stage member, look N
 *      (its largest single-colour heart count) and take one.
 *
 * RUST TWINS
 *   effects/deck_order/s_cl1_012_kiseki_hikaru_per_unit_same_name_test.rs
 *   effects/deck_order/s_cl1_013_water_blue_new_world_test.rs
 *   effects/deck_order/s_cl1_010_mitaiken_horizon_three_pick_test.rs
 *   effects/cost_mod/required_hearts/travel_dna_pb2_041_bottom_azalea_heart04_reduce_test.rs
 *   effects/look_select/per_card/dia_pb2_004_max_heart_look_test.rs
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
    fprintf(stderr, "\n*** SIGNAL %d in test_ability_coverage_aqours_live_start\n"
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

/* ── trigger keywords, byte exact ─────────────────────────────────────── */
/* ライブ開始時 */
#define TRIG_LIVE_START \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE9\x96\x8B\xE5\xA7\x8B\xE6\x99\x82"
/* ライブ成功時 */
#define TRIG_LIVE_SUCCESS \
    "\xE3\x83\xA9\xE3\x82\xA4\xE3\x83\x96\xE6\x88\x90\xE5\x8A\x9F\xE6\x99\x82"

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

static void stage_member(TestGame *g, int area, int cid)
{
    g->state.p[0].stage[area] = cid;
    g->state.p[0].stage_wait[area] = 0;
}

static void fill_deck(TestGame *g, int n)
{
    int f = mid(g, FILLER);
    if (f < 0) return;
    for (int i = 0; i < n; i++) test_add_to_deck(g, f);
}

/* Answer the whole chain with a policy: hand/discard/live picks take index 0
 * of the offer, looked_at takes 0, anything else takes option 0. */
static int drain_generic(int guard_max)
{
    int guard = 0;
    while (pending(&tg) && guard++ < guard_max) {
        const RbChoice *c = choice(&tg);
        if (!c) break;
        if (c->kind == RB_CHOICE_SELECT_CARD) {
            resume_idx(&tg, (const int[]){ 0 }, 1);
        } else {
            resume_opt(&tg, 0);
        }
    }
    return guard;
}

/* ── A. PL!S-cl1-012-CL ────────────────────────────────────────────────── */

#define A_LIVE  "PL!S-cl1-012-CL"
#define A_UNIT  "PL!S-sd1-019-SD"
#define A_DECOY "PL!S-bp2-021-L"

static int a_setup(int with_unit, int with_same, int *same_out)
{
    test_game_new(&tg);
    int live = mid(&tg, A_LIVE);
    if (!pin_id(live, A_LIVE)) return -1;
    RbPlayer *P = &tg.state.p[0];
    P->live.n = 0;
    P->success.n = 0;
    P->discard.n = 0;
    P->deck.n = 0;
    fill_deck(&tg, 10);
    int unit = mid(&tg, A_UNIT);
    int same = mid(&tg, A_UNIT);
    int decoy = mid(&tg, A_DECOY);
    if (with_unit) test_add_to_success(&tg, unit);
    test_add_to_discard(&tg, decoy);
    if (with_same) test_add_to_discard(&tg, same);
    test_add_to_live(&tg, live);
    *same_out = same;
    return live;
}

static void a_run(int with_unit, int with_same, int decline)
{
    int same = -1;
    int live = a_setup(with_unit, with_same, &same);
    if (live < 0) return;
    int deck_before = tg.state.p[0].deck.n;
    int fired = test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", A_LIVE);
    if (!fired) return;

    if (!with_unit || !with_same) {
        test_drain_auto_choices(&tg);
        CHECK(!pending(&tg),
              "%s: no unit or no same-name twin -> no selection", A_LIVE);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: nothing moved into the deck", A_LIVE);
        return;
    }
    CHECK(pending(&tg), "%s: a unit offers its retrieval", A_LIVE);
    if (pending(&tg)) {
        CHECK_EQ(choice(&tg)->n_filtered_indices, 1,
                 "%s: only the SAME-NAME live is a candidate", A_LIVE);
        if (decline) resume_idx(&tg, NULL, 0);
        else         resume_idx(&tg, (const int[]){ 0 }, 1);
    }
    if (decline) {
        CHECK_EQ(tg.state.p[0].deck.n, deck_before,
                 "%s: declining leaves the 控え室 untouched", A_LIVE);
    } else {
        CHECK_EQ(tg.state.p[0].deck.cards[0], same,
                 "%s: the retrieved live goes to the deck TOP", A_LIVE);
        CHECK_EQ(tg.state.p[0].deck.n, deck_before + 1,
                 "%s: the card moved from the 控え室 into the deck", A_LIVE);
    }
}

/* ── B. PL!S-cl1-013-CL ────────────────────────────────────────────────── */

#define B_LIVE   "PL!S-cl1-013-CL"
#define B_PICK   "PL!S-PR-016-PR"   /* Aqours member, no blade heart */
#define B_CENTRE "PL!S-PR-013-PR"   /* Aqours member                */
#define B_HOLDER "PL!S-PR-015-PR"   /* member WITH a blade heart    */

static int b_setup(int which)
{
    /* which: 0 = one pick, 1 = pick + centre in waitroom (2 picks),
     *        2 = blade-heart holder */
    test_game_new(&tg);
    int live = mid(&tg, B_LIVE);
    int centre = mid(&tg, B_CENTRE);
    if (!pin_id(live, B_LIVE)) return -1;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    fill_deck(&tg, 10);
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage[i] = RB_EMPTY_SLOT;
    stage_member(&tg, 1, centre);
    test_add_to_discard(&tg, which == 2 ? mid(&tg, B_HOLDER) : mid(&tg, B_PICK));
    if (which == 1) test_add_to_discard(&tg, mid(&tg, B_CENTRE));
    test_add_to_live(&tg, live);
    return live;
}

static void b_run(int which)
{
    int live = b_setup(which);
    if (live < 0) return;
    int fired = test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", B_LIVE);
    if (!fired) return;

    if (which == 2) {
        CHECK(!pending(&tg),
              "%s: a member WITH a blade heart is not a candidate", B_LIVE);
        CHECK_EQ(tg.state.p[0].deck.n, 10, "%s: nothing moved", B_LIVE);
        return;
    }
    CHECK(pending(&tg), "%s: 「6枚まで」 offers a selection", B_LIVE);
    if (!pending(&tg)) return;
    int take = which == 1 ? 2 : 1;
    int picks[2] = { 0, 1 };
    resume_idx(&tg, picks, take);
    drain_generic(16);

    int deck_len = tg.state.p[0].deck.n;
    CHECK_EQ(deck_len, 10 + take, "%s: every pick moved under the deck", B_LIVE);
    if (which == 1) {
        CHECK_EQ(test_get_heart_modifier(&tg, tg.state.p[0].stage[1], 5), 2,
                 "%s: 2 placed cards grant heart05 x2 to one Aqours member",
                 B_LIVE);
    } else {
        CHECK_EQ(test_get_heart_modifier(&tg, tg.state.p[0].stage[1], 5), 0,
                 "%s: ONE placed card is not two -> no heart05", B_LIVE);
    }
}

/* ── C. PL!S-cl1-010-CL ────────────────────────────────────────────────── */

#define C_LIVE     "PL!S-cl1-010-CL"
#define C_SCORE    "PL!S-sd1-019-SD"   /* Aqours live with a score icon */
#define C_PLAIN    "PL!S-bp2-019-L"    /* Aqours live, no leg's icon     */
#define C_CENTRE   "PL!S-PR-013-PR"    /* Aqours member at centre       */

static int c_setup(const char *waitroom_no)
{
    test_game_new(&tg);
    int live = mid(&tg, C_LIVE);
    int member = mid(&tg, C_CENTRE);
    int wr = mid(&tg, waitroom_no);
    if (!pin_id(live, C_LIVE) || wr < 0) return -1;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    fill_deck(&tg, 10);
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage[i] = RB_EMPTY_SLOT;
    stage_member(&tg, 1, member);
    test_add_to_discard(&tg, wr);
    test_add_to_live(&tg, live);
    /* The blade grant is ライブ終了時まで: outside a live phase it is reverted
       before the assertion can see it (Rust twin sets FirstAttackerPerformance). */
    tg.state.phase = RB_PHASE_PERFORMANCE;
    return live;
}

static void c_run(const char *wr_no, int expect_prompt)
{
    int live = c_setup(wr_no);
    if (live < 0) return;
    int member = tg.state.p[0].stage[1];
    int wr = tg.state.p[0].discard.cards[0];
    int fired = test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", C_LIVE);
    if (!fired) return;

    if (!expect_prompt) {
        CHECK(!pending(&tg), "%s: a live satisfying no leg is not a candidate",
              C_LIVE);
        CHECK(!bag_has(&tg.state.p[0].deck, wr),
              "%s: nothing reached the deck", C_LIVE);
        return;
    }
    CHECK(pending(&tg), "%s: the score-icon leg is offered", C_LIVE);
    if (pending(&tg)) resume_idx(&tg, (const int[]){ 0 }, 1);
    CHECK(bag_has(&tg.state.p[0].deck, wr),
          "%s: the picked live goes under the deck", C_LIVE);
    CHECK_EQ(test_get_blade_modifier(&tg, member), 1,
             "%s: one placed card -> the centre member gains one blade", C_LIVE);
}

/* ── D. PL!S-pb2-041-L ─────────────────────────────────────────────────── */

#define D_LIVE "PL!S-pb2-041-L"
#define D_KANAN "PL!S-PR-015-PR"    /* AZALEA stage member */
#define D_DIA5  "PL!S-pb2-013-P\xEF\xBC\x8B"  /* AZALEA, cost 20, heart04 x5 */
#define D_MUS   "PL!-sd1-001-SD"
#define D_CHIKA "PL!S-PR-013-PR"    /* CYaRon! -- breaks AZALEA only */

static void d_run(int mixed, int accept)
{
    test_game_new(&tg);
    int live = mid(&tg, D_LIVE);
    int kanan = mid(&tg, D_KANAN);
    int pick = mid(&tg, D_DIA5);
    int mus = mid(&tg, D_MUS);
    if (!pin_id(live, D_LIVE) || !pin_id(pick, D_DIA5)) return;
    tg.state.p[0].discard.n = 0;
    tg.state.p[0].deck.n = 0;
    fill_deck(&tg, 10);
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage[i] = RB_EMPTY_SLOT;
    stage_member(&tg, 0, kanan);
    if (mixed) stage_member(&tg, 1, mid(&tg, D_CHIKA));
    test_add_to_discard(&tg, pick);
    test_add_to_discard(&tg, mus);
    test_add_to_live(&tg, live);

    int fired = test_fire_trigger_on_card(&tg, live, TRIG_LIVE_START);
    CHECK_EQ(fired, 1, "%s: the ライブ開始時 ability is queued", D_LIVE);
    if (!fired) return;

    if (mixed) {
        CHECK(!pending(&tg), "%s: a mixed stage fails 『AZALEA』のみ", D_LIVE);
        CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 4), 0,
                 "%s: need unchanged", D_LIVE);
        CHECK(bag_has(&tg.state.p[0].discard, pick),
              "%s: nothing was bottomed", D_LIVE);
        return;
    }
    CHECK(pending(&tg), "%s: the optional bottom prompt appears", D_LIVE);
    if (pending(&tg)) {
        const RbChoice *c = choice(&tg);
        int pos = 0;
        for (int j = 0; j < c->n_filtered_indices; j++)
            if (tg.state.p[0].discard.cards[c->filtered_indices[j]] == pick) pos = j;
        if (accept) resume_idx(&tg, &pos, 1);
        else        resume_idx(&tg, NULL, 0);
    }
    if (accept) {
        CHECK_EQ(tg.state.p[0].deck.cards[tg.state.p[0].deck.n - 1], pick,
                 "%s: the chosen AZALEA member is on the deck bottom", D_LIVE);
        CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 4), -5,
                 "%s: heart04 need reduced by 1 per printed heart04", D_LIVE);
        CHECK(bag_has(&tg.state.p[0].discard, mus),
              "%s: the μ's decoy stays in the waitroom", D_LIVE);
    } else {
        CHECK(bag_has(&tg.state.p[0].discard, pick),
              "%s: declined -- the pick stays in the waitroom", D_LIVE);
        CHECK_EQ(rb_mods_get_need_heart(&tg.state.mods, live, 4), 0,
                 "%s: declined -- need unchanged", D_LIVE);
    }
}

/* ── E. PL!S-pb2-004-PP ────────────────────────────────────────────────── */

#define E_DIA   "PL!S-pb2-004-PP"   /* hearts 02/04/05 x1 -> max 1 */
#define E_HANA  "PL!S-pb2-007-PP"    /* heart04 x6 -> max 6        */
#define E_MUS   "PL!-sd1-001-SD"     /* μ's decoy                  */
#define E_MARK  "PL!S-sd1-020-SD"    /* Aqours live marker         */

static int e_marker;
static int e_top0;

static int e_setup(int choose_hana)
{
    test_game_new(&tg);
    int dia = mid(&tg, E_DIA);
    int hana = mid(&tg, E_HANA);
    int decoy = mid(&tg, E_MUS);
    int marker = mid(&tg, E_MARK);
    if (!pin_id(dia, E_DIA) || !pin_id(hana, E_HANA)) return -1;
    e_marker = marker;
    for (int i = 0; i < RB_STAGE_SIZE; i++) tg.state.p[0].stage[i] = RB_EMPTY_SLOT;
    stage_member(&tg, 1, dia);
    stage_member(&tg, 0, hana);
    stage_member(&tg, 2, decoy);
    tg.state.p[0].deck.n = 0;
    int seq[7];
    for (int i = 0; i < 5; i++) seq[i] = mid(&tg, FILLER);
    seq[5] = marker;
    for (int i = 6; i < 7; i++) seq[i] = mid(&tg, FILLER);
    for (int i = 6; i >= 0; i--) test_insert_deck_top(&tg, 0, seq[i]);
    e_top0 = seq[0];
    test_add_to_live(&tg, dia);
    (void)choose_hana;
    return dia;
}

static void e_run(int choose_hana)
{
    int dia = e_setup(choose_hana);
    if (dia < 0) return;
    int want = choose_hana ? tg.state.p[0].stage[0] : dia;
    int fired = test_fire_trigger_on_card(&tg, dia, TRIG_LIVE_SUCCESS);
    CHECK_EQ(fired, 1, "%s: the ライブ成功時 ability is queued", E_DIA);
    if (!fired) return;

    int wait_marker = choose_hana ? e_marker : e_top0;
    int stage_opts = -1, look_opts = -1, guard = 0;
    while (pending(&tg) && guard++ < 16) {
        const RbChoice *c = choice(&tg);
        if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
            !strcmp(c->zone, "stage")) {
            if (stage_opts < 0) stage_opts = c->n_filtered_indices;
            int pos = -1;
            for (int j = 0; j < c->n_filtered_indices; j++) {
                int slot = c->n_filtered_indices ? c->filtered_indices[j] : j;
                if (tg.state.p[0].stage[slot] == want) { pos = j; break; }
            }
            CHECK(pos >= 0, "%s: the wanted member is offered", E_DIA);
            resume_idx(&tg, &pos, pos >= 0 ? 1 : 0);
        } else if (c->kind == RB_CHOICE_SELECT_CARD && c->zone[0] &&
                   !strcmp(c->zone, "looked_at")) {
            int pool[16];
            int pn = rb_looked_at_pool(0, pool, 16);
            if (look_opts < 0) look_opts = c->n_filtered_indices;
            int pos = -1;
            for (int j = 0; j < c->n_filtered_indices; j++) {
                int li = c->filtered_indices[j];
                if (li >= 0 && li < pn && pool[li] == wait_marker) { pos = j; break; }
            }
            CHECK(pos >= 0, "%s: the wanted looked-at card is offered", E_DIA);
            resume_idx(&tg, &pos, pos >= 0 ? 1 : 0);
        } else if (c->kind == RB_CHOICE_SELECT_AUTO_ABILITY) {
            resume_opt(&tg, 0);
        } else {
            resume_opt(&tg, 0);
        }
    }
    CHECK_EQ(stage_opts, 2,
             "%s: only the two Aqours stage members are offered", E_DIA);
    CHECK_EQ(look_opts, choose_hana ? 6 : 1,
             "%s: look count = the chosen member's largest heart colour", E_DIA);
    CHECK(bag_has(&tg.state.p[0].hand, wait_marker),
          "%s: the chosen looked-at card is taken", E_DIA);
}

/* ── case table ───────────────────────────────────────────────────────── */

static void case_a_retrieve(void)   { a_run(1, 1, 0); }
static void case_a_decline(void)    { a_run(1, 1, 1); }
static void case_a_no_unit(void)    { a_run(0, 1, 0); }
static void case_a_no_twin(void)    { a_run(1, 0, 0); }
static void case_b_one(void)        { b_run(0); }
static void case_b_two(void)        { b_run(1); }
static void case_b_holder(void)     { b_run(2); }
static void case_c_score(void)      { c_run(C_SCORE, 1); }
static void case_c_plain(void)      { c_run(C_PLAIN, 0); }
static void case_d_accept(void)     { d_run(0, 1); }
static void case_d_decline(void)    { d_run(0, 0); }
static void case_d_mixed(void)      { d_run(1, 1); }
static void case_e_hana(void)       { e_run(1); }
static void case_e_dia(void)        { e_run(0); }

struct Case { const char *name; void (*fn)(void); };
static const struct Case CASES[] = {
    { "a_cl1_012_retrieve", case_a_retrieve },
    { "a_cl1_012_decline",  case_a_decline },
    { "a_cl1_012_no_unit",  case_a_no_unit },
    { "a_cl1_012_no_twin",  case_a_no_twin },
    { "b_cl1_013_one",      case_b_one },
    { "b_cl1_013_two",      case_b_two },
    { "b_cl1_013_holder",   case_b_holder },
    { "c_cl1_010_score",    case_c_score },
    { "c_cl1_010_plain",    case_c_plain },
    { "d_pb2_041_accept",   case_d_accept },
    { "d_pb2_041_decline",  case_d_decline },
    { "d_pb2_041_mixed",    case_d_mixed },
    { "e_pb2_004_hana",     case_e_hana },
    { "e_pb2_004_dia",      case_e_dia },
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
    printf("==== test_ability_coverage_aqours_live_start (%d cases) ====\n", N_CASES);
    for (int i = 0; i < N_CASES; i++) run(CASES[i].name, CASES[i].fn);

    printf("\n==== aqours_live_start: %d cases (%d ok, %d failed, %d crashed), "
           "%ld checks, %d failures, %d setup bugs ====\n",
           n_ok + n_failed + n_crashed, n_ok, n_failed, n_crashed, checks,
           failures, setup_bugs);

    rb_unload();
    return (failures == 0 && setup_bugs == 0) ? 0 : 1;
}
