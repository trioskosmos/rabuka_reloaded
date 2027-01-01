//! Movement, appearance, baton-touch and revealed-card tracking.
//!
//! Split out of `modifiers.rs`: these methods own the per-turn evidence
//! buffers (movement events, appearance lists, revealed-card metadata) that
//! conditions and cost handlers query, separate from constant derivation.

use super::*;
use crate::game_state::EventKind;

impl GameState {
    pub fn clear_area_placement_tracking(&mut self) {
        self.areas_placed_this_turn.clear();
    }

    pub fn record_card_appearance(&mut self, card_id: i16, source: &str) {
        if !self.cards_appeared_this_turn.contains(&card_id) {
            self.cards_appeared_this_turn.push(card_id);
        }
        if !self.recently_appeared_cards.contains(&card_id) {
            self.recently_appeared_cards.push(card_id);
        }
        if !source.is_empty() {
            self.card_appearance_source
                .push((card_id, source.to_string()));
        }
        let seat = self.play_zone_owner_seat(card_id).unwrap_or(0);
        self.emit_caused_event(seat, seat, EventKind::Appeared { card: card_id });
    }

    pub fn has_card_appeared_this_turn(&self, card_id: i16) -> bool {
        self.cards_appeared_this_turn.contains(&card_id)
    }

    pub fn get_card_appearance_source(&self, card_id: i16) -> Option<&str> {
        self.card_appearance_source
            .iter()
            .find(|(k, _)| k == &card_id)
            .map(|(_, v)| v.as_str())
    }

    pub fn clear_auto_ability_trigger_tracking(&mut self) {
        self.auto_ability_trigger_counts.clear();
    }

    pub fn record_baton_touch(&mut self, player_id: &str, arriving_card_id: Option<i16>) {
        if player_id == "p1" {
            self.baton_touch_count_p1 += 1;
        } else {
            self.baton_touch_count_p2 += 1;
        }
        if let Some(cid) = arriving_card_id {
            self.baton_touch_arriving_card_ids.push(cid);
            let seat = if player_id == "p1" { 0 } else { 1 };
            self.emit_shadow(
                seat,
                seat,
                EventKind::BatonTouch {
                    seat,
                    arriving: cid,
                    replaced: self.baton_touch_replaced_member_id,
                },
            );
        }
    }

    /// Record one baton arrival with the members it displaced (1 for a
    /// single touch, 2 for a double). Turn-scoped like the arriving-ids
    /// history; cleared only at the turn rollover.
    pub fn record_baton_touch_arrival(&mut self, arriving_card_id: i16, replaced: &[i16]) {
        self.baton_touch_arrivals
            .push((arriving_card_id, replaced.iter().copied().collect()));
        log::debug!(
            "[BATON_ARRIVAL_REC] arriving={} replaced={:?}",
            arriving_card_id,
            replaced
        );
    }

    pub fn get_baton_touch_count(&self, player_id: &str) -> u8 {
        if player_id == "p1" {
            self.baton_touch_count_p1
        } else {
            self.baton_touch_count_p2
        }
    }

    pub fn clear_baton_touch_tracking(&mut self) {
        self.baton_touch_count_p1 = 0;
        self.baton_touch_count_p2 = 0;
        self.baton_touch_arriving_card_ids.clear();
        self.baton_touch_arrivals.clear();
        self.baton_touch_zero_cost = false;
        self.baton_touch_replaced_member_cost = None;
        self.baton_touch_replaced_member_id = None;
        self.baton_touch_arriving_card_id = None;
    }

    /// Reset only the PLAY-scoped baton state (replaced-member identity/cost,
    /// zero-cost flag, last arriving id). Turn-scoped history — arriving ids
    /// and per-player counts — is intentionally preserved across plays within
    /// the turn: 「このターン中にバトンタッチして登場したメンバーが2人以上」
    /// requires two separate baton plays to ACCUMULATE
    /// (PL!HS-bp2-023-L / PL!HS-bp2-025-L). Full clearing remains at the
    /// Active-phase boundary via reset_keyword_tracking.
    pub fn clear_play_scoped_baton_touch(&mut self) {
        self.baton_touch_zero_cost = false;
        self.baton_touch_replaced_member_cost = None;
        self.baton_touch_replaced_member_id = None;
        self.baton_touch_arriving_card_id = None;
    }

    pub fn record_card_movement(&mut self, card_id: i16) {
        self.cards_moved_this_turn.push(card_id);
    }

    /// Record a stage-area→stage-area position change: the cards that swapped
    /// slots, the resulting events, and the movement bookkeeping.
    ///
    /// Three branches of `execute_position_change` (an explicit
    /// `source_position`, a named `target_member`, and the `this_member` case)
    /// each wrote this out in full. The sequencing is load-bearing, which is
    /// the reason it is one function rather than three copies:
    ///
    /// 1. the two `PositionChangeEvent`s are pushed BEFORE `push_movement_event`,
    ///    because that call consumes the recently-moved snapshot and arms the
    ///    opponent-caused watcher trigger;
    /// 2. the source card is pushed unconditionally while the target is
    ///    guarded, because the source slot is checked non-empty by the caller
    ///    while the target slot may legitimately be empty.
    ///
    /// `source_id` / `target_id` are `-1` when that slot holds no member. Only
    /// real cards are recorded as moved or given events — the `source_position`
    /// branch used to push its target id unguarded, so an empty target slot
    /// recorded a literal `-1` into `cards_moved_this_turn`.
    pub fn record_stage_position_swap(
        &mut self,
        source_id: i16,
        source_index: u8,
        target_id: i16,
        target_index: u8,
    ) {
        if target_id != -1 {
            self.record_card_movement(target_id);
        }
        if source_id != -1 {
            self.record_card_movement(source_id);
        }
        let mover_pid = self
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_default();
        if source_id != -1 {
            self.position_change_events
                .push(crate::types::PositionChangeEvent {
                    moved_card_id: source_id,
                    old_position: source_index,
                    new_position: target_index,
                    cause_card_id: self.activating_card,
                    cause_player_id: mover_pid.as_str().into(),
                    effect_only: true,
                });
        }
        if target_id != -1 {
            self.position_change_events
                .push(crate::types::PositionChangeEvent {
                    moved_card_id: target_id,
                    old_position: target_index,
                    new_position: source_index,
                    cause_card_id: self.activating_card,
                    cause_player_id: mover_pid.as_str().into(),
                    effect_only: true,
                });
        }
        self.push_movement_event(
            source_id,
            "stage",
            "stage",
            self.activating_card,
            &mover_pid,
            true,
        );
        if target_id != -1 {
            self.push_movement_event(
                target_id,
                "stage",
                "stage",
                self.activating_card,
                &mover_pid,
                true,
            );
        }
    }

    /// Typed movement recorder (C2): zones arrive as `ZoneId`, so no string
    /// conversion or re-parse happens on this path. Semantics are preserved
    /// exactly from the former `as_str`/`from_source_str` round-trip,
    /// including its one lossy step: `EnergyZone` canonicalizes to `Energy`
    /// (the round-trip collapsed it). Un-collapsing that alias needs a
    /// watcher audit — see the C2 note in docs/POST_TECH_DEBT.md.
    pub fn push_movement_event_typed(
        &mut self,
        moved_card_id: i16,
        source_zone: crate::types::ZoneId,
        dest_zone: crate::types::ZoneId,
        cause_card_id: Option<i16>,
        cause_player_id: &str,
        effect_only: bool,
    ) {
        let src = Self::canonical_movement_zone(source_zone);
        let dst = Self::canonical_movement_zone(dest_zone);
        let left_stage =
            src == crate::types::ZoneId::Stage && dst != crate::types::ZoneId::Stage;
        self.push_movement_event_inner(
            moved_card_id,
            src,
            dst,
            source_zone.as_str(),
            left_stage,
            cause_card_id,
            cause_player_id,
            effect_only,
        )
    }

    fn canonical_movement_zone(zone: crate::types::ZoneId) -> crate::types::ZoneId {
        match zone {
            crate::types::ZoneId::EnergyZone => crate::types::ZoneId::Energy,
            other => other,
        }
    }

    /// String movement recorder. Parses both zones once (with alias-drift
    /// logging), then delegates to the shared inner recorder. Also syncs
    /// `recently_moved_typed`/`recently_moved_from_zone` for backward compat.
    pub fn push_movement_event(
        &mut self,
        moved_card_id: i16,
        source_zone: &str,
        dest_zone: &str,
        cause_card_id: Option<i16>,
        cause_player_id: &str,
        effect_only: bool,
    ) {
        // Alias drift detection — Unknown means the caller used a raw string
        // that ZoneId::from_str doesn't recognise; log loudly so watchers
        // don't silently die. (Typed callers skip both parses entirely.)
        let src_id = crate::types::ZoneId::from_source_str(source_zone);
        let dst_id = crate::types::ZoneId::from_source_str(dest_zone);
        if src_id == crate::types::ZoneId::Unknown || dst_id == crate::types::ZoneId::Unknown {
            log::debug!(
                "[MOVEMENT_ALIAS_DRIFT] unknown zone raw src='{}' dst='{}' -> src={:?} dst={:?}",
                source_zone,
                dest_zone,
                src_id,
                dst_id
            );
        }
        let left_stage = source_zone == "stage" && dest_zone != "stage";
        self.push_movement_event_inner(
            moved_card_id,
            src_id,
            dst_id,
            source_zone,
            left_stage,
            cause_card_id,
            cause_player_id,
            effect_only,
        )
    }

    fn push_movement_event_inner(
        &mut self,
        moved_card_id: i16,
        src_id: crate::types::ZoneId,
        dst_id: crate::types::ZoneId,
        from_zone_str: &str,
        left_stage: bool,
        cause_card_id: Option<i16>,
        cause_player_id: &str,
        effect_only: bool,
    ) {

        self.movement_event_counter = self.movement_event_counter.wrapping_add(1);
        // `cause_player_id` is the larger per-movement allocation, not
        // `recently_moved_from_zone`: it is a `String`, and the event built here is
        // cloned twice below (batch_movements, turn_movements), so each movement
        // allocates and frees that player id two or three times. The clones would be free if the field were the
        // codebase's existing `compat::ArcStr`, which is refcounted - the `==`
        // comparisons and the two `.as_str()` readers already work unchanged.
        //
        // Not done here: `cause_player_id` appears at 29 sites across game_state,
        // ability and core, so this is a mechanical type change rather than a local
        // fix, and it has no correctness impact - only allocation count. Recorded
        // so it is not rediscovered as if it were new.
        let event = crate::types::MovementEvent {
            moved_card_id,
            source_zone: src_id,
            dest_zone: dst_id,
            // Recorded here, once, from the zones the card now occupies —
            // the only moment where "whose card is this" is unambiguous and
            // cheap. Prefer non-deck physical zones (`owner_of_card`) so an
            // aliased copy sitting in the other player's main_deck cannot
            // shadow a card that hasn't been pushed to its destination yet;
            // fall back to `cause_player_id` when known, then `locate_card`.
            owner_seat: self
                .owner_of_card(moved_card_id)
                .map(|p| if core::ptr::eq(p, &self.player1) { 0 } else { 1 })
                .or_else(|| {
                    if cause_player_id == self.player1.id || cause_player_id == "p1" {
                        Some(0)
                    } else if cause_player_id == self.player2.id || cause_player_id == "p2" {
                        Some(1)
                    } else {
                        self.locate_card(moved_card_id).map(|(seat, _)| seat)
                    }
                }),
            cause_card_id,
            // `ArcStr`, not `String`. This runs once per card movement and the event built here is
        // cloned into `batch_movements` and `turn_movements`, so a `String` field
        // allocated and freed that player id two or three times per movement.
        // `ArcStr` makes every one of those a refcount bump.
        // `ArcStr` already has `From<&str>`, `PartialEq<&str>`, `AsRef<str>` and `Display`,
        // so the comparisons and the two `.as_str()` readers are unchanged.
        cause_player_id: cause_player_id.into(),
            effect_only,
            timestamp: self.movement_event_counter,
        };
        // Track turn-level ALL-zone movement for ability triggers.
        // C5: single stored copy — the batch is a cursor window into this
        // log (`batch_movements()`), no second clone per movement.
        self.turn_movements.push(event.clone());
        // Public-hand observation (belief input): entering a hand FROM a
        // public zone is opponent-visible; leaving the hand ends the
        // knowledge. Deck→hand is private and never recorded.
        if let Some(seat) = event.owner_seat {
            use crate::types::ZoneId;
            let from_public = matches!(
                src_id,
                ZoneId::Waitroom
                    | ZoneId::Discard
                    | ZoneId::Stage
                    | ZoneId::SuccessLiveZone
                    | ZoneId::SuccessZone
                    | ZoneId::LiveCardZone
                    | ZoneId::RevealedCards
                    | ZoneId::Energy
                    | ZoneId::EnergyZone
            );
            let seat = seat as usize;
            if dst_id == ZoneId::Hand && from_public {
                self.publicly_seen_hand_cards[seat].push(moved_card_id);
            } else if src_id == ZoneId::Hand {
                if let Some(pos) = self.publicly_seen_hand_cards[seat]
                    .iter()
                    .position(|&c| c == moved_card_id)
                {
                    self.publicly_seen_hand_cards[seat].remove(pos);
                }
            }
        }
        // Card left the stage → its gained abilities no longer apply
        if left_stage {
            self.clear_gained_abilities_for_card(moved_card_id);
            // Q59: leaving the stage (to any non-stage zone) makes the
            // returning instance a NEW card for ターン1回 purposes — its
            // consumed uses this turn reset. Stage↔stage moves keep the
            // count (dest == "stage" excluded here).
            let turn = self.turn_number;
            self.turn_limited_abilities_used
                .retain(|&(cid, _, t), _| !(cid == moved_card_id && t == turn));
        }
        // Typed batch entry: owner and both zones, in movement order.
        self.recently_moved_typed
            .get_or_insert_with(SmallVec::new)
            .push(crate::types::MovedCard {
                card_id: moved_card_id,
                owner_seat: event.owner_seat,
                from: src_id,
                to: dst_id,
            });
        // This runs once per movement, and a batch almost always moves cards out of
        // the same zone, so the unconditional `to_string()` re-allocated for a value
        // that was already stored. Compared before assigning: the write is identical,
        // the allocation is not.
        if self.recently_moved_from_zone.as_deref() != Some(from_zone_str) {
            self.recently_moved_from_zone = Some(from_zone_str.to_string());
        }
        // Track turn-level area movement (stage-area-to-stage-area). E1: no
        // separate vec anymore — the derived view filters turn_movements
        // (already pushed above) through the same typed predicate.
        let is_area_move = Self::is_turn_area_move(&event);
        if is_area_move {
            log::debug!(
                "[AREA_MOVE_RECORDED] card={} cause={} owner_p1={} owner_p2={}",
                moved_card_id,
                event.cause_player_id,
                self.player1.contains_card(moved_card_id),
                self.player2.contains_card(moved_card_id)
            );
            self.position_change_occurred_this_turn = true;
            let seat = event.owner_seat.unwrap_or(0);
            let cause_seat = if event.cause_player_id == self.player2.id.as_str() { 1 } else { 0 };
            self.emit_caused_event(seat, cause_seat, EventKind::AreaMoved { card: moved_card_id });
            // Opponent-caused trigger arm: 「(対戦相手のカードの効果でも
            // 発動する。)」 — when the CAUSER is not the moved card's owner,
            // arm that owner's marked watchers right here, while the cause
            // is unambiguous and before any batch state is cleared.
            let caused_by_opponent = (self.player1.contains_card(moved_card_id)
                && event.cause_player_id != self.player1.id.as_str())
                || (self.player2.contains_card(moved_card_id)
                    && event.cause_player_id != self.player2.id.as_str());
            if caused_by_opponent {
                self.fire_opponent_cause_watchers_for_move(
                    moved_card_id,
                    &event.cause_player_id,
                );
            }
        } else {
            let seat = event.owner_seat.unwrap_or(0);
            let cause_seat = if event.cause_player_id == self.player2.id.as_str() { 1 } else { 0 };
            self.emit_caused_event(
                seat,
                cause_seat,
                EventKind::CardMoved {
                    card: moved_card_id,
                    from: src_id,
                    to: dst_id,
                },
            );
            // An effect-driven placement into the energy zone or under a
            // member is also an `EnergyPlaced` fact for energy watchers.
            if event.effect_only
                && matches!(
                    dst_id,
                    crate::types::ZoneId::Energy
                        | crate::types::ZoneId::EnergyZone
                        | crate::types::ZoneId::UnderMember
                )
            {
                self.emit_caused_event(
                    seat,
                    cause_seat,
                    EventKind::EnergyPlaced {
                        card: moved_card_id,
                        seat,
                        under_member: dst_id == crate::types::ZoneId::UnderMember,
                    },
                );
            }
        }
        // Track in cards_moved_this_turn for fast O(1) lookups
        self.cards_moved_this_turn.push(moved_card_id);
    }

    /// Rule 10.5.3-10.5.4: record the movement events for the under-cards
    /// recycled when a member leaves its area. Member cards under the
    /// member are placed to the waitroom (10.5.3); energy cards under
    /// the member are placed to the energy deck (10.5.4). Both are
    /// placements (置きます) the 「…控え室に置かれたとき」 watchers
    /// (e.g. 恋の自動) read off the turn movement log, so they must be
    /// recorded like any other placement. The under-cards were in the
    /// `under_member` zone (see `place_energy_under_member_selected`),
    /// so that is the source zone. `cause_card_id` is the card whose
    /// departure triggered the recycling (the baton-touch arrival or the
    /// effect's activating card), matching the cause recorded for the
    /// departing member itself.
    pub fn record_under_card_recycling(
        &mut self,
        player_id: &str,
        member_under: &[i16],
        energy_under: &[i16],
        cause_card_id: Option<i16>,
    ) {
        for &cid in member_under {
            self.push_movement_event_typed(
                cid,
                crate::types::ZoneId::UnderMember,
                crate::types::ZoneId::Waitroom,
                cause_card_id,
                player_id,
                false,
            );
        }
        for &cid in energy_under {
            self.push_movement_event_typed(
                cid,
                crate::types::ZoneId::UnderMember,
                crate::types::ZoneId::EnergyDeck,
                cause_card_id,
                player_id,
                false,
            );
        }
    }

    pub fn has_card_moved_this_turn(&self, card_id: i16) -> bool {
        self.cards_moved_this_turn.iter().any(|x| x == &card_id)
    }

    /// R1 choke point: the ONLY way effect/choice code may write the
    /// recently-batch scratch views (`recently_moved_cards` /
    /// `recently_moved_from_zone`). Centralizing these writes means the
    /// planned unification (deriving them from the event log, deleting the
    /// shadow fields) touches this method alone instead of a dozen sites.
    pub fn set_recently_moved_batch(
        &mut self,
        cards: SmallVec<[i16; 4]>,
        from_zone: Option<&str>,
    ) {
        // Derive the typed twin from this turn's movement log. The batch
        // writer is handed cards that ALREADY moved, so the log is the only
        // place that still knows where each one went — a bare id list cannot
        // say whether a card reached the waitroom or the success live zone,
        // which is exactly the conflation that let P1's 葉月恋 fire on a live
        // card placed into `success_live_card_zone`.
        //
        // A card with no log entry keeps `owner_seat: None` / `to: Unknown`.
        // The condition layer treats those as "ask the zones", never as facts,
        // so fixtures that seed ids without moving anything keep working.
        let typed: SmallVec<[crate::types::MovedCard; 4]> = cards
            .iter()
            .map(|&card_id| self.moved_fact_from_log(card_id))
            .collect();
        self.write_batch_views(typed, from_zone);
    }

    /// The one place the batch views (typed entries + from-zone marker)
    /// are written together (E1). Both `set_recently_moved_batch*`
    /// writers go through here. The id list readers used to consult is
    /// derived from the typed entries by `recently_moved_cards()`.
    fn write_batch_views(
        &mut self,
        typed: SmallVec<[crate::types::MovedCard; 4]>,
        from_zone: Option<&str>,
    ) {
        self.recently_moved_typed = Some(typed);
        // Same guard as push_movement_event: this is the batch-level writer, called
        // once per batch rather than once per card, so the allocation matters far
        // less here — kept for consistency rather than for the profile.
        if let Some(z) = from_zone {
            if self.recently_moved_from_zone.as_deref() != Some(z) {
                self.recently_moved_from_zone = Some(z.to_string());
            }
        }
    }

    /// Best known fact about `card_id` from this turn's movement log.
    ///
    /// Falls back to an entry with no owner and `ZoneId::Unknown` destinations
    /// when the log has nothing — the caller must then consult the zones.
    pub(crate) fn moved_fact_from_log(&self, card_id: i16) -> crate::types::MovedCard {
        match self
            .turn_movements
            .iter()
            .rev()
            .find(|m| m.moved_card_id == card_id)
        {
            Some(m) => crate::types::MovedCard {
                card_id,
                owner_seat: m.owner_seat,
                from: m.source_zone,
                to: m.dest_zone,
            },
            None => crate::types::MovedCard {
                card_id,
                owner_seat: None,
                from: crate::types::ZoneId::Unknown,
                to: crate::types::ZoneId::Unknown,
            },
        }
    }

    /// Best known fact about `card_id` right now: this turn's movement log
    /// first, then the zone the card actually occupies.
    ///
    /// Use this at the moment a batch is BUILT (immediately after the
    /// placements), where reading the zone is not a guess — it is the
    /// authoritative result of the placement that just happened. That is what
    /// lets the post-live-placement batch keep a success-zone placement and a
    /// waitroom sweep apart instead of merging them into one id list.
    pub(crate) fn moved_fact_now(&self, card_id: i16) -> crate::types::MovedCard {
        let mut fact = self.moved_fact_from_log(card_id);
        if fact.to == crate::types::ZoneId::Unknown {
            if let Some((seat, zone)) = self.locate_card(card_id) {
                fact.to = zone;
                if fact.owner_seat.is_none() {
                    fact.owner_seat = Some(seat);
                }
            }
        }
        fact
    }

    /// Replace the batch with entries that already carry owner and both zones.
    ///
    /// Use this when the caller knows the destinations and the movement log
    /// does not (the post-live-placement batch: the success-zone placement is
    /// not logged as a movement, so deriving would leave it Unknown). Mixing
    /// two destinations into one id list is what made the batch unusable for
    /// destination-sensitive conditions.
    pub fn set_recently_moved_batch_typed(
        &mut self,
        entries: SmallVec<[crate::types::MovedCard; 4]>,
        from_zone: Option<&str>,
    ) {
        self.write_batch_views(entries, from_zone);
    }

    /// R1 choke point companion: clears the recently-batch scratch views.
    pub fn clear_recently_moved_batch(&mut self) {
        self.recently_moved_typed = None;
        self.recently_moved_from_zone = None;
    }

    /// Accumulate cards into the current recently-batch WITHOUT resetting the
    /// from-zone marker (any_number re-prompt pattern: each answered prompt
    /// adds its moves to the same logical batch). Duplicates are significant:
    /// identical copy ids can legitimately move more than once.
    pub fn accumulate_recently_moved(&mut self, card_ids: &[i16]) {
        let typed: SmallVec<[crate::types::MovedCard; 4]> = card_ids
            .iter()
            .map(|&card_id| self.moved_fact_from_log(card_id))
            .collect();
        self.recently_moved_typed
            .get_or_insert_with(SmallVec::new)
            .extend(typed);
    }

    pub fn clear_card_movement_tracking(&mut self) {
        self.cards_moved_this_turn.clear();
        self.turn_movements.clear();
        self.batch_start = 0;
        self.cards_appeared_this_turn.clear();
        // 「このターン中に…」 is a per-turn history, so it turns over with the other
        // per-turn trackers. Left uncleared, an activation from a previous turn would
        // keep satisfying PL!-pb2-010-P＋ and PL!-pb2-040-L forever.
        self.cards_activated_this_turn.clear();
        // Same turnover for PL!-pb2-021-N: 「コストを支払う」 is a per-turn event, and a cost
        // paid on a previous turn must not keep firing her 自動.
        self.cards_paid_cost_this_turn.clear();
        // `card_appearance_source` must turn over with `cards_appeared_this_turn`:
        // the appearance-source condition reads the two as a pair
        // (`ability/condition/card.rs`, `get_card_appearance_source` compared
        // against the expected 登場元). It was never cleared, and
        // `get_card_appearance_source` returns the FIRST match — so once a card
        // had appeared from one zone anywhere in the game, that zone's source
        // answered the condition forever, and a later appearance from a
        // different zone could never match. The C port clears it
        // (`engine_c_wip/src/core/tracking.c`); Rust never did.
        self.card_appearance_source.clear();
        // E1: turn_area_movements was derived from turn_movements and turned
        // over with it (cleared above) — no separate clear needed.
        // 「このターン中にバトンタッチして登場した…」 spans BOTH players'
        // main phases in the round. It was cleared in reset_keyword_tracking,
        // which runs at every Active-phase entry, so first-attacker arrivals
        // vanished before live start (PL!HS-bp2-021-L). Play-scoped fields are
        // already reset between plays; full history turns over only here.
        self.clear_baton_touch_tracking();
        // Opponent-cause watcher dedupe is turn-scoped: a given move can arm
        // a marked watcher once, and the set resets with the movement data.
        self.mods.clear_opp_cause_fired();
    }

    pub fn remove_revealed_card(&mut self, card_id: i16) {
        log::debug!("[REMOVE_REVEALED] card={} before={}", card_id, self.revealed_cards.len());
        if let Some(index) = self.revealed_cards.iter().position(|id| *id == card_id) {
            self.revealed_cards.remove(index);
            if index < self.revealed_card_meta.len() {
                self.revealed_card_meta.remove(index);
            }
        }
    }

    /// Remove the card at `index` together with its meta entry, keeping the
    /// two vectors prefix-aligned. Returns `None` when out of bounds.
    pub fn remove_revealed_at(&mut self, index: usize) -> Option<i16> {
        if index >= self.revealed_cards.len() {
            return None;
        }
        let card_id = self.revealed_cards.remove(index);
        if index < self.revealed_card_meta.len() {
            self.revealed_card_meta.remove(index);
        }
        Some(card_id)
    }

    /// Remove every occurrence of `card_id` from the revealed pool, moving the
    /// meta entries out in lockstep. Returns the meta of the FIRST removed
    /// occurrence so a caller that puts the card back can re-attach it;
    /// `None` when the card was absent or had no tracked meta.
    pub fn remove_revealed_card_all(&mut self, card_id: i16) -> Option<RevealedCardMeta> {
        log::debug!(
            "[REMOVE_REVEALED_ALL] card={} before={}",
            card_id,
            self.revealed_cards.len()
        );
        let mut first_meta = None;
        let mut index = 0;
        while index < self.revealed_cards.len() {
            if self.revealed_cards[index] == card_id {
                self.revealed_cards.remove(index);
                if index < self.revealed_card_meta.len() {
                    let meta = self.revealed_card_meta.remove(index);
                    if first_meta.is_none() {
                        first_meta = Some(meta);
                    }
                }
            } else {
                index += 1;
            }
        }
        first_meta
    }

    /// Give every revealed card a meta slot by appending owner-less entries
    /// for the untracked tail (raw pushes). Run before re-adding cards so the
    /// appended meta lands next to its own card.
    pub fn pad_revealed_meta_tail(&mut self) {
        while self.revealed_card_meta.len() < self.revealed_cards.len() {
            self.revealed_card_meta.push(RevealedCardMeta {
                source: None,
                is_private: false,
                owner: None,
                reveal_type: RevealType::Untracked,
            });
        }
    }

    pub fn remove_revealed_cost_card(&mut self, card_id: i16) {
        if let Some(index) = self
            .revealed_cost_cards
            .iter()
            .position(|id| *id == card_id)
        {
            self.revealed_cost_cards.remove(index);
            if index < self.revealed_cost_card_meta.len() {
                self.revealed_cost_card_meta.remove(index);
            }
        }
    }

    pub fn clear_revealed_cards(&mut self) {
        log::debug!("[CLEAR_REVEALED] n={}", self.revealed_cards.len());
        self.revealed_cards.clear();
        self.revealed_card_meta.clear();
    }

    /// Materialize TRUE-limbo snapshot cards to their owner's waitroom
    /// before a snapshot clear: limbo kinds (Yell/ReYell/Untracked),
    /// located in no physical zone. In-place reveals (Ability/Cost)
    /// already live in a real zone and are skipped; cards another effect
    /// already re-homed are located and skipped. Must run BEFORE any
    /// `clear_revealed_cards` that can fire while limbo cards exist
    /// (re-yell entry, LiveCardSet boundary clears) — the snapshot is
    /// their only record, and clearing it strands them in no zone
    /// (arena conservation gate, 1FX70/2V22R chained-re-yell decks).
    pub fn materialize_limbo_revealed(&mut self) {
        let mut limbo: Vec<(u8, i16)> = Vec::new();
        for (idx, &cid) in self.revealed_cards.iter().enumerate() {
            let meta = self.revealed_card_meta.get(idx);
            let in_place = meta.is_some_and(|m| {
                matches!(
                    m.reveal_type,
                    crate::game_state::RevealType::Ability
                        | crate::game_state::RevealType::Cost
                )
            });
            if in_place || self.locate_card(cid).is_some() {
                continue;
            }
            let Some(seat) = meta.and_then(|m| m.owner) else {
                // Fail closed (D41): an ownerless limbo card previously
                // materialized into P1's waitroom (`unwrap_or(0)`) — a
                // silent wrong-seat placement if it was the opponent's.
                // Visible loss (stays in the revealed pool, error logged)
                // beats silent misplacement; producers record owners via
                // `push_revealed_card`.
                log::error!(
                    "[MATERIALIZE_LIMBO] ownerless limbo card {} — not materialized",
                    cid
                );
                continue;
            };
            limbo.push((seat, cid));
        }
        if !limbo.is_empty() {
            log::debug!(
                "[MATERIALIZE_LIMBO] draining {} limbo snapshot cards: {:?}",
                limbo.len(),
                limbo
            );
            for (seat, cid) in limbo {
                if seat == 0 {
                    self.player1.waitroom.add_card(cid);
                } else {
                    self.player2.waitroom.add_card(cid);
                }
            }
        }
    }

    pub fn remove_from_source_hands(&mut self, card_ids: &[i16]) {
        let mut seen = HashSet::<i16>::default();
        for &cid in card_ids {
            if !seen.insert(cid) {
                continue;
            }
            // Only remove from hand if the card was from a cost reveal
            // (tracked in revealed_cost_cards). Non-cost reveals (deck peek, etc.)
            // should NOT remove from hand.
            if !self.revealed_cost_cards.contains(&cid) {
                continue;
            }
            for player in [&mut self.player1, &mut self.player2] {
                if let Some(pos) = player.hand.cards.iter().position(|&c| c == cid) {
                    player.hand.remove_card(pos);
                    break;
                }
            }
        }
    }
    pub fn clear_gained_abilities_for_card(&mut self, card_id: i16) {
        self.constant_gained_abilities.remove(&card_id);
        self.gained_abilities.remove(&card_id);
        self.gained_card_abilities.remove(&card_id);
        self.gained_ability_sources.remove(&card_id);
    }

    /// Single choke point for zone-exit cleanup (rule 4.1.4: a card that
    /// changes zones is a NEW card — all runtime state resets). Clears both
    /// the modifier tables and any runtime-gained abilities. Zone-exit paths
    /// MUST route through this instead of picking individual clears.
    pub fn on_cards_left_zones(&mut self, cards: &[i16]) {
        for &card_id in cards {
            if card_id == -1 {
                continue;
            }
            self.mods.clear_all_for_card(card_id);
            self.clear_gained_abilities_for_card(card_id);
        }
    }
}
