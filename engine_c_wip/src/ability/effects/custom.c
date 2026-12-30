/* effects/custom.c — C port of engine/src/ability/effects/dispatch.rs:238-287
 * (AbilityResolver::execute_custom).
 *
 * Rust's three arms, in order:
 *   1. placement_order == any_order: clone the full effect, rewrite
 *      action/source/destination, and execute move_cards.
 *   2. duration present: execute gain_ability with the resolved text and
 *      target (default "self").
 *   3. otherwise: parser gap, log [[log_custom_effect]].
 *
 * Routed copies live in g->effect_arena: the mover parks the pointer in
 * queue.resume_eff and the answer handler reads it back after this frame
 * returns, so the arena owns it until rb_game_destroy. The any_order arm uses
 * a shallow root (typed-field rewrites only); the duration arm needs a deep
 * clone because it replaces owned `text` / `target` strings.
 */
#include "rabuka_internal.h"

#include <string.h>
#include <stdio.h>

/* dispatch.rs:278-284 — "<player_prefix> <activating card name>: [[log_custom_effect]]"
   util.rs:490-502 player_prefix: the activating card's owner (searched across
   both players' stage / live / hand), else the active player. */
static const char *custom_player_prefix(const GameState *g, int card_id) {
    if (card_id >= 0) {
        for (int pl = 0; pl < 2; pl++) {
            const RbPlayer *P = &g->p[pl];
            for (int q = 0; q < RB_STAGE_SIZE; q++) if (P->stage[q] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->live.n; i++)      if (P->live.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
            for (int i = 0; i < P->hand.n; i++)      if (P->hand.cards[i] == card_id) return pl == 0 ? "P1" : "P2";
        }
    }
    return g->active == 0 ? "P1" : "P2";
}

/* Replace an owned string on a deep-cloned arena root (freed by
 * rb_game_destroy). Never call this on a shallow borrow. */
static void custom_set_owned(char **slot, const char *value)
{
    if (!slot) return;
    rb_free(*slot);
    *slot = rb_strdup2(value);
}

static void custom_log_parser_gap(GameState *g) {
    char act_name[96];
    act_name[0] = '\0';
    if (g->activating_card >= 0) {
        Card c;
        if (rb_decode_card_by_index((uint32_t)g->activating_card, &c)) {
            if (c.name) strncpy(act_name, c.name, sizeof(act_name) - 1);
            act_name[sizeof(act_name) - 1] = '\0';
            rb_free_card(&c);
        }
    }
    const char *pp = custom_player_prefix(g, g->activating_card);
    char line[224];
    snprintf(line, sizeof(line), "%s %s: [[log_custom_effect]]", pp, act_name);
    rb_log_push_verdict(line, "rule_log", 1);
}

int rb_execute_custom_effect(GameState *g, int actor, AbilityEffect *effect,
                             const char *action_str)
{
    if (!g || !effect) return 0;

    /* 1) placement_order=any_order: shallow arena root, rewrite typed fields,
       execute move_cards. Action/source/dest setters only touch typed enum
       fields (no string free), and move_cards reads children/extras without
       mutating them, so a deep clone of the immutable ability tree is wasted. */
    const char *order = rbe_placement_order_str(effect);
    if (order && !strcmp(order, "any_order")) {
        AbilityEffect *routed = rb_effect_arena_borrow(g, effect);
        if (!routed) return 0;
        rb_effect_set_action_str(routed, "move_cards");
        if (!rb_effect_source_str(routed)) rb_effect_set_source_str(routed, "looked_at");
        if (!rb_effect_dest_str(routed)) rb_effect_set_dest_str(routed, "deck_top");
        rb_effect_move_cards(g, actor, routed);
        return 1;
    }

    /* 2) duration present: execute gain_ability with resolved text/target. */
    const char *duration = rbe_duration_str(effect);
    if (duration && *duration) {
        const char *text = (effect->text && *effect->text) ? effect->text
                        : (action_str ? action_str : "");
        AbilityEffect *ge = rb_effect_arena_clone(g, effect);
        if (!ge) return 0;
        custom_set_owned(&ge->text, text);
        if (!ge->target) custom_set_owned(&ge->target, "self");
        rb_gain_ability(g, actor, ge);
        return 1;
    }

    /* 3) Parse gap: the parser could not type this effect. Nothing to run. */
    custom_log_parser_gap(g);
    return 1;
}
