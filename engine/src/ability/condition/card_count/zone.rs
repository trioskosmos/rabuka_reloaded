//! Zone/stage card counting primitives, split out of `card_count.rs` so
//! zone resolution and count-condition evaluation are separate modules.
//! Methods are on `ConditionContext`.

use super::super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util;
use crate::card::Condition;
use crate::core::constants::CountCast;
#[cfg(feature = "no_std")]
use alloc::{
    string::String,
    vec::Vec,
};
use smallvec::SmallVec;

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
    pub(super) fn resolve_stage_card_count(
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
}
