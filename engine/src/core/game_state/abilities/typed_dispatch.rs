//! Event-driven dispatch for the migrated `自動` families (gate 2).
//!
//! `CardMoved`, `AreaMoved` and `Oriented` are armed from the typed
//! [`Event`] stream via [`SubscriberIndex`] and deduped by [`FireLog`],
//! replacing the per-site `watch_mask.intersects(active_mask)` walk for
//! those families. Subscribers are collected in legacy site order
//! (stage slots 0..3, live zone, off-board moved batch) so enqueue order —
//! and therefore ability resolution order — is bit-for-bit identical to
//! the legacy scan while the remaining families migrate in gate 3.

use crate::ability::condition::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::card::{Condition, Multiplicity, SubscriptionKind, WatchMask};
use crate::core::game_state::{Event, EventId, EventKindTag, GameState, Subscriber, EVENT_KIND_COUNT};
use smallvec::SmallVec;

/// Every `自動` family migrated to typed dispatch (gates 2–3), plus the
/// always-armed `STATE_INVARIANT` family.
pub(crate) const MIGRATED_MASK: WatchMask = WatchMask(0xFFF);

impl GameState {
    /// Shared condition prefilter + self-moved guard (replaces the duplicated
    /// `scan_cond_skip!` macro). `live_two_loc` preserves the live-zone-only
    /// else-if branch of the former two-loop scanner.
    pub(crate) fn cond_prefilter_skip(
        &mut self,
        cond: &Condition,
        card_id: i16,
        watch_mask: WatchMask,
        moved_cards: &[i16],
        live_two_loc: bool,
    ) -> bool {
        let mut skip = false;
        if Self::needs_dispatch_prefilter(watch_mask, cond) {
            let saved = self.activating_card;
            self.activating_card = Some(card_id);
            let ctx = ConditionContext::with_moved_cards(self, moved_cards);
            let passes = ctx.evaluate_condition(cond);
            self.activating_card = saved;
            if !passes {
                skip = true;
            }
        } else if live_two_loc
            && cond.get_self_target().unwrap_or(false)
            && cond.get_locations().is_some_and(|l| l.len() == 2)
        {
            skip = true;
        }
        if !skip
            && cond.get_self_target().unwrap_or(false)
            && cond.get_movement() == Some("moved")
            && cond.get_locations().is_none_or(|l| l.len() < 2)
            && !moved_cards.contains(&card_id)
        {
            skip = true;
        }
        skip
    }

    /// Legacy site rank for `card_id` on `player_id`'s board:
    /// `0*3 + slot` for stage, `100 + index` for live zone,
    /// `200 + index` for off-board moved cards. Keeping this order is what
    /// makes the event-driven path a drop-in replacement.
    pub(crate) fn site_rank(&self, player_id: &str, card_id: i16, moved_cards: &[i16]) -> Option<usize> {
        let p = if player_id == self.player1.id {
            &self.player1
        } else {
            &self.player2
        };
        if let Some(slot) = p.stage.stage.iter().position(|&cid| cid == card_id && cid != -1) {
            return Some(slot);
        }
        if let Some(idx) = p.live_card_zone.cards.iter().position(|&cid| cid == card_id) {
            return Some(100 + idx);
        }
        if self.off_board_owner(card_id) == Some(player_id) {
            if let Some(idx) = moved_cards.iter().position(|&cid| cid == card_id) {
                return Some(200 + idx);
            }
        }
        None
    }

    /// Compute the `ライブ成功時` per-event claim and the batch claim for one
    /// subscriber. Returns `(claimed, ls_key)`; `ls_key` is recorded by the
    /// caller after the scan (recording mutates `self`).
    #[allow(clippy::too_many_arguments)]
    fn claim_typed_fire(
        &mut self,
        sub: &Subscriber,
        watch_mask: WatchMask,
        multiplicity: u8,
        skip_key: Option<u32>,
        same_batch: bool,
        batch_event: EventId,
        ls_claimed: &mut SmallVec<[u32; 4]>,
        to_enqueue: &mut SmallVec<[(usize, i16, usize); 8]>,
        rank: usize,
    ) -> bool {
        let num_key = sub.key;
        if watch_mask.contains(WatchMask::LIVE_SUCCESS) {
            if self
                .live_success_fired_keys
                .iter()
                .any(|&(k, s)| k == num_key && s == self.live_success_claim_side)
            {
                return false;
            }
            ls_claimed.push(num_key);
        }
        // Bridge: the typed path owns FireLog; `this_batch_triggered_ability_ids`
        // stays in sync for the families that have not migrated yet (gate 4
        // deletes the mirror).
        let _ = batch_event;
        if !self.fire_log.claim(num_key, self.current_batch_event, 0) {
            return false;
        }
        if !Self::claim_batch_key(
            &mut self.this_batch_triggered_ability_ids,
            num_key,
            skip_key,
            same_batch,
        ) {
            return false;
        }
        for _ in 0..multiplicity {
            to_enqueue.push((rank, sub.card_id, sub.ability_idx as usize));
        }
        true
    }

    /// Drain the emitted events for the migrated families, look up their
    /// subscribers in the inverted index, evaluate the predicate and record
    /// claims in `FireLog`. Returns `(to_enqueue in legacy order, ls_claimed)`.
    pub(crate) fn dispatch_typed_migrated(
        &mut self,
        player_id: &str,
        moved_cards: &[i16],
        events: &[Event],
        active_mask: WatchMask,
        skip_key: Option<u32>,
        same_batch: bool,
    ) -> (SmallVec<[(i16, usize); 8]>, SmallVec<[u32; 4]>) {
        let mut to_enqueue: SmallVec<[(usize, i16, usize); 8]> = SmallVec::new();
        let mut ls_claimed: SmallVec<[u32; 4]> = SmallVec::new();
        let migrated_active = active_mask.intersects(MIGRATED_MASK);
        if !migrated_active {
            return (
                SmallVec::new(),
                SmallVec::new(),
            );
        }
        let batch_event = events
            .iter()
            .find(|e| e.kind.watch_mask().intersects(MIGRATED_MASK))
            .map(|e| e.id)
            .unwrap_or(EventId(0));

        // Collect candidate subscribers from the index for each migrated tag
        // touched by this batch. Copy out of `self` to release the borrow
        // before evaluating conditions (which need `&mut self`).
        let mut candidates: SmallVec<[Subscriber; 64]> = SmallVec::new();
        let mut seen: SmallVec<[u32; 64]> = SmallVec::new();
        // Off-board moved cards were scanned against the full active mask in
        // the legacy `ZONE_CHANGE` loop, so collect every tag's subscribers
        // plus the always-armed state-invariant subscribers and filter by
        // site rank + active mask below.
        const ALL_TAGS: [EventKindTag; EVENT_KIND_COUNT] = [
            EventKindTag::PlacedInSuccess,
            EventKindTag::DeckRefreshed,
            EventKindTag::CardMoved,
            EventKindTag::AreaMoved,
            EventKindTag::Yelled,
            EventKindTag::BatonTouch,
            EventKindTag::Appeared,
            EventKindTag::EnergyPlaced,
            EventKindTag::Oriented,
            EventKindTag::AbilityResolved,
            EventKindTag::LiveSuccess,
        ];
        for &tag in &ALL_TAGS {
            let bit = WatchMask(1 << (tag as u32));
            if !active_mask.contains(bit) {
                continue;
            }
            for &sub in self.card_database.subscriber_index.for_tag(tag) {
                if !seen.contains(&sub.key) {
                    seen.push(sub.key);
                    candidates.push(sub);
                }
            }
        }
        if active_mask.contains(WatchMask::STATE_INVARIANT) {
            for &sub in self.card_database.subscriber_index.for_invariants() {
                if !seen.contains(&sub.key) {
                    seen.push(sub.key);
                    candidates.push(sub);
                }
            }
        }

        log::debug!(
            "[TYPED_DISPATCH] player={} candidates={} active_mask={:?} moved={:?}",
            player_id, candidates.len(), active_mask, moved_cards
        );
        let candidate_count = candidates.len();
        let mut fired = 0usize;
        for sub in candidates {
            let Some(rank) = self.site_rank(player_id, sub.card_id, moved_cards) else {
                continue;
            };
            let off_board = rank >= 200;
            let Some(ability) = self
                .card_database
                .get_card(sub.card_id)
                .and_then(|c| c.abilities.get(sub.ability_idx as usize))
                .map(|ar| ar.resolve())
            else {
                continue;
            };
            let watch_mask = ability.subscription_mask();
            if !off_board && !watch_mask.intersects(MIGRATED_MASK) {
                continue;
            }
            if !off_board && !watch_mask.intersects(active_mask) {
                continue;
            }
            let is_live = rank >= 100 && rank < 200;
            let stage_slot = if rank < 100 { Some(rank) } else { None };
            let mut multiplicity = 1u8;

            if let Some(slot) = stage_slot {
                // Self-leaves-stage (`stage -> discard`, `self_only`) cannot fire
                // while the card is still sitting on stage.
                if sub.subscription.kind == SubscriptionKind::CardMoved
                    && sub.subscription.to == Some(ZoneId::Discard)
                    && sub.subscription.self_only
                {
                    continue;
                }
                if !crate::zones::check_effect_position(
                    ability
                        .effect
                        .as_ref()
                        .and_then(|e| e.filter().activation_position.as_deref()),
                    crate::ability::util::pos_to_area(slot),
                ) {
                    continue;
                }
                if self.activating_card == Some(sub.card_id)
                    && self.activating_ability_index == Some(sub.ability_idx as usize)
                {
                    continue;
                }
                if self.already_hooked_foreign_area_move(&ability, sub.card_id, player_id) {
                    continue;
                }
            }

            // Off-board moved cards (rank >= 200) used a direct condition
            // evaluation with multiplicity 1 in the legacy scanner — no
            // `scan_cond_skip!` prefilter and no instance counting. Keep that
            // exact predicate for parity while the typed payload carries the
            // movement facts.
            if rank >= 200 {
                if watch_mask.contains(WatchMask::APPEARANCE) {
                    continue;
                }
                if let Some(cond) = ability.effect.as_ref().and_then(|e| e.condition.as_ref()) {
                    let saved = self.activating_card;
                    self.activating_card = Some(sub.card_id);
                    let ctx = ConditionContext::with_moved_cards(self, moved_cards);
                    let passes = ctx.evaluate_condition(cond);
                    self.activating_card = saved;
                    if !passes {
                        continue;
                    }
                }
            } else if let Some(effect) = ability.effect.as_ref() {
                if let Some(cond) = effect.condition.as_ref() {
                    if self.cond_prefilter_skip(
                        cond,
                        sub.card_id,
                        watch_mask,
                        moved_cards,
                        is_live,
                    ) {
                        continue;
                    }
                }
                if ability.multiplicity == Multiplicity::PerMatch {
                    multiplicity =
                        self.trigger_instance_count(moved_cards, effect, &self.card_database);
                }
            }

            if self.claim_typed_fire(
                &sub,
                watch_mask,
                multiplicity,
                skip_key,
                same_batch,
                batch_event,
                &mut ls_claimed,
                &mut to_enqueue,
                rank,
            ) {
                fired += 1;
            }
        }

        log::debug!(
            "[TYPED_DISPATCH] player={} candidates={} fired={} enqueued={}",
            player_id,
            candidate_count,
            fired,
            to_enqueue.len()
        );
        // Stable sort by legacy site order, preserving subscriber order within
        // the same site.
        to_enqueue.sort_by_key(|&(rank, _, _)| rank);
        (
            to_enqueue
                .into_iter()
                .map(|(_, cid, idx)| (cid, idx))
                .collect(),
            ls_claimed,
        )
    }
}
