#include "rabuka_internal.h"
/* ── Deck-order context: the C's LookAndSelectStep::Order { ordered } (choice.rs:2990) ──
 */

/* choice/choice_position.c — deck-order context, position change/destination,
   conditional alternative, double baton touch, conditional optional, heart
   colour/type and choice-condition handlers, split out of choice.c. */

#include "choice_internal.h"

/* File-static for the same reason g_look is: the prompt spans several queue
 * resumptions, so the accumulator cannot live in a stack frame. choice.c owns
 * it; the producer (rb_order_prompt_begin, below) is called from the move
 * site in move_missing.c. */
/* R3e: deck-order accumulator lives in RbResolverState.carried.order_*. */
void rb_order_prompt_set_to_bottom(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.order_to_bottom = v ? 1 : 0;
}

static void order_emit_prompt(GameState *g, int pl, int actor, int n_pool);

int rb_order_prompt_begin(GameState *g, int actor, const int *cards, int n,
                          int reverse_pool)
{
    if (!g || !cards || n <= 1) return 0;
    if (n > RB_MAX_ZONE) n = RB_MAX_ZONE;
    RbResolverState *r = rb_cur_resolver(g);
    int pl = (actor >= 0 && actor <= 1) ? actor : 0;
    int pool[RB_MAX_ZONE];
    for (int i = 0; i < n; i++) pool[i] = cards[i];
    if (reverse_pool)
        for (int i = 0, j = n - 1; i < j; i++, j--) {
            int t = pool[i]; pool[i] = pool[j]; pool[j] = t;
        }
    rb_look_clear(g, pl);
    for (int i = 0; i < n; i++) rb_look_add(g, pl, pool[i]);
    int oa = (actor >= 0 && actor <= 1) ? actor : pl;
    if (r) {
        rb_i16vec_clear(&r->carried.order_cards);
        r->carried.order_player = (int8_t)pl;
        r->carried.order_actor = (int8_t)oa;
    }
    order_emit_prompt(g, pl, oa, n);
    return 1;
}

static void order_emit_prompt(GameState *g, int pl, int actor, int n_pool)
{
    char desc[128];
    snprintf(desc, sizeof(desc), "Choose order for cards on deck (%d cards)", n_pool);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, n_pool, 0, "order");
    rb_choice_set_description(&g->queue.pending, desc);
    rb_resolver_set_look_owner(g, pl);
}

int rb_move_handle_order_selection(GameState *g, const char *selected)
{
    if (!g || !selected) return -1;
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return -1;
    int pl = r->carried.order_player;
    if (pl < 0 || pl > 1)
        pl = choice_pending_seat(g, 0);
    int pool[RB_MAX_ZONE];
    int n = rb_looked_at_pool(g, pl, pool, RB_MAX_ZONE);
    {
        const char *q = selected;
        if (*q == '+') q++;
        if (!*q) return -1;
        for (const char *d = q; *d; d++)
            if (*d < '0' || *d > '9') return -1;
    }
    char *end = NULL;
    long idx = strtol(selected, &end, 10);
    if (!end || *end || end == selected || idx < 0 || idx >= n) return -1;
    rb_i16vec_push(&r->carried.order_cards, pool[idx]);
    rb_look_remove(g, pl, pool[idx]);
    n = rb_looked_at_pool(g, pl, pool, RB_MAX_ZONE);
    if (n > 1) {
        int actor = (r->carried.order_actor >= 0 && r->carried.order_actor <= 1)
                        ? r->carried.order_actor : pl;
        order_emit_prompt(g, pl, actor, n);
        return 1;
    }
    for (int i = 0; i < n; i++)
        rb_i16vec_push(&r->carried.order_cards, pool[i]);
    rb_look_clear(g, pl);
    RbPlayer *P = &g->p[pl];
    if (rb_debug_enabled("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[ORDER_ANS] pl=%d idx=%ld pool_n=%d order_n=%d deck_n=%d\n",
                pl, idx, n, r->carried.order_cards.n, P->deck.n);
    if (r->carried.order_to_bottom) {
        for (int i = 0; i < r->carried.order_cards.n; i++) {
            if (P->deck.n >= RB_MAX_ZONE) break;
            P->deck.cards[P->deck.n++] = r->carried.order_cards.v[i];
        }
    } else {
        for (int i = r->carried.order_cards.n - 1; i >= 0; i--) {
            if (P->deck.n >= RB_MAX_ZONE) break;
            for (int k = P->deck.n; k >= 1; k--) P->deck.cards[k] = P->deck.cards[k - 1];
            P->deck.cards[0] = r->carried.order_cards.v[i];
            P->deck.n++;
        }
    }
    for (int i = 0; i < r->carried.order_cards.n; i++)
        rb_resolver_moved_push(g, r->carried.order_cards.v[i]);
    rb_i16vec_clear(&r->carried.order_cards);
    r->carried.order_player = -1;
    r->carried.order_actor = -1;
    r->carried.order_to_bottom = 0;
    return 0;
}

/* Record a stage swap from an ANSWER with the resolution's card identity.
   Rust publishes `gs.activating_card = activating_card` for the WHOLE
   resolution (resolver.rs:1317) and record_stage_position_swap stamps
   cause_card_id from it (modifiers.rs:3020-3042). The C restores
   activating_card when the activation frame unwinds and its memset default is
   0 (a legal id), so at answer time the parked prompt's host is the surviving
   identity: the Liella!-effect movement condition reads cause_card_id's group
   and could never match with a cause of card 0. */
static void pos_swap_with_cause(GameState *g, int a, int src_idx, int b, int dst_idx) {
    int saved = g->activating_card;
    if (rb_resolver_resume_host(g) >= 0 && saved <= 0)
        g->activating_card = rb_resolver_resume_host(g);
    rb_record_stage_position_swap(g, a, src_idx, b, dst_idx);
    g->activating_card = saved;
}

void rb_resolver_handle_order_selection(GameState *g, const char *selected) {
    if (!g) return;
    int r = rb_move_handle_order_selection(g, selected);
    /* r < 0 is Rust's Err: the answer is invalid and the prompt stands
     * (choice.rs:2994-2998). */
    if (r < 0) return;
    if (r == 1) return;                 /* re-armed over the shrunken pool */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
    if (tmp_heap) { tmp_heap->gs = g; rb_resolver_clear_choice_state_and_resume(tmp_heap); }
#else
    RbAbilityResolver tmp; memset(&tmp,0,sizeof(tmp)); tmp.gs=g;
    rb_resolver_clear_choice_state_and_resume(&tmp);
#endif
}

/* ── handle_position_change_choice (choice.rs:2652) — faithful: skip, ChoiceRoute::Raw parsing, formation plan, position_change execution ── */

/* The C's extra_kv accessor for the fields this handler reads (Rust's
   AbilityEffect::position_any / exclude_position_any are getters over the same
   kv list). */

/* The formation plan spans several prompts. The C's RbAbilityResolver is a
   stack local built per ANSWER (rb_resume_with_choice_indices_internal), so the
   plan cannot live on `self`; file-static storage is the same idiom choice.c
   already uses for s_order_cards / g_look. Mirrors
   AbilityResolver.carried.formation_plan (choice/position.rs:157-247,
   position.rs:833-955). Indexed by stage SLOT: slot identity is what a
   formation change permutes, so two slots holding one id stay distinct. */
/* R3d: formation plan lives in RbResolverState.carried.formation_plan. */
static void pos_formation_reset(GameState *g) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.n_formation_plan = 0;
}

/* Stamp a position route on the entry that OWNS the open prompt. `cur` can
   have advanced past it (the watchers a formation enqueues), and the answer
   path reads the owner's route (choice.c, the position arm). */
static void pos_set_route(GameState *g, const char *raw)
{
    rb_queue_set_choice_route_raw_for(g, g ? g->queue.choice_entry : -1, raw);
}

/* choice/position.rs:29-37 maps the answer to a canonical area name. */
static const char *pos_area_name(int idx)
{
    switch (idx) {
    case 0: return "left";
    case 1: return "center";
    case 2: return "right";
    default: return NULL;
    }
}

int rb_resolver_handle_position_change_choice(RbAbilityResolver *self, GameState *g,
                                               const char *choice_card_no, const char *selected) {
    if (!self || !g) return -1;
    const char *sel = selected ? selected : "";
    /* "skip" selection: clear formation plan and pending actions
       (choice/position.rs:17-26). */
    if (!strcmp(sel, "skip")) {
        pos_formation_reset(g);
        rb_queue_set_pending_actions(g, 0);
        rb_resolver_clear_choice_state_and_resume(self);
        return 0;
    }
    /* Parse choice_card_no for position_change: prefix */
    const char *raw_ccn = choice_card_no ? choice_card_no : "";
    const char *pc_prefix = strstr(raw_ccn, "position_change:");
    int master = choice_master_seat(g, g->active);
    int answerer = (self->actor == 0 || self->actor == 1) ? self->actor
                                                           : choice_pending_seat(g, master);
    if (rb_debug_enabled("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[POS_HANDLER] raw='%s' sel='%s' prefix=%s\n",
                raw_ccn, sel, pc_prefix ? "yes" : "no");
    const char *target_str = "self";
    const char *explicit_source_pos = NULL;
    const char *route_fixed = NULL;
    int was_select = 0;
    /* The answer is an INDEX into the prompt's ordered candidate list; resolve
       it to the real stage area first (the area_select convention, Rust's
       ctx.mfi). The list rides RbChoice.filtered_indices because the flat
       RbChoice has no options vector. */
    int sel_area = -1;
    if (sel[0] >= '0' && sel[0] <= '9') {
        int pick = atoi(sel);
        sel_area = pick;
        const RbChoice *pend = &g->queue.pending;
        if (pend->n_filtered_indices > 0) {
            if (pick >= 0 && pick < pend->n_filtered_indices)
                sel_area = pend->filtered_indices[pick];
        }
    }
    int sel_seat = (sel_area >= RB_STAGE_SIZE) ? 1 : 0;
    if (pc_prefix) {
        const char *after = pc_prefix + strlen("position_change:");
        if (!strncmp(after, "opponent:front", 15)) {
            int actor = master;
            int pl = actor ^ 1;
            RbPlayer *P = &g->p[pl];
            int occupied[RB_STAGE_SIZE];
            int n_occupied = 0;
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (P->stage[i] >= 0) occupied[n_occupied++] = i;
            int pick = atoi(sel);
            int src_idx = pick >= 0 && pick < n_occupied ? occupied[pick] : -1;
            /* choice/position.rs:41-46: the picked member is the SOURCE and the
               destination is the "front" area -- the MIRROR of the activating
               member's area on the opponent's stage (Rule 4.5.7,
               position.rs:997-1014 + zones.rs front_area: left<->right,
               center stays). The old code used the host's own area as the
               destination, so the opponent member moved to the wrong side. */
            int host_area = -1;
            int host = rb_resolver_resume_host(g);
            for (int i = 0; i < RB_STAGE_SIZE; i++)
                if (host >= 0 && g->p[actor].stage[i] == host) host_area = i;
            int dst_idx = (host_area >= 0) ? (RB_STAGE_SIZE - 1 - host_area) : 1;
            if (src_idx >= 0 && src_idx != dst_idx && P->stage[src_idx] >= 0) {
                int moved = P->stage[src_idx];
                int displaced = P->stage[dst_idx];
                if (rb_stage_position_change_with_bags(P, src_idx, dst_idx) >= 0) {
                    g->position_change_occurred_this_turn = 1;
                    /* choice/position.rs:288-343 records the swap evidence. */
                    pos_swap_with_cause(g, moved, src_idx, displaced, dst_idx);
                    rb_recalc_constants(g);
                    rb_trigger_auto_abilities_for_movement_current(g);
                }
            }
            rb_resolver_clear_choice_state_and_resume(self);
            return 0;
        }
    /* Parse target and position from "position_change:target:select" or "position_change:target:member" */
        const char *first_colon = strchr(after, ':');
        if (first_colon) {
            char target_buf[32];
            int tlen = (int)(first_colon - after);
            if (tlen >= sizeof(target_buf)) tlen = sizeof(target_buf) - 1;
            strncpy(target_buf, after, tlen);
            target_buf[tlen] = '\0';
            target_str = rb_strdup2(target_buf);
            const char *rest = first_colon + 1;
            if (!strncmp(rest, "select", 6) &&
                (rest[6] == '\0' || rest[6] == ':')) {
                was_select = 1;
                /* misc.c carries a FIXED destination on the tail
                   ("select:{dest}") because the C's answer-time entry is a
                   placeholder with no effect to read (choice/position.rs:93-96
                   reads modified.position_any() from gs.entry_effect()). */
                if (rest[6] == ':') route_fixed = rest + 7;
                /* The answer is an index into valid_sources; sel_area already
                   carries the raw slot (area + 3*side for the seat-agnostic
                   form, misc.c). choice/position.rs:61-66 splits the same two
                   pieces out of the "player:position" option string. */
                if (sel_area >= 0) {
                    const char *nm = pos_area_name(sel_area % RB_STAGE_SIZE);
                    explicit_source_pos = nm ? nm : sel;
                    if (sel_seat) target_str = "opponent";
                } else {
                    explicit_source_pos = sel;
                }
            } else if (rb_stage_position_index(rest) != -1) {
                explicit_source_pos = rest;
            } else {
                /* rest is a member identifier */
            }
        }
    }
    /* If this was a select choice, the user chose the source member.
       Now either use a fixed destination or ask for destination
       (choice/position.rs:81-153). */
    if (was_select) {
        pos_formation_reset(g);   /* a new prompt chain starts here */
        int actor = answerer;
        /* The effect the prompt belongs to: Rust reads gs.entry_effect()
           (choice/position.rs:27), NOT the parked resume_eff, which is
           already cleared by answer time. */
        const AbilityEffect *entry_eff = rb_entry_effect(g);
        const char *fixed_dest = rbe_position_str(entry_eff);
        if (!fixed_dest) fixed_dest = route_fixed;   /* misc.c route tail */
        if (rb_debug_enabled("RB_POS_DEBUG"))
            RB_DEBUG_LOG( "[WAS_SEL] entry_eff=%p action=%s fixed=%s sel_area=%d sel=%s cur=%d n=%d cid=%d aidx=%d act=%d\n",
                    (void *)entry_eff,
                    (entry_eff && rb_effect_action_str(entry_eff)) ? rb_effect_action_str(entry_eff) : "-",
                    fixed_dest ? fixed_dest : "-", sel_area, sel,
                    g->queue.cur, g->queue.n_entries,
                    (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) ? g->queue.entries[g->queue.cur].card_id : -99,
                    (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) ? g->queue.entries[g->queue.cur].ability_idx : -99,
                    g->activating_card);
        const char *src_pos_name = explicit_source_pos ? explicit_source_pos : sel;
        char route_buf2[80];
        snprintf(route_buf2, sizeof route_buf2, "position_change:%s:%s",
                 target_str, src_pos_name);
        /* choice/position.rs:100-105 / :125-130: the entry route names the
           chosen SOURCE before either branch runs, so a destination answer can
           resolve it back. */
        pos_set_route(g, route_buf2);
        if (fixed_dest) {
            /* choice/position.rs:97-112: the destination is FIXED, so there is
               no second prompt -- move the picked member there. */
            int pl = (rb_target_player_from_str(target_str) == RB_TARGET_SELF && actor >= 0 && actor <= 1)
                   ? actor : rb_resolve_target_player(g, target_str);
            if (pl < 0 || pl > 1) pl = actor;
            if (pl >= 0 && pl <= 1) {
                int src_idx = rb_stage_position_index(src_pos_name);
                int dst_idx = rb_stage_position_index(fixed_dest);
                if (src_idx >= 0 && dst_idx >= 0 && src_idx != dst_idx &&
                    g->p[pl].stage[src_idx] >= 0) {
                    int a = g->p[pl].stage[src_idx];
                    int b = g->p[pl].stage[dst_idx];
                    if (rb_stage_position_change_with_bags(&g->p[pl], src_idx, dst_idx) >= 0) {
                        g->position_change_occurred_this_turn = 1;
                        /* apply_selected_position_change (choice/position.rs:288-343)
                           records the same swap evidence as the executor paths. */
                        pos_swap_with_cause(g, a, src_idx, b, dst_idx);
                        rb_recalc_constants(g);
                        rb_trigger_auto_abilities_for_movement_current(g);
                    }
                }
            }
            rb_resolver_clear_choice_state_and_resume(self);
            return 0;
        }
        /* choice/position.rs:113-152: ask WHERE to move the chosen member.
           Options are every position except the source, in stage order; the
           answer is an index into that list, carried in filtered_indices. */
        int src_raw = rb_stage_position_index(src_pos_name);
        int cands[RB_STAGE_SIZE];
        int n_cands = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (i != src_raw) cands[n_cands++] = i;
        if (n_cands == 0) {
            rb_resolver_clear_choice_state_and_resume(self);
            return 0;
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
        if (!ch_heap) return 0;
#define ch (*ch_heap)
#else
        RbChoice ch;
#endif
        memset(&ch, 0, sizeof(ch));
        ch.kind = RB_CHOICE_SELECT_TARGET;
        ch.count = n_cands;
        ch.allow_skip = 0;
        snprintf(ch.description, sizeof(ch.description),
                 "Choose destination for position change (currently at %s)", src_pos_name);
        ch.route = RB_ROUTE_SELECT_TARGET;
        strncpy(ch.target, "position|destination", sizeof(ch.target) - 1);
        for (int i = 0; i < n_cands; i++) ch.filtered_indices[i] = cands[i];
        ch.n_filtered_indices = n_cands;
        ch.actor = actor;
        g->queue.pending = ch;
        g->queue.has_pending = 1;
        return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
    }
    /* Formation plan (choice/position.rs:155-247): one destination per stage
       member, each area claimable once, all swaps applied as one batch at the
       end. The plan lives in the file-static s_pos_plan (RbAbilityResolver is
       per-answer in the C). Seeded from the stage on the first answer; the
       producer has already checked it is non-empty. */
    {
        const AbilityEffect *entry_eff = rb_entry_effect(g);
        int is_formation = entry_eff && rbe_multiple_targets_bool(entry_eff);
        int tail_id = -1;
        int tail_numeric = 0;
        if (pc_prefix) {
            const char *after = pc_prefix + strlen("position_change:");
            const char *c2 = strchr(after, ':');
            if (c2 && c2[1]) {
                char *end = NULL;
                long v = strtol(c2 + 1, &end, 10);
                if (end && *end == '\0' && v >= 0) { tail_id = (int)v; tail_numeric = 1; }
            }
        }
        /* The C entry is a placeholder (card_id -1) for inline activations, so
           rb_entry_effect() can be NULL where Rust's gs.entry_effect() is always
           Some. A pure-numeric tail is exactly Rust's formation route
           "position_change:self:{card_id}" (position.rs:378-383); member
           identifiers are card NUMBERS (non-numeric), so the test is exact. */
        if ((is_formation || tail_numeric) && tail_id >= 0) {
            int pl = (rb_target_player_from_str(target_str) == RB_TARGET_SELF &&
                      (answerer == 0 || answerer == 1))
                   ? answerer : rb_resolve_target_player(g, target_str);
            if (pl < 0 || pl > 1) pl = answerer;
            if (pl < 0 || pl > 1) pl = 0;
            /* The effect handle is gone at answer time, so the group filter
               rides the prompt itself (position_destination_prompt copies
               group_names into filter_group). Rebuild the minimal effect the
               destination computation reads. */
            AbilityEffect eff_tmp;
            memset(&eff_tmp, 0, sizeof eff_tmp);
            if (g->queue.pending.filter_group[0])
                rbe_group_names_set_borrowed(&eff_tmp,
                                             g->queue.pending.filter_group);
            const AbilityEffect *plan_eff = entry_eff ? entry_eff : &eff_tmp;
            RbResolverState *fres = rb_cur_resolver(g);
            RbFormationSlot *pos_plan = fres ? fres->carried.formation_plan : NULL;
            if (!pos_plan) return 0;
            if (fres->carried.n_formation_plan == 0) {
                /* position.rs:336-357: one entry per stage SLOT. */
                for (int i = 0; i < RB_STAGE_SIZE; i++) {
                    pos_plan[i].member_id = g->p[pl].stage[i];
                    pos_plan[i].dest_area = -1;
                    pos_plan[i].from_area = i;
                }
                fres->carried.n_formation_plan = RB_STAGE_SIZE;
            }
            int pos_plan_n = fres->carried.n_formation_plan;
            /* choice/position.rs:171-182: first EMPTY entry whose member id
               matches (slot-identity round trip), then the id-only fallback for
               a re-prompt of an assigned slot. */
            int idx = -1;
            for (int i = 0; i < pos_plan_n; i++)
                if (pos_plan[i].member_id == tail_id && pos_plan[i].dest_area < 0) { idx = i; break; }
            if (idx < 0)
                for (int i = 0; i < pos_plan_n; i++)
                    if (pos_plan[i].member_id == tail_id) { idx = i; break; }
            if (idx >= 0 && sel_area >= 0 && sel_area < RB_STAGE_SIZE)
                pos_plan[idx].dest_area = sel_area;
            if (rb_debug_enabled("RB_POS_DEBUG"))
                RB_DEBUG_LOG( "[FORM_PLAN] tail=%d idx=%d dest=%d plan=[%d:%d %d:%d %d:%d]\n",
                        tail_id, idx, sel_area,
                        pos_plan[0].member_id, pos_plan[0].dest_area,
                        pos_plan[1].member_id, pos_plan[1].dest_area,
                        pos_plan[2].member_id, pos_plan[2].dest_area);

            int next = -1;   /* choice/position.rs:185-189 */
            for (int i = 0; i < pos_plan_n; i++)
                if (pos_plan[i].member_id >= 0 && pos_plan[i].dest_area < 0) { next = i; break; }
            if (next >= 0) {
                int areas[RB_STAGE_SIZE];
                int na = rb_misc_position_destinations(g, pl, plan_eff, g->activating_card,
                                                       pos_plan, pos_plan_n,
                                                       areas, RB_STAGE_SIZE);
                if (na > 0) {   /* choice/position.rs:206-238 */
                    char raw2[80];
                    snprintf(raw2, sizeof raw2, "position_change:%s:%d",
                             target_str, pos_plan[next].member_id);
                    pos_set_route(g, raw2);
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_VAR(RbChoice, ch2_heap);
                    if (!ch2_heap) return 0;
#define ch (*ch2_heap)
#else
                    RbChoice ch;
#endif
                    memset(&ch, 0, sizeof(ch));
                    ch.kind = RB_CHOICE_SELECT_TARGET;
                    ch.count = na;
                    ch.allow_skip = plan_eff->is_optional ? 1 : 0;
                    /* Keep the group filter on the chain: the effect handle is
                       gone by the next answer, so the prompt is the carrier. */
                    strncpy(ch.filter_group, g->queue.pending.filter_group,
                            sizeof(ch.filter_group) - 1);
                    snprintf(ch.description, sizeof(ch.description),
                             "Choose destination for member (currently at %s)",
                             next == 0 ? "Left" : (next == 1 ? "Center" : "Right"));
                    ch.route = RB_ROUTE_SELECT_TARGET;
                    strncpy(ch.target, "position|destination", sizeof(ch.target) - 1);
                    for (int i = 0; i < na; i++) ch.filtered_indices[i] = areas[i];
                    ch.n_filtered_indices = na;
                    ch.actor = pl;
                    g->queue.pending = ch;
                    g->queue.has_pending = 1;
                    return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
                }
            }
            /* All assigned, or no legal destination left for the next member:
               apply the batch (choice/position.rs:208-212 / :239-245). */
            rb_misc_finalize_formation_change(g, pl, pos_plan, pos_plan_n);
            pos_formation_reset(g);
            rb_trigger_auto_abilities_for_movement_current(g);
            /* The primary's pause parked the conditional's `finish` (the
               result-condition + followup) as an owned pending action
               (compound.c, mirroring compound/pause.rs). Clear the answered
               prompt and run that batch ON THE ENTRY THAT OWNS IT: clear_
               choice_state_and_resume only drains the queue, so the finish was
               dropped and the blade clause never evaluated. */
            int owner = g->queue.choice_entry;
            rb_resolver_clear_choice_state(self);
            rb_queue_resume_pending_actions_for(g, owner);
            rb_drain_ability_queue(g);
            return 0;
        }
    }
    /* choice.rs:3202-3213 — the ANSWER is the destination. Which member moves
       depends on what the prompt already named:
         * explicit_source_pos — the source-selection prompt already picked the
           member, so apply the swap from that position (Rust's
           apply_selected_position_change, choice.rs:3220-3248);
         * otherwise — this_member, i.e. the activating member, located on the
           target player's stage (position.rs:1046-1089).
       The C used `sel` for BOTH ends, so a plain destination answer made
       source == destination and the swap was skipped every time. */
    int actor = answerer;
    /* position.rs:982 — `target` is "self" on the destination-less step, and
       "self" is the RESOLVER's own player, i.e. the seat the prompt was raised
       for. rb_resolve_target_player("self") hard-codes seat 0, which is wrong
       for the second leg of a `target="both"` step (misc.c emits that leg to
       actor^1), so the prompt's own seat wins whenever the route says "self". */
    int pl = (rb_target_player_from_str(target_str) == RB_TARGET_SELF && actor >= 0 && actor <= 1)
           ? actor
           : rb_resolve_target_player(g, target_str);
    if (pl < 0 || pl > 1) pl = actor;
    /* The answer is an index into the prompt's ordered candidate list when one
       was published (the area_select convention, Rust's ctx.mfi); sel_area
       already resolved it at the top. */
    int dst_idx = (sel_area >= 0 && sel_area < RB_STAGE_SIZE)
                ? sel_area : choice_area_index_from_answer(sel);
    if (dst_idx < 0 || dst_idx >= RB_STAGE_SIZE) {
        rb_resolver_clear_choice_state_and_resume(self);
        return 0;
    }
    if (rb_debug_enabled("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[POS_TAIL] pl=%d explicit=%s dst=%d sel_area=%d filt_n=%d\n",
                pl, explicit_source_pos ? explicit_source_pos : "-", dst_idx, sel_area,
                g->queue.pending.n_filtered_indices);
    if (explicit_source_pos) {
        RbPlayer *P = &g->p[pl];
        int src_idx = rb_stage_position_index(explicit_source_pos);
        if (src_idx >= 0 && src_idx < RB_STAGE_SIZE && src_idx != dst_idx &&
            P->stage[src_idx] >= 0) {
                int a = P->stage[src_idx], b = P->stage[dst_idx];
                if (rb_stage_position_change_with_bags(P, src_idx, dst_idx) >= 0) {
                    g->position_change_occurred_this_turn = 1;
                    /* Same twin as the fixed-destination arm above: Rust
                       record_stage_position_swap (modifiers.rs:2996-3054). */
                    pos_swap_with_cause(g, a, src_idx, b, dst_idx);
                    rb_recalc_constants(g);
                    rb_trigger_auto_abilities_for_movement_current(g);
                }
        }
    } else {
        /* position.rs:1090-1092 — the flag and the two follow-ups are set by
           rb_resume_position_change itself (state.c:1489-1503). */
        char pending_area[16];
        int had_area = rb_selection_area_take(g, pending_area, sizeof(pending_area));
        (void)had_area;
        choice_apply_position_destination(g, pl, rb_resolver_resume_host(g), dst_idx);
    }
    /* choice.rs:3214 — the stored area is spent. */
    rb_selection_area_take(g, NULL, 0);
    pos_formation_reset(g);   /* a non-formation answer ends any stale chain */
    rb_resolver_clear_choice_state_and_resume(self);
    return 0;
}

void rb_resolver_apply_effect_modification(RbAbilityResolver *self, GameState *g,
                                            void (*modifier)(AbilityEffect *)) {
    if (!self || !g) return;
    rb_resolver_clear_choice_state(self);
    if (rb_resolver_resume_eff(g) && modifier) {
        modifier(rb_resolver_resume_eff(g));
    }
    rb_resolver_resume_pending_actions(self);
}

/* ── handle_primary_alternative (choice.rs:2966) — faithful: conditional_alternative branch selection with condition evaluation ── */
void rb_resolver_handle_primary_alternative(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!self || !g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int pick = selected ? atoi(selected) : 0;
    self->conditional_choice = (pick != 0) ? 1 : 0;
    /* Rust also evaluates the alternative_condition if present */
    int cur = g->queue.cur;
    if (cur >=0 && cur < g->queue.n_entries) {
        Ability ab; 
        if (rb_decode_card_ability((uint32_t)g->queue.entries[cur].card_id, g->queue.entries[cur].ability_idx, &ab)==1) {
            if (ab.effect && ab.effect->alternative_condition) {
                int passed = rb_eval_condition_for_host(g, choice_master_seat(g, g->active), rb_resolver_resume_host(g), ab.effect->alternative_condition);
                self->conditional_choice = passed ? 0 : 1;
            }
            rb_free_ability(&ab);
        }
    }
    /* if pending_choice was primary/alternative, clear and resume */
    if (self->conditional_choice==0) {
        /* primary branch */
        if (rb_resolver_resume_eff(g) && rb_resolver_resume_eff(g)->primary_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), rb_resolver_resume_eff(g)->primary_effect, rb_resolver_resume_host(g));
        }
    } else {
        if (rb_resolver_resume_eff(g) && rb_resolver_resume_eff(g)->alternative_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), rb_resolver_resume_eff(g)->alternative_effect, rb_resolver_resume_host(g));
        }
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_position_destination (choice.rs:2988) — faithful: position_change with destination validation and formation plan ── */
void rb_resolver_handle_position_destination(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = (self->actor == 0 || self->actor == 1) ? self->actor
                                                       : choice_pending_seat(g, choice_master_seat(g, g->active));
    int idx = selected ? atoi(selected) : -1;
    /* validate destination area 0..2 */
    if (idx < 0 || idx >= RB_STAGE_SIZE) {
        /* invalid destination: skip */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
        if (tmp_heap) { tmp_heap->gs = g; rb_resolver_clear_choice_state(tmp_heap); }
#else
        RbAbilityResolver tmp; memset(&tmp,0,sizeof(tmp)); tmp.gs=g;
        rb_resolver_clear_choice_state(&tmp);
#endif
        rb_drain_ability_queue(g);
        return;
    }
    /* apply via resume_position_change which handles baton/formation logic */
    if (rb_resolver_resume_eff(g)) {
        /* record formation plan for sequential position changes */
        if (self->n_formation_plan < RB_STAGE_SIZE) self->formation_plan[self->n_formation_plan++] = idx;
        rb_resume_position_change(g, actor, rb_resolver_resume_eff(g), rb_resolver_resume_host(g), idx);
        /* if more position changes remain, keep pending */
        if (g->queue.has_pending) return;
    } else {
        /* The parked effect is gone: rb_resume_with_choice_indices_internal
           NULLs queue.resume_eff (choice.c:3297) BEFORE dispatching the answer,
           so the `if` above is false on EVERY prompt that arrives here, and the
           move was skipped while the prompt was re-raised. Rust has no such
           dead branch — choice.rs:2710-2717 sends this answer to
           handle_position_change_choice, which resolves it through
           execute_position_change_with_destination. Fall back to the same
           move, with the resolver's host standing in for
           `session.activating_card_id` (position.rs:1074-1079). */
        if (self->n_formation_plan < RB_STAGE_SIZE) self->formation_plan[self->n_formation_plan++] = idx;
        choice_apply_position_destination(g, actor, rb_resolver_resume_host(g), idx);
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_double_baton_touch (choice.rs / position.rs:573) ──
   Faithful standalone double-baton answer: the choice option is one of the
   lexicographic pairs of unlocked occupied areas ("left,center",
   "left,right", "center,right"), and the answer path in the C carries the
   option INDEX. Move each selected occupied member to the waitroom, clear its
   area/deployed flag, record two baton touches (Rust intentionally calls
   record_baton_touch twice here) and resume the parked continuation. */
static int choice_double_baton_area(const char *s, size_t n)
{
    if (n == 4 && !strncmp(s, "left", 4)) return 0;
    if (n == 6 && !strncmp(s, "center", 6)) return 1;
    if (n == 5 && !strncmp(s, "right", 5)) return 2;
    return -1;
}

void rb_resolver_handle_double_baton_touch(GameState *g, const char *selected) {
    if (!g) return;
    /* Play-path prompt (engine.c rb_play_member_ex, route SELECT_TARGET):
       the arriving card is in hand and parked in resume_host, and the answer
       is an option index into rb_complete_double_baton's pair list. */
    if (rb_resolver_resume_host(g) >= 0) {
        int pair = selected ? atoi(selected) : -1;
        if (pair < 0) {
            /* skip: no double baton replacement */
        } else {
            rb_complete_double_baton(g, pair);
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
        if (tmp_heap) { tmp_heap->gs = g; rb_resolver_clear_choice_state(tmp_heap); }
#else
        RbAbilityResolver tmp; memset(&tmp, 0, sizeof(tmp)); tmp.gs = g;
        rb_resolver_clear_choice_state(&tmp);
#endif
        if (!rb_has_pending_choice(g)) rb_drain_ability_queue(g);
        return;
    }
    int i1 = -1, i2 = -1;
    int skip = (!selected || !selected[0] || !strcmp(selected, "skip") ||
                (!strchr(selected, ',') && atoi(selected) < 0));
    if (!skip) {
        if (strchr(selected, ',')) {
            const char *comma = strchr(selected, ',');
            i1 = choice_double_baton_area(selected, (size_t)(comma - selected));
            i2 = choice_double_baton_area(comma + 1, strlen(comma + 1));
        } else {
            int opt = atoi(selected);
            int seat = rb_resolve_master_id(g);
            if (seat < 0 || seat > 1) seat = choice_pending_seat(g, g->active);
            if (seat >= 0 && seat <= 1) {
                RbPlayer *P = &g->p[seat];
                int eligible[RB_STAGE_SIZE], n = 0;
                for (int q = 0; q < RB_STAGE_SIZE; q++)
                    if (P->stage[q] != RB_EMPTY_SLOT && !g->stage_arrived[seat][q])
                        eligible[n++] = q;
                int k = 0, found = 0;
                for (int a = 0; a < n && !found; a++)
                    for (int b = a + 1; b < n; b++, k++)
                        if (k == opt) {
                            i1 = eligible[a];
                            i2 = eligible[b];
                            found = 1;
                            break;
                        }
                (void)found;
            }
        }
    }
    if (!skip && i1 >= 0 && i2 >= 0) {
        int seat = rb_resolve_master_id(g);
        if (seat < 0 || seat > 1) seat = choice_pending_seat(g, g->active);
        if (rb_debug_enabled("RB_POS_DEBUG"))
            RB_DEBUG_LOG( "[DBT] selected='%s' skip=%d i1=%d i2=%d seat=%d\n",
                    selected ? selected : "-", skip, i1, i2, seat);
        if (seat >= 0 && seat <= 1) {
            RbPlayer *P = &g->p[seat];
            int arriving = g->activating_card;
            int slots[2] = { i1, i2 };
            for (int k = 0; k < 2; k++) {
                int idx = slots[k];
                int old = P->stage[idx];
                if (old == RB_EMPTY_SLOT) continue;
                if (P->discard.n < RB_MAX_ZONE) P->discard.cards[P->discard.n++] = old;
                P->stage[idx] = RB_EMPTY_SLOT;
                P->stage_wait[idx] = 0;
                g->stage_arrived[seat][idx] = 0;
            }
            rb_record_baton_touch(g, seat, arriving);
            rb_record_baton_touch(g, seat, arriving);
        }
    }
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
    if (tmp_heap) { tmp_heap->gs = g; rb_resolver_clear_choice_state(tmp_heap); }
#else
    RbAbilityResolver tmp; memset(&tmp, 0, sizeof(tmp)); tmp.gs = g;
    rb_resolver_clear_choice_state(&tmp);
#endif
    rb_drain_ability_queue(g);
}

/* ── handle_conditional_optional (choice.rs:3187 / position.rs:657-780) ──
   The gate's ANSWER path. The old body only stamped optional_cost_result and
   drained, so the branch the player chose never ran: the prompt appeared, the
   answer was recorded, and the conditional action was dropped. MEASURED on
   parity_mill_deck's ren ab#1 (PL!SP-bp5-005-R＋): "1 card recovered to hand
   after paying the optional cost (got 0 expected 1)".

   Rust does four things after the answer, in this order (position.rs:697-778):
     1. clear_choice_state (drops the prompt and conditional_choice),
     2. re-stamp choice_card_no = OptionalCost and optional_cost_result,
     3. when answered YES: pay the optional cost (optional forced false),
        then record the ability use for the ability ACTUALLY resolving,
     4. route the branch and set it as the pending action, then resume.
   The branch is available again through rb_entry_effect(): the entry is still
   current and the decode is kept alive in the entry keepalive slots. */
extern const AbilityEffect *rb_route_conditional_branch(const AbilityEffect *effect,
                                                        int chose_yes, int is_negation);
void rb_resolver_handle_conditional_optional(GameState *g, const char *selected) {
    if (!g) return;
    int chose_yes = (selected && (!strcmp(selected, "1") || !strcmp(selected, "yes")
                                 || atoi(selected) != 0)) ? 1 : 0;
    int cur = g->queue.cur;
    /* 1. Rust clear_choice_state: prompt + conditional_choice, then (2) stamps. */
    {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
        if (tmp_heap) { tmp_heap->gs = g; rb_resolver_clear_choice_state(tmp_heap); }
#else
        RbAbilityResolver tmp; memset(&tmp, 0, sizeof(tmp)); tmp.gs = g;
        rb_resolver_clear_choice_state(&tmp);
#endif
    }
    if (cur < 0 || cur >= g->queue.n_entries) {
        rb_drain_ability_queue(g);
        return;
    }
    g->queue.entries[cur].choice_card_no = RB_ROUTE_OPTIONAL_COST;
    g->queue.entries[cur].optional_cost_result = chose_yes ? 1 : 0;
    g->queue.entries[cur].cost_paid = 1;
    int cid = g->queue.entries[cur].card_id;
    int aidx = g->queue.entries[cur].ability_idx;
    int actor = choice_master_seat(g, g->active);
    /* Prefer cond_choice (the sub-effect with optional_action/conditional_action)
       over entry_eff (which may return a parent sequential effect lacking these
       fields) -- position.rs:700-719, `cond_choice.or(entry_eff)`. The Effect
       variant is parked on the entry by the emitter (compound.c COND_OPT_EMIT). */
    const AbilityEffect *effect = NULL;
    if (cur >= 0 && cur < g->queue.n_entries)
        effect = g->queue.entries[cur].conditional_choice_effect;
    if (!effect) effect = rb_entry_effect(g);
    if (effect && rb_effect_action_str(effect) && rb_effect_action_type(effect) == RB_ACTION_CONDITIONAL_ON_OPTIONAL) {
        int is_neg = effect->conditional_negation;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[COND_OPT_ANS] cur=%d chose_yes=%d eff=%p act=%s cond_act=%p opt_act=%p\n",
                    cur, chose_yes, (const void *)effect,
                    (effect && rb_effect_action_str(effect)) ? rb_effect_action_str(effect) : "-",
                    effect ? (const void *)effect->conditional_action : NULL,
                    effect ? (const void *)effect->optional_action : NULL);
        /* 2. Optional cost bookkeeping. Rust pays ONLY a PayEnergy optional
           inline (position.rs:730-741: it clones the payment and clears its
           optional flag); any other optional action is executed by the routed
           branch itself, which the parser builds as the full accepted path.
           Running the optional tree here for EVERY kind made each optional
           move happen twice. */
        if (chose_yes && !is_neg && effect->optional_action &&
            rb_effect_action_str(effect->optional_action) &&
            rb_effect_action_type(effect->optional_action) == RB_ACTION_PAY_ENERGY)
            rb_execute_effect_ex(g, actor, (AbilityEffect *)effect->optional_action, cid);
        if (chose_yes && cid >= 0) {
            rb_record_ability_use(g, cid, aidx);
            if (cur < g->queue.n_entries) g->queue.entries[cur].use_limit_recorded = 1;
        }
        /* position.rs:766-775 -- arm the Q118 all-or-nothing gate: inside an
           accepted (non-negated) optional placement, the trailing
           「そうしたとき」 consequence only fires if EVERY optional move
           actually moved a card. A move that finds nothing clears it
           (move/mod.rs:719-733) and the draw gate (gates.rs:206-222,
           draw.c draw_blocked_by_incomplete_placement) stops the draw. */
        if (chose_yes && !is_neg && cur < g->queue.n_entries)
            g->queue.entries[cur].optional_moves_all_moved = 1;
        /* 3. Route the chosen branch (position.rs:758-778). NO progress test:
           Rust always parks the branch as the entry's pending action and
           resumes; the C runs it inline when no prompt is open and parks it
           otherwise. A "did the optional cost change anything" gate is NOT in
           Rust and suppressed the whole branch for every non-energy optional
           cost (measured: parity_bp7 back to 29 lines). */
        const AbilityEffect *cmd = rb_route_conditional_branch(effect, chose_yes, is_neg);
        if (cmd && chose_yes && rb_has_pending_choice(g)) {
            extern void rb_queue_extend_pending_actions(GameState *g,
                                                       AbilityEffect *const *actions,
                                                       int count);
            AbilityEffect *rest[1];
            rest[0] = (AbilityEffect *)cmd;
            rb_queue_extend_pending_actions(g, rest, 1);
        } else if (cmd) {
            rb_execute_effect_ex(g, actor, (AbilityEffect *)cmd, cid);
        }
        /* The routed branch IS the entry's remaining work: Rust's
           classify_resume arms are terminal (Reprocess/FinishPaid, never a
           second top-level pass -- turn/actions/choice_resume.rs:60-91). The
           tail drain re-enters the entry unless effect_started is stamped, and
           the branch then runs TWICE. */
        if (!rb_has_pending_choice(g) && g->queue.cur >= 0 &&
            g->queue.cur < g->queue.n_entries)
            g->queue.entries[g->queue.cur].effect_started = 1;
    }
    if (!g->queue.has_pending) rb_drain_ability_queue(g);
}

/* ── handle_heart_color_selection (choice.rs:3278) — faithful: select heart color from palette, record in queue.selected_heart_color ── */
void rb_resolver_handle_heart_color_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    extern void rb_rules_set_conditional_choice(GameState *g, const char *value);
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int idx = selected ? atoi(selected) : -1;
    if (idx >=0 && g->queue.pending.n_heart_options > 0) {
        if (idx >=0 && idx < g->queue.pending.n_heart_options) {
            const char *col = g->queue.pending.heart_options[idx];
            g->queue.selected_heart_color = (int)rb_parse_heart_color(col);
            /* target.rs:579-581 -- the answer is also recorded as the entry's
               conditional_choice, which the following gain_resource reads as
               `single_fixed_heart` (resource.rs:797-805) BEFORE the effect's
               own heart_colors list. */
            rb_rules_set_conditional_choice(g, col);
            /* target.rs:566-581 handle_heart_selection: the chosen colour is
               applied as a HEART OVERRIDE on the activating card
               (set_heart_override(card, color, count.max(1), live_end)). The
               colour INDEX used to be pushed into selected_cards -- a list of
               CARD IDS -- and the index leaked into cid resolution (measured
               B2: [SET_HEART_APPLIED] applied cid=1 col=1 instead of Kasumi). */
            {
                /* activating_card is unreliable on a continuation (documented
                   across this port); the parked host is the same card. */
                int ovr_cid = g->activating_card >= 0 ? g->activating_card
                                                      : rb_resolver_resume_host(g);
                if (ovr_cid >= 0)
                    rb_mods_set_heart_override(&g->mods, ovr_cid,
                                               g->queue.selected_heart_color,
                                               g->queue.pending.count > 0
                                                   ? g->queue.pending.count : 1);
            }
        }
        /* if count >1 and more picks needed, re-prompt */
        int total = g->queue.pending.count;
        if (total > 1 && self->n_selected_cards < total) {
            int rem = total - self->n_selected_cards;
            int answerer = choice_pending_seat(g, choice_master_seat(g, g->active));
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_HEART_COLOR; ch.count=rem; ch.allow_skip=g->queue.pending.allow_skip;
            for(int i=0;i<g->queue.pending.n_heart_options && i<8;i++) strncpy(ch.heart_options[i], g->queue.pending.heart_options[i], sizeof(ch.heart_options[i])-1);
            ch.n_heart_options=g->queue.pending.n_heart_options;
            ch.actor=answerer;
            g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    } else if (g->queue.pending.allow_skip) {
        g->queue.selected_heart_color = -1;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_choice_condition (choice.rs:3302) — faithful: choice condition branch with condition re-evaluation ── */
void rb_resolver_handle_choice_condition(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!self || !g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int pick = selected ? atoi(selected) : 0;
    /* A choice_condition COST: pay the selected branch (Rust
       choice/target.rs:498-557 pays options[idx] with pay_cost and keeps any
       sub-choice). The cost was parked by pay_cost_inner because the inline
       activation path has no queue entry. */
    {
        extern int rb_cost_parked_choice_available(GameState *g);
        extern int rb_cost_pay_parked_choice(GameState *g, int idx);
        if (rb_cost_parked_choice_available(g)) {
            int paid = rb_cost_pay_parked_choice(g, pick);
            /* target.rs:534-545 / resolver.rs:1450: when the chosen branch paid
               immediately without creating a sub-choice, the whole ability cost
               is settled (mark cost_paid so the drain executes the effect
               instead of re-paying the choice_condition). */
            if (paid && !rb_has_pending_choice(g) &&
                g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].cost_paid = 1;
            /* target.rs:534-545: a sub-choice the paid branch created is
               PRESERVED, never cleared. */
            if (!rb_has_pending_choice(g)) rb_resolver_clear_choice_state(self);
            return;
        }
    }
    self->conditional_choice = (pick != 0) ? 1 : 0;
    /* Rust re-evaluates the condition that guarded this choice */
    int cur = g->queue.cur;
    if (cur >=0 && cur < g->queue.n_entries) {
        Ability ab;
        if (rb_decode_card_ability((uint32_t)g->queue.entries[cur].card_id, g->queue.entries[cur].ability_idx, &ab)==1) {
            if (ab.effect && ab.effect->condition) {
                int passed = rb_eval_condition_for_host(g, choice_master_seat(g, g->active), rb_resolver_resume_host(g), ab.effect->condition);
                /* if condition now fails, drop pending actions */
                if (!passed) {
                    g->queue.has_pending=0;
                    memset(&g->queue.pending,0,sizeof(g->queue.pending));
                }
            }
            rb_free_ability(&ab);
        }
    }
    /* continue with selected branch */
    if (self->conditional_choice) {
        /* true branch: execute primary effect */
        if (rb_resolver_resume_eff(g) && rb_resolver_resume_eff(g)->primary_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), rb_resolver_resume_eff(g)->primary_effect, rb_resolver_resume_host(g));
            if (g->queue.has_pending) return;
        }
    } else {
        /* false branch: alternative */
        if (rb_resolver_resume_eff(g) && rb_resolver_resume_eff(g)->alternative_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), rb_resolver_resume_eff(g)->alternative_effect, rb_resolver_resume_host(g));
            if (g->queue.has_pending) return;
        }
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_heart_selection (choice.rs:3354) — faithful: multi-color heart selection with count validation ── */
void rb_resolver_handle_heart_selection(RbAbilityResolver *self, GameState *g, int count,
                                         const char *const *colors, int n_colors) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    if (count <=0) count = n_colors;
    int to_apply = count < n_colors ? count : n_colors;
    for (int i=0;i<to_apply;i++) {
        if (colors[i]) {
            int col = (int)rb_parse_heart_color(colors[i]);
            g->queue.selected_heart_color = col;
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = col;
            /* record each color as heart modifier for later gain_resource */
            if (i==0) continue; /* first is primary */
        }
    }
    /* if more colors remain and re-prompt needed (count > applied), set pending */
    if (to_apply < count) {
        int rem = count - to_apply;
        int answerer = choice_pending_seat(g, choice_master_seat(g, g->active));
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
        if (!ch_heap) return;
#define ch (*ch_heap)
#else
        RbChoice ch;
#endif
        memset(&ch,0,sizeof(ch));
        ch.kind=RB_CHOICE_SELECT_HEART_COLOR; ch.count=rem; ch.allow_skip=0;
        for(int i=to_apply;i<n_colors && i<8;i++) strncpy(ch.heart_options[i-to_apply], colors[i], sizeof(ch.heart_options[0])-1);
        ch.n_heart_options = n_colors - to_apply;
        ch.actor = answerer;
        g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

int rb_has_pending_choice(const GameState *g) { return g ? g->queue.has_pending : 0; }
const RbChoice *rb_get_pending_choice(const GameState *g) {
    if (!g || !g->queue.has_pending) return NULL;
    return &g->queue.pending;
}
/* Rust engine/src/core/game_state/abilities.rs:2457-2469 --
       pub fn get_pending_choice_player_id(&self) -> Option<String> {
           if self.pending_loop_protocol.is_some() { ...the other seat... }
           self.ability_queue
               .current_entry()
               .and_then(|e| e.choice_player_id.as_ref().cloned())
       }

   THE CURRENT ENTRY'S OWN STAMP, WITH NO FALLBACK. Three properties, all of
   them load-bearing:

   (1) NO fallback to entry.player_id. The universal default at
       engine/src/ability/queue.rs:354-360 already copied the owner's token
       into choice_player_id at PAUSE time, so reading that one field
       reproduces Rust exactly. A player_id fallback here would invent a seat
       for an entry that was never paused, where Rust reads None.

   (2) current_entry() is None for Idle and for WaitingForAutoAbilityChoice
       (engine/src/ability/queue.rs:234-242). That is the gate
       rb_queue_current_entry_mut (src/ability/ability_queue.c:184-190)
       already spells out, reused here rather than re-derived -- including the
       auto-ability prompt, which parks a choice with NO entry behind it and so
       must fall through to can_player_act's Choice-embedded arm.

   (3) the player1/player2 normalisation of engine/src/core/game_state/mod.rs
       :506-511 -- the same mapping as seat_of_token in src/test_game.c and as
       build_ability_queue_entry (src/core/game_state_abilities.c:1849-1857).

   WHAT THIS REPLACED, AND WHY IT WAS WRONG: the body returned g->queue.actor.
   ability_queue.c:593 and :605 set that to g->active DELIBERATELY -- the
   reasoning at :584-592 is sound and is untouched by this change -- and this
   file has twenty further writers of queue.actor that mean something else
   again (:2565 and :2591 store `actor_pending` and `actor_pending ^ 1`). So
   the old body answered out of a field whose only claim to agree with Rust was
   its name. Its one production consumer, rb_gsc_can_player_act
   (src/core/game_state_core.c:261-283), whose own comment calls pending
   choices "authoritative", therefore named the ACTIVE seat on exactly the
   prompts the redirect at queue.rs:335-352 exists to redirect.

   `has_pending` STAYS a guard, because that is the shape every Rust call site
   has: match_runner.rs:429-455 and mod.rs:498-505 both sit inside a
   has_pending_choice() test, so no Rust program can observe the difference
   between "no choice pending" and "the getter answered anyway".

   RESIDUAL, AND MEASURED TO BE UNREACHABLE: Rust's Some(token) that names no
   seat makes can_player_act return false for BOTH seats, whereas -1 here falls
   through to the Choice-embedded arm. The token domain closes that gap:
   build_ability_queue_entry canonicalises entry.player_id to "p1"/"p2" before
   anything is stamped from it, the redirect at ability_queue.c:572-573 writes
   the literals "p1"/"p2", and the dummy entry of queue.rs:367-409 takes NULL.
   So choice_player_id is only ever "p1", "p2" or "".

   Rust's OTHER arm -- pending_loop_protocol -- has no counterpart here:
   VERIFIED-NOOP, 0 struct fields and 0 readers (AUDIT_core_state.md:739
   records the protocol pair ABSENT). */
int rb_get_pending_choice_player_id(const GameState *g) {
    if (!g || !g->queue.has_pending) return -1;
    if (g->queue.state == RB_QUEUE_IDLE) return -1;                       // queue.rs:240
    if (g->queue.state == RB_QUEUE_AWAITING_CHOICE && g->queue.auto_ability)
        return -1;                                                        // queue.rs:240
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const RbQueueEntry *e = &g->queue.entries[g->queue.cur];
        const char *pid = e->choice_player_id;
        if (rb_debug_enabled("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[PEND_SEAT] state=%d cur=%d n=%d pid='%s' picker='%s'\n",
                    (int)g->queue.state, g->queue.cur, g->queue.n_entries, pid,
                    g->queue.pending.picker);
        if (pid[0]) {
            if (!strcmp(pid, "p1") || !strcmp(pid, "player1")) return 0;  // mod.rs:506-511
            if (!strcmp(pid, "p2") || !strcmp(pid, "player2")) return 1;
            return -1;
        }
    }
    /* No current entry (or no stamp on it). mod.rs:378-383 reads Choice.picker
       FIRST: the C carries the resolved picker SEAT on pending.picker when the
       prompt was raised with no live entry to stamp (the inline activation and
       live-phase replacement paths). */
    {
        const char *pk = g->queue.pending.picker;
        if (pk[0] == 'p' && (pk[1] == '1' || pk[1] == '2')) return pk[1] - '1';
    }
    return -1;                                                            // Rust: None
}
void rb_clear_pending_choice(GameState *g) {
    if (!g) return;
    if (rb_debug_enabled("RB_MOVE_DEBUG") && g->queue.has_pending)
        RB_DEBUG_LOG( "[CLEAR_PENDING] kind=%d target=%s zone=%s\n",
                g->queue.pending.kind, g->queue.pending.target, g->queue.pending.zone);
    if (g->queue.has_pending &&
        choice_target_kind(g->queue.pending.target) == RB_CTK_CONDITIONAL_OPTIONAL)
    memset(&g->queue.pending, 0, sizeof(g->queue.pending));
    g->queue.pending.resume_route = RB_RESUME_DIRECT;
    g->queue.has_pending = 0;
    rb_resolver_set_deferred_eff(g, NULL);
    rb_resolver_set_is_select(g, 0);
    /* The stamp, not the split, is what has to become truthful here.
       `state == RB_QUEUE_AWAITING_CHOICE` with `has_pending == 0` says "a choice
       is awaited" and "no choice exists" at the same time. Rust cannot express
       that: its `is_idle()` and its `is_waiting_for_choice()` match on the SAME
       `QueueState` datum (queue.rs:200-205), so a guard written against
       `rb_queue_is_idle` is sound there and unsound here — `!rb_queue_is_idle(g)`
       is true for a queue that is waiting for nothing, which is what a
       `!rb_queue_is_idle(g)` guard measured +9 on parity_cce_gaps against.

       Rust does hold that combination, but only inside the answer window:
       `take_waiting_choice` (queue.rs:208-214) leaves
       WaitingForChoice{choice: None} and `resume_queue_with_choice` closes the
       window with        `resume_with_choice()` (turn/actions/mod.rs:795-798 -> :1571,
       queue.rs:421-434), which is `RB_QUEUE_RESOLVING` in the C's spelling and
       which `rb_resume_with_choice_indices_internal` already performs
       (choice.c:4797). The clears that do NOT come from that path are the ones
       that used to strand the stamp, so the successor state is spelled out here.

       RB_QUEUE_RESOLVING is measured +8 (parity_cce_gaps: a22a_queue_path_skips_cost
       and g1_one_wait_member lose their optional-cost prompt) because the C
       overloads it as the drain's re-entrancy marker (ability_queue.c:1266) where
       Rust's ExecutingEffect is inert. RB_QUEUE_IDLE is neutral on all eleven
       parity suites but nulls every entry accessor
       (rb_queue_current_entry_mut, ability_queue.c:184-190), so it is only safe
       where NO entry is current — and there `cur` is already out of range, so
       those accessors returned NULL anyway and the demotion is lossless. */
    if (g->queue.state == RB_QUEUE_AWAITING_CHOICE &&
        (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries))
        g->queue.state = RB_QUEUE_IDLE;
    /* Drop the closed prompt's seat stamp. Rust gives every step its own
       ENTRY, so pause_for_choice's `choice_player_id.is_some()` early-out
       (queue.rs:329) never sees a stale stamp. The C hosts a whole ability on
       one entry, so without this reset a later prompt on the same entry (Q118:
       the activator picks 2, then the OPPONENT picks 1) inherits the first
       prompt's seat and any_choice_seat can never read p2. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        g->queue.entries[g->queue.cur].choice_player_id[0] = '\0';
}
void rb_resolver_continue_siblings(GameState *g, int actor, int host,
                                   const AbilityEffect *cont, int cont_from);

/* Continuation for a SKIPPED choice: run the effect the engine parked while the
   choice was outstanding. See the comment at the SelectCard skip arms in
   rb_resume_with_choice_indices_internal for why this is the C equivalent of
   Rust's resume_execution continuing the resolver's execution context.

   A declined COST is not paid — that is the whole point of the skip — so only
   the effect half of a parked continuation runs; a parked cost just records
   the refusal. `cont`/`cont_from` mirror Rust's parent-effect child
   continuation (rb_resolver_continue_siblings): an ability whose cost and
   effect are one wrapped tree still has to reach its effect. */
void choice_run_skipped_continuation(GameState *g, AbilityEffect *def, int is_cost,
                                            int actor, int host,
                                            const AbilityEffect *cont, int cont_from,
                                            int run_def)
{
    if (!g) return;
    /* `run_def` is the effect-re-apply decision, NOT the continuation's:
       `def` is the ability's parked effect and is only carried forward after a
       COST prompt (see the SelectCard skip arm). The sibling walk below is
       Rust's resume of the parent effect's children and always runs. */
    if (run_def && def && !is_cost && !rb_has_pending_choice(g))
        rb_execute_effect_ex(g, actor, def, host);
    if (!rb_has_pending_choice(g))
        rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
}

void rb_resolver_continue_siblings_cf(GameState *g, int actor, int host,
                                      const AbilityEffect *cont, int cont_from,
                                      int initial_condition_failed);
/* Ownership ledger (core/alloc.c): lets the fallback walk name a node that was
   already released instead of dereferencing recycled bytes. */
extern const void *rb_ledger_freed_site(const AbilityEffect *e, int *out_n_child);
extern const void *rb_ledger_freed_owner(const AbilityEffect *e);
void rb_resolver_continue_siblings(GameState *g, int actor, int host,
                                   const AbilityEffect *cont, int cont_from) {
    rb_resolver_continue_siblings_cf(g, actor, host, cont, cont_from, -1);
}

/* Continue remaining sibling effects after a choice resolves.
   SINGLE RUNNER (2026-12-26): all sequential and wrapper tails are parked as
   owned deep clones in entry.pending_actions; there is NO raw AST `cont`
   fallback walk, NO outer-continuation pointer stack, and NO parallel owned[]
   loop. Delegate to the one drain (rb_queue_resume_pending_actions_for_owner,
   which wraps queue_resume_pending_actions_at -> rb_execute_effect_ex), then
   feed a pending repeat prompt if the batch finished cleanly. `cont`,
   `cont_from` and `initial_condition_failed` are retained only in the signature
   so existing callers compile unchanged. */
void rb_resolver_continue_siblings_cf(GameState *g, int actor, int host,
                                      const AbilityEffect *cont, int cont_from,
                                      int initial_condition_failed) {
    (void)cont; (void)cont_from; (void)initial_condition_failed;
    if (!g || rb_has_pending_choice(g)) return;
    int n_run = 0;
    if (rb_queue_has_pending_actions(g))
        n_run = rb_queue_resume_pending_actions_for_owner(g, actor, host);
    if (n_run > 0 && !rb_has_pending_choice(g))
        rb_queue_feed_repeat(g, actor);
}

/* Did the answer being applied decline the ability's COST?
   Rust decides this in `optional_cost_skip_gate` (gates.rs:195-213), a
   POST_COST_GATE (gates.rs:258) that runs right after the cost is paid and
   STOPS the resolution with `effect_started = true` when
   `entry.optional_cost_result == Some(false)`, so run_ability_effect
   (engine.rs:267-286) is never reached. handle_general_skip itself
   (result_handlers.rs:79-87) only clears state and resumes — the stop lives in
   the gate, which is why a skip handler must not carry the effect forward.

   The C has no gate table, so the decision belongs at the skip site. The skip
   must first be established as a COST skip: a skip on an ordinary
   any_number/looked_at prompt leaves the ability alone and must keep its
   deferred continuation. rb_queue_cost_action_for_choice answers exactly the
   question entry_cost() answers — "is the choice being answered the prompt
   this ability's cost opened?" — for both the queued and the inline 登場 path,
   so the check is false for every non-cost skip and the continuation is left
   untouched. On the queued path the same verdict is readable straight off the
   entry, which is where Rust reads it. */
/* Is `ch` the fixed-count re-prompt for a cost that is already partly paid
   (choice.c choice_build_reprompt, choice.rs:765-777 Rule 9.4.2.3)? Answering
   it with a skip is NOT a bail-out: handle_general_skip (result_handlers.rs:79-87)
   only clears state and resumes and never touches optional_cost_result, which
   the partial payment already recorded as Some(true) (choice.rs:696-700). The
   gate therefore does not stop and the effect still runs. */
int choice_is_committed_cost_reprompt(const RbChoice *ch)
{
    return ch && ch->allow_skip == 0 && ch->count > 0 &&
           ch->route == RB_ROUTE_OPTIONAL_COST;
}

/* ── 「〜たらポジションチェンジ」 answer plumbing (moved out of choice.c,
   P2 step 11) ───────────────────────────────────────────────────────────────
   Rust carries the whole thing on the AbilityResolver:
     * result_handlers.rs:89-113 `handle_area_select` stores the picked area in
       `self.selection.area`;
     * position.rs:447-454 `execute_position_change` CONSUMES it
       (`self.selection.area = None`) and routes straight to
       `execute_position_change_with_destination`, so no second prompt is ever
       raised;
     * choice.rs:2710-2717 routes a `position|destination` answer to
       `handle_position_change_choice` when the entry's `choice_card_no` is
       `Raw("position_change…")`, which then calls
       `execute_position_change_with_destination` (position.rs:899-1094). */

/* R3d: `self.selection.area` lives in RbResolverState.selection (choice.rs:3214 /
   position.rs:448-450), no file-static globals. */
static void choice_set_selection_area(GameState *g, const char *area)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !area) return;
    strncpy(r->selection.area_name, area, sizeof(r->selection.area_name) - 1);
    r->selection.area_name[sizeof(r->selection.area_name) - 1] = '\0';
    r->selection.has_area = 1;
}
/* position.rs:450 — consuming the area clears it, so a later position change
   does not reuse a stale answer. Returns 1 when an area was pending.
   Public: h_execute_position_change (misc.c) is the frame that mirrors
   position.rs:446-452, taking the area inside the step itself. */
int rb_selection_area_take(GameState *g, char *out, size_t outsz)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (!r || !r->selection.has_area) return 0;
    if (out && outsz) {
        strncpy(out, r->selection.area_name, outsz - 1);
        out[outsz - 1] = '\0';
    }
    r->selection.area_name[0] = '\0';
    r->selection.has_area = 0;
    r->selection.area_step = NULL;
    return 1;
}

/* The step the stored area belongs to (choice_store_area_select). Only that
   exact continuation node may consume it: the answer site already applied the
   swap, so a DIFFERENT later position_change must run its own move normally. */
const AbilityEffect *rb_selection_area_step(GameState *g)
{
    RbResolverState *r = rb_cur_resolver(g);
    return r ? r->selection.area_step : NULL;
}

/* The answer to a position prompt is an area INDEX in the C (see
   test_parity_area_move.c's drain_areas: "The area index is what
   rb_resume_position_change consumes"), while Rust's is the area NAME from the
   option list (choice.rs:3000-3008 normalises "0"/"left"/"left_side" to one
   name). Both spellings are accepted. */
int choice_area_index_from_answer(const char *sel)
{
    if (!sel || !*sel) return -1;
    if (sel[1] == '\0' && sel[0] >= '0' && sel[0] <= '2') return sel[0] - '0';
    return rb_stage_position_index(sel);
}

/* The list `execute_area_select` offered (selection.rs:182-193): every area
   except the activating member's own. RbChoice carries no option list, so the
   answer index is resolved against this recomputation — the same loop, over the
   same stage, so the resulting order is identical. */
static int choice_offered_areas(const GameState *g, int pl, int activating_id,
                                char valid[3][8])
{
    static const char *const names[3] = { "left", "center", "right" };
    int nv = 0;
    if (!g || pl < 0 || pl > 1) return 0;
    for (int i = 0; i < 3; i++) {
        if (activating_id >= 0 && g->p[pl].stage[i] == activating_id) continue;
        strncpy(valid[nv], names[i], sizeof(valid[0]) - 1);
        valid[nv][sizeof(valid[0]) - 1] = '\0';
        nv++;
    }
    return nv;
}

/* position.rs:1046-1089 — the `this_member` arm of
   execute_position_change_with_destination: locate the moving member on the
   target player's stage, and swap only when it is not already in the chosen
   area. `rb_resume_position_change` (state.c:1489) is the C's
   `record_stage_position_swap` + `trigger_auto_abilities_for_movement_current`
   pair and takes the member id as `host_cid`, exactly as position.rs:1074-1079
   names the activating card explicitly. The C has no `session.activating_card_id`
   that survives the prompt, so the resolver's host — the same value
   `rb_effect_area_select` used to build its list (draw.c:963) and the same
   value the sibling `opponent:front` arm uses to find the host's area
   (choice.c:2641) — stands in for it. */
void choice_apply_position_destination(GameState *g, int actor, int host_cid, int dst_idx)
{
    if (!g || dst_idx < 0 || dst_idx >= RB_STAGE_SIZE) return;
    if (host_cid < 0) return;
    rb_resume_position_change(g, actor, NULL, host_cid, dst_idx);
}

/* result_handlers.rs:89-113 `handle_area_select`: the answer is stored on the
   resolver AND on the file-static that outlives the frame. The consuming half
   of position.rs:447-454 lives in the step itself now -- h_execute_position_
   change (misc.c) takes this area as its destination, exactly where Rust's
   execute_this_member does. */
void choice_store_area_select(RbAbilityResolver *self, GameState *g,
                                     const char *sel)
{
    if (!g) return;
    int pl = choice_pending_seat(g, 0);
    int activating = rb_resolver_resume_host(g);
    char valid[3][8];
    int nv = choice_offered_areas(g, pl, activating, valid);
    int idx = -1;
    if (sel && *sel) {
        if (sel[1] == '\0' && sel[0] >= '0' && sel[0] <= '9')
            idx = atoi(sel);
        else
            for (int i = 0; i < nv; i++) if (!strcmp(sel, valid[i])) { idx = i; break; }
    }
    /* result_handlers.rs:104-109 — an unparseable or out-of-range answer takes
       the first offered area, and an empty list falls back to "left". */
    if (nv > 0) idx = (idx >= 0 && idx < nv) ? idx : 0;
    const char *area = (nv > 0) ? valid[idx] : "left";
    if (self) {
        self->selected_area = (!strcmp(area, "center") ? 1 : (!strcmp(area, "right") ? 2 : 0));
    }
    choice_set_selection_area(g, area);
    /* result_handlers.rs:124-126 stores the area and resumes. Rust's
       consuming half is position.rs:446-452 INSIDE the next destination-less
       position_change, but the C's continuation often starts PAST the step that
       raised this prompt, so the answer site is the only frame that can still
       apply it (measured: parity_required_hearts i_position_change_swap lost
       the swap when this apply was removed). Apply here, and if a later step
       really does own the area, re-arm it for THAT step alone
       (s_selection_area_step) so the move cannot run twice
       (measured B_real_swap: 2<->1 then 1<->2 undid the swap). */
    choice_apply_position_destination(g, pl, activating,
                                      choice_area_index_from_answer(area));
    /* Find the next destination-less position_change in the parked owned tail
       (Rust position.rs:446-452 consumes selection.area in the next
       destination-less position_change). The tail lives in pending_actions as
       owned deep clones now, so s_selection_area_step is an ARMING flag only
       (h_execute_position_change consumes the armed area on the next generic
       this_member position_change rather than comparing AST pointers). */
    const AbilityEffect *owner = NULL;
    {
        int ce = g->queue.cur;
        if (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
            ce = g->queue.choice_entry;
        if (ce >= 0 && ce < g->queue.n_entries) {
            RbQueueEntry *en = &g->queue.entries[ce];
            for (int k = 0; k < en->pending_actions_n; k++) {
                AbilityEffect *pa = en->pending_actions[k];
                if (pa && rb_effect_action_str(pa) && rb_effect_action_type(pa) == RB_ACTION_POSITION_CHANGE &&
                    !(rb_effect_dest_str(pa) && rb_effect_dest_str(pa)[0])) {
                    owner = pa;
                    break;
                }
            }
        }
    }
    if (owner) {
        choice_set_selection_area(g, area);
        { RbResolverState *r = rb_cur_resolver(g); if (r) r->selection.area_step = owner; }
    } else {
        rb_selection_area_take(g, NULL, 0);
    }
}

