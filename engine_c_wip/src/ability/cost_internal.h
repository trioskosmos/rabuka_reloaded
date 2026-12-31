/* cost_internal.h — cross-TU helpers for the cost subsystem (R3). */
#ifndef RB_COST_INTERNAL_H
#define RB_COST_INTERNAL_H
#include <stddef.h>

/* Typed per-unit modify_cost plan (R7): single source of truth for the
   per_unit_type dispatch and reduction arithmetic shared by the inline
   activation and processed-entry cost paths. */
typedef enum {
    RB_PU_COST_NONE = 0,
    RB_PU_COST_GROUP_NAME,
    RB_PU_COST_SUCCESS_LIVE
} RbPuCostKind;

typedef struct {
    RbPuCostKind kind;
    int per_unit_count;
    int unit;
    int units;     /* distinct stage groups or success-zone cards */
    int player;    /* success-zone owner (0/1), 0 for group_name */
    int reduction; /* (units / per_unit_count) * unit */
} RbPuCostPlan;

int rb_pu_cost_plan(const struct GameState *g, const struct AbilityEffect *cost,
                    const struct AbilityEffect *mod_cost, int groups_player,
                    RbPuCostPlan *out);

int rb_cost_split_csv(const char *s, char out[][64], int max);
int rb_cost_card_matches_any_group(int card_id, const char *group_csv);
int rb_cost_card_matches_any_character(int card_id, const char *chars_csv);
const char *rb_cost_group_name_first(const char *group_names, char *buf, size_t bufsz);
int rb_cost_card_matches_group_name_first(int card_id, const char *group_names);

const char *rb_cost_card_type_any(const AbilityEffect *e);
int rb_cost_is_sequential(const AbilityEffect *e);

#endif /* RB_COST_INTERNAL_H */
