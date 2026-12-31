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
            let group_names = self.group_names(condition);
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
            self.group_names(condition).map(|g| g.to_vec()).or_else(|| {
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
            self.position(condition).and_then(|p| p.get_position()),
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
            super::push_cond_verdict(condition, &format!("{}枚", actual), passed);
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
