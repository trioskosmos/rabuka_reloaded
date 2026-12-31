/* cost_internal.h — cross-TU helpers for the cost subsystem (R3). */
#ifndef RB_COST_INTERNAL_H
#define RB_COST_INTERNAL_H
#include <stddef.h>

int rb_cost_split_csv(const char *s, char out[][64], int max);
int rb_cost_card_matches_any_group(int card_id, const char *group_csv);
int rb_cost_card_matches_any_character(int card_id, const char *chars_csv);
const char *rb_cost_group_name_first(const char *group_names, char *buf, size_t bufsz);
int rb_cost_card_matches_group_name_first(int card_id, const char *group_names);

const char *rb_cost_card_type_any(const AbilityEffect *e);
int rb_cost_is_sequential(const AbilityEffect *e);

#endif /* RB_COST_INTERNAL_H */
