#ifndef RB_CONDITION_INTERNAL_H
#define RB_CONDITION_INTERNAL_H
/* R7b: internal linkage boundary for the condition/ module files, mirroring
   Rust's `pub(super)` helpers in engine/src/ability/condition. condition.c
   owns the shared core helpers and the dispatch switch; each condition module
   owns one family of variant evaluators. */
#include "rabuka.h"

/* Shared core helpers (defined in condition.c) */
int cond_heart_colors(const Condition *c, int *out, int max);
int card_base_has_colour(const Card *cc, int colour);
int eval_operator(int actual, const char *op, int threshold);
int target_player_idx(int actor, const Condition *c);
int count_in_zone(const struct GameState *g, int pl, const char *loc);
int zone_ids(const struct GameState *g, int pl, const char *loc, int *out, int max);
int count_distinct_in_zone(const struct GameState *g, int pl, const char *loc);
int count_distinct_heart_types_req(const struct GameState *g, int pl, const char *loc,
                                   const Condition *c);
int count_revealed_blade_holders(const struct GameState *g, int pl,
                                 const Condition *c);
int zone_count_filtered_ex(const struct GameState *g, int pl, const char *loc,
                           const char *card_type, const char *group, int exclude_cid,
                           int has_cost_limit, int cost_limit, const char *cost_op,
                           const char *state, const Condition *cond);
int stage_index_of_position(const char *pos);
int resource_both_hand_or_energy(const struct GameState *g, const Condition *c);
int cond_truthy_field(const Condition *c, const char *key);
int compare_counts_op(const char *op, int actual, int expected);

/* Public helpers that used to be forward-declared inside condition.c only. */
int rb_check_heart_type_all(const struct GameState *g, int actor, const Condition *c, int negation);
int rb_check_heart_colors(const struct GameState *g, int actor, const Condition *c);
int rb_check_aggregate_total(const struct GameState *g, int actor, const Condition *c);

/* Variant evaluators and their private helpers (defined in condition modules) */
int eval_all_members(const RbCondCtx *ctx, const Condition *c,
                     const char *loc, int infer_from_text,
                     int empty_group_list_fails, int rust_zones_only);
int eval_check_self(const RbCondCtx *ctx, const Condition *c);
int eval_heart_greater_than_all(const RbCondCtx *ctx,
                                const Condition *c, int is_both);
int eval_location(const RbCondCtx *ctx, const Condition *c);
int eval_multi_location(const RbCondCtx *ctx, const Condition *c);
int comparison_target_count(const RbCondCtx *ctx, const Condition *c,
                            const char *ctype);
int get_count_for_target(const RbCondCtx *ctx, const Condition *c,
                         const char *target);
int check_card_property(const RbCondCtx *ctx, const Condition *c, const char *loc);
int check_distinct_names(const RbCondCtx *ctx, const Condition *c, const char *loc);
int cond_check_original_blade_filter(const struct GameState *g, const Condition *c, int cid);
int cond_card_is_member(const Card *cc);
int cond_check_original_heart_filter(const struct GameState *g, const Condition *c, int cid);
int cond_heart_type_all_per_card(const struct GameState *g, const Condition *c, int cid);
int resolve_moved_cards_source(const RbCondCtx *ctx, const Condition *c,
                               int *out_ids, int max, int *out_n);
int resolve_target_player(int actor, const Condition *c);
int cond_card_printed_cost(const struct GameState *g, int cid);

#endif /* RB_CONDITION_INTERNAL_H */
