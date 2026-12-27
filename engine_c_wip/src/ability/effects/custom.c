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
 * Routed clones live in g->custom_keep while this frame holds them as
 * arguments: the mover parks the pointer in queue.resume_eff and the answer
 * handler reads it back after this frame returns. The pool deep-clones
 * because action/source/destination are rewritten on the copy; string fields
 * replaced on a pooled clone must be heap-owned (rb_strdup2).
 */
#include "rabuka.h"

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

/* Routed clones live in g->custom_keep: deep-cloned, pinned while this frame
 * holds them, settled on return, reclaimed by rb_game_destroy. */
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

    /* 1) placement_order=any_order: clone, rewrite, execute move_cards. */
    const char *order = rb_effect_extra(effect, "placement_order");
    if (order && !strcmp(order, "any_order")) {
        AbilityEffect *routed = rb_effect_keep_push(g, &g->custom_keep, effect, 1);
        if (!routed) return 0;
        rb_effect_set_action_str(routed, "move_cards");
        if (!rb_effect_source_str(routed)) rb_effect_set_source_str(routed, "looked_at");
        if (!rb_effect_dest_str(routed)) rb_effect_set_dest_str(routed, "deck_top");
        rb_effect_move_cards(g, actor, routed);
        rb_effect_keep_settle(g, &g->custom_keep, routed);
        return 1;
    }

    /* 2) duration present: execute gain_ability with resolved text/target. */
    const char *duration = rb_effect_extra(effect, "duration");
    if (duration && *duration) {
        const char *text = (effect->text && *effect->text) ? effect->text
                        : (action_str ? action_str : "");
        AbilityEffect *ge = rb_effect_keep_push(g, &g->custom_keep, effect, 1);
        if (!ge) return 0;
        custom_set_owned(&ge->text, text);
        if (!ge->target) custom_set_owned(&ge->target, "self");
        rb_gain_ability(g, actor, ge);
        rb_effect_keep_settle(g, &g->custom_keep, ge);
        return 1;
    }

    /* 3) Parse gap: the parser could not type this effect. Nothing to run. */
    custom_log_parser_gap(g);
    return 1;
}
