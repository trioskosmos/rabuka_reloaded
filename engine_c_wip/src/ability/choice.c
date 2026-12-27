/* ===== choice resolver core (split along Rust choice.rs handlers) ===== */
#include "choice/choice_internal.h"
#define RB_DEBUG_LOG(...) do { if (getenv("RB_MOVE_DEBUG")) fprintf(stderr, __VA_ARGS__); } while (0)

extern int rb_complete_double_baton(GameState *g, int selected_pair);
/* core/zones.c:305 (not in rabuka.h; state.c declares it locally the same way).
   The Rule 4.5.5.3 crossed under-card take + per-area wait swap has ONE
   implementation and the position-change answer paths must use it, exactly as
   Rust's Stage::position_change (core/zones.rs:368-415) is used everywhere. */
int rb_stage_position_change_with_bags(RbPlayer *P, int from_area, int to_area);
/* ability_queue.c: the same route stamp on a NAMED entry (the prompt's owner). */
extern void rb_queue_set_choice_route_raw_for(GameState *g, int entry_idx, const char *raw);
/* ability_queue.c: run a NAMED entry's parked tail (the prompt owner's). */
extern int  rb_queue_resume_pending_actions_for(GameState *g, int entry_idx);
#include <stdio.h>
#include <stdlib.h>
/* Owned pending-action plumbing (ability_queue.c:525 / :555). They are
   deliberately absent from rabuka.h, so the consumer spells them out here. */
extern int  rb_queue_take_pending_actions_owned(GameState *g, AbilityEffect **out, int max_out);
extern void rb_queue_repark_pending_actions(GameState *g, AbilityEffect *const *actions,
                                             int count, int from);
extern int  rb_queue_drop_pending_action_like(GameState *g, const AbilityEffect *like);
/* Defined in src/core/game_state_abilities.c (engine/src/core/game_state/
 * abilities.rs:2900-2916): the queue entry's player_id, with
 * owner_of_card(activating_card) as the fallback. */
extern int rb_resolve_master_id(const GameState *g);
/* Defined in core/game_state_abilities.c; not in include/rabuka.h (not editable
   here). Explicit-seat twin of Rust process_pending_auto_abilities. */
extern int rb_process_pending_auto_abilities_for_player(GameState *g, int active_seat);

void rb_move_execute_selected_cards_from_zone(GameState *g, int actor, const char *zone,
    const int *indices, int n_indices, const char *card_type, int cost_limit,
    const char *cost_limit_op, int cost_total, const char *cost_total_op,
    const char *group, const char *const *characters, int n_characters,
    const char *target_player_id);
void rb_move_handle_select_cards_looked_at(GameState *g, int actor, const int *indices,
    int n_indices, const char *destination, int discard_remaining);
/* move.c:1672 — the faithful port of move/mod.rs:3302
   handle_energy_zone_selection, reached from choice.rs:1116-1123 for a
   SelectCard over Zone::Energy whose `destination` is set. Declared HERE, at
   the top of the translation unit, because rb_resolver_handle_select_card
   calls it far above the body of this file. */
void rb_move_handle_energy_zone_selection(GameState *g, int actor, const int *indices,
    int n_indices, int count, const char *destination, int multiple_targets,
    const int *under_hosts, int (*validate_card)(int));
/* move.c:294/:310 — the Rule 4.5.5 under-member landing (placement.rs:208-219
   + util.rs:2341-2358) that rb_place_card_in_zone (util.c) is missing. */
int rb_move_under_member_pos(GameState *g, int pl);
int rb_move_place_card_under_member(GameState *g, int pl, int cid, int pos_to_use);

/* PAY_SKIP_TARGET constant (types.rs `PAY_SKIP_TARGET`; the C global of the
   same name is types.c:602, this macro is the file-local spelling every
   pay/skip site in this translation unit compares against). */
#define RB_PAY_SKIP_TARGET "pay_optional_cost:skip_optional_cost"

/* === Assembled choice resolver (ports engine/src/ability/choice.rs) === */
typedef RbSelectionContext SelectionContext;

/* RbAbilityResolver / RbSelectionContext live in choice/choice_internal.h. */

typedef struct RbExecutionContext { int kind; int step; char destination[32]; } RbExecutionContext;
int rb_get_card(int id, Card *out) { return rb_decode_card_by_index((uint32_t)id, out); }
int rb_card_db_unit(int id)
{
    Card card;
    if (id < 0 || !rb_decode_card_by_index((uint32_t)id, &card)) return -1;
    int unit = card.unit_idx == UINT16_MAX ? -1 : (int)card.unit_idx;
    rb_free_card(&card);
    return unit;
}
int rb_ability_master_id(const GameState *g) { return g && g->activating_card >= 0 ? g->activating_card : -1; }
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
int rb_choice_destination(const GameState *g, int *out)
{
    const RbChoice *choice = rb_get_pending_choice(g);
    int found = 0;
    if (choice) {
        for (int i = 0; i < choice->n_characters; i++) {
            if (strcmp(choice->characters[i], "destination") == 0) found = 1;
        }
        if (strstr(choice->target, "destination") || strstr(choice->target, "position"))
            found = 1;
    }
    if (out) *out = found;
    return found;
}

int rb_compound_route_conditional_branch(const AbilityEffect *effect)
{
    if (!effect) return -1;
    if (effect->conditional_action) return 0;
    if (effect->optional_action) return 1;
    return -1;
}


/* Defined at choice.c:5390; used by the energy cost re-prompt (choice.c:2800)
   to read the cost's `max` cap. */

int rb_effect_answers_any(const AbilityEffect *effect)
{
    const char *value = rb_effect_extra(effect, "answers_any");
    if (value) return strcmp(value, "false") != 0 && strcmp(value, "0") != 0;
    return effect && effect->alternative_condition != NULL;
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

int rb_effect_resource_on_select(const AbilityEffect *effect)
{
    const char *resource = rb_effect_extra(effect, "resource");
    return resource && *resource;
}

int rb_effect_alternative_count_type_any(const AbilityEffect *effect)
{
    const char *kind = rb_effect_extra(effect, "alternative_count_type");
    return kind && strcmp(kind, "any_number") == 0;
}

int rb_entry_conditional_choice_effect(const GameState *g)
{
    if (!g || g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) return 0;
    const RbQueueEntry *entry = &g->queue.entries[g->queue.cur];
    return entry->choice_card_no == RB_ROUTE_CONDITIONAL_CHOICE ||
           (g->queue.pending.route == RB_ROUTE_CONDITIONAL_CHOICE && g->queue.has_pending);
}

/* Declared here, defined far below next to the discard-selection arm that serves
   them: the hand-selection arms of choice_handle_multi_indices and
   rb_resolver_handle_hand_selection both need the prompt's own filter test and
   the `keep_selected` predicate (Rust's util::effect_uses_selected_cards). */
/* choice_discard_pick_legal + choice_effect_uses_selected_cards + stage_*
   helpers are declared in choice/choice_internal.h. */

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

int rb_resolver_build_choice_select_cards(RbAbilityResolver *self, GameState *g)
{
    if (!self || !g) return -1;
    const AbilityEffect *effect = self->current_effect ? self->current_effect : rb_entry_effect(g);
    if (!effect) return -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbChoice, choice_heap);
    if (!choice_heap) return -1;
#define choice (*choice_heap)
#else
    RbChoice choice;
#endif
    memset(&choice, 0, sizeof(choice));
    choice.kind = RB_CHOICE_SELECT_CARD;
    /* Rule 9.6.3.1: when a number to choose is specified, that many targets
       must be chosen when possible -- the effect's count rides the prompt, and
       `is_optional` is the 「〜てもよい」 spelling that makes a decline legal. */
    choice.count = effect->count > 0 ? effect->count : 1;
    choice.allow_skip = effect->is_optional;
    if (rb_effect_source_str(effect)) strncpy(choice.zone, rb_effect_source_str(effect), sizeof(choice.zone) - 1);
    if (effect->card_type_field[0]) strncpy(choice.card_type, effect->card_type_field, sizeof(choice.card_type) - 1);
    if (effect->text) strncpy(choice.description, effect->text, sizeof(choice.description) - 1);
    /* `group_names` is a Vec<String> in Rust (core/card.rs:2007) and the
       bytecode decoder flattens the whole list into ONE comma-joined extra
       value — "Aqours,SaintSnow" is PL!S-bp5-004-R ab#0, "DiverDiva,虹ヶ咲"
       is PL!N-bp7-005-P ab#0; 24 decoded effects carry such a value. The raw
       CSV is kept verbatim here (as before) and every CONSUMER in this file
       matches it with choice_card_matches_group_csv, which splits it and
       accepts ANY entry — the working split_csv twin (cost.c:163) feeding the
       working rb_card_matches_any_group matcher (util.c:403). Matching it as
       ONE exact token (rb_card_matches_group_str, util.c:339) matched nothing
       at all, the candidate set came back empty, no prompt was raised and the
       effect silently no-opped. */
    const char *group = rb_effect_extra(effect, "group_names");
    if (group) strncpy(choice.filter_group, group, sizeof(choice.filter_group) - 1);
    /* The name filter. Rust carries it as `characters` on the Choice
       (move/selection.rs:38, fed from filter_from_parts_full, util.rs:535);
       the C decoder emits the same list as the `characters` extra
       (PL!N-pb1-015-R's cost leg is `characters = 桜坂しずく`). It was not
       copied onto the choice at all, so paying 桜坂しずく's optional 2E
       deployed a `mu's` filler instead of the named one. */
    if (effect->filter_characters.n > 0) {
        /* R1c typed string-table slice (exact names, no CSV splitting). */
        int maxc = (int)(sizeof(choice.characters) / sizeof(choice.characters[0]));
        for (int i = 0; i < effect->filter_characters.n && choice.n_characters < maxc; i++) {
            const char *s = rb_get_string(effect->filter_characters.idx[i]);
            if (s && *s)
                snprintf(choice.characters[choice.n_characters++],
                         sizeof choice.characters[0], "%s", s);
        }
    } else {
        const char *chars = rb_effect_extra(effect, "characters");
        if (chars) {
            const char *p = chars;
            while (*p && choice.n_characters < (int)(sizeof(choice.characters) / sizeof(choice.characters[0]))) {
                const char *comma = strchr(p, ',');
                size_t len = comma ? (size_t)(comma - p) : strlen(p);
                if (len >= sizeof(choice.characters[0])) len = sizeof(choice.characters[0]) - 1;
                memcpy(choice.characters[choice.n_characters], p, len);
                choice.characters[choice.n_characters][len] = '\0';
                choice.n_characters++;
                if (!comma) break;
                p = comma + 1;
            }
        }
    }
    if (effect->target) strncpy(choice.target_player_id, effect->target, sizeof(choice.target_player_id) - 1);
    choice.route = RB_ROUTE_SELECT_CARDS;
    choice.actor = choice_master_seat(g, g->active);
    g->queue.pending = choice;
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    self->pending_choice = choice;
    self->has_pending_choice = 1;
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef choice
#endif
}

int rb_resolver_card_name(GameState *g, int id, char *out, int outsz)
{
    (void)g;
    Card card;
    if (id < 0 || !rb_decode_card_by_index((uint32_t)id, &card)) return 0;
    if (out && outsz > 0) {
        snprintf(out, (size_t)outsz, "%s", card.name ? card.name : "");
    }
    rb_free_card(&card);
    return 1;
}

int rb_resolver_entry_effect(RbAbilityResolver *self)
{
    if (!self || !self->gs) return 0;
    const AbilityEffect *effect = rb_entry_effect(self->gs);
    if (!effect) return 0;
    self->current_effect = (AbilityEffect *)effect;
    self->entry_effect = (AbilityEffect *)effect;
    return 1;
}

int rb_resolver_look_select_finalize_dest(GameState *g, int idx)
{
    if (!g) return -1;
    int actor = choice_pending_seat(g, g->active);
    int ids[RB_MAX_ZONE];
    int n = rb_looked_at_pool(g, actor, ids, RB_MAX_ZONE);
    if (idx < 0 || idx >= n) return -1;
    int cid = ids[idx];
    const char *destination = rb_resolver_move_destination(g)[0]
                                ? rb_resolver_move_destination(g) : "hand";
    rb_move_card(g, actor, cid, "looked_at", destination, -1);
    return 1;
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

/* ===== Port of engine/src/ability/choice.rs (dependency-ordered) =====
   The Rust module models an AbilityResolver holding the pending choice plus a
   set of handle_* methods dispatched by provide_choice_result. In C the choice
   state already lives on GameState::queue (pending/deferred/resume_*), so the
   resolver is a thin local struct and the handlers drive the real engine via
   the rb_* helpers that already exist (rb_clear_pending_choice,
   rb_resume_with_choice, rb_drain_ability_queue, rb_execute_effect_ex,
   rb_place_card_in_zone, rb_remove_card_from_zone, rb_draw_cards_for_player,
   rb_move_cards, rb_pay_cost, rb_*_len, rb_*_add, ...). */

/* --- SelectionContext::mfi (choice.rs:49) --- */
int rb_selection_context_mfi(const RbSelectionContext *ctx, const int *indices, int n_indices, int *out) {
    if (!ctx || !indices || !out) return 0;
    if (ctx->has_filtered) {
        int out_n = 0;
        for (int i = 0; i < n_indices; i++) {
            int idx = indices[i];
            if (idx >= 0 && idx < ctx->n_filtered) out[out_n++] = ctx->filtered_indices[idx];
        }
        return out_n;
    }
    for (int i = 0; i < n_indices; i++) out[i] = indices[i];
    return n_indices;
}
int rb_selection_context_mfi_count(const RbSelectionContext *ctx, const int *indices, int n) {
    int tmp[RB_MAX_ZONE]; return rb_selection_context_mfi(ctx, indices, n, tmp);
}

/* forward decls for new handlers */
void rb_resolver_handle_energy_zone_selection(GameState *g, int actor, const int *indices, int n_indices, const char *destination);
void rb_resolver_handle_revealed_cards_selection(RbAbilityResolver *self, GameState *g,
                                                 const RbSelectionContext *ctx, const char *selected);
/* The ONE MoveCardsPosition twin — move.c's, not a second copy here.
   result_handlers.rs:233-238 dispatches
   `(Choice::SelectPosition{..}, PositionSelected{..}) => handle_select_position`,
   which lands in move/mod.rs:2372-2426. choice.c used to carry its own
   duplicate (rb_resolver_handle_select_position); it is gone. */
void rb_move_handle_select_position(GameState *g, int actor, const char *position, int card_id, const char *target, const char *source_zone, const char *state_change);
void rb_resolver_handle_number_selection(GameState *g, int selected);
void rb_resolver_handle_auto_ability_selection(GameState *g, int selected);
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id, const char *target, const char *source);

/* --- resolver base helpers (clear/resume) --- */
void rb_resolver_clear_choice_meta(RbAbilityResolver *self) {
    if (!self) return;
    self->choice_card_no = 0;
    self->conditional_choice = 0;
    self->sub_choice_created = 0;
    self->has_pending_choice = 0;
    self->has_pending_reprompt = 0;
    self->has_pending_reprompt_choice = 0;
    if (self->gs) rb_clear_pending_choice(self->gs);
}
void rb_resolver_clear_choice_state(RbAbilityResolver *self) {
    if (!self) return;
    memset(&self->pending_choice, 0, sizeof(self->pending_choice));
    self->n_selected_cards = 0;
    self->n_moved_cards = 0;
    self->n_formation_plan = 0;
    rb_resolver_clear_choice_meta(self);
}
void publish_selected_cards(RbAbilityResolver *self)
{
    if (!self || !self->gs || self->n_selected_cards <= 0) return;
    GameState *g = self->gs;
    for (int i = 0; i < self->n_selected_cards; i++) {
        int cid = self->selected_cards[i];
        int exists = 0;
        for (int j = 0; j < g->n_selected_cards; j++)
            if (g->selected_cards[j] == cid) { exists = 1; break; }
        if (!exists && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
}

int rb_resolver_clear_choice_state_and_resume(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    publish_selected_cards(self);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(self->gs);
    return 0;
}

/* Alias of clear_choice_state_and_resume (choice.rs:3446-3449): clear state
    then resume pending actions. Kept as a separate symbol for callers that
    mirror the Rust `…_and_resume2` dispatch site. */
int rb_resolver_clear_choice_state_and_resume2(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    publish_selected_cards(self);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(self->gs);
    return 0;
}

/* mirror choice.rs:reschedule_pending_choice — re-store the pending choice so
    the host sees an outstanding prompt after a handler consumed it mid-flight. */
void rb_resolver_reschedule_pending_choice(GameState *g) {
    if (!g) return;
    rb_resolver_store_pending_choice(g);
}

/* mirror choice.rs:execute_selected_cards_from_zone — validate + apply a
    zone-card selection through the move executor (filters, cost limits,
    group/character restrictions all live in the move executor). */
void rb_resolver_execute_selected_cards_from_zone(RbAbilityResolver *self, GameState *g,
                                                   const char *zone, const int *indices, int n_indices,
                                                   const char *card_type, int cost_limit,
                                                   const char *cost_limit_op, int cost_total,
                                                   const char *cost_total_op, const char *group,
                                                   const char *const *characters, int n_characters,
                                                   const char *target_player_id) {
    if (!self || !g) return;
    int actor = self->actor >= 0 ? self->actor : choice_pending_seat(g, g->active);
    rb_move_execute_selected_cards_from_zone(g, actor, zone, indices, n_indices,
                                             card_type, cost_limit,
                                             cost_limit_op ? cost_limit_op : "<=",
                                             cost_total, cost_total_op, group,
                                             characters, n_characters, target_player_id);
    /* The prompted move completes here, after compound.c's step loop already
       returned; refresh its carried 「last move moved」 verdict so the gated
       consequence after the move (compound.rs:405-423) still runs. */
    {
        extern void rb_compound_note_last_move_moved(GameState *g, int moved_any);
        rb_compound_note_last_move_moved(g, g->n_recently_moved > 0 ||
                                            self->n_moved_cards > 0);
    }
    /* handlers.rs:485 -- the order prompt is a SUB-CHOICE: `sub_choice_created`
       makes finalize_choice preserve it instead of clearing the pending choice
       (a plain drain wiped the "order" prompt in parity_realcard_walkthrough D2).
       "order" is the prompt's own target, so this is exact. */
    if (g->queue.has_pending && !strcmp(g->queue.pending.target, "order"))
        self->sub_choice_created = 1;
}

/* mirror choice.rs:handle_select_cards_looked_at — delegate to the move-side
    handler (owns pool removal, destination, discard-remaining). */
void rb_resolver_handle_select_cards_looked_at(RbAbilityResolver *self, GameState *g,
                                               const int *indices, int n_indices,
                                               const char *destination, int discard_remaining) {
    if (!self || !g) return;
    int actor = self->actor >= 0 ? self->actor : choice_pending_seat(g, g->active);
    rb_move_handle_select_cards_looked_at(g, actor, indices, n_indices,
                                          destination, discard_remaining);
}

/* mirror draw.rs:move_non_selected_hand_to_deck_bottom — cards in the hand at
    prompt time that were NOT selected return to the deck bottom. */
void rb_resolver_move_non_selected_hand_to_deck_bottom(GameState *g, const char *target_player,
                                                       const int *snapshot, int snapshot_n) {
    if (!g || !snapshot) return;
    int pl = 0;
    if (target_player) {
        if (!strcmp(target_player, "opponent")) {
            int own = choice_master_seat(g, g->active);
            pl = own ^ 1;
        }
        else if (!strcmp(target_player, "player2")) pl = 1;
    }
    RbPlayer *P = &g->p[pl];
    for (int i = 0; i < snapshot_n; i++) {
        int cid = snapshot[i];
        int found = -1;
        for (int h = 0; h < P->hand.n; h++)
            if (P->hand.cards[h] == cid) { found = h; break; }
        if (found < 0) continue;
        for (int k = found; k < P->hand.n - 1; k++) P->hand.cards[k] = P->hand.cards[k+1];
        P->hand.n--;
        if (P->deck.n < RB_MAX_ZONE) {
            for (int d = P->deck.n; d > 0; d--) P->deck.cards[d] = P->deck.cards[d-1];
            P->deck.cards[0] = cid;
            P->deck.n++;
        }
    }
}

/* --- set_chosen_target (choice.rs:3407, free fn over AbilityEffect) --- */
void rb_set_chosen_target(AbilityEffect *e, const char *target) {
    if (!e || !target) return;
    /* Rust excludes DrawCard|SelectCards and only sets if target is None or "self" */
    int at = rb_effect_action_type(e);
    if (rb_effect_action_str(e) && (at == RB_ACTION_DRAW_CARD || at == RB_ACTION_SELECT_CARDS)) return;
    if (!e->target || !strcmp(e->target,"self")) {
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

/* --- resolver source card id --- */
int rb_resolver_source_card_id(const GameState *g) {
    if (!g) return -1;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries && g->queue.entries[cur].card_id >= 0)
        return g->queue.entries[cur].card_id;
    return g->activating_card >= 0 ? g->activating_card : -1;
}

void rb_move_execute_selected_cards_from_zone(GameState *g, int actor, const char *zone,
    const int *indices, int n_indices, const char *card_type, int cost_limit,
    const char *cost_limit_op, int cost_total, const char *cost_total_op,
    const char *group, const char *const *characters, int n_characters,
    const char *target_player_id);
void rb_move_handle_select_cards_looked_at(GameState *g, int actor, const int *indices,
    int n_indices, const char *destination, int discard_remaining);

/* --- resume_execution (choice.rs:58) --- */
int rb_resolver_resume_execution(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    /* Rust: if matches(context, LookAndSelect{..}) && pending_choice.is_none() then execution_context=None */
    if (self->execution_context) {
        RbExecutionContext *ec = (RbExecutionContext*)self->execution_context;
        if (ec->kind == 1 && !self->has_pending_choice && !rb_has_pending_choice(self->gs)) {
            self->execution_context = NULL;
            if (self->exec_ctx) self->exec_ctx = NULL;
        }
    }
    if (self->gs) rb_drain_ability_queue(self->gs);
    return 0;
}
int rb_resolver_resume_execution_with_ctx(RbAbilityResolver *self, void *ctx) {
    if (!self) return -1;
    if (ctx && ((RbExecutionContext *)ctx)->kind == 1 && !self->has_pending_choice && self->gs && !rb_has_pending_choice(self->gs)) {
        self->execution_context = NULL;
    }
    return rb_resolver_resume_execution(self);
}
/* Continuation enum mirrors Rust Continuation (choice.rs:22) */
typedef enum { RB_CONT_IMMEDIATE=0, RB_CONT_DEFERRED_SELECT_CARD=1, RB_CONT_DEFERRED_OTHER=2 } RbContinuation;

/* choice/mod.rs:161-171 -- the repeat feeder. ONE action per prompt: pop the
   next repeat action into the entry's pending list and raise the Repeat?
   prompt; a Stop (optional_cost_result == Some(false)) clears the list instead.
   The list itself is queue-owned (ability_queue.c rb_queue_*_repeat_actions).
   Non-static: compound.c calls it right after extending the list. */
extern void rb_queue_clear_repeat_actions(GameState *g);
extern void rb_queue_adopt_pending_action(GameState *g, AbilityEffect *next);
int rb_queue_feed_repeat(GameState *g, int actor) {
    if (!g) return 0;
    RB_DEBUG_LOG( "[REPEAT_FEED] pending_choice=%d list=%d cur=%d n=%d\n",
            rb_has_pending_choice(g), g->queue.pending_repeat_actions_n,
            g->queue.cur, g->queue.n_entries);
    if (rb_has_pending_choice(g)) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < g->queue.n_entries &&
        g->queue.entries[cur].optional_cost_result == 0) {
        rb_queue_clear_repeat_actions(g);
        return 0;
    }
    if (g->queue.pending_repeat_actions_n == 0) return 0;
    AbilityEffect *next = g->queue.pending_repeat_actions[0];
    for (int i = 1; i < g->queue.pending_repeat_actions_n; i++)
        g->queue.pending_repeat_actions[i - 1] = g->queue.pending_repeat_actions[i];
    g->queue.pending_repeat_actions[--g->queue.pending_repeat_actions_n] = NULL;
    rb_queue_adopt_pending_action(g, next);
    if (actor < 0 || actor > 1) actor = g->active;
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL, 1, 1,
                   "pay_optional_cost:skip_optional_cost");
    rb_choice_set_description(&g->queue.pending, "Repeat?");
    return 1;
}

/* Faithful port of choice.rs:75 resume_pending_actions.
   Mirrors Rust exactly: take_pending_actions → loop with spawn_context.target,
   discriminant strip, merge remaining, cancel_remaining_commands check,
   was_stopped (optional_cost_result==Some(false)), pending_repeat feed, reprompt. */
int rb_resolver_resume_pending_actions(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    GameState *gs = self->gs;
    /* choice.rs:120 `self.spawn_context.target = effect.target.clone()` — Rust
       republishes the seat from EACH parked effect before running it, and
       pause_for_choice reads it back off the entry (queue.rs:335-339) to stamp
       the answering player. RbQueueEntry.spawn_target is the C's only carrier
       for that field, and rb_resolver_spawn_target is its only writer, so an arm
       that lost its seat still stamps its prompt with the right player. */
    if (self->spawn_target_set)
        rb_resolver_spawn_target(self, gs, self->spawn_target);
    /* choice.rs:114-135 — run the parked batch.

       MEASURED, DO NOT "FIX" THE DISCARD BLINDLY. This body used to call
       rb_queue_take_pending_actions, which takes ownership of the batch, frees
       every effect in it, and returns only the COUNT (ability_queue.c:881-886),
       and the loop then called rb_drain_ability_queue(gs) n_pending times
       without ever executing what it had just destroyed. That discard is real,
       but executing the batch here is measurably WRONG in this port, in two
       independent faithful forms:

         (a) delegating to rb_queue_resume_pending_actions (ability_queue.c:899,
             which drives entry.pending_actions and stamps entry.effect_started);
         (b) this file's own mirror of choice.rs:117-135 — take the batch by
             ownership via rb_queue_take_pending_actions_owned, rb_execute_effect_ex
             each one, and rb_queue_repark_pending_actions the remainder on a new
             choice.

       Both were built against a frozen snapshot of every other object file, with
       only choice.o differing, and run side by side over 22 suites:

           variant                       parity_cce_gaps   parity_sequential   total
           pristine choice.o                     106                153       1254
           (a) rb_queue_resume_pending_actions   114 (+8)           160 (+7)   1197
           (b) faithful choice.rs loop           114 (+8)           160 (+7)   1202
           leave the batch alone                 106 ( 0)           152 (-1)   1181

       So the batch's effects are already executed by the C entry path by the
       time control reaches here, and running them a second time double-counts
       (parity_cce_gaps h1/h2/h4 Q157/Q158 blade cases are the tell). Whatever
       Rust's in_flight tail means semantically, in the C the "discard" is load
       bearing. Executing here is a net LOSS of 16-21 suites' worth of checks and
       contributes none of the wins, so the loop is left not executing.

       rb_queue_resume_pending_actions is therefore NOT called from this site; it
       is not left orphaned — ability_queue.c owns the queue-side re-park and it
       is the right tool only for a batch that genuinely has not been run. */
    /* Single-runner convergence (2026-12-26): every entry.pending_actions slot
       is an UNEXECUTED owned clone, so the one drain runs them all in order and
       stops at the first new choice, requeueing the outer remainder after any
       inner remainder ([inner..., outer...]). No ran flags, no tree walk. */
    int n_pending = rb_queue_resume_pending_actions(gs);
    if (self->has_pending_choice || rb_has_pending_choice(gs)) {
        if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
            gs->queue.entries[gs->queue.cur].effect_started = 1;
        }
        return 0;
    }
    if (n_pending > 0) rb_drain_ability_queue(gs);
    /* All pending consumed without new choice — check Stop for repeat prompt (choice.rs:116-127) */
    int was_stopped = 0;
    if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
        RbQueueEntry *e = &gs->queue.entries[gs->queue.cur];
        was_stopped = (e->optional_cost_result == 0); /* Some(false) */
    }
    if (was_stopped) {
        if (gs->queue.cur >= 0 && gs->queue.cur < gs->queue.n_entries) {
            gs->queue.entries[gs->queue.cur].effect_started = 1;
        }
    }
    /* choice/mod.rs:161-171 -- the repeat feeder owns the ONE repeat prompt
       (pending_repeat_actions). The former count-only arm here built a
       second SelectTarget with target "repeat" (no answer arm) from
       self->pending_deferred_costs, a stack-local field no caller sets; it
       was dead and duplicated the feeder. */
    if (!rb_has_pending_choice(gs) && !self->has_pending_choice)
        rb_queue_feed_repeat(gs, choice_master_seat(gs, gs->active));
    if (self->has_pending_reprompt_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        self->has_pending_reprompt_choice = 0;
    }
    return 0;
}
/* Faithful port of choice.rs:149 finalize_choice — looked_at preservation + Continuation */
int rb_resolver_finalize_choice(RbAbilityResolver *self) {
    if (!self || !self->gs) return -1;
    GameState *gs = self->gs;
    int is_actual_looked_at = 0;
    if (self->pending_choice.kind == RB_CHOICE_SELECT_CARD && !strcmp(self->pending_choice.zone, "looked_at"))
        is_actual_looked_at = 1;
    else if (gs->queue.pending.kind == RB_CHOICE_SELECT_CARD && !strcmp(gs->queue.pending.zone, "looked_at"))
        is_actual_looked_at = 1;
    int has_pending_sequential = rb_queue_has_pending_actions(gs);
    int is_initial_looked_at = 0;
    if (is_actual_looked_at && has_pending_sequential) {
        if (self->execution_context) {
            RbExecutionContext *ec = (RbExecutionContext*)self->execution_context;
            is_initial_looked_at = (ec->kind == 1 && ec->step == 0);
        } else {
            is_initial_looked_at = 1; /* fallback: preserve if looked_at with pending */
        }
    }
    int should_preserve = is_initial_looked_at && has_pending_sequential;
    int sub_choice = self->sub_choice_created;
    self->sub_choice_created = 0;
    /* A NEW prompt raised by the sub-effect this answer ran: the answer's OWN
       prompt was cleared before dispatch, so anything standing here now belongs
       to the next step and must not be wiped. Scoped to the measured shape --
       PL!S-pb2-006-PP's deck_top_or_bottom placement (move.c:2800-2822), which
       the opponent-hand pick starts once per taken card. A blanket "keep any
       pending prompt" here re-ran the answered ability on PL!N-bp5-011-AR, so
       the guard names the one prompt it is proven for. Rust keeps it: the mover
       returns Ok(Choice) and the resolver awaits the answer. */
    if (!should_preserve && !sub_choice && rb_has_pending_choice(gs) &&
        gs->queue.pending.is_deck_placement) {
        self->has_pending_choice = 1;
        return 0;
    }
    /* pay_deferred_costs now that player confirmed (choice.rs:176).
       Rule 9.4.2.2: a cost made of several actions is paid in text order --
       these are the binary sub-costs parked ahead of the choice. */
    rb_pay_deferred_costs(gs, choice_master_seat(gs, gs->active), NULL);
    if (!should_preserve && !sub_choice) {
        self->has_pending_choice = 0;
        rb_clear_pending_choice(gs);
        memset(&self->pending_choice,0,sizeof(self->pending_choice));
    }
    rb_resolver_resume_execution(self);
    int has_pending = rb_queue_has_pending_actions(gs);
    int was_select_card = (gs->queue.pending.kind == RB_CHOICE_SELECT_CARD) ||
                          (self->pending_choice.kind == RB_CHOICE_SELECT_CARD);
    RbContinuation cont;
    if (sub_choice) cont = RB_CONT_IMMEDIATE;
    else if (has_pending && was_select_card) cont = RB_CONT_DEFERRED_SELECT_CARD;
    else if (has_pending) cont = RB_CONT_DEFERRED_OTHER;
    else cont = RB_CONT_IMMEDIATE;
    switch (cont) {
        case RB_CONT_DEFERRED_SELECT_CARD:
            self->has_pending_choice = 0;
            rb_clear_pending_choice(gs);
            rb_resolver_resume_pending_actions(self);
            break;
        case RB_CONT_DEFERRED_OTHER:
            rb_resolver_resume_pending_actions(self);
            break;
        case RB_CONT_IMMEDIATE:
        default:
            if (!sub_choice) rb_resolver_resume_pending_actions(self);
            break;
    }
    /* choice.rs:277-286 — a SequentialCost that yielded mid-payment
       (cost_paid_index < n_child) must pay its remaining sub-costs BEFORE
       the entry is marked cost_paid. */
    if (!sub_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(gs);
    }
    if (!sub_choice && !rb_has_pending_choice(gs) && !self->has_pending_choice) {
        RbQueueEntry *e = (gs->queue.cur >=0 && gs->queue.cur < gs->queue.n_entries) ? &gs->queue.entries[gs->queue.cur] : NULL;
        if (e && !e->cost_paid && !e->effect_started) {
            /* An inline activation's prompt can park on cur=0 while entries[0]
               is a standby auto watcher for a DIFFERENT card (q338: host 3011
               vs entries[0].card_id 3010). Marking that unrelated entry
               cost_paid made rb_queue_try_auto_order_prompt skip it and
               silently resolve two tied abilities with no SelectAutoAbility
               ordering prompt. */
            int rw_host = rb_resolver_resume_host(gs);
            if (rw_host >= 0 && e->card_id >= 0 && rw_host != e->card_id) {
                if (getenv("RB_DRAIN_TRACE"))
                    RB_DEBUG_LOG( "[FINALIZE_COST_PAID_SKIP] cur=%d cid=%d ab=%d host=%d\n",
                            gs->queue.cur, (int)e->card_id, (int)e->ability_idx, rw_host);
            } else {
                e->cost_paid = 1;
            }
        }
    }
    return 0;
}
int rb_resolver_finalize_choice_with_ctx(RbAbilityResolver *self, void *ctx) {
    if (self) self->execution_context = ctx;
    return rb_resolver_finalize_choice(self);
}

/* --- reveal_selected_looked_at (choice.rs:230) --- */
void rb_resolver_reveal_selected_looked_at(GameState *g, const int *indices, int n_indices) {
    if (!g || !indices || n_indices <= 0) return;
    int source = rb_resolver_resume_host(g) >= 0 ? rb_resolver_resume_host(g) : rb_resolver_source_card_id(g);
    int looked_owner = choice_pending_seat(g, 0);
    for (int i = 0; i < n_indices; i++) {
        int idx = indices[i];
        /* Rust: idx < looked_at_cards.len(), then cid = looked_at[idx] */
        int cid = -1;
        if (idx >= 0) {
            int pool[RB_MAX_ZONE]; int n = rb_looked_at_pool(g, looked_owner, pool, RB_MAX_ZONE);
            if (idx < n) cid = pool[idx];
        }
        if (cid < 0) continue;
        rb_revealed_push(g, cid, RB_REVEAL_ABILITY);
        /* In Rust push_revealed_card also records source, owner, cause "ability" — mirrored via g->revealed_cards */
        (void)source; (void)looked_owner;
    }
    if (g->n_revealed > 0) {
        /* Rust logs [Turn N] P1 [[log_reveal_looked:n=X]] — C log via rule log if available */
    }
}

/* ═══════════════════════════════════════════════════════════════════════════
   「〜たらポジションチェンジ」 — the position-change answer plumbing.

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
       `execute_position_change_with_destination` (position.rs:899-1094).

   Two C facts forced the shape below.
   1. `RbAbilityResolver` is a STACK LOCAL at every entry point (choice.c:588,
      :3262), so `self.selected_area` could not outlive the frame that wrote it
      — it was a write-only field, and `rb_resolver_provide_choice_result`, the
      only function that wrote it, has no callers at all. The live answer path
      is `rb_resume_with_choice_indices_internal` -> `case RB_CHOICE_SELECT_TARGET`
      -> `rb_resolver_handle_select_target`, which had no `area_select` arm, so
      the answer fell through to the "record chosen target then clear" default.
      The area therefore lives in a file-static, which is the C's only carrier
      that survives the prompt frame, and is written AND read below.
   2. The prompt a position change raises is `SelectTarget("position|destination")`
      (misc.c `h_execute_position_change`, the port of position.rs:91), and the C
      handler it used to reach required `g->queue.resume_eff`, which
      `rb_resume_with_choice_indices_internal` NULLs (choice.c:3297) BEFORE
      dispatching the answer. The whole move therefore sat behind a condition
      that is false on every prompt, and the prompt was re-raised forever.
   ═══════════════════════════════════════════════════════════════════════════ */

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

/* Is the step that is about to run a `position_change`? Rust reaches it through
   the entry's owned `pending_actions` (choice.rs:108-126). The C's two
   carriers are `queue.pending_actions` (handled by the owned path in
   rb_resolver_continue_siblings) and the parked parent/child index
   (engine.c:281-287), which is what this walks. Two shapes occur:
     OWNED      the prompt came from cont->child[from-1], so the tail is
                cont->child[from .. n_child).
     CLOBBERED  the prompt came from a GRANDchild: the inner frame parked
                (engine.c:281-287) and returned, then the outer loop saw the
                pending choice and re-parked ITSELF over that (engine.c:256-292),
                so the live tail is cont->child[from-1]->child[1 .. n_child).
   A node that already carries a destination is skipped: it does not consume
   `selection.area` (position.rs:447-454 tests the field before the
   destination arm, and only the destination-less step reads it). */
static __attribute__((unused)) const AbilityEffect *choice_next_position_change(const AbilityEffect *cont,
                                                         int from)
{
    if (!cont) return NULL;
    for (int j = from; j < cont->n_child; j++) {
        const AbilityEffect *c = cont->child[j];
        if (c && rb_effect_action_str(c) && rb_effect_action_type(c) == RB_ACTION_POSITION_CHANGE &&
            !(rb_effect_dest_str(c) && *rb_effect_dest_str(c)))
            return c;
    }
    if (from - 1 >= 0 && from - 1 < cont->n_child) {
        const AbilityEffect *mid = cont->child[from - 1];
        if (mid) {
            for (int k = 1; k < mid->n_child; k++) {
                const AbilityEffect *c = mid->child[k];
                if (c && rb_effect_action_str(c) && rb_effect_action_type(c) == RB_ACTION_POSITION_CHANGE &&
                    !(rb_effect_dest_str(c) && *rb_effect_dest_str(c)))
                    return c;
            }
        }
    }
    return NULL;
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

/* ===== choice.rs handle_* methods (mirror AbilityResolver handlers) =====
   Each handler resolves the selected index/string against the pending choice,
   applies the real engine mutation via rb_* helpers, records the chosen target
   when relevant, then clears the choice state and resumes the queue.

   Rule 9.6.3: an effect that says 「〜選び」/「〜選ぶ」 chooses its targets at
   resolution time, and 9.6.3.1 and its subrules fix how many must or may be
   chosen. Each handler below resolves one such choice. */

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
    if (getenv("RB_TRACE_CARD") && atoi(getenv("RB_TRACE_CARD")) == cid)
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

/* extra-flag reader with the same "true"/"1" spelling cost.c's eff_bool uses */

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

/* ── 「そうした場合」 gate (Rust choice.rs:307-321 `consume_deferred_gate`) ──
   Rust arms `in_flight.deferred_conditional_gate` when a parent-CONDITIONAL
   sequential pauses on a step that carries no condition of its own — the
   `conditional && !action.condition.is_none()==false && condition_failed==None
   && !is_opponent_action` test at compound/pause.rs:50-60, which compound.c:513
   already evaluates for the same tree — and on the next answer it DROPS the
   entry's parked tail when that answer selected nothing
   (choice.rs:312-320: `if indices.is_empty() { pending_actions.clear() }`).

   百生吟子 (PL!HS-PR-035-PR) is that shape: a `conditional` sequential whose
   optional first step is 「相手の控え室にあるメンバーカードを3枚選び、相手の
   デッキの下に好きな順番で置いてもよい。そうした場合、…ウェイトにする」.
   Declining the optional step must drop the WHOLE tail, not just the
   placement; the 「そうした場合」 rest is gated on the placement, so running it
   after a decline rests a member for nothing.

   The C cannot carry the arm across frames: `RbAbilityResolver` (choice.c:49)
   is memset to 0 at every entry point, and compound.c's
   `g_deferred_conditional_gate` is file-static and never read by anybody. The
   arm is therefore re-derived from the state the resume still holds:
     * the parked parent is a CONDITIONAL `sequential`  (pause.rs:54 `conditional`),
     * the prompt is the optional step's own allow_skip 「〜てもよい」 prompt,
     * the answer named no card at all                      (choice.rs:315).

   A SelectCard SKIP is NOT excluded, and the note that used to say so was
   wrong: it cited `handle_general_skip (result_handlers.rs:225-227)` and there
   is no `result_handlers.rs` in the tree. build_choice_result
   (turn/actions/mod.rs:1078-1087) turns EVERY SelectCard answer into
   `CardSelected { indices }` and never into `ChoiceResult::Skip`, so a declined
   optional SelectCard still reaches consume_deferred_gate (choice.rs:1048,
   inside handle_select_card). What decides the arm is `indices.is_empty()` —
   the same "no index" signal as this C's `was_skip` — which the
   `n_indices > 0` test above already reads. `ch->allow_skip` is what keeps a
   MANDATORY empty SelectCard out, matching the `decline` rule derived at
   :5061-5062. See the note on the call site for the measurement. */
/* Is the deferred そうした場合 gate ARMED for this answer, ignoring the answer
   itself? This is Rust's `in_flight.deferred_conditional_gate == true`. */
static int choice_deferred_gate_armed(GameState *g, const RbChoice *ch, const AbilityEffect *cont)
{
    (void)cont;
    if (!g || !ch) return 0;
    if (!ch->allow_skip) return 0;              /* the arm is raised by an optional step */
    /* R5: Rust in_flight.deferred_conditional_gate lives in RbResolverState.in_flight. */
    RbResolverState *r = rb_cur_resolver(g);
    return (r && r->in_flight.deferred_conditional_gate) ? 1 : 0;
}

/* Consume the deferred gate exactly as Rust does (choice/mod.rs:375-389):
   `if in_flight.deferred_conditional_gate { in_flight.deferred_conditional_gate
   = false; if indices.is_empty() { pending_actions.clear() } }`. The FIRST
   answer disarms the arm whatever it was; only an EMPTY answer on that first
   consumption drops the remaining actions. Returns 1 when the tail must be
   dropped. */
int choice_deferred_conditional_gate(GameState *g, const RbChoice *ch,
                                            const AbilityEffect *cont, int n_indices)
{
    if (!choice_deferred_gate_armed(g, ch, cont)) return 0;
    /* Rust consumes the arm on the FIRST answer whether or not it is empty
       (choice/mod.rs:381). */
    { RbResolverState *r = rb_cur_resolver(g); if (r) r->in_flight.deferred_conditional_gate = 0; }
    int cur = g ? g->queue.cur : -1;
    RbQueueEntry *e = (g && cur >= 0 && cur < g->queue.n_entries)
                          ? &g->queue.entries[cur] : NULL;
    if (e) {
        /* Already disarmed by an earlier answer of this resolution (the
           any-number re-prompt case): a later empty answer must not drop. */
        if (e->deferred_gate_consumed) return 0;
        e->deferred_gate_consumed = 1;
    }
    return n_indices == 0;                     /* choice.rs:315 — only an EMPTY answer */
}

int choice_declined_cost_stop(GameState *g, const RbChoice *ch)
{
    if (!g) return 0;
    if (choice_is_committed_cost_reprompt(ch)) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        /* choice.rs:985-1034 only treats a SelectCard answer as a COST answer
           while `!effect_started && gs.entry_cost().is_some()`: the effect cannot
           run before its cost resolves, so a skip that clears both is a cost
           refusal, and a skip taken after effect_started belongs to the effect. */
        if (e->card_id >= 0 && e->effect_started) return 0;
        /* Already paid into THIS energy any-number cost: the re-prompt stamps
           optional_cost_result = Some(true) on every payment (choice.c energy
           arm; payment.rs:403-405). An empty answer after that is the "done"
           answer, not a refusal -- Rust routes it to handle_any_number_skip,
           which only clears and resumes and never rewrites the verdict
           (result_handlers.rs:68-73). Overwriting it with Some(false) here ran
           the post-cost skip gate and dropped the ability's own effect
           (measured: natsumi_sunshine paid 8 of 8 and its modify_score never
           executed). Restricted to the ENERGY re-prompt: a hand-discard cost
           that was partially paid still refuses the rest on a skip
           (payment.rs:189-198 handles that case through n_resolution_moved). */
        if (e->optional_cost_result == 1 && ch && !strcmp(ch->zone, "energy"))
            return 0;
    }
    char act[48]; act[0] = '\0';
    if (!rb_queue_cost_action_for_choice(g, ch, act, sizeof(act), NULL)) return 0;
    /* payment.rs:189-198 -- an EMPTY answer to a cost re-ask AFTER cards were
       already moved for this cost is not a refusal: Rust marks the cost paid and
       records optional_cost_result = Some(true), so the effect still runs.
       Y3: discard one named copy, decline the rest, blade is granted. */
    if (rb_resolver_moved_count(g) > 0) {
        if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
            RbQueueEntry *e = &g->queue.entries[cur];
            e->cost_paid = 1;
            e->optional_cost_result = 1;
        }
        g->queue.last_optional_cost_result = 1;   /* paid */
        return 0;
    }
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        /* choice.rs:728-733: handle_hand_cost_payment records the refusal on
           the entry as cost_paid = true / optional_cost_result = false.
           NOT gated on card_id: an INLINE resolution (the 登場/起動 wrapper
           runs the cost with no entry card) still has an entry, and a
           conditional_on_optional step reads this latch back to pick its
           branch. Measured: Yoshiko PL!S-pb1-006-R's opponent discard skipped
           with the latch unwritten, so 「そうしなかった場合…ブレードを4つ得る」
           never ran (parity_target_player e2/e3/e5). */
        e->cost_paid = 1;
        e->optional_cost_result = 0;
        e->effect_started = 1;   /* gates.rs:210 -- the gate's stop marker */
    }
    /* Inline-path fallback latch (see RbAbilityQueue.last_optional_cost_result). */
    g->queue.last_optional_cost_result = 2;   /* declined */
    return 1;
}

/* ── Type helpers moved to src/ability/types.c (types.rs owner) ── */



/* ---- ported choice.rs functions ---- */
