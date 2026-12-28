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
    rb_resolver_set_choice_result(g, selected);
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
    rb_resolver_set_choice_result(g, selected);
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

/* ── shared choice helpers moved out of choice.c (P2 step 11) ── */

/* Seat of the ability master for the current resolution, matching Rust's
   `ability_master_id()` + resolve_master_id(): the current queue entry's
   player_id (abilities.rs:2900-2916, queue.rs entry_player_id) first, then
   the activating card's owner. `fallback` is used only when neither exists
   (inline effect with no queue entry/activating card). */
int choice_master_seat(const GameState *g, int fallback) {
    if (!g) return fallback;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[cur].player_id;
        if (pid && (pid[0] == 'p' || pid[0] == 'P')) {
            if (pid[1] == '1' || pid[1] == '2') return pid[1] - '1';
            if (!strncmp(pid, "player", 6) && (pid[6] == '1' || pid[6] == '2'))
                return pid[6] - '1';
        }
    }
    int master = rb_resolve_master_id(g);
    if (master >= 0 && master <= 1) return master;
    return fallback;
}
/* Seat of the ANSWERER for the prompt in flight: the choice's own actor
   (Rust's ChoiceContext.actor), with the ability master then the active
   seat only as fallbacks for a prompt that carries no valid actor. */
int choice_pending_seat(const GameState *g, int fallback) {
    if (!g) return fallback;
    if (g->queue.has_pending &&
        (g->queue.pending.actor == 0 || g->queue.pending.actor == 1))
        return g->queue.pending.actor;
    int master = rb_resolve_master_id(g);
    if (master >= 0 && master <= 1) return master;
    if (g->active == 0 || g->active == 1) return g->active;
    return fallback;
}

RbChoiceTargetKind choice_target_kind(const char *t)
{
    if (!t || !*t) return RB_CTK_NONE;
    if (!strcmp(t, "self")) return RB_CTK_SELF;
    if (!strcmp(t, "opponent")) return RB_CTK_OPPONENT;
    if (!strcmp(t, "both")) return RB_CTK_BOTH;
    if (!strcmp(t, "either")) return RB_CTK_EITHER;
    if (!strcmp(t, "choice")) return RB_CTK_CHOICE;
    if (!strcmp(t, "choice_string")) return RB_CTK_CHOICE_STRING;
    if (!strcmp(t, "position|destination")) return RB_CTK_POSITION_DESTINATION;
    if (!strcmp(t, "position_destination")) return RB_CTK_POSITION_DESTINATION_ALIAS;
    if (!strcmp(t, "position")) return RB_CTK_POSITION;
    if (!strcmp(t, "conditional_optional")) return RB_CTK_CONDITIONAL_OPTIONAL;
    if (!strcmp(t, "order")) return RB_CTK_ORDER;
    if (!strcmp(t, "self_or_opponent")) return RB_CTK_SELF_OR_OPPONENT;
    if (!strcmp(t, "selfOrOpponent")) return RB_CTK_SELF_OR_OPPONENT_CAMEL;
    if (!strcmp(t, "change_state")) return RB_CTK_CHANGE_STATE;
    if (!strcmp(t, "change_state_optional")) return RB_CTK_CHANGE_STATE_OPTIONAL;
    if (!strcmp(t, "energy_state_change")) return RB_CTK_ENERGY_STATE_CHANGE;
    if (!strcmp(t, "under_member")) return RB_CTK_UNDER_MEMBER;
    if (!strcmp(t, "select_live_success")) return RB_CTK_SELECT_LIVE_SUCCESS;
    if (!strcmp(t, "or_card_types")) return RB_CTK_OR_CARD_TYPES;
    if (!strcmp(t, "play_time_cost_reduction")) return RB_CTK_PLAY_TIME_COST_REDUCTION;
    if (!strcmp(t, "success_replacement")) return RB_CTK_SUCCESS_REPLACEMENT;
    return RB_CTK_OTHER;
}

/* ── CSV group matching on the choice path ──
 *
 * Rust models `group_names` as a Vec<String> (core/card.rs:2007 group_names_any)
 * and reads one entry at a time; the C bytecode decoder flattens the whole list
 * into ONE comma-joined extra value. cost.c:163 already carries the working
 * split_csv twin for exactly this shape, and util.c:403
 * rb_card_matches_any_group is the working matcher — neither was applied here,
 * so `filter_group` was compared as ONE EXACT token by
 * rb_card_matches_group_str (util.c:339), no card matched a multi-group value,
 * the candidate set came back EMPTY, the prompt was never raised and the
 * effect silently no-opped. Split the list and accept ANY entry, which is what
 * 「『A』と『B』の…」 means and a strict superset of single-group matching. */
int choice_card_matches_group_csv(int card_id, const char *group_csv)
{
    if (!group_csv || !*group_csv) return 1;
    const char *names[16];
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_2D(char, groups, 16, 64);
    if (!groups) return 0;
#else
    char groups[16][64];
#endif
    int ng = 0;
    const char *p = group_csv;
    while (*p && ng < 16) {
        const char *comma = strchr(p, ',');
        size_t len = comma ? (size_t)(comma - p) : strlen(p);
        if (len >= 64) len = 63;
        memcpy(groups[ng], p, len);
        groups[ng][len] = '\0';
        /* Two statements, not `names[ng++] = groups[ng - 1]`: that form reads
           `ng` on the right without a sequence point separating it from the
           `ng++` on the left, so it is undefined behaviour and gcc flags it
           under -Wsequence-point. Same shape fixed in ability_effects.c. */
        names[ng] = groups[ng];
        ng++;
        if (!comma) break;
        p = comma + 1;
    }
    return rb_card_matches_any_group(card_id, names, ng);
}

/* Rust's SelectionContext carries `cost_limit: Option<u8>` / `cost_total:
   Option<u8>` (selection.rs:55-58), and effects/move/mod.rs:2656-2790 applies each ONLY
   when it is Some. The C's RbChoice is flat and cannot tell None from Some(0):
   rb_emit_choice zeroes it and the producer only writes the field when the
   ability carries that extra. rb_move_execute_selected_cards_from_zone then tests
   `cost_limit >= 0` / `cost_total >= 0` (move.c:2468-2483), so an ABSENT limit
   arrives as 0 and reads as "cost <= 0" / "cost == 0" — which rejects every real
   card. The move then moves nothing, and an any_number re-prompt offers the same
   hand again on every round, forever.

   So the absent case is normalised to -1 ("no limit") here, which is what
   choice_discard_pick_legal already does for the same fields on the same prompt.
   move.c is not this file's to change, so the translation happens at the call
   sites that hand a pick to the executor. */
int choice_prompt_cost_limit(const RbChoice *ch)
{
    if (!ch) return -1;
    if (ch->cost_limit > 0 || ch->cost_limit_op[0]) return ch->cost_limit;
    return -1;
}
int choice_prompt_cost_total(const RbChoice *ch)
{
    if (!ch) return -1;
    if (ch->cost_total > 0 || ch->cost_total_op[0]) return ch->cost_total;
    return -1;
}

/* The SelectCard choice's own `characters` list, as the (names, count) pair
   rb_move_execute_selected_cards_from_zone expects. Rust puts the same list
   on the Choice (move/selection.rs:38 `.characters(filter.characters)`) and
   execute_selected_cards_from_zone applies it
   (effects/move/mod.rs:178-183: `!card_matches_characters(...) => continue`), so
   leaving the C argument at NULL meant 桜坂しずく's 「手札からコスト4以下の
   「桜坂しずく」のメンバーカードを1枚」 (PL!N-pb1-015-R) deployed the `mu's`
   filler instead of the named member. */
int choice_characters_arg(const RbChoice *ch, const char **names, int max) {
    int n = 0;
    if (!ch) return 0;
    for (int i = 0; i < ch->n_characters && n < max; i++)
        if (ch->characters[i][0]) names[n++] = ch->characters[i];
    return n;
}

/* ── B4 tombstone: rb_resolver_spawn_target is LIVE, not dead. ──────────────
 *
 * Reported as "ZERO callers"; MEASURED it has ONE, and the call is load-bearing,
 * so it was neither wired nor deleted:
 *     choice.c:604   if (self->spawn_target_set)
 *                        rb_resolver_spawn_target(self, gs, self->spawn_target);
 * which sits at the TOP of rb_resolver_resume_pending_actions, immediately
 * before the parked batch runs. It is the C's spelling of Rust
 * choice.rs:117-121, where resume_pending_actions republishes the seat for each
 * parked effect BEFORE executing it:
 *     for (idx, effect) in pending.iter().enumerate() {
 *         self.in_flight.spawn_context.target = effect.target.clone();
 *         self.execute_effect(gs, effect)?;
 *     }
 *
 * Both flag setters are live producers, so the guard at :603 is genuinely taken:
 *   - choice.c:4224-4225, the `self_or_opponent` SelectTarget answer, which then
 *     falls straight into rb_resolver_resume_pending_actions at :4230;
 *   - choice.c:2664, the C6 keep-N-shuffle-under phase-1 prompt (phase 2 clears
 *     the flag at :2692).
 *
 * Its Rust reader is choice.rs:3049-3057, the deck-order target fallback:
 *     let target = self.in_flight.spawn_context.target.clone()
 *         .or_else(|| gs.entry_effect().and_then(|e| e.target.clone()))
 *         .unwrap_or_else(|| "self".to_string());
 * so losing the field would hand `[ORDER_DONE]` the wrong seat.
 *
 * Kept, deliberately: "zero C callers does not prove deadness" was right about
 * this one and would have been wrong to delete. bash tools/zz_refs.sh
 * rb_resolver_spawn_target is the check to re-run before any future deletion. */
int rb_resolver_spawn_target(RbAbilityResolver *self, GameState *g, int target){
    if (!self || !g || target < 0 || target > 1) return -1;
    self->spawn_target = target;
    self->spawn_target_set = 1;
    rb_resolver_set_actor(g, target);
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        RbQueueEntry *entry = &g->queue.entries[g->queue.cur];
        snprintf(entry->choice_player_id, sizeof(entry->choice_player_id),
                 target == 0 ? "p1" : "p2");
        snprintf(entry->spawn_target, sizeof(entry->spawn_target), "%s",
                 target == 0 ? "self" : "opponent");
    }
    return target;
}

/* --- set_chosen_target (choice.rs:3407, free fn over AbilityEffect) --- */
void rb_set_chosen_target(AbilityEffect *e, const char *target) {
    if (!e || !target) return;
    /* Rust excludes DrawCard|SelectCards and only sets if target is None or "self" */
    int at = rb_effect_action_type(e);
    if (rb_effect_action_str(e) && (at == RB_ACTION_DRAW_CARD || at == RB_ACTION_SELECT_CARDS)) return;
    if (!e->target || rb_target_player_from_str(e->target) == RB_TARGET_SELF) {
        if (e->target) free((void*)e->target);
        e->target = rb_strdup2(target);
    }
    if (e->child[0]) { /* cover compound look_action / select_action / actions / steps via child */ }
    if (e->primary_effect) rb_set_chosen_target(e->primary_effect, target);
    if (e->alternative_effect) rb_set_chosen_target(e->alternative_effect, target);
    if (e->look_action) rb_set_chosen_target(e->look_action, target);
    if (e->select_action) rb_set_chosen_target(e->select_action, target);
    if (e->followup_action) rb_set_chosen_target(e->followup_action, target);
    if (e->optional_action) rb_set_chosen_target(e->optional_action, target);
    if (e->conditional_action) rb_set_chosen_target(e->conditional_action, target);
    for(int i=0;i<e->n_child;i++) if(e->child[i]) rb_set_chosen_target(e->child[i], target);
}

/* Move `cid` to `dst` for a choice handler — waitroom/discard use the waitroom
    bag, every other zone uses the generic zone placement helper.

    "under_member" is the one destination rb_place_card_in_zone (util.c:836)
    has no arm for: its zone_bag() (util.c:797) returns NULL for the zone, so
    the call returned 0 having moved nothing and the card ended up in NO zone
    at all after leaving its source — the confirmed
    move_cards(destination="under_member") "reports the move and populates
    nothing" defect (test_parity_int_gaps.c c1, test_parity_cce_gaps.c H1/H5,
    and the energy cost arm). Route it to the faithful Rule 4.5.5 landing
    instead: placement.rs:208-219 for the host area and util.rs:2341-2358 for
    the place itself. */
int rb_choice_send_to_dst(GameState *g, int pl, int cid, const char *dst) {
    const char *trace_card = getenv("RB_TRACE_CARD");
    if (trace_card && atoi(trace_card) == cid)
        RB_DEBUG_LOG( "[TRACE_CARD] choice_send cid=%d pl=%d dst='%s'\n",
                cid, pl, dst ? dst : "-");
    /* Returns a verdict because every caller has already lifted the card out of
     * its source, so "not placed" is not neutral — it is the card deleted. Rust's
     * `place_card_in_zone` (util.rs:2337) returns true for every destination it
     * can name and parks an unplaceable stage card in the WAITROOM rather than
     * dropping it, so a caller that cannot place must put the card back itself. */
    if (!dst || !strcmp(dst, "waitroom") || !strcmp(dst, "discard")) {
        rb_waitroom_add(&g->p[pl], cid);
        return 1;
    }
    if (!strcmp(dst, "under_member"))
        return rb_move_place_card_under_member(g, pl, cid, rb_move_under_member_pos(g, pl)) ? 1 : 0;
    /* util.rs:2396-2437 -- the SameArea and UnderMember arms read
       vacated_stage_area. The answer path has no position argument, so hand it
       the game state's recorded area instead of -1 (parity_wave1c B1: the card
       went to the first empty slot -- the centre -- instead of the vacated
       LeftSide). */
    int vac = (!strcmp(dst, "same_area") || !strcmp(dst, "under_member"))
                  ? g->baton_last_vacated_area[pl] : -1;
    return rb_place_card_in_zone(g, pl, cid, dst, vac);
}

void rb_resolver_build_reprompt(RbAbilityResolver *self, GameState *g) {
    if (!self || !g) return;
    self->has_pending_reprompt = 1;
    self->has_pending_reprompt_choice = 1;
    memset(&g->queue.pending, 0, sizeof(g->queue.pending));
    g->queue.pending.kind = RB_CHOICE_SELECT_CARD;
    g->queue.pending.count = 1;
    g->queue.pending.allow_skip = 1;
    g->queue.pending.actor = self->actor;
    g->queue.has_pending = 1;
}
int rb_resolver_build_reprompt_full(RbAbilityResolver *self, GameState *g, const RbSelectionContext *ctx,
                                     const char *zone, int count, const char *en, const char *ja,
                                     int allow_skip, const int *filtered, int n_filtered,
                                     const char *tpid, int cost_total, const char *cost_total_op) {
    if (!self || !g) return -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
    if (!ch_heap) return -1;
#define ch (*ch_heap)
#else
    RbChoice ch;
#endif
    memset(&ch,0,sizeof(ch));
    ch.kind=RB_CHOICE_SELECT_CARD;
    strncpy(ch.zone, zone?zone:"hand", sizeof(ch.zone)-1);
    ch.count=count; ch.allow_skip=allow_skip;
    if (en) strncpy(ch.description,en,sizeof(ch.description)-1);
    if (tpid) strncpy(ch.target,tpid,sizeof(ch.target)-1);
    /* W1 (-Waddress). `ctx->card_type` is `char card_type[32]`, so `ctx->card_type`
       in a boolean context is `char *` and the old `if (ctx && ctx->card_type)`
       could NEVER be false -- it was a null check written where an
       `is_some()` was meant. Rust's twin is `SelectionContext::card_type:
       Option<String>` (choice.rs:34) fed straight into
       `ChoiceBuilder::card_type(Option<String>)` (types.rs:479, :97) by
       `build_reprompt` (choice.rs:1188), so the guard is `card_type.is_some()`.
       The C's `RbSelectionContext` has no `has_card_type` flag, so `None` is not
       representable and `[0]` is the faithful test -- and it is the test the very
       NEXT line already uses for `group` (also `Option<String>` in Rust, also a
       bare `char[32]` here). Behaviour is provably unchanged either way: `ch` was
       memset at :1077, so `strncpy` of an empty string re-writes the NUL that is
       already there. The check is kept, not deleted, because it is the only thing
       standing between a future `ctx->card_type` and an unconditional copy. */
    if (ctx && ctx->card_type[0]) strncpy(ch.card_type,ctx->card_type,sizeof(ch.card_type)-1);
    if (ctx && ctx->group[0]) strncpy(ch.filter_group,ctx->group,sizeof(ch.filter_group)-1);
    (void)ja; (void)filtered; (void)n_filtered; (void)cost_total; (void)cost_total_op;
    ch.route=RB_ROUTE_SELECT_CARDS;
    ch.actor=self->actor;
    g->queue.pending=ch; g->queue.has_pending=1;
    self->has_pending_reprompt=1; self->has_pending_reprompt_choice=1;
    return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
}

/* ── handle_draw_any_number (choice.rs:2585) — faithful: draw_n for any_number with validation ── */
void rb_resolver_handle_draw_any_number(GameState *g, const char *selected) {
    if (!g) return;
    int pl = choice_master_seat(g, g->active);
    int n = 0;
    if (selected) n = atoi(selected);
    /* Rust validates n against deck size and max; C clamps */
    if (n < 0) n = 0;
    if (n > g->p[pl].deck.n) n = g->p[pl].deck.n;
    if (n > 0) {
        /* hand zone: draw n to hand */
        int drawn = rb_draw_cards_for_player(g, &g->p[pl], pl, (uint8_t)n, "deck", "hand", NULL, 0, NULL, NULL, -1);
        g->last_draw_count = drawn;
        /* also push movement events for tracking */
        for (int i=0;i<drawn;i++) {
            int cid = g->p[pl].hand.cards[g->p[pl].hand.n - drawn + i];
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++] = cid;
        }
    }
    /* continue pending sequential actions (choice.rs:2610 resume_pending_actions) */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbAbilityResolver, tmp_heap);
    if (tmp_heap) { tmp_heap->gs = g; tmp_heap->actor = pl; rb_resolver_clear_choice_state(tmp_heap); }
#else
    RbAbilityResolver tmp; memset(&tmp,0,sizeof(tmp)); tmp.gs=g; tmp.actor=pl;
    rb_resolver_clear_choice_state(&tmp);
#endif
    rb_drain_ability_queue(g);
}
