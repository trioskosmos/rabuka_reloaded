/* Group-name list matching (Rust util.rs::card_matches_group_str over a
   flattened `group_names` CSV). One owner for splitting the CSV so every
   caller (filters, move gates, choice prompts, per-unit tallies) agrees. */
#ifndef RABUKA_GROUP_NAMES_H
#define RABUKA_GROUP_NAMES_H

#include "rabuka_internal.h"

/* True when `card_id` matches ANY entry of the comma/space-separated list.
   An absent/empty list matches nothing (Rust iter().any() over empty). */
int rb_card_matches_group_csv(int card_id, const char *group_csv);

/* Same predicate for callers where an absent/empty list means "unconstrained"
   (no group filter). */
int rb_card_matches_group_csv_or_empty(int card_id, const char *group_csv);

#endif
