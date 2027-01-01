#ifndef RB_MOVE_INTERNAL_H
#define RB_MOVE_INTERNAL_H

/* Internal cross-TU surface of the move-effect subsystem (move.c,
 * move_sources.c, move_stage.c). These helpers were file-local prototypes in
 * move.c before the R3 mega-file split; they are not part of rabuka.h's
 * external API. */

void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                    int count, int can_skip, AbilityEffect *e);
int rb_move_take_cards_from_standard_zone(GameState *g, int actor,
                                           const char *zone_name,
                                           AbilityEffect *e,
                                           int count, int is_all,
                                           int can_skip, int *out_ids, int max);

int rb_move_resolve_cards_from_source(GameState *g, int actor, AbilityEffect *e,
                                        int count, int *out_ids, int max);
int rb_move_resolve_from_those_cards(GameState *g, int actor, AbilityEffect *e,
                                      int count, int *out_ids, int max);
int rb_move_resolve_from_zone(GameState *g, int actor, const char *effective_source,
                                AbilityEffect *e, int use_p2, int count,
                                int *out_ids, int max);
int rb_move_resolve_from_recently_moved(GameState *g, int use_p2,
                                         const char *card_type_filter,
                                         const char *group_name,
                                         int *out_ids, int max);
int rb_move_resolve_from_energy_deck(GameState *g, int pl, int count, int *out_ids, int max);
int rb_move_resolve_from_stage(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                int count, int *out_ids, int max);
int rb_move_resolve_from_under_member(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                       int *out_ids, int max);
int rb_move_resolve_from_deck(GameState *g, int actor, const AbilityEffect *e,
                               int use_p2, int count,
                               const char *card_type_filter, const char *group_name,
                               int *out_ids, int max);
int rb_move_resolve_from_deck_bottom(GameState *g, int actor, const AbilityEffect *e,
                                      int use_p2, int count, const char *card_type_filter,
                                      const char *group_name, int *out_ids, int max);
int rb_move_resolve_source_looked_at(GameState *g, int actor, AbilityEffect *e, int use_p2,
                                      int count, int *out_ids, int max);
int rb_move_from_revealed(GameState *g, int actor, const int *indices, int n_indices,
                           int (*validate_card)(int), const char *dst,
                           int *out_ids, int max);
void rb_move_execute_selected_cards_from_zone(GameState *g, int actor, const char *zone,
                                               const int *indices, int n_indices,
                                               const char *card_type_filter,
                                               int cost_limit, const char *cost_limit_op,
                                               int cost_total, const char *cost_total_op,
                                               const char *group,
                                               const char *const *characters, int n_characters,
                                               const char *target_player_id);
void rb_move_handle_select_cards_looked_at(GameState *g, int actor, const int *indices,
                                            int n_indices, const char *ctx_destination,
                                            int ctx_discard_remaining);
void rb_move_handle_energy_zone_selection(GameState *g, int actor, const int *indices,
                                           int n_indices, int count,
                                           const char *destination,
                                           int multiple_targets,
                                           const int *under_hosts,
                                           int (*validate_card)(int));
void rb_move_finalize_card_movement(GameState *g, int actor,
                                    const int *moved_cards, int n_moved,
                                    const char *destination, const char *source,
                                    const char *state_change, const char *target);
void rb_move_fire_debut_side_effects(GameState *g, int actor, int card_id,
                                     const char *target, const char *source);
int rb_move_execute_stage_placement_choices(GameState *g, int actor,
                                            const int *card_ids, int n_ids,
                                            const char *src_zone,
                                            const char *dest,
                                            int vacated_area,
                                            const char *target,
                                            int allow_occupied_stage,
                                            int *out_ids, int max);
void rb_move_handle_select_position(GameState *g, int actor, const char *position,
                                     int card_id, const char *target,
                                     const char *source_zone, const char *state_change);
int rb_move_place_card_with_stage_choice(GameState *g, int actor, int host_cid,
                                            const char *player_target, int card_id,
                                            const char *destination, int vacated_area,
                                            int is_max, int count, const char *state_change,
                                            int deck_position, const char *source_zone,
                                            int allow_occupied_stage, int under_self);
void rb_move_execute_move_cards_ported(GameState *g, int actor, AbilityEffect *e);
void rb_move_execute_move_cards_both(GameState *g, int actor, AbilityEffect *e);
int rb_move_resolve_from_selected_cards(GameState *g, int actor,
                                        int count, int is_all, int *out_ids, int max);
int rb_move_resolve_from_revealed_cards(GameState *g, int actor, AbilityEffect *e,
                                         int count, int is_all, int is_max,
                                         int *out_ids, int max);
int rb_move_resolve_from_looked_at(GameState *g, int use_p2, int *out_ids, int max, int *out_count);
int rb_move_gate_optional_source(GameState *g, int actor, const AbilityEffect *e,
                                  const char *zone_str, int count);
int rb_move_optional_gate_source(const char *zone_str);

/* Defined outside move.c but used by its split halves. */
void rb_on_cards_left_zones(GameState *g, int card_id);
void rb_remove_revealed_card(GameState *g, int card_id);
void rb_remove_revealed_cost_card(GameState *g, int card_id);
void rb_remove_from_source_hands(GameState *g, const int *card_ids, int n_ids);
int  rb_look_consume_reveal_taken(GameState *g, int cid);
int  rb_dedupe_by_normalized_name(const int *items, int n, int *out, int max);
int  rb_player_remove_member_from_stage_with_recycling(GameState *g, int pl, int index);
int rb_get_selection_indices_filter(const int *cards, int n, const RbCardFilter *filter,
                                    int self_target_only, int activating_card,
                                    int *out_idx, int max);

/* Shared filter/ledger helpers exported from move.c since the R3 split. */
const char *rb_move_cmf_card_type(const AbilityEffect *e);
int rb_move_card_matches_group_csv(int card_idx, const char *group_csv);
int rb_move_zone_is(const char *z, const char *variant);
void rb_move_record_movement(GameState *g, int cid);
void rb_move_drop_reveal_provenance(GameState *g, const int *taken, int n);
int rb_move_under_member_pos(GameState *g, int pl);
int rb_move_place_card_under_member(GameState *g, int pl, int cid, int pos_to_use);

int rb_move_cmf_is_self_target(const AbilityEffect *e);
int rb_move_split_csv(const char *s, char out[][64], int max);
const char *rb_move_zone_label(const char *zone);

/* Exported from move_prompt.c since the R3 split. */
void rb_move_prompt_carry_resume_context(GameState *g, int actor,
                                         const char *zone, AbilityEffect *e);
void move_build_standard_zone_filter(GameState *g, const char *zone_name,
                                     const AbilityEffect *e, RbCardFilter *f);
int move_collect_stage_group_exclusions(GameState *g, int pl,
                                        const char *zone_name,
                                        const AbilityEffect *e,
                                        char out[][64], int max);
int move_apply_effect_groups(const int *cards, int *idxs, int n,
                             const char *group_csv);
int move_dedupe_distinct_indices(const int *cards, int *idxs, int n,
                                 const AbilityEffect *e);
int move_exclude_stage_groups(const int *cards, int *idxs, int n,
                              char groups[][64], int nsg);
void move_build_stage_filter(GameState *g, const AbilityEffect *e, RbCardFilter *f);
void rb_move_prompt_card_selection(GameState *g, int actor, const char *zone,
                                   int count, int can_skip, AbilityEffect *e);
int rb_move_resolve_cost_limit_reference(const GameState *g, const AbilityEffect *e);

#endif /* RB_MOVE_INTERNAL_H */
