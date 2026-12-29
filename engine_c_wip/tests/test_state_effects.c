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

struct modmap_probe_ctx {
    int count;
    long sum_keys;
    long sum_set;
    long sum_add;
};
static void modmap_probe_cb(int key, const RbModifierEntry *e, void *vctx) {
    struct modmap_probe_ctx *c = (struct modmap_probe_ctx *)vctx;
    c->count++;
    c->sum_keys += key;
    c->sum_set += e->set;
    c->sum_add += e->add;
}

struct si16_probe_ctx { int count; long sum; };
static void si16_probe_cb(int key, int16_t val, void *vctx) {
    struct si16_probe_ctx *c = (struct si16_probe_ctx *)vctx;
    (void)key;
    c->count++;
    c->sum += val;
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
    CHECK(g.queue.has_pending && g.queue.pending.target &&
              !strcmp(g.queue.pending.target, "energy_state_change"),
          "ambiguous energy deactivation prompts instead of auto-picking");
    CHECK(g.queue.pending.filtered_indices.n == 2,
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
    /* deferred_eff is a non-owning view of an arena-owned clone; only clear
       the resolver slot (the arena frees it at match destruction). */
    rb_resolver_set_deferred_eff(&g, NULL);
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

    /* Dynamic modifier maps: grow far past the retired 32-slot fixed caps,
       preserve key encoding, copy deeply, clear in place and free cleanly. */
    {
        RbModMap m = {0}, mc = {0};
        {
            RbModMap empty = {0}, empty_copy = {0};
            struct modmap_probe_ctx ep = {0};
            rb_modmap_foreach(&empty, modmap_probe_cb, &ep);
            rb_modmap_copy(&empty_copy, &empty);
            rb_modmap_foreach(&empty, NULL, NULL);
            rb_modmap_free(&empty);
            CHECK(ep.count == 0 && empty_copy.s == NULL &&
                  empty_copy.n == 0 && empty_copy.cap == 0 &&
                  empty.s == NULL,
                  "RbModMap empty table iterates/clears/frees as a no-op");
        }
        int ok = 1;
        for (int i = 0; i < 300; i++) {
            int key = 3 + i * 13;
            RbModifierEntry *ent = rb_modmap_ref(&m, key);
            if (!ent) { ok = 0; break; }
            ent->set = (int16_t)(i + 1);
            ent->add = (int16_t)(i - 150);
        }
        CHECK(ok && m.n == 300 && m.cap >= 512,
              "RbModMap grows past every fixed cap without a drop (300 entries)");
        int all_ok = 1;
        for (int i = 0; i < 300; i++) {
            int key = 3 + i * 13;
            const RbModifierEntry *ent = rb_modmap_get(&m, key);
            if (!ent || ent->set != (int16_t)(i + 1) || ent->add != (int16_t)(i - 150))
                all_ok = 0;
        }
        CHECK(all_ok, "RbModMap retains all 300 keyed entries after growth");
        RbModifierEntry *same = rb_modmap_ref(&m, 16); /* 3 + 1*13, already present */
        CHECK(same && same == rb_modmap_get(&m, 16) && same->set == 2 &&
              same->add == -149 && m.n == 300,
              "RbModMap ref on an existing key returns it without inserting a duplicate");
        struct modmap_probe_ctx mp = {0};
        rb_modmap_foreach(&m, modmap_probe_cb, &mp);
        CHECK(mp.count == 300 && mp.sum_keys == 583950 &&
              mp.sum_set == 45150 && mp.sum_add == -150,
              "RbModMap foreach visits every live entry exactly once");
        RbModifierEntry *hi = rb_modmap_ref(&m, 32766);
        CHECK(hi && rb_modmap_get(&m, 32766) == hi &&
              rb_modmap_ref(&m, 32767) == NULL && rb_modmap_ref(&m, -1) == NULL,
              "RbModMap keeps exact key encoding/range (32766 valid, 32767/-1 rejected)");
        rb_modmap_clear_key(&m, 32766);
        rb_modmap_clear_key(&m, 3);
        CHECK(rb_modmap_get(&m, 32766) == NULL && rb_modmap_get(&m, 3) == NULL &&
              m.n == 299 && rb_modmap_get(&m, 16) != NULL,
              "RbModMap clear_key shifts probe chains without losing neighbours");

        rb_modmap_copy(&mc, &m);
        CHECK(mc.n == m.n && mc.cap == m.cap && mc.s && mc.s != m.s,
              "RbModMap copy allocates independent storage");
        rb_modmap_ref(&m, 16)->set = 999; /* 16 == 3 + 1*13 */
        rb_modmap_clear_key(&m, 16);
        CHECK(rb_modmap_get(&mc, 16) && rb_modmap_get(&mc, 16)->set == 2 &&
              rb_modmap_get(&m, 16) == NULL,
              "RbModMap copy is independent of later source mutations");
        uint32_t cap_before_clear = m.cap;
        uint32_t n_before_clear = m.n;
        rb_modmap_clear(&m);
        CHECK(m.n == 0 && m.cap == cap_before_clear && n_before_clear == 298 &&
              m.s != NULL && rb_modmap_get(&m, 16) == NULL && mc.n == 299 &&
              rb_modmap_get(&mc, 29) != NULL,
              "RbModMap clear empties in place (keeps capacity) without touching its copy");
        rb_modmap_free(&m);
        rb_modmap_free(&m);
        rb_modmap_free(&mc);
        CHECK(m.s == NULL && m.n == 0 && m.cap == 0 &&
              mc.s == NULL && mc.n == 0 && mc.cap == 0,
              "RbModMap free releases storage, zeroes the handle and is idempotent");
    }
    {
        RbSparseI16 s = {0}, sc = {0};
        int ok = 1;
        for (int i = 0; i < 300; i++) {
            int key = 5 + i * 11;
            rb_si16_set(&s, key, (int16_t)(i - 300), 0);
            if (rb_si16_get(&s, key, 0) != (int16_t)(i - 300)) ok = 0;
        }
        CHECK(ok && s.n == 300 && s.cap >= 512,
              "RbSparseI16 grows past every fixed cap without a drop (300 entries)");
        rb_si16_set(&s, 5 + 10 * 11, 0, 0);
        CHECK(s.n == 299 && rb_si16_get(&s, 5 + 10 * 11, 0) == 0 &&
              rb_si16_get(&s, 5 + 11 * 11, 0) == -289,
              "RbSparseI16 default value erases with backward shift");
        rb_si16_add(&s, 32766, 7, 0);
        rb_si16_set(&s, 32767, 9, 0);
        CHECK(rb_si16_get(&s, 32766, 0) == 7 &&
              rb_si16_get(&s, 32767, 0) == 0,
              "RbSparseI16 range handling (32766 valid, 32767 rejected)");
        rb_si16_clear_key(&s, 32766);
        rb_si16_copy(&sc, &s);
        CHECK(sc.n == s.n && sc.cap == s.cap && sc.s && sc.s != s.s,
              "RbSparseI16 copy allocates independent storage");
        struct si16_probe_ctx sp = {0};
        rb_si16_foreach(&sc, si16_probe_cb, &sp);
        CHECK(sp.count == 299 && sp.sum == -44860,
              "RbSparseI16 foreach visits every live entry exactly once");
        rb_si16_clear_key(&s, 5);
        CHECK(rb_si16_get(&sc, 5, 0) == -300 && rb_si16_get(&s, 5, 0) == 0,
              "RbSparseI16 copy is independent of later source mutations");
        uint32_t si16_cap_before_clear = s.cap;
        rb_si16_clear(&s);
        CHECK(s.n == 0 && s.cap == si16_cap_before_clear && s.s != NULL &&
              rb_si16_get(&s, 16, 0) == 0 && sc.n == s.n + 299 &&
              rb_si16_get(&sc, 16, 0) == -299,
              "RbSparseI16 clear empties in place (keeps capacity) without touching its copy");
        rb_si16_free(&s);
        rb_si16_free(&s);
        rb_si16_free(&sc);
        CHECK(s.s == NULL && s.n == 0 && s.cap == 0 &&
              sc.s == NULL && sc.n == 0 && sc.cap == 0,
              "RbSparseI16 free releases storage, zeroes the handle and is idempotent");
    }
    {
        static RbMods a, b;
        rb_mods_init(&a);
        for (int i = 0; i < 120; i++) rb_mods_add_blade(&a, i, i + 1);
        for (int i = 0; i < 120; i++) rb_mods_add_score(&a, i, -(i + 1));
        for (int i = 0; i < 120; i++)
            rb_mods_add_heart(&a, i, i % 8, i + 1);
        for (int i = 0; i < 120; i++) rb_si16_set(&a.constant_heart, i * 8, (int16_t)(i + 5), 0);
        rb_mods_copy(&b, &a);
        rb_mods_add_blade(&a, 0, 500);
        rb_si16_clear_key(&a.constant_heart, 0);
        CHECK(rb_mods_get_blade(&b, 0) == 1 && rb_mods_get_blade(&a, 0) == 501 &&
              rb_si16_get(&b.constant_heart, 0, 0) == 5 &&
              rb_si16_get(&a.constant_heart, 0, 0) == 0 &&
              b.blade.s != a.blade.s && b.constant_heart.s != a.constant_heart.s,
              "rb_mods_copy deep-copies modifier maps independently");
        rb_mods_free(&a);
        rb_mods_free(&a);
        rb_mods_free(&b);
        CHECK(a.blade.s == NULL && a.constant_heart.s == NULL &&
              b.blade.s == NULL && b.constant_heart.s == NULL,
              "rb_mods_free releases every table and is idempotent");
    }
    /* ── Track F: owned dynamic selection/continuation storage ───────────── */
    {
        RbI16Vec a = {0}, b = {0};
        int ok = 1;
        for (int i = 0; i < 300; i++) rb_i16vec_push(&a, i * 13 - 100);
        for (int i = 0; i < 300; i++) if (a.v[i] != (int16_t)(i * 13 - 100)) ok = 0;
        CHECK(ok && a.n == 300 && a.cap >= 512,
              "RbI16Vec grows past 256 entries without a drop");
        rb_i16vec_copy(&b, &a);
        rb_i16vec_push(&a, 777);
        CHECK(b.n == 300 && b.v && b.v != a.v && b.v[299] == a.v[299] && a.n == 301,
              "RbI16Vec copy allocates independent storage");
        int cap_before = b.cap;
        rb_i16vec_clear(&b);
        CHECK(b.n == 0 && b.cap == cap_before && b.v != NULL,
              "RbI16Vec clear empties in place and keeps capacity");
        rb_i16vec_free(&b);
        rb_i16vec_free(&b);
        CHECK(b.v == NULL && b.n == 0 && b.cap == 0,
              "RbI16Vec free releases storage, zeroes the handle and is idempotent");
        rb_i16vec_free(&a);
    }
    {
        RbResolverState rs;
        memset(&rs, 0, sizeof rs);
        rb_resolver_state_reset(&rs);
        for (int i = 0; i < 300; i++) {
            rb_i16vec_push(&rs.selection.cards, i);
            rb_i16vec_push(&rs.selection.moved_cards, 1000 + i);
            rb_i16vec_push(&rs.selection.changed_state_members, 2000 + i);
            rb_i16vec_push(&rs.selection.reveal_picked, i % 128);
            rb_i16vec_push(&rs.carried.order_cards, 3000 + i);
            rb_i16vec_push(&rs.awaiting.deferred_costs, i);
            rb_i16vec_push(&rs.awaiting.repeat_actions, i);
        }
        CHECK(rs.selection.cards.n == 300 && rs.selection.cards.v[299] == 299 &&
              rs.selection.moved_cards.n == 300 && rs.selection.moved_cards.v[299] == 1299 &&
              rs.selection.changed_state_members.n == 300 &&
              rs.selection.changed_state_members.v[299] == 2299 &&
              rs.selection.reveal_picked.n == 300 &&
              rs.carried.order_cards.n == 300 &&
              rs.awaiting.deferred_costs.n == 300 && rs.awaiting.repeat_actions.n == 300,
              "resolver selection/continuation vectors hold >256 entries without truncation");
        int cap_cards = rs.selection.cards.cap;
        rb_resolver_state_reset(&rs);
        CHECK(rs.selection.cards.n == 0 && rs.selection.cards.cap == cap_cards &&
              rs.selection.cards.v != NULL && rs.selection.moved_cards.n == 0 &&
              rs.selection.changed_state_members.n == 0 &&
              rs.selection.reveal_picked.n == 0 && rs.carried.order_cards.n == 0 &&
              rs.awaiting.deferred_costs.n == 0 && rs.awaiting.repeat_actions.n == 0,
              "rb_resolver_state_reset clears every list and reuses capacity");

        for (int i = 0; i < 20; i++) {
            rb_i16vec_push(&rs.awaiting.deferred_costs, i);
            rb_i16vec_push(&rs.awaiting.repeat_actions, 40 + i);
        }
        CHECK(rs.awaiting.deferred_costs.n == 20 && rs.awaiting.repeat_actions.n == 20 &&
              rs.awaiting.deferred_costs.v[19] == 19 &&
              rs.awaiting.repeat_actions.v[19] == 59,
              "resolver deferred_costs/repeat_actions grow past 16 entries");

        char name[220];
        for (int i = 0; i < 24; i++) {
            int len = 80 + i * 5;
            memset(name, 'a' + (i % 26), (size_t)len);
            name[len] = '\0';
            rb_strvec_push_dup(&rs.selection.chosen_names, name);
        }
        int names_ok = rs.selection.chosen_names.n == 24;
        for (int i = 0; i < 24 && names_ok; i++) {
            int len = 80 + i * 5;
            if (strlen(rs.selection.chosen_names.v[i]) != (size_t)len) names_ok = 0;
        }
        CHECK(names_ok,
              "resolver chosen_names holds >16 long names without truncation");

        RbResolverState rs2;
        memset(&rs2, 0, sizeof rs2);
        rb_resolver_state_reset(&rs2);
        rb_resolver_state_move(&rs2, &rs);
        CHECK(rs2.selection.chosen_names.n == 24 &&
              rs2.selection.cards.v != NULL && rs2.selection.moved_cards.v != NULL &&
              rs2.awaiting.deferred_costs.n == 20 &&
              rs.selection.cards.v == NULL && rs.selection.cards.n == 0 &&
              rs.selection.chosen_names.v == NULL && rs.selection.chosen_names.n == 0 &&
              rs.awaiting.deferred_costs.v == NULL,
              "rb_resolver_state_move transfers ownership and zeroes the source");
        const char *first_name = rs2.selection.chosen_names.v[0];
        CHECK(first_name && strlen(first_name) == 80 && first_name[0] == 'a',
              "moved resolver retains its owned chosen-name string");
        rb_resolver_state_free(&rs2);
        rb_resolver_state_free(&rs2);
        CHECK(rs2.selection.cards.v == NULL && rs2.selection.chosen_names.v == NULL &&
              rs2.selection.moved_cards.v == NULL && rs2.carried.order_cards.v == NULL &&
              rs2.awaiting.deferred_costs.v == NULL && rs2.awaiting.repeat_actions.v == NULL,
              "rb_resolver_state_free releases every list and is idempotent");
        rb_resolver_state_free(&rs);
    }
    {
        /* P2 step 5: resolver-owned effect-clone vectors (Rust
           AbilityResolver.pending_deferred_costs / pending_repeat_actions plus
           the C paused_cmd_keep guard) grow past 256 without truncation, reset
           reuses capacity, move transfers ownership, free is idempotent. */
        RbResolverState rs;
        memset(&rs, 0, sizeof rs);
        rb_resolver_state_reset(&rs);
        for (int i = 0; i < 300; i++) {
            AbilityEffect *e = (AbilityEffect *)rb_malloc(sizeof(*e));
            if (!e) break;
            memset(e, 0, sizeof(*e));
            if (!rb_effectptrvec_reserve(&rs.awaiting.pending_deferred_costs, i + 1)) {
                rb_free(e);
                break;
            }
            rs.awaiting.pending_deferred_costs.v[i] = e;
            rs.awaiting.pending_deferred_costs.n++;
        }
        CHECK(rs.awaiting.pending_deferred_costs.n == 300,
              "resolver pending_deferred_costs holds 300 owned effects without truncation");
        int cap_def = rs.awaiting.pending_deferred_costs.cap;
        rb_resolver_state_reset(&rs);
        CHECK(rs.awaiting.pending_deferred_costs.n == 0 &&
              rs.awaiting.pending_deferred_costs.cap == cap_def &&
              rs.awaiting.pending_deferred_costs.v != NULL,
              "rb_resolver_state_reset clears owned effect vectors and reuses capacity");
        for (int i = 0; i < 20; i++) {
            AbilityEffect *e = (AbilityEffect *)rb_malloc(sizeof(*e));
            AbilityEffect *e2 = (AbilityEffect *)rb_malloc(sizeof(*e2));
            if (!e || !e2) { rb_free(e); rb_free(e2); break; }
            memset(e, 0, sizeof(*e));
            memset(e2, 0, sizeof(*e2));
            rb_effectptrvec_reserve(&rs.awaiting.pending_repeat_actions, i + 1);
            rs.awaiting.pending_repeat_actions.v[i] = e;
            rs.awaiting.pending_repeat_actions.n++;
            rb_effectptrvec_reserve(&rs.awaiting.paused_cmd_keep, i + 1);
            rs.awaiting.paused_cmd_keep.v[i] = e2;
            rs.awaiting.paused_cmd_keep.n++;
        }
        CHECK(rs.awaiting.pending_repeat_actions.n == 20 &&
              rs.awaiting.paused_cmd_keep.n == 20,
              "resolver pending_repeat_actions/paused_cmd_keep grow past 16 entries");
        RbResolverState rs2;
        memset(&rs2, 0, sizeof rs2);
        rb_resolver_state_reset(&rs2);
        rb_resolver_state_move(&rs2, &rs);
        CHECK(rs2.awaiting.pending_repeat_actions.n == 20 &&
              rs2.awaiting.paused_cmd_keep.n == 20 &&
              rs.awaiting.pending_repeat_actions.n == 0 &&
              rs.awaiting.pending_repeat_actions.v == NULL,
              "rb_resolver_state_move transfers effect-clone vector ownership");
        rb_resolver_state_free(&rs2);
        rb_resolver_state_free(&rs2);
        CHECK(rs2.awaiting.pending_deferred_costs.v == NULL &&
              rs2.awaiting.pending_repeat_actions.v == NULL &&
              rs2.awaiting.paused_cmd_keep.v == NULL,
              "rb_resolver_state_free releases effect-clone vectors and is idempotent");
        rb_resolver_state_free(&rs);
    }
    {
        RbQueueEntry e1, e2;
        memset(&e1, 0, sizeof e1);
        memset(&e2, 0, sizeof e2);
        int sel[300];
        for (int i = 0; i < 300; i++) sel[i] = i + 1;
        rb_i16vec_assign_int(&e1.sel_cards, sel, 300);
        for (int i = 0; i < 40; i++) {
            rb_i16vec_push(&e1.trigger_moved_cards, 500 + i);
            rb_i16vec_push(&e1.trigger_appeared_cards, 700 + i);
            rb_i16vec_push(&e1.resolver.selection.cards, i);
        }
        rb_queue_entry_move(&e2, &e1);
        CHECK(e2.sel_cards.n == 300 && e2.sel_cards.v[299] == 300 &&
              e2.trigger_moved_cards.n == 40 && e2.trigger_moved_cards.v[39] == 539 &&
              e2.trigger_appeared_cards.n == 40 && e2.trigger_appeared_cards.v[39] == 739 &&
              e2.resolver.selection.cards.n == 40 &&
              e1.sel_cards.v == NULL && e1.sel_cards.n == 0 &&
              e1.trigger_moved_cards.v == NULL && e1.trigger_appeared_cards.v == NULL &&
              e1.resolver.selection.cards.v == NULL,
              "rb_queue_entry_move transfers owned vectors and zeroes the source");
        rb_queue_entry_release(&e2);
        rb_queue_entry_release(&e2);
        CHECK(e2.sel_cards.v == NULL && e2.sel_cards.n == 0 &&
              e2.trigger_moved_cards.v == NULL && e2.trigger_moved_cards.n == 0 &&
              e2.trigger_appeared_cards.v == NULL &&
              e2.resolver.selection.cards.v == NULL && e2.cond_cache == NULL &&
              e2.cond_cache_n == 0 && e2.cond_cache_cap == 0,
              "rb_queue_entry_release frees every owned list and is idempotent");
    }
    {
        GameState h;
        memset(&h, 0, sizeof h);
        rb_selected_cards_reserve(&h, RB_MAX_RECENTLY_MOVED);
        rb_resolver_state_reset(&h.inline_resolver);
        int idx = rb_queue_enqueue(&h, -1, -1, -1, "p1", NULL);
        CHECK(idx == 0, "queue fixture entry enqueues");
        h.queue.cur = idx;
        int moved[40];
        for (int i = 0; i < 40; i++) moved[i] = 100 + i;
        rb_queue_set_entry_trigger(&h, idx, "Debut", moved, 40);
        int snap_n = 0;
        const int16_t *snap = rb_entry_trigger_moved_cards(&h, &snap_n);
        CHECK(snap && snap_n == 40 && snap[0] == 100 && snap[39] == 139,
              "entry trigger_moved_cards snapshot holds >16 entries through public accessor");
        int cond_ok = 1;
        char keys[40][32];
        for (int i = 0; i < 40; i++) {
            snprintf(keys[i], sizeof keys[i], "cond_cache_key_%d", i);
            rb_resolver_store_condition_verdict(&h, 0, keys[i], i & 1);
        }
        for (int i = 0; i < 40; i++) {
            int got = -1;
            if (!rb_resolver_cached_condition_verdict(&h, 0, keys[i], &got) ||
                got != (i & 1)) cond_ok = 0;
        }
        CHECK(cond_ok && h.queue.entries[idx].cond_cache_n == 40,
              "condition cache grows past 16 entries without eviction");
        for (int i = 0; i < 300; i++) rb_resolver_moved_push(&h, i);
        int mn = 0;
        const int16_t *mv = rb_resolver_moved_cards(&h, &mn);
        CHECK(rb_resolver_moved_count(&h) == 300 && mn == 300 && mv && mv[0] == 0 && mv[299] == 299,
              "resolver moved_cards grows past 256 through rb_resolver_moved_push");
        int mids[280];
        for (int i = 0; i < 280; i++) mids[i] = 500 + i;
        rb_resolver_moved_assign(&h, mids, 280);
        CHECK(rb_resolver_moved_count(&h) == 280 &&
              rb_resolver_moved_cards(&h, NULL)[279] == 779,
              "rb_resolver_moved_assign replaces with all 280 entries");
        rb_resolver_moved_clear(&h);
        CHECK(rb_resolver_moved_count(&h) == 0,
              "rb_resolver_moved_clear empties the list");
        rb_selected_cards_reserve(&h, 300);
        for (int i = 0; i < 300; i++) h.selected_cards[i] = i + 7;
        h.n_selected_cards = 300;
        h.queue.sel_owner = idx;
        rb_selection_enter(&h, -1);
        CHECK(h.queue.entries[idx].sel_cards.n == 300 &&
              h.queue.entries[idx].sel_cards.v[299] == 306 &&
              h.queue.entries[idx].resolver.selection.cards.n == 300 &&
              h.queue.entries[idx].resolver.selection.cards.v[299] == 306 &&
              h.n_selected_cards == 0,
              "rb_selection_enter stores all 300 selection entries on the owner");
        rb_selection_enter(&h, idx);
        CHECK(h.n_selected_cards == 300 && h.selected_cards[0] == 7 &&
              h.selected_cards[299] == 306 && h.cap_selected_cards >= 512,
              "rb_selection_enter loads all 300 selection entries without a clamp");
        rb_queue_clear(&h.queue);
        rb_resolver_state_free(&h.inline_resolver);
        rb_selected_cards_free(&h);
    }
    {
        GameState k;
        memset(&k, 0, sizeof k);
        rb_resolver_state_reset(&k.inline_resolver);
        RbResolverState *ir = rb_cur_resolver(&k);
        CHECK(ir == &k.inline_resolver && k.inline_resolver_active == 1,
              "rb_cur_resolver exposes inline resolver when queue has no entries");
        for (int i = 0; i < 300; i++) rb_i16vec_push(&ir->selection.cards, i);
        rb_strvec_push_dup(&ir->selection.chosen_names, "a_long_inline_resolver_name");
        int idx2 = rb_queue_enqueue(&k, -1, -1, -1, "p2", NULL);
        CHECK(idx2 == 0 && k.queue.entries[0].resolver.selection.cards.n == 300 &&
              k.queue.entries[0].resolver.selection.cards.v[299] == 299 &&
              k.queue.entries[0].resolver.selection.chosen_names.n == 1 &&
              k.inline_resolver.selection.cards.v == NULL &&
              k.inline_resolver.selection.chosen_names.v == NULL &&
              k.inline_resolver_active == 0,
              "handoff moves inline resolver dynamic storage into the entry and zeroes the source");
        rb_queue_clear(&k.queue);
        rb_resolver_state_free(&k.inline_resolver);
    }
    /* Unbounded owned state collections: push past every old fixed cap so the
       dynamic growth path is exercised, not just the happy small case. */
    {
        GameState v;
        memset(&v, 0, sizeof v);
        rb_resolver_state_reset(&v.inline_resolver);
        rb_mods_init(&v.mods);
        for (int i = 0; i < 48; i++)
            CHECK(rb_push_temporary_effect(&v, i, RB_TEMP_TURN_END, 0, 0, 0, NULL, NULL),
                  "temporary effect push beyond old 32 cap");
        CHECK(v.n_temp_effects == 48 && v.cap_temp_effects >= 48,
              "temp_effect vector grows to hold 48 entries");
        Ability ab;
        memset(&ab, 0, sizeof ab);
        for (int i = 0; i < 12; i++) {
            CHECK(rb_register_gained_ability(&v, i, &ab) == 0,
                  "gained ability registers slot beyond old 8-slot cap");
            CHECK(rb_register_gained_ability(&v, i, &ab) == 1,
                  "gained ability registers second ability on same card");
        }
        CHECK(v.n_gained_slots >= 12, "gained store grows beyond old 8 slots");
        CHECK(rb_card_num_gained_abilities(&v, 11) == 2,
              "per-card gained ability list holds both entries");
        for (int i = 0; i < 6; i++) {
            RbHeartRecolour *c = rb_mods_add_recolour(&v.mods, 100 + i, i);
            CHECK(c != NULL && rb_mods_recolour_add_src(c, i, 1),
                  "recolour conversion grows beyond old 4-conversion cap");
        }
        CHECK(v.mods.n_recolour == 6, "recolour vector holds 6 conversions");
        for (int i = 0; i < 40; i++)
            rb_record_use(&v.queue, i, 0, 1);
        CHECK(v.queue.n_uses == 40 && v.queue.cap_uses >= 40,
              "turn-limited use ledger grows beyond old 32-entry cap");
        for (int i = 0; i < 160; i++) {
            RbModifierEntry me = { (int16_t)i, 0 };
            CHECK(rb_perf_need_heart_union_add(&v, i / 8, i % 8, me),
                  "perf need-heart union grows past old 128 cap");
        }
        CHECK(v.perf_need_heart_union.n == 160 &&
              v.perf_need_heart_union.cap >= 160,
              "perf need-heart union holds 160 distinct triples");
        for (int i = 0; i < 20; i++)
            rb_add_replacement_effect(&v, i, 0, "draw_card", NULL, 0, 0);
        CHECK(v.n_replacement_effects == 20 &&
              v.cap_replacement_effects >= 20,
              "replacement-effect vector grows past old 16 cap");
        rb_game_destroy(&v);
        CHECK(v.temp_effects == NULL && v.gained_slots == NULL &&
              v.mods.recolour == NULL && v.queue.use_keys == NULL &&
              v.queue.use_counts == NULL &&
              v.perf_need_heart_union.e == NULL &&
              v.replacement_effects == NULL,
              "rb_game_destroy frees and zeroes all enlarged owned collections");
    }
    /* P1: decoded-ability views are borrowed from the immutable per-match
       store; publish -> move -> reset/free never frees the pointee, and the
       borrowed pointers stay valid for the match. */
    {
        GameState v;
        memset(&v, 0, sizeof v);
        int cid_found = -1, aidx_found = -1;
        const Ability *src = NULL;
        for (int cid = 1; cid < 40 && !src; cid++)
            for (int aidx = 0; aidx < 3 && !src; aidx++) {
                src = rb_card_ability_get(&v, (uint32_t)cid, aidx);
                if (src) { cid_found = cid; aidx_found = aidx; }
            }
        CHECK(src != NULL, "borrowed a real ability from the immutable store");
        if (src) {
            CHECK(!rb_resolver_activation_valid(&v), "fresh resolver holds no activation view");
            rb_resolver_publish_activation(&v, src);
            CHECK(rb_resolver_activation_valid(&v) &&
                  rb_resolver_activation(&v) == src,
                  "published activation view borrows the store tree");
            const Ability *src2 = NULL;
            for (int cid = cid_found + 1; cid < cid_found + 40 && !src2; cid++)
                src2 = rb_card_ability_get(&v, (uint32_t)cid, 0);
            CHECK(src2 != NULL, "borrowed a second immutable ability for cont view");
            if (src2) rb_resolver_publish_cont(&v, src2);
            CHECK(rb_resolver_cont_valid(&v) &&
                  rb_resolver_cont(&v) == src2,
                  "published cont view borrows the store tree");
            RbResolverState moved;
            memset(&moved, 0, sizeof moved);
            rb_resolver_state_move(&moved, &v.inline_resolver);
            CHECK(!rb_resolver_activation_valid(&v) && !rb_resolver_cont_valid(&v),
                  "resolver move clears source views");
            CHECK(moved.trees.activation_valid && moved.trees.cont_valid,
                  "resolver move transfers tree views");
            rb_resolver_state_reset(&moved);
            CHECK(!moved.trees.activation_valid && !moved.trees.cont_valid,
                  "resolver reset drops views");
            rb_resolver_state_free(&moved);
            CHECK(rb_card_ability_get(&v, (uint32_t)cid_found, aidx_found) == src,
                  "store still owns the borrowed ability after resolver reset");
        }
        rb_game_destroy(&v);
    }
    /* Populate pre-score before destroy so rb_game_destroy's free is exercised. */
    rb_si16_set(&g.live_pre_score[0], 1, 9, 0);
    rb_si16_set(&g.live_pre_score[1], 2, 8, 0);
    CHECK(g.live_pre_score[0].s != NULL && g.mods.blade.s != NULL,
          "fixture has live owned modifier storage before destroy");
    rb_game_destroy(&g);
    CHECK(g.mods.blade.s == NULL && g.mods.heart.s == NULL &&
          g.mods.need_heart.s == NULL && g.mods.cost.s == NULL &&
          g.mods.constant_heart.s == NULL && g.mods.heart_color_override.s == NULL &&
          g.live_pre_score[0].s == NULL && g.live_pre_score[1].s == NULL,
          "rb_game_destroy frees and zeroes every modifier/pre-score table");
    rb_unload();
    printf("%d checks, %d failures\n", checks, failures);
    if (failures) return 1;
    printf("ALL STATE EFFECT CHECKS PASSED\n");
    return 0;
}
