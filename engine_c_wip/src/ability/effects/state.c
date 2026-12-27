#include "rabuka.h"
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

/* core/zones.c owns it; rabuka.h does not export it -- the same situation as
   rb_player_remove_member_from_stage_with_recycling, which the parity tests
   hand-declare locally. Declared here because the Rule 4.5.5.3 stage swap is
   shared with zones.c and must have ONE implementation. */
int rb_stage_position_change_with_bags(RbPlayer *P, int from_area, int to_area);
/* ability_queue.c owns it; rabuka.h does not export it (compound.c and
   effects/draw.c hand-declare it the same way). */
int rb_queue_ensure_current_entry(GameState *g, const char *player_id);

/* ── effects/rules.c owns the restriction side tables. Both symbols are
 *    non-static there but neither is in include/rabuka.h, the same situation as
 *    rb_stage_position_change_with_bags above and as the rb_cell_* / rb_decode_*
 *    set below. Declared, not re-implemented.
 *
 *    rb_rules_is_wait_immune             — the reader for Rust
 *      `GameState.wait_immune_members` (game_state/mod.rs:149). Rust writes the
 *      (member, owner) pair list in effects/restriction.rs:191 and reads it at
 *      change_state.rs:463 and :592; this is the C twin of those two reads.
 *    rb_rules_note_changed_state_members — the writer hook for Rust
 *      `AbilityResolver::selection.changed_state_members`, assigned (not pushed)
 *      at change_state.rs:687 and read by restriction.rs:68/73/74/78/83.
 */
int rb_rules_is_wait_immune(GameState *g, int member_cid, int waiter_pl);
void rb_rules_note_changed_state_members(GameState *g, const int *cids, int n);

/* The player index of the ability that is currently resolving.
 *
 *   core/game_state/abilities/mod.rs `ability_master_id()`:
 *       self.ability_queue.current_entry().map(|e| e.player_id.as_str())
 *   core/game_state/abilities/mod.rs `resolve_master_id()` (:630-647):
 *       ability_master_id().or_else(|| activating_card.and_then(owner_of_card))
 *
 * The wait-immunity readers below are Rust's `gs.ability_master_id()` sites
 * (change_state.rs:339 and :841), so the ENTRY is the first answer here too.
 * But the C has an INLINE activation path that runs an ability's effect with
 * no queue entry in flight (engine.c:1422, documented in PORT_STATUS under
 * "Continuation architecture"); Rust always has the entry published for the
 * whole resolution. In exactly that case (no current entry at all) fall back
 * to resolve_master_id's activating-card owner -- resolver.rs publishes
 * `gs.activating_card` for the WHOLE cost-then-effect resolution
 * (resolver.rs:1317), so it names the seat Rust's entry would carry. A
 * current entry with an empty player_id is Rust's placeholder dummy and stays
 * None (-1), exactly as ability_master_id's empty-string filter specifies.
 * Returns -1 for "no controller", which is what Rust's `None` means. */
static int s_ability_controller_pl(const GameState *g) {
    if (!g) return -1;
    int cur = g->queue.cur;
    if (getenv("RB_WAIT_IMMUNE"))
        fprintf(stderr, "[WAIT_IMM] controller cur=%d n=%d pid='%s' entry_card=%d act=%d\n",
                cur, g->queue.n_entries,
                (cur >= 0 && cur < g->queue.n_entries) ? g->queue.entries[cur].player_id : "-",
                (cur >= 0 && cur < g->queue.n_entries) ? g->queue.entries[cur].card_id : -1,
                g->activating_card);
    if (cur < 0 || cur >= g->queue.n_entries || cur >= RB_QUEUE_DEPTH)
        return rb_owner_of_card(g, g->activating_card);
    /* A placeholder entry (card_id < 0, minted by rb_queue_ensure_current_entry
       for a both-split bookkeeping seat) is not a resolved ability master: Rust
       has no such entry, and trusting its stamped player_id made the wait
       immunity of PL!HS-bp8-008-P read the WAITER as the protected member's own
       owner (measured: controller cur=0 n=1 pid='p2' entry_card=-1 during the
       opponent's wait effect, so the immunity filter skipped). Same fallback as
       the no-entry case above. */
    if (g->queue.entries[cur].card_id < 0)
        return rb_owner_of_card(g, g->activating_card);
    /* An inline debut/activation resolution has NO queue entry of its own;
       g->activating_card is the card being resolved, while `cur` can still name
       a leftover entry from an earlier queued ability. On the legitimate queue
       path rb_process_current_ability publishes activating_card = entry.card_id,
       so the two agree; a mismatch therefore means `cur` is stale and its
       player_id must not be used as this effect's controller. Measured: after
       Kanan's queued 登場 left a p2 entry behind, Maki's inline 登場
       「相手は自身のメンバーをウェイトにする」 read controller=p2 instead of
       the effect's true master p1, so the opponent's wait-immunity check
       compared immunity owner p2 against controller p2 and skipped (C suite
       parity_wait_activation::maki_opponent_own_wait_blocked_by_immunity). */
    if (g->activating_card >= 0 &&
        g->queue.entries[cur].card_id != g->activating_card)
        return rb_owner_of_card(g, g->activating_card);
    const char *pid = g->queue.entries[cur].player_id;
    if (!pid || !*pid) return -1;
    if (!strcmp(pid, "p1") || !strcmp(pid, "player1")) return 0;
    if (!strcmp(pid, "p2") || !strcmp(pid, "player2")) return 1;
    return -1;
}

/* Forward declarations of static helpers defined later in this file */
static int s_who(const char *target, int actor);
static int s_value(const AbilityEffect *e, int dflt);
static int s_has_group(const AbilityEffect *e, const char **out);
static int s_has_chars(const AbilityEffect *e, const char **out);
static int s_filter_requested(const AbilityEffect *e);
static int s_match_chars(int cid, const char *chars);
static int s_pass_filter(int cid, const char *grp, const char *chars);
static int s_excluded_group(int cid, const AbilityEffect *e);
static int s_excluded_chars(int cid, const AbilityEffect *e);
static int s_blade_color_idx(const char *bt);
static int s_heart_idx(const char *h);
static int s_eff_extra_true(const AbilityEffect *e, const char *k);
static int s_eff_extra_int(const AbilityEffect *e, const char *k, int dflt);
static const char *s_player_prefix(GameState *g, int card_id);
static void s_push_revert(GameState *g, int card_id, const char *duration, int kind,
                          int previous, int previous2, const char *text);
static int s_state_filter_matches(GameState *g, const AbilityEffect *e, int card_id,
                                  const char *card_type, const char *group_filter,
                                  int cost_limit, const char *cost_op,
                                  int blade_limit, const char *blade_op,
                                  int exclude_self_id);

/* Mirror util.rs::eq_ignoring_whitespace (util.rs:696-706) for card NAMES:
   compare code points while ignoring whitespace. The card corpus spells one
   unit two ways (`lily white` / `lilywhite`) and a full-width space (U+3000)
   is whitespace to Rust too, so skip ASCII whitespace bytes and the U+3000
   UTF-8 sequence. Enough for name equality; allocation free. */
static int s_name_eq_ignoring_ws(const char *a, const char *b) {
    if (!a || !b) return a == b;
    const unsigned char *pa = (const unsigned char *)a;
    const unsigned char *pb = (const unsigned char *)b;
    for (;;) {
        while (*pa == ' ' || *pa == '\t' || *pa == '\n' || *pa == '\r' ||
               (pa[0] == 0xE3 && pa[1] == 0x80 && pa[2] == 0x80)) pa += (*pa == 0xE3) ? 3 : 1;
        while (*pb == ' ' || *pb == '\t' || *pb == '\n' || *pb == '\r' ||
               (pb[0] == 0xE3 && pb[1] == 0x80 && pb[2] == 0x80)) pb += (*pb == 0xE3) ? 3 : 1;
        if (*pa == 0 || *pb == 0) return *pa == *pb;
        if (*pa != *pb) return 0;
        pa++; pb++;
    }
}

/* Mirror engine/src/ability/effects/state.rs::AbilityResolver::execute_change_state.
   Changes member card orientation (wait/active) on the stage.
   Rule 4.3.2: a card's orientation is exactly one of active or wait.
   Rule 5.2.1: an "activate"/"wait" instruction sets that orientation. */
void rb_effect_change_state(GameState *g, int actor, AbilityEffect *e, int host_cid){
    fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] entry: actor=%d host_cid=%d target=%s count=%d\n", actor, host_cid, e->target ? e->target : "self", e->count);
    /* ── Read effect fields ── */
    const char *state_change = NULL;
    { const char *rb_xv = rb_effect_extra(e, "state_change"); if (rb_effect_has_extra(e, "state_change") && rb_xv) { state_change=rb_xv; } }
    if(!state_change)
        { const char *rb_xv = rb_effect_extra(e, "state"); if (rb_effect_has_extra(e, "state") && rb_xv) { state_change=rb_xv; } }
    if(!state_change) state_change = "wait";

    const char *target = (e->target && *e->target) ? e->target : "self";
    int who = s_who(target, actor);
    int count = e->count >= 0 ? e->count : 0;
    int max = s_eff_extra_true(e, "max");
    int optional = s_eff_extra_true(e, "optional");
    int self_cost = s_eff_extra_true(e, "self_cost");

    const char *card_type_filter = e->card_type_field[0] ? e->card_type_field : NULL;
    if(!card_type_filter)
        { const char *rb_xv = rb_effect_extra(e, "card_type"); if (rb_effect_has_extra(e, "card_type") && rb_xv) { card_type_filter=rb_xv; } }

    const char *grp = NULL; s_has_group(e, &grp);
    const char *chars = NULL; s_has_chars(e, &chars);

    /* group_names is trigger-level metadata when targeting opponent */
    const char *group_filter = grp;
    if(target && !strcmp(target,"opponent")) group_filter = NULL;

    int cost_limit = -1;
    { const char *rb_xv = rb_effect_extra(e, "cost_limit"); if (rb_effect_has_extra(e, "cost_limit") && rb_xv) cost_limit = atoi(rb_xv); }
    const char *cost_limit_op = NULL;
    { const char *rb_xv = rb_effect_extra(e, "cost_limit_operator"); if (rb_effect_has_extra(e, "cost_limit_operator") && rb_xv) cost_limit_op = rb_xv; }

    /* cost_from_revealed — if set, cost_limit comes from first revealed card */
    if(s_eff_extra_true(e, "cost_from_revealed")){
        if (getenv("RB_MOVE_DEBUG"))
            fprintf(stderr, "[CS_COST_REVEALED] n_revealed=%d first=%d\n", g->n_revealed,
                    g->n_revealed > 0 ? g->revealed_cards[0] : -1);
        if (g->n_revealed > 0) {
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->revealed_cards[0], &c)){
                cost_limit = c.cost;
                rb_free_card(&c);
            }
        }
    }

    /* ── Per-unit count derivation ── */
    int per_unit = e->per_unit || s_eff_extra_true(e, "per_unit");
    int exclude_self_id = -1;
    if(s_eff_extra_true(e, "exclude_self") && host_cid >= 0) exclude_self_id = host_cid;
    if(per_unit){
        int per_cnt = e->per_unit_count > 0 ? e->per_unit_count : 1;
        const char *puc = rb_effect_extra(e, "per_unit_count");
        if(puc){ int v = atoi(puc); if(v > 0) per_cnt = v; }
        const char *per_src = rb_effect_extra(e, "per_unit_source");
        if (getenv("RB_STATE_DEBUG"))
            fprintf(stderr, "[PER_UNIT_ENTRY] per_src=%s res_moved=%d recent=%d count=%d\n",
                    per_src ? per_src : "-", rb_resolver_moved_count(g), g->n_recently_moved, count);
        if(per_src && strstr(per_src, "previous_moved")){
            /* change_state.rs:41-45 reads `self.selection.moved_cards.len()`
               -- the RESOLUTION-scoped list, not the global movement batch
               (resolution_moved[] is written by both rb_record_card_movement
               and the move site, so one card can be listed twice; Rust has a
               single writer and no duplicates). Count DISTINCT cards.
               Measured parity_mill_deck n_bp7_008: the raw length was 2 for one
               placed card, so 「1枚につき」 activated 2. */
            int nm = rb_resolver_moved_count(g);
            const int16_t *moved = rb_resolver_moved_cards(g, NULL);
            int n_units = 0;
            for (int i = 0; i < nm; i++) {
                int dup = 0;
                for (int j = 0; j < i; j++)
                    if (moved[j] == moved[i]) { dup = 1; break; }
                if (!dup) n_units++;
            }
            count = (n_units / (per_cnt > 0 ? per_cnt : 1)) * (count > 0 ? count : 1);
        } else {
            const char *location = rb_effect_extra(e, "location");
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, zone_ids, RB_MAX_ZONE);
            RB_TIGHT_HEAP_ARRAY(int, filt_ids, RB_MAX_ZONE);
            if (!zone_ids || !filt_ids) return;
#else
            int zone_ids[RB_MAX_ZONE];
            int filt_ids[RB_MAX_ZONE];
#endif
            int zn = 0;
            if (location && *location)
                zn = rb_zone_cards(g, who, location, zone_ids, RB_MAX_ZONE);
            else
                for (int q = 0; q < RB_STAGE_SIZE; q++)
                    if (g->p[who].stage[q] != RB_EMPTY_SLOT) zone_ids[zn++] = g->p[who].stage[q];
            int fn = 0;
            for(int i=0;i<zn;i++)
                if(s_state_filter_matches(g, e, zone_ids[i], NULL, group_filter,
                                           cost_limit, cost_limit_op, -1, NULL,
                                           exclude_self_id))
                    filt_ids[fn++] = zone_ids[i];
            /* change_state.rs:66-69 / util/filter.rs:745-772 resolve_excluded_names:
               「このメンバーと名前の異なる『X』」 excludes every card sharing the
               SOURCE card's printed name (the source member included). The C had
               no resolver for exclude_by_name_source at all, so the source
               counted itself: 米女メイ alone activated 1 (Rust Q282: 0). */
            const char *excl_src = rb_effect_extra(e, "exclude_by_name_source");
            if (excl_src && !strcmp(excl_src, "activating_card")) {
                int src_id = g->activating_card >= 0 ? g->activating_card : host_cid;
                Card sc;
                memset(&sc, 0, sizeof sc);
                if (src_id >= 0 && rb_decode_card_by_index((uint32_t)src_id, &sc) &&
                    sc.name && sc.name[0]) {
                    int keep = 0;
                    for (int i = 0; i < fn; i++) {
                        Card cc;
                        memset(&cc, 0, sizeof cc);
                        if (!rb_decode_card_by_index((uint32_t)filt_ids[i], &cc)) continue;
                        int same = s_name_eq_ignoring_ws(cc.name, sc.name);
                        rb_free_card(&cc);
                        if (!same) filt_ids[keep++] = filt_ids[i];
                    }
                    fn = keep;
                }
                rb_free_card(&sc);
            }
            int matched = fn;
            /* Q278/Q279: joint-aware distinct-name count -- ordinary cards
               dedupe by name; a joint card adds one unit per new name. */
            const char *distinct = rb_effect_extra(e, "distinct");
            if(distinct && *distinct && strcmp(distinct, "false") && strcmp(distinct, "0")){
                matched = rb_count_distinct_member_name_units(filt_ids, fn);
            }
            if (getenv("RB_STATE_DEBUG"))
                fprintf(stderr, "[PER_UNIT] who=%d location=%s zn=%d fn=%d matched=%d per_cnt=%d count=%d group=%s res_moved=%d recent=%d\n",
                        who, location ? location : "(stage)", zn, fn, matched, per_cnt, count,
                        group_filter ? group_filter : "(none)",
                        rb_resolver_moved_count(g), g->n_recently_moved);
            count = (matched / (per_cnt > 0 ? per_cnt : 1)) * (count > 0 ? count : 1);
        }
        group_filter = NULL;
    }

    /* change_state.rs:143-145
     *     if effect.per_unit_any().unwrap_or(false) && count == 0 { return Ok(()); }
     * A per-unit step whose zone holds no matching card scales to 0 and must
     * change NOTHING. Without this the flow fell through to the
     * deck->energy short-circuit, the member branch and finally the
     * "no candidates" exit, where it could reach
     * rb_effect_energy_state_change and — before the fix below — still fired a
     * constant recalculation, i.e. a step that printed 「1枚の」 and found nothing
     * produced engine activity.
     *
     * MEASURED: `per_unit` = 5 of the 96 effect-side `change_state` nodes in the
     * 985-ability corpus (per_unit_type 枚/人, per_unit_source
     * previous_moved_cards), so this exit is reachable. */
    if(per_unit && count == 0) return;

    /* ── blade_limit dynamic limits (Q266 / C5) ── */
    int blade_limit = -1;
    const char *blade_limit_op = rb_effect_extra(e, "blade_limit_operator");
    { const char *rb_xv = rb_effect_extra(e, "blade_limit"); if (rb_effect_has_extra(e, "blade_limit") && rb_xv) blade_limit = atoi(rb_xv); }

    if(s_eff_extra_true(e, "blade_limit_from_cost_member")){
        int off = s_eff_extra_int(e, "blade_limit_offset", 0);
        int cost_blade = 0;
        /* Q266 (change_state.rs:89-97): the limit is derived from the ORIGINAL
           blade of the member PAID AS THE WAIT COST — `last_cost_wait_member()`,
           i.e. the LAST entry of `last_cost_waited_members`. This used to read
           `mods.last_cost_moved_card_ids[0]`, which is both the wrong field
           (cards moved for the cost, not members waited by it) and the wrong end
           of it (index 0 rather than the final entry), so a cost that moved a
           non-member first, or one that moved several cards, derived the limit
           from the wrong card. `.and_then(...).unwrap_or(0)` means no waited
           member reads as blade 0, so keep cost_blade at 0 in that case. */
        if(g->n_last_cost_waited_members > 0){
            int cid = g->last_cost_waited_members[g->n_last_cost_waited_members - 1];
            Card c;
            if(rb_decode_card_by_index((uint32_t)cid, &c)){ cost_blade = c.blade; rb_free_card(&c); }
        }
        int signed_lim = cost_blade - off;
        if(signed_lim < 0){ blade_limit = 0; blade_limit_op = "<"; }
        else blade_limit = signed_lim;
    } else if(s_eff_extra_true(e, "blade_limit_from_energy_under")){
        int off = s_eff_extra_int(e, "blade_limit_offset", 0);
        int under = 0;
        /* C5 (change_state.rs:102-114): the under-cards counted belong to the
           ACTIVATING card, looked up on the SELF player ("self", not the
           effect's `target`). This used to scan `host_cid` on the target
           player, which is -1 on the optional-cost path and on any effect whose
           target is the opponent, so the count silently fell to 0 and the limit
           degraded to `offset`. Fall back to host_cid only when there is no
           activating card, which is the shape the Rust `map_or(0, ...)` guard
           already tolerates. */
        int ecid = (g->activating_card >= 0) ? g->activating_card : host_cid;
        if(ecid >= 0){
            RbPlayer *Ptmp = &g->p[actor];
            for(int q=0; q<RB_STAGE_SIZE; q++)
                if(Ptmp->stage[q] == ecid) under = Ptmp->under_cards[q].n;
        }
        blade_limit = rb_saturate_u8(under + off);
    }

    /* ── Energy placement short-circuit: deck → energy zone ── */
    const char *src = rb_effect_source_str(e);
    const char *dst = rb_effect_dest_str(e);
    if(src && dst && !strcmp(src,"deck") && !strcmp(dst,"energy")){
        rb_effect_energy_placement(g, actor, e);
        return;
    }

    /* ── Member state change ── */
    int is_member = (card_type_filter && !strcmp(card_type_filter,"member_card")) || self_cost;
    if(!is_member){
        /* `count` already carries the per-unit derivation above
           (change_state.rs:516-517 -> energy.rs:81). */
        rb_effect_energy_state_change_count(g, actor, e, count);
        return;
    }

    RbPlayer *P = &g->p[who];
    const char *state_filter = rb_effect_extra(e, "state");

    int is_cannot_activate = 0;
    if(!strcmp(state_change, "active") && g->player_cannot_activate[who]) is_cannot_activate = 1;

    int is_self_target_flag = (e->self_target_field[0] && !strcmp(e->self_target_field, "true"));

    /* ── Optional gate: verify at least one valid target exists ── */
    if(optional){
        int decided = -1;
        /* state.rs:160-163 — `current_entry().and_then(|e| e.optional_cost_result)`.
           With no entry in flight the answer is None, so the gate is still
           undecided and must be offered; -1 is this port's "None".

           INLINE-PATH FALLBACK: the inline activation wrapper runs with NO queue
           entry (measured: RESUME_CAPTURE cur=0 n=0 for the change_state gate),
           so the per-entry latch can never carry the answer there. The answer
           path stores it on the queue instead (RbAbilityQueue.last_optional_cost_
           result, 1 paid / 2 declined -- the same fallback compound.c:886-888
           consumes for conditional_on_optional). Read and CONSUME it here, once,
           so a stale value cannot decide a later gate. */
        if(g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries &&
           g->queue.cur < RB_QUEUE_DEPTH)
            decided = g->queue.entries[g->queue.cur].optional_cost_result;
        else if(g->queue.last_optional_cost_result != 0){
            decided = (g->queue.last_optional_cost_result == 1) ? 1 : 0;
            g->queue.last_optional_cost_result = 0;
        }
        if(decided < 0){
            int can_target = 0;
            for(int q=0; q<RB_STAGE_SIZE; q++){
                int cid = P->stage[q];
                if(cid == RB_EMPTY_SLOT) continue;
                if(exclude_self_id >= 0 && cid == exclude_self_id) continue;
                const char *ori = rb_mods_get_orientation((RbMods*)&g->mods, cid);
                int is_wait = (ori && !strcmp(ori, "wait"));
                if(!strcmp(state_change, "active")){
                    if(!is_wait) continue;
                } else if(state_filter && !strcmp(state_filter, "active")){
                    if(is_wait) continue;
                } else if(!strcmp(state_change, "wait")){
                    if(is_wait) continue;
                }
                if(!s_state_filter_matches(g, e, cid, card_type_filter, group_filter,
                                          cost_limit, cost_limit_op, blade_limit,
                                          blade_limit_op, exclude_self_id)) continue;
                can_target = 1; break;
            }
            if(!can_target){
                fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] optional %s but no valid targets — skipping\n", state_change);
                return;
            }
            fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] optional choice emitted: state_change=%s who=%d\n", state_change, who);
            rb_emit_choice(g, who, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, 1, "change_state_optional");
    rb_queue_pause_for_choice(g, &g->queue.pending);
            if(g->queue.cur >= 0) g->queue.entries[g->queue.cur].pending_actions_n = 1;
            return;
        }
    }

    fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] member_op: target=%s count=%d max=%d state_change=%s is_member=%d\n", target, count, max, state_change, is_member);

    /* ── Collect candidates ── */
    int cands[RB_STAGE_SIZE]; int nc = 0;

    /* Honour prior selected_cards relay */
    if(g->n_selected_cards > 0){
        if (getenv("RB_TRACE_PENDING")) {
            fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] prior selected_cards n=%d:", g->n_selected_cards);
            for(int s=0;s<g->n_selected_cards;s++) fprintf(stderr, " %d", g->selected_cards[s]);
            fprintf(stderr, " target-stage: %d %d %d\n", P->stage[0], P->stage[1], P->stage[2]);
        }
        for(int s=0; s<g->n_selected_cards; s++){
            int cid = g->selected_cards[s];
            for(int q=0; q<RB_STAGE_SIZE; q++)
                if(P->stage[q] == cid){ if(nc < RB_STAGE_SIZE) cands[nc++] = cid; break; }
        }
        if(nc > 0){
            int fcands[RB_STAGE_SIZE]; int fnc = 0;
            for(int i=0;i<nc;i++){
                int cid = cands[i];
                if(exclude_self_id >= 0 && cid == exclude_self_id) continue;
                const char *ori = rb_mods_get_orientation((RbMods*)&g->mods, cid);
                int is_wait = (ori && !strcmp(ori, "wait"));
                if(!strcmp(state_change,"active")){ if(!is_wait) continue; }
                else if(state_filter && !strcmp(state_filter,"active")){ if(is_wait) continue; }
                else if(!strcmp(state_change,"wait")){ if(is_wait) continue; }
                if(!s_state_filter_matches(g, e, cid, card_type_filter, group_filter,
                                          cost_limit, cost_limit_op, blade_limit,
                                          blade_limit_op, exclude_self_id)) continue;
                fcands[fnc++] = cid;
            }
            nc = fnc;
            for(int i=0;i<nc;i++) cands[i] = fcands[i];
            if(nc > 0){
                fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] prior selection filtered nc=%d\n", nc);
                goto candidates_ready;
            }
            fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] prior selection %d cards has no card on target stage; scanning stage instead\n", g->n_selected_cards);
        }
        nc = 0;
    }

    /* Stage scan */
    for(int q=0; q<RB_STAGE_SIZE; q++){
        int cid = P->stage[q];
        if(cid == RB_EMPTY_SLOT) continue;
        if(exclude_self_id >= 0 && cid == exclude_self_id) continue;
        if(!s_state_filter_matches(g, e, cid, card_type_filter, group_filter,
                                   cost_limit, cost_limit_op, blade_limit,
                                   blade_limit_op, exclude_self_id)) continue;
        /* Q137: 「ウェイトにする」 only targets ACTIVE members (and
           「アクティブにする」 only wait ones). */
        const char *ori = rb_mods_get_orientation((RbMods*)&g->mods, cid);
        int is_wait = (ori && !strcmp(ori, "wait"));
        int matches_state = 1;
        if(!strcmp(state_change, "active")) matches_state = is_wait;
        else if(state_filter && !strcmp(state_filter, "active")) matches_state = !is_wait;
        else if(!strcmp(state_change, "wait")) matches_state = !is_wait;
        if(!matches_state) continue;
        cands[nc++] = cid;
    }
candidates_ready:
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[CS_CANDS] act=%d host=%d group='%s' ct='%s' nc=%d [%d,%d,%d]\n",
                g->activating_card, host_cid, group_filter ? group_filter : "-",
                card_type_filter ? card_type_filter : "-", nc,
                nc > 0 ? cands[0] : -1, nc > 1 ? cands[1] : -1, nc > 2 ? cands[2] : -1);

    /* self_cost / self_target restricts to the ACTIVATING card.
       change_state.rs:294-295 is `if let Some(act_id) = gs.activating_card` --
       Rust's self is the resolver's card, never the prompt host. host_cid is
       only the host of the prompt being answered, and the deploy-position
       prompt overwrites it with the member being PLACED, so 近江彼方's
       「このメンバーをウェイトに」 waited the deployed member instead of her
       (MEASURED: DEBUG [EXEC_CHANGE_STATE] applying card_id=3007; Rust
       deployed_member_blade_heart_wait_test.rs:38-53 asserts KANATA is waited).
       activating_card survives a parked choice (engine.c's debut loop, the
       answer wrapper); the host stays as the fallback for the flows that have
       no preserved value, which is the pre-existing behaviour. */
    int self_cid = (g->activating_card > 0) ? g->activating_card : host_cid;
    if((self_cost || is_self_target_flag) && g->n_selected_cards == 0 && self_cid >= 0){
        int found = 0;
        for(int i=0;i<nc;i++) if(cands[i] == self_cid) found = 1;
        if(found){
            int fnc = 0;
            for(int i=0;i<nc;i++) if(cands[i] == self_cid) cands[fnc++] = cands[i];
            nc = fnc;
        } else {
            int on_stage = 0;
            for(int q=0; q<RB_STAGE_SIZE; q++)
                if(P->stage[q] == self_cid) on_stage = 1;
            if(!on_stage){
                fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] self_cost: activating card %d not on stage\n", self_cid);
                return;
            }
            const char *ori = rb_mods_get_orientation((RbMods*)&g->mods, self_cid);
            int already = (!strcmp(state_change,"wait") && ori && !strcmp(ori,"wait"))
                       || (!strcmp(state_change,"active") && (!ori || strcmp(ori,"wait")));
            if(already){
                fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] self_cost: already %s, skipping host_cid=%d\n", state_change, self_cid);
                return;
            }
            if(nc < RB_STAGE_SIZE) cands[nc++] = self_cid;
        }
    }

    /* Q275: change_state.rs:458-467. When an effect makes the TARGET player select
     * members of their OWN stage to be waited (セラス, "action_by: opponent" —
     * 「相手は、自分のステージのアクティブなメンバーをウェイトにする」), a member
     * that is wait-immune against the effect's controller is not a legal choice
     * and must be dropped from the OFFER, so the sacrificing player has to pick a
     * waitable member. This is the inverse of Q274 (the opponent freely picking
     * their own victim, `action_by: self`), where the member stays selectable and
     * the immunity is applied at application time below.
     *
     *     candidates.retain(|(_, cid)| !gs.wait_immune_members.iter()
     *         .any(|(m, owner)| *m == *cid && controller.is_some_and(|c| c != owner)))
     *
     * rb_rules_is_wait_immune(g, cid, controller) is exactly that predicate:
     * rules.c:2233-2241 returns 1 for an entry whose member matches and whose
     * owner is NOT the waiting player. Placed AFTER the `state_change == "active"`
     * early return above, which is where Rust puts it (the retain sits at :462,
     * after the active-candidate scan returns at :392).
     *
     * MEASURED: `action_by` = "opponent" on 3 of the 96 effect-side `change_state`
     * nodes, all three also carrying `state` = "active" — so the branch that
     * reaches this filter is live. */
    if(!strcmp(state_change,"wait")){
        const char *action_by = rb_effect_extra(e, "action_by");
        if(action_by && !strcmp(action_by,"opponent")){
            int controller = s_ability_controller_pl(g);
            int keep = 0;
            for(int i=0;i<nc;i++)
                if(!rb_rules_is_wait_immune(g, cands[i], controller))
                    cands[keep++] = cands[i];
            nc = keep;
        }
    }

    if(nc == 0){
        /* energy fallback */
        const char *ct2 = card_type_filter ? card_type_filter : rb_effect_extra(e, "card_type");
        if(ct2 && !strcmp(ct2, "energy_card"))
            rb_effect_energy_state_change_count(g, actor, e, count);
        /* change_state.rs:488-499. Even with no target the CARD may already have
         * changed state earlier in this resolution — most often an optional
         * self-wait COST paid through handle_optional_cost_payment, which writes
         * the activating card's orientation directly. Every other exit from this
         * function recalculates, so a card whose orientation this ability wrote
         * would otherwise be left ACTIVE-facing and its own 常時 would not see the
         * wait it just paid for (Rust's own example: 統堂英玲奈 PL!-pb5-333-R,
         * which pays 「このメンバーをウェイトにしてもよい」 and then grants herself
         * no heart05).
         *
         * MEASURED: this exit is the "no matching member on the target stage"
         * branch and 69 of the 96 effect-side `change_state` nodes are member
         * steps, any of which can land here. */
        rb_recalc_constants(g);
        return;
    }

    int change_all = (count == 0);
    /* state.rs:477-486 — a single-target effect on "this member" (not the
       opponent) auto-selects the activating card instead of prompting. */
    int is_self_target = (count == 1
        && strcmp(target, "opponent") != 0
        && card_type_filter && !strcmp(card_type_filter, "member_card")
        && g->activating_card >= 0);
    if(is_self_target){
        int found_act = 0;
        for(int i=0;i<nc;i++) if(cands[i] == g->activating_card) found_act = 1;
        is_self_target = found_act ? 1 : 0;
    }
    int needs_prompt = 0;
    if(!is_self_target && g->n_selected_cards == 0){
        if(max && nc > 0) needs_prompt = 1;
        else if(!change_all && nc > count) needs_prompt = 1;
    }
    if(needs_prompt){
        int pick = count > 0 ? count : 1;
        /* queue.rs:311-409 pause_for_choice always has an entry to stamp: Rust
           runs every effect attached to one (the Idle arm mints a dummy). The
           inline debut path can reach this prompt with no entry (cur=0 n=0),
           and the seat stamping below is gated on an in-range cur, so the
           prompt was left unowned and the opponent-routing seat was lost
           (parity_jidou_state B_debut: wait-member prompt seat = -1 once the
           state-condition prefilter stopped a spurious standby entry from
           masking the gap). Mint the entry the way misc.c's
           position_destination_prompt does. */
        if (!rb_has_pending_choice(g) &&
            (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries))
            rb_queue_ensure_current_entry(g, actor == 0 ? "p1" : "p2");
        rb_emit_choice(g, who, RB_CHOICE_SELECT_CARD, "stage", NULL,
                       pick > 0 ? pick : 1, max, "change_state");
        strncpy(g->queue.pending.card_type, card_type_filter ? card_type_filter : "member_card",
                sizeof(g->queue.pending.card_type) - 1);
        if(group_filter) strncpy(g->queue.pending.filter_group, group_filter,
                                  sizeof(g->queue.pending.filter_group) - 1);
        if(cost_limit >= 0) {
            g->queue.pending.cost_limit = cost_limit;
            if(cost_limit_op) strncpy(g->queue.pending.cost_limit_op, cost_limit_op,
                                       sizeof(g->queue.pending.cost_limit_op) - 1);
        }
        g->queue.pending.n_filtered_indices = 0;
        for(int i=0;i<nc && i<RB_STAGE_SIZE;i++)
            for(int q=0;q<RB_STAGE_SIZE;q++)
                if(P->stage[q] == cands[i]) {
                    g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = q;
                    break;
                }
        strncpy(g->queue.pending.target_player_id, target,
                sizeof(g->queue.pending.target_player_id) - 1);
        /* queue.rs:333 `entry.spawn_context.target == "opponent"`: an
           opponent-targeted wait/activate is ANSWERED by the opponent.
           rb_emit_choice above ALREADY paused (its internal
           rb_queue_pause_for_choice), so the target_player_id stamped just
           above arrived too late for the seat derivation, and the pause below
           is a no-op. Publish the seat on the entry directly -- the same two
           fields the pause would have written. (parity_target_player e6:
           [PAUSE_SEAT] showed choice_tpid='' spawn='' and the prompt was
           stamped to the activator.) */
        if (!strcmp(target, "opponent") &&
            g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ent = &g->queue.entries[g->queue.cur];
            snprintf(ent->spawn_target, sizeof ent->spawn_target, "opponent");
            snprintf(ent->choice_player_id, sizeof ent->choice_player_id, "%s",
                     (who == 1) ? "p2" : "p1");
        }
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        g->queue.deferred = rb_effect_deep_clone(e);
        g->queue.resume_eff = g->queue.deferred;
        g->queue.resume_actor = who;
        g->queue.resume_host = host_cid;
        rb_queue_pause_for_choice(g, &g->queue.pending);
        return;
    }

    int nchange = change_all ? nc : (count < nc ? count : nc);

    /* state.rs:541-553 — when the effect means "this member", the applied set
       is the activating card, not the first `nchange` candidates. */
    if(is_self_target){
        int keep[RB_STAGE_SIZE]; int nk = 0;
        for(int i=0;i<nc && nk<nchange;i++)
            if(cands[i] == g->activating_card) keep[nk++] = cands[i];
        if(nk > 0){
            for(int i=0;i<nk;i++) cands[i] = keep[i];
            nc = nk;
            nchange = nk;
        }
    }

    /* change_state.rs:585-599 — wait-immunity at APPLICATION time, the Q274 half
     * (「相手の効果によってはウェイトしない」, `action_by: self`): the member was a
     * legal choice and is still in the taken slice, but it must not actually take
     * the wait. Rust applies this filter unconditionally for every `state_change ==
     * "wait"` step, independently of `action_by`, because the immunity is about
     * WHO is doing the waiting rather than about who chooses. */
    if(!strcmp(state_change,"wait")){
        int controller = s_ability_controller_pl(g);
        int keep = 0;
        for(int i=0;i<nchange;i++)
            if(!rb_rules_is_wait_immune(g, cands[i], controller))
                cands[keep++] = cands[i];
        nchange = keep;
    }

    /* snapshot orientations before change */
    int snap_ids[RB_STAGE_SIZE];
    const char *snap_ori[RB_STAGE_SIZE];
    int nsnap = nchange;
    for(int i=0;i<nchange;i++){
        snap_ids[i] = cands[i];
        snap_ori[i] = rb_mods_get_orientation((RbMods*)&g->mods, cands[i]);
    }
    int wait_before = 0;
    for(int i=0;i<nsnap;i++)
        if(snap_ori[i] && !strcmp(snap_ori[i], "wait")) wait_before++;

    fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] targets nc=%d nchange=%d state_change=%s cannot_activate=%d\n", nc, nchange, state_change, is_cannot_activate);
    /* Apply state changes */
    for(int i=0;i<nchange;i++){
        int cid = cands[i];
        if(is_cannot_activate){
            fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] blocked by cannot_activate_by_effect: card_id=%d\n", cid);
            continue;
        }
        fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] applying: card_id=%d state=%s before_ori=%s\n", cid, state_change, rb_mods_get_orientation((RbMods*)&g->mods, cid) ? rb_mods_get_orientation((RbMods*)&g->mods, cid) : "active");
        const char *old_ori = rb_mods_get_orientation((RbMods*)&g->mods, cid);
        int was_wait = (old_ori && !strcmp(old_ori, "wait"));
        int will_wait = (!strcmp(state_change, "wait"));
        if(was_wait != will_wait){
            rb_state_change_set(g, cid, was_wait ? 1 : 0, will_wait ? 1 : 0);
        }
        rb_mods_set_orientation(&g->mods, cid, state_change);
        /* Keep the C-only per-slot mirror in step with the ONE Rust source
           (the orientation modifier): several C readers still read
           stage_wait[], and a stale mirror made an orientation condition
           disagree with the modifier (parity_bp7 Eri). */
        for (int s = 0; s < RB_STAGE_SIZE; s++) {
            if (g->p[0].stage[s] == cid) g->p[0].stage_wait[s] = will_wait;
            if (g->p[1].stage[s] == cid) g->p[1].stage_wait[s] = will_wait;
        }
        fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] after: card_id=%d ori=%s\n", cid, rb_mods_get_orientation((RbMods*)&g->mods, cid) ? rb_mods_get_orientation((RbMods*)&g->mods, cid) : "active");
        /* change_state.rs:653-659
         *     if state_change == "active" && !gs.cards_activated_this_turn.contains(card_id) {
         *         gs.cards_activated_this_turn.push(*card_id);
         *     }
         * The per-turn history that backs the 「このターン中に…ウェイト状態から
         * アクティブにしていたメンバー」 clause. A card already in the list is left
         * alone, so this is a SET and not a tally: activating a card twice in one
         * turn still counts once.
         *
         * The field landed on GameState in audit A8 (rabuka.h:1493-1494) but this
         * writer never did, so the history stayed permanently empty.
         *
         * MEASURED: `state_change` = "active" on 47 of the 96 effect-side
         * `change_state` nodes, and the reader is the `activated_this_turn`
         * CONDITION (3 nodes in the corpus, condition/card.rs:2417-2424). The C
         * reader for that condition is condition.c's half and is still open; the
         * writer is this file's half. */
        if(!strcmp(state_change, "active")){
            int seen = 0;
            for(int s=0;s<g->n_cards_activated_this_turn;s++)
                if(g->cards_activated_this_turn[s] == cid){ seen = 1; break; }
            if(!seen && g->n_cards_activated_this_turn < RB_MAX_ACTIVATED_THIS_TURN)
                g->cards_activated_this_turn[g->n_cards_activated_this_turn++] = cid;
        }
        /* NO push into selected_cards. Rust records the members this step
           changed in `selection.changed_state_members` (change_state.rs:587-590),
           which the C keeps in its own latch (rb_rules_note_changed_state_members
           just below). Mirroring it into `selection.cards` made a later
           target_count choice believe a selection already existed and refuse to
           prompt (misc.c try_create_target_selection_choice's
           `n_selected_cards == 0` guard; parity_jidou hs_cl1 choice among
           multiple mirakura members: the blade went to the activating card with
           no prompt). */
    }

    if(!strcmp(state_change, "active"))
        g->last_wait_to_active_count = is_cannot_activate ? 0 : (uint8_t)wait_before;
    fprintf(stderr, "DEBUG [EXEC_CHANGE_STATE] wait_before=%d last_wait_to_active=%d\n", wait_before, g->last_wait_to_active_count);

    /* change_state.rs:662-669
     *     // Conditional constants read wait/active orientations, so they must be
     *     // re-evaluated as soon as the orientation change is applied — otherwise
     *     // a card whose own effect satisfies its 「~が2人以上いる」 常時 stays stale.
     *     gs.recalculate_constants();
     *
     * This is a WITHIN-EFFECT recalc: Rust runs it before the
     * trigger_auto_abilities_for_player sweep at :765-768, so a watcher condition
     * that counts members in wait reads the state this very step just wrote. The C
     * had no recalc anywhere in rb_effect_change_state; the only one on this path
     * was engine.c:1061, which fires once after rb_drain_ability_queue() has
     * finished the WHOLE play — far too late for the sweep immediately below.
     *
     * MEASURED: every member state change takes this line. 69 of the 96
     * effect-side `change_state` nodes are member steps. */
    rb_recalc_constants(g);

    /* change_state.rs:684-687
     *     // Record the members this step changed so a following delayed
     *     // restriction step ("そのメンバーは次のターンのアクティブフェイズに
     *     // アクティブしない") can key its flags on exactly these victims.
     *     self.selection.changed_state_members =
     *         actual_targets.iter().map(|(_, cid)| *cid).collect();
     *
     * rb_rules_note_changed_state_members is that assignment's twin
     * (rules.c:2270-2277 resets then refills), and rules.c:1853-1858 is the
     * reader that gives it precedence over g->recently_moved. Before this call the
     * hook had ZERO callers tree-wide, so the delayed-cannot-activate restriction
     * always fell back to the "cards this ability moved" list and, when that was
     * empty, to the activating card. */
    rb_rules_note_changed_state_members(g, cands, nchange);

    /* Detect actual transitions and push to recently_state_changed / turn_state_changes */
    for(int i=0;i<nsnap;i++){
        int cid = snap_ids[i];
        const char *after_ori = rb_mods_get_orientation((RbMods*)&g->mods, cid);
        if(snap_ori[i] != after_ori
           && !((!snap_ori[i] || !strcmp(snap_ori[i],"active"))
                && (!after_ori  || !strcmp(after_ori,"active")))){
            const char *from_str = (!snap_ori[i] || !strcmp(snap_ori[i],"active")) ? "active" : snap_ori[i];
            const char *to_str   = (!after_ori  || !strcmp(after_ori,"active"))  ? "active" : after_ori;
            fprintf(stderr, "DEBUG [STATE_CHANGE] detected: card=%d %s->%s\n", cid, from_str, to_str);
            if(g->n_recently_state_changed < RB_MAX_RECENTLY_MOVED) {
                int wi = g->n_recently_state_changed++;
                g->recently_state_changed[wi] = cid;
                /* trigger.rs:524-535 -- the from/to pair rides with the window
                   entry so trigger_instance_count can count matching
                   transitions (first char, same encoding as turn_state_changes). */
                g->recently_state_changed_from[wi] = from_str[0];
                g->recently_state_changed_to[wi] = to_str[0];
            }
            /* Bound FIRST, then write. Rust's turn_state_changes is an unbounded
               Vec (mod.rs:276) pushed unconditionally at change_state.rs:742, so
               the only limit expressible in C is the array dimension (64 rows of
               4 ints). The previous body wrote all four fields first and checked
               afterwards, so at n == 64 it stored 256 bytes past the array and
               clobbered the adjacent counters. Same guard-first shape as the
               two sibling sites below (state.c:620, state.c:1839) and as the
               recently_state_changed line directly above. */
            if(g->n_turn_state_changes < 64){
                int row = g->n_turn_state_changes++;
                g->turn_state_changes[row][0] = g->activating_card >= 0 ? g->activating_card : -1;
                g->turn_state_changes[row][1] = cid;
                g->turn_state_changes[row][2] = from_str[0];
                g->turn_state_changes[row][3] = to_str[0];
                if (getenv("RB_MOVE_DEBUG"))
                    fprintf(stderr, "[STATE_CHANGE_ROW] row=%d cause_card=%d target=%d %c->%c host_cid=%d\n",
                            row, g->turn_state_changes[row][0], cid, from_str[0], to_str[0], host_cid);
            }
        }
    }

    /* Re-trigger auto abilities for both players */
    fprintf(stderr, "DEBUG [STATE_CHANGE] modifier applied, re-triggering auto abilities (state=%s)\n", state_change);
    /* change_state.rs:762-768
     *     let p1 = gs.player1.id.clone();
     *     let p2 = gs.player2.id.clone();
     *     gs.trigger_auto_abilities_for_player(&p1);
     *     gs.trigger_auto_abilities_for_player(&p2);
     *
     * BOTH players, unconditionally. The previous body was
     *     rb_trigger_auto_abilities_for_player(g, who);
     *     if (who != (actor ^ 1)) rb_trigger_auto_abilities_for_player(g, actor ^ 1);
     * which skips the second call exactly when `who == actor ^ 1` — i.e. when the
     * effect targets the OPPONENT — and so swept only the victim. On every
     * opponent-targeting wait/activate the CONTROLLER's own 常時 were never
     * re-evaluated.
     *
     * MEASURED: `target` = "opponent" on 40 of the 96 effect-side `change_state`
     * nodes (37 with source="stage", 3 without), all of them state_change="wait",
     * so this is the single most-reached branch of the defect. */
    rb_trigger_auto_abilities_for_player(g, 0);
    rb_trigger_auto_abilities_for_player(g, 1);

    /* Push changed cards to selected_cards ONLY when a later step in this
       subtree actually consumes a selection (target_from_selection).
       Rust's change_state never writes selection.cards -- it records
       changed_state_members -- and the unconditional relay made a following
       target_count gain_resource believe a selection already existed and
       refuse to prompt (misc.c try_create_target_selection_choice's
       `n_selected_cards == 0` guard; parity_jidou hs_cl1 choice among multiple
       mirakura members). The relay exists only for the target_from_selection
       consumer, so it is scoped to that. */
    for(int i=0;i<nchange;i++){
        int cid = cands[i];
        int already = 0;
        for(int s=0;s<g->n_selected_cards;s++)
            if(g->selected_cards[s] == cid) already = 1;
        if(!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }

    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[256];
        snprintf(logbuf, sizeof logbuf, "%s %s: 状態変更→%s", pp, act_name, state_change);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_energy_placement.
   Draws `count` energy cards from the energy deck into the energy zone,
   optionally activating them when state_change=="active".
   Rule 4.9.1: the energy deck is in the energy deck zone; Rule 4.7.3:
   energy-zone cards carry an active/wait orientation, which Rule 5.2.1 sets. */
void rb_effect_energy_placement(GameState *g, int actor, AbilityEffect *e){
    fprintf(stderr, "DEBUG [ENERGY_PLACEMENT] actor=%d target=%s count=%d\n", actor, e->target ? e->target : "self", e->count);
    const char *st = NULL;
    { const char *rb_xv = rb_effect_extra(e, "state_change"); if (rb_effect_has_extra(e, "state_change") && rb_xv) { st=rb_xv; } }
    if(!st)
        { const char *rb_xv = rb_effect_extra(e, "state"); if (rb_effect_has_extra(e, "state") && rb_xv) { st=rb_xv; } }
    int who = actor;
    if(e->target && (!strcmp(e->target,"opponent")||!strcmp(e->target,"p2"))) who = actor ^ 1;
    RbPlayer *P = &g->p[who];
    int n = e->count > 0 ? e->count : 1;
    int active = (st && (!strcmp(st,"active") || !strcmp(st,"アクティブ")));
    for(int k=0;k<n;k++){
        if(P->energy_deck.n == 0) break;
        int eid = P->energy_deck.cards[0];
        for(int j=0;j<P->energy_deck.n-1;j++) P->energy_deck.cards[j] = P->energy_deck.cards[j+1];
        P->energy_deck.n--;
        if(P->energy.n < RB_MAX_ZONE){
            P->energy.cards[P->energy.n++] = eid;
            if(active && P->energy_active < RB_ENERGY_CAP) P->energy_active++;
        }
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_energy_state_change.
   Changes active/wait state of energy zone cards with max/count==0 resolution. */
void rb_effect_energy_state_change(GameState *g, int actor, AbilityEffect *e){
    rb_effect_energy_state_change_count(g, actor, e, e ? e->count : 0);
}

/* Same body with the RESOLVED count supplied by the caller. change_state.rs:
   516-517 computes a per-unit count and hands it to execute_energy_state_change
   (energy.rs:81 `count`); the C computed the per-unit count in
   rb_effect_change_state but then re-entered this function, which re-read the
   RAW effect.count -- so every 「〜1人につき」 activation activated exactly one.
   Rule 4.7.3: energy cards have an active/wait orientation and Rule 5.2.1 is
   the instruction that sets it. Rule 4.7.2: the energy zone's card order is
   not managed, so the active-prefix rebuild is an internal representation of
   the orientation split, not a rules-visible ordering. */
void rb_effect_energy_state_change_count(GameState *g, int actor, AbilityEffect *e, int count_in){
    if (getenv("RB_STATE_DEBUG")) {
        int who0 = e ? s_who(e->target, actor) : 0;
        fprintf(stderr, "[ENERGY_SC] count_in=%d total=%d active=%d ct='%s' target='%s' who=%d\n",
                count_in, g->p[who0].energy.n, g->p[who0].energy_active,
                e && e->card_type_field[0] ? e->card_type_field : "-",
                e && e->target ? e->target : "-", who0);
    }
    const char *st = rb_effect_extra(e, "state_change");
    if(!st) st = rb_effect_extra(e, "state");
    if(!st) st = "active";
    int is_active = !strcmp(st, "active") || !strcmp(st, "アクティブ");
    int is_wait = !strcmp(st, "wait") || !strcmp(st, "ウェイト");
    if(!is_active && !is_wait) return;

    int max = s_eff_extra_true(e, "max");
    int who = s_who(e->target, actor);
    RbPlayer *P = &g->p[who];
    int total = P->energy.n;
    if(total <= 0) return;
    int active = P->energy_active;
    if(active < 0) active = 0;
    if(active > total) active = total;

    const char *ct = e->card_type_field[0] ? e->card_type_field : rb_effect_extra(e, "card_type");
    if(ct && *ct && strcmp(ct, "energy_card") != 0) return;
    const char *grp = NULL, *chars = NULL;
    s_has_group(e, &grp);
    s_has_chars(e, &chars);
    int cost_limit = s_eff_extra_int(e, "cost_limit", -1);
    const char *cost_op = rb_effect_extra(e, "cost_limit_operator");
    /* energy.rs:105-115: when the object is an ENERGY CARD the filter keeps
       only the card type -- group, characters, cost limit and operator are
       dropped (an energy card has none of them). The C kept them, so
       米女メイ's CatChu! group filter rejected every energy card and the
       per-unit activation changed NOTHING (measured O: active stayed 3). */
    if(ct && !strcmp(ct, "energy_card")){
        grp = NULL; chars = NULL; cost_limit = -1; cost_op = NULL;
    }
    int exclude_self = s_eff_extra_true(e, "exclude_self") ? g->activating_card : -1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, state_idx_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, chosen_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, chosen_mask_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, selected_state_heap, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, rebuilt_heap, RB_MAX_ZONE);
    if (!state_idx_heap || !chosen_heap || !chosen_mask_heap ||
        !selected_state_heap || !rebuilt_heap) return;
#define state_idx state_idx_heap
#define chosen chosen_heap
#define chosen_mask chosen_mask_heap
#define selected_state selected_state_heap
#define rebuilt rebuilt_heap
#else
    int state_idx[RB_MAX_ZONE];
#endif
    int nstate = 0;
    for(int i=0; i<total; i++){
        int is_activate = i >= active;
        if(is_activate != is_active) continue;
        int cid = P->energy.cards[i];
        if(cid == exclude_self) continue;
        if(grp && !rb_card_matches_group_str(cid, grp)) continue;
        if(s_excluded_group(cid, e)) continue;
        if(!s_match_chars(cid, chars)) continue;
        if(s_excluded_chars(cid, e)) continue;
        if(cost_limit >= 0){
            Card c;
            int cost = 0;
            if(rb_decode_card_by_index((uint32_t)cid, &c)){ cost = c.cost; rb_free_card(&c); }
            int ok = 1;
            if(cost_op && !strcmp(cost_op, "<=")) ok = cost <= cost_limit;
            else if(cost_op && !strcmp(cost_op, "<")) ok = cost < cost_limit;
            else if(cost_op && !strcmp(cost_op, ">=")) ok = cost >= cost_limit;
            else if(cost_op && !strcmp(cost_op, ">")) ok = cost > cost_limit;
            else ok = cost == cost_limit;
            if(!ok) continue;
        }
        state_idx[nstate++] = i;
    }
    if(nstate == 0) return;

    int requested = count_in >= 0 ? count_in : 0;
    int eff = max ? (requested > 0 ? requested : 0)
                  : (requested == 0 ? nstate : requested);
    if(max && requested > 0 && eff > requested) eff = requested;
    if(eff < 0) eff = 0;
    if(eff > nstate) eff = nstate;
    int has_selected_energy = 0;
    for(int s=0;s<g->n_selected_cards && !has_selected_energy;s++)
        for(int i=0;i<nstate;i++)
            if(P->energy.cards[state_idx[i]] == g->selected_cards[s]) {
                has_selected_energy = 1;
                break;
            }
    if(!max && !is_active && nstate > eff && eff > 0 && !has_selected_energy) {
        rb_emit_choice(g, who, RB_CHOICE_SELECT_CARD, "energy", "energy_card",
                       eff, 0, "energy_state_change");
        g->queue.pending.n_filtered_indices = 0;
        for(int i=0;i<nstate && i<RB_MAX_ZONE;i++)
            g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = state_idx[i];
        strncpy(g->queue.pending.target_player_id, e->target ? e->target : "self",
                sizeof(g->queue.pending.target_player_id)-1);
        rb_choice_set_route(&g->queue.pending, RB_ROUTE_SELECT_CARDS);
        g->queue.deferred = rb_effect_deep_clone(e);
        g->queue.resume_eff = g->queue.deferred;
        g->queue.resume_actor = who;
        g->queue.resume_host = -1;
        rb_queue_pause_for_choice(g, &g->queue.pending);
        return;
    }

#ifndef RB_PROFILE_TIGHT
    int chosen[RB_MAX_ZONE];
    int chosen_mask[RB_MAX_ZONE];
    int selected_state[RB_MAX_ZONE];
#endif
    int nselected = 0;
    memset(chosen_mask, 0, RB_MAX_ZONE * sizeof(int));
    for(int s=0;s<g->n_selected_cards && nselected<RB_MAX_ZONE;s++)
        for(int i=0;i<nstate;i++)
            if(P->energy.cards[state_idx[i]] == g->selected_cards[s]) {
                int seen = 0;
                for(int j=0;j<nselected;j++) if(selected_state[j] == state_idx[i]) seen = 1;
                if(!seen) selected_state[nselected++] = state_idx[i];
                break;
            }
    for(int i=0;i<eff;i++){
        int idx = nselected > 0 ? (i < nselected ? selected_state[i] : -1) : state_idx[i];
        if(idx < 0 || idx >= total) continue;
        chosen_mask[idx] = 1;
        chosen[i] = P->energy.cards[idx];
        rb_mods_set_orientation(&g->mods, chosen[i], is_active ? "active" : "wait");
    }
    if(eff <= 0) return;

#ifndef RB_PROFILE_TIGHT
    int rebuilt[RB_MAX_ZONE];
#endif
    int nrebuilt = 0;
    if(is_active){
        for(int i=0; i<eff; i++) if(chosen[i] >= 0) rebuilt[nrebuilt++] = chosen[i];
        for(int i=0; i<total; i++) if(!chosen_mask[i]) rebuilt[nrebuilt++] = P->energy.cards[i];
    } else {
        for(int i=0; i<total; i++) if(!chosen_mask[i]) rebuilt[nrebuilt++] = P->energy.cards[i];
        for(int i=0; i<eff; i++) if(chosen[i] >= 0) rebuilt[nrebuilt++] = chosen[i];
    }
    for(int i=0; i<nrebuilt; i++) P->energy.cards[i] = rebuilt[i];
    P->energy_active = is_active ? active + eff : active - eff;
    if(P->energy_active < 0) P->energy_active = 0;
    if(P->energy_active > total) P->energy_active = total;
    if (getenv("RB_STATE_DEBUG"))
        fprintf(stderr, "[ENERGY_SC_APPLY] active %d -> %d eff=%d total=%d\n",
                active, P->energy_active, eff, total);
    for(int i=0;i<eff;i++) {
        int cid = chosen[i];
        if(cid < 0) continue;
        int w = 0;
        for(int s=0;s<g->n_selected_cards;s++)
            if(g->selected_cards[s] != cid) g->selected_cards[w++] = g->selected_cards[s];
        g->n_selected_cards = w;
        rb_state_change_set(g, cid, is_active ? 1 : 0, is_active ? 0 : 1);
        if(g->n_recently_state_changed < RB_MAX_RECENTLY_MOVED) {
            int wi = g->n_recently_state_changed++;
            g->recently_state_changed[wi] = cid;
            g->recently_state_changed_from[wi] = is_active ? 'w' : 'a';
            g->recently_state_changed_to[wi] = is_active ? 'a' : 'w';
        }
        if(g->n_turn_state_changes < 64) {
            int row = g->n_turn_state_changes++;
            g->turn_state_changes[row][0] = g->activating_card;
            g->turn_state_changes[row][1] = cid;
            g->turn_state_changes[row][2] = is_active ? 'w' : 'a';
            g->turn_state_changes[row][3] = is_active ? 'a' : 'w';
            if (getenv("RB_MOVE_DEBUG"))
                fprintf(stderr, "[TSC_PUSH] src_act=%d cid=%d %c->%c (energy)\n",
                        g->activating_card, cid, g->turn_state_changes[row][2],
                        g->turn_state_changes[row][3]);
        }
    }
    rb_recalc_constants(g);
        if(!g->state_change_triggering) {
            g->state_change_triggering = 1;
            rb_trigger_auto_abilities_for_player(g, 0);
            rb_trigger_auto_abilities_for_player(g, 1);
            g->state_change_triggering = 0;
        }
#ifdef RB_PROFILE_TIGHT
#undef state_idx
#undef chosen
#undef chosen_mask
#undef selected_state
#undef rebuilt
#endif
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_cost.
   Sets a fixed cost modifier on live/member/hand cards, with optional group/character filter.
   Rule 9.6.2.3.2: cost-modifying effects are applied when the total cost to
   play is determined; Rule 9.9.1.4 places a set-to-value cost effect in the
   set layer of the continuous-effect order. */
void rb_effect_set_cost(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    int value = s_value(e, 0);
    int who = s_who(e->target, actor);
    RbPlayer *P = &g->p[who];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return;
#else
    int ids[RB_MAX_ZONE];
#endif
    int n = 0;
    const char *ct = e->card_type_field;
    if(ct && !strcmp(ct, "live_card")){
        for(int i=0;i<P->live.n;i++) ids[n++] = P->live.cards[i];
    } else if(ct && !strcmp(ct, "member_card")){
        for(int q=0;q<RB_STAGE_SIZE;q++)
            if(P->stage[q] != RB_EMPTY_SLOT) ids[n++] = P->stage[q];
    } else if(ct && !strcmp(ct, "energy_card")){
        for(int i=0;i<P->energy.n;i++) ids[n++] = P->energy.cards[i];
    } else {
        for(int i=0;i<P->hand.n;i++) ids[n++] = P->hand.cards[i];
    }
    const char *grp = NULL, *chars = NULL;
    s_has_group(e, &grp); s_has_chars(e, &chars);
    /* state.rs:1040-1056 — the filter runs when ANY of group_names /
       exclude_group_names / characters / exclude_characters is present; an
       exclude-only shape is a filter on its own. */
    if(s_filter_requested(e)){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, fids, RB_MAX_ZONE);
        if (!fids) return;
#else
        int fids[RB_MAX_ZONE];
#endif
        int fn = 0;
        for(int i=0;i<n;i++)
            if(s_pass_filter(ids[i], grp, chars) &&
               !s_excluded_group(ids[i], e) && !s_excluded_chars(ids[i], e)) fids[fn++] = ids[i];
        n = fn;
        for(int i=0;i<n;i++) ids[i] = fids[i];
    }
    const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
    char act_name[64]; act_name[0] = 0;
    if(g->activating_card >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
            if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
            rb_free_card(&c);
        }
    }
    char logbuf[128];
    snprintf(logbuf, sizeof logbuf, "%s %s: [[log_set_cost:value=%d]]", pp, act_name, value);
    rb_log_push_verdict(logbuf, "rule_log", 1);
    for(int i=0;i<n;i++){
        rb_mods_set_cost(&g->mods, ids[i], value);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_blade_type.
   Recolors the blade of every staged member matching the optional group/character
   filter. Optionally registers a temporary effect for duration-based revert. */
void rb_effect_set_blade_type(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    const char *bt = NULL;
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"blade_type", "blade_color"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"blade_type", "blade_color"}, 2) && rb_xv) bt = rb_xv; }
    int col = s_blade_color_idx(bt);
    if(col < 0) return;
    int who = s_who(e->target, actor);
    RbPlayer *P = &g->p[who];
    const char *grp = NULL, *chars = NULL;
    s_has_group(e, &grp); s_has_chars(e, &chars);
    const char *duration = rb_effect_extra(e, "duration");
    const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
    char act_name[64]; act_name[0] = 0;
    if(g->activating_card >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
            if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
            rb_free_card(&c);
        }
    }
    char logbuf[128];
    snprintf(logbuf, sizeof logbuf, "%s %s: [[log_set_blade_type:type=%s]]", pp, act_name, bt ? bt : "none");
    rb_log_push_verdict(logbuf, "rule_log", 1);
    for(int q=0; q<RB_STAGE_SIZE; q++){
        int cid = P->stage[q];
        if(cid == RB_EMPTY_SLOT) continue;
        if(!s_pass_filter(cid, grp, chars)) continue;
        if(s_excluded_group(cid, e) || s_excluded_chars(cid, e)) continue;
        int previous_blade_type = rb_mods_get_blade_type(&g->mods, cid);
        rb_mods_set_blade_type(&g->mods, cid, col);
        if(duration && strcmp(duration, "permanent") != 0)
            s_push_revert(g, cid, duration, RB_REVERT_BLADE_TYPE,
                          previous_blade_type, 0, NULL);
    }
    rb_recalc_constants(g);
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_blade_count.
   Sets the blade modifier on every staged member matching the filter to `value`.
   Optionally registers a temporary effect for duration-based revert.
   Rule 2.8.1: blade is the icon count that decides how many cards yell
   reveals (8.3.11-8.3.12); Rule 9.9.1.4 applies a set-to-value blade effect
   before Rule 9.9.1.5 applies additive ones. */
void rb_effect_set_blade_count(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    int value = s_value(e, -1);
    if(value < 0 && e->count >= 0) value = e->count;
    if(value < 0) value = 0;
    int who = s_who(e->target, actor);
    RbPlayer *P = &g->p[who];
    int ids[RB_STAGE_SIZE]; int n = 0;
    for(int q=0; q<RB_STAGE_SIZE; q++)
        if(P->stage[q] != RB_EMPTY_SLOT) ids[n++] = P->stage[q];
    const char *grp = NULL, *chars = NULL;
    if(s_has_group(e, &grp) || s_has_chars(e, &chars)){
        int f[RB_STAGE_SIZE]; int fn = 0;
        for(int i=0;i<n;i++)
            if(s_pass_filter(ids[i], grp, chars) &&
               !s_excluded_group(ids[i], e) && !s_excluded_chars(ids[i], e)) f[fn++] = ids[i];
        n = fn;
        for(int i=0;i<n;i++) ids[i] = f[i];
    }
    const char *pos = NULL;
    { const char *rb_xv = rb_effect_extra(e, "position"); if (rb_effect_has_extra(e, "position") && rb_xv) pos = rb_xv; }
    if(pos){
        int area = rb_pos_to_area(pos);
        if(area >= 0){
            int exp = P->stage[area];
            int f[RB_STAGE_SIZE]; int fn = 0;
            for(int i=0;i<n;i++) if(ids[i] == exp) f[fn++] = ids[i];
            n = fn;
            for(int i=0;i<n;i++) ids[i] = f[i];
        }
    }
    const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
    char act_name[64]; act_name[0] = 0;
    if(g->activating_card >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
            if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
            rb_free_card(&c);
        }
    }
    char logbuf[128];
    snprintf(logbuf, sizeof logbuf, "%s %s: [[log_set_blade_count:n=%d]]", pp, act_name, value);
    rb_log_push_verdict(logbuf, "rule_log", 1);
    const char *duration = rb_effect_extra(e, "duration");
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[SET_BLADE] value=%d n=%d ids=", value, n);
    for(int i=0;i<n;i++){
        if (getenv("RB_MOVE_DEBUG")) fprintf(stderr, "%d,", ids[i]);
        int previous = rb_modmap_val(&g->mods.blade, ids[i]).set;
        rb_mods_set_blade(&g->mods, ids[i], value);
        if(duration && strcmp(duration, "permanent") != 0)
            s_push_revert(g, ids[i], duration, RB_REVERT_BLADE_SET, previous, 0, NULL);
    }
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, " stage=[%d %d %d] grp=%s chars=%s host=%d\n",
                P->stage[0], P->stage[1], P->stage[2],
                grp ? grp : "-", chars ? chars : "-", host_cid);
    rb_recalc_constants(g);
    if (getenv("RB_MOVE_DEBUG"))
        for (int i = 0; i < n; i++)
            fprintf(stderr, "[SET_BLADE_POST] id=%d set=%d add=%d\n", ids[i],
                    rb_modmap_val(&g->mods.blade, ids[i]).set,
                    rb_modmap_val(&g->mods.blade, ids[i]).add);
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_heart_copy_from_under.
   Copies the hearts of the card just placed under this member onto the member.
   Rule 2.9.1: hearts are what the live success check counts; the copy
   redefines the member's base hearts, the 9.9.1.3 class in stats_pipeline.rs's
   canonical order. */
void rb_effect_set_heart_copy_from_under(GameState *g, int actor, AbilityEffect *e, int host_cid){
    int member = -1;
    if(g->n_selected_cards > 0) member = g->selected_cards[0];
    else if(host_cid >= 0) member = host_cid;
    if(member < 0) return;
    RbPlayer *P = &g->p[actor];
    int src = -1;
    for(int s=0; s<RB_STAGE_SIZE; s++){
        if(P->stage[s] != member) continue;
        RbBag *uc = &P->under_cards[s];
        if(uc->n > 0){
            for(int k=uc->n-1; k>=0; k--){
                int c = uc->cards[k]; int is_moved = 0;
                int moved[RB_MAX_ZONE];
                int moved_n = rb_game_moved_batch(g, moved, RB_MAX_ZONE);
                for(int m=0;m<moved_n;m++)
                    if(moved[m] == c){ is_moved = 1; break; }
                if(is_moved){ src = c; break; }
            }
            if(src < 0) src = uc->cards[uc->n-1];
        }
        break;
    }
    if(src < 0) return;
    int previous = rb_mods_get_heart_copy(&g->mods, member);
    rb_mods_set_heart_copy(&g->mods, member, src);
    s_push_revert(g, member, rb_effect_extra(e, "duration"), RB_REVERT_HEART_COPY,
                  previous, 0, NULL);
    {
        const char *pp = s_player_prefix(g, member);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: [[log_set_heart_copy:target=%d,source=%d]]", pp, act_name, member, src);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_heart_type_applied.
   Split from execute_set_heart_type so dispatch stays a pure one-liner.
   Applies a resolved heart type to the target card(s). */
void rb_effect_set_heart_type_applied(GameState *g, int actor, const char *heart_type, const char *target, int count, const char *duration, int host_cid){
    (void)actor; (void)target; (void)count;
    fprintf(stderr, "DEBUG [SET_HEART_APPLIED] heart_type=%s duration=%s host_cid=%d\n", heart_type ? heart_type : "null", duration ? duration : "null", host_cid);
    const char *ht = heart_type;
    if(ht && !strcmp(ht, "selected")){
        if(g->queue.selected_heart_color >= 0){
            static char sbuf[16];
            /* The field is RAW HeartColor; format through the canonical name
               table (b_all/all/draw/score/orange), not "heart%02d". */
            snprintf(sbuf, sizeof sbuf, "%s",
                     rb_heart_color_as_str(g->queue.selected_heart_color));
            ht = sbuf;
        } else ht = "heart00";
    }
    if(!ht) ht = "heart00";
    const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
    char act_name[64]; act_name[0]=0;
    if(g->activating_card >= 0){ Card c; if(rb_decode_card_by_index((uint32_t)g->activating_card,&c)){ if(c.name) strncpy(act_name,c.name,sizeof act_name-1); rb_free_card(&c);} }
    char logbuf[128]; snprintf(logbuf,sizeof logbuf,"%s %s: [[log_set_heart_type:type=%s]]",pp,act_name,ht); rb_log_push_verdict(logbuf,"rule_log",1);
    int cid = -1;
    if(g->n_selected_cards > 0) cid = g->selected_cards[0];
    else if(g->activating_card >= 0) cid = g->activating_card;
    else if(host_cid >= 0) cid = host_cid;
    if(cid < 0){ fprintf(stderr,"DEBUG [SET_HEART_APPLIED] no target card\n"); return; }
    int col = s_heart_idx(ht);
    int previous_mult = rb_mods_get_heart_color_multiplier(&g->mods, cid);
    int previous_amt = rb_si16_get(&g->mods.heart_multiplier_amt, cid, 2);
    rb_mods_set_heart_color_multiplier(&g->mods, cid, col);
    rb_si16_set(&g->mods.heart_multiplier_amt, cid, 2, 2);
    s_push_revert(g, cid, duration, RB_REVERT_HEART_MULT, previous_mult, previous_amt, NULL);
    fprintf(stderr, "DEBUG [SET_HEART_APPLIED] applied cid=%d col=%d ht=%s\n", cid, col, ht);
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_heart_type (+ applied).
   Transforms the member's hearts to the chosen color. ref_value="placed_under"
   copies the under-card's hearts; otherwise recolors via heart_multiplier. */
void rb_effect_set_heart_type(GameState *g, int actor, AbilityEffect *e, int host_cid){
    const char *ref = rb_effect_extra(e, "ref_value");
    if(ref && !strcmp(ref, "placed_under")){
        rb_effect_set_heart_copy_from_under(g, actor, e, host_cid);
        return;
    }
    int is_self = (e->self_target_field[0] && !strcmp(e->self_target_field, "true"));
    int heart_selection = s_eff_extra_true(e, "heart_selection");
    const char *grp = NULL; s_has_group(e, &grp);
    int needs_target = !is_self && (heart_selection || grp
        || (e->card_type_field[0] && !strcmp(e->card_type_field, "member_card")));

    const char *ht = NULL;
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"heart_type", "heart_color"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"heart_type", "heart_color"}, 2) && rb_xv) {
            ht = rb_xv;
            } }
    if(!ht)
        { const char *rb_xv = rb_effect_extra(e, "heart_colors"); if (rb_effect_has_extra(e, "heart_colors") && rb_xv) {
                static char first_heart[64];
                snprintf(first_heart, sizeof(first_heart), "%s", rb_xv);
                char *comma = strpbrk(first_heart, ",、 [");
                if(comma) *comma = '\0';
                ht = first_heart;
                } }
    if(ht && !strcmp(ht, "selected")){
        if(g->queue.selected_heart_color >= 0){
            static char buf[16];
            snprintf(buf, sizeof buf, "%s",
                     rb_heart_color_as_str(g->queue.selected_heart_color));
            ht = buf;
        } else ht = "heart00";
    }
    if(!ht) ht = "heart00";

    if(is_self || !needs_target){
        int who = s_who(e->target, actor);
        int cid = -1;
        if(g->n_selected_cards > 0) cid = g->selected_cards[0];
        else if(host_cid >= 0) cid = host_cid;
        else for(int q=0;q<RB_STAGE_SIZE;q++)
            if(g->p[who].stage[q] != RB_EMPTY_SLOT){ cid = g->p[who].stage[q]; break; }
        if(cid < 0) return;
        rb_effect_set_heart_type_applied(g, actor, ht, e->target,
                                         e->count >= 0 ? e->count : 1,
                                         rb_effect_extra(e, "duration"), host_cid);
        return;
    }

    if(g->n_selected_cards == 0){
        const char *target_str = e->target ? e->target : "self";
        int who2 = s_who(target_str, actor);
        RbPlayer *P2 = &g->p[who2];
        int stage_ids[RB_STAGE_SIZE]; int sn = 0;
        for(int q=0;q<RB_STAGE_SIZE;q++)
            if(P2->stage[q] != RB_EMPTY_SLOT) stage_ids[sn++] = P2->stage[q];
        int cand[RB_STAGE_SIZE]; int nc2 = 0;
        int cost_limit = s_eff_extra_int(e, "cost_limit", -1);
        const char *cost_op = rb_effect_extra(e, "cost_limit_operator");
        for(int i=0;i<sn;i++)
            if(s_state_filter_matches(g, e, stage_ids[i], e->card_type_field, grp,
                                       cost_limit, cost_op, -1, NULL, -1))
                cand[nc2++] = stage_ids[i];
        if(nc2 == 0) return;
        int tc = 1;
        const char *tcv = rb_effect_extra(e, "target_count");
        if(tcv) tc = atoi(tcv);
        if(nc2 <= tc){
            for(int i=0;i<nc2;i++){
                int already = 0;
                for(int s=0;s<g->n_selected_cards;s++)
                    if(g->selected_cards[s] == cand[i]) already = 1;
                if(!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    g->selected_cards[g->n_selected_cards++] = cand[i];
            }
            rb_effect_set_heart_type_applied(g, actor, ht, e->target,
                                             e->count >= 0 ? e->count : 1,
                                             rb_effect_extra(e, "duration"), host_cid);
        } else {
            /* heart.rs:112-121 builds the Choice with
               `.card_type(effect.card_type_any())` and `.is_select_action(true)`;
               the C passed NULL, and rb_resolver_handle_stage_selection reads
               is_select_action off `pending.card_type`, so the answer took the
               plain "move the stage card to dst" arm instead of recording the
               pick for the deferred set_heart_type re-run. */
            rb_emit_choice(g, actor, RB_CHOICE_SELECT_CARD, "stage",
                           e->card_type_field[0] ? e->card_type_field : NULL,
                           tc, 0, "heart_type");
            if(grp) strncpy(g->queue.pending.filter_group, grp, sizeof(g->queue.pending.filter_group)-1);
            if(cost_limit >= 0) {
                g->queue.pending.cost_limit = cost_limit;
                if(cost_op) strncpy(g->queue.pending.cost_limit_op, cost_op,
                                    sizeof(g->queue.pending.cost_limit_op)-1);
            }
            g->queue.pending.n_filtered_indices = 0;
            for(int i=0;i<nc2;i++)
                for(int q=0;q<RB_STAGE_SIZE;q++)
                    if(P2->stage[q] == cand[i]) {
                        g->queue.pending.filtered_indices[g->queue.pending.n_filtered_indices++] = q;
                        break;
                    }
            if (getenv("RB_MOVE_DEBUG")) {
                fprintf(stderr, "[HEART_TYPE_OFFER] tc=%d nc=%d cand=", tc, nc2);
                for (int i = 0; i < nc2; i++) fprintf(stderr, "%d,", cand[i]);
                fprintf(stderr, " fi=");
                for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
                    fprintf(stderr, "%d,", g->queue.pending.filtered_indices[i]);
                fprintf(stderr, "\n");
            }
            g->queue.deferred = rb_effect_deep_clone(e);
            g->queue.resume_eff = g->queue.deferred;
            g->queue.resume_host = host_cid;
            g->queue.resume_mode = RB_RESUME_DIRECT;
            rb_queue_pause_for_choice(g, &g->queue.pending);
            return;
        }
        return;
    }
    rb_effect_set_heart_type_applied(g, actor, ht, e->target,
                                     e->count >= 0 ? e->count : 1,
                                     rb_effect_extra(e, "duration"), host_cid);
}

/* Mirror engine/src/ability/effects/blade.rs::execute_grant_blade_heart
   (:148-187). A CONTINUOUS grant, not a one-shot write: record the owner
   marker mods.orange_blade_grant[seat] and register a temporary whose
   expiry clears it (RB_REVERT_ORANGE_GRANT arm in triggers.c). Which
   revealed cards qualify is decided lazily at every read site in Rust
   (process_yell_zone_cards / has_orange_blade_heart); no card list is
   snapshotted here, exactly as Rust.

   Rule 2.7.1: blade hearts indicate what the yell process does; Rule 8.3.13
   checks every resolution-zone card's blade heart, which is where the owner
   marker is read. Rule 2.1.1.1: orange (橙) is a heart icon colour. */
void rb_effect_grant_blade_heart(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    const char *blade_type = rb_effect_extra(e, "blade_type");
    if (!blade_type) blade_type = "";
    if (strcmp(blade_type, "b_heart08") && strcmp(blade_type, "orange") &&
        strcmp(blade_type, "heart08")) {
        fprintf(stderr, "[GRANT_BLADE_HEART] unsupported blade heart '%s' -- only the orange blade heart (b_heart08) has a grant path\n", blade_type);
        return;
    }
    const char *target = (e->target && *e->target) ? e->target : "self";
    int seat = rb_target_player_index(target, actor == 0 ? "p1" : "p2");
    if (seat < 0 || seat > 1) seat = actor;
    g->mods.orange_blade_grant[seat] = 1;
    const char *duration = rb_effect_extra(e, "duration");
    fprintf(stderr, "[GRANT_BLADE_HEART] owner seat=%d until %s\n", seat, duration ? duration : "(none)");
    if (duration && strcmp(duration, "permanent")) {
        if (rb_push_temporary_effect(g, -1, rb_parse_duration(duration), 0, 0, 0, NULL, NULL)) {
            RbTempEffect *te = &g->temp_effects[g->n_temp_effects - 1];
            te->revert_kind = RB_REVERT_ORANGE_GRANT;
            te->previous_value = seat;
        }
    }
}

/* Mirror engine/src/ability/effects/heart.rs::execute_transform_heart_colors
   (:320-388, the one-shot move): subtract each source colour's current
   count, add their sum to the destination, and record the moved amount in
   last_recolour_* for the follow-up condition. The STANDING conversion
   (heart.rs:389-428, Q353) is registered in RbMods.recolour here and applied
   by the constant pass (rb_recalc_constants); its expiry unwind is still the
   remaining half.

   Rule 2.9.1: hearts are what the live success check counts; moving N hearts
   between colours is written as additive heart modifiers, the 9.9.1.5 layer. */
void rb_effect_transform_heart_colors(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)actor;
    int sources[8]; int n_sources = 0;
    const char *hc = rb_effect_extra(e, "heart_colors");
    if (hc) {
        char buf[256];
        snprintf(buf, sizeof buf, "%s", hc);
        for (char *tok = strtok(buf, ","); tok && n_sources < 8; tok = strtok(NULL, ",")) {
            while (*tok == ' ' || *tok == '[') tok++;
            char *end = tok + strlen(tok);
            while (end > tok && (end[-1] == ' ' || end[-1] == ']' || end[-1] == '\r' || end[-1] == '\n')) *--end = '\0';
            RbHeartColor c = rb_parse_heart_color(tok);
            /* `sources` indexes the 8-BUCKET hearts[] below, so narrow with
               HeartColor::index() -- parse gives RAW enum values. */
            if ((int)c >= 0) sources[n_sources++] = rb_heart_index((int)c);
        }
    }
    int dest = 6; /* heart06 default (heart.rs:333) */
    const char *d = rb_effect_extra(e, "heart_color");
    if (d && *d) {
        RbHeartColor c = rb_parse_heart_color(d);
        if ((int)c >= 0) dest = rb_heart_index((int)c);
    }

    int targets[RB_MAX_RECENTLY_MOVED]; int n_targets = 0;
    if (g->n_selected_cards > 0) {
        for (int i = 0; i < g->n_selected_cards && n_targets < RB_MAX_RECENTLY_MOVED; i++)
            targets[n_targets++] = g->selected_cards[i];
    } else if (host_cid >= 0) {
        targets[n_targets++] = host_cid;
    } else if (g->activating_card >= 0) {
        targets[n_targets++] = g->activating_card;
    }

    g->mods.last_recolour_changed_count = 0;
    g->mods.last_recolour_target_card = -1;
    for (int ti = 0; ti < n_targets; ti++) {
        int cid = targets[ti];
        int hearts[8];
        rb_member_original_hearts(&g->mods, cid, hearts);
        /* Rust applies the per-cid heart_modifiers map entries by exact
           colour (apply_additive_heart_mods over mods.iter()); C's
           rb_mods_get_heart spreads the heart00 entry into every colour
           query (get_heart_modifier semantics), so recover the exact
           per-colour total by subtracting the heart00 contribution. */
        int h00 = rb_mods_get_heart(&g->mods, cid, 0);
        for (int c = 0; c < 8; c++) {
            int exact = rb_mods_get_heart(&g->mods, cid, c);
            if (c > 0) exact -= h00;
            hearts[c] += exact;
        }
        int moved = 0;
        int moved_by_src[8] = { 0 };
        for (int si = 0; si < n_sources; si++) {
            int n = hearts[sources[si]];
            if (n > 0) {
                rb_mods_add_heart(&g->mods, cid, sources[si], -n);
                moved += n;
                moved_by_src[sources[si]] += n;
            }
        }
        if (moved > 0) {
            rb_mods_add_heart(&g->mods, cid, dest, moved);
            g->mods.last_recolour_changed_count = moved;
            g->mods.last_recolour_target_card = cid;
            fprintf(stderr, "[RECOLOUR] card=%d moved=%d dest=%d\n", cid, moved, dest);
        }
        /* Q353 (heart.rs:389-431): register the STANDING conversion for every
           target, including one that moved nothing now (its constant source
           hearts may only arrive later). Snapshot each source colour's current
           constant bonus; the constant pass shifts only the increase above it,
           so a later energy moved under the member keeps converting while a
           one-shot gained heart keeps its colour (Q333). */
        if (n_sources > 0) {
            if (g->mods.n_recolour >= RB_MAX_RECOLOUR_CONV) {
                fprintf(stderr, "[Q353] ledger full (%d) -- conversion for card %d dropped\n",
                        RB_MAX_RECOLOUR_CONV, cid);
            } else {
                RbHeartRecolour *conv = &g->mods.recolour[g->mods.n_recolour++];
                conv->card_id = (int16_t)cid;
                conv->dest = (int16_t)dest;
                conv->n_src = 0;
                for (int si = 0; si < n_sources && conv->n_src < RB_MAX_RECOLOUR_SRC; si++) {
                    int snap = 0;
                    for (unsigned q = 0; q < RB_SI16_CAP; q++) {
                        uint16_t k1 = g->mods.constant_heart.s[q].k1;
                        if (!k1) continue;
                        int key = (int)k1 - 1;
                        if (key / 8 != cid || key % 8 != sources[si]) continue;
                        snap += g->mods.constant_heart.s[q].val;
                    }
                    conv->src[conv->n_src].color = (int16_t)sources[si];
                    conv->src[conv->n_src].snap = (int16_t)snap;
                    conv->src[conv->n_src].shifted = 0;
                    conv->n_src++;
                }
                fprintf(stderr, "[Q353] standing recolour card=%d moved=%d dest=%d sources=%d\n",
                        cid, moved, dest, conv->n_src);
            }
        }
        /* The expiry vehicle (heart.rs:435-465): one temporary per target
           records the one-shot heart items -- the generic expiry subtracts
           them -- and HEART_RECOLOUR tells the revert arm to unwind the
           standing shifts and drop the conversion first. Even a moved==0
           target gets one: its conversion must still be dropped at live
           end. Only a finite duration is registered (util.rs
           push_temporary_effect skips None/permanent). */
        const char *dur_s = rb_effect_extra(e, "duration");
        if (dur_s && strcmp(dur_s, "permanent")) {
            int items[8];
            for (int c = 0; c < 8; c++) items[c] = (c == dest) ? moved : 0;
            for (int si = 0; si < n_sources; si++)
                if (sources[si] >= 0 && sources[si] < 8)
                    items[sources[si]] -= moved_by_src[sources[si]];
            if (rb_push_temporary_effect(g, cid, rb_parse_duration(dur_s),
                                         0, 0, 0, items, NULL)) {
                RbTempEffect *te = &g->temp_effects[g->n_temp_effects - 1];
                te->revert_kind = RB_REVERT_HEART_RECOLOUR;
                te->previous_value = (int16_t)dest;
            }
        }
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_activation_cost.
   Records a prohibition note "activation_cost_{op}_{value}" for self/opponent.
   Rule 9.6.2.3.2: cost-modifying effects are applied when the total cost to
   play is determined. */
void rb_effect_activation_cost(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    const char *op = "increase";
    { const char *rb_xv = rb_effect_extra(e, "operation"); if (rb_effect_has_extra(e, "operation") && rb_xv) op = rb_xv; }
    int value = s_value(e, 0);
    const char *target = e->target ? e->target : "self";
    char note[64];
    note[0] = '\0';
    if(!strcmp(target,"self") || !strcmp(target,"opponent")){
        snprintf(note, sizeof note, "activation_cost_%s_%d", op, value);
        rb_prohibition_effect_add(g, note);
        s_push_revert(g, g->activating_card >= 0 ? g->activating_card : host_cid,
                      rb_effect_extra(e, "duration"), RB_REVERT_TEXT, 0, 0, note);
    }
    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: [[log_activation_cost:op=%s,value=%d]]", pp, act_name, op, value);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_card_identity.
   Rewrites this member's identity to the listed group/unit names.
   Rule 2.3.1/2.4.1: card name and group name are card information other
   abilities reference (2.3.2, 2.4.3); rewriting identity changes how those
   references match (2.4.3.1, 2.12.3). */
void rb_effect_set_card_identity(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)actor; (void)host_cid;
    const char *id = NULL;
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"identities", "identity"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"identities", "identity"}, 2) && rb_xv) {
            id = rb_xv;
            } }
    if(id && *id) {
        char note[RB_PROHIBITION_WIDTH];
        snprintf(note, sizeof note, "card_identity:%s", id);
        rb_prohibition_effect_add(g, note);
    }
    int cid = g->activating_card >= 0 ? g->activating_card : host_cid;
    const char *pp = s_player_prefix(g, cid);
    char act_name[64]; act_name[0] = 0;
    if(g->activating_card >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
            if(c.name) snprintf(act_name, sizeof act_name, "%s", c.name);
            rb_free_card(&c);
        }
    }
    char logbuf[128];
    snprintf(logbuf, sizeof logbuf, "%s %s: カード同一性変更", pp, act_name);
    rb_log_push_verdict(logbuf, "rule_log", 1);
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_card_identity_all_regions.
   Identity rewrite that also records a per-card prohibition note. */
void rb_effect_set_card_identity_all_regions(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)actor;
    int cid = g->activating_card >= 0 ? g->activating_card : host_cid;
    const char *id = NULL;
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"identities", "identity"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"identities", "identity"}, 2) && rb_xv) {
            id = rb_xv;
            } }
    if(id && cid >= 0) {
        char buf[256]; snprintf(buf, sizeof buf, "%s", id);
        /* identities_any() is a Vec<String> in Rust — entries are separated by
           the list delimiters only, never by a space (unit names contain
           spaces: "Aoyama Ichika"). Same token set as score.c:241. */
        char *tok = strtok(buf, ",、[]\"'");
        while(tok) {
            char note[RB_PROHIBITION_WIDTH];
            snprintf(note, sizeof note, "card_identity:%d:%s", cid, tok);
            rb_prohibition_effect_add(g, note);
            tok = strtok(NULL, ",、[]\"'");
        }
    }
    const char *pp = s_player_prefix(g, cid);
    char act_name[64]; act_name[0] = 0;
    if(g->activating_card >= 0){
        Card c;
        if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
            if(c.name) snprintf(act_name, sizeof act_name, "%s", c.name);
            rb_free_card(&c);
        }
    }
    char logbuf[128];
    snprintf(logbuf, sizeof logbuf, "%s %s: 全領域カード同一性変更", pp, act_name);
    rb_log_push_verdict(logbuf, "rule_log", 1);
}

/* Mirror engine/src/ability/effects/state.rs::execute_reduce_live_card_set_limit.
   Reduces the player's live card set limit by count.
   Rule 8.2.2/8.2.4: a player may set up to 3 cards from hand into the live
   card zone; this reduces that limit for the effect's master (3.1.2.4). */
void rb_effect_reduce_live_card_set_limit(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    int lim = e->count > 0 ? e->count : 1;
    g->live_set_limit_reduction[actor] += lim;
    if(g->live_set_limit_reduction[actor] > RB_MAX_LIVE_CARDS)
        g->live_set_limit_reduction[actor] = RB_MAX_LIVE_CARDS;
    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: [[log_reduce_live_set_limit:n=%d]]", pp, act_name, lim);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_specify_heart_color.
   Emits a heart-color choice (Q190: ALL/heart00 excluded) and logs the action.
   Rule 2.1.1.4: a player choosing a heart colour picks one of pink, red,
   yellow, green, blue or purple -- orange is not choosable, which is why only
   heart01..heart06 are offered. */
void rb_effect_specify_heart_color(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)host_cid;
    int choice = s_eff_extra_true(e, "choice");
    fprintf(stderr, "DEBUG [SPECIFY_HEART] entry: choice_any=%d action=%s\n", choice, e->target?e->target:"null");
    if(choice){
        RbChoice *ch = &g->queue.pending;
        ch->kind = RB_CHOICE_SELECT_HEART_COLOR;
        rb_choice_set_variant(ch, RB_CHOICE_VAR_SELECT_HEART_COLOR);
        ch->count = 1;
        ch->allow_skip = 0;
        ch->n_heart_options = 6;
        strncpy(ch->heart_options[0], "heart01", sizeof(ch->heart_options[0])-1);
        strncpy(ch->heart_options[1], "heart02", sizeof(ch->heart_options[1])-1);
        strncpy(ch->heart_options[2], "heart03", sizeof(ch->heart_options[2])-1);
        strncpy(ch->heart_options[3], "heart04", sizeof(ch->heart_options[3])-1);
        strncpy(ch->heart_options[4], "heart05", sizeof(ch->heart_options[4])-1);
        strncpy(ch->heart_options[5], "heart06", sizeof(ch->heart_options[5])-1);
        strncpy(ch->description, "Choose a heart color", sizeof(ch->description)-1);
        rb_choice_set_route(ch, RB_ROUTE_SELECT_TARGET);
        g->queue.has_pending = 1;
        g->queue.actor = actor;
    }
    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: ハート色指定", pp, act_name);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_set_cost_to_use.
   Sets the cost-to-use modifier for the activating/selected card.
   Rule 9.6.2.3.2: cost modifiers are applied when the total cost to play is
   determined. */
void rb_effect_set_cost_to_use(GameState *g, int actor, AbilityEffect *e, int host_cid){
    int value = s_value(e, 0);
    int cid = g->activating_card >= 0 ? g->activating_card : host_cid;
    if(cid < 0) return;
    rb_mods_set_cost(&g->mods, cid, value);
    {
        const char *pp = s_player_prefix(g, cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: 使用コスト設定", pp, act_name);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* ── all_blade_timing record store ──────────────────────────────────────────
   state.rs:1634-1639 pushes ONE note per effect into
   `gs.prohibition_effects: Vec<String>`. This port models that field as
   `char prohibition_effects[64][48]` (rabuka.h:1422), and the note with the
   DEFAULT arguments is 59 bytes ("all_blade_timing:<card>:" +
   "check_required_hearts" + ":" + "any_heart_color"), so it cannot be stored
   there whole. The authoritative record therefore lives in this file-owned
   table, keyed by the owning GameState so two concurrent games never read
   each other's notes; prohibition_effects still gets a bounded key so the
   existing note scanners (core/tracking.c, game_state_abilities.c) keep
   seeing that the effect fired. */
#ifndef S_ABT_CAP
#define S_ABT_CAP 64
#endif
typedef struct {
    const GameState *owner;
    int card_id;
    char timing[48];
    char treat_as[48];
} RbAllBladeTimingNote;
static RbAllBladeTimingNote s_all_blade_timing[S_ABT_CAP];
static int s_n_all_blade_timing;

int rb_all_blade_timing_record(const GameState *g, int card_id,
                               char *timing, int timing_sz,
                               char *treat_as, int treat_as_sz) {
    for (int i = s_n_all_blade_timing - 1; i >= 0; i--) {
        if (s_all_blade_timing[i].owner != g) continue;
        if (card_id >= 0 && s_all_blade_timing[i].card_id != card_id) continue;
        if (timing && timing_sz > 0)
            snprintf(timing, (size_t)timing_sz, "%s", s_all_blade_timing[i].timing);
        if (treat_as && treat_as_sz > 0)
            snprintf(treat_as, (size_t)treat_as_sz, "%s", s_all_blade_timing[i].treat_as);
        return 1;
    }
    return 0;
}

int rb_all_blade_timing_clear(const GameState *g) {
    int w = 0;
    for (int i = 0; i < s_n_all_blade_timing; i++) {
        if (g && s_all_blade_timing[i].owner != g) {
            if (w != i) s_all_blade_timing[w] = s_all_blade_timing[i];
            w++;
        }
    }
    s_n_all_blade_timing = w;
    return 0;
}

/* Mirror engine/src/ability/effects/state.rs::execute_all_blade_timing.
   Records the blade-timing note ("all_blade_timing:<card>:<timing>:<treat_as>",
   state.rs:1629-1639) so the member's blade satisfies any blade-timing check. */
void rb_effect_all_blade_timing(GameState *g, int actor, AbilityEffect *e, int host_cid){
    (void)actor;
    int cid = host_cid >= 0 ? host_cid : g->activating_card;
    const char *timing = rb_effect_extra(e, "timing");
    if(!timing) timing = "check_required_hearts";
    const char *treat_as = rb_effect_extra(e, "treat_as");
    if(!treat_as) treat_as = "any_heart_color";
    if(cid >= 0){
        if(s_n_all_blade_timing >= S_ABT_CAP) rb_all_blade_timing_clear(g);
        if(s_n_all_blade_timing < S_ABT_CAP){
            RbAllBladeTimingNote *n = &s_all_blade_timing[s_n_all_blade_timing++];
            n->owner = g;
            n->card_id = cid;
            snprintf(n->timing, sizeof n->timing, "%s", timing);
            snprintf(n->treat_as, sizeof n->treat_as, "%s", treat_as);
        }
        {
            char note[RB_PROHIBITION_WIDTH];
            snprintf(note, sizeof note, "all_blade_timing:%d:%s:%s", cid, timing, treat_as);
            rb_prohibition_effect_add(g, note);
        }
    }
    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: 全ブレードタイミング", pp, act_name);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* Mirror engine/src/ability/effects/state.rs::execute_modify_cost.
   Modifies cost with per-unit scaling, set_from_reference, self_target, group/char
   filter, and duration-based temporary effect registration.
   Rule 9.6.2.3.2: cost-increasing and cost-reducing effects are applied when
   the total cost to play is determined, and several reductions may be applied
   in any order. */
void rb_effect_modify_cost(GameState *g, int actor, AbilityEffect *e, int host_cid){
    fprintf(stderr, "DEBUG [MOD_COST_ENTRY] op=%s value=%d target=%s\n", rb_effect_extra(e,"operation")?rb_effect_extra(e,"operation"):"add", s_value(e,0), e->target?e->target:"self");
    const char *op = "add";
    { const char *rb_xv = rb_effect_extra(e, "operation"); if (rb_effect_has_extra(e, "operation") && rb_xv) op = rb_xv; }
    int value = s_value(e, 0);
    const char *duration = rb_effect_extra(e, "duration");

    /* per-unit scaling */
    int per_unit = e->per_unit || s_eff_extra_true(e, "per_unit");
    if(per_unit){
        const char *put = rb_effect_extra(e, "per_unit_type");
        const char *loc2 = rb_effect_extra(e, "location");
        const char *put_str = put ? put : (loc2 ? loc2 : "枚");
        int who_pu = s_who(e->target, actor);
        int per_unit_count = e->per_unit_count > 0 ? e->per_unit_count : 1;
        const char *puc = rb_effect_extra(e, "per_unit_count");
        if(puc){ int v = atoi(puc); if(v > 0) per_unit_count = v; }
        if(per_unit_count < 1) per_unit_count = 1;
        const char *ct_pu = e->card_type_field[0] ? e->card_type_field : rb_effect_extra(e, "card_type");
        const char *grp_pu = rb_effect_extra(e, "group_names");
        const char *state_pu = rb_effect_extra(e, "state");
        int matching = rb_resolve_per_unit_count(g, who_pu, put_str, ct_pu, grp_pu, state_pu, host_cid);
        int units = matching / per_unit_count;
        const char *rl = rb_effect_extra(e, "repeat_limit");
        if(!rl) rl = rb_effect_extra(e, "max_repeats");
        if(rl){ int cap = atoi(rl); if(cap > 0 && units > cap) units = cap; }
        value *= units;
    }

    int who = s_who(e->target, actor);
    RbPlayer *P = &g->p[who];

    int is_hand_cost = 0;
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"source", "location"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"source", "location"}, 2) && rb_xv) {
            if(!strcmp(rb_xv,"hand")) is_hand_cost = 1;
        } }

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return;
#else
    int ids[RB_MAX_ZONE];
#endif
    int n = 0;
    const char *ct = e->card_type_field;
    /* state.rs:1699-1720 — is_hand_cost is tested FIRST, so a hand-scoped
       modifier wins over card_type ("手札にあるこのカードのコストは…"). */
    if(is_hand_cost){ for(int i=0;i<P->hand.n;i++) ids[n++] = P->hand.cards[i]; }
    else if(ct && !strcmp(ct, "live_card")){ for(int i=0;i<P->live.n;i++) ids[n++] = P->live.cards[i]; }
    else if(ct && !strcmp(ct, "member_card")){ for(int q=0;q<RB_STAGE_SIZE;q++) if(P->stage[q]!=RB_EMPTY_SLOT) ids[n++]=P->stage[q]; }
    else if(ct && !strcmp(ct, "energy_card")){ for(int i=0;i<P->energy.n;i++) ids[n++] = P->energy.cards[i]; }
    else { for(int i=0;i<P->hand.n;i++) ids[n++] = P->hand.cards[i]; }

    const char *grp = NULL, *chars = NULL;
    s_has_group(e, &grp); s_has_chars(e, &chars);
    /* state.rs:1722-1726 — exclude_group_names / exclude_characters alone
       already select filter_subset(). */
    if(s_filter_requested(e)){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, fids, RB_MAX_ZONE);
        if (!fids) return;
#else
        int fids[RB_MAX_ZONE];
#endif
        int fn = 0;
        for(int i=0;i<n;i++)
            if(s_pass_filter(ids[i], grp, chars) &&
               !s_excluded_group(ids[i], e) && !s_excluded_chars(ids[i], e)) fids[fn++] = ids[i];
        n = fn;
        for(int i=0;i<n;i++) ids[i] = fids[i];
    }

    if(e->self_target_field[0] && !strcmp(e->self_target_field,"true") && host_cid >= 0){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, fids, RB_MAX_ZONE);
        if (!fids) return;
#else
        int fids[RB_MAX_ZONE];
#endif
        int fn = 0;
        for(int i=0;i<n;i++) if(ids[i] == host_cid) fids[fn++] = ids[i];
        n = fn;
        for(int i=0;i<n;i++) ids[i] = fids[i];
    }

    /* effects/cost.rs:222-235 -- 「…のメンバー1人のコストを＋Nする」: the pick
       stored by the preceding `select` decides the recipient. Restrict the
       delta to the chosen member(s) instead of every matching member on stage.
       Keyed on the same shape the parser inserts that pick for
       (_insert_implicit_single_member_cost_pick): add/subtract on your own
       stage member with a group/character filter, neither self_target nor
       per_unit -- gated on a populated selection so a bare `add` with a
       lingering selection is left alone. */
    if(e->target && !strcmp(e->target,"self") &&
       !(e->self_target_field[0] && !strcmp(e->self_target_field,"true")) &&
       strcmp(op, "set_from_reference") &&
       !per_unit && (grp || chars) && g->n_selected_cards > 0){
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, keep, RB_MAX_ZONE);
        if (!keep) return;
#else
        int keep[RB_MAX_ZONE];
#endif
        int nk = 0;
        for(int i=0;i<n;i++){
            int in_sel = 0;
            for(int q=0;q<g->n_selected_cards;q++)
                if(ids[i] == g->selected_cards[q]){ in_sel = 1; break; }
            if(in_sel && nk < RB_MAX_ZONE) keep[nk++] = ids[i];
        }
        n = nk;
        for(int i=0;i<n;i++) ids[i] = keep[i];
    }

    /* set_from_reference: resolve selected/moved card's printed cost ± offset */
    if(!strcmp(op, "set_from_reference")){
        /* cost.rs:202-213 — `target: "self"` + set_from_reference means
           「このメンバーのコストは、選んだメンバーが…」: the RECIPIENT is the
           activating card, while the preceding `select` names the REFERENCE.
           Without this restriction the copy also hit every other matching
           stage member, including the reference itself (kokoro
           below-threshold: C emitted `M cost 10521 -1` on the chosen member
           and left the holder at its printed cost). */
        if(e->target && !strcmp(e->target, "self") && g->activating_card >= 0){
            int k = 0;
            for(int i=0;i<n;i++) if(ids[i] == g->activating_card) ids[k++] = ids[i];
            n = k;
        }
        int ref = -1;
        /* cost.rs:256-262 — selection results FIRST (a preceding select
           stores its target there); recently_moved is the last-resort
           fallback. (Rust's middle tier, selection.moved_cards, has no C
           twin yet.) */
        if(g->n_selected_cards > 0) ref = g->selected_cards[g->n_selected_cards-1];
        else if(g->n_recently_moved > 0) ref = g->recently_moved[g->n_recently_moved-1];
        if(ref < 0) return;
        Card rc; int refcost = 0;
        if(rb_decode_card_by_index((uint32_t)ref, &rc)){ refcost = rc.cost; rb_free_card(&rc); }
        const char *off = NULL;
        { const char *rb_xv = rb_effect_extra(e, "cost_offset"); if (rb_effect_has_extra(e, "cost_offset") && rb_xv) off = rb_xv; }
        int offset = off ? atoi(off) : 0;
        int resolved = (int)rb_saturate_u8(refcost + offset);
        for(int i=0;i<n;i++){
            int printed = 0; Card c;
            if(rb_decode_card_by_index((uint32_t)ids[i], &c)){ printed = c.cost; rb_free_card(&c); }
            /* cost.rs:291-301 — the delta is against the target's CURRENT
               effective cost, not its printed cost: re-firing with the same
               reference re-derives the same value (delta 0) instead of
               stacking the printed-relative delta a second time. */
            int set = rb_mods_get_cost_set(&g->mods, ids[i]);
            int additive = rb_mods_get_cost(&g->mods, ids[i]) - set;
            int base = set != 0 ? (int)rb_saturate_u8(set) : printed;
            int current = (int)rb_floored_cost((uint8_t)rb_saturate_u8(base),
                                               rb_saturate_i16(additive));
            int d = resolved - current;
            rb_mods_add_cost(&g->mods, ids[i], d);
            if(duration && strcmp(duration, "permanent") != 0) {
                int before = g->n_temp_effects;
                s_push_revert(g, ids[i], duration, RB_REVERT_NONE, 0, 0, NULL);
                if(g->n_temp_effects > before)
                    /* triggers.c:2151 reverts with `-te->cost`, so the applied
                       signed delta goes in unchanged (cost.rs:340). */
                    g->temp_effects[g->n_temp_effects - 1].cost = d;
            }
        }
        return;
    }

    int delta;
    if(!strcmp(op, "set")) delta = value;
    else if(!strcmp(op, "subtract")) delta = -(value);
    else if(!strcmp(op, "add")) delta = value;
    else return;

    for(int i=0;i<n;i++){
        if(!strcmp(op, "set")) {
            int previous = rb_modmap_val(&g->mods.cost, ids[i]).set;
            rb_mods_set_cost(&g->mods, ids[i], delta);
            if(duration && strcmp(duration, "permanent") != 0)
                s_push_revert(g, ids[i], duration, RB_REVERT_COST_SET, previous, 0, NULL);
        } else {
                rb_mods_add_cost(&g->mods, ids[i], delta);
            if(duration && strcmp(duration, "permanent") != 0) {
                int before = g->n_temp_effects;
                s_push_revert(g, ids[i], duration, RB_REVERT_NONE, 0, 0, NULL);
                if(g->n_temp_effects > before)
                    /* effects.rs:261 removes with `item.amount`, and
                       triggers.c:2151 applies `-te->cost` on expiry — so the
                       applied SIGNED delta is stored unchanged (cost.rs:424).
                       Storing -delta made expiry add the delta a second time. */
                    g->temp_effects[g->n_temp_effects - 1].cost = delta;
            }
        }
    }

    {
        const char *pp = s_player_prefix(g, g->activating_card >= 0 ? g->activating_card : host_cid);
        char act_name[64]; act_name[0] = 0;
        if(g->activating_card >= 0){
            Card c;
            if(rb_decode_card_by_index((uint32_t)g->activating_card, &c)){
                if(c.name){ strncpy(act_name, c.name, sizeof(act_name)-1); act_name[sizeof(act_name)-1]=0; }
                rb_free_card(&c);
            }
        }
        char logbuf[128];
        snprintf(logbuf, sizeof logbuf, "%s %s: [[log_modify_cost:op=%s,value=%d]]", pp, act_name, op, value);
        rb_log_push_verdict(logbuf, "rule_log", 1);
    }
}

/* ═══════════════════════════════════════════════════════════════════════════
   Faithful mirrors of engine/src/ability/effects/misc.rs helpers used by
   state.rs. Each mirrors the Rust body as closely as the C model allows.
   ═══════════════════════════════════════════════════════════════════════════ */

void rb_record_movement(GameState *g, int cid){
    if(cid < 0) return;
    if(g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
        g->recently_moved[g->n_recently_moved++] = cid;
    else {
        for(int i=1;i<RB_MAX_RECENTLY_MOVED;i++)
            g->recently_moved[i-1] = g->recently_moved[i];
        g->recently_moved[RB_MAX_RECENTLY_MOVED-1] = cid;
    }
}

/* Resolve one player's stage swap — mirrors misc.rs::execute_position_change_with_destination
   Rule 11.11.1: a position change moves a member to another area; Rule
   11.11.2: when the destination is occupied, the two members swap areas.
   Rule 4.5.5.3: under-cards move with their member (see the swap helper). */
static void rb_pos_change_for_player(GameState *g, int who, AbilityEffect *e, int host_cid){
    const char *src_pos = NULL, *dst_pos = NULL, *target_member = NULL;
    if (rb_effect_has_extra(e, "source_position"))
        src_pos = rb_effect_extra(e, "source_position");
    { const char *v = rb_effect_extra_any(e, (const char *const[]){"destination", "dest_position"}, 2);
      if (rb_effect_has_extra_any(e, (const char *const[]){"destination", "dest_position"}, 2)) dst_pos = v; }
    if (rb_effect_has_extra(e, "target_member"))
        target_member = rb_effect_extra(e, "target_member");
    if(!dst_pos && rb_effect_dest_str(e) && *rb_effect_dest_str(e)) dst_pos = rb_effect_dest_str(e);
    if (getenv("RB_MOVE_DEBUG"))
        fprintf(stderr, "[POS_CHANGE] who=%d host=%d src_pos=%s dst_pos=%s target_member=%s resume_active=%d target=%s\n",
                who, host_cid, src_pos ? src_pos : "-", dst_pos ? dst_pos : "-",
                target_member ? target_member : "-", g->queue.resume_active,
                e->target ? e->target : "-");
    if(!dst_pos){
        if(g->queue.resume_active) return;
        int nc = RB_STAGE_SIZE;
        rb_emit_choice(g, who, RB_CHOICE_SELECT_TARGET, NULL, NULL, nc, 0, "position_change");
    rb_queue_pause_for_choice(g, &g->queue.pending);
        g->queue.resume_mode = RB_RESUME_POSITION;
        g->queue.resume_eff = e;
        g->queue.resume_actor = who;
        g->queue.resume_host = host_cid;
        return;
    }
    if(!strcmp(dst_pos, "same_area")) return;
    /* Rule 4.5.7: each member area faces one area on the opponent's stage;
       "front" is that facing area. */
    if(!strcmp(dst_pos, "front") && host_cid >= 0){
        int owner = -1;
        int occupied[RB_STAGE_SIZE];
        int n_occupied = 0;
        for(int side=0;side<2;side++){
            for(int i=0;i<RB_STAGE_SIZE;i++){
                if(g->p[side].stage[i]==host_cid) owner=side;
                if(side==who && g->p[side].stage[i]!=RB_EMPTY_SLOT)
                    occupied[n_occupied++]=i;
            }
        }
        if(owner>=0 && who!=owner && n_occupied>0){
            rb_emit_choice(g,owner,RB_CHOICE_SELECT_TARGET,NULL,NULL,n_occupied,0,
                           "position_change:opponent:front");
            rb_choice_set_description(&g->queue.pending,"Choose which opponent member to move");
            rb_choice_set_route(&g->queue.pending,RB_ROUTE_SELECT_TARGET);
            g->queue.resume_host=host_cid;
            g->queue.resume_actor=who;
            return;
        }
    }
    int dst = rb_pos_to_area(dst_pos);
    if(dst < 0) return;
    RbPlayer *P = &g->p[who];
    if(src_pos){
        int src = rb_pos_to_area(src_pos);
        if(src < 0 || src == dst) return;
        if(P->stage[src] < 0) return;
        int a = P->stage[src], b = P->stage[dst];
        /* Rule 4.5.5.3 / Q139: under-cards belong to the MEMBER, not the slot,
           so they travel with it. The crossed take now lives in ONE place --
           rb_stage_position_change_with_bags (core/zones.c), the C twin of Rust
           Stage::position_change, whose unconditional pre-swap crossed take is
           engine/src/core/zones.rs:396-400. */
        if(rb_stage_position_change_with_bags(P, src, dst) < 0) return;
        /* Rust records a stage swap through record_stage_position_swap
           (modifiers.rs:1799-1857): the two PositionChangeEvents, the movement
           events and turn_area_movements. rb_record_movement only appended to
           recently_moved, so every area-move condition read an empty event log. */
        rb_record_stage_position_swap(g, a, src, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return;
    }
    if(target_member && strcmp(target_member, "this_member")){
        int cid = rb_find_card_by_no(target_member);
        int cur = -1;
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i] == cid){ cur = i; break; }
        if(cur < 0 || cur == dst) return;
        if(P->stage[cur] < 0) return;
        int a = P->stage[cur], b = P->stage[dst];
        /* Rule 4.5.5.3 / Q139: under-cards follow their member. */
        if(rb_stage_position_change_with_bags(P, cur, dst) < 0) return;
        rb_record_stage_position_swap(g, a, cur, b, dst);
        rb_recalc_constants(g);
        rb_trigger_auto_abilities_for_movement_current(g);
        return;
    }
}

void rb_effect_position_change(GameState *g, int actor, AbilityEffect *e, int host_cid){
    const char *t = (e->target && *e->target) ? e->target : "self";
    g->position_change_occurred_this_turn = 1;
    if(!strcmp(t,"both") || !strcmp(t,"self"))
        rb_pos_change_for_player(g, actor, e, host_cid);
    if(!strcmp(t,"both") || !strcmp(t,"opponent"))
        rb_pos_change_for_player(g, actor ^ 1, e, host_cid);
}

void rb_resume_position_change(GameState *g, int actor, const AbilityEffect *e, int host_cid, int selected_idx){
    (void)e;
    RbPlayer *P = &g->p[actor];
    int dst = selected_idx;
    if(dst < 0 || dst >= RB_STAGE_SIZE) return;
    int src = -1;
    /* host_cid < 0 must not match an EMPTY slot: RB_EMPTY_SLOT is -1, so the
       unguarded comparison used to select the first empty area as the SOURCE
       and then swap two empty areas -- their under-card bags and wait flags
       included -- for a move that had no member to move. */
    if(host_cid >= 0)
        for(int i=0;i<RB_STAGE_SIZE;i++) if(P->stage[i] == host_cid){ src = i; break; }
    if(src < 0 || src == dst) return;
    int a = P->stage[src], b = P->stage[dst];
    /* Rule 4.5.5.3 / Q139: under-cards travel WITH the member on a position
       change. Mirrors Rust Stage::position_change, engine/src/core/zones.rs:
       396-400, which `mem::take`s both under-card stacks and writes them back
       crossed over BEFORE the stage swap -- so the stack is carried even when
       the destination area is empty. That crossed take (plus the per-area
       stage_wait swap that stands in for Rust's per-CARD orientation map) now
       has ONE implementation, rb_stage_position_change_with_bags in
       core/zones.c; this route used to carry its own third copy. */
    if(rb_stage_position_change_with_bags(P, src, dst) < 0) return;
    /* modifiers.rs:2996-3053 record_stage_position_swap READS activating_card
       to stamp cause_card_id (modifiers.rs:1843/1851 via
       rb_record_card_movement). The C restores the field when the activation
       frame unwinds, so on this resumed path it can read -1 and the
       cause-based condition (「自分の『Liella!』のカードの効果によって…」,
       condition.c's temporal this_turn arm) could never match. The prompt's
       parked host IS the ability's card. */
    int saved_activating = g->activating_card;
    /* Publishing the parked host unconditionally: g->activating_card's unset
       value is 0 (memset), which is a LEGAL card index, so the old `< 0` guard
       never fired and cause_card_id stayed 0 -- the Liella!-effect movement
       condition (condition.c temporal this_turn arm) then compared group of
       card 0. Rust keeps activating_card = the resolution's owner for the
       WHOLE resolution (resolver.rs:1317), and this prompt belongs to
       host_cid's ability. */
    if (host_cid >= 0) g->activating_card = host_cid;
    rb_record_stage_position_swap(g, a, src, b, dst);
    g->activating_card = saved_activating;
    rb_recalc_constants(g);
    rb_trigger_auto_abilities_for_movement_current(g);
}

/* Cyclic stage rotation — the C twin of Rust execute_rotation,
 * engine/src/ability/effects/position.rs:1124-1202 (the "misc.rs::execute_rotation"
 * citation that used to sit here was stale: the function now lives in
 * position.rs and starts at :1124). Rust dispatches it for the standalone
 * action at effects/dispatch.rs:91 (`ActionType::Rotation =>
 * resolver.execute_rotation(gs, effect, effect.target_name())`), which is the
 * only path that reaches THIS function — see the reachability note below.
 *
 * REACHABILITY: unlike the sibling copy in misc.c (h_rotation), this one is
 * reachable only through src/turn/triggers.c:1363, the `action == "rotation"`
 * arm. Measured over cards/abilities.json's 985 unique abilities: ZERO carry
 * `action: "rotation"` — the only rotation in the corpus is chisato
 * (PL!SP-pb1-003-R), which is `action: "position_change"` with
 * `multiple_targets: true` and reaches h_rotation instead. Rust keeps
 * ActionType::Rotation as a live enum variant (enums.rs:313 / :429) even
 * though the parser never emits it, so this arm is kept as the faithful twin of
 * dispatch.rs:91 rather than tombstoned: deleting it would make a future corpus
 * ability with `action: "rotation"` silently move nothing.
 *
 * It is NOT dead in the sense that matters — but note it is a duplicate of the
 * rotation map, and it omits three things Rust does at position.rs:1178-1200:
 * the `[[log_rotation]]` rule-log line (:1199-1200), the position_change_events
 * pushes (:1179-1187), and trigger_auto_abilities_for_movement_current (:1193).
 * h_rotation does all three. That divergence is unmeasurable today (0 callers
 * with a real ability), so it is recorded here rather than changed. */
/* One player's half of the rotation — position.rs:1136-1189. Split out so the
   "both" case below can run it twice exactly as Rust's `for tgt in targets` at
   position.rs:1136 does, without recursing back through rb_effect_rotation. */
/* Rule 4.5.5.3: a member moving to another member area carries its under-cards;
   the rotation below moves the whole per-area bag with the member. */
static void rb_effect_rotation_one(GameState *g, int who){
    RbPlayer *P = &g->p[who];
    int snap[RB_STAGE_SIZE], wsnap[RB_STAGE_SIZE];
    RbBag under[RB_STAGE_SIZE];
    for(int i=0;i<RB_STAGE_SIZE;i++){
        snap[i] = P->stage[i]; wsnap[i] = P->stage_wait[i];
        under[i] = P->under_cards[i];
        P->stage[i] = RB_EMPTY_SLOT; P->stage_wait[i] = 0;
    }
    static const int map[RB_STAGE_SIZE] = {2, 0, 1};
    for(int src=0; src<RB_STAGE_SIZE; src++){
        if(snap[src] < 0) continue;
        int dst = map[src];
        P->stage[dst] = snap[src];
        P->stage_wait[dst] = wsnap[src];
        P->under_cards[dst] = under[src];
        rb_record_movement(g, snap[src]);
    }
}

void rb_effect_rotation(GameState *g, int actor, AbilityEffect *e){
    const char *t = (e->target && *e->target) ? e->target : "self";
    /* position.rs:1130-1136 — Rust builds `vec!["self", "opponent"]` for "both"
       and LOOPS it, so a standalone `action: "rotation"` with target="both"
       rotates BOTH stages. This function used to collapse "both" to "self" and
       rotate only one, silently dropping the opponent's half. No corpus ability
       carries action="rotation" (0 of 985), so the old behaviour was never
       observed in a suite; it is fixed because the two-sided form is what
       position.rs:1130 asserts. */
    if(!strcmp(t, "both")){
        rb_effect_rotation_one(g, actor);
        rb_effect_rotation_one(g, actor ^ 1);
        rb_recalc_constants(g);
        return;
    }
    int who = (!strcmp(t, "opponent")) ? (actor ^ 1) : actor;
    rb_effect_rotation_one(g, who);
    rb_recalc_constants(g);
}

/* DELETED 2026-10-02: rb_effect_modify_hearts.
 *
 * Zero callers (verified by name across src/ and tests/) and NOT a Rust entry
 * point: engine/src/ability/enums.rs:450 is the only spelling of this family
 * and it is `ModifyRequiredHearts => "modify_required_hearts"`. There is no
 * `modify_hearts` action in Rust at all, so nothing can ever dispatch here.
 *
 * What it actually was: an older, pre-fix duplicate of execute_modify_required_hearts
 * (engine/src/ability/effects/required_hearts.rs:28-223) that the live
 * constant arm in src/turn/triggers.c:930-957 replaced -- that arm's own
 * comment records the four defects this body still had:
 *   - SINGULAR colour read. :1608-1612 took ONE entry out of the effect and
 *     `break`ed, so a 「heart01とheart02」 style list applied to the first colour
 *     only, where Rust's `heart_colors_any()` (required_hearts.rs:36) is a LIST
 *     and the per-colour loop at :182-221 gives every listed colour the value.
 *     Worse, heart_color_of (src/engine.c:182) resolves the `heart_color` extra
 *     and falls back to `target`, and then to the caller's default.
 *   - `operation` half-honoured: only "increase" and "set" were distinguished,
 *     and everything else silently became a decrease -- required_hearts.rs:197-211
 *     maps exactly three operations and returns Err on a fourth.
 *   - amount from `count` only (:1585), where required_hearts.rs:35 uses
 *     `value_or_count(0)` with `value` winning over `count`; on
 *     PL!-bp6-022-L `count` is the ORIGINAL-SCORE THRESHOLD, not the amount.
 *   - no self_target / group_name / original-score filter on the candidate set
 *     (required_hearts.rs:147-167).
 *
 * The live twins, both verified correct against required_hearts.rs:28-223, are
 * src/ability/effects/score.c:769 rb_execute_modify_required_hearts (the
 * effect-driven route, plural colours at :904, `value` over `count` at :776-777,
 * full candidate set at :864-901) and the constant arm at
 * src/turn/triggers.c:930-957. include/rabuka.h:2100 still declares this
 * symbol; nothing calls it, so the tree links without the definition. That
 * declaration is the header owner's to drop. */

/* ═══════════════════════════════════════════════════════════════════════════
   Static helper functions (mirror engine/src/ability/effects/misc.rs helpers)
   ═══════════════════════════════════════════════════════════════════════════ */

static int s_who(const char *target, int actor){
    if(target && (!strcmp(target,"opponent")||!strcmp(target,"p2"))) return actor ^ 1;
    return actor;
}

static int s_value(const AbilityEffect *e, int dflt){
    { const char *rb_xv = rb_effect_extra(e, "value"); if (rb_effect_has_extra(e, "value") && rb_xv) {
            return atoi(rb_xv);
        } }
    return dflt;
}


static int s_eff_extra_true(const AbilityEffect *e, const char *k){
    const char *v = rb_effect_extra(e, k);
    return (v && (!strcmp(v,"true") || !strcmp(v,"1"))) ? 1 : 0;
}

static int s_eff_extra_int(const AbilityEffect *e, const char *k, int dflt){
    const char *v = rb_effect_extra(e, k);
    if(!v || !*v) return dflt;
    return atoi(v);
}

static int s_has_group(const AbilityEffect *e, const char **out){
    { const char *rb_xv = rb_effect_extra_any(e, (const char *const[]){"group_names", "group_name"}, 2); if (rb_effect_has_extra_any(e, (const char *const[]){"group_names", "group_name"}, 2) && rb_xv) {
            *out = rb_xv; return 1;
        } }
    return 0;
}

static int s_has_chars(const AbilityEffect *e, const char **out){
    { const char *rb_xv = rb_effect_extra(e, "characters"); if (rb_effect_has_extra(e, "characters") && rb_xv) {
            *out = rb_xv; return 1;
        } }
    return 0;
}

/* Mirror the gate that guards the `filter_subset()` call in state.rs
   (set_cost 1040-1044, set_blade_type 1118-1122, modify_cost 1722-1726):
   ANY of group_names / exclude_group_names / characters / exclude_characters
   turns the filter on. Checking only the positive keys loses every
   exclude-only shape. */
static int s_filter_requested(const AbilityEffect *e){
    static const char *keys[4] = { "group_names", "exclude_group_names",
                                   "characters", "exclude_characters" };
    for(int k=0;k<4;k++){
        const char *v = rb_effect_extra(e, keys[k]);
        if(v && *v) return 1;
    }
    return 0;
}

/* Copy a comma/space separated list into `buf`, translating the Japanese
   comma 、 (U+3001, UTF-8 E3 80 81) to an ASCII ',' first.
   strtok() treats every BYTE of its delimiter set as a delimiter, so passing
   "、 " splits any token containing a byte of 、 -- 虹ヶ咲 is E8 99 B9 | E3 83 B6
   | E5 92 B2, and the ヶ (E3 83 B6) is cut at the E3, leaving no token equal to
   the group name. Only ASCII separators reach strtok after this. */
static void s_copy_list_tokens(char *buf, size_t cap, const char *s) {
    size_t w = 0;
    for (size_t r = 0; s[r] && w + 1 < cap; ) {
        if ((unsigned char)s[r] == 0xE3 && (unsigned char)s[r + 1] == 0x80 &&
            (unsigned char)s[r + 2] == 0x81) {
            buf[w++] = ',';
            r += 3;
        } else {
            buf[w++] = s[r++];
        }
    }
    buf[w] = 0;
}

static int s_match_chars(int cid, const char *chars){
    if(!chars) return 1;
    char buf[256]; s_copy_list_tokens(buf, sizeof buf, chars);
    char *tok = strtok(buf, ", ");
    const char *arr[8]; int n = 0;
    while(tok && n < 8){ arr[n++] = tok; tok = strtok(NULL, ", "); }
    if(n == 0) return 1;
    return rb_card_matches_characters(cid, arr, n);
}

static int s_matches_excluded_tokens(int cid, const AbilityEffect *e, const char *key, int characters) {
    const char *value = rb_effect_extra(e, key);
    if (!value || !*value) return 0;
    char buf[256];
    s_copy_list_tokens(buf, sizeof buf, value);
    char *tok = strtok(buf, ", ");
    while (tok) {
        if (characters) {
            const char *arr[1] = { tok };
            if (rb_card_matches_characters(cid, arr, 1)) return 1;
        } else if (rb_card_matches_group_str(cid, tok)) {
            return 1;
        }
        tok = strtok(NULL, ", ");
    }
    return 0;
}

static int s_excluded_group(int cid, const AbilityEffect *e) {
    return s_matches_excluded_tokens(cid, e, "exclude_group_names", 0);
}

static int s_excluded_chars(int cid, const AbilityEffect *e) {
    return s_matches_excluded_tokens(cid, e, "exclude_characters", 1);
}

static int s_pass_filter(int cid, const char *grp, const char *chars){
    if(grp && !rb_card_matches_group_str(cid, grp)) return 0;
    if(!s_match_chars(cid, chars)) return 0;
    return 1;
}

static int s_blade_color_idx(const char *bt){
    if(!bt) return -1;
    /* Rust blade.rs:42-52 parses the blade colour into BladeColor; the stored
       code is the BladeColor ORDINAL (Peach, Red, Yellow, Green, Blue, Purple,
       All) and rb_blade_color_to_heart maps it to a HeartColor exactly like
       scoring.rs:99-111. The old table had Blue and Yellow swapped (blue=2,
       yellow=4), so a blue recolour landed on heart03 and a yellow one on
       heart05. */
    if(!strcmp(bt,"peach")||!strcmp(bt,"桃")) return 0;
    if(!strcmp(bt,"red")||!strcmp(bt,"赤ブレード")) return 1;
    if(!strcmp(bt,"yellow")||!strcmp(bt,"黄ブレード")) return 2;
    if(!strcmp(bt,"green")||!strcmp(bt,"緑ブレード")) return 3;
    if(!strcmp(bt,"blue")||!strcmp(bt,"青ブレード")) return 4;
    if(!strcmp(bt,"purple")||!strcmp(bt,"紫ブレード")) return 5;
    if(!strcmp(bt,"all")) return 6;
    return -1;
}

static int s_heart_idx(const char *h){
    /* RAW HeartColor values (the card blob's encoding). The friendly names are
       local aliases; heartNN/b_all/all/draw/score go through the canonical
       parser so this table cannot drift from it again. "orange" is the 橙
       heart (Orange, 11) -- NOT heart06, which the C enum unfortunately also
       calls RB_HEART_ORANGE. */
    if(!h) return RB_HEART_PINK;
    if(!strcmp(h,"pink"))   return RB_HEART_PINK;
    if(!strcmp(h,"red"))    return RB_HEART_RED;
    if(!strcmp(h,"yellow")) return RB_HEART_YELLOW;
    if(!strcmp(h,"green"))  return RB_HEART_GREEN;
    if(!strcmp(h,"blue"))   return RB_HEART_BLUE;
    if(!strcmp(h,"purple")) return RB_HEART_PURPLE;
    if(!strcmp(h,"orange")) return 11;
    if(!strncmp(h,"heart",5) || !strncmp(h,"b_",2) ||
       !strcmp(h,"all") || !strcmp(h,"draw") || !strcmp(h,"score"))
        return (int)rb_parse_heart_color(h);
    return RB_HEART_PINK;
}

/* DELETED 2026-10-03: rb_bulk_state_evaluate.
 *
 * A SECOND, ~300-line copy of execute_change_state
 * (engine/src/ability/effects/change_state.rs:119-781), living in the same
 * translation unit as the live copy rb_effect_change_state (state.c:70).
 *
 * Proof it is dead, by name, over every .c / .h / .py / .md / .sh and the
 * Makefile (the only other hit is a DEPENDENCY_AUDIT.md table row): zero call
 * sites and zero declarations. It was introduced as a "BULK COPY" of the Rust
 * function, after which rb_effect_change_state was rebuilt properly; the
 * replacement was made live and the copy was left.
 *
 * Why deleting it is the fix rather than tidying: two C implementations of one
 * Rust function in one file is the exact hazard this audit was opened for -- the
 * copy was stale, not merely redundant. Inside it, the candidate scan called
 * rb_card_matches_type + rb_card_matches_group_str + s_match_chars directly and
 * NEVER rb_matching_ids, so it dropped the cost_limit / blade_limit filter; its
 * state decision keyed off the `state_filter` extra instead of `state_change`,
 * where Rust has a three-way branch (change_state.rs:390-398); it swept auto
 * abilities for `actor` only, where Rust sweeps both seats
 * (change_state.rs:765-768); and it carried none of the seven fixes just landed
 * in rb_effect_change_state. Anything that ever called it would silently
 * disagree with Rust on 69 member `change_state` steps.
 *
 * Rust has no second entry point here: `ActionType::ChangeState` is a single
 * variant (enums.rs) and dispatch.rs routes it to one function. The live twin
 * is rb_effect_change_state; the choice resume re-drives that same function
 * through its "Honour prior selected_cards relay" branch, which is what
 * choice.c:1897-1915 documents.
 *
 * Same shape as the earlier rb_effect_modify_hearts deletion above: a C
 * duplicate with no callers and no Rust counterpart. */

/* player_prefix — "P1"/"P2" for the card's owner (mirror misc.rs:player_prefix) */
static const char *s_player_prefix(GameState *g, int card_id){
    if(card_id >= 0){
        for(int pl=0; pl<2; pl++){
            RbPlayer *P = &g->p[pl];
            for(int q=0;q<RB_STAGE_SIZE;q++) if(P->stage[q]==card_id) return pl==0?"P1":"P2";
            for(int i=0;i<P->live.n;i++) if(P->live.cards[i]==card_id) return pl==0?"P1":"P2";
            for(int i=0;i<P->hand.n;i++) if(P->hand.cards[i]==card_id) return pl==0?"P1":"P2";
        }
    }
    return g->active == 0 ? "P1" : "P2";
}

static void s_push_revert(GameState *g, int card_id, const char *duration, int kind,
                          int previous, int previous2, const char *text) {
    if (!g || card_id < 0 || !duration || !strcmp(duration, "permanent") ||
        g->n_temp_effects >= RB_MAX_TEMP_EFFECTS) return;
    RbTempEffect *te = &g->temp_effects[g->n_temp_effects++];
    memset(te, 0, sizeof(*te));
    te->card_id = card_id;
    te->dur = rb_parse_duration(duration);
    te->gained_card_id = -1;
    te->gained_index = -1;
    te->revert_kind = kind;
    te->previous_value = previous;
    te->previous_value2 = previous2;
    if (text) snprintf(te->revert_text, sizeof(te->revert_text), "%s", text);
}

static int s_state_filter_matches(GameState *g, const AbilityEffect *e, int card_id,
                                  const char *card_type, const char *group_filter,
                                  int cost_limit, const char *cost_op,
                                  int blade_limit, const char *blade_op,
                                  int exclude_self_id) {
    (void)g;
    if (card_id < 0 || card_id == exclude_self_id) return 0;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbCardFilter, filter_heap);
    if (!filter_heap) return 0;
#define filter (*filter_heap)
#else
    RbCardFilter filter;
#endif
    rb_effect_filter_subset(e, &filter);
    /* The caller decides card_type / group / cost_limit / blade_limit for this
       scan (state.rs:318-325 rebuilds CardFilter::default() and fills those
       four fields explicitly). Drop everything rb_effect_filter_subset pulled
       in so an unset group_filter cannot keep the effect's own group_names.
       local_filter_from_public (util.c:965-966) keys card_type and group off
       the STRING, not off has_group, so the text has to be cleared too. */
    filter.card_type[0] = 0;
    filter.group[0] = 0;
    filter.has_group = 0;
    filter.has_cost_limit = 0;
    filter.has_original_blade = 0;
    if (card_type && *card_type) snprintf(filter.card_type, sizeof(filter.card_type), "%s", card_type);
    if (group_filter && *group_filter) {
        snprintf(filter.group, sizeof(filter.group), "%s", group_filter);
        filter.has_group = 1;
    }
    if (cost_limit >= 0) {
        filter.cost_limit = cost_limit;
        filter.has_cost_limit = 1;
        if (cost_op) snprintf(filter.cost_op, sizeof(filter.cost_op), "%s", cost_op);
    }
    if (blade_limit >= 0) {
        filter.original_blade_limit = blade_limit;
        filter.has_original_blade = 1;
        if (blade_op) snprintf(filter.original_blade_op, sizeof(filter.original_blade_op), "%s", blade_op);
    }
    filter.has_filter = filter.card_type[0] || filter.has_group || filter.has_cost_limit ||
                        filter.has_characters || filter.has_exclude_characters ||
                        filter.n_heart_colors > 0 || filter.n_name_fragments > 0 ||
                        filter.n_cost_values > 0 || filter.has_original_blade ||
                        filter.has_cost_total || filter.has_blade_limit || filter.has_exclude_self;
    int ids[1] = {card_id};
    if (!rb_matching_ids(&filter, ids, 1, ids, 1)) return 0;
    if (s_excluded_group(card_id, e) || s_excluded_chars(card_id, e)) return 0;
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef filter
#endif
}

/* ── Ported from engine/src/core/card.rs (Card impl block) ──────────────── */

/* Mirror Card::total_hearts (card.rs:4453-4461) — sum base_heart, and fall
   back to need_heart ONLY when the card has no base_heart section. Blade and
   need hearts are never folded in (Q149/Q172: 「ハートの総数」 counts the
   member's basic hearts plus ability-granted ones, not blade/need hearts).

   CITATION CORRECTION 2026-10-05: this comment (and the two sibling copies at
   ability/condition.c and ability/util.c) cited `card.rs:4194-4202`. The real
   `pub fn total_hearts` body is card.rs:4453-4461 — 4194 and 4263 land in
   unrelated card methods, and so does 4370-4379 (that range is the
   surplus-heart per-colour loop, `card.rs:4360-4388`). Verified by locating
   the single `pub fn total_hearts` in engine/src/core/card.rs.

   SEMANTICS UNCHANGED, and deliberately still a DUPLICATE rather than a
   consolidation: the three copies agree on the shape above, which is what
   tests/test_parity_dead_twins.c pins. Consolidating is not provably safe
   here because two of the three live in translation units this batch does not
   own (see BLOCKED-ON in the batch report).

    Rule 2.9.1: a member's hearts are the hearts its player gains for the live
    success check (8.3.14-8.3.16); Rule 2.9.3: every heart-icon column printed
    on the member counts. */
int rb_card_total_hearts(const Card *c) {
    if (!c) return 0;
    int total = 0;
    if (c->num_base > 0) {
        for (int h = 0; h < c->num_base && h < c->n_hearts; h++) total += c->heart_count[h];
        return total;
    }
    if (c->n_hearts > 0) {
        int start = c->num_base + c->num_blade;
        int end = start + c->num_need;
        for (int h = start; h < end && h < c->n_hearts; h++) total += c->heart_count[h];
    }
    return total;
}

/* NOTE: rb_card_has_blade_heart / has_score_icon / has_all_blade live in
   src/ability/util.c (single owners; deleted duplicates here 2026-09-14).
   util.c's versions match card.rs: has_blade_heart = blade_heart.is_some()
   (num_blade>0) or special non-empty; has_all_blade scans the blade section
   for BAll. */

/* Mirror Card::get_score — score.unwrap_or(0).
   Rule 2.10.1: score is the value a live card yields when the live succeeds;
   Rule 8.4.2 sums it in the live win/lose check. */
int rb_card_get_score(const Card *c) {
    if (!c) return 0;
    return c->score;
}

/* Mirror Card::need_heart_satisfied — delegates to check_heart_requirement. */
int rb_card_need_heart_satisfied(const Card *c, const int *need, const int *provided) {
    (void)c;
    return rb_check_heart_requirement(need, provided);
}

/* Mirror check_heart_requirement (engine/src/core/card.rs).
   Rule 2.11.3: need hearts are satisfied when every non-wildcard note has at
   least its colour count and the total provided is at least the sum of all
   notes; Rule 8.3.16.1.1 lets each all-colour icon stand for one of the six
   colours. */
int rb_check_heart_requirement(const int *need, const int *provided) {
    if (!need || !provided) return 0;
    int total_need = 0, total_prov = 0;
    for (int c = 0; c < 8; c++) { total_need += need[c]; total_prov += provided[c]; }
    if (total_need == 0) return 1;
    if (total_prov < total_need) return 0;
    int wildcard_00 = provided[0];
    int wildcard_all = provided[7];
    int wildcard_remaining = wildcard_00 + wildcard_all;
    int remaining[8];
    for (int c = 0; c < 8; c++) remaining[c] = provided[c];
    for (int c = 0; c < 8; c++) {
        if (c == 0) continue;
        int needed = need[c];
        if (needed == 0) continue;
        int prov_val = remaining[c];
        if (prov_val + wildcard_remaining < needed) return 0;
        int shortfall = (needed - prov_val) > 0 ? (needed - prov_val) : 0;
        wildcard_remaining -= shortfall;
        int consumed = needed < remaining[c] ? needed : remaining[c];
        remaining[c] -= consumed;
    }
    if (need[0] > 0) {
        int leftover_sum = 0;
        for (int c = 1; c < 7; c++) leftover_sum += remaining[c];
        if (leftover_sum + (wildcard_remaining > 0 ? wildcard_remaining : 0) < need[0]) return 0;
    }
    return 1;
}

/* HeartColor -- mirrors engine/src/core/card/data.rs HeartColor + impl.
   The values are the SHARED CARD BLOB's own encoding (compile_cards.py
   HEART_COLORS, card_binary.rs:380-394): 0=Heart00 .. 6=Heart06,
   7=BAll, 8=Draw, 9=Score, 10=All, 11=Orange. Card.heart_color[] stores
   exactly these, so every function below takes RAW enum values.

   Rule 2.1.1.1: a heart icon is one of the seven colours; Rule 2.1.1.2: the
   colourless icon specifies no colour; Rule 2.1.1.3: the "all" icon may be
   treated as any one of the six colours (8.3.15.1.1); Rule 2.1.1.4: orange is
   never a colour a player may choose. */
int rb_heart_color_index(int color) {
    /* heart_color_table! (data.rs:105-122) -- the 8-BUCKET heart space.
       Non-injective by design: BAll/Draw/Score fold to the colourless
       bucket and All shares the wildcard bucket; Orange is index 8,
       deliberately OUTSIDE [u8; 8] (cheer.rs guards idx < 8). */
    switch (color) {
        case 0: case 7: case 8: case 9: return 0;
        case 1: case 2: case 3: case 4: case 5: case 6: return color;
        case 10: return 7;   /* All  */
        case 11: return 8;   /* Orange */
        default: return 0;
    }
}
int rb_heart_color_from_index(int i) {
    /* HeartColor::from_index (data.rs:160-173): 7 is All and 8 is Orange. */
    if (i >= 0 && i <= 6) return i;
    if (i == 7) return 10;   /* All    */
    if (i == 8) return 11;   /* Orange */
    return 0;
}
const char *rb_heart_color_short_label(int color) {
    switch (color) {
        case 0:  return "h00";
        case 1:  return "h01";
        case 2:  return "h02";
        case 3:  return "h03";
        case 4:  return "h04";
        case 5:  return "h05";
        case 6:  return "h06";
        case 7:  return "b_all";
        case 8:  return "draw";
        case 9:  return "score";
        case 10: return "all";
        case 11: return "orange";
        default: return "h00";
    }
}
const char *rb_heart_color_as_str(int color) {
    switch (color) {
        case 0:  return "heart00";
        case 1:  return "heart01";
        case 2:  return "heart02";
        case 3:  return "heart03";
        case 4:  return "heart04";
        case 5:  return "heart05";
        case 6:  return "heart06";
        case 7:  return "b_all";
        case 8:  return "draw";
        case 9:  return "score";
        case 10: return "all";
        case 11: return "orange";
        default: return "heart00";
    }
}
/* §8 Flat ISA native primitive: change_state(energy_card, active, self, count). */
int rb_flat_native_energy_active(GameState *g, int actor, int count) {
    if (!g || count < 1 || count > 20) return 0;
    int who = (actor >= 0 && actor <= 1) ? actor : 0;
    RbPlayer *P = &g->p[who];
    int total = P->energy.n;
    if (total <= 0) return 1;
    int active = P->energy_active;
    if (active < 0) active = 0;
    if (active > total) active = total;
    int waited = total - active;
    if (waited <= 0) return 1;
    int eff = count < waited ? count : waited;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, chosen, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, chosen_mask, RB_MAX_ZONE);
    RB_TIGHT_HEAP_ARRAY(int, rebuilt, RB_MAX_ZONE);
    if (!chosen || !chosen_mask || !rebuilt) return 0;
    memset(chosen_mask, 0, (size_t)RB_MAX_ZONE * sizeof(int));
#else
    int chosen[RB_MAX_ZONE];
    int chosen_mask[RB_MAX_ZONE];
    memset(chosen_mask, 0, sizeof chosen_mask);
    int rebuilt[RB_MAX_ZONE];
#endif
    for (int i = 0; i < eff; i++) {
        int idx = active + i;
        chosen_mask[idx] = 1;
        chosen[i] = P->energy.cards[idx];
        rb_mods_set_orientation(&g->mods, chosen[i], "active");
    }
    int nr = 0;
    for (int i = 0; i < eff; i++) rebuilt[nr++] = chosen[i];
    for (int i = 0; i < total; i++) if (!chosen_mask[i]) rebuilt[nr++] = P->energy.cards[i];
    for (int i = 0; i < nr; i++) P->energy.cards[i] = rebuilt[i];
    P->energy_active = active + eff;
    if (P->energy_active > total) P->energy_active = total;
    rb_recalc_constants(g);
    return 1;
}
/* NOTE: rb_parse_heart_color lives in src/ability/util.c (single owner;
   deleted duplicate here 2026-09-14). util.c's version covers the full
   card.rs mapping incl. draw/score/b_all. */
/* NOTE: CardDatabase-method ports (rb_card_get_card_id/names/get,
   has_trigger, triggerless_text, filter_subset, fires_on_opponent_effects,
   energy_cost_total, has_optional_payment, effective_energy_cost_total)
   live in src/core/card.c (single owner; deleted duplicates here
   2026-09-14). */

