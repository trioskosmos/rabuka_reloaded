#include "rabuka.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
extern void rb_purge_revealed_snapshot(GameState *g, int card_id);
#include <stdint.h>

/* Not in rabuka.h (same cross-TU pattern as the other helpers this tree
   declares locally). Re-applies pause_for_choice's seat stamping after a
   producer copies routing fields onto an already-paused choice. */
extern void rb_queue_restamp_choice_seat(GameState *g);

/* Forward declarations for functions added during move.rs port */
void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                    int count, int can_skip, AbilityEffect *e);
int rb_move_take_cards_from_standard_zone(GameState *g, int actor,
                                           const char *zone_name,
                                           AbilityEffect *e,
                                           int count, int is_all,
                                           int can_skip, int *out_ids, int max);
/* R6b: explicit move cause, threaded from the effect/cost boundary down to the
 * deck resolvers. Replaces the ambient `s_activation_cost_depth` /
 * `rb_effect_exec_depth` guessing: Rust writes `deck_emptied_by_effect` only
 * from the EFFECT move resolver (move/source.rs:766-770, :852-856), never from
 * a cost or a rule, so the cause is a typed fact of the caller, not a stack
 * depth. */
static RbMoveCause mc_effect_move_cause(GameState *g, const AbilityEffect *e) {
    extern int rb_in_cost_payment(GameState *g);
    if (rb_in_cost_payment(g)) return RB_MOVE_CAUSE_COST;
    /* The inline activation wrapper runs child[0] (its COST) through the
       ordinary effect executor, outside pay_cost_inner's depth. Pointer
       identity is the same test rb_move_take_cards_from_standard_zone uses
       for the hand-cost prompt. */
    if (g && g->activation_act && g->activation_act->n_child >= 2 &&
        g->activation_act->child[0] == e) return RB_MOVE_CAUSE_COST;
    return RB_MOVE_CAUSE_EFFECT;
}

int rb_move_resolve_cards_from_source(GameState *g, int actor, AbilityEffect *e,
                                        RbMoveCause cause,
                                        int count, int *out_ids, int max);
int rb_move_resolve_from_those_cards(GameState *g, int actor, AbilityEffect *e,
                                      int count, int *out_ids, int max);
int rb_move_resolve_from_zone(GameState *g, int actor, const char *effective_source,
                                AbilityEffect *e, RbMoveCause cause, int use_p2, int count,
                                int *out_ids, int max);
int rb_move_resolve_from_recently_moved(GameState *g, int use_p2,
                                         const char *card_type_filter,
                                         const char *group_name,
                                         int *out_ids, int max);
int rb_move_resolve_from_energy_deck(GameState *g, int pl, int count, int *out_ids, int max);
int rb_move_resolve_from_stage(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                int count, int *out_ids, int max);
int rb_move_resolve_from_under_member(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                       int count, int *out_ids, int max);
int rb_move_resolve_from_deck(GameState *g, int actor, const AbilityEffect *e,
                               RbMoveCause cause, int use_p2, int count,
                               const char *card_type_filter, const char *group_name,
                               int *out_ids, int max);
int rb_move_resolve_from_deck_bottom(GameState *g, int actor, const AbilityEffect *e,
                                      RbMoveCause cause, int use_p2,
                                      int count, const char *card_type_filter,
                                      const char *group_name, int *out_ids, int max);
int rb_move_resolve_source_looked_at(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                      int count, int *out_ids, int max);
int rb_move_from_revealed(GameState *g, int actor, const int *indices, int n_indices,
                           int (*validate_card)(int), const char *dst,
                           int *out_ids, int max);
void rb_move_execute_selected_cards_from_zone(GameState *g, int actor, const char *zone,
                                               const int *indices, int n_indices,
                                               const char *card_type_filter,
                                               int cost_limit, const char *cost_limit_op,
                                               int cost_total, const char *cost_total_op,
                                               const char *group,
                                               const char **characters, int n_characters,
                                               const char *target_player_id);
void rb_move_handle_select_cards_looked_at(GameState *g, int actor, const int *indices,
                                            int n_indices, const char *ctx_destination,
                                            int ctx_discard_remaining);
void rb_move_handle_energy_zone_selection(GameState *g, int actor, const int *indices,
                                           int n_indices, int count,
                                           const char *destination,
                                           int multiple_targets,
                                           const int *under_hosts,
                                           int (*validate_card)(int));
void rb_move_finalize_card_movement(GameState *g, int actor,
                                    const int *moved_cards, int n_moved,
                                    const char *destination, const char *source,
                                    const char *state_change, const char *target);
/* R6b: the ONE physical-transfer + post-transfer invariant core. */
static int move_port_remove_any(GameState *g, int pl, int cid);
static void rb_move_cards_core(GameState *g, int actor,
                               const int *moved_cards, int n_moved,
                               const char *destination, const char *source,
                               const char *state_change, const char *target,
                               RbMoveCause cause, int trigger_auto);
static int rb_move_cards_core_transfer(GameState *g, int actor, int pl,
                                       const int *ids, int n,
                                       const char *source, const char *destination,
                                       const char *state_change, const char *target,
                                       RbMoveCause cause, int trigger_auto);
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id,
                                     const char *target, const char *source);
int rb_move_execute_stage_placement_choices(GameState *g, int actor,
                                            const int *card_ids, int n_ids,
                                            const char *src_zone,
                                            const char *dest,
                                            int vacated_area,
                                            const char *target,
                                            int allow_occupied_stage,
                                            int *out_ids, int max);
void rb_move_handle_select_position(GameState *g, int actor, const char *position,
                                     int card_id, const char *target,
                                     const char *source_zone, const char *state_change);
int rb_move_place_card_with_stage_choice(GameState *g, int actor, int host_cid,
                                            const char *player_target, int card_id,
                                            const char *destination, int vacated_area,
                                            int is_max, int count, const char *state_change,
                                            int deck_position, const char *source_zone,
                                            int allow_occupied_stage, int under_self);
void rb_move_execute_move_cards_ported(GameState *g, int actor, AbilityEffect *e);
int rb_move_resolve_from_selected_cards(GameState *g, int actor, AbilityEffect *e,
                                        int count, int is_all, int *out_ids, int max);
/* Defined in src/core/modifiers.c; not declared in rabuka.h. */
void rb_on_cards_left_zones(GameState *g, int card_id);
void rb_remove_revealed_card(GameState *g, int card_id);
/* E5/E6 -- modifiers.rs:2121-2132 / :2139-2158. Same local-extern pattern as
 * the two above: defined in src/core/modifiers.c, not in rabuka.h (main owns
 * that header and accumulates cross-file requests centrally). */
void rb_remove_revealed_cost_card(GameState *g, int card_id);
void rb_remove_from_source_hands(GameState *g, const int *card_ids, int n_ids);
/* LookAndSelect `reveal=true` provenance (src/ability/effects/look.c). */
int  rb_look_consume_reveal_taken(GameState *g, int cid);
/* Defined in src/ability/util.c; not declared in rabuka.h. */
int  rb_dedupe_by_normalized_name(const int *items, int n, int *out, int max);
/* Defined in src/core/zones.c; not declared in rabuka.h. Mirrors
 * Player::remove_member_from_stage_with_recycling (player.rs) — the ONLY twin
 * that recycles the departing member's under-cards (energy -> energy deck,
 * members -> waitroom, Rule 10.5.3-10.5.4) and clears its deployment lock. */
int  rb_player_remove_member_from_stage_with_recycling(GameState *g, int pl, int index);

/* ── shared helpers (Rust twins named in the comments) ─────────────────── */

/* `effect.foo_any()` — Rust reads the wire key anywhere on the effect tree's
 * own fields; the C bytecode decoder flattens them into typed RbEffectExtras, so
 * cmf_extra IS the lookup. `optional` / `max` / `all` / `self_cost` /
 * `exclude_self` are named fields in Rust and `is_optional` here, so they need
 * their own accessors for the optional-family keys that ARE flattened. */
/* Forward declaration: cmf_extra is defined at ~line 151 but first used at the
 * line below. Without this the compiler saw an implicit declaration and then a
 * conflicting-type error, which blocked the entire tree from building. */

/* Defined in src/ability/util.c and used in two places in this file. Declared
 * here at file scope because the first use precedes any visible declaration -
 * a block-scope declaration inside the calling function is NOT visible to the
 * second call site, which is what produced the remaining build error. Note
 * util.c's own forward declaration must NOT be static; that mismatch broke
 * tree-wide linking once already. */
int rb_get_selection_indices_filter(const int *cards, int n, const RbCardFilter *filter,
                                    int self_target_only, int activating_card,
                                    int *out_idx, int max);

static int cmf_extra_true(const AbilityEffect *e, const char *k) {
    const char *v = rb_effect_extra(e, k);
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}
/* selection.rs:71 `effect.is_self_target()` — the ONLY writer of the prompt's
 * target_player_id besides action_by (selection.rs:40-43). Mirrors
 * effect.rs:1638-1654 `placement_target()`: `under_self == true` wins over
 * `self_target == true`, so `is_self_target()` is false when both are set. */
static int cmf_is_self_target(const AbilityEffect *e) {
    if (!e || !e->self_target_field[0] || strcmp(e->self_target_field, "true"))
        return 0;
    return !cmf_extra_true(e, "under_self");
}

/* The C home of Rust `self.selection.moved_cards` (the resolver-local list of
 * cards THIS activation moved). `g->those_cards` is documented in rabuka.h as
 * "cards moved by the immediately preceding move_cards action", which is the
 * same lifetime, and every reader below (the under-member host fallback,
 * `preceding_moved`, `those_cards`) wants that list. See CROSS-FILE REQUESTS
 * for the field-addition request. */
static int mc_sel_moved_count(const GameState *g) { return g->n_those_cards; }
static const int *mc_sel_moved(const GameState *g) { return g->those_cards; }
static void mc_sel_moved_push(GameState *g, int cid) {
    if (cid < 0) return;
    for (int i = 0; i < g->n_those_cards; i++) if (g->those_cards[i] == cid) return;
    if (g->n_those_cards < RB_MAX_RECENTLY_MOVED)
        g->those_cards[g->n_those_cards++] = cid;
}
/* ── TOMBSTONE (2026-10-04). `mc_set_recently_moved_batch` REMOVED.
 *
 * A census classified this DEAD-WRONG: "comments claim it REPLACES the batch;
 * being unreferenced, no live path performs that replacement; g->those_cards is
 * therefore only ever APPENDED to". Checked, and BOTH halves of that are wrong:
 *
 *  (1) The replace idiom is not missing. `g->n_recently_moved = 0` followed by
 *      a bounded append is implemented on ~20 LIVE paths in this tree --
 *      effects/look.c:822+827, effects/misc.c:172, effects/move_missing.c:416,
 *      effects/state.c:1613, ability/ability_queue.c:1420+1569,
 *      ability/choice.c:2299, core/game_state_core.c:485
 *      (rb_gsc_set_recently_moved_cards), turn/live.c:1875-1876, engine.c
 *      (several). This function was a dead DUPLICATE of that idiom, not its
 *      only implementation.
 *  (2) `those_cards` is NOT only ever appended. It is reset to 0 at
 *      move.c:2525 and move_missing.c:417. The census compared two different
 *      fields: `recently_moved` (what this function wrote) and `those_cards`
 *      (the resolver-local accumulator that mc_sel_moved_push above appends to
 *      BY DESIGN, with an intentional dedupe). mc_sel_moved_push is not Rust's
 *      set_recently_moved_batch and is not meant to be.
 *
 * The body was faithful to Rust mod.rs:1683; it was simply the 21st copy of an
 * idiom the tree already had 20 live copies of, with no callers. Deleted so the
 * next reader does not wire it "to activate the code" and get a 21st
 * implementation of something already correct.
 *
 * Deadness was proved by the compiler, not by grep: gcc -Wunused-function on
 * this file reports "'mc_set_recently_moved_batch' defined but not used". It
 * was `static`, so no other translation unit could have been calling it. */
/* mod.rs:2527-2533 — the CURRENT entry's player id ("p1"/"p2") as an index. */
static int mc_cause_player(const GameState *g) {
    if (!g) return 0;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[g->queue.cur].player_id;
        if (pid && pid[0] == 'p' && pid[1] >= '1' && pid[1] <= '2')
            return pid[1] - '1';
    }
    return 0;
}
/* mod.rs:2499-2547 `finalize_card_movement`'s and mod.rs:2947-2952
 * `execute_selected_cards_from_zone`'s `gs.push_movement_event(...)`.
 * rb_record_card_movement is the folded twin (modifiers.c:496-529): it writes
 * batch_movements, turn_movements, recently_moved_cards AND cards_moved_this_turn,
 * so it REPLACES the local mc_record_movement rather than following it. */
static void mc_push_movement_event(GameState *g, const int *cards, int n,
                                   const char *source, const char *dest) {
    if (!g || !cards || n <= 0) return;
    int src = (int)rb_zone_id_from_str(source);
    int dst = (int)rb_zone_id_from_str(dest);
    int pid = mc_cause_player(g);
    for (int i = 0; i < n; i++)
        rb_record_card_movement(g, cards[i], src, dst, pid, 1);
}


/* ── card_matches_filter: full effect filter (static for this TU) ── */
/* The `!e || !k` guard is the tree's strictest extra-accessor policy and the
 * one this function's own sibling uses (move_missing.c:432 `cmf_extra`, the
 * same name and the same port). It was MISSING here, and every one of this
 * file's ~80 call sites dereferences `e` through this accessor, so a NULL
 * effect crashed on the first one it reached.
 *
 * It is not hypothetical. move.c:1380 read
 *     if (is_discard) can_skip = cmf_extra_true(e, "max") || (e && e->is_optional);
 * -- the only reference to `e` in that whole block written WITHOUT the `e &&`
 * that its immediate neighbours 1379/1381/1382/1384 all carry. So the one
 * reachable-with-NULL line in rb_move_take_cards_from_standard_zone (a
 * non-static function whose entire body is otherwise written to tolerate a
 * NULL effect: `if (e && ...)`, `e ? rb_effect_extra(e,...) : NULL`, and a forward
 * declaration in a second TU) faulted. Guarding the accessor rather than that
 * one line fixes all ~80 sites, not one. */
/* `card_type` is one of the few keys the bytecode decoder does NOT fold into
   the extras table: vm.c:996-1003 diverts it into the struct's `card_type_field`
   and `continue`s, so it never reaches effect_set_extra. Every reader here must
   therefore consult the field FIRST and only then the extras, exactly as
   draw.c:420 and compound.c's eff_card_type_any do. Reading only cmf_extra made
   every 「メンバーカード」 / 「ライブカード」 / 「エネルギーカード」 source filter a
   silent no-op: q242 (PL!HS-pb1-012-R) moved the energy card and the live card
   out of the waitroom alongside the members. */
static const char *cmf_card_type(const AbilityEffect *e){
    if(!e) return NULL;
    if(e->card_type_field[0]) return e->card_type_field;
    return rb_effect_extra(e, "card_type");
}
static int cmf_cmp(const char *op, int a, int b){
    if(!op||!*op) return a==b;
    if(!strcmp(op,">=")) return a>=b;
    if(!strcmp(op,"<=")) return a<=b;
    if(!strcmp(op,">"))  return a>b;
    if(!strcmp(op,"<"))  return a<b;
    if(!strcmp(op,"==")||!strcmp(op,"=")) return a==b;
    if(!strcmp(op,"!=")) return a!=b;
    return a==b;
}
static int cmf_has_heart(const Card *c, int hc){
    if(hc<0||hc>7) return 0;
    for(int k=0;k<c->n_hearts;k++) if(c->heart_color[k]==(uint8_t)hc) return 1;
    return 0;
}

/* ── Zone::from_str alias table ─────────────────────────────────────────
 *
 * placement.rs and mod.rs gate on `Zone::from_str(x) == Some(Zone::V)`, and
 * enums.rs:92-122 is a WIRE-NAME table in which several names fold onto one
 * variant: "energy" | "energy_zone" -> Energy, "waitroom" is its OWN variant
 * (not an alias of Discard), "success_live_zone" | "success_live_card_zone" ->
 * SuccessLiveZone, "under_member" | "under" -> UnderMember. The C has no Zone
 * enum, and the previous code compared raw strings, so an alias took the wrong
 * branch (most visibly: destination="energy_zone" never reached the
 * state_change=active counter bump, and dest="success_live_card_zone" was
 * special-cased by hand at each site instead of once, here). */
static int move_zone_is(const char *z, const char *variant) {
    if (!z || !variant) return 0;
    struct { const char *v; const char *names[5]; } T[] = {
        {"hand",          {"hand", NULL}},
        {"stage",         {"stage", NULL}},
        {"discard",       {"discard", NULL}},
        {"waitroom",      {"waitroom", NULL}},
        {"energy",        {"energy", "energy_zone", NULL}},
        {"deck",          {"deck", NULL}},
        {"deck_top",      {"deck_top", NULL}},
        {"deck_bottom",   {"deck_bottom", NULL}},
        {"energy_deck",   {"energy_deck", NULL}},
        {"live_card_zone",{"live_card_zone", NULL}},
        {"success_live_zone", {"success_live_zone", "success_live_card_zone", NULL}},
        {"success_zone",  {"success_zone", NULL}},
        {"empty_area",    {"empty_area", NULL}},
        {"same_area",     {"same_area", NULL}},
        {"under_member",  {"under_member", "under", NULL}},
        {"looked_at",     {"looked_at", NULL}},
        {"revealed_cards",{"revealed_cards", NULL}},
        {"selected_cards",{"selected_cards", NULL}},
        {NULL, {NULL}}
    };
    for (int i = 0; T[i].v; i++) {
        if (strcmp(T[i].v, variant)) continue;
        for (int k = 0; k < 5 && T[i].names[k]; k++)
            if (!strcmp(T[i].names[k], z)) return 1;
        return 0;
    }
    return 0;
}

/* ── CSV group lists (engine/src/core/card.rs:2007 `group_names_any`) ─────
 *
 * Rust models `group_names` as a Vec<String> and `group_name()` (card.rs:2446)
 * takes one entry. The C bytecode decoder flattens the whole list into ONE
 * comma-joined extra value (e.g. "Aqours,SaintSnow" — 24 decoded effects carry
 * such a value, see PL!S-bp5-004-R ab#0 and PL!HS-bp2-020-L ab#0), and
 * rb_card_matches_group_str (util.c:339) compares that whole string as ONE
 * exact token against the card's unit / group / name. No card is called
 * "Aqours,SaintSnow", so every multi-group filter matched NOTHING: the
 * candidate set came back empty, no prompt was raised, and the effect
 * silently no-opped.
 *
 * cost.c:163 already has the working split_csv twin for exactly this and
 * util.c:403 rb_card_matches_any_group is the working matcher. This is the
 * same split feeding the same matcher, applied on the move.c paths. */
static int move_split_csv(const char *s, char out[][64], int max){
    if(!s||!*s) return 0;
    int n=0; const char *p=s;
    while(*p && n<max){
        const char *comma=strchr(p,',');
        size_t len=comma?(size_t)(comma-p):strlen(p);
        if(len>=64) len=63;
        memcpy(out[n],p,len); out[n][len]='\0'; n++;
        if(!comma) break;
        p=comma+1;
    }
    return n;
}
/* Pass if the CSV is empty or the card matches ANY of its entries. */
static int move_card_matches_group_csv(int card_idx, const char *group_csv){
    if(!group_csv||!*group_csv) return 1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if(!groups) return 0;
#else
    char groups[16][64];
#endif
    int ng=move_split_csv(group_csv,groups,16);
    const char *names[16];
    for(int i=0;i<ng;i++) names[i]=groups[i];
    return rb_card_matches_any_group(card_idx,names,ng);
}
/* ── card_matches_filter: the ONE builder + the ONE matcher ───────────────
 * Rust has no function of this name. It is this port's own "does the printed
 * filter on this effect accept this card" predicate, used by
 * rb_move_looked_at_matches and by the revealed_cards / stage / waitroom source
 * scans below — a FOURTH hand-rolled walk over the same extras that
 * rb_effect_filter_subset (core/card.c, the twin of util.rs:1819-1884
 * CardFilter::from_effect) and rb_matching_ids (util.c local_filter_matches,
 * the twin of util.rs:1676-1688 CardFilter::matches) already own.
 *
 * It now READS every field it can from that one builder and runs that one
 * matcher. Each term the central pair still cannot carry is listed below with
 * the Rust line that says so; none of them re-implements a central term. */
static int card_matches_filter(int card_idx, AbilityEffect *e){
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return 0;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    rb_effect_filter_subset(e, &f);

    /* util.rs:1327-1332 — `current_blade_limit` is deliberately NOT a
       matches() term: Rust applies it after matches() via filter_current_blade,
       which needs the modifier table matches() has no access to. card.c:937
       fills has_blade_limit from the plain `blade_limit` key regardless, so it
       is switched off here instead of narrowing every looked-at card. */
    f.has_blade_limit = 0;
    /* util.rs:1833-1834 `characters` / `exclude_characters` are Vec<String> and
       matches() tests them with card_matches_characters (util.rs:1723-1731).
       RbCardFilter carries each as ONE comma-joined string and util.c:1356-1369
       wraps it as a single name, so a multi-name card could never match it;
       this path's own group-CSV reading is kept below instead. */
    f.has_characters = 0;
    f.has_exclude_characters = 0;
    /* util.rs:1821-1825 + check_group (util.rs:1484-1499) keep BOTH `group`
       (group_names.first()) and `groups` (the whole Vec) and accept a card
       matching ANY entry. RbCardFilter has no list member and util.c:1322 keeps
       only the first, so a paired list like 「μ's,μ's'」 would reject every card
       here. The list is decided below, over the whole CSV. */
    f.group[0] = '\0';
    f.has_group = 0;

    int one[1]; one[0] = card_idx;
    int out[1];
    if (rb_matching_ids(&f, one, 1, out, 1) != 1) return 0;

    const char *gn = rb_effect_extra(e, "group_names");
    if (gn && !move_card_matches_group_csv(card_idx, gn)) return 0;
    /* `name_fragments` is a different wire key from `card_names`: card.c:928-930
       builds name_fragments out of card_names only, so this spelling still has
       to be read straight off the effect. */
    const char *nf = rb_effect_extra(e,"name_fragments");
    if(nf){
        Card c; if(!rb_decode_card_by_index((uint32_t)card_idx,&c)) return 0;
        int m = c.name && strstr(c.name, nf); rb_free_card(&c);
        if(!m) return 0;
    }
    /* util.rs:1713-1722 — cost_limit_min / cost_limit_max are separate
       CardFilter fields (util.rs:1312-1314) that RbCardFilter does not carry
       and card.c never reads. */
    const char *clmin = rb_effect_extra(e,"cost_limit_min");
    if(clmin){
        int v=atoi(clmin); Card c; if(!rb_decode_card_by_index((uint32_t)card_idx,&c)) return 0;
        int ok=cmf_cmp(">=",(int)c.cost,v); rb_free_card(&c); if(!ok) return 0;
    }
    const char *clmax = rb_effect_extra(e,"cost_limit_max");
    if(clmax){
        int v=atoi(clmax); Card c; if(!rb_decode_card_by_index((uint32_t)card_idx,&c)) return 0;
        int ok=cmf_cmp("<=",(int)c.cost,v); rb_free_card(&c); if(!ok) return 0;
    }
/* card.c:912-921 reads the blade bound from `blade_limit` plus
       `original_blade_operator`/`original_value`, NOT from an
       `original_blade_limit` key, so this spelling still has to be read here. */
    const char *ob = rb_effect_extra(e,"original_blade_limit");
    if(ob){
        int v=atoi(ob); const char *op=rb_effect_extra(e,"original_blade_operator");
        Card c; if(!rb_decode_card_by_index((uint32_t)card_idx,&c)) return 0;
        int ok=cmf_cmp(op,(int)c.blade,v); rb_free_card(&c); if(!ok) return 0;
    }
    const char *hc = rb_effect_extra(e,"heart_color");
    if(hc){
        int col = (int)rb_parse_heart_color(hc);
        Card c; if(!rb_decode_card_by_index((uint32_t)card_idx,&c)) return 0;
        /* "any" is a FILTER sentinel, not a HeartColor: RB_HEART_ANY happens to
           be 10, which is also All, so keying the shortcut on the number made
           an `all` filter mean "any heart". Key it on the spelling. */
        int ok = (!strcmp(hc,"any") && c.n_hearts>0) || cmf_has_heart(&c, col);
        rb_free_card(&c); if(!ok) return 0;
    }
    const char *chars = rb_effect_extra(e,"characters");
    if(chars && !move_card_matches_group_csv(card_idx, chars)) return 0;
    const char *exch = rb_effect_extra(e,"exclude_characters");
    if(exch && move_card_matches_group_csv(card_idx, exch)) return 0;
/* util.rs:1818 / check_card_property (util.rs:1654-1673). card.c:908-911
       populates the member and util.c:42-46 reads it, both behind
       RB_CARD_FILTER_CARD_PROPERTY, which no build defines — so neither the
       builder nor the matcher carries it yet and the test stays here. It now
       goes through rb_check_card_property, the central helper, instead of a
       private three-case decode, which restores the `has_draw_icon` arm
       util.rs:1660 has and this copy was missing. */
    const char *cp = rb_effect_extra(e, "card_property");
    if(cp){
        const char *ng = rb_effect_extra(e, "negation");
        int neg = ng && !strcmp(ng,"true");
        Card c;
        const Card *card = rb_decode_card_by_index((uint32_t)card_idx,&c) ? &c : NULL;
        int passes = rb_check_card_property(cp, neg, card);
        if (card) rb_free_card(&c);
        if (!passes) return 0;
    }
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
}

/* ── drain_under_cards_to_energy_zone ── */
/* R6b: the old `find_and_remove_card` duplicate of move_port_remove_any is
   gone; physical zone removal is single-sourced in move_port_remove_any. */
/* `limit` = max cards to drain (Rust move_cards.rs:1523-1540 drain_limit:
 * the printed count caps the drain, `all` drains everything, -1 = everything).
 * The public rb_drain_under_cards_to_energy_zone keeps its old signature and
 * means "everything"; resolve_from_under_member passes the effect's own cap so
 * 「エネルギーカード1枚」 moves exactly one and the surplus stays under the
 * member (PL!N-bp8-001-P ab#1, Rust source.rs:1831-1838). */
static int drain_under_cards_to_energy_zone_limit(GameState *g, const char *target,
                                                  int stage_idx, int limit) {
    if (!g || stage_idx < 0 || stage_idx >= RB_STAGE_SIZE) return 0;
    int pl = 0;
    if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
    RbPlayer *P = &g->p[pl];
    int n = P->under_cards[stage_idx].n;
    int moved = 0;
    int kept = 0;
    for (int i = 0; i < n; i++) {
        int cid = P->under_cards[stage_idx].cards[i];
        if (limit >= 0 && moved >= limit) {
            P->under_cards[stage_idx].cards[kept++] = cid;
            continue;
        }
        if (rb_card_is_energy(cid)) {
            if (P->energy.n < RB_MAX_ZONE) P->energy.cards[P->energy.n++] = cid;
            rb_mods_set_orientation(&g->mods, cid, "wait");
        } else {
            if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = cid;
        }
        moved++;
    }
    P->under_cards[stage_idx].n = kept;
    rb_recalc_constants(g);
    return moved;
}

int rb_drain_under_cards_to_energy_zone(GameState *g, const char *target, int stage_idx) {
    return drain_under_cards_to_energy_zone_limit(g, target, stage_idx, -1);
}

/* ── under_member placement (Rule 4.5.5) ───────────────────────────────
 *
 * Two Rust steps that the C had collapsed into "the card disappears":
 *
 *   placement.rs:208-219  pos_to_use = the area of the ACTIVATING member,
 *                         else the vacated area, else the last
 *                         self.selection.moved_cards entry still on stage.
 *   util.rs:2341-2358     place_card_in_zone(Zone::UnderMember, pos_to_use):
 *                         that area if pos_to_use is Some, else
 *                         center -> left -> right, and — if the stage is
 *                         completely empty — the WAITROOM.
 *
 * rb_place_card_in_zone (util.c:836) has no under_member arm, and the
 * zone_bag() it dispatches through (util.c:797) returns NULL for the zone,
 * so every move_cards(destination="under_member") removed the card from its
 * source and then dropped it: under_cards stayed [0 0 0] for all three areas
 * and the card was in no zone at all. That is the confirmed "card vanishes
 * into no zone" class; this is the landing that was missing. */

int rb_move_under_member_pos(GameState *g, int pl) {
    if (!g) return -1;
    RbPlayer *P = &g->p[pl];
    int act = g->activating_card;
    if (act < 0) act = g->queue.resume_host;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[UNDER_POS] pl=%d act=%d host=%d stage=[%d %d %d]\n",
                pl, g->activating_card, g->queue.resume_host,
                P->stage[0], P->stage[1], P->stage[2]);
    /* placement.rs:210-215 — the activating card's own area wins. */
    if (act >= 0)
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == act) {
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[UNDER_POS] pl=%d act=%d host=%d area=%d (activating)\n",
                            pl, g->activating_card, g->queue.resume_host, i);
                return i;
            }
    /* placement.rs:216 — else the last recently-moved card still on stage. */
    for (int m = g->n_recently_moved - 1; m >= 0; m--)
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == g->recently_moved[m]) {
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[UNDER_POS] pl=%d act=%d host=%d area=%d (recently_moved=%d)\n",
                            pl, g->activating_card, g->queue.resume_host, i, g->recently_moved[m]);
                return i;
            }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[UNDER_POS] pl=%d act=%d host=%d area=-1 (fallback)\n",
                pl, g->activating_card, g->queue.resume_host);
    return -1;
}

int rb_move_place_card_under_member(GameState *g, int pl, int cid, int pos_to_use) {
    if (!g) return 0;
    RbPlayer *P = &g->p[pl];
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PLACE_UNDER] pl=%d cid=%d pos_to_use=%d stage=[%d %d %d] under=[%d %d %d]\n",
                pl, cid, pos_to_use,
                P->stage[0], P->stage[1], P->stage[2],
                P->under_cards[0].n, P->under_cards[1].n, P->under_cards[2].n);
    int target_idx = -1;
    if (pos_to_use >= 0 && pos_to_use < RB_STAGE_SIZE) target_idx = pos_to_use;
    /* util.rs:2344-2355 — vacated_stage_area, else center, left, right. */
    if (target_idx < 0 && P->stage[1] != RB_EMPTY_SLOT) target_idx = 1;
    if (target_idx < 0 && P->stage[0] != RB_EMPTY_SLOT) target_idx = 0;
    if (target_idx < 0 && P->stage[2] != RB_EMPTY_SLOT) target_idx = 2;
    /* util.rs:2352-2354 — an entirely empty stage takes the card to the
       waitroom; Rule 10.5.4's energy-deck case is place_energy_under_member_
       selected's own fallback, not this one. */
    if (target_idx < 0) { rb_waitroom_add(P, cid); return 1; }
    rb_stage_place_under_card(P, target_idx, cid);
    return 1;
}

/* ── remove_card_from_any_zone ── */
static void remove_card_from_any_zone(RbPlayer *P, int *last_vacated, int cid) {
    int i;
    for (i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == cid) {
        for (int k = i; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k + 1];
        P->hand.n--; return;
    }
    for (i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == cid) {
        for (int k = i; k < P->discard.n - 1; k++) P->discard.cards[k] = P->discard.cards[k + 1];
        P->discard.n--; return;
    }
    for (i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == cid) {
        P->stage[i] = -1; P->stage_wait[i] = 0;
        if (last_vacated) *last_vacated = i;
        return;
    }
    for (i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == cid) {
        rb_energy_remove_at(P, i); return;
    }
    for (i = 0; i < P->live.n; i++) if (P->live.cards[i] == cid) {
        for (int k = i; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
        P->live.n--; return;
    }
}

/* Rust locate_card / remove_one_from_physical_zones live in util.c as
   rb_card_in_any_physical_zone / rb_remove_card_from_physical_zones. */

/* ── player_mut helper ── */
static RbPlayer *mc_player_mut(GameState *g, int use_p2) {
    return use_p2 ? &g->p[1] : &g->p[0];
}

/* ── ring-buffer record movement ── */
static void mc_record_movement(GameState *g, int cid){
    if(cid < 0) return;
    if(g->n_recently_moved < RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++]=cid;
    else { for(int i=1;i<RB_MAX_RECENTLY_MOVED;i++) g->recently_moved[i-1]=g->recently_moved[i]; g->recently_moved[RB_MAX_RECENTLY_MOVED-1]=cid; }
}

/* ── resolve_cost_limit_reference ── */
int rb_move_resolve_cost_limit_reference(const GameState *g, const AbilityEffect *e) {
    if (!g || !e) return -1;
    const char *reference = rb_effect_extra(e, "cost_reference");
    if (!reference) {
        const char *cl = rb_effect_extra(e, "cost_limit");
        return cl ? atoi(cl) : -1;
    }
    const char *offset_str = rb_effect_extra(e, "cost_offset");
    int offset = offset_str ? atoi(offset_str) : 0;
    int referenced_id = -1;
    if (!strcmp(reference, "previous_moved_card")) {
        if (g->n_recently_moved > 0)
            referenced_id = g->recently_moved[g->n_recently_moved - 1];
    }
    if (referenced_id < 0) return -1;
    Card c;
    if (!rb_decode_card_by_index((uint32_t)referenced_id, &c)) return -1;
    int base_cost = (int)c.cost;
    rb_free_card(&c);
    int resolved = base_cost + offset;
    if (resolved < 0) resolved = 0;
    if (resolved > 255) resolved = 255;
    return resolved;
}

int rb_move_looked_at_matches(GameState *g, int cid, AbilityEffect *e) {
    if (!g || !e || cid < 0) return 0;
    if (e->card_type_field[0] && !rb_card_matches_type(cid, e->card_type_field)) return 0;
    /* The or_card_types answer is the type filter when the move node carries
       none (PL!-pb1-001-R): the looked pool holds the match plus every
       non-matching reveal, and the COUNTED move must take only the match.
       The remainder move (all=true) deliberately keeps taking everything. */
    {
        int is_all_move = e->count < 0;
        { const char *rb_xv = rb_effect_extra(e, "all"); if (rb_effect_has_extra(e, "all") && rb_xv &&
                (!strcmp(rb_xv, "true") || !strcmp(rb_xv, "1"))) is_all_move = 1; }
        const char *or_ans = rb_look_or_answer(g);
        if (!is_all_move && !e->card_type_field[0] && or_ans &&
            !card_matches_card_type_filter(cid, or_ans)) return 0;
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_COPY(AbilityEffect, filter_heap, e);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    AbilityEffect filter = *e;
#endif
    rb_effect_clear_extras_shallow(&filter);
    for (int i = 0; i < rb_effect_extra_count(e); i++) {
        const char *key = rb_effect_extra_key_at(e, i);
        if (key && (!strcmp(key, "cost_limit") || !strcmp(key, "cost_total") ||
                    !strcmp(key, "characters") || !strcmp(key, "exclude_characters"))) continue;
        rb_effect_append_extra_borrowed(&filter, key, rb_effect_extra_value_at(e, i));
    }
    if (!card_matches_filter(cid, &filter)) return 0;
    const char *chars = rb_effect_extra(e, "characters");
    if (chars && !rb_card_matches_characters(cid, &chars, 1)) return 0;
    const char *excluded = rb_effect_extra(e, "exclude_characters");
    if (excluded && rb_card_matches_characters(cid, &excluded, 1)) return 0;
    int limit = g->queue.resume_mode == 6 && g->queue.resume_eff == e ?
                g->queue.pending.cost_limit : rb_move_resolve_cost_limit_reference(g, e);
    const char *op = rb_effect_extra(e, "cost_limit_operator");
    if (!op) op = rb_effect_extra(e, "cost_operator");
    return limit < 0 || rb_card_matches_cost_limit(cid, limit, op ? op : "<=");
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── zone_label helper ── */
static const char *move_zone_label(const char *zone) {
    if (!zone) return "unknown";
    if (!strcmp(zone, "hand")) return "hand";
    if (!strcmp(zone, "discard")) return "the waiting room";
    if (!strcmp(zone, "deck")) return "deck";
    if (!strcmp(zone, "deck_top")) return "top of deck";
    if (!strcmp(zone, "deck_bottom")) return "bottom of deck";
    if (!strcmp(zone, "stage")) return "stage";
    if (!strcmp(zone, "energy")) return "energy";
    if (!strcmp(zone, "energy_deck")) return "energy deck";
    if (!strcmp(zone, "energy_zone")) return "energy zone";
    if (!strcmp(zone, "waitroom")) return "wait room";
    if (!strcmp(zone, "success_zone")) return "success zone";
    if (!strcmp(zone, "live_card_zone")) return "live card zone";
    if (!strcmp(zone, "under_member")) return "under this member";
    if (!strcmp(zone, "revealed_cards")) return "revealed cards";
    if (!strcmp(zone, "those_cards")) return "those cards";
    if (!strcmp(zone, "recently_moved")) return "recently moved";
    if (!strcmp(zone, "looked_at")) return "looked at";
    if (!strcmp(zone, "all_selected")) return "selected cards";
    return zone;
}

/* ── prompt_carry_resume_context ──
 * Port of the tail of Rust AbilityResolver::prompt_card_selection
 * (engine/src/ability/move_cards/selection.rs:31-49).
 *
 * The prompt is not self-contained: the ANSWER carries indices, and the answer
 * handler has to map them back through the SAME zone + filter the prompt was
 * built from, and then move them to the effect's destination. Rust parks all of
 * that on the Choice itself:
 *     .card_type(..) .cost_limit(..) .cost_total(..) .group(..)
 *     .characters(..) .target_player_id(..) .filtered_indices(..)
 *     .destination(effect.destination) .discard_remaining(..)       (:34-46)
 * and then `self.in_flight.execution_context =
 *      ExecutionContext::SingleEffect { effect_index: 0 }`              (:49)
 * so the resuming handler still knows WHICH effect asked.
 *
 * The C prompt carried only card_type / group_names / target, and parked a
 * resume context for `looked_at` ONLY. So a `hand` or `discard` SelectCard
 * answer arrived with:
 *   - no destination. `rb_resolver_handle_discard_selection` (choice.c:2271
 *     and :2315) resolves it as
 *     `resume_move_destination ? : pending.target ? : "hand"`, and
 *     `pending.target` holds the SEAT ("self" / "opponent"), never a zone, so
 *     the picked card was pushed into a zone literally named "self";
 *   - no cost_limit / cost_total / characters, so the answer could not re-apply
 *     the prompt's own filter;
 *   - no resume context, so `queue.resume_eff` stayed NULL and the
 *     `g->queue.resume_eff->destination` fallback those two lines already
 *     guard on could never fire, and the producing effect could not be re-read.
 * That is why only the looked_at family ever completed.
 *
 * `resume_mode` deliberately gets NO new value here. The C dispatch in
 * rb_resume_with_choice_indices_internal (choice.c:3205-3336) routes on it, and
 * every existing arm is a DIFFERENT Rust handler (look-resume, position
 * change, deferred body, optional gate, keep-shuffle, looked_at); minting an arm
 * for a zone that Rust answers in the generic SelectCard handler would be a
 * parallel architecture, not a port. `resume_eff` / `resume_actor` are the C
 * spelling of `ExecutionContext::SingleEffect { effect_index: 0 }` — the C
 * resume path already carries and reads them (choice.c:1677, :2273, :2317);
 * they simply have to be set for a hand / discard prompt as well. */
static void rb_move_prompt_carry_resume_context(GameState *g, int actor,
                                                const char *zone, AbilityEffect *e) {
    if (!g) return;
    if (e) {
        /* `.destination(effect.destination)` (selection.rs:45). RbChoice has no
           destination field, so the C slot for it is
           `queue.resume_move_destination`, which is what the answer handlers
           read (choice.c:2277, :2321). Rust's `Choice.destination` is an
           Option and is per-choice: absent means None, and
           execute_selected_cards_from_zone then falls back to "discard"
           (move_cards.rs:2573-2583). The C slot is a single sticky queue field
           shared with the live / success-replacement producers (live.c:1025,
           choice.c:2449), so it is written UNCONDITIONALLY here — leaving a
           previous prompt's value in place would give this choice a
           destination its own effect never named. */
        if (rb_effect_dest_str(e) && rb_effect_dest_str(e)[0])
            strncpy(g->queue.resume_move_destination, rb_effect_dest_str(e),
                    sizeof(g->queue.resume_move_destination) - 1);
        else
            g->queue.resume_move_destination[0] = '\0';
        /* The MoveCardsPosition execution context also carries state_change
           (placement.rs:141-147), and the answer path re-reads it after the
           effect tree may be gone: choice_effect_state_change (choice.c) reads
           resume_move_state first. Park it here while `e` is still alive, or a
           wait-state appearance prompt loses the wait. */
        {
            const char *sc = rb_effect_extra(e, "state_change");
            if (sc && sc[0])
                strncpy(g->queue.resume_move_state, sc,
                        sizeof(g->queue.resume_move_state) - 1);
        }
        /* placement_order=any_order (「好きな順番で」) must survive to the
           answer: the step's tree may be freed, and the order prompt is raised
           on the answer path. */
        {
            const char *po = rb_effect_extra(e, "placement_order");
            g->queue.resume_move_order_any = (po && !strcmp(po, "any_order")) ? 1 : 0;
            /* The discard-selection answer has no effect tree; stamp Rust's
               DeckOrderHint::of(effect) on the prompt itself (choice.c). The
               `any_number` exclusion matches the is_select_action cost path:
               picks accumulate and are written one at a time, so
               maybe_prompt_deck_order never sees taken.len() > 1. */
            rb_choice_set_discard_order_any(g,
                !strcmp(zone, "discard") && g->queue.resume_move_order_any &&
                !cmf_extra_true(e, "any_number"));
        }
        /* allow_occupied_stage (「既にメンバーがいるエリアにも登場できる」)
           needs the same carrier: the stage-slot prompt is raised from the
           ANSWER path (rb_move_execute_selected_cards_from_zone), which has no
           handle on the effect tree, so the flag has to be captured while the
           tree is still alive. */
        g->queue.resume_move_allow_occupied =
            cmf_extra_true(e, "allow_occupied_stage") ? 1 : 0;
        /* `.cost_limit(filter.cost_limit, effect.cost_limit_operator_any())` and
           `.cost_total(filter.cost_total, effect.cost_total_operator_any())`
           (selection.rs:35-36). */
        const char *cl = rb_effect_extra(e, "cost_limit");
        if (cl) {
            g->queue.pending.cost_limit = atoi(cl);
            const char *clo = rb_effect_extra(e, "cost_limit_operator");
            if (!clo) clo = rb_effect_extra(e, "cost_operator");
            if (clo)
                strncpy(g->queue.pending.cost_limit_op, clo,
                        sizeof(g->queue.pending.cost_limit_op) - 1);
        }
        const char *ct = rb_effect_extra(e, "cost_total");
        if (ct) {
            g->queue.pending.cost_total = atoi(ct);
            const char *cto = rb_effect_extra(e, "cost_total_operator");
            if (cto)
                strncpy(g->queue.pending.cost_total_op, cto,
                        sizeof(g->queue.pending.cost_total_op) - 1);
        }
        /* `.characters(filter.characters)` (selection.rs:38) — same
           comma-splitting idiom as cost.c:660-668. */
        const char *chars = rb_effect_extra(e, "characters");
        if (chars && chars[0] && g->queue.pending.n_characters == 0) {
            char cbuf[256];
            strncpy(cbuf, chars, sizeof(cbuf) - 1);
            cbuf[sizeof(cbuf) - 1] = '\0';
            char *tok = strtok(cbuf, ",");
            while (tok && g->queue.pending.n_characters < 16) {
                strncpy(g->queue.pending.characters[g->queue.pending.n_characters], tok,
                        sizeof(g->queue.pending.characters[0]) - 1);
                g->queue.pending.n_characters++;
                tok = strtok(NULL, ",");
            }
        }
    }
    /* `looked_at` keeps mode 6: that arm is rb_move_handle_select_cards_looked_at
       (choice.c:3205 -> move.c), the C twin of Rust's handle_looked_at_selection
       (choice.rs:1082). Every other zone this prompt is built for is answered by
       the generic SelectCard dispatch, which reads exactly the resume_eff /
       resume_actor / destination parked just above. */
    g->queue.resume_eff = e;
    g->queue.resume_actor = actor;
    if (!strcmp(zone, "looked_at")) g->queue.resume_mode = 6;
}

/* ── move_build_standard_zone_filter ───────────────────────────────────────
 * The filter assembly Rust's resolve_from_standard_zone does per SOURCE zone
 * (move_cards/mod.rs:1209-1274), factored out of
 * rb_move_take_cards_from_standard_zone so that the prompt itself can rebuild
 * the identical filter. Rust passes BOTH `filter` and `filtered_indices` into
 * `prompt_card_selection` (selection.rs:6-14), so the two are built from one
 * description of the source; before this helper existed only the caller's copy
 * existed, which is why the prompt could not fill filtered_indices itself. */
static void move_build_standard_zone_filter(GameState *g, const char *zone_name,
                                            const AbilityEffect *e, RbCardFilter *f) {
    memset(f, 0, sizeof *f);
    int is_discard = move_zone_is(zone_name, "discard");
    int is_hand    = move_zone_is(zone_name, "hand");
    int is_lcz     = move_zone_is(zone_name, "live_card_zone");
    int is_success = move_zone_is(zone_name, "success_live_zone");
    int is_energy  = move_zone_is(zone_name, "energy");
    /* mod.rs:1209-1274 — which optional filters are meaningful for THIS source.
     * A live-card-zone move is always a live card; an energy-zone move carries
     * no group or cost filter at all; only hand/discard can be narrowed by
     * name fragments or a total cost. */
    const char *ctype_raw = e ? cmf_card_type(e) : NULL;
    const char *gn_raw    = e ? rb_effect_extra(e, "group_names") : NULL;
    const char *frag_raw  = e ? rb_effect_extra(e, "name_fragments") : NULL;
    const char *ct_raw    = e ? rb_effect_extra(e, "cost_total") : NULL;
    const char *cto_raw   = e ? rb_effect_extra(e, "cost_total_operator") : NULL;
    const char *clo_raw   = e ? rb_effect_extra(e, "cost_limit_operator") : NULL;
    if (!clo_raw) clo_raw = e ? rb_effect_extra(e, "cost_operator") : NULL;
    const char *exch_raw  = e ? rb_effect_extra(e, "exclude_characters") : NULL;
    const char *cp_raw    = e ? rb_effect_extra(e, "card_property") : NULL;
    int from_hand_or_discard = is_hand || is_discard;
    int is_live_zone_move = is_lcz || (is_success && ctype_raw != NULL);
    (void)gn_raw;

    if (is_live_zone_move)       strncpy(f->card_type, "live_card", sizeof f->card_type - 1);
    else if (is_success)         f->card_type[0] = '\0';
    else if (ctype_raw && ctype_raw[0]) strncpy(f->card_type, ctype_raw, sizeof f->card_type - 1);
    /* mod.rs:1225-1229 — `group` is None whenever the effect carries its own
     * group_names, so nothing is written here; those names ride the `groups`
     * list instead (mod.rs:1266-1268) and are applied by
     * move_apply_effect_groups. Setting f->group from gn_raw under this guard
     * was dead code and the group filter ended up dropped entirely. */
    /* mod.rs:1266-1268 — effect.group_names_any() ALSO rides the `groups`
     * list when present, so a multi-group name list filters correctly. */
    int limit = rb_move_resolve_cost_limit_reference(g, e);
    if (!is_energy && limit >= 0) {
        f->has_cost_limit = 1; f->cost_limit = limit;
        if (clo_raw) strncpy(f->cost_op, clo_raw, sizeof f->cost_op - 1);
    }
    if (from_hand_or_discard && ct_raw) {
        f->has_cost_total = 1; f->cost_total = atoi(ct_raw);
        if (cto_raw) strncpy(f->cost_total_op, cto_raw, sizeof f->cost_total_op - 1);
    }
    if (from_hand_or_discard && frag_raw && frag_raw[0]) {
        /* CSV split into the fixed name_fragments array. */
#ifdef RB_PROFILE_TIGHT
        char buf[160];
#else
        char buf[256];
#endif
        strncpy(buf, frag_raw, sizeof buf - 1);
        buf[sizeof buf - 1] = '\0';
        char *tok = strtok(buf, ",");
        while (tok && f->n_name_fragments < 8) {
            strncpy(f->name_fragments[f->n_name_fragments], tok,
                    sizeof f->name_fragments[0] - 1);
            f->n_name_fragments++;
            tok = strtok(NULL, ",");
        }
    }
    /* move/mod.rs:223-255 resolve_name_fragments: `name_constraint: contains_all`
       from a REVEALED card means the fragments are the revealed cards' NAME
       PARTS (name_key split on '&'), not a literal string. The static filter
       builder (card.c:1188) stores the literal "contains_all", which matches
       nothing; Q236/Q237 (PL!HS-bp5-001-P ab#1) need the real names. */
    {
        const char *nc  = e ? rb_effect_extra(e, "name_constraint") : NULL;
        const char *ncs = e ? rb_effect_extra(e, "name_constraint_source") : NULL;
        if (nc && !strcmp(nc, "contains_all") && ncs && !strcmp(ncs, "revealed_card")) {
            int nf = 0;
            for (int pass = 0; pass < 2 && nf < 8; pass++) {
                const int *src = pass == 0 ? g->revealed_cost_cards : g->revealed_cards;
                int ns = pass == 0 ? g->n_revealed_cost_cards : g->n_revealed;
                for (int i = 0; i < ns && nf < 8; i++) {
                    Card cc;
                    if (!rb_decode_card_by_index((uint32_t)src[i], &cc)) continue;
#ifdef RB_PROFILE_TIGHT
                    char norm[128];
#else
                    char norm[512];
#endif
                    norm[0] = '\0';
                    if (cc.name) rb_card_normalize_name(cc.name, norm, sizeof norm);
                    rb_free_card(&cc);
                    char *p = norm;
                    while (p && *p && nf < 8) {
                        char *sep = strchr(p, '&');
                        if (sep) *sep = '\0';
                        snprintf(f->name_fragments[nf], sizeof f->name_fragments[nf],
                                 "%s", p);
                        nf++;
                        p = sep ? sep + 1 : NULL;
                    }
                }
            }
            if (nf > 0) f->n_name_fragments = nf;
        }
    }
    { const char *ch = e ? rb_effect_extra(e, "characters") : NULL;
      if (ch && ch[0]) { strncpy(f->characters, ch, sizeof f->characters - 1); f->has_characters = 1; } }
    if (exch_raw && exch_raw[0]) {
        strncpy(f->exclude_characters, exch_raw, sizeof f->exclude_characters - 1);
        f->has_exclude_characters = 1;
    }
    /* util.rs:1882 card_property_any() -> CardFilter.card_property. It used to
       be written into ability_filter, a DIFFERENT filter (an ability-trigger
       name), so the property was never checked: n_bp7_008's has_blade_heart
       negation offered all three waitroom members. */
    if (cp_raw && cp_raw[0]) strncpy(f->card_property, cp_raw, sizeof f->card_property - 1);
    f->negation = e && cmf_extra_true(e, "negation");
    const char *nht = e ? rb_effect_extra(e, "need_heart_total") : NULL;
    if (nht) { f->has_need_heart_total = 1; f->need_heart_total = atoi(nht); }
    const char *nho = e ? rb_effect_extra(e, "need_heart_operator") : NULL;
    if (nho) strncpy(f->need_heart_operator, nho, sizeof f->need_heart_operator - 1);
    const char *nhc = e ? rb_effect_extra(e, "need_heart_color") : NULL;
    if (nhc) strncpy(f->need_heart_color, nhc, sizeof f->need_heart_color - 1);
    f->has_filter = f->card_type[0] || f->has_group || f->has_cost_limit || f->has_cost_total ||
                    f->has_characters || f->has_exclude_characters || f->ability_filter[0] ||
                    f->n_name_fragments || f->has_need_heart_total || f->need_heart_color[0];
}

/* ── move_exclude_stage_groups ─────────────────────────────────────────────
 * Rust mod.rs:1290-1333 — `group_reference == "different_group_names"` on a
 * DISCARD source excludes every discard card whose group matches ANY stage
 * member's group (Q89/Q105/Q208). Rust puts that in the FILTER
 * (`filter.exclude_group_names`), so it is part of `matching_indices` and
 * therefore part of the `filtered_indices` Rust hands the prompt
 * (selection.rs:72 / :85). RbCardFilter has no exclude_group_names field, so
 * the C applies it as a post-pass over the candidate list — which means BOTH
 * the classifying caller and the prompt have to run it, or the two disagree
 * about what was offered. Skipped when the CONDITION already carries the same
 * reference (Mia option 1 — the condition does the counting, so excluding again
 * over-filters). Writes the distinct stage group names, returns their count. */
static int move_collect_stage_group_exclusions(GameState *g, int pl,
                                                const char *zone_name,
                                                const AbilityEffect *e,
                                                char out[][64], int max) {
    if (!g || !out || max <= 0) return 0;
    if (!e || !move_zone_is(zone_name, "discard")) return 0;
    const char *gref = rb_effect_extra(e, "group_reference");
    if (!gref || strcmp(gref, "different_group_names")) return 0;
    RbPlayer *P = &g->p[pl];
    int nsg = 0;
    for (int i = 0; i < RB_STAGE_SIZE && nsg < max; i++) {
        int cid = P->stage[i];
        if (cid < 0) continue;
        char cand[64];
        cand[0] = '\0';
        const char *grp = rb_card_group_name(cid);
        if (grp && grp[0]) {
            snprintf(cand, sizeof cand, "%s", grp);
        } else {
            static const char *known[] = {
                "Aqours", "Liella!", "Nijigasaki", "A-RISE",
                "Saint Snow", "Hasunosora", NULL};
            for (int k = 0; known[k]; k++)
                if (rb_card_matches_group_str(cid, known[k])) {
                    snprintf(cand, sizeof cand, "%s", known[k]);
                    break;
                }
        }
        if (!cand[0]) continue;
        int dup = 0;
        for (int k = 0; k < nsg; k++)
            if (!strcmp(out[k], cand)) { dup = 1; break; }
        if (!dup) {
            strncpy(out[nsg], cand, sizeof out[0] - 1);
            out[nsg][sizeof out[0] - 1] = '\0';
            nsg++;
        }
    }
    return nsg;
}

/* ── move_apply_effect_groups ──────────────────────────────────────────────
 * Rust mod.rs:1266-1268 — when the EFFECT carries group_names, they do NOT go
 * into `filter.group` (mod.rs:1225-1229 leaves that None when
 * has_effect_groups); they go into `filter.groups`, the LIST, and
 * `check_group` (util.rs:1495-1499) then requires the card to match ANY entry.
 *
 * RbCardFilter has no list field, and the old `has_group` assignment was
 * unreachable anyway: `has_effect_groups` is literally `gn_raw[0]`, so the
 * `!(has_effect_groups || ...) && gn_raw[0]` guard could only be true when
 * gn_raw was empty. The group filter was therefore DROPPED, not relocated —
 * while rb_move_prompt_card_selection still stamped `filter_group` on the
 * choice. The prompt therefore advertised group candidates while its candidate
 * list was unfiltered, and choice_discard_pick_legal (choice.c) then rejected
 * every offered card that did not belong to the group: measured as
 * [DISCARD_PICK_REJECTED] in tests/parity_mill_deck.log.
 *
 * Applied as a post-pass over the candidate list, exactly like Rust applies it
 * inside matching_indices, so the classifying producer and the prompt agree.
 * The CSV split + any-match matcher are the same ones card_matches_filter uses
 * (mod.rs:1267 passes the whole Vec, not just the first entry). */
static int move_apply_effect_groups(const int *cards, int *idxs, int n,
                                     const char *group_csv) {
    if (!group_csv || !group_csv[0] || n <= 0) return n;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if (!groups) return n;
#else
    char groups[16][64];
#endif
    int ng = move_split_csv(group_csv, groups, 16);
    if (ng <= 0) return n;
    const char *names[16];
    for (int i = 0; i < ng; i++) names[i] = groups[i];
    int w = 0;
    for (int i = 0; i < n; i++) {
        int idx = idxs[i];
        if (idx < 0 || idx >= RB_MAX_ZONE) continue;
        if (!rb_card_matches_any_group(cards[idx], names, ng)) continue;
        idxs[w++] = idx;
    }
    return w;
}

/* Drop every candidate whose card belongs to one of the excluded stage groups.
 * Returns the surviving count, preserving the input order. */
static int move_exclude_stage_groups(const int *cards, int *idxs, int n,
                                     char groups[][64], int nsg) {
    if (nsg <= 0) return n;
    int w = 0;
    for (int i = 0; i < n; i++) {
        int idx = idxs[i];
        int blocked = 0;
        for (int k = 0; k < nsg && !blocked; k++)
            if (idx >= 0 && rb_card_matches_group_str(cards[idx], groups[k])) blocked = 1;
        if (blocked) continue;
        idxs[w++] = idx;
    }
    return w;
}

/* ── move_build_stage_filter ───────────────────────────────────────────────
 * Rust mod.rs:1044-1071 assembles the filter for a STAGE source. It is a
 * different assembly from move_build_standard_zone_filter (cost_total is not
 * restricted to hand/discard here, and `exclude_self` exists), so it is its own
 * helper rather than a shared one — but both the classifying producer and the
 * prompt must use the SAME copy, exactly as selection.rs:6-14 hands Rust's
 * prompt the one filter the classification ran on. */
static void move_build_stage_filter(GameState *g, const AbilityEffect *e, RbCardFilter *f) {
    memset(f, 0, sizeof *f);
    const char *ctype = cmf_card_type(e);
    const char *gn = rb_effect_extra(e, "group_names");
    if (ctype) strncpy(f->card_type, ctype, sizeof f->card_type - 1);
    if (gn && gn[0]) { strncpy(f->group, gn, sizeof f->group - 1); f->has_group = 1; }
    const char *clo = rb_effect_extra(e, "cost_limit_operator");
    if (!clo) clo = rb_effect_extra(e, "cost_operator");
    int limit = rb_move_resolve_cost_limit_reference(g, e);
    if (limit >= 0) { f->has_cost_limit = 1; f->cost_limit = limit;
                      if (clo) strncpy(f->cost_op, clo, sizeof f->cost_op - 1); }
    const char *cto = rb_effect_extra(e, "cost_total");
    if (cto) { f->has_cost_total = 1; f->cost_total = atoi(cto); }
    const char *ctoo = rb_effect_extra(e, "cost_total_operator");
    if (ctoo) strncpy(f->cost_total_op, ctoo, sizeof f->cost_total_op - 1);
    const char *chars = rb_effect_extra(e, "characters");
    if (chars && chars[0]) { strncpy(f->characters, chars, sizeof f->characters - 1); f->has_characters = 1; }
    const char *exch = rb_effect_extra(e, "exclude_characters");
    if (exch && exch[0]) { strncpy(f->exclude_characters, exch, sizeof f->exclude_characters - 1); f->has_exclude_characters = 1; }
    const char *cp = rb_effect_extra(e, "card_property");
    if (cp) { strncpy(f->card_property, cp, sizeof f->card_property - 1); }
    f->negation = cmf_extra_true(e, "negation");
    if (e && cmf_extra_true(e, "exclude_self")) {
        f->has_exclude_self = 1; f->exclude_self_id = g->activating_card;
    }
    f->has_filter = f->has_group || f->has_cost_limit || f->has_cost_total ||
                   f->has_characters || f->has_exclude_characters ||
                   f->ability_filter[0] || f->has_exclude_self || (ctype && ctype[0]);
}

/* ── rb_move_prompt_fill_filtered ──────────────────────────────────────────
 * selection.rs:44 `.filtered_indices(filtered_indices)` — the candidate list
 * the prompt ADVERTISES, in OFFER order, so display index i addresses
 * filtered_indices[i]. map_choice_index (choice.c) reads exactly these two
 * fields; with them empty it is the IDENTITY, which means a pick the player
 * made against a filtered candidate list is read as a RAW ZONE position and
 * lands on an INELIGIBLE card.
 *
 * The list is rebuilt here from the same zone + the same filter assembly the
 * classifying producer used, so the prompt and the classification cannot drift.
 * Producers that already know their own candidate array (rb_move_take_cards_
 * standard_zone, rb_move_resolve_from_stage, rb_move_resolve_from_under_member)
 * overwrite this with their list, which is the same list by construction.
 *
 * Zones that are NOT player zones (looked_at, revealed_cards, those_cards,
 * selected_cards, recently_moved) are left untouched: rb_zone_cards returns 0
 * for them and their answers index the pool directly. */
static void rb_move_prompt_fill_filtered(GameState *g, int actor, const char *zone,
                                         const AbilityEffect *e) {
    if (!g || !zone) return;
    /* mod.rs:1046-1048 — a STAGE candidate index is a STAGE POSITION, and
     * rb_zone_cards compacts empty slots away, so the generic zone walk cannot
     * produce them. resolve_from_stage supplies that list itself. */
    if (move_zone_is(zone, "stage")) return;
    int pl = actor;
    if (e && e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    if (pl < 0 || pl > 1) pl = 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_2D(char, groups, 8, 64);
    if (!cards || !groups) return;
#else
    int cards[RB_MAX_ZONE];
    char groups[8][64];
#endif
    int n = rb_zone_cards(g, pl, zone, cards, RB_MAX_ZONE);
    if (n <= 0) return;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
    if (!f_heap) return;
#define f (*f_heap)
#else
    RbCardFilter f;
#endif
    move_build_standard_zone_filter(g, zone, e, &f);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, idxs, RB_MAX_ZONE);
    if (!idxs) return;
#else
    int idxs[RB_MAX_ZONE];
#endif
    int nf = rb_get_selection_indices_filter(cards, n, &f, cmf_is_self_target(e),
                                             g->activating_card, idxs, RB_MAX_ZONE);
    if (nf > RB_MAX_ZONE) nf = RB_MAX_ZONE;
    int nsg = move_collect_stage_group_exclusions(g, pl, zone, e, groups, 8);
    if (nsg > 0) nf = move_exclude_stage_groups(cards, idxs, nf, groups, nsg);
    { const char *gn = rb_effect_extra(e, "group_names");
      if (gn && gn[0]) nf = move_apply_effect_groups(cards, idxs, nf, gn); }
    if (nf <= 0) return;
    g->queue.pending.n_filtered_indices = nf;
    for (int i = 0; i < nf; i++) g->queue.pending.filtered_indices[i] = idxs[i];
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
}

/* ── prompt_card_selection ── */
void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                    int count, int can_skip, AbilityEffect *e) {
    /* Rust's ZoneId::from_str maps `energy` and `energy_zone` to the SAME
       Zone::Energy (enums.rs:98), and every answer dispatch in choice.c keys
       on the canonical "energy" spelling. The decoder can hand this prompt
       "energy_zone" (e.g. a cost whose source is the energy zone), and then
       the answer had no matching arm and the selected cards were dropped.
       Normalise at the one funnel that raises the prompt. */
    if (zone && !strcmp(zone, "energy_zone")) zone = "energy";
    const char *zlabel = move_zone_label(zone);
    const char *any_num_str = rb_effect_extra(e, "any_number");
    int any_number = any_num_str && (!strcmp(any_num_str, "true") || !strcmp(any_num_str, "1"));
    char desc[128];
    if (any_number)
        snprintf(desc, sizeof(desc), "Select any number of card(s) from %s", zlabel);
    else
        snprintf(desc, sizeof(desc), "Select %d card(s) from %s", count, zlabel);
    const char *card_type = cmf_card_type(e);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, zone, card_type, count, can_skip, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_description(&g->queue.pending, desc);
    const char *group = rb_effect_extra(e, "group_names");
    if (group && *group) {
        /* filter.rs:650-653 -- CardFilter.group is `group_names.first()`,
           never the whole CSV. Storing the CSV made the answer-path matcher
           (choice_discard_pick_legal -> rb_card_matches_group_str, which
           splits on '&' only) reject every card of a multi-group clause:
           int_gaps a1's PL!S-bp5-023-L lists ['Aqours','Saint Snow'], the
           take matched the Aqours live, and the answered pick was thrown
           away as "fails the prompt's filter". */
        const char *comma = strchr(group, ',');
        size_t glen = comma ? (size_t)(comma - group) : strlen(group);
        if (glen >= sizeof(g->queue.pending.filter_group))
            glen = sizeof(g->queue.pending.filter_group) - 1;
        memcpy(g->queue.pending.filter_group, group, glen);
        g->queue.pending.filter_group[glen] = '\0';
    }
    /* The `e &&` here is the same NULL contract as cmf_extra's, and this is the
     * SECOND way a NULL effect faulted on this path. `rb_move_take_cards_from_
     * standard_zone` is written to tolerate a NULL effect throughout, and when
     * the source zone holds more cards than were asked for it ends up here
     * (outcome "Prompt"); this bare `e->target` then dereferenced NULL for the
     * hand / energy / live_card_zone cases, where line 1380's discard branch is
     * not taken. cmf_extra above is now guarded, so this line was the only
     * remaining fault. The two prompt helpers called below
     * (rb_move_prompt_carry_resume_context, rb_move_prompt_fill_filtered)
     * already guard, which is why the defect sits here and not there. */
    if (e && e->target) {
        strncpy(g->queue.pending.target, e->target, sizeof(g->queue.pending.target) - 1);
        strncpy(g->queue.pending.target_player_id, e->target, sizeof(g->queue.pending.target_player_id) - 1);
        /* rb_emit_choice paused (and stamped the seat) BEFORE the target was
           copied onto the choice, so the pause saw no target and defaulted the
           seat to the ability's master. Rust builds the whole choice first --
           queue.rs:329's `choice_player_id.is_some()` guard then sees the
           execute_choice stamp. Re-stamp from the enriched choice: the
           opponent-arm discard of a target="both" move must be answered by the
           opponent (real_card_phase_walkthrough_and_ability_suite_test.rs:
           150-178 asserts p1 then p2). */
        extern void rb_queue_restamp_choice_seat(GameState *g);
        rb_queue_restamp_choice_seat(g);
    }
    rb_move_prompt_carry_resume_context(g, actor, zone, e);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
    rb_move_prompt_fill_filtered(g, actor, zone, e);
}

/* ── optional_gate_source ── */
int rb_move_optional_gate_source(const char *zone_str) {
    if (!zone_str) return 0;
    /* Rust tests `ZoneId::from_str(source)` against Energy/EnergyDeck/Deck*
       (move/selection.rs:245-250), and enums.rs:98 spells the energy alias
       `"energy" | "energy_zone" => Energy`. The C compared raw strings and had
       only "energy", so every cost written as `energy_zone` took the ungated
       payment path: the player was never offered the 「〜してもよい」 choice. */
    return (!strcmp(zone_str, "deck") || !strcmp(zone_str, "deck_top") ||
            !strcmp(zone_str, "deck_bottom") || !strcmp(zone_str, "energy_deck") ||
            !strcmp(zone_str, "energy") || !strcmp(zone_str, "energy_zone")) ? 1 : 0;
}

/* ── gate_optional_source ── */
int rb_move_gate_optional_source(GameState *g, int actor, const AbilityEffect *e,
                                  const char *zone_str, int count) {
    if (!g || !e || !zone_str) return 0;
    if (!e->is_optional) return 0;
    if (!rb_move_optional_gate_source(zone_str)) return 0;
    /* Park the accepted move so the pay/skip answer can run it: Rust parks the
       remaining actions in the entry's pending_actions and resume_pending_actions
       re-executes the move, whose gate is then skipped because the entry carries
       the answer (move/selection.rs:236-240 `decided`). The C's pay/skip handler
       is rb_handle_optional_cost_payment, and for a gate raised by the EFFECT
       rb_entry_cost() is NULL (no printed cost), so the only carrier it can read
       is the parked slot (cost.c:2512-2520) -- the same mechanism the energy arm
       at move.c:1859-1872 already uses. Without it, answering "pay" left
       [OPT_PAY] action=(null) and the move never ran (PL!HS-pb1-027-L milled 0
       where Rust mills 4). */
    {
        extern void rb_park_optional_cost(GameState *g, const AbilityEffect *cost);
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, committed_heap, e);
        if (!committed_heap) return 0;
#define committed (*committed_heap)
#else
        AbilityEffect committed = *e;
#endif
        committed.is_optional = 0;
        static const char k_false[] = "false";
        { int opt_slot = rb_effect_extra_slot(&committed, "optional");
          if (opt_slot >= 0) rb_effect_set_extra_value_borrowed(&committed, opt_slot, k_false); }
        rb_park_optional_cost(g, &committed);
#ifdef RB_PROFILE_TIGHT
#undef committed
#endif
    }
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, count > 0 ? count : 1, 1, "pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
    return 1;
}

/* ── resolve_from_deck ── */
int rb_move_resolve_from_deck(GameState *g, int actor, const AbilityEffect *e,
                               RbMoveCause cause, int use_p2, int count,
                               const char *card_type_filter, const char *group_name,
                               int *out_ids, int max) {
    if (!g || count <= 0 || !out_ids) return 0;
    if (rb_move_gate_optional_source(g, actor, e, "deck", count)) return 0;
    RbPlayer *P = mc_player_mut(g, use_p2);
    int drawn = 0;
    int attempts = 0;
    int remaining = count;
    /* move/source.rs:766-770: depletion is tracked only when the cards leave to
       the waitroom/discard, and it arms the post-enqueue refresh (event_bus.rs:
       854-870) that shuffles the waitroom back BEFORE the queued autos resolve.
       Rust writes the flag only from the EFFECT move resolver; the C cost path
       reuses this same function (both through rb_pay_cost and through the
       inline activation wrapper's effect-executed cost child), so `cause`
       carries that distinction explicitly instead of guessing from stack depth.
       Without the exclusion a paid cost was shuffled back into the deck by the
       next auto scan (measured: parity_blades2 / parity_per_card hazuki
       deck-top-3 cost lost all three cards). */
    int track_depletion = cause == RB_MOVE_CAUSE_EFFECT && e && rb_effect_dest_str(e) &&
        (!strcmp(rb_effect_dest_str(e), "discard") || !strcmp(rb_effect_dest_str(e), "waitroom"));
    int deck_emptied = 0;
    /* The C main deck is TOP-INDEX-0 (it mirrors Rust `main_deck.cards`, where
       `insert(0, x)` is put_on_deck_top), so Rust's `MainDeck::draw()` —
       `self.cards.remove(0)`, zones.rs:811-820 — is a removal from INDEX 0, not
       from the end.  This loop used to take `cards[--deck.n]`, i.e. the BOTTOM,
       which silently turned every "from the top of the deck" effect into a
       bottom mill.  Rejects go back with `cards.push(card)`, which
       is likewise the BOTTOM (append), not index 0. */
    /* Rule 4.8.3: moving several cards out of the main deck is done one card
       at a time (this loop), so each take sees the order the previous take
       left behind. */
    while (remaining > 0 && attempts < count + P->deck.n + 10) {
        /* Q104 / Rule 10.2.1: deck empty mid-draw -> flush the already-taken
           cards into the waitroom, refresh, and continue (mod.rs:902-906). */
        if (P->deck.n == 0 && P->discard.n > 0) {
            for (int k = 0; k < drawn && P->discard.n < RB_MAX_ZONE; k++)
                P->discard.cards[P->discard.n++] = out_ids[k];
            drawn = 0;
            rb_shuffle(P->discard.cards, P->discard.n);
            for (int k = 0; k < P->discard.n && P->deck.n < RB_MAX_ZONE; k++)
                P->deck.cards[P->deck.n++] = P->discard.cards[k];
            P->discard.n = 0;
            P->deck_refreshed_this_turn = 1;
            rb_deck_refresh_mark_pending((int)(P - g->p));
        }
        if (P->deck.n == 0) break;
        int cid = P->deck.cards[0];
        for (int k = 1; k < P->deck.n; k++) P->deck.cards[k - 1] = P->deck.cards[k];
        P->deck.n--;
        attempts++;
        if (card_type_filter && !rb_card_matches_type(cid, card_type_filter)) {
            if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = cid;
            continue;
        }
        if (group_name && !rb_card_matches_group_str(cid, group_name)) {
            if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = cid;
            continue;
        }
        if (drawn < max) out_ids[drawn++] = cid;
        if (track_depletion && P->deck.n == 0) deck_emptied = 1;
        remaining--;
    }
    if (deck_emptied) g->deck_emptied_by_effect = use_p2 ? 2 : 1;
    return drawn;
}

/* ── resolve_from_deck_bottom ── */
int rb_move_resolve_from_deck_bottom(GameState *g, int actor, const AbilityEffect *e,
                                      RbMoveCause cause, int use_p2,
                                      int count, const char *card_type_filter,
                                      const char *group_name, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* move/source.rs:826 -- `if self.gate_optional_source(gs, c, ZoneId::DeckBottom)
       { return Ok(None); }`: the 「〜してもよい」 pay/skip gate comes BEFORE the
       take, exactly as it does for the deck source (move.c:1216) and the energy
       deck (move.c:1961). Without it an optional deck-bottom move executed
       unconditionally and its 「そうした場合」 follow-up always ran
       (parity_characterization_extra §A mari_skip_optional). */
    if (rb_move_gate_optional_source(g, actor, e, "deck_bottom", count)) return 0;
    int pl = use_p2 ? 1 : 0;
    RbPlayer *P = &g->p[pl];
    int n = 0;
    /* move/source.rs:852-856: the same depletion tracking as the deck-top path
       (and the same explicit EFFECT-only cause). */
    int track_depletion = cause == RB_MOVE_CAUSE_EFFECT && e && rb_effect_dest_str(e) &&
        (!strcmp(rb_effect_dest_str(e), "discard") || !strcmp(rb_effect_dest_str(e), "waitroom"));
    int deck_emptied = 0;
    /* Rule 4.8.3: several cards off the main deck move one at a time. */
    while (n < count) {
        /* Q267 / Rule 10.2.1 (move/source.rs:867-869): a deck-bottom draw from an
           EMPTY deck refreshes from the waitroom first, then continues. */
        /* Q332: without this refresh a deck-bottom mill drew nothing from an
           empty deck -- resolve as much as possible. */
        if (P->deck.n == 0 && P->discard.n > 0) rb_player_refresh(g, pl);
        if (P->deck.n == 0) break;
        int card = P->deck.cards[P->deck.n - 1];
        P->deck.n--;
        if (card_type_filter && !rb_card_matches_type(card, card_type_filter)) continue;
        if (group_name && !rb_card_matches_group_str(card, group_name)) continue;
        if (n < max) out_ids[n++] = card;
        if (track_depletion && P->deck.n == 0) deck_emptied = 1;
    }
    if (deck_emptied) g->deck_emptied_by_effect = use_p2 ? 2 : 1;
    return n;
}

/* ── resolve_from_energy_deck ── */
int rb_move_resolve_from_energy_deck(GameState *g, int pl, int count, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    RbPlayer *P = &g->p[pl];
    int n = 0;
    /* Rule 4.9.3: several cards out of the energy deck move one at a time. */
    while (n < count && P->energy_deck.n > 0) {
        int card = P->energy_deck.cards[0];
        for (int i = 0; i < P->energy_deck.n - 1; i++) P->energy_deck.cards[i] = P->energy_deck.cards[i + 1];
        P->energy_deck.n--;
        if (n < max) out_ids[n++] = card;
    }
    return n;
}

/* ── resolve_from_stage ────────────────────────────────────────────────────
 * Rust mod.rs:1007-1140. The previous C body walked the three stage slots,
 * nulled the matching ones and returned: it never recycled the departing
 * member's under-cards, never set last_vacated_stage_area, had no is_self_cost
 * arm at all, and could never raise a prompt. The missing recycling is the
 * measured "Q139: 2 under-cards follow kasumi to LeftSide (got 0 expected 2)"
 * / "Center keeps no under-cards afterwards (got 2 expected 0)"
 * (parity_under_member.log:25-26) and "the displaced member's under-energy
 * returns to the energy deck (got 0 expected 2)" (:141); the missing prompt is
 * "PROMPT CONTROL: exactly one member should be selected (got -1 expected 1)"
 * (:444). */
int rb_move_resolve_from_stage(GameState *g, int actor, AbilityEffect *e, int use_p2,
                               int count, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* mod.rs:1014-1019 — the player is p2 iff use_p2, else p1. The C used
     * `use_p2 ? 1 : actor`, which read p1's stage whenever a p2-led
     * activation resolved against its own stage. */
    int pl = use_p2 ? 1 : 0;
    if (pl < 0 || pl > 1) pl = 0;
    RbPlayer *P = &g->p[pl];
    const char *destination = e && rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "";

    /* mod.rs:1021-1042 — the is_self_cost arm: the ACTIVATING member itself is
     * the card being paid, so its area is published as last_vacated_stage_area
     * (which every later placement step reads) and the member leaves with its
     * under-cards recycled. `same_area` does NOT remove it (mod.rs:1035-1038)
     * — the destination repositions it in place instead. */
    /* Rule 10.5.3-10.5.4: a member that leaves the stage leaves its
       under-cards behind -- member under-cards go to the waitroom, energy
       under-cards to the energy deck (rb_player_remove_member_from_stage_
       with_recycling). */
    if (e && cmf_extra_true(e, "self_cost")) {
        int act = g->activating_card;
        int idx = -1;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == act) { idx = i; break; }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[SELF_COST] act=%d idx=%d stage=[%d %d %d] dest='%s'\n",
                    act, idx, P->stage[0], P->stage[1], P->stage[2], destination);
        if (idx < 0) return -1;  /* Err("Activating card not found at stage") */
        g->baton_last_vacated_area[pl] = idx;
        if (strcmp(destination, "same_area") != 0) {
            int cid = rb_player_remove_member_from_stage_with_recycling(g, pl, idx);
            if (cid >= 0 && max > 0) out_ids[0] = cid;
            return cid >= 0 ? 1 : 0;
        }
        int cid = P->stage[idx];
        if (max > 0) out_ids[0] = cid;
        return 1;
    }

    /* mod.rs:1044-1071 — build the filter, then resolve the selection over the
     * RAW stage array (Rust indexes `&player.stage.stage`, so a returned index
     * IS a stage position, which is what the answer handler reads back). */
#ifdef RB_PROFILE_TIGHT
    RbCardFilter *fp = (RbCardFilter *)malloc(sizeof(*fp));
    if (!fp) return 0;
#else
    RbCardFilter f_local;
    RbCardFilter *fp = &f_local;
#endif
    move_build_stage_filter(g, e, fp);

    int stage_ids[RB_STAGE_SIZE];
    for (int i = 0; i < RB_STAGE_SIZE; i++) stage_ids[i] = P->stage[i];
    int idxs[RB_STAGE_SIZE];
    int mn = rb_get_selection_indices_filter(stage_ids, RB_STAGE_SIZE, fp,
                                             cmf_is_self_target(e),
                                             g->activating_card, idxs, RB_STAGE_SIZE);
#ifdef RB_PROFILE_TIGHT
    free(fp);
#endif
    int is_all = e && cmf_extra_true(e, "all");
    int outcome = rb_classify_selection(idxs, mn, count < 0 ? 0 : count, is_all);

    if (outcome == 1) {
        /* mod.rs:1073-1102 — take in REVERSE index order and publish the area
         * of the LAST removal as last_vacated_stage_area (`vacated = Some(...)`
         * inside the loop over `.rev()`). */
        int n = 0;
        int vacated = -1;
        /* Rule 10.5.3-10.5.4 -- the same under-card recycling applies to
           every member taken here. */
        for (int i = mn - 1; i >= 0; i--) {
            int si = idxs[i];
            if (si < 0 || si >= RB_STAGE_SIZE) continue;
            int cid = rb_player_remove_member_from_stage_with_recycling(g, pl, si);
            if (cid >= 0) {
                vacated = si;
                if (n < max) out_ids[n++] = cid;
            }
        }
        g->baton_last_vacated_area[pl] = vacated;
        return n;
    }
    if (outcome == 2) {
        /* mod.rs:1104-1136 — 「最大で」 optional stage moves MUST be declinable
         * (mod.rs:1128-1130), and the offered list is the stage POSITIONS that
         * pass the filter. */
        rb_move_prompt_card_selection(g, actor, "stage", count,
                                      e && e->is_optional, e);
        /* The prompt deliberately does NOT fill filtered_indices for a STAGE
         * zone (its candidate indices are stage POSITIONS, which rb_zone_cards
         * cannot produce), so this list is written here. The guard used to be
         * `!rb_has_pending_choice(g)`, which is inverted: the line above HAS
         * just raised the prompt, so the condition was always false and the
         * stage prompt advertised no candidates at all. */
        if (rb_has_pending_choice(g) && mn > 0) {
            g->queue.pending.n_filtered_indices = mn > RB_STAGE_SIZE ? RB_STAGE_SIZE : mn;
            for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
                g->queue.pending.filtered_indices[i] = idxs[i];
        }
        return 0;
    }
    /* mod.rs:1137 — SelectionOutcome::Skip */
    return 0;
}

/* ── resolve_from_recently_moved ── */
int rb_move_resolve_from_recently_moved(GameState *g, int use_p2,
                                         const char *card_type_filter,
                                         const char *group_name,
                                         int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    int pl = use_p2 ? 1 : 0;
    RbPlayer *P = &g->p[pl];
    int n = 0;
    for (int i = 0; i < g->n_recently_moved && n < max; i++) {
        int cid = g->recently_moved[i];
        if (card_type_filter && !rb_card_matches_type(cid, card_type_filter)) continue;
        if (group_name && !rb_card_matches_group_str(cid, group_name)) continue;
        out_ids[n++] = cid;
    }
    for (int i = 0; i < n; i++) {
        int last_vacated = -1;
        remove_card_from_any_zone(P, &last_vacated, out_ids[i]);
        if (last_vacated >= 0)
            g->baton_last_vacated_area[pl] = last_vacated;
    }
    /* mod.rs:497-498 — "Card left any zone → full zone-exit cleanup (rule
     * 4.1.4)": gs.on_cards_left_zones(&cards). Without it a baton-touched /
     * cost-paid card kept its runtime-gained abilities into the new zone. */
    for (int i = 0; i < n; i++) rb_on_cards_left_zones(g, out_ids[i]);
    if (n > 0) rb_recalc_constants(g);
    return n;
}

/* ── resolve_from_looked_at ── */
int rb_move_resolve_from_looked_at(GameState *g, int use_p2, int *out_ids, int max, int *out_count) {
    if (!g || !out_ids || !out_count || max <= 0) return -1;
    *out_count = 0;
    int pl = use_p2 ? 1 : 0;
    int ids[RB_MAX_ZONE];
    int n = rb_looked_at_pool(g, pl, ids, RB_MAX_ZONE);
    for (int i = 0; i < n && *out_count < max; i++)
        if (rb_look_remove(g, pl, ids[i])) out_ids[(*out_count)++] = ids[i];
    return 0;
}

/* ── resolve_from_under_member ──
   Rust: engine/src/ability/move_cards.rs:1469-1580 (AbilityResolver::resolve_from_under_member).
   Collects the stage slots whose under-cards contain at least one energy card; drains
   the only candidate straight to the energy zone, or presents the stage SelectCard
   choice when several slots qualify (or the effect is optional, so a single candidate
   must still be skippable). */
int rb_move_resolve_from_under_member(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                       int count, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* `use_p2` is the ABSOLUTE seat flag (move.c:568). */
    int pl = use_p2 ? 1 : 0;
    RbPlayer *P = &g->p[pl];
    const char *target = (e && e->target && e->target[0]) ? e->target : "self";
    int is_optional = e && e->is_optional;

    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[UNDER_SEL] n_sel=%d sel_owner=%d first=%d\n",
                g->n_selected_cards, g->queue.sel_owner,
                g->n_selected_cards > 0 ? g->selected_cards[0] : -1);
    if (g->n_selected_cards > 0) {
        /* source.rs:1841-1865 -- SECOND call, resumed after the player chose a
           stage member: the selection names the host, drain it. The C had no
           such branch, so the answer was ignored and the prompt repeated. */
        int selected_member = g->selected_cards[0];
        int idx = -1;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == selected_member) { idx = i; break; }
        g->n_selected_cards = 0;
        if (idx < 0) return 0;
        int limit = -1;
        if (e && !cmf_extra_true(e, "all")) {
            int c = e->count;
            if (c <= 0) c = 1;
            limit = c;
        }
        /* Same contract as the non-prompt tail below: when returning n > 0,
         * out_ids[0..n-1] must be WRITTEN and each moved card recorded. This
         * resumed branch used to return the drain count with out_ids untouched,
         * so rb_move_execute_move_cards_ported read uninitialised ids[i] into
         * moved[] / finalize_card_movement (P3.0: l_burn_1under_10 failed when
         * RbChoice grew by >=20 B and flipped with auto-var-init=zero). */
        int n_to_move = P->under_cards[idx].n;
        if (limit >= 0 && limit < n_to_move) n_to_move = limit;
        if (n_to_move > max) n_to_move = max;
        if (n_to_move > RB_MAX_ZONE) n_to_move = RB_MAX_ZONE;
        int moved_ids[RB_MAX_ZONE];
        for (int k = 0; k < n_to_move; k++)
            moved_ids[k] = P->under_cards[idx].cards[k];
        if (drain_under_cards_to_energy_zone_limit(
                g, pl == 0 ? "player1" : "player2", idx, limit) <= 0)
            return 0;
        for (int k = 0; k < n_to_move; k++) {
            out_ids[k] = moved_ids[k];
            mc_record_movement(g, moved_ids[k]);
        }
        return n_to_move;
    }

    int candidates[RB_STAGE_SIZE];
    int n_cand = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++) {
        RbBag *under = &P->under_cards[i];
        if (under->n == 0) continue;
        int has_energy = 0;
        for (int k = 0; k < under->n; k++)
            if (rb_card_is_energy(under->cards[k])) { has_energy = 1; break; }
        if (has_energy) candidates[n_cand++] = i;
    }
    if (n_cand == 0) return 0;

    int chosen = -1;
    if (n_cand == 1 && !is_optional) {
        chosen = candidates[0];
    } else {
        /* 「Choose a member whose under energies to move」 — same Choice shape as the
           under-member host prompt in place_card_with_stage_choice. */
        rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage", "member_card",
                       1, is_optional, NULL);
        rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_description(&g->queue.pending,
                                  "Choose a member whose under energies to move");
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        g->queue.pending.n_filtered_indices = n_cand;
        for (int i = 0; i < n_cand; i++) g->queue.pending.filtered_indices[i] = candidates[i];
        strncpy(g->queue.pending.target_player_id, target,
                sizeof(g->queue.pending.target_player_id) - 1);
        /* NOT resume_mode = 1. That slot is the POSITION-answer arm
           (choice.c:7057 reads the answer as a position / deck_top_or_bottom);
           a plain SelectCard host pick sent there is silently dropped: the
           answer never reaches the stage handler, so the selection pool stays
           empty and rb_move_resolve_from_under_member's g->n_selected_cards > 0
           arm (source.rs:1841-1865) can never run. Measured: PL!N-bp7-029-L
           Burn!! moved 0 under-cards and never scored. The generic mode-0 arm
           routes by choice kind to rb_resolver_handle_select_card, which
           records and publishes the pick -- the same route the sibling
           under-member host prompt uses (move.c:2710-2716). */
        g->queue.resume_mode = 0;
        g->queue.resume_actor = actor;
        g->queue.resume_draw_target = pl;
        /* The pick has to re-enter this function (source.rs:1841-1865, the
           n_selected_cards branch above). Rust gets that for free: the
           target-selection producer parks the effect with target_count
           removed in the entry's pending_actions (target.rs:347-352), and
           resume_pending_actions re-runs it BEFORE the conditional's finish
           clone. The C's conditional_on_result parks only its `finish`
           (primary stripped, compound.c:844-882), so without this the answer
           re-evaluated the result condition and the under-cards were never
           drained: MEASURED PL!N-bp7-029-L Burn!! moved 0 under-cards and
           never scored, while Rust live_success_under_member_count_score_test
           .rs:70-90 moves them. target_selection_eff is the C's saved-effect
           slot and its answer arm runs only on a NON-empty answer
           (choice.c:7515), which is the same shape as a Rust skip dropping
           the parked action. */
        g->queue.target_selection_eff = rb_effect_deep_clone(e);
        return 0;
    }
    if (chosen < 0) return 0;

    int moved[RB_MAX_ZONE];
    int n_moved = 0;
    RbBag *under = &P->under_cards[chosen];
    for (int k = 0; k < under->n && n_moved < RB_MAX_ZONE; k++)
        moved[n_moved++] = under->cards[k];
    /* Rust source.rs:1828-1838 -- 「すべてのエネルギーカード」 drains
       everything; a fixed count (「エネルギーカード1枚」) caps it. */
    int limit = -1;
    if (e && !cmf_extra_true(e, "all")) {
        /* The printed count (source.rs:1834 `count_or(energy_count_any()
           .unwrap_or(1))`); the C effect struct carries the decoded count. */
        int c = e->count;
        if (c <= 0) c = 1;
        limit = c;
    }
    /* Resolve explicitly: "self" maps to player 1 in this port, so name `pl` directly. */
    if (drain_under_cards_to_energy_zone_limit(g, pl == 0 ? "player1" : "player2",
                                               chosen, limit) <= 0)
        return 0;
    int n_out = 0;
    for (int i = 0; i < n_moved && n_out < max; i++) {
        out_ids[n_out] = moved[i];
        mc_record_movement(g, moved[i]);
        n_out++;
    }
    return n_out;
}

/* ── prompt_card_selection_with_filtered ─────────────────────────────────────
 * Rust take_cards_from_standard_zone (move_cards/selection.rs:66-87) builds
 * `filtered_indices` from the zone and the filter ONCE, classifies with that
 * same list, and hands it to prompt_card_selection (:85
 * `.filtered_indices(filtered_indices)`). A returned index is therefore an index
 * into the candidate list the player was SHOWN, and the answer maps it back
 * through `ctx.mfi` (choice.rs:51-55, applied at :1172
 * `let mapped_indices = ctx.mfi(&ctx.indices)`) — the C equivalent is
 * map_choice_index (choice.c:944-950), which reads
 * `queue.pending.filtered_indices` / `n_filtered_indices`.
 *
 * The C prompt never received that list, so map_choice_index was the identity
 * and every answer was read as a RAW ZONE index. That is only accidentally
 * right when all of the zone's cards match the filter: under a card_type /
 * group_names filter that rejects cards, the player picks from the displayed
 * candidate list and the engine would lift the wrong card. rb_move_prompt_
 * fill_filtered, called from inside rb_move_prompt_card_selection itself, now
 * rebuilds that same list for every prompt in this file, from the same zone and
 * the same filter assembly; the `rb_move_prompt_card_selection_with_filtered`
 * wrapper that used to do this for one caller was never called and is gone.
 *
 * One deliberate difference from Rust, documented: Rust's `filtered_indices` is
 * `util::matching_indices` WITHOUT the self-target pinning that the same call's
 * `resolve_selection` applies (selection.rs:72 vs :74-75). The C `idxs` is
 * `rb_get_selection_indices(.., self_target_only, ..)`, which DOES pin. The C
 * list is the strictly tighter one, and it is the one the classification above
 * was decided on, so it is the list the prompt actually offered. */
/* ── take_cards_from_standard_zone ─────────────────────────────────────────
 * Rust move/selection.rs:53-87, consuming mod.rs:1142-1367
 * `resolve_from_standard_zone`'s per-source-zone decisions (can_skip,
 * pass_is_all, which optional filters are meaningful, the is_self_cost hand
 * shortcut, and the InsufficientBehaviour for the live-card zone).
 *
 * The previous C body hard-coded `can_skip = 1` for every zone and dropped the
 * whole per-zone filter assembly, so a 「手札から〜枚」 move that Rust refuses to
 * auto-resolve was auto-resolved, and a live-card-zone move that Rust reports
 * as an error resolved silently. Returns the number of cards written, or -1
 * when a prompt was raised (the caller must stop). */
int rb_move_take_cards_from_standard_zone(GameState *g, int actor,
                                           const char *zone_name,
                                           AbilityEffect *e,
                                           int count, int is_all,
                                           int can_skip, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* mod.rs:1147 / 1183-1197 — resolve against the ability master (p1 unless
     * use_p2), and derive can_skip / pass_is_all from the SOURCE zone. */
    int pl = actor;
    if (e && e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    if (pl < 0 || pl > 1) pl = 0;
    RbPlayer *P = &g->p[pl];
    int is_discard = move_zone_is(zone_name, "discard");
    int is_hand    = move_zone_is(zone_name, "hand");
    int is_success = move_zone_is(zone_name, "success_live_zone");

    /* mod.rs:1153-1177 — 「このカード自体をコストに」 out of hand: the
     * activating card leaves hand (or the waitroom, where a revealed cost
     * card already sits) and nothing is filtered. */
    if (e && cmf_extra_true(e, "self_cost") && is_hand) {
        int act = g->activating_card;
        if (act < 0) return 0;  /* Err("Self hand cost card is not in hand or waitroom") */
        for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == act) {
            for (int k = i; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k + 1];
            P->hand.n--;
            if (max > 0) out_ids[0] = act;
            return 1;
        }
        for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == act) {
            for (int k = i; k < P->discard.n - 1; k++) P->discard.cards[k] = P->discard.cards[k + 1];
            P->discard.n--;
            if (max > 0) out_ids[0] = act;
            return 1;
        }
        return 0;
    }

    /* mod.rs:1190-1197 */
    int any_number = e && cmf_extra_true(e, "any_number");
    if (is_discard)       can_skip = (e && cmf_extra_true(e, "max")) || (e && e->is_optional);
    else if (is_hand)     can_skip = (e && e->is_optional) || any_number;
    else if (is_success)  can_skip = (e && e->is_optional);
    else                  can_skip = 0;
    if (e && cmf_extra_true(e, "max")) can_skip = 1;
    /* mod.rs:1199-1202 — only hand/discard/energy honour 「すべて」. */
    if (!(is_hand || is_discard || move_zone_is(zone_name, "energy"))) is_all = 0;

    /* mod.rs:1209-1274 — the per-source filter assembly. Factored into
     * move_build_standard_zone_filter so the prompt this function raises at the
     * bottom rebuilds the IDENTICAL filter instead of leaving
     * filtered_indices empty (selection.rs:6-14 hands the prompt both the
     * filter and the candidate list, so both come from one description). */
#ifdef RB_PROFILE_TIGHT
    RbCardFilter *fp = (RbCardFilter *)malloc(sizeof(*fp));
    if (!fp) return 0;
#else
    RbCardFilter f_local;
    RbCardFilter *fp = &f_local;
#endif
    move_build_standard_zone_filter(g, zone_name, e, fp);

    /* mod.rs:1301-1333 — group_reference "different_group_names" on a discard
     * move excludes every discard card whose group matches ANY stage member's
     * group (Q89/Q105/Q208). RbCardFilter has no exclude_group_names field, so
     * the exclusion is applied to the candidate list below — and to the
     * PROMPT's candidate list too (rb_move_prompt_fill_filtered runs the same
     * two helpers), because Rust puts it in the filter and therefore in the
     * `filtered_indices` the prompt advertises. */
    char stage_groups[8][64];
    int nsg = move_collect_stage_group_exclusions(g, pl, zone_name, e, stage_groups, 8);

    /* mod.rs:66-84 — the body proper. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, base_ids, RB_MAX_ZONE);
    if (!cards || !filtered || !base_ids) { free(fp); return 0; }
#else
    int cards[RB_MAX_ZONE];
    int filtered[RB_MAX_ZONE];
    int base_ids[RB_MAX_ZONE];
#endif
    int n = rb_zone_cards(g, pl, zone_name, cards, RB_MAX_ZONE);
    int self_only = cmf_is_self_target(e);
    int nf = rb_get_selection_indices_filter(cards, n, fp, self_only,
                                              g->activating_card, filtered, RB_MAX_ZONE);
    int nf_after_filter = nf;
    for (int i = 0; i < nf; i++) base_ids[i] = cards[filtered[i]];
    if (nsg > 0)
        nf = move_exclude_stage_groups(cards, filtered, nf, stage_groups, nsg);
    int nf_after_excl = nf;
    /* mod.rs:1266-1268 — the effect's own group_names ride the `groups` list
     * (ANY-match), not `filter.group`. RbCardFilter has no list field, so it is
     * the same post-pass over the candidate list. */
    { const char *gn = e ? rb_effect_extra(e, "group_names") : NULL;
      if (gn && gn[0]) nf = move_apply_effect_groups(cards, filtered, nf, gn); }
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[TAKE_STAGES] filter=%d excl=%d(%d stage groups) grp=%d gn='%s' "
                        "base:",
                nf_after_filter, nf_after_excl, nsg, nf,
                (e && rb_effect_extra(e, "group_names")) ? rb_effect_extra(e, "group_names") : "-");
        for (int i = 0; i < nf_after_filter; i++) fprintf(stderr, " %d", base_ids[i]);
        fprintf(stderr, " survivors:");
        for (int i = 0; i < nf; i++) fprintf(stderr, " %d", cards[filtered[i]]);
        fprintf(stderr, "\n");
    }
    int outcome = rb_classify_selection(filtered, nf, count, is_all);
    extern int rb_in_cost_payment(GameState *g);
    fprintf(stderr, "[TAKE_ZONE] zone='%s' count=%d can_skip=%d is_all=%d n=%d nf=%d outcome=%d act=%d self_tgt=%d in_cost=%d f{ct='%s' grp='%s'(%d) cl=%d/%s(%d) excl=%d(%d) dist=%d any=%d}\n",
            zone_name, count, can_skip, is_all, n, nf, outcome, g->activating_card,
            cmf_is_self_target(e), rb_in_cost_payment(g),
            fp->card_type, fp->group, fp->has_group, fp->cost_limit, fp->cost_op, fp->has_cost_limit,
            fp->exclude_self_id, fp->has_exclude_self, fp->distinct, fp->has_filter);
#ifdef RB_PROFILE_TIGHT
    free(fp);
#endif
    int prompt_count = 0;
    /* Rust pays a HAND cost by always opening a SelectCard (cost/handlers.rs
       :1154-1172), even when every hand card must be discarded -- its twin
       asserts the prompt at 2-of-2 (discard_two_niji_member_recovery_test.rs
       :28-36). The shared take would classify that as Exact and discard
       silently. */
    /* Same explicit cost/effect classification as the deck resolvers: a HAND
       cost always opens a SelectCard (cost/handlers.rs:1154-1172), including
       the inline activation wrapper's child[0] executed as an effect. */
    int force_hand_cost_prompt = is_hand && (mc_effect_move_cause(g, e) == RB_MOVE_CAUSE_COST);
    switch (outcome) {
    case 1:  /* Exact */
        if (force_hand_cost_prompt && nf > 0) {
            prompt_count = nf;
            break;
        }
        if (can_skip && nf > 0) {
            /* selection.rs:203-211 — 「〜してもよい」 (can_skip) offers the
             * skip EVEN when the move takes everything (is_all): the player
             * may decline an optional all-move, so Rust raises SelectCard with
             * all `indices.len()` candidates instead of resolving silently.
             * C's old `!is_all` guard made PL!HS-bp6-031-L empty the waitroom
             * onto the deck bottom with no prompt at all. */
            prompt_count = nf;
            break;
        }
        /* selection.rs:210 + util/selection.rs:131-137 — `zone_remove_at_indices`
           sorts indices DESCENDING and collects `remove_at(i)` in that order,
           returning the removed cards in descending source-index order.
           Callers then walk `taken` in that order: `deck_bottom` appends it
           (so deck tail ends up in descending source order), while `deck_top`
           inserts each at index 0 (restoring ascending source order on top).
           Writing `out_ids` in ascending order broke every non-prompted
           multi-card take to deck_bottom (e.g. PL!HS-bp8-012-N). */
        {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, sorted_f, RB_MAX_ZONE);
            if (!sorted_f) return 0;
#else
            int sorted_f[RB_MAX_ZONE];
#endif
            for (int i = 0; i < nf && i < RB_MAX_ZONE; i++) sorted_f[i] = filtered[i];
            for (int i = 0; i < nf - 1; i++)
                for (int j = i + 1; j < nf; j++)
                    if (sorted_f[j] > sorted_f[i]) {
                        int t = sorted_f[i]; sorted_f[i] = sorted_f[j]; sorted_f[j] = t;
                    }
            rb_zone_remove_at_indices(g, pl, zone_name, filtered, nf);
            for (int i = 0; i < nf && i < max; i++) out_ids[i] = cards[sorted_f[i]];
        }
        return nf;
    case 2:  /* Prompt */
        prompt_count = count;
        break;
    default: /* Skip */
        /* mod.rs:82-83 */
        if (can_skip && nf > 0) {
            prompt_count = nf;
            break;
        }
        return 0;   /* Ok(Some(vec![])) */
    }
    /* mod.rs:85 — prompt_card_selection(zone_name, prompt_count, can_skip,
     * effect, filter, Some(filtered_indices)) and Ok(None). */
    rb_move_prompt_card_selection(g, actor, zone_name, prompt_count, can_skip, e);
    if (nf > 0) {
        g->queue.pending.n_filtered_indices = nf > RB_MAX_ZONE ? RB_MAX_ZONE : nf;
        for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
            g->queue.pending.filtered_indices[i] = filtered[i];
    }
    return -1;
}

/* ── resolve_cards_from_source ─────────────────────────────────────────────────
 *
 * THE VACATED-AREA RESET. Rust models "which stage area did the last member
 * leave" as `gs.last_vacated_stage_area: Option<u8>`
 * (core/game_state/mod.rs:277) — it is None until a card is actually removed
 * FROM a stage slot, and `execute_move_cards` clears it again on the way out
 * (move/mod.rs:2189-2191, `if !consumes_vacated_area { gs.last_vacated_stage_area
 * = None; }`) so a move whose source is not the stage never sees a stale value.
 * The ONLY writer is `util::remove_card_from_any_zone`
 * (move/transport.rs:43-53), which move.c reaches through
 * rb_move_resolve_from_stage / rb_move_resolve_from_recently_moved /
 * rb_move_resolve_from_selected_cards.
 *
 * The C's stand-in, `GameState.baton_last_vacated_area[2]`, is a plain `int`
 * pair that the game-state memset leaves at 0, and 0 is a LEGAL area index, so
 * it cannot express Rust's None. Nothing ever wrote -1 and nothing ever cleared
 * it, so every placement in a fresh game saw `vacated_area == 0`.
 *
 * That is invisible for the seat whose area 0 is occupied, and fatal for the
 * other one: `rb_move_place_card_with_stage_choice` takes Rust's vacated-area
 * shortcut (placement.rs:97-109) whenever `available_slots.len() > 1`, and the
 * shortcut is checked BEFORE the prompt is built. With a bogus Some(0) and an
 * empty area 0 the placement therefore never reached the prompt and the card
 * landed in the lowest free slot instead. Measured on parity_full_round2
 * (probe in the isolated tree):
 *     place_card_with_stage_choice pl=1 card=2641 dest=empty_area
 *         vacated=0 n_avail=3 bvl0=0 bvl1=0 -> VACATED SHORTCUT slot=0
 * i.e. the `target="both"` OPPONENT arm ran, took the shortcut and raised NO
 * SelectPosition at all, which is the bulk of that suite's "no prompt at all"
 * failures ("P2 left is still empty", "the opponent prompt is a SelectPosition",
 * "the opponent prompt is P2's").
 *
 * The reset below is Rust's clear, moved to the one point in move.c that owns
 * the whole source resolution. It runs BEFORE any source dispatch, so a source
 * that genuinely vacates a stage slot re-establishes the value immediately
 * afterwards (resolve_from_stage's self_cost and selection arms,
 * resolve_from_recently_moved, resolve_from_selected_cards) and the caller's
 * read still sees it; every other source leaves -1, which is Rust's None.
 * Only engine.c's two baton writes (engine.c:1007 double-baton arrival,
 * engine.c:1132 plain baton) stop feeding the placement path — and both of
 * those values are consumed by engine.c itself for the arriving member's area
 * (engine.c:950), never by an ability's placement step.
 */
int rb_move_resolve_from_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int is_max,
                                         int *out_ids, int max);

int rb_move_resolve_cards_from_source(GameState *g, int actor, AbilityEffect *e,
                                       RbMoveCause cause,
                                       int count, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* move/mod.rs:625-650 -- a `same_area` destination CONSUMES the vacated
       area, and the consuming placement can happen after this frame has
       suspended on a selection prompt; clearing it here destroyed the value on
       exactly that path (PL!HS-bp1-002-RM placed in the first free slot -- the
       centre -- when the waitroom held two candidates and the player was
       prompted, but correctly when there was one candidate and no prompt).
       Every other destination keeps the staleness guard. */
    int consumes_vacated_area = e && rb_effect_dest_str(e) && !strcmp(rb_effect_dest_str(e), "same_area");
    if (!consumes_vacated_area) {
        g->baton_last_vacated_area[0] = -1;
        g->baton_last_vacated_area[1] = -1;
    }
    /* move/mod.rs:358-362 — Rust's `resolve_cards_from_source` opens with
     *
     *     let source_str = if source.is_empty() {
     *         // No source specified in the parsed ability (e.g. auto abilities
     *         // that trigger on zone transitions like "when X goes to waitroom").
     *         // The card is now in the discard/waitroom -- search there.
     *         "discard"
     *     } else { source };
     *
     * and `source` itself is `effect.source_any().map(|s| s.to_string())
     * .unwrap_or_default()` (mod.rs:2105-2108) — "" for BOTH a missing wire key
     * and an empty string, which is why the guard tests `[0]` and not just the
     * pointer. An ABSENT source is therefore the WAITROOM; it is never the hand.
     *
     * The old `? : "hand"` invented a HAND source the effect never asked for, and
     * it was the last place on this path that still did: a zone-less
     * `discard_card` searched the hand, found a card and raised a SelectCard
     * prompt, where Rust reads the (empty) waitroom, finds nothing and raises
     * nothing — resolve_from_standard_zone's Skip arm, mod.rs:1436-1441. That is
     * the difference tests/parity_executor_dispatch.c:354 measures.
     *
     * `destination` is deliberately left defaulting to "discard": Rust passes the
     * raw "" to place_taken_cards, and util.rs:2499-2504 turns an empty
     * destination into the waitroom too, so the two spellings agree. */
    const char *source = (rb_effect_source_str(e) && rb_effect_source_str(e)[0]) ? rb_effect_source_str(e) : "discard";
    const char *destination = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "discard";

    /* move/selection.rs:269-283 gate_optional_source -- the MOVE EXECUTOR's own
       「〜してもよい」 pay/skip gate for optional sources (energy/energy_deck/
       deck). rb_move_ask_optional_move_gate is its C twin and had ZERO callers,
       so an optional effect move from the energy zone executed unconditionally:
       PL!S-bp7-023-L printed 「エネルギー1枚をエネルギーゾーンからエネルギー
       デッキに置いてもよい」 and the player was never offered the choice, while
       the gated alternative score fired either way. The accepted effect is
       parked where the pay/skip answer looks for it (rb_entry_cost is NULL for
       an effect-driven gate) so the handler pays it through the cost mover. */
    if (e->is_optional &&
        (!strcmp(source, "energy") || !strcmp(source, "energy_zone"))) {
        extern int rb_move_ask_optional_move_gate(GameState *g, int actor, AbilityEffect *e,
                                                  const char *source_zone_str,
                                                  const char *desc_en, const char *desc_ja);
        extern void rb_park_optional_cost(GameState *g, const AbilityEffect *cost);
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, committed_heap, e);
        if (!committed_heap) return 0;
#define committed (*committed_heap)
#else
        AbilityEffect committed = *e;
#endif
        committed.is_optional = 0;
        if (rb_move_ask_optional_move_gate(g, actor, e, "energy",
                "Move an energy card from the energy zone to the energy deck?",
                "エネルギー置き場のエネルギーをエネルギーデッキに置きますか？")) {
            rb_park_optional_cost(g, &committed);
            return 0;
        }
#ifdef RB_PROFILE_TIGHT
#undef committed
#endif
    }

    if (!strcmp(source, "recently_moved")) {
        const char *ctype = cmf_card_type(e);
        const char *gn = rb_effect_extra(e, "group_names");
        return rb_move_resolve_from_recently_moved(g, 0, ctype, gn, out_ids, max);
    }
    int pl = actor;
    if (e->target && !strcmp(e->target, "opponent")) pl ^= 1;
    if (!strcmp(source, "looked_at"))
        return rb_move_resolve_source_looked_at(g, actor, e, pl, count, out_ids, max);
    if (!strcmp(source, "looked_at_remaining")) {
        int n = 0;
        rb_move_resolve_from_looked_at(g, pl, out_ids, max, &n);
        return n;
    }
    if (!strcmp(source, "revealed_cards")) {
        /* move/source.rs:224-225 dispatches revealed_cards from
           resolve_cards_from_source to resolve_from_revealed_cards (the
           FILTERED resolver), not to resolve_source_revealed_cards. The C had
           the filtered twin ported below but never called it; this inline arm
           was a hand-rolled copy of the other Rust function, with no
           card_type/group/cost/character filter at all. Measured on
           parity_mill_deck bp2_021b: a revealed non-live filler was taken by a
           「ライブカードを1枚まで」 move (the Rust test asserts the deck is
           unchanged). */
        int is_all = (count < 0) || cmf_extra_true(e, "all");
        int is_max = cmf_extra_true(e, "max");
        return rb_move_resolve_from_revealed_cards(g, actor, e, count < 0 ? 0 : count,
                                                   is_all, is_max, out_ids, max);
    }
    if (!strcmp(source, "under_member")) {
        /* source.rs:746 dispatches EVERY under_member source to
           resolve_from_under_member, which owns the optional Skip prompt
           (「〜してもよい」) and the printed count cap. This inline drain did
           neither: PL!N-bp8-001-P ab#1 moved the energy unconditionally on a
           decline and could take more than the printed 「1枚」. The dedicated
           resolver is the C twin; keep the inline arm for non-energy
           destinations it does not cover. */
        if (!strcmp(destination, "energy_zone") || !strcmp(destination, "energy"))
            return rb_move_resolve_from_under_member(g, actor, e, pl == 1, count, out_ids, max);
        int n = 0;
        int wanted = count < 0 ? RB_MAX_ZONE : count;
        const char *ctype = cmf_card_type(e);
        const char *group = rb_effect_extra(e, "group_names");
        for (int area = 0; area < RB_STAGE_SIZE && n < wanted; area++) {
            RbBag *under = &g->p[pl].under_cards[area];
            for (int i = 0; i < under->n && n < wanted; i++) {
                int cid = under->cards[i];
                if (ctype && !rb_card_matches_type(cid, ctype)) continue;
                if (group && !move_card_matches_group_csv(cid, group)) continue;
                out_ids[n++] = cid;
                for (int k = i; k < under->n - 1; k++) under->cards[k] = under->cards[k + 1];
                under->n--;
                i--;
            }
        }
        return n;
    }
    if (!strcmp(source, "selected_cards")) {
        /* source.rs:1543 resolve_from_selected_cards -- dedupe, classify
           against `count`, Skip/Exact/Prompt. The old inline arm copied the
           WHOLE relay without removing anything, so the move left every
           selected card in place while placing copies (parity_sequential H
           census +2). The dedicated resolver is the Rust twin (defined below).
           transport.rs:117 atomic_take_for_transfer takes from the move's
           TARGET seat (Rust's MoveRoute.use_p2, derived from effect.target:
           "opponent" is the seat opposite the activating player, "self" the
           activating player's own). That is `pl`, not `actor`: a 吟子 owned by
           P2 selecting from P1's waitroom (target "opponent") must remove the
           cards from P1's waitroom, and passing `actor` refused every take
           because the cards were still physically in P1's zone. */
        int is_all = (count < 0) || cmf_extra_true(e, "all");
        int n = rb_move_resolve_from_selected_cards(g, pl, e,
                                                   count < 0 ? 0 : count,
                                                   is_all, out_ids, max);
        return n;
    }
    if (!strcmp(source, "those_cards")) {
        /* move/source.rs:227-250 / :532-693. "Those cards" means the batch that
           triggered this each_time, FILTERED and COUNT-LIMITED -- when more
           match than `count` the player chooses, and the prompt is restricted
           to their positions. The old arm copied every those_cards entry
           regardless of count, so ren ab#1's 「1枚手札に加える」 recovered all
           three milled cards (measured: got 3 expected 1).
           r < 0: no trigger snapshot was recorded -- Rust falls through to the
           historic discard-pile resolution (source.rs:242-250). */
        /* Q252 (move/source.rs:244): one card per trigger instance -- the
           player picks which matching card. */
        int r = rb_move_resolve_from_those_cards(g, actor, e, count, out_ids, max);
        if (r >= 0) return r;
        source = "discard";
    }
    if (!strcmp(source, "preceding_moved")) {
        /* source.rs:188-220 -- the candidates are selection.moved_cards (the
           C fold: recently_moved) FILTERED by THIS effect's own CardFilter
           (matching_ids_filtered). The filter is what separates "the card I
           just sacrificed" from "the card I paid with": PL!HS-bp8-008-P
           discards a hand card as its cost and then returns the 『Edel Note』
           member it sacrificed; the unfiltered copy deployed the COST card
           from the discard and left the sacrificed member to the first free
           slot (measured: stage[0] held the fodder, the partner did not). */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return 0;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        rb_effect_filter_subset(e, &f);
        int n = rb_matching_ids(&f, g->recently_moved, g->n_recently_moved,
                                out_ids, max);
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
        return n;
    }
    if (!strcmp(source, "under_member")) {
        int n = 0;
        for (int i = 0; i < g->n_selected_cards && n < max; i++)
            out_ids[n++] = g->selected_cards[i];
        return n;
    }
    if (!strcmp(source, "deck") || !strcmp(source, "deck_top") ||
        !strcmp(source, "deck_bottom") || !strcmp(source, "energy_deck") ||
        !strcmp(source, "energy") || !strcmp(source, "stage") ||
        !strcmp(source, "live_card_zone")) {
        /* `use_p2` downstream means the ABSOLUTE seat (mc_player_mut is
           `use_p2 ? &p[1] : &p[0]`, move.c:568), so pass the resolved seat.
           It used to pass `pl != actor`, which is relative: for a p2-owned
           ability (actor=1, target self, pl=1) it passed 0 and the deck take
           read P1's deck -- measured on parity_reveal_extra's p2 live
           success: [MCARD] actor=1 pl=1 took p1's template card 557 while
           p2's own deck top stayed put. */
        return rb_move_resolve_from_zone(g, actor, source, e, cause, pl, count, out_ids, max);
    }
    /* standard zone */
    /* Rust keeps 好きな枚数 as its OWN flag and never folds it into `count` or
       `is_all`: move/mod.rs:508-514 reads `count` alone (absent -> 0) and :531
       reads `is_all` from `all` alone (effect.rs:544/574). The C decodes an
       absent count as -1, which conflated `all: true` with any_number, so an
       any-number hand select took every candidate with no prompt (measured P). */
    int any_number = e && cmf_extra_true(e, "any_number");
    int is_max = e && cmf_extra_true(e, "max");
    /* move/mod.rs:531 -- `is_all` is the effect's OWN `all` flag
       (effect.all_any()). The C keeps its absent-count take-all encoding, but it
       must not DROP an explicit all:true, because selection.rs:39-49 then takes
       every matching card when there are at most `count` (PL!SP-bp7-028-L
       「9枚選び」 with 5 in the waitroom took NOTHING: len 5 < count 9 hit the
       not-all Skip arm). Same union as the selected_cards/those_cards arms. */
    int is_all = (count < 0 && !any_number) || cmf_extra_true(e, "all");
    /* source.rs:1203-1210 -- can_skip is zone-dependent: a DISCARD take is
       skippable when 「N枚まで」 (is_max) or optional, a HAND take when optional
       or any_number. The old flat `optional || any_number` made a 「4枚まで」
       waitroom take non-skippable, so with exactly four candidates it took
       them directly and never offered the (up to 4) selection the Rust twin
       asserts (parity_wave1c A1/A6/A7). */
    int can_skip;
    if (!strcmp(source, "discard") || !strcmp(source, "waitroom"))
        can_skip = is_max || (e && e->is_optional);
    else if (!strcmp(source, "hand"))
        can_skip = (e && e->is_optional) || any_number;
    else if (!strcmp(source, "success") || !strcmp(source, "success_live_zone"))
        can_skip = e && e->is_optional;
    else
        can_skip = 0;
    if (count < 0) count = any_number ? 0 : RB_MAX_ZONE;
    return rb_move_take_cards_from_standard_zone(g, actor, source, e, count, is_all, can_skip, out_ids, max);
}

/* ── resolve_from_zone ── */
int rb_move_resolve_from_zone(GameState *g, int actor, const char *effective_source,
                                AbilityEffect *e, RbMoveCause cause, int use_p2, int count,
                                int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* `use_p2` is the ABSOLUTE seat flag (see mc_player_mut, move.c:568): the
       relative `use_p2 ? 1 : actor` read a p2-owned ability's self-target as
       P1's zone when actor was 1. */
    int pl = use_p2 ? 1 : 0;
    RbPlayer *P = &g->p[pl];
    const char *ctype = cmf_card_type(e);
    const char *gn = rb_effect_extra(e, "group_names");
    const char *dst = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "";

    if (!strcmp(effective_source, "deck") || !strcmp(effective_source, "deck_top"))
        return rb_move_resolve_from_deck(g, actor, e, cause, use_p2, count, ctype, gn, out_ids, max);
    if (!strcmp(effective_source, "deck_bottom"))
        return rb_move_resolve_from_deck_bottom(g, actor, e, cause, use_p2, count, ctype, gn, out_ids, max);
    if (!strcmp(effective_source, "energy_deck")) {
        /* source.rs:891-905 resolve_from_energy_deck -- the shared optional
           gate runs for every destination except under_member (that shape owns
           its own conditional_optional machinery). Without it an optional
           energy-deck placement executed immediately: HOT PASSION!! placed the
           energy and drew the opponent a card with no prompt, so decline could
           not stop either (parity_cost_and_effect G1/G2). */
        if (strcmp(dst, "under_member") != 0 &&
            rb_move_gate_optional_source(g, actor, e, "energy_deck", count))
            return 0;
        return rb_move_resolve_from_energy_deck(g, pl, count, out_ids, max);
    }
    if (!strcmp(effective_source, "stage"))
        return rb_move_resolve_from_stage(g, actor, e, use_p2, count, out_ids, max);
    if (!strcmp(effective_source, "energy")) {
        if (!strcmp(dst, "energy_deck")) {
            int n = 0;
            while (n < count && P->energy.n > 0) {
                int card = rb_energy_pop_back(P);
                if (card < 0) break;
                if (n < max) out_ids[n++] = card;
            }
            return n;
        }
        return rb_move_take_cards_from_standard_zone(g, actor, "energy", e, count, 0, 1, out_ids, max);
    }
    if (!strcmp(effective_source, "hand") || !strcmp(effective_source, "discard") ||
        !strcmp(effective_source, "live_card_zone") || !strcmp(effective_source, "success_live_zone"))
        return rb_move_take_cards_from_standard_zone(g, actor, effective_source, e, count, 0, 1, out_ids, max);
    if (!strcmp(effective_source, "looked_at"))
        return rb_move_resolve_source_looked_at(g, actor, e, use_p2, count, out_ids, max);
    if (!strcmp(effective_source, "selected_cards")) {
        int n = 0;
        for (int i = 0; i < g->n_selected_cards && n < max; i++)
            out_ids[n++] = g->selected_cards[i];
        return n;
    }
    if (!strcmp(effective_source, "revealed_cards")) {
        int n = 0;
        for (int i = 0; i < g->n_revealed && n < max; i++) {
            if (ctype && !rb_card_matches_type(g->revealed_cards[i], ctype)) continue;
            if (gn && !rb_card_matches_group_str(g->revealed_cards[i], gn)) continue;
            out_ids[n++] = g->revealed_cards[i];
        }
        /* The take REMOVES the collected ids from the pool: in Rust the
           revealed cards ARE the collection being moved from, so a later
           condition over revealed_cards can no longer see them. The C used to
           leave them in place and clear the pool later (at live end), so a
           live-success score effect that ran after a move still counted a
           card the move had taken (parity_score_per_card2 Q253 case 2:
           Kanan moved the only revealed live, GALAXY still scored +1).
           Removal is one occurrence per collected id, matching the Vec take. */
        for (int i = 0; i < n; i++) rb_revealed_remove(g, out_ids[i]);
        return n;
    }
    if (!strcmp(effective_source, "under_member"))
        return rb_move_resolve_from_under_member(g, actor, e, use_p2, count, out_ids, max);
    return 0;
}

/* ── resolve_from_standard_zone ── */
int rb_move_resolve_from_standard_zone(GameState *g, int actor, AbilityEffect *e,
                                        RbMoveCause cause, int use_p2, int count,
                                        int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    const char *source = rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand";
    return rb_move_resolve_from_zone(g, actor, source, e, cause, use_p2, count, out_ids, max);
}

/* ── resolve_from_revealed_cards ── */
int rb_move_resolve_from_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int is_max,
                                         int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    int take_count = is_all ? g->n_revealed : (count < g->n_revealed ? count : g->n_revealed);
    int can_skip = is_max || e->is_optional;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    memset(&filter, 0, sizeof(filter));
    const char *cl = rb_effect_extra(e, "cost_limit");
    if (cl) { filter.has_cost_limit = 1; filter.cost_limit = atoi(cl); }
    const char *clo = rb_effect_extra(e, "cost_limit_operator");
    if (!clo) clo = rb_effect_extra(e, "cost_operator");
    if (clo) strncpy(filter.cost_op, clo, sizeof(filter.cost_op) - 1);
    const char *ct = rb_effect_extra(e, "cost_total");
    if (ct) { filter.has_cost_total = 1; filter.cost_total = atoi(ct); }
    const char *cto = rb_effect_extra(e, "cost_total_operator");
    if (cto) strncpy(filter.cost_total_op, cto, sizeof(filter.cost_total_op) - 1);
    const char *gn = rb_effect_extra(e, "group_names");
    if (gn) { filter.has_group = 1; strncpy(filter.group, gn, sizeof(filter.group) - 1); }
    /* filter_subset() carries these too (util.rs matching terms): without
       them a select over revealed cards offered every card, so an ability
       whose ONLY revealed cards are non-matching still opened a prompt --
       e.g. KIBIRIVER 「中須かすみを…」 with four filler cards revealed
       (parity_per_card e_kibiriver_no_kasumi_in_revealed). Rust filters the
       candidate list first and no-ops when nothing matches. */
    const char *chs = rb_effect_extra(e, "characters");
    if (chs) { strncpy(filter.characters, chs, sizeof(filter.characters) - 1); filter.has_characters = 1; }
    const char *echs = rb_effect_extra(e, "exclude_characters");
    if (echs) { strncpy(filter.exclude_characters, echs, sizeof(filter.exclude_characters) - 1); filter.has_exclude_characters = 1; }
    const char *egn = rb_effect_extra(e, "exclude_group_names");
    if (egn) strncpy(filter.exclude_group_names, egn, sizeof(filter.exclude_group_names) - 1);
    const char *ctp = cmf_card_type(e);
    if (ctp) strncpy(filter.card_type, ctp, sizeof(filter.card_type) - 1);
    /* source.rs:437-482 -- Rust applies the move's `card_property` as its OWN
       predicate after the CardFilter (`filter.matches`), with `negation` inverting
       it. This used to be copied into `filter.ability_filter`, a DIFFERENT field
       (an ability NAME filter): the property was never checked, so every
       revealed card passed (Q251: a [Score] live and a member WITH a blade
       heart were both offered for 「ブレードハートを持たない…」). */
    const char *cp = rb_effect_extra(e, "card_property");
    if (cp) strncpy(filter.card_property, cp, sizeof(filter.card_property) - 1);
    const char *neg = rb_effect_extra(e, "negation");
    filter.negation = neg && !strcmp(neg, "true");

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, matched_idx, RB_MAX_ZONE);
    if (!matched_idx) return 0;
#else
    int matched_idx[RB_MAX_ZONE];
#endif
    int nm = rb_matching_indices_filter(&filter, g->revealed_cards, g->n_revealed,
                                       matched_idx, RB_MAX_ZONE);
    /* source.rs:426-428 -- cost_limit_min / cost_limit_max are the range
       spelling (「コスト4以上9以下」) and RbCardFilter does not carry them.
       Without this a cost-10 member matched a 4..9 filter and was recovered
       (parity_look_per_card i_suisui_c10: the revealed pool was emptied). */
    {
        const char *clmin = rb_effect_extra(e, "cost_limit_min");
        const char *clmax = rb_effect_extra(e, "cost_limit_max");
        if (clmin || clmax) {
            int lo = clmin ? atoi(clmin) : -1;
            int hi = clmax ? atoi(clmax) : -1;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, keep, RB_MAX_ZONE);
            if (!keep) return 0;
#else
            int keep[RB_MAX_ZONE];
#endif
            int nk = 0;
            for (int i = 0; i < nm; i++) {
                Card c;
                if (!rb_decode_card_by_index((uint32_t)g->revealed_cards[matched_idx[i]], &c)) continue;
                int cost = (int)c.cost;
                rb_free_card(&c);
                if (lo >= 0 && cost < lo) continue;
                if (hi >= 0 && cost > hi) continue;
                keep[nk++] = matched_idx[i];
            }
            for (int i = 0; i < nk; i++) matched_idx[i] = keep[i];
            nm = nk;
        }
    }
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[REV_FILTER] n=%d nm=%d ct='%s' grp='%s' prop='%s' neg=%d cl=%d ct_total=%d\n",
                g->n_revealed, nm, filter.card_type, filter.group, filter.card_property,
                filter.negation, filter.has_cost_limit, filter.has_cost_total);
        for (int i = 0; i < g->n_revealed; i++) {
            int one[1], got = rb_matching_indices_filter(&filter, &g->revealed_cards[i], 1, one, 1);
            Card c; const char *no = "?";
            if (rb_decode_card_by_index((uint32_t)g->revealed_cards[i], &c)) {
                no = rb_card_string(c.card_no_idx); rb_free_card(&c);
            }
            fprintf(stderr, "[REV_CARD] i=%d cid=%d no=%s match=%d\n", i, g->revealed_cards[i], no, got);
        }
    }
    if (nm > max) nm = max;
    if (nm == 0) return 0;
    if (take_count < nm || can_skip) {
        rb_move_prompt_card_selection(g, actor, "revealed_cards", take_count, can_skip, e);
        /* source.rs:489-497 -- Rust hands the prompt `Some(matching)`, the
           filtered candidate INDICES, so a display pick maps back to a pool
           position. Without it the answer is read as a raw revealed index and
           can land on an ineligible card (or out of range). */
        if (g->queue.pending.n_filtered_indices == 0) {
            g->queue.pending.n_filtered_indices = nm;
            for (int i = 0; i < nm; i++) g->queue.pending.filtered_indices[i] = matched_idx[i];
        }
        return 0;
    }
    int actual_take = take_count < nm ? take_count : nm;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, taken, RB_MAX_ZONE);
    if (!taken) return 0;
#else
    int taken[RB_MAX_ZONE];
#endif
    int nt = 0;
    /* source.rs:500-508 -- `matching[..actual_take]` in REVERSE index order, so
       each removal keeps the earlier indices valid. It used to take
       revealed_cards[0..actual_take] regardless of what matched. */
    for (int k = actual_take - 1; k >= 0; k--) {
        int pos = matched_idx[k];
        int cid = rb_revealed_remove_at(g, pos);
        if (cid < 0) continue;
        taken[nt++] = cid;
    }
    /* move/mod.rs:614-633 -- the three post-drain steps. All three were missing,
     * and all three are card-duplication bugs without them, because a REVEAL
     * PEEKS: taking a revealed card copies it, and nothing else removes the
     * original.
     *
     *   1. remove_from_source_hands(&taken)   -- E6, modifiers.rs:2139-2158.
     *      Removes the hand slot, but ONLY for ids in revealed_cost_cards (a
     *      paid cost, not a peek). A deck-top peek leaves the card in hand.
     *   2. the deck sweep (:618-623) -- "the reveal only peeked, not drained.
     *      If the card was from a deck-top reveal, it's still in the deck and
     *      must be removed here to avoid duplication." player1 first, else
     *      player2 -- the else-if is Rust's, so an id in BOTH decks loses one
     *      slot, not two.
     *   3. the waitroom sweep (:627-632) -- yell cards went to the waitroom
     *      after check_live_success drained the resolution zone (Rule 8.4.7), so
     *      the same duplication exists there. Same player1-else-player2 shape.
     * RbPlayer's `deck` is main_deck and `discard` is the waitroom
     * (rabuka.h:795-806); Vec::remove(pos) is a shift-down plus a decrement.
     * NOTE: do NOT widen step 1 to remove hand copies of PEEKED (non-cost)
     * revealed cards -- parity_reveal_provenance pins Rust's exact gate here
     * (modifiers.rs:2146-2147): a peeked card's hand copy survives. */
    rb_remove_from_source_hands(g, taken, nt);
    /* move/mod.rs:510-528 (source.rs:513-528), mirrored exactly: ONE removal
     * per taken id, p1 first for EVERY id. */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        int pos = -1;
        for (int j = 0; j < g->p[0].deck.n; j++)
            if (g->p[0].deck.cards[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[0].deck.n; j++)
                g->p[0].deck.cards[j] = g->p[0].deck.cards[j + 1];
            g->p[0].deck.n--;
            continue;
        }
        for (int j = 0; j < g->p[1].deck.n; j++)
            if (g->p[1].deck.cards[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[1].deck.n; j++)
                g->p[1].deck.cards[j] = g->p[1].deck.cards[j + 1];
            g->p[1].deck.n--;
        }
    }
    /* Same shape for the waitroom sweep (source.rs:520-528). */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        int pos = -1;
        for (int j = 0; j < g->p[0].discard.n; j++)
            if (g->p[0].discard.cards[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[0].discard.n; j++)
                g->p[0].discard.cards[j] = g->p[0].discard.cards[j + 1];
            g->p[0].discard.n--;
            continue;
        }
        for (int j = 0; j < g->p[1].discard.n; j++)
            if (g->p[1].discard.cards[j] == id) { pos = j; break; }
        if (pos >= 0) {
            for (int j = pos; j + 1 < g->p[1].discard.n; j++)
                g->p[1].discard.cards[j] = g->p[1].discard.cards[j + 1];
            g->p[1].discard.n--;
        }
    }
    /* A LookAndSelect `reveal=true` pick (look.c:1128) left its id in
     * revealed_cards while the card itself sits physically elsewhere, so the
     * three sweeps above (cost-reveal hand / deck / waitroom) did not touch
     * that copy. When a later source="revealed_cards" move takes the id, drop
     * the physical copy here or it duplicates into the destination
     * (soak seed 1353449473 decks=1/1 first=0 step=222, card 3088 in p2.hand
     * and p2.discard[8], and first=0 decks=2/1 step=333 card 3108).
     *
     * The copy is not always in HAND: the same seed at step=225 had card 3022
     * in p1.discard and p1.stage[1] -- it was taken by the look, played to the
     * stage, and only THEN swept. rb_remove_card_from_physical_zones is the
     * port of Rust's remove_one_from_physical_zones and covers the stage
     * (recycling under-cards), so use it instead of a hand-only scan.
     * Scoped to look-reveal provenance so parity_reveal_provenance's plain
     * PEEK case (hand copy deliberately survives) is untouched. */
    for (int i = 0; i < nt; i++) {
        int id = taken[i];
        if (!rb_look_consume_reveal_taken(g, id)) continue;
        rb_remove_card_from_physical_zones(g, id, 1);
    }
    for (int i = 0; i < nt && i < max; i++) out_ids[i] = taken[i];
    return nt;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── resolve_from_those_cards ──
   move/source.rs:532-693. Returns -1 when there is NO trigger snapshot (the
   caller then falls through to the legacy discard-pile resolution, :242-250),
   otherwise the number of ids taken (0 when a choice was opened). */
int rb_move_resolve_from_those_cards(GameState *g, int actor, AbilityEffect *e,
                                      int count, int *out_ids, int max) {
    if (!g || !out_ids) return -1;
    /* Rust: entry.trigger_moved_cards (the authoritative batch captured at
       enqueue) .or(selection.moved_cards) (what this ability moved so far). */
    int n_snap = 0;
    const int16_t *snap = rb_entry_trigger_moved_cards(g, &n_snap);
    /* The entry stores ids as int16_t; `those_cards` is int[]. One local pool
       keeps the read loop below type-agnostic (n_snap <= 16 by the accessor). */
    int snap_ids[16];
    const int *pool = NULL;
    int n_trigger = 0;
    if (snap && n_snap > 0) {
        int n = n_snap < 16 ? n_snap : 16;
        for (int i = 0; i < n; i++) snap_ids[i] = snap[i];
        pool = snap_ids; n_trigger = n;
    }
    else if (g->n_those_cards > 0) { pool = g->those_cards; n_trigger = g->n_those_cards; }
    else if (g->play_depth > 0 &&
             (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) &&
             g->n_recently_moved > 0) {
        /* INLINE DEBUT RESOLUTION (engine.c rb_play_member_ex). Rust runs every
           登場 ability as a queue entry whose `trigger_moved_cards` is the
           `recently_moved_cards()` snapshot taken by trigger_debut_abilities
           (trigger_scan.rs:209 -> trigger_auto_ability_by_index :969). The
           C's inline debut loop creates NO entry, so rb_entry_trigger_moved_cards
           is empty even though the snapshot exists — read the live batch the
           inline loop took right before the debut (engine.c:1351-1353).
           Measured hazuki baton touch (PL!SP-pb2-005 ab#0: sequential
           play_baton_touch then move_cards those_cards -> under_member):
           snap_n=0 those_n=0 fell through to the discard-pile fallback, whose
           self_target pin (activating = hazuki, not in discard) emptied the
           candidate list and the displaced Liella! member stayed in the
           waitroom. Rust resolves those_cards from the trigger snapshot and
           places it under hazuki. Gated on play_depth>0 so an inline 起動
           resolution (no entry, play_depth 0) keeps Rust's "no snapshot ->
           discard fallback" behaviour. */
        pool = g->recently_moved;
        n_trigger = g->n_recently_moved;
    }
    fprintf(stderr, "[THOSE_SRC] snap_n=%d those_n=%d first=%d cur=%d n_entries=%d rm_n=%d\n",
            n_snap, g->n_those_cards, pool ? pool[0] : -1, g->queue.cur,
            g->queue.n_entries, g->n_recently_moved);
    if (!pool) return -1;

    const char *ctype = cmf_card_type(e);
    const char *gn = rb_effect_extra(e, "group_names");
    const char *dst = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "";
    int optional = e->is_optional;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, all_matching, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_ZONE);
    if (!all_matching || !filtered) return -1;
#else
    int all_matching[RB_MAX_ZONE];
    int filtered[RB_MAX_ZONE];
#endif
    int nm = 0;
    for (int i = 0; i < n_trigger && nm < RB_MAX_ZONE; i++) {
        int cid = pool[i];
        if (ctype && !rb_card_matches_type(cid, ctype)) continue;
        if (gn && !rb_card_matches_group_str(cid, gn)) continue;
        all_matching[nm++] = cid;
    }
    if (nm == 0) {
        /* move/mod.rs:719-733 clears the Q118 flag only while it is ARMED
           (`is_some()`): an entry that was never armed must stay 0 (None), or
           an unrelated draw would be suppressed by a move with no candidates.
           Armed-and-incomplete records 2 (Some(false)); see draw.c. */
        int cur = g->queue.cur;
        if (cur >= 0 && cur < RB_QUEUE_DEPTH &&
            g->queue.entries[cur].optional_moves_all_moved >= 1)
            g->queue.entries[cur].optional_moves_all_moved = 2;
        return 0;
    }
    /* Few enough match: take them directly, unless this is a plain-destination
       OPTIONAL move (「〜してもよい」 must stay declinable) or the Q252
       deck_top_or_bottom pick. */
    if (nm <= count && (!strcmp(dst, "deck_top_or_bottom") || !optional)) {
        int found = nm < count ? nm : count;
        for (int i = 0; i < found && i < max; i++) out_ids[i] = all_matching[i];
        return found;
    }
    /* More matching than count: the player chooses. Rust restricts the prompt
       to the trigger cards' positions in the waitroom (matching_waitroom_
       indices), so a pre-existing matching card in the waitroom is never
       offered (Q221). */
    RbPlayer *P = &g->p[actor];
    int nf = 0;
    for (int i = 0; i < P->discard.n && nf < RB_MAX_ZONE; i++)
        for (int k = 0; k < nm; k++)
            if (P->discard.cards[i] == all_matching[k]) { filtered[nf++] = i; break; }
    int ask = !strcmp(dst, "deck_top_or_bottom") ? 1 : count;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "discard", ctype, ask,
                   !strcmp(dst, "deck_top_or_bottom") ? 0 : optional, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
    {
        char desc[128];
        if (ctype && gn) snprintf(desc, sizeof desc, "Select %d %s card(s)", ask, gn);
        else             snprintf(desc, sizeof desc, "Select %d card(s)", ask);
        rb_choice_set_description(&g->queue.pending, desc);
        if (gn) {
            strncpy(g->queue.pending.filter_group, gn,
                    sizeof(g->queue.pending.filter_group) - 1);
        }
        g->queue.pending.n_filtered_indices = nf;
        for (int i = 0; i < nf; i++)
            g->queue.pending.filtered_indices[i] = filtered[i];
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        rb_move_prompt_carry_resume_context(g, actor, "discard", e);
    }
    return 0;
}

/* ── resolve_from_selected_cards ── */
int rb_move_resolve_from_selected_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int *out_ids, int max) {
    if (!g || !out_ids) return 0;
    /* source.rs:1543-1600 -- the first thing Rust does is DEDUPE
       selection.cards (keep the first occurrence, log SEL_DUP). */
    {
        int uniq[RB_MAX_RECENTLY_MOVED]; int nu = 0;
        for (int i = 0; i < g->n_selected_cards && nu < RB_MAX_RECENTLY_MOVED; i++) {
            int dup = 0;
            for (int k = 0; k < nu; k++) if (uniq[k] == g->selected_cards[i]) { dup = 1; break; }
            if (!dup) uniq[nu++] = g->selected_cards[i];
        }
        for (int i = 0; i < nu; i++) g->selected_cards[i] = uniq[i];
        g->n_selected_cards = nu;
    }
    int n = g->n_selected_cards;
    if (n == 0) return 0;
    /* util/selection.rs:33-63 classify_selection(count, Silent):
         idxs.len() < count -> Skip (take NOTHING)
         idxs.len() > count -> Prompt (the player chooses)
         equal              -> Exact
       The Prompt arm still has no C prompt plumbing; taking `count` from the
       front is what it does today, so it is reported loudly instead of being
       silently claimed as faithful. */
    if (!is_all && n < count) return 0;
    if (!is_all && n > count)
        fprintf(stderr, "[SEL_OVER] selected=%d count=%d -- Rust raises a SelectCard here; taking the first %d\n",
                n, count, count);
    int take = is_all ? n : (count < n ? count : n);
    /* transport.rs:117-165 atomic_take_for_transfer: take from `actor`'s own
       movable zones; if the card was NOT there and still physically exists in
       SOME zone (either seat), REFUSE the placement — placing it would copy it
       (measured: seed 1353449473 decks=0/1 first=1, p1's 3018 change_state
       selected p2's stage member 3100 into selected_cards and the follow-up
       selected_cards->hand move put it in p1.hand while it stayed on p2's
       stage). A card in NO zone (transient look-at buffer) is allowed, as in
       Rust (locate_card returns None). */
    int kept = 0;
    for (int i = 0; i < take && i < max; i++) {
        int cid = g->selected_cards[i];
        int last_vacated = -1;
        remove_card_from_any_zone(&g->p[actor], &last_vacated, cid);
        if (last_vacated >= 0)
            g->baton_last_vacated_area[actor] = last_vacated;
        if (last_vacated < 0 && rb_card_in_any_physical_zone(g, cid))
            continue;   /* still in a zone -> refuse (conservation) */
        out_ids[kept++] = cid;
        /* move/mod.rs:1535-1536 -- the card left a zone, so its REVEAL
         * provenance must leave too:
         *     gs.remove_revealed_card(card_id);
         *     gs.remove_revealed_cost_card(card_id);
         * Rust calls both inside the same per-taken loop, after
         * remove_card_from_any_zone and before on_cards_left_zones. Without
         * them the id stays in revealed_cards[] / revealed_cost_cards[] after
         * the card has been moved out from under it, so a later
         * `source: "revealed_cards"` take can hand back a card that is no
         * longer in the zone it was taken from -- and rb_remove_from_source_hands
         * (E6) would then clear a hand slot for a card that is already gone.
         * E5's twin was previously absent from this tree entirely. */
        rb_remove_revealed_card(g, out_ids[kept - 1]);
        rb_remove_revealed_cost_card(g, out_ids[kept - 1]);
        rb_purge_revealed_snapshot(g, out_ids[kept - 1]);
    }
    return kept;
}

/* ── resolve_source_revealed_cards ── */
int rb_move_resolve_source_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                           int count, int is_all, int is_max,
                                           int *out_ids, int max) {
    if (!g || !out_ids) return 0;

    /* move/mod.rs:1580-1594 -- the PER-PLAYER cheer buffer is the primary
     * source, and it is DRAINED, not read:
     *
     *     let cheer_is_empty = if c.use_p2 { p2.is_empty() } else { p1.is_empty() };
     *     let cards: Vec<i16> = if !cheer_is_empty {
     *         let cbuf = core::mem::take(cheer_buf);          // n -> 0
     *         gs.revealed_cards.retain(|id| !cbuf.contains(id));
     *         cbuf.to_vec()
     *     } else { ...zone-filtered revealed_cards, owned-by-player only... };
     *
     * `use_p2` has no C member on RbCardFilter, so the seat comes from `actor`,
     * which is the same value every other resolver in this file uses for "whose
     * cards". Rust's own fallback branch comment (mod.rs:1596-1599) is the reason
     * this matters: `revealed_cards` is ONE global pool, so reading it without
     * the buffer exposes the other performer's yell. REACHABILITY: 32 corpus
     * nodes carry `source:"revealed_cards"` (measured on cards/abilities.json).
     *
     * Two residual differences from Rust, both stated rather than hidden:
     *  - Rust takes the WHOLE buffer or none of it (`cards.len() > count` ->
     *    prompt, else return `cards`); this port keeps the existing
     *    take-the-last-`actual_take`-of-the-matching-set drain, which agrees
     *    whenever `count >= n_pool` and returns a prefix otherwise.
     *  - Rust removes the taken ids from the ACTIVE player's hand
     *    (mod.rs:1653-1659); the caller of this function already owns the
     *    hand-removal half, so this does not duplicate it. */
    int cheer_cap = (int)(sizeof(g->player1_cheer_revealed_cards) /
                          sizeof(g->player1_cheer_revealed_cards[0]));
    int *cheer_buf = (actor == 1) ? g->player2_cheer_revealed_cards
                                  : g->player1_cheer_revealed_cards;
    int *n_cheer_p = (actor == 1) ? &g->n_player2_cheer_revealed_cards
                                  : &g->n_player1_cheer_revealed_cards;
    int cheer[8];
    int n_cheer = 0;
    if (*n_cheer_p > 0) {
        n_cheer = *n_cheer_p > cheer_cap ? cheer_cap : *n_cheer_p;
        memcpy(cheer, cheer_buf, (size_t)n_cheer * sizeof(int));
    }
    const int *pool = (n_cheer > 0) ? cheer : g->revealed_cards;
    int n_pool      = (n_cheer > 0) ? n_cheer : g->n_revealed;

    int take_count = is_all ? n_pool : (count < n_pool ? count : n_pool);
    int can_skip = is_max || e->is_optional;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    memset(&filter, 0, sizeof(filter));
    const char *cl = rb_effect_extra(e, "cost_limit");
    if (cl) { filter.has_cost_limit = 1; filter.cost_limit = atoi(cl); }
    const char *clo = rb_effect_extra(e, "cost_limit_operator");
    if (!clo) clo = rb_effect_extra(e, "cost_operator");
    if (clo) strncpy(filter.cost_op, clo, sizeof(filter.cost_op) - 1);
    const char *ct = rb_effect_extra(e, "cost_total");
    if (ct) { filter.has_cost_total = 1; filter.cost_total = atoi(ct); }
    const char *cto = rb_effect_extra(e, "cost_total_operator");
    if (cto) strncpy(filter.cost_total_op, cto, sizeof(filter.cost_total_op) - 1);
    const char *gn = rb_effect_extra(e, "group_names");
    if (gn) { filter.has_group = 1; strncpy(filter.group, gn, sizeof(filter.group) - 1); }
    const char *ctp = cmf_card_type(e);
    if (ctp) strncpy(filter.card_type, ctp, sizeof(filter.card_type) - 1);

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, matching, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, taken, RB_MAX_ZONE);
    if (!matching || !taken) return 0;
#else
    int matching[RB_MAX_ZONE];
#endif
    int nm = 0;
    for (int i = 0; i < n_pool && nm < max; i++) {
        int cid = pool[i];
        if (!rb_matching_ids(&filter, &cid, 1, &matching[nm], max - nm)) continue;
        nm++;
    }
    if (nm == 0) return 0;
    if (take_count < nm || can_skip) {
        rb_move_prompt_card_selection(g, actor, "revealed_cards", take_count, can_skip, e);
        return 0;
    }
    int actual_take = take_count < nm ? take_count : nm;
#ifndef RB_PROFILE_TIGHT
    int taken[RB_MAX_ZONE];
#endif
    int nt = 0;
    if (n_cheer > 0) {
        /* mod.rs:1591-1593 -- mem::take the buffer and retain the ids out of the
         * global pool, so the cards leave BOTH lists in one step. */
        for (int i = actual_take - 1; i >= 0; i--) {
            int cid = cheer[i];
            int w = 0;
            for (int j = 0; j < *n_cheer_p; j++)
                if (cheer_buf[j] != cid) cheer_buf[w++] = cheer_buf[j];
            *n_cheer_p = w;
            rb_revealed_remove(g, cid);
            taken[nt++] = cid;
        }
    } else {
        for (int i = actual_take - 1; i >= 0; i--) {
            int cid = rb_revealed_remove_at(g, i);
            if (cid < 0) continue;
            taken[nt++] = cid;
        }
    }
    for (int i = 0; i < nt && i < max; i++) out_ids[i] = taken[i];
    return nt;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── place_card_with_stage_choice ── */
int rb_move_place_card_with_stage_choice(
    GameState *g, int actor, int host_cid, const char *player_target,
    int card_id, const char *destination, int vacated_area,
    int is_max, int count, const char *state_change,
    int deck_position, const char *source_zone,
    int allow_occupied_stage, int under_self) {
    int pl = actor;
    if (player_target && *player_target) {
        int t = rb_resolve_target_player(g, player_target);
        if (t >= 0) pl = t;
    }
    RbPlayer *P = &g->p[pl];
    /* Rust place_card_with_stage_choice (engine/src/ability/move_cards/placement.rs:57-241)
       performs NO success-zone replacement check — maybe_prompt_success_replacement is a
       separate one-shot gate owned by execute_move_cards / execute_selected_cards_from_zone
       (placement.rs:249). Calling it here too could emit a second replacement choice for a
       success-zone destination routed through the stage placement path. */
    /* Rule 9.6.2.1.2: playing a member designates one of your member areas;
       9.6.2.4.2.1 applies the same choice when an ability's resolution places
       a member, and 9.6.2.1.2.1 forbids an area holding a member that arrived
       from a non-stage zone this turn (stage_arrived). */
    if (!strcmp(destination, "empty_area") || !strcmp(destination, "stage")) {
        int empty_slots[RB_STAGE_SIZE], n_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == RB_EMPTY_SLOT) empty_slots[n_empty++] = i;
        if (is_max && n_empty < count) return -1;
        int avail[RB_STAGE_SIZE], n_avail = 0;
        /* Q76: an occupied area is a legal position too (its member is
           replaced); only an area whose member arrived this turn is excluded. */
        if (allow_occupied_stage) {
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] == RB_EMPTY_SLOT || !g->stage_arrived[pl][i])
                    avail[n_avail++] = i;
        } else {
            for (int i = 0; i < n_empty; i++) avail[i] = empty_slots[i];
            n_avail = n_empty;
        }
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[STAGE_CHOICE] pl=%d card=%d host=%d allow_occ=%d n_empty=%d "
                            "n_avail=%d vacated=%d is_max=%d count=%d\n",
                    pl, card_id, host_cid, allow_occupied_stage, n_empty, n_avail, vacated_area,
                    is_max, count);
        if (n_avail == 0) return -1;
        if (n_avail > 1) {
            if (vacated_area >= 0 && vacated_area < RB_STAGE_SIZE && P->stage[vacated_area] == RB_EMPTY_SLOT) {
                P->stage[vacated_area] = card_id;
                P->stage_wait[vacated_area] = 0;
                if (!source_zone || strcmp(source_zone, "stage") != 0) g->stage_arrived[pl][vacated_area] = 1;
                return 0;
            }
            char pos_str[128]; pos_str[0] = '\0';
            for (int i = 0; i < n_avail; i++) {
                if (i > 0) strcat(pos_str, ",");
                switch (avail[i]) {
                    case 0: strcat(pos_str, "left_side"); break;
                    case 1: strcat(pos_str, "center"); break;
                    default: strcat(pos_str, "right_side"); break;
                }
            }
            char card_name[64]; card_name[0] = '\0';
            Card c;
            if (rb_decode_card_by_index((uint32_t)card_id, &c)) {
                if (c.name) strncpy(card_name, c.name, sizeof(card_name) - 1);
                rb_free_card(&c);
            }
            if (card_name[0] == '\0') strcpy(card_name, "card");
            char desc[128];
            snprintf(desc, sizeof(desc), "Choose position for %s", card_name);
            /* Rust placement.rs:122-149 emits `Choice::SelectPosition { position:
               pos_str }` and parks `ExecutionContext::MoveCardsPosition { card_id,
               state_change, target: pos_target, source_zone }` beside it
               (placement.rs:141-147). RB_CHOICE_SELECT_TARGET was the wrong
               Choice twin: it made test_pending_choice_type() report
               "SelectTarget" and left the `case RB_CHOICE_SELECT_POSITION:` arm of
               the answer dispatch unreachable. The handler this prompt belongs to
               is rb_move_handle_select_position (below).

               The context's `target` has no field of its own on RbChoice and
               `pending.target` is already carrying `position`, so it rides in
               target_player_id — the same field the discard SelectCard parks its
               seat in (rb_move_execute_selected_cards_from_zone) and the one
               choice_effect_target_seat / rb_resolver_handle_select_card read.
               state_change rides in resume_move_state, the queue's own copy of it
               (rabuka.h:1214, read by choice_effect_state_change); resume_draw_dest
               is the DRAW destination and must never carry it. Rust's
               SelectPosition variant has no route (types.rs:1005-1023), and
               RB_ROUTE_NONE resolves to the same RB_ROUTEK_CHOICE
               (types.c:651). */
            rb_emit_choice(g, actor, RB_CHOICE_SELECT_POSITION, NULL, NULL, 1, 0, pos_str);
            if (player_target && *player_target)
                strncpy(g->queue.pending.target_player_id, player_target,
                        sizeof(g->queue.pending.target_player_id) - 1);
            rb_choice_set_description(&g->queue.pending, desc);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_NONE);
            /* The target was copied onto the choice AFTER rb_emit_choice paused,
               so re-run the seat stamping: Rust decides SelectPosition routing
               from the MoveCardsPosition execution context (abilities/mod.rs:
               350-358), and the C reads it back from target_player_id. */
            rb_queue_restamp_choice_seat(g);
            g->queue.resume_mode = 1;
            g->queue.resume_actor = actor;
            g->queue.resume_host = card_id;
            if (state_change && *state_change)
                strncpy(g->queue.resume_move_state, state_change, sizeof(g->queue.resume_move_state) - 1);
            if (source_zone && *source_zone)
                strncpy(g->queue.resume_draw_source, source_zone, sizeof(g->queue.resume_draw_source) - 1);
            return 1;
        } else {
            int slot = avail[0];
            if (P->stage[slot] != RB_EMPTY_SLOT) rb_waitroom_add(P, P->stage[slot]);
            P->stage[slot] = card_id;
            P->stage_wait[slot] = 0;
            if (!source_zone || strcmp(source_zone, "stage") != 0) g->stage_arrived[pl][slot] = 1;
            return 0;
        }
    }
    int pos_to_use = -1;
    /* Rule 4.5.5: a card placed "under a member" is stacked beneath that
       member card; the host choice below picks the member. */
    if (!strcmp(destination, "under_member")) {
        int from_self_displacement = (!source_zone || !strcmp(source_zone, "stage") || source_zone[0] == '\0');
        int n_members = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] != RB_EMPTY_SLOT) n_members++;
        if (!from_self_displacement && !under_self && n_members > 1 && vacated_area < 0) {
            char card_name[64]; card_name[0] = '\0';
            Card c;
            if (rb_decode_card_by_index((uint32_t)card_id, &c)) {
                if (c.name) strncpy(card_name, c.name, sizeof(card_name) - 1);
                rb_free_card(&c);
            }
            if (card_name[0] == '\0') strcpy(card_name, "card");
            char desc[128];
            snprintf(desc, sizeof(desc), "Choose a member to place %s under", card_name);
            rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage", NULL, 1, 0, NULL);
    rb_queue_pause_for_choice(g, &g->queue.pending);
            rb_choice_set_description(&g->queue.pending, desc);
            rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
            /* NOT resume_mode = 1. That is the POSITION-answer slot (the
               SelectPosition prompt above): the resume dispatcher's mode==1
               arm reads the answer as a position name, so a SelectCard host
               pick sent there never reached rb_resolver_handle_select_card's
               stage+under_member arm. The generic arm (mode 0) routes by
               choice kind, which is what Rust's match on the Choice does. */
            g->queue.resume_mode = 0;
            g->queue.resume_actor = actor;
            g->queue.resume_host = card_id;
            /* The answer arm (choice.c:2391-2405) identifies this prompt by
               "under_member" in pending.target and resolves the seat from
               target_player_id. Parking only the seat in `target` made that arm
               unreachable, so the picked host was discarded and the waitroom
               card was never placed (parity_blade_under B8/B9). */
            strncpy(g->queue.pending.target, "under_member",
                    sizeof(g->queue.pending.target) - 1);
            if (player_target && *player_target)
                strncpy(g->queue.pending.target_player_id, player_target,
                        sizeof(g->queue.pending.target_player_id) - 1);
            /* The same field the SelectPosition prompt above uses, and for the
             * same reason (choice.c:4523, `choice_effect_state_change`, reads
             * ONLY resume_move_state). resume_draw_dest is the DRAW destination
             * — choice.c:4696-4703 hands it straight to the draw resume as the
             * zone a card is placed into — so parking "wait"/"active" there
             * teaches a later draw resume to place a card in a zone named
             * "wait". Rust carries the same value in the SAME field on both
             * prompts: `ExecutionContext::MoveCardsPosition { card_id,
             * state_change, .. }` at placement.rs:200-205 and :144-149. */
            if (state_change && *state_change)
                strncpy(g->queue.resume_move_state, state_change, sizeof(g->queue.resume_move_state) - 1);
            if (source_zone && *source_zone)
                strncpy(g->queue.resume_draw_source, source_zone, sizeof(g->queue.resume_draw_source) - 1);
            return 1;
        }
        pos_to_use = -1;
        /* placement.rs:222-233 -- the host is
           `session.activating_card_id.or(activating_card)`, then the recently
           moved cards. The C callers mostly pass host_cid = -1 and the session
           value is not plumbed, so read the same identity from the two carriers
           this tree has (the published activating card, then the parked resume
           host) before falling to the moved set. The old first-non-empty-stage
           fallback is NOT Rust's and put a debut's under-cards under whichever
           member sat at the LEFT (parity_wave1c A7). */
        {
            int hosts[3];
            hosts[0] = host_cid;
            hosts[1] = g->activating_card;
            hosts[2] = g->queue.resume_host;
            for (int t = 0; t < 3 && pos_to_use < 0; t++) {
                if (hosts[t] < 0) continue;
                for (int i = 0; i < RB_STAGE_SIZE; i++)
                    if (P->stage[i] == hosts[t]) { pos_to_use = i; break; }
            }
        }
        if (pos_to_use < 0 && vacated_area >= 0) pos_to_use = vacated_area;
        if (pos_to_use < 0) {
            for (int i = g->n_recently_moved - 1; i >= 0; i--) {
                for (int j = 0; j < RB_STAGE_SIZE; j++)
                    if (P->stage[j] == g->recently_moved[i]) { pos_to_use = j; break; }
                if (pos_to_use >= 0) break;
            }
        }
    } else if (!strcmp(destination, "deck") || !strcmp(destination, "deck_top")) {
        pos_to_use = (deck_position >= 0) ? deck_position : vacated_area;
    } else {
        pos_to_use = vacated_area;
    }
    if (!strcmp(destination, "deck") || !strcmp(destination, "deck_top")) {
        int idx = pos_to_use >= 0 ? pos_to_use : 0;
        if (idx > P->deck.n) idx = P->deck.n;
        if (P->deck.n < RB_MAX_ZONE) {
            for (int k = P->deck.n; k > idx; k--) P->deck.cards[k] = P->deck.cards[k - 1];
            P->deck.cards[idx] = card_id;
            P->deck.n++;
        }
    } else if (!strcmp(destination, "deck_bottom")) {
        if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++] = card_id;
    } else if (!strcmp(destination, "under_member")) {
        /* util.rs:2341-2358 place_card_in_zone(UnderMember, pos):
           pos_to_use if Some, else center -> left -> right -> waitroom. The
           C skipped the fallback when no area was resolved, and the removed
           first-non-empty shortcut was the only thing that used to supply one
           (move_cards test_under_member_single_host). */
        rb_move_place_card_under_member(g, pl, card_id, pos_to_use);
    } else {
        rb_place_card_in_zone(g, pl, card_id, destination, pos_to_use);
    }
    return 0;
}

/* ── execute_stage_placement_choices ── */
int rb_move_execute_stage_placement_choices(GameState *g, int actor,
                                             const int *card_ids, int n_ids,
                                             const char *src_zone,
                                             const char *dest,
                                             int vacated_area,
                                             const char *target,
                                             int allow_occupied_stage,
                                             int *out_ids, int max) {
    if (!g || !card_ids || n_ids <= 0 || !out_ids) return 0;
    int nm = 0;
    for (int pos = 0; pos < n_ids; pos++) {
        int card_id = card_ids[pos];
        int pl = actor;
        if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
        rb_remove_card_from_zone(g, pl, card_id, src_zone);
        int placed = rb_move_place_card_with_stage_choice(g, actor, -1, target,
                                                           card_id, dest, vacated_area,
                                                           0, 1, NULL, -1, src_zone,
                                                           allow_occupied_stage, 0);
        if (placed == 1) {
            out_ids[nm++] = card_id;
        } else if (placed == 0) {
            out_ids[nm++] = card_id;
            /* The SOURCE is the move's own origin (move/mod.rs:974-975:
               `self.in_flight.spawn_context.source`), not "". Passing NULL
               recorded no appearance source at all, so PL!HS-PR-038-PR's
               「手札以外から登場したとき」 could never match a deploy out of
               the waitroom even though the card really arrived from there. */
            rb_move_fire_debut_side_effects(g, actor, card_id,
                                            target ? target : "self",
                                            src_zone);
        }
    }
    return nm;
}

/* ── maybe_prompt_success_replacement ── */
int rb_move_maybe_prompt_success_replacement(GameState *g, int actor, int card_id,
                                              const char *dest, const char *target) {
    if (!g || !dest) return 0;
    /* Rust placement.rs:256 — `Zone::from_str(dest) != Some(Zone::SuccessLiveZone)`
       gates the whole check. "success_zone" is a DIFFERENT variant
       (Zone::SuccessZone, engine/src/ability/enums.rs:48/92) and must not
       trigger a replacement prompt. "success_live_card_zone" is the same
       variant as "success_live_zone" (enums.rs:94). */
    if (strcmp(dest, "success_live_zone") != 0 &&
        strcmp(dest, "success_live_card_zone") != 0) return 0;
    int pl = actor;
    if (target && *target) {
        int resolved = rb_resolve_target_player(g, target);
        if (resolved >= 0) pl = resolved;
    }
    return rb_try_create_success_replacement_choice(g, card_id, pl);
}

/* ── prompt_deck_top_or_bottom ── */
void rb_move_prompt_deck_top_or_bottom(GameState *g, int actor, int card_id,
                                        const char *target, const char *source_zone,
                                        int allow_skip) {
    if (!g) return;
    /* Rust raises this as `Choice::SelectTarget { target:
       "position|destination", options: [deck_top, deck_bottom] }`
       (move/position.rs:428-528 prompt_deck_order), NOT with a
       "deck_top_or_bottom" label. The label was also the C's routing key; the
       key is now the choice's is_deck_placement flag, so `target` can carry
       Rust's string (parity_jidou_watch riko_q252 asserts it). */
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, allow_skip,
                   "position|destination");
    g->queue.pending.is_deck_placement = 1;
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_TARGET);
    /* Do NOT overwrite the queue entry's card_id with the card being placed:
       the entry is the ABILITY (its card + index are the use-limit key,
       position.rs:412-421 / choice.rs:3479), while the taken card belongs to
       ExecutionContext::MoveCardsPosition (placement.rs:409-414) and is
       already carried by resume_host below. The overwrite made the answer
       tail record 「ターン1回」 under the MOVED card, so the ability stayed
       re-activatable (measured F3: [USE_REC] cid=<moved live> idx=0). */
    g->queue.resume_mode = 1;
    g->queue.resume_actor = actor;
    /* The deck this placement edits belongs to the effect's TARGET seat
       ("opponent" for PL!S-pb2-006-PP's 「相手は手札を2枚…」), not to the
       ability's owner. mode==1 reads resume_actor as that seat
       (choice.c:6958). */
    {
        int seat = rb_resolve_target_player(g, target && *target ? target : "self");
        if (seat >= 0 && seat <= 1) g->queue.resume_actor = seat;
    }
    g->queue.resume_host = card_id;
    /* The routing key is the is_deck_placement flag set above (read by the
       mode==1 answer arm); `target` carries Rust's own label. The seat goes to
       target_player_id, where every other prompt keeps it. */
    if (target && *target)
        strncpy(g->queue.pending.target_player_id, target,
                sizeof(g->queue.pending.target_player_id) - 1);
    if (source_zone && *source_zone)
        strncpy(g->queue.resume_draw_source, source_zone, sizeof(g->queue.resume_draw_source) - 1);
}

/* ── finalize_card_movement ── */
void rb_move_finalize_card_movement(GameState *g, int actor,
                                     const int *moved_cards, int n_moved,
                                     const char *destination, const char *source,
                                     const char *state_change, const char *target) {
    if (!g || !moved_cards || n_moved <= 0) return;
    /* Rust move/mod.rs:2490-2572 `finalize_card_movement`, in order:
     *   2499  gs.on_cards_left_zones(moved_cards)   — the single zone-exit
     *        choke point (modifiers.rs:1677) that clears BOTH the modifier
     *        tables AND any runtime-gained abilities. rb_mods_clear_card alone
     *        left constant 「能力付与」 grants alive on a card that changed zones.
     *   2501-2519  state_change wait / active, plus the Zone::Energy
     *        active_energy_count bump for "active".
     *   2521-2523  gs.record_card_movement per card.
     *   2525       self.selection.moved_cards.extend(moved_cards)
     *   2535-2546  gs.push_movement_event per card, SKIPPED for "same_area"
     *        ("same_area is an internal repositioning mechanic, not a zone
     *        transition" — mod.rs:2533-2534).
     *   2558-2560  gs.recalculate_constants()
     *   2566-2571  fire_debut_side_effects per card, Zone::Stage only.
     *
     * The MISSING piece was 2521-2546: `source` was `(void)`-cast and neither
     * the per-card movement record nor the movement EVENT was pushed, so
     * `g->moved_this_turn` stayed clear and `g->batch_movements` stayed empty
     * for every mill / deck->waitroom / hand->discard move. That is the
     * measured failure "a real mill must record at least one movement event
     * (n_batch_movements > 0)" (parity_mill_deck.log:1, :20) and the reason
     * every 「〜が控え室に置かれたとき」 watcher on a milled card stayed silent.
     */
    /* Rule 4.1.4: a card moved to a new zone is treated as a new card
       there, so the effects applied in the old zone do not carry over --
       on_cards_left_zones is that cleanup. */
    for (int i = 0; i < n_moved; i++)
        rb_on_cards_left_zones(g, moved_cards[i]);
    if (state_change && *state_change) {
        if (!strcmp(state_change, "wait")) {
            for (int i = 0; i < n_moved; i++)
                rb_mods_set_orientation(&g->mods, moved_cards[i], "wait");
        } else if (!strcmp(state_change, "active")) {
            for (int i = 0; i < n_moved; i++)
                rb_mods_set_orientation(&g->mods, moved_cards[i], "active");
            if (move_zone_is(destination, "energy")) {
                int pl = actor;
                if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
                int sum = (int)g->p[pl].energy_active + n_moved;
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[ACT_MUT] move_finalize_active %d->%d\n", g->p[pl].energy_active, sum);
                g->p[pl].energy_active = sum > 32767 ? 32767 : sum;
            }
        }
    }
    /* mod.rs:2525 — the resolver's accumulated move list, which the next
     * sequential step's `preceding_moved` / `those_cards` source reads. */
    for (int i = 0; i < n_moved; i++)
        mc_sel_moved_push(g, moved_cards[i]);
    if (move_zone_is(destination, "same_area")) {
        /* mod.rs:2533-2535 — same_area records the card as moved but emits NO
         * movement event, so watcher triggers do not fire for a reposition. */
        for (int i = 0; i < n_moved; i++)
            mc_record_movement(g, moved_cards[i]);
    } else {
        mc_push_movement_event(g, moved_cards, n_moved, source, destination);
    }
    rb_recalc_constants(g);
    if (move_zone_is(destination, "stage")) {
        /* Only a card that ACTUALLY reached a stage slot debuts. A full stage
           parks the card in the waitroom (util.rs:2363-2367), and Rust's
           finalize arm fires the debut per PLACED card (mod.rs:2566-2571,
           Zone::Stage only). Measured: parity_deploy_recover
           a_yoshiko_full_stage_graceful counted 3 debuts for 1 real placement. */
        int pl = actor;
        if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
        for (int i = 0; i < n_moved; i++) {
            int on_stage = 0;
            for (int s = 0; s < RB_STAGE_SIZE && !on_stage; s++)
                if (g->p[pl].stage[s] == moved_cards[i]) on_stage = 1;
            if (on_stage)
                /* mod.rs:2566-2571 fires the debut with the move's own
                   spawn_context source still in scope, which is what
                   fire_debut_side_effects records (mod.rs:974-975). Passing
                   NULL here lost the origin zone, so appearance_source gates
                   (「控え室から登場している場合」) could never match an
                   effect-driven placement. */
                rb_move_fire_debut_side_effects(g, actor, moved_cards[i],
                                                target ? target : "self", source);
        }
    }
}

/* ── rb_move_cards_core ──
 * R6b: the single post-transfer invariant core for every physical move in
 * this translation unit. A path supplies the cards it actually placed (and
 * its own placement ladder when stage/deck/top-or-bottom choice is needed);
 * this core owns the invariants that MUST hold regardless of which path did
 * the transfer:
 *   1. reveal-snapshot purge (util.rs:244 `gs.purge_revealed_snapshot`),
 *      skipped when the source IS revealed_cards (those ids were never
 *      snapshots of a physical card elsewhere);
 *   2. mods clear (rule 4.1.4) + gained-ability clear, orientation /
 *      active-energy bump, resolver-local moved_cards, movement events,
 *      constants recalc and stage debut — all via the single
 *      rb_move_finalize_card_movement (Rust move/mod.rs:2490-2572);
 *   3. movement-triggered 自動 watchers over the recorded batch.
 * `cause` is the typed R6b-1 classification (EFFECT / COST / RULE); R6b-3
 * moves deck_emptied_by_effect here for RB_MOVE_CAUSE_EFFECT only. */
static void rb_move_cards_core(GameState *g, int actor,
                               const int *moved_cards, int n_moved,
                               const char *destination, const char *source,
                               const char *state_change, const char *target,
                               RbMoveCause cause, int trigger_auto) {
    if (!g || !moved_cards || n_moved <= 0) return;
    (void)cause;
    if (!source || strcmp(source, "revealed_cards") != 0)
        for (int i = 0; i < n_moved; i++)
            rb_purge_revealed_snapshot(g, moved_cards[i]);
    rb_move_finalize_card_movement(g, actor, moved_cards, n_moved,
                                   destination, source, state_change, target);
    if (trigger_auto)
        rb_trigger_auto_abilities_for_movement(g, actor);
}

/* The plain zone-transfer twin for paths with no placement ladder of their
   own (short move_cards, Flat ISA natives): remove each id from its current
   zone, place it in `destination`, then hand the batch to the core. */
static int rb_move_cards_core_transfer(GameState *g, int actor, int pl,
                                       const int *ids, int n,
                                       const char *source, const char *destination,
                                       const char *state_change, const char *target,
                                       RbMoveCause cause, int trigger_auto) {
    if (!g || !ids || n <= 0 || !destination) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_ZONE);
    if (!moved) return 0;
#else
    int moved[RB_MAX_ZONE];
#endif
    int dest_under = !strcmp(destination, "under_member");
    int um_pos = dest_under ? rb_move_under_member_pos(g, pl) : -1;
    int nm = 0;
    for (int i = 0; i < n && nm < RB_MAX_ZONE; i++) {
        int cid = ids[i];
        move_port_remove_any(g, pl, cid);
        if (dest_under) rb_move_place_card_under_member(g, pl, cid, um_pos);
        else rb_place_card_in_zone(g, pl, cid, destination, -1);
        moved[nm++] = cid;
    }
    rb_move_cards_core(g, actor, moved, nm, destination, source,
                       state_change, target, cause, trigger_auto);
    return nm;
}

/* ── fire_debut_side_effects ── */
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id,
                                      const char *target, const char *source) {
    int pl = actor;
    if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DEBUT_SIDE] card=%d actor=%d pl=%d target='%s' source='%s'\n",
                card_id, actor, pl, target ? target : "(null)",
                source ? source : "(null)");
    /* move/mod.rs:974-975 -- `let source = self.in_flight.spawn_context.source
       .unwrap_or(""); gs.record_card_appearance(card_id, source);`. The
       hand-rolled undeduped push that stood here dropped the source entirely
       ((void)source), so 「登場元が…」 gates could never be answered by an
       effect-driven placement. rb_record_card_appearance is the deduped twin
       of modifiers.rs:2887-2899; a negative zone is Rust's empty source
       (no card_appearance_source entry). */
    rb_record_card_appearance(g, card_id,
        source && *source
            ? rb_zone_id_to_movement_zone(rb_zone_id_from_str(source))
            : -1);
    if (pl >= 0 && pl < 2)
        g->debut_count_this_turn[pl]++;
    /* move/mod.rs:1031-1045 — `suppress_debut` rides on the CURRENT queue
       entry's top-level effect (PL!HS-bp8-021-L みらくりえーしょん sets
       `suppress_debut_ability: true` on the outer `conditional_on_optional`,
       not on the nested deploy leg). It suppresses ONLY the placed card's own
       登場 abilities; appearance tracking, debut_count, and the ally-debut
       cascade below still run. */
    int suppress_debut = 0;
    if (g) {
        int cur = rb_queue_current_entry(g);
        if (cur >= 0 && cur < g->queue.n_entries) {
            Ability ab;
            if (rb_decode_card_ability((uint32_t)g->queue.entries[cur].card_id,
                                       g->queue.entries[cur].ability_idx, &ab) == 1) {
                suppress_debut = cmf_extra_true(ab.effect, "suppress_debut_ability");
                rb_free_ability(&ab);
            }
        }
    }
    if (!suppress_debut)
        rb_trigger_debut(g, pl, card_id);
    else if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DEBUT_SUPPRESS] card=%d pl=%d suppressed by current entry\n",
                card_id, pl);
    rb_trigger_auto_abilities(g, pl, "自動");
    rb_process_pending_auto_abilities(g);
}

/* ── handle_select_position ──────────────────────────────────────────────────
   Rust handle_select_position, ExecutionContext::MoveCardsPosition arm
   (engine/src/ability/effects/move/mod.rs:2372-2426), reached from
   provide_choice_result's `(Choice::SelectPosition{..}, PositionSelected{..})`
   match (result_handlers.rs:233-238). The C twin of that whole function used to
   be duplicated: choice.c's rb_resolver_handle_select_position, reachable only
   from the kind switch (which the SelectTarget mis-emission made unreachable),
   and this one, which had no caller at all. This is the one that survives. */
void rb_move_handle_select_position(GameState *g, int actor, const char *position,
                                     int card_id, const char *target,
                                     const char *source_zone, const char *state_change) {
    if (!g) return;
    int pl = actor;
    if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
    RbPlayer *P = &g->p[pl];
    /* mod.rs:2396 — `util::stage_position_index(position)`, which accepts
       "left"/"left_side"/"center"/"right"/"right_side". The answer index is
       mapped to Rust's own spellings ("left"/"center"/"right", mod.rs:2390)
       before it gets here, so the C has to accept them too. */
    int pos_idx = position ? rb_stage_position_index(position) : -1;
    /* mod.rs:2377 — `should_lock = source_zone != Zone::Stage.to_str()`, and
       track_deployment is the Rust spelling of stage_arrived. */
    /* Rule 9.6.2.1.2.1: the tracked deployment keeps this area from being
       chosen again this turn. */
    int should_lock = (!source_zone || strcmp(source_zone, "stage") != 0);
    int placed = 0;
    if (pos_idx >= 0 && pos_idx < RB_STAGE_SIZE) {
        /* mod.rs:2394-2400 — an occupied slot displaces its member to the
           waitroom. Rust leaves `under_cards[idx]` alone on this path (the
           recycling twin, Stage::recycle_under_cards, belongs to the Rule 4.5.5
           stage swap at zones.rs:396-400), so the stack is NOT carried here. */
        if (P->stage[pos_idx] != RB_EMPTY_SLOT) rb_waitroom_add(P, P->stage[pos_idx]);
        P->stage[pos_idx] = card_id;
        P->stage_wait[pos_idx] = 0;
        if (should_lock) g->stage_arrived[pl][pos_idx] = 1;
        placed = 1;
    }
    if (!placed) rb_hand_add(P, card_id);   /* mod.rs:2407-2412 */
    rb_mods_clear_card(&g->mods, card_id);
    /* mod.rs:2415 — `gs.record_card_movement(card_id)` records the card as
       moved this turn but pushes NO MovementEvent (Rust logs the pair only,
       log_move_result at mod.rs:2425). The C's choke point fuses the two, so
       the from-zone is RB_ZONEID_UNKNOWN — Rust's own ZoneId::Unknown, and the
       only spelling that does NOT read as a stage->stage pair and trip the
       area-move arm at modifiers.c:525-526. */
    rb_record_card_movement(g, card_id, RB_ZONEID_UNKNOWN,
                            placed ? RB_ZONEID_STAGE : RB_ZONEID_HAND, 0, 0);
    /* mod.rs:2417-2419 — selection.moved_cards, which `preceding_moved` /
       `those_cards` sources read. */
    mc_sel_moved_push(g, card_id);
    if (state_change && !strcmp(state_change, "wait"))
        rb_mods_set_orientation(&g->mods, card_id, "wait");
    /* mod.rs:2420-2422 — the orientation modifier is the ONE place Rust records
       the appeared-state change. The C mirrors an orientation in TWO places
       (condition.c:1692-1699 and rb_move_finalize_card_movement,
       choice.c:3001-3008), and `stage_wait[]` is the C-only second channel the
       placement emitters read back, so it is stamped here too. rb_place_card_in_zone
       hard-codes stage_wait[area]=0 (util.c:1019), which is why this path cannot
       go through it. */
    if (placed && state_change && !strcmp(state_change, "wait"))
        P->stage_wait[pos_idx] = 1;
    rb_move_fire_debut_side_effects(g, actor, card_id, target ? target : "self", source_zone);
    /* Q200/Q201/Q202: a card placed by an effect may use its own debut
       ability, so that prompt must survive. */
    /* mod.rs:2429-2438 — Rust does NOT clear the choice here, on purpose:
       fire_debut_side_effects may have opened the placed card's OWN 登場 prompt,
       and a blanket clear silently swallowed it. The C resume path already
       cleared the position choice before dispatching here
       (rb_clear_pending_choice at the top of
       rb_resume_with_choice_indices_internal), so there is nothing left to
       clear and the call that used to stand here was pure data loss. */
}

/* ── move_from_revealed (transport.rs:293-367) ──
   Two-phase, exactly as Rust: (1) take the picked indices out of
   revealed_cards in DESCENDING order, keeping each card's reveal kind (yell
   vs ability/cost) and applying validate_card; (2) remove EVERY picked card
   from its physical zone before placing any (yell reveals only check the
   waitrooms, never deck/hand); (3) place them at dst for the executing
   ability's owner (current entry's player, else active player). */
int rb_move_from_revealed(GameState *g, int actor, const int *indices, int n_indices,
                           int (*validate_card)(int), const char *dst,
                           int *out_ids, int max) {
    (void)actor;
    if (!g || !indices || n_indices <= 0 || !out_ids || max <= 0) return 0;
    int sorted[RB_MAX_RECENTLY_MOVED];
    int ns = n_indices < RB_MAX_RECENTLY_MOVED ? n_indices : RB_MAX_RECENTLY_MOVED;
    for (int i = 0; i < ns; i++) sorted[i] = indices[i];
    for (int i = 0; i < ns - 1; i++)
        for (int j = i + 1; j < ns; j++)
            if (sorted[j] > sorted[i]) { int t = sorted[i]; sorted[i] = sorted[j]; sorted[j] = t; }
    int pl = g->active;
    {
        int cur = rb_queue_current_entry(g);
        if (cur >= 0 && cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[cur].player_id;
            if (pid && !strcmp(pid, "p2")) pl = 1;
            else if (pid && !strcmp(pid, "p1")) pl = 0;
        }
    }
    int moved_ids[RB_MAX_RECENTLY_MOVED];
    unsigned char moved_yell[RB_MAX_RECENTLY_MOVED];
    int nm = 0;
    for (int k = 0; k < ns; k++) {
        int idx = sorted[k];
        if (idx < 0 || idx >= g->n_revealed) continue;
        int cid = g->revealed_cards[idx];
        int is_yell = rb_revealed_is_yell_at(g, idx);
        rb_revealed_remove_at(g, idx);
        if (validate_card && !validate_card(cid)) continue;
        if (nm < RB_MAX_RECENTLY_MOVED) {
            moved_ids[nm] = cid;
            moved_yell[nm] = (unsigned char)is_yell;
            nm++;
        }
    }
    for (int k = 0; k < nm; k++)
        rb_remove_card_from_physical_zones(g, moved_ids[k], !moved_yell[k]);
    int out_n = 0;
    for (int k = 0; k < nm; k++) {
        rb_place_card_in_zone(g, pl, moved_ids[k], dst, -1);
        if (out_n < max) out_ids[out_n++] = moved_ids[k];
    }
    return out_n;
}

/* ── move_from_under_member ──
   Rust: engine/src/ability/effects/move/transport.rs:132-197.
   Rule 4.5.5.1: the cards taken here are the member's under-cards (member /
   energy cards stacked beneath it); placing them at dst is Rule 5.4.1.

   FAITHFUL, AND THE ORDER IS LOAD-BEARING. Rust is two-phase: it first maps
   EVERY index of the answer to a (stage area, card id) pair, and only then
   removes and re-places them (transport.rs:143-173). The C body did all of it in
   one pass, so the removal at :2467-2469 ran BETWEEN index resolutions: answer
   [0, 1] over three under-cards removed the card at flat position 0, which
   compacted the bag, and index 1 then named what used to be position 2. The
   second pick was therefore a card the player was never shown.

   The removal is also by VALUE, not by position (transport.rs:166-169):
   `under_cards[si].iter().position(|&c| c == card_id)` takes the FIRST copy of
   that id in that area, which matters as soon as two copies of one member sit
   under the same host — 「UNDER」 copies are legal, and the
   awakening / 「好きな枚数」 paths both reach here with duplicates.

   And `last_under_move_host_ids` ACCUMULATES (transport.rs:177-191). The C
   zeroed it on entry, so an any_number re-prompt — which calls this once per
   answered prompt, all inside one ability — lost the host recorded by the first
   prompt, and the following 「そうした場合、そのメンバーは…」 gain
   (effects/resource.rs:1658-1666) targeted nobody. Rust clears the list in
   clear_effect_tracking (game_state/mod.rs:990), once per ABILITY, which is what
   game_state_core.c:466 already does; this function must only append. */
int rb_move_from_under_member(GameState *g, int actor, const int *indices, int n_indices,
                               int (*validate)(int), const char *dst, const char *target) {
    if (!g) return -1;
    int pl = actor;
    if (target && *target) { int t = rb_resolve_target_player(g, target); if (t >= 0) pl = t; }
    RbPlayer *P = &g->p[pl];

    /* PHASE 1 — resolve every index against the UNMODIFIED bags. */
    int slot[RB_MAX_RECENTLY_MOVED];
    int pick[RB_MAX_RECENTLY_MOVED];
    int npick = 0;
    for (int k = 0; k < n_indices && npick < RB_MAX_RECENTLY_MOVED; k++) {
        int idx = indices ? indices[k] : -1;
        if (idx < 0) return -1;
        int global = 0, found = 0, si = -1, cid = -1;
        for (si = 0; si < RB_STAGE_SIZE; si++) {
            int len = P->under_cards[si].n;
            if (idx < global + len) {
                cid = P->under_cards[si].cards[idx - global];
                /* transport.rs:149-153 — a card that fails the filter is a hard
                   error, not a silent skip, and nothing has been removed yet. */
                if (validate && !validate(cid)) return -1;
                found = 1;
                break;
            }
            global += len;
        }
        if (!found) return -1;   /* transport.rs:161-163 */
        slot[npick] = si;
        pick[npick] = cid;
        npick++;
    }

    /* PHASE 2 — remove by value, then place. */
    int host_ids[4]; int nh = 0;
    for (int k = 0; k < npick; k++) {
        int si = slot[k], cid = pick[k];
        RbBag *under = &P->under_cards[si];
        int pos = -1;
        for (int j = 0; j < under->n; j++)
            if (under->cards[j] == cid) { pos = j; break; }
        if (pos < 0) continue;             /* transport.rs:166 — no-op if absent */
        for (int j = pos; j < under->n - 1; j++)
            under->cards[j] = under->cards[j + 1];
        under->n--;
        rb_place_card_in_zone(g, pl, cid, dst ? dst : "discard", -1);
        int host = P->stage[si];
        if (host >= 0) {
            int dup = 0;
            for (int h = 0; h < nh; h++) if (host_ids[h] == host) { dup = 1; break; }
            if (!dup && nh < 4) host_ids[nh++] = host;
        }
    }

    /* transport.rs:177-191 — ACCUMULATE. No reset here: the per-ability reset
       is rb_clear_effect_tracking (game_state_core.c:466), matching Rust's
       clear_effect_tracking at mod.rs:990. */
    for (int h = 0; h < nh; h++) {
        int dup = 0;
        for (int i = 0; i < g->mods.n_last_under_move_host_ids; i++)
            if (g->mods.last_under_move_host_ids[i] == host_ids[h]) { dup = 1; break; }
        if (!dup && g->mods.n_last_under_move_host_ids < 4)
            g->mods.last_under_move_host_ids[g->mods.n_last_under_move_host_ids++] = (int16_t)host_ids[h];
    }
    rb_recalc_constants(g);
    return npick;
}

/* ── place_energy_under_member_selected ────────────────────────────────────
 * Rust mod.rs:3412-3489 (「このメンバーの下」 energy placement, Rule 10.5.3,
 * with the Rule 10.5.4 energy-deck fallback). */

/* move/handlers.rs:1462-1536 place_energy_under_distinct_members -- the
 * `multiple_targets` branch of the energy_zone -> under_member placement
 * (PL!N-bp8-001-P ab#0: 「このメンバーと…ほかの『虹ヶ咲』のメンバー1人の下に…
 * それぞれ1枚まで置く」). One energy per host: first the activating member,
 * then one other stage member matching the printed group filter. 「それぞれ
 * 1枚まで」 is an upper bound PER HOST, so with no eligible second host the
 * surplus returns to the energy deck (Rule 10.5.4) instead of stacking under
 * the first host. */
static void move_place_energy_under_distinct_members(GameState *g, int pl,
                                                     const int *hosts,
                                                     const int *cids, int n_cids)
{
    RbPlayer *P = &g->p[pl];
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PLACE_UNDER_DIST] hosts=[%d %d] n=%d stage=[%d %d %d]\n",
                hosts ? hosts[0] : -2, hosts ? hosts[1] : -2, n_cids,
                P->stage[0], P->stage[1], P->stage[2]);
    for (int n = 0; n < n_cids; n++) {
        int slot = (hosts && n < 2) ? hosts[n] : -1;
        if (slot >= 0 && slot < RB_STAGE_SIZE && P->stage[slot] != RB_EMPTY_SLOT)
            rb_stage_place_under_card(P, slot, cids[n]);
        else if (P->energy_deck.n < RB_MAX_ZONE)
            P->energy_deck.cards[P->energy_deck.n++] = cids[n];
    }
    rb_recalc_constants(g);
}

void rb_move_place_energy_under_member_selected(GameState *g, int actor,
                                                const int *cids, int n_cids,
                                                int multiple_targets,
                                                const int *under_hosts) {
    if (!g || !cids || n_cids <= 0) return;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[PLACE_UNDER_ENTER] n=%d actor=%d multi=%d\n",
                n_cids, actor, multiple_targets);
    /* mod.rs:3420-3422 — Rust resolves against "self" (the ability master),
     * NOT against the effect target, so the host member is always the acting
     * player's own stage. The C previously used the raw `actor` index, which
     * is p2 whenever a p2-led activation ran the effect. */
    int pl = rb_resolve_target_player(g, "self");
    if (pl < 0 || pl > 1) pl = (actor >= 0 && actor <= 1) ? actor : 0;
    /* handlers.rs:1368-1385 -- a `multiple_targets` energy placement
     * distributes one energy per host instead of stacking every selected
     * card under the activating member. The flag is carried on the prompt
     * (RbChoice.multiple_targets) because the effect is gone by answer time. */
    if (multiple_targets) {
        move_place_energy_under_distinct_members(g, pl, under_hosts, cids, n_cids);
        return;
    }
    RbPlayer *P = &g->p[pl];
    int activating = g->activating_card;
    int activating_pos = -1;
    if (activating >= 0) {
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == activating) { activating_pos = i; break; }
    }
    int target_index = -1;
    if (getenv("RB_UNDER_DEBUG"))
        fprintf(stderr, "[UNDER_SEL] act=%d act_pos=%d moved_n=%d moved0=%d stage=[%d,%d,%d]\n",
                activating, activating_pos, mc_sel_moved_count(g),
                mc_sel_moved_count(g) > 0 ? mc_sel_moved(g)[0] : -1,
                P->stage[0], P->stage[1], P->stage[2]);
    if (activating_pos >= 0) {
        /* mod.rs:3424-3431 -- the activating member vacated its slot between the
         * prompt and the answer, so Rule 10.5.4 sends the energy to the energy
         * deck (NOT to the vacated slot, which now holds someone else). */
        if (P->stage[activating_pos] == RB_EMPTY_SLOT) {
            for (int i = 0; i < n_cids; i++)
                if (P->energy_deck.n < RB_MAX_ZONE)
                    P->energy_deck.cards[P->energy_deck.n++] = cids[i];
            return;
        }
        target_index = activating_pos;
    } else {
        /* mod.rs:3432-3438 — `self.selection.moved_cards` searched in reverse
         * (the most recently moved card still on stage wins). */
        const int *mv = mc_sel_moved(g);
        for (int i = mc_sel_moved_count(g) - 1; i >= 0; i--) {
            for (int j = 0; j < RB_STAGE_SIZE; j++)
                if (P->stage[j] == mv[i]) { target_index = j; break; }
            if (target_index >= 0) break;
        }
    }
    if (target_index < 0 && P->stage[1] != RB_EMPTY_SLOT) target_index = 1;
    if (target_index < 0 && P->stage[0] != RB_EMPTY_SLOT) target_index = 0;
    if (target_index < 0 && P->stage[2] != RB_EMPTY_SLOT) target_index = 2;
    /* mod.rs:3445-3450 — no member anywhere on stage: Rule 10.5.4 energy deck. */
    if (target_index < 0) {
        for (int i = 0; i < n_cids; i++)
            if (P->energy_deck.n < RB_MAX_ZONE)
                P->energy_deck.cards[P->energy_deck.n++] = cids[i];
        return;
    }
    /* mod.rs:3451-3456 — re-check the resolved slot. */
    if (target_index < 0 || target_index >= RB_STAGE_SIZE ||
        P->stage[target_index] == RB_EMPTY_SLOT) {
        for (int i = 0; i < n_cids; i++)
            if (P->energy_deck.n < RB_MAX_ZONE)
                P->energy_deck.cards[P->energy_deck.n++] = cids[i];
        return;
    }
    int area = target_index;
    for (int i = 0; i < n_cids; i++)
        rb_stage_place_under_card(P, area, cids[i]);
    /* mod.rs:3461-3478 — record the placement as a MOVEMENT EVENT so
     * 「エネルギーがメンバーの下に置かれたとき」 watchers fire. The C built a
     * RbBatchMovement by hand here, which (a) computed `cause_cid` and threw it
     * away — the single field the event exists to carry — and (b) never set
     * `moved_this_turn` or appended to `recently_moved`, so a following
     * `preceding_moved` / `those_cards` step saw an empty batch. That is the
     * measured "the displaced member's under-energy returns to the energy deck
     * (got 0 expected 2)" (parity_under_member.log:141). */
    mc_push_movement_event(g, cids, n_cids, "energy_zone", "under_member");
    rb_recalc_constants(g);
}

/* ── execute_selected_energy_zone_cards ── */
void rb_effect_selected_energy_zone_cards(GameState *g, int actor, const int *indices, int n_indices) {
    if (!g || n_indices <= 0) return;
    int pl = actor;
    RbPlayer *P = &g->p[pl];
    int to_mark[RB_MAX_ZONE]; int nm = 0;
    for (int i = 0; i < n_indices && nm < RB_MAX_ZONE; i++) {
        int idx = indices[i];
        if (idx >= 0 && idx < P->energy.n) to_mark[nm++] = P->energy.cards[idx];
    }
    /* Rust EnergyZone::set_indices_waited (core/zones.rs:1026-1048): rebuild
       [still-active in order] ++ [rest in order] and set the active count to
       the number of still-active cards. The old unconditional `-= nm` treated
       tapping an ALREADY-WAITED card as a decrement (measured A4:
       tap_already_waited_energy_leaves_counter got 0 expected 1). */
    int active = P->energy_active;
    if (active > P->energy.n) active = P->energy.n;
    int reordered[RB_MAX_ZONE]; int nr = 0; int new_active = 0;
    for (int pass = 0; pass < 2; pass++) {
        for (int i = 0; i < P->energy.n && nr < RB_MAX_ZONE; i++) {
            int selected = 0;
            for (int k = 0; k < n_indices; k++)
                if (indices[k] == i) { selected = 1; break; }
            int keep_front = (i < active && !selected);
            if ((pass == 0) == (keep_front != 0)) {
                reordered[nr++] = P->energy.cards[i];
                if (pass == 0) new_active++;
            }
        }
    }
    for (int i = 0; i < nr; i++) P->energy.cards[i] = reordered[i];
    P->energy_active = new_active;
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[ACT_MUT] selected_energy_zone active=%d\n", new_active);
    for (int i = 0; i < nm; i++) {
        rb_mods_clear_card(&g->mods, to_mark[i]);
        rb_mods_set_orientation(&g->mods, to_mark[i], "wait");
    }
}

/* ── handle_energy_zone_selection ──────────────────────────────────────────
 * Rust mod.rs:3344-3405. */
void rb_move_handle_energy_zone_selection(
    GameState *g, int actor, const int *indices, int n_indices,
    int count, const char *destination, int multiple_targets,
    const int *under_hosts, int (*validate_card)(int)) {
    if (!g || !indices || n_indices <= 0) return;

    /* mod.rs:3360-3362 — Rust resolves the energy zone against "self" (the
     * ability master), never the effect target. */
    int pl = rb_resolve_target_player(g, "self");
    if (pl < 0 || pl > 1) pl = (actor >= 0 && actor <= 1) ? actor : 0;
    RbPlayer *P = &g->p[pl];

    if (destination && *destination) {
        /* mod.rs:3363-3376 — High→low so earlier removals do not shift later
         * indices, then reverse back into selection order. */
        int sorted_idx[RB_MAX_RECENTLY_MOVED];
        int ns = n_indices < RB_MAX_RECENTLY_MOVED ? n_indices : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < ns; i++) sorted_idx[i] = indices[i];
        for (int i = 0; i < ns - 1; i++)
            for (int j = i + 1; j < ns; j++)
                if (sorted_idx[j] > sorted_idx[i]) { int t = sorted_idx[i]; sorted_idx[i] = sorted_idx[j]; sorted_idx[j] = t; }

        int cids[RB_MAX_RECENTLY_MOVED];
        int nc = 0;
        for (int i = 0; i < ns; i++) {
            int idx = sorted_idx[i];
            if (idx >= 0 && idx < P->energy.n) {
                int cid = P->energy.cards[idx];
                if (validate_card && !validate_card(cid)) continue;
                cids[nc++] = cid;
                /* Rust EnergyZone::remove_at (core/zones.rs:1075-1081)
                   decrements the active count when the REMOVED index sits in
                   the active prefix -- for EVERY destination, under_member
                   included. The old code kept the count for under_member,
                   citing a C-authored Q184 assertion that the Rust twin never
                   makes (it only checks the card count). Descending order
                   means the positional check is exact per removal. */
                if (idx < P->energy_active) P->energy_active--;
                for (int k = idx; k < P->energy.n - 1; k++)
                    P->energy.cards[k] = P->energy.cards[k + 1];
                P->energy.n--;
            }
        }
        /* REVERSE back to the order the indices were given in (mod.rs:3375),
         * so the batch lands in the order the player saw. */
        for (int i = 0, j = nc - 1; i < j; i++, j--) {
            int t = cids[i]; cids[i] = cids[j]; cids[j] = t;
        }

        /* The active count was already adjusted per removal above (Rust's
           positional EnergyZone::remove_at). */
        int is_under_member = move_zone_is(destination, "under_member");
        if (is_under_member) {
            /* mod.rs:3378-3389 — an empty selection drops the pending
               「そうした場合」 actions and records the decline; the landing
               itself is place_energy_under_member_selected (:3388), whose
               Rule 10.5.3/10.5.4 host resolution and energy-deck fallback
               live in rb_move_place_energy_under_member_selected. */
            if (nc == 0) {
                rb_queue_take_pending_actions(g);
                if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    g->queue.entries[g->queue.cur].optional_cost_result = 0;
            } else {
                rb_move_place_energy_under_member_selected(g, actor, cids, nc,
                                                           multiple_targets,
                                                           under_hosts);
            }
        } else {
            /* mod.rs:3390-3395 */
            for (int i = 0; i < nc; i++)
                rb_place_card_in_zone(g, pl, cids[i], destination, -1);
        }

        /* mod.rs:3396-3400 — clear modifiers, record the movement, then
         * REPLACE the resolver's moved-card list with this batch
         * (`self.selection.moved_cards = cids.into()` is an assignment, not
         * an extend). Rust calls `gs.record_card_movement`, which is ONLY
         * `cards_moved_this_turn.push` (modifiers.rs:1932-1934) — it does NOT
         * touch recently_moved_cards and does NOT emit an event. The C was
         * appending the whole turn's history into recently_moved here, so a
         * following `preceding_moved` / `those_cards` step read every card the
         * activation had moved instead of this batch. (For the under_member
         * arm the movement EVENT is emitted by place_energy_under_member_selected,
         * mod.rs:3461-3478, exactly as Rust does.) */
        for (int i = 0; i < nc; i++) {
            rb_mods_clear_card(&g->mods, cids[i]);
            rb_moved_this_turn_set(g, cids[i]);
        }
        g->n_those_cards = 0;
        for (int i = 0; i < nc && i < RB_MAX_RECENTLY_MOVED; i++)
            g->those_cards[g->n_those_cards++] = cids[i];
    } else {
        /* mod.rs:3401-3403 */
        rb_effect_selected_energy_zone_cards(g, actor, indices, n_indices);
    }
    rb_clear_pending_choice(g);
}

/* ── place_taken_drop_reveal_provenance ──
   The head of Rust `place_taken_cards` (move/mod.rs:1954-1960), which the C
   inlines per call site rather than sharing:

       for &card_id in taken {
           let was_cost_revealed = gs.revealed_cost_cards.contains(&card_id);
           if was_cost_revealed { gs.remove_revealed_card(card_id); }
           gs.remove_revealed_cost_card(card_id);
       }

   The gate is asymmetric and both halves matter:
     * `remove_revealed_cost_card` runs UNCONDITIONALLY -- every taken id drops
       its cost-reveal provenance;
     * `remove_revealed_card` runs ONLY for a cost-revealed id. A yell reveal
       (not a cost) must keep its entry in revealed_cards[], because those cards
       are still physically in the resolution zone for the rest of the live.

   Do NOT spread this call onto every rb_place_card_in_zone call site. It is
   once per BATCH, at the two C sites that are the place_taken_cards twins, and
   both removals are "remove the FIRST match" -- calling either twice on an id
   that appears twice in the list would strip two entries where Rust strips one. */
static void place_taken_drop_reveal_provenance(GameState *g, const int *taken, int n) {
    if (!g || !taken || n <= 0) return;
    for (int i = 0; i < n; i++) {
        int was_cost_revealed = 0;
        for (int k = 0; k < g->n_revealed_cost_cards; k++)
            if (g->revealed_cost_cards[k] == taken[i]) { was_cost_revealed = 1; break; }
        if (was_cost_revealed) rb_remove_revealed_card(g, taken[i]);
        rb_remove_revealed_cost_card(g, taken[i]);
    }
}

/* ── execute_move_cards (main entry) ── */
void rb_move_execute_move_cards(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    int count = e->count >= 0 ? e->count : 0;
    const char *source = rb_effect_source_str(e) ? rb_effect_source_str(e) : "hand";
    const char *destination = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "discard";
    int use_p2 = 0;
    if (e->target && !strcmp(e->target, "opponent")) use_p2 = 1;

    int out_ids[RB_MAX_ZONE];
    int n = rb_move_resolve_cards_from_source(g, actor, e, mc_effect_move_cause(g, e),
                                               count, out_ids, RB_MAX_ZONE);
    if (n <= 0) return;

    /* move_cards.rs:2023 resolves the destination seat ONCE; the core owns
       the physical transfer, reveal purge, mods clear, moved_cards, movement
       events, recalc, debut side effects and movement-triggered 自動 watchers. */
    int dest_pl = use_p2 ? 1 : actor;
    /* move/mod.rs:1954-1960 -- place_taken_cards drops the reveal provenance of
     * every card in the batch BEFORE any of them is placed. */
    place_taken_drop_reveal_provenance(g, out_ids, n);
    rb_move_cards_core_transfer(g, actor, dest_pl, out_ids, n, source,
                                destination, NULL, e->target,
                                mc_effect_move_cause(g, e), 1);
}

/* ── execute_move_cards_both ──
 *
 * Port of AbilityResolver::execute_move_cards_both
 * (engine/src/ability/move_cards.rs:3411-3445). This is the OPPONENT-FIRST
 * path, and it is deliberately the opposite of rb_misc_handle_both_targets
 * (misc.c, Rust misc.rs:234-301), which is SELF-FIRST: the two are reached
 * through different Rust guards, and only the multi-target-to-deck shape gets
 * here, because execute_move_cards (move_cards.rs:2008-2013) hands it
 * `multiple_targets && target == "deck"`.
 *
 * The previous body just forwarded to rb_move_execute_move_cards, so the
 * opponent's half never ran and the order was never opponent-first — abilities
 * 448 and 828 each moved one card instead of two. Rust's clone rewrites only
 * `target` (no `action_by` rewrite here, unlike misc.rs:283-285), so the clone
 * below does the same.
 *
 * The arms call rb_move_execute_move_cards_ported, NOT the short
 * rb_move_execute_move_cards above: Rust's execute_move_cards_both re-enters
 * Rust's execute_move_cards (move_cards.rs:3425/:3441), and
 * rb_move_execute_move_cards_ported is the C twin of THAT function — it is what
 * move_missing.c:139-142 dispatches here from, in the same prologue position as
 * move_cards.rs:2008-2013. The short sibling is a separate, much weaker
 * implementation with no Rust counterpart on this path, and running the arms
 * through it would move the wrong cards. Each arm carries target
 * "opponent"/"self", so that prologue's `target == "deck"` test is false and the
 * pair cannot recurse. */
void rb_move_execute_move_cards_both(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    /* move_cards.rs:3422-3425 (move/mod.rs:1080) - the opponent half runs with
       spawn_context.target = "opponent"; the C carrier is
       RbQueueEntry.spawn_target (pause_for_choice reads it back). Rust restores
       the original target after the half (:1091/:1101), so do the same. */
    int cur = g->queue.cur;
    char saved_spawn[sizeof(g->queue.entries[0].spawn_target)];
    saved_spawn[0] = '\0';
    if (cur >= 0 && cur < g->queue.n_entries) {
        snprintf(saved_spawn, sizeof(saved_spawn), "%s", g->queue.entries[cur].spawn_target);
        snprintf(g->queue.entries[cur].spawn_target,
                 sizeof(g->queue.entries[cur].spawn_target), "%s", "opponent");
    }
    /* move_cards.rs:3422-3425 — OPPONENT FIRST. */
#ifdef RB_PROFILE_TIGHT
    {
        RB_TIGHT_HEAP_COPY(AbilityEffect, opp_heap, e);
        if (!opp_heap) return;
        opp_heap->target = (char *)"opponent";
        rb_move_execute_move_cards_ported(g, actor, opp_heap);
    }
#else
    AbilityEffect opp_eff = *e;
    opp_eff.target = (char *)"opponent";
    rb_move_execute_move_cards_ported(g, actor, &opp_eff);
#endif
    if (cur >= 0 && cur < g->queue.n_entries)
        snprintf(g->queue.entries[cur].spawn_target,
                 sizeof(g->queue.entries[cur].spawn_target), "%s", saved_spawn);

    /* move_cards.rs:3427-3435 — if the opponent half raised a choice, the self
     * half waits for the answer. Rust REPLACES the pending actions with the one
     * self clone (set_pending_actions(vec![self_eff])), it does not append, so
     * rb_queue_store_pending_actions' clear-then-store is the right twin. */
    if (rb_has_pending_choice(g)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, self_heap, e);
        if (!self_heap) return;
        self_heap->target = (char *)"self";
        AbilityEffect *parked[1] = { self_heap };
        rb_queue_store_pending_actions(g, parked, 1);
#else
        AbilityEffect self_eff = *e;
        self_eff.target = (char *)"self";
        AbilityEffect *parked[1] = { &self_eff };
        rb_queue_store_pending_actions(g, parked, 1);
#endif
        return;
    }
    /* move_cards.rs:3436-3441 — no choice raised, so self runs now. */
#ifdef RB_PROFILE_TIGHT
    {
        RB_TIGHT_HEAP_COPY(AbilityEffect, self_heap, e);
        if (!self_heap) return;
        self_heap->target = (char *)"self";
        rb_move_execute_move_cards_ported(g, actor, self_heap);
    }
#else
    AbilityEffect self_eff = *e;
    self_eff.target = (char *)"self";
    rb_move_execute_move_cards_ported(g, actor, &self_eff);
#endif
}

/* ── execute_selected_cards_from_zone ── */
void rb_move_execute_selected_cards_from_zone(
    GameState *g, int actor, const char *zone, const int *indices, int n_indices,
    const char *card_type_filter, int cost_limit, const char *cost_limit_op,
    int cost_total, const char *cost_total_op,
    const char *group, const char **characters, int n_characters,
    const char *target_player_id) {
    extern int rb_move_maybe_prompt_deck_order(GameState *g, int actor, const AbilityEffect *e,
                                              const int *taken, int n_taken);
    if (!g || !zone || !indices || n_indices <= 0) return;

    /* mod.rs:2666-2676 — the destination is a THREE-link chain:
     *   1. gs.entry_destination()            -> the C twin is rb_entry_destination
     *   2. self.in_flight.spawn_context.destination
     *   3. gs.entry_effect().destination     -> already folded into (1)
     * and only then the zone-dependent default of mod.rs:2718-2724.
     *
     * Link 2 was MISSING here, and it is the link that carries a SEQUENTIAL's
     * sub-action destination. `entry_destination()` reads the CURRENT queue
     * entry's ability effect; for a sequential that effect is the `sequential`
     * node, which names no destination, so link 1 is None and the chain fell
     * straight through to the default. Rust instead re-reads the destination
     * `execute_move_cards` stamped on spawn_context (mod.rs:2196) — the
     * destination of the very move_cards step that raised this prompt.
     *
     * The C slot for it is `queue.resume_move_destination`: rb_move_prompt_
     * carry_resume_context (move.c:662-666) writes it from `e->destination`
     * UNCONDITIONALLY at every card-selection prompt, and it is the SAME value
     * choice.c's own `choice_effect_destination` (choice.c:3126-3130) reads on
     * the discard/live answers. Without it the put-back half of a
     * 「1枚 ℃引き、1枚を山札の下に戻す」 chain answered its hand SelectCard and
     * put the chosen card in the WAITROOM: measured on parity_draw_flat, every
     * deck_bottom chain lost the card's destination
     *   [PROBE_DEST] zone=hand entry_dest=(null) resume_dest=deck_bottom
     * and left the deck one card short (19 where the twin expects 20).
     *
     * mod.rs:2718-2724 — with no destination named anywhere, a selection out
     * of the DISCARD defaults to the HAND and every other source to the
     * DISCARD. The C used "discard" for both, so a discard-sourced prompt with
     * no destination put the cards straight back where they came from. */
    const char *destination = rb_entry_destination(g);
    if (!destination && g->queue.resume_move_destination[0])
        destination = g->queue.resume_move_destination;
    if (!destination)
        destination = move_zone_is(zone, "discard") ? "hand" : "discard";

    const char *target = target_player_id ? target_player_id : "self";
    int pl = rb_resolve_target_player(g, target);
    if (pl < 0) pl = actor;
    /* Clear the answered choice HERE, before the placement can raise a NEW one.
       The old clear sat at the END of this function, so it killed the
       SelectPosition a deploy into a partly-free stage had just emitted
       (measured: [CLEAR_PENDING] kind=5 target=left_side,right_side right after
       [SEL_FROM_ZONE]). The dispatcher usually clears the choice before the
       handler runs, so this is a no-op there; it still does the old cleanup for
       callers that left the choice standing, and it can no longer reach a
       prompt produced below. Rust's execute_selected_cards_from_zone has no
       clear at all. */
    rb_clear_pending_choice(g);
    fprintf(stderr, "[SEL_FROM_ZONE] actor=%d target='%s' pl=%d zone='%s' n_indices=%d dest='%s'\n",
            actor, target, pl, zone, n_indices, destination);

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_RECENTLY_MOVED);
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    if (!filtered || !cards) return;
#else
    int filtered[RB_MAX_RECENTLY_MOVED];
    int cards[RB_MAX_ZONE];
#endif
    int nf = 0;
    int nc = rb_zone_cards(g, pl, zone, cards, RB_MAX_ZONE);
    for (int i = 0; i < n_indices && nf < RB_MAX_RECENTLY_MOVED; i++) {
        int idx = indices[i];
        if (idx < 0 || idx >= nc) continue;
        int cid = cards[idx];
        if (card_type_filter && !rb_card_matches_type(cid, card_type_filter)) continue;
        if (cost_limit >= 0 && !rb_card_matches_cost_limit(cid, cost_limit, cost_limit_op ? cost_limit_op : "<=")) continue;
        if (cost_total >= 0) {
            Card selected_card;
            if (rb_decode_card_by_index((uint32_t)cid, &selected_card)) {
                int total_ok = cost_total_op ? (cost_total_op[0] == '>' ? selected_card.cost > cost_total :
                                                cost_total_op[0] == '<' ? selected_card.cost < cost_total :
                                                selected_card.cost == cost_total) : selected_card.cost == cost_total;
                rb_free_card(&selected_card);
                if (!total_ok) continue;
            }
        }
        if (group && !rb_card_matches_group_str(cid, group)) continue;
        if (characters && n_characters > 0 && !rb_card_matches_characters(cid, characters, n_characters)) continue;
        filtered[nf++] = idx;
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, card_ids, RB_MAX_RECENTLY_MOVED);
    if (!card_ids) return;
#else
    int card_ids[RB_MAX_RECENTLY_MOVED];
#endif
    int n_ids = rb_resolve_indices_to_ids(g, pl, zone, filtered, nf, card_ids);
    fprintf(stderr, "[SEL_FROM_ZONE] nf=%d n_ids=%d first=%d ct='%s' cl=%d grp='%s'\n",
            nf, n_ids, n_ids > 0 ? card_ids[0] : -1,
            card_type_filter ? card_type_filter : "-", cost_limit,
            group ? group : "-");
    if (n_ids <= 0) return;

    /* handlers.rs:451-488 -- a multi-card move to the deck with
       placement_order=any_order asks for the ORDER first, then removes the
       cards from the zone (the answer places them). The hand path walks the
       indices high-to-low and rb_order_prompt_begin reverses back to prompt
       order (handlers.rs:452-458). */
    if (g->queue.resume_move_order_any) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(AbilityEffect, order_view_heap);
        RB_TIGHT_HEAP_ARRAY(int, order_idx, RB_MAX_RECENTLY_MOVED);
        RB_TIGHT_HEAP_ARRAY(int, order_ids, RB_MAX_RECENTLY_MOVED);
        if (!order_view_heap || !order_idx || !order_ids) return;
#define order_view (*order_view_heap)
#else
        AbilityEffect order_view;
        int order_idx[RB_MAX_RECENTLY_MOVED];
        int order_ids[RB_MAX_RECENTLY_MOVED];
#endif
        memset(&order_view, 0, sizeof(order_view));
        rb_effect_set_dest_str(&order_view, destination);
        rb_effect_set_source_str(&order_view, zone);
        rb_effect_append_extra_borrowed(&order_view, "placement_order", "any_order");
        int n_order = nf < RB_MAX_RECENTLY_MOVED ? nf : RB_MAX_RECENTLY_MOVED;
        for (int i = 0; i < n_order; i++) order_idx[i] = filtered[i];
        if (!strcmp(zone, "hand")) {
            for (int i = 0; i < n_order; i++)
                for (int k = i + 1; k < n_order; k++)
                    if (order_idx[k] > order_idx[i]) {
                        int t = order_idx[i]; order_idx[i] = order_idx[k]; order_idx[k] = t;
                    }
        }
        int n_order_ids = rb_resolve_indices_to_ids(g, pl, zone, order_idx, n_order, order_ids);
        if (rb_move_maybe_prompt_deck_order(g, pl, &order_view, order_ids, n_order_ids)) {
            rb_zone_remove_at_indices(g, pl, zone, filtered, nf);
            return;
        }
#ifdef RB_PROFILE_TIGHT
#undef order_view
#endif
    }

    int dest_is_stage = !strcmp(destination, "stage") || !strcmp(destination, "empty_area") || !strcmp(destination, "same_area");
    int dest_is_deck_top_or_bottom = !strcmp(destination, "deck_top_or_bottom");
    /* Rust move_cards.rs:2607-2688 dispatches on `Zone::from_str(dest)`:
       2607-2619 Stage/EmptyArea/SameArea (guarded by `zone_enum != Some(Zone::Deck)`),
       2620-2649 Deck, 2650-2662 deck_top_or_bottom, 2663-2688 the `_` fallback
       that owns the success-zone replacement check. "deck"/"main_deck" therefore
       never reaches the `_` arm, and a `deck` SOURCE never reaches the stage arm. */
    int source_is_deck = !strcmp(zone, "deck") || !strcmp(zone, "main_deck");
    int dest_is_deck = !strcmp(destination, "deck") || !strcmp(destination, "main_deck");
    int dest_is_under_member = !strcmp(destination, "under_member");
    /* move_cards.rs:2023 — pos_to_use is resolved once for the batch. */
    int um_pos = dest_is_under_member ? rb_move_under_member_pos(g, pl) : -1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_RECENTLY_MOVED);
    if (!moved) return;
#else
    int moved[RB_MAX_RECENTLY_MOVED];
#endif
    int nm = 0;

    if (dest_is_stage && !source_is_deck) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, out_ids, RB_MAX_RECENTLY_MOVED);
        if (!out_ids) return;
#else
        int out_ids[RB_MAX_RECENTLY_MOVED];
#endif
        /* The effect's own allow_occupied_stage rides through to the placement:
           a deploy that may land on an occupied slot (PL!SP-sd1-002-SD
           「既にメンバーがいるエリアにも登場できる」) has to OFFER it, which the
           hardcoded 0 here made impossible (parity_deploy_move_missing
           test_deploy_replaces_occupant). */
        nm = rb_move_execute_stage_placement_choices(g, actor, card_ids, n_ids,
                                                      zone, destination, -1,
                                                      target,
                                                      g->queue.resume_move_allow_occupied,
                                                      out_ids, RB_MAX_RECENTLY_MOVED);
    } else if (dest_is_deck_top_or_bottom) {
        if (n_ids > 0) {
            rb_move_prompt_deck_top_or_bottom(g, actor, card_ids[0], target, zone, 0);
            /* position.rs:428-444 -- the answer reads the whole batch off
               `gs.looked_at_cards`; the C Choice has no such field, so the
               batch rides the prompt's filtered_indices. The cards are NOT
               removed here: position.rs:469-527 removes each from its source
               zone when the placement answer arrives. */
            g->queue.pending.n_filtered_indices = n_ids < RB_MAX_ZONE ? n_ids : RB_MAX_ZONE;
            for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
                g->queue.pending.filtered_indices[i] = card_ids[i];
            return;
        }
    } else {
        /* Rust move_cards.rs:2671-2681 — the success-zone replacement offer
           (錯覚CROSSROADS and friends) is the FIRST thing the `_` arm does,
           before the cards leave `zone`. This is the second of the two
           construction points named at placement.rs:246-248. */
        if (!dest_is_deck && n_ids > 0 &&
            rb_move_maybe_prompt_success_replacement(g, pl, card_ids[0], destination, target))
            return;
        rb_zone_remove_at_indices(g, pl, zone, filtered, nf);
        /* move/mod.rs:1954-1960 -- see place_taken_drop_reveal_provenance. */
        place_taken_drop_reveal_provenance(g, card_ids, n_ids);
        for (int i = 0; i < n_ids; i++) {
            /* util.rs:2341-2359 — placement.rs:307-309, used in place of
               rb_place_card_in_zone, which has no under_member arm and would
               drop the card on the floor between the source and under_cards. */
            if (dest_is_under_member)
                rb_move_place_card_under_member(g, pl, card_ids[i], um_pos);
            else
                rb_place_card_in_zone(g, pl, card_ids[i], destination, -1);
            /* handlers.rs:659-660 util::move_cards -> utility.rs:244
               gs.purge_revealed_snapshot(card_id): the physical transfer
               invalidates any reveal snapshot entry (yell / reveal_until /
               cheer) for this card. Without it the Q125 hand->discard answer
               left 7 stale yell snapshots and the next revealed-source /
               revealed_count read saw cards that had already moved. */
            rb_purge_revealed_snapshot(g, card_ids[i]);
            moved[nm++] = card_ids[i];
        }
    }

    for (int i = 0; i < nm; i++) {
        rb_mods_clear_card(&g->mods, moved[i]);
        if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = moved[i];
        /* move/mod.rs:910-935 -- Rust records the movement AND pushes a real
           MovementEvent per moved card (skipped only for `same_area`, an
           internal repositioning):
               for card_id in moved_cards { gs.record_card_movement(*card_id); }
               self.selection.moved_cards.extend(...);
               let cause_pid = current_entry().map(..).unwrap_or_default();
               if destination != "same_area" {
                   for &cid in moved_cards { gs.push_movement_event(cid, source,
                       destination, cause_cid, &cause_pid, true); }
               }
           mc_record_movement only filled the recently-moved ring, so the
           movement batch, the turn-area log and the opponent-cause hook never
           saw a card moved by an ANSWERED selection: the per-move watcher on
           the debut's own discard armed nothing (parity_trigger_paths
           hs_pb1_003_debut_discards_feed_auto_gain). */
        if (!strcmp(destination, "same_area")) {
            mc_record_movement(g, moved[i]);
            /* full record skipped for same_area (mod.rs:922-924): keep the
               two bookkeeping writes the partial record does not do. */
            rb_moved_this_turn_set(g, moved[i]);
            if (g->n_resolution_moved < RB_MAX_RECENTLY_MOVED)
                g->resolution_moved[g->n_resolution_moved++] = moved[i];
        } else {
            int cause_seat = -1;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                const char *pid = g->queue.entries[g->queue.cur].player_id;
                if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                    cause_seat = pid[1] - '1';
            }
            /* The entry can be taken by the time the answer runs; queue.actor
               is the surviving mover seat (see mods_push_movement_event). */
            if (cause_seat < 0 && g->queue.actor >= 0 && g->queue.actor <= 1)
                cause_seat = g->queue.actor;
            if (cause_seat < 0) cause_seat = rb_owner_of_card(g, moved[i]);
            rb_record_card_movement(g, moved[i],
                rb_zone_id_to_movement_zone(rb_zone_id_from_str(zone)),
                rb_zone_id_to_movement_zone(rb_zone_id_from_str(destination)),
                cause_seat, 1);
        }
    }
    rb_recalc_constants(g);
    /* The movement batch was just recorded above, so arm the 自動 watchers over
       it -- the same call the non-prompt twin makes at move_missing.c:465 and
       the one Rust reaches from the queue's post-loop scan
       (core/game_state/abilities/queue.rs:202-244). The enqueued entries are
       resolved by the caller's following drain; without the scan the batch was
       recorded and never dispatched (parity_trigger_paths
       hs_pb1_003_debut_discards_feed_auto_gain: the per-discard watcher on the
       debut's own discard armed nothing). */
    if (nm > 0)
        rb_trigger_auto_abilities_for_movement(g, actor);
}

static int move_place_looked_at(GameState *g, int pl, int cid, const char *destination,
                                const AbilityEffect *e) {
    if (!strcmp(destination, "looked_at")) {
        rb_look_add(g, pl, cid);
        return 1;
    }
    if (!strcmp(destination, "deck") || !strcmp(destination, "deck_top") ||
        !strcmp(destination, "deck_bottom")) {
        RbBag *deck = &g->p[pl].deck;
        if (deck->n >= RB_MAX_ZONE) return 0;
        if (!strcmp(destination, "deck_bottom")) {
            deck->cards[deck->n++] = cid;
            return 1;
        }
        const char *position = e ? rb_effect_extra(e, "position") : NULL;
        int nth = position ? atoi(position) : 0;
        int idx = 0;
        if (nth > 0) {
            idx = nth - 1;
            if (idx > deck->n) idx = deck->n;
        }
        for (int i = deck->n; i > idx; i--) deck->cards[i] = deck->cards[i - 1];
        deck->cards[idx] = cid;
        deck->n++;
        return 1;
    }
    return rb_place_card_in_zone(g, pl, cid, destination, -1);
}

static void move_track_looked_at(GameState *g, int cid, const AbilityEffect *e) {
    rb_mods_clear_card(&g->mods, cid);
    const char *state = e ? rb_effect_extra(e, "state_change") : NULL;
    if (state) rb_mods_set_orientation(&g->mods, cid, state);
    mc_record_movement(g, cid);
    if (g->n_those_cards < RB_MAX_RECENTLY_MOVED)
        g->those_cards[g->n_those_cards++] = cid;
    rb_moved_this_turn_set(g, cid);
}

/* ── handle_select_cards_looked_at ── */
/* Rule 5.7: 見る only informs -- a card that is looked at is not moved by the
   look itself, so the declined / remainder path below puts it back instead of
   discarding it. Rule 4.8.3 (multi-card moves out of the main deck happen one
   card at a time) does not apply here: the cards are already in the looked-at
   pool, not in the deck. */
/* Q86/Q122 (move/handlers.rs:785-801): no refresh while looking -- the cards
   never left the deck; refresh only once the looked-at cards hit discard and
   the deck empties. */
void rb_move_handle_select_cards_looked_at(
    GameState *g, int actor, const int *indices, int n_indices,
    const char *ctx_destination, int ctx_discard_remaining) {
    if (!g || n_indices < 0 || (n_indices > 0 && !indices)) return;
    AbilityEffect *e = g->queue.resume_eff;
    int mode = g->queue.resume_mode;
    int pl = mode == 6 ? g->queue.resume_draw_target : actor;
    if (pl < 0 || pl > 1) return;
    const char *destination = e && rb_effect_dest_str(e) ? rb_effect_dest_str(e) :
                              (ctx_destination ? ctx_destination : "hand");
    const char *discard = e ? rb_effect_extra(e, "discard_remaining") : NULL;
    int explicit_discard = discard != NULL || ctx_discard_remaining >= 0;
    int discard_remaining = discard ? (!strcmp(discard, "true") || !strcmp(discard, "1")) :
                            (ctx_discard_remaining >= 0 ? ctx_discard_remaining : 1);
    const char *rem_dest = e ? rb_effect_extra(e, "remainder_destination") : NULL;
    int cards[RB_MAX_ZONE], selected[RB_MAX_ZONE], ns = 0;
    int n = rb_looked_at_pool(g, pl, cards, RB_MAX_ZONE);
    int limit = mode == 6 ? g->queue.resume_draw_count : g->queue.pending.count;
    if (limit < 0) limit = n;
    if (n_indices > limit || n_indices > RB_MAX_ZONE) return;
    for (int i = 0; i < n_indices; i++) {
        int idx = indices[i];
        if (idx < 0 || idx >= n || (e && !rb_move_looked_at_matches(g, cards[idx], e))) return;
        for (int j = 0; j < i; j++) if (indices[j] == idx) return;
    }
    for (int i = 0; i < n; i++)
        for (int j = 0; j < n_indices; j++)
            if (indices[j] == i) selected[ns++] = cards[i];
    for (int i = 0; i < ns; i++) {
        int cid = selected[i];
        if (!rb_look_remove(g, pl, cid)) continue;
        if (!move_place_looked_at(g, pl, cid, destination, e)) {
            rb_look_add(g, pl, cid);
            return;
        }
        move_track_looked_at(g, cid, e);
        if (g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
    if (mode == 6) {
        g->queue.resume_draw_count -= ns;
        g->queue.resume_draw_self_id += ns;
    }
    n = rb_looked_at_pool(g, pl, cards, RB_MAX_ZONE);
    int matching = 0;
    for (int i = 0; i < n; i++)
        if (!e || rb_move_looked_at_matches(g, cards[i], e)) matching++;
    if (mode == 6 && ns > 0 && g->queue.resume_draw_count > 0 && matching > 0) {
        int remaining = g->queue.resume_draw_count;
        if (remaining > matching) remaining = matching;
        rb_move_prompt_card_selection(g, actor, "looked_at", remaining, 1, e);
        rb_recalc_constants(g);
        return;
    }
    int total_selected = mode == 6 ? g->queue.resume_draw_self_id : ns;
    if (!rem_dest) {
        if (!total_selected && !explicit_discard) {
            extern int rb_look_from_deck(const GameState *g, int pl);
            rem_dest = rb_look_from_deck(g, pl) ? "deck_top" : "hand";
        } else rem_dest = discard_remaining ? "discard" : "deck_top";
    }
    if (strcmp(rem_dest, "looked_at")) {
        for (int i = 0; i < n; i++) {
            int cid = cards[i];
            if (!rb_look_remove(g, pl, cid)) continue;
            if (move_place_looked_at(g, pl, cid, rem_dest, NULL)) {
                if (!strcmp(rem_dest, "discard") || !strcmp(rem_dest, "waitroom"))
                    move_track_looked_at(g, cid, NULL);
            } else rb_look_add(g, pl, cid);
        }
    }
    rb_clear_pending_choice(g);
    g->queue.resume_mode = 0;
    g->queue.resume_eff = NULL;
    rb_recalc_constants(g);
}

/* ── rb_effect_move_cards (basic move_cards entry) ──
 *
 * The whole body is rb_move_execute_move_cards_ported (move_missing.c), the C
 * twin of Rust's AbilityResolver::execute_move_cards; it forwards the
 * multiple-target-to-deck shape to rb_move_execute_move_cards_both (move.c)
 * from the same prologue position Rust does (move_missing.c:139-142 vs
 * Rust's mod.rs:2056-2060).
 *
 * What used to sit after this call was a ~120-line PRE-PORT implementation of
 * the same effect: its own `drain_all`/`cnt` encoding, its own target=both /
 * opponent fan-out, its own deck-refresh loop, and its own destination
 * classification (`rb_zone_of_str` + `place_in_dst`). It was unreachable —
 * a bare `return;` preceded it in the same compound statement, so no branch,
 * fallthrough or label could ever reach it, and gcc had already dropped it
 * from the object:
 *   $ objdump -d --disassemble=rb_effect_move_cards src/ability/effects/move.o
 *     0000..acc0 <rb_effect_move_cards>:
 *       acc0:  jmp  acc5 <rb_effect_move_cards+0x5>     <- the one call
 *       acc5:  nop ... (padding)                        <- nothing else
 * Keeping it was the hazard, not the size: it is a SECOND implementation of
 * `move_cards` in the same TU, so a future fix to the ported one can be read
 * past in favour of the copy that reads like the pre-port file and does
 * nothing. `place_in_dst`, its only file-local helper, went with it (it had no
 * caller outside that body). */
void rb_effect_move_cards(GameState *g, int actor, AbilityEffect *e){
    rb_move_execute_move_cards_ported(g, actor, e);
}

/* ── §8 Flat ISA native move_cards primitives (no AbilityEffect) ── */
#include "rb_flat_isa.h"

static const char *flat_zone_str(uint8_t z) {
    switch (z) {
    case RB_ISA_Z_DECK:         return "deck";
    case RB_ISA_Z_HAND:         return "hand";
    case RB_ISA_Z_DISCARD:      return "discard";
    case RB_ISA_Z_STAGE:        return "stage";
    case RB_ISA_Z_ENERGY_ZONE:  return "energy_zone";
    case RB_ISA_Z_ENERGY_DECK:  return "energy_deck";
    case RB_ISA_Z_DECK_TOP:     return "deck_top";
    case RB_ISA_Z_DECK_BOTTOM:  return "deck_bottom";
    default:                    return NULL;
    }
}
static const char *flat_ctype_str(uint8_t ct) {
    switch (ct) {
    case RB_ISA_CT_MEMBER: return "member_card";
    case RB_ISA_CT_LIVE:   return "live_card";
    case RB_ISA_CT_ENERGY: return "energy_card";
    default:               return NULL;
    }
}
static const char *flat_op_str(uint8_t op) {
    switch (op) {
    case RB_ISA_OP_GE: return ">=";
    case RB_ISA_OP_GT: return ">";
    case RB_ISA_OP_LE: return "<=";
    case RB_ISA_OP_LT: return "<";
    case RB_ISA_OP_EQ: return "==";
    default:           return NULL;
    }
}
static const char *flat_state_str(uint8_t st) {
    if (st == RB_ISA_ST_ACTIVE) return "active";
    if (st == RB_ISA_ST_WAIT)   return "wait";
    return NULL;
}

int rb_flat_native_move(GameState *g, int actor, int host_cid,
                        const RbFlatMove *m, const char *group_str,
                        uint32_t global_aidx, uint32_t next_pc,
                        uint16_t move_id) {
    if (!g || !m) return 0;
    const char *src = flat_zone_str(m->src_zone);
    const char *dst = flat_zone_str(m->dst_zone);
    if (!src || !dst) return 0;
    const char *st_str = flat_state_str(m->state_change);

    /* Slice 1: energy_deck -> energy_zone (prompt-free) */
    if (m->src_zone == RB_ISA_Z_ENERGY_DECK && m->dst_zone == RB_ISA_Z_ENERGY_ZONE) {
        int seats[2], ns = 0;
        if (m->target == RB_ISA_T_BOTH) { seats[0] = actor; seats[1] = actor ^ 1; ns = 2; }
        else if (m->target == RB_ISA_T_OPPONENT) { seats[0] = actor ^ 1; ns = 1; }
        else { seats[0] = actor; ns = 1; }
        for (int s = 0; s < ns; s++) {
            int pl = seats[s];
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 1;
#else
            int ids[RB_MAX_ZONE];
#endif
            int nm = rb_move_resolve_from_energy_deck(g, pl, m->count, ids, RB_MAX_ZONE);
            rb_move_cards_core_transfer(g, pl, pl, ids, nm, src, dst, st_str,
                                        "self", RB_MOVE_CAUSE_EFFECT, 0);
        }
        return 1;
    }

    /* Slice 2: discard -> hand / deck_top / deck_bottom (self, numeric suspend/resume) */
    if (m->src_zone == RB_ISA_Z_DISCARD && m->target == RB_ISA_T_SELF) {
        int pl = (actor >= 0 && actor <= 1) ? actor : 0;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
        RB_TIGHT_HEAP_ARRAY(int, filtered, RB_MAX_ZONE);
        if (!cards || !filtered) return 0;
#else
        int cards[RB_MAX_ZONE];
        int filtered[RB_MAX_ZONE];
#endif
        int n = rb_zone_cards(g, pl, src, cards, RB_MAX_ZONE);
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbCardFilter, f_heap);
        if (!f_heap) return 0;
#define f (*f_heap)
#else
        RbCardFilter f;
#endif
        memset(&f, 0, sizeof f);
        const char *ctype = flat_ctype_str(m->card_type);
        if (ctype) strncpy(f.card_type, ctype, sizeof f.card_type - 1);
        if (m->flags & RB_ISA_MV_HAS_COST) {
            f.has_cost_limit = 1;
            f.cost_limit = m->cost_limit;
            const char *cop = flat_op_str(m->cost_op);
            if (cop) strncpy(f.cost_op, cop, sizeof f.cost_op - 1);
        }
        f.has_filter = (ctype != NULL) || f.has_cost_limit;
        int nf = rb_get_selection_indices_filter(cards, n, &f, 0, host_cid,
                                                 filtered, RB_MAX_ZONE);
        if (group_str && group_str[0])
            nf = move_apply_effect_groups(cards, filtered, nf, group_str);

        int can_skip = (m->flags & RB_ISA_MV_CAN_SKIP) ? 1 : 0;
        int outcome = rb_classify_selection(filtered, nf, m->count, 0);
        int prompt_count = 0;
        if (outcome == 1) {
            if (can_skip && nf > 0) {
                prompt_count = nf;
            } else {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_ZONE);
                if (!moved) return 1;
#else
                int moved[RB_MAX_ZONE];
#endif
                for (int i = 0; i < nf; i++) moved[i] = cards[filtered[i]];
                rb_zone_remove_at_indices(g, pl, src, filtered, nf);
                rb_move_cards_core_transfer(g, pl, pl, moved, nf, src, dst, st_str,
                                            "self", RB_MOVE_CAUSE_EFFECT, 0);
                return 1;
            }
        } else if (outcome == 2) {
            prompt_count = m->count;
        } else {
            if (can_skip && nf > 0) prompt_count = nf;
            else return 1;
        }

        /* Suspend VM: emit SelectCard prompt and park numeric resume frame. */
        char desc[128];
        snprintf(desc, sizeof desc, "Select %d card(s) from %s", prompt_count, move_zone_label(src));
        rb_emit_choice(g, pl, RB_CHOICE_SELECT_CARD, src, ctype, prompt_count, can_skip, NULL);
        rb_queue_pause_for_choice(g, &g->queue.pending);
        rb_choice_set_description(&g->queue.pending, desc);
        if (group_str && group_str[0]) {
            strncpy(g->queue.pending.filter_group, group_str,
                    sizeof(g->queue.pending.filter_group) - 1);
            g->queue.pending.filter_group[sizeof(g->queue.pending.filter_group) - 1] = '\0';
        }
        strncpy(g->queue.pending.target, "self", sizeof(g->queue.pending.target) - 1);
        strncpy(g->queue.pending.target_player_id, "self",
                sizeof(g->queue.pending.target_player_id) - 1);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        g->queue.pending.n_filtered_indices = nf > RB_MAX_ZONE ? RB_MAX_ZONE : nf;
        for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
            g->queue.pending.filtered_indices[i] = filtered[i];

        g->queue.resume_mode = RB_RESUME_FLAT_ISA;
        g->queue.resume_eff = NULL;
        g->queue.resume_actor = pl;
        g->queue.resume_host = host_cid;
        g->queue.resume_draw_count = (int)global_aidx;
        g->queue.resume_draw_target = (int)next_pc;
        g->queue.resume_draw_self_id = (int)move_id;
        return 1;
#ifdef RB_PROFILE_TIGHT
#undef f
#endif
    }

    return 0;
}

void rb_flat_native_move_resume(GameState *g, int actor,
                                const RbFlatMove *m,
                                const int *phys_indices, int n_phys) {
    if (!g || !m || !phys_indices || n_phys <= 0) return;
    const char *src = flat_zone_str(m->src_zone);
    const char *dst = flat_zone_str(m->dst_zone);
    if (!src || !dst) return;
    int pl = (actor >= 0 && actor <= 1) ? actor : 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, idxs, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_ZONE);
    if (!cards || !idxs || !moved) return;
#else
    int cards[RB_MAX_ZONE];
    int idxs[RB_MAX_ZONE], moved[RB_MAX_ZONE];
#endif
    int n = rb_zone_cards(g, pl, src, cards, RB_MAX_ZONE);
    int nm = 0;
    for (int i = 0; i < n_phys && nm < RB_MAX_ZONE; i++) {
        int idx = phys_indices[i];
        if (idx >= 0 && idx < n) {
            idxs[nm] = idx;
            moved[nm] = cards[idx];
            nm++;
        }
    }
    if (nm <= 0) return;
    rb_zone_remove_at_indices(g, pl, src, idxs, nm);
    rb_move_cards_core_transfer(g, pl, pl, moved, nm, src, dst,
                                flat_state_str(m->state_change), "self",
                                RB_MOVE_CAUSE_EFFECT, 0);
}

/* ============================================================================
 * R6: merged from src/ability/effects/move_missing.c (deleted).
 * All card-movement execution now lives in this single translation unit.
 * ============================================================================ */

extern int rb_order_prompt_begin(GameState *g, int actor, const int *cards, int n,
                                 int reverse_pool);
extern void rb_purge_revealed_snapshot(GameState *g, int card_id);

static int move_port_remove_any(GameState *g, int pl, int cid) {
    RbPlayer *P = &g->p[pl];
    for (int i = 0; i < P->hand.n; i++) if (P->hand.cards[i] == cid) {
        for (int k = i; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k + 1];
        P->hand.n--; return 1;
    }
    for (int i = 0; i < P->discard.n; i++) if (P->discard.cards[i] == cid) {
        for (int k = i; k < P->discard.n - 1; k++) P->discard.cards[k] = P->discard.cards[k + 1];
        P->discard.n--; return 1;
    }
    for (int i = 0; i < P->deck.n; i++) if (P->deck.cards[i] == cid) {
        for (int k = i; k < P->deck.n - 1; k++) P->deck.cards[k] = P->deck.cards[k + 1];
        P->deck.n--; return 1;
    }
    for (int i = 0; i < P->energy.n; i++) if (P->energy.cards[i] == cid) {
        rb_energy_remove_at(P, i); return 1;
    }
    for (int i = 0; i < P->live.n; i++) if (P->live.cards[i] == cid) {
        for (int k = i; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
        P->live.n--; return 1;
    }
    for (int i = 0; i < P->success.n; i++) if (P->success.cards[i] == cid) {
        for (int k = i; k < P->success.n - 1; k++) P->success.cards[k] = P->success.cards[k + 1];
        P->success.n--; return 1;
    }
    for (int i = 0; i < RB_STAGE_SIZE; i++) if (P->stage[i] == cid) {
        P->stage[i] = RB_EMPTY_SLOT;
        P->stage_wait[i] = 0;
        return 1;
    }
    return 0;
}

static int move_port_same_area(GameState *g, int pl, int cid, int area) {
    RbPlayer *P = &g->p[pl];
    int slot = -1;
    if (area >= 0 && area < RB_STAGE_SIZE && P->stage[area] == RB_EMPTY_SLOT) slot = area;
    if (slot < 0)
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == RB_EMPTY_SLOT) { slot = i; break; }
    if (slot < 0) {
        if (P->hand.n < RB_MAX_ZONE) { P->hand.cards[P->hand.n++] = cid; return 1; }
        rb_waitroom_add(P, cid);
        return 1;
    }
    P->stage[slot] = cid;
    P->stage_wait[slot] = 0;
    g->stage_arrived[pl][slot] = 1;
    return 1;
}

static int cmf_effect_deck_pos(const AbilityEffect *e) {
    const char *v = rb_effect_extra(e, "position");
    if (!v || !*v) return -1;
    for (const char *p = v; *p; p++)
        if (*p < '0' || *p > '9') return -1;
    long n = strtol(v, NULL, 10);
    if (n <= 0) return 0;
    if (n - 1 > RB_MAX_ZONE) n = (long)RB_MAX_ZONE + 1;
    return (int)(n - 1);
}

static int cmf_distinct_dedupe(const AbilityEffect *e) {
    const char *v = rb_effect_extra(e, "distinct");
    if (!v) return 0;
    return !strcmp(v, "card_name") || !strcmp(v, "true") || !strcmp(v, "distinct");
}

int rb_dedupe_by_normalized_name(const int *items, int n, int *out, int max);

static int cmf_zone_is_deck_dest(const char *destination) {
    if (!destination) return 0;
    return !strcmp(destination, "deck") ||
           !strcmp(destination, "deck_top") ||
           !strcmp(destination, "deck_bottom");
}

static int cmf_zone_is_order_eligible_source(const char *source,
                                             const AbilityEffect *e) {
    if (!source || !*source) return 0;
    if (!strcmp(source, "discard") ||
        !strcmp(source, "selected_cards") ||
        !strcmp(source, "hand") ||
        !strcmp(source, "under_member")) return 1;
    if (!strcmp(source, "looked_at")) return cmf_extra_true(e, "all");
    return 0;
}

int rb_move_maybe_prompt_deck_order(GameState *g, int actor, const AbilityEffect *e,
                                   const int *taken, int n_taken) {
    if (getenv("RB_MOVE_DEBUG") && e)
        fprintf(stderr, "[ORDER_PROMPT] n_taken=%d dest=%s src=%s po=%s\n", n_taken,
                rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "-", rb_effect_source_str(e) ? rb_effect_source_str(e) : "-",
                rb_effect_extra(e, "placement_order") ? rb_effect_extra(e, "placement_order") : "-");
    if (!g || !e || !taken) return 0;
    if (n_taken <= 1) return 0;
    if (!cmf_zone_is_deck_dest(rb_effect_dest_str(e))) return 0;
    const char *source = (rb_effect_source_str(e) && rb_effect_source_str(e)[0]) ? rb_effect_source_str(e) : "";
    if (!cmf_zone_is_order_eligible_source(source, e)) return 0;
    const char *po = rb_effect_extra(e, "placement_order");
    if (!po || strcmp(po, "any_order") != 0) return 0;
    rb_order_prompt_set_to_bottom(g, !strcmp(rb_effect_dest_str(e), "deck_bottom"));
    if (rb_order_prompt_begin(g, actor, taken, n_taken,
                             !strcmp(source, "hand") ? 1 : 0)) {
        int relay = !strcmp(source, "selected_cards") ||
                    !strcmp(source, "those_cards") ||
                    !strcmp(source, "recently_moved") ||
                    !strcmp(source, "preceding_moved");
        if (relay)
            for (int i = 0; i < n_taken; i++) move_port_remove_any(g, actor, taken[i]);
        return 1;
    }
    return 0;
}

void rb_move_execute_move_cards_ported(GameState *g, int actor, AbilityEffect *e) {
    if (!g || !e) return;
    const char *source = (rb_effect_source_str(e) && rb_effect_source_str(e)[0]) ? rb_effect_source_str(e) : "";
    const char *destination = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "discard";
    int raw_count = e->count;
    if (raw_count < 0 && cmf_extra_true(e, "self_cost") &&
        !cmf_extra_true(e, "all") && !cmf_extra_true(e, "multiple_targets"))
        raw_count = 1;
    if (raw_count < 0 && rb_effect_has_dynamic_count(e))
        raw_count = rb_effect_count(g, actor, g->activating_card, e, g->last_draw_count);
    int place_count = raw_count < 0 ? RB_MAX_ZONE : raw_count;

    if ((e->target && !strcmp(e->target, "both")) ||
        (e->target && !strcmp(e->target, "deck") && cmf_extra_true(e, "multiple_targets"))) {
        rb_move_execute_move_cards_both(g, actor, e);
        return;
    }

    int pl = actor;
    if (e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    if (pl < 0 || pl > 1) pl = actor;
    int vacated_at_entry = g->baton_last_vacated_area[pl];

    if (!strcmp(destination, "empty_area")) {
        int tp = rb_resolve_target_player(g, e->target ? e->target : "self");
        if (tp < 0 || tp > 1) tp = actor;
        int any_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[tp].stage[i] == RB_EMPTY_SLOT) { any_empty = 1; break; }
        if (!any_empty) return;
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return;
#else
    int ids[RB_MAX_ZONE];
#endif
    int n = rb_move_resolve_cards_from_source(g, actor, e, mc_effect_move_cause(g, e),
                                               raw_count, ids, RB_MAX_ZONE);
    if (getenv("RB_MOVE_DEBUG")) {
        fprintf(stderr, "[MCARD] actor=%d pl=%d source='%s' dest='%s' raw=%d n=%d first=%d target='%s' pending=%d\n",
                actor, pl, source, destination, raw_count, n, n > 0 ? ids[0] : -1,
                e->target ? e->target : "-", rb_has_pending_choice(g));
        if (n > 1) {
            fprintf(stderr, "[MCARD_IDS]");
            for (int mi = 0; mi < n; mi++) fprintf(stderr, " %d", ids[mi]);
            fprintf(stderr, "\n");
        }
    }
    if (rb_has_pending_choice(g)) return;

    if (n <= 0) {
        if (e->is_optional) g->queue.last_optional_cost_result = 2;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            if (e->is_optional) g->queue.entries[g->queue.cur].optional_cost_result = 0;
            if (g->queue.entries[g->queue.cur].optional_moves_all_moved >= 1)
                g->queue.entries[g->queue.cur].optional_moves_all_moved = 2;
        }
        return;
    }
    if (e->is_optional) g->queue.last_optional_cost_result = 1;

    if (rb_move_maybe_prompt_deck_order(g, pl, e, ids, n)) return;

    if (cmf_distinct_dedupe(e)) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, deduped, RB_MAX_ZONE);
        if (!deduped) return;
#else
        int deduped[RB_MAX_ZONE];
#endif
        int dn = rb_dedupe_by_normalized_name(ids, n, deduped, RB_MAX_ZONE);
        if (dn < place_count && raw_count > 0) return;
        for (int i = 0; i < dn; i++) ids[i] = deduped[i];
        n = dn;
    }

    int source_is_relay = !strcmp(source, "selected_cards") ||
                          !strcmp(source, "those_cards") ||
                          !strcmp(source, "recently_moved") ||
                          !strcmp(source, "preceding_moved") ||
                          !strcmp(source, "revealed_cards");
    const char *state = rb_effect_extra(e, "state_change");
    int is_max = cmf_extra_true(e, "max");
    int allow_occupied = cmf_extra_true(e, "allow_occupied_stage");
    int under_self = cmf_extra_true(e, "under_self");
    int deck_pos = cmf_effect_deck_pos(e);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[DECK_POS] pos=%d dest='%s' src='%s'\n",
                deck_pos, destination ? destination : "-", source ? source : "-");
    int vacated = g->baton_last_vacated_area[pl];
    if (vacated < 0) vacated = vacated_at_entry;
    int baton_self_tgt = cmf_extra_true(e, "self_target") ||
                         (e->self_target_field[0] &&
                          !strcmp(e->self_target_field, "true"));
    if (vacated < 0 && !strcmp(destination, "under_member") &&
        !strcmp(source, "discard") && baton_self_tgt && e->condition) {
        int baton_cond = 0;
        for (uint32_t ci = 0; ci < e->condition->n_fields; ci++)
            if (!strcmp(e->condition->fields[ci].key, "baton_touch_trigger") &&
                e->condition->fields[ci].v.tag == RB_TAG_TRUE) baton_cond = 1;
        if (baton_cond) {
            int arriving = g->baton_touch_arriving_card_id;
            for (int s = 0; arriving >= 0 && s < RB_STAGE_SIZE; s++)
                if (g->p[pl].stage[s] == arriving) { vacated = s; break; }
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[BATON_UNDER] arriving=%d vacated=%d\n", arriving, vacated);
        }
    }

    if (!strcmp(destination, "stage") && !allow_occupied) {
        int any_empty = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (g->p[pl].stage[i] == RB_EMPTY_SLOT) { any_empty = 1; break; }
        if (!any_empty) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, staged, RB_MAX_ZONE);
            if (!staged) return;
#else
            int staged[RB_MAX_ZONE];
#endif
            for (int i = 0; i < n; i++) { rb_waitroom_add(&g->p[pl], ids[i]); staged[i] = ids[i]; }
            rb_move_finalize_card_movement(g, actor, staged, n, destination, source,
                                           state, e->target);
            return;
        }
    }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, moved, RB_MAX_ZONE);
    if (!moved) return;
#else
    int moved[RB_MAX_ZONE];
#endif
    int nm = 0;
    for (int i = 0; i < n; i++) {
        int cid = ids[i];
        if (source_is_relay && strcmp(source, "revealed_cards") != 0)
            move_port_remove_any(g, pl, cid);
        if (rb_move_maybe_prompt_success_replacement(g, pl, cid, destination, e->target)) return;
        int placed = 0;
        if (!strcmp(destination, "same_area")) {
            placed = move_port_same_area(g, pl, cid, vacated);
        } else if (cmf_zone_is_deck_dest(destination) && deck_pos >= 0 && !is_max) {
            RbBag *deck = &g->p[pl].deck;
            if (deck->n < RB_MAX_ZONE) {
                int idx = deck_pos < deck->n ? deck_pos : deck->n;
                for (int k = deck->n; k > idx; k--) deck->cards[k] = deck->cards[k - 1];
                deck->cards[idx] = cid;
                deck->n++;
                placed = 1;
            }
        } else if (!strcmp(destination, "deck_top_or_bottom")) {
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[MOVE_TB] i=%d n=%d cid=%d source='%s' dest='%s' optional=%d target='%s' raw_count=%d\n",
                        i, n, cid, source ? source : "-", destination,
                        e->is_optional ? 1 : 0, e->target ? e->target : "-", raw_count);
            rb_move_prompt_deck_top_or_bottom(g, actor, cid, e->target, source, e->is_optional);
            g->queue.resume_eff = e;
            g->queue.resume_actor = actor;
            return;
        } else if (!strcmp(destination, "energy_zone") &&
                   !strcmp(source, "under_member")) {
            moved[nm++] = cid;
            continue;
        } else {
            int r = rb_move_place_card_with_stage_choice(g, actor, -1, e->target,
                cid, destination, vacated, is_max, place_count, state, deck_pos, source,
                allow_occupied, under_self);
            if (r == 1) return;
            placed = (r == 0);
        }
        if (!placed) {
            rb_place_card_in_zone(g, pl, cid,
                                  !strcmp(source, "those_cards") ? "discard" : source, -1);
            continue;
        }
        moved[nm++] = cid;
    }
    /* The core owns reveal purge, mods/gained-ability clear, moved_cards,
       movement events, recalc, debut side effects and the 自動 watcher scan. */
    rb_move_cards_core(g, actor, moved, nm, destination, source, state,
                       e->target, mc_effect_move_cause(g, e), 1);
}

int rb_move_resolve_source_looked_at(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                      int count, int *out_ids, int max) {
    if (!g || !e || !out_ids || max <= 0 || actor < 0 || actor > 1) return 0;
    int pl = use_p2 ? 1 : 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, cards, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, matching, RB_MAX_ZONE);
    if (!cards || !matching) return 0;
#else
    int cards[RB_MAX_ZONE], matching[RB_MAX_ZONE];
#endif
    int nm = 0;
    int n = rb_looked_at_pool(g, pl, cards, RB_MAX_ZONE);
    int is_all = e->count < 0;
    { const char *rb_xv = rb_effect_extra(e, "all"); if (rb_effect_has_extra(e, "all") && rb_xv) is_all |= !strcmp(rb_xv, "true") || !strcmp(rb_xv, "1"); }
    for (int i = 0; i < n; i++)
        if (rb_move_looked_at_matches(g, cards[i], e)) matching[nm++] = cards[i];
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[LOOKED_MOVE] pool=%d match=%d count=%d all=%d dest='%s' ct='%s' first=%d\n",
                n, nm, count, is_all, rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "-",
                e->card_type_field[0] ? e->card_type_field : "-",
                n > 0 ? cards[0] : -1);
    int take = is_all ? nm : (count < nm ? count : nm);
    if (take > max) take = max;
    if (take <= 0) return 0;
    if (e->is_optional) {
        extern int rb_queue_ensure_current_entry(GameState *g, const char *player_id);
        rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");
        rb_move_prompt_card_selection(g, actor, "looked_at", take, 1, e);
        const char *dest = rb_effect_dest_str(e) ? rb_effect_dest_str(e) : "discard";
        char desc[128];
        snprintf(desc, sizeof(desc), "Move up to %d looked-at card(s) to %s?", take, dest);
        rb_choice_set_description(&g->queue.pending, desc);
        if (e->card_type_field[0])
            snprintf(g->queue.pending.card_type, sizeof(g->queue.pending.card_type), "%s", e->card_type_field);
        g->queue.pending.cost_limit = rb_move_resolve_cost_limit_reference(g, e);
        snprintf(g->queue.pending.cost_limit_op, sizeof(g->queue.pending.cost_limit_op), "<=");
        { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"cost_limit_operator", "cost_operator"}, 2); if ((rb_xv != NULL)) snprintf(g->queue.pending.cost_limit_op, sizeof(g->queue.pending.cost_limit_op), "%s", rb_xv); }
        snprintf(g->queue.pending.target_player_id, sizeof(g->queue.pending.target_player_id), "%s", pl ? "p2" : "p1");
        g->n_recently_moved = 0;
        g->n_those_cards = 0;
        g->queue.resume_mode = 6;
        g->queue.resume_eff = e;
        g->queue.resume_actor = actor;
        g->queue.resume_draw_target = pl;
        g->queue.resume_draw_count = take;
        g->queue.resume_draw_self_id = 0;
        return 0;
    }
    int taken = 0;
    for (int i = 0; i < take; i++)
        if (rb_look_remove(g, pl, matching[i])) out_ids[taken++] = matching[i];
    return taken;
}

int rb_move_ask_optional_move_gate(GameState *g, int actor, AbilityEffect *e,
                                    const char *source_zone_str,
                                    const char *desc_en, const char *desc_ja) {
    if (!g || !e || !source_zone_str) return 0;
    if (!e->is_optional) return 0;
    if (!rb_move_optional_gate_source(source_zone_str)) return 0;
    if (g->queue.cur >= 0 && g->queue.cur < RB_QUEUE_DEPTH) {
        if (g->queue.resume_mode == 5) return 0;
    }
    int pl = actor;
    if (e->target && !strcmp(e->target, "opponent")) pl = actor ^ 1;
    RbPlayer *P = &g->p[pl];
    int available = 0;
    if (!strcmp(source_zone_str, "energy_deck")) available = P->energy_deck.n;
    else if (!strcmp(source_zone_str, "deck") || !strcmp(source_zone_str, "deck_top") || !strcmp(source_zone_str, "deck_bottom")) available = P->deck.n;
    else if (!strcmp(source_zone_str, "energy")) available = P->energy.n;
    else available = 1;
    if (available == 0) return 0;
    (void)desc_ja;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, 1, "pay_optional_cost");
    rb_queue_pause_for_choice(g, &g->queue.pending);
    rb_choice_set_description(&g->queue.pending, desc_en);
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_OPTIONAL_COST);
    g->queue.resume_mode = 5;
    g->queue.resume_actor = actor;
    return 1;
}
