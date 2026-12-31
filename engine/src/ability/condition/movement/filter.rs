//! Moved-card source restriction and per-card movement filter predicates.
//! Split out of `movement.rs` so source resolution and card-level filtering
//! are separate cohesive layers. Methods are on `ConditionContext`.

use super::super::ConditionContext;
use super::MovedCardFilter;
use super::super::is_moved_source;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::Condition;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::String,
    vec::Vec,
};

impl<'a> ConditionContext<'a> {
    /// Self-target restriction: when `self_target`, restrict to the
    /// activating card only — don't check ALL moved cards. Applies to all
    /// source formats.
    pub(super) fn restrict_self_target(
        &self,
        condition: &Condition,
        moved_source: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        if condition.get_self_target().unwrap_or(false) {
            self.activating_card_id
                .filter(|id| moved_source.contains(id))
                .map_or(smallvec::SmallVec::new(), |id| smallvec::smallvec![id])
        } else {
            moved_source
        }
    }

    /// Owner gate for 「自分のカードが…」 / 「相手のカードが…」.
    pub(super) fn apply_moved_owner_gate(
        &self,
        condition: &Condition,
        moved_source: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        // The legacy `preceding_moved` path takes EVERY card that moved this
        // turn and never looked at `target`, so an 自動 watcher on
        // `CardMoved → waitroom` could fire for the OPPONENT's card as well —
        // counting it as "moved" while the following those_cards→hand move
        // found nothing to remove from the acting player's zones, leaving one
        // physical card in two players' zones.
        //
        // Only a POSITIVE ownership match on the OTHER player filters a card
        // out: `owner_of_card` returns None for an in-flight card (or one in a
        // deck), and those keep the historic behaviour. The anonymous `-1`
        // energy pseudo-card has no owner either and is skipped explicitly.
        if matches!(condition.get_target(), Some("self") | Some("opponent")) {
            // "opponent" derives from the ctx-known self seat (not ambient
            // gs master state, which is unset in plain ctx evaluation).
            let target_name = condition.get_target().unwrap_or("self");
            let target_player = if target_name == "opponent" {
                self.try_resolve_condition_opponent()
            } else {
                self.try_resolve_condition_player(target_name)
            };
            // Scratch (unresolvable) has no seat: `None` excludes every
            // card below instead of reading as seat 1 or passing the
            // fixture-world unknown-owner allowance (empty turn log) / the
            // `-1` energy pseudo-card.
            let target_seat = target_player
                .and_then(|p| self.game_state.try_seat_index_by_id(&p.id));
            moved_source
                .into_iter()
                .filter(|&cid| {
                    let Some(target_seat) = target_seat else {
                        return false;
                    };
                    if cid < 0 {
                        // The anonymous energy pseudo-card has no owner.
                        return true;
                    }
                    // Typed fact first: the batch recorded WHOSE card this was
                    // at the moment it moved. Falling back to "where does it
                    // sit now" is only for fixtures that seed ids without
                    // moving anything.
                    self.moved_fact(cid)
                        .and_then(|m| m.owner_seat)
                        .or_else(|| self.game_state.locate_card(cid).map(|(seat, _)| seat))
                        .map_or_else(
                            // Unknown owner passes only in the fixture
                            // world (empty turn log). With a populated log
                            // an ownerless pooled id is seeding, not a
                            // placement — it must not satisfy either side's
                            // 「自分のカード」/「相手のカード」 gate.
                            || self.game_state.turn_movements.is_empty(),
                            |owner| owner == target_seat,
                        )
                })
                .collect::<SmallVec<[i16; 8]>>()
        } else {
            moved_source
        }
    }

    /// Destination zone for zone-transition filtering.
    /// Prefer the explicit `destination` field (new pattern), then fall back
    /// to inferring from locations (old pattern: location=source, locations contains dest).
    pub(super) fn moved_dest_zone(condition: &Condition) -> Option<String> {
        condition
            .get_destination()
            .map(|s| s.to_string())
            .or_else(|| {
                condition.get_location().and_then(|src| {
                    condition
                        .get_locations()
                        .and_then(|locs| locs.iter().find(|l| l.as_str() != src).cloned())
                })
            })
    }

    /// 「〜に置かれる」 with ONLY `location` and no `locations` pair:
    /// the parser recorded the zone the card ENTERED. That reading is only
    /// sound for zones a card can be *placed into* — `discard`/`waitroom`
    /// and `energy_zone` (PL!S-bp7-021-L `location: "stage"` is a state
    /// check, not a placement).
    pub(super) fn placement_only_zone_of(condition: &Condition) -> Option<&str> {
        condition
            .get_locations()
            .is_none()
            .then_some(())
            .and_then(|()| condition.get_location())
            .filter(|z| matches!(*z, "discard" | "waitroom" | "energy_zone"))
            .filter(|_| is_moved_source(condition.get_source().unwrap_or("")))
    }

    /// Per-card moved-source predicate: energy pseudo-card,
    /// group/type/blade-heart, cost, hearts, characters, zone-transition
    /// and placement-only zone checks.
    pub(super) fn moved_card_passes(&self, cid: i16, f: &MovedCardFilter<'_>) -> bool {
        let condition = f.condition;
        let card_db = &self.game_state.card_database;
        // Energy is tracked as an anonymous `-1` resource for
        // energy_zone↔energy_deck moves. Count it only when the
        // condition is a zone-change on energy (source+dest) and skip
        // all card-id-dependent filters (there is no real card).
        if cid == -1 {
            return f.is_new_movement && condition.get_resource_type() == Some("energy");
        }
        if let Some(gn) = f.moved_group_name {
            if !util::card_matches_group_str(card_db, cid, Some(gn)) {
                return false;
            }
        }
        let type_ok =
            f.card_type.is_empty() || util::card_matches_type(card_db, cid, Some(f.card_type));
        let has_bh = card_db.get_card(cid).is_some_and(|c| c.has_blade_heart());
        let bh_reject = (f.wants_blade_heart_prop
            && ((f.negate && has_bh) || (!f.negate && !has_bh)))
            || (f.wants_no_blade_heart && has_bh);
        if !type_ok || bh_reject {
            return false;
        }
        // Printed cost bound over the moved set (「コスト9以上」 etc.).
        if let Some(limit) = condition.get_cost_limit() {
            let cost = card_db
                .get_card(cid)
                .and_then(|c| c.cost)
                .unwrap_or(0);
            let op = condition
                .get_cost_limit_operator()
                .map(|o| o.as_str())
                .unwrap_or(">=");
            if !compare_counts(Some(op), cost, limit) {
                return false;
            }
        }
        if !f.hc.is_empty() && !util::card_matches_heart_colors(card_db, cid, f.hc) {
            return false;
        }
        if !util::card_matches_characters(card_db, cid, condition.get_characters()) {
            return false;
        }
        // Zone-transition filter:
        // - For `preceding_moved` / `recently_moved` (`!is_new_movement`, e.g.
        //   葉月 恋, 大沢瑠璃乃), trust the typed destination recorded at move
        //   time (so a second copy firing on the same mill isn't blocked by
        //   the first copy returning a card to hand).
        // - For `source` + `destination` (`is_new_movement`, e.g. Mia Q277,
        //   Stay), the card must STILL occupy `dest` at resolution time (a
        //   mid-mill deck refresh moving Mia back to deck invalidates it).
        if let Some(dest) = f.dest_zone {
            let typed_dest = if !f.is_new_movement {
                self.moved_fact(cid)
                    .map(|m| m.to)
                    .filter(|z| *z != crate::types::ZoneId::Unknown)
            } else {
                None
            };
            let zone_match = if let Some(actual) = typed_dest {
                actual.matches_dest(dest)
            } else {
                match ZoneId::from_str(dest) {
                    Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                        self.game_state.player1.waitroom.cards.contains(&cid)
                            || self.game_state.player2.waitroom.cards.contains(&cid)
                            || (!f.is_new_movement
                                && self.game_state.locate_card(cid).is_none()
                                && (self.game_state.turn_movements.is_empty()
                                    || self.moved_fact(cid).is_some()))
                    }
                    Some(ZoneId::Stage) => {
                        self.game_state.player1.stage.stage.contains(&cid)
                            || self.game_state.player2.stage.stage.contains(&cid)
                    }
                    Some(ZoneId::Hand) => {
                        self.game_state.player1.hand.cards.contains(&cid)
                            || self.game_state.player2.hand.cards.contains(&cid)
                    }
                    Some(ZoneId::EnergyZone) | Some(ZoneId::Energy) => {
                        self.game_state.player1.energy_zone.cards.contains(&cid)
                            || self.game_state.player2.energy_zone.cards.contains(&cid)
                    }
                    Some(ZoneId::Deck) | Some(ZoneId::DeckTop) | Some(ZoneId::DeckBottom) => {
                        self.game_state.player1.main_deck.cards.contains(&cid)
                            || self.game_state.player2.main_deck.cards.contains(&cid)
                    }
                    Some(ZoneId::LiveCardZone) => {
                        self.game_state.player1.live_card_zone.cards.contains(&cid)
                            || self.game_state.player2.live_card_zone.cards.contains(&cid)
                    }
                    Some(ZoneId::SuccessLiveZone) => {
                        self.game_state
                            .player1
                            .success_live_card_zone
                            .cards
                            .contains(&cid)
                            || self
                                .game_state
                                .player2
                                .success_live_card_zone
                                .cards
                                .contains(&cid)
                    }
                    Some(ZoneId::EnergyDeck) => {
                        self.game_state.player1.energy_deck.cards.contains(&cid)
                            || self.game_state.player2.energy_deck.cards.contains(&cid)
                    }
                    Some(ZoneId::UnderMember) => {
                        self.game_state
                            .locate_card(cid)
                            .is_some_and(|(_, zone)| {
                                zone == crate::types::ZoneId::UnderMember
                            })
                    }
                    _ => {
                        // Corpus destinations audited (discard/
                        // energy_deck/under_member/hand/live_card_zone
                        // + the arms above); anything else reaching
                        // here is a parser gap, not a pass.
                        log::warn!(
                            "[MOVEMENT_DEST] unknown destination '{dest}' — failing closed"
                        );
                        false
                    }
                }
            };
            if !zone_match {
                return false;
            }
            // Source-zone verification: also check that the card
            // moved from the expected source zone, not just that
            // it's currently in the destination zone. Catches
            // cases like deck→waitroom when trigger expects
            // stage→waitroom.
            let expected_source = condition.get_location().or_else(|| {
                condition
                    .get_source()
                    .filter(|s| !is_moved_source(s))
            });
            if let Some(src_zone) = expected_source {
                let card_movements: Vec<_> = self
                    .game_state
                    .turn_movements
                    .iter()
                    .filter(|m| m.moved_card_id == cid)
                    .collect();
                if !card_movements.is_empty() {
                    let src_match = card_movements.iter().any(|m| {
                        let src_ok = m.source_zone.matches_source(src_zone);
                        src_ok
                              && m.dest_zone.matches_dest(dest)
                    });
                    if !src_match {
                        return false;
                    }
                } else {
                    // No turn-log entry: fall back to the typed
                    // batch fact's recorded source. A known source
                    // must match; an absent fact with a populated
                    // log is fixture seeding — reject. (Derived
                    // Unknown-zone facts carry no source evidence
                    // either way and pass, as unlogged placements.)
                    match self.moved_fact(cid) {
                        Some(fact)
                            if fact.from != crate::types::ZoneId::Unknown =>
                        {
                            if !fact.from.matches_source(src_zone) {
                                return false;
                            }
                        }
                        Some(_) => {}
                        None => {
                            if !self.game_state.turn_movements.is_empty() {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        // 「…控え室に置かれる」 must mean the card IS IN the waitroom.
        // Read the destination the batch recorded; fall back to the
        // zone the card occupies only when the batch carries none.
        // "Unknown" is not "not there".
        if let Some(placed) = f.placement_only_zone {
            let dest = self
                .moved_fact(cid)
                .map(|m| m.to)
                .filter(|z| *z != crate::types::ZoneId::Unknown)
                .or_else(|| self.game_state.locate_card(cid).map(|(_, zone)| zone));
            if let Some(actual) = dest {
                let in_place = match placed {
                    "discard" | "waitroom" => matches!(
                        actual,
                        crate::types::ZoneId::Waitroom | crate::types::ZoneId::Discard
                    ),
                    other => actual.equivalent(&crate::types::ZoneId::from_source_str(other)),
                };
                if !in_place {
                    log::debug!(
                        "[PRECEDING_MOVED] reject card={} placed_zone={} but dest={:?}",
                        cid,
                        placed,
                        actual
                    );
                    return false;
                }
            } else if self.moved_fact(cid).is_none()
                && !self.game_state.turn_movements.is_empty()
            {
                // No typed fact and unlocatable: nothing evidences
                // this id was placed into `placed` — fixture
                // seeding must not satisfy 「控え室に置かれる」.
                log::debug!(
                    "[PRECEDING_MOVED] reject card={} placed_zone={} but no typed fact and unlocatable",
                    cid,
                    placed
                );
                return false;
            }
        }

        true
    }

    /// Evaluate movement condition — matches jidou auto trigger types:
    ///   on_area_move     ("エリアを移動したとき/するたび")  → movement: "moved"/"moves"
    ///   on_discard_from_stage ("ステージから控え室に置かれたとき") → preceding_moved path
    ///   on_baton_touch    ("バトンタッチして控え室に置かれた") → movement: "baton_touch"
    ///   on_move_or_energy ("エリアを移動するかエネルギーが置かれた") → movement: "moves" + energy check
    ///   on_appear_or_move ("登場か、エリアを移動するたび") → movement: "moves" + appearance check
    /// Core helper: given a slice of PositionChangeEvents, check if any event
    /// matches the condition's filters (self_target, group_names, position).
    /// Used by "position_change", "moved", and "moves" (via entry snapshot).
    pub(super) fn position_event_matches_filters(
        &self,
        events: &[crate::types::PositionChangeEvent],
        condition: &Condition,
    ) -> bool {
        if events.is_empty() {
            return false;
        }
        let card_db = &self.game_state.card_database;
        let pos_names = ["left_side", "center", "right_side"];
        let is_from = condition.get_area_direction() == Some("from");
        events.iter().any(|event| {
            if condition.get_self_target().unwrap_or(false)
                && self.activating_card_id != Some(event.moved_card_id)
            {
                return false;
            }
            if let Some(groups) = self.group_names(condition) {
                if !groups.is_empty()
                    && !groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(
                            card_db,
                            event.moved_card_id,
                            Some(g),
                        )
                    })
                {
                    return false;
                }
            }
            if let Some(req_pos) = self.position(condition).and_then(|p| p.get_position()) {
                let check_pos = if is_from {
                    event.old_position
                } else {
                    event.new_position
                };
                if (check_pos as usize) >= pos_names.len()
                    || pos_names[check_pos as usize] != req_pos
                {
                    return false;
                }
            }
            true
        })
    }

    /// A cost-limited 「〜何人かのカードが動いた場合」 condition is satisfied
    /// when at least one recently moved card's cost compares as the limit says.
    /// A missing move log fails the condition rather than passing it: a
    /// condition about movement cannot be true when nothing moved.
    pub(super) fn moved_cards_match_cost_limit(&self, condition: &Condition) -> bool {
        let Some(cost_limit) = condition.get_cost_limit() else {
            return true;
        };
        let op = condition
            .get_cost_limit_operator()
            .map(|o| o.as_str())
            .unwrap_or(">=");
        // The same pool precedence as every other moved-batch reader here
        // (`preceding_moved_pool_evidence`): the enqueue snapshot is terminal
        // when present. Reading only the live batch would decide the cost
        // filter from a cleared batch (cleared after the first watcher
        // resolves, Q358) or from a LATER, unrelated one.
        let moved = self.preceding_moved_pool_evidence().cards;
        if moved.is_empty() {
            return false;
        }
        moved.iter().any(|&cid| {
            self.game_state
                .card_database
                .get_card(cid)
                .is_some_and(|c| c.cost.is_some_and(|cost| compare_counts(Some(op), cost, cost_limit)))
        })
    }
}
