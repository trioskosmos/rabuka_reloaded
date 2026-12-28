use super::ConditionContext;
use super::predicates;
use crate::ability::debug::AbDebug;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::{BladeColor, CardProperty, ComparisonTarget, Condition};
use crate::core::constants::CountCast;
use crate::HashMap;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    borrow::ToOwned,
    string::{String, ToString},
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    /// Per-zone filtered count (with `count_as_multiple` weights), extracted
    /// verbatim from the closure formerly defined on
    /// `resolve_zone_card_count` (A12/D101).
    #[allow(clippy::too_many_arguments)]
    fn count_zone_filtered(
        &self,
        condition: &Condition,
        hc: &[String],
        group_names: Option<&[String]>,
        activating_id: Option<i16>,
        zone_source: &[i16],
        ct: &str,
    ) -> usize {
        let is_distinct = condition.get_distinct().is_some_and(|d| d.is_distinct())
            || condition.get_group_reference() == Some("different_group_names");
        if is_distinct {
            self.count_distinct_in_cards(
                zone_source,
                condition,
                Some(ct).filter(|c| !c.is_empty()),
                group_names,
            ) as usize
        } else {
            // A card can be worth more than one when something counts it:
            // 「このカードは2枚として扱う」 (PL!-pb2-041-L). Membership is decided
            // by the SAME filter the base count uses, so a weighted card can
            // only ever be a card this count would already have included —
            // the weight changes the total, never which cards qualify.
            //
            // The weight is a property of the card, not of a zone, so it
            // applies on every path through this closure rather than only
            // the success live zone. That is safe because the rule's own
            // condition scopes it: a card outside the success live zone
            // has no active weight.
            //
            // One pass: the membership the base count needs IS the
            // membership the weight sum needs, so `matching_card_ids`
            // returns it and both read the result. The old shape re-ran
            // the entire filter — and rebuilt `filter_subset` — once per
            // card to re-derive what the base pass already computed.
            let matching = self.matching_card_ids(
                zone_source,
                Some(ct),
                group_names,
                hc,
                condition.get_cost_limit(),
                condition.get_cost_limit_operator().map(|o| o.as_str()),
                None,
                // true: honor original_value so per-card current-vs-
                // original heart/blade comparisons gate each counted
                // card (「元々持つハートの数より多い…メンバー」).
                true,
                condition,
            );
            let base = matching.len() as u32;
            let extra: u32 = matching
                .iter()
                .map(|&cid| {
                    self.game_state
                        .count_as_multiple_weight(cid, activating_id)
                        .saturating_sub(1)
                })
                .sum();
            (base + extra) as usize
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve_zone_card_count(
        &self,
        condition: &Condition,
        location: &str,
        hc: &[String],
        is_both: bool,
        player: &crate::player::Player,
        card_type: &str,
        group_names: Option<&[String]>,
    ) -> u8 {
        let target = self.resolve_target_for_scope(condition);
        let exclude_self = condition.get_exclude_self().unwrap_or(false);
        let activating_id = self.activating_card_id;
        let card_db = &self.game_state.card_database;
        let actual = match ZoneId::from_str(location) {
            Some(ZoneId::RevealedCards) => {
                // Same 「自分の」 scope as evaluate_location_condition: the pool
                // holds both performers' yell reveals, tagged by seat.
                let scoped = self.revealed_cards_scoped(condition);
                if condition.get_unit() == Some("types") {
                    // Elliptical tier conditions (idx 101 Ayumu ab#0 tier 2:
                    // 「6種類以上ある場合」) carry unit=types with NO
                    // heart_colors/heart_source of their own — the printed
                    // clause enumerates the six blade colours in the
                    // preceding tier. Counting revealed CARDS instead
                    // (the old count_filtered fallthrough) granted the
                    // tier-2 bonus at 6 cards / 5 colours. Bare types in
                    // the revealed zone therefore defaults to the six
                    // blade colours, matching the printed enumeration.
                    let bare_types = hc.is_empty();
                    let required_colors: Vec<crate::card::HeartColor> = if bare_types {
                        use crate::card::HeartColor::*;
                        vec![Heart01, Heart02, Heart03, Heart04, Heart05, Heart06, BAll]
                    } else {
                        hc.iter()
                            .map(|s| crate::card::parse_heart_color(s))
                            .collect()
                    };
                    let is_blade = bare_types || condition.get_heart_source() == Some("blade");
                    let actual = self.count_distinct_heart_types(
                        &scoped,
                        &required_colors,
                        is_blade,
                        None,
                        None,
                    );
                    log::debug!(
                        "[REVEALED_TYPES] heart_source={:?} required={:?} count={}",
                        condition.get_heart_source(),
                        required_colors,
                        actual,
                    );
                    actual
                } else if !hc.is_empty() && condition.get_heart_source() == Some("blade") {
                    // 「エールにより公開された自分のカードの中に b_heartNN を持つ
                    // カードがN枚以上」. The blade heart is a different pool from
                    // `base_heart`, so this can never be a `count_filtered` call:
                    // `b_heart05` parses to `Heart05` and the ordinary filter
                    // would count printed BASE heart05 cards instead — passing on
                    // the wrong set, silently (PL!-bp8-022-L).
                    //
                    // Orange (b_heart08) additionally has a GRANT path: Snow
                    // halation ab#0 hands it to cost<=4 members without blade
                    // hearts, so the count needs the owner's live grant flag.
                    let wanted: SmallVec<[crate::card::HeartColor; 4]> = hc
                        .iter()
                        .map(|s| crate::card::parse_heart_color(s))
                        .collect();
                    let grant_active = if player.id == self.game_state.player1.id {
                        self.game_state.mods.orange_blade_grant[0]
                    } else {
                        self.game_state.mods.orange_blade_grant[1]
                    };
                    scoped
                        .iter()
                        .filter(|&&cid| {
                            util::card_holds_blade_heart_color(
                                card_db,
                                cid,
                                &wanted,
                                grant_active,
                            )
                        })
                        .count()
                } else {
                    self.count_zone_filtered(condition, hc, group_names, activating_id, &scoped, card_type)
                }
            }
            Some(ZoneId::Stage) => self.resolve_stage_card_count(
                condition, hc, is_both, player, card_type, group_names, exclude_self, activating_id,
            ),
            Some(ZoneId::Hand)
            | Some(ZoneId::Deck)
            | Some(ZoneId::LiveCardZone)
            | Some(ZoneId::Energy)
            | Some(ZoneId::EnergyZone)
            | Some(ZoneId::SuccessLiveZone) => {
                if target == "either" || target == "both" {
                    let p1 = self.count_zone_filtered(condition, hc, group_names, activating_id, 
                        util::zone_cards(&self.game_state.player1, location),
                        card_type,
                    );
                    let p2 = self.count_zone_filtered(condition, hc, group_names, activating_id, 
                        util::zone_cards(&self.game_state.player2, location),
                        card_type,
                    );
                    if target == "either" {
                        p1.max(p2)
                    } else {
                        p1 + p2
                    }
                } else if ZoneId::from_str(location) == Some(ZoneId::SuccessLiveZone) {
                    // Counting weights are applied inside `count_filtered` above, so
                    // this is the plain path. Kept explicit so the success live zone
                    // is visibly covered: it is the zone 「このカードは2枚として扱う」
                    // applies in.
                    self.count_zone_filtered(condition, hc, group_names, activating_id, util::zone_cards(player, location), card_type)
                } else {
                    self.count_zone_filtered(condition, hc, group_names, activating_id, util::zone_cards(player, location), card_type)
                }
            }
            Some(ZoneId::UnderMember) => {
                // Cards under a specific member (このメンバーの下). Find the
                // activating card's stage position and count its under_cards.
                if let Some(cid) = self.activating_card_id {
                    let pos = player.stage.stage.iter().position(|&id| id == cid);
                    if let Some(idx) = pos {
                        self.count_zone_filtered(condition, hc, group_names, activating_id, &player.stage.under_cards[idx], card_type)
                    } else {
                        0
                    }
                } else {
                    // Fallback: count under_cards across all positions.
                    // Three 3-slot under-card lists (rules 4.5.2), so a
                    // SmallVec covers the whole fallback without a heap
                    // allocation.
                    let all_under: SmallVec<[i16; 12]> = player
                        .stage
                        .under_cards
                        .iter()
                        .flat_map(|sv| sv.iter())
                        .copied()
                        .collect();
                    self.count_zone_filtered(condition, hc, group_names, activating_id, &all_under, card_type)
                }
            }
            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                // State-based: count all cards in the zone. Movement-scoped
                // counts (手札から…置かれた) use source=preceding_moved and
                // never reach this arm (resolved earlier via
                // resolve_moved_cards_source).
                self.count_zone_filtered(condition, hc, group_names, activating_id, &player.waitroom.cards, card_type)
            }
            None | Some(_) => {
                // Unlisted/unstated location: the arms below substitute a
                // default zone (waitroom/stage/energy). Permanent trace so
                // the substitution is visible in debug captures instead of
                // silently counting a different zone than printed.
                log::debug!(
                    "[CARD_COUNT_ZONE] unhandled location '{location}' card_type={card_type} — substituting default zone count"
                );
                match card_type {
                "live_card" => {
                    if is_both {
                        self.count_zone_filtered(condition, hc, group_names, activating_id, &player.waitroom.cards, card_type)
                            + self.try_resolve_condition_player("opponent").map_or(0, |opp| {
                                self.count_zone_filtered(condition, hc, group_names, activating_id, &opp.waitroom.cards, card_type)
                            })
                    } else {
                        self.count_zone_filtered(condition, hc, group_names, activating_id, &player.waitroom.cards, card_type)
                    }
                }
                "member_card" => {
                    if condition.get_aggregate() == Some("total") {
                        let self_blade = player.stage.total_blades(
                            card_db,
                            &self.game_state.mods.blade_modifiers,
                            &self.game_state.mods.orientation_modifiers,
                            true,
                        );
                        if is_both {
                            (self_blade
                                + self.try_resolve_condition_player("opponent").map_or(
                                    0,
                                    |opp| {
                                        opp.stage.total_blades(
                                            card_db,
                                            &self.game_state.mods.blade_modifiers,
                                            &self.game_state.mods.orientation_modifiers,
                                            true,
                                        )
                                    },
                                )) as usize
                        } else {
                            self_blade as usize
                        }
                    } else {
                        // Two 3-slot stages at most (is_both), so a
                        // SmallVec covers the combined walk without a
                        // heap allocation.
                        let stage_slots: SmallVec<[i16; 6]> = if is_both {
                            let mut combined: SmallVec<[i16; 6]> =
                                player.stage.stage.iter().copied().collect();
                            if let Some(opp) = self.try_resolve_condition_player("opponent") {
                                combined.extend_from_slice(&opp.stage.stage);
                            }
                            combined
                        } else {
                            player.stage.stage.iter().copied().collect()
                        };
                        let mut stage_count = stage_slots
                            .iter()
                            .filter(|&&id| {
                                if id == -1 {
                                    return false;
                                }
                                if !hc.is_empty()
                                    && !crate::ability::util::card_matches_heart_colors(
                                        card_db, id, hc,
                                    )
                                {
                                    return false;
                                }
                                if let Some(ref state) = condition.get_state() {
                                    let state_ok = util::orientation_matches_state(
                                        self.game_state.mods.get_orientation_modifier(id),
                                        state.as_str(),
                                    );
                                    if !state_ok {
                                        return false;
                                    }
                                }
                                true
                            })
                            .count();
                        if exclude_self {
                            if let Some(cid) = activating_id {
                                if player.stage.stage.contains(&cid) {
                                    stage_count = stage_count.saturating_sub(1);
                                }
                            }
                        }
                        stage_count
                    }
                }
                "energy_card" => {
                    if is_both {
                        player.energy_zone.cards.len()
                            + self
                                .try_resolve_condition_player("opponent")
                                .map_or(0, |opp| opp.energy_zone.cards.len())
                    } else {
                        player.energy_zone.cards.len()
                    }
                }
                _ => 0,
                }
            }
        }
        .u8_count();
        actual
    }

    /// `ZoneId::Stage` arm of `resolve_zone_card_count`, extracted verbatim
    /// (A12/D101): stage pool assembly (both/state/baton/exclude-self
    /// filters), then distinct-cost / types / filtered counting.
    #[allow(clippy::too_many_arguments)]
    fn resolve_stage_card_count(
        &self,
        condition: &Condition,
        hc: &[String],
        is_both: bool,
        player: &crate::player::Player,
        card_type: &str,
        group_names: Option<&[String]>,
        exclude_self: bool,
        activating_id: Option<i16>,
    ) -> usize {
        let stage_cards: SmallVec<[i16; 6]> = if is_both {
            let mut combined: SmallVec<[i16; 6]> =
                player.stage.stage.iter().copied().collect();
            if let Some(opp) = self.try_resolve_condition_player("opponent") {
                combined.extend_from_slice(&opp.stage.stage);
            }
            combined
        } else {
            player.stage.stage.iter().copied().collect()
        };
        // Filter by state (wait/active) if specified
        let stage_cards: SmallVec<[i16; 6]> = if let Some(ref state) = condition.get_state()
        {
            stage_cards
                .into_iter()
                .filter(|&cid| {
                    if cid == -1 {
                        return false;
                    }
                    util::orientation_matches_state(
                        self.game_state.mods.get_orientation_modifier(cid),
                        state.as_str(),
                    )
                })
                .collect()
        } else {
            stage_cards
        };
        // Baton touch filter: when baton_touch_trigger is set on a
        // card_count_condition with location=stage, only count cards
        // that arrived via baton touch this turn.
        let stage_cards: SmallVec<[i16; 6]> =
            if condition.get_baton_touch_trigger().unwrap_or(false) {
                let player_id = player.id.as_str();
                let bt_ids = &self.game_state.baton_touch_arriving_card_ids;
                // Also gate on per-player baton touch count
                if let Some(min_count) = condition.get_min_baton_touch_count() {
                    if self.game_state.get_baton_touch_count(player_id) < min_count {
                        SmallVec::new()
                    } else {
                        stage_cards
                            .into_iter()
                            .filter(|cid| bt_ids.contains(cid))
                            .collect()
                    }
                } else {
                    stage_cards
                        .into_iter()
                        .filter(|cid| bt_ids.contains(cid))
                        .collect()
                }
            } else {
                stage_cards
            };
        // Exclude the activating card itself (このメンバー以外).
        // Without this, a lone Wien counts herself and
        // "このメンバー以外のメンバーが1人以上いる" passes with 0 others.
        let stage_cards: SmallVec<[i16; 6]> = if exclude_self {
            stage_cards
                .into_iter()
                .filter(|&cid| Some(cid) != activating_id)
                .collect()
        } else {
            stage_cards
        };
        let is_distinct_cost = condition.get_distinct().is_some_and(
            |d| matches!(d, crate::core::card::DistinctInfo::String(s) if s == "cost"),
        );
        if is_distinct_cost {
            self.count_distinct_cost(
                &stage_cards,
                if card_type.is_empty() {
                    None
                } else {
                    Some(card_type)
                },
            )
        } else if condition.get_unit() == Some("types") {
            let required_colors: Vec<crate::card::HeartColor> = hc
                .iter()
                .map(|s| crate::card::parse_heart_color(s))
                .collect();
            let is_blade = condition.get_heart_source() == Some("blade");
            self.count_distinct_heart_types(
                &stage_cards,
                &required_colors,
                is_blade,
                None,
                None,
            )
        } else {
            self.count_zone_filtered(condition, hc, group_names, activating_id, &stage_cards, card_type)
        }
    }

    pub(crate) fn evaluate_card_count_condition(&self, condition: &Condition) -> bool {
        if let Some(v) = self.evaluate_check_self_condition(condition) {
            return v;
        }
        let card_type = condition
            .get_card_type()
            .map(|ct| ct.as_str())
            .unwrap_or("");
        let target = self.resolve_target_for_scope(condition);
        let is_both = target == "both";
        let count = condition.get_count().unwrap_or(1);
        let player = self.try_resolve_condition_player(target);
        let card_db = &self.game_state.card_database;

        // Per-turn activation history: count the members switched OUT of wait this
        // turn, not the members currently in wait.
        // PL!-pb2-040-L. Without this the clause degenerated to "some member is in
        // wait", which is a different set and made the reduction unconditional.
        if condition.get_activated_this_turn() == Some(true) {
            let group_names = condition.get_group_names();
            let n = self
                .game_state
                .cards_activated_this_turn
                .iter()
                .copied()
                .filter(|cid| {
                    card_db.get_card(*cid).is_some_and(|card| {
                        if card_type == "member_card" && !card.is_member() {
                            return false;
                        }
                        group_names.is_none_or(|gs| {
                            gs.is_empty()
                                || gs.iter().any(|g| {
                                    crate::ability::util::card_matches_group_str(
                                        card_db,
                                        *cid,
                                        Some(g),
                                    )
                                })
                        })
                    })
                })
                .count();
            return n >= count as usize;
        }

        let location = condition.get_location().unwrap_or("");
        let group_names_owned: Option<Vec<String>> =
            condition.get_group_names().map(|g| g.to_vec()).or_else(|| {
                if condition.get_group_reference() == Some("same_group_name") {
                    self.activating_card_id
                        .and_then(|cid| self.game_state.card_database.get_card(cid))
                        .map(|c| c.group.to_string())
                        .map(|g| vec![g])
                } else {
                    None
                }
            });
        let group_names: Option<&[String]> = group_names_owned.as_deref();
        let hc: &[String] = condition.get_heart_colors().unwrap_or(&[]);

        // Cross-position pair requirement (e.g. bp6-009-R: 「右サイドエリアと
        // 左サイドエリアに、元々のブレードの数が2つのメンバーがいるかぎり」):
        // when position AND position_compare are both set, EACH named area
        // must hold a member matching the per-card filters (blade limit etc.).
        if let (Some(pos), Some(pos_cmp)) = (
            condition.get_position().and_then(|p| p.get_position()),
            condition.get_position_compare(),
        ) {
            return player.is_some_and(|p| {
                [pos, pos_cmp].iter().all(|slot| {
                    util::card_at_position(p, slot)
                        .map(|cid| {
                            card_db.get_card(cid).is_some_and(|c| {
                                c.is_member()
                                    && condition
                                        .get_blade_limit()
                                        .map(|lim| c.blade == lim)
                                        .unwrap_or(true)
                            })
                        })
                        .unwrap_or(false)
                })
            });
        }

        // Early-out for aggregate total (sum heart colors, not count cards)
        let stage_types = condition.get_unit() == Some("types")
            && ZoneId::from_str(location) == Some(ZoneId::Stage);
        log::debug!(
            "[AGGREGATE_DISPATCH] location={} unit={:?} stage_types={} aggregate={:?}",
            location,
            condition.get_unit(),
            stage_types,
            condition.get_aggregate()
        );
        if !stage_types {
            if let Some(res) =
                player.and_then(|p| self.check_aggregate_total(condition, p, location))
            {
                return res;
            }
        }

        let is_old_movement = condition
            .get_source()
            .is_some_and(super::is_moved_source);
        let is_new_movement = !condition
            .get_source()
            .is_some_and(super::is_moved_source)
            && condition.get_destination().is_some();

        if is_old_movement || is_new_movement {
            return self.resolve_moved_cards_source(
                condition,
                is_new_movement,
                card_type,
                hc,
                count,
            );
        }

        // 「自分のステージにエネルギーカードが下にあるメンバーがいる場合」
// (PL!N-bp5-013-N 上原歩夢) — the counted set is MEMBERS, and each one is kept only
// if the named card sits beneath it. Overriding `actual` here rather than adding a
// dispatch arm means the clause reuses the ordinary operator/threshold comparison
// below, so 「〜がいる」 is `>= 1` and a future 「N人以上」 needs no second path.
//
// This cannot be expressed as a `Location`, and the reason is worth keeping: `under_member`
// resolves to the ACTIVATING card's under-cards (「このメンバーの下」 — 中須かすみ
// `PL!N-pb1-002-P＋`), while this clause is existential over EVERY member on the stage.
let actual = if condition.get_member_has_resource_under() == Some(true) {
            let card_db = &self.game_state.card_database;
            // `resource_type` names the resource; the under-cards are real cards, so map
            // it to the card type they are. Only `energy` reaches here today, and an
            // unknown token falls back to energy_card rather than counting any card.
            let want_card_type = match condition.get_resource_type().unwrap_or("energy") {
                "live_card" => "live_card",
                _ => "energy_card",
            };
            let Some(p) = player else {
                return false;
            };
            let n = p
                .stage
                .stage
                .iter()
                .enumerate()
                .filter(|&(_, &id)| id != -1)
                .filter(|&(idx, _)| {
                    p.stage.under_cards[idx]
                        .iter()
                        .any(|&cid| util::card_matches_type(card_db, cid, Some(want_card_type)))
                })
                .count();
            let n = u8::try_from(n).unwrap_or(u8::MAX);
            log::debug!(
                "[UNDER_MEMBER_EXISTS] location={:?} want={} members_with_under={} threshold={}",
                location,
                want_card_type,
                n,
                count
            );
            n
        } else if location.is_empty()
            && matches!(
                condition.get_resource_type(),
                Some("hand_count") | Some("energy")
            )
        {
            // Both-sum resource counts (「自分と相手の手札/エネルギーの
            // 合計」PL!S-pb2-040-L) carry no zone: route through
            // get_count_for_condition, which owns the hand_count/energy
            // both-sum arms. The zone switch would read location ""
            // as a flat 0.
            let n = self.get_count_for_condition(condition);
            log::debug!(
                "[CARD_COUNT_RESOURCE] resource_type={:?} both_total={} target={}",
                condition.get_resource_type(),
                n,
                target
            );
            n
        } else {
            let Some(p) = player else {
                return false;
            };
            self.resolve_zone_card_count(condition, location, hc, is_both, p, card_type, group_names)
        };
        if let Some(verdict) =
            self.evaluate_card_count_comparison_target(condition, actual, count, target, location)
        {
            return verdict;
        }
        // Operator ownership: when original_value=true WITHOUT a blade_limit,
        // the condition operator belongs to the PER-CARD heart comparison
        // applied inside resolve_zone_card_count's filter chain
        // (「元々持つハートの数より多い数のハートを持つメンバー」). Reusing it
        // for the outer member-count would demand N+1 boosted members instead
        // of N. The outer clause (「メンバーがいる/N人以上」) is a plain
        // existence/count threshold -> >=.
        let count_op = predicates::member_count_operator(condition, count);
        let mut passed = compare_counts(count_op, actual, count);
        // Same-name constraint: if set, ensure at least 2 counted cards share a name
        if passed && condition.get_same_name().unwrap_or(false) {
            let stage_cards: SmallVec<[i16; 6]> = if is_both {
                let mut combined: SmallVec<[i16; 6]> = player
                    .map_or_else(SmallVec::new, |p| p.stage.stage.iter().copied().collect());
                if let Some(opp) = self.try_resolve_condition_player("opponent") {
                    combined.extend_from_slice(&opp.stage.stage);
                }
                combined
            } else {
                player.map_or_else(SmallVec::new, |p| p.stage.stage.iter().copied().collect())
            };
            // Apply state filter for same-name check if specified
            let stage_cards: SmallVec<[i16; 6]> = if let Some(ref state) = condition.get_state() {
                stage_cards
                    .into_iter()
                    .filter(|&cid| {
                        if cid == -1 {
                            return false;
                        }
                        util::orientation_matches_state(
                            self.game_state.mods.get_orientation_modifier(cid),
                            state.as_str(),
                        )
                    })
                    .collect()
            } else {
                stage_cards
            };
            // Duplicate-name check without a HashMap: at most 6 stage cards ×
            // 3 constituent names = 18 probes, so a SmallVec plus a linear
            // scan beats one HashMap allocation and a SipHash per name on
            // every evaluation of a name-distinct condition. Keys are `&str`
            // into the database — no per-name clone on this scan.
            let mut seen: SmallVec<[&str; 18]> = SmallVec::new();
            let mut duplicate = false;
            'cards: for &cid in &stage_cards {
                if cid == -1 {
                    continue;
                }
                // Multi-name cards (e.g. "A&B&C") contribute each constituent
                // name — two cards share a name if any constituent overlaps.
                // `card_name_parts` is the iterator form: collecting the parts
                // into a Vec first was pure waste on this per-card loop.
                for name in card_db.card_name_parts(cid) {
                    if seen.contains(&name) {
                        duplicate = true;
                        break 'cards;
                    }
                    seen.push(name);
                }
            }
            passed = duplicate;
        }
        log::debug!(
            "[CARD_COUNT_VERDICT] location={} actual={} count={} op={:?} passed={} card_property={:?}",
            location,
            actual,
            count,
            count_op,
            passed,
            condition.get_card_property()
        );
        let mut dbg = AbDebug::new();
        dbg.condition(condition, actual, count, passed);
        // One line that answers "why did the gate fire / not fire" without a
        // debugger: the zone count, the printed threshold, the operator, the verdict.
        log::debug!(
            "[CARD_COUNT_COND] location={} card_type={} actual={} op={} threshold={} passed={}",
            location,
            card_type,
            actual,
            count_op.unwrap_or("?"),
            count,
            passed
        );
        // Gate the format: `push_cond_verdict` throws the string away when
        // debug is off, and card-count conditions are evaluated on the trigger
        // scan, so the unconditional `format!` was a dead allocation per check.
        #[cfg(not(feature = "no_std"))]
        if crate::ability::log::debug_enabled() {
            super::push_cond_verdict(condition, &format!("{}枚", actual), passed, vec![]);
        }
        passed
    }

    /// Comparison-target arms of `evaluate_card_count_condition`,
    /// extracted verbatim (A12/D102): `Some(v)` = the dispatcher returns
    /// `v`, `None` = fall through to the plain threshold comparison.
    fn evaluate_card_count_comparison_target(
        &self,
        condition: &Condition,
        actual: u8,
        count: u8,
        target: &str,
        location: &str,
    ) -> Option<bool> {
        // Comparison target (e.g. "自分のエネルギーが相手より2枚以上多い"):
        // self is `count` more than the opponent → self_count >= opp_count + count.
        // When comparison_target is opponent, the effective comparison is the
        // DIFFERENCE between self and opponent, not a fixed threshold.
        if condition.get_comparison_target() == Some(ComparisonTarget::Opponent) {
            let opp_count = self.get_count_for_target(condition, "opponent");
            let threshold = opp_count.saturating_add(count);
            let op = condition
                .get_operator()
                .unwrap_or(if count == 0 { "==" } else { ">=" });
            log::debug!(
                "[CARD_COUNT_OPPONENT] self={} opp={} count={} threshold={} op={}",
                actual,
                opp_count,
                count,
                threshold,
                op
            );
            return Some(compare_counts(Some(op), actual, threshold));
        }
        // 「相手の手札の枚数が自分の手札枚数より2以上多い場合」 (PL!S-pb1-001-R)
        // targets the OPPONENT but compares against SELF. The block above
        // only covers the reverse orientation (`target=self,
        // comparison_target=opponent`); without this arm the clause fell
        // through to the plain `actual >= count` path and evaluated
        // `opp_hand >= 2`, ignoring the printed gap against the own hand.
        // The threshold is self_count + count, so an empty own hand can
        // never satisfy the comparison.
        //
        // Gated on the two seats actually differing: the parser also emits
        // `target=self, comparison_target=self` for same-seat clauses
        // (上原歩夢 「エールにより公開された自分のカードが持つブレードハートに
        // …3種類以上ある場合」), where the gap is the count itself and the
        // plain threshold below is the printed rule.
        let seats_differ = match (target, condition.get_comparison_target()) {
            ("self", Some(ComparisonTarget::Opponent))
            | ("opponent", Some(ComparisonTarget::Self_)) => true,
            _ => false,
        };
        if seats_differ && condition.get_comparison_target() == Some(ComparisonTarget::Self_) {
            // The RIGHT-hand side is the seat that OWNS the activating card
            // (千歌 PL!S-pb1-001-R 「相手の手札の枚数が自分の手札枚数より2以上
            // 多い場合」), counted in the condition's own zone. On a 登場
            // trigger the card has already left that hand, so the count is
            // hand-after-play, not hand-before-play — which is exactly what
            // the printed rule measures at resolution time.
            //
            // Not `resolve_condition_player("self")`: that path can collapse
            // to the same seat as `target` (opponent) when the activating
            // card is not on a stage the resolver can see, so both sides of
            // the comparison would count one hand and a printed gap of 2
            // would pass at a gap of 0.
            let own_player = self
                .activating_card_id
                .and_then(|cid| self.game_state.owner_of_card(cid));
            let own_count = match (own_player, ZoneId::from_str(location)) {
                (Some(p), Some(ZoneId::Hand)) => p.hand.cards.len().u8_count(),
                (Some(p), Some(ZoneId::Discard)) | (Some(p), Some(ZoneId::Waitroom)) => {
                    p.waitroom.cards.len().u8_count()
                }
                // Real cards, not slots: `Stage::stage` is a fixed
                // three-slot array, so `.len()` answered 3 for an empty
                // stage (the `actual` side filters empty slots out).
                (Some(p), Some(ZoneId::Stage)) => {
                    p.stage.stage.iter().filter(|&&id| id != -1).count().u8_count()
                }
                (Some(p), Some(ZoneId::Energy) | Some(ZoneId::EnergyZone)) => {
                    p.energy_zone.cards.len().u8_count()
                }
                (Some(p), Some(ZoneId::LiveCardZone)) => p.live_card_zone.cards.len().u8_count(),
                (Some(p), Some(ZoneId::SuccessLiveZone)) => {
                    p.success_live_card_zone.cards.len().u8_count()
                }
                _ => {
                    // Fail closed (D40): an unresolvable own seat (the
                    // activating card sits in a zone `owner_of_card`
                    // does not scan) or an unknown zone must not
                    // silently become own_count = 0, which passed the
                    // printed gap at gap 0. The pre-D40 `_ => 0` did
                    // exactly that.
                    log::warn!(
                        "[CARD_COUNT_SELF] own seat/zone unresolvable (activating={:?} location={}) — failing closed",
                        self.activating_card_id,
                        location
                    );
                    return Some(false);
                }
            };
            let threshold = own_count.saturating_add(count);
            let op = condition
                .get_operator()
                .unwrap_or(if count == 0 { "==" } else { ">=" });
            log::debug!(
                "[CARD_COUNT_SELF] self={} own={} count={} threshold={} op={}",
                actual,
                own_count,
                count,
                threshold,
                op
            );
            return Some(compare_counts(Some(op), actual, threshold));
        }
        None
    }

    pub(crate) fn evaluate_card_blade_condition(&self, condition: &Condition) -> bool {
        let count = condition.get_count().unwrap_or(1);
        let operator = condition.get_operator();
        let source = condition.get_source().unwrap_or("selected_cards");
        let mut cards: &[i16] = match source {
            "selected_cards" => self.selected_card_ids,
            "preceding_moved" => self.moved_cards,
            _ => self.selected_card_ids,
        };
        // 「このメンバーが持つブレードの数がN以上」 is a SELF-referential reading:
        // the subject is the member whose ability is resolving, not a card the
        // player picked. An auto-triggered ability (ライブ開始時, 自動, …) never
        // runs a selection prompt, so `selected_cards` is empty and the
        // condition had no subject at all — it returned false unconditionally,
        // making every 「このメンバーが持つ〜」 gate dead in a real game.
        //
        // The parser routes that wording here with `source: selected_cards`, so
        // the empty selection IS the self-reference. Fall back to the activating
        // card. A genuinely selection-scoped condition ("選んだカードの〜") is
        // unaffected: its selection is non-empty by the time it is evaluated.
        let owned;
        if cards.is_empty() {
            match self.activating_card_id {
                Some(cid) => {
                    owned = [cid];
                    cards = &owned;
                }
                None => return false,
            }
        }
        let card_db = &self.game_state.card_database;
        // A2: unified effective_blade
        let mut total_blades = 0i32;
        for &cid in cards {
            let entry = self
                .game_state
                .mods
                .blade_modifiers
                .get(&cid)
                .copied()
                .unwrap_or_default();
            total_blades +=
                crate::core::stats_pipeline::effective_blade(card_db, cid, entry) as i32;
            log::debug!(
                "[BLADE_PIPELINE] evaluate_card_blade card={} entry={:?} effective={}",
                cid,
                entry,
                crate::core::stats_pipeline::effective_blade(card_db, cid, entry)
            );
        }
        let names: String = cards
            .iter()
            .map(|&cid| {
                card_db
                    .get_card(cid)
                    .map(|c| c.name.as_ref())
                    .unwrap_or("?")
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(", ");
        let op_display = operator.unwrap_or(">=");
        log::debug!(
            "▶ Condition blade {} {} on [{}] → {} {} {} → {}",
            op_display,
            count,
            names,
            total_blades,
            op_display,
            count,
            if util::compare_counts(operator, crate::constants::saturate_u8(total_blades), count) {
                "PASS"
            } else {
                "FAIL"
            }
        );
        util::compare_counts(operator, crate::constants::saturate_u8(total_blades), count)
    }

    #[allow(clippy::too_many_arguments)]
pub(crate) fn card_matches_count_filters(
        &self,
        card_id: i16,
        card_type_filter: Option<&str>,
        group_names: Option<&[String]>,
        heart_colors: &[String],
        cost_limit: Option<u8>,
        cost_limit_operator: Option<&str>,
        respect_original_value: bool,
        condition: &Condition,
    ) -> bool {
        // Delegate to the canonical CardFilter from util.rs to avoid
        // maintaining two parallel filtering implementations.
        //
        // ver.1.09: start from the condition's OWN filter. The old literal
        // construction dropped `characters`, `exclude_characters`,
        // `exclude_group_names` and `card_names`, even though
        // `evaluate_state_condition`'s `has_filter` counts `characters` as a
        // filter. So 「自分のステージにいるウェイト状態の「南 ことり」」
        // (PL!-bp8-020-L) and 「アクティブ状態の「桂城 泉」がいるかぎり」
        // (PL!HS-bp8-007-P) matched ANY waited/active member — the printed
        // character needle never rejected anything.
        let mut filter = condition.filter_subset();
        // The explicit arguments stay authoritative (they are what the caller
        // resolved for this count), so they override the condition copy —
        // including clearing `cost_operator` when the caller passed None.
        filter.card_type = card_type_filter;
        filter.group = group_names.and_then(|g| g.first().map(|s| s.as_str()));
        filter.heart_colors = heart_colors;
        filter.cost_limit = cost_limit;
        filter.cost_operator = cost_limit_operator;

        let card_db = &self.game_state.card_database;
        if !filter.matches_with_mods(card_db, card_id, true, Some(&self.game_state.mods)) {
            return false;
        }
        self.matches_original_value_filters(condition, card_id, respect_original_value)
    }

    #[allow(clippy::too_many_arguments)]
    /// The cards in `cards` that pass the condition's filters, in one
    /// pass. Callers that also need WHICH cards matched (the
    /// `count_as_multiple` weight pass in `resolve_zone_card_count`)
    /// call this directly instead of re-running the whole filter per
    /// card to re-derive membership the count already computed.
    pub(crate) fn matching_card_ids(
        &self,
        cards: &[i16],
        card_type_filter: Option<&str>,
        group_names: Option<&[String]>,
        heart_colors: &[String],
        cost_limit: Option<u8>,
        cost_limit_operator: Option<&str>,
        exclude_self: Option<i16>,
        respect_original_value: bool,
        condition: &Condition,
    ) -> SmallVec<[i16; 4]> {
        // Build a single CardFilter and use its .matches() — avoids re-parsing
        // the filter fields for every card in the slice. Base it on the
        // condition's own filter (filter_subset → the single CardFilter builder)
        // so characters/heart_colors/etc. are never silently dropped.
        let mut filter = condition.filter_subset();
        if let Some(ct) = card_type_filter {
            filter.card_type = Some(ct);
        }
        if let Some(gn) = group_names {
            filter.group = gn.first().map(|s| s.as_str());
        }
        if !heart_colors.is_empty() {
            filter.heart_colors = heart_colors;
        }
        if let Some(cl) = cost_limit {
            filter.cost_limit = Some(cl);
        }
        if let Some(co) = cost_limit_operator {
            filter.cost_operator = Some(co);
        }
        if let Some(ex) = exclude_self {
            filter.exclude_self = Some(ex);
        }
        // card_property + negation live on the Condition variant (not in the
        // flat EffectFilter that filter_subset reads), so re-apply them here.
        let card_property = condition.get_card_property();
        if card_property != Some(CardProperty::HasAllBlade) {
            if let Some(cp) = &card_property {
                filter.card_property = Some(cp.as_str());
                filter.negation = condition.get_negation().unwrap_or(false);
            }
        }
        let card_db = &self.game_state.card_database;
        let blade_type_override = if condition.get_location() == Some("revealed_cards") {
            let target = condition.get_target().unwrap_or("self");
            self.try_resolve_condition_player(target).and_then(|player| {
                crate::turn::live::blade_type_override_for_stage(
                    &player.stage.stage,
                    &self.game_state.mods.blade_type_modifiers,
                )
            })
        } else {
            None
        };
        let mut matching = SmallVec::new();
        for &card_id in cards {
            if !filter.matches_with_mods(card_db, card_id, true, Some(&self.game_state.mods)) {
                continue;
            }
            if card_property == Some(CardProperty::HasAllBlade) {
                let effective_override = self
                    .game_state
                    .mods
                    .blade_type_modifiers
                    .get(&card_id)
                    .copied()
                    .or(blade_type_override);
                let has_effective_all = card_db
                    .get_card(card_id)
                    .is_some_and(|card| card.has_all_blade())
                    && !matches!(
                        effective_override,
                        Some(
                            BladeColor::Peach
                                | BladeColor::Red
                                | BladeColor::Yellow
                                | BladeColor::Green
                                | BladeColor::Blue
                                | BladeColor::Purple
                        )
                    );
                let negated = condition.get_negation().unwrap_or(false);
                let property_name = card_property
                    .map(|property| property.as_str().to_owned())
                    .unwrap_or_else(|| "<none>".into());
                log::debug!(
                    "[CARD_COUNT_PROPERTY] card={} property={} override={:?} effective_all={} negated={}",
                    card_id,
                    property_name,
                    blade_type_override,
                    has_effective_all,
                    negated
                );
                if has_effective_all == negated {
                    continue;
                }
            }
            if !self.matches_original_value_filters(condition, card_id, respect_original_value) {
                continue;
            }
            matching.push(card_id);
        }
        if card_property.is_some() {
            log::debug!(
                "[CARD_COUNT_MATCH] property={:?} input={:?} matched={:?}",
                card_property,
                cards,
                matching
            );
        }
        matching
    }

    /// Count distinct names/costs/groups among cards matching the condition's filters.
    pub(crate) fn count_distinct_in_cards(
        &self,
        cards: &[i16],
        condition: &Condition,
        card_type: Option<&str>,
        group_names: Option<&[String]>,
    ) -> u8 {
        let card_db = &self.game_state.card_database;
        // Collect matching cards first. The character whitelist is part of the
        // condition's filter and must be honoured here too: a
        // 「「A」、「B」、「C」のうち、名前の異なるメンバーが2人以上」 gate that
        // counted ANY distinct-named member passed with one named member plus an
        // unrelated one (PL!SP-bp2-025-L, measured: actual=2 for Kanon + a μ's
        // filler).
        let characters = condition.get_characters();
        let matching: Vec<i16> = cards
            .iter()
            .filter(|&&cid| {
                cid != -1
                    && card_type.is_none_or(|ct| util::card_matches_type(card_db, cid, Some(ct)))
                    && group_names.is_none_or(|gn| {
                        gn.iter()
                            .any(|g| util::card_matches_group_str(card_db, cid, Some(g.as_str())))
                    })
                    && util::card_matches_characters(card_db, cid, characters)
            })
            .copied()
            .collect();
        let distinct_type = match condition.get_distinct() {
            Some(crate::core::card::DistinctInfo::String(s)) => s.as_str(),
            _ if condition.get_group_reference() == Some("different_group_names") => "group_name",
            _ => "card_name",
        };
        match distinct_type {
            "cost" => self.count_distinct_cost(&matching, None).u8_count(),
            "group_name" => util::max_distinct_group_names(card_db, &matching, group_names).u8_count(),
            _ => {
                let name_sets: SmallVec<[SmallVec<[&str; 4]>; 4]> = matching
                    .iter()
                    .map(|&cid| card_db.card_name_parts(cid).collect())
                    .collect();
                util::max_distinct_names(&name_sets).distinct.u8_count()
            }
        }
    }

    pub(crate) fn sum_group_hearts_in_stage(
        &self,
        player: &crate::player::Player,
        group_name: Option<&str>,
    ) -> u8 {
        let card_db = &self.game_state.card_database;
        player
            .stage
            .stage
            .iter()
            .filter(|&&id| {
                id != -1 && crate::ability::util::card_matches_group_str(card_db, id, group_name)
            })
            .filter_map(|&id| card_db.get_card(id))
            .map(|card| {
                card.base_heart
                    .as_ref()
                    .map(|bh| bh.hearts.values_sum())
                    .unwrap_or(0)
            })
            .sum()
    }

    pub(crate) fn count_group_cards_in_cards(
        &self,
        cards: &[i16],
        group_names: Option<&[String]>,
        card_type: Option<&str>,
        exclude_characters: Option<&[String]>,
    ) -> u8 {
        let card_db = &self.game_state.card_database;
        let group_name = group_names.and_then(|g| g.first().map(|s| s.as_str()));
        let count = cards
            .iter()
            .filter(|&&card_id| {
                if card_id == -1 {
                    return false;
                }
                if !crate::ability::util::card_matches_group_str(card_db, card_id, group_name) {
                    return false;
                }
                if let Some(ct) = card_type {
                    if !crate::ability::util::card_matches_type(card_db, card_id, Some(ct)) {
                        return false;
                    }
                }
                if let Some(exc) = exclude_characters {
                    if let Some(card) = card_db.get_card(card_id) {
                        if exc.iter().any(|e| {
                            card.name_key.contains(e.as_str())
                                || card.card_no.contains(e.as_str())
                        }) {
                            log::debug!(
                                "[COUNT_EXCLUDE] excluding card {} (name={})",
                                card_id,
                                card.name
                            );
                            return false;
                        }
                    }
                }
                true
            })
            .count()
            .u8_count();
        log::debug!(
            "[COUNT_GROUP] zone_count={} group={:?} ct={:?} exc={:?} total={}",
            cards.len(),
            group_name,
            card_type,
            exclude_characters,
            count
        );
        count
    }

    pub(crate) fn count_for_player_target(
        &self,
        player: &crate::player::Player,
        location: &str,
        comparison_type: Option<&str>,
    ) -> u8 {
        let zone = ZoneId::from_str(location);
        match comparison_type {
            Some("score") => {
                let is_live_zone = zone.is_none_or(|z| {
                    matches!(z, ZoneId::LiveCardZone | ZoneId::SuccessLiveZone)
                });

                if is_live_zone {
                    let cheer_blade = self.game_state.cheer_count_by_id(&player.id);
                    let constant_bonus = self.game_state.score_bonus_by_id(&player.id);

                    let score_flat: HashMap<i16, i16> = self
                        .game_state
                        .mods
                        .score_modifiers
                        .iter()
                        .map(|(&k, e)| (k, e.total()))
                        .collect();

                    let live_score = player.live_card_zone.calculate_live_score(
                        &self.game_state.card_database,
                        0,
                        player.stage_hearts.as_ref(),
                        Some(&self.game_state.mods.need_heart_modifiers),
                        Some(&score_flat),
                        0,
                    );

                    let success_score = {
                        let mut total = 0u8;
                        for &card_id in player.success_live_card_zone.cards.iter() {
                            if let Some(card) = self.game_state.card_database.get_card(card_id) {
                                let modifier = score_flat.get(&card_id).copied().unwrap_or(0);
                                total = total.saturating_add(crate::constants::effective_stat(
                                    card.get_score(),
                                    modifier,
                                ));
                            }
                        }
                        total
                    };

                    return match zone {
                        Some(ZoneId::LiveCardZone) => player.live_card_zone.calculate_live_score(
                            &self.game_state.card_database,
                            cheer_blade,
                            player.stage_hearts.as_ref(),
                            Some(&self.game_state.mods.need_heart_modifiers),
                            Some(&score_flat),
                            constant_bonus,
                        ),
                        Some(ZoneId::SuccessLiveZone) => {
                            // ver.1.09 / PL!-bp8-013-N: while the owner's 常時
                            // reference bonus is active AND their success zone
                            // holds at least one card, the referenced total is
                            // +2 (「自分の成功ライブカード置き場にカードがある
                            // かぎり、その合計の値を＋２する」).
                            let ref_bonus = if player.success_live_card_zone.cards.is_empty() {
                                0u8
                            } else {
                                crate::constants::saturate_u8(if player.id
                                    == self.game_state.player1.id
                                {
                                    self.game_state.mods.p1_success_zone_score_ref_bonus
                                } else {
                                    self.game_state.mods.p2_success_zone_score_ref_bonus
                                } as i32)
                            };
                            success_score.saturating_add(ref_bonus)
                        }
                        None => {
                            live_score
                                + success_score
                                + cheer_blade
                                + crate::constants::saturate_u8(constant_bonus as i32)
                        }
                        _ => 0,
                    };
                }

                let mut total_score = 0;
                let cards: Vec<i16> = match ZoneId::from_str(location) {
                    Some(ZoneId::SuccessLiveZone) => player.success_live_card_zone.cards.to_vec(),
                    Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
                    None => player
                        .success_live_card_zone
                        .cards
                        .iter()
                        .chain(player.live_card_zone.cards.iter())
                        .copied()
                        .collect::<Vec<i16>>(),
                    _ => Vec::new(),
                };
                for card_id in &cards {
                    if let Some(card) = self.game_state.card_database.get_card(*card_id) {
                        total_score += card.score.unwrap_or(0);
                    }
                }
                total_score
            }
            Some("cost") => {
                // `effective_stat` already saturates per card, so the running
                // total only has to guard its own accumulation — three stage
                // members can each sit at u8::MAX.
                let mut total_cost: u8 = 0;
                for card_id in &player.stage.stage {
                    if *card_id != -1 && self.game_state.card_database.get_card(*card_id).is_some()
                    {
                        total_cost =
                            total_cost.saturating_add(self.effective_condition_cost(*card_id));
                    }
                }
                total_cost
            }
            Some("energy") => player.energy_zone.cards.len().u8_count(),
            _ => self.zone_len(player, location),
        }
    }

    /// The count for 「それがスコアN以上の『X』のライブカードの場合」 where 「それ」 is
    /// what the preceding step moved or selected, not a zone.
    ///
    /// EVERY matching card must clear the threshold, so the count is the minimum
    /// over the matches. No match at all yields 0, which fails the comparison —
    /// "no card qualified" is not the same as "the threshold was met".
    fn count_for_preceding_moved_score(&self, condition: &Condition) -> u8 {
        let card_db = &self.game_state.card_database;
        let pool = self.moved_card_pool();
        let mut matched_min: Option<u8> = None;
        for &id in &pool {
            if id == -1 {
                continue;
            }
            if let Some(groups) = condition.get_group_names() {
                if !groups.is_empty()
                    && !groups
                        .iter()
                        .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                {
                    continue;
                }
            }
            if let Some(ref ct) = condition.get_card_type() {
                if !util::card_matches_type(card_db, id, Some(ct)) {
                    continue;
                }
            }
            let s = card_db.get_card(id).and_then(|c| c.score).unwrap_or(0);
            matched_min = Some(matched_min.map_or(s, |m: u8| m.min(s)));
        }
        log::debug!(
            "[SCORE_PRECEDING_MOVED] pool={:?} min={:?}",
            pool,
            matched_min
        );
        matched_min.unwrap_or(0)
    }

    /// Cost of the moved card that best matches `condition` — the `cost`
    /// analogue of [`Self::count_for_preceding_moved_score`].
    ///
    /// Used by 「これにより控え室に置いたカードがコスト13以下の…の場合」, whose
    /// subject is the single card the ability's cost moved. Matching is the
    /// same (groups, card type); the value returned is the MINIMUM cost among
    /// matches, so a condition that names one card cannot be satisfied by an
    /// unrelated expensive card that happened to move in the same batch.
    /// Returns 0 when nothing matches, which fails every `<=` clause — the
    /// right answer for "the card you moved is not the one described".
    fn count_for_preceding_moved_cost(&self, condition: &Condition) -> u8 {
        let card_db = &self.game_state.card_database;
        let pool = self.moved_card_pool();
        let mut matched_min: Option<u8> = None;
        for &id in &pool {
            if id == -1 {
                continue;
            }
            if let Some(groups) = condition.get_group_names() {
                if !groups.is_empty()
                    && !groups
                        .iter()
                        .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                {
                    continue;
                }
            }
            if let Some(ref ct) = condition.get_card_type() {
                if !util::card_matches_type(card_db, id, Some(ct)) {
                    continue;
                }
            }
            let cost = self.effective_condition_cost(id);
            matched_min = Some(matched_min.map_or(cost, |m: u8| m.min(cost)));
        }
        log::debug!(
            "[COST_PRECEDING_MOVED] pool={:?} op={:?} limit={:?} min={:?}",
            pool,
            condition.get_operator(),
            condition.get_cost_limit(),
            matched_min
        );
        matched_min.unwrap_or(0)
    }

    pub(crate) fn get_count_for_condition(&self, condition: &Condition) -> u8 {
        let location = condition.get_location().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let comparison_type = condition.get_comparison_type();
        let resource_type = condition.get_resource_type();
        if comparison_type == Some("score") {
            if condition.get_location().is_none()
                && condition
                    .get_source()
                    .is_some_and(super::is_moved_source)
            {
                return self.count_for_preceding_moved_score(condition);
            }
            // 「自分と相手の成功ライブカード置き場にあるすべてのライブカードのスコアの
            // 合計が10以上であるかぎり」 (PL!-PR-024-PR / PL!N-PR-034-PR) aggregates
            // BOTH seats. `resolve_condition_player("both")` deliberately collapses to
            // self — it exists for the self-vs-opponent comparison shape, where
            // `comparison_target` supplies the other side — so a plain
            // `get_count_for_target(condition, target)` reads only my zone and the
            // opponent's lives are silently dropped from the sum. Add the opponent's
            // half here, where the score total is actually assembled.
            // The sum is only half of the comparison. When `comparison_target` is set
            // (PL!S-pb1-022-L 「スコアが相手と等しい場合」), `comparison_target_count`
            // already supplies the opponent's total as the RIGHT side, and the LEFT
            // side must stay mine alone — folding theirs in here would compare
            // (mine+theirs) against theirs and flip every tied-score clause in the
            // corpus. Only the literal-threshold shape (「…合計が10以上」) needs the
            // other seat folded in, and that one has no `comparison_target`.
            let mut total = self.get_count_for_target(condition, target);
            if self.resolve_target_for_scope(condition) == "both"
                && condition.get_comparison_target().is_none()
            {
                let opp = self.get_count_for_target(condition, "opponent");
                log::debug!(
                    target: "rabuka_engine::ability::condition::card",
                    "[SCORE_BOTH] self={} opponent={} combined={}",
                    total,
                    opp,
                    total.saturating_add(opp)
                );
                total = total.saturating_add(opp);
            }
            return total;
        }
        if let Some(n) = self.count_for_cost_condition(condition, target) {
            return n;
        }
        if resource_type == Some("hand_count") {
            // 「自分と相手の手札の枚数の合計」 (PL!S-pb2-040-L): both
            // players' hands summed. resolve_condition_player("both")
            // collapses to self, so the total needs the explicit sum.
            if target == "both" || condition.get_scope() == Some("both") {
                let total =
                    self.game_state.player1.hand.len() + self.game_state.player2.hand.len();
                log::debug!("[GET_COUNT] hand_count both total={}", total);
                return total.u8_count();
            }
            return self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.hand.len().u8_count());
        }
        if let Some(rt) = resource_type {
            if rt.starts_with("heart") {
                let clean: String = rt.chars().filter(|&c| c != '_').collect();
                let color = crate::card::parse_heart_color(&clean);
                let card_db = &self.game_state.card_database;
                let position = condition.get_position().and_then(|p| p.get_position());
                return self.try_resolve_condition_player(target).map_or(0, |p| {
                    Self::heart_count_at_or_all(
                        p,
                        card_db,
                        color,
                        position,
                        condition.get_group_names(),
                    )
                });
            }
        }
        if resource_type == Some("surplus_heart") {
            return self.count_surplus_heart(condition, target);
        }
        // NOTE: 「自分のステージにエネルギーカードが下にあるメンバーがいる場合」
        // (PL!N-bp5-013-N) also carries `resource_type: energy`, and the branch below
        // short-circuits to the energy-zone length without reading `location` — which is
        // exactly the misreading that made the clause ask 「do I have energy?」 instead of
        // 「does anyone on my stage have energy beneath them?」. It is handled in
        // `resolve_zone_card_count`, which is where a `card_count_condition` is actually
        // counted; this function is not on that path.
        if resource_type == Some("energy") {
            // 「自分と相手のエネルギーの合計」 (PL!S-pb2-040-L): summed.
            if target == "both" || condition.get_scope() == Some("both") {
                let total = self.game_state.player1.energy_zone.cards.len()
                    + self.game_state.player2.energy_zone.cards.len();
                log::debug!("[GET_COUNT] resource_type=energy both total={}", total);
                return total.u8_count();
            }
            let count = self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.energy_zone.cards.len().u8_count());
            log::debug!(
                "[GET_COUNT] resource_type=energy target={} → {}",
                target,
                count
            );
            return count;
        }
        // 「すべて同じユニット名を持つカードの場合」 (PL!S-pb2-020-N):
        // the compared quantity is the number of DISTINCT unit names
        // among the preceding step's moved cards (unitless cards each
        // count as their own name, so any unitless card breaks the
        // all-same-unit verdict). Compared against count=1 with "=".
        if condition.get_same_unit_name().unwrap_or(false)
            && condition
                .get_source()
                .is_some_and(super::is_moved_source)
        {
            let card_db = &self.game_state.card_database;
            let mut units: Vec<String> = Vec::new();
            let mut unitless = 0u8;
            for &cid in self.moved_cards.iter() {
                if cid == -1 {
                    continue;
                }
                let unit = card_db
                    .get_card(cid)
                    .and_then(|c| c.unit.as_deref())
                    .unwrap_or("");
                if unit.is_empty() {
                    unitless += 1;
                } else if !units.iter().any(|u| u == unit) {
                    units.push(unit.to_string());
                }
            }
            let distinct = (units.len() + unitless as usize).u8_count();
            log::debug!(
                "[GET_COUNT] same_unit_name distinct_units={} unitless={} moved={}",
                units.len(),
                unitless,
                self.moved_cards.len()
            );
            return distinct;
        }
        // For preceding_moved conditions, count matching cards in moved_cards
        // rather than summing costs (fixes wrong log display for card_count_condition).
        if location.is_empty()
            && condition
                .get_source()
                .is_some_and(super::is_moved_source)
            && !self.moved_cards.is_empty()
        {
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            let hc: &[String] = condition.get_heart_colors().unwrap_or(&[]);
            let card_db = &self.game_state.card_database;
            let count: u8 = self
                .moved_cards
                .iter()
                .filter(|&&cid| {
                    if cid == -1 {
                        return false;
                    }
                    if let Some(card_type) = ct {
                        if !util::card_matches_type(card_db, cid, Some(card_type)) {
                            return false;
                        }
                    }
                    if !hc.is_empty() && !util::card_matches_heart_colors(card_db, cid, hc) {
                        return false;
                    }
                    if !util::card_matches_characters(card_db, cid, condition.get_characters()) {
                        return false;
                    }
                    true
                })
                .count()
                .u8_count();
            return count;
        }

        // Fallback: when revealed_cards was consumed by a preceding move_cards
        // (Kosuzu pattern: step 2 moves the card from revealed_cards to hand,
        // then step 3 needs to check the SAME card's cost against the chosen
        // number). Try moved_cards as a fallback source.
        if location.is_empty()
            && self.game_state.revealed_cards.is_empty()
            && !self.moved_cards.is_empty()
        {
            let total = self.total_effective_cost(self.moved_cards);
            if total > 0 {
                return total;
            }
        }
        // Q291 — SELF CONTROL!!'s live-count comparison. `get_count_for_target`
        // handles the opponent side; the LEFT side comes through here, so it
        // needs the same owner-scoped yell-reveal count. The shape is unique in
        // the corpus (card_type live_card + no location + comparison_target).
        if location.is_empty()
            && condition
                .get_card_type()
                .is_some_and(|ct| ct.as_str() == "live_card")
            && condition.get_comparison_target().is_some()
            && !self.game_state.revealed_cards.is_empty()
        {
            let n = self.yell_revealed_live_count(target);
            log::debug!("[YELL_LIVE_COUNT] condition target={} count={}", target, n);
            return n;
        }
        // Fallback for conditions referencing revealed cards without
        // explicit comparison_type (e.g. "選んだ数以下の場合" in Kosuzu).
        // Use the cost of revealed cards when available — scoped to the
        // condition's seat (E9), never the raw pooled vector.
        let scoped_revealed = self.revealed_cards_scoped_to(Some(target));
        if location.is_empty() && !scoped_revealed.is_empty() {
            log::debug!("[REVEALED_COST_FALLBACK] target={} scoped_revealed={:?}", target, scoped_revealed);
            return self.total_effective_cost(&scoped_revealed);
        }
        let player = self.try_resolve_condition_player(target);
        // Character-name zone count: when a comparison condition specifies
        // `characters` (e.g. "これにより「桜内梨子」か「渡辺曜」を手札に加えた場合")
        // against a location, count the matching cards rather than returning the
        // raw zone length. Otherwise a hand with any cards would satisfy count>=1
        // regardless of which character was actually moved.
        if let Some(chars) = condition.get_characters() {
            if !chars.is_empty() && !location.is_empty() {
                let card_db = &self.game_state.card_database;
                // Prefer cards moved by the preceding effect (this is a
                // "これにより…を手札に加えた場合" result check). This avoids a
                // false positive when a matching character was ALREADY in the
                // zone before the effect ran. Fall back to the whole zone.
                let source_cards: SmallVec<[i16; 8]> = if !self.moved_cards.is_empty() {
                    self.moved_cards.iter().copied().collect()
                } else {
                    player.map_or_else(SmallVec::new, |p| {
                        util::zone_cards(p, location).iter().copied().collect()
                    })
                };
                let matching: u8 = source_cards
                    .iter()
                    .filter(|&&cid| util::card_matches_characters(card_db, cid, Some(chars)))
                    .count()
                    .u8_count();
                return matching;
            }
        }
        player.map_or(0, |p| self.zone_len(p, location))
    }

    /// `comparison_type == "cost"` block of `get_count_for_condition`,
    /// extracted verbatim (A12/D103): `Some(v)` = the dispatcher returns
    /// `v`, `None` = fall through to the resource arms below.
    fn count_for_cost_condition(&self, condition: &Condition, target: &str) -> Option<u8> {
        if condition.get_comparison_type() != Some("cost") {
            return None;
        }
        // 「これにより控え室に置いたカードがコスト13以下の…の場合」 — the
        // clause is about the card THIS ability's cost moved, so the cost
        // read must be that card's, not an aggregate over the zone it now
        // sits in. The zone paths below sum (or maximise) the costs of
        // every matching card, which turns a second 『蓮ノ空』 member in the
        // waitroom into a different verdict on a single-card clause —
        // Q346's own scenario puts one there. `source: preceding_moved` is
        // how the parser marks this reading; the score analogue above
        // (`count_for_preceding_moved_score`) is the same shape.
        if condition
            .get_source()
            .is_some_and(super::is_moved_source)
        {
            return Some(self.count_for_preceding_moved_cost(condition));
        }
        if condition.get_location().is_none()
            || condition.get_location() == Some("revealed_cards")
        {
            let card_db = &self.game_state.card_database;
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            // When a preceding move_cards consumed the reveal (Kosuzu
            // pattern: branch 1 moves the card out of revealed_cards, then
            // branch 4 checks the SAME card's cost), fall back to the moved
            // cards so the cost is still read. Only relevant for
            // `location: revealed_cards`; the location-empty path keeps its
            // own fallback below.
            let revealed = self.revealed_cards_scoped(condition);
            let source = if revealed.is_empty()
                && condition.get_location() == Some("revealed_cards")
            {
                log::debug!(
                    "cond cost+revealed_cards: revealed empty, falling back to moved_cards ({})",
                    self.moved_cards.len()
                );
                self.moved_cards.to_vec()
            } else {
                revealed
            };
            return Some(
                source
                    .iter()
                    .filter(|&&id| ct.is_none() || util::card_matches_type(card_db, id, ct))
                    .map(|&id| self.effective_condition_cost(id))
                    .sum(),
            );
        }
        // comparison_type=cost + comparison_target=self means individual
        // cost comparison ("このメンバーよりコストの大きいメンバー").
        // Return the MAXIMUM cost among matching cards so the caller
        // can compare it against the self card's cost via compare_counts.
        // When comparison_target != "self", the condition uses total sum
        // (handled by count_for_player_target instead).
        if condition.get_comparison_target() == Some(ComparisonTarget::Self_) {
            let Some(player) = self.try_resolve_condition_player(target) else {
                return Some(0);
            };
            let card_db = &self.game_state.card_database;
            let location = condition.get_location().unwrap_or("stage");
            let exclude_id = if condition.get_exclude_self().unwrap_or(false) {
                self.activating_card_id
            } else {
                None
            };
            let mut filter = condition.filter_subset();
            filter.exclude_self = exclude_id;
            let groups_vec = condition.get_group_names().map(|v| v.to_vec());
            filter.groups = groups_vec.as_deref();
            let mut max_cost: u8 = 0;
            for id in util::zone_cards_occupied(player, location) {
                if !filter.matches_with_mods(card_db, id, false, Some(&self.game_state.mods)) {
                    continue;
                }
                if let Some(base) = card_db.get_card(id).and_then(|c| c.cost) {
                    let v = self.game_state.mods.effective_cost(id, base);
                    if v > max_cost {
                        max_cost = v;
                    }
                }
            }
            return Some(max_cost);
        }
        // Fallback for cost comparison with specific location and non-self
        // target (e.g. "自分のステージにいる『蓮ノ空』のメンバーのコストの
        // 合計が、相手のステージにいるメンバーのコストの合計より高い").
        // Sum modified costs with group/type filtering.
        if let Some(loc) = condition.get_location() {
            if !loc.is_empty() {
                let Some(player) = self.try_resolve_condition_player(target) else {
                    return Some(0);
                };
                let card_db = &self.game_state.card_database;
                let total: u8 = util::zone_cards_occupied(player, loc)
                    .filter(|&id| {
                        if let Some(groups) = condition.get_group_names() {
                            if !groups.is_empty()
                                && !groups
                                    .iter()
                                    .any(|g| util::card_matches_group_str(card_db, id, Some(g)))
                            {
                                return false;
                            }
                        }
                        if let Some(ref ct) = condition.get_card_type() {
                            if !util::card_matches_type(card_db, id, Some(ct)) {
                                return false;
                            }
                        }
                        true
                    })
                    .map(|id| self.effective_condition_cost(id))
                    .sum();
                return Some(total);
            }
        }
        None
    }

    fn count_surplus_heart(&self, condition: &Condition, target: &str) -> u8 {
        // delta=true means the condition should check the count that was LOST
        // by the preceding action, not the current absolute surplus.
        if condition.get_delta() == Some(true) {
            return self.game_state.mods.last_surplus_loss_count;
        }
        // After live clearance the computed surplus count is stored on GameState.
        // Prefer the stored snapshot value over a runtime recalculation
        // (includes yell ALL hearts that can fill any color gap).
        if self.game_state.live_surplus_ready_this_turn {
            // Q174: When a heart_colors filter is present (e.g. heart04 for La Bella
            // Patria), read the per-color surplus from the performance snapshot rather
            // than returning the total surplus. ALL hearts (icon_all) are consumed
            // during Phase 4 of allocation to fill color deficits and do NOT contribute
            // to colored surplus; see rules 8.3.15.1.1-8.3.15.1.2. The "treated as any
            // color" in 8.3.15.1.1 is a check-time fiction — surplus is computed from
            // the actual pool indices (colored = 1..6, ALL = 7), not from the
            // functional assignment used during the check.
            // snap.surplus_hearts is populated at live.rs:~148 before LiveSuccess
            // abilities fire, so it is safe to read here.
            if let Some(colors) = condition.get_heart_colors() {
                if let Some(pid) =
                    self.try_resolve_condition_player(target).map(|p| p.id.clone())
                {
                let player_id = &pid;
                for snap in self.game_state.performance_snapshots.iter().rev() {
                    if &snap.player_id == player_id
                        && snap.turn == self.game_state.turn_number
                    {
                        let mut total = 0u8;
                        for hc_str in colors {
                            let color = crate::card::parse_heart_color(hc_str);
                            total += snap.surplus_hearts[color.index()];
                        }
                        return total;
                    }
                }
                }
            }
            return match target {
                "opponent" => self.game_state.opponent_live_surplus_count,
                _ => match self.try_resolve_condition_player(target) {
                    Some(p) if p.id == self.game_state.player1.id => {
                        self.game_state.self_live_surplus_count
                    }
                    Some(_) => self.game_state.opponent_live_surplus_count,
                    None => 0,
                },
            };
        }
        // Fallback: compute from current state (before live clearance or if snapshot
        // unavailable). Supports color-specific surplus via condition.get_heart_colors().
        let Some(player) = self.try_resolve_condition_player(target) else {
            return 0;
        };
        let card_db = &self.game_state.card_database;

        if let Some(colors) = condition.get_heart_colors() {
            let mut total = 0u8;
            for hc_str in colors {
                let color = crate::card::parse_heart_color(hc_str);
                let member_of_color: u8 = player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&id| id != -1)
                    .map(|&id| {
                        card_db
                            .get_card(id)
                            .and_then(|c| c.base_heart.as_ref())
                            .and_then(|bh| bh.hearts.get(&color))
                            .copied()
                            .unwrap_or(0)
                    })
                    .sum();
                let needed_of_color: u8 = player
                    .live_card_zone
                    .cards
                    .iter()
                    .chain(player.success_live_card_zone.cards.iter())
                    .map(|&id| {
                        card_db
                            .get_card(id)
                            .and_then(|c| c.need_heart.as_ref())
                            .and_then(|nh| nh.hearts.get(&color))
                            .copied()
                            .unwrap_or(0)
                    })
                    .sum();
                total += member_of_color.saturating_sub(needed_of_color);
            }
            return total;
        }

        let member_hearts: u8 = player
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
            .sum();
        let needed: u8 = player
            .live_card_zone
            .cards
            .iter()
            .chain(player.success_live_card_zone.cards.iter())
            .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
            .sum();
        member_hearts.saturating_sub(needed)
    }

    /// 「エールにより公開されている自分のライブカードの枚数」 — an owner-scoped
    /// count of LIVES in the yell reveal buffer. Q291: the printed comparison
    /// has `card_type: live_card` and NO location, so the generic fallbacks
    /// below read the total COST of the revealed cards (0 for lives) instead of
    /// their number, making 「自分の枚数が相手より多い場合」 permanently false.
    fn yell_revealed_live_count(&self, target: &str) -> u8 {
        let db = &self.game_state.card_database;
        util::revealed_cards_of(self.game_state, target)
            .into_iter()
            .filter(|&id| util::card_matches_type(db, id, Some("live_card")))
            .count()
            .u8_count()
    }

    pub(crate) fn get_count_for_target(&self, condition: &Condition, target: &str) -> u8 {
        let location = condition.get_location().unwrap_or("");
        if location.is_empty()
            && condition
                .get_card_type()
                .is_some_and(|ct| ct.as_str() == "live_card")
            && !self.game_state.revealed_cards.is_empty()
        {
            let n = self.yell_revealed_live_count(target);
            log::debug!("[YELL_LIVE_COUNT] target={} count={}", target, n);
            return n;
        }
        let resource_type = condition.get_resource_type();
        let comparison_type = condition.get_comparison_type();
        if resource_type == Some("energy") {
            if target == "both" || condition.get_scope() == Some("both") {
                let total = self.game_state.player1.energy_zone.cards.len()
                    + self.game_state.player2.energy_zone.cards.len();
                return total.u8_count();
            }
            return self
                .try_resolve_condition_player(target)
                .map_or(0, |p| p.energy_zone.cards.len().u8_count());
        }
        let Some(player) = self.try_resolve_condition_player(target) else {
            return 0;
        };
        let mut count = self.count_for_player_target(player, location, comparison_type);
        if count == 0 && location.is_empty() {
            if let Some(locs) = condition.get_locations() {
                let mut combined: Vec<i16> = Vec::new();
                for loc in locs {
                    let cards = crate::ability::util::zone_cards(player, loc.as_str());
                    combined.extend_from_slice(cards);
                }
                let card_db = &self.game_state.card_database;
                let card_type_filter = condition.get_card_type().map(|ct| ct.as_str());
                let mut filter = condition.filter_subset();
                filter.card_type = card_type_filter;
                filter.cost_operator = condition.get_operator();
                count = crate::ability::util::count_matching(&combined, card_db, &filter, false);
            }
        }
        count
    }

    pub(crate) fn get_group_card_count(&self, condition: &Condition) -> u8 {
        let group_filter = condition.get_group_names();
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);
        let group_name = group_filter.and_then(|g| g.first().map(|s| s.as_str()));

        let is_aggregate = condition.get_aggregate() == Some("total");

        if is_aggregate {
            let Some(p) = player else {
                return 0;
            };
            let location = condition.get_location().unwrap_or("");
            let ct = condition.get_card_type().map(|ct| ct.as_str());
            return match ZoneId::from_str(location) {
                Some(ZoneId::Stage) => self.sum_group_hearts_in_stage(p, group_name),
                Some(ZoneId::LiveCardZone) => self.sum_group_filtered_zone(
                    &p.live_card_zone.cards,
                    ct,
                    group_name,
                    |card| {
                        card.need_heart
                            .as_ref()
                            .map(|nh| nh.hearts.values_sum())
                            .unwrap_or(0)
                    },
                ),
                Some(ZoneId::SuccessLiveZone) => self.sum_group_filtered_zone(
                    &p.success_live_card_zone.cards,
                    ct,
                    group_name,
                    |card| card.score.unwrap_or(0),
                ),
                _ => 0,
            };
        }

        let ct = condition.get_card_type().map(|ct| ct.as_str());
        let exc = condition.get_exclude_characters();

        // Preceding-moved path: check recently moved cards instead of a zone.
        if condition
            .get_source()
            .is_some_and(super::is_moved_source)
        {
            // E1: shared resolution — entry snapshot wins over the global
            // batch (this copy used to prefer global; see preceding_moved_pool).
            let moved_source: SmallVec<[i16; 8]> = self.preceding_moved_pool();
            // Full filter, not just group + card_type. `count_group_cards_in_cards`
            // silently ignored `cost_limit` and `card_property`, so
            // 「それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』の
            // メンバーカードがある場合」 (PL!N-bp8-030-L) matched ANY 虹ヶ咲 member
            // among the moved cards — the printed cost and blade-heart bounds
            // never rejected anything.
            let matching = self.matching_card_ids(
                &moved_source,
                ct,
                group_filter,
                condition.get_heart_colors().unwrap_or(&[]),
                condition.get_cost_limit(),
                condition.get_cost_limit_operator().map(|o| o.as_str()),
                None,
                condition.get_original_value().unwrap_or(false),
                condition,
            );
            return matching.len().u8_count();
        }

        // When `locations` has multiple entries, count across all listed zones.
        // This handles zone-transition conditions (e.g. "card in live_card_zone OR discard").
        if let Some(locs) = condition.get_locations() {
            if locs.len() >= 2 {
                let Some(p) = player else {
                    return 0;
                };
                let mut total = 0u8;
                for loc in locs {
                    let cards = crate::ability::util::zone_cards(p, loc.as_str());
                    total += self.count_group_cards_in_cards(cards, group_filter, ct, exc);
                }
                return total;
            }
        }

        let location = condition.get_location().unwrap_or("");
        // Default to stage when location is empty but position is set
        // (e.g. "センターエリアにμ'sのメンバーがいる場合" → position=center, location is inferred as stage).
        let location = if location.is_empty() && condition.get_position().is_some() {
            "stage"
        } else {
            location
        };
        let Some(p) = player else {
            return 0;
        };
        match ZoneId::from_str(location) {
            Some(ZoneId::Stage) => {
                self.count_group_cards_in_cards(&p.stage.stage, group_filter, ct, exc)
            }
            Some(ZoneId::Hand) => {
                self.count_group_cards_in_cards(&p.hand.cards, group_filter, ct, exc)
            }
            Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                self.count_group_cards_in_cards(&p.waitroom.cards, group_filter, ct, exc)
            }
            Some(ZoneId::LiveCardZone) => {
                self.count_group_cards_in_cards(&p.live_card_zone.cards, group_filter, ct, exc)
            }
            Some(ZoneId::SuccessLiveZone) => self.count_group_cards_in_cards(
                &p.success_live_card_zone.cards,
                group_filter,
                ct,
                exc,
            ),
            Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => {
                self.count_group_cards_in_cards(&p.energy_zone.cards, group_filter, ct, exc)
            }
            _ => 0,
        }
    }

    /// Evaluate resource_condition: check resource count (e.g. total blades)
    /// against the operator and count threshold.
    /// Used by parser issue #10 where "blade total >= 10" should be a resource condition.
    pub(crate) fn evaluate_resource_condition(&self, condition: &Condition) -> bool {
        let resource = condition.get_resource_type().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let card_db = &self.game_state.card_database;
        let location = condition.get_location().unwrap_or("stage");
        let op = condition.get_operator();
        let threshold = condition.get_count().unwrap_or(1);

        let count = match resource {
            "blade" => {
                let card_ids: Vec<i16> = match ZoneId::from_str(location) {
                    Some(ZoneId::Stage) => player
                        .stage
                        .stage
                        .iter()
                        .filter(|&&id| id != -1)
                        .copied()
                        .collect(),
                    _ => vec![],
                };
                let bm_flat: HashMap<i16, i16> = self
                    .game_state
                    .mods
                    .blade_modifiers
                    .iter()
                    .map(|(&k, e)| (k, e.total()))
                    .collect();
                card_ids
                    .iter()
                    .map(|&cid| {
                        let base = card_db.get_card(cid).map(|c| c.blade).unwrap_or(0);
                        let modifier = bm_flat.get(&cid).copied().unwrap_or(0);
                        crate::constants::effective_stat(base, modifier)
                    })
                    .sum()
            }
            "surplus_heart" => {
                // When delta=true, read the count saved before the preceding step
                // zeroed the surplus, instead of computing from current state.
                if condition.get_delta() == Some(true) {
                    let count = self.game_state.mods.last_surplus_loss_count;
                    return compare_counts(
                        condition.get_operator(),
                        count,
                        condition.get_count().unwrap_or(1),
                    );
                }
                // Count surplus hearts for the target player
                let heart_total: u8 = player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&id| id != -1)
                    .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
                    .sum();
                let need: u8 = player
                    .live_card_zone
                    .cards
                    .iter()
                    .chain(player.success_live_card_zone.cards.iter())
                    .map(|&id| card_db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0))
                    .sum();
                heart_total.saturating_sub(need)
            }
            _ => 0,
        };
        util::compare_counts(op, count, threshold)
    }
}
