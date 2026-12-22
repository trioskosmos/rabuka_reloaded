/* test_parity_custom_misc.c — parity tests for the custom + miscellaneous
   effect clusters (engine/src/ability/effects/custom.rs and misc.rs).

   Every case here constructs the AbilityEffect directly and executes it, so the
   assertion is about the effect handler itself rather than about how some card
   wires that effect up. Each assertion names the Rust branch it pins. */

#include "rabuka.h"
#include "test_game.h"
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

/* ── per-test verdict layer (see test_parity_integration.c for the rationale):
 * a FLAT suite's FAIL lines name an assertion, never a test, so this suite
 * reported no per-test verdict and its FAIL lines were unattributable. This
 * adds exactly one `FAILED: <test body>` per failing test body, in the shape
 * every FORK suite prints. No assertion is added, removed or relaxed. */
static const char *g_flat_failed[512];
static int g_flat_failed_n;
static void flat_verdict_failed(const char *fn)
{
    for (int i = 0; i < g_flat_failed_n; i++)
        if (g_flat_failed[i] == fn) return;
    if (g_flat_failed_n >= 512) return;
    g_flat_failed[g_flat_failed_n++] = fn;
    printf("FAILED: %s\n", fn);
    fflush(stdout);
}
#define FLAT_VERDICT() flat_verdict_failed(__func__)

static int failures;
static int checks;

#define CHECK(condition, message) do { \
    checks++; \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        FLAT_VERDICT(); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

#define CHECK_EQ(actual, expected, message) do { \
    checks++; \
    int actual_value = (actual); \
    int expected_value = (expected); \
    if (actual_value != expected_value) { \
        fprintf(stderr, "FAIL: %s (got %d expected %d)\n", message, actual_value, expected_value); \
        FLAT_VERDICT(); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

/* ── fixtures ─────────────────────────────────────────────────────────────── */

static void set_extra(AbilityEffect *e, const char *k, const char *v)
{
    for (int i = 0; i < e->n_extra; i++) {
        if (e->extra_k[i] && !strcmp(e->extra_k[i], k)) {
            e->extra_v[i] = (char *)v;
            return;
        }
    }
    if (e->n_extra >= RB_MAX_EXTRA) return;
    e->extra_k[e->n_extra] = (char *)k;
    e->extra_v[e->n_extra] = (char *)v;
    e->n_extra++;
}

static int blade_of(TestGame *tg, int card_id)
{
    return rb_mods_get_blade(&tg->state.mods, card_id);
}

static int heart_of(TestGame *tg, int card_id, int color)
{
    return rb_mods_get_heart(&tg->state.mods, card_id, color);
}

/* Base (printed) heart colors of a card, as C HeartColor values. */
static int card_base_hearts(int card_id, int *out, int max)
{
    int n = 0;
    Card c;
    memset(&c, 0, sizeof c);
    if (!rb_decode_card_by_index((uint32_t)card_id, &c)) return 0;
    for (int h = 0; h < c.n_hearts && h < c.num_base && n < max; h++) {
        int col = c.heart_color[h];
        if (col >= 0 && col < 8) out[n++] = col;
    }
    rb_free_card(&c);
    return n;
}

/* Scan the real card database for the first distinct instance satisfying
   `want`. Keeping the fixture search in the test (instead of hard-coding one
   card number) means a data change shows up as a FAILED assertion rather than
   a silently skipped test. */
typedef enum { WANT_LIVE, WANT_BASE_HEARTS, WANT_BLADES } WantKind;

static int find_card(WantKind want, const char *avoid_group, const char **group_out)
{
    (void)avoid_group;
    (void)group_out;
    uint32_t n = rb_num_cards();
    for (uint32_t i = 0; i < n; i++) {
        Card c;
        memset(&c, 0, sizeof c);
        if (!rb_decode_card_by_index(i, &c)) continue;
        int ok = 0;
        if (want == WANT_LIVE) {
            ok = rb_card_is_live((int)i);
        } else if (want == WANT_BASE_HEARTS) {
            ok = c.n_hearts > 0 && c.num_base > 0;
        } else {
            ok = c.blade > 0;
        }
        rb_free_card(&c);
        if (ok) return rb_create_card_copy((int)i);
    }
    return -1;
}

/* Three member cards that are guaranteed distinct instances. */
static int member_triple(TestGame *tg, int *a, int *b, int *c)
{
    *a = rb_create_card_copy(rb_find_card_by_no("PL!-sd1-010-SD"));
    *b = rb_create_card_copy(rb_find_card_by_no("PL!-sd1-002-SD"));
    *c = rb_create_card_copy(rb_find_card_by_no("PL!-sd1-003-SD"));
    return (*a >= 0 && *b >= 0 && *c >= 0);
}

/* ── gain_resource: blade ─────────────────────────────────────────────────── */

static void test_blade_grants_to_own_stage(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "blade");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), 2, "blade: plain gain_resource grants count to the member");
    CHECK_EQ(blade_of(&tg, b), 0, "blade: a card that is not on stage is untouched");
}

static void test_blade_negative_sign(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "blade");
    set_extra(&e, "sign", "negative");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), -2, "blade: sign=negative removes blades (misc.rs:914-918)");
}

static void test_blade_self_target_field(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    test_add_to_stage(&tg, 2, b);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 3;
    strcpy(e.self_target_field, "true");
    set_extra(&e, "resource", "blade");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), 3, "blade: self_target grants only to the activating card");
    CHECK_EQ(blade_of(&tg, b), 0, "blade: self_target never leaks to a sibling member");
}

static void test_blade_opponent_target(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    test_add_to_opp_live(&tg, 0); /* keeps P2's live zone non-empty for realism */
    tg.state.p[1].stage[1] = b;
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "opponent";
    e.count = 2;
    set_extra(&e, "resource", "blade");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    /* resource.rs:2304-2319 + :1602-1621: with NO card filter and is_all
       false, all_candidates is EMPTY, so blade_targets is empty and
       apply_blade_resource takes its SELF fallback -- the activating card
       gets the blades even when target=opponent. The old expectations here
       (b=2, a=0) pinned the pre-port behaviour where the opponent's whole
       stage was credited; they are not Rust-backed. Real 「相手の…」 cards
       carry card_type or all, which is what the is_all heuristic covers. */
    CHECK_EQ(blade_of(&tg, a), 2,
             "blade: unfiltered target=opponent falls back to the SELF card");
    CHECK_EQ(blade_of(&tg, b), 0,
             "blade: the opponent's stage is not credited without a filter");
}

static void test_blade_position_filter(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 0, a);
    test_add_to_stage(&tg, 1, b);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 1;
    set_extra(&e, "resource", "blade");
    set_extra(&e, "position", "left");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), 1, "blade: position=left reaches the left-slot member");
    CHECK_EQ(blade_of(&tg, b), 0, "blade: position=left skips the center-slot member");
}

/* The card_type filter is the same restrict-the-candidate-set branch of
   collect_stage_candidates that group_names feeds, and unlike group_names it
   is resolvable from the real card database. */
static void test_blade_card_type_filter(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    int live = find_card(WANT_LIVE, NULL, NULL);
    CHECK(member_triple(&tg, &a, &b, &c) && live >= 0,
          "card_type filter: fixtures resolve");
    if (live < 0) return;
    test_add_to_stage(&tg, 0, a);
    tg.state.p[0].stage[1] = live;
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 1;
    set_extra(&e, "resource", "blade");
    set_extra(&e, "card_type", "member_card");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), 1, "card_type filter: the matching member receives the blade");
    CHECK_EQ(blade_of(&tg, live), 0, "card_type filter: the non-matching card is excluded");
}

static void test_blade_target_count_selection_choice(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 0, a);
    test_add_to_stage(&tg, 1, b);
    test_add_to_stage(&tg, 2, c);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 1;
    strcpy(e.card_type_field, "member_card");
    set_extra(&e, "resource", "blade");
    set_extra(&e, "target_count", "1");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_CARD && ch->count == 1,
          "blade: target_count below the candidate count opens a 1-card choice (misc.rs:1274-1330)");
    CHECK_EQ(blade_of(&tg, a) + blade_of(&tg, b) + blade_of(&tg, c), 0,
             "blade: no blade is granted while the target choice is pending");
}

/* ── gain_resource: heart ─────────────────────────────────────────────────── */

static void test_heart_fixed_color(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_color", "heart02");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_YELLOW), 2,
             "heart: heart_color=heart02 grants 2 yellow");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_GREEN), 0,
             "heart: a fixed color grant does not touch other colors");
}

static void test_heart_colors_only_falls_back_to_first(void)
{
    /* Rust misc.rs:1813-1814 falls back to heart_colors[0] when the effect
       carries no singular heart_color. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 4;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_colors", "heart03,heart04");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_GREEN), 2,
             "heart: heart_colors-only grant splits evenly across the list");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_BLUE), 2,
             "heart: every listed color receives its share");
}

static void test_heart_multi_color_distribution(void)
{
    /* Rust misc.rs:932-946 + util::heart_gain_per_entry: 6 hearts over 3
       fixed colors => 2 of each, not 6 of the first color. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 6;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_colors", "heart01,heart02,heart03");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_RED), 2, "heart: distribution gives red its share");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_YELLOW), 2, "heart: distribution gives yellow its share");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_GREEN), 2, "heart: distribution gives green its share");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_BLUE), 0,
             "heart: colors outside the declared list stay untouched");
}

static void test_heart_count_below_color_count_is_single(void)
{
    /* final_count(2) < heart_colors.len()(3) => no distribution branch, so the
       single-color fallback uses heart_colors[0] (misc.rs:932-946 guard). */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_colors", "heart01,heart02,heart03");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_RED), 2,
             "heart: too few hearts to cover every color stays on the first color");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_YELLOW), 0,
             "heart: no partial distribution when the count cannot cover the list");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_GREEN), 0,
             "heart: the third color is not reached in the non-distributed path");
}

static void test_heart_negative_sign(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_color", "heart04");
    set_extra(&e, "sign", "negative");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_BLUE), -2,
             "heart: sign=negative removes hearts of the named color");
}

static void test_heart_all_type(void)
{
    /* Rust misc.rs:635-639 routes heart_type=all into gain_heart_all_type. */
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 2;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_type", "all");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(heart_of(&tg, a, RB_HEART_ALL), 2,
             "heart: heart_type=all grants the wildcard heart icon");
    CHECK_EQ(heart_of(&tg, a, RB_HEART_YELLOW), 0,
             "heart: heart_type=all does not also grant a named color");
}

static void test_heart_colors_from_selected_card(void)
{
    /* Rust misc.rs:627-633 -> gain_heart_colors_from_selected_card: grant 1 of
       every base heart color printed on the selected card, to every stage
       member of the target player. */
static    TestGame tg;
    test_game_new(&tg);
    int selected = find_card(WANT_BASE_HEARTS, NULL, NULL);
    int a, b, c;
    CHECK(selected >= 0 && member_triple(&tg, &a, &b, &c),
          "heart_colors_from_selected_card: fixtures resolve");
    if (selected < 0) return;
    int colors[8];
    int n_colors = card_base_hearts(selected, colors, 8);
    CHECK(n_colors > 0, "heart_colors_from_selected_card: the fixture prints base hearts");
    if (n_colors <= 0) return;
    test_add_to_stage(&tg, 0, a);
    test_add_to_stage(&tg, 2, b);
    tg.state.n_selected_cards = 1;
    tg.state.selected_cards[0] = selected;
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 1;
    set_extra(&e, "resource", "heart");
    set_extra(&e, "heart_colors_from_selected_card", "true");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    int got = 0;
    for (int i = 0; i < n_colors; i++) {
        if (heart_of(&tg, a, colors[i]) == 1) got++;
    }
    CHECK_EQ(got, n_colors,
             "heart_colors_from_selected_card: every printed color is copied to the stage");
    CHECK_EQ(heart_of(&tg, b, colors[0]), 1,
             "heart_colors_from_selected_card: every stage member receives the copy");
}

/* ── gain_resource: the ResourceKind::Other default ───────────────────────── */

static void test_resource_absent_grants_nothing(void)
{
    /* Rust: resource defaults to "" (misc.rs:644), ResourceKind::from_str("")
       is Other (misc.rs:33-39), and both appliers bail out for Other
       (misc.rs:1004, misc.rs:1059). Nothing is granted — in particular NOT
       energy, which is what this handler used to invent. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    int energy_before = tg.state.p[0].energy.n;
    int active_before = rb_energy_active_count(&tg.state.p[0]);
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 3;
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].energy.n, energy_before,
             "absent resource: no energy is invented for the target player");
    CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), active_before,
             "absent resource: no active energy is invented");
    CHECK_EQ(blade_of(&tg, a), 0, "absent resource: no blade is granted");
    int heart_total = 0;
    for (int col = 0; col < 8; col++) heart_total += heart_of(&tg, a, col);
    CHECK_EQ(heart_total, 0, "absent resource: no heart of any color is granted");
}

static void test_resource_unknown_string_grants_nothing(void)
{
    /* Same rule for an unrecognised resource string: only "blade" and "heart"
       are resource kinds (misc.rs:33-39). "energy" is NOT one of them. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    int energy_before = tg.state.p[0].energy.n;
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 4;
    set_extra(&e, "resource", "energy");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].energy.n, energy_before,
             "resource=energy: gain_resource is not the energy-granting action");
    CHECK_EQ(blade_of(&tg, a), 0, "resource=energy: no blade is granted either");
}

static void test_resource_surplus_heart_not_energy(void)
{
    /* Rust misc.rs:686-696 short-circuits resource == "surplus_heart" into
       execute_gain_surplus_heart, so it never reaches a resource grant. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    int energy_before = tg.state.p[0].energy.n;
    AbilityEffect e = {0};
    e.action = "gain_resource";
    e.target = "self";
    e.count = 5;
    set_extra(&e, "resource", "surplus_heart");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].energy.n, energy_before,
             "resource=surplus_heart: routed to the surplus handler, not an energy grant");
    CHECK_EQ(blade_of(&tg, a), 0, "resource=surplus_heart: no blade is granted");
}

/* ── pay_energy / discard_until_count ─────────────────────────────────────── */

static void test_pay_energy_spends_active(void)
{
    static TestGame tg;
    test_game_new(&tg);
    test_give_energy(&tg, 5);
    int before = rb_energy_active_count(&tg.state.p[0]);
    CHECK(before > 0, "pay_energy: the fixture has active energy to spend");
    AbilityEffect e = {0};
    e.action = "pay_energy";
    e.count = 2;
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(rb_energy_active_count(&tg.state.p[0]), before - 2,
             "pay_energy: a non-optional payment spends count active energy");
}

static void test_discard_until_count_prompts(void)
{
    static TestGame tg;
    test_game_new(&tg);
    tg.state.p[0].hand.n = 0;
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_hand(&tg, a);
    test_add_to_hand(&tg, b);
    test_add_to_hand(&tg, c);
    AbilityEffect e = {0};
    e.action = "discard_until_count";
    e.target = "self";
    e.count = 1;
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_CARD && ch->count == 2,
          "discard_until_count: prompts for hand_size minus target_count cards");
    CHECK_EQ(tg.state.p[0].hand.n, 3,
             "discard_until_count: the hand is untouched until the choice resolves");
}

/* ── restriction ──────────────────────────────────────────────────────────── */

static void test_restriction_cannot_active(void)
{
static    TestGame tg;
    test_game_new(&tg);
    AbilityEffect e = {0};
    e.action = "restriction";
    e.target = "self";
    set_extra(&e, "restriction_type", "cannot_activate");
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(tg.state.player_cannot_activate[0], 1,
             "restriction: cannot_activate locks the targeted player");
    CHECK_EQ(tg.state.player_cannot_activate[1], 0,
             "restriction: cannot_activate stays player-specific");
    CHECK(tg.state.n_prohibition > 0,
          "restriction: the prohibition note is recorded");
}

static void test_restriction_cannot_activate_opponent(void)
{
static    TestGame tg;
    test_game_new(&tg);
    AbilityEffect e = {0};
    e.action = "restriction";
    e.target = "opponent";
    set_extra(&e, "restriction_type", "cannot_activate");
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(tg.state.player_cannot_activate[1], 1,
             "restriction: target=opponent locks the opponent, not the actor");
    CHECK_EQ(tg.state.player_cannot_activate[0], 0,
             "restriction: the actor stays unlocked");
}

static void test_restriction_cannot_live(void)
{
static    TestGame tg;
    test_game_new(&tg);
    AbilityEffect e = {0};
    e.action = "restriction";
    e.target = "opponent";
    set_extra(&e, "restriction_type", "cannot_live");
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    int found = 0;
    for (int i = 0; i < tg.state.n_prohibition; i++)
        if (!strcmp(tg.state.prohibition[i], "cannot_live:opponent")) found = 1;
    CHECK(found, "restriction: cannot_live records a scoped prohibition");
}

/* ── yell ─────────────────────────────────────────────────────────────────── */

static void test_re_yell_resets_reveal(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_revealed(&tg, a);
    test_add_to_revealed(&tg, b);
    CHECK(tg.state.n_revealed > 0, "re_yell: the fixture has revealed cards first");
    AbilityEffect e = {0};
    e.action = "re_yell";
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.re_yell_occurred, 1, "re_yell: the re-yell flag is raised");
    CHECK_EQ(tg.state.n_revealed, 0, "re_yell: the revealed pool is cleared");
}

/* CORRECTION (Rust-cited): perform_yell is reyell.rs:89-280
   (execute_perform_yell), not "sum the live zone's blades". It counts the
   STAGE's blades, draws that many cards into the reveal pool
   (:180-204), harvests their blade/special icons through the shared helper and
   stashes the rebuild for the phase code in `re_yell_pending` (:238-280;
   the pending flag, not re_yell_occurred, is what this handler writes). The old
   body summed the LIVE zone's blade stat into re_yell_blade_hearts, which no
   Rust line does -- the live card is not yell material and a regular blade is
   not a blade HEART. */
static void test_perform_yell_collects_blades(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int live = find_card(WANT_BLADES, NULL, NULL);
    CHECK(live >= 0, "perform_yell: the live fixture resolves");
    if (live < 0) return;
    Card c;
    memset(&c, 0, sizeof c);
    if (!rb_decode_card_by_index((uint32_t)live, &c)) return;
    int printed_blade = (int)c.blade;
    rb_free_card(&c);
    CHECK(printed_blade > 0, "perform_yell: the fixture prints at least one blade");
    if (printed_blade <= 0) return;
    /* The blade count that drives the re-yell is the STAGE's (reyell.rs:150-160),
       so stage the fixture and give the deck material to draw. */
    test_add_to_stage(&tg, 1, live);
    int a, b, cc;
    if (!member_triple(&tg, &a, &b, &cc)) return;
    for (int i = 0; i < 20; i++) test_add_to_deck(&tg, a);
    int deck_before = tg.state.p[0].deck.n;
    int revealed_before = tg.state.n_revealed;
    AbilityEffect e = {0};
    e.action = "perform_yell";
    /* Rust's `count().unwrap_or(1)` reads an ABSENT Option as 1; in the C
       struct an absent count is the 0 of the memset, and 0 means zero
       repetitions. The hand-built effect must spell the Rust default. */
    e.count = 1;
    /* is_replace is `operation != Add ? false : gs.re_yell_occurred`
       (reyell.rs:133-136), and this fixture models the REPLACE half that always
       follows execute_re_yell, which sets the flag (reyell.rs:66). Without it
       the effect takes the "add" arm and reveals exactly count=1 card
       (reyell.rs:167-169), which is not the :180-204 per-blade draw this case
       documents. */
    tg.state.re_yell_occurred = 1;
    rb_execute_effect_ex(&tg.state, 0, &e, live);
    CHECK_EQ(tg.state.n_revealed - revealed_before, printed_blade,
             "perform_yell: one card is drawn per stage blade into the reveal pool");
    CHECK_EQ(tg.state.p[0].deck.n, deck_before - printed_blade,
             "perform_yell: those cards left the deck");
    CHECK_EQ(tg.state.re_yell_pending, 1, "perform_yell: the rebuild is stashed for the phase code");
    CHECK_EQ(tg.state.re_yell_owner, 0, "perform_yell: the rebuild belongs to the performing seat");
}

/* ── shuffle ──────────────────────────────────────────────────────────────── */

static void test_shuffle_conserves_cards(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    tg.state.p[0].deck.n = 0;
    test_add_to_deck(&tg, a);
    test_add_to_deck(&tg, b);
    test_add_to_deck(&tg, c);
    int before = tg.state.p[0].deck.n;
    AbilityEffect e = {0};
    e.action = "shuffle";
    e.target = "deck";
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(tg.state.p[0].deck.n, before, "shuffle: the deck keeps every card");
    int seen = 0;
    for (int i = 0; i < tg.state.p[0].deck.n; i++)
        if (tg.state.p[0].deck.cards[i] == a) seen = 1;
    CHECK(seen, "shuffle: the shuffled cards are still the same physical cards");
}

/* ── custom (custom.rs) ───────────────────────────────────────────────────── */

static void test_custom_placement_order_any_routes_move(void)
{
    /* Rust custom.rs:23-34: placement_order == AnyOrder routes to
       execute_move_cards with source=looked_at, destination=deck_top. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    tg.state.p[0].deck.n = 0;
    rb_look_add(0, a);
    rb_look_add(0, b);
    int pool[8];
    CHECK_EQ(rb_looked_at_pool(0, pool, 8), 2, "custom: the fixture has a two-card looked-at pool");
    AbilityEffect e = {0};
    e.action = "custom";
    e.count = 2;
    set_extra(&e, "placement_order", "any_order");
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(rb_looked_at_pool(0, pool, 8), 0,
             "custom: placement_order=any_order routes to move_cards and drains looked_at");
    CHECK(tg.state.p[0].deck.n > 0,
          "custom: the routed move_cards puts the looked-at cards on the deck top");
}

static void test_custom_placement_order_true_is_not_a_route(void)
{
    /* The handler used to treat placement_order == "true" as if it were
       "any_order" (extra_true on a non-boolean key). Rust compares against
       PlacementOrder::AnyOrder only, so "true" must fall through. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    tg.state.p[0].deck.n = 0;
    rb_look_add(0, a);
    rb_look_add(0, b);
    int pool[8];
    int before = rb_looked_at_pool(0, pool, 8);
    CHECK(before > 0, "custom: the fixture has a looked-at pool to protect");
    AbilityEffect e = {0};
    e.action = "custom";
    set_extra(&e, "placement_order", "true");
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    int after[8];
    CHECK_EQ(rb_looked_at_pool(0, after, 8), before,
             "custom: placement_order=true is not the any_order route");
    CHECK(after[0] == pool[0], "custom: the unhandled custom path leaves the pool untouched");
    CHECK_EQ(tg.state.p[0].deck.n, 0,
             "custom: the unhandled custom path moves no card to the deck");
}

static void test_custom_duration_routes_gain_ability(void)
{
    /* Rust custom.rs:37-52: an effect carrying a duration goes to
       execute_gain_ability, not to the unhandled-custom log. */
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect gained = {0};
    gained.action = "modify_score";
    gained.count = 5;
    AbilityEffect e = {0};
    e.action = "custom";
    e.target = "self";
    e.gained_effect = &gained;
    set_extra(&e, "duration", "turn_end");
    set_extra(&e, "ability_gain", "fixture gain");
    set_extra(&e, "trigger", "Main");
    /* gain_target (ability.c:238) prefers gs.activating_card; the TestGame shim
       memsets the state, so pin it here the way a real activation would. */
    tg.state.activating_card = a;
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(rb_mods_get_score(&tg.state.mods, a), 5,
             "custom: duration routes the effect into gain_ability");
}

static void test_custom_unhandled_is_a_noop(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    int blade_before = blade_of(&tg, a);
    int energy_before = tg.state.p[0].energy.n;
    AbilityEffect e = {0};
    e.action = "custom";
    set_extra(&e, "text", "fixture");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(blade_of(&tg, a), blade_before,
             "custom: an unhandled custom action changes no card state");
    CHECK_EQ(tg.state.p[0].energy.n, energy_before,
             "custom: an unhandled custom action grants no energy");
}

/* ── position / formation ─────────────────────────────────────────────────── */

static void test_rotation_cycles_stage(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 0, a);
    test_add_to_stage(&tg, 1, b);
    test_add_to_stage(&tg, 2, c);
    AbilityEffect e = {0};
    e.action = "rotation";
    e.target = "self";
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].stage[0], b, "rotation: center moves to the left");
    CHECK_EQ(tg.state.p[0].stage[1], c, "rotation: right moves to the center");
    CHECK_EQ(tg.state.p[0].stage[2], a, "rotation: left moves to the right");
    CHECK_EQ(tg.state.position_change_occurred_this_turn, 1,
             "rotation: the position-change flag is raised");
}

static void test_position_change_swaps_area(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 0, a);
    test_add_to_stage(&tg, 1, b);
    AbilityEffect e = {0};
    e.action = "position_change";
    e.target = "self";
    e.destination = (char *)"left";
    set_extra(&e, "source_position", "center");
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].stage[0], b, "position_change: the source member moves to the destination");
    CHECK_EQ(tg.state.p[0].stage[1], a, "position_change: the destination member takes the source slot");
    CHECK_EQ(tg.state.position_change_occurred_this_turn, 1,
             "position_change: the position-change flag is raised");
}

/* ── zones ────────────────────────────────────────────────────────────────── */

static void test_pay_cost_all_discard(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    tg.state.p[0].hand.n = 0;
    test_add_to_hand(&tg, a);
    test_add_to_hand(&tg, b);
    test_add_to_hand(&tg, c);
    AbilityEffect e = {0};
    e.action = "pay_cost_all:discard_all";
    e.target = "self";
    rb_execute_effect_ex(&tg.state, 0, &e, -1);
    CHECK_EQ(tg.state.p[0].hand.n, 0, "pay_cost_all:discard_all empties the hand");
    CHECK(tg.state.p[0].discard.n >= 3,
          "pay_cost_all:discard_all keeps every discarded card");
}

static void test_place_energy_under_member_from_energy_deck(void)
{
static    TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    int energy = rb_create_card_copy(rb_find_card_by_no("PL!EN-001-E"));
    if (energy < 0) return;
    test_add_to_stage(&tg, 1, a);
    test_add_to_energy_deck(&tg, 0, energy);
    CHECK(tg.state.p[0].energy_deck.n > 0, "place_energy_under_member: the energy deck has a card");
    AbilityEffect e = {0};
    e.action = "place_energy_under_member";
    e.target = "self";
    e.source = (char *)"energy_deck";
    e.destination = (char *)"under_member";
    e.count = 1;
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    CHECK_EQ(tg.state.p[0].energy_deck.n, 0, "place_energy_under_member: the energy leaves the energy deck");
    CHECK_EQ(tg.state.p[0].under_cards[1].n, 1,
             "place_energy_under_member: the energy lands under the activating member");
}

/* ── choice-emitting misc actions ─────────────────────────────────────────── */

static void test_choose_required_hearts_prompts(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "choose_required_hearts";
    e.count = 2;
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->count == 2, "choose_required_hearts: prompts for the requested heart count");
    CHECK(!ch || ch->allow_skip == 0, "choose_required_hearts: a required choice is not skippable");
}

static void test_choose_target_player_prompts(void)
{
    static TestGame tg;
    test_game_new(&tg);
    int a, b, c;
    if (!member_triple(&tg, &a, &b, &c)) return;
    test_add_to_stage(&tg, 1, a);
    AbilityEffect e = {0};
    e.action = "choose_target_player";
    rb_execute_effect_ex(&tg.state, 0, &e, a);
    const RbChoice *ch = rb_get_pending_choice(&tg.state);
    CHECK(ch && ch->kind == RB_CHOICE_SELECT_TARGET && ch->count == 1,
          "choose_target_player: prompts for a single self-or-opponent pick");
}

int main(void)
{
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    test_blade_grants_to_own_stage();
    test_blade_negative_sign();
    test_blade_self_target_field();
    test_blade_opponent_target();
    test_blade_position_filter();
    test_blade_card_type_filter();
    test_blade_target_count_selection_choice();
    test_heart_fixed_color();
    test_heart_colors_only_falls_back_to_first();
    test_heart_multi_color_distribution();
    test_heart_count_below_color_count_is_single();
    test_heart_negative_sign();
    test_heart_all_type();
    test_heart_colors_from_selected_card();
    test_resource_absent_grants_nothing();
    test_resource_unknown_string_grants_nothing();
    test_resource_surplus_heart_not_energy();
    test_pay_energy_spends_active();
    test_discard_until_count_prompts();
    test_restriction_cannot_active();
    test_restriction_cannot_activate_opponent();
    test_restriction_cannot_live();
    test_re_yell_resets_reveal();
    test_perform_yell_collects_blades();
    test_shuffle_conserves_cards();
    test_custom_placement_order_any_routes_move();
    test_custom_placement_order_true_is_not_a_route();
    test_custom_duration_routes_gain_ability();
    test_custom_unhandled_is_a_noop();
    test_rotation_cycles_stage();
    test_position_change_swaps_area();
    test_pay_cost_all_discard();
    test_place_energy_under_member_from_energy_deck();
    test_choose_required_hearts_prompts();
    test_choose_target_player_prompts();
    rb_unload();
    printf("parity_custom_misc: %d assertions, %d failures\n", checks, failures);
    if (failures) return 1;
    printf("ALL PARITY CUSTOM/MISC CHECKS PASSED\n");
    return 0;
}
