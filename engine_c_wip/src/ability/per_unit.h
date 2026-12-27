/* Canonical per-unit tally resolution (C twin of engine/src/ability/util/per_unit.rs).
   One implementation for every per-unit clause: zone counts, heart-colour
   pseudo-counts, score sums, distinct costs, gain/constant/draw profiles and
   the score-specific surplus-heart / reveal-buffer cases. */
#ifndef RABUKA_PER_UNIT_H
#define RABUKA_PER_UNIT_H

#include "rabuka.h"

/* Comma/space separated heart-colour names -> indices; returns count. */
int rb_parse_color_list(const char *s, int *out, int max);

/* Rust AbilityEffect::group_name() = group_names.first() over the flattened
   comma-joined extra. */
const char *rb_group_name_first(const char *group_names, char *buf, size_t bufsz);

/* Cards under one stage member (host scoped when the host is on stage, every
   member otherwise). */
int rb_under_member_zone_cards(const RbPlayer *P, int host_card_id, int *ids, int max);

/* Raw per-unit count for a clause (printed cost, printed filter) with an
   optional full filter and heart-colour list; mirrors
   resolve_per_unit_count_with_mods. Returns the card/color tally (the caller
   applies per_unit_count / caps). */
int rb_per_unit_count_full(const GameState *g, int pl, const char *per_unit_type,
                           const RbCardFilter *filter, const char *heart_colors,
                           const char *state_filter, int host_card_id);

/* Score-path per-unit count (score.rs per_unit_matching_count): handles
   this_cost_waited, surplus_heart, paid_energy, heart_colors,
   stage_and_revealed_cards, revealed_cards and the zone tally. */
int rb_score_per_unit_count(const GameState *gs, int pl,
                            const RbCardFilter *filter,
                            const char *zone,
                            const char *heart_colors,
                            const char *per_unit_heart_colors,
                            const char *state_filter,
                            const char *per_unit_source);

/* Dynamic-count per-unit unit count (look/deck caller union; replaces the
   former dynamic_count.c private copy). */
int rb_dynamic_per_unit_units(const GameState *g, int pl, int host_cid,
                              const AbilityEffect *e, const char *card_type);

/* Draw-path per-unit matching count (deck.rs DRAW_PROFILE). `pl` is the
   resolved target seat. Returns the raw matching count; the caller applies
   scale_per_unit_draw_count. */
int rb_draw_per_unit_matching_count(const GameState *g, int pl,
                                    const AbilityEffect *e,
                                    int last_discard_count);

/* Distinct-cost aggregate (per_unit_aggregate == "distinct_cost"). */
int rb_per_unit_distinct_cost(const GameState *g, int pl, const char *zone,
                              const RbCardFilter *filter, int host_card_id);

/* Constant ModifyCost per-unit unit count (modifiers.rs:1194-1259): zone is
   `per_unit_location` / `location` / hand; distinct_cost aggregate uses the
   canonical distinct-cost resolver. */
int rb_cost_per_unit_units(const GameState *g, int pl, const AbilityEffect *e,
                           int host_card_id);

/* Gain-resource per-unit multiplier (resource.rs calculate_gain_multiplier):
   matching units / per_unit_count * base, including previous_moved_cards,
   under_member, discard/waitroom, energy_deck, paid-energy/つ and caps. */
int rb_gain_per_unit_multiplier(const GameState *g, int who,
                                const AbilityEffect *e, int per_unit,
                                int base_count, const char *per_unit_type);

/* Card matches any comma/space-separated group name. */
int rb_card_matches_group_csv(int card_id, const char *group_csv);

#endif
