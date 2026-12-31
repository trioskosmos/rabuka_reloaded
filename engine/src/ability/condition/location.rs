use super::ConditionContext;
use super::predicates;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::{ComparisonTarget, Condition};
use crate::core::constants::CountCast;
use crate::HashSet;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    pub(crate) fn evaluate_location_condition(&self, condition: &Condition) -> bool {
        // NOTE: negation is NOT handled here — the parser sets `negation: True` on
        // conditions derived from natural-language negatives (e.g. "ない"), and the
        // conditional_alternative normalized_steps() also emits a negated condition.
        // Both cases rely on the caller (evaluate_comparison_condition or the
        // sequential pipeline's can_activate_effect) having already checked the
        // negation flag. Adding negation inside this function would DOUBLE-apply it.
        // When the sequential pipeline needs to negate a location condition for
        // conditional_alternative collapse, it should use a non-location
        // condition type (e.g. a simple comparison on a step_result flag) instead.
        if let Some(v) = self.evaluate_check_self_condition(condition) {
            return v;
        }
        // 「〜がすべて『X』」 is emitted on whichever variant matches where the text
        // looks, so this variant has to honour it as well as `Group` does — the
        // marker used to be dropped here at decode, which turned 「すべて」 into
        // "at least one" on exactly the clauses that name a zone rather than a
        // group. A zone this helper does not enumerate falls through untouched.
        if condition.get_all_members().unwrap_or(false) {
            if let Some(verdict) = self.evaluate_all_members_condition(condition) {
                // 「エリアすべてに…」 is an ADDITIONAL requirement that
                // `evaluate_all_members_condition` does not implement, and a node may
                // carry both markers. The two are NOT equivalent: `all_members` says
                // every card present matches, `all_areas` says every area is occupied.
                // Two members plus an empty area satisfies the first and not the second,
                // and only the second is printed. Returning the verdict unguarded made
                // the area requirement unreachable (docs/FINDINGS.md AAR).
                if verdict && self.all_areas_occupied(condition) == Some(false) {
                    return false;
                }
                return verdict;
            }
        }
        if let Some(locs) = condition.get_locations() {
            if locs.len() >= 2 {
                if condition.get_target() == Some("both")
                    && condition.get_comparison_type() == Some("equality")
                {
                    return compare_counts(
                        condition.get_operator(),
                        self.get_count_for_target(condition, "self"),
                        self.get_count_for_target(condition, "opponent"),
                    );
                }
                if condition.get_target() == Some("either") {
                    return compare_counts(
                        condition.get_operator(),
                        if self.get_count_for_target(condition, "self") > 0
                            || self.get_count_for_target(condition, "opponent") > 0
                        {
                            1
                        } else {
                            0
                        },
                        condition.get_count().unwrap_or(1),
                    );
                }
                return self.evaluate_multi_location_condition(condition);
            }
        }

        let _target = condition.get_target().unwrap_or("self");
        let location = condition.get_location().unwrap_or("");
        let card_db = &self.game_state.card_database;
        let target = self.resolve_target_for_scope(condition);
        let is_both = target == "both";
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };

        // temporal deck condition (e.g. "このターン、自分のデッキがリフレッシュしていた場合")
        if condition.get_temporal() == Some("this_turn") && location == "deck" {
            return player.deck_refreshed_this_turn;
        }

        if !self.check_heart_type_all(condition, player, location) {
            log::debug!("[LOC_COND] failed at check_heart_type_all");
            return false;
        }
        if !self.check_heart_colors(condition, player, location) {
            log::debug!("[LOC_COND] failed at check_heart_colors");
            return false;
        }
        // A `card_property` clause owns the WHOLE answer, so it returns here rather than
        // gating the generic scan below.
        //
        // `check_card_property` applies the property, the full `CardFilter`
        // (card_type / group_names / cost bounds / heart bounds), the `count` threshold
        // and the clause negation — all over the same card set. Falling through would
        // re-count that set WITHOUT the property, because `filter_subset()` carries no
        // `card_property` field. That is exactly how `PL!S-bp3-019-L`'s
        // 「ブレードハートを持たないカードが0枚の場合」 was reduced to "was anything
        // revealed?": the property gate passed and the generic `count >= 1` then
        // overrode it. See docs/FINDINGS.md NEG.
        if condition.get_card_property().is_some() {
            // The yell gate lives in the `cards` scan below, which this branch skips, so
            // it has to be re-stated here: 「エールにより公開された…」 is meaningless
            // when no yell happened, and without this the clause would be vacuously true
            // on an empty reveal and grant the heart with no yell at all.
            if location == "revealed_cards"
                && condition.get_yell_trigger() == Some(true)
                && !self.game_state.yell_occurred
            {
                return false;
            }
            return self.check_card_property(condition, player, location);
        }
        if !self.check_baton_touch(condition) {
            log::debug!("[LOC_COND] failed at check_baton_touch");
            return false;
        }
        if let Some(res) = self.check_aggregate_total(condition, player, location) {
            log::debug!("[LOC_COND] aggregate_total decided: {}", res);
            return res;
        }
        if !self.check_ability_filter(condition, player, location) {
            log::debug!("[LOC_COND] failed at check_ability_filter");
            return false;
        }
        if !self.check_distinct_names(condition, player, location) {
            log::debug!("[LOC_COND] failed at check_distinct_names");
            return false;
        }
        if !self.check_no_excess_heart(condition, player, target) {
            log::debug!("[LOC_COND] failed at check_no_excess_heart");
            return false;
        }

        // Two-sided count differential: 「エールにより公開された自分のカードの枚数が、
        // 相手がエールによって公開したカードの枚数より少ない場合」
        // (渡辺曜 PL!S-bp3-005-R, ruling Q153).
        //
        // The LEFT operand is this player's count in `location`; `comparison_target`
        // supplies the RIGHT, which is another count rather than a literal — a shape
        // the one-sided `cost_limit`/`operator` pair cannot express, and the reason
        // this card used to arrive as a bare zone count that no configuration could
        // satisfy (its ライブ成功時 never drew). Q153: an opponent who never live'd
        // has revealed 0, so own < 0 is never true and the ability does not draw.
        //
        // Guarded on `count.is_none()` so a condition that already carries its own
        // threshold keeps its existing path; no Location condition in the corpus sets
        // `comparison_target` today, so this cannot reinterpret one.
        if condition.get_comparison_target() == Some(ComparisonTarget::Opponent)
            && condition.get_count().is_none()
        {
            let Some(self_player) = self.try_resolve_condition_player("self") else {
                return false;
            };
            let Some(opp_player) = self.try_resolve_condition_player("opponent") else {
                return false;
            };
            let self_count = self
                .game_state
                .cheer_revealed_count_for_player(self_player);
            let opp_count = self
                .game_state
                .cheer_revealed_count_for_player(opp_player);
            log::debug!(
                "[LOC_COND] two-sided differential self={} opponent={} op={:?} loc={}",
                self_count,
                opp_count,
                condition.get_operator(),
                location
            );
            return compare_counts(condition.get_operator(), self_count, opp_count);
        }

        // にこぷり♡女子道: heart/cost superlatives over the SELECTED member.
        // Must precede the generic `all=true` heart branch below, which reads
        // the ACTIVATING card and would otherwise decide this clause.
        if condition.get_heart_greater_than_all().unwrap_or(false)
            || condition.get_cost_greater_than_all().unwrap_or(false)
        {
            log::debug!("[LOC_COND] selected-stat superlative arm");
            return self.evaluate_selected_stat_greater_than_all(condition, is_both);
        }

        // G11: "ほかのすべてのメンバーより多くのブレードを持つ" — the selected
        // member has strictly MORE blade than every other stage member (both sides).
        if condition.get_blade_greater_than_all().unwrap_or(false) {
            return self.evaluate_blade_greater_than_all(condition, is_both);
        }

        // all=true with no operator/count → "more hearts than all others" comparison
        if condition.get_all().unwrap_or(false)
            && condition.get_operator().is_none()
            && condition.get_count().is_none()
            && location == "stage"
        {
            return self.evaluate_heart_greater_than_all(condition, is_both);
        }

        // NOTE: Movement gating for "was placed" (置かれた) triggers
        // is handled at the TAS enqueue level — see the pre-filter
        // in trigger_auto_abilities_for_player_with_event. At this
        // condition-evaluation layer, moved_cards may be empty (e.g.
        // during resolver::can_activate_effect where only the resolver's
        // own movement tracker is available, not the trigger event data).
        // The TAS-level gate prevents stale enqueue; this layer is purely
        // state-based (is the card in the zone?).

        if condition.get_comparison_type() == Some("equality") {
            // Cross-position equality: compare cost/count at position vs position_compare
            if let (Some(pos_a), Some(pos_b)) =
                (&self.position(condition), &condition.get_position_compare())
            {
                let pos_a_str = pos_a.get_position().unwrap_or("");
                let card_a = util::card_at_position(player, pos_a_str);
                let card_b = util::card_at_position(player, pos_b);
                // When require_position_cards is set, both positions must have
                // cards for the comparison to be meaningful (e.g. "右サイドエリアと
                // 左サイドエリアにいるメンバーのコストが同じ場合").
                if condition.get_require_position_cards().unwrap_or(false)
                    && (card_a.is_none() || card_b.is_none()) {
                        return false;
                    }
                let cost_a = card_a
                    .and_then(|id| card_db.get_card(id))
                    .and_then(|c| c.cost)
                    .unwrap_or(0);
                let cost_b = card_b
                    .and_then(|id| card_db.get_card(id))
                    .and_then(|c| c.cost)
                    .unwrap_or(0);
                return compare_counts(condition.get_operator(), cost_a, cost_b);
            }
            // Self vs opponent equality
            if is_both {
                let self_count = self.get_count_for_target(condition, "self");
                let opp_count = self.get_count_for_target(condition, "opponent");
                return compare_counts(condition.get_operator(), self_count, opp_count);
            }
            // reference_card equality: compare card names against previously selected card
            if condition.get_reference_card() == Some("previous_selected") {
                if let Some((selected_id, chosen)) = self.previous_selected().last_with_chosen() {
                    if let Some(selected_card) = card_db.get_card(selected_id) {
                        let selected_name = selected_card.name_key.as_ref();
                        let target_cards: Vec<i16> = util::zone_cards(player, location).to_vec();
                        // Q359: when the pick recorded a constituent name,
                        // count cards CARRYING that constituent (a
                        // multi-name card counts for each of its names);
                        // otherwise legacy full-name_key equality. The
                        // lockstep guard lives in PreviousSelected (E8).
                        let matching = target_cards
                            .iter()
                            .filter(|&&cid| {
                                if let Some(chosen) = chosen {
                                    card_db
                                        .get_card_names(cid)
                                        .iter()
                                        .any(|n| *n == &**chosen)
                                } else {
                                    card_db
                                        .get_card(cid)
                                        .is_some_and(|c| c.name_key.as_ref() == selected_name)
                                }
                            })
                            .count()
                            .u8_count();
                        let required = condition.get_count().unwrap_or(1);
                        return matching >= required;
                    }
                }
                return false;
            }
        }

        return self.evaluate_location_scan(condition, player, is_both, location);
    }

    /// Final scan of `evaluate_location_condition`, extracted verbatim
    /// (A12/D99): zone-card selection, collective heart-colors check,
    /// per-side match counting, revealed-heart collective check.
    fn evaluate_location_scan(
        &self,
        condition: &Condition,
        player: &crate::player::Player,
        is_both: bool,
        location: &str,
    ) -> bool {
        let card_db = &self.game_state.card_database;
        let group_override = condition.get_group_reference().and_then(|gr| {
            if gr == "same_group_name" {
                self.activating_card_id
                    .and_then(|cid| self.game_state.card_database.get_card(cid))
                    .map(|c| c.group.as_ref())
            } else {
                None
            }
        });

        let cards: alloc::borrow::Cow<[i16]> = if ZoneId::from_str(location) == Some(ZoneId::RevealedCards) {
            if condition.get_yell_trigger() == Some(true) && !self.game_state.yell_occurred {
                log::debug!("[LOC_COND] yell_trigger true but yell_occurred false → fail");
                return false;
            }
            alloc::borrow::Cow::Owned(self.revealed_cards_scoped(condition))
        } else if is_both {
            let mut combined: Vec<i16> = self
                .try_resolve_condition_player("self")
                .map_or_else(Vec::new, |p| util::zone_cards(p, location).to_vec());
            if let Some(opp_p) = self.try_resolve_condition_player("opponent") {
                combined.extend_from_slice(util::zone_cards(opp_p, location));
            }
            alloc::borrow::Cow::Owned(combined)
        } else {
            // Borrowed: every consumer below only iterates/counts.
            alloc::borrow::Cow::Borrowed(util::zone_cards(player, location))
        };

        let effective_group = group_override.or_else(|| {
            self.group_names(condition)
                .and_then(|g| g.first().map(|s| s.as_str()))
        });

        // 「heart02、heart04、heart05を持つ …メンバーカードがそれぞれある場合」
        // asks for one matching card PER colour, not one card holding every
        // colour and not one card holding any colour. The parser marks this
        // reading with `all_heart_colors_present`; the ordinary scan below
        // would answer `any(card matches ANY colour)`, which let a two-of-three
        // reveal satisfy PL!S-bp7-022-L 恋になりたいAQUARIUM.
        if condition.get_all_heart_colors_present().unwrap_or(false) {
            let colors = condition.get_heart_colors().unwrap_or(&[]);
            if colors.is_empty() {
                return true;
            }
            let mut collective_filter = condition.filter_subset();
            collective_filter.card_type = condition.get_card_type().map(|ct| ct.as_str());
            collective_filter.group = effective_group;
            return colors.iter().all(|color| {
                cards.iter().any(|&id| {
                    id != -1
                        && collective_filter.matches_with_mods(card_db, id, true, Some(&self.game_state.mods))
                        && util::card_matches_heart_colors(
                            card_db,
                            id,
                            core::slice::from_ref(color),
                        )
                })
            });
        }

        // Hoisted above the scan: the operator and threshold decide whether the
        // scan can stop at the first match (see `monotone_exists` below). Both
        // are pure functions of `condition`.
        //
        // Operator ownership: when original_value=true WITHOUT a blade_limit,
        // the condition operator belongs to the PER-CARD heart comparison
        // consumed by check_original_heart_filter below
        // (「元々持つハートの数より多い数のハートを持つメンバー」). Reusing it
        // for the outer member-count would demand N+1 boosted members instead
        // of N. The outer clause (「メンバーがいる/N人以上」) is a plain
        // existence/count threshold -> >=.
        let thresh = condition.get_count().unwrap_or(1);
        let effective_op = predicates::member_count_operator(condition, thresh);
        // `compare_counts(Some(">="), n, 1)` is `n >= 1`, i.e. `n > 0`, i.e.
        // `any`. For that case a full `.count()` traversal is wasted work: the
        // corpus has 69 such `location_condition` clauses out of 100, and the
        // zones involved run 30-64 cards (deck 64, waitroom 30). Gated on
        // `!debug_enabled()` so the verdict's `actual` field still reports the
        // true count in debug sessions.
        let monotone_exists =
            effective_op == Some(">=") && thresh <= 1 && !crate::ability::log::debug_enabled();

        let count = {
            let mut filter = condition.filter_subset();
            if let Some(grp) = group_override {
                filter.group = Some(grp);
            }
            if condition.get_exclude_self().unwrap_or(false) {
                filter.exclude_self = self.activating_card_id;
            }
            // 「自分か相手の…にいる場合」 (target=either): the clause passes if
            // EITHER side's zone alone satisfies the filters. Take the max of
            // the two per-side match counts so a threshold >1 can never be met
            // by combining partial matches across both players' zones.
            let count_side = |zone_cards: &[i16]| -> u8 {
                let matches_one = |&id: &i16| {
                    id != -1
                        && filter.matches_with_mods(card_db, id, true, Some(&self.game_state.mods))
                        && self.check_original_blade_filter(condition, id)
                        && self.check_original_heart_filter(condition, id)
                        && self.check_heart_type_all_per_card(condition, card_db, id)
                };
                if monotone_exists {
                    if zone_cards.iter().any(matches_one) { 1u8 } else { 0u8 }
                } else {
                    zone_cards.iter().filter(|id| matches_one(id)).count().u8_count()
                }
            };
            let is_either = condition.get_target() == Some("either")
                && ZoneId::from_str(location) != Some(ZoneId::RevealedCards);
            let matched = if is_either {
                let n_self = self
                    .try_resolve_condition_player("self")
                    .map_or(0, |p| count_side(util::zone_cards(p, location)));
                let n_opp = self
                    .try_resolve_condition_player("opponent")
                    .map_or(0, |p| count_side(util::zone_cards(p, location)));
                log::debug!(
                    "[LOC_COND_EITHER] loc={} n_self={} n_opp={}",
                    location,
                    n_self,
                    n_opp
                );
                n_self.max(n_opp)
            } else {
                count_side(&cards)
            };
            matched
        };
        // For revealed_cards: check that filtered cards collectively have all required
        // heart colors in their base_heart (printed hearts).
        if ZoneId::from_str(location) == Some(ZoneId::RevealedCards) {
            if let Some(hc) = condition.get_heart_colors() {
                if !hc.is_empty()
                    && !hc.iter().any(|cs| {
                        crate::card::parse_heart_color(cs) == crate::card::HeartColor::Heart00
                    })
                {
                    let filtered: Vec<i16> = cards
                        .iter()
                        .filter(|&&id| {
                            id != -1
                                && util::card_matches_type(
                                    card_db,
                                    id,
                                    condition.get_card_type().map(|ct| ct.as_str()),
                                )
                                && util::card_matches_group_str(card_db, id, effective_group)
                                && util::card_matches_characters(
                                    card_db,
                                    id,
                                    condition.get_characters(),
                                )
                        })
                        .copied()
                        .collect();
                    for color_str in hc {
                        let color = crate::card::parse_heart_color(color_str);
                        let found = filtered.iter().any(|&cid| {
                            card_db.get_card(cid).is_some_and(|c| {
                                c.base_heart
                                    .as_ref()
                                    .is_some_and(|bh| bh.hearts.contains_key(&color))
                            })
                        });
                        if !found {
                            return false;
                        }
                    }
                }
            }
        }
        if self.all_areas_occupied(condition) == Some(false) {
            return false;
        }
        compare_counts(effective_op, count, thresh)
    }

    /// Did any card from the CURRENT movement batch end up in `zone`?
    ///
    /// The batch is taken from the caller-supplied `moved_cards` when the
    /// caller has one, and otherwise from the game state's movement shadow —
    /// the same precedence `evaluate_condition` uses for
    /// `all_moved_heart_colors_included`. A missing batch means "nothing
    /// moved", which for a placement clause is FALSE, not vacuously true.
    fn any_moved_card_in_zone(&self, zone: &str) -> bool {
        let Some(player) = self.try_resolve_condition_player("self") else {
            return false;
        };
        let cards = util::zone_cards(player, zone);
        if cards.is_empty() {
            return false;
        }
        let entry_moved = self
            .game_state
            .ability_queue
            .current_entry()
            .and_then(|e| e.trigger_snapshots.moved_cards.as_deref())
            .filter(|v| !v.is_empty());
        let owned_recent = self.game_state.recently_moved_cards();
        let batch: &[i16] = if !self.moved_cards.is_empty() {
            self.moved_cards
        } else if let Some(v) = entry_moved {
            v
        } else {
            match owned_recent.as_ref() {
                Some(v) => v,
                None => return false,
            }
        };
        batch.iter().any(|cid| cards.contains(cid))
    }
    pub(crate) fn evaluate_multi_location_condition(&self, condition: &Condition) -> bool {
        let target = condition.get_target().unwrap_or("self");
        if target == "both" && condition.get_comparison_type() == Some("equality") {
            let p1_count = self.get_count_for_target(condition, "self");
            let p2_count = self.get_count_for_target(condition, "opponent");
            return compare_counts(condition.get_operator(), p1_count, p2_count);
        }

        let player = self.try_resolve_condition_player(target);
        let card_db = &self.game_state.card_database;
        let card_type_filter = condition.get_card_type().map(|ct| ct.as_str());
        let group_names = self.group_names(condition);
        let operator = condition.get_operator();
        let count_threshold = condition.get_count().unwrap_or(1);
        let Some(locs) = condition.get_locations() else {
            log::error!("evaluate_multi_location_condition: missing locations field; treating as unsatisfied");
            return false;
        };

        // 「AにあるカードがBに置かれた」 — the two-zone PLACEMENT shape.
        //
        // The parser encodes a placement clause as `location: A` plus
        // `locations: [A, B]`, with no count/distinct/any_location marker. The
        // union-count fallback below then asks "how many cards are in
        // discard ∪ deck", which is ~always ≥ 1 for any real deck — so the
        // clause read as permanently true. 花帆 PL!HS-bp8-001-R ab#1
        // 「自分の控え室にあるカードがデッキに置かれたとき」 consequently fired
        // on every scan pass with nothing having moved (official QA Q339: it
        // fires on a REFRESH, i.e. on an actual move).
        //
        // 「置かれた」 is past tense about a placement, so the clause is true
        // only when a card of this batch actually sits in the destination.
        if locs.len() == 2
            && condition.get_count().is_none()
            && condition.get_distinct().is_none()
            && !condition.get_any_location().unwrap_or(false)
            && !condition.get_self_target().unwrap_or(false)
            && condition.get_location() == Some(locs[0].as_str())
        {
            let placed = self.any_moved_card_in_zone(locs[1].as_str());
            log::debug!(
                "[MULTI] placement shape {} -> {} placed={}",
                locs[0],
                locs[1],
                placed
            );
            return placed;
        }

        let Some(player) = player else {
            return false;
        };
        if condition.get_self_target().unwrap_or(false) && locs.len() == 2 {
            // A 「AかB」 disjunction (PL!-pb2-038-L: 「自分のライブカード置き場**か**
            // 成功ライブカード置き場にあり」) is satisfied by EITHER zone. Without the
            // marker this branch assumes the 「AをBに」 move shape and checks only
            // locs[1], so the card qualified from exactly one of the two zones named.
            if condition.get_any_location().unwrap_or(false) {
                return locs.iter().any(|loc| {
                    let cards = util::zone_cards(player, loc.as_str());
                    self.activating_card_id
                        .is_some_and(|cid| cards.contains(&cid))
                });
            }
            let dest_zone = &locs[1];
            let dest_cards = util::zone_cards(player, dest_zone);
            return self
                .activating_card_id
                .is_some_and(|cid| dest_cards.contains(&cid));
        }

        let mut combined: Vec<i16> = Vec::new();
        for loc in locs {
            let cards = util::zone_cards(player, loc.as_str());
            combined.extend_from_slice(cards);
        }
        log::debug!(
            "[MULTI] condition={:?} combined={:?} card_type={:?} groups={:?}",
            condition,
            combined,
            card_type_filter,
            group_names
        );

        let is_distinct = condition.get_distinct().is_some_and(|d| d.is_distinct());
        if is_distinct {
            let distinct_type = match condition.get_distinct() {
                Some(crate::core::card::DistinctInfo::String(s)) => s.as_str(),
                _ if condition.get_group_reference() == Some("different_group_names") => {
                    "group_name"
                }
                _ => "card_name",
            };
            // Shared eligibility gate — identical across all three distinct-key
            // modes; only the key extraction/aggregation below differs.
            let eligible = |cid: i16| -> bool {
                cid != -1
                    && card_type_filter
                        .is_none_or(|f| util::card_matches_type(card_db, cid, Some(f)))
                    && group_names.is_none_or(|gn| {
                        gn.iter()
                            .any(|g| util::card_matches_group_str(card_db, cid, Some(g.as_str())))
                    })
            };
            match distinct_type {
                "cost" => {
                    let mut distinct_costs: HashSet<u8> = HashSet::default();
                    for &cid in &combined {
                        if !eligible(cid) {
                            continue;
                        }
                        if let Some(modified_cost) = self.modified_cost(cid) {
                            distinct_costs.insert(modified_cost);
                        }
                    }
                    let count = distinct_costs.len().u8_count();
                    compare_counts(operator, count, count_threshold)
                }
                "group_name" => {
                    let eligible_cards: Vec<i16> = combined
                        .iter()
                        .copied()
                        .filter(|&cid| eligible(cid))
                        .collect();
                    let count = util::max_distinct_group_names(
                        card_db,
                        &eligible_cards,
                        group_names,
                    )
                    .u8_count();
                    compare_counts(operator, count, count_threshold)
                }
                _ => {
                    let mut name_sets: SmallVec<[SmallVec<[&str; 4]>; 4]> = SmallVec::new();
                    for &cid in &combined {
                        if !eligible(cid) {
                            continue;
                        }
                        name_sets.push(card_db.card_name_parts(cid).collect());
                    }
                    let best = util::max_distinct_names(&name_sets);
                    compare_counts(operator, best.distinct.u8_count(), count_threshold)
                }
            }
        } else {
            let mut filter = condition.filter_subset();
            filter.card_type = card_type_filter;
            filter.group = group_names.and_then(|g| g.first().map(|s| s.as_str()));
            filter.cost_operator = operator;
            let matching_count = util::count_matching(&combined, card_db, &filter, false);
            compare_counts(operator, matching_count, count_threshold)
        }
    }

    pub(crate) fn evaluate_position_condition(&self, condition: &Condition) -> bool {
        let target = condition.get_target().unwrap_or("self");
        let position = self.position(condition)
            .and_then(|p| p.get_position())
            .unwrap_or("");
        let player = self.try_resolve_condition_player(target);
        match position {
            "center" => player.is_some_and(|p| p.stage.stage[1] != -1),
            "left_side" | "left" => player.is_some_and(|p| p.stage.stage[0] != -1),
            "right_side" | "right" => player.is_some_and(|p| p.stage.stage[2] != -1),
            "any" => player.is_some_and(|p| {
                p.stage.stage[0] != -1 || p.stage.stage[1] != -1 || p.stage.stage[2] != -1
            }),
            _ => {
                // Previously passed unconditionally: a misspelled/absent
                // position silently removed the slot gate. Corpus
                // PositionCond spellings are canonical (audited), so an
                // unknown value here is a parser gap — fail closed.
                log::warn!(
                    "[POSITION_COND] unknown position '{position}' — failing closed"
                );
                false
            }
        }
    }

    /// 「〜がすべて『X』」 — EVERY card the clause covers is in one of the listed
    /// groups. Returns `None` when the condition does not carry `all_members`, so
    /// the caller can fall through to its ordinary path.
    ///
    /// Shared by `evaluate_group_condition` and `evaluate_location_condition`,
    /// because the marker is not a property of either variant: the parser emits it
    /// on whichever variant matches where the text looks, and `PL!-pb2-037-L`'s
    /// three-way 「すべて『Printemps』か…」 lands two branches on `Group` and one on
    /// `Location`. Handling it in only one of them made the same 「すべて」 mean two
    /// different things inside a single `or`.
    pub(crate) fn evaluate_all_members_condition(&self, condition: &Condition) -> Option<bool> {
        if !condition.get_all_members().unwrap_or(false) {
            return None;
        }
        let location = condition.get_location().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);
        // "…のみがいる" — every card in the zone must belong to ONE of the listed
        // groups (e.g. 『Aqours』か『SaintSnow』). The group list is an OR: a card
        // matches if it is in ANY listed group, not just the first.
        let groups: Vec<String> = self.group_names(condition)
            .map(|g| g.to_vec())
            .unwrap_or_default();
        let card_db = &self.game_state.card_database;
        let matches = |id: i16| {
            groups.is_empty()
                || (groups
                    .iter()
                    .any(|g| crate::ability::util::card_matches_group_str(card_db, id, Some(g)))
                    // 「〜のみ」 is EXCLUSIVE, not just "every card is in one of
                    // the listed groups". Official QA Q303: a live zone holding
                    // Awaken the power (unit `Aqours/Saint Snow`) does not
                    // satisfy 『Aqours』のみ, because 『Saint Snow』 is a group of
                    // its own — while Q302 says a 『Guilty Kiss』 card does,
                    // because a sub-unit refines its franchise group rather
                    // than competing with it. `card_has_group_outside` is where
                    // that distinction lives.
                    && !crate::ability::util::card_has_group_outside(card_db, id, &groups))
        };
        // 「2人の『μ's』のメンバーのみがいる」 is a COUNT as well as a group test:
        // exactly two, all of them μ's. The all_members branch below only ever
        // asked "are they all in the group", so one member and three members both
        // satisfied it. That went unnoticed because PL!-pb2-038-L — the card that
        // needs it — had no working code path at all, so its negatives passed
        // vacuously. With an explicit `count` and no operator the reading is
        // equality; an operator, if present, still governs.
        let exact_count = match (condition.get_count(), condition.get_operator()) {
            (Some(n), None) => Some(u8::try_from(n).unwrap_or(0)),
            _ => None,
        };
        let count_ok = |cards: &[i16]| match exact_count {
            Some(want) => cards.len() == usize::from(want),
            None => true,
        };
        let zone = ZoneId::from_str(location);
        let cards: Vec<i16> = match zone {
            Some(ZoneId::Stage) => {
                let Some(p) = player else {
                    return Some(false);
                };
                p.stage
                    .stage
                    .iter()
                    .copied()
                    .filter(|&id| id != -1)
                    .collect()
            }
            Some(ZoneId::LiveCardZone) => {
                let Some(p) = player else {
                    return Some(false);
                };
                p.live_card_zone.cards.to_vec()
            }
            Some(ZoneId::SuccessLiveZone) => {
                let Some(p) = player else {
                    return Some(false);
                };
                p.success_live_card_zone.cards.to_vec()
            }
            // The yell reveal is GAME-level shared state, not a player zone, so it
            // cannot be reached through `player`. `PL!-pb2-037-L` gates on
            // 「エールにより公開された自分のメンバーカードがすべて『Printemps』」 and
            // its lily white / BiBi branches are `group_condition`s over
            // `revealed_cards`; without this arm they fell through to `_ => false`
            // and could never match at any reveal size.
            //
            // `card_type` selects which revealed cards the 「すべて」 is ABOUT, not a
            // second filter stacked on the group test: the clause counts the revealed
            // MEMBERS, so a revealed live card must not count against a group that
            // every revealed member happens to satisfy.
            Some(ZoneId::RevealedCards) => {
                let card_type = condition.get_card_type().map(|ct| ct.as_str());
                self.revealed_cards_scoped(condition)
                    .into_iter()
                    .filter(|&id| {
                        card_type
                            .is_none_or(|ct| util::card_matches_type(card_db, id, Some(ct)))
                    })
                    .collect()
            }
            // An unhandled zone is not a pass and not a fail here: `None` lets the
            // caller take its own path rather than silently answering for it.
            _ => return None,
        };
        // The universal is VACUOUSLY TRUE over an empty pool — the repo's
        // settled reading (pb2-024's 「『BiBi』のみ」 over an empty stage,
        // pb2-037-L's revealed-pool universal): 「すべて」quantifies over
        // what is present, and zero present cards trivially all match. An
        // explicit exact count still governs emptiness via count_ok.
        let verdict = count_ok(&cards) && cards.iter().all(|&id| matches(id));
        log::debug!(
            "[GROUP_ALL_MEMBERS] zone={:?} card_type={:?} n={} groups={:?} verdict={}",
            location,
            condition.get_card_type().map(|ct| ct.as_str()),
            cards.len(),
            groups,
            verdict
        );
        Some(verdict)
    }

}
