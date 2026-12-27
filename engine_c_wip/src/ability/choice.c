/* ===== AUTO-ASSEMBLED from choice.rs port fragments ===== */
#include "rabuka.h"
#include <string.h>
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

typedef struct RbAbilityResolver {
    GameState *gs;
    int actor;
    int host_cid;
    RbChoice pending_choice;
    int choice_card_no;
    int conditional_choice;
    int entry_choice_card_no;
    AbilityEffect *current_effect;
    AbilityEffect *entry_effect;
    void *exec_ctx;
    void *execution_context;
    int formation_plan[RB_STAGE_SIZE];
    int n_formation_plan;
    int selected_area;
    int selected_cards[RB_MAX_RECENTLY_MOVED];
    int n_selected_cards;
    int moved_cards[RB_MAX_RECENTLY_MOVED];
    int n_moved_cards;
    int activating_card;
    int sub_choice_created;
    int has_pending_choice;
    int has_pending_reprompt;
    int has_pending_reprompt_choice;
    int spawn_target;
    int spawn_target_set;
    /* Every index of the current answer (Rust's SelectionContext.indices is the
       WHOLE Vec; the C dispatcher also keeps a single first-index string for the
       legacy arms). A multi-card reveal answer needs all of them
       (choice.rs:1520-1531 reads ctx.indices), not just indices[0]. */
    int answer_indices[RB_MAX_CC_CARDS];
    int n_answer_indices;
} RbAbilityResolver;
typedef RbAbilityResolver RbResolver;
typedef RbAbilityResolver AbilityResolver;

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
static int choice_master_seat(const GameState *g, int fallback) {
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
static int choice_pending_seat(const GameState *g, int fallback) {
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
static int choice_card_matches_group_csv(int card_id, const char *group_csv)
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
static int choice_discard_pick_legal(const RbChoice *ch, int cid);
static int choice_effect_uses_selected_cards(const AbilityEffect *e);

/* Defined far below next to the single-index `stage` arm of
 * rb_resolver_handle_select_card (choice.c:2948), and needed by the stage arm of
 * choice_handle_multi_indices as well: over the WHOLE answer both arms read a
 * member through the same slot table, filter and publish helper. */
static void stage_build_filtered_slots(GameState *g, int pl);
static int  stage_choice_accepts(const GameState *g, int cid);
static int  stage_publish_selected(GameState *g, int cid);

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
static int choice_prompt_cost_limit(const RbChoice *ch)
{
    if (!ch) return -1;
    if (ch->cost_limit > 0 || ch->cost_limit_op[0]) return ch->cost_limit;
    return -1;
}
static int choice_prompt_cost_total(const RbChoice *ch)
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
static int choice_characters_arg(const RbChoice *ch, const char **names, int max) {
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
    const char *destination = g->queue.resume_move_destination[0]
                                ? g->queue.resume_move_destination : "hand";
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
    g->queue.resume_actor = target;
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

typedef struct RbSelectionContext {
    int indices[RB_MAX_ZONE]; int n;
    int filtered_indices[RB_MAX_ZONE]; int n_filtered;
    int has_filtered;
    char card_type[32];
    int count;
    int allow_skip;
    int cost_limit; int has_cost_limit;
    char cost_limit_op[8];
    int cost_total; int has_cost_total;
    char cost_total_op[8];
    char group[32];
    char characters[8][32]; int n_characters;
    int is_select_action;
    char target_player_id[16];
    char destination[32];
    int discard_remaining; int has_discard_remaining;
    int blind;
    int is_reveal;
} RbSelectionContext;
typedef struct RbExecutionContext { int kind; int step; char destination[32]; } RbExecutionContext;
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
static void publish_selected_cards(RbAbilityResolver *self)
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
            int rw_host = gs->queue.resume_host;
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
    int source = g->queue.resume_host >= 0 ? g->queue.resume_host : rb_resolver_source_card_id(g);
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
static int choice_area_index_from_answer(const char *sel)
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
static void choice_apply_position_destination(GameState *g, int actor,
                                              int host_cid, int dst_idx)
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
static void choice_store_area_select(RbAbilityResolver *self, GameState *g,
                                     const char *sel)
{
    if (!g) return;
    int pl = choice_pending_seat(g, 0);
    int activating = g->queue.resume_host;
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
static int rb_choice_send_to_dst(GameState *g, int pl, int cid, const char *dst) {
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
static int choice_cost_flag(const AbilityEffect *e, const char *key, int dflt)
{
    const char *v = rb_effect_extra(e, key);
    if (!v || !*v) return dflt;
    return !strcmp(v, "true") || !strcmp(v, "1");
}

/* The committed hand-cost re-prompt is identified by the typed ChoiceRoute
   the producer stamps (RB_ROUTE_OPTIONAL_COST, the same route cost.c uses
   for its pay/skip and energy-cost prompts), not by sniffing the English
   description text. */

/* Does this cost node produce EXACTLY the hand SelectCard prompt `ch`?
   Mirrors the arm selection of pay_cost_move_cards (cost.c:450-676): a
   hand-sourced move_cards cost that is not a whole-hand discard, not a
   same-unit cost and not a bare self-discard opens
   SelectCard{zone:"hand", count: any_number ? 0 : count,
              allow_skip: is_optional || any_number}. `is_activation` is 0 on
   every path this fallback is consulted from, so the C's is_activation
   exclusion (cost.c:601) cannot apply. Sequential costs carry the hand leg as
   a child, so the search recurses exactly like Rust's own cost tree walk. */
static const AbilityEffect *choice_cost_hand_prompt_node(const AbilityEffect *c,
                                                         const RbChoice *ch,
                                                         int depth)
{
    if (!c || !ch || depth > 8) return NULL;
    for (int i = 0; i < c->n_child; i++) {
        const AbilityEffect *m =
            choice_cost_hand_prompt_node(c->child[i], ch, depth + 1);
        if (m) return m;
    }
    if (!rb_effect_source_str(c) || strcmp(rb_effect_source_str(c), "hand") != 0) return NULL;
    if (choice_cost_flag(c, "same_unit_name", 0)) return NULL;
    if (choice_cost_flag(c, "all", 0)) return NULL;
    int any_number = choice_cost_flag(c, "any_number", 0);
    int count = c->count > 0 ? c->count : 1;
    int skippable = (c->is_optional || any_number) ? 1 : 0;
    /* the prompt the cost opens for its first answer */
    if (ch->count == (any_number ? 0 : count) && ch->allow_skip == skippable) return c;
    /* the fixed-count re-prompt for the cards still owed (choice.rs:738-777
       reprompt_hand_cost, Rule 9.4.2.3: "no bail-out once committed", so it is
       never skippable whatever the cost's own optional-ness). It carries the
       REMAINDER, not the cost's own count, and the shared tag is what keeps an
       effect-level hand prompt with a coincidentally smaller count out. */
    if (!any_number && ch->allow_skip == 0 &&
        ch->count > 0 && ch->count <= count &&
        ch->route == RB_ROUTE_OPTIONAL_COST)
        return c;
    return NULL;
}

static int choice_cost_opens_hand_prompt(const AbilityEffect *c, const RbChoice *ch, int depth)
{
    return choice_cost_hand_prompt_node(c, ch, depth) != NULL;
}

/* ── The pay/skip gate is answered by OPTION INDEX, not by skipping ─────────
   Rust builds the prompt with emit_pay_skip_gate (resolver.rs:201-225):
   `Choice::SelectTarget { target: PAY_SKIP_TARGET, allow_skip, options }` —
   a two-option yes/no question. The answer is then read as a STRING by the
   handler, never as a sentinel:
     cost/handlers.rs:1373  `if selected == "skip_optional_cost" || selected == "0"`
     cost/handlers.rs:1641  `accepted = selected != "skip_optional_cost" && selected != "0"`
     choice.rs:3515         `let chose_yes = selected == "1" || selected == "yes"`
   so the NO option and an explicit skip are the same refusal, and the YES
   option is any other answer. A pay/skip prompt therefore has NO way to be
   "unanswered" that means "paid".

   The C reached the same verdict from the answer's INDEX NEGATIVITY
   (`was_skip = selected_idx < 0`), which reads option 0 — the printed 「no」 —
   as a payment. The prompt's target is the discriminator that is actually
   present in the C, and it is the same string the C's own pay/skip route at
   the top of this file already matches on. "draw:skip" is the C-only spelling
   draw.c:525 gives the same gate on the optional-draw path. */
static int choice_is_pay_skip_prompt(const RbChoice *ch)
{
    if (!ch || ch->kind != RB_CHOICE_SELECT_TARGET) return 0;
    const char *t = ch->target;
    if (!t[0]) return 0;
    return !strcmp(t, RB_PAY_SKIP_TARGET) ||
           strstr(t, "pay_optional") != NULL ||
           strstr(t, "skip_optional") != NULL ||
           strstr(t, "draw:skip") != NULL;
}

/* The ANSWER SHAPE of a pay/skip gate, per the three Rust lines above.
   Returns 1 = the optional action was PAID, 0 = it was DECLINED, and
   -1 = this prompt is not a pay/skip gate at all (caller keeps its own
   skip/pay reading). */
static int choice_pay_skip_answer(const RbChoice *ch, int selected_idx)
{
    if (!choice_is_pay_skip_prompt(ch)) return -1;
    /* No option picked == the 「skip」 answer == a refusal
       (cost/handlers.rs:1373 `selected == "skip_optional_cost"`). */
    if (selected_idx < 0) return 0;
    /* Option 0 is the printed 「no」: `selected == "0"`. Every other option
       is an acceptance, whatever its index (handlers.rs:1641 only rejects
       the literal "0" / "skip_optional_cost"). */
    return selected_idx == 0 ? 0 : 1;
}

/* ── POST_COST_GATE stop: drop the commands the ability had parked ──────────
   gates.rs:195-213 `optional_cost_skip_gate` stops resolution the moment the
   entry records `optional_cost_result == Some(false)`, so
   `run_ability_effect` (engine.rs:267-286) is never reached AND the
   remaining commands of that resolution are never resumed — in Rust they are
the entry's OWN `pending_actions` (queue.rs:532-536 `set_pending_actions`
    stores an owned Vec), which the stop simply leaves in place.

   The C parks the same remaining commands as raw pointers on the queue
   (queue.resume_parent / resume_child for the sibling effects, queue.deferred
   for the effect the producer published), so "never resumed" has to be spelled
   as "cleared": leaving them set would let a LATER prompt on the same queue
   run the abandoned ability's tail. Only ever called once the answer is known
   to be a refusal, so a NON-cost skip — which legitimately needs its
   continuation — is untouched. */
static void choice_stop_decline_drop_continuation(GameState *g)
{
    if (!g) return;
    g->queue.deferred = NULL;
    /* Rust skip_optional_cost (handlers.rs:2184) `entry.pending_actions.clear()`:
       now that sequential/wrapper tails live ONLY in entry.pending_actions (the
       raw resume_parent slot is deleted), the stop must clear those owned
       clones or choice_resume_tail's single-runner drain would replay them. */
    for (int pass = 0; pass < 2; pass++) {
        int idx = (pass == 0) ? g->queue.cur : g->queue.choice_entry;
        if (idx >= 0 && idx < g->queue.n_entries) {
            RbQueueEntry *e = &g->queue.entries[idx];
            for (int k = 0; k < e->pending_actions_n; k++) {
                rb_effect_free(e->pending_actions[k]);
                e->pending_actions[k] = NULL;
            }
            e->pending_actions_n = 0;
        }
    }
}

/* Record a pay/skip DECLINE on the ability's queue entry, exactly as
   cost/handlers.rs:1373-1392 does, and answer the question the C's
   choice_declined_cost_stop cannot: that helper deliberately refuses a
   SelectCard answer once `effect_started` is set (choice.rs:985-1034 only
   treats a SelectCard as a COST answer before the effect runs), but a
   SelectTarget pay/skip gate is the effect's OWN gate and is read by
   optional_cost_skip_gate with no such condition — gates.rs:200-203 tests
   only `optional_cost_result == Some(false)`. */
static void choice_record_pay_skip_decline(GameState *g)
{
    if (!g) return;
    int cur = g->queue.cur;
    if (cur < 0 || cur >= g->queue.n_entries) return;
    RbQueueEntry *e = &g->queue.entries[cur];
    if (e->card_id < 0) return;
    e->cost_paid = 1;              /* handlers.rs:1377 */
    e->optional_cost_result = 0;   /* handlers.rs:1386 — the gate's input */
    e->effect_started = 1;         /* gates.rs:206-207 — the gate's stop marker */
    /* handlers.rs:1390 `entry.pending_actions.clear()`: the alternative_effect
       branch there is the 「unless you pay」 shape, which has no C counterpart
       on this path, so dropping the parked continuation is the whole of it. */
    choice_stop_decline_drop_continuation(g);
}

/* Rust reacher (engine/src/turn/triggers.rs:119-129) hands the 登場 trigger to
   trigger_auto_ability, which pushes a queue entry — so on the Rust side
   gs.entry_cost() (core/game_state/abilities.rs:2295) ALWAYS has an entry and
   handle_select_card can route on `gs.entry_cost().is_some() && !effect_started`
   (choice.rs:985-1034). The C port's inline 登場 loop (engine.c:1100-1150)
   deliberately resolves the debut ability WITHOUT pushing one, so entry_cost()
   has nothing to read there and the pick fell through to the generic
   hand-SELECTION arm: the cost card was never moved to the waitroom.

   Reconstruct the entry the loop skipped. The loop publishes the ability's
   EFFECT as the choice's continuation and the card as g->queue.resume_host
   (engine.c:1118-1121), so the ability being resolved is the 登場/バトンタッチ
   ability of resume_host — the same ability index the reacher would have
   queued. Require that the pending choice is a hand SelectCard that this
   ability's COST opened, so the ability's own EFFECT-level hand prompt on the
   same card is never mistaken for the cost. */
static int choice_debut_cost_action(GameState *g, const RbChoice *ch, char *out_act, int outlen)
{
    int host = g->queue.resume_host;
    if (host < 0 || !ch) return 0;
    if (ch->kind != RB_CHOICE_SELECT_CARD) return 0;
    if (!ch->zone[0] || strcmp(ch->zone, "hand") != 0) return 0;
    int n = rb_card_num_abilities((uint32_t)host);
    for (int i = 0; i < n; i++) {
        Ability ab;
        if (!rb_decode_card_ability((uint32_t)host, i, &ab)) continue;
        int is_debut = ab.triggers && (strstr(ab.triggers, "登場") ||
                                       strstr(ab.triggers, "バトンタッチ"));
        if (is_debut && ab.cost && choice_cost_opens_hand_prompt(ab.cost, ch, 0)) {
            if (out_act && outlen > 0) {
                const char *a = rb_effect_action_str(ab.cost) ? rb_effect_action_str(ab.cost) : "";
                strncpy(out_act, a, outlen - 1); out_act[outlen - 1] = '\0';
            }
            rb_free_ability(&ab);
            return 1;
        }
        rb_free_ability(&ab);
    }
    return 0;
}

/* The hand-cost DESTINATION, read from the cost node itself.
   Rust: payment.rs:24-33 discard_hand_cost_selection --
       let dest_zone = ZoneId::from_str(destination.unwrap_or("discard"))...
   The C hardcoded "waitroom" at both hand-cost answer sites, so
   PL!S-cl1-006-CL's 「手札を1枚デッキの一番下に置いてもよい」 still removed the
   card from the hand but paid it into the 控え室 instead of the deck bottom.
   Resolved from the same two places the cost ACTION lookup covers: the queued
   entry's own cost, then the inline 登場 resolution's reconstructed ability
   (choice_debut_cost_action). Default 控え室 == C "waitroom". */
static void choice_hand_cost_destination(GameState *g, const RbChoice *ch,
                                         char *out, int outlen)
{
    if (!out || outlen <= 0) return;
    out[0] = '\0';
    if (!g || !ch) goto dflt;
    {
        int cur = g->queue.cur;
        if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
            RbQueueEntry *e = &g->queue.entries[cur];
            if (e->card_id >= 0) {
                Ability ab;
                if (rb_decode_card_ability((uint32_t)e->card_id, e->ability_idx, &ab)) {
                    const AbilityEffect *m = choice_cost_hand_prompt_node(ab.cost, ch, 0);
                    if (m) {
                        const char *d = (rb_effect_dest_str(m) && rb_effect_dest_str(m)[0])
                                            ? rb_effect_dest_str(m) : "waitroom";
                        strncpy(out, d, (size_t)outlen - 1);
                        out[outlen - 1] = '\0';
                    }
                    rb_free_ability(&ab);
                }
            }
        }
    }
    if (!out[0] && g->queue.resume_host >= 0) {
        int host = g->queue.resume_host;
        int n = rb_card_num_abilities((uint32_t)host);
        for (int i = 0; i < n && !out[0]; i++) {
            Ability ab;
            if (!rb_decode_card_ability((uint32_t)host, i, &ab)) continue;
            int is_debut = ab.triggers && (strstr(ab.triggers, "登場") ||
                                           strstr(ab.triggers, "バトンタッチ"));
            if (is_debut && ab.cost) {
                const AbilityEffect *m = choice_cost_hand_prompt_node(ab.cost, ch, 0);
                if (m) {
                    const char *d = (rb_effect_dest_str(m) && rb_effect_dest_str(m)[0])
                                        ? rb_effect_dest_str(m) : "waitroom";
                    strncpy(out, d, (size_t)outlen - 1);
                    out[outlen - 1] = '\0';
                }
            }
            rb_free_ability(&ab);
        }
    }
dflt:
    if (!out[0]) {
        strncpy(out, "waitroom", (size_t)outlen - 1);
        out[outlen - 1] = '\0';
    }
}

/* Mirror Rust GameState::entry_cost() — the cost AbilityEffect of the ability
    currently being resolved (queue.entries[cur]). Copies the cost action into
    out_act (e.g. "discard"/"reveal"/"pay_energy") and returns 1 if a cost exists.
    `ch` is the choice being answered; it is the current pending choice except
    in the resume epilogue, which answers it after rb_clear_pending_choice.
    *out_from_debut reports the reconstructed (no queue entry) resolution. */
static int rb_queue_cost_action_for_choice(GameState *g, const RbChoice *ch,
                                           char *out_act, int outlen,
                                           int *out_from_debut)
{
    if (out_act && outlen > 0) out_act[0] = '\0';
    if (out_from_debut) *out_from_debut = 0;
    if (!g) return 0;
    int cur = g->queue.cur;
    if (cur >= 0 && cur < RB_QUEUE_DEPTH) {
        RbQueueEntry *e = &g->queue.entries[cur];
        if (e->card_id >= 0) {
            Ability ab;
            if (rb_decode_card_ability((uint32_t)e->card_id, e->ability_idx, &ab)) {
                int has = (ab.cost != NULL);
                if (has && out_act && outlen > 0) {
                    const char *a = rb_effect_action_str(ab.cost) ? rb_effect_action_str(ab.cost) : "";
                    strncpy(out_act, a, outlen - 1); out_act[outlen - 1] = '\0';
                }
                /* DEFECT (alias class). This decodes the WHOLE card ability
                 * only to read `ab.cost->action` into out_act (copied by
                 * strncpy above, so out_act is already safe), then frees it --
                 * while `g->queue.resume_parent` can still point INTO
                 * ab.effect. The alias probe measures this exact free
                 * (FREED_VIA=rb_free_ability.effect) firing on slot
                 * queue.resume_parent, slot_value == freed_root, in
                 * parity_integration_extra and parity_cost_and_effect.

                 * THE FIX is the landed deferral protocol, not an owning
                 * clone: hand the decoded pair to g->activation_keepalive while
                 * a prompt is open and let the existing drains release it
                 * (choice.c release site on the !rb_has_pending_choice arm;
                 * engine.c teardown when no prompt is left). Same shape as
                 * ability_queue.c's drain and pca_resolve_entry. The
                 * `!activation_keepalive_valid` guard keeps the single-owner
                 * contract: when the slot is already taken the tree is left
                 * detached rather than double-owned. */
                if (rb_has_pending_choice(g) && !g->activation_keepalive_valid) {
                    g->activation_keepalive = ab;
                    g->activation_keepalive_valid = 1;
                    memset(&ab, 0, sizeof(ab));   /* transfer was total */
                }
                rb_free_ability(&ab);   /* frees nothing when transferred */
                if (has) return 1;
            }
        }
    }
    int from_debut = choice_debut_cost_action(g, ch, out_act, outlen);
    if (out_from_debut) *out_from_debut = from_debut;
    return from_debut;
}

static int rb_queue_current_cost_action(GameState *g, char *out_act, int outlen)
{
    return rb_queue_cost_action_for_choice(g, g && g->queue.has_pending ? &g->queue.pending : NULL,
                                          out_act, outlen, NULL);
}

/* helper: build a reprompt SelectCard pending choice (mirrors Rust build_reprompt) */
static void choice_build_reprompt(GameState *g, int actor, const char *zone, int remaining,
                                   const char *en, const char *ja, int allow_skip,
                                   const int *filtered, int n_filtered) {
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
    if (!ch_heap) return;
#define ch (*ch_heap)
#else
    RbChoice ch;
#endif
    memset(&ch, 0, sizeof(ch));
    ch.kind = RB_CHOICE_SELECT_CARD;
    strncpy(ch.zone, zone ? zone : "hand", sizeof(ch.zone)-1);
    ch.count = remaining > 0 ? remaining : 0;
    ch.allow_skip = allow_skip;
    /* The any_number cost cap is prompt-carried (RbChoice.max_count): a
       re-prompt must keep it or the next answer loses the cap and re-asks
       forever (payment.rs:311-316). */
    ch.max_count = g->queue.pending.max_count;
    strncpy(ch.description, en ? en : "", sizeof(ch.description)-1);
    ch.route = RB_ROUTE_SELECT_CARDS;
    /* Rust build_reprompt (choice.rs:1168-1190) passes the caller's `fi` — the
       still-legal candidate indices — straight into Choice.filtered_indices, and
       map_choice_index (choice.rs:840-843) resolves an answer through it.
       Dropping it, as this used to with `(void)filtered`, re-offers the whole
       zone on the re-prompt: a card the filter already rejected, or one already
       picked on an earlier round, is offered again and answered again, which is
       an any_number loop that never terminates. */
    if (filtered && n_filtered > 0) {
        int n = n_filtered > RB_MAX_ZONE ? RB_MAX_ZONE : n_filtered;
        for (int i = 0; i < n; i++) ch.filtered_indices[i] = filtered[i];
        ch.n_filtered_indices = n;
    }
    (void)ja;
    ch.actor = actor;
    g->queue.pending = ch;
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
}

static int map_choice_index(const RbChoice *choice, int index)
{
    if (!choice || index < 0) return index;
    if (choice->n_filtered_indices > 0 && index < choice->n_filtered_indices)
        return choice->filtered_indices[index];
    return index;
}

/* stage_discard.rs:121-159 -- the any_number re-prompt after an under-member
   pick. Once `idx` has been moved out of the under bag, the still-eligible
   remaining under indices are offered again ("Select more energy cards (or
   skip to finish)"), so an any-number prompt can move ALL of them. Without
   this a count==0 prompt moved exactly one card per answer and the rest were
   stranded (parity_under_member awakening_move_all_energy: 1 of 2 moved).
   Returns 1 when a re-prompt was issued (caller returns early, like Rust's
   Ok(true)); 0 when the selection is finished. */
static int under_member_reprompt(GameState *g, int actor)
{
    int gate = (g && g->queue.pending.count == 0 && g->queue.pending.allow_skip);
    if (!gate) {
        if (g) RB_DEBUG_LOG( "[UNDER_REPROMPT] declined count=%d allow_skip=%d\n",
                      g->queue.pending.count, g->queue.pending.allow_skip);
        return 0;
    }
    char ctype[sizeof(g->queue.pending.card_type)];
    strncpy(ctype, g->queue.pending.card_type, sizeof(ctype) - 1);
    ctype[sizeof(ctype) - 1] = '\0';
    char tgt[sizeof(g->queue.pending.target_player_id)];
    strncpy(tgt, g->queue.pending.target_player_id, sizeof(tgt) - 1);
    tgt[sizeof(tgt) - 1] = '\0';
    int remaining[RB_MAX_ZONE];
    int nr = 0, gi = 0;
    for (int i = 0; i < RB_STAGE_SIZE; i++)
        for (int j = 0; j < g->p[actor].under_cards[i].n; j++, gi++)
            if ((!ctype[0] || card_matches_card_type_filter(g->p[actor].under_cards[i].cards[j], ctype))
                && nr < RB_MAX_ZONE)
                remaining[nr++] = gi;
    if (nr == 0) return 0;
    choice_build_reprompt(g, actor, "under_member", 0,
                          "Select more energy cards (or skip to finish)",
                          "エネルギーカードをさらに選択（スキップで終了）", 1,
                          remaining, nr);
    /* Rust's re-prompt hard-codes card_type energy_card and carries tgt. */
    strncpy(g->queue.pending.card_type, "energy_card", sizeof(g->queue.pending.card_type) - 1);
    if (tgt[0])
        strncpy(g->queue.pending.target_player_id, tgt,
                sizeof(g->queue.pending.target_player_id) - 1);
    return 1;
}

/* ── choice_is_reveal_prompt — the reveal arm's gate (choice.rs:981) ────────
   Rust enters handle_reveal_selection from the Choice's OWN is_reveal flag
   (`if ctx.is_reveal && Zone::from_str(zone) == Some(Zone::Hand)`), and ctx
   is filled from the prompt the producer parked — see look.rs:272
   offer_reveal_choice `.is_reveal(true)`, mirrored by
   rb_effect_reveal (src/ability/effects/look.c:668) and by rb_look_and_select
   (look.c:938).  Re-deriving the fact from `strstr(target,"reveal")` /
   `strstr(zone,"reveal")` misses every one of those prompts: the reveal arm's
   prompt has zone="hand" and an empty target (the reveal-ness is not in the
   TEXT), so Umi's 登场 reveal over a hand wider than `count` silently took
   the hand-selection arm, never recorded the cards and never decremented the
   re-prompt count.

   Rule 4.11.2: the hand is a hidden zone -- only its owner may freely inspect
   it -- so a hand choice is a reveal only when the flag says the cards are
   being shown, never merely because the zone is the hand.

   The substring test survives only as choice_reveal_is_legacy_text, for the
   producers that still spell reveal semantics into target/zone. */
static int choice_is_reveal_prompt(const RbChoice *ch)
{
    if (!ch) return 0;
    const char *zone = (ch->zone[0]) ? ch->zone : "hand";
    return ch->is_reveal && !strcmp(zone, "hand");
}

/* Legacy fallback: a SelectCard that announces reveal-ness through its target
   or zone strings instead of the flag.  Audited producers of a SelectCard:
     * rb_effect_reveal        (look.c:663-671)   -> sets is_reveal  [FLAG]
     * rb_look_and_select      (look.c:911-938)   -> sets is_reveal  [FLAG],
       but its prompt is zone="looked_at", so choice.rs:981's Hand gate keeps
       it out of the reveal arm exactly as the substring test did.
     * cost reveal prompts     (cost.c:1097-1112) -> no flag; routed by
       is_cost_reveal (the entry's cost action), not by this test.
     * the reveal-cost re-prompts this file builds (handle_entry_cost_reveal)
       carry target="reveal" with no flag; nothing reaches them today, and the
       substring is what would keep them on the reveal path if it did.
     * a revealed_cards-zone prompt matches strstr(zone,"reveal"); the flag test
       deliberately does not capture it, and neither did Rust.
   The substring is therefore kept for the string-carrying prompts only, so the
   flag fix cannot reroute them. */
static int choice_reveal_is_legacy_text(const RbChoice *ch)
{
    if (!ch) return 0;
    const char *zone = ch->zone[0] ? ch->zone : "hand";
    const char *target = ch->target[0] ? ch->target : NULL;
    /* "revealed_cards" is NOT a reveal prompt: it is the normal SelectCard over
       the yell pool, answered by handle_select_card (Rust's reveal handler is
       gated to zone Hand). Treating it as one re-pushed the picked card into
       revealed_cards and never removed it (parity_score_per_card2 Q253 case 2:
       Kanan took the only revealed live, GALAXY still counted it). */
    return (target && strstr(target, "reveal")) ||
           (zone && strstr(zone, "reveal") && strcmp(zone, "revealed_cards") != 0);
}

/* ── SelectCard answered with MORE THAN ONE index ───────────────────────────
   Rust hands the WHOLE selection to the handler: result_handlers.rs:41-65
   copies `indices.to_vec()` into SelectionContext and choice.rs:1167 does
   `let mapped_indices = ctx.mfi(&ctx.indices)` — every named card travels
   through the same call. The C handlers take a single `const char *selected`
   holding one index, so an answer naming N>1 cards could only ever apply
   indices[0] and then re-prompt for the remainder: a SelectCard cost/effect
   with count N could not be completed in one answer.

   This is the faithful multi-index port of the two hand arms of Rust
   handle_select_card:
     * the hand-COST arm        choice.rs:1020-1034 -> handle_hand_cost_payment
     * the hand-SELECTION arm   choice.rs:1057-1059 -> handle_hand_selection
   Returns 1 when it consumed the answer, 0 when the pending choice is not one
   of those arms so the caller can fall back to the single-index handler. A
   return of -1 mirrors Rust's Err(..) ("No cards selected from hand for
   required selection"), which the callers also return verbatim. */
static int choice_handle_hand_indices(RbAbilityResolver *self, GameState *g,
                                      const RbChoice *ch,
                                      const int *indices, int n_indices)
{
    if (!self || !g || !ch || !indices || n_indices <= 0) return 0;
    const char *zone = ch->zone[0] ? ch->zone : "hand";
    if (strcmp(zone, "hand") != 0) return 0;
    /* Reveal arm (choice.rs:981-991) and the C6 keep-N-shuffle-under phase
       keep their own bookkeeping in the single-index handlers; not ported. */
    if (ch->is_reveal) return 0;
    if (ch->target[0] && strstr(ch->target, "reveal")) return 0;
    if (g->keep_shuffle_under_phase > 0) return 0;

    int actor = (ch->actor == 0 || ch->actor == 1) ? ch->actor
                                                   : choice_pending_seat(g, 0);
    int count = ch->count;
    int allow_skip = ch->allow_skip;
    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;
    char cost_act[48]; cost_act[0] = '\0';
    int has_cost = rb_queue_current_cost_action(g, cost_act, sizeof(cost_act));
    if (!effect_started && has_cost && !strcmp(cost_act, "reveal")) return 0;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
    if (!ids) return 0;
#else
    int ids[RB_MAX_ZONE];
#endif
    /* The hand the prompt is ABOUT. `saved_pending.target` names it ("opponent"
     * for PL!S-pb2-006-PP's 「相手は手札を2枚…」), and reading the ACTOR's hand
     * made every pick on an opponent's hand unmappable: n_picked stayed 0 and
     * the answer died as "required hand selection was empty".
     * Rule 4.11.2: the hand is a hidden zone -- only its owner may freely
     * inspect it -- so the seat the prompt names is the hand that is read. */
    int pick_pl = actor;
    if (ch->target[0] && !strcmp(ch->target, "opponent")) pick_pl = actor ^ 1;
    int n_ids = rb_zone_cards(g, pick_pl, "hand", ids, RB_MAX_ZONE);
    /* ctx.mfi already applied by the caller; drop out-of-range and duplicate
       positions the way Rust's `.get(idx)` / `moved_cards.push` pair does. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, picked, RB_MAX_ZONE);
    if (!picked) return 0;
#else
    int picked[RB_MAX_ZONE];
#endif
    int n_picked = 0;
    for (int i = 0; i < n_indices; i++) {
        /* The answer is a position in the OFFERED set. Rust resolves it with
           ctx.mfi before paying (payment.rs:172 -> choice/mod.rs:62-66:
           `filtered_indices.get(i)`), and the cost producer now ships that
           table (cost.c, pending->filtered_indices). Without the map a
           「手札の『μ's』のカードを1枚」 cost accepted any raw hand position. */
        int idx = map_choice_index(ch, indices[i]);
        if (idx < 0 || idx >= n_ids) continue;
        int dup = 0;
        for (int j = 0; j < n_picked; j++) if (picked[j] == idx) { dup = 1; break; }
        if (dup) continue;
        if (n_picked < RB_MAX_ZONE) picked[n_picked++] = idx;
    }

    /* ── hand COST payment (choice.rs:683-743) ── */
    if (!effect_started && has_cost) {
        if (n_picked > 0 && cur >= 0) g->queue.entries[cur].optional_cost_result = 1;
        /* payment.rs:24-33 -- the destination is the COST NODE's, defaulting
           to the 控え室 ("waitroom" in C's zone spelling). */
        char cost_dst[32];
        choice_hand_cost_destination(g, ch, cost_dst, sizeof cost_dst);
        /* choice.rs:603-611 discard_hand_cost_selection lifts the cards out of
           the hand with util::move_cards(Hand -> destination); rb_choice_send_to_dst
           only pushes the destination copy. Remove ALL picks ONCE, highest index
           first so the remaining positions stay valid. The old loop ran
           `for k = n_picked-1 down to i` INSIDE the per-i loop, so a 2-card cost
           removed 3 cards (k=1,0 then k=1 again). */
        for (int k = n_picked - 1; k >= 0; k--)
            if (picked[k] >= 0 && picked[k] < g->p[actor].hand.n)
                rb_hand_remove_card(&g->p[actor], picked[k]);
        for (int i = 0; i < n_picked; i++) {
            int cid = ids[picked[i]];
            rb_choice_send_to_dst(g, actor, cid, cost_dst);
            /* moved_cards only — see the single-index arm's note on why a cost
               pick never belongs in selected_cards. */
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
            /* Rust records every cost move: record_card_movement sets
               cards_moved_this_turn (movement views read it) and the resolver's
               Selection.moved_cards. The C wrote the resolver-local list only,
               so a card paid as a cost was invisible to moved_this_turn and to
               the "cost already partly paid" verdict (payment.rs:189-198). */
            rb_moved_this_turn_set(g, cid);
            rb_resolver_moved_push(g, cid);
        }
        /* payment.rs:193/:361 `set_recently_moved_batch(
           self.selection.moved_cards.clone(), Some("hand"))` - the cost's
           moves REPLACE the batch (the played card's hand->stage move must not
           count toward a following per-unit "discard" clause). */
        g->n_recently_moved = 0;
        for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++)
            g->recently_moved[g->n_recently_moved++] = self->moved_cards[i];
        g->mods.last_cost_discard_count = self->n_moved_cards;
        for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++)
            g->mods.last_cost_moved_card_ids[i] = self->moved_cards[i];
        g->mods.n_last_cost_moved_card_ids = self->n_moved_cards;
        if (n_picked == 0) {
            /* choice.rs:718-736 — nothing moved: the cost is either already
               satisfied (committed) or explicitly skippable. */
            if (self->n_moved_cards > 0 || allow_skip) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = self->n_moved_cards > 0 ? 1 : 0;
                }
            }
            rb_resolver_clear_choice_state_and_resume(self);
            return 1;
        }
        if (cur >= 0) g->queue.entries[cur].cost_paid = 1;
        /* Rule 9.4.2.3 — a fixed-count cost must be paid in full. */
        if (count > 0 && self->n_moved_cards < count) {
            int remaining = count - self->n_moved_cards;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 80);
            RB_TIGHT_HEAP_ARRAY(char, ja, 80);
            if (!en || !ja) return 1;
#else
            char en[80]; char ja[80];
#endif
            snprintf(en, 80, "Select %d more card(s) from hand for cost", remaining);
            snprintf(ja, 80, "コストとして手札からさらに%d枚選択", remaining);
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0, NULL, 0);
            g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
            return 1;
        }
        if (count == 0 && allow_skip && g->p[actor].hand.n > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 80);
            RB_TIGHT_HEAP_ARRAY(char, ja, 80);
            if (!en || !ja) return 1;
#else
            char en[80]; char ja[80];
#endif
            snprintf(en, 80, "Select more card(s) from hand for cost (or skip to finish)");
            snprintf(ja, 80, "コストとして手札からさらに選択（スキップで終了）");
            choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, NULL, 0);
            return 1;
        }
        rb_pay_deferred_costs(g, actor, NULL);
        rb_resolver_clear_choice_state_and_resume(self);
        return 1;
    }

    /* ── hand SELECTION (choice.rs:1289-1502) ── */
    /* Rule 9.6.3.1: when a number to choose is specified, that many must be
       chosen when possible -- a mandatory prompt answered with nothing is an
       error (Rust's Err), not a zero-card selection. */
    if (n_picked == 0 && !allow_skip && count > 0) return -1;
    if (n_picked > 0 || allow_skip) {
        if (n_picked > 0 && count > 0 && n_picked < count) {
            /* Partial answer: record the picks and re-offer for the rest
               (choice.rs:1290-1368). Rule 9.6.3.1: the remainder is still
               owed, so the prompt is re-offered rather than finalized. */
            for (int i = 0; i < n_picked; i++) {
                int cid = ids[picked[i]];
                int exists = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { exists = 1; break; }
                if (!exists && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cid;
            }
            int remaining = count - n_picked;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 80);
            RB_TIGHT_HEAP_ARRAY(char, ja, 80);
            if (!en || !ja) return 1;
#else
            char en[80]; char ja[80];
#endif
            snprintf(en, 80, "Select %d more card(s) from hand", remaining);
            snprintf(ja, 80, "手札からさらに%d枚選択", remaining);
            /* choice.rs:1334-1347 `fi`: the candidates are the hand positions NOT
               already picked on earlier rounds, or the same card is offered and
               picked twice. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, avail, RB_MAX_ZONE);
            if (!avail) return 1;
#else
            int avail[RB_MAX_ZONE];
#endif
            int avail_n = 0;
            for (int i = 0; i < n_ids; i++) {
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == ids[i]) { dup = 1; break; }
                if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
            }
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0, avail, avail_n);
            return 1;
        }
        if (n_picked > 0 && count == 0 && allow_skip) {
            /* any_number batch: apply it, then re-offer with skip
               (choice.rs:1369-1430). */
            const char *ch_chars[16]; int n_ch_chars = choice_characters_arg(ch, ch_chars, 16);
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", picked, n_picked,
                ch->card_type[0] ? ch->card_type : NULL, choice_prompt_cost_limit(ch),
                ch->cost_limit_op[0] ? ch->cost_limit_op : NULL, choice_prompt_cost_total(ch),
                ch->cost_total_op[0] ? ch->cost_total_op : NULL,
                ch->filter_group[0] ? ch->filter_group : NULL,
                n_ch_chars ? ch_chars : NULL, n_ch_chars,
                ch->target_player_id[0] ? ch->target_player_id : NULL);
            if (rb_has_pending_choice(g)) return 1;   /* a sub-choice took over */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 96);
            RB_TIGHT_HEAP_ARRAY(char, ja, 96);
            if (!en || !ja) return 1;
#else
            char en[96]; char ja[96];
#endif
            snprintf(en, 96, "Select more card(s) from hand (or skip to finish)");
            snprintf(ja, 96, "手札からさらに選択（スキップで終了）");
            /* select_card.rs:1409-1420 `fi`: the still-legal positions in the
               POST-MOVE hand, not the pre-move `ids[]` snapshot. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, avail, RB_MAX_ZONE);
            if (!avail) return 1;
#else
            int avail[RB_MAX_ZONE];
#endif
            int avail_n = 0;
            int now_n = rb_zone_cards(g, pick_pl, "hand", ids, RB_MAX_ZONE);
            for (int i = 0; i < now_n; i++) {
                int cid = ids[i];
                if (!choice_discard_pick_legal(ch, cid)) continue;
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { dup = 1; break; }
                if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
            }
            choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, avail, avail_n);
            return 1;
        }
        if (n_picked > 0) {
            /* Complete answer (choice.rs:1431-1486): Rust executes the
               selection through execute_selected_cards_from_zone, which is
               where the zone move happens, then drops selected_cards unless
               the effect consumes them. */
            const char *ch_chars[16]; int n_ch_chars = choice_characters_arg(ch, ch_chars, 16);
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", picked, n_picked,
                ch->card_type[0] ? ch->card_type : NULL, choice_prompt_cost_limit(ch),
                ch->cost_limit_op[0] ? ch->cost_limit_op : NULL, choice_prompt_cost_total(ch),
                ch->cost_total_op[0] ? ch->cost_total_op : NULL,
                ch->filter_group[0] ? ch->filter_group : NULL,
                n_ch_chars ? ch_chars : NULL, n_ch_chars,
                ch->target_player_id[0] ? ch->target_player_id : NULL);
            self->n_selected_cards = 0;
        }
    }
    if (allow_skip) {
        int cur2 = g->queue.cur;
        if (cur2 >= 0 && cur2 < g->queue.n_entries) {
            g->queue.entries[cur2].optional_cost_result =
                (n_picked > 0 || self->n_moved_cards > 0) ? 1 : 0;
            if (n_picked == 0 && count > 0 && self->n_moved_cards == 0) {
                int is_opp = (ch->target_player_id[0] &&
                              strstr(ch->target_player_id, "opponent"));
                if (!is_opp) rb_queue_take_pending_actions(g);
            }
        }
    }
    rb_resolver_handle_selection_epilogue(self, g);
    return 1;
}

/* The multi-index core of handle_discard_selection (defined far below, next to
   its single-index wrapper). Declared here because the multi-index dispatcher
   below reaches it. */
/* Defined further down, next to the discard-selection arm that serves them. */
static void choice_discard_selection_indices(RbAbilityResolver *self, GameState *g,
                                            const int *sel, int n_sel);

/* ── Resolve a whole answer to card IDs, in ONE pass over the zone ──────────
   Rust collects the card for every index of `mapped_indices` BEFORE it mutates
   anything (`handle_discard_selection` choice.rs:2338-2355 snapshots
   `waitroom_cards` then indexes it once per answer index; `util::
   resolve_indices_to_ids` is the same shape). Resolving index i+1 after
   index i's removal has already shifted the zone would read the wrong card, so
   the snapshot is taken here, once, and every arm below mutates from it. */
static int choice_resolve_zone_ids(GameState *g, int actor, const char *zone,
                                   const int *sel, int n_sel,
                                   int *out, int max_out)
{
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
    int m = 0;
    for (int i = 0; i < n_sel && m < max_out; i++) {
        int idx = sel[i];
        if (idx >= 0 && idx < n) out[m++] = ids[idx];
    }
    return m;
}

/* ── SelectCard answered with N > 1 indices, for ANY zone ───────────────────
   Rust hands the WHOLE answer to the zone handler and every arm of
   `handle_select_card` acts on the whole `indices` vec at once:
     * hand      choice.rs:1204  `let mapped_indices = ctx.mfi(&ctx.indices)`
     * deck      choice.rs:1098-1110 execute_selected_cards_from_zone(indices)
     * discard   choice.rs:2338 / :2465 / :2599 (mapped_indices throughout)
     * energy    choice.rs:938   `let count_paid = indices.len()`
     * energy    choice.rs:1132  handle_energy_zone_selection(gs, indices, ..)
     * under_member / live / stage / looked_at / revealed_cards — the same
       `for &i in indices` / `ctx.mfi(&ctx.indices)` shape.
   The C's arms are per-index, and the resume path used to hand them only
   `selected_indices[0]`, so an answer naming N cards applied exactly one of
   them and the rest were dropped. This dispatcher applies the whole answer for
   the zones whose C arm is a per-index mutation, which is the same thing Rust
   does for those zones. The hand arms live in choice_handle_hand_indices
   (above) and are reached through here unchanged.

   `sel` is ALREADY ctx.mfi-mapped (map_choice_index, applied by the caller),
   exactly as the single-index path's `idx` is. Returns 1 when it consumed the
   answer, 0 when this dispatcher does not cover the prompt so the caller falls
   back to the single-index handler unchanged, and -1 for Rust's Err(..). */
static int choice_handle_multi_indices(RbAbilityResolver *self, GameState *g,
                                       const RbChoice *ch,
                                       const int *sel, int n_sel)
{
    if (!self || !g || !ch || !sel || n_sel <= 0) return 0;
    int actor = (ch->actor == 0 || ch->actor == 1) ? ch->actor
                                                   : choice_pending_seat(g, 0);
    const char *zone = ch->zone[0] ? ch->zone : "hand";
    const char *target = ch->target[0] ? ch->target : NULL;
    int cur = g->queue.cur;
    int count = ch->count > 0 ? ch->count : 1;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;

    if (!strcmp(zone, "hand"))
        return choice_handle_hand_indices(self, g, ch, sel, n_sel);

    if (!strcmp(zone, "discard") || !strcmp(zone, "waitroom")) {
        choice_discard_selection_indices(self, g, sel, n_sel);
        return 1;
    }

    if (!strcmp(zone, "revealed_cards")) {
        /* select_card.rs:877-959 handle_revealed_cards_selection moves EVERY
           mapped index (`ctx.mfi(&ctx.indices)`); the single-index fallback
           only ever applied one. `sel` is already mfi-mapped by the caller. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbSelectionContext, ctx2_heap);
        if (!ctx2_heap) return 1;
#define ctx2 (*ctx2_heap)
#else
        RbSelectionContext ctx2;
#endif
        memset(&ctx2, 0, sizeof ctx2);
        ctx2.n = n_sel;
        for (int i = 0; i < n_sel && i < RB_MAX_ZONE; i++) ctx2.indices[i] = sel[i];
        ctx2.count = ch->count;
        ctx2.allow_skip = ch->allow_skip;
        rb_resolver_handle_revealed_cards_selection(self, g, &ctx2, NULL);
#ifdef RB_PROFILE_TIGHT
#undef ctx2
#endif
        return 1;
    }

    if (!strcmp(zone, "energy")) {
        /* choice.rs:1073-1085 — the ENERGY COST arm. `destination` ==
           "under_member" is excluded upstream (that is a placement, not a
           payment) and so is the energy_state_change form, exactly as the
           single-index arm excludes them. choice.rs:938-952 pays
           `indices.len()` cards in ONE step, so an answer naming N cards pays
           N; the old per-index `pay = 1` charged one and re-prompted. */
        if (!effect_started &&
            !(target && !strcmp(target, "energy_state_change")) &&
            !(target && !strcmp(target, "under_member"))) {
            int pay = n_sel;
            g->p[actor].energy_active -= pay;
            if (g->p[actor].energy_active < 0) g->p[actor].energy_active = 0;
            g->mods.last_cost_discard_count += pay;
            if (cur >= 0) {
                g->queue.entries[cur].cost_paid = 1;
                g->queue.entries[cur].optional_cost_result = 1;
            }
            int energy_left = g->p[actor].energy_active;
            if (energy_left > 0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                if (!en) return 1;
#else
                char en[80];
#endif
                snprintf(en, 80,
                         "Select energy card to pay (active: %d). Skip when done", energy_left);
                choice_build_reprompt(g, actor, "energy", 0, en, en, 1, NULL, 0);
                return 1;
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 1;
        }
        /* energy_state_change: every named card joins the selection and the
           outstanding count drops by the size of the ANSWER, not by one. */
        if (target && !strcmp(target, "energy_state_change")) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
            if (!cids) return 1;
#else
            int cids[RB_MAX_ZONE];
#endif
            int nc = choice_resolve_zone_ids(g, actor, "energy", sel, n_sel,
                                             cids, RB_MAX_ZONE);
            for (int i = 0; i < nc; i++) {
                int already = 0;
                for (int j = 0; j < g->n_selected_cards; j++)
                    if (g->selected_cards[j] == cids[i]) { already = 1; break; }
                if (!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    g->selected_cards[g->n_selected_cards++] = cids[i];
                already = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cids[i]) { already = 1; break; }
                if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cids[i];
            }
            int left = g->queue.pending.count - nc;
            if (left > 0) {
                g->queue.pending.count = left;
                int w = 0;
                for (int i = 0; i < g->queue.pending.n_filtered_indices; i++) {
                    int drop = 0;
                    for (int j = 0; j < n_sel; j++)
                        if (g->queue.pending.filtered_indices[i] == sel[j]) { drop = 1; break; }
                    if (!drop) g->queue.pending.filtered_indices[w++] = g->queue.pending.filtered_indices[i];
                }
                g->queue.pending.n_filtered_indices = w;
                return 1;
            }
            g->queue.has_pending = 0;
            return 1;
        }
        /* THE PLACEMENT ARM — 「置き場にあるエネルギー1枚をこのメンバーの下に
           置く」. choice.rs:1132 hands the WHOLE `indices` vec to
           handle_energy_zone_selection, which is the C's
           rb_move_handle_energy_zone_selection: it handles N indices, sorts
           them high-to-low so the removals do not shift each other, and
           reverses the batch back into the order the player picked
           (move.c:2119-2146). The C was handing it a one-element array built
           from indices[0] alone (`int eidx[1] = { idx };`), so a two-card pick
           placed one card and removed one from the zone. */
        if (target && !strcmp(target, "under_member")) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, eids, RB_MAX_ZONE);
            RB_TIGHT_HEAP_ARRAY(int, batch, RB_MAX_ZONE);
            if (!eids || !batch) return 1;
#else
            int eids[RB_MAX_ZONE];
#endif
            int en = rb_zone_cards(g, actor, "energy", eids, RB_MAX_ZONE);
            /* Snapshot the picked IDs BEFORE the call: the function removes the
               cards from the zone, so eids is stale afterwards. Rust's
               `self.selection.moved_cards = cids.into()` is the batch, in
               selection order. */
#ifndef RB_PROFILE_TIGHT
            int batch[RB_MAX_ZONE];
#endif
            int nb = 0;
            for (int i = 0; i < n_sel && nb < RB_MAX_ZONE; i++)
                if (sel[i] >= 0 && sel[i] < en) batch[nb++] = eids[sel[i]];
            if (nb == 0) { rb_resolver_handle_selection_epilogue(self, g); return 1; }
            rb_move_handle_energy_zone_selection(g, actor, sel, n_sel, count,
                                                "under_member", ch->multiple_targets,
                                                ch->under_hosts, NULL);
            for (int i = 0; i < nb; i++)
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = batch[i];
            rb_resolver_handle_selection_epilogue(self, g);
            return 1;
        }
        /* default energy destination (the waitroom): one send per named card. */
        {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
            if (!cids) return 1;
#else
            int cids[RB_MAX_ZONE];
#endif
            int nc = choice_resolve_zone_ids(g, actor, "energy", sel, n_sel,
                                             cids, RB_MAX_ZONE);
            for (int i = 0; i < nc; i++) {
                rb_choice_send_to_dst(g, actor, cids[i], "waitroom");
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = cids[i];
            }
            rb_resolver_handle_selection_epilogue(self, g);
            return 1;
        }
    }

    if (!strcmp(zone, "deck")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "deck", sel, n_sel, cids, RB_MAX_ZONE);
        const char *dst = target ? target : "hand";
        for (int i = 0; i < nc; i++) {
            rb_choice_send_to_dst(g, actor, cids[i], dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = cids[i];
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (!strcmp(zone, "energy_deck")) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "energy_deck", sel, n_sel, cids, RB_MAX_ZONE);
        const char *dst = g->queue.resume_move_destination[0]
                            ? g->queue.resume_move_destination : "energy_zone";
        for (int i = 0; i < nc; i++) {
            int cid = cids[i];
            rb_waitroom_remove_card(&g->p[actor], cid);
            rb_place_card_in_zone(g, actor, cid, dst, -1);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = cid;
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                g->recently_moved[g->n_recently_moved++] = cid;
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (!strcmp(zone, "under_member")) {
        /* The C's under-member bag is three per-area lists, flattened in area
           order — the same order the single-index arm reads. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, flat, RB_MAX_ZONE);
        if (!flat) return 1;
#else
        int flat[RB_MAX_ZONE];
#endif
        int n = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            for (int j = 0; j < g->p[actor].under_cards[i].n; j++)
                flat[n++] = g->p[actor].under_cards[i].cards[j];
        {
            /* Same destination/removal fix as the single-index arm above. */
            const char *dst = rb_entry_destination(g);
            if (!dst || !*dst)
                dst = g->queue.resume_move_destination[0]
                          ? g->queue.resume_move_destination : "energy_deck";
            const char *tgt = g->queue.pending.target_player_id[0]
                          ? g->queue.pending.target_player_id : "self";
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, picked, RB_MAX_ZONE);
            if (!picked) return 1;
#else
            int picked[RB_MAX_ZONE];
#endif
            int np = 0;
            for (int i = 0; i < n_sel; i++) {
                int idx = sel[i];
                if (idx < 0 || idx >= n) continue;
                picked[np++] = idx;
            }
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, pick_cid, RB_MAX_ZONE);
            if (!pick_cid) return 1;
#else
            int pick_cid[RB_MAX_ZONE];
#endif
            for (int i = 0; i < np; i++) pick_cid[i] = flat[picked[i]];
            int nm = np > 0 ? rb_move_from_under_member(g, actor, picked, np, NULL, dst, tgt) : 0;
            for (int i = 0; i < nm && i < np; i++) {
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = pick_cid[i];
                if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                    g->recently_moved[g->n_recently_moved++] = pick_cid[i];
            }
        }
        if (n_sel > 0 && under_member_reprompt(g, actor)) return 1;
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (!strcmp(zone, "stage")) {
        /* Rust handle_stage_selection (choice.rs:2071-2293) reads EVERY index of
           the answer. This dispatcher had NO stage arm, so a stage prompt
           answered with two indices fell through to the single-index path
           (choice.c:2370-2376) and only indices[0] was applied -- the measured
           "BOTH members" cases: 改札's 「ライブ成功時」 has to wait BOTH opponent
           members (parity_target_player k_kowarey_wait_two, answered {0,1} and
           resolving against one) and a gained-ability target_count pick buffed
           one member of two.

           `sel` is already ctx.mfi-mapped by the caller (choice.c:4894-4896), the
           same map the single-index twin applies at choice.c:3114. Rust reaches
           the member through `player.stage.stage[idx]` for EVERY mapped index
           (choice.rs:2116-2119), i.e. the mapped value is a STAGE SLOT, so a
           producer that shipped no filtered_indices needs the slot table built
           first -- stage_build_filtered_slots is the C's twin of misc.rs:1408-1411
           filling filtered_indices with slot positions. */
        int pl = rb_resolve_target_player(g, ch->target_player_id[0] ? ch->target_player_id : "self");
        if (pl < 0 || pl > 1) pl = actor;
        /* If the producer shipped its own table the caller's ctx.mfi already ran
           it and `sel` holds physical slots; otherwise `sel` still holds answer
           positions that the table built below has to be applied to. */
        int table_preexisting = (g->queue.pending.n_filtered_indices > 0);
        stage_build_filtered_slots(g, pl);
        int cards[RB_STAGE_SIZE];
        int n_cards = 0;
        for (int i = 0; i < n_sel; i++) {
            int slot = table_preexisting ? sel[i] : map_choice_index(&g->queue.pending, sel[i]);
            if (slot < 0 || slot >= RB_STAGE_SIZE) continue;          /* choice.rs:2119 */
            int cid = g->p[pl].stage[slot];
            if (cid == RB_EMPTY_SLOT) continue;                      /* choice.rs:2118 */
            if (!stage_choice_accepts(g, cid)) continue;             /* validate_card */
            int dup = 0;
            for (int k = 0; k < n_cards; k++) if (cards[k] == cid) dup = 1;
            if (dup) continue;
            cards[n_cards++] = cid;
        }

        /* choice.rs:2134-2147 dispatches on the prompt's DECLARED
           StageSelectIntent. The C cannot carry that field -- Rust parks it on
           the PERSISTENT resolver (resolver.rs:197) and every producer that sets
           it lives in another translation unit -- so each intent is recognised by
           the mark its own producer leaves in this port:
             ChangeStateWait     state.c:339 emits the stage prompt with
                                target="change_state"; Rust's producer is
                                change_state.rs:552 / cost/handlers.rs:966.
             CollectTargets      misc.c:527 parks target_selection_eff, the only
                                writer of it; Rust's producer is target.rs:372.
                                The arm IS the recording above, and the caller
                                then re-runs the parked effect with target_count
                                cleared (choice.c:5126-5132), which is Rust's
                                `CollectTargets => return Ok(())` followed by
                                finalize_choice -> resume_pending_actions.
             UnderMemberMove / PlaceEnergyDeckUnder
                                move.c:1269 and move.c:1916 both park
                                resume_mode=1 (move.c:1279 / :1920) and are
                                answered by the mode==1 arm at choice.c:4864, so
                                they cannot reach this dispatcher; Rust likewise
                                checks resume_under_member_placement BEFORE the
                                zone dispatch (choice.rs:1091-1093). Decline them
                                here so the single-index path keeps owning them
                                byte for byte. */
        if (ch->target[0] && strstr(ch->target, "under_member")) return 0;

        /* choice.rs:2129-2133 — the whole `cards` vec joins selection.cards. */
        for (int i = 0; i < n_cards; i++) {
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cards[i];
            stage_publish_selected(g, cards[i]);
        }
        /* choice.rs:2148-2162 ChangeStateWait: the dispatch is on the prompt's
           DECLARED INTENT, not on a target string. Before the effect has
           started the prompt IS the state change, so every chosen member is put
           to wait and last_cost_waited_members carries the set (the C's reader
           of it is state.c:135-141). After the effect has started Rust leaves
           it to the re-driven ChangeState, which in this port is state.c's
           "Honour prior selected_cards relay" (state.c:233-263).

           This block used to be nested in `if (!strcmp(ch->target,
           "change_state"))`, but cost.c's pay_cost_change_state producer
           (handlers.rs:965-966) leaves pending.target EMPTY -- measured
           [STAGE_SELECT_MULTI] ... target=(none) -- so the intent was never
           consumed here and the members the player had picked to wait were
           dropped: PL!S-pb2-042-L paid its wait-2 cost (score leg applied) and
           waited nobody. Rust takes the intent at :2174, BEFORE any zone arm,
           so the take happens here unconditionally. */
        int cost_intent = rb_cost_take_stage_select_intent(g);
        if (cost_intent && n_cards > 0) {
            for (int i = 0; i < n_cards; i++) {
                /* Go through rb_set_orientation (not the bare mods writer):
                   Rust's add_orientation_modifier publishes the state-change
                   event that wait-transition watchers read (Eri PL!-PR-023-PR
                   ab#0's blade), which the C records here. */
                rb_set_orientation(g, cards[i], "wait");
                if (g->n_last_cost_waited_members < RB_STAGE_SIZE)
                    g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                        (int16_t)cards[i];
            }
        }
        RB_DEBUG_LOG( "[STAGE_SELECT_MULTI] n=%d cards=%d target=%s\n", n_sel, n_cards,
                ch->target[0] ? ch->target : "(none)");
        /* choice.rs:277-286 — this stage pick can be only the FIRST leg of a
           SequentialCost (e.g. Eri PL!-PR-023-PR ab#1's 「メンバー1人を
           ウェイトにし、手札を1枚控え室に置く」). Pay the remaining legs
           BEFORE resuming the effect; a leg that opens its own prompt leaves
           has_pending = 1 and stops the drain below. */
        /* choice.rs:2293 — every arm ends in `Ok(())`, and the answer path then runs
           `handle_selection_epilogue`, whose first move is to clear the prompt. The
           single-index stage twin spells that `rb_resolver_clear_choice_state_and_resume`
           (choice.c:3130) and this arm has to match it: leaving the answered prompt
           in place re-offers the very same selection to the next answer (measured:
           k_kowarey_wait_two answered {0,1} three times, then asserted on a
           selection nothing had consumed). With the prompt gone the caller's
           post-dispatch re-run of the parked effect sees the published
           selection.cards — Rust's `CollectTargets => return Ok(())` +
           `finalize_choice` -> `resume_pending_actions`. */
        rb_resolver_clear_choice_state_and_resume(self);
        return 1;
    }

    if (!strcmp(zone, "live_card_zone")) {
        /* `select_live_success` is a single-seat verdict question, not a card
           pick; leave it to the single-index handler. */
        if (target && !strcmp(target, "select_live_success")) return 0;
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, cids, RB_MAX_ZONE);
        if (!cids) return 1;
#else
        int cids[RB_MAX_ZONE];
#endif
        int nc = choice_resolve_zone_ids(g, actor, "live", sel, n_sel, cids, RB_MAX_ZONE);
        for (int i = 0; i < nc; i++) {
            int cid = cids[i];
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            /* remove from the live zone BY CARD, not by index: the earlier
               removals of this same answer have already shifted the positions. */
            RbPlayer *P = &g->p[actor];
            for (int j = 0; j < P->live.n; j++) {
                if (P->live.cards[j] != cid) continue;
                for (int k = j; k < P->live.n - 1; k++) P->live.cards[k] = P->live.cards[k + 1];
                if (P->live.n > 0) P->live.n--;
                break;
            }
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    if (!strcmp(zone, "selected_cards")) {
        /* choice.rs:1134-1136 `narrow_selected_pool(indices)` — keep exactly
           the named cards, in the order they were named. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, keep, RB_MAX_ZONE);
        if (!keep) return 1;
#else
        int keep[RB_MAX_ZONE];
#endif
        int nk = 0;
        for (int i = 0; i < n_sel && nk < RB_MAX_ZONE; i++) {
            int idx = sel[i];
            if (idx >= 0 && idx < self->n_selected_cards) keep[nk++] = self->selected_cards[idx];
        }
        for (int i = 0; i < nk; i++) self->selected_cards[i] = keep[i];
        self->n_selected_cards = nk;
        rb_resolver_handle_selection_epilogue(self, g);
        return 1;
    }

    /* Not one of the arms above: the caller restores the pending choice and
       runs the single-index handler exactly as before. */
    return 0;
}

/* ── same-unit cost: the C's Selection.moved_cards (choice.rs:821) ──────────
 *
 * Rust's resolver is a long-lived field on GameState, so `self.selection`
 * accumulates across every choice of one ability resolution. The C's
 * RbAbilityResolver is a LOCAL at both call sites of
 * rb_resolver_handle_select_card (choice.c:971 and :5332), so
 * `self->n_moved_cards` is back to 0 on EVERY answer and cannot answer
 * "how many of this cost's cards have I already paid?". This file-static is
 * that accumulator: keyed to the queue entry, so a second ability paying its
 * own cost starts from zero. Every terminal exit out of the hand-cost block
 * resets it. */
/* R3d: per-entry same-unit cost accumulator lives in RbResolverState.carried. */
static int same_unit_paid_count(GameState *g, int added)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (!r) return added;
    r->carried.same_unit_paid = (int16_t)(r->carried.same_unit_paid + added);
    return r->carried.same_unit_paid;
}

static void same_unit_paid_reset(GameState *g)
{
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->carried.same_unit_paid = 0;
}

int rb_resolver_handle_select_card(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g || !g->queue.has_pending) return -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbSelectionContext, sel_ctx_heap);
    if (!sel_ctx_heap) return -1;
#define rctx (*sel_ctx_heap)
#define ctx2 (*sel_ctx_heap)
#endif
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    idx = map_choice_index(&g->queue.pending, idx);
    int was_skip = (idx < 0);
    const char *zone = g->queue.pending.zone[0] ? g->queue.pending.zone : "hand";
    const char *target = g->queue.pending.target[0] ? g->queue.pending.target : NULL;
    int allow_skip = g->queue.pending.allow_skip;
    int pending_count = g->queue.pending.count > 0 ? g->queue.pending.count : 1;

    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH) ? g->queue.entries[cur].effect_started : 0;
    char cost_act[48]; cost_act[0] = '\0';
    int has_cost = rb_queue_current_cost_action(g, cost_act, sizeof(cost_act));
    int is_reveal = choice_is_reveal_prompt(&g->queue.pending);
    int is_reveal_text = choice_reveal_is_legacy_text(&g->queue.pending);
    int is_cost_reveal = (!effect_started && has_cost && !strcmp(cost_act, "reveal"));

    if (is_reveal) {
        /* choice.rs:981-983 — the flagged hand reveal is handle_reveal_selection
           (choice.rs:1505-1684).  `selected` is passed through RAW: for
           count>0 Rust uses ctx.indices verbatim and ignores the prompt's
           filtered_indices (choice.rs:1520-1531), while the display-index
           mapping `idx` above already applied is the count==0 any_number arm
           the handler performs itself. */
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext rctx; memset(&rctx, 0, sizeof(rctx));
#endif
        rctx.count = g->queue.pending.count;
        rctx.allow_skip = allow_skip;
        rctx.is_reveal = g->queue.pending.is_reveal;
        rctx.blind = g->queue.pending.blind;
        if (g->queue.pending.card_type[0])
            strncpy(rctx.card_type, g->queue.pending.card_type, sizeof(rctx.card_type) - 1);
        if (g->queue.pending.target_player_id[0])
            strncpy(rctx.target_player_id, g->queue.pending.target_player_id,
                    sizeof(rctx.target_player_id) - 1);
        rb_resolver_handle_reveal_selection(self, g, &rctx, selected);
        return 1;
    }

    /* A hand prompt carrying cost_values IS a reveal-cost answer even when no
       entry cost is reachable (the inline activation path), which is what
       `is_cost_reveal` requires (handlers.rs:1289-1314). */
    int is_cost_values_prompt = (!was_skip && !strcmp(zone, "hand") &&
                                 g->queue.pending.n_cost_values > 0);
    if (is_reveal_text || is_cost_reveal || is_cost_values_prompt) {
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 1;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                /* handlers.rs:1289-1314 hands cost_values to the choice, and
                   the answer side rejects any card outside it. The prompt
                   fields survive rb_clear_pending_choice (it only clears the
                   has_pending flag for a non-conditional prompt), so re-offer
                   the SAME choice instead of revealing. */
                if (g->queue.pending.n_cost_values > 0) {
                    Card cc; int face = -1;
                    if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
                        face = cc.cost ? (int)cc.cost : rb_card_get_score(&cc);
                        rb_free_card(&cc);
                    }
                    int ok = 0;
                    for (int v = 0; v < g->queue.pending.n_cost_values; v++)
                        if (face == g->queue.pending.cost_values[v]) { ok = 1; break; }
                    if (!ok) {
                        RB_DEBUG_LOG( "[COST_VALUES_REJECT] cid=%d face=%d\n", cid, face);
                        g->queue.has_pending = 1;
                        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                        return 1;
                    }
                }
                rb_revealed_push(g, cid, RB_REVEAL_COST);
                if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
                if (g->queue.resume_eff) rb_set_chosen_target(g->queue.resume_eff, target ? target : "reveal");
            }
        }
        return rb_resolver_clear_choice_state_and_resume(self);
    }

    /* Hand-cost payment — faithfully mirrors choice.rs handle_select_card hand-cost block.
       Validates against filtered pool, handles same_unit_name, fixed-count commitment (Rule 9.4.2.3),
       and any_number re-prompt. See choice.rs:476-744. log::debug! kept as comments for parity. */
    if (!effect_started && has_cost && !strcmp(zone, "hand")) {
        /* B2 / choice.rs:772 and :855 — both arms below read `count`, which is
           ctx.count, the PROMPT count, and it is NOT floored to 1. The C took
           `pending_count`, which the line above floors (`count > 0 ? count : 1`),
           so `cost_count` could never be 0 and `is_any_number` was DEAD: the
           any_number re-prompt arm (choice.rs:855, the C's `if (is_any_number)`)
           was unreachable, and an any_number hand cost fell through to the
           fixed-count arm with a count of 1, which it satisfied after the first
           pick and finalised. cost.c:1442-1443 is what makes the raw 0
           reachable at all: an any_number non-activation cost publishes
           count = 0 and allow_skip = 1.
           NOTE this is deliberately NOT `cost->count`. The fixed-count arm is
           Rust's `if count > 0 && new_card_ids.len() < count` (choice.rs:772),
           i.e. the PROMPT count; cost.count is only the same-unit TOTAL
           (choice.rs:820, taken from rb_entry_cost at choice.c:2191 below). */
        int cost_count = g->queue.pending.count;
        /* The inline debut/activation loop has NO queue entry, so the
           answerer must come from the ability master instead of the last
           prompt seat (measured: actor=1 while the ability host was 3011,
           owned by seat 0, so the OPPONENT paid the optional hand cost and ran
           the gated look). The documented order is the prompt entry's
           player_id, then owner_of_card(activating_card) (abilities.rs:2900-2914,
           rb_resolve_master_id). */
        if (g->queue.cur < 0 || g->queue.cur >= g->queue.n_entries) {
            int master = rb_resolve_master_id(g);
            if (master >= 0) actor = master;
        }
        /* allow_skip indicates any_number (count==0) in Rust */
        int is_any_number = (cost_count == 0 && allow_skip);
        int moved_before = self->n_moved_cards;
        if (getenv("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[HCOST] count=%d allow=%d any=%d moved=%d idx=%d skip=%d cur=%d\n",
                    cost_count, allow_skip, is_any_number, self->n_moved_cards, idx,
                    was_skip, g->queue.cur);
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 1;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "hand", ids, RB_MAX_ZONE);
            if (getenv("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[HCOST_ZONE] actor=%d n=%d idx=%d cur=%d n_entries=%d\n",
                        actor, n, idx, cur, g->queue.n_entries);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                /* choice.rs:603-611 discard_hand_cost_selection moves the card
                   with util::move_cards(player, ids, Hand, destination, ..), which
                   is what lifts it OUT of the hand. rb_choice_send_to_dst only
                   pushes the destination copy, so without this the paid cost card
                   was simultaneously in hand and in the waitroom.
                   payment.rs:24-33: the destination is the cost node's
                   (PL!S-cl1-006-CL bottoms the deck), defaulting to the 控え室. */
                char cost_dst[32];
                choice_hand_cost_destination(g, &g->queue.pending, cost_dst,
                                             sizeof cost_dst);
                rb_hand_remove_card(&g->p[actor], idx);
                rb_choice_send_to_dst(g, actor, cid, cost_dst);
                /* choice.rs:502,522,720: handle_hand_cost_payment records the pick
                   in `moved_cards` and then set_recently_moved_batch(.., "hand")
                   — never in `ctx.selected_cards`, which Rust only fills for an
                   EFFECT selection (choice.rs:1167). Recording it here published
                   the cost card through publish_selected_cards into
                   g->selected_cards, and a following effect (state.c:314
                   `g->n_selected_cards == 0`) then read the cost card as a prior
                   selection and auto-applied instead of prompting. */
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
                if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++] = cid;
                /* Rust records every cost move (record_card_movement):
                   cards_moved_this_turn and Selection.moved_cards. */
                rb_moved_this_turn_set(g, cid);
                rb_resolver_moved_push(g, cid);
                /* also push movement event for tracking (choice.rs:522 push_movement_event) */
            }
            if (cur >= 0) g->queue.entries[cur].optional_cost_result = 1;
            g->mods.last_cost_discard_count = self->n_moved_cards;
            g->mods.n_last_cost_moved_card_ids = self->n_moved_cards;
            for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++) g->mods.last_cost_moved_card_ids[i] = self->moved_cards[i];
            /* A hand-cost discard is a real movement event: Rust's
               set_recently_moved_batch (payment.rs:193/361) feeds the
               post-loop TAS scan, which is how a hand->discard watcher
               (PL!HS-pb1-003-R ab#1) sees a cost discard at all. cost.c:956-969
               already does exactly this for the cost move_cards path; the
               choice hand-cost path recorded recently_moved but never scanned,
               so the watcher's only scan was the one BEFORE the discard and it
               read an empty batch. */
            if (self->n_moved_cards > moved_before)
                rb_trigger_auto_abilities_for_movement(g, actor);
        } else {
            if (cur >= 0) g->queue.entries[cur].optional_cost_result = 0;
        }
        /* choice.rs:753-773 — `new_card_ids.is_empty()`, i.e. THIS ANSWER MOVED
           NOTHING, ends the hand payment whatever `count` and `allow_skip` are:
           the prompt is dropped and Ok is returned, never a re-offer. The two
           stampings are Rust's own: cards already moved -> cost_paid = true and
           optional_cost_result = Some(true) plus the last_cost_* history, nothing
           moved on a prompt that allowed skipping -> cost_paid = true and
           optional_cost_result = Some(false), and the mandatory-nothing-moved case
           stamps nothing at all.

           The old body only took this exit for `n_moved_cards == 0 && allow_skip`
           and otherwise fell through to the fixed-count re-prompt below, so a
           MANDATORY prompt answered with no cards was offered the same hand for
           ever. That was unreachable while the decline arms intercepted the empty
           answer (choice.c:5043-5065); once they stopped, target_selection looped
           on `[RESUME_ANY] kind=1 zone=hand ... idx=-1` until the run was cut off.
           `moved_before` is the C's spelling of Rust's per-answer `new_card_ids`. */
        if (self->n_moved_cards == moved_before) {
            if (self->n_moved_cards > 0) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = 1;
                }
                g->mods.last_cost_discard_count = self->n_moved_cards;
                g->mods.n_last_cost_moved_card_ids = self->n_moved_cards;
                for (int i = 0; i < self->n_moved_cards && i < RB_MAX_RECENTLY_MOVED; i++)
                    g->mods.last_cost_moved_card_ids[i] = self->moved_cards[i];
            } else if (allow_skip) {
                if (cur >= 0) {
                    g->queue.entries[cur].cost_paid = 1;
                    g->queue.entries[cur].optional_cost_result = 0;
                }
            }
            self->pending_choice = (RbChoice){0};
            same_unit_paid_reset(g);
            return rb_resolver_clear_choice_state_and_resume(self);
        }
        /* choice.rs:817-865 — same-unit remainder re-prompt. Rust puts this arm
         * BETWEEN the "this answer moved nothing" exit above and the any_number
         * re-prompt below, and it is the ONLY arm whose TOTAL comes from the
         * cost rather than from the prompt: the gate tests the PROMPT count
         * (ctx.count, choice.rs:1031) while `total_needed` reads cost.count
         * (choice.rs:820). The C used one number for both, so 「同じユニット名を
         * 持つカード2枚を控え室に置いてもよい」 — whose prompt asks for ONE card at a
         * time — finalized after the first pick instead of re-prompting for the
         * second: MEASURED prompts=1, one card discarded, no re-prompt, and the
         * player paid 17 for a 2-card cost. */
        {
            const AbilityEffect *cost = rb_entry_cost(g);
            int same_unit = choice_cost_flag(cost, "same_unit_name", 0);
            int prompt_count = g->queue.pending.count;   /* choice.rs:1031 ctx.count */
            int moved_now = self->n_moved_cards - moved_before;
            if (same_unit && prompt_count > 0 && moved_now == prompt_count) {
                int total_needed = rb_effect_count_or(cost, 1);   /* choice.rs:820 */
                /* choice.rs:821 total_moved = self.selection.moved_cards.len().
                 * NOT self->n_moved_cards: that is 0 on every answer. */
                int total_moved = same_unit_paid_count(g, moved_now);
                if (total_moved < total_needed) {                  /* choice.rs:822 */
                    int remaining = total_needed - total_moved;
                    /* choice.rs:828-832 — the unit comes from the FIRST card paid,
                     * not from the one just answered. */
                    const char *unit_name = NULL;
                    if (self->n_moved_cards > 0)
                        unit_name = rb_card_unit_name(self->moved_cards[0]);
                    /* choice.rs:833-839 — the whole hand filtered to that unit.
                     * The C has no `validate` closure at this site, so the unit
                     * test is intersected with the indices the PREVIOUS prompt
                     * offered: that is the validation the player was just shown,
                     * and it is what keeps a different-unit card (lily) out. */
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(int, hand_ids, RB_MAX_ZONE);
                    RB_TIGHT_HEAP_ARRAY(int, same_unit_idxs, RB_MAX_ZONE);
                    if (!hand_ids || !same_unit_idxs) return 1;
#else
                    int hand_ids[RB_MAX_ZONE];
                    int same_unit_idxs[RB_MAX_ZONE];
#endif
                    int n_hand = rb_zone_cards(g, actor, "hand", hand_ids, RB_MAX_ZONE);
                    int n_same = 0;
                    int had_filter = (g->queue.pending.n_filtered_indices > 0);
                    for (int i = 0; i < n_hand && n_same < RB_MAX_ZONE; i++) {
                        const char *u = rb_card_unit_name(hand_ids[i]);
                        if (!unit_name || !u || strcmp(u, unit_name) != 0) continue;
                        if (had_filter) {
                            int keep = 0;
                            for (int k = 0; k < g->queue.pending.n_filtered_indices; k++)
                                if (g->queue.pending.filtered_indices[k] == i) { keep = 1; break; }
                            if (!keep) continue;
                        }
                        same_unit_idxs[n_same++] = i;
                    }
                    if (n_same == 0) {
                        /* choice.rs:840-845 returns Err. This hand-cost block has
                         * no error channel, so the payment finalizes rather than
                         * opening a prompt over an empty pool. */
                        g->mods.last_cost_discard_count = self->n_moved_cards;
                        if (cur >= 0) g->queue.entries[cur].cost_paid = 1;
                        same_unit_paid_reset(g);
                        return rb_resolver_clear_choice_state_and_resume(self);
                    }
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, en, 80);
                    if (!en) return 1;
                    snprintf(en, 80,
                             "Select %d more card(s) with the same unit name", remaining);
#else
                    char en[80];
                    snprintf(en, sizeof(en),
                             "Select %d more card(s) with the same unit name", remaining);
#endif
                    /* Rust passes the ja string here too (choice.rs:854);
                     * choice_build_reprompt ignores it ((void)ja, :1349), so the
                     * English text is passed twice, as the energy arm does. */
                    choice_build_reprompt(g, actor, "hand", remaining, en, en, 0,
                                          same_unit_idxs, n_same);
                    g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
                    return 0;
                }
            }
        }
        if (is_any_number) {
            /* any_number: after each pick, re-prompt with skip allowed (choice.rs:680-727) */
            int hand_n = g->p[actor].hand.n;
            if (was_skip) {
                /* player chose to stop — finalize */
                g->mods.last_cost_discard_count = self->n_moved_cards;
                for (int i=0;i<self->n_moved_cards;i++) g->mods.last_cost_moved_card_ids[i]=self->moved_cards[i];
                g->mods.n_last_cost_moved_card_ids=self->n_moved_cards;
                if (cur>=0) g->queue.entries[cur].cost_paid=1;
                memset(&g->queue.pending,0,sizeof(g->queue.pending));
                g->queue.has_pending=0;
                same_unit_paid_reset(g);
                return rb_resolver_clear_choice_state_and_resume(self);
            }
            if (hand_n > 0) {
                /* payment.rs:311-316: the any_number re-prompt is capped by the
                   cost's printed count --
                       let cost_max_cap = gs.entry_cost().and_then(|c| c.count)...
                       if count == 0 && allow_skip &&
                          self.selection.moved_cards.len() < cost_max_cap
                   The C re-asked for as long as the hand was non-empty, so
                   「手札を3枚まで控え室に置いてもよい」 asked a 4th time after 3
                   picks and the resolution stayed parked forever
                   (parity_draw_flat rurino_bp1_limited_to_3_with_more_in_hand:
                   Rust asserts no 4th prompt, and the draw runs only once the
                   cost finalises). `moved_cards` is resolution-wide; its C
                   carrier is g->resolution_moved (see dynamic_count.c:679-680).
                   The cap itself is prompt-carried (RbChoice.max_count) because
                   the inline path has no queue entry to read the cost from. */
                int cost_max_cap = g->queue.pending.max_count > 0
                                       ? g->queue.pending.max_count : 0x7fffffff;
                if (getenv("RB_MOVE_DEBUG"))
                    RB_DEBUG_LOG( "[HCOST_CAP] moved=%d cap=%d hand=%d\n",
                            rb_resolver_moved_count(g), cost_max_cap, hand_n);
                if (rb_resolver_moved_count(g) < cost_max_cap) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, en, 64);
                    RB_TIGHT_HEAP_ARRAY(char, ja, 64);
                    if (!en || !ja) return 1;
                    snprintf(en,64,"Select more card(s) from hand for cost (or skip to finish)");
                    snprintf(ja,64,"コストとして手札からさらに選択（スキップで終了）");
#else
                    char en[64]; char ja[64];
                    snprintf(en,sizeof(en),"Select more card(s) from hand for cost (or skip to finish)");
                    snprintf(ja,sizeof(ja),"コストとして手札からさらに選択（スキップで終了）");
#endif
                    choice_build_reprompt(g, actor, "hand", 0, en, ja, 1, NULL, 0);
                    return 0;
                }
            }
            /* hand empty -> finalize */
            g->mods.last_cost_discard_count = self->n_moved_cards;
            if (cur>=0) g->queue.entries[cur].cost_paid=1;
            return rb_resolver_clear_choice_state_and_resume(self);
        }
        /* fixed-count: if we haven't yet picked enough, re-prompt for remaining (choice.rs:570-619) */
        if (cost_count > 0 && self->n_moved_cards < cost_count) {
            int remaining = cost_count - self->n_moved_cards;
            int hand_n = g->p[actor].hand.n;
            if (hand_n == 0) { same_unit_paid_reset(g); return -1; } /* cannot pay */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(char, en, 64);
            RB_TIGHT_HEAP_ARRAY(char, ja, 64);
            if (!en || !ja) return 1;
            snprintf(en,64,"Select %d more card(s) from hand for cost", remaining);
            snprintf(ja,64,"コストとして手札からさらに%d枚選択", remaining);
#else
            char en[64]; char ja[64];
            snprintf(en,sizeof(en),"Select %d more card(s) from hand for cost", remaining);
            snprintf(ja,sizeof(ja),"コストとして手札からさらに%d枚選択", remaining);
#endif
            /* B2 / choice.rs:775-806 — this arm is NOT unfiltered when the cost
             * carries same_unit_name. Rust derives `same_unit_filter` from the
             * FIRST already-paid card's unit and intersects it with
             * hand_matching_indices(.., require_unit=false), i.e. the re-prompt
             * offers only the remainder of the CHOSEN unit:
             *     let same_unit_filter = if same_unit_name { moved_cards.first()..unit }
             *                              else { None };
             *     let available_idxs = Self::hand_matching_indices(&hand_now, card_db,
             *                                       validate_card, same_unit_filter.as_ref(), false);
             *     let fi = if available_idxs.is_empty() { None } else { Some(available_idxs) };
             *     self.reprompt_hand_cost(.., false, fi, ..);
             * The C passed `(NULL, 0)` here, so every later round re-offered the
             * WHOLE hand: a different-unit card was selectable and, on the empty
             * pool Rust's `fi = None` collapses to, the C still opened a prompt.
             * When the pool is empty Rust's `fi` is None and the re-prompt is
             * UNFILTERED, so that case passes NULL too — see below. */
            const AbilityEffect *fcost = rb_entry_cost(g);
            int fc_same_unit = choice_cost_flag(fcost, "same_unit_name", 0);
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, fc_idxs, RB_MAX_ZONE);
            if (!fc_idxs) return 1;
#else
            int fc_idxs[RB_MAX_ZONE];
#endif
            int fc_n = 0;
            if (fc_same_unit && self->n_moved_cards > 0) {
                const char *fu = rb_card_unit_name(self->moved_cards[0]);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, hand_ids, RB_MAX_ZONE);
                if (!hand_ids) return 1;
#else
                int hand_ids[RB_MAX_ZONE];
#endif
                int nh = rb_zone_cards(g, actor, "hand", hand_ids, RB_MAX_ZONE);
                for (int i = 0; i < nh && fc_n < RB_MAX_ZONE; i++) {
                    const char *u = rb_card_unit_name(hand_ids[i]);
                    if (fu && u && !strcmp(u, fu)) fc_idxs[fc_n++] = i;
                }
            }
            choice_build_reprompt(g, actor, "hand", remaining, en, ja, 0,
                                  fc_n > 0 ? fc_idxs : NULL, fc_n);
            g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
            return 0;
        }
        /* committed fixed count satisfied -> finalize (choice.rs:730-743) */
        g->mods.last_cost_discard_count = self->n_moved_cards;
        for (int i=0;i<self->n_moved_cards;i++) g->mods.last_cost_moved_card_ids[i]=self->moved_cards[i];
        g->mods.n_last_cost_moved_card_ids=self->n_moved_cards;
        if (cur>=0) g->queue.entries[cur].cost_paid=1;
        /* pay deferred sub-costs if any (choice.rs:737 pay_deferred_costs).
           Rule 9.4.2.2: a cost made of several actions is paid in text order,
           so the deferred binary steps settle after the committed part. */
        rb_pay_deferred_costs(g, actor, NULL);
        same_unit_paid_reset(g);
        return rb_resolver_clear_choice_state_and_resume(self);
    }

    /* Energy zone cost handling (choice.rs:746-800): pay_energy with reprompt.
       GATED on a cost actually being paid: the same zone string is used by
       ordinary move effects (energy_zone -> energy_deck), and without the gate
       they were misrouted as a cost payment -- paying ACTIVE energy and
       re-prompting until the zone drained (parity_bp7 wien: zone 3->3, edeck
       0->0). */
    extern int rb_in_cost_payment(GameState *g);
    /* Rust's energy cost arm (choice/select_card.rs:95-107) is gated on
       `!effect_started && zone == Energy && destination != under_member`; it
       does NOT require a "currently inside pay_cost" flag. The C added
       rb_in_cost_payment() because s_cost_depth is already unwound when the
       prompt is ANSWERED (rb_pay_cost returned as soon as it parked), which made
       the any-number 「Eを好きな数だけ支払ってもよい」 re-prompt unreachable on
       the live answer path: one energy was paid and the prompt closed
       (measured: characterization_extra natsumi_sunshine, 1 of 8).
       Keep the guard for ordinary energy moves, but also accept the prompt the
       cost itself parked (route RB_ROUTE_OPTIONAL_COST, cost.c:2133-2160). */
    int energy_cost_prompt = rb_in_cost_payment(g) ||
        g->queue.pending.route == RB_ROUTE_OPTIONAL_COST;
    if (!strcmp(zone,"energy") && !effect_started && energy_cost_prompt &&
        !(target && !strcmp(target, "energy_state_change"))) {
        const char *dest = g->queue.pending.target[0] ? g->queue.pending.target : NULL;
        if (!dest || strcmp(dest,"under_member")!=0) {
            if (!was_skip) {
                int pay = 1;
                g->p[actor].energy_active -= pay; if (g->p[actor].energy_active<0) g->p[actor].energy_active=0;
                g->mods.last_cost_discard_count += pay; /* reuse for energy tracking parity */
                /* payment.rs:402 gs.mods.add_last_cost_energy(count_paid) --
                   the つ / paid_energy per-unit clauses read THIS counter
                   (score.rs:225-227, resource.rs:1251). */
                g->mods.last_cost_energy_count += pay;
                if (cur>=0) { g->queue.entries[cur].cost_paid=1; g->queue.entries[cur].optional_cost_result=1; }
            }
            int energy_left = g->p[actor].energy_active;
            /* payment.rs:383-394: an 「EをNつまで」 cap bounds the TOTAL across
               re-prompts (printed energy_count - already paid). No cap when the
               cost does not carry `max`. */
            extern int rb_cost_energy_count_any(const AbilityEffect *e);
            const AbilityEffect *ecap = rb_entry_cost(g);
            int cap_left = 0x7fffffff;
            const char *maxv = ecap ? rb_effect_extra(ecap, "max") : NULL;
            if (maxv && (!strcmp(maxv, "true") || !strcmp(maxv, "1")))
                cap_left = rb_cost_energy_count_any(ecap) - g->mods.last_cost_energy_count;
            if (!was_skip && energy_left>0 && cap_left>0) {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                RB_TIGHT_HEAP_ARRAY(int, efi, RB_MAX_ZONE);
                if (!en || !efi) return 1;
                snprintf(en,80,"Select energy card to pay (active: %d). Skip when done",energy_left);
#else
                char en[80]; snprintf(en,sizeof(en),"Select energy card to pay (active: %d). Skip when done",energy_left);
                int efi[RB_MAX_ZONE];
#endif
                /* payment.rs:420-441 — the reprompt carries the same active
                   energy prefix (0..energy_left) as the original cost menu. */
                int n_efi = energy_left > RB_MAX_ZONE ? RB_MAX_ZONE : energy_left;
                if (n_efi < 0) n_efi = 0;
                for (int i = 0; i < n_efi; i++) efi[i] = i;
                choice_build_reprompt(g, actor, "energy", 0, en, en, 1, efi, n_efi);
                /* Keep the COST route on the re-prompt: payment.rs re-enters
                   handle_energy_cost_payment for every further payment while
                   entry_cost() is still set, and the C's guard recognises that
                   context by this route (the generic reprompt stamps
                   RB_ROUTE_SELECT_CARDS, which made the second answer fall out
                   of the arm: 2 of 8 paid). */
                g->queue.pending.route = RB_ROUTE_OPTIONAL_COST;
                return 0;
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 0;
        }
    }
    /* under_member via stage selection (choice.rs:812-862): MoveCardsPosition context */
    if (!strcmp(zone,"stage") && g->queue.pending.target[0] && strstr(g->queue.pending.target,"under_member")) {
        /* resume_host is the card to place and the whole context this arm
           reads; the old resume_eff test was a liveness gate that the host
           prompt does not set (it parks only the card), so every answer was
           discarded. */
        if (g->queue.resume_host >=0) {
            int chosen = idx;
            if (chosen>=0 && chosen<3 && g->p[actor].stage[chosen]!=-1) {
                int cid = g->queue.resume_host;
                g->p[actor].under_cards[chosen].cards[g->p[actor].under_cards[chosen].n++] = cid;
                g->n_recently_moved=0; if(g->n_recently_moved<RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++]=cid;
                if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid;
            }
            rb_resolver_clear_choice_state(self);
            rb_resolver_resume_pending_actions(self);
            return 0;
        }
    }
    /* zone dispatch — mirrors choice.rs:863-1049 match Zone::from_str */
    if (!strcmp(zone,"hand")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip; ctx2.is_reveal = g->queue.pending.is_reveal;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        ctx2.blind = g->queue.pending.blind;
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        return rb_resolver_handle_hand_selection(self, g, was_skip?NULL:idxbuf);
    }
    if (!strcmp(zone,"deck")) {
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n=rb_zone_cards(g, actor,"deck",ids,RB_MAX_ZONE);
            if(idx>=0 && idx<n){ int cid=ids[idx]; rb_choice_send_to_dst(g, actor,cid, g->queue.pending.target[0]?g->queue.pending.target:"hand"); if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid; }
        }
        rb_resolver_handle_selection_epilogue(self, g); return 0;
    }
    if (!strcmp(zone,"discard") || !strcmp(zone,"waitroom")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_discard_selection(self,g,was_skip?NULL:idxbuf); return 0;
    }
    if (!strcmp(zone,"looked_at")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip; ctx2.is_reveal = g->queue.pending.is_reveal;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_looked_at_selection(self,g,was_skip?NULL:idxbuf); return 0;
    }
    if (!strcmp(zone,"revealed_cards")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_revealed_cards_selection(self,g,&ctx2,was_skip?NULL:idxbuf); return 0;
    }
    if (!strcmp(zone,"energy_deck")) {
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "energy_deck", ids, RB_MAX_ZONE);
            if (idx >= 0 && idx < n) {
                int cid = ids[idx];
                rb_waitroom_remove_card(&g->p[actor], cid);
                const char *dst = g->queue.resume_move_destination[0] ?
                    g->queue.resume_move_destination : "energy_zone";
                rb_place_card_in_zone(g, actor, cid, dst, -1);
                if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                    self->moved_cards[self->n_moved_cards++] = cid;
                if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    self->selected_cards[self->n_selected_cards++] = cid;
                if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                    g->recently_moved[g->n_recently_moved++] = cid;
            }
        }
        rb_resolver_handle_selection_epilogue(self, g);
        return 0;
    }
    if (!strcmp(zone,"energy")) {
        if (target && !strcmp(target, "energy_state_change")) {
            if (was_skip) return 0;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "energy", ids, RB_MAX_ZONE);
            if (idx < 0 || idx >= n) return 0;
            int cid = ids[idx];
            int already = 0;
            for (int i = 0; i < g->n_selected_cards; i++)
                if (g->selected_cards[i] == cid) already = 1;
            if (!already && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = cid;
            already = 0;
            for (int i = 0; i < self->n_selected_cards; i++)
                if (self->selected_cards[i] == cid) already = 1;
            if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = cid;
            if (g->queue.pending.count > 1) {
                g->queue.pending.count--;
                int w = 0;
                for (int i = 0; i < g->queue.pending.n_filtered_indices; i++)
                    if (g->queue.pending.filtered_indices[i] != idx)
                        g->queue.pending.filtered_indices[w++] = g->queue.pending.filtered_indices[i];
                g->queue.pending.n_filtered_indices = w;
                return 0;
            }
            g->queue.has_pending = 0;
            return 0;
        }
        /* choice.rs:1116-1123 — a SelectCard over Zone::Energy hands the
           choice's OWN `destination` to move/mod.rs:3302
           handle_energy_zone_selection, whose `dst == Zone::UnderMember` arm
           (:3336-3347) is the 「エネルギー置き場にあるエネルギー1枚をこの
           メンバーの下に置く」 placement. This arm had NO such case, so the
           selected energy was unconditionally routed to the WAITROOM: no
           under_cards entry was ever created and the chained effect after the
           cost never ran. `target` is where the C stores that destination
           (rb_resolver_store_pending_choice, the `target` field of the flat
           RbChoice, the same field the `energy_state_change` branch above
           already tests). */
        if (target && !strcmp(target, "under_member")) {
            if (was_skip || idx < 0) {
                /* move/mod.rs:3337-3344 — an empty selection drops the pending
                   「そうした場合」 actions and records the decline, so the
                   chained effect does not still fire. */
                rb_queue_take_pending_actions(g);
                if (cur >= 0 && cur < RB_QUEUE_DEPTH)
                    g->queue.entries[cur].optional_cost_result = 0;
                rb_resolver_clear_choice_state_and_resume(self);
                return 0;
            }
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, eids, RB_MAX_ZONE);
            if (!eids) return 0;
#else
            int eids[RB_MAX_ZONE];
#endif
            int en = rb_zone_cards(g, actor, "energy", eids, RB_MAX_ZONE);
            if (idx >= en) { rb_resolver_handle_selection_epilogue(self, g); return 0; }
            int eidx[1] = { idx };
            /* resolver.rs:1317 publishes `gs.activating_card = activating_card`
               for the WHOLE resolution, so by answer time Rust still holds the
               ability's card. The C restores activating_card when the
               activation frame unwinds, and a nested auto scan may leave a
               DIFFERENT card there; the parked prompt's host is the surviving
               identity (same rule as pos_swap_with_cause below). Measured:
               place_energy_under_member read act=3006 (the watcher) instead of
               the tutor 3007, so it resolved the host slot from the watcher's
               stage position instead of the moved member's. */
            int saved_act_under = g->activating_card;
            if (g->queue.resume_host >= 0) g->activating_card = g->queue.resume_host;
            rb_move_handle_energy_zone_selection(g, actor, eidx, 1, pending_count,
                                                "under_member",
                                                g->queue.pending.multiple_targets,
                                                g->queue.pending.under_hosts, NULL);
            g->activating_card = saved_act_under;
            /* move/mod.rs:3358 — self.selection.moved_cards = cids. */
            if (idx < en && self->n_moved_cards < RB_MAX_RECENTLY_MOVED)
                self->moved_cards[self->n_moved_cards++] = eids[idx];
            /* The standard epilogue every other arm ends on, so the chained
               「そうした場合」 effect still runs and a pending reprompt is
               honoured (choice.rs:1116-1123 returns straight into the outer
               answer loop, not a bespoke teardown). */
            rb_resolver_handle_selection_epilogue(self, g);
            return 0;
        }
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n=rb_zone_cards(g, actor,"energy",ids,RB_MAX_ZONE);
            if(idx>=0 && idx<n){
                int cid=ids[idx];
                /* choice.rs:1116-1123 hands the Choice's own destination to
                   handle_energy_zone_selection. The C had the waitroom
                   hardcoded here, so a move effect whose destination is the
                   ENERGY DECK (parity_bp7 wien) parked its card in the
                   waitroom instead. resume_move_destination is the C slot the
                   move prompt parks that destination in. */
                const char *dst = g->queue.resume_move_destination[0]
                                      ? g->queue.resume_move_destination : "waitroom";
                rb_move_handle_energy_zone_selection(g, actor, &idx, 1, pending_count,
                                                     dst, 0, NULL, NULL);
                if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid;
            }
        }
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (!strcmp(zone,"selected_cards")) {
        if (!was_skip && idx>=0 && idx<self->n_selected_cards) {
            int keep = self->selected_cards[idx];
            self->n_selected_cards=1; self->selected_cards[0]=keep;
        } else if (was_skip) self->n_selected_cards=0;
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (!strcmp(zone,"live_card_zone")) {
        if (!was_skip) {
            if (target && !strcmp(target, "select_live_success")) {
                rb_handle_live_success_choice(g, actor, idx);
            } else {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
                if (!ids) return 0;
#else
                int ids[RB_MAX_ZONE];
#endif
                int n=rb_zone_cards(g, actor,"live",ids,RB_MAX_ZONE);
                if(idx>=0 && idx<n){ int cid=ids[idx]; if(self->n_selected_cards<RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++]=cid; /* remove from live zone */ for(int i=idx;i<g->p[actor].live.n-1;i++) g->p[actor].live.cards[i]=g->p[actor].live.cards[i+1]; if(g->p[actor].live.n>0) g->p[actor].live.n--; }
            }
        }
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (!strcmp(zone,"stage")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        char idxbuf[32]; snprintf(idxbuf,sizeof(idxbuf),"%d",idx);
        rb_resolver_handle_stage_selection(self,g,&ctx2,was_skip?NULL:idxbuf); return 0;
    }
    if (!strcmp(zone,"under_member")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip; ctx2.is_reveal = g->queue.pending.is_reveal;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return 0;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n=0; for(int i=0;i<3;i++) for(int j=0;j<g->p[actor].under_cards[i].n;j++) ids[n++]=g->p[actor].under_cards[i].cards[j];
            if(idx>=0 && idx<n){
                /* stage_discard.rs:92-161 handle_under_member_zone +
                   transport.rs:370-447: the card is REMOVED from the under
                   stack and placed at the PROMPT's destination (default
                   energy_deck) -- the old arm sent it to the energy ZONE and
                   left the original under-card in place, so it was duplicated
                   (parity_under_member awakening_*: under_n stayed 2 and the
                   energy never reached the energy deck). The moved batch is
                   also recorded for the following per-unit gain. */
                int cid = ids[idx];
                const char *dst = rb_entry_destination(g);
                if (!dst || !*dst)
                    dst = g->queue.resume_move_destination[0]
                              ? g->queue.resume_move_destination : "energy_deck";
                const char *tgt = g->queue.pending.target_player_id[0]
                              ? g->queue.pending.target_player_id : "self";
                /* rb_move_from_under_member takes INDICES into the flattened
                   under bag (move.c:2541-2557 resolves idx against the bags),
                   NOT card ids. Passing the id made every idx out of range and
                   the helper returned -1 (transport.rs:161-163). */
                int pick_idx[1] = { idx };
                int nm = rb_move_from_under_member(g, actor, pick_idx, 1, NULL, dst, tgt);
                RB_DEBUG_LOG( "[UNDER_ANSWER] idx=%d cid=%d dst=%s tgt=%s nm=%d under0=%d under1=%d under2=%d\n",
                        idx, cid, dst, tgt, nm, g->p[actor].under_cards[0].n,
                        g->p[actor].under_cards[1].n, g->p[actor].under_cards[2].n);
                if (nm > 0) {
                    if(self->n_moved_cards<RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++]=cid;
                    if(g->n_recently_moved<RB_MAX_RECENTLY_MOVED) g->recently_moved[g->n_recently_moved++]=cid;
                }
            }
            if (under_member_reprompt(g, actor)) return 0;
        }
        rb_resolver_handle_selection_epilogue(self,g); return 0;
    }
    if (!strcmp(zone,"success_live_zone") || !strcmp(zone,"success")) {
#ifndef RB_PROFILE_TIGHT
        RbSelectionContext ctx2; memset(&ctx2,0,sizeof(ctx2));
#endif
        ctx2.count = pending_count; ctx2.allow_skip = allow_skip;
        if (g->queue.pending.card_type[0]) strncpy(ctx2.card_type, g->queue.pending.card_type, sizeof(ctx2.card_type)-1);
        if (g->queue.pending.filter_group[0]) strncpy(ctx2.group, g->queue.pending.filter_group, sizeof(ctx2.group)-1);
        ctx2.cost_limit = g->queue.pending.cost_limit;
        if (g->queue.pending.cost_limit_op[0]) strncpy(ctx2.cost_limit_op, g->queue.pending.cost_limit_op, sizeof(ctx2.cost_limit_op)-1);
        ctx2.cost_total = g->queue.pending.cost_total;
        if (g->queue.pending.cost_total_op[0]) strncpy(ctx2.cost_total_op, g->queue.pending.cost_total_op, sizeof(ctx2.cost_total_op)-1);
        if (g->queue.pending.target_player_id[0]) strncpy(ctx2.target_player_id, g->queue.pending.target_player_id, sizeof(ctx2.target_player_id)-1);
        rb_resolver_handle_success_live_zone_selection(self,g,&ctx2,was_skip?NULL:selected); return 0;
    }
    /* fallback */
    if (!was_skip) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
        if (!ids) return 1;
#else
        int ids[RB_MAX_ZONE];
#endif
        int n = rb_zone_cards(g, actor, zone, ids, RB_MAX_ZONE);
        if (idx >= 0 && idx < n) {
            int cid = ids[idx];
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            if (g->queue.resume_eff) rb_set_chosen_target(g->queue.resume_eff, zone);
        }
    }
    return rb_resolver_clear_choice_state_and_resume(self);
#ifdef RB_PROFILE_TIGHT
#undef rctx
#undef ctx2
#endif
}

/* ── handle_hand_selection (choice.rs:1083) — faithful ──
   C6 keep-N-shuffle-rest: selected hand cards are KEPT, rest shuffled under deck.
   Phase 1 = self, Phase 2 = opponent. Also handles fixed-count reprompt (Rule 9.4.2.3)
   and any_number accumulation via execute_selected_cards_from_zone. */
int rb_resolver_handle_hand_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g || !g->queue.has_pending) return -1;
    int actor_pending = choice_pending_seat(g, g->active);
    const char *cur_zone = g->queue.pending.zone;
    int is_c6 = (g->keep_shuffle_under_phase > 0);
    /* Rust: mapped_indices = ctx.mfi(ctx.indices) — filtered_indices mapping */
    int sel_idx = selected ? atoi(selected) : -1;
    int is_skip = (sel_idx < 0);
    int pending_count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    /* C6 keep_shuffle phase handling (choice.rs:1100-1206) */
    if (is_c6) {
        int phase = g->keep_shuffle_under_phase;
        int count_needed = g->keep_shuffle_under_count >0 ? g->keep_shuffle_under_count : pending_count;
        if (!is_skip) {
            if (g->keep_shuffle_under_selected_n < RB_MAX_HAND) g->keep_shuffle_under_selected[g->keep_shuffle_under_selected_n++] = sel_idx;
        }
        if (phase == 1) {
            /* validate: if hand_idx empty && allow_skip false && count>0 => error */
            if (is_skip && !allow_skip && count_needed>0) return -1;
            /* Record chosen positions; if still need more, re-prompt (choice.rs:1122-1145) */
            int need = count_needed > g->keep_shuffle_under_selected_n ? count_needed - g->keep_shuffle_under_selected_n : 0;
            int snapshot_n = g->keep_shuffle_under_snapshot_n[0];
            int available = snapshot_n - g->keep_shuffle_under_selected_n;
            if (!is_skip && need>0 && available>0) {
                char en[64]; snprintf(en,sizeof(en),"Select up to %d more card(s) from hand to keep", need);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
                if (!ch_heap) return 0;
#define ch (*ch_heap)
#else
                RbChoice ch;
#endif
                memset(&ch,0,sizeof(ch));
                ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
                ch.count=need; ch.allow_skip=1; strncpy(ch.description,en,sizeof(ch.description)-1);
                ch.actor=actor_pending;
                g->queue.pending=ch; g->queue.has_pending=1;
                return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
            }
            /* move self non-selected to deck bottom using snapshot (choice.rs:1151) */
            RbPlayer *P = &g->p[actor_pending];
            int keep_set[RB_MAX_HAND]={0};
            for(int i=0;i<g->keep_shuffle_under_selected_n;i++) if(g->keep_shuffle_under_selected[i]>=0 && g->keep_shuffle_under_selected[i]<RB_MAX_HAND) keep_set[g->keep_shuffle_under_selected[i]]=1;
            /* Need to move based on snapshot order: snapshot is hand at prompt time */
            for(int i=snapshot_n-1;i>=0;i--) if(!keep_set[i]) {
                int cid = g->keep_shuffle_under_snapshot[0][i];
                /* remove from current hand if present */
                for(int j=0;j<P->hand.n;j++) if(P->hand.cards[j]==cid){ for(int k=j;k<P->hand.n-1;k++) P->hand.cards[k]=P->hand.cards[k+1]; P->hand.n--; break; }
                /* BOUND: every other deck writer in the tree guards this with
                   `n < RB_MAX_ZONE` (draw.c:821, draw.c:828 and others). These two
                   C6 keep-N-shuffle-under writes did not, so a full deck walks off
                   the end of RbBag.cards[RB_MAX_ZONE]. The cards are moved
                   SNAPSHOT order (Rust choice.rs:1151/1176 iterates the snapshot),
                   so bounding loses nothing. */
                if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++]=cid;
            }
            g->keep_shuffle_under_selected_n=0;
            /* Snapshot opponent hand before prompting (choice.rs:1154) */
            RbPlayer *Opp = &g->p[actor_pending ^ 1];
            g->keep_shuffle_under_snapshot_n[1]=Opp->hand.n;
            for(int i=0;i<Opp->hand.n && i<RB_MAX_HAND;i++) g->keep_shuffle_under_snapshot[1][i]=Opp->hand.cards[i];
            int opp_len = g->keep_shuffle_under_snapshot_n[1];
            int pick = count_needed; if(pick>opp_len) pick=opp_len;
            g->keep_shuffle_under_phase=2;
            self->spawn_target = 1; self->spawn_target_set=1;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return 0;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
            ch.count=pick; ch.allow_skip=1; snprintf(ch.description,sizeof(ch.description),"Select up to %d card(s) to keep", count_needed);
            ch.actor=actor_pending ^ 1;
            g->queue.pending=ch; g->queue.has_pending=1;
            return 0;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        if (phase == 2) {
            /* phase 2: move opponent non-selected using snapshot[1] (choice.rs:1176-1204) */
            int opp = actor_pending ^ 1;
            RbPlayer *P = &g->p[opp];
            int snap_n = g->keep_shuffle_under_snapshot_n[1];
            int keep_set[RB_MAX_HAND]={0};
            for(int i=0;i<g->keep_shuffle_under_selected_n;i++) if(g->keep_shuffle_under_selected[i]>=0) keep_set[g->keep_shuffle_under_selected[i]]=1;
            for(int i=snap_n-1;i>=0;i--) if(!keep_set[i]) {
                int cid = g->keep_shuffle_under_snapshot[1][i];
                for(int j=0;j<P->hand.n;j++) if(P->hand.cards[j]==cid){ for(int k=j;k<P->hand.n-1;k++) P->hand.cards[k]=P->hand.cards[k+1]; P->hand.n--; break; }
                /* BOUND: every other deck writer in the tree guards this with
                   `n < RB_MAX_ZONE` (draw.c:821, draw.c:828 and others). These two
                   C6 keep-N-shuffle-under writes did not, so a full deck walks off
                   the end of RbBag.cards[RB_MAX_ZONE]. The cards are moved
                   SNAPSHOT order (Rust choice.rs:1151/1176 iterates the snapshot),
                   so bounding loses nothing. */
                if (P->deck.n < RB_MAX_ZONE) P->deck.cards[P->deck.n++]=cid;
            }
            g->keep_shuffle_under_phase=0;
            g->keep_shuffle_under_snapshot_n[0]=0; g->keep_shuffle_under_snapshot_n[1]=0;
            g->keep_shuffle_under_selected_n=0;
            self->spawn_target_set=0;
            /* perform draw 3 for both directly and clear pending draw (choice.rs:1187-1204) */
            for(int pl=0;pl<2;pl++) for(int i=0;i<3;i++) rb_draw(g, pl);
            rb_queue_take_pending_actions(g);
            rb_resolver_handle_selection_epilogue(self, g);
            return 0;
        }
    }
    /* ── Non-C6 hand SELECTION — choice.rs:1305-1543 ──────────────────────────
       G1. This arm used to RECORD the pick into `self->selected_cards` and then
       fall straight through to the epilogue, expecting the zone move to arrive
       from `g->queue.deferred`. That field is NULL for a QUEUED ability (the
       ability carries itself in `queue.entries[cur]` and the drain re-enters it),
       so `def=0x0` in the resume trace and the chosen card was never moved: the
       prompt was answered, the selection recorded, and the card stayed in hand.

       Rust does the move IN THIS HANDLER. `handle_hand_selection` calls
       `self.execute_selected_cards_from_zone(gs, Zone::Hand.to_str(), &all_idxs,
       ..)` (choice.rs:1461-1474) and only THEN decides what to do with the
       accumulator, so this port now does the same. The C twin already exists and
       is what the multi-index arm of this same file uses:
       rb_resolver_execute_selected_cards_from_zone -> rb_move_execute_selected_cards_from_zone
       (move.c:2460, the port of effects/move/mod.rs:2656 `execute_selected_cards_from_zone`). It applies the prompt's
       own card_type / cost_limit / cost_total / group / characters filters,
       resolves the destination through rb_entry_destination, records the
       movement, and can raise a sub-choice (stage placement, success
       replacement, deck_top_or_bottom) — none of which the removed hand-rolled
       `rb_hand_remove_card` + `rb_choice_send_to_dst` pair did. That pair also
       sent the card to `pending.target`, which holds the SEAT ("self"/
       "opponent"), never a zone.

       `all_idxs` (choice.rs:1469-1480) is the current pick PLUS the hand
       position of every card already in `self.selection.cards`. Rust's
       `self.selection` is a field of the PERSISTENT resolver; the C's
       RbAbilityResolver is memset to 0 at every answer
       (rb_resume_with_choice_indices_internal), so the C's carrier for that
       cross-round accumulator is the published `g->selected_cards`, which
       publish_selected_cards fills from the resolver before each re-prompt. A
       stale id is harmless: Rust's merge loop only looks up ids still in hand. */
    /* select_card.rs:527 `!hand_idx.is_empty() && ctx.count == 0 && ctx.allow_skip`
       -- the RAW prompt count, not the floored pending_count above (that
       `> 0 ? count : 1` shape is exactly what the COST arm stopped using at
       :2484). With the floored value this arm was DEAD, so an any_number effect
       selection finalized after ONE pick: parity_draw_flat
       mirakura_discard_then_draws_count_plus_one expects Rust's re-ask after the
       discard (card_ability_test.rs:399-419). */
    int is_any_number = (g->queue.pending.count == 0 && allow_skip);
    if (is_skip && !allow_skip && pending_count>0) return -1;

#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, ids_heap, RB_MAX_ZONE);
    if (!ids_heap) return -1;
#define ids ids_heap
#else
    int ids[RB_MAX_ZONE];
#endif
    /* The hand belongs to the prompt's TARGET seat, not to whoever answers:
       select_card.rs:534/:560/:597/:611 resolve every hand read through
       ctx.target_player_id (selection.rs:39-43 fills it from the effect's
       action_by), and the C producer stamps that same string on the pending
       choice (move.c:1115-1117). Reading `actor_pending` made an
       opponent-performed discard scan the ACTIVATOR's empty hand
       (PL!S-pb1-002-R accept: [HAND_ARM] n=0, nothing discarded, the
       conditional then took the negation branch). */
    int hand_seat = actor_pending;
    if (g->queue.pending.target_player_id[0]) {
        int t = rb_resolve_target_player(g, g->queue.pending.target_player_id);
        if (t >= 0) hand_seat = t;
    }
    int n = rb_zone_cards(g, hand_seat, "hand", ids, RB_MAX_ZONE);
    int mapped = sel_idx;   /* ctx.mfi already applied by the caller */
    int picked_here = (mapped >= 0 && mapped < n) ? 1 : 0;

    if (!is_skip && picked_here && pending_count > 0 && 1 < pending_count) {
        /* PARTIAL pick — choice.rs:1309-1368. The cards chosen so far go into the
           accumulator and the prompt is re-offered for the remainder; the move
           happens once, on the complete answer. */
        int cid = ids[mapped];
        int exists = 0;
        for (int i = 0; i < self->n_selected_cards; i++)
            if (self->selected_cards[i] == cid) { exists = 1; break; }
        if (!exists && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            self->selected_cards[self->n_selected_cards++] = cid;
        publish_selected_cards(self);
        /* choice.rs:1333 `let remaining = ctx.count - hand_idx.len()` — the count
           is this answer's pick, not the accumulator. */
        int remaining = pending_count - 1;
        char en[80]; char ja[80];
        snprintf(en, sizeof(en), "Select %d more card(s) from hand", remaining);
        snprintf(ja, sizeof(ja), "手札からさらに%d枚選択", remaining);
        /* choice.rs:1334-1347 `fi`: the candidates are the hand positions NOT
           already in `all_hand_idxs`. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, avail_heap, RB_MAX_ZONE);
        if (!avail_heap) return 0;
#define avail avail_heap
#else
        int avail[RB_MAX_ZONE];
#endif
        int avail_n = 0;
        for (int i = 0; i < n; i++) {
            int dup = 0;
            for (int j = 0; j < self->n_selected_cards; j++)
                if (self->selected_cards[j] == ids[i]) { dup = 1; break; }
            if (!dup && avail_n < RB_MAX_ZONE) avail[avail_n++] = i;
        }
        choice_build_reprompt(g, actor_pending, "hand", remaining, en, ja, 0, avail, avail_n);
#ifdef RB_PROFILE_TIGHT
#undef avail
#endif
        return 0;
    }

    if (!is_skip && picked_here && is_any_number) {
        /* any_number batch — choice.rs:1369-1430. Move THIS pick through the
           shared executor, record the moved id (choice.rs:1382-1384), then
           re-offer with skip. */
        int hand_idx[1]; hand_idx[0] = mapped;
        const char *chars[16];
        int n_chars = choice_characters_arg(&g->queue.pending, chars, 16);
        rb_resolver_execute_selected_cards_from_zone(self, g, "hand", hand_idx, 1,
            g->queue.pending.card_type[0] ? g->queue.pending.card_type : NULL,
            choice_prompt_cost_limit(&g->queue.pending),
            g->queue.pending.cost_limit_op[0] ? g->queue.pending.cost_limit_op : NULL,
            choice_prompt_cost_total(&g->queue.pending),
            g->queue.pending.cost_total_op[0] ? g->queue.pending.cost_total_op : NULL,
            g->queue.pending.filter_group[0] ? g->queue.pending.filter_group : NULL,
            n_chars ? chars : NULL, n_chars,
            g->queue.pending.target_player_id[0] ? g->queue.pending.target_player_id : NULL);
        if (rb_has_pending_choice(g)) return 0;   /* a sub-choice took over */
        int moved_here = ids[mapped];
        int already = 0;
        for (int i = 0; i < self->n_selected_cards; i++)
            if (self->selected_cards[i] == moved_here) { already = 1; break; }
        if (!already && self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            self->selected_cards[self->n_selected_cards++] = moved_here;
        publish_selected_cards(self);
        /* select_card.rs:527 re-prompts after ANY non-empty pick -- the guard
           is `!hand_idx.is_empty() && ctx.count == 0 && ctx.allow_skip`, NOT
           "the hand still has cards": with an empty hand the re-prompt is
           offered with fi=None and the next answer is the skip that finishes.
           The C's hand-empty shortcut dropped that final prompt
           (parity_draw_flat mirakura_discard_then_draws_count_plus_one asserts
           the re-ask, card_ability_test.rs:399-419). */
        {
            /* select_card.rs:554-569 `fi`: the reprompt's candidate positions
               are read from the POST-MOVE hand, not from the pre-move `ids[]`
               snapshot. Discarding hand[0] shifts the survivor to index 0, so
               reusing the old positions emitted PF 1 where Rust emitted PF 0
               (q241 hand_discard_batch_*, 9x PH Main N cluster). */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, out_heap, RB_MAX_ZONE);
            if (!out_heap) return 0;
#define out out_heap
#else
            int out[RB_MAX_ZONE];
#endif
            int out_n = 0;
            int now_n = rb_zone_cards(g, hand_seat, "hand", ids, RB_MAX_ZONE);
            for (int i = 0; i < now_n; i++) {
                int cid = ids[i];
                if (!choice_discard_pick_legal(&g->queue.pending, cid)) continue;
                int dup = 0;
                for (int j = 0; j < self->n_selected_cards; j++)
                    if (self->selected_cards[j] == cid) { dup = 1; break; }
                if (!dup && out_n < RB_MAX_ZONE) out[out_n++] = i;
            }
            char en[96]; char ja[96];
            snprintf(en, sizeof(en), "Select more card(s) from hand (or skip to finish)");
            snprintf(ja, sizeof(ja), "手札からさらに選択（スキップで終了）");
            choice_build_reprompt(g, actor_pending, "hand", 0, en, ja, 1, out, out_n);
#ifdef RB_PROFILE_TIGHT
#undef out
#endif
            return 0;
        }
        self->n_selected_cards = 0;
        rb_resolver_handle_selection_epilogue(self, g);
        return 0;
    }

    /* COMPLETE (or empty) pick — choice.rs:1431-1526. This is the move G1 was
       missing: the executor is what lifts the cards out of the hand and places
       them in the destination zone. */
    {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, all_idxs_heap, RB_MAX_ZONE);
        if (!all_idxs_heap) return 0;
#define all_idxs all_idxs_heap
#else
        int all_idxs[RB_MAX_ZONE];
#endif
        int n_all = 0;
        if (picked_here) all_idxs[n_all++] = mapped;
        /* select_card.rs:589-605 -- Rust merges the accumulator into this
           answer's picks by POSITION:
               for (hidx, cid) in hand_cards.iter().enumerate() {
                   if self.selection.cards.contains(cid) && !all_hand_idxs.contains(&hidx) {
                       all_hand_idxs.push(hidx);
                   }
               }
           Rust's card ids are PER-INSTANCE, so one accumulator entry can only
           ever match its own hand position. C ids are TEMPLATE ids: four filler
           copies in hand share one id, so a by-id match pulled EVERY copy in
           (measured parity_draw_flat Chisato: a 1-card pick answered a
           discard-2 prompt with n_all=4 and the hand went 4 -> 0). Consume each
           accumulator entry at most once -- the C analogue of per-instance
           identity. A position already in all_idxs (the pick itself) consumes
           nothing, so the entry moves to the next copy instead. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, acc_used_heap, RB_MAX_RECENTLY_MOVED);
        if (!acc_used_heap) return 0;
#define acc_used acc_used_heap
#else
        int acc_used[RB_MAX_RECENTLY_MOVED];
#endif
        int n_acc_used = 0;
        for (int h = 0; h < n && n_all < RB_MAX_ZONE; h++) {
            int acc_pos = -1;
            for (int i = 0; i < g->n_selected_cards; i++) {
                if (g->selected_cards[i] != ids[h]) continue;
                int used = 0;
                for (int k = 0; k < n_acc_used; k++)
                    if (acc_used[k] == i) { used = 1; break; }
                if (!used) { acc_pos = i; break; }
            }
            if (acc_pos < 0) continue;
            int dup = 0;
            for (int i = 0; i < n_all; i++) if (all_idxs[i] == h) { dup = 1; break; }
            if (dup) continue;
            all_idxs[n_all++] = h;
            acc_used[n_acc_used++] = acc_pos;
        }
#ifdef RB_PROFILE_TIGHT
#undef acc_used
#endif
        RB_DEBUG_LOG( "[HAND_ARM] mapped=%d picked_here=%d skip=%d pending_count=%d raw_count=%d n=%d n_all=%d acc=%d zone='%s'\n",
                mapped, picked_here, is_skip, pending_count, g->queue.pending.count, n, n_all,
                g->n_selected_cards, g->queue.pending.zone);
        if (n_all > 0) {
            /* choice.rs:1475-1482 `selected_hand_ids` is snapshotted BEFORE the
               move, so the keep_selected assignment below names the cards this
               answer chose rather than whatever survived the filters. */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, selected_hand_ids_heap, RB_MAX_ZONE);
            if (!selected_hand_ids_heap) return 0;
#define selected_hand_ids selected_hand_ids_heap
#else
            int selected_hand_ids[RB_MAX_ZONE];
#endif
            for (int i = 0; i < n_all; i++) selected_hand_ids[i] = ids[all_idxs[i]];
            const char *chars[16];
            int n_chars = choice_characters_arg(&g->queue.pending, chars, 16);
            /* payment.rs:193/:361 `set_recently_moved_batch(
               self.selection.moved_cards.clone(), Some("hand"))`: a HAND COST's
               moved cards REPLACE the batch, so a following per-unit count sees
               exactly what the cost moved -- not the played card's hand->stage
               move plus the cost picks. The C appended, so 大沢瑠璃乃's
               「その枚数に1を足した枚数」 drew one extra (parity_sequential
               p_discard_two_draw_three). Only cost prompts replace; an EFFECT
               selection keeps the append. */
            {
                char ca[48];
                if (rb_queue_cost_action_for_choice(g, &g->queue.pending, ca, sizeof(ca), NULL))
                    g->n_recently_moved = 0;
            }
            rb_resolver_execute_selected_cards_from_zone(self, g, "hand", all_idxs, n_all,
                g->queue.pending.card_type[0] ? g->queue.pending.card_type : NULL,
                choice_prompt_cost_limit(&g->queue.pending),
                g->queue.pending.cost_limit_op[0] ? g->queue.pending.cost_limit_op : NULL,
                choice_prompt_cost_total(&g->queue.pending),
                g->queue.pending.cost_total_op[0] ? g->queue.pending.cost_total_op : NULL,
                g->queue.pending.filter_group[0] ? g->queue.pending.filter_group : NULL,
                n_chars ? chars : NULL, n_chars,
                g->queue.pending.target_player_id[0] ? g->queue.pending.target_player_id : NULL);
            if (rb_has_pending_choice(g)) return 0;   /* a sub-choice took over */
            /* choice.rs:1486-1525 keep_selected: the accumulator survives only
               when the effect that asked CONSUMES `selected_cards`. */
            int keep_selected = 0;
            if (self->current_effect &&
                choice_effect_uses_selected_cards(self->current_effect)) keep_selected = 1;
            if (!keep_selected) {
                const AbilityEffect *entry_eff = rb_entry_effect(g);
                if (entry_eff && choice_effect_uses_selected_cards(entry_eff)) keep_selected = 1;
            }
            g->n_selected_cards = 0;
            self->n_selected_cards = 0;
            if (keep_selected)
                for (int i = 0; i < n_all && i < RB_MAX_RECENTLY_MOVED; i++) {
                    g->selected_cards[g->n_selected_cards++] = selected_hand_ids[i];
                    self->selected_cards[self->n_selected_cards++] = selected_hand_ids[i];
                }
        }
    }

    if (allow_skip) {
        int cur = g->queue.cur;
        /* choice.rs:1486-1525 keep_selected ... plus the optional latch:
           Rust writes `entry.optional_cost_result` on the entry that owns the
           prompt. The inline path has no entry, so the same latch goes on the
           queue-level fallback (RbAbilityQueue.last_optional_cost_result,
           consumed by compound.c:847-850) exactly like the pay/skip arms in
           choice.c/cost.c. Without it a following conditional_on_optional read
           "unset" and took the negation branch even when the card was moved. */
        int has_move = (self->n_moved_cards>0 || !is_skip);
        if (cur>=0 && cur < g->queue.n_entries) {
            g->queue.entries[cur].optional_cost_result = has_move ? 1 : 0;
            if (is_skip && pending_count>0 && self->n_moved_cards==0 && strcmp(cur_zone,"")!=0) {
                /* opponent action exception: don't clear if target opponent */
                int is_opp = (g->queue.pending.target[0] && strstr(g->queue.pending.target,"opponent"));
                if (!is_opp) rb_queue_take_pending_actions(g);
            }
        } else {
            g->queue.last_optional_cost_result = has_move ? 1 : 2;
        }
    }
    return rb_resolver_handle_selection_epilogue(self, g), 0;
#ifdef RB_PROFILE_TIGHT
#undef selected_hand_ids
#undef all_idxs
#undef ids
#endif
}

/* ── effect_uses_selected_cards (cost.c:150, mirroring util.rs) ────────────
   cost.c keeps a file-static copy; this one is needed because Rust's
   handle_reveal_selection filters its `selected_effect` on the same predicate
   (choice.rs:1624-1628) to decide whether the revealed ids become the
   resolver's selected_cards. */
static int choice_effect_uses_selected_cards(const AbilityEffect *e)
{
    if (!e) return 0;
    if (rb_effect_source_str(e) && !strcmp(rb_effect_source_str(e), "selected_cards")) return 1;
    for (int i = 0; i < e->n_child; i++)
        if (choice_effect_uses_selected_cards(e->child[i])) return 1;
    return 0;
}

/* ── choice_reveal_target_label (choice.rs:1515-1518 + 1563) ────────────────
   Rust carries ctx.target_player_id — the EFFECT's own target string, e.g.
   "opponent" for 相手の手札を…公開 — through handle_reveal_selection and
   re-publishes it on the re-prompt.  look.c publishes the RESOLVED seat
   ("p2") instead, so the label is re-derived from it: the C prompt keeps
   naming the seat it addresses, in the vocabulary the rest of the prompt
   layer uses. */
static void choice_reveal_target_label(const GameState *g, const char *tpid, int actor,
                                       char *out, int outsz)
{
    const char *t = (tpid && *tpid) ? tpid : "self";
    if (!strcmp(t, "self") || !strcmp(t, "opponent")) {
        snprintf(out, outsz, "%s", t);
        return;
    }
    int who = rb_resolve_target_player(g, t);
    if (who < 0) { snprintf(out, outsz, "%s", t); return; }
    snprintf(out, outsz, "%s", (who == actor) ? "self" : "opponent");
}

/* ── handle_reveal_selection (choice.rs:1505-1684) ─────────────────────────
   Faithful port.  The C resolver is a per-answer stack object (Rust's
   AbilityResolver is a long-lived field), so the accumulation Rust keeps in
   `self.selected_cards` travels between answers in the re-prompt's
   filtered_indices — which is exactly the field Rust writes it into at
   choice.rs:1566-1571 and reads back at 1578-1582.  Hand POSITIONS (not card
   ids) are kept, because that is what Rust accumulates and what
   `resolve_indices_to_ids` consumes. */
/* Rust's AbilityResolver::selection.cards carries the accumulated hand
   positions across the any-number reveal re-prompt chain, kept SEPARATE from
   Choice.filtered_indices (which holds the remaining offered positions). The
   C resolver is stack-allocated per answer, so the accumulator lives here
   (the same pattern as s_pos_plan for formation changes). Reset from
   rb_queue_clear via rb_reveal_picked_clear so a new game/choice never inherits
   stale picks. */
/* R3e: reveal-pick accumulator lives in RbResolverState.selection.reveal_picked. */

void rb_resolver_handle_reveal_selection(RbAbilityResolver *self, GameState *g,
                                         const RbSelectionContext *ctx, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    RbResolverState *rres = rb_cur_resolver(g);
#ifdef RB_PROFILE_TIGHT
    (void)ctx;
#else
    RbSelectionContext local;
    if (!ctx) { memset(&local, 0, sizeof(local)); ctx = &local; }
#endif
    int actor = choice_pending_seat(g, g->active);
    int cur = g->queue.cur;
    int effect_started = (cur >= 0 && cur < RB_QUEUE_DEPTH)
                            ? g->queue.entries[cur].effect_started : 0;
    int raw = selected ? atoi(selected) : -1;      /* ctx.indices[0], unmapped */
    const int *ans = self->n_answer_indices > 0 ? self->answer_indices : NULL;
    int n_ans = self->n_answer_indices;
    int count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    int blind = g->queue.pending.blind;
    char tpid[24];
    choice_reveal_target_label(g, g->queue.pending.target_player_id, actor,
                               tpid, sizeof(tpid));
    int who = rb_resolve_target_player(g, tpid);
    if (who < 0) who = actor;

    /* self.selected_cards carried from the previous answers (choice.rs:1566) */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, acc_heap, RB_MAX_ZONE);
    if (!acc_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define acc acc_heap
#else
    int acc[RB_MAX_ZONE];
#endif
    int n_acc = 0;
    memset(acc, 0, RB_MAX_ZONE * sizeof(int));
    /* select_card.rs:740-744 -- all_indices starts from the resolver's
       accumulated picks (selection.cards), NOT from the prompt's
       filtered_indices. For the any-number re-prompt, filtered_indices holds
       the REMAINING offered positions, so seeding acc from it made the second
       answer treat every unpicked card as already revealed (chisato cost
       Q129: expected PF 2,3,4 after the second pick, got PF 0). */
    if (rres) {
        for (int i = 0; i < rres->selection.n_reveal_picked && n_acc < RB_MAX_ZONE; i++)
            acc[n_acc++] = rres->selection.reveal_picked[i];
    }

    /* hand_positions = this answer's hand positions (choice.rs:1520-1531):
       count==0 (any_number) maps the display index through the prompt's
       filtered_indices, count>0 uses the answer's raw positions. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, hand_pos_heap, RB_MAX_ZONE);
    if (!hand_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define hand_pos hand_pos_heap
#else
    int hand_pos[RB_MAX_ZONE];
#endif
    int n_hand = 0;
    memset(hand_pos, 0, RB_MAX_ZONE * sizeof(int));
    if (count == 0 && g->queue.pending.n_filtered_indices > 0) {
        if (ans) {
            /* Every index of the answer, each mapped through the prompt's
               filtered list -- Rust reads the whole ctx.indices here. */
            for (int i = 0; i < n_ans; i++) {
                int a = ans[i];
                if (a >= 0 && a < g->queue.pending.n_filtered_indices && n_hand < RB_MAX_ZONE)
                    hand_pos[n_hand++] = g->queue.pending.filtered_indices[a];
            }
        } else if (raw >= 0 && raw < g->queue.pending.n_filtered_indices) {
            hand_pos[n_hand++] = g->queue.pending.filtered_indices[raw];
        }
    } else if (ans) {
        for (int i = 0; i < n_ans; i++)
            if (ans[i] >= 0 && n_hand < RB_MAX_ZONE) hand_pos[n_hand++] = ans[i];
    } else if (raw >= 0) {
        hand_pos[n_hand++] = raw;
    }

    /* choice.rs:1533-1576 — the answer is short of `count`, so accumulate and
       re-prompt for the remainder.  This is the 3 -> 2 -> 1 re-prompt.
       Rule 9.6.3.1: the specified number is owed until it is reached, so the
       short answer cannot be finalized. */
    if (n_hand > 0 && count > 0 && n_hand < count) {
        for (int i = 0; i < n_hand; i++) {
            int dup = 0;
            for (int j = 0; j < n_acc; j++) if (acc[j] == hand_pos[i]) { dup = 1; break; }
            if (!dup && n_acc < RB_MAX_ZONE) acc[n_acc++] = hand_pos[i];
        }
        int remaining = count - n_hand;
        /* select_card.rs:696-704 -- the short-answer arm appends the picked
           positions to `selection.cards` before the remainder prompt. */
        if (rres) {
            int nr = n_acc < RB_MAX_HAND ? n_acc : RB_MAX_HAND;
            rres->selection.n_reveal_picked = (int16_t)nr;
            for (int i = 0; i < nr; i++) rres->selection.reveal_picked[i] = (int16_t)acc[i];
        }
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
        if (!ch_heap) return;
#define ch (*ch_heap)
#else
        RbChoice ch;
#endif
        memset(&ch, 0, sizeof(ch));
        ch.kind = RB_CHOICE_SELECT_CARD;
        ch.count = remaining;
        ch.allow_skip = 0;
        ch.blind = blind;
        ch.is_reveal = 1;
        ch.route = RB_ROUTE_SELECT_CARDS;
        ch.actor = actor;
        strncpy(ch.zone, "hand", sizeof(ch.zone) - 1);
        strncpy(ch.target_player_id, tpid, sizeof(ch.target_player_id) - 1);
        if (g->queue.pending.card_type[0])
            strncpy(ch.card_type, g->queue.pending.card_type, sizeof(ch.card_type) - 1);
        /* Rule 4.1.2.3 / 4.11.2 (the hand instance): Rust's audit note at
           select_card.rs:494 says `blind` is prompt text only, and the C is the
           same -- it labels the prompt and does not hide a matching card from
           the engine. The hidden-information allowance itself is 9.6.3.1.4,
           noted at the empty-reveal exit below. */
        snprintf(ch.description, sizeof(ch.description),
                 "Select %d more card(s) from hand%s", remaining, blind ? " (blind)" : "");
        for (int i = 0; i < n_acc && i < RB_MAX_ZONE; i++)
            ch.filtered_indices[i] = acc[i];
        ch.n_filtered_indices = n_acc;
        g->queue.pending = ch;
        g->queue.has_pending = 1;
        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
        return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
    }

    /* choice.rs:1578-1598 — all_indices = the accumulated picks followed by
       this answer's, then resolve them against the TARGET player's hand. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, all_pos_heap, RB_MAX_ZONE);
    if (!all_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define all_pos all_pos_heap
#else
    int all_pos[RB_MAX_ZONE];
#endif
    int n_all = 0;
    memset(all_pos, 0, RB_MAX_ZONE * sizeof(int));
    for (int i = 0; i < n_acc; i++) all_pos[n_all++] = acc[i];
    for (int i = 0; i < n_hand; i++) {
        int dup = 0;
        for (int j = 0; j < n_all; j++) if (all_pos[j] == hand_pos[i]) { dup = 1; break; }
        if (!dup && n_all < RB_MAX_ZONE) all_pos[n_all++] = hand_pos[i];
    }
    int hand_n = g->p[who].hand.n;
    const int *to_reveal = (count == 0) ? hand_pos : all_pos;
    int n_to_reveal = (count == 0) ? n_hand : n_all;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, revealed_heap, RB_MAX_ZONE);
    if (!revealed_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define revealed revealed_heap
#else
    int revealed[RB_MAX_ZONE];
#endif
    int n_revealed = 0;
    memset(revealed, 0, RB_MAX_ZONE * sizeof(int));
    for (int i = 0; i < n_to_reveal; i++) {
        int pos = to_reveal[i];
        if (pos < 0 || pos >= hand_n) continue;
        int cid = g->p[who].hand.cards[pos];
        if (n_revealed < RB_MAX_ZONE) revealed[n_revealed++] = cid;
    }
    /* choice.rs:1602-1604 — push_revealed_card for every revealed id. */
    for (int i = 0; i < n_revealed; i++)
        rb_revealed_push(g, revealed[i], RB_REVEAL_COST);
    /* choice.rs:1605-1612 — an empty skippable reveal closes the cost.
       Rule 9.6.3.1.4 / 4.11.2: a choice needing card information over the
       hidden hand is never guaranteed a matching card -- the player may treat
       it as absent -- so an empty reveal is a legal outcome; `allow_skip` is
       the prompt's own permission to close here. */
    if (n_revealed == 0 && allow_skip && !effect_started) {
        if (cur >= 0 && cur < g->queue.n_entries) {
            g->queue.entries[cur].cost_paid = 1;
            g->queue.entries[cur].optional_cost_result = 0;
        }
        if (rres) rres->selection.n_reveal_picked = 0;
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    /* choice.rs:1617-1622 logs [[log_reveal_hand:n=N]]; the C port has no rule
       log sink for it, exactly as the looked_at reveal above. */
    /* choice.rs:1624-1628 + 1636-1638 — the revealed ids become the resolver's
       selected_cards only when the effect actually reads that zone. */
    const AbilityEffect *selected_effect = g->queue.resume_eff;
    if (!selected_effect) selected_effect = rb_entry_effect(g);
    if (!selected_effect) {
        /* No resume_eff / entry effect (inline or dummy-entry path): the effect
           that consumes the reveal is parked as an owned clone in
           pending_actions (e.g. wrapper [cost, effect] or sequential tail).
           Those clones stay owned by the entry until the drain below runs. */
        int pe = (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
                     ? g->queue.choice_entry : g->queue.cur;
        if (pe >= 0 && pe < g->queue.n_entries) {
            RbQueueEntry *en = &g->queue.entries[pe];
            const AbilityEffect *first = NULL;
            for (int k = 0; k < en->pending_actions_n; k++) {
                AbilityEffect *pa = en->pending_actions[k];
                if (!pa) continue;
                if (!first) first = pa;
                if (choice_effect_uses_selected_cards(pa)) {
                    selected_effect = pa;
                    break;
                }
            }
            if (!selected_effect) selected_effect = first;
        }
    }
    RB_DEBUG_LOG( "[REVEAL_PUB] eff=%p action=%s src=%s uses=%d n_revealed=%d\n",
            (void *)selected_effect,
            (selected_effect && rb_effect_action_str(selected_effect)) ? rb_effect_action_str(selected_effect) : "-",
            (selected_effect && rb_effect_source_str(selected_effect)) ? rb_effect_source_str(selected_effect) : "-",
            choice_effect_uses_selected_cards(selected_effect), n_revealed);
    if (choice_effect_uses_selected_cards(selected_effect)) {
        self->n_selected_cards = 0;
        for (int i = 0; i < n_revealed; i++)
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                self->selected_cards[self->n_selected_cards++] = revealed[i];
    }

    /* choice.rs:1640-1671 — the any_number arm keeps prompting while hand
       positions remain.  The re-prompt's filtered_indices are the REMAINING
       positions (not the accumulated ones), so the count==0 mapping above
       resolves the display index to a hand position. */
    if (count == 0 && allow_skip && !effect_started && n_all > 0) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, remaining_pos_heap, RB_MAX_ZONE);
        if (!remaining_pos_heap) { rb_resolver_clear_choice_state_and_resume(self); return; }
#define remaining_pos remaining_pos_heap
#else
        int remaining_pos[RB_MAX_ZONE];
#endif
        int n_remaining = 0;
        memset(remaining_pos, 0, RB_MAX_ZONE * sizeof(int));
        for (int i = 0; i < hand_n; i++) {
            int taken = 0;
            for (int j = 0; j < n_all; j++) if (all_pos[j] == i) { taken = 1; break; }
            if (!taken && n_remaining < RB_MAX_ZONE) remaining_pos[n_remaining++] = i;
        }
        if (n_remaining > 0) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch, 0, sizeof(ch));
            ch.kind = RB_CHOICE_SELECT_CARD;
            ch.count = 0;
            ch.allow_skip = 1;
            ch.is_reveal = 1;
            ch.route = RB_ROUTE_SELECT_CARDS;
            ch.actor = actor;
            strncpy(ch.zone, "hand", sizeof(ch.zone) - 1);
            strncpy(ch.target_player_id, tpid, sizeof(ch.target_player_id) - 1);
            if (g->queue.pending.card_type[0])
                strncpy(ch.card_type, g->queue.pending.card_type, sizeof(ch.card_type) - 1);
            strncpy(ch.description, "Select more cards to reveal from hand (or skip to finish)",
                    sizeof(ch.description) - 1);
            for (int i = 0; i < n_remaining; i++) ch.filtered_indices[i] = remaining_pos[i];
            ch.n_filtered_indices = n_remaining;
            /* select_card.rs:817-821 -- `selection.cards` becomes all_pos
               (the accumulated picks) while `filtered_indices` carries the
               REMAINING offered positions. Persist that split for the next
               answer so the picks are not confused with the offers. */
            if (rres) {
                int nr = n_all < RB_MAX_HAND ? n_all : RB_MAX_HAND;
                rres->selection.n_reveal_picked = (int16_t)nr;
                for (int i = 0; i < nr; i++) rres->selection.reveal_picked[i] = (int16_t)all_pos[i];
            }
            g->queue.pending = ch;
            g->queue.has_pending = 1;
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    }
    /* choice.rs:1674-1683 — clear + resume. */
    if (rres) rres->selection.n_reveal_picked = 0;
    rb_resolver_clear_choice_state_and_resume(self);
#ifdef RB_PROFILE_TIGHT
#undef remaining_pos
#undef acc
#undef hand_pos
#undef all_pos
#undef revealed
#endif
}

/* Physical-source removal for revealed_cards picks lives in util.c
   (rb_remove_card_from_physical_zones), the single port of Rust
   transport.rs:186-265 remove_one_from_physical_zones. */

/* ── handle_revealed_cards_selection (choice.rs:1542) — faithful: move from revealed_cards to dst, select_action accumulation, discard_remaining ── */
void rb_resolver_handle_revealed_cards_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    /* select_card.rs:884 `ctx.mfi(&ctx.indices)` -- EVERY picked index is
       mapped through the pending choice's filtered list. This handler used to
       read only the FIRST index of a multi-card answer (`selected` is one
       number), so a "select up to N" reply moved exactly one card: the
       daisuki once-per-turn board discarded 1 of its 2 revealed cards and the
       re-yell consumed 3 deck cards instead of the pinned 5
       (blade_heart_two_or_fewer_discard_all_and_re_yell_test.rs:142-149). */
    int mapped[RB_MAX_ZONE];
    int n_mapped = 0;
    if (ctx && ctx->n > 0) {
        /* Already map_choice_index-mapped by the multi-index caller
           (choice_handle_multi_indices), which is the C spelling of Rust's
           ctx.mfi(&ctx.indices) at select_card.rs:884. */
        for (int i = 0; i < ctx->n && n_mapped < RB_MAX_ZONE; i++)
            if (ctx->indices[i] >= 0) mapped[n_mapped++] = ctx->indices[i];
    } else {
        int idx0 = selected ? atoi(selected) : -1;
        if (idx0 >= 0) idx0 = map_choice_index(&g->queue.pending, idx0);
        if (idx0 >= 0) mapped[n_mapped++] = idx0;
    }
    int idx = n_mapped > 0 ? mapped[0] : -1;
    /* The prompt offers the FILTERED list (rb_move_prompt_fill_filtered),
       while this handler indexes g->revealed_cards RAW -- map the answer
       through the pending choice's filtered indices first, exactly as the
       other answer arms do (choice.rs mapped_indices). */
    const char *dst = NULL;
    /* The destination chain: the parked effect's own destination first, then
       the mover's surviving resume slot, and only then the prompt's target --
       which is a PLAYER name ("self"), not a zone, so using it as a fallback
       sent cards to a bogus zone (measured: card 3006 placed with dst='self'
       landed in BOTH hand and waitroom). Rust reads the effect/entry
       destination, never the player field. */
    if (g->queue.resume_eff && rb_effect_dest_str(g->queue.resume_eff)) dst = rb_effect_dest_str(g->queue.resume_eff);
    else if (g->queue.resume_move_destination[0]) dst = g->queue.resume_move_destination;
    else if (g->queue.pending.target[0]) dst = g->queue.pending.target;
    if (!dst) dst = "waitroom";
    if (getenv("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[REVEAL_SEL] idx=%d n_revealed=%d dst=%s select_action=%d\n",
                idx, g->n_revealed, dst, g->queue.pending.card_type[0] != '\0');
    /* select_card.rs:907-946 -- discard the remaining revealed cards only
       when the EFFECT says discard_remaining (move/selection.rs:46 parks it
       on the Choice; the C reads it off the still-parked resume effect). The
       old code used "card_type present" as the proxy, so a filtered move
       whose card_type was empty discarded the non-matching cards the effect
       wanted to keep (Q251 mixed pool: the [Score] live left the pool). */
    const char *dr_text = g->queue.resume_eff
                              ? rb_effect_extra(g->queue.resume_eff, "discard_remaining")
                              : NULL;
    int discard_remaining = dr_text
                                ? (!strcmp(dr_text, "true") || !strcmp(dr_text, "1"))
                                : 0;
    if (n_mapped > 0) {
        /* transport.rs:305-331 -- take the picks out of revealed_cards in
           DESCENDING index order, keeping each card's reveal kind (Yell vs
           Ability/Cost) beside it; then transport.rs:332-337 removes ALL
           picked cards from their physical zones BEFORE placing any
           (transport.rs:338-360). The old single-phase take+place let a
           second copy of the same id take the first copy back out of the
           waitroom, losing one card of a duplicate-id pick. */
        for (int k = 0; k < n_mapped; k++)
            for (int j = k + 1; j < n_mapped; j++)
                if (mapped[j] > mapped[k]) { int t = mapped[k]; mapped[k] = mapped[j]; mapped[j] = t; }
        int moved_ids[RB_MAX_ZONE];
        unsigned char moved_yell[RB_MAX_ZONE];
        int n_moved = 0;
        for (int k = 0; k < n_mapped; k++) {
            int pos = mapped[k];
            if (pos < 0 || pos >= g->n_revealed) continue;
            int cid = g->revealed_cards[pos];
            moved_yell[n_moved] = (unsigned char)rb_revealed_is_yell_at(g, pos);
            rb_revealed_remove_at(g, pos);
            moved_ids[n_moved++] = cid;
        }
        for (int k = 0; k < n_moved; k++)
            rb_remove_card_from_physical_zones(g, moved_ids[k], !moved_yell[k]);
        for (int k = 0; k < n_moved; k++) {
            int cid = moved_ids[k];
            rb_choice_send_to_dst(g, actor, cid, dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            /* select_card.rs:895-897 -- `self.selection.moved_cards.extend(moved)`.
               The C Selection relay is g->resolution_moved (read first by
               resolve_moved_cards_source, condition.c), so a following
               conditional_on_result 「1枚以上控え室に置かれた場合」 sees the cards
               this answer moved. Without it moved_n read 0 and DIA's re-yell
               followup never ran (parity_yell order_filler_deck_dia_first). */
            rb_resolver_moved_push(g, cid);
            /* select_card.rs:897 `self.selection.moved_cards.extend(moved)`:
               the C relay of selection.moved_cards is g->recently_moved. Without
               it selection_targets_still_valid (resource.rs:1731-1758) still
               considered the revealed pick a valid blade recipient and the
               following gain_resource handed the blade to the card in hand
               instead of the activating member (parity_cost_and_effect O2:
               maki's ブレード×3 went to the recovered card, got 0 on maki). */
            if (g->n_recently_moved < RB_MAX_RECENTLY_MOVED)
                g->recently_moved[g->n_recently_moved++] = cid;
        }
        if (discard_remaining) {
            /* if destination is discard_remaining, move rest */
            for (int i=g->n_revealed-1;i>=0;i--) {
                int rcid=g->revealed_cards[i];
                rb_choice_send_to_dst(g, actor, rcid, "waitroom");
            }
            rb_clear_revealed_cards(g);
        }
    } else if (idx < 0) {
        /* skip: if allow_skip and discard_remaining, clear revealed */
        if (g->queue.pending.allow_skip) rb_clear_revealed_cards(g);
    }
    /* select_card.rs:947-957 --
          // When user skips an optional revealed_cards selection, clear any
          // pending sequential actions (e.g. re_yell should not fire after skip).
          let is_opponent_action = ctx.target_player_id.as_deref() == Some("opponent");
          if ctx.indices.is_empty() && ctx.allow_skip && ctx.count > 0
              && !is_opponent_action && moved.is_empty()
          { gs.ability_queue.take_pending_actions(); }
       Without it the parked sequential tail [re_yell, perform_yell] ran after a
       DECLINED optional discard (parity_jidou_move_yell
       daisuki_skip_discard_no_re_yell: got 1 expected 0). */
    if (n_mapped == 0 && ctx && ctx->allow_skip && ctx->count > 0 &&
        strcmp(ctx->target_player_id, "opponent") != 0) {
        rb_queue_take_pending_actions(g);
    }
    (void)ctx;
    /* The answer must resume the parked batch, not just drain the queue: the
       conditional_on_result that raised this reveal parked its `finish`
       continuation in entry.pending_actions (compound.c, Rust
       conditional_on.rs:39-45), and only rb_resolver_resume_pending_actions
       consumes it. With a plain drain the followup (Umi's draw-if-no-live) was
       dropped. */
    rb_resolver_clear_choice_state(self);
    rb_resolver_resume_pending_actions(self);
}

/* ── handle_success_live_zone_selection (choice.rs:1603) — faithful: move from success zone with validation ── */
void rb_resolver_handle_success_live_zone_selection(RbAbilityResolver *self, GameState *g,
                                                  const RbSelectionContext *ctx, const char *selected) {
    (void)ctx;
    int pl = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, "success", ids, RB_MAX_ZONE);
    if (idx >= 0 && idx < n) {
        int cid = ids[idx];
        /* The producing effect's own destination first (Rust parks it ON the
           Choice, selection.rs:45); the C slot is resume_move_destination,
           which rb_move_prompt_carry_resume_context writes for every move
           prompt. resume_eff is already cleared when the answer arrives, so the
           old body silently fell back to the waitroom and a success-zone
           selection destined for the hand parked the card in the waitroom
           (parity_zone_source F). */
        const char *dst = NULL;
        if (g->queue.resume_eff && rb_effect_dest_str(g->queue.resume_eff))
            dst = rb_effect_dest_str(g->queue.resume_eff);
        else if (g->queue.resume_move_destination[0])
            dst = g->queue.resume_move_destination;
        else
            dst = "waitroom";
        rb_move_card(g, pl, cid, "success", dst, -1);
        if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_entry_cost_reveal (choice.rs:1651) — faithful: reveal hand card for cost, handle filtered_indices, any_number ── */
void rb_resolver_handle_entry_cost_reveal(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int cur = g->queue.cur;
    int cost_count = g->queue.pending.count;
    int is_any = (cost_count==0 && g->queue.pending.allow_skip);
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, actor, "hand", ids, RB_MAX_ZONE);
    if (idx >=0 && idx < n) {
        int cid = ids[idx];
        rb_revealed_push(g, cid, RB_REVEAL_COST);
        if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
        /* cost reveal also counts toward cost tracking */
        if (cur>=0) g->queue.entries[cur].optional_cost_result=1;
        if (is_any && g->n_revealed < n) {
            /* any_number re-prompt for reveal */
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
            if (!ch_heap) return;
#define ch (*ch_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
            ch.count=0; ch.allow_skip=1; strncpy(ch.target,"reveal",sizeof(ch.target)-1);
            ch.actor=actor;
            g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
        if (!is_any && self->n_selected_cards < cost_count) {
            int rem = cost_count - self->n_selected_cards;
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_VAR(RbChoice, ch2_heap);
            if (!ch2_heap) return;
#define ch (*ch2_heap)
#else
            RbChoice ch;
#endif
            memset(&ch,0,sizeof(ch));
            ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"hand",sizeof(ch.zone)-1);
            ch.count=rem; ch.allow_skip=0; strncpy(ch.target,"reveal",sizeof(ch.target)-1);
            ch.actor=actor;
            g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
        }
    } else if (idx < 0 && g->queue.pending.allow_skip) {
        if (cur>=0) g->queue.entries[cur].optional_cost_result=0;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* ── handle_looked_at_selection (choice.rs:1749) — faithful: select from looked_at pool, handle is_select_action, any_number ── */
/* Q86 / Q122 (select_card.rs:1136-1149): once the taken cards leave the
   looked-at pool and the source deck is empty, the refresh happens at the
   next check timing (Rule 10.2.2.1); a pure look/rearrange on the deck does
   not refresh until cards actually leave the deck zone. */
void rb_resolver_handle_looked_at_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int actor = choice_pending_seat(g, g->active);
    int idx = selected ? atoi(selected) : -1;
    int is_select = (g->queue.pending.card_type[0] != '\0');
    int ids[RB_MAX_ZONE];
    int n = rb_looked_at_pool(g, actor, ids, RB_MAX_ZONE);
    if (idx >=0 && idx < n) {
        int cid = ids[idx];
        if (is_select) {
            if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
            /* any_number handling for looked_at */
            int total = g->queue.pending.count;
            int is_any = (total==0 && g->queue.pending.allow_skip);
            if (is_any) {
                /* re-prompt if more cards remain */
                if ((int)self->n_selected_cards < n) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
                    if (!ch_heap) return;
#define ch (*ch_heap)
#else
                    RbChoice ch;
#endif
                    memset(&ch,0,sizeof(ch));
                    ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"looked_at",sizeof(ch.zone)-1);
                    ch.count=0; ch.allow_skip=1; ch.actor=actor;
                    g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
                }
            } else if (total > 0 && (int)self->n_selected_cards < total) {
                int rem = total - self->n_selected_cards;
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_VAR(RbChoice, ch_heap);
                if (!ch_heap) return;
#define ch (*ch_heap)
#else
                RbChoice ch;
#endif
                memset(&ch,0,sizeof(ch));
                ch.kind=RB_CHOICE_SELECT_CARD; strncpy(ch.zone,"looked_at",sizeof(ch.zone)-1);
                ch.count=rem; ch.allow_skip=0; ch.actor=actor;
                g->queue.pending=ch; g->queue.has_pending=1; return;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
            }
            /* move looked_at cards to revealed for later handling */
            for (int i=0;i<self->n_selected_cards;i++) rb_revealed_push(g, self->selected_cards[i], RB_REVEAL_ABILITY);
        } else {
            /* move directly to discard/energy etc. */
            const char *dst = g->queue.pending.target[0] ? g->queue.pending.target : "waitroom";
            rb_choice_send_to_dst(g, actor, cid, dst);
            if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
        }
    } else if (idx < 0 && g->queue.pending.allow_skip) {
        /* skip for any_number: finalize */
        if (self->n_selected_cards>0) for(int i=0;i<self->n_selected_cards;i++) rb_revealed_push(g, self->selected_cards[i], RB_REVEAL_ABILITY);
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* Rust misc.rs:1408-1411: the target-selection prompt carries `filtered_indices` = the
   STAGE SLOT positions of the filter-matching candidates, so the player's answer indexes
   the candidate list (Rust choice.rs:2044 `ctx.mfi`) rather than the raw stage. The C
   producers of this choice (src/ability/effects/misc.c `try_create_target_selection_choice`,
   src/engine.c gain_resource fallback) leave the field empty, so derive it here from the
   choice's own declared card_type / group filter — the same filter the answer is validated
   against below. A choice that already carries filtered_indices is left untouched. */
static void stage_build_filtered_slots(GameState *g, int pl) {
    RbChoice *ch = &g->queue.pending;
    if (ch->n_filtered_indices > 0) return;                 /* producer narrowed it */
    if (!ch->card_type[0] && !ch->filter_group[0]) return;  /* nothing declared to filter on */
    int n = 0;
    for (int slot = 0; slot < RB_STAGE_SIZE && n < RB_MAX_ZONE; slot++) {
        int cid = g->p[pl].stage[slot];
        if (cid == RB_EMPTY_SLOT || cid < 0) continue;
        if (ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) continue;
        if (ch->filter_group[0] && !choice_card_matches_group_csv(cid, ch->filter_group)) continue;
        ch->filtered_indices[n++] = slot;
    }
    if (n > 0) ch->n_filtered_indices = n;
}

/* Rust choice.rs:1006-1008 — `validate_card` is `choice.as_filter().matches`, i.e. the
   SelectCard choice's own card_type + group_names + characters. Applied per picked card
   exactly like the Rust handler does before pushing it onto the selection pool. The
   group is matched CSV-aware (choice_card_matches_group_csv) and the name list
   through rb_card_matches_characters, both of which Rust reaches via
   util::matching_indices (util.rs:1274) on the same filter. */
static int stage_choice_accepts(const GameState *g, int cid) {
    const RbChoice *ch = &g->queue.pending;
    if (ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) return 0;
    if (ch->filter_group[0] && !choice_card_matches_group_csv(cid, ch->filter_group)) return 0;
    if (ch->n_characters > 0) {
        const char *names[16];
        for (int i = 0; i < ch->n_characters && i < 16; i++) names[i] = ch->characters[i];
        if (!rb_card_matches_characters(cid, names, ch->n_characters)) return 0;
    }
    return 1;
}

/* Publish a validated stage pick into the GameState-level selection pool. The C resume
   path builds a stack-local RbAbilityResolver (rb_resume_with_choice_indices_internal),
   so the resolver's own selected_cards dies with the frame; GameState.selected_cards is
   the pool the deferred target-selection effect reads back (choice.c:2574). */
static int stage_publish_selected(GameState *g, int cid) {
    if (getenv("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[SEL_PUB] cid=%d n_before=%d\n", cid, g->n_selected_cards);
    for (int i = 0; i < g->n_selected_cards; i++)
        if (g->selected_cards[i] == cid) return 0;
    if (g->n_selected_cards >= RB_MAX_RECENTLY_MOVED) return 0;
    g->selected_cards[g->n_selected_cards++] = cid;
    return 1;
}

/* Rust misc.rs:1412-1413 — the effect saved for the target-selection prompt has
   target_count CLEARED, so re-running it applies the resource to the cards the player
   picked (Rust misc.rs:1840-1841) instead of re-deriving targets from the stage.
   `extra_int` in misc.c treats an empty value as absent, so blanking the value is the
   faithful C equivalent of `saved.set_target_count(None)`. */
static void stage_saved_effect_clear_target_count(AbilityEffect *e) {
    if (!e) return;
    if (rb_effect_has_extra(e, "target_count")) rb_effect_set_extra(e, "target_count", NULL);
}

void rb_resolver_handle_stage_selection(RbAbilityResolver *self, GameState *g,
                                      const RbSelectionContext *ctx, const char *selected) {
    /* Faithful port of choice.rs:2011 handle_stage_selection, is_select_action branch.
       Rust maps the answer through SelectionContext::mfi (choice.rs:2044) — i.e.
       through the choice's filtered_indices, which the target-selection producer fills
       with STAGE SLOT positions (Rust misc.rs:1408-1411) — and then reads
       player.stage.stage[slot] by slot (choice.rs:2057-2058), validating each card
       against the choice filter (choice.rs:2060). The previous C body instead used the
       raw answer as an index into a COMPACTED stage-card list and only pre-filtered for
       one hard-coded pending.target string, so any choice carrying filtered_indices
       resolved to the wrong member and the pick never reached the effect that consumes
       it. For is_select_action we record the selection (no immediate zone move); the
       effect moves/consumes it later. Otherwise we move stage cards to dst. */
    if (!self || !g) return;
    /* C6 / choice.rs:2174 — `match self.awaiting.stage_select_intent.take()`.
     * Rust DISPATCHES on the prompt's declared intent before anything else, and
     * takes it, so the value is consumed by this answer alone. The C had no
     * reader at all (MEASURED 0: `bash tools/zz_refs.sh s_stage_select_intent`
     * found the declaration and two writers only), so the ChangeStateWait
     * producer in cost.c -- which is Rust's handlers.rs:965-966 -- reached
     * this function with nothing to say what the prompt WAS, and both of its
     * prompt sites leave `pending.target` EMPTY (cost.c:1623-1636 and
     * :2300-2322), so the only intent test available here, the
     * `!strcmp(ch->target, "change_state")` guess at choice.c:1938, could never
     * fire for them: the members the player picked to be put to WAIT were moved
     * to `dst` below instead.
     *
     * choice.rs:2175-2189, verbatim:
     *     Some(StageSelectIntent::ChangeStateWait) => {
     *         if !cards.is_empty() && entry.is_some_and(|e| !e.effect_started) {
     *             for &cid in &cards {
     *                 gs.mods.add_orientation_modifier(cid, "wait");
     *                 gs.last_cost_waited_members.push(cid);
     *             }
     *         }
     *         // Effect phase: the stored ChangeState pending-action re-applies.
     *     }
     * The effect_started guard is load-bearing: after the effect has started
     * Rust deliberately does NOT wait here, leaving it to the re-driven
     * ChangeState (this port's state.c "Honour prior selected_cards relay").
     *
     * Take it ONCE per call and consume it on BOTH the is_select and the plain
     * arm, since which of the two runs is a property of the ANSWER path and not
     * of the intent: Rust takes at :2174 before the `is_select_action` test. */
    int stage_intent = rb_cost_take_stage_select_intent(g);
    int pl = rb_resolve_target_player(g, g->queue.pending.target_player_id[0] ?
                                      g->queue.pending.target_player_id : "self");
    if (pl < 0 || pl > 1) pl = choice_master_seat(g, g->active);
    /* choice.rs:2011 `if ctx.is_select_action {` -- a property of the CHOICE,
       set by the emitter (.is_select_action(true)), never derived from the
       filter fields. The C's proxy was "the prompt carries a card_type", which
       is true of an ordinary MOVE prompt too (stage discard carries
       member_card), so the sacrifice in PL!S-bp3-006-R+'s effect recorded the
       pick and returned WITHOUT moving anyone (parity_cost_and_effect N1).
       A move prompt is recognisable by its own resume context: the producer
       rb_move_prompt_card_selection always writes queue.resume_move_destination
       (move.c:688-720), and no select prompt does. Intents and saved
       target-selection effects are the other select carriers.
       NOTE: the pending target cannot be used -- a move prompt copies the
       effect's target ("self"/"opponent") onto it too (move.c:1135-1137). */
    int from_move_prompt = g->queue.resume_move_destination[0] != '\0';
    /* A change_state target prompt is a SELECT, not a move, whatever a
       previous move prompt left in the sticky slot. state.c stamps
       target="change_state" on the choice it raises (state.c:592) and parks the
       effect for re-execution; the route field cannot separate the two because
       state.c sets RB_ROUTE_SELECT_CARDS as well. Without this, the pick was
       dropped as if it were a move and the deferred change_state re-ran with
       n_sel=0, re-prompting for ever (measured: rb_engine auto-match stalled at
       turn 6 with mv_dst='discard' left over from another card's move). */
    int is_change_state_select = !strcmp(g->queue.pending.target, "change_state");
    /* `resume_move_destination` is a STICKY queue slot (move.c:743-747 says so
       outright): an answer that consumed it does not clear it, so the NEXT
       prompt inherits it. Measured on F_q106: kanon's discard-to-hand answer
       left 'hand' behind, and the second kanon's target-selection prompt was
       then read as a plain move prompt -- the pick was dropped and the parked
       invalidate effect re-ran with n_sel=0 for ever. The move producer also
       stamps RB_ROUTE_SELECT_CARDS on the choice it raises
       (move.c:1199), and a target-selection prompt carries route NONE
       (measured [RESUME_ANY] route=0), so the route is the per-choice half of
       the test that the sticky slot cannot provide. Rust needs neither: the
       flag is a field of the Choice itself (types.rs:122). */
    int is_plain_move_prompt = from_move_prompt && !stage_intent &&
                               g->queue.target_selection_eff == NULL &&
                               g->queue.pending.route == RB_ROUTE_SELECT_CARDS &&
                               !is_change_state_select;
    int is_select = (g->queue.pending.card_type[0] != '\0') &&
                    !is_plain_move_prompt; /* proxy for is_select_action */
    if (getenv("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[STAGE_ANS] intent=%d tse=%p mv_dst='%s' eff=%s ct='%s' is_select=%d target='%s'\n",
                stage_intent, (void *)g->queue.target_selection_eff,
                g->queue.resume_move_destination,
                (g->queue.resume_eff && rb_effect_action_str(g->queue.resume_eff))
                    ? rb_effect_action_str(g->queue.resume_eff) : "-",
                g->queue.pending.card_type, is_select, g->queue.pending.target);
    int idx = selected ? atoi(selected) : -1;
    if (stage_intent == 2) {
        /* stage_discard.rs:388-436 -- StageSelectIntent::PlaceEnergyDeckUnder.
           The producer (effects/misc.c h_place_energy_under_member, Rust
           energy.rs:442-466) parked the effect and asked WHICH member. Place
           `count` energy from the deck under that member, record the movement
           events (Rust :417-431) and finish. */
        const AbilityEffect *eff = g->queue.resume_eff
                                       ? g->queue.resume_eff : rb_entry_effect(g);
        if (eff && idx >= 0) {
            stage_build_filtered_slots(g, pl);
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int want = eff->count > 0 ? eff->count : 1;
                int placed[RB_MAX_ZONE]; int np = 0;
                for (int k = 0; k < want && np < RB_MAX_ZONE; k++) {
                    if (g->p[pl].energy_deck.n == 0) break;
                    /* Bag::draw is index 0 (core/zones.rs:1196-1206). */
                    int eid = g->p[pl].energy_deck.cards[0];
                    for (int j = 0; j < g->p[pl].energy_deck.n - 1; j++)
                        g->p[pl].energy_deck.cards[j] = g->p[pl].energy_deck.cards[j + 1];
                    g->p[pl].energy_deck.n--;
                    rb_stage_place_under_card(&g->p[pl], slot, eid);
                    placed[np++] = eid;
                }
                for (int k = 0; k < np; k++)
                    rb_record_card_movement(g, placed[k], RB_ZONEID_ENERGY_DECK,
                                            RB_ZONEID_UNDER_MEMBER, pl, 0);
                if (np > 0) {
                    for (int k = 0; k < np && self->n_moved_cards < RB_MAX_RECENTLY_MOVED; k++)
                        self->moved_cards[self->n_moved_cards++] = placed[k];
                    rb_recalc_constants(g);
                }
            }
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    if (stage_intent) {
        /* the ChangeStateWait card set, collected first so the wait is applied
         * to exactly the validated cards and not to the raw answer */
        int waited[RB_STAGE_SIZE];
        int n_waited = 0;
        if (idx >= 0) {
            stage_build_filtered_slots(g, pl);
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int cid = g->p[pl].stage[slot];
                if (cid != RB_EMPTY_SLOT && cid >= 0 && stage_choice_accepts(g, cid)) {
                    /* choice.rs:2160 — dedup against selection.cards. The C's
                     * single-answer path holds at most one card here, so this is
                     * the same test with a one-element vec. */
                    int dup = 0;
                    for (int k = 0; k < self->n_selected_cards; k++)
                        if (self->selected_cards[k] == cid) dup = 1;
                    if (!dup) waited[n_waited++] = cid;
                }
            }
        }
        int cur_i = g->queue.cur;
        int eff_started = (cur_i >= 0 && cur_i < g->queue.n_entries)
                          ? g->queue.entries[cur_i].effect_started : 0;
        if (n_waited > 0 && !eff_started) {
            for (int i = 0; i < n_waited; i++) {
                rb_set_orientation(g, waited[i], "wait");
                if (g->n_last_cost_waited_members < RB_STAGE_SIZE)
                    g->last_cost_waited_members[g->n_last_cost_waited_members++] =
                        (int16_t)waited[i];
            }
        }
        /* choice.rs:2189 — "Effect phase: the stored ChangeState pending-action
         * re-applies with wait-immunity filtering", then the arm falls out of
         * the match and the enclosing function returns Ok(()) at :2319. The C's
         * spelling of "return Ok(())" is the same
         * clear_choice_state_and_resume every other arm below uses. No card is
         * moved to `dst`: on this intent the prompt IS the state change. */
        /* Inline activation remainder: the C inline debut path parks the
           ability's EFFECT in queue.deferred (engine.c:1027-1034) because it
           has no queue entry to re-drive; after the cost's target prompt is
           answered that effect is the remaining resolution and must run here. */
        if (!rb_has_pending_choice(g) && g->queue.deferred) {
            AbilityEffect *d = g->queue.deferred;
            g->queue.deferred = NULL;
            int host2 = g->queue.resume_host;
            /* Rust publishes `gs.activating_card` for the WHOLE resolution
               (resolver.rs:1317); the C restores it when the activation frame
               unwinds, so a deferred effect answering a cost prompt read the
               stale 0. The baton-touch arm's cost comparison reads it
               (condition.c:2816) and its guard is `act >= 0`, so 0 passed as a
               REAL card id: PL!HS-bp2-009-P compared the replaced member's cost
               against card 0 and the gate failed. Restore the host for the run
               and put it back afterwards -- the same rule as the continuation
               walk (choice.c:6485-6492). */
            int saved_act = g->activating_card;
            if (host2 >= 0) g->activating_card = host2;
            int dat = rb_effect_action_type(d);
            if (rb_effect_action_str(d) && (dat == RB_ACTION_PAY_ENERGY ||
                              dat == RB_ACTION_ACTIVATION_COST))
                rb_pay_cost(g, pl, d);
            else
                rb_execute_effect_ex(g, pl, d, host2);
            g->activating_card = saved_act;
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    if (is_select) {
        stage_build_filtered_slots(g, pl);
        if (idx < 0) {
            /* Rust choice.rs:2018-2020 / stage_discard.rs:213-254 — an empty answer
               takes the pending commands and clears the selection pool (skip of an
               optional target choice). Taking the parked batch is what stops the
               effect from being re-applied with an empty selection.
               Rule 9.6.3.1.3: a target that was not chosen is not selected, and
               the effects involving it are ignored. */
            if (getenv("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[STAGE_SKIP] target='%s' deferred=%p pend_n=%d n_sel=%d\n",
                        g->queue.pending.target, (void *)g->queue.deferred,
                        (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                            ? g->queue.entries[g->queue.cur].pending_actions_n : -1,
                        self->n_selected_cards);
            self->n_selected_cards = 0;
        } else {
            /* ctx.mfi(&ctx.indices): the answer indexes filtered_indices, which hold
               stage SLOT positions — read player.stage.stage[slot], not a compacted list. */
            int slot = map_choice_index(&g->queue.pending, idx);
            if (slot >= 0 && slot < RB_STAGE_SIZE) {
                int cid = g->p[pl].stage[slot];
                if (cid != RB_EMPTY_SLOT && cid >= 0 && stage_choice_accepts(g, cid)) {
                    RB_DEBUG_LOG( "[STAGE_TARGET_RESULT] pick=%d slot=%d cid=%d target=%s\n",
                            idx, slot, cid, g->queue.pending.target);
                    if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                        self->selected_cards[self->n_selected_cards++] = cid;
                    /* Publish to the GameState pool so the saved target-selection effect
                       re-executed by the resume consumes THIS pick. */
                    stage_publish_selected(g, cid);
                } else {
                    RB_DEBUG_LOG( "[STAGE_TARGET_RESULT] pick=%d slot=%d rejected\n", idx, slot);
                }
            }
        }
        rb_resolver_clear_choice_state_and_resume(self);
        return;
    }
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, "stage", ids, RB_MAX_ZONE);
    if (idx >= 0 && idx < n) {
        int cid = ids[idx];
        const char *dst = (g->queue.resume_eff && rb_effect_dest_str(g->queue.resume_eff))
                              ? rb_effect_dest_str(g->queue.resume_eff) : "waitroom";
        rb_move_card(g, pl, cid, "stage", dst, idx);
        if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
        /* stage_discard.rs:503 -- gs.set_recently_moved_batch(valid_ids,
           Some("stage")). The following step's cost_reference:
           previous_moved_card prices against THIS batch, so without it the
           hand cost card from the previous cost step was the "previous moved"
           and 4+2=6 rejected the real cost-11 summon
           (parity_cost_and_effect N1). */
        g->n_recently_moved = 0;
        g->recently_moved[g->n_recently_moved++] = cid;
    }
    rb_resolver_clear_choice_state_and_resume(self);
}

/* Faithful port of choice.rs:2038 filter_discard_by_budget.
   Computes remaining_budget = cost_total - sum(selected cost), then filters
   waitroom indices by cost <= remaining_budget when operator is "<=".
   Mirrors Rust signature (remaining_budget, Vec<usize>) as out_remaining + return count;
   pending indices are written to out_indices. */
int rb_resolver_filter_discard_by_budget_full(RbAbilityResolver *self, GameState *g,
                                              int cost_total, const char *cost_total_op,
                                              int *out_remaining, int *out_indices, int max_out) {
    if (!self || !g || !out_indices || max_out<=0) { if(out_remaining) *out_remaining=-1; return 0; }
    int spent = 0;
    for (int i=0;i<self->n_selected_cards;i++) {
        int cid = self->selected_cards[i];
        Card c; if (rb_decode_card_by_index((uint32_t)cid, &c)==0) { spent += c.cost; rb_free_card(&c); }
        else { /* fallback: use 0 cost if not decoded */ }
    }
    int remaining = -1;
    int use_budget = 0;
    if (cost_total >= 0) {
        if (cost_total_op && !strcmp(cost_total_op, "<=")) use_budget = 1;
        else if (!cost_total_op) use_budget = 1; /* Rust: None => is_some() */
        remaining = cost_total - spent;
        if (remaining < 0) remaining = 0;
    }
    if (out_remaining) *out_remaining = remaining;
    int ids[RB_MAX_ZONE]; int n = rb_zone_cards(g, choice_pending_seat(g, 0), "waitroom", ids, RB_MAX_ZONE);
    int out_n = 0;
    for (int i=0;i<n && out_n < max_out;i++) {
        if (use_budget) {
            Card c; if (rb_decode_card_by_index((uint32_t)ids[i], &c)!=0) continue;
            int cost = c.cost; rb_free_card(&c);
            if (cost > remaining) continue;
        }
        out_indices[out_n++] = i;
    }
    return out_n;
}
int rb_resolver_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int budget) {
    int rem; int out[16]; int n = rb_resolver_filter_discard_by_budget_full(self,g,budget,"<=", &rem, out, 16);
    (void)rem; return n;
}

/* ── handle_discard_selection helpers ───────────────────────────────────
 *
 * choice.rs:2326-2613 (handle_discard_selection) threads FOUR things through
 * every arm of this function that the C collapsed onto `g->queue.actor` and a
 * hand-rolled remove-then-place pair:
 *
 *   1. `ctx.target_player_id.as_deref().unwrap_or("self")` — the SEAT the
 *      effect names, resolved with `gs.resolve_target_player` (G6). Every
 *      waitroom read (:2340, :2355, :2433, :2477, :2529, :2584) and every
 *      write (execute_selected_cards_from_zone's own `&target` argument,
 *      :2471, :2605) goes through it. The C used the seat that ANSWERED, so a
 *      target="opponent" prompt read the answering player's discard and wrote
 *      the answering player's stage. Compounded with the placement failure
 *      below, that made an opponent-labelled prompt DELETE the answering
 *      player's card.
 *   2. `self.awaiting.choice.destination` / `ctx.destination` — the effect's
 *      own destination (selection.rs:45). `queue.resume_move_destination` is
 *      the C spelling of it; `rb_move_prompt_carry_resume_context` (move.c:493)
 *      writes it from the same effect, unconditionally.
 *   3. `self.finalize_card_movement(..., state_change, ...)`
 *      (move/mod.rs:2490-2572) — the post-move side effects. Skipping it is why
 *      `queue.resume_move_state` had two writers and no reader, so an appeared
 *      member was never in wait and its own 登場 never fired.
 *   4. `execute_selected_cards_from_zone`'s filter pass — the answer is
 *      re-validated against the PROMPT's card_type / cost_limit / cost_total /
 *      group / characters, not accepted blindly.
 */

/* move.c's twin of Rust effects/move/mod.rs:2494 `finalize_card_movement`. Declared
 * here rather than in rabuka.h because move.c owns it and this file only
 * started calling it once the choice path had to run the real finalizer. */
void rb_move_finalize_card_movement(GameState *g, int actor,
                                    const int *moved_cards, int n_moved,
                                    const char *destination, const char *source,
                                    const char *state_change, const char *target);

/* The SEAT a discard/waitroom SelectCard names. `target_player_id` is the
 * Choice field Rust's `prompt_card_selection` fills from
 * `effect.action_by` (selection.rs:39-43) and `rb_resolver_handle_select_target`'s
 * emitter mirrors into `target`; `target` alone is the fallback for producers
 * that only stamp the seat there. "self" is the MASTER seat
 * (game_state_abilities.c:827 `rb_resolve_master_id` = g->active), NOT seat 0 —
 * `rb_resolve_target_player` hard-codes "self" to 0 and is therefore wrong for
 * the second leg of a target="both" effect resolved on P2's turn. */

/* Mirror util::target_player_index (engine/src/ability/util.rs, reached from
 * choice.rs:1413 / :1490 / :2137 as `gs.resolve_target_player(target)`), whose
 * rule is engine/src/core/game_state/abilities.rs:2962-2981:
 *
 *     ("self",     master_p2) => player2 | ("self",     _) => player1
 *     ("opponent", master_p2) => player1 | ("opponent", _) => player2
 *     ("p1" | "player1")      => player1   ("p2" | "player2") => player2
 *
 * TWO divergences from that rule were here.
 *
 * 1. "p2"/"player2" were folded into the OPPONENT arm and XOR'd off the
 *    master. They are LITERAL seat names in Rust, so "p2" is always seat 1
 *    whatever the master is. That is what sent the deferred half of
 *    「自分と相手はそれぞれ、自身の控え室から…�� to the wrong seat.
 * 2. The master was `g->active`, the TURN player. It is
 *    `ability_master_id()` — the CURRENT QUEUE ENTRY's player_id
 *    (abilities.rs:2900-2904), with `owner_of_card(activating_card)` as the
 *    fallback (abilities.rs:2911-2914). rb_resolve_master_id (below) is that
 *    pair; it was g->active.
 */
static int choice_effect_target_seat(const GameState *g, int answering_seat)
{
    const char *t = NULL;
    if (g) {
        if (g->queue.pending.target_player_id[0]) t = g->queue.pending.target_player_id;
        else if (g->queue.pending.target[0])     t = g->queue.pending.target;
    }
    int master = g ? rb_resolve_master_id(g) : 0;
    if (master < 0 || master > 1)
        master = (answering_seat >= 0 && answering_seat <= 1) ? answering_seat : 0;
    if (!t || !t[0]) return master;
    /* abilities.rs:2964-2968 — only "self" and "opponent" are relative; every
     * other spelling, including "both" and anything unrecognised, is resolved
     * as Rust's match does, which returns player1 for the relative pair and
     * player1 for the rest. */
    if (!strcmp(t, "opponent")) return master ^ 1;
    if (!strcmp(t, "self"))    return master;
    int pl = rb_resolve_target_player(g, t);
    return (pl >= 0 && pl <= 1) ? pl : master;
}

/* `Choice.destination` (selection.rs:45). `queue.resume_move_destination` is
 * the C slot for it and the move-side producer writes it from the very same
 * effect, so it is always this prompt's own destination.
 *
 * The old code preferred `g->queue.resume_eff->destination` over it. That
 * pointer is the producing AbilityEffect (move.c:539 `resume_eff = e`) and on
 * the inline 登場 path the effect tree is a `Ability ab` LOCAL of
 * `rb_play_member` (engine.c:1159-1190) that has already returned by the time
 * the answer arrives — a use-after-return read on every discard answer. When no
 * destination is named, Rust falls back to the DISCARD (effects/move/mod.rs:2810-2830,
 * as documented in move.c:486-492); the C fell back to `pending.target`, which
 * holds the SEAT ("self"/"opponent"), i.e. it asked for a zone literally named
 * "self", which `zone_bag` cannot resolve — the third way this path could lose a
 * card. */
static const char *choice_effect_destination(const GameState *g)
{
    if (g->queue.resume_move_destination[0]) return g->queue.resume_move_destination;
    return "discard";
}

/* `state_change` (Rust's `finalize_card_movement` third-from-last argument).
 * `queue.resume_move_state` is the queue's own copy of it and is what the
 * emitters stamp (choice.c's conditional-choice emitter at :2790 reads the
 * effect's `state_change` extra into it); it had TWO writers and NO reader,
 * which is why no appeared member was ever in wait. When the writer that
 * produced this particular prompt did not run, fall back to the effect the
 * queue parked — the same read the old destination lookup performed — and
 * MEMOISE it into resume_move_state so a re-prompt keeps it. */
static const char *choice_effect_state_change(GameState *g)
{
    if (g->queue.resume_move_state[0]) return g->queue.resume_move_state;
    const char *sc = NULL;
    if (g->queue.resume_eff) sc = rb_effect_extra(g->queue.resume_eff, "state_change");
    if (sc && sc[0])
        strncpy(g->queue.resume_move_state, sc, sizeof(g->queue.resume_move_state) - 1);
    return sc;
}

/* execute_selected_cards_from_zone's filter pass (effects/move/mod.rs:2656-2803 in
 * Rust; the C twin of the same pass is move.c:1852-1865). The picked card is
 * re-validated against the PROMPT's own filter rather than trusted, so an
 * answer that slips past the displayed candidate list cannot move a card the
 * ability is not allowed to touch. */
static int choice_discard_pick_legal(const RbChoice *ch, int cid)
{
    if (ch->card_type[0] && !rb_card_matches_type(cid, ch->card_type)) return 0;
    /* Rust's `ctx.cost_limit` is an `Option<u8>` and the C's RbChoice cannot
     * represent None distinctly from Some(0): rb_emit_choice zeroes the struct
     * and the producer only writes the field when the ability carries the extra
     * (move.c:501-509), so "0 with no operator" is the ABSENT case. Read as a
     * limit it demands "cost <= 0" and rejects every card in the zone, which
     * turns a perfectly good answer into "no legal pick" and silently drops the
     * move — measured as 3 bp7 cases (wien x2, kanon_one_per_group) going from
     * ok to FAILED. */
    if (ch->cost_limit > 0 || ch->cost_limit_op[0]) {
        if (!rb_card_matches_cost_limit(cid, ch->cost_limit,
                                        ch->cost_limit_op[0] ? ch->cost_limit_op : "<="))
            return 0;
    }
    /* cost_total is a BUDGET applied when building the candidate list and
       reprompts (Rust stage_discard.rs:520-554 filter_discard_by_budget), NOT
       a per-card re-validation on the answer. Rust's handle_discard_selection
       takes `_validate_card` and ignores it, and execute_selected_cards_from_zone
       builds a SelectionFilter (move/handlers.rs:407-421) with cost_limit but
       no cost_total. Re-checking a single card's cost against cost_total with
       only the operator's FIRST char ('<' from "<=") rejected a cost-4 card
       under "合計が4以下" (deploy_single_cost4_ok: [DISCARD_PICK_REJECTED]
       cid=3009 idx=1), so the deploy never happened. */
    if (ch->filter_group[0] && !rb_card_matches_group_str(cid, ch->filter_group)) return 0;
    if (ch->n_characters > 0) {
        const char *names[16];
        for (int i = 0; i < ch->n_characters && i < 16; i++) names[i] = ch->characters[i];
        if (!rb_card_matches_characters(cid, names, ch->n_characters)) return 0;
    }
    return 1;
}

/* choice.rs:2594-2606 execute_selected_cards_from_zone, then effects/move/mod.rs:2494
 * finalize_card_movement. Returns 1 when the card reached its destination.
 *
 * THE CARD MUST NOT BE DESTROYED. Rust's `place_card_in_zone` returns true for
 * every destination (util.rs:2345-2399) and parks an unplaceable stage card in
 * the waitroom (util.rs:2363-2367), so a "not placed" outcome does not exist on
 * this path. The C lifted the card out of the waitroom first and then IGNORED
 * the verdict, so `empty_area` onto a full stage ended with the card in no zone
 * at all: board census 12 -> 11 and 14 -> 13 on the nico family. The rollback
 * below is the belt to util.c's braces; both are needed because the other two
 * rb_choice_send_to_dst destinations (under_member, an unresolvable zone name)
 * can still fail. */
/* move/handlers.rs:451-488 + move/mod.rs:259-356 — before moving a batch
   selected out of the waitroom, `execute_selected_cards_from_zone` calls
   `maybe_prompt_deck_order` with the owning effect's DeckOrderHint. When the
   effect carries placement_order=any_order and the batch has >1 card to a
   deck destination, Rust removes the cards from the source and parks a
   `SelectTarget { target: "order" }` prompt instead of placing them in
   selection order. C's rb_move_maybe_prompt_deck_order is the twin; build the
   effect view it reads from the discard-selection answer's own destination. */
/* DeckOrderHint::of(effect) in move/mod.rs:25-30 is read from the effect that
   OWNS THE PROMPT, not from whatever queue pointer happens to be live when the
   answer arrives. Rust's execute_selected_cards_from_zone (handlers.rs:451-488)
   asks maybe_prompt_deck_order with that hint; C's discard-selection answer has
   no effect tree (it may be freed by then, and cost prompts never reach
   rb_resume_with_choice_indices_impl), so the two prompt producers stamp this
   one-bit hint when the prompt is created: rb_emit_choice clears it and
   rb_choice_set_discard_order_any sets it. The `any_number` exclusion mirrors
   the is_select_action cost path (riko pb2-002), where Rust accumulates picks
   and writes them one at a time, so taken.len() never exceeds 1 and no order
   prompt is raised even though the cost carries placement_order=any_order. */
/* R3d: discard_order_any lives in RbResolverState.in_flight. */
void rb_choice_set_discard_order_any(GameState *g, int v) {
    RbResolverState *r = rb_cur_resolver(g);
    if (r) r->in_flight.discard_order_any = v ? 1 : 0;
}

static int choice_discard_maybe_prompt_deck_order(RbAbilityResolver *self,
                                                  GameState *g, int seat,
                                                  const int *picked, int n_picked,
                                                  const char *dst) {
    RbResolverState *r = rb_cur_resolver(g);
    if (!g || !dst || n_picked <= 1 || !r || !r->in_flight.discard_order_any) return 0;
    extern int rb_move_maybe_prompt_deck_order(GameState *g, int actor,
                                               const AbilityEffect *e,
                                               const int *taken, int n_taken);
    AbilityEffect order_view;
    memset(&order_view, 0, sizeof(order_view));
    rb_effect_set_source_str(&order_view, "discard");
    rb_effect_set_dest_str(&order_view, dst);
    rb_effect_append_extra_borrowed(&order_view, "placement_order", "any_order");
    /* The C helper's relay-source removal only covers selected_cards /
       those_cards / recently_moved / preceding_moved, so "discard" leaves the
       cards in the waitroom until we remove them here (Rust :482). */
    if (!rb_move_maybe_prompt_deck_order(g, seat, &order_view, picked, n_picked))
        return 0;
    for (int i = 0; i < n_picked; i++) rb_waitroom_remove_card(&g->p[seat], picked[i]);
    if (self) self->sub_choice_created = 1;
    return 1;
}

static void choice_build_discard_reprompt(GameState *g, const RbChoice *ctx, int seat,
                                          int remaining, const char *en, int allow_skip,
                                          const int *fi, int n_fi);
static int choice_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int seat,
                                           int cost_total, const char *cost_total_op,
                                           int *out, int max_out, int *out_remaining);

/* Rust's `self.awaiting.reprompt` (choice/stage_discard.rs:826): a deferred
   SelectCard reprompt parked behind an open sub-choice (here SelectPosition).
   C's resolver is stack-allocated per answer, so the deferred reprompt lives
   here and is reset from rb_queue_clear / test_game_new. */
/* R3e: deferred budget reprompt lives in RbResolverState.awaiting.discard_def_reprompt. */

static int choice_discard_move_card(RbAbilityResolver *self, GameState *g, int seat,
                                    int cid, const char *dst, const char *state_change,
                                    const char *target)
{
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_COPY(RbChoice, orig_p, &g->queue.pending);
    if (!orig_p) return 0;
#else
    RbChoice orig_local = g->queue.pending;
    RbChoice *orig_p = &orig_local;
#endif
    /* Rust: execute_selected_cards_from_zone dispatches a Stage / EmptyArea /
       SameArea destination through execute_stage_placement_choices
       (handlers.rs:554-565), which calls place_card_with_stage_choice -- so a
       multi-slot stage raises a SelectPosition and the card is placed by the
       ANSWER (placement.rs:417-478). The C shortcut rb_choice_send_to_dst ->
       rb_place_card_in_zone placed straight into the first empty slot and never
       asked (full_round2 N3/N8/N9). */
    int is_stage_dst = dst && (!strcmp(dst, "stage") ||
                               !strcmp(dst, "empty_area") ||
                               !strcmp(dst, "same_area"));
    /* Rust does NOT exempt budgeted placements from SelectPosition: the
       remainder reprompt is parked in `self.awaiting.reprompt`
       (stage_discard.rs:770-828) and only surfaces AFTER the SelectPosition
       answer places the card. The old direct-placement shortcut lost
       SelectPosition entirely for 2枚まで (deploy_single_cost4_ok); the
       deferred reprompt slot above carries the remaining budget instead. */
    int budgeted = (orig_p->cost_total > 0 ||
                    orig_p->cost_total_op[0]);
    /* move/handlers.rs:614-631: a deck_top_or_bottom destination does NOT
       place the card -- it parks it in the taken state and raises the
       top-or-bottom choice, marking the resolver's sub-choice so the answer
       tail keeps the prompt. The generic send below fell into
       place_card_in_zone's catch-all (util.rs:2548-2555), which puts the card
       in HAND, and then finalize_choice cleared the never-answered prompt:
       measured F2/F6, deck 20 expected 21, the card in neither waitroom nor
       deck. */
    if (dst && !strcmp(dst, "deck_top_or_bottom")) {
        extern void rb_move_prompt_deck_top_or_bottom(GameState *g, int actor, int card_id,
                const char *target, const char *source_zone, int allow_skip);
        rb_move_prompt_deck_top_or_bottom(g, seat, cid, NULL, "discard", 0);
        g->queue.pending.n_filtered_indices = 1;
        g->queue.pending.filtered_indices[0] = cid;
        if (self) self->sub_choice_created = 1;
        return 1;
    }
    rb_waitroom_remove_card(&g->p[seat], cid);
    if (is_stage_dst) {
        extern int rb_move_place_card_with_stage_choice(GameState *g, int actor,
                int host_cid, const char *player_target, int card_id,
                const char *destination, int vacated_area, int is_max, int count,
                const char *state_change, int deck_position,
                const char *source_zone, int allow_occupied_stage, int under_self);
        int vac = g->baton_last_vacated_area[seat];
        int r = rb_move_place_card_with_stage_choice(
                    g, seat, -1, target, cid, dst, vac, 0, 1,
                    state_change, -1, "discard", 0, 0);
        if (r == 1) {              /* prompt parked; the answer places the card */
            if (budgeted) {
                /* Build the deferred reprompt now (outcomes computed against
                   the budget-filtered remainder, including this card's cost),
                   then restore the SelectPosition prompt as the live one. */
                int seen = 0;
                for (int i = 0; i < g->n_selected_cards; i++)
                    if (g->selected_cards[i] == cid) { seen = 1; break; }
                if (!seen && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                    g->selected_cards[g->n_selected_cards++] = cid;
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, out, RB_MAX_ZONE);
                if (!out) return 1;
#else
                int out[RB_MAX_ZONE];
#endif
                int rem = -1;
                int out_n = choice_filter_discard_by_budget(
                    self, g, seat, orig_p->cost_total,
                    orig_p->cost_total_op, out, RB_MAX_ZONE, &rem);
                int remaining = orig_p->count - 1;
                if (remaining < 0) remaining = 0;
                int allow_skip = orig_p->allow_skip;
                if (out_n > 0 || allow_skip) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(char, en, 96);
                    RB_TIGHT_HEAP_COPY(RbChoice, pos_p, &g->queue.pending);
                    if (!en || !pos_p) return 1;
#else
                    char en[96];
                    RbChoice pos_local = g->queue.pending;
                    RbChoice *pos_p = &pos_local;
#endif
                    snprintf(en, 96, "Select %d more card(s) from discard%s",
                             remaining, allow_skip ? " (or skip to finish)" : "");
                    choice_build_discard_reprompt(g, orig_p, seat,
                                                 remaining, en, allow_skip, out, out_n);
                    {
                        RbResolverState *dr = rb_cur_resolver(g);
                        if (dr) {
                            dr->awaiting.discard_def_reprompt = g->queue.pending;
                            if (rem >= 0) {
                                dr->awaiting.discard_def_reprompt.cost_total = rem;
                                strncpy(dr->awaiting.discard_def_reprompt.cost_total_op, "<=",
                                        sizeof(dr->awaiting.discard_def_reprompt.cost_total_op) - 1);
                            }
                            dr->awaiting.discard_def_reprompt_active = 1;
                        }
                    }
                    g->queue.pending = *pos_p;
                    g->queue.has_pending = 1;
                    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                    if (getenv("RB_MOVE_DEBUG"))
                        RB_DEBUG_LOG( "[DEF_REPROMPT] stashed budget=%d rem_cards=%d fi=%d\n",
                                rem, remaining, out_n);
                }
            }
            if (self) self->sub_choice_created = 1;
            return 1;
        }
        if (r != 0) {              /* rejected: never leave the card in no zone */
            rb_waitroom_add(&g->p[seat], cid);
            RB_DEBUG_LOG( "[DISCARD_PLACE_FAILED] cid=%d seat=%d dst='%s' — returned to the waitroom\n",
                    cid, seat, dst ? dst : "-");
            return 0;
        }
    } else if (!rb_choice_send_to_dst(g, seat, cid, dst)) {
        rb_waitroom_add(&g->p[seat], cid);
        RB_DEBUG_LOG( "[DISCARD_PLACE_FAILED] cid=%d seat=%d dst='%s' — returned to the waitroom\n",
                cid, seat, dst ? dst : "-");
        return 0;
    }
    int moved[1]; moved[0] = cid;
    /* effects/move/mod.rs:2494-2582 — zone-exit cleanup, `state_change="wait"`,
     * record_card_movement, recalculate_constants and the placed card's own
     * 登場. Rust's `Zone::Stage | Zone::EmptyArea | Zone::SameArea` are ONE
     * dispatch arm (effects/move/mod.rs:2810-2813) and that arm fires the debut
     * (placement.rs:400-403), so the finalizer is told the canonical "stage"
     * for all three: without it an appeared member never debuts (N13). */
    const char *fin_dst = (!strcmp(dst, "empty_area") || !strcmp(dst, "same_area")) ? "stage" : dst;
    rb_move_finalize_card_movement(g, seat, moved, 1, fin_dst, "discard", state_change, target);
    /* `stage_wait` is the C-only mirror of the orientation modifier
     * (condition.c:1520-1531 documents that the two are the same fact in Rust).
     * The modifier alone leaves every C reader of the raw per-slot flag — live.c
     * :128, dynamic_count.c:168, phase.c:23 — reporting the member as active. */
    if (state_change && !strcmp(state_change, "wait")) {
        RbPlayer *P = &g->p[seat];
        for (int i = 0; i < RB_STAGE_SIZE; i++)
            if (P->stage[i] == cid) P->stage_wait[i] = 1;
    }
    if (self) {
        if (self->n_moved_cards < RB_MAX_RECENTLY_MOVED) self->moved_cards[self->n_moved_cards++] = cid;
        if (self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++] = cid;
    }
    /* Also publish into the ENTRY-owned Selection: the resolver copy above dies
       with this answer, while Rust's resolver (and its selection.cards) lives on
       the queue entry across the prompt round trip. The re-prompt's budget
       filter reads this list (stage_discard.rs:520-531). */
    {
        int seen = 0;
        for (int i = 0; i < g->n_selected_cards; i++)
            if (g->selected_cards[i] == cid) { seen = 1; break; }
        if (!seen && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
            g->selected_cards[g->n_selected_cards++] = cid;
    }
    /* rb_move_finalize_card_movement above already called
       rb_record_card_movement, which is the single writer of both
       g->recently_moved and g->resolution_moved (Rust's
       Selection.moved_cards / cards_moved_this_turn). Appending again here
       listed every card TWICE, so Fanfare PL!HS-bp6-031-L's
       「『みらくらぱーく！』のカードを15枚以上」 counted 14 mirakura as 28
       and granted 3 blades on the 14<15 gate. */
    return 1;
}

/* choice.rs:1168-1190 `build_reprompt` — the twin of choice_build_reprompt for
 * the WAITROOM path, which unlike the hand-cost re-prompts must carry the
 * whole selection context. The hand twin drops `filtered_indices`,
 * `target_player_id`, `cost_total` and the filters, and the discard path used it
 * anyway, so every re-prompt of a budgeted discard-selection came back
 * UNFILTERED and UNLABELLED: a cost-9 card reappeared as a candidate and the
 * opponent's half lost its seat. */
static void choice_build_discard_reprompt(GameState *g, const RbChoice *ctx, int seat,
                                          int remaining, const char *en, int allow_skip,
                                          const int *fi, int n_fi)
{
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_COPY(RbChoice, ch_heap, ctx);
    if (!ch_heap) return;
#define ch (*ch_heap)
#else
    RbChoice ch = *ctx;                 /* keep zone / description / filters / cost_total */
#endif
    ch.kind = RB_CHOICE_SELECT_CARD;
    if (!ch.zone[0]) strncpy(ch.zone, "discard", sizeof(ch.zone) - 1);
    ch.count = remaining > 0 ? remaining : 0;
    ch.allow_skip = allow_skip;
    if (en) strncpy(ch.description, en, sizeof(ch.description) - 1);
    ch.route = RB_ROUTE_SELECT_CARDS;
    ch.n_filtered_indices = 0;
    if (fi && n_fi > 0) {
        if (n_fi > RB_MAX_ZONE) n_fi = RB_MAX_ZONE;
        ch.n_filtered_indices = n_fi;
        for (int i = 0; i < n_fi; i++) ch.filtered_indices[i] = fi[i];
    }
    if (ctx->target_player_id[0]) strncpy(ch.target_player_id, ctx->target_player_id,
                                          sizeof(ch.target_player_id) - 1);
    if (ctx->target_player_id[0]) strncpy(ch.target, ctx->target_player_id,
                                          sizeof(ch.target) - 1);
    ch.actor = seat;
    g->queue.pending = ch;
    g->queue.has_pending = 1;
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
#ifdef RB_PROFILE_TIGHT
#undef ch
#endif
}

/* choice.rs:2290-2324 `filter_discard_by_budget` — the re-prompt's candidate
 * list. THREE things were wrong with the call the C made:
 *   - it was fed `pending.count` (how many cards to pick) where Rust reads
 *     `ctx.cost_total` (the cost budget), so "cost 2 or below" became "cost 1 or
 *     below" and a re-prompt filtered on the wrong number entirely;
 *   - it read `g->queue.actor`'s waitroom, so a target="opponent" re-prompt
 *     listed the answering player's cards;
 *   - its `use_budget` test was `op == "<=" || !op`, which is Rust's
 *     `Some(op) => op == "<=", None => cost_total.is_some()` only by accident.
 * Returns the number of surviving indices; *out_remaining is the leftover
 * budget (Rust's `Option<u8>` flattened to -1 when no cost_total is set). */
static int choice_filter_discard_by_budget(RbAbilityResolver *self, GameState *g, int seat,
                                           int cost_total, const char *cost_total_op,
                                           int *out, int max_out, int *out_remaining)
{
    int spent = 0;
    /* The cards already paid for this cost live in the ENTRY's selection
       (g->selected_cards, resolver-owned), not in this answer's ephemeral
       resolver copy: self->selected_cards is empty on the second prompt, so the
       re-prompt used to keep the ORIGINAL budget (4) instead of the remaining 2
       (Rust optional_energy_deploy_two_total_cost_four_test.rs:164-190). The
       cost is read tolerantly because the full decode can reject a copy id
       whose alias-resolved record fails the heart-length check. */
    {
        for (int i = 0; i < g->n_selected_cards; i++)
            spent += rb_card_cost_by_id((uint32_t)g->selected_cards[i]);
    }
    /* `cost_total > 0 || cost_total_op[0]` is the C's spelling of Rust's
     * `Some(tb)`: rb_emit_choice zeroes the field and the producer only writes
     * it when the ability carries the extra (move.c:510-517), so a bare 0 is the
     * ABSENT case, not a budget of zero. */
    int remaining = -1;
    int use_budget = 0;
    if (cost_total >= 0 && (cost_total > 0 || (cost_total_op && cost_total_op[0]))) {
        use_budget = (cost_total_op && cost_total_op[0]) ? (strcmp(cost_total_op, "<=") == 0) : 1;
        remaining = cost_total - spent;
        if (remaining < 0) remaining = 0;
    }
    if (out_remaining) *out_remaining = remaining;
    int ids[RB_MAX_ZONE];
    int n = rb_zone_cards(g, seat, "waitroom", ids, RB_MAX_ZONE);
    int out_n = 0;
    for (int i = 0; i < n && out_n < max_out; i++) {
        if (use_budget) {
            /* Tolerant cost read, same reason as the spent loop above: the
               full decode can reject a copy id, and a rejected candidate was
               silently dropped from the re-prompt list. */
            int cost = rb_card_cost_by_id((uint32_t)ids[i]);
            if (cost > remaining) continue;
        }
        out[out_n++] = i;
    }
    return out_n;
}

/* ── handle_discard_selection (choice.rs:2331) — faithful ──
   is_select_action = collect IDs into selected_cards and reprompt;
   otherwise move from discard/waitroom to dst with budget filtering and
   sub_choice handling. Mirrors Rust branching exactly.

   `sel` / `n_sel` are the WHOLE answer, already ctx.mfi-mapped, exactly as the
   single-index path's `idx` is; n_sel == 0 is the skip. Rust's arm is written
   against `mapped_indices` throughout — `mapped_indices.is_empty()` is the
   empty-pick test (choice.rs:2406), `mapped_indices.len() < ctx.count` is the
   partial test (:2432) and `execute_selected_cards_from_zone(.., &mapped_indices,
   ..)` is the move (:2465, :2599) — so the C's `sel_idx`/`mapped` (a 0-or-1
   stand-in for a count) is what collapsed a count>1 discard pick to one card
   (the "Select 4 card(s) from the waiting room" case: the answer {0,1,2,3}
   placed ONE card and the other three stayed in the waitroom). */
static void choice_discard_selection_indices(RbAbilityResolver *self, GameState *g,
                                             const int *sel, int n_sel) {
    { RbResolverState *dr = rb_cur_resolver(g); if (dr) dr->awaiting.discard_def_reprompt_active = 0; }
    char selbuf[32];
    if (n_sel > 0) snprintf(selbuf, sizeof(selbuf), "%d", sel[0]);
    else selbuf[0] = '\0';
    RB_DEBUG_LOG( "[DISCARD_RESULT] selected=%s n=%d count=%d reprompt=%d pz='%s' pt='%s' ptp='%s' pdesc='%s' nf=%d cl=%d clo='%s' ctot=%d ctoto='%s' grp='%s' ct='%s' route=%d\n",
            n_sel > 0 ? selbuf : "skip", n_sel,
            g->queue.pending.count, g->queue.choice_reprompt_pending,
            g->queue.pending.zone, g->queue.pending.target, g->queue.pending.target_player_id,
            g->queue.pending.description, g->queue.pending.n_filtered_indices,
            g->queue.pending.cost_limit, g->queue.pending.cost_limit_op,
            g->queue.pending.cost_total, g->queue.pending.cost_total_op,
            g->queue.pending.filter_group, g->queue.pending.card_type, (int)g->queue.pending.route);
    int actor = choice_pending_seat(g, g->active);
    int is_skip = (n_sel <= 0);
    int pending_count = g->queue.pending.count;
    int allow_skip = g->queue.pending.allow_skip;
    int treat_as_select = g->queue.resume_eff && rb_effect_action_str(g->queue.resume_eff) &&
        rb_effect_action_type(g->queue.resume_eff) == RB_ACTION_SELECT_CARDS;
    if (treat_as_select) {
        /* is_select_action branch (choice.rs:2339-2399) — every index of the
           answer joins `selection.cards`, then the count decides between the
           re-prompt and finalize_choice. */
        if (!is_skip) {
#ifdef RB_PROFILE_TIGHT
            RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
            if (!ids) return;
#else
            int ids[RB_MAX_ZONE];
#endif
            int n = rb_zone_cards(g, actor, "waitroom", ids, RB_MAX_ZONE);
            for (int a = 0; a < n_sel; a++) {
                int mapped = sel[a];
                if (mapped < 0 || mapped >= n) continue;
                int cid = ids[mapped];
                int dup=0; for(int i=0;i<self->n_selected_cards;i++) if(self->selected_cards[i]==cid) dup=1;
                if(!dup && self->n_selected_cards < RB_MAX_RECENTLY_MOVED) self->selected_cards[self->n_selected_cards++]=cid;
            }
            int selected_so_far = self->n_selected_cards;
            if (pending_count>0 && selected_so_far < pending_count) {
                int remaining = pending_count - selected_so_far;
                int wait_n = rb_zone_cards(g, actor, "waitroom", ids, RB_MAX_ZONE);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, out, RB_MAX_ZONE);
                if (!out) return;
#else
                int out[RB_MAX_ZONE];
#endif
                int out_n=0;
                for(int i=0;i<wait_n && out_n<RB_MAX_ZONE;i++){
                    int dup=0; for(int j=0;j<self->n_selected_cards;j++) if(self->selected_cards[j]==ids[i]) dup=1;
                    if(!dup) out[out_n++]=i;
                }
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 80);
                if (!en) return;
#else
                char en[80];
#endif
                snprintf(en,80,"Select %d more card(s) from discard from %d remaining", remaining, out_n);
                /* choice.rs:2380-2395 `build_reprompt(ctx, ..)` + 2393
                   `.with_filtered_indices(fi)`: Rust carries the ANSWERED prompt's
                   own seat, budget, card_type and group into the re-offer AND keeps
                   the candidate list it just computed. This arm used to build the
                   re-offer from a zeroed RbChoice, so `out`/`out_n` were computed
                   and then thrown away together with the seat and the filters —
                   every retry offered the whole discard again, so a mandatory
                   multi-pick could never make progress. choice_build_discard_reprompt
                   is the same builder the non-select_action arm below uses and it
                   copies `*ctx`, so the filters survive with the list. */
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_COPY(RbChoice, ctx_heap, &g->queue.pending);
                if (!ctx_heap) return;
                choice_build_discard_reprompt(g, ctx_heap, choice_effect_target_seat(g, actor),
                                              remaining, en, 0, out, out_n);
#else
                RbChoice ctx = g->queue.pending;
                choice_build_discard_reprompt(g, &ctx, choice_effect_target_seat(g, actor),
                                              remaining, en, 0, out, out_n);
#endif
                return;
            }
        }
        rb_resolver_finalize_choice(self);
        return;
    } else {
        /* non-select_action — choice.rs:2395-2612. SEAT, DESTINATION, FILTER and
         * FINALIZER are all threaded the way Rust threads them; see the block
         * comment above the helpers. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(RbChoice, ctx_heap, &g->queue.pending);
        if (!ctx_heap) return;
#define ctx (*ctx_heap)
#else
        RbChoice ctx = g->queue.pending;          /* the prompt as it was answered */
#endif
        int seat    = choice_effect_target_seat(g, actor);   /* G6 */
        const char *dst  = choice_effect_destination(g);
        const char *sc   = choice_effect_state_change(g);    /* G3 */
        const char *tpid = ctx.target_player_id[0] ? ctx.target_player_id
                       : (ctx.target[0] ? ctx.target : "self");
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, ids, RB_MAX_ZONE);
        if (!ids) return;
#else
        int ids[RB_MAX_ZONE];
#endif
        int n = rb_zone_cards(g, seat, "waitroom", ids, RB_MAX_ZONE);

        /* choice.rs:2401-2431 — an empty pick must NEVER satisfy a MANDATORY
         * selection: re-offer the SAME choice (count, filters, seat and budget
         * included) so the player can pick a legal target. The re-offer used to
         * be built from a zeroed RbChoice, so the retry lost the card_type /
         * cost_limit / group filter AND the seat label. Rust's test is
         * `mapped_indices.is_empty()`; the C's per-index spelling of it was
         * "this one index is out of range". */
        int any_in_range = 0;
        if (!is_skip)
            for (int a = 0; a < n_sel; a++)
                if (sel[a] >= 0 && sel[a] < n) { any_in_range = 1; break; }
        /* …but only when there IS something legal to pick. The re-offer's own
           purpose is "so the player can pick a legal target"; over a pool where
           no card can ever be picked it re-raises the identical prompt and the
           answerer (AI or player) can only answer empty again -- an infinite
           loop with no state change. MEASURED: match_runner's AI-vs-AI match
           spun on `[DISCARD_RESULT] selected=skip n=0 count=1 ... nf=0` until
           the step cap, so rb_match_run_ai never reported a terminal result.
           Rust cannot spin here only because its AI never answers this shape
           empty; the handler's literal re-offer is the same loop. Falling
           through runs the normal complete/empty-pick epilogue
           (choice.rs:2581-2611), which is what an unsatisfiable pick resolves
           to. */
        int pickable = 0;
        for (int i = 0; i < n && !pickable; i++)
            pickable = choice_discard_pick_legal(&ctx, ids[i]);
        /* Rule 9.6.3.1: choosing not to select is not allowed when a target
           can be selected, so the mandatory empty answer is re-offered rather
           than resolved. */
        /* Q123 (stage_discard.rs:679-684): the ability is usable with an empty
           waiting room, but when at least one live card is there the pick is
           mandatory -- an empty answer is re-offered, never resolved. */
        if (!any_in_range && !allow_skip && pickable) {
            char en[64];
            snprintf(en, sizeof(en), "Select %d card(s) from the waiting room", pending_count);
            choice_build_discard_reprompt(g, &ctx, seat, pending_count, en, 0,
                                          NULL, 0);
            return;
        }

        /* choice.rs:2432-2611. `mapped_indices` is the answered index list
         * after `ctx.mfi` (map_choice_index, already applied by
         * rb_resolver_handle_select_card), and `mapped_indices.len()` is how
         * Rust decides partial-vs-complete AND how many cards the move takes.
         * The C's `mapped = (sel_idx < n) ? 1 : 0` was that same test spelled as
         * a 0-or-1 count, which is the whole reason a count>1 discard pick
         * placed exactly one card. Every named card is resolved against the
         * waitroom snapshot FIRST (the moves below shrink it), and a pick the
         * prompt's own filter rejects is not a legal answer. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, picked, RB_MAX_ZONE);
        if (!picked) return;
#else
        int picked[RB_MAX_ZONE];
#endif
        int mapped = 0;
        if (!is_skip) {
            for (int a = 0; a < n_sel && mapped < RB_MAX_ZONE; a++) {
                int idx = sel[a];
                if (idx < 0 || idx >= n) continue;
                int cid = ids[idx];
                if (choice_discard_pick_legal(&ctx, cid)) picked[mapped++] = cid;
                else RB_DEBUG_LOG( "[DISCARD_PICK_REJECTED] cid=%d idx=%d — fails the prompt's filter\n",
                             cid, idx);
            }
        }
        RB_DEBUG_LOG( "[DISCARD_PICK] answering=%d n_answered=%d seat=%d first=%d available=%d count=%d mapped=%d "
                "sub_choice=%d dst='%s' state_change='%s' p0_discard=%d p1_discard=%d\n",
                actor, n_sel, seat, (mapped > 0 ? sel[0] : -1), n, pending_count, mapped, self->sub_choice_created,
                dst ? dst : "-", sc ? sc : "-", g->p[0].discard.n, g->p[1].discard.n);

        if (pending_count > 0 && mapped > 0 && mapped < pending_count) {
            /* PARTIAL pick — choice.rs:2432-2579. Move everything the answer
             * named (Rust hands `&mapped_indices` to
             * execute_selected_cards_from_zone as one batch), then re-offer for
             * the remainder out of the BUDGET-filtered remainder of the TARGET
             * seat's waitroom. */
            if (choice_discard_maybe_prompt_deck_order(self, g, seat, picked, mapped, dst))
                return;
            for (int a = 0; a < mapped; a++) choice_discard_move_card(self, g, seat, picked[a], dst, sc, tpid);
            int remaining = pending_count - mapped;
            if (self->sub_choice_created) {
                self->sub_choice_created = 0;
                /* Budgeted stage placement already stashed its deferred
                   reprompt in s_discard_def_reprompt; leave the live
                   SelectPosition prompt untouched. */
                { RbResolverState *dr = rb_cur_resolver(g); if (dr && dr->awaiting.discard_def_reprompt_active) return; }
                if (remaining > 0) {
#ifdef RB_PROFILE_TIGHT
                    RB_TIGHT_HEAP_ARRAY(int, out, RB_MAX_ZONE);
                    if (!out) return;
#else
                    int out[RB_MAX_ZONE];
#endif
                    int rem = -1;
                    int out_n = choice_filter_discard_by_budget(self, g, seat,
                                    ctx.cost_total, ctx.cost_total_op, out, RB_MAX_ZONE, &rem);
                    if (out_n > 0 || allow_skip) {
#ifdef RB_PROFILE_TIGHT
                        RB_TIGHT_HEAP_ARRAY(char, en, 96);
                        if (!en) return;
#else
                        char en[96];
#endif
                        snprintf(en, 96, "Select %d more card(s) from discard%s",
                                 remaining, allow_skip ? " (or skip to finish)" : "");
                        /* choice.rs:2507-2523 parks this as `awaiting.reprompt`
                         * and leaves the pending actions alone. */
                        choice_build_discard_reprompt(g, &ctx, seat, remaining, en,
                                                      allow_skip, out, out_n);
                        if (rem >= 0) g->queue.pending.cost_total = rem;
                        self->has_pending_reprompt_choice = 1;
                    }
                }
                return;
            }
            /* choice.rs:2528-2574 — the budget-filtered re-prompt. */
            {
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(int, out, RB_MAX_ZONE);
                if (!out) return;
#else
                int out[RB_MAX_ZONE];
#endif
                int rem = -1;
                int out_n = choice_filter_discard_by_budget(self, g, seat,
                                ctx.cost_total, ctx.cost_total_op, out, RB_MAX_ZONE, &rem);
#ifdef RB_PROFILE_TIGHT
                RB_TIGHT_HEAP_ARRAY(char, en, 96);
                if (!en) return;
#else
                char en[96];
#endif
                snprintf(en, 96, "Select %d more card(s) from discard%s",
                         remaining, allow_skip ? " (or skip to finish)" : "");
                choice_build_discard_reprompt(g, &ctx, seat, remaining, en, allow_skip, out, out_n);
                if (rem >= 0) g->queue.pending.cost_total = rem;
            }
            return;
        }

        /* COMPLETE (or empty) pick — choice.rs:2581-2611. */
        if (mapped > 0) {
            if (choice_discard_maybe_prompt_deck_order(self, g, seat, picked, mapped, dst))
                return;
            for (int a = 0; a < mapped; a++) {
                int done = choice_discard_move_card(self, g, seat, picked[a], dst, sc, tpid);
                RB_DEBUG_LOG( "[DISCARD_MOVE] selected=%d of %d available=%d moved=%d destination=%s "
                        "state_change=%s seat=%d\n",
                        picked[a], mapped, n, done, dst ? dst : "-", sc ? sc : "-", seat);
            }
            /* Do NOT clear the flag: finalize_choice reads it to decide whether
               the prompt this answer just raised survives (choice/mod.rs:240-249
               `sub_choice` ? `self.awaiting.choice` is kept). Clearing it here
               made every sub-choice raised by this handler look like a stale
               prompt and finalize_choice wiped it (measured F2/F6: the
               deck_top_or_bottom choice vanished unanswered and the taken card
               was placed nowhere). */
            if (self->sub_choice_created) return;
        }
        rb_resolver_handle_selection_epilogue(self, g);
#ifdef RB_PROFILE_TIGHT
#undef ctx
#endif
    }
}

/* Single-index entry point, kept for the exported signature rabuka.h declares
   (and for the one caller in this file that only ever has one index). It is a
   thin wrapper: `sel_idx` is already ctx.mfi-mapped by
   rb_resolver_handle_select_card, exactly as the multi-index caller's list is. */
void rb_resolver_handle_discard_selection(RbAbilityResolver *self, GameState *g, const char *selected) {
    if (!g) { rb_resolver_clear_choice_state_and_resume(self); return; }
    int sel_idx = selected ? atoi(selected) : -1;
    choice_discard_selection_indices(self, g, sel_idx >= 0 ? &sel_idx : NULL,
                                     sel_idx >= 0 ? 1 : 0);
}

static void clear_choice_options(GameState *g) {
    for (int i = 0; i < RB_ENTRY_PENDING_CAP; i++) {
        if (g->queue.choice_options[i]) {
            rb_effect_free(g->queue.choice_options[i]);
            g->queue.choice_options[i] = NULL;
        }
    }
    g->queue.choice_options_n = 0;
    g->queue.choice_reprompt_pending = 0;
}

static void emit_choice_reprompt(GameState *g) {
    if (!g || g->queue.choice_options_n <= 0) return;
    int actor = choice_master_seat(g, g->active);
    rb_emit_choice(g, actor, RB_CHOICE_SELECT_TARGET, NULL, NULL,
                   g->queue.choice_options_n, 1, "choice");
    rb_choice_set_description(&g->queue.pending, "Choose another effect, or skip to finish");
    rb_choice_set_route(&g->queue.pending, RB_ROUTE_CONDITIONAL_CHOICE);
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    rb_resolver_store_pending_choice(g);
    RB_DEBUG_LOG( "[CHOICE_REPROMPT_STORED] pending=%d actor=%d options=%d\n",
            rb_has_pending_choice(g), g->queue.pending.actor, g->queue.choice_options_n);
}

void rb_resolver_handle_selection_epilogue(RbAbilityResolver *self, GameState *g) {
    if (!self || !g) return;
    RB_DEBUG_LOG( "[CHOICE_EPILOGUE] pending=%d options=%d reprompt=%d queue_actions=%d resolver_pending=%d\n",
            rb_has_pending_choice(g), g->queue.choice_options_n, g->queue.choice_reprompt_pending,
            rb_queue_has_pending_actions(g), self->has_pending_choice);
    if (g->queue.choice_reprompt_pending)
        RB_DEBUG_LOG( "[CHOICE_EPILOGUE] pending=%d options=%d\n",
                rb_has_pending_choice(g), g->queue.choice_options_n);
    if (g->queue.choice_reprompt_pending) {
        rb_clear_pending_choice(g);
        if (g->queue.choice_options_n > 0) {
            emit_choice_reprompt(g);
            return;
        }
        clear_choice_options(g);
    }
    if (rb_queue_has_pending_actions(g) && !rb_has_pending_choice(g) && !self->has_pending_choice) {
        rb_resolver_clear_choice_meta(self);
        /* Rust clear_choice_state without dropping pending_choice (but epilogue only when none) */
        self->has_pending_choice = 0;
        self->has_pending_reprompt = 0;
        memset(&self->pending_choice,0,sizeof(self->pending_choice));
        rb_resolver_resume_pending_actions(self);
        return;
    }
    rb_resolver_finalize_choice(self);
}

/* Faithful port of choice.rs:2375 handle_select_target — routes via choice_card_no and SelectTargetKind */
void rb_resolver_handle_select_target(RbAbilityResolver *self, GameState *g,
                                      const char *target, const char *selected) {
    if (!self || !g) return;
    const char *tgt = target ? target : (g->queue.pending.target[0] ? g->queue.pending.target : "");
    const char *sel = selected ? selected : "";
    int answerer = (self->actor == 0 || self->actor == 1) ? self->actor
                                                           : choice_pending_seat(g, g->active);
    if (g->queue.pending.route == RB_ROUTE_CONDITIONAL_CHOICE) {
        int idx = atoi(sel);
        char choice_debug[128];
        snprintf(choice_debug, sizeof(choice_debug),
                 "[CHOICE_RESULT] selected=%s available=%d reprompt=%d",
                 sel, g->queue.choice_options_n, g->queue.choice_reprompt_pending);
        rb_log_push_verdict(choice_debug, "debug", 1);
        RB_DEBUG_LOG( "%s\n", choice_debug);
        if (idx < 0 || idx >= g->queue.choice_options_n) {
            clear_choice_options(g);
            rb_resolver_clear_choice_state(self);
            return;
        }
        /* choice/target.rs:91-106 — 「『X』のカード1枚につき、以下から1つを選ぶ」
           (PL!-pb2-016-P＋/R) owes one further offering per qualifying card.
           On those repeats Rust restores the FULL option list (「同じ選択肢を
           2回以上選んでもよい」), so the picked option is NOT removed here. */
        extern int rb_rules_consume_choice_repeat(GameState *g);
        int per_card_repeat = rb_rules_consume_choice_repeat(g);
        AbilityEffect *selected = g->queue.choice_options[idx];
        if (!per_card_repeat) {
            for (int i = idx; i + 1 < g->queue.choice_options_n; i++)
                g->queue.choice_options[i] = g->queue.choice_options[i + 1];
            g->queue.choice_options_n--;
            g->queue.choice_options[g->queue.choice_options_n] = NULL;
        }
        self->conditional_choice = idx;
        self->has_pending_choice = 0;
        rb_clear_pending_choice(g);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            g->queue.entries[g->queue.cur].effect_started = 1;
        int reprompt = g->queue.choice_reprompt_pending;
        if (!reprompt && !per_card_repeat) {
            for (int i = 0; i < g->queue.choice_options_n; i++) {
                rb_effect_free(g->queue.choice_options[i]);
                g->queue.choice_options[i] = NULL;
            }
            g->queue.choice_options_n = 0;
        }
        if (!selected) return;
        /* The branch belongs to the ABILITY, so 「自分」/「相手」 are relative to
           the ability's owner -- the entry's player_id -- not to whoever
           happens to be active. Keying off g->active made Emma's debut
           (played by p1, choice_maker=opponent) grant its opponent-target
           blades to p1: [GAIN_WHO] actor=1 target=opponent who=0. */
        int base_seat = g->active;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            const char *pid = g->queue.entries[g->queue.cur].player_id;
            if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
                base_seat = pid[1] - '1';
        }
        /* The executor seat is the ABILITY OWNER. The branch's own `target`
           field is then resolved INSIDE the effect (self/opponent relative to
           that owner). The old code pre-flipped the seat on the branch target
           and the effect flipped it again: Emma's opponent-target branch ran
           as p2 and granted to p1. */
        int actor = base_seat;
        (void)selected->target;
        int host = g->queue.resume_host;
        g->queue.resume_move_destination[0] = '\0';
        g->queue.resume_move_state[0] = '\0';
        g->queue.resume_eff = NULL;
        /* Run the branch through the normal effect executor, INCLUDING a
           discard/waitroom move_cards branch. The old shortcut hand-built a
           bare SelectCard (zone, card_type, count) and dropped the branch's
           own group_names / cost_limit / heart_colors AND its candidate list,
           so the answer mapped to the raw waitroom index and every member
           passed the filter. The move executor raises the same prompt with the
           full filter and filtered_indices, and it is Rust's path.
           MEASURED 2026-12-21: parity_target_player 25 -> 21 once the
           SelectPosition answer kept its resume_host (engine.c / choice.c
           guards). */
        /* resolver.rs:1317 publishes `gs.activating_card = activating_card`
           for the WHOLE resolution. The C answer frame restores it on entry, so
           a branch effect that runs here would otherwise execute with a stale
           value (measured: 鬼塚冬毬's wait bullet recorded cause card 0, and
           真姫 ab#1's own-effect gate then rejected the wait it should accept).
           Scope the publish to the branch execution, same rule as
           pos_swap_with_cause below. */
        int saved_act_branch = g->activating_card;
        if (host >= 0) g->activating_card = host;
        rb_execute_effect_ex(g, actor, selected, host);
        g->activating_card = saved_act_branch;
        if (rb_has_pending_choice(g)) {
            /* The selected branch opened a sub-choice (e.g. 手札を1枚控え室に
               置く): when that answer resolves, the epilogue must re-offer the
               full per-card option list for the next qualifying card. */
            if (per_card_repeat) g->queue.choice_reprompt_pending = 1;
            if (rb_effect_dest_str(selected))
                strncpy(g->queue.resume_move_destination, rb_effect_dest_str(selected),
                        sizeof(g->queue.resume_move_destination) - 1);
            { const char *rb_xv = rb_effect_extra(selected, "state_change"); if (rb_effect_has_extra(selected, "state_change")) strncpy(g->queue.resume_move_state, rb_xv,
                            sizeof(g->queue.resume_move_state) - 1); }
            /* Only when the prompt's own producer has not parked one: the
               executed option may have raised a prompt that already set its
               host (h6: the SelectPosition producer set 3008, this line
               rewrote it to the choice's -1). */
            if (g->queue.resume_host < 0)
                g->queue.resume_host = host;
        }
        /* On a per-card repeat the FULL option list (including `selected`)
           stays live for the next offering, so `selected` must NOT be freed
           here; it is freed once the final offering removes it above. */
        if (!per_card_repeat) rb_effect_free(selected);
        if (!rb_has_pending_choice(g) && per_card_repeat) {
            /* choice/target.rs:95-106 — re-offer the FULL option list for the
               next qualifying card, once the selected branch has resolved. */
            if (g->queue.choice_options_n > 0) {
                emit_choice_reprompt(g);
            } else {
                clear_choice_options(g);
            }
            return;
        }
        if (!rb_has_pending_choice(g) && reprompt) {
            if (g->queue.choice_options_n > 0) {
                emit_choice_reprompt(g);
            } else {
                clear_choice_options(g);
            }
        }
        return;
    }
    /* target-based routing via typed enum (SelectTargetKind) */
    if (!strcmp(tgt, "choice") || !strcmp(tgt, "choice_string")) {
        self->has_pending_choice = 0; rb_clear_pending_choice(g); return;
    }
    if (!strcmp(tgt, "pay_optional_cost:skip_optional_cost") || strstr(tgt, "pay_optional") || strstr(tgt, "skip_optional")) {
        /* Rust: `SelectTargetKind::PayOptionalCostSkipOptionalCost =>
           self.handle_optional_cost_payment(gs, selected)` (choice.rs:2813-2815),
           and handle_optional_cost_payment (cost/handlers.rs:1393) is the faithful
           port: it clears `last_cost_waited_members`, pays the gate's energy via
           `cost.energy_count_any()` against `cost.target`, runs the "unless you
           pay" alternative on skip, and stamps cost_paid /
           optional_cost_result / effect_started itself.

           This arm used to re-do a two-line subset of that inline and left the
           rest uncalled, which is the "correctly ported but never called" defect
           class:

             - the energy debit was gated on `gs->queue.deferred`, but the drain
               deliberately never parks `deferred` (ability_queue.c:1258-1260), so
               the guard was always false and answering "pay" debited NOTHING;
             - the amount came from `entries[cur].cost`, a C-only carrier Rust
               has no equivalent of, which had zero writers tree-wide until the
               energy gate started stamping it — and even stamped, it only ever
               names an energy gate, so it is not the general charge;
             - on skip, `alternative_effect` ("unless you pay") never ran, and
               `effect_started` was left as-is instead of being reset.

           Rust re-derives the charge from `gs.entry_cost()` at ANSWER time; that
           is rb_entry_cost() here, so the entry keeps its own cost and the C-only
           carrier is no longer consulted. */
        int pay = (atoi(sel)!=0 || !strcmp(sel,"1") || !strcmp(sel,"yes"));
        const AbilityEffect *entry_cost = rb_entry_cost(g);
        rb_resolver_clear_choice_state(self);
        rb_handle_optional_cost_payment(g, answerer, entry_cost, pay);
        return;
    }
    /* W2 sibling -- the SAME guard as choice.c:5037, in the other dispatcher.
       Leaving it would have kept the branch dead on the `tgt` path while
       "fixing" it on the `pending.target` path. `strstr(tgt,
       "pay_cost_all_discard")` cannot match: Rust's literal is
       "pay_cost_all:discard_all" (enums.rs:705) and that is what every producer
       in this tree spells. Routed through the exact-match table, like the arms
       above it (:3801 "choice", :3804 the pay/skip target, :3843
       "double_baton_touch") which all use strcmp. */
    if (rb_select_target_kind_from_str(tgt) == RB_STK_PAY_COST_ALL_DISCARD) {
        rb_handle_pay_cost_all_discard(g, answerer, sel);
        rb_resolver_clear_choice_state(self);
        rb_drain_ability_queue(g);
        return;
    }
    if (!strcmp(tgt, "double_baton_touch")) {
        rb_resolver_handle_double_baton_touch(g, sel);
        return;
    }
    if (!strcmp(tgt, "primary_alternative")) {
        rb_resolver_handle_primary_alternative(self, g, sel);
        return;
    }
    if (!strcmp(tgt, "position|destination") || !strcmp(tgt, "position_destination")) {
        /* choice.rs:2819-2826 — `Some(ChoiceRoute::Raw(s)) if
           s.starts_with("position_change") => return self
           .handle_position_change_choice(gs, choice_card_no, selected)`. The
           route is the ENTRY's `choice_card_no`, and it is the ONLY thing that
           tells handle_position_change_choice WHICH seat and WHICH source
           position the answer applies to (choice.rs:3119-3155 splits it back
           into target / explicit_source_pos).

           This arm used to pass the LITERAL "position_change:self", which
           discards both halves: the tail misc.c already stamped on the entry
           (`position_change:{target}:{tail}`, position.rs:151/273/427) and the
           real target. `explicit_source_pos` therefore stayed NULL and the
           answer fell to the fallback at the bottom of
           rb_resolver_handle_position_change_choice, which needs the ACTIVATING
           member — but `resume_eff` is NULL on this path and `s_activating_card`
           has already been cleared, so NOTHING moved and the swap was silently
           dropped.

           The entry's route string is read from the pair the header reserves for
           it (`has_choice_route_raw` / `choice_route_raw`, ability_queue.c:466).
           The fallback keeps the old literal for a prompt raised with no current
           entry, which is the only way that stamp can be absent. */
        char route_buf[80];
        const char *route = "position_change:self";
        /* The prompt belongs to the entry that raised it (choice_entry, set at
           pause -- queue.rs's "the prompt belongs to THIS entry"), and `cur` can
           have advanced past it while the prompt is still open (measured: the
           formation prompt owns entry 0 while the watchers it enqueued make
           cur=1). Read the owner first. */
        int cur = g->queue.choice_entry;
        if (cur < 0 || cur >= g->queue.n_entries) cur = g->queue.cur;
        if (cur >= 0 && cur < g->queue.n_entries) {
            const RbQueueEntry *en = &g->queue.entries[cur];
            if (en->has_choice_route_raw && en->choice_route_raw[0]) {
                snprintf(route_buf, sizeof(route_buf), "%s", en->choice_route_raw);
                route = route_buf;
            }
        }
        rb_resolver_handle_position_change_choice(self, g, route, sel);
        return;
    }
    /* apply_replacement (choice/target.rs:288-326 handle_apply_replacement).
       The prompt offers the pair [Apply replacement, Don't apply]; the C
       answer arrives as the option INDEX, so index 0 is Apply (Rust reads the
       first option's card_id "1"). On accept the alternate body runs and the
       original event is SUPPRESSED (replacement_original_suppressed); on
       decline the original effect executes. */
    if (rb_select_target_kind_from_str(tgt) == RB_STK_APPLY_REPLACEMENT) {
        int accepted = (atoi(sel) == 0);
        rb_resolver_clear_choice_state(self);
        rb_rules_apply_pending_replacement(g, accepted, answerer);
        return;
    }
    /* area_select (result_handlers.rs:89-113). This arm was ABSENT here — the
       only copy of it lived in rb_resolver_provide_choice_result, which has no
       callers, so on the live path the answer fell through to the
       "record chosen target then clear" default below and the picked area was
       thrown away. */
    if (!strcmp(tgt, "area_select")) {
        choice_store_area_select(self, g, sel);
        rb_resolver_clear_choice_state(self);
        rb_resolver_resume_pending_actions(self);
        return;
    }
    if (!strcmp(tgt, "heart_color") || !strcmp(tgt, "heart_colour")) {
        rb_resolver_handle_heart_color_selection(self, g, sel);
        return;
    }
    if (!strcmp(tgt, "choice_condition")) {
        rb_resolver_handle_choice_condition(self, g, sel);
        return;
    }
    if (!strcmp(tgt, "conditional_optional")) {
        rb_resolver_handle_conditional_optional(g, sel);
        return;
    }
    if (!strcmp(tgt, "draw_any_number") || !strcmp(tgt, "draw:draw_any_number")) {
        rb_resolver_handle_draw_any_number(g, sel);
        return;
    }
    if (!strcmp(tgt, "order")) {
        rb_resolver_handle_order_selection(g, sel);
        return;
    }
    if (!strcmp(tgt, "self_or_opponent") || !strcmp(tgt, "selfOrOpponent")) {
        const char *chosen = "self";
        if (!strcmp(sel, "opponent") || !strcmp(sel, "opponent") || !strcmp(sel, "相手")) chosen="opponent";
        else if (!strcmp(sel, "self") || !strcmp(sel, "自分")) chosen="self";
        /* The resume path hands this arm the raw option INDEX as selstr
           (choice.c:1000 snprintf "%d"), never the option string, so the
           two string arms above were unreachable from rb_resume_with_choice
           and every answer collapsed to "self". Rust's SelectTarget carries
           options [自分, 相手] by default (selection.rs:211-234) and all 6
           corpus choose_target_player nodes carry exactly that order, so
           index 1 is opponent. */
        else if (!strcmp(sel, "1")) chosen = "opponent";
        else if (!strcmp(sel, "0")) chosen = "self";
        self->spawn_target = (!strcmp(chosen,"opponent"))?1:0;
        self->spawn_target_set = 1;
        if (g->queue.resume_eff) rb_set_chosen_target(g->queue.resume_eff, chosen);
        /* push inner effect as pending (Rust effect_steps[0]) */
        if (g->queue.resume_eff && g->queue.resume_eff->n_child>0) {
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                rb_queue_set_pending_actions(g, 1);
                /* NOT rb_resolver_resume_pending_actions: that wrapper takes and
                   FREES the batch without executing it (choice.c:635-668 -- the
                   entry path has already run batches parked by ITSELF). This
                   batch is different: it is the freshly parked effect_steps
                   clone, which no entry path has executed, so discarding it
                   loses the step outright (PL!N-bp3-010-P never recycled).
                   Execute via the queue path, which pops each clone as it runs
                   it, so nothing remains for a later drain to double-run. */
                rb_queue_resume_pending_actions(g);
            } else {
                /* INLINE activation: no queue entry exists, so
                   rb_queue_set_pending_actions/resume have nothing to own the
                   batch and the step is lost (parity_target_player a: after
                   the self_or_opponent gate the live never left the waitroom
                   and no draw happened). Run the parked child directly.
                   `resume_eff` is the choose_target_player node; child[0] is
                   the sequential Rust names effect_steps[0]. */
                int seat = (self->actor == 0 || self->actor == 1) ? self->actor : answerer;
                if (seat < 0) seat = 0;
                rb_execute_effect_ex(g, seat, g->queue.resume_eff->child[0],
                                     g->queue.resume_host);
            }
            return;
        }
        rb_resolver_clear_choice_state(self);
        return;
    }
    if (strstr(tgt, "position_change")) {
        rb_resolver_handle_position_change_choice(self, g, tgt, sel);
        return;
    }
    if (!strcmp(tgt, "or_card_types")) {
        /* look.rs::handle_or_card_types -- the answer was recorded by the
           caller (choice.c:7314-7320); re-enter the parent look_and_select's
           select half with it. The generic default below only clears, so the
           select never ran again and the chosen type was dropped. */
        extern void rb_look_resume_or_gate(GameState *g, int actor);
        int who = answerer;
        rb_resolver_clear_choice_state(self);
        rb_look_resume_or_gate(g, who);
        return;
    }
    /* default: record chosen target then clear */
    if (g->queue.resume_eff && sel[0]) rb_set_chosen_target(g->queue.resume_eff, sel);
    rb_resolver_clear_choice_state(self);
    rb_drain_ability_queue(g);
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

/* ── Deck-order context: the C's LookAndSelectStep::Order { ordered } (choice.rs:2990) ──
 *
 * File-static for the same reason g_look is: the prompt spans several queue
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
        r->carried.order_n = 0;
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
    g->queue.resume_look_owner = pl;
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
    if (r->carried.order_n < RB_MAX_ZONE)
        r->carried.order_cards[r->carried.order_n++] = (int16_t)pool[idx];
    rb_look_remove(g, pl, pool[idx]);
    n = rb_looked_at_pool(g, pl, pool, RB_MAX_ZONE);
    if (n > 1) {
        int actor = (r->carried.order_actor >= 0 && r->carried.order_actor <= 1)
                        ? r->carried.order_actor : pl;
        order_emit_prompt(g, pl, actor, n);
        return 1;
    }
    for (int i = 0; i < n && r->carried.order_n < RB_MAX_ZONE; i++)
        r->carried.order_cards[r->carried.order_n++] = (int16_t)pool[i];
    rb_look_clear(g, pl);
    RbPlayer *P = &g->p[pl];
    if (getenv("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[ORDER_ANS] pl=%d idx=%ld pool_n=%d order_n=%d deck_n=%d\n",
                pl, idx, n, (int)r->carried.order_n, P->deck.n);
    if (r->carried.order_to_bottom) {
        for (int i = 0; i < r->carried.order_n; i++) {
            if (P->deck.n >= RB_MAX_ZONE) break;
            P->deck.cards[P->deck.n++] = r->carried.order_cards[i];
        }
    } else {
        for (int i = r->carried.order_n - 1; i >= 0; i--) {
            if (P->deck.n >= RB_MAX_ZONE) break;
            for (int k = P->deck.n; k >= 1; k--) P->deck.cards[k] = P->deck.cards[k - 1];
            P->deck.cards[0] = r->carried.order_cards[i];
            P->deck.n++;
        }
    }
    for (int i = 0; i < r->carried.order_n; i++)
        rb_resolver_moved_push(g, r->carried.order_cards[i]);
    r->carried.order_n = 0;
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
    if (g->queue.resume_host >= 0 && saved <= 0)
        g->activating_card = g->queue.resume_host;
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

/* The flag encoding of an extra (misc.c extra_true: "true" or "1"). */
static int choice_extra_true(const AbilityEffect *e, const char *k)
{
    const char *v = rb_effect_extra(e, k);
    return v && (!strcmp(v, "true") || !strcmp(v, "1"));
}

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
    if (getenv("RB_POS_DEBUG"))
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
            int host = g->queue.resume_host;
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
        const char *fixed_dest = rb_effect_extra(entry_eff, "position");
        if (!fixed_dest) fixed_dest = route_fixed;   /* misc.c route tail */
        if (getenv("RB_POS_DEBUG"))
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
            int pl = (target_str && !strcmp(target_str, "self") && actor >= 0 && actor <= 1)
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
        int is_formation = entry_eff && choice_extra_true(entry_eff, "multiple_targets");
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
            int pl = (target_str && !strcmp(target_str, "self") &&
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
                rb_effect_append_extra_borrowed(&eff_tmp, "group_names",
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
            if (getenv("RB_POS_DEBUG"))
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
    int pl = (target_str && !strcmp(target_str, "self") && actor >= 0 && actor <= 1)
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
    if (getenv("RB_POS_DEBUG"))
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
        choice_apply_position_destination(g, pl, g->queue.resume_host, dst_idx);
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
    if (g->queue.resume_eff && modifier) {
        modifier(g->queue.resume_eff);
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
                int passed = rb_eval_condition_for_host(g, choice_master_seat(g, g->active), g->queue.resume_host, ab.effect->alternative_condition);
                self->conditional_choice = passed ? 0 : 1;
            }
            rb_free_ability(&ab);
        }
    }
    /* if pending_choice was primary/alternative, clear and resume */
    if (self->conditional_choice==0) {
        /* primary branch */
        if (g->queue.resume_eff && g->queue.resume_eff->primary_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), g->queue.resume_eff->primary_effect, g->queue.resume_host);
        }
    } else {
        if (g->queue.resume_eff && g->queue.resume_eff->alternative_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), g->queue.resume_eff->alternative_effect, g->queue.resume_host);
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
    if (g->queue.resume_eff) {
        /* record formation plan for sequential position changes */
        if (self->n_formation_plan < RB_STAGE_SIZE) self->formation_plan[self->n_formation_plan++] = idx;
        rb_resume_position_change(g, actor, g->queue.resume_eff, g->queue.resume_host, idx);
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
        choice_apply_position_destination(g, actor, g->queue.resume_host, idx);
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
    if (g->queue.resume_host >= 0) {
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
        if (getenv("RB_POS_DEBUG"))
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
        if (getenv("RB_MOVE_DEBUG"))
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
                                                      : g->queue.resume_host;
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
            rb_cost_pay_parked_choice(g, pick);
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
                int passed = rb_eval_condition_for_host(g, choice_master_seat(g, g->active), g->queue.resume_host, ab.effect->condition);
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
        if (g->queue.resume_eff && g->queue.resume_eff->primary_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), g->queue.resume_eff->primary_effect, g->queue.resume_host);
            if (g->queue.has_pending) return;
        }
    } else {
        /* false branch: alternative */
        if (g->queue.resume_eff && g->queue.resume_eff->alternative_effect) {
            rb_execute_effect_ex(g, choice_master_seat(g, g->active), g->queue.resume_eff->alternative_effect, g->queue.resume_host);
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
        if (getenv("RB_MOVE_DEBUG"))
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
    if (getenv("RB_MOVE_DEBUG") && g->queue.has_pending)
        RB_DEBUG_LOG( "[CLEAR_PENDING] kind=%d target=%s zone=%s\n",
                g->queue.pending.kind, g->queue.pending.target, g->queue.pending.zone);
    if (g->queue.has_pending && g->queue.pending.target[0] &&
        !strcmp(g->queue.pending.target, "conditional_optional"))
    memset(&g->queue.pending, 0, sizeof(g->queue.pending));
    g->queue.has_pending = 0;
    g->queue.deferred = NULL;
    g->queue.resume_is_select = 0;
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
static void choice_run_skipped_continuation(GameState *g, AbilityEffect *def, int is_cost,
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
static int choice_is_committed_cost_reprompt(const RbChoice *ch)
{
    return ch && ch->allow_skip == 0 && ch->count > 0 &&
           ch->route == RB_ROUTE_OPTIONAL_COST;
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
static int choice_deferred_conditional_gate(GameState *g, const RbChoice *ch,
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

static int choice_declined_cost_stop(GameState *g, const RbChoice *ch)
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

/* ── the MoveCardsPosition answer ────────────────────────────────────────────
   Rust dispatches a position answer on the CHOICE KIND, never on a resume mode
   (result_handlers.rs:233-238 matches
   `(Choice::SelectPosition{..}, PositionSelected{..})`), so this ONE handler
   serves both C routes that can carry a SelectPosition: the mode==1 producer
   park (move.c:1813) and the generic kind switch. */
static const char *choice_stage_position_name(const RbChoice *saved, int answer_idx)
{
    /* turn/actions/mod.rs:1453-1470: the INDICES answer channel (the one the C
       answer path uses) is an ORDINAL into the offered position CSV, which this
       producer parks in pending.target ("center,right_side" when the left slot
       is occupied), then normalized to the canonical area names. Only the
       card_id channel (mod.rs:1471-1483) uses the GLOBAL [left,center,right]
       slots. The old body always used the global mapping, so answer 0 on a
       "center,right_side" offer placed the member LEFT -- on top of the
       occupant (measured S: 矢澤にこ was evicted from the left area). */
    static char out[32];
    if (answer_idx < 0) return "center";
    const char *offered = saved && saved->target[0] ? saved->target : NULL;
    if (offered) {
        int k = 0;
        const char *p = offered;
        while (p && *p) {
            const char *comma = strchr(p, ',');
            int len = comma ? (int)(comma - p) : (int)strlen(p);
            while (len > 0 && (*p == ' ' || *p == '\t')) { p++; len--; }
            while (len > 0 && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
            if (k == answer_idx) {
                if (len > (int)sizeof(out) - 1) len = (int)sizeof(out) - 1;
                memcpy(out, p, (size_t)len);
                out[len] = '\0';
                if (!strcmp(out, "left_side")) strcpy(out, "left");
                else if (!strcmp(out, "right_side")) strcpy(out, "right");
                return out;
            }
            k++;
            if (!comma) break;
            p = comma + 1;
        }
        return "center";
    }
    if (answer_idx == 0) return "left";
    if (answer_idx == 1) return "center";
    if (answer_idx == 2) return "right";
    return "center";
}

static void choice_apply_move_cards_position(GameState *g, int actor, int host,
                                             const RbChoice *saved, int answer_idx,
                                             const AbilityEffect *cont, int cont_from)
{
    if (!g) return;
    /* The MoveCardsPosition context the producer parked: target rides in
       target_player_id, source_zone in resume_draw_source, state_change in
       resume_move_state (rb_move_place_card_with_stage_choice, move.c). */
    const char *target = (saved && saved->target_player_id[0]) ? saved->target_player_id : "self";
    const char *src_zone = g->queue.resume_draw_source[0] ? g->queue.resume_draw_source : "stage";
    const char *state_change = g->queue.resume_move_state[0] ? g->queue.resume_move_state : NULL;
    rb_move_handle_select_position(g, actor, choice_stage_position_name(saved, answer_idx),
                                   host, target, src_zone, state_change);
    /* Rust stage_discard.rs:826 `self.awaiting.reprompt`: once the position
       sub-choice has placed the card (and nothing deeper is pending), surface
       the deferred budget-filtered reprompt instead of continuing the tail. */
    {
        RbResolverState *dr = rb_cur_resolver(g);
        if (!rb_has_pending_choice(g) && dr && dr->awaiting.discard_def_reprompt_active) {
            dr->awaiting.discard_def_reprompt_active = 0;
            g->queue.pending = dr->awaiting.discard_def_reprompt;
            g->queue.has_pending = 1;
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            if (getenv("RB_MOVE_DEBUG"))
                RB_DEBUG_LOG( "[DEF_REPROMPT] surfaced count=%d cost_total=%d\n",
                        dr->awaiting.discard_def_reprompt.count,
                        dr->awaiting.discard_def_reprompt.cost_total);
            return;
        }
    }
    /* handle_select_position returns into provide_choice_result, which then
       runs resume_pending_actions (choice.rs:108-126) — Rust's ONE consumer of
       the parked tail. rb_move_handle_select_position fires the placed card's
       登場 first (mod.rs:2423), which is what raises the NEXT prompt, so the
       tail is resumed only when nothing is pending. */
    if (!rb_has_pending_choice(g))
        rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
}

/* The mover-answer continuation lives in look.c (it owns the looked-at pool
   state); declared here the way this tree declares cross-TU helpers. */
extern void rb_look_resume_move_answer(GameState *g, int owner, const int *indices, int n_indices);
/* The fully-drained trigger-batch tail (game_state_abilities.c). Not in
   include/rabuka.h; declared here the same way. */
extern void rb_batch_end_cleanup(GameState *g);

/* Retire the single-slot continuation when it points INTO a keepalive tree that
 * is about to be released. The slot is a raw AbilityEffect* (Rust's counterpart
 * is an owned Arc in the resolver's in-flight state), so releasing the tree
 * without retiring the slot leaves a dangling pointer that a later answer reads
 * (choice_deferred_gate_armed reads cont->action). See the note at the call
 * site in the resume tail, and rb_effect_tree_contains (core/alloc.c) for the
 * containment walk that mirrors the tree's own free list.
 *
 * Declared locally in engine.c, which has the second release site (the inline
 * activation teardown), the way this tree declares cross-TU helpers. */
/* rb_retire_dangling_continuation DELETED: no raw resume_parent slot remains;
   pending_actions holds owned deep clones independent of keepalive trees. */

/* Rust stage_discard.rs:677 / choice/mod.rs:263-274 vs select_card.rs:651-664.
   An empty answer to a skippable SelectCard in discard/waitroom goes through
   finalize_choice -> resume_pending_actions, so a sequential's remaining steps
   still run: Ruby PL!S-pb2-018-P＋ "recover up to 2 own CYaRon! lives, then
   opponent's" must still offer the opponent's prompt when the first is declined.
   Hand, looked_at, revealed_cards and energy prompts keep the existing
   drop-the-tail behavior (handle_hand_selection / handle_general_skip). */
static int choice_empty_select_cards_drops_tail(const RbChoice *ch)
{
    if (!ch || !ch->allow_skip) return 0;
    if (ch->zone[0] && strcmp(ch->zone, "discard") && strcmp(ch->zone, "waitroom"))
        return 1;
    if (ch->target[0] && !strcmp(ch->target, "opponent")) return 1;
    return 0;
}

/* R4c-3: shared context for the typed choice-answer handlers below (mirrors
   Rust's AbilityResolver::handle_* + ExecutionContext). The handlers are the
   former rb_resume_with_choice_indices_impl switch arms, moved verbatim so
   each variant has ONE named handler to diff against Rust. */
typedef struct RbAnswerCtx {
    GameState *g;
    RbAbilityResolver *self;
    const RbChoice *saved_pending;
    const int *selected_indices;
    int n_indices;
    int selected_idx;
    const char *selected;
    int was_skip;
    int actor;
    int host;
    int entry_actor;
    AbilityEffect *eff;
    AbilityEffect *def;
    AbilityEffect *target_selection_eff;
    const AbilityEffect *cont;
    int cont_from;
    int is_cost;
    const int *sel_multi;
    int n_sel_multi;
    int resume_tail;
} RbAnswerCtx;

/* R4c-3: typed SelectCard answer handler (mirrors Rust result_handlers.rs
   SelectCard dispatch -> handle_select_card). */
static void choice_answer_select_card(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int n_indices = c->n_indices;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    int is_cost = c->is_cost;
    AbilityEffect *def = c->def;
    AbilityEffect *target_selection_eff = c->target_selection_eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    const int *sel_multi = c->sel_multi;
    int n_sel_multi = c->n_sel_multi;
    g->queue.pending = saved_pending;
    g->queue.has_pending = 1;
    /* Faithful handle_select_card dispatch: reveal and hand-cost selections
        are applied directly by the handler (which moves cards / records the
        cost result). Plain selects still re-run the deferred effect, because
        in the C engine the deferred effect performs the actual zone move
        based on the chosen index — the engine models selection via
        deferred re-execution rather than the handler doing the move. */
    const char *pzone = g->queue.pending.zone[0] ? g->queue.pending.zone : "hand";
    int cur = g->queue.cur;
    int eff_started = (cur >= 0 && cur < RB_QUEUE_DEPTH) ? g->queue.entries[cur].effect_started : 0;
    char ca[48]; ca[0] = '\0';
    int from_debut = 0;
    int hc = rb_queue_cost_action_for_choice(g, &saved_pending, ca, sizeof(ca), &from_debut);
    /* The reveal arm answers in the handler (it records the revealed
       cards and decrements the re-prompt), so the deferred effect must
       NOT be re-run underneath it.  Same gate as
       rb_resolver_handle_select_card: the producer's flag first, the
       legacy target/zone substring second. */
    int rev = choice_is_reveal_prompt(&saved_pending) ||
              choice_reveal_is_legacy_text(&saved_pending);
    /* `cost_hand` means the handler just paid a hand COST, so the ability
       must not be resolved twice. A QUEUED ability carries itself in
       queue.entries[cur] and advances cost -> effect inside
       rb_drain_ability_queue, which is why the deferred continuation was
       skipped there. The inline 登場 loop has no entry at all, so
       queue.deferred IS its only execution context and Rust's
       `run_ability_effect` (engine.rs:267-286, reached once
       run_effect_gates has no gate left to stop it) is exactly this
       `rb_execute_effect_ex`. */
    int cost_hand = (!eff_started && hc && !strcmp(pzone, "hand") && !from_debut);
    int sel_before = g->n_selected_cards;
    /* Rust dispatches the WHOLE answer (result_handlers.rs:41-65 copies
       `indices.to_vec()`), so an answer naming more than one card must
       not be collapsed to indices[0]. `selbuf`/`selected` above only
       ever carry the first pick, which is what makes the single-index
       handler below re-prompt for the remainder — or, on the arms that
       do not re-prompt at all (the energy placements), silently drop
       every pick but the first. Give the multi-index port the mapped
       list first; it declines (returns 0) for the zones it does not
       cover, and then the single-index path runs exactly as before. */
    int multi = 0;
    if (!was_skip && n_indices > 1) {
        multi = choice_handle_multi_indices(&self, g, &saved_pending,
                                            sel_multi, n_sel_multi);
        if (multi) {
            if (multi < 0) { RB_DEBUG_LOG( "[SELECT_CARD_MULTI] required hand selection was empty\n"); }
            else RB_DEBUG_LOG( "[SELECT_CARD_MULTI] n=%d count=%d zone=%s target=%s\n",
                         n_sel_multi, saved_pending.count, saved_pending.zone,
                         saved_pending.target);
        } else {
            /* not one of the arms it covers: restore the pending choice
               for the single-index handler. */
            g->queue.pending = saved_pending;
            g->queue.has_pending = 1;
        }
    }
    if (!multi) {
        int rc = rb_resolver_handle_select_card(&self, g, selected);
        /* choice.rs:1205-1207 — `handle_hand_selection` returns Err for a
           MANDATORY pick answered with NO cards, before any re-prompt, and
           that Err propagates out of `resume_queue_with_choice`, so the
           resolution ends with no prompt outstanding. The C spells the Err as
           `return -1`, which on its own leaves the answered prompt in place
           — and now that the decline arms above no longer intercept a
           mandatory empty answer, a harness that keeps answering empty
           re-answered the same prompt for ever (measured: target_selection
           looped on `[RESUME_ANY] kind=1 zone=hand ... idx=-1` until the
           run was cut off). Take the prompt down the way the error path
           does. */
        if (rc < 0 && rb_has_pending_choice(g))
            rb_clear_pending_choice(g);
    }
    if (getenv("RB_DRAIN_TRACE") && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
        RB_DEBUG_LOG( "[ANSWER_OPTRES] after_select cur=%d optres=%d cost_paid=%d eff_started=%d pending=%d\n",
                g->queue.cur, g->queue.entries[g->queue.cur].optional_cost_result,
                g->queue.entries[g->queue.cur].cost_paid,
                g->queue.entries[g->queue.cur].effect_started,
                rb_has_pending_choice(g));
    if (rb_has_pending_choice(g) && def) g->queue.deferred = def;
    if (!was_skip && target_selection_eff && !rb_has_pending_choice(g)) {
        /* Rust misc.rs:1412-1413: the effect parked for a target-selection prompt
           is the effect with target_count REMOVED, so re-running it applies the
           resource to the member the player just picked (Rust misc.rs:1840-1841)
           rather than re-deriving targets from the stage. Only clear it when this
           answer actually produced a new selection; otherwise the saved effect
           still carries its own target_count limit and must keep it. */
        RB_DEBUG_LOG( "[TSAVE_RUN] sel_before=%d now=%d eff_action='%s' host=%d\n",
                sel_before, g->n_selected_cards,
                rb_effect_action_str(target_selection_eff) ? rb_effect_action_str(target_selection_eff) : "-", host);
        if (g->n_selected_cards > sel_before)
            stage_saved_effect_clear_target_count(target_selection_eff);
        /* entry_actor, not the answering seat: the saved effect belongs
           to the ABILITY, so its target resolution keys on the ability
           owner. With an opponent-answered prompt (Q118 step 2) the
           answer's seat is the opponent, and running the saved effect
           as them moved the wrong side's card (parity_sequential H:
           "at least one live card left the waitroom" failed and the H5
           census grew by 2). Rust's spawn_context is the effect's own
           target, not the answerer. */
        rb_execute_effect_ex(g, entry_actor, target_selection_eff, host);
        rb_effect_free(target_selection_eff);
        g->queue.target_selection_eff = NULL;
        /* NOT cleared: Rust's Selection.cards is owned by the
           RESOLUTION and survives the saved effect's re-run
           (ability/choice/mod.rs resume_pending_actions; the pool is
           reset when the next entry starts, queue.rs). Clearing it here
           made the very next sequential sub-action blind to the pick:
           parity_cce_gaps a8's heart step re-prompted (and then fell
           through to the opponent's same-name copy because the
           rejected pick left no selection). */
    } else if (was_skip && target_selection_eff) {
        /* A skip DROPS the parked action in Rust: handle_general_skip
           takes and drops the entry's pending actions
           (result_handlers.rs:93-101), so the saved effect must not
           survive to a later answer -- it is a raw deep clone the
           answer arm owns. */
        rb_effect_free(target_selection_eff);
        g->queue.target_selection_eff = NULL;
    }
    /* choice.rs:277-286 finish_sequential_cost — answering the FIRST
       leg of a half-paid SequentialCost (e.g. Eri PL!-PR-023-PR ab#1's
       「メンバー1人をウェイトにし、手札を1枚控え室に置く」) must pay
       the remaining legs BEFORE the deferred effect runs. Without
       this the trailing hand-discard leg was skipped (3 kidou tests). */
    if (!was_skip) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(g);
        if (rb_has_pending_choice(g) && def) g->queue.deferred = def;
    }
    if (!was_skip && def && !rev && !cost_hand && !rb_has_pending_choice(g)) {
        RB_DEBUG_LOG( "[RESUME_EXEC] def=%p action=%s is_cost=%d host=%d entry_actor=%d activating=%d pid='%s' cpid='%s'\n",
                (void *)def, rb_effect_action_str(def) ? rb_effect_action_str(def) : "-", is_cost, host, entry_actor,
                g->activating_card,
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].player_id : "?",
                (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
                    ? g->queue.entries[g->queue.cur].choice_player_id : "?");
        if (is_cost) rb_pay_cost(g, entry_actor, def);
        else         rb_execute_effect_ex(g, entry_actor, def, host);
    }
    if (target_selection_eff && !rb_has_pending_choice(g)) {
        /* DEFECT, FIXED. This used to be
               g->queue.cur++;
               g->queue.n_entries = 0;
           and both halves were wrong.

           What Rust does at this arm: nothing to `entries`, and
           `current_index` moves only because the ENTRY completes.
           The prompt is `Choice::SelectCard` with `is_select_action`,
           so handle_select_card records the picked cards and then
           dispatches on the DECLARED intent, where
           `StageSelectIntent::CollectTargets => return Ok(())`
           (choice.rs:2202-2204) is a bare return; provide_choice_result
           (choice.rs:306-323) is `dispatch_choice_result` and nothing
           more. The target_count-REMOVED clone the producer parked as
           pending_actions[0] (effects/target.rs:347-352) is what runs
           next, via resume_pending_actions — not a queue-shape change.

           What the C's line did instead: destroyed EVERY entry — the other
           seat's entries and any entry parked mid-resolution behind an
           open prompt — by lowering `n_entries` without running a drop.
           An entry OWNS its `pending_actions` deep clones
           (entry_clear_pending_actions is the C's `Vec::retain` drop),
           so every dropped entry leaked them; and the preceding `cur++`
           was left one past a zero-length queue.

           The fix is `complete_current` (queue.rs:437-451): mark THIS
           entry completed, set Idle, `current_index += 1` — nothing else.
           It is deliberately NOT paired with `clear_completed` here:
           Rust performs that reclamation at ONE site, abilities.rs:1901,
           which the C already reproduces at
           core/game_state_abilities.c:2676. Running it here as well was
           measured and is a regression — it retires the surviving
           entries' queue position early and costs +7 on parity_cce_gaps
           (a20_other_same_name and a7_q30_only_one_buffed stop selecting
           ONE target and start applying to all candidates). Leaving the
           completed entry in place until abilities.rs:1901 is what lets
           the owned deep clones be freed by a real retain-drop instead of
           leaked, and `cur` is never left dangling because `n_entries`
           still describes a queue the increment is inside.

           Guarded on `!rb_has_pending_choice(g)`: when re-running the
           saved effect raises ANOTHER prompt the entry is NOT finished
           (resume_pending_actions stamps effect_started and returns,
           choice.rs:122-130), and Rust refuses to complete for exactly
           that reason ("skipping complete_current — pending choice
           exists", turn/actions/mod.rs:1552-1557). The old
           unconditional truncation destroyed the queue in that case too,
           with the open prompt still riding on it. */
        if (rb_queue_has_pending_actions(g)) {
            /* Rust's resume_pending_actions runs the parked list in
               ORDER: the saved primary first (just above), then the
               tail -- here the conditional's `finish` clone
               (conditional_on.rs:39-45). Completing the entry at this
               point ORPHANED that tail: MEASURED on Burn!! (PL!N-bp7-
               029-L), the under-cards moved at TSAVE_RUN and the
               score condition had already been dropped, so it read
               moved_n=0 and never scored (Rust
               live_success_under_member_count_score_test.rs:70-90
               expects +1). */
            rb_queue_resume_pending_actions(g);
        } else {
            rb_queue_complete_current(g);
        }
    }
    /* Rust handle_general_skip (result_handlers.rs:93-101) TAKEs and
       DROPS the parked pending actions on a skippable SelectCard
       answered with nothing: `gs.ability_queue.take_pending_actions();`
       then clear_choice_state + resume_execution (a no-op for every
       context but LookAndSelect). The C instead ran the batch through
       the continuation, executing the ability's remaining steps AFTER
       the player declined (parity_jidou leaves_stage declined position
       change: a sequential ran on the skip and re-opened a choice). A
       mandatory SelectCard answered empty is CardSelected([]), not
       Skip (see the `decline` note above), so allow_skip is the test. */
    if (was_skip && choice_empty_select_cards_drops_tail(&saved_pending)) {
        /* Rust select_card.rs:651-664 hand-zone empty answer TAKEs and
           DROPS the parked pending actions on a skippable SelectCard
           answered with nothing, then resume_execution runs with an
           EMPTY continuation. The C has a second route for the same
           tail -- the `cont` sibling walk below -- so taking the batch
           is not enough: the walk re-ran re_yell/perform_yell after the
           declined optional discard (parity_jidou_move_yell
           daisuki_skip_discard_no_re_yell: got 1 expected 0). Retire
           cont only when something was actually taken, so a take on an
           empty batch cannot change a caller that needs the fallback. */
        if (rb_queue_take_pending_actions(g) > 0)
            cont = NULL;
    }
    /* choice.rs:277-286 finish_sequential_cost — on the FIRST leg of a
       half-paid SequentialCost, pay the remaining sub-costs BEFORE
       the sibling continuation runs the ability's effect (Eri
       PL!-PR-023-PR ab#1's trailing hand discard). A leg that opens
       its own prompt sets has_pending and suppresses cont below. */
    if (!was_skip) {
        extern int rb_finish_sequential_cost(GameState *g);
        rb_finish_sequential_cost(g);
    }
    if (!rb_has_pending_choice(g)) {
        if (getenv("RB_TRACE_PENDING"))
            RB_DEBUG_LOG( "[CONT_SIB] cont=%p cont_from=%d rev=%d def=%p action='%s'\n",
                    (void *)cont, cont_from, rev, (void *)def,
                    def && rb_effect_action_str(def) ? rb_effect_action_str(def) : "-");
        rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
    }
    c->cont = cont;
#undef saved_pending
#undef self
}

/* R4c-3: typed SelectTarget answer handler (mirrors Rust
   result_handlers.rs SelectTarget dispatch -> handle_select_target). */
static void choice_answer_select_target(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    int selected_idx = c->selected_idx;
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    AbilityEffect *eff = c->eff;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* select_number is Rust's SelectTarget { target: "choice_string" }:
       the chosen number store + clear + resume lives in
       rb_resolver_handle_number_selection. */
    if (saved_pending.target[0] && !strcmp(saved_pending.target, "choice_string")) {
        rb_resolver_handle_number_selection(g, was_skip ? -1 : selected_idx);
        return;
    }
    if (getenv("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[SEL_TGT_CASE] target='%s' skip=%d sel='%s'\n",
                saved_pending.target, was_skip, selected ? selected : "-");
    /* record the chosen target via the handler, then run the deferred
        effect that consumes it (C models target selection via deferral). */
    /* 「自分または相手」 needs the continuation that was parked with the
       prompt: choice.rs:2856-2907 reads `steps.first()` AFTER the answer
       and applies it with set_chosen_target, and the C's twin is the
       `self_or_opponent` arm at choice.c:3855-3870, which reads
       `g->queue.resume_eff` for the seat and for the child it parks with
       rb_queue_set_pending_actions. `g->queue.resume_eff = NULL` below the
       `rb_clear_pending_choice` call (choice.c:4795) ran BEFORE this
       dispatch, so the branch always read NULL and could never fire:
       neither rb_set_chosen_target nor rb_queue_set_pending_actions reached
       the chosen seat. Re-park the pointer captured at the top of this
       function for exactly that route and take it straight back afterwards,
       so every other reader still sees the cleared state.
       executor.c still needs its own half — `choose_target_player` must be
       structural there (executor.c:52) or the engine never walks its
       effect_steps, and no prompt of this shape is raised at all. */
    {
        /* or_card_types gate: record the chosen TYPE before the
           continuation runs, so the reveal/select that follow read it
           (look.rs::handle_or_card_types). */
        if (!was_skip && saved_pending.target[0] &&
            !strcmp(saved_pending.target, "or_card_types") &&
            selected_idx >= 0 && selected_idx < saved_pending.n_heart_options)
            rb_look_record_or_answer(g, saved_pending.heart_options[selected_idx]);
        int restore = (eff != NULL && saved_pending.target[0] &&
                       (!strcmp(saved_pending.target, "self_or_opponent") ||
                        !strcmp(saved_pending.target, "selfOrOpponent")));
        if (restore) g->queue.resume_eff = eff;
        /* A change_state optional gate (state.c; Rust change_state.rs:
           583 emit_pay_skip_gate with ChoiceRoute::ChangeState): option
           0 is the REFUSAL, option 1 accepts. Rust re-runs the saved
           change_state effect with optional_cost_result recorded, and a
           refusal is stopped by optional_cost_skip_gate
           (gates.rs:195-213), which drops the parked tail. The C parked
           no effect (def == NULL) and walked the conditional tail
           either way: a decline still moved the live card (and the
           「そうした場合」 consequence ran), while an accept never
           activated the member. */
        if (saved_pending.target[0] &&
            !strcmp(saved_pending.target, "change_state_optional")) {
            int pay_gate = !was_skip && selected_idx != 0;
            int cur0 = g->queue.cur;
            if (cur0 >= 0 && cur0 < RB_QUEUE_DEPTH)
                g->queue.entries[cur0].optional_cost_result = pay_gate ? 1 : 0;
            /* No entry on the inline path: the queue latch is its
               carrier, consumed by the gate in state.c. */
            g->queue.last_optional_cost_result = pay_gate ? 1 : 2;
            if (!pay_gate) {
                /* optional_cost_skip_gate: the resolution stops here. */
                rb_queue_take_pending_actions(g);
                g->queue.last_optional_cost_result = 0;  /* consumed: do not leak into a later gate */
                rb_resolver_clear_choice_state_and_resume(&self);
                c->resume_tail = 1;
                return;
            }
            /* Accepted: run the change_state step that raised the gate
               again -- it reads optional_cost_result and now takes the
               effect branch instead of re-raising the gate. */
            {
                int step = -1;
                if (cont)
                    for (int j = cont_from - 1; j >= 0 && j < cont->n_child; j--)
                        if (cont->child[j] && rb_effect_action_str(cont->child[j]) &&
                            !strcmp(rb_effect_action_str(cont->child[j]), "change_state")) {
                            step = j; break;
                        }
                if (step >= 0)
                    rb_execute_effect_ex(g, entry_actor, cont->child[step], host);
            }
            if (!rb_has_pending_choice(g))
                rb_resolver_continue_siblings(g, entry_actor, host, cont, cont_from);
            return;
        }
        /* Rust dispatches (SelectTarget, Skip) to handle_general_skip
           -- result_handlers.rs:205-227 -- and NEVER to handle_select_
           target. An empty SelectTarget answer IS a Skip
           (turn/actions/mod.rs:1157-1214), so calling the handler here
           re-raised the position prompt the player had just declined
           (parity_jidou leaves_stage declined position change:
           [RESUME_ANY] kind=2 target=position|destination idx=-1, then
           a NEW pending choice).
           Scoped to the POSITION prompt: a blanket guard regressed
           parity_under_member's optional-payment gate, whose decline
           arm lives in rb_resolver_handle_select_target (the skip of
           an optional COST is not Rust's handle_general_skip shape --
           it goes through the pay/skip handlers). */
        int is_position_prompt = saved_pending.target[0] &&
            (!strcmp(saved_pending.target, "position|destination") ||
             !strcmp(saved_pending.target, "position"));
        if (!was_skip || !is_position_prompt) {
            /* The position handler maps the answer through the prompt's
               ordered candidate list (filtered_indices), which the
               generic resume cleared above; hand the saved prompt back
               for the duration of the dispatch. Rust still has the
               choice in hand when its handler runs (choice.rs:306-323). */
            if (is_position_prompt && !was_skip) {
                g->queue.pending = saved_pending;
                g->queue.has_pending = 1;
            }
            rb_resolver_handle_select_target(&self, g, saved_pending.target[0] ? saved_pending.target : NULL, selected);
        }
        /* Take back ONLY the pointer this block re-parked: the
           continuation above can raise a NEW prompt that owns its own
           resume_eff (measured: Kasumi live-start look-then-discard set
           eff in the move step, this line nulled it, and the looked_at
           answer then ran with eff=NULL -- the card went to hand
           instead of the waitroom). A new context must survive. */
        if (restore && g->queue.resume_eff == eff) g->queue.resume_eff = NULL;
    }
    /* Inline activation: the pay/skip answer above can raise the COST's
       own target prompt (a wait-cost member selection). The deferred
       effect parked with the gate must survive that second round trip;
       the stage-intent arm (rb_resolver_handle_stage_selection) runs it
       once the cost is settled. Without this re-park the effect was
       dropped: parity_state_per_card D (鬼塚夏美) never waited the
       opponent. Rust keeps it in the resolver across the prompt
       (resolver.rs:1615-1617 returns with awaiting.choice set). */
    if (rb_has_pending_choice(g) && def) g->queue.deferred = def;
    /* gates.rs:195-213 `optional_cost_skip_gate` is a POST_COST gate:
       when the optional cost was DECLINED the resolution stops before
       the ability's effect. The pay/skip prompt's own option order is
       [skip, pay] (cost/handlers.rs handle_optional_cost_payment reads
       the answer as a boolean), so index 0 (or a real Skip) is the
       refusal. Without this test the parked effect ran anyway --
       measured on D12: the 2E gate was answered 0 and 宮下愛's deploy
       effect still executed, taking a hand member to stage. */
    int pay_skip_prompt = saved_pending.target[0] &&
        (strstr(saved_pending.target, "pay_optional") ||
         strstr(saved_pending.target, "skip_optional"));
    int gate_declined = pay_skip_prompt && (was_skip || selected_idx == 0);
    if (!was_skip && !gate_declined && def && !rb_has_pending_choice(g)) {
        /* Rust publishes `gs.activating_card` for the WHOLE resolution
           (resolver.rs:1317); the C restores it when the activation
           frame unwinds, so this deferred run read the stale 0. The
           baton-touch arm's cost comparison reads it
           (condition.c:2816) and its guard is `act >= 0`, so 0 passed
           as a REAL id: PL!HS-bp2-009-P compared the replaced member's
           cost against card 0 and the gate failed. Restore the host for
           the run, put it back afterwards (same rule as the
           continuation walk, choice.c:6485-6492). */
        int saved_act = g->activating_card;
        if (host >= 0) g->activating_card = host;
        int dat = rb_effect_action_type(def);
        if (rb_effect_action_str(def) && (dat == RB_ACTION_PAY_ENERGY ||
                            dat == RB_ACTION_ACTIVATION_COST))
            rb_pay_cost(g, actor, def);
        else
            rb_execute_effect_ex(g, actor, def, host);
        g->activating_card = saved_act;
    }
    /* Same general-skip discard as the SelectCard arm above (kept to
       the skippable shape: an optional COST's skip is handled by the
       pay/skip arms and must not discard its parked work). */
    if (was_skip && saved_pending.allow_skip)
        rb_queue_take_pending_actions(g);
    if (!rb_has_pending_choice(g))
        /* Rust executes resumed effects in the RESOLVER's context, i.e.
           the ability OWNER (entry player), not the seat that had to
           answer the prompt. `actor` here is the prompt's Choice.actor (the
           answering seat); rb_queue_pause_for_choice copies it from the
           emitter. A P2-owned ability answered on P1's turn therefore ran
           its tail as P1 (measured M1: a P2-owned 吟子's change_state
           scanned P2's own stage instead of P1's). */
        rb_resolver_continue_siblings(g, entry_actor, host, cont, cont_from);
#undef saved_pending
#undef self
}

/* R4c-3: typed SelectHeartColor answer handler. */
static void choice_answer_heart_color(RbAnswerCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
    const char *selected = c->selected;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* record the picked heart color via the handler, then run the deferred
        gain_resource that consumes it. */
    rb_resolver_handle_heart_color_selection(&self, g, selected);
    if (!was_skip && def) {
        int dat = rb_effect_action_type(def);
        if (rb_effect_action_str(def) && (dat == RB_ACTION_PAY_ENERGY ||
                            dat == RB_ACTION_ACTIVATION_COST))
            rb_pay_cost(g, actor, def);
        else
            rb_execute_effect_ex(g, actor, def, host);
    }
    rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
#undef self
}

/* R4c-3: typed SelectPosition answer handler. */
static void choice_answer_position(RbAnswerCtx *c)
{
    GameState *g = c->g;
    const RbChoice *saved_pending = c->saved_pending;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    int actor = c->actor;
    int host = c->host;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* The same handler as the mode==1 park above — one twin, one place.
       The old body read the parked seat/zone/state off
       `g->queue.resume_eff`, which the position producer never sets (and
       which the prompt's own answer path may already have freed), and it
       handed the ANSWER INDEX to the handler as the position NAME, so
       rb_stage_position_index("0") was -1 and the card fell to hand. */
    if (!was_skip)
        choice_apply_move_cards_position(g, actor, host, saved_pending,
                                         selected_idx, cont, cont_from);
}

/* R4c-3: typed SelectAutoAbility answer handler. */
static void choice_answer_auto_ability(RbAnswerCtx *c)
{
    GameState *g = c->g;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    rb_resolver_handle_auto_ability_selection(g, was_skip ? -1 : selected_idx);
}

/* R4c-3: default answer handler (no typed variant matched). */
static void choice_answer_default(RbAnswerCtx *c)
{
    GameState *g = c->g;
    int was_skip = c->was_skip;
    int is_cost = c->is_cost;
    int actor = c->actor;
    int host = c->host;
    AbilityEffect *def = c->def;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    if (!was_skip && def) {
        if (is_cost) rb_pay_cost(g, actor, def);
        else         rb_execute_effect_ex(g, actor, def, host);
    }
    rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
}

/* R4c-4: per-answer resume context + typed mode handlers. The former inline
   `mode` ladder of rb_resume_with_choice_indices_impl lived in one 1,140-line
   function; each producer's resume_mode arm is now a named handler so the
   orchestrator reads as a linear flow (preamble -> clear -> mode -> generic). */
#define RB_RESUME_FALLTHROUGH (-99)
typedef struct RbResumeCtx {
    GameState *g;
    RbAbilityResolver *self;
    const RbChoice *saved_pending;
    const int *selected_indices;
    int n_indices;
    int selected_idx;
    int was_skip;
    int actor;
    int mode;
    int is_select;
    AbilityEffect *eff;
    int host;
    int replacement_actor;
    AbilityEffect *def;
    AbilityEffect *target_selection_eff;
    const AbilityEffect *cont;
    int cont_from;
    int kind;
    int entry_actor;
    int decline;
} RbResumeCtx;

#if !defined(CDI_DISC_DATA) && !defined(RB_ROM_STRINGS) && !defined(RB_NO_FLAT_ISA)
/* R4c-4: mode 99 — legacy flat-ISA select resume. */
static int choice_mode_flat_isa(RbResumeCtx *c)
{
    GameState *g = c->g;
    const RbChoice *saved_pending = c->saved_pending;
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int was_skip = c->was_skip;
    int entry_actor = c->entry_actor;
    int host = c->host;
    extern int rb_flat_isa_resume_select(struct GameState *g, int entry_actor,
                                         int host_cid, const int *phys_indices,
                                         int n_phys);
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, mapped, RB_MAX_ZONE);
    if (!mapped) return 1;
#else
    int mapped[RB_MAX_ZONE];
#endif
    int n_mapped = 0;
    if (!was_skip) {
        for (int i = 0; i < n_indices; i++) {
            int mi = map_choice_index(saved_pending, selected_indices[i]);
            if (mi >= 0 && n_mapped < RB_MAX_ZONE) mapped[n_mapped++] = mi;
        }
    }
    rb_flat_isa_resume_select(g, entry_actor, host, mapped, n_mapped);
    if (rb_has_pending_choice(g)) {
        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    } else {
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
            if (ce->effect_started && !ce->completed &&
                !rb_queue_has_pending_actions(g))
                rb_queue_complete_current(g);
        }
        g->queue.state = RB_QUEUE_IDLE;
        rb_drain_ability_queue(g);
    }
    return 1;
}
#endif

/* R4c-4: mode 2 — look / select pool answer (look.c). */
static int choice_mode_look_pool(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int actor = c->actor;
    int is_select = c->is_select;
    int host = c->host;
    int entry_actor = c->entry_actor;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    const char *dest = eff ? rb_effect_dest_str(eff) : NULL;
    const char *remainder = eff ? rb_effect_extra(eff, "remainder_destination") : NULL;
    const char *discard_text = eff ? rb_effect_extra(eff, "discard_remaining") : NULL;
    int discard_remaining = discard_text
                                ? (!strcmp(discard_text, "true") || !strcmp(discard_text, "1"))
                                : -1;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, mapped_heap, RB_MAX_ZONE);
    if (!mapped_heap) return -1;
#define mapped mapped_heap
#else
    int mapped[RB_MAX_ZONE];
#endif
    int raw_ords[RB_MAX_ZONE];
    int n_mapped = 0;
    for (int i = 0; i < n_indices; i++) {
        int mapped_index = map_choice_index(&saved_pending, selected_indices[i]);
        if (mapped_index >= 0 && n_mapped < RB_MAX_ZONE) {
            raw_ords[n_mapped] = selected_indices[i];
            mapped[n_mapped++] = mapped_index;
        }
    }
    int look_owner = g->queue.resume_look_owner;
    if (look_owner < 0 || look_owner > 1) look_owner = actor;
    int sel_before_arm = g->n_selected_cards;
    /* The MOVER's take prompt has its own continuation shape: record the
       picks, take exactly those out of the pool and place them. The generic
       look finalize below is the look_and_select one (see
       rb_look_resume_move_answer). `eff` was captured before the pending
       choice was cleared, so its action is still readable here. */
    extern int rb_look_take_answer_rejected(GameState *g);
    if (eff && rb_effect_action_str(eff) && rb_effect_action_type(eff) == RB_ACTION_MOVE_CARDS)
        rb_look_resume_move_answer(g, look_owner, mapped, n_mapped);
    else {
        rb_look_resume_indices(g, look_owner, mapped, n_mapped,
                               dest, remainder, discard_remaining, is_select);
        if (is_select && !strcmp(saved_pending.zone, "deck") &&
            g->n_selected_cards > sel_before_arm) {
            rb_resolver_record_deck_chosen_names(g, &saved_pending,
                                                 raw_ords, mapped, n_mapped,
                                                 sel_before_arm);
        }
    }
    if (rb_look_take_answer_rejected(g)) {
        /* move/mod.rs:3070-3090 -- the per-group over-pick is an Err out of
           resume_with_choice: the ability terminates and no continuation
           runs. Report it with the C's negative return. */
        g->queue.resume_mode = RB_RESUME_DIRECT;
        g->queue.resume_eff = NULL;
        g->queue.state = RB_QUEUE_IDLE;
        return -1;
    }
    /* Rust result_handlers.rs:41-65 / select_card.rs:651-664: a skippable
       SelectCard answered with nothing is a decline -- handle_general_skip
       TAKEs and DROPS entry.pending_actions, then clears choice state and
       resumes with an EMPTY continuation. In the old dual-runner C this arm
       was harmless because save_remaining marked the owned tail `ran=1`;
       once the single pending_actions runner made those clones live, this
       arm re-ran the entire tail after a decline (live_start_skip_topdeck_
       grants_no_hearts, niko paying-the-offer, declined topdeck blade). */
    int skip_drops_tail = c->was_skip && choice_empty_select_cards_drops_tail(&saved_pending);
    if (skip_drops_tail)
        rb_queue_take_pending_actions(g);
    AbilityEffect *after_look = g->queue.resume_after_look;
    g->queue.resume_after_look = NULL;
    if (after_look && !rb_has_pending_choice(g) && !skip_drops_tail)
        rb_execute_effect_ex(g, actor, after_look, host);
    /* ONE consumer for the parked tail (choice/mod.rs:125-179): this arm
       ends the answer, so a batch parked by the next sequential step has no
       runner without this. Guarded to the OWNED batch only (the `cont`
       fallback double-ran in T1). When the answered select yielded
       NOTHING, a conditional sequential's later steps must not run --
       pass that verdict in. */
    if (!skip_drops_tail && !rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
        /* entry_actor (the ABILITY owner), not the answering seat: the
           parked tail belongs to the ability. With the opponent seated for
           Q118's second pick, `actor` is p2 and the following move
           took/placed for p2 (H1 "reaches the ACTIVATOR's hand" failed). */
        rb_resolver_continue_siblings_cf(g, entry_actor, host, cont, cont_from,
            (cont && cont->conditional_flag && g->n_selected_cards == sel_before_arm)
                ? 1 : -1);
#ifdef RB_PROFILE_TIGHT
#undef mapped
#endif
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 1 — position answer (stage swap / deck placement / position change). */
static int choice_mode_position(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    int actor = c->actor;
    int host = c->host;
    int replacement_actor = c->replacement_actor;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    int kind = c->kind;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* mode==1 is the C's standing slot for "a position answer", and it is
       shared by two DIFFERENT Rust contexts: Rule 4.5.5's stage swap
       (state.c:1498 opens a SelectTarget, state.c:1507 resumes it) and
       MoveCardsPosition's placement (move.c:1813, a SelectPosition). Only
       the first is the stage-swap twin. rb_resume_position_change early-
       returns on `src < 0` because the arriving card is not on stage yet,
       so every placement answer was a silent no-op: the card had already
       been taken out of its source zone and was never placed anywhere.
       Rust's key is the Choice kind (result_handlers.rs:233-238), so the
       kind decides here too. */
    if (saved_pending.is_deck_placement) {
        /* position.rs:428-528 -- a multi-card top/bottom placement is ONE
           prompt carrying the whole batch; every card goes to the SAME end
           and the named order reads in order at BOTH ends (deck_top inserts
           in reverse, deck_bottom appends forward). The batch rides the
           prompt's filtered_indices (move.c fills it), because the C Choice
           has no list field of its own. The cards are still in their source
           zone -- position.rs:469-527 removes each one as it places it. */
        int seat = (replacement_actor >= 0) ? replacement_actor : actor;
        if (seat < 0 || seat > 1) seat = 0;
        const char *src = g->queue.resume_draw_source[0]
                              ? g->queue.resume_draw_source : "hand";
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_ARRAY(int, batch_heap, RB_MAX_ZONE);
        if (!batch_heap) return -1;
#define batch batch_heap
#else
        int batch[RB_MAX_ZONE];
#endif
        int nb = 0;
        for (int i = 0; i < saved_pending.n_filtered_indices && nb < RB_MAX_ZONE; i++)
            batch[nb++] = saved_pending.filtered_indices[i];
        if (nb == 0 && host >= 0) batch[nb++] = host;
        RbPlayer *PP = &g->p[seat];
        RbBag *deck = &PP->deck;
        if (!was_skip) {
            int bottom = (selected_idx != 0);
            for (int k = 0; k < nb && deck->n < RB_MAX_ZONE; k++) {
                int cid = bottom ? batch[k] : batch[nb - 1 - k];
                if (cid < 0) continue;
                if (!strcmp(src, "hand")) {
                    for (int h = 0; h < PP->hand.n; h++)
                        if (PP->hand.cards[h] == cid) {
                            rb_hand_remove_card(PP, h); break;
                        }
                } else if (!strcmp(src, "discard") || !strcmp(src, "waitroom")) {
                    int w = 0;
                    for (int h = 0; h < PP->discard.n; h++)
                        if (PP->discard.cards[h] != cid)
                            PP->discard.cards[w++] = PP->discard.cards[h];
                    PP->discard.n = w;
                }
                if (bottom) {
                    deck->cards[deck->n++] = cid;
                } else {
                    for (int q = deck->n; q > 0; q--)
                        deck->cards[q] = deck->cards[q - 1];
                    deck->cards[0] = cid;
                    deck->n++;
                }
            }
        }
#ifdef RB_PROFILE_TIGHT
#undef batch
#endif
        /* position.rs:408-423 + :552-559: an OPTIONAL effect's use_limit is
           spent when the placement answer arrives ("skip" spends nothing).
           The gate is not re-derived: a key for a limit-less printed ability
           is never consulted (same argument as the answer tail's record,
           choice.c:7542-7550), and the entry flag makes the two records
           mutually exclusive. Without it 「ターン1回」 stayed re-activatable
           after a prompted placement (measured F3). */
        if (!was_skip && g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
            if (ce->card_id >= 0 && ce->ability_idx >= 0 && !ce->use_limit_recorded) {
                rb_record_ability_use(g, ce->card_id, ce->ability_idx);
                ce->use_limit_recorded = 1;
            }
        }
    } else if (kind == RB_CHOICE_SELECT_POSITION) {
        if (!was_skip)
            choice_apply_move_cards_position(g, actor, host, &saved_pending,
                                             selected_idx, cont, cont_from);
    } else if (!was_skip && eff) {
        g->queue.resume_active = 1;
        g->queue.choice_result = selected_idx;
        rb_resume_position_change(g, actor, eff, host, selected_idx);
        g->queue.resume_active = 0;
    }
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 3 — auto-ability deferred body. */
static int choice_mode_auto_ability(RbResumeCtx *c)
{
    if (!c->was_skip && c->def) rb_execute_effect_ex(c->g, c->actor, c->def, c->host);
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 4 — optional draw gate (draw.rs execute_draw_wrapper). */
static int choice_mode_draw_gate(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    int actor = c->actor;
    int host = c->host;
    int was_skip = c->was_skip;
    int selected_idx = c->selected_idx;
    AbilityEffect *eff = c->eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    /* DEFECT 1: the gate's verdict comes from the ANSWER SHAPE
       (choice_pay_skip_answer), never from `selected_idx < 0`. draw.c:524
       opens a SelectTarget with target "draw:skip" and
       allow_skip=1, i.e. a two-option yes/no question whose option 0 is the
       printed 「no」 — Rust's `selected == "0"` refusal
       (cost/handlers.rs:1373). Reading it through `was_skip` made every
       decline look like a payment and ran the draw.
       A prompt that is not a pay/skip gate keeps the old reading, so this
       arm cannot change the meaning of any other mode-4 producer. */
    int gate = choice_pay_skip_answer(&saved_pending, selected_idx);
    int paid = (gate < 0) ? !was_skip : (gate == 1);
    int declined = (gate == 0);
    if (paid && eff) {
        /* Re-execute the full draw effect with optional stripped
           (mirrors Rust compound.rs:514 set_optional(None)): effect-level
           routing (distinct dedupe, card_type filter, destination) is
           preserved instead of the reduced low-level draw. */
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(AbilityEffect, eff_copy_heap, eff);
        if (!eff_copy_heap) return 0;
#define eff_copy (*eff_copy_heap)
#else
        AbilityEffect eff_copy = *eff;
#endif
        eff_copy.is_optional = 0;
        rb_effect_draw_card(g, actor, &eff_copy, host);
        /* The pause parked the optional draw itself (optional stripped) as
           a remaining action, and Rust's answer handler only records the
           verdict -- the resumed pending list is what draws. Drop the
           matching parked clone so the continuation cannot draw a SECOND
           time (measured: parity_realcard_walkthrough D2, deck -2 / hand
           +2 for one paid draw). A ran-flag mark does not work here: the
           owned-batch consumer resets the flags as it takes the batch. */
        rb_queue_drop_pending_action_like(g, &eff_copy);
#ifdef RB_PROFILE_TIGHT
#undef eff_copy
#endif
    } else if (paid) {
        int n = 0;
        int t = g->queue.resume_draw_target;
        int self_id = g->queue.resume_draw_self_id;
        if (t == 2) { /* both */
            n += rb_draw_cards_for_player(g, &g->p[0], 0, (uint8_t)g->queue.resume_draw_count,
                    g->queue.resume_draw_source, g->queue.resume_draw_dest,
                    g->queue.resume_draw_ctype, 0, NULL, NULL, -1);
            n += rb_draw_cards_for_player(g, &g->p[1], 1, (uint8_t)g->queue.resume_draw_count,
                    g->queue.resume_draw_source, g->queue.resume_draw_dest,
                    g->queue.resume_draw_ctype, 0, NULL, NULL, -1);
        } else {
            n += rb_draw_cards_for_player(g, &g->p[t], t, (uint8_t)g->queue.resume_draw_count,
                    g->queue.resume_draw_source, g->queue.resume_draw_dest,
                    g->queue.resume_draw_ctype, 0, NULL, NULL, self_id);
        }
        g->last_draw_count = n;
    }
    /* DEFECT 3: a DECLINED optional cost ends the whole ability, it does
       not merely skip one step. Rust runs the POST_COST_GATES right after
       pay_ability_cost (resolver.rs:1182 then :1193-1199) and
       optional_cost_skip_gate (gates.rs:195-213, registered at gates.rs:258)
       stops on `optional_cost_result == Some(false)`, so
       run_ability_effect (engine.rs:267-286) is never reached and the
       ability's remaining commands are never resumed.

       Ordering matters and is preserved here: the decline is recorded and
       the parked commands dropped BEFORE anything else runs, exactly as
       handlers.rs:1373-1392 records the refusal before calling
       resume_pending_actions. That is what keeps a later, NON-cost skip
       from being corrupted — a prompt that is not a pay/skip gate never
       reaches this arm, so its continuation is left exactly as it was. */
    if (declined) choice_record_pay_skip_decline(g);
    /* Continue the parent ability's remaining steps through the ONE consumer
       Rust has for the parked tail (choice.rs:108-126). This arm used to
       re-implement the `cont` walk inline, which ignored the entry's owned
       clones entirely — the same two-sources defect rb_resolver_continue_
       siblings now guards. A decline is the exception: the tail is dropped,
       not replayed. */
    if (!declined) rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 5 — C6 keep-shuffle-under re-entry (guarded by phase > 0). */
static int choice_mode_keep_shuffle(RbResumeCtx *c)
{
    GameState *g = c->g;
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int host = c->host;
    /* The phase test is what makes this arm the C6 one: `resume_mode` is a
       queue field that is NOT reset when a new prompt is raised, so a stale
       5 from an earlier keep-shuffle prompt used to steal the answer to a
       later pay_optional_cost SelectTarget (measured:
       return_energy_deficit_score_pl_s_bp7_023_l: the accepted cost was
       routed here, the energy never left the zone and the
       conditional_alternative never ran). draw.c sets the phase before the
       C6 prompt can be answered. */
    /* `eff` (g->queue.resume_eff) is NOT passed on: the node that raised the
       prompt is decoded on the trigger handler's stack and is dead here, so
       forwarding it dereferences freed stack. Phases 1/2 read their keep-N
       count from g->keep_shuffle_under_count instead (draw.c). */
    if (!c->was_skip) {
        /* capture the chosen card ids (indices into the answerer's hand) so
           the re-entered keep-shuffle phase can tell kept from moved. ALL
           mapped indices, not just the first: Rust records every index of
           the answer into keep_shuffle_selected (select_card.rs:338-343),
           and a single-index capture kept 1 card where the answer named 3
           (measured J1/J4). */
        int pl = (c->actor == 0 || c->actor == 1) ? c->actor : choice_pending_seat(g, g->active);
        RbPlayer *P = &g->p[pl];
        for (int i = 0; i < n_indices; i++) {
            int mi = map_choice_index(&saved_pending, selected_indices[i]);
            if (mi < 0 || mi >= P->hand.n) continue;
            int cid = P->hand.cards[mi];
            int dup = 0;
            for (int k = 0; k < g->n_selected_cards; k++)
                if (g->selected_cards[k] == cid) { dup = 1; break; }
            if (!dup && g->n_selected_cards < RB_MAX_RECENTLY_MOVED)
                g->selected_cards[g->n_selected_cards++] = cid;
        }
        rb_effect_both_hand_keep_shuffle_under(g, pl, NULL, host);
    }
#undef saved_pending
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-4: mode 6 post-clear — mover took cards out of the looked-at pool. */
static int choice_mode_continue_siblings(RbResumeCtx *c)
{
    rb_resolver_continue_siblings(c->g, c->actor, c->host, c->cont, c->cont_from);
    return RB_RESUME_FALLTHROUGH;
}

/* R4c-5: generic answer route (mode 0 or any producer that did not stamp a
   resume_mode) — routes by choice kind to the typed RbAnswerCtx handlers,
   mirroring Rust provide_choice_result's match. Each handler applies the
   selection's mutation, then clears state and resumes the queue.
   Returns RB_RESUME_FALLTHROUGH to continue into the resume tail, or the
   value to return from rb_resume_with_choice_indices_impl verbatim. */
static int choice_answer_generic(RbResumeCtx *c)
{
    GameState *g = c->g;
    RbAbilityResolver *self_p = c->self;
#define self (*self_p)
#define saved_pending (*c->saved_pending)
    const int *selected_indices = c->selected_indices;
    int n_indices = c->n_indices;
    int selected_idx = c->selected_idx;
    int was_skip = c->was_skip;
    int actor = c->actor;
    int host = c->host;
    int entry_actor = c->entry_actor;
    int kind = c->kind;
    int decline = c->decline;
    AbilityEffect *eff = c->eff;
    AbilityEffect *def = c->def;
    AbilityEffect *target_selection_eff = c->target_selection_eff;
    const AbilityEffect *cont = c->cont;
    int cont_from = c->cont_from;
    char selbuf[32];
    const char *selected = NULL;
    if (!was_skip) { snprintf(selbuf, sizeof(selbuf), "%d", selected_idx); selected = selbuf; }
    /* The full answer, mapped through the choice's filtered_indices exactly
       like the mode==2 (select) arm above and like Rust's ctx.mfi. */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_ARRAY(int, sel_multi_heap, RB_MAX_ZONE);
    if (!sel_multi_heap) return -1;
#define sel_multi sel_multi_heap
#else
    int sel_multi[RB_MAX_ZONE];
#endif
    int n_sel_multi = 0;
    for (int i = 0; i < n_indices; i++) {
        int mi = (selected_indices && selected_indices[i] >= 0)
                    ? map_choice_index(&saved_pending, selected_indices[i]) : -1;
        if (mi >= 0 && n_sel_multi < RB_MAX_ZONE) sel_multi[n_sel_multi++] = mi;
    }
    int def_at = rb_effect_action_type(def);
    int is_cost = (def && rb_effect_action_str(def) &&
                   (def_at == RB_ACTION_PAY_ENERGY ||
                    def_at == RB_ACTION_ACTIVATION_COST));
    /* Faithful port of Rust dispatch_choice_result
       (engine/src/ability/choice/result_handlers.rs:204-226):
         (SelectCard{count:0, allow_skip:true}, Skip) => handle_any_number_skip
         (SelectCard{..} | SelectTarget{..}, Skip)       => handle_general_skip
         (SelectCard{..}, CardSelected{..})              => handle_select_card
       A Skip on a SelectCard therefore NEVER reaches handle_select_card /
       handle_discard_selection: handle_general_skip takes the pending
       actions, clears the choice state and resumes execution. Without the
       dedicated skip arms, a skip on a MANDATORY (allow_skip=false)
       discard-zone SelectCard re-entered handle_discard_selection, whose
       "an empty pick must re-offer" branch (choice.rs:2346-2371) rebuilt
       the same pending choice forever, so rb_resume_with_choice(state, -1)
       never converged.
       Rust's two SelectCard skip handlers both end in a resume of the
       resolver's EXECUTION CONTEXT: handle_general_skip is
       take_pending_actions -> clear_choice_state -> resume_execution
       (result_handlers.rs:79-87) and handle_any_number_skip is
       clear_choice_state_and_resume (result_handlers.rs:68-73). In Rust
       the ability's own effect lives on the ability_queue entry that is
       still current, so continuing the context runs it. In C the ability
       was never queued: engine.c:1089-1102 parks ab.effect in
       queue.deferred and then SKIPS the inline run precisely because a
       choice is pending, so queue.deferred IS the execution context and
       only this function can carry it forward. rb_resolver_clear_choice_
       state() reaches rb_clear_pending_choice() (choice.c:2418), which
       NULLs queue.deferred, which is why the continuation has to be run
       from the pointer captured before the clear — otherwise declining an
       optional SelectCard cost drops the ability's effect entirely. */
    if (decline && kind == RB_CHOICE_SELECT_CARD &&
        !(saved_pending.count == 0 && saved_pending.allow_skip)) {
        /* gates.rs:195-213 `optional_cost_skip_gate` — a POST_COST_GATE
           (gates.rs:258) that STOPS resolution with `effect_started = true`
           the moment `entry.optional_cost_result == Some(false)`, so
           run_ability_effect (engine.rs:267-286) never runs. A skip on a
           cost SelectCard is exactly that refusal, so the parked
           continuation must not be carried forward: this is the C
           counterpart of the engine.c fix that latched the skip. */
        int stop = choice_declined_cost_stop(g, &saved_pending);
        /* Was the answered prompt a COST prompt? Only then is `def` the
           ability's not-yet-started effect that must be carried forward.
           A skip of an effect-phase prompt is Rust's handle_general_skip:
           take_pending_actions -> clear -> resume (result_handlers.rs:93-101),
           and the effect (which parked itself as a pending action, e.g.
           ability_ops.rs:755 set_pending_actions(vec![effect])) is DROPPED,
           never re-applied. Re-applying it re-ran the effect with an empty
           selection and answered its own re-prompt with option 0
           (measured: F_skip invalidated the target it had declined). */
        char cost_act[48];
        int cost_prompt = rb_queue_cost_action_for_choice(
            g, &saved_pending, cost_act, sizeof cost_act, NULL);
        if (getenv("RB_MOVE_DEBUG")) {
            int ci = g->queue.cur;
            RB_DEBUG_LOG( "[COST_SKIP] def=%p action=%s stop=%d cost_prompt=%d cur=%d cid=%d eff_started=%d opt_res=%d pend_act=%d\n",
                    (void *)def, (def && rb_effect_action_str(def)) ? rb_effect_action_str(def) : "-", stop,
                    cost_prompt, ci,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].card_id : -99,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].effect_started : -99,
                    (ci >= 0 && ci < g->queue.n_entries) ? g->queue.entries[ci].optional_cost_result : -99,
                    rb_queue_has_pending_actions(g));
        }
        /* select_card.rs:651-665 — on an allow_skip hand selection with empty
           indices, Rust sets entry.optional_cost_result = Some(false) and
           drops pending_actions ONLY for non-opponent actions. An opponent
           action (e.g. 「相手は手札を1枚控え室に置いてもよい」 declined) KEEPS
           pending_actions so the sibling conditional_on_optional runs via
           resume_pending_actions with optional_cost_result == Some(false)
           (routing to its penalty / conditional branch). Previously this
           arm dropped the owned tail unconditionally and relied on the
           raw AST `cont` walk to re-run it. */
        /* Rust select_card.rs:651 is inside handle_hand_selection, reached
           ONLY from ZoneId::Hand (select_card.rs:116-119). A stage/waitroom
           prompt with target_player_id="opponent" (e.g. Niko's 「相手の
           メンバーをアクティブにする」 pay-offer) is NOT an opponent action
           in that sense: declining its member pick must drop the tail
           (draw_card) just like any other skippable SelectCard. */
        int is_opp_act = saved_pending.zone[0] &&
                         !strcmp(saved_pending.zone, "hand") &&
                         saved_pending.target_player_id[0] &&
                         !strcmp(saved_pending.target_player_id, "opponent");
        if (saved_pending.allow_skip && !cost_prompt) {
            int oi = (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
                         ? g->queue.choice_entry : g->queue.cur;
            if (oi >= 0 && oi < g->queue.n_entries)
                g->queue.entries[oi].optional_cost_result = 0;
        }
        int took = 0;
        if (!is_opp_act)
            took = rb_queue_take_pending_actions(g);
        rb_resolver_clear_choice_state(&self);
        if (is_opp_act) {
            if (!rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
                rb_resolver_continue_siblings(g, actor, host, NULL, 0);
        } else if (!stop && took == 0) {
            choice_run_skipped_continuation(g, def, is_cost, actor, host, cont, cont_from,
                                            cost_prompt || rb_resolver_moved_count(g) > 0);
        }
        rb_resolver_resume_execution(&self);
        return RB_RESUME_FALLTHROUGH;
    }
    if (decline && kind == RB_CHOICE_SELECT_CARD) {
        /* handle_any_number_skip (result_handlers.rs:67-72) */
        int stop_dbg = choice_declined_cost_stop(g, &saved_pending);
        RB_DEBUG_LOG( "[ANY_SKIP] def=%p is_cost=%d cont=%p cont_from=%d stop=%d pend_act=%d\n",
                (void *)def, is_cost, (void *)cont, cont_from, stop_dbg,
                rb_queue_has_pending_actions(g));
        /* result_handlers.rs:67-73 handle_any_number_skip ->
           clear_choice_state_and_resume (choice/mod.rs:504-507): clear
           choice state FIRST, then resume_pending_actions. In C's inline
           debut path the deferred `def` IS that pending tail; running it
           before clear_choice_state let rb_clear_pending_choice wipe the
           freshly emitted follow-up prompt (kanan_bp5_003_debut_discard_
           recover_aqours_lives: expected PD SelectCard:1 / PF 0,1, got
           PD none). */
        publish_selected_cards(&self);
        rb_resolver_clear_choice_state(&self);
        if (!stop_dbg)
            choice_run_skipped_continuation(g, def, is_cost, actor, host, cont, cont_from, 1);
        rb_drain_ability_queue(g);
        return RB_RESUME_FALLTHROUGH;
    }
    /* W2 (-Waddress). "discard your entire hand" optional cost.
       Rust: `Some(SelectTargetKind::PayCostAllDiscard) =>
       self.handle_pay_cost_all_discard(gs, selected)` (choice.rs:2816-2818),
       reached through `SelectTargetKind::from_str` (enums.rs:688-708), whose
       PayCostAllDiscard arm is the EXACT literal "pay_cost_all:discard_all"
       (enums.rs:705) -- an equality match, not a substring search.

       The old line had FOUR defects, all of which had to be fixed together
       or the guard stays dead:

         1. `g->queue.pending.target` is `char target[64]` (rabuka.h:943), so
            it decays to `char *` and the `&&` could NEVER be false. It was
            a null check written where a presence check was meant. The rest of
            this file already uses the correct idiom
            (`pending.target[0] ? ... : ...` at :991/:1983/:2160/:3227/:3725/
            :4768/:5216); this line was the outlier.
         2. The literal was "pay_cost_all_discard" -- UNDERSCORE. Every
            producer and table in this tree spells it "pay_cost_all:
            discard_all" (enums.c:386/:407, misc.c:2075,
            tests/test_parity_enums.c:278). `strstr` can therefore never
            match, so the branch was unreachable even with a correct
            presence test.
         3. It used `strstr` where Rust uses an exact match, which would
            also have fired on a longer unrelated target string.
         4. FOUND WHEN LANDING, and the reason the corrected routing still
            did not fire: `rb_clear_pending_choice` (choice.c:4483) memsets
            the WHOLE `g->queue.pending`, and it runs at :4815 -- 274 lines
            ABOVE this guard. So `g->queue.pending.target` is not merely
            always-true-and-then-useless here, it is ALWAYS EMPTY at this
            point, and the corrected exact-match test could never match it
            either. Every other arm in this function that needs the prompt's
            own text reads `saved_pending`, the copy captured at :4761 before
            the clear (:4784 route, :4790 target, :5265/:5269 the
            SelectTarget dispatch itself). This guard now reads the same copy,
            which is what makes the correction observable rather than inert.

       `rb_select_target_kind_from_str` (enums.c:369-388) is the 16/16 exact
       twin of Rust's `SelectTargetKind::from_str`, so routing through it is
       Rust's own dispatch rather than a second hand-written table, and it
       returns -1 for NULL and for every unknown spelling.
       REACHABILITY: see the W-A2-paycostall row in tools/audit_w_gate.c --
       2 corpus nodes, PL!SP-bp7-011-P and PL!SP-bp7-011-R, ability #0 each
       (both 登場, cost `move_cards source=hand destination=discard all=true
       optional=true`). The prompt is raised and this arm is what answers it;
       the sibling guard in rb_resolver_handle_select_target is the second
       route and now matches on the same exact literal. */
    if (rb_select_target_kind_from_str(saved_pending.target)
            == RB_STK_PAY_COST_ALL_DISCARD) {
        rb_handle_pay_cost_all_discard(g, actor, selected);
        /* handlers.rs:2601-2631 -- after the cost is settled Rust runs the
           entry's effect (accepted, not started), else resumes the parked
           actions. The C entry-less path (inline activation, measured
           [DEBUT_COST_PENDING] cur=0 n=0) has neither an entry for
           rb_handle_pay_cost_all_discard to run from nor a parked tail in
           `cont`, so the gated draw was silently dropped: it must run the
           deferred effect directly, exactly like the mode-0 resume. */
        int accepted2 = selected && strcmp(selected, "skip_optional_cost") && strcmp(selected, "0");
        if (cont) rb_resolver_continue_siblings(g, actor, host, cont, cont_from);
        else if (accepted2 && def && !rb_has_pending_choice(g) &&
                 !rb_queue_has_pending_actions(g))
            rb_execute_effect_ex(g, actor, def, host);
        return 1;
    }
    /* The `self`/`saved_pending` convenience macros would collide with
       RbAnswerCtx's own field names, so drop them before building the ctx. */
#undef self
#undef saved_pending
    RbAnswerCtx actx;
    memset(&actx, 0, sizeof(actx));
    actx.g = g;
    actx.self = self_p;
    actx.saved_pending = c->saved_pending;
    actx.selected_indices = selected_indices;
    actx.n_indices = n_indices;
    actx.selected_idx = selected_idx;
    actx.selected = selected;
    actx.was_skip = was_skip;
    actx.actor = actor;
    actx.host = host;
    actx.entry_actor = entry_actor;
    actx.eff = eff;
    actx.def = def;
    actx.target_selection_eff = target_selection_eff;
    actx.cont = cont;
    actx.cont_from = cont_from;
    actx.is_cost = is_cost;
    actx.sel_multi = sel_multi;
    actx.n_sel_multi = n_sel_multi;
    switch (kind) {
    case RB_CHOICE_SELECT_CARD:
        choice_answer_select_card(&actx);
        cont = actx.cont;
        break;
    case RB_CHOICE_SELECT_TARGET:
        choice_answer_select_target(&actx);
        if (actx.resume_tail) return RB_RESUME_FALLTHROUGH;
        break;
    case RB_CHOICE_SELECT_HEART_COLOR:
        choice_answer_heart_color(&actx);
        break;
    case RB_CHOICE_SELECT_POSITION:
        choice_answer_position(&actx);
        break;
    case RB_CHOICE_SELECT_AUTO_ABILITY:
        choice_answer_auto_ability(&actx);
        break;
    default:
        choice_answer_default(&actx);
        break;
    }
#ifdef RB_PROFILE_TIGHT
#undef sel_multi
#endif
    return RB_RESUME_FALLTHROUGH;
}

static int rb_resume_with_choice_indices_impl(GameState *g, const int *selected_indices,
                                                   int n_indices) {    if (!g || !g->queue.has_pending) return 0;
    int selected_idx = n_indices > 0 && selected_indices ? selected_indices[0] : -1;
    /* Rust can never hold current_index past the last entry while a choice is
       open: the prompt belongs to an entry that is not completed yet. The C can
       (measured h5, parity_target_player: cur=1 n=1 at answer time, so
       rb_entry_cost() was NULL and the accepted 2E gate charged nothing).
       Re-seat the index on the last entry before the answer is dispatched --
       the same entry the prompt was raised from. */
    if (g->queue.n_entries > 0 && g->queue.cur >= g->queue.n_entries) {
        RB_DEBUG_LOG( "[RESUME_CUR_CLAMP] cur=%d n=%d -> %d\n",
                g->queue.cur, g->queue.n_entries, g->queue.n_entries - 1);
        g->queue.cur = g->queue.n_entries - 1;
    }
    RB_DEBUG_LOG( "[RESUME_ANY] kind=%d zone=%s target=%s route=%d mode=%d idx=%d\n",
            g->queue.pending.kind, g->queue.pending.zone, g->queue.pending.target, g->queue.pending.route, g->queue.resume_mode, selected_idx);
    int actor = (g->queue.pending.actor == 0 || g->queue.pending.actor == 1)
                    ? g->queue.pending.actor
                    : choice_master_seat(g, g->active);
    RbResumeRoute mode = g->queue.resume_mode;
    int is_select = g->queue.resume_is_select;
    AbilityEffect *eff = g->queue.resume_eff;
    int host = g->queue.resume_host;
    int replacement_actor = g->queue.resume_actor;
    /* Capture the deferred effect BEFORE clearing the queue (clearing nulls it). */
    AbilityEffect *def = g->queue.deferred;
    AbilityEffect *target_selection_eff = g->queue.target_selection_eff;
    RB_DEBUG_LOG( "[RESUME_CAPTURE] def=%p target=%p eff=%p host=%d rmode=%d cur=%d n=%d state=%d pending=%d\n",
            (void *)def, (void *)target_selection_eff, (void *)eff, host, mode,
            g->queue.cur, g->queue.n_entries, g->queue.state, g->queue.has_pending);
    const AbilityEffect *cont = NULL; /* raw resume_parent slot deleted */
    int cont_from = 0;
    int was_skip = (selected_idx < 0);
    if (was_skip && g->queue.pending.actor == 1)
        g->opponent_choice_declined = 1;
    int kind = g->queue.pending.kind;   /* captured BEFORE rb_clear_pending_choice */
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_COPY(RbChoice, saved_pending_heap, &g->queue.pending);
    if (!saved_pending_heap) return 0;
#define saved_pending (*saved_pending_heap)
#else
    RbChoice saved_pending = g->queue.pending;
#endif
    /* Play-time cost reduction / alternative cost prompts (turn/actions/mod.rs:
       1099-1205): the Yes/No SelectTarget and the WaitStage payment SelectCard
       are owned by the paused play, not by an ability entry. Route them to the
       play-time resume handlers before the normal clear/dispatch. */
    if (kind == RB_CHOICE_SELECT_TARGET && saved_pending.target[0] &&
        !strcmp(saved_pending.target, "play_time_cost_reduction")) {
        return rb_ptc_answer_target(g, selected_idx);
    }
    if (kind == RB_CHOICE_SELECT_CARD && g->ptc_active && g->ptc_accepted == 1) {
        return rb_ptc_answer_select_card(g, selected_indices, n_indices);
    }
    /* An EMPTY ANSWER is not a DECLINE, and Rust tells them apart by the PROMPT,
       not by the index. build_choice_result (turn/actions/mod.rs:1078-1087) turns
       EVERY SelectCard answer into `CardSelected { indices }` — an answer naming
       no card is `CardSelected([])`, never `Skip` — and dispatch_choice_result
       (result_handlers.rs:205-227) only routes `Skip` to handle_general_skip /
       handle_any_number_skip. So a MANDATORY SelectCard answered with zero picks
       must reach handle_select_card and pay its zero-card cost instead of
       `choice_declined_cost_stop` halting the resolution (k4: 「コストなしのライブ
       なら取得できる」 in parity_cce_gaps). profile_choice_is_skip
       (turn/actions/mod.rs:755-760) confirms the rule: for a SelectCard the only
       decline marker is card_id == Some(-1), while an empty index list is a
       selection. `allow_skip` is what decides it (mod.rs:807-812): a skippable
       prompt's empty answer IS a decline, a mandatory prompt's is not.
       Every other reader below keeps the original `was_skip` spelling, because
       Rust also reads an empty answer as a decline for success_replacement
       (turn/actions/mod.rs:922-947) and for SelectTarget
       (turn/actions/mod.rs:1157-1214); only the two dispatch arms of
       dispatch_choice_result are the ones `CardSelected([])` must NOT reach. */
    /* Rule 9.6.3.1: for a mandatory prompt an empty answer is not a refusal --
       the specified number is still owed -- so only a skippable SelectCard
       declines. */
    int decline = was_skip &&
                  !(kind == RB_CHOICE_SELECT_CARD &&
                    !choice_empty_select_cards_drops_tail(&saved_pending));
    /* Inline-path fallback latch for a following conditional_on_optional: a
       DECLINED optional hand SelectCard is the "did not happen" answer (0 on
       the entry). Set before the continuation runs so the conditional reads it. */
    if (decline && kind == RB_CHOICE_SELECT_CARD && saved_pending.allow_skip)
        g->queue.last_optional_cost_result = 2;
#ifdef RB_PROFILE_TIGHT
    RB_TIGHT_HEAP_VAR(RbAbilityResolver, self_heap);
    if (!self_heap) return 0;
#define self (*self_heap)
#else
    RbAbilityResolver self;
#endif
    memset(&self, 0, sizeof(self));
    self.gs = g; self.actor = actor; self.host_cid = host;
    {
        int n_ans = (selected_indices && n_indices > 0) ? n_indices : 0;
        if (n_ans > RB_MAX_CC_CARDS) n_ans = RB_MAX_CC_CARDS;
        for (int i = 0; i < n_ans; i++) self.answer_indices[i] = selected_indices[i];
        self.n_answer_indices = n_ans;
    }
    if (g->queue.pending.route == RB_ROUTE_CONDITIONAL_CHOICE) {
        self.pending_choice = g->queue.pending;
        self.has_pending_choice = 1;
        char choice_sel[32];
        choice_sel[0] = '\0';
        /* result_handlers.rs:68-101 -- dispatch_choice_result routes a SKIPPED
           answer to handle_any_number_skip / handle_general_skip, NEVER to
           handle_select_target. The empty string used to reach it and atoi("")
           is 0, so declining an optional choice executed its FIRST option
           (Kanon's followup debuted the card the test had skipped). "-1" is the
           existing no-option sentinel of that handler (:4757). */
        if (!was_skip) snprintf(choice_sel, sizeof(choice_sel), "%d", selected_idx);
        else snprintf(choice_sel, sizeof(choice_sel), "-1");
        rb_resolver_handle_select_target(&self, g, g->queue.pending.target[0] ?
                                        g->queue.pending.target : "choice", choice_sel);
        if (rb_has_pending_choice(g)) {
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
        } else {
            g->queue.resume_mode = RB_RESUME_DIRECT;
            g->queue.resume_eff = NULL;
            g->queue.state = RB_QUEUE_IDLE;
            rb_drain_ability_queue(g);
            /* Rust completes the answered entry as the resolution finishes
               (queue.rs:812-830 `complete_current`), exactly like the tail at
               choice.c:6809-6835 below. This early route used to return with the
               entry started-but-uncompleted, so `cur` stayed on it and the NEXT
               ability's `ability_master_id()` resolved to THIS entry's player:
               measured on the wait-immunity tests, Katsuraki's target="both"
               split re-ran its self arm as the entry's p2 owner, so the
               opponent's wait was filtered as "own member" and the protected
               member was waited. */
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
                if (ce->effect_started && !ce->completed &&
                    !rb_queue_has_pending_actions(g)) {
                    rb_queue_complete_current(g);
                    rb_drain_ability_queue(g);
                }
            }
        }
        return 1;
    }
    g->queue.choice_result = selected_idx;   /* record the player's pick (select_number etc.) */
    /* Heart-color choice (draw.rs::execute_select_heart_color): map the picked
        option index back to a color so the following gain_resource consumes it. */
    if (g->queue.pending.kind == RB_CHOICE_SELECT_HEART_COLOR && !was_skip) {
        extern void rb_rules_set_conditional_choice(GameState *g, const char *value);
        if (selected_idx >= 0 && selected_idx < g->queue.pending.n_heart_options) {
            g->queue.selected_heart_color =
                (int)rb_parse_heart_color(g->queue.pending.heart_options[selected_idx]);
            /* target.rs:579-581: the answer is the entry's conditional_choice,
               which a following gain reads as single_fixed_heart first. */
            rb_rules_set_conditional_choice(g, g->queue.pending.heart_options[selected_idx]);
        }
    }
    if (mode == RB_RESUME_CONTINUE_SIBLINGS) {
        rb_move_handle_select_cards_looked_at(g, actor,
            was_skip ? NULL : &selected_idx, was_skip ? 0 : 1, NULL, -1);
        if (rb_has_pending_choice(g)) return 1;
    }
    rb_clear_pending_choice(g);
    if (getenv("RB_POS_DEBUG"))
        RB_DEBUG_LOG( "[POST_CLEAR] kind=%d mode=%d sel=%d route=%d\n",
                kind, mode, selected_idx, saved_pending.route);
    g->queue.resume_mode = RB_RESUME_DIRECT;
    g->queue.resume_eff = NULL;
    g->queue.auto_ability = 0;
    g->queue.state = RB_QUEUE_RESOLVING;   /* resuming / draining an ability */
    /* The effect parked with the prompt belongs to the ENTRY's ability, and Rust
       re-runs it FROM THE ENTRY (`AbilityResolver::resume_pending_actions`,
       engine/src/ability/choice.rs:117-135, which calls
       `ability_queue.take_pending_actions()` — queue.rs:549-552 — then re-runs each
       parked action and stamps `entry.effect_started = true` when one re-opens a
       prompt, choice.rs:122-125).
       ⛔ CORRECTION 2026-10-04 (field census). This cited
       "`AbilityQueue::resume_pending_actions`, ability_queue.rs:522-536", and there
       is NO SUCH FUNCTION: `ability_queue.rs` no longer exists (the queue is
       engine/src/ability/queue.rs) and `resume_pending_actions` lives on the
       RESOLVER in choice.rs, not on the queue. `actor` above is
       the seat that has to ANSWER (rabuka.h, RbChoice.actor: "which player made the
       choice"), which is a different seat whenever the opponent is asked to pick —
       改札's 「ライブ成功時」 is exactly that shape: player 1's ability asks the
       OPPONENT to wait their members, so re-running the parked change_state with the
       answering seat resolved target="opponent" against the wrong board and the wait
       found no candidates at all (state.c's silent `nc == 0` return, state.c:317).
       Read the seat off the current entry, the way
       pca_adjusted_cost_after_modify does (game_state_abilities.c:2641). */
    int entry_actor = actor;
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
        const char *pid = g->queue.entries[g->queue.cur].player_id;
        if (pid && pid[0] == 'p' && (pid[1] == '1' || pid[1] == '2'))
            entry_actor = pid[1] - '1';
    } else {
        /* INLINE activation: no queue entry exists (measured: pid='?' n=0) and
           g->activating_card has already been restored to -1 by the time the
           continuation runs (measured: activating=-1). `host` is the card the
           prompt parked for (resume_host), so its OWNER is the seat the ability
           resolves for -- `actor` is only the seat that had to ANSWER, which
           for a target=opponent effect is the opponent, and the continuation
           re-entered change_state scanning the wrong stage (the chosen member
           was never waited). */
        int owner = host >= 0 ? rb_owner_of_card(g, host) : -1;
        if (owner >= 0 && owner <= 1) entry_actor = owner;
    }
    /* 「そうした場合」 gate: an EMPTY answer to a parent-conditional sequential's
       optional step drops the parked tail (choice.rs:307-321). Doing it here,
       once, keeps the tail out of BOTH routes that would otherwise replay it —
       the owned pending-action batch and the `cont` walk — so `cont` is retired
       for the rest of this resume instead of only clearing the batch.

       ⛔ CORRECTION 2026-10-05 (use-after-free fix fallout). The condition
       `!(was_skip && kind == RB_CHOICE_SELECT_CARD)` that used to guard this
       block was WRONG, and the justification it carried is cited to a file
       that does not exist: there is no `result_handlers.rs` in the tree (the
       dispatch is `dispatch_choice_result` in engine/src/ability/choice.rs).
       build_choice_result, turn/actions/mod.rs:1078-1087, is the line that
       decides it, and it is quoted verbatim in the note at :5043-5056 above:

           Choice::SelectCard { .. } => {
               let indices = card_indices.unwrap_or_else(...);
               Ok(ChoiceResult::CardSelected { indices })
           }

       EVERY SelectCard answer becomes `CardSelected { indices }` — an answer
       naming no card is `CardSelected([])`, NEVER `ChoiceResult::Skip`. So a
       declined optional SelectCard is still a `SelectCard` answer and DOES
       reach consume_deferred_gate (choice.rs:1048, inside handle_select_card,
       called before any cost routing). `indices.is_empty()` is the decline
       marker, not the RESULT VARIANT, and this C's `was_skip` is the same
       "no index" signal. Excluding the SelectCard kind therefore suppressed
       Rust's drop for exactly the shape Rust drops it for.

       MEASURED, and this is why it stayed hidden: the exclusion agreed with
       the observable answer only because the ability that raised the prompt
       had ALREADY been freed (game_state_abilities.c's pca_resolve_entry
       free-while-prompt-open, now fixed), so `cont` was a dangling pointer and
       `choice_deferred_conditional_gate`'s `cont->action` read was already
       undefined. With the lifetime fixed the stale exclusion became visible as
       two real regressions, both of which assert what Rust asserts:
         * parity_under_member kotori_live_start_skip_does_not_gain_heart —
           「手札にあるコスト2以下の『μ's』のメンバーカードを1枚公開し、この
           メンバーの下に置いてもよい。そうした場合、好きなハートの色を1つ
           指定する。…そのハートを1つ得る」 (cards/abilities.json:1626-1680,
           PL!-bp6-003-R＋ ab#0, a `sequential` whose first leg is
           `optional: true` and whose second leg is the heart colour + gain).
           The first leg's allow_skip prompt declined, the tail ran anyway, and
           a heart was named where Rust names none.
         * parity_cce_gaps h3_q158_skip_no_blade — the same 「そう場合」 shape,
           「そうした場合」 branch and blade obtained on a decline.

       The re-derived arm in choice_deferred_conditional_gate is already
       Rust-shaped: it fires only on an EMPTY answer (`n_indices > 0` returns 0),
       only on a prompt the optional step raised (`ch->allow_skip`), and only
       when the parked parent is a CONDITIONAL `sequential` (pause.rs:54). A
       mandatory SelectCard answered empty is therefore still excluded, which is
       the `decline` rule the same note derives at :5061-5062. Nothing else
       changes: no test is weakened and no other dispatch arm is touched. */
    if (choice_deferred_conditional_gate(g, &saved_pending, cont, n_indices)) {
        rb_queue_take_pending_actions(g);
        cont = NULL;
    }
    if (saved_pending.target[0] && !strcmp(saved_pending.target, "success_replacement")) {
        int pl = (replacement_actor >= 0 && replacement_actor <= 1) ? replacement_actor : actor;
        int physical_index = map_choice_index(&saved_pending, selected_idx);
        /* turn/actions/mod.rs:894 -- `if let Some(replaced_card_id) =
         * game_state.pending_success_replacement_card_id.take()`. The `.take()`
         * is load-bearing: it LEAVES None behind, so a second read of the same
         * prompt cannot see the card again. Read from the DEDICATED field, not
         * from the shared `resume_host` (whose value is whatever the last resume
         * path left there). The `host` fallback can only be reached if some other
         * producer raised target="success_replacement" without stamping the slot,
         * which is not a shape this tree has; it keeps the pre-fix behaviour for
         * it rather than silently replacing card 0. */
        int replaced_card_id = g->queue.pending_success_replacement_card_id;
        g->queue.pending_success_replacement_card_id = -1;   /* Option::take() */
        if (replaced_card_id < 0) replaced_card_id = host;
        rb_handle_success_replacement_choice(g, pl, replaced_card_id, physical_index, !was_skip);
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries)
            rb_queue_complete_current(g);
        g->queue.resume_mode = RB_RESUME_DIRECT;
        g->queue.resume_eff = NULL;
        g->queue.resume_actor = -1;
        g->queue.resume_host = -1;
        g->queue.resume_move_destination[0] = 0;
        rb_queue_set_state(&g->queue, RB_QUEUE_IDLE);
        rb_drain_ability_queue(g);
        return 1;
    }
    /* R4c-4: fill the per-answer resume context and route the mode ladder. */
    RbResumeCtx rctx;
    memset(&rctx, 0, sizeof(rctx));
    rctx.g = g;
    rctx.self = &self;
    rctx.saved_pending = &saved_pending;
    rctx.selected_indices = selected_indices;
    rctx.n_indices = n_indices;
    rctx.selected_idx = selected_idx;
    rctx.was_skip = was_skip;
    rctx.actor = actor;
    rctx.mode = mode;
    rctx.is_select = is_select;
    rctx.eff = eff;
    rctx.host = host;
    rctx.replacement_actor = replacement_actor;
    rctx.def = def;
    rctx.target_selection_eff = target_selection_eff;
    rctx.cont = cont;
    rctx.cont_from = cont_from;
    rctx.kind = kind;
    rctx.entry_actor = entry_actor;
    rctx.decline = decline;
    int mode_result = RB_RESUME_FALLTHROUGH;
#if !defined(CDI_DISC_DATA) && !defined(RB_ROM_STRINGS) && !defined(RB_NO_FLAT_ISA)
    if (mode == RB_RESUME_FLAT_ISA) { mode_result = choice_mode_flat_isa(&rctx); } else
#endif
    if (mode == RB_RESUME_CONTINUE_SIBLINGS) { mode_result = choice_mode_continue_siblings(&rctx); }
    else if (mode == RB_RESUME_LOOK_POOL) { mode_result = choice_mode_look_pool(&rctx); }
    else if (mode == RB_RESUME_POSITION) { mode_result = choice_mode_position(&rctx); }
    else if (mode == RB_RESUME_AUTO_ABILITY) { mode_result = choice_mode_auto_ability(&rctx); }
    else if (mode == RB_RESUME_DRAW_GATE) { mode_result = choice_mode_draw_gate(&rctx); }
    else if (mode == RB_RESUME_KEEP_SHUFFLE && g->keep_shuffle_under_phase > 0) { mode_result = choice_mode_keep_shuffle(&rctx); }
    else { mode_result = choice_answer_generic(&rctx); }
    if (mode_result != RB_RESUME_FALLTHROUGH) return mode_result;
    /* ONE guarded pending_actions drain before the keepalive trees are freed:
       if any answer arm left unexecuted sequential/wrapper tail parked with no
       prompt open, run it through the single runner now (inline activation
       tails live there too, so the old activation_next_child cursor is gone).
       Idempotent because the runner detaches the batch and requeues on pause. */
    if (!rb_has_pending_choice(g) && rb_queue_has_pending_actions(g))
        rb_queue_resume_pending_actions(g);
    if (!rb_has_pending_choice(g))
        rb_queue_reap_paused_keep(g);
    RB_DEBUG_LOG( "[CHOICE_RESUME_END] pending=%d state=%d options=%d reprompt=%d pend_act=%d\n",
            rb_has_pending_choice(g), g->queue.state, g->queue.choice_options_n,
            g->queue.choice_reprompt_pending, rb_queue_has_pending_actions(g));
    if (rb_has_pending_choice(g)) {
        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
    } else {
        g->queue.state = RB_QUEUE_IDLE;
        if (getenv("RB_DRAIN_TRACE"))
            RB_DEBUG_LOG( "[TAIL_ENTER] cur=%d n=%d state=%d\n",
                    g->queue.cur, g->queue.n_entries, g->queue.state);
        if (!rb_has_pending_choice(g))
            rb_queue_reap_paused_keep(g);
        if (g->activation_keepalive_valid) {
            RB_DEBUG_LOG( "MARK:free_keepalive pending=%d\n", g->queue.has_pending);
            fflush(stderr);
            rb_free_ability(&g->activation_keepalive);
            g->activation_keepalive_valid = 0;
            free(g->activation_act);
            g->activation_act = NULL;
        }
        /* The post-cost effect arm's decode (cost.c, cont_keepalive note in
           rabuka.h): no choice remains, so every continuation into it has been
           consumed. Released here for the same reason as the activation pair. */
        if (g->cont_keepalive_valid) {
            rb_free_ability(&g->cont_keepalive);
            g->cont_keepalive_valid = 0;
        }
        /* abilities.rs:2293-2316: the each_time arm of finish_paid_ability is
           scoped to a LiveStart/LiveSuccess resolution, and Rust settles it on
           the answered entry BEFORE the process loop advances. For those the
           tail below must run first (measured: victory road T2, two
           ライブ開始時 members -- only the second one armed the each_time).
           Every other trigger keeps the historical drain-first order: draining
           first is what lets a 自動 watcher's own re-trigger settle within the
           same answer (measured: parity_jidou_life B1 re-offered a third
           position prompt otherwise). */
        int tail_first = 0;
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *e0 = &g->queue.entries[g->queue.cur];
            tail_first = e0->effect_started &&
                (rb_trigger_is(e0->trigger, RB_TSTR_LIVE_START) ||
                 rb_trigger_is(e0->trigger, RB_TSTR_LIVE_SUCCESS));
        }
        /* Was the answered prompt the Rule 9.5.3 ordering tie (SelectAutoAbility)
           rather than a sub-choice inside the ability? Rust sets the
           depth_first_cutoff ONLY in resume_auto_ability_choice
           (turn/actions/mod.rs:1630-1663); a sub-choice answer goes through
           resume_queue_with_choice -> FinishPaid -> finish_paid_ability ->
           process_with_completed_key -> process_pending_auto_abilities with no
           cutoff, so 2+ each_time watchers queued by that resolution DO raise
           SelectAutoAbility (measured: live_each_time_victory_road T13, two
           Victory Road copies in the live zone -> SelectAutoAbility:0 after the
           SelectHeartColor answer). */
        int answered_auto_order = (saved_pending.kind == RB_CHOICE_SELECT_AUTO_ABILITY);
        /* Rust turn/actions/mod.rs:1630-1663 (resume_auto_ability_choice):
           the cutoff is the queue length BEFORE the answered entry resolves.
           Entries queued past it (each_time watchers fired by this very
           resolution) are drained depth-first and never join the ordering
           prompt's option pool; only then does the process loop re-enter.
           Without the cutoff the tail's plain drain resolved the remaining
           stale ライブ開始時 entries itself, so no second ordering prompt
           could ever appear (measured: A_T17 choice 2). */
        int resume_cutoff = g->queue.n_entries;
        /* The answered resolution is finished: Rust's complete_current() marks
           the entry done (queue.rs:437-451) after the resolver finishes. The C
           left it started-but-uncompleted, so it stayed AVAILABLE and the next
           trigger saw a phantom tie -> a Rule 9.5.3 ordering prompt where none
           belongs (measured: parity_target_player c4 and parity_conditions go
           red only when the ordering prompt is enabled).

           ORDER MATTERS: this tail is Rust's finish_paid_ability
           (turn/actions/mod.rs:1962-2030), which triggers each_time and
           completes the entry it just resolved BEFORE the process loop moves
           on to the next one. The C used to drain FIRST and re-read
           g->queue.cur afterwards; when that drain started the NEXT entry (cur
           moved on), the answered entry was never triggered, its use was never
           recorded and it was never completed. Measured: victory road T2, two
           ライブ開始時 members -- only the second one armed the each_time.

           It also has to complete BEFORE the drain now that the drain raises
           the Rule 9.5.3.2 ordering prompt: an answered entry left
           started-but-uncompleted was counted by par_available_for as a third
           option and the prompt re-fired after every answer (measured:
           maki_debut_pay_cost_opponent_waits_one). Rust completes before
           process_pending_auto_abilities for every answer, not only the
           LiveStart tail. */
        if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
            RbQueueEntry *ce = &g->queue.entries[g->queue.cur];
            if (getenv("RB_MOVE_TRACE"))
                RB_DEBUG_LOG( "[RESUME_COMPLETE] cur=%d n=%d cid=%d ab=%d started=%d completed=%d pend_act=%d opt=%d trig='%s'\n",
                        g->queue.cur, g->queue.n_entries, ce->card_id, ce->ability_idx,
                        ce->effect_started, ce->completed, rb_queue_has_pending_actions(g),
                        ce->optional_cost_result, ce->trigger);
            if (ce->effect_started && !ce->completed &&
                !rb_queue_has_pending_actions(g)) {
                /* abilities.rs:2293-2316 -- after a LiveStart/LiveSuccess
                   resolution, notify the each_time watchers on the resolving
                   member (skipped when the optional cost was declined). The
                   arm in rb_process_current_ability only runs on a resolution's
                   FIRST pass, so a prompted one never armed them. */
                if (ce->optional_cost_result != 0 && ce->card_id >= 0) {
                    const char *watch = NULL;
                    if (rb_trigger_is(ce->trigger, RB_TSTR_LIVE_START)) watch = RB_TSTR_LIVE_START;
                    else if (rb_trigger_is(ce->trigger, RB_TSTR_LIVE_SUCCESS)) watch = RB_TSTR_LIVE_SUCCESS;
                    if (watch) {
                        int seat = (ce->player_id[1] == '2') ? 1 : 0;
                        rb_trigger_each_time_for_member(g, seat, watch, ce->card_id);
                    }
                }
                /* The use is spent at RESOLUTION, and this tail IS the
                   resolution's completion. When the cost or the effect opened a
                   prompt, the drain's Early/Final records were both skipped
                   (each requires no open choice) and the resumed entry is
                   `effect_started`, which the drain's scan skips -- so the use
                   was never spent and 「ターン1回」 stayed re-activatable.
                   Rust records on the choice resume paths (choice.rs:3479 /
                   :3663). A DECLINED optional cost spends nothing:
                   optional_cost_skip_gate stops before the final record
                   (gates.rs:195-213), which is why the same
                   optional_cost_result != 0 test guards the each_time arm just
                   above.

                   The record is made WITHOUT decoding the ability: a use-map
                   entry for a printed ability that has no limit is never
                   consulted (the key is the printed (card, index) pair), and a
                   decode here allocates a whole effect tree in the middle of a
                   parked continuation -- measured on parity_search_reorder
                   rt/kasumi_q63_no_cost_paid, where that allocation recycled a
                   block the continuation still referenced and turned a latent
                   dangling read into SIGSEGV. Gained indices are left to the
                   drain's own records. */
                if (ce->optional_cost_result != 0 && ce->card_id >= 0 &&
                    ce->ability_idx >= 0 &&
                    ce->ability_idx < RB_GAINED_ABILITY_INDEX_BASE &&
                    !ce->use_limit_recorded) {
                    rb_record_ability_use(g, ce->card_id, ce->ability_idx);
                }
                /* Rust turn/actions/mod.rs:1941-1953 complete_and_scan: the
                   movement event scan for THIS resolution runs right after
                   complete_current(), with the completed resolver's own
                   Selection.moved_cards (Rust recently_moved_cards()) as the
                   watcher's trigger snapshot and condition evidence. C used to
                   fire only the NEXT move's per-move hook, so watchers were
                   enqueued against a later move's smaller batch. */
                int post_moved_n = 0;
                const int16_t *post_moved_src = rb_resolver_moved_cards(g, &post_moved_n);
                int16_t post_moved[RB_MAX_RECENTLY_MOVED];
                if (post_moved_n > RB_MAX_RECENTLY_MOVED)
                    post_moved_n = RB_MAX_RECENTLY_MOVED;
                for (int pm = 0; pm < post_moved_n; pm++)
                    post_moved[pm] = post_moved_src[pm];
                int post_key = ((int)ce->card_id << 16) | (ce->ability_idx & 0xFFFF);
                int post_pl = (ce->player_id[1] == '2') ? 1 : 0;
                rb_queue_complete_current(g);
                rb_post_completion_event_scan(g, post_pl, post_key,
                                              post_moved, post_moved_n);
            }
        }
        /* turn/actions/mod.rs:1883-1935 `reprocess_ability` — the Rust
           continuation for an answer that settled the COST of an ability
           whose effect has not started (`ChoiceContinuation::Reprocess`).
           Rust stores the resolver back on the SAME entry and calls
           `process_current_ability()` directly; it does NOT scan the queue
           for a new standby ability. The C only drained generically below,
           which both (a) re-raised a Rule 9.5.3.2 ordering prompt over the
           still-uncompleted answered entry and any other standby entries,
           and (b) skipped the effect entirely when depth_first_cutoff was
           still set (measured: PL!HS-bp2-007-R two same-name live starts —
           after answering the discard SelectCard Rust re-entered the effect
           and opened its target SelectCard:1, while the C raised
           SelectAutoAbility:0). Mirror Rust: run THIS entry's effect first,
           and only then fall through to the completion/auto scan. */
        if (!rb_has_pending_choice(g) && !rb_queue_has_pending_actions(g)) {
            int oe = (g->queue.choice_entry >= 0 &&
                      g->queue.choice_entry < g->queue.n_entries)
                         ? g->queue.choice_entry
                         : g->queue.cur;
            if (oe >= 0 && oe < g->queue.n_entries) {
                RbQueueEntry *oe_e = &g->queue.entries[oe];
                if (!oe_e->is_dummy && oe_e->card_id >= 0 &&
                    !oe_e->completed && !oe_e->effect_started && oe_e->cost_paid) {
                    g->queue.cur = (uint8_t)oe;
                    g->queue.state = RB_QUEUE_IDLE;
                    rb_process_current_ability(g);
                    if (!g->queue.has_pending && oe < g->queue.n_entries &&
                        !g->queue.entries[oe].completed)
                        g->queue.entries[oe].completed = 1;
                    if (rb_has_pending_choice(g)) {
                        g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                        return 1;
                    }
                }
            }
        }
        if (!tail_first) {
            /* Rust complete_and_scan (turn/actions/mod.rs:1941-1956) re-enters
               process_with_completed_key -> process_pending_auto_abilities
               with depth_first_cutoff still set, NOT the generic drain: the
               stale entries before the cutoff join the ordering-prompt pool
               alone, and watchers queued past it are drained depth-first.
               Calling rb_drain_ability_queue here let the rule-9.5.3.2 prompt
               fire over BOTH (hanabiko_baton_touch_replaced_triggers: expected
               SelectCard:1, got SelectAutoAbility:0). */
            if (g->depth_first_cutoff)
                rb_process_pending_auto_abilities_for_player(g, entry_actor);
            else
                rb_drain_ability_queue(g);
            /* The drain may have started the NEXT entry and parked a prompt
               from its cost (e.g. LL-bp2-001-R+'s optional any-number hand
               cost). Rust's process loop yields to the host at that point and
               keeps the queue intact; falling through to RESUME_COMPLETE and
               rb_batch_end_cleanup -> rb_queue_clear_completed compacted the
               entries under the open prompt, so the answer resumed the wrong
               entry and re-prompted forever (measured: seed 1353449473
               decks=0/3 first=0, Performance step cap, host 3080 loop). */
            if (rb_has_pending_choice(g)) {
                g->queue.state = RB_QUEUE_AWAITING_CHOICE;
                return 1;
            }
            resume_cutoff = g->queue.n_entries;
        }
        /* One drain, AFTER the answered entry is retired when the tail ran
           first: Rust's process loop only continues once complete_current has
           advanced (queue.rs:437-451, turn/actions/mod.rs:2026-2030). The
           watcher entries the arm above enqueued resolve here too (measured R9
           without any drain: two 1383 entries enqueued, no QUEUE_EXEC).

           DEPTH-FIRST, THEN RE-ENTER (Rust queue.rs:167-200 and
           turn/actions/mod.rs:1658-1663): entries queued past `resume_cutoff`
           are resolved here so they never join the ordering prompt's pool,
           and the stale entries before the cutoff are handed back to
           rb_process_pending_auto_abilities, which raises the next
           SelectAutoAbility when 2+ remain (A/T17 choice 2). The old plain
           rb_drain_ability_queue resolved the stale ライブ開始時 entries
           itself, so the ordering prompt could never be reached.

           Scoped to the LiveStart/LiveSuccess tail (`tail_first`): that is the
           batch whose each_time watchers Rust drains past a cutoff. For every
           other answer the historical pre-completion drain above is kept
           verbatim, so no unrelated prompt stream changes. */
        if (tail_first && !rb_has_pending_choice(g) && !answered_auto_order) {
            /* Sub-choice answer inside a LiveStart/LiveSuccess resolution:
               Rust's resume_queue_with_choice -> FinishPaid ->
               finish_paid_ability -> complete_and_scan ->
               process_with_completed_key -> process_pending_auto_abilities
               (turn/actions/mod.rs:2123-2173, 1927-1957, 984-988). No
               depth_first_cutoff is set, so watchers queued by the tail stay
               in the option pool and 2+ of them raise SelectAutoAbility. */
            rb_process_pending_auto_abilities_for_player(g, entry_actor);
        }
        if (tail_first && !rb_has_pending_choice(g) && answered_auto_order) {
            int pid_seat = -1;
            if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
                const char *pid = g->queue.entries[g->queue.cur].player_id;
                if (pid && pid[0]) pid_seat = (pid[1] == '2') ? 1 : 0;
            }
            int dguard = 0;
            int outer_sel = g->queue.sel_owner;
            while (!rb_has_pending_choice(g) && dguard++ < 50) {
                int new_idx = -1;
                for (int i = resume_cutoff; i < g->queue.n_entries; i++) {
                    if (!rb_queue_is_entry_available(g, i)) continue;
                    if (pid_seat >= 0) {
                        const char *owner = rb_queue_entry_player_id(g, i);
                        if (owner && ((owner[1] == '2' ? 1 : 0) != pid_seat)) continue;
                    }
                    new_idx = i;
                    break;
                }
                if (new_idx < 0) break;
                g->queue.cur = new_idx;
                g->queue.state = RB_QUEUE_IDLE;
                /* The same per-entry Selection context the drain establishes
                   (ability_queue.c:1968 fresh-entry reset, :2126 owner swap).
                   Without it the previous entry's picked cards leaked into this
                   one's move (measured: karin ab#1 moved n=2 with first=567 --
                   the ab#0 change_state target -- instead of the one selected
                   Nijigasaki card). */
                {
                    RbQueueEntry *ne = &g->queue.entries[new_idx];
                    if (!ne->cost_paid && !ne->effect_started) {
                        g->n_selected_cards = 0;
                        rb_resolver_moved_clear(g);
                    }
                }
                rb_selection_enter(g, new_idx);
                rb_process_current_ability(g);
                if (!g->queue.has_pending && new_idx < g->queue.n_entries)
                    g->queue.entries[new_idx].completed = 1;
            }
            rb_selection_enter(g, outer_sel);
            if (!rb_has_pending_choice(g))
                rb_process_pending_auto_abilities_for_player(g, entry_actor);
        }
        /* Rust's answer-completion path retires the one-batch state after the
           queue drains (queue.rs:241-250; reached via the completion arms of
           turn/actions/mod.rs, e.g. complete_skipped_ability :1856-1866).
           Re-entering rb_process_pending_auto_abilities here would also run
           the post-loop TAS scan over the still-set movement batch, which
           measured as a regression (parity_look_reveal's second max prompt was
           consumed). The cleanup alone is what the next event needs: measured
           on parity_mill_deck's Q233 re-trigger, where the stale re-scan guard
           and batch key vetoed the second discard event.

           The re-entry above runs only when its own depth-first drain found no
           open prompt, and the batch cleanup below still runs last, so the
           one-batch state is retired exactly as before.

           A prompt opened by that tail (measured: seed 1353449473 decks=3/1
           first=0, the optional hand cost of 3018 opened while the tail_first
           loop resolved the next LiveStart entry) must yield to the host
           BEFORE the cleanup: clear_completed compacts the queue, which
           renumbers the entry the prompt belongs to (cur 2 -> 1, n 5 -> 3)
           and the answer then resumes the wrong entry forever. */
        if (rb_has_pending_choice(g)) {
            g->queue.state = RB_QUEUE_AWAITING_CHOICE;
            return 1;
        }
        rb_batch_end_cleanup(g);
    }
    return 1;
#ifdef RB_PROFILE_TIGHT
#undef self
#undef saved_pending
#undef sel_multi
#endif
}

static int rb_resume_with_choice_indices_internal(GameState *g, const int *selected_indices,
                                                   int n_indices)
{
    int saved = g ? g->queue.sel_owner : -1;
    int saved_activating = g ? g->activating_card : -1;
    if (g && getenv("RB_MOVE_DEBUG"))
        RB_DEBUG_LOG( "[ANSWER_OUTER] saved_act=%d kind=%d target=%s host=%d\n",
                saved_activating, g->queue.pending.kind, g->queue.pending.target,
                g->queue.resume_host);
    if (g) {
        if (getenv("RB_MOVE_DEBUG"))
            RB_DEBUG_LOG( "[ANSWER_ENTRY_SEL] choice_entry=%d sel_owner=%d n_sel=%d cur=%d\n",
                    g->queue.choice_entry, g->queue.sel_owner, g->n_selected_cards, g->queue.cur);
        rb_selection_enter(g, g->queue.choice_entry);
        /* resolver.rs:1317 -- `gs.activating_card = activating_card` is published
           for the WHOLE resolution and survives the prompt round trip (the
           resolver outlives the choice). The C answer is a fresh frame with the
           field already restored to its outer value (-1), so a per-unit score
           grant at the tail read act=-1 and found no recipient
           (PL!N-sd2-027-P waited three members, computed units=3, applied to
           nobody). Re-publish the answered entry's card for the duration of the
           answer; restore afterwards so nothing leaks into the next action. */
        int owner_idx = g->queue.cur;
        /* The answered entry is the prompt's own entry (Rust's
           WaitingForChoice entry_index), not the drain's scan position. */
        if (g->queue.choice_entry >= 0 && g->queue.choice_entry < g->queue.n_entries)
            owner_idx = g->queue.choice_entry;
        /* The minted DUMMY entry (ability_queue.c queue_mint_dummy_entry)
           carries card_id -1, so the answer had no identity at all even
           though the parked prompt's host does: resume_host is the card
           the resolution ran for (resolver.rs:1317's activating_card, kept
           for the whole resolution). Same fallback and same reasoning as
           pos_swap_with_cause (choice.c:5249-5255). Measured Q203
           (PL!N-pb1-037-L): the energy activation recorded source 0, so
           the 『虹ヶ咲』 source filter could never match.

           The chain also runs with NO entry at all: the inline activation
           path (cur 0, n_entries 0) is exactly that shape, and there
           activating_card has already unwound to 0 when the hand-cost prompt
           is answered. rb_master_seat then read owner_of_card(0), the stale
           queue.actor was kept, and the continuation drew for the WRONG seat
           (measured: parity 09_activate -- p1 drew while p0 paid the
           discard). resume_host is the parked prompt's host, the only
           surviving identity on that path.

           ORDER: a preserved activating_card beats resume_host. Rust owns
           activating_card for the WHOLE resolution (resolver.rs:1161) and
           the position prompt only borrows resume_host for the card being
           PLACED, so resume_host is the deployed member while the
           resolution still belongs to its activator. MEASURED (I):
           saved_act=3006, host=3007 at the position answer; taking host
           made the change_state tail wait the deployed member instead of
           近江彼方 (Rust deployed_member_blade_heart_wait_test.rs:38-53).
           activating_card is only -1 when nothing preserved it. */
        int cid = -1;
        if (owner_idx >= 0 && owner_idx < g->queue.n_entries)
            cid = g->queue.entries[owner_idx].card_id;
        if (cid < 0 && g->activating_card > 0) cid = g->activating_card;
        if (cid < 0 && g->queue.resume_host >= 0) cid = g->queue.resume_host;
        if (cid >= 0) g->activating_card = cid;
    }
    int r = rb_resume_with_choice_indices_impl(g, selected_indices, n_indices);
    if (g && !rb_has_pending_choice(g)) rb_selection_enter(g, saved);
    /* Keep activating_card while a NEW prompt is open: the resolution it names
       is still paused, not finished (resolver.rs:1161/finish_ability_resolution
       is the only clear). */
    if (g && !rb_has_pending_choice(g)) g->activating_card = saved_activating;
    /* Rust resume_queue_with_choice tail (actions/mod.rs:2043-2047 and
       :2169-2173): once the answered choice leaves NO prompt open and a
       performance window is suspended (pending_performance in Rust, the
       performance_resume_* save in C — live.c:919), re-enter
       execute_performance_phase immediately instead of waiting for another
       host Pass. Without this, a yell that raised SelectAutoAbility stayed in
       PH Perform (1st) with its revealed yell cards still in the reveal pool
       and never advanced to Perform (2nd) (PH Perform (2nd) vs (1st) bucket). */
    if (g && !rb_has_pending_choice(g) && g->performance_resume_pending) {
        extern void rb_execute_performance_phase(GameState *g, int is_first);
        rb_execute_performance_phase(g, g->phase == RB_PHASE_PERFORMANCE);
    }
    return r;
}

int rb_resume_with_choice(GameState *g, int selected_idx)
{
    int index = selected_idx;
    return rb_resume_with_choice_indices_internal(
        g, &index, selected_idx < 0 ? 0 : 1);
}

int rb_resume_with_choice_indices(GameState *g, const int *indices, int n_indices)
{
    if (n_indices <= 0 || !indices)
        return rb_resume_with_choice_indices_internal(g, NULL, 0);
    return rb_resume_with_choice_indices_internal(g, indices, n_indices);
}

/* R4b: translate a Rust global stage slot (0=left, 1=center, 2=right) to the
   ordinal in ch->target's offered position CSV (turn/actions/mod.rs:1443).
   Lives ONCE here instead of being duplicated in harnesses/trace_replay.c. */
static int rb_choice_position_slot_to_ordinal(const RbChoice *ch, int global_slot) {
    if (!ch || global_slot < 0 || global_slot > 2 || !ch->target[0]) return global_slot;
    const char *want = global_slot == 0 ? "left" : (global_slot == 1 ? "center" : "right");
    const char *p = ch->target;
    for (int k = 0; p && *p; k++) {
        const char *comma = strchr(p, ',');
        int len = comma ? (int)(comma - p) : (int)strlen(p);
        while (len > 0 && (*p == ' ' || *p == '\t')) { p++; len--; }
        while (len > 0 && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
        char tokname[32];
        if (len >= (int)sizeof tokname) len = (int)sizeof tokname - 1;
        memcpy(tokname, p, (size_t)len);
        tokname[len] = '\0';
        if (!strcmp(tokname, "left_side")) strcpy(tokname, "left");
        else if (!strcmp(tokname, "right_side")) strcpy(tokname, "right");
        if (!strcmp(tokname, want)) return k;
        if (!comma) break;
        p = comma + 1;
    }
    return global_slot;
}

/* R4b: canonical two-channel ChoiceResult builder (mirror of Rust
   engine/src/turn/actions/mod.rs::build_choice_result). Packs the 8-variant
   RbChoiceResult directly from the pending choice's 7-variant RbChoiceVariant. */
void rb_build_choice_result(const RbChoice *ch, int has_card_id, int card_id,
                            const int *indices, int n_indices, RbChoiceResult *out) {
    if (!out) return;
    memset(out, 0, sizeof(*out));
    if (!ch) {
        out->kind = RB_CR_SKIP;
        return;
    }
    int n_clamped = (indices && n_indices > 0) ? n_indices : 0;
    if (n_clamped > RB_MAX_CC_CARDS) n_clamped = RB_MAX_CC_CARDS;
    RbChoiceVariant v = rb_choice_variant(ch);
    switch (v) {
    case RB_CHOICE_VAR_SELECT_AUTO_ABILITY:
        /* SelectAutoAbility ignores card_indices in Rust; card_id None -> 0. */
        out->kind = RB_CR_AUTO_ABILITY;
        out->auto_ability_queue_index = has_card_id ? card_id : 0;
        return;
    case RB_CHOICE_VAR_SELECT_LIVE_SUCCESS:
        out->kind = RB_CR_LIVE_SUCCESS;
        out->live_success_card_index = has_card_id ? card_id
                                     : (n_clamped > 0 ? indices[0] : 0);
        return;
    case RB_CHOICE_VAR_SELECT_POSITION:
        if (n_clamped > 0) {
            out->kind = RB_CR_POSITION_SELECTED;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_POSITION_SELECTED;
            out->card_indices[0] = rb_choice_position_slot_to_ordinal(ch, card_id);
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    case RB_CHOICE_VAR_SELECT_CARD:
        if (n_clamped > 0) {
            out->kind = RB_CR_CARD_SELECTED;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_CARD_SELECTED;
            out->card_indices[0] = card_id;
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    case RB_CHOICE_VAR_SELECT_HEART_COLOR:
    case RB_CHOICE_VAR_SELECT_HEART_TYPE:
        if (n_clamped > 0) {
            out->kind = (v == RB_CHOICE_VAR_SELECT_HEART_TYPE) ? RB_CR_HEART_TYPE : RB_CR_HEART_COLOR;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = (v == RB_CHOICE_VAR_SELECT_HEART_TYPE) ? RB_CR_HEART_TYPE : RB_CR_HEART_COLOR;
            out->card_indices[0] = card_id;
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    case RB_CHOICE_VAR_SELECT_TARGET:
    default:
        if (n_clamped > 0) {
            out->kind = RB_CR_TARGET_SELECTED;
            for (int i = 0; i < n_clamped; i++) out->card_indices[i] = indices[i];
            out->n_card_indices = n_clamped;
        } else if (has_card_id) {
            if (card_id < 0) { out->kind = RB_CR_SKIP; return; }
            out->kind = RB_CR_TARGET_SELECTED;
            out->card_indices[0] = card_id;
            out->n_card_indices = 1;
        } else {
            out->kind = RB_CR_SKIP;
        }
        return;
    }
}

/* R4b: canonical single dispatch_choice_result mirroring Rust
   engine/src/ability/choice/result_handlers.rs:215-272 in exact arm order. */
static int rb_dispatch_choice_result(GameState *g, const RbChoice *ch,
                                     const RbChoiceResult *cr) {
    if (!g || !cr) return -1;
    if (!ch) return rb_resume_with_choice(g, -1);
    RbChoiceVariant v = rb_choice_variant(ch);

    /* Arm 1: (SelectCard { count: 0, allow_skip: true }, Skip) -> any_number skip */
    if (v == RB_CHOICE_VAR_SELECT_CARD && ch->count == 0 && ch->allow_skip &&
        cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 2: (SelectTarget { target: Order, allow_skip: false }, Skip) */
    if (v == RB_CHOICE_VAR_SELECT_TARGET && !ch->allow_skip &&
        rb_select_target_kind_from_str(ch->target) == RB_STK_ORDER &&
        cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 3: (SelectCard, CardSelected) */
    if (v == RB_CHOICE_VAR_SELECT_CARD && cr->kind == RB_CR_CARD_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : -1);
    }
    /* Arm 4: (SelectCard | SelectTarget | SelectPosition | SelectAutoAbility, Skip) */
    if (cr->kind == RB_CR_SKIP) {
        return rb_resume_with_choice(g, -1);
    }
    /* Arm 5 & 6: (SelectTarget, TargetSelected) — AreaSelect + general */
    if (v == RB_CHOICE_VAR_SELECT_TARGET && cr->kind == RB_CR_TARGET_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        int idx = cr->n_card_indices > 0 ? cr->card_indices[0] : atoi(cr->target);
        return rb_resume_with_choice(g, idx);
    }
    /* Arm 7: (SelectPosition, PositionSelected) */
    if (v == RB_CHOICE_VAR_SELECT_POSITION && cr->kind == RB_CR_POSITION_SELECTED) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        int pos = cr->n_card_indices > 0 ? cr->card_indices[0] : -1;
        if (pos < 0) {
            if (!strcmp(cr->position, "left") || !strcmp(cr->position, "left_side"))
                pos = rb_choice_position_slot_to_ordinal(ch, 0);
            else if (!strcmp(cr->position, "center"))
                pos = rb_choice_position_slot_to_ordinal(ch, 1);
            else if (!strcmp(cr->position, "right") || !strcmp(cr->position, "right_side"))
                pos = rb_choice_position_slot_to_ordinal(ch, 2);
            else
                pos = atoi(cr->position);
        }
        return rb_resume_with_choice(g, pos);
    }
    /* Arm 8: (SelectHeartColor, HeartColorSelected) */
    if (v == RB_CHOICE_VAR_SELECT_HEART_COLOR && cr->kind == RB_CR_HEART_COLOR) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : 0);
    }
    /* Arm 9: (SelectHeartType, HeartTypeSelected) */
    if (v == RB_CHOICE_VAR_SELECT_HEART_TYPE && cr->kind == RB_CR_HEART_TYPE) {
        if (cr->n_card_indices > 1)
            return rb_resume_with_choice_indices(g, cr->card_indices, cr->n_card_indices);
        return rb_resume_with_choice(g, cr->n_card_indices > 0 ? cr->card_indices[0] : 0);
    }
    /* Arm 10: (SelectAutoAbility, AutoAbilitySelected) */
    if (v == RB_CHOICE_VAR_SELECT_AUTO_ABILITY && cr->kind == RB_CR_AUTO_ABILITY) {
        return rb_resume_with_choice(g, cr->auto_ability_queue_index);
    }
    /* Arm 11: (SelectLiveSuccess, LiveSuccessSelected) */
    if (v == RB_CHOICE_VAR_SELECT_LIVE_SUCCESS && cr->kind == RB_CR_LIVE_SUCCESS) {
        return rb_resume_with_choice(g, cr->live_success_card_index);
    }
    return -1;
}

/* R4: canonical typed ChoiceResult entry point (engine/src/ability/choice/mod.rs:349). */
int rb_provide_choice_result(GameState *g, const RbChoiceResult *cr) {
    if (!g || !cr) return -1;
    return rb_dispatch_choice_result(g, rb_get_pending_choice(g), cr);
}

/* internal: emit a choice that pauses execution. Called from engine.c handle_action. */
void rb_emit_choice(GameState *g, int actor, RbChoiceKind kind,
                    const char *zone, const char *card_type,
                    int count, int allow_skip, const char *target) {
    /* Close a STALE awaiting stamp first. rb_clear_pending_choice keeps
       RB_QUEUE_AWAITING_CHOICE when an entry is still current (the entry outlives
       the prompt), and rb_queue_pause_for_choice's first line bails on that
       state -- so the NEXT prompt on the same entry was never stamped (its
       choice_player_id stayed from the previous prompt, or empty). Rust cannot
       hold the combination: its state IS the choice, and resume_with_choice
       closes it before the next pause. A genuinely pending choice keeps
       has_pending == 1 and is left alone. */
    if (g->queue.state == RB_QUEUE_AWAITING_CHOICE && !g->queue.has_pending)
        g->queue.state = RB_QUEUE_IDLE;
    memset(&g->queue.pending, 0, sizeof(g->queue.pending));
    /* RbChoice.actor is the C carrier of Rust's choice owner (the seat that
       answers this prompt; Choice::{SelectAutoAbility,SelectLiveSuccess}
       player_id and the entry's choice_player_id in queue.rs). Set it here for
       EVERY emitted prompt, including the inline/no-entry path that never
       reaches rb_queue_pause_for_choice, so the answer path never has to
       guess the seat from mutable queue state. */
    g->queue.pending.actor = actor;
    rb_choice_set_discard_order_any(g, 0);
    g->queue.pending.kind = kind;
    if (zone) strncpy(g->queue.pending.zone, zone, sizeof(g->queue.pending.zone)-1);
    if (card_type) strncpy(g->queue.pending.card_type, card_type, sizeof(g->queue.pending.card_type)-1);
    /* Rust's Choice::SelectCard carries the EXACT count: 0 WITH allow_skip is
       the any_number shape (select_card.rs:527 `ctx.count == 0 && ctx.allow_skip`),
       not "one". Flooring to 1 made every `is_any_number` arm in the answer path
       DEAD -- the hand-cost arm documents the same floor at :2464-2477.
       A non-skippable 0 keeps 0 too: Rust never floors it, and an empty answer to
       it is a legal empty selection, not a skip (handle_select_card takes []).
       The old `allow_skip ? 0 : 1` floor made the jimoai "draw 0 then discard the
       same count" discard prompt ask for ONE card, so a discard happened after
       a zero draw (parity_jidou_move_yell jimoai_draw_0_no_discard).
       Rule 9.6.3.1: a specified count is the number of targets that must be
       chosen when possible. Rule 9.6.3.1.1: a 「〜まで」 prompt is the
       0-inclusive range, which is the shape allow_skip + count 0 stands for. */
    g->queue.pending.count = count > 0 ? count : 0;
    g->queue.pending.allow_skip = allow_skip;
    if (target) strncpy(g->queue.pending.target, target, sizeof(g->queue.pending.target)-1);
    g->queue.pending.variant = (uint8_t)rb_choice_variant(&g->queue.pending);
    g->queue.has_pending = 1;
    g->queue.deferred = NULL;
    g->queue.resume_look_owner = -1;
    g->queue.resume_after_look = NULL;
    /* Also pause the queue so the choice gets proper actor/player_id routing.
       The pause has to run BEFORE the QueueState stamp: its first line is
       `if (g->queue.state == RB_QUEUE_AWAITING_CHOICE) return;`
       (ability_queue.c:275), so stamping first made this call a no-op and the
       entry's choice_player_id was NEVER filled in — a pending choice left
       `queue.state == 3` with `choice_player_id == ""`, where clearing the
       state and re-pausing the same entry immediately yields "p1"/"p2".
       Rust stamps it too: pause_for_choice's "Universal default" arm
       (engine/src/ability/queue.rs:350-358) copies player_id into choice_player_id
       on every pause, and queue.rs:771 asserts it. ⛔ CORRECTION 2026-10-04: both
       lines used to cite `ability_queue.rs`, a file that no longer exists — the
       queue is engine/src/ability/queue.rs. The 345-351 and 771 line numbers were
       still correct against it and are kept.

       Two C-only side effects of the pause are deliberately neutralized, because
       neither exists in Rust — Rust's pause_for_choice only touches
       `state` and `choice_player_id` (queue.rs:303-404):

       (a) Minting a placeholder entry (ability_queue.c:315-327) when there is no
           live entry. rb_emit_choice never minted one — the state stamp used to
           shadow the early return — and a minted placeholder makes n_entries
           outrank the live entry the next resume looks up by `cur`, so the pause
           is skipped unless there IS a live entry to stamp.

       The answerer is the prompt's own Choice.actor, stamped above and copied
       by pause_for_choice; there is no queue.actor relay to restore. */
    if (g->queue.cur >= 0 && g->queue.cur < g->queue.n_entries) {
#ifdef RB_PROFILE_TIGHT
        RB_TIGHT_HEAP_COPY(RbChoice, ch_heap, &g->queue.pending);
        ch_heap->actor = actor;
        rb_queue_pause_for_choice(g, ch_heap);
#else
        RbChoice ch = g->queue.pending;
        ch.actor = actor;  /* ensure actor is set for queue entry routing */
        rb_queue_pause_for_choice(g, &ch);
#endif
    }
    g->queue.state = RB_QUEUE_AWAITING_CHOICE;   /* QueueState FSM (engine/src/ability/queue.rs) */
    if (getenv("RB_CHOICE_DEBUG")) {
        RB_DEBUG_LOG( "[EMIT_CHOICE] kind=%d zone='%s' ct='%s' target='%s' count=%d nf=%d actor=%d\n",
                (int)g->queue.pending.kind, g->queue.pending.zone,
                g->queue.pending.card_type, g->queue.pending.target,
                g->queue.pending.count, g->queue.pending.n_filtered_indices, actor);
    }
}

/* ── Type helpers (ported from engine/src/ability/types.rs) ── */

/* gained_ability_index — extract the gained index from an encoded ability index. */
int rb_gained_ability_index(int ability_idx) {
    if (ability_idx < 10000) return -1;
    int g = ability_idx - 10000;
    if (g >= 10000) return -1;
    return g;
}

/* Choice::description_ja — returns the Japanese description for the choice. */
const char *rb_choice_description_ja(const RbChoice *ch) {
    if (!ch) return NULL;
    return ch->description_ja[0] ? ch->description_ja : NULL;
}

/* Choice::allow_skip — returns whether this choice may be skipped. */
int rb_choice_allow_skip(const RbChoice *ch) {
    if (!ch) return 0;
    return ch->allow_skip;
}

/* Choice::set_description — replace the description field. */
void rb_choice_set_description(RbChoice *ch, const char *desc) {
    if (!ch || !desc) return;
    strncpy(ch->description, desc, sizeof(ch->description) - 1);
    ch->description[sizeof(ch->description) - 1] = '\0';
}

/* Choice::set_bilingual_descriptions — replace both prompt fields. */
void rb_choice_set_bilingual_descriptions(RbChoice *ch, const char *en, const char *ja) {
    if (!ch) return;
    if (en) {
        strncpy(ch->description, en, sizeof(ch->description) - 1);
        ch->description[sizeof(ch->description) - 1] = '\0';
        strncpy(ch->description_en, en, sizeof(ch->description_en) - 1);
        ch->description_en[sizeof(ch->description_en) - 1] = '\0';
    }
    if (ja) {
        strncpy(ch->description_ja, ja, sizeof(ch->description_ja) - 1);
        ch->description_ja[sizeof(ch->description_ja) - 1] = '\0';
    }
}

/* AbilityError::to_string — human-readable error message. */
const char *rb_ability_error_to_string(int err) {
    switch (err) {
        case RB_AE_NO_MEMBER_IN_TARGET_AREA: return "Cannot baton touch - no member in target area";
        case RB_AE_AREA_LOCKED: return "Cannot baton touch: area is locked this turn";
        case RB_AE_BATON_TOUCH_PROTECTION: return "Cannot baton touch: member has baton touch discard protection";
        case RB_AE_INVALID_HAND_INDEX: return "Invalid hand index";
        case RB_AE_NOT_MEMBER_CARD: return "Only member cards can be placed on stage";
        case RB_AE_CARD_NOT_FOUND: return "Card not found in database";
        case RB_AE_ZONE_FULL: return "Live card zone is full";
        default: return "Unknown error";
    }
}




/* ---- ported choice.rs functions ---- */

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
            if (g->queue.resume_host >= 0) {
                for (int i = 0; i < RB_STAGE_SIZE; i++) {
                    if (P->stage[i] == g->queue.resume_host) { activating_pos = i; break; }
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
    g->queue.resume_mode = RB_RESUME_DIRECT;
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

