/* Internal shared definitions for the split choice translation units.
   These used to be file-local to the 10k-line choice.c; they are shared only
   between the choice modules and are NOT part of the public API. */

#ifndef RB_CHOICE_INTERNAL_H
#define RB_CHOICE_INTERNAL_H

#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef RB_PAY_SKIP_TARGET
#define RB_PAY_SKIP_TARGET "pay_optional_cost:skip_optional_cost"
#endif

typedef RbSelectionContext SelectionContext;

/* Per-answer scratch context. `selected_cards` aliases the GameState working
   selection pool (one C owner for Rust's Selection.cards). `moved_cards` is a
   per-answer accumulator DISTINCT from RbResolverState.selection.moved_cards:
   choice answers record their own moves even where the move executor does not
   push to the canonical list, so it cannot be derived as a delta. The
   multi-index answer is passed directly from RbAnswerCtx to the reveal handler,
   and the conditional-choice route captures two scalar facts instead of copying
   the 352-byte RbChoice. The only owned field is the dynamic moved_cards vector,
   released by choice_resolver_cleanup on every exit path. */
typedef struct RbAbilityResolver {
    GameState *gs;
    int actor;
    int pending_is_select_card;
    int pending_was_looked_at;
    int conditional_choice;
    void *execution_context;
    RbI16Vec moved_cards;
    int sub_choice_created;
    int has_pending_choice;
    int has_pending_reprompt_choice;
    int spawn_target;
    int spawn_target_set;
} RbAbilityResolver;

#define choice_sel_n(self)  ((self)->gs->n_selected_cards)
#define choice_sel_at(self, i) ((self)->gs->selected_cards[(i)])
#define choice_moved_n(self)   ((self)->moved_cards.n)
#define choice_moved_at(self, i) ((self)->moved_cards.v[(i)])

void choice_selected_push(RbAbilityResolver *self, int cid);
void choice_selected_assign_int(RbAbilityResolver *self, const int *ids, int n);
void choice_moved_push(RbAbilityResolver *self, int cid);
void choice_resolver_cleanup(RbAbilityResolver *self);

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

/* Shared helpers across the split choice translation units. */
int  choice_master_seat(const GameState *g, int fallback);
int  choice_pending_seat(const GameState *g, int fallback);
/* Typed decode of closed-set RbChoice.target / target_player_id tags
   (P2 step 12). Player spellings ("self"/"opponent"/"both"/"either") stay
   distinct from prompt-routing tags; empty/NULL -> RB_CTK_NONE, unknown ->
   RB_CTK_OTHER, matching the old strcmp chains exactly. */
typedef enum {
    RB_CTK_NONE = 0,          /* NULL or "" */
    RB_CTK_SELF,
    RB_CTK_OPPONENT,
    RB_CTK_BOTH,
    RB_CTK_EITHER,
    RB_CTK_CHOICE,
    RB_CTK_CHOICE_STRING,
    RB_CTK_POSITION_DESTINATION,
    RB_CTK_POSITION_DESTINATION_ALIAS, /* "position_destination" */
    RB_CTK_POSITION,
    RB_CTK_CONDITIONAL_OPTIONAL,
    RB_CTK_ORDER,
    RB_CTK_SELF_OR_OPPONENT,
    RB_CTK_SELF_OR_OPPONENT_CAMEL,     /* "selfOrOpponent" */
    RB_CTK_CHANGE_STATE,
    RB_CTK_CHANGE_STATE_OPTIONAL,
    RB_CTK_ENERGY_STATE_CHANGE,
    RB_CTK_UNDER_MEMBER,
    RB_CTK_SELECT_LIVE_SUCCESS,
    RB_CTK_OR_CARD_TYPES,
    RB_CTK_PLAY_TIME_COST_REDUCTION,
    RB_CTK_SUCCESS_REPLACEMENT,
    RB_CTK_OTHER,
} RbChoiceTargetKind;
RbChoiceTargetKind choice_target_kind(const char *t);
int  choice_card_matches_group_csv(int card_id, const char *group_csv);
int  choice_effect_uses_selected_cards(const AbilityEffect *e);
const AbilityEffect *choice_answering_effect(GameState *g);
void stage_build_filtered_slots(GameState *g, int pl);
int  stage_choice_accepts(const GameState *g, int cid);
int  stage_publish_selected(GameState *g, int cid);
void stage_saved_effect_clear_target_count(AbilityEffect *e);
int  choice_pay_skip_answer(const RbChoice *ch, int selected_idx);
void choice_record_pay_skip_decline(GameState *g);
void choice_hand_cost_destination(GameState *g, const RbChoice *ch, char *out, int outlen);
int  rb_queue_cost_action_for_choice(GameState *g, const RbChoice *ch, char *out_act, int outlen, int *out_from_debut);
int  rb_queue_current_cost_action(GameState *g, char *out_act, int outlen);
void choice_build_reprompt(GameState *g, int actor, const char *zone, int remaining,
                           const char *en, const char *ja, int allow_skip,
                           const int *filtered, int n_filtered);
int  under_member_reprompt(GameState *g, int actor, int scoped_host);
int  choice_under_member_apply(RbAbilityResolver *self, GameState *g, int actor,
                               const int *picked, int n_picked);
int  choice_is_reveal_prompt(const RbChoice *ch);
int  choice_reveal_is_legacy_text(const RbChoice *ch);
int  choice_prompt_cost_limit(const RbChoice *ch);
int  choice_prompt_cost_total(const RbChoice *ch);
int  choice_characters_arg(const RbChoice *ch, const char **names, int max);
int  choice_discard_pick_legal(const RbChoice *ch, int cid);
int  choice_area_index_from_answer(const char *sel);
void choice_apply_position_destination(GameState *g, int actor, int host_cid, int dst_idx);
void choice_run_skipped_continuation(GameState *g, AbilityEffect *def, int is_cost,
    int actor, int host, const AbilityEffect *cont, int cont_from, int skipped);
int  choice_is_committed_cost_reprompt(const RbChoice *ch);
int  choice_deferred_conditional_gate(GameState *g, const RbChoice *ch,
                                      const AbilityEffect *cont, int n_indices);
int  choice_declined_cost_stop(GameState *g, const RbChoice *ch);
void rb_resolver_handle_number_selection(GameState *g, int selected);
void rb_resolver_handle_auto_ability_selection(GameState *g, int selected);
void rb_move_handle_select_cards_looked_at(GameState *g, int actor, const int *indices,
    int n_indices, const char *destination, int discard_remaining);
void rb_resolver_continue_siblings(GameState *g, int actor, int host,
    const AbilityEffect *cont, int cont_from);
void rb_resolver_continue_siblings_cf(GameState *g, int actor, int host,
    const AbilityEffect *cont, int cont_from, int child);
int  rb_queue_feed_repeat(GameState *g, int actor);
int  rb_stage_position_change_with_bags(RbPlayer *P, int from_area, int to_area);
int  choice_handle_multi_indices(RbAbilityResolver *self, GameState *g,
                                 const RbChoice *ch, const int *sel, int n_sel);
void clear_choice_options(GameState *g);
void choice_discard_selection_indices(RbAbilityResolver *self, GameState *g,
                                      const int *sel, int n_sel);
void emit_choice_reprompt(GameState *g);
void choice_store_area_select(RbAbilityResolver *self, GameState *g, const char *sel);
/* Rust stage_discard.rs:214-225 and :306-309 -- combined-pool self-half
   activation answer: a pick spends the shared activation budget; the skip
   counterpart lives in choice_resume.c's generic decline gate. */
void choice_both_activation_answer(GameState *g, int picked);

void rb_move_handle_energy_zone_selection(GameState *g, int actor, const int *indices,
    int n_indices, int count, const char *destination, int multiple_targets,
    const int *under_hosts, int (*validate_card)(int));
int  rb_move_under_member_pos(GameState *g, int pl);
int  rb_move_place_card_under_member(GameState *g, int pl, int cid, int pos_to_use);
void rb_move_handle_select_position(GameState *g, int actor, const char *position,
    int card_id, const char *target, const char *source_zone, const char *state_change);
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id,
    const char *target, const char *source);
int  map_choice_index(const RbChoice *choice, int index);
int  rb_choice_send_to_dst(GameState *g, int pl, int cid, const char *dst);
int  rb_resolver_clear_choice_state_and_resume(RbAbilityResolver *self);
int  rb_resolver_spawn_target(RbAbilityResolver *self, GameState *g, int target);
int  rb_resolver_source_card_id(const GameState *g);

#endif /* RB_CHOICE_INTERNAL_H */
