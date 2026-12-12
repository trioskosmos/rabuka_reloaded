//! Single source of truth for resolving a `DynamicCount` reference into a count.
//!
//! Both the constant-path (`recalculate_constants`) and the ability-execution
//! path (`AbilityResolver`) call this one method, so dynamic_count semantics live
//! in exactly one place instead of being duplicated per caller.
use crate::core::constants::CountCast;
use crate::card::DynamicCount;
use crate::game_state::GameState;

/// One link in a moved-count fallback chain (E10). The three historical
/// arms (`previous_moved_cards`, `previous_draw`, `these_waitroom_placed_count`)
/// each hand-ordered the same trio — explicit `moved_cards`, the
/// `recently_moved_cards` batch, a scalar — with DIFFERENT precedence (the
/// waitroom arm even inverts the first two). Precedence is now data, pinned
/// at each call site, so a reorder is a visible diff instead of a buried
/// if/else swap. `Some(empty)` on `RecentlyMoved` is terminal (shadows the
/// scalars), exactly as the old arms behaved.
#[derive(Clone, Copy, Debug)]
enum CountSource {
    WaivedZero,
    MovedNonEmpty,
    MovedAny,
    RecentlyMoved,
    LastDiscard,
    LastDrawPositive,
    Zero,
}

impl GameState {
    fn moved_count_by_precedence(
        &self,
        precedence: &[CountSource],
        moved_cards: &[i16],
        last_draw_count: u8,
    ) -> u8 {
        for &source in precedence {
            let hit = match source {
                CountSource::WaivedZero => self
                    .ability_queue
                    .current_entry()
                    .is_some_and(|e| e.cost_waived)
                    .then_some(0),
                CountSource::MovedNonEmpty => (!moved_cards.is_empty())
                    .then(|| moved_cards.len().u8_count()),
                CountSource::MovedAny => Some(moved_cards.len().u8_count()),
                CountSource::RecentlyMoved => self
                    .recently_moved_cards
                    .as_ref()
                    .map(|v| v.len().u8_count()),
                CountSource::LastDiscard => Some(self.mods.last_cost_discard_count),
                CountSource::LastDrawPositive => (last_draw_count > 0).then_some(last_draw_count),
                CountSource::Zero => Some(0),
            };
            if let Some(n) = hit {
                log::debug!(
                    "[DYN_COUNT] moved_count precedence={:?} -> {} via {:?} (moved={} recently={:?} last_draw={} last_discard={})",
                    precedence, n, source,
                    moved_cards.len(),
                    self.recently_moved_cards.as_ref().map(|v| v.len()),
                    last_draw_count,
                    self.mods.last_cost_discard_count
                );
                return n;
            }
        }
        0
    }
    /// Resolve a `DynamicCount` reference against the current game state.
    ///
    /// The transient resolver context (which cards moved / were selected / how
    /// many were drawn in the current step) is passed in because the constant
    /// path has no `AbilityResolver`. Callers that don't have that context pass
    /// empty slices / 0.
    pub(crate) fn resolve_dynamic_count(
        &self,
        dc: &DynamicCount,
        moved_cards: &[i16],
        selected_cards: &[i16],
        last_draw_count: u8,
        owner_card: Option<i16>,
    ) -> u8 {
        let reference_text = dc.reference.as_deref().or(dc.base_reference.as_deref());

        let mut count = match reference_text {
            Some("selected_card_score") => {
                if let Some(&card_id) = selected_cards.first() {
                    if let Some(card) = self.card_database.get_card(card_id) {
                        card.score.unwrap_or(0)
                    } else {
                        0
                    }
                } else {
                    0
                }
            }
            Some("selected_member_max_heart") => {
                // 「そのメンバーが持つハートの中で、最も数が多い色1つの数」
                // (PL!S-pb2-004-PP): printed count of the largest single
                // colour on the SELECTED stage member (the preceding
                // select step's pick, carried in selected_cards).
                let picked = selected_cards.first().copied();
                let n = picked
                    .and_then(|cid| self.card_database.get_card(cid))
                    .and_then(|c| c.base_heart.as_ref())
                    .map(|h| {
                        // 「色1つ」 is a real colour (heart01-06): colorless
                        // (heart00) and wildcard (all/blade/draw/score)
                        // hearts are not colours and never win the max.
                        h.hearts
                            .iter()
                            .filter(|(color, _)| {
                                matches!(
                                    color,
                                    crate::card::HeartColor::Heart01
                                        | crate::card::HeartColor::Heart02
                                        | crate::card::HeartColor::Heart03
                                        | crate::card::HeartColor::Heart04
                                        | crate::card::HeartColor::Heart05
                                        | crate::card::HeartColor::Heart06
                                )
                            })
                            .map(|(_, n)| *n)
                            .max()
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                log::debug!(
                    "[DYN_COUNT] selected_member_max_heart selected={:?} -> {}",
                    picked,
                    n
                );
                n
            }
            Some("previous_moved_cards") | Some("previous_move") => {
                // A WAIVED cost moved nothing (「コストを支払わずに発動させる」,
                // QA Q345), so 「これにより置いた枚数分」 is 0 for this ability.
                // The cards the OUTER ability's cost moved must not be counted:
                // Q343 rules that 大沢瑠璃乃 draws nothing because her own
                // 「手札を3枚まで控え室に置いてもよい」 was skipped — before this
                // guard the fallbacks below read the 起動's discarded card and
                // drew one card for a cost that was never paid.
                use CountSource::*;
                self.moved_count_by_precedence(
                    &[WaivedZero, MovedNonEmpty, RecentlyMoved, LastDiscard],
                    moved_cards,
                    last_draw_count,
                )
            }
            Some("previous_draw") => {
                use CountSource::*;
                self.moved_count_by_precedence(
                    &[LastDrawPositive, RecentlyMoved, Zero],
                    moved_cards,
                    last_draw_count,
                )
            }
            Some("revealed_cards") | Some("previous_reveal") => self.revealed_count(),
            Some("unit_count") => {
                let player = self.resolve_target_player("self");
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            Some("energy_difference") => {
                let threshold = dc
                    .base_reference
                    .as_deref()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let player = self.resolve_target_player("self");
                (player.energy_zone.cards.len().u8_count()).saturating_sub(threshold)
            }
            Some("success_pile_count_difference") => {
                // 「相手の成功ライブカード置き場にあるカードの枚数が自分より多い
                // かぎり、その差に等しい数…」 — CARD COUNT difference between the
                // opponent's and the owner's success piles (owner resolved from the
                // activating card so the semantics hold for either player's copy).
                let own_is_p1 = match owner_card {
                    Some(cid) => self.player1.stage.stage.contains(&cid),
                    None => true,
                };
                let (own, other) = if own_is_p1 {
                    (&self.player1, &self.player2)
                } else {
                    (&self.player2, &self.player1)
                };
                (other.success_live_card_zone.cards.len().u8_count())
                    .saturating_sub(own.success_live_card_zone.cards.len().u8_count())
            }
            Some("these_waitroom_placed_count") => {
                // NOTE: this arm historically inverts arm 1 (the global
                // batch outranks the explicit slice, and Some(empty)
                // shadows a non-empty moved_cards). Preserved verbatim;
                // the precedence is now visible data, not hidden control flow.
                use CountSource::*;
                self.moved_count_by_precedence(
                    &[RecentlyMoved, MovedAny],
                    moved_cards,
                    last_draw_count,
                )
            }
            Some("total_live_score") => {
                let player = self.resolve_target_player("self");
                player
                    .live_card_zone
                    .cards
                    .iter()
                    .filter_map(|&id| self.card_database.get_card(id).and_then(|c| c.score))
                    .sum::<u8>()
            }
            Some("stage_member_count") => {
                let player = self.resolve_target_player("self");
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            Some("opponent_stage_member_count") => {
                let player = self.resolve_target_player("opponent");
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            // 「相手のステージにいるウェイト状態のメンバーの数まで」 — only
            // WAITED opponents count; the old fuzzy arm counted everyone.
            Some("opponent_waited_member_count") => {
                let player = self.resolve_target_player("opponent");
                player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&c| {
                        c != -1 && self.mods.get_orientation_modifier(c) == Some("wait")
                    })
                    .count().u8_count()
            }
            // 「自分のステージの右サイドエリアと左サイドエリアにいる
            // ウェイト状態の『Aqours』のメンバーが持つブレードの合計」
            // (PL!S-pb2-011-P＋): EFFECTIVE blade total of own WAITED
            // members on the two SIDE areas matching base_reference's
            // group. The centre slot never counts (printed side areas).
            Some("own_waited_side_blade_total") => {
                let group = dc.base_reference.as_deref();
                let player = self.resolve_target_player("self");
                let total: i32 = player
                    .stage
                    .stage
                    .iter()
                    .enumerate()
                    .filter(|(slot, &cid)| (*slot == 0 || *slot == 2) && cid != -1)
                    .filter(|(_, &cid)| {
                        self.mods.get_orientation_modifier(cid) == Some("wait")
                    })
                    .filter(|(_, &cid)| {
                        group.is_none_or(|g| {
                            crate::ability::util::card_matches_group_str(
                                &self.card_database,
                                cid,
                                Some(g),
                            )
                        })
                    })
                    .map(|(_, &cid)| {
                        let entry = self
                            .mods
                            .blade_modifiers
                            .get(&cid)
                            .copied()
                            .unwrap_or_default();
                        crate::core::stats_pipeline::effective_blade(
                            &self.card_database,
                            cid,
                            entry,
                        ) as i32
                    })
                    .sum();
                let n = total.max(0).u8_count();
                log::debug!(
                    "[DYN_COUNT] own_waited_side_blade_total group={:?} -> {}",
                    group,
                    n
                );
                n
            }
            // 「控え室にあるカードの枚数がN枚未満の場合、その差に等しい枚数…」
            // mills exactly the shortfall (base_reference holds N).
            Some("waitroom_count_below_base") => {
                let threshold = dc
                    .base_reference
                    .as_deref()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let player = self.resolve_target_player("self");
                threshold.saturating_sub(player.waitroom.cards.len().u8_count())
            }
            Some("energy_cards_under_this_member") => {
                let player = self.resolve_target_player("self");
                let activating_id = self.activating_card;
                let pos = activating_id
                    .and_then(|c| player.stage.stage.iter().position(|&id| id == c))
                    .unwrap_or(1);
                let area = crate::ability::util::pos_to_area(pos);
                player.stage.get_under_cards(area).len().u8_count()
            }
            // 「10から自分の手札の枚数を引いた数に等しい枚数のカードを見る」 — look
            // count = N − own hand size (base_reference holds N), clamped at 0.
            Some("hand_size_below_base") => {
                let threshold = dc
                    .base_reference
                    .as_deref()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let player = self.resolve_target_player("self");
                threshold.saturating_sub(player.hand.cards.len().u8_count())
            }
            _ => match dc.count_type.as_str() {
                "revealed_cards" => self.revealed_count(),
                _ => 0,
            },
        };
        if let Some(ref calculation) = dc.calculation {
            if &**calculation == "add" {
                count += dc.calculation_value.unwrap_or(0);
            }
        }
        count
    }

    /// Number of cards in the revealed (yell) pool belonging to "self".
    fn revealed_count(&self) -> u8 {
        let cheer = self.cheer_revealed_cards();
        if !cheer.is_empty() {
            return cheer.len().u8_count();
        }
        let player = self.resolve_target_player("self");
        self.revealed_cards
            .iter()
            .filter(|&&cid| {
                player.hand.cards.contains(&cid)
                    || player.waitroom.cards.contains(&cid)
                    || player.stage.stage.contains(&cid)
                    || player.stage.under_cards.iter().any(|v| v.contains(&cid))
                    || player.energy_zone.cards.contains(&cid)
                    || player.main_deck.cards.contains(&cid)
                    || player.energy_deck.cards.contains(&cid)
                    || player.live_card_zone.cards.contains(&cid)
                    || player.success_live_card_zone.cards.contains(&cid)
                    || self.resolution_zone.cards.contains(&cid)
            })
            .count().u8_count()
    }
}
