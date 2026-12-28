#include "rabuka_internal.h"
#include <stdio.h>
#include <string.h>

static int failures;
static int checks;

/* A `checks` counter and a NUMERIC terminal tally, because this is a FLAT
 * single-`main` suite: a crash anywhere truncates the output silently, and
 * until 2026-10-04 this file's only terminal line was the literal string
 * "ALL STATE EFFECT CHECKS PASSED", so a SIGSEGV 14 assertions in produced a
 * 0-byte stdout that every count in the corpus read as "no failures". The
 * tally makes truncation detectable: absent tally == the run did not finish. */
#define CHECK(condition, message) do { \
    checks++; \
    if (!(condition)) { \
        fprintf(stderr, "FAIL: %s\n", message); \
        failures++; \
    } else { \
        printf("ok: %s\n", message); \
    } \
} while (0)

static int find_cards(int type, int wanted, int *out) {
    int n = 0;
    for (uint32_t i = 0; i < rb_num_cards() && n < wanted; i++) {
        if (type == 0 && rb_card_is_member((int)i)) out[n++] = (int)i;
        if (type == 1 && rb_card_is_energy((int)i)) out[n++] = (int)i;
    }
    return n;
}

static int has_text(const GameState *g, const char *text) {
    for (int i = 0; i < g->n_prohibition_effects; i++)
        if (!strcmp(g->prohibition_effects[i], text)) return 1;
    return 0;
}

/* `rb_mods_get_orientation` returns NULL for "no orientation modifier"
 * (modifiers.c:121-126) — the ledger is a set of OVERRIDES, so a card nobody
 * stamped reads back as NULL, which is exactly what Rust's
 * `mods.get_orientation_modifier` gives for a card outside `wait_cards`
 * (energy.rs:249-254). Handing that NULL to strcmp is what killed this suite
 * (SIGSEGV, rc 2816), so every orientation comparison in this file goes
 * through this predicate instead. `want == NULL` asserts "not stamped". */
static int orientation_is(const GameState *g, int card_id, const char *want) {
    const char *got = rb_mods_get_orientation((RbMods *)&g->mods, card_id);
    if (!want) return got == NULL;
    return got && !strcmp(got, want);
}

int main(void) {
    if (rb_load("src") != 0) return 1;
static    GameState g;
    uint32_t d0[] = {0, 1, 2, 3};
    uint32_t d1[] = {4, 5, 6, 7};
    rb_seed(7);
    rb_game_init(&g, d0, 4, d1, 4);
    int members[3];
    int energy[3];
    int nm = find_cards(0, 3, members);
    int ne = find_cards(1, 3, energy);
    CHECK(nm == 3, "member fixtures resolve");
    CHECK(ne == 3, "energy fixtures resolve");
    if (nm != 3 || ne != 3) return 1;
    RbPlayer *p = &g.p[0];
    for (int i = 0; i < 3; i++) p->stage[i] = members[i];
    g.activating_card = members[0];

    p->energy.n = 0;
    for (int i = 0; i < 3; i++) p->energy.cards[p->energy.n++] = energy[i];
    p->energy_active = 1;
    AbilityEffect e;
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "energy_state_change");
    e.target = (char *)"self";
    e.count = 1;
    snprintf(e.card_type_field, sizeof(e.card_type_field), "energy_card");
    rb_effect_append_extra_borrowed(&e, (char *)"state_change", (char *)"wait");
    rb_effect_energy_state_change(&g, 0, &e);
    CHECK(p->energy_active == 0, "energy wait changes only one active card");
    CHECK(orientation_is(&g, energy[0], "wait"),
          "energy wait records card orientation");
    CHECK(rb_state_change_get_from(&g, energy[0]) == 0 && rb_state_change_get_to(&g, energy[0]) == 1,
          "energy wait records an active-to-wait transition");
    CHECK(g.n_recently_state_changed == 1, "energy wait feeds state-change tracking");
    rb_effect_append_extra_borrowed(&e, "state_change", "active");
    rb_effect_energy_state_change(&g, 0, &e);
    CHECK(p->energy_active == 1, "energy activation changes only one waited card");
    CHECK(orientation_is(&g, energy[1], "active"),
          "energy activation records card orientation");
    CHECK(rb_state_change_get_from(&g, energy[1]) == 1 && rb_state_change_get_to(&g, energy[1]) == 0,
          "energy activation records a wait-to-active transition");

    p->energy.n = 0;
    p->energy.cards[p->energy.n++] = energy[0];
    p->energy.cards[p->energy.n++] = energy[1];
    p->energy_active = 2;
    memset(g.mods.orientation, 0, sizeof(g.mods.orientation));
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "energy_state_change");
    e.target = (char *)"self";
    e.count = 1;
    snprintf(e.card_type_field, sizeof(e.card_type_field), "energy_card");
    rb_effect_append_extra_borrowed(&e, (char *)"state_change", (char *)"wait");
    rb_effect_energy_state_change(&g, 0, &e);
    CHECK(g.queue.has_pending && !strcmp(g.queue.pending.target, "energy_state_change"),
          "ambiguous energy deactivation prompts instead of auto-picking");
    CHECK(g.queue.pending.n_filtered_indices == 2,
          "energy state prompt exposes only state-matching cards");
    g.n_selected_cards = 0;
    rb_resume_with_choice(&g, 0);
    CHECK(p->energy_active == 1 && orientation_is(&g, energy[0], "wait"),
          "energy state prompt applies the selected card only");

    p->energy.n = 0;
    for (int i = 0; i < 3; i++) p->energy.cards[p->energy.n++] = energy[i];
    p->energy_active = 3;
    memset(g.mods.orientation, 0, sizeof(g.mods.orientation));
    g.n_selected_cards = 0;
    e.count = 2;
    rb_effect_energy_state_change(&g, 0, &e);
    CHECK(g.queue.pending.count == 2,
          "multi-card energy state change retains its requested count");
    rb_resume_with_choice(&g, 0);
    CHECK(g.queue.has_pending && g.queue.pending.count == 1,
          "energy state fixed-count selection reprompts for the remainder");
    rb_effect_free(g.queue.deferred);
    g.queue.deferred = NULL;
    g.queue.has_pending = 0;
    g.n_selected_cards = 0;
    g.selected_cards[g.n_selected_cards++] = energy[0];
    g.selected_cards[g.n_selected_cards++] = energy[1];
    g.state_change_triggering = 1;
    rb_effect_energy_state_change(&g, 0, &e);
    g.state_change_triggering = 0;
    /* Rust stamps the orientation of the CHANGED cards ONLY.
     *
     * engine/src/ability/effects/energy.rs:249-254, `execute_energy_state_change`:
     *
     *     for card_id in &wait_cards {
     *         if skip.contains(card_id) { continue; }
     *         gs.mods.add_orientation_modifier(*card_id, "wait");
     *     }
     *
     * `wait_cards` is the state_indices.take(effective_count) selection
     * (energy.rs:191-209) — the cards this call moves. The card that stays
     * active is never in it, so it carries NO orientation modifier at all.
     * `rb_mods_get_orientation` (modifiers.c:121-126) returns NULL for "no
     * modifier", and the engine's own callers all NULL-check it
     * (modifiers.c:1286 `if (orient && !strcmp(orient, "wait"))`).
     *
     * The old assertion did `strcmp(rb_mods_get_orientation(&g.mods,
     * energy[2]), "active")` on that NULL: energy[2] is the card this call
     * does NOT change, so its orientation is 0 (the memset at line 102
     * cleared the ledger), the accessor returns NULL, and strcmp faulted ->
     * SIGSEGV (rc 2816) 14 assertions into the run, long before the final
     * `printf("ALL STATE EFFECT CHECKS PASSED")`. Measured 2026-10-04: the
     * three accessors return 0x... , 0x... , 0x0.
     *
     * So the C was RIGHT and the test was wrong, and the corrected assertion
     * is STRICTER than the one it replaces: it pins the two changed cards to
     * "wait" AND pins the untouched card to "no orientation modifier", which
     * is what Rust actually does, instead of asserting an "active" stamp the
     * twin never writes. */
    const char *o0 = rb_mods_get_orientation(&g.mods, energy[0]);
    const char *o1 = rb_mods_get_orientation(&g.mods, energy[1]);
    const char *o2 = rb_mods_get_orientation(&g.mods, energy[2]);
    CHECK(p->energy_active == 1, "multi-card energy state change leaves exactly one active card");
    CHECK(o0 && !strcmp(o0, "wait"),
          "multi-card energy state change stamps the first chosen card wait");
    CHECK(o1 && !strcmp(o1, "wait"),
          "multi-card energy state change stamps the second chosen card wait");
    CHECK(o2 == NULL,
          "the energy card this call did not change carries NO orientation modifier "
          "(energy.rs:249-254 stamps only wait_cards)");

    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "set_blade_type");
    e.target = (char *)"self";
    e.card_type_field[0] = '\0';
    rb_effect_append_extra_borrowed(&e, (char *)"blade_type", (char *)"red");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"live_end");
    rb_effect_set_blade_type(&g, 0, &e, members[0]);
    CHECK(rb_mods_get_blade_type(&g.mods, members[0]) == 1,
          "blade type recolors matching members");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(rb_mods_get_blade_type(&g.mods, members[0]) == 1,
          "live-scoped blade type survives turn-end expiry");
    rb_check_expired_effects(&g, RB_TEMP_LIVE_END);
    CHECK(rb_mods_get_blade_type(&g.mods, members[0]) == -1,
          "live-scoped blade type expires at live end");

    rb_modmap_ref(&g.mods.blade, members[0])->set = 3;
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "set_blade_count");
    e.target = (char *)"self";
    e.count = 1;
    rb_effect_append_extra_borrowed(&e, (char *)"value", (char *)"5");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"this_turn");
    rb_effect_set_blade_count(&g, 0, &e, members[0]);
    CHECK(rb_modmap_val(&g.mods.blade, members[0]).set == 5, "set blade count applies its exact value");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(rb_modmap_val(&g.mods.blade, members[0]).set == 3,
          "turn-scoped blade count restores the prior set value");

    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "set_heart_type");
    e.target = (char *)"self";
    e.self_target_field[0] = '\0';
    snprintf(e.self_target_field, sizeof(e.self_target_field), "true");
    rb_effect_append_extra_borrowed(&e, (char *)"heart_type", (char *)"red");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"this_turn");
    rb_effect_set_heart_type(&g, 0, &e, members[0]);
    CHECK(rb_mods_get_heart_color_multiplier(&g.mods, members[0]) == RB_HEART_RED,
          "set heart type transforms the selected member");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(rb_mods_get_heart_color_multiplier(&g.mods, members[0]) == -1,
          "turn-scoped heart type expires cleanly");

    p->under_cards[0].n = 1;
    p->under_cards[0].cards[0] = members[1];
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "set_heart_type");
    e.target = (char *)"self";
    rb_effect_append_extra_borrowed(&e, (char *)"ref_value", (char *)"placed_under");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"this_turn");
    rb_effect_set_heart_type(&g, 0, &e, members[0]);
    CHECK(rb_mods_get_heart_copy(&g.mods, members[0]) == members[1],
          "heart type copies the most recently placed under-card");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(rb_mods_get_heart_copy(&g.mods, members[0]) == -1,
          "temporary heart copy expires cleanly");

    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "activation_cost");
    e.target = (char *)"self";
    rb_effect_append_extra_borrowed(&e, (char *)"operation", (char *)"increase");
    rb_effect_append_extra_borrowed(&e, (char *)"value", (char *)"2");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"this_turn");
    rb_effect_activation_cost(&g, 0, &e, members[0]);
    CHECK(has_text(&g, "activation_cost_increase_2"),
          "activation cost records a prohibition effect");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(!has_text(&g, "activation_cost_increase_2"),
          "activation cost prohibition expires with its duration");

    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "set_card_identity");
    e.target = (char *)"self";
    rb_effect_append_extra_borrowed(&e, (char *)"all_regions", (char *)"true");
    rb_effect_append_extra_borrowed(&e, (char *)"identities", (char *)"ZZZ Identity");
    rb_effect_set_card_identity_all_regions(&g, 0, &e, members[0]);
    CHECK(g.n_prohibition_effects > 0 &&
          strstr(g.prohibition_effects[g.n_prohibition_effects - 1], "card_identity:") != NULL,
          "all-regions identity records a card-scoped prohibition");
    CHECK(!rb_card_matches_identity_str(members[0], "ZZZ Identity"),
          "identity bookkeeping does not fabricate a permanent identity override");

    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "modify_cost");
    e.target = (char *)"self";
    snprintf(e.card_type_field, sizeof(e.card_type_field), "member_card");
    rb_effect_append_extra_borrowed(&e, (char *)"operation", (char *)"set");
    rb_effect_append_extra_borrowed(&e, (char *)"value", (char *)"6");
    rb_effect_append_extra_borrowed(&e, (char *)"duration", (char *)"this_turn");
    rb_effect_modify_cost(&g, 0, &e, members[0]);
    CHECK(rb_modmap_val(&g.mods.cost, members[0]).set == 6, "modify cost applies set operation");
    rb_check_expired_effects(&g, RB_TEMP_TURN_END);
    CHECK(rb_modmap_val(&g.mods.cost, members[0]).set == 0,
          "temporary cost set restores the prior set value");

    for (int i = 0; i < 3; i++) rb_mods_set_orientation(&g.mods, members[i], "active");
    Card selected_card;
    rb_decode_card_by_index((uint32_t)members[0], &selected_card);
    char exact_name[128];
    snprintf(exact_name, sizeof(exact_name), "%s", selected_card.name ? selected_card.name : "");
    rb_free_card(&selected_card);
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "change_state");
    e.target = (char *)"self";
    e.count = 1;
    snprintf(e.card_type_field, sizeof(e.card_type_field), "member_card");
    rb_effect_append_extra_borrowed(&e, (char *)"state_change", (char *)"wait");
    rb_effect_append_extra_borrowed(&e, (char *)"card_names", exact_name);
    g.n_selected_cards = 0;
    rb_effect_change_state(&g, 0, &e, members[0]);
    CHECK(orientation_is(&g, members[0], "wait") &&
          orientation_is(&g, members[1], "active") &&
          orientation_is(&g, members[2], "active"),
          "member state change honors card-name target filtering");

    for (int i = 0; i < 3; i++) rb_mods_set_orientation(&g.mods, members[i], "active");
    char cost_values[] = "255";
    memset(&e, 0, sizeof(e));
    rb_effect_set_action_str(&e, "change_state");
    e.target = (char *)"self";
    e.count = 0;
    snprintf(e.card_type_field, sizeof(e.card_type_field), "member_card");
    rb_effect_append_extra_borrowed(&e, (char *)"state_change", (char *)"wait");
    rb_effect_append_extra_borrowed(&e, (char *)"cost_values", cost_values);
    g.n_selected_cards = 0;
    rb_effect_change_state(&g, 0, &e, members[0]);
    CHECK(orientation_is(&g, members[0], "active") &&
          orientation_is(&g, members[1], "active") &&
          orientation_is(&g, members[2], "active"),
          "cost-value filter excludes nonmatching members");

    /* Dynamic restriction storage: grows past the old fixed table counts and
       keeps strings longer than the old fixed entry width whole. */
    {
        char long_entry[1200];
        for (int i = 0; i < 1100; i++)
            long_entry[i] = (char)('a' + (i % 26));
        long_entry[1100] = '\0';
        int before = g.n_prohibition;
        int ok = 1;
        for (int i = 0; i < 300; i++) {
            char e[64];
            snprintf(e, sizeof e, "dynamic_probe_%03d", i);
            if (!rb_prohibition_add(&g, e)) ok = 0;
        }
        CHECK(ok && g.n_prohibition == before + 300,
              "restriction storage grows past every fixed table cap without dropping entries");
        CHECK(rb_prohibition_add(&g, "dynamic_probe_000") == 0 &&
              g.n_prohibition == before + 300,
              "dynamic restriction storage still deduplicates exact repeats");
        int before_eff = g.n_prohibition_effects;
        CHECK(rb_prohibition_effect_add(&g, long_entry) == 1 &&
              g.n_prohibition_effects == before_eff + 1 &&
              g.prohibition_effects[g.n_prohibition_effects - 1] &&
              strcmp(g.prohibition_effects[g.n_prohibition_effects - 1], long_entry) == 0,
              "restriction storage keeps entries longer than RB_PROHIBITION_WIDTH whole");
        rb_prohibition_remove_text(&g, "dynamic_probe_000");
        CHECK(g.n_prohibition == before + 299 &&
              g.prohibition[before] &&
              strcmp(g.prohibition[before], "dynamic_probe_001") == 0,
              "removal compacts the restriction list");
        rb_prohibition_remove_text(&g, long_entry);
        CHECK(g.n_prohibition_effects == before_eff,
              "removal drops the matching restriction-effect entry");
    }

    rb_game_destroy(&g);
    rb_unload();
    printf("%d checks, %d failures\n", checks, failures);
    if (failures) return 1;
    printf("ALL STATE EFFECT CHECKS PASSED\n");
    return 0;
}
