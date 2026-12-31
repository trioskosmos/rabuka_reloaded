#include "rabuka_internal.h"
#include "test_game.h"
#include <stdio.h>
#include <string.h>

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

#define CHECK(condition, message) do { \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        FLAT_VERDICT(); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

#define CHECK_EQ(actual, expected, message) do { \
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

static const char *effect_extra(const AbilityEffect *effect, const char *key)
{
    if (!effect) return NULL;
    for (int i = 0; i < rb_effect_extra_count(effect); i++)
        if (rb_effect_extra_key_at(effect, i) && !strcmp(rb_effect_extra_key_at(effect, i), key))
            return rb_effect_extra_value_at(effect, i);
    return NULL;
}

static void clear_player_cards(TestGame *tg, int pl)
{
    RbPlayer *player = &tg->state.p[pl];
    player->deck.n = 0;
    player->hand.n = 0;
    player->discard.n = 0;
    player->live.n = 0;
    player->success.n = 0;
}

static void test_decoded_compound_ownership(void)
{
    int card = rb_find_card_by_no("PL!HS-PR-002-PR");
    CHECK(card >= 0, "decoded look-and-select fixture resolves");
    if (card < 0) return;
    Ability ability;
    memset(&ability, 0, sizeof(ability));
    int decoded = rb_decode_card_ability((uint32_t)card, 0, &ability);
    CHECK(decoded, "look-and-select ability decodes");
    if (!decoded) return;
    AbilityEffect *effect = ability.effect;
    CHECK(effect && rb_effect_action_str(effect) && !strcmp(rb_effect_action_str(effect), "look_and_select"),
          "decoded root is look_and_select");
    CHECK(effect && effect->look_action && rb_effect_action_str(effect->look_action) &&
              !strcmp(rb_effect_action_str(effect->look_action), "look_at"),
          "look_action is retained as an owned compound field");
    CHECK(effect && effect->select_action && rb_effect_action_str(effect->select_action) &&
              !strcmp(rb_effect_action_str(effect->select_action), "select_cards"),
          "select_action is retained as an owned compound field");
    CHECK(effect && effect->look_action && effect->look_action->count == 3,
          "decoded look_action preserves count");
    CHECK(effect && effect->select_action && effect->select_action->count == 1 &&
              rb_effect_dest_str(effect->select_action) &&
              !strcmp(rb_effect_dest_str(effect->select_action), "hand"),
          "decoded select_action preserves destination and count");
    CHECK(effect && effect->n_child == 0,
          "structural branches are not flattened into generic children");
    AbilityEffect *clone = effect ? rb_effect_deep_clone(effect) : NULL;
    CHECK(clone && clone->look_action && clone->select_action,
          "deep clone retains both structural branches");
    CHECK(clone && clone->look_action && clone->look_action != effect->look_action &&
              clone->select_action && clone->select_action != effect->select_action,
          "deep clone owns independent structural branches");
    rb_effect_free(clone);
    rb_free_ability(&ability);
}

static void test_dynamic_look_count_decodes(void)
{
    int card = rb_find_card_by_no("PL!-bp5-001-P");
    int live = rb_find_card_by_no("PL!HS-bp1-019-L");
    CHECK(card >= 0 && live >= 0, "dynamic look-count fixtures resolve");
    if (card < 0 || live < 0) return;
    Ability ability;
    memset(&ability, 0, sizeof(ability));
    int decoded = rb_decode_card_ability((uint32_t)card, 0, &ability);
    CHECK(decoded && ability.effect && ability.effect->look_action,
          "dynamic look ability decodes");
    if (!decoded || !ability.effect || !ability.effect->look_action) {
        rb_free_ability(&ability);
        return;
    }
    AbilityEffect *look = ability.effect->look_action;
    const char *reference = effect_extra(look, "reference");
    CHECK(reference && !strcmp(reference, "total_live_score"),
          "dynamic_count reference is decoded into look_action");
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    test_add_to_live(&tg, live);
    Card live_card;
    memset(&live_card, 0, sizeof(live_card));
    CHECK(rb_decode_card_by_index((uint32_t)live, &live_card),
          "dynamic count live card decodes");
    int expected = (int)live_card.score + 2;
    rb_free_card(&live_card);
    CHECK_EQ(rb_effect_count(&tg.state, 0, live, look, 0), expected,
             "dynamic total_live_score overrides the placeholder count");
    rb_free_ability(&ability);
}

static void test_multi_select_and_followup(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    int cards[4];
    for (int i = 0; i < 4; i++) {
        cards[i] = test_new_id(&tg, "PL!-sd1-010-SD");
        if (cards[i] < 0) return;
        test_add_to_deck(&tg, cards[i]);
    }
    AbilityEffect look = {0};
    rb_effect_set_action_str(&look, "look_at");
    rb_effect_set_source_str(&look, "deck_top");
    look.count = 3;
    look.target = "self";
    AbilityEffect select = {0};
    rb_effect_set_action_str(&select, "select_cards");
    rb_effect_set_dest_str(&select, "hand");
    select.count = 2;
    rb_effect_append_extra_borrowed(&select, "discard_remaining", "true");
    AbilityEffect followup = {0};
    /* draw_card, not modify_score: RbPlayer.score has NO engine writer, so a
       score assertion can never observe a followup. A draw takes the deck tail
       and is visible in the zones. */
    rb_effect_set_action_str(&followup, "draw_card");
    followup.count = 1;
    rb_effect_set_source_str(&followup, "deck");
    rb_effect_set_dest_str(&followup, "hand");
    AbilityEffect parent = {0};
    rb_effect_set_action_str(&parent, "look_and_select");
    parent.look_action = &look;
    parent.select_action = &select;
    parent.followup_action = &followup;
    rb_execute_effect_ex(&tg.state, 0, &parent, -1);
    CHECK(rb_has_pending_choice(&tg.state), "structural look-and-select emits one choice");
    const RbChoice *choice = rb_get_pending_choice(&tg.state);
    CHECK(choice && choice->kind == RB_CHOICE_SELECT_CARD && choice->count == 2,
          "select_action controls the offered count");
    CHECK_EQ(tg.state.p[0].deck.n, 1, "look_action drains exactly its count from deck top");
    int pool[8];
    CHECK_EQ(rb_looked_at_pool(&tg.state, 0, pool, 8), 3, "looked-at pool retains looked count");
    CHECK(pool[0] == cards[0] && pool[1] == cards[1] && pool[2] == cards[2],
          "looked-at pool preserves deck-top order");
    CHECK(tg.state.p[0].deck.n == 1 && tg.state.p[0].deck.cards[0] == cards[3],
          "unrevealed deck tail remains untouched (before the followup)");
    int indices[2] = {0, 2};
    rb_resume_with_choice_indices(&tg.state, indices, 2);
    CHECK(tg.state.p[0].hand.n == 3 && tg.state.p[0].hand.cards[0] == cards[0] &&
              tg.state.p[0].hand.cards[1] == cards[2],
          "multi-selection moves selected cards in choice order");
    CHECK(tg.state.p[0].discard.n == 1 && tg.state.p[0].discard.cards[0] == cards[1],
          "discard_remaining sends only unselected cards to waitroom");
    CHECK(tg.state.n_selected_cards == 2 && tg.state.selected_cards[0] == cards[0] &&
              tg.state.selected_cards[1] == cards[2],
          "multi-selection records every chosen card");
    CHECK(tg.state.p[0].hand.n == 3 && tg.state.p[0].hand.cards[2] == cards[3],
          "look-and-select followup runs after finalization (drew the deck tail)");
    CHECK_EQ(tg.state.p[0].hand.n + tg.state.p[0].deck.n + tg.state.p[0].discard.n, 4,
             "multi-selection conserves every physical card");
}

static void test_type_filtered_selection(void)
{
    int member_template = rb_find_card_by_no("PL!-sd1-010-SD");
    int live_template = rb_find_card_by_no("PL!N-bp1-027-L");
    CHECK(member_template >= 0 && live_template >= 0, "type filter fixtures resolve");
    if (member_template < 0 || live_template < 0) return;
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    AbilityEffect look = {0};
    rb_effect_set_action_str(&look, "look_at");
    rb_effect_set_source_str(&look, "deck");
    look.count = 4;
    AbilityEffect select = {0};
    rb_effect_set_action_str(&select, "select_cards");
    rb_effect_set_dest_str(&select, "hand");
    select.count = 1;
    strcpy(select.card_type_field, "member_card");
    AbilityEffect parent = {0};
    rb_effect_set_action_str(&parent, "look_and_select");
    parent.look_action = &look;
    parent.select_action = &select;
    int member_a = rb_create_card_copy(member_template);
    int member_b = rb_create_card_copy(member_template);
    int live_a = rb_create_card_copy(live_template);
    int live_b = rb_create_card_copy(live_template);
    if (member_a < 0 || member_b < 0 || live_a < 0 || live_b < 0) return;
    test_add_to_deck(&tg, live_a);
    test_add_to_deck(&tg, member_a);
    test_add_to_deck(&tg, live_b);
    test_add_to_deck(&tg, member_b);
    rb_execute_effect_ex(&tg.state, 0, &parent, -1);
    const RbChoice *choice = rb_get_pending_choice(&tg.state);
    CHECK(choice && choice->filtered_indices.n == 2,
          "type filter exposes only matching looked-at indices");
    CHECK(choice && choice->filtered_indices.v[0] == 1 && choice->filtered_indices.v[1] == 3,
          "filtered indices retain original looked-at positions");
    rb_resume_with_choice(&tg.state, 0);
    CHECK(tg.state.p[0].hand.n == 1 && tg.state.p[0].hand.cards[0] == member_a,
          "filtered choice index maps to the matching pool card");
    CHECK(tg.state.p[0].discard.n == 3,
          "filtered look-and-select discards the complete remainder");
}

static void test_no_match_runs_followup(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    int first = test_new_id(&tg, "PL!-sd1-010-SD");
    int second = test_new_id(&tg, "PL!-sd1-002-SD");
    int third = test_new_id(&tg, "PL!-sd1-003-SD");
    if (first < 0 || second < 0 || third < 0) return;
    test_add_to_deck(&tg, first);
    test_add_to_deck(&tg, second);
    test_add_to_deck(&tg, third);   /* untouched by the look; drawn by the followup */
    AbilityEffect look = {0};
    rb_effect_set_action_str(&look, "look_at");
    rb_effect_set_source_str(&look, "deck");
    look.count = 2;
    AbilityEffect select = {0};
    rb_effect_set_action_str(&select, "select_cards");
    rb_effect_set_dest_str(&select, "hand");
    select.count = 1;
    strcpy(select.card_type_field, "live_card");
    AbilityEffect followup = {0};
    /* draw_card, not modify_score: RbPlayer.score has NO engine writer, so a
       score assertion can never observe a followup. */
    rb_effect_set_action_str(&followup, "draw_card");
    followup.count = 1;
    rb_effect_set_source_str(&followup, "deck");
    rb_effect_set_dest_str(&followup, "hand");
    AbilityEffect parent = {0};
    rb_effect_set_action_str(&parent, "look_and_select");
    parent.look_action = &look;
    parent.select_action = &select;
    parent.followup_action = &followup;
    rb_execute_effect_ex(&tg.state, 0, &parent, -1);
    CHECK(!rb_has_pending_choice(&tg.state), "no matching looked-at card emits no impossible choice");
    CHECK(tg.state.p[0].hand.n == 1 && tg.state.p[0].deck.n == 0 &&
              tg.state.p[0].discard.n == 2,
          "no-match path discards the looked-at pool");
    CHECK_EQ(tg.state.p[0].hand.cards[0], third,
             "no-match path executes the followup action (drew the untouched deck card)");
}

static void test_refresh_and_optional_skip(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    int cards[3];
    cards[0] = test_new_id(&tg, "PL!-sd1-010-SD");
    cards[1] = test_new_id(&tg, "PL!-sd1-002-SD");
    cards[2] = test_new_id(&tg, "PL!-sd1-003-SD");
    if (cards[0] < 0 || cards[1] < 0 || cards[2] < 0) return;
    test_add_to_deck(&tg, cards[0]);
    test_add_to_discard(&tg, cards[1]);
    test_add_to_discard(&tg, cards[2]);
    AbilityEffect look = {0};
    rb_effect_set_action_str(&look, "look_at");
    rb_effect_set_source_str(&look, "deck_top");
    look.count = 3;
    AbilityEffect select = {0};
    rb_effect_set_action_str(&select, "select_cards");
    rb_effect_set_dest_str(&select, "hand");
    select.count = 1;
    select.is_optional = 1;
    AbilityEffect parent = {0};
    rb_effect_set_action_str(&parent, "look_and_select");
    parent.look_action = &look;
    parent.select_action = &select;
    rb_execute_effect_ex(&tg.state, 0, &parent, -1);
    CHECK(rb_has_pending_choice(&tg.state), "short look refresh still offers selection");
    CHECK(tg.state.p[0].deck.n == 0 && tg.state.p[0].discard.n == 0,
          "short look refreshes waitroom before completing the count");
    rb_resume_with_choice(&tg.state, -1);
    CHECK(tg.state.p[0].deck.n == 3 && tg.state.p[0].discard.n == 0 &&
              tg.state.p[0].hand.n == 0,
          "optional skip without remainder directive restores looked-at origin");
}

static void test_opponent_pool_ownership(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    clear_player_cards(&tg, 1);
    int card = test_new_id(&tg, "PL!-sd1-010-SD");
    if (card < 0) return;
    test_add_to_deck_pl(&tg, 1, card);
    AbilityEffect look = {0};
    rb_effect_set_action_str(&look, "look_at");
    rb_effect_set_source_str(&look, "deck");
    look.count = 1;
    look.target = "opponent";
    AbilityEffect select = {0};
    rb_effect_set_action_str(&select, "select_cards");
    rb_effect_set_dest_str(&select, "hand");
    select.count = 1;
    AbilityEffect parent = {0};
    rb_effect_set_action_str(&parent, "look_and_select");
    parent.look_action = &look;
    parent.select_action = &select;
    rb_execute_effect_ex(&tg.state, 0, &parent, -1);
    CHECK(tg.state.queue.pending.look_owner == 1,
          "opponent look records the pool owner across the choice pause");
    rb_resume_with_choice(&tg.state, 0);
    CHECK(tg.state.p[1].hand.n == 1 && tg.state.p[1].hand.cards[0] == card &&
              tg.state.p[0].hand.n == 0,
          "opponent looked-at selection resolves into the opponent hand");
}

static void test_deck_bottom_order(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    int cards[3];
    cards[0] = test_new_id(&tg, "PL!-sd1-010-SD");
    cards[1] = test_new_id(&tg, "PL!-sd1-002-SD");
    cards[2] = test_new_id(&tg, "PL!-sd1-003-SD");
    if (cards[0] < 0 || cards[1] < 0 || cards[2] < 0) return;
    test_add_to_deck(&tg, cards[0]);
    test_add_to_deck(&tg, cards[1]);
    test_add_to_deck(&tg, cards[2]);
    AbilityEffect effect = {0};
    rb_effect_set_action_str(&effect, "look_at");
    rb_effect_set_source_str(&effect, "deck_bottom");
    effect.count = 2;
    rb_execute_effect_ex(&tg.state, 0, &effect, -1);
    int pool[8];
    int n = rb_looked_at_pool(&tg.state, 0, pool, 8);
    CHECK_EQ(n, 2, "deck-bottom look takes two cards");
    CHECK(n == 2 && pool[0] == cards[1] && pool[1] == cards[2],
          "deck-bottom look preserves bottom-up order");
    CHECK(tg.state.p[0].deck.n == 1 && tg.state.p[0].deck.cards[0] == cards[0],
          "deck-bottom look leaves the deck top in place");
    rb_resume_with_choice(&tg.state, -1);
}

static void test_reveal_order_and_until_refresh(void)
{
static    TestGame tg;
    test_game_new(&tg);
    clear_player_cards(&tg, 0);
    int first = test_new_id(&tg, "PL!-sd1-010-SD");
    int second = test_new_id(&tg, "PL!-sd1-002-SD");
    int third = test_new_id(&tg, "PL!-sd1-003-SD");
    int live = test_new_id(&tg, "PL!N-bp1-027-L");
    if (first < 0 || second < 0 || third < 0 || live < 0) return;
    test_add_to_deck(&tg, first);
    test_add_to_deck(&tg, second);
    test_add_to_deck(&tg, third);
    AbilityEffect reveal = {0};
    rb_effect_set_action_str(&reveal, "reveal_per_group");
    rb_effect_set_source_str(&reveal, "deck");
    reveal.count = 2;
    rb_execute_effect_ex(&tg.state, 0, &reveal, -1);
    CHECK(tg.state.n_revealed == 2 && tg.state.revealed_cards[0] == first &&
              tg.state.revealed_cards[1] == second,
          "reveal_per_group peeks from deck index zero");
    CHECK(tg.state.p[0].deck.n == 3,
          "reveal_per_group does not drain the deck");
    rb_clear_revealed_cards(&tg.state);
    rb_effect_set_action_str(&reveal, "reveal");
    rb_execute_effect_ex(&tg.state, 0, &reveal, -1);
    CHECK(tg.state.n_revealed == 2 && tg.state.revealed_cards[0] == first &&
              tg.state.revealed_cards[1] == second,
          "reveal peeks from deck index zero");
    tg.state.p[0].deck.n = 0;
    test_add_to_deck(&tg, first);
    test_add_to_discard(&tg, live);
    rb_clear_revealed_cards(&tg.state);
    rb_effect_set_action_str(&reveal, "reveal_until_live_card");
    rb_execute_effect_ex(&tg.state, 0, &reveal, -1);
    int pool[8];
    int n = rb_looked_at_pool(&tg.state, 0, pool, 8);
    CHECK(n == 2 && pool[0] == first && pool[1] == live,
          "reveal_until refreshes and retains every revealed card");
    CHECK(tg.state.p[0].deck.n == 0 && tg.state.p[0].discard.n == 0,
          "reveal_until refresh consumes the previous waitroom");
    CHECK(tg.state.n_revealed == 2,
          "reveal_until records each revealed card");
    CHECK(!rb_has_pending_choice(&tg.state),
          "reveal_until only populates looked-at for its structural parent");
}

static void test_reveal_provenance_prune(void)
{
    static TestGame tg;
    test_game_new(&tg);
    rb_revealed_push_source(&tg.state, 101, RB_REVEAL_ABILITY, 0, 10);
    rb_revealed_push_source(&tg.state, 102, RB_REVEAL_ABILITY, 0, 10);
    rb_revealed_push_source(&tg.state, 103, RB_REVEAL_ABILITY, 1, 20);
    rb_revealed_push_source(&tg.state, 104, RB_REVEAL_YELL, 1, 30);
    rb_revealed_push_source(&tg.state, 105, RB_REVEAL_COST, 0, 40);
    rb_revealed_prune_stale_ability(&tg.state, 10);
    CHECK_EQ(tg.state.n_revealed, 4,
             "deck reveal prune drops only another ability's stale reveals");
    CHECK(tg.state.revealed_cards[0] == 101 && tg.state.revealed_cards[1] == 102 &&
              tg.state.revealed_cards[2] == 104 && tg.state.revealed_cards[3] == 105,
          "prune preserves same-source ability, yell, and cost entries in order");
    CHECK(rb_revealed_source_at(&tg.state, 0) == 10 &&
              rb_revealed_source_at(&tg.state, 1) == 10 &&
              rb_revealed_source_at(&tg.state, 2) == 30 &&
              rb_revealed_source_at(&tg.state, 3) == 40,
          "source metadata stays index-aligned after prune");
    CHECK_EQ(rb_revealed_remove_at(&tg.state, 1), 102,
             "remove_at returns the removed revealed card");
    CHECK_EQ(tg.state.n_revealed_meta, 3,
             "metadata count follows revealed-card removal");
    CHECK(rb_revealed_source_at(&tg.state, 1) == 30 &&
              rb_revealed_source_at(&tg.state, 2) == 40,
          "remove_at shifts source metadata with the card");
    rb_clear_revealed_cards(&tg.state);
    CHECK_EQ(tg.state.n_revealed_meta, 0,
             "clear resets reveal metadata presence");
    CHECK_EQ(rb_revealed_source_at(&tg.state, 0), -1,
             "clear resets the absent-source sentinel");
}

int main(void)
{
    if (rb_load("src") != 0) {
        fprintf(stderr, "FAIL: database load\n");
        return 1;
    }
    test_decoded_compound_ownership();
    test_dynamic_look_count_decodes();
    test_multi_select_and_followup();
    test_type_filtered_selection();
    test_no_match_runs_followup();
    test_refresh_and_optional_skip();
    test_opponent_pool_ownership();
    test_deck_bottom_order();
    test_reveal_order_and_until_refresh();
    test_reveal_provenance_prune();
    rb_unload();
    if (failures) return 1;
    printf("ALL LOOK SELECT CHECKS PASSED\n");
    return 0;
}
