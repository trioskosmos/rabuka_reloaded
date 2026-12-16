//! Single source of truth for resolving a `DynamicCount` reference into a count.
//!
//! Both the constant-path (`recalculate_constants`) and the ability-execution
//! path (`AbilityResolver`) call this one method, so dynamic_count semantics live
//! in exactly one place instead of being duplicated per caller.
use crate::core::constants::CountCast;
use crate::card::DynamicCount;
use crate::game_state::GameState;

impl GameState {
    /// Shared moved-count request for the unified per-unit resolver (E10
    /// round 2): the three moved arms below pin precedence over the shared
    /// `CountSource` variants; `Some(empty)` recently-moved is terminal
    /// (shadows the scalars), exactly as the historical arms behaved.
    fn moved_count_request<'a>(
        &'a self,
        _moved_cards: &'a [i16],
        last_draw_count: u8,
    ) -> crate::ability::util::PerUnitRequest<'a> {
        crate::ability::util::PerUnitRequest {
            recently_moved: self.recently_moved_cards(),
            last_discard_count: self.mods.last_cost_discard_count,
            last_draw_count,
            cost_waived: self
                .ability_queue
                .current_entry()
                .is_some_and(|e| e.cost_waived),
            ..Default::default()
        }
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
                use crate::ability::util::CountSource::*;
                let req = self.moved_count_request(moved_cards, last_draw_count);
                crate::ability::util::resolve_per_unit(
                    &req,
                    &[
                        WaivedZero,
                        MovedNonEmpty { pool: moved_cards },
                        RawLen { pool: req.recently_moved.as_deref() },
                        LastDiscardScalar,
                    ],
                    0,
                )
            }
            Some("previous_draw") => {
                use crate::ability::util::CountSource::*;
                let req = self.moved_count_request(moved_cards, last_draw_count);
                crate::ability::util::resolve_per_unit(
                    &req,
                    &[LastDrawPositive, RawLen { pool: req.recently_moved.as_deref() }],
                    0,
                )
            }
            Some("revealed_cards") | Some("previous_reveal") => self.revealed_count(),
            Some("unit_count") => {
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] unit_count: 'self' unresolvable — counting 0");
                    return 0;
                };
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            Some("energy_difference") => {
                let threshold = dc
                    .base_reference
                    .as_deref()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] energy_difference: 'self' unresolvable — counting 0");
                    return 0;
                };
                (player.energy_zone.cards.len().u8_count()).saturating_sub(threshold)
            }
            Some("success_pile_count_difference") => {
                // 「相手の成功ライブカード置き場にあるカードの枚数が自分より多い
                // かぎり、その差に等しい数…」 — CARD COUNT difference between the
                // opponent's and the owner's success piles (owner resolved from the
                // activating card so the semantics hold for either player's copy).
                // Owner via locate_card (any zone), not stage-only: the old
                // stage-contains check misclassified off-stage owners as
                // P2 and a missing owner as P1 — either way the difference
                // could silently measure the wrong player's piles.
                let own_is_p1 = match owner_card.and_then(|cid| self.locate_card(cid)) {
                    Some((seat, _)) => seat == 0,
                    None => {
                        log::warn!(
                            "[DYN_COUNT] success_pile_count_difference: owner unresolvable (activating={owner_card:?}) — counting 0"
                        );
                        return 0;
                    }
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
                use crate::ability::util::CountSource::*;
                let req = self.moved_count_request(moved_cards, last_draw_count);
                crate::ability::util::resolve_per_unit(
                    &req,
                    &[
                        RawLen { pool: req.recently_moved.as_deref() },
                        RawLen { pool: Some(moved_cards) },
                    ],
                    0,
                )
            }
            Some("total_live_score") => {
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] total_live_score: 'self' unresolvable — counting 0");
                    return 0;
                };
                player
                    .live_card_zone
                    .cards
                    .iter()
                    .filter_map(|&id| self.card_database.get_card(id).and_then(|c| c.score))
                    .sum::<u8>()
            }
            Some("stage_member_count") => {
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] stage_member_count: 'self' unresolvable — counting 0");
                    return 0;
                };
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            Some("opponent_stage_member_count") => {
                let Some(player) = self.try_resolve_target_player("opponent") else {
                    log::warn!("[DYN_COUNT] opponent_stage_member_count: 'opponent' unresolvable — counting 0");
                    return 0;
                };
                player.stage.stage.iter().filter(|&&c| c != -1).count().u8_count()
            }
            // 「相手のステージにいるウェイト状態のメンバーの数まで」 — only
            // WAITED opponents count; the old fuzzy arm counted everyone.
            Some("opponent_waited_member_count") => {
                let Some(player) = self.try_resolve_target_player("opponent") else {
                    log::warn!("[DYN_COUNT] opponent_waited_member_count: 'opponent' unresolvable — counting 0");
                    return 0;
                };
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
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] own_waited_side_blade_total: 'self' unresolvable — counting 0");
                    return 0;
                };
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
                    .map(|s| {
                        s.parse::<u8>().unwrap_or_else(|_| {
                            log::warn!(
                                "[DYN_COUNT] waitroom_count_below_base: unparseable base_reference '{s}' — counting 0"
                            );
                            0
                        })
                    })
                    .unwrap_or(0);
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] waitroom_count_below_base: 'self' unresolvable — counting 0");
                    return 0;
                };
                threshold.saturating_sub(player.waitroom.cards.len().u8_count())
            }
            Some("energy_cards_under_this_member") => {
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] energy_cards_under_this_member: 'self' unresolvable — counting 0");
                    return 0;
                };
                let activating_id = self.activating_card;
                // Previously defaulted to the CENTRE slot: an off-stage
                // activating card silently counted the centre member's
                // under-cards. Fail to 0 with a warn instead.
                let Some(pos) = activating_id
                    .and_then(|c| player.stage.stage.iter().position(|&id| id == c))
                else {
                    log::warn!(
                        "[DYN_COUNT] energy_cards_under_this_member: activating card {activating_id:?} not on stage — counting 0"
                    );
                    return 0;
                };
                let area = crate::ability::util::pos_to_area(pos);
                player.stage.get_under_cards(area).len().u8_count()
            }
            // 「10から自分の手札の枚数を引いた数に等しい枚数のカードを見る」 — look
            // count = N − own hand size (base_reference holds N), clamped at 0.
            Some("hand_size_below_base") => {
                let threshold = dc
                    .base_reference
                    .as_deref()
                    .map(|s| {
                        s.parse::<u8>().unwrap_or_else(|_| {
                            log::warn!(
                                "[DYN_COUNT] hand_size_below_base: unparseable base_reference '{s}' — counting 0"
                            );
                            0
                        })
                    })
                    .unwrap_or(0);
                let Some(player) = self.try_resolve_target_player("self") else {
                    log::warn!("[DYN_COUNT] hand_size_below_base: 'self' unresolvable — counting 0");
                    return 0;
                };
                threshold.saturating_sub(player.hand.cards.len().u8_count())
            }
            _ => match dc.count_type.as_str() {
                "revealed_cards" => self.revealed_count(),
                other => {
                    log::warn!("[DYN_COUNT] unknown count_type '{other}' — counting 0");
                    0
                }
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
        let Some(player) = self.try_resolve_target_player("self") else {
            log::warn!("[DYN_COUNT] revealed_count: 'self' unresolvable — counting 0");
            return 0;
        };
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
