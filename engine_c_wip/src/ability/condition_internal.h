#ifndef RB_CONDITION_INTERNAL_H
#define RB_CONDITION_INTERNAL_H
/* R7b: internal linkage boundary for the condition/ module files, mirroring
   Rust's `pub(super)` helpers in engine/src/ability/condition. condition.c
   owns the shared core helpers and the dispatch switch; each condition module
   owns one family of variant evaluators. */
#include "rabuka_internal.h"

/* Shared zone-kind constants (formerly file-local to condition.c). */
enum { ZK_NONE = 0, ZK_STAGE, ZK_HAND, ZK_DISCARD, ZK_WAITROOM,
       ZK_LIVE, ZK_SUCCESS_LIVE, ZK_ENERGY };
const char *rb_rules_get_conditional_choice(GameState *g);

/* ── Typed decode of closed-set condition strings (P2 step 10) ──
   Every evaluator used to re-run strcmp chains over the same wire spellings
   (`comparison_type`, `operator`, `location`, `position`, `target`). These
   parsers are the single place a spelling becomes an enum; each keeps the
   EXACT alias set its old strcmp chains accepted (aliases honoured at only
   some sites stay distinct enumerators) so converting a site is
   behaviour-preserving. */
typedef enum {
    RB_CCT_NONE = 0,          /* field absent (NULL) */
    RB_CCT_COST,
    RB_CCT_SCORE,
    RB_CCT_NAME,
    RB_CCT_HEARTS,
    RB_CCT_BLADE,
    RB_CCT_ENERGY_RELATIVE,
    RB_CCT_EQUALITY,          /* "equality" (cross-position / reference arms) */
    RB_CCT_OTHER,             /* present but unknown */
    /* Append-only: new kinds go AFTER OTHER so existing numeric values never
       shift (the Makefile has no header-dependency tracking, and movement.c
       compares these values against rb_cond_zone_kind()'s return). */
    RB_CCT_ENERGY,            /* "energy" (count_for_player_target total) */
} RbCondComparisonType;
int rb_cond_cmp_type(const char *s);

typedef enum {
    RB_COP_DEFAULT = 0,       /* NULL */
    RB_COP_GE,                /* ">=" */
    RB_COP_GT,                /* ">" */
    RB_COP_LTE,               /* "<=" */
    RB_COP_LT,                /* "<" */
    RB_COP_EQ,                /* "=", "==" */
    RB_COP_EXACT,             /* "exact" */
    RB_COP_NE,                /* "!=" */
    RB_COP_EQ_ALIAS,          /* "eq" (condition-only alias) */
    RB_COP_NE_ALIAS,          /* "ne" (condition-only alias) */
    RB_COP_ANY,               /* "any" */
    RB_COP_UNKNOWN,
} RbCondOpKind;
int rb_cond_op_kind(const char *op);

typedef enum {
    RB_CZ_NONE = 0,           /* NULL */
    RB_CZ_STAGE,
    RB_CZ_HAND,
    RB_CZ_LIVE,
    RB_CZ_LIVE_CARD_ZONE,
    RB_CZ_LIVE_ZONE,
    RB_CZ_SUCCESS,
    RB_CZ_SUCCESS_ZONE,
    RB_CZ_SUCCESS_LIVE_ZONE,
    RB_CZ_SUCCESS_LIVE_CARD_ZONE,
    RB_CZ_ACTIVATING_CARD,
    RB_CZ_REVEALED_CARDS,
    RB_CZ_DECK,
    RB_CZ_MAIN_DECK,
    RB_CZ_ENERGY,
    RB_CZ_ENERGY_ZONE,
    RB_CZ_DISCARD,
    RB_CZ_WAITROOM,
    RB_CZ_EMPTY_AREA,
    RB_CZ_PRECEDING_MOVED,    /* "preceding_moved", "previous_moved_cards" */
    RB_CZ_OTHER,
    /* Append-only: new kinds go AFTER OTHER so existing numeric values never
       shift (the Makefile has no header-dependency tracking, and movement.c
       compares these values against rb_cond_zone_kind()'s return). */
    RB_CZ_REVEALED,           /* "revealed" (zone_len_impl alias) */
    RB_CZ_DECK_TOP,
    RB_CZ_DECK_BOTTOM,
    RB_CZ_THOSE_CARDS,        /* "those_cards" */
} RbCondZoneKind;
int rb_cond_zone_kind(const char *loc);

typedef enum {
    RB_CPOS_NONE = 0,         /* NULL */
    RB_CPOS_CENTER,
    RB_CPOS_LEFT_SIDE,
    RB_CPOS_RIGHT_SIDE,
    RB_CPOS_FRONT,
    RB_CPOS_ANY,
    RB_CPOS_OTHER,
} RbCondPositionKind;
int rb_cond_pos_kind(const char *pos);

/* Target spellings: rb_target_player_from_str(s) for a raw string (NULL -> -1);
   rb_cond_target_kind(s) maps NULL to RB_TARGET_SELF (the condition default). */
int rb_cond_target_kind(const char *s);

/* Shared core helpers (defined in condition.c) */
int cond_heart_colors(const Condition *c, int *out, int max);
int card_base_has_colour(const Card *cc, int colour);
int eval_operator(int actual, const char *op, int threshold);
int target_player_idx(int actor, const Condition *c);
int count_in_zone(const struct GameState *g, int pl, const char *loc);
int zone_ids(const struct GameState *g, int pl, const char *loc, int *out, int max);
int zone_ids_cond(const struct GameState *g, int pl, const Condition *cond,
                  const char *loc, int *out, int max);
int rb_card_has_colourless_blade_heart(const Card *c);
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
int eval_condition_inner_host(const RbCondCtx *ctx, const Condition *c);
int check_aggregate_total_at(const RbCondCtx *ctx, const Condition *c,
                             const char *loc_override);
int cond_no_excess_heart_flag(const struct GameState *g, int pl);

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
                            int ctype_kind);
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

/* Shared core helpers for the comparison module */
const CondValue *find_val(const Condition *c, const char *key);
int zone_kind(const char *loc);
int cond_distinct_is_set(const Condition *c);
const CondValue *cond_group_names(const Condition *c);
int cond_matches_groups_and_type(const struct GameState *g, const Condition *c, int cid);
int cond_total_effective_cost(const struct GameState *g, const int *ids, int n);
int eval_all_cost_comparison(const RbCondCtx *ctx, const Condition *c);
int get_count_for_condition(const RbCondCtx *ctx, const Condition *c);

/* Comparison family (condition/comparison.c, Rust condition/comparison.rs) */
int eval_comparison_inner(const RbCondCtx *ctx, const Condition *c);
int eval_paid_cost_this_turn(const struct GameState *g, int host_cid);
int eval_relative_energy(const RbCondCtx *ctx, const Condition *c);
int eval_activating_cost(const struct GameState *g, const Condition *c, int act);
int eval_original_score(const RbCondCtx *ctx, const Condition *c);
int eval_front_comparison(const RbCondCtx *ctx, const Condition *c);
int eval_position_cost_count(const RbCondCtx *ctx,
                             const Condition *c, const char *position);
int eval_cost_total(const RbCondCtx *ctx, const Condition *c);
int eval_highest_cost(const RbCondCtx *ctx, const Condition *c);
int eval_position(const RbCondCtx *ctx, const Condition *c);
int eval_both_condition(const RbCondCtx *ctx, const Condition *c);
int comparison_default_count(const Condition *c);
int comparison_self_count(const RbCondCtx *ctx,
                          const Condition *c, int ctype_kind);
int cond_ref_compare(int actual, const char *op, int expected);
int cond_group_names_match(int card_id, const CondValue *gn);
int baton_touch_count_for(const GameState *g, int pl);

/* Movement family (condition/movement.c, Rust condition/movement.rs) */
int eval_movement(const RbCondCtx *ctx, const Condition *c);
const Condition *cond_group_filter_source(const Condition *nested, const Condition *outer);
int cond_group_filter_ok(int card_id, const Condition *src);
int card_moved_this_turn(const GameState *g, int cid);

/* Shared card/group helpers (defined in condition.c) */
int blade_grant_orange(const struct GameState *g, int pl, int cid, const Card *cc);
int card_excluded_by_character(const Card *cc, const char *name);
int count_group_cards_in_cards(const int16_t *cards, int n, const char *group_name,
                               const char *ct, const CondValue *exc);
int get_group_card_count(const RbCondCtx *ctx, const Condition *c);
int phase_in_live(const struct GameState *g);

/* Group / appearance family (condition/group_appearance.c) */
int eval_stage_members_share_heart_colour(const RbCondCtx *ctx, const Condition *c);
int eval_group(const RbCondCtx *ctx, const Condition *c);
int eval_group_multi(const RbCondCtx *ctx, const Condition *c);
int eval_appearance_stage(const RbCondCtx *ctx, const Condition *c, int pl);
int eval_appearance(const RbCondCtx *ctx, const Condition *c);

/* State / compound family (condition/state_compound.c, Rust condition/state.rs
   + compound.rs) */
int eval_temporal(const RbCondCtx *ctx, const Condition *c);
int state_idx(const char *s);
int eval_state_change(const RbCondCtx *ctx, const Condition *c,
                      const char *from, const char *to);
int orientation_matches_state(const struct GameState *g, int pl, int slot,
                              const char *state);
int eval_state(const RbCondCtx *ctx, const Condition *c);
int effective_blade(const struct GameState *g, int cid);
int collect_stage_costs(const struct GameState *g, int pl, int out[RB_STAGE_SIZE]);
int eval_no_excess(const RbCondCtx *ctx, const Condition *c);
const CondValue *get_arr(const Condition *c, const char *key);
const int16_t *ability_filter_scope(const struct GameState *g, int pl, const char *loc,
                                    int *out_n);
int eval_ability_filter(const RbCondCtx *ctx, const Condition *c);
int any_of_matches(const struct GameState *g, const char *ct);
int eval_any_of(const RbCondCtx *ctx, const Condition *c);
int eval_score(const RbCondCtx *ctx, const Condition *c);
int eval_choice(const RbCondCtx *ctx, const Condition *c);
int eval_complex(const RbCondCtx *ctx, const Condition *c);
int eval_opponent_choice(const RbCondCtx *ctx, const Condition *c);

#endif /* RB_CONDITION_INTERNAL_H */
