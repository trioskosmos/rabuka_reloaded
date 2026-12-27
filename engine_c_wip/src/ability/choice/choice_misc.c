#include "rabuka_internal.h"
/* choice/choice_misc.c — standalone answer handlers split out of choice.c:
   energy zone selection (move/mod.rs::handle_energy_zone_selection), number
   selection, and auto-ability ordering selection. These handlers touch only
   public queue/choice APIs, so they no longer live in the main choice monolith. */

#include "choice_internal.h"

/* Defined in core/game_state_abilities.c; explicit-seat twin of Rust
   process_pending_auto_abilities (see choice.c top). */
extern int rb_process_pending_auto_abilities_for_player(GameState *g, int active_seat);

/* ── handle_energy_zone_selection (engine/src/ability/effects/move/mod.rs:3349) ── */
void rb_resolver_handle_energy_zone_selection(GameState *g, int actor, const int *indices, int n_indices, const char *destination) {
    if (!g || !indices || n_indices <= 0) return;
    RbPlayer *P = &g->p[actor];
    int removed[RB_MAX_ZONE];
    int n_removed = 0;
    for (int i = n_indices - 1; i >= 0 && n_removed < RB_MAX_ZONE; i--) {
        int idx = indices[i];
        if (idx >= 0 && idx < P->energy.n) {
            removed[n_removed++] = P->energy.cards[idx];
        }
    }
    if (destination && !strcmp(destination, "under_member")) {
        if (n_removed == 0) {
            rb_queue_take_pending_actions(g);
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                g->queue.entries[g->queue.cur].optional_cost_result = 0;
        } else {
            int activating_pos = -1;
            if (rb_resolver_resume_host(g) >= 0) {
                for (int i = 0; i < RB_STAGE_SIZE; i++) {
                    if (P->stage[i] == rb_resolver_resume_host(g)) { activating_pos = i; break; }
                }
            }
            int target_index = -1;
            if (activating_pos >= 0 && P->stage[activating_pos] >= 0) {
                target_index = activating_pos;
            } else if (P->stage[1] >= 0) {
                target_index = 1;
            } else if (P->stage[0] >= 0) {
                target_index = 0;
            } else if (P->stage[2] >= 0) {
                target_index = 2;
            }
            if (target_index >= 0 && P->stage[target_index] >= 0) {
                for (int i = 0; i < n_removed; i++) {
                    rb_stage_place_under_card(P, target_index, removed[i]);
                    rb_mods_clear_card(&g->mods, removed[i]);
                    /* move/mod.rs:3475 — the only push_movement_event in
                       handle_energy_zone_selection, and it names both zones:
                       "energy_zone" -> "under_member". Spelled out here because
                       RB_ZONEID_STAGE == 0, so a bare 0,0 would be read as a
                       stage->stage area move by the choke point's hook
                       (modifiers.c:417-420) and spuriously set
                       position_change_occurred_this_turn and arm the
                       opponent-cause watchers. */
                    rb_record_card_movement(g, removed[i], RB_ZONEID_ENERGY_ZONE,
                                            RB_ZONEID_UNDER_MEMBER, 0, 0);
                }
            } else {
                for (int i = 0; i < n_removed; i++) {
                    if (P->energy_deck.n < RB_MAX_DECK)
                        P->energy_deck.cards[P->energy_deck.n++] = removed[i];
                }
            }
        }
    } else if (destination) {
        /* Arbitrary destination (hand / deck / discard / ...). The source is the
           energy zone, so the from-zone is never RB_ZONEID_STAGE and this pair
           can never be mistaken for the stage->stage area move the choke point
           keys on. rb_zone_id_from_str mirrors Rust's ZoneId::from_str: an
           unrecognised wire name yields RB_ZONEID_UNKNOWN, which is Rust's own
           alias-drift value (modifiers.rs:1492-1502) and is likewise not a
           stage zone. */
        int dest_zone = rb_zone_id_from_str(destination);
        for (int i = 0; i < n_removed; i++) {
            rb_place_card_in_zone(g, actor, removed[i], destination, -1);
            rb_mods_clear_card(&g->mods, removed[i]);
            rb_record_card_movement(g, removed[i], RB_ZONEID_ENERGY_ZONE, dest_zone, 0, 0);
        }
    } else {
        for (int i = 0; i < n_removed; i++) {
            rb_mods_clear_card(&g->mods, removed[i]);
            rb_set_orientation(g, removed[i], "wait");
        }
    }
}

/* rb_resolver_handle_select_position used to live here as a SECOND copy of
   handle_select_position (mod.rs:2372-2426). Rust has exactly one
   handle_select_position, selected by the (Choice, ChoiceResult) pair at
   result_handlers.rs:233-238, so the twin now lives once — move.c's
   rb_move_handle_select_position — and both C routes that can carry a
   SelectPosition call it through choice_apply_move_cards_position. The copy that
   stood here also read its seat/zone from `g->queue.resume_eff`, which the
   position producer never sets, and had `if (should_lock) { (void)g; }` where
   track_deployment belongs. */

void rb_resolver_handle_number_selection(GameState *g, int selected)
{
    if (!g) return;
    g->queue.choice_result = selected;
    /* The prompt's options are 1..=max_cost then 67 (draw.rs
       execute_select_number: index i < max_cost names i+1), and Rust stores the
       chosen STRING as the entry's conditional_choice (compound.rs:989-1016
       handle_choice_string_store). The conditions that follow read it back
       through comparison_entry_choice (comparison.rs:527-535), e.g. 小鈴's
       「コストが選んだ数以上/以下」. */
    {
        extern void rb_rules_set_conditional_choice(GameState *g, const char *value);
        int max_cost = g->queue.pending.count;
        if (selected >= 0) {
            int chosen_number = (selected >= max_cost) ? 67 : selected + 1;
            char num[8];
            snprintf(num, sizeof num, "%d", chosen_number);
            rb_rules_set_conditional_choice(g, num);
        }
    }
    rb_clear_pending_choice(g);
    rb_resolver_set_resume_mode(g, RB_RESUME_DIRECT);
    g->queue.state = RB_QUEUE_RESOLVING;
    rb_queue_resume_pending_actions(g);
    if (!rb_has_pending_choice(g))
        rb_queue_reap_paused_keep(g);
    if (!rb_has_pending_choice(g)) {
        g->queue.state = RB_QUEUE_IDLE;
        rb_drain_ability_queue(g);
    }
}

void rb_resolver_handle_auto_ability_selection(GameState *g, int selected)
{
    if (!g) return;
    g->queue.choice_result = selected;
    /* The option list is NOT aligned with queue indices: rb_emit_auto_
       ability_choice records each option's real queue index in
       auto_option_queue_index, and cur is forced to 0 for the park. The old
       cur+selected arithmetic therefore re-resolved entry 0 forever while the
       listed entries never retired (measured: condition_evaluation spinning
       for hours; LINK's +6 applied 200 times).
       CAP: the chosen option must be an entry that still has work. A skip
       answer (selected < 0) or an option whose entry already completed falls
       through to the first non-completed option, so every round retires at
       least one entry and the prompt cannot repeat forever. */
    int n_opt = g->queue.pending.n_auto_options;
    int target = -1;
    if (selected >= 0 && selected < n_opt)
        target = g->queue.pending.auto_option_queue_index[selected];
    if (target < 0 || target >= g->queue.n_entries || g->queue.entries[target].completed) {
        target = -1;
        for (int oi = 0; oi < n_opt; oi++) {
            int qi = g->queue.pending.auto_option_queue_index[oi];
            if (qi >= 0 && qi < g->queue.n_entries && !g->queue.entries[qi].completed) {
                target = qi;
                break;
            }
        }
    }
    if (target < 0) {
        /* every offered entry is already done: close the ordering prompt */
        rb_clear_pending_choice(g);
        g->queue.auto_ability = 0;
        g->queue.state = RB_QUEUE_IDLE;
        rb_queue_clear_completed(g);
        return;
    }
    char player_id[32];
    snprintf(player_id, sizeof player_id, "%s", g->queue.pending.target_player_id);
    /* turn/actions/mod.rs:1628-1641 `promote_entry_by_abs(queue_index)`: Rust
       removes the chosen entry and re-inserts it at position 0, shifting the
       preceding entries down (queue.rs:933-943). The C used a plain swap of
       entries[cur] and entries[target], which reversed the order of the
       remaining entries when target > cur and therefore changed which options
       the next Rule 9.5.3.2 scan offered (and which one it promoted). Use the
       one queue primitive Rust uses. */
    rb_queue_promote_entry_by_abs(g, target);
    g->queue.auto_ability = 0;
    rb_clear_pending_choice(g);
    /* turn/actions/mod.rs:1630-1663 (resume_auto_ability_choice): set the
       depth-first cutoff BEFORE resolving the promoted entry so watchers it
       enqueues are drained depth-first ahead of the stale same-player entries.
       Without it, resolving Hime's 登場 in q338 immediately re-raised
       SelectAutoAbility over all 4 stale Kosuzu watchers, whereas Rust first
       resolved the NEWLY enqueued Kosuzu watcher (which took Kosuzu off stage)
       and only then re-prompted over the remaining 3. */
    int cutoff = g->queue.n_entries;
    /* Rust turn/actions/mod.rs:1634: the cutoff persists on GameState across
       the promoted ability's sub-choice round trips until the first
       process_player_abilities_depth consumes it as `pre_len`. Without the
       persistent field, the post-completion watcher enqueued by the final
       sub-choice answer joined the stale entries in a second ordering prompt. */
    if (cutoff > 0 && cutoff <= 0xFFFF) g->depth_first_cutoff = (uint16_t)cutoff;
    /* actions/mod.rs:1235-1245 -- after promoting the chosen entry Rust runs
       `start_next()` then `process_current_ability()`, i.e. it RESOLVES the
       promoted entry before returning to the scan. The C only swapped the
       entries and re-entered the scan, which rediscovered the same 2-of-N tie
       and re-prompted forever -- the documented reason the Rule 9.5.3 producer
       in game_state_abilities.c is still disabled. Resolve first, then
       re-enter. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        int idx = g->queue.cur;
        g->queue.state = RB_QUEUE_RESOLVING;
        /* turn/actions/mod.rs:1637-1652 (resume_auto_ability_choice): Rust
           TAKES the global recently-moved batch before resolving the promoted
           entry and only puts it back when the resolution itself moved
           nothing (`recently_moved_typed.is_none()`). The entry carries its
           own trigger_moved_cards snapshot, so hiding the batch is free for
           it — but leaving a stale batch in place let downstream readers
           consume it: the restriction handler's delayed cannot_activate
           "those cards" fallback keyed DA on the DeckRefreshed deck batch
           seeded at the previous performance scan instead of falling back to
           the activating card (measured: live_success_energy_advantage
           PL!SP-bp7-007-P, DA 8109 vs expected DA 27225). */
        int saved_moved[RB_MAX_RECENTLY_MOVED];
        int saved_n_moved = g->n_recently_moved;
        if (saved_n_moved > RB_MAX_RECENTLY_MOVED) saved_n_moved = RB_MAX_RECENTLY_MOVED;
        for (int sv = 0; sv < saved_n_moved; sv++) saved_moved[sv] = g->recently_moved[sv];
        char saved_from[RB_TE_ZONE_SZ];
        snprintf(saved_from, sizeof saved_from, "%s", g->recently_moved_from_zone);
        g->n_recently_moved = 0;
        g->recently_moved_from_zone[0] = 0;
        rb_process_current_ability(g);
        if (g->n_recently_moved == 0) {
            g->n_recently_moved = saved_n_moved;
            for (int sv = 0; sv < saved_n_moved; sv++) g->recently_moved[sv] = saved_moved[sv];
            snprintf(g->recently_moved_from_zone, sizeof g->recently_moved_from_zone,
                     "%s", saved_from);
        }
        /* complete_current(): the scan loop in rb_process_player_abilities
           marks each resolved entry completed itself (game_state_abilities.c
           :3913). Without the same mark here the next scan re-finds the
           promoted entry, re-emits the ordering prompt and the drain loops
           forever -- the measured ~9.7 h hang that kept Rule 9.5.3.2 off. */
        if (!g->queue.has_pending && idx >= 0 && idx < g->queue.n_entries)
            g->queue.entries[idx].completed = 1;
    }
    if (g->queue.has_pending) return;   /* the promoted entry opened a prompt */
    /* turn/actions/mod.rs:1673-1701 (drain_stale_auto_entries): entries >= cutoff
       queued by the just-resolved ability run now, stopping at the first prompt
       or after 50 iterations. */
    g->queue.state = RB_QUEUE_IDLE;
    for (int it = 0; it < 50 && !rb_has_pending_choice(g) &&
                    g->queue.state == RB_QUEUE_IDLE; it++) {
        int new_idx = -1;
        for (int i = cutoff; i < g->queue.n_entries; i++) {
            if (!rb_queue_is_entry_available(g, i)) continue;
            const char *ow = rb_queue_entry_player_id(g, i);
            if (player_id[0] && ow &&
                ((player_id[1] == '2' ? 1 : 0) != (ow[1] == '2' ? 1 : 0)))
                continue;
            new_idx = i;
            break;
        }
        if (new_idx < 0) break;
        g->queue.cur = (uint8_t)new_idx;
        g->queue.state = RB_QUEUE_IDLE;
        rb_process_current_ability(g);
        if (!g->queue.has_pending && new_idx < g->queue.n_entries)
            g->queue.entries[new_idx].completed = 1;
        if (g->queue.has_pending) return;
        g->queue.state = RB_QUEUE_IDLE;
    }
    rb_process_pending_auto_abilities_for_player(g, (player_id[1] == '2') ? 1 : 0);
    if (!rb_has_pending_choice(g)) rb_drain_ability_queue(g);
}
