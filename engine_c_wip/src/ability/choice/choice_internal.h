/* Internal shared definitions for the split choice translation units.
   These used to be file-local to the 10k-line choice.c; they are shared only
   between the choice modules and are NOT part of the public API. */

#ifndef RB_CHOICE_INTERNAL_H
#define RB_CHOICE_INTERNAL_H

#include "rabuka.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef RB_DEBUG_LOG
#define RB_DEBUG_LOG(...) do { if (getenv("RB_MOVE_DEBUG")) fprintf(stderr, __VA_ARGS__); } while (0)
#endif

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
int  choice_card_matches_group_csv(int card_id, const char *group_csv);
int  choice_effect_uses_selected_cards(const AbilityEffect *e);
void stage_build_filtered_slots(GameState *g, int pl);
int  stage_choice_accepts(const GameState *g, int cid);
int  stage_publish_selected(GameState *g, int cid);
void stage_saved_effect_clear_target_count(AbilityEffect *e);
int  map_choice_index(const RbChoice *choice, int index);
int  rb_choice_send_to_dst(GameState *g, int pl, int cid, const char *dst);
int  rb_resolver_clear_choice_state_and_resume(RbAbilityResolver *self);

#endif /* RB_CHOICE_INTERNAL_H */
