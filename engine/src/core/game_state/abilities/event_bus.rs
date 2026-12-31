use crate::ability::condition::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::card::{Condition, WatchEvent, WatchMask};
use crate::core::constants::CountCast;
use crate::core::game_state::state_changes::RecordedState;
use crate::core::game_state::{AbilityTrigger, GameState};
use crate::core::player::PlayerId;
use smallvec::SmallVec;

/// Typed game events emitted at state-mutation sites and consumed once by
/// [`GameState::flush_events`].
///
/// This module is the **single** `自動` (auto) ability dispatcher for the
/// engine. Every unique `自動` ability in the card pool classifies into a
/// non-empty [`WatchMask`] (verified by corpus test), so no ability is ever
/// blindly polled against unrelated board states:
///
/// 1. **Pure-push events** (`PlacedInSuccessZone`, `DeckRefreshed`) are emitted
///    explicitly onto `GameState::pending_events`, matched once against
///    subscribers, and consumed.
/// 2. **Event-mask-gated dispatch** (`dispatch_event_scan`) computes the active
///    [`WatchMask`] for the current mutation batch (combining emitted
///    `OrientationChanged` / `MemberAppeared` / `AreaMoved` events with active
///    batch windows) and evaluates **only** abilities whose `watch_mask()`
///    intersects `active_mask`.
///
/// See `docs/JIDOU_EVENT_BUS.md` for architecture and the 95-ability map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub enum GameEvent {
    /// A live card was placed into `owner_seat`'s `success_live_card_zone`.
    PlacedInSuccessZone { card_id: i16, owner_seat: u8 },
    /// `owner_seat`'s main deck refreshed (Rule 10.2.2.1: waitroom shuffled onto
    /// empty main deck).
    DeckRefreshed { owner_seat: u8 },
    /// A card's orientation changed (`active ↔ wait` / `rest`).
    OrientationChanged {
        card_id: i16,
        from: RecordedState,
        to: RecordedState,
    },
    /// A member appeared / debuted on stage.
    MemberAppeared { card_id: i16 },
    /// A member moved between stage areas (`stage → stage`).
    AreaMoved { card_id: i16 },
    /// A card moved between zones (`from → to`, excluding stage-to-stage area moves).
    CardMoved {
        card_id: i16,
        from: Option<ZoneId>,
        to: Option<ZoneId>,
    },
}

impl GameState {
    /// Push a typed [`GameEvent`] onto the pending event queue.
    #[inline]
    pub fn emit_event(&mut self, event: GameEvent) {
        log::debug!("[EVENT_BUS] emit {:?}", event);
        self.pending_events.push(event);
    }

    /// Harvest player-local event flags (such as `Player::deck_refresh_pending_event`,
    /// set inside `Player::refresh()` without holding `&mut GameState`) into
    /// [`GameState::pending_events`].
    pub fn collect_pending_player_events(&mut self) {
        if self.player1.deck_refresh_pending_event {
            self.player1.deck_refresh_pending_event = false;
            self.prune_yell_reveals_after_deck_refresh(0);
            self.emit_event(GameEvent::DeckRefreshed { owner_seat: 0 });
        }
        if self.player2.deck_refresh_pending_event {
            self.player2.deck_refresh_pending_event = false;
            self.prune_yell_reveals_after_deck_refresh(1);
            self.emit_event(GameEvent::DeckRefreshed { owner_seat: 1 });
        }
    }

    /// When a player's deck refreshes (`waitroom → main_deck`), any yell-revealed
    /// cards that had already drained to `waitroom` are now shuffled back into
    /// `main_deck`. Drop their stale `revealed_cards` entries so a subsequent
    /// `LiveSuccess` move-from-revealed ability cannot select a refreshed card
    /// and duplicate it out of `main_deck` (caught by 30-deck arena sweep).
    fn prune_yell_reveals_after_deck_refresh(&mut self, owner_seat: u8) {
        if self.revealed_cards.is_empty() {
            return;
        }
        let player = if owner_seat == 0 {
            &self.player1
        } else {
            &self.player2
        };
        let mut pruned = 0usize;
        let mut i = self.revealed_cards.len();
        while i > 0 {
            i -= 1;
            let cid = self.revealed_cards[i];
            let is_owned_yell = self.revealed_card_meta.get(i).is_some_and(|m| {
                m.owner == Some(owner_seat)
                    && matches!(
                        m.reveal_type,
                        crate::game_state::RevealType::Yell
                            | crate::game_state::RevealType::ReYell
                    )
            });
            if is_owned_yell
                && !player.waitroom.cards.contains(&cid)
                && player.main_deck.cards.contains(&cid)
            {
                self.revealed_cards.remove(i);
                if i < self.revealed_card_meta.len() {
                    self.revealed_card_meta.remove(i);
                }
                pruned += 1;
            }
        }
        if pruned > 0 {
            log::debug!(
                "[DECK_REFRESH_PRUNE_REVEALED] owner_seat={} pruned={} remaining={}",
                owner_seat,
                pruned,
                self.revealed_cards.len()
            );
        }
    }

    /// Drain all pending [`GameEvent`]s, enqueue matching pure-push `自動`
    /// abilities into `ability_queue`, and return `(enqueued, pushed_mask)`.
    fn flush_events_with_mask(&mut self) -> (usize, WatchMask) {
        self.collect_pending_player_events();
        if self.pending_events.is_empty() {
            return (0, WatchMask::EMPTY);
        }
        let events = core::mem::take(&mut self.pending_events);
        let queued_before = self.ability_queue.len();
        let mut pushed_mask = WatchMask::EMPTY;
        for event in events {
            pushed_mask |= self.dispatch_game_event(event);
        }
        let enqueued = self.ability_queue.len().saturating_sub(queued_before);
        log::debug!(
            "[EVENT_BUS] flush complete enqueued={} pushed_mask={:?}",
            enqueued,
            pushed_mask
        );
        (enqueued, pushed_mask)
    }

    /// Drain all pending [`GameEvent`]s and enqueue matching pure-push `自動`
    /// abilities into `ability_queue`. Returns the number of entries enqueued.
    pub fn flush_events(&mut self) -> usize {
        self.flush_events_with_mask().0
    }

    fn dispatch_game_event(&mut self, event: GameEvent) -> WatchMask {
        match event {
            GameEvent::PlacedInSuccessZone {
                card_id,
                owner_seat,
            } => {
                self.dispatch_placed_in_success_zone(card_id, owner_seat);
                WatchMask::EMPTY
            }
            GameEvent::DeckRefreshed { owner_seat } => {
                self.dispatch_deck_refreshed(owner_seat);
                WatchMask::EMPTY
            }
            GameEvent::OrientationChanged { .. } => WatchMask::STATE_CHANGED,
            GameEvent::MemberAppeared { .. } => WatchMask::APPEARANCE,
            GameEvent::AreaMoved { .. } => WatchMask::AREA_MOVED,
            GameEvent::CardMoved { .. } => WatchMask::ZONE_CHANGE,
        }
    }

    fn seat_player_id(&self, owner_seat: u8) -> PlayerId {
        if owner_seat == 0 {
            self.player1.id.clone()
        } else {
            self.player2.id.clone()
        }
    }

    fn dispatch_placed_in_success_zone(&mut self, card_id: i16, owner_seat: u8) {
        let player_id = self.seat_player_id(owner_seat);
        let in_success = if owner_seat == 0 {
            self.player1.success_live_card_zone.cards.contains(&card_id)
        } else {
            self.player2.success_live_card_zone.cards.contains(&card_id)
        };
        if !in_success {
            log::debug!(
                "[EVENT_BUS] PlacedInSuccessZone card={} no longer in success zone — skip",
                card_id
            );
            return;
        }

        let auto_indices = self.card_database.auto_ability_indices(card_id);
        if auto_indices.is_empty() {
            return;
        }

        let mut to_enqueue: SmallVec<[(usize, crate::core::types::ArcStr); 2]> = SmallVec::new();
        if let Some(card) = self.card_database.get_card(card_id) {
            for &ability_idx_u16 in auto_indices {
                let ability_idx = usize::from(ability_idx_u16);
                let Some(ar) = card.abilities.get(ability_idx) else {
                    continue;
                };
                let ability_owned;
                let ability = crate::resolve_ability!(ar, ability_owned);
                if ability.watch_event() != WatchEvent::PlacedInSuccessZone {
                    continue;
                }
                if !self.ability_has_remaining_uses(card_id, ability_idx) {
                    continue;
                }
                let cond_passes = match ability.effect.as_ref().and_then(|e| e.condition.as_ref()) {
                    Some(cond) => {
                        let saved = self.activating_card;
                        self.activating_card = Some(card_id);
                        let moved = [card_id];
                        let ctx = ConditionContext::with_moved_cards(self, &moved);
                        let ok = ctx.evaluate_condition(cond);
                        self.activating_card = saved;
                        ok
                    }
                    None => true,
                };
                log::debug!(
                    "[EVENT_BUS] PlacedInSuccessZone match card={} ({}) ab#{} cond_passes={}",
                    card_id,
                    card.card_no,
                    ability_idx,
                    cond_passes
                );
                if cond_passes {
                    to_enqueue.push((ability_idx, card.card_no.clone()));
                }
            }
        }

        let moved: SmallVec<[i16; 4]> = smallvec::smallvec![card_id];
        for (ability_idx, card_no) in to_enqueue {
            self.trigger_auto_ability_by_index_refs(
                AbilityTrigger::Auto,
                player_id.clone(),
                Some(card_no),
                Some(card_id),
                ability_idx,
                Some(&moved),
                None,
            );
        }
    }

    fn dispatch_deck_refreshed(&mut self, owner_seat: u8) {
        let player_id = self.seat_player_id(owner_seat);
        // Q355: a refresh is also a waitroom→deck PLACEMENT for every card
        // it moved. Watchers classified ZoneChange{discard→deck} (花帆
        // `PL!HS-bp8-001-R` ab#1: 「控え室にあるカードがデッキに置かれたとき」)
        // must fire on ANY refresh — including check-timing/draw-step
        // refreshes, where no recently-moved batch exists yet. A refresh
        // only runs on an empty deck (rule 10.2.2.1), so the owner's whole
        // deck IS the refreshed batch: seed it as the moved batch (the
        // placement condition reads batch ∩ dest) and enqueue those
        // watchers below. The yell path sets its own batch from the ids it
        // refreshed; when that batch already intersects this deck, skip —
        // the movement scan there owns the enqueue and double-firing would
        // grant twice.
        let owner_deck: SmallVec<[i16; 64]> = if owner_seat == 0 {
            self.player1.main_deck.cards.iter().copied().collect()
        } else {
            self.player2.main_deck.cards.iter().copied().collect()
        };
        let batch_already_set = self.recently_moved_cards().as_ref().is_some_and(|b| {
            b.iter().any(|cid| owner_deck.contains(cid))
        });
        if !batch_already_set && !owner_deck.is_empty() {
            log::debug!(
                "[Q355] DeckRefreshed owner_seat={} seeding discarded->deck moved batch {:?}",
                owner_seat,
                owner_deck
            );
            self.set_recently_moved_batch(owner_deck.iter().copied().collect(), Some("discard"));
        }
        let stage_ids: [i16; 3] = if owner_seat == 0 {
            self.player1.stage.stage
        } else {
            self.player2.stage.stage
        };

        let mut to_enqueue: SmallVec<[(i16, usize, crate::core::types::ArcStr, bool); 4]> =
            SmallVec::new();
        for (slot, &card_id) in stage_ids.iter().enumerate() {
            if card_id == -1 {
                continue;
            }
            let card_pos = crate::ability::util::pos_to_area(slot);
            let auto_indices = self.card_database.auto_ability_indices(card_id);
            if auto_indices.is_empty() {
                continue;
            }
            if let Some(card) = self.card_database.get_card(card_id) {
                for &ability_idx_u16 in auto_indices {
                    let ability_idx = usize::from(ability_idx_u16);
                    let Some(ar) = card.abilities.get(ability_idx) else {
                        continue;
                    };
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    // Q355: also enqueue discard→deck ZoneChange watchers
                    // (the refresh moved their trigger cards); skipped when
                    // the yell path's own batch already covers this deck
                    // (see the batch guard above) to avoid double-firing.
                    let watch = ability.watch_event();
                    let is_refresh_watcher = watch == WatchEvent::DeckRefreshed;
                    let is_placement_watcher = !batch_already_set
                        && matches!(
                            watch,
                            WatchEvent::ZoneChange {
                                from: Some(ZoneId::Discard),
                                to: Some(ZoneId::Deck),
                                ..
                            }
                        );
                    if !is_refresh_watcher && !is_placement_watcher {
                        continue;
                    }
                    if !crate::zones::check_effect_position(
                        ability
                            .effect
                            .as_ref()
                            .and_then(|e| e.filter().activation_position.as_deref()),
                        card_pos,
                    ) {
                        continue;
                    }
                    if !self.ability_has_remaining_uses(card_id, ability_idx) {
                        continue;
                    }
                    // Claim the batch key for placement watchers so the
                    // event scan that follows this flush cannot enqueue a
                    // second copy of the same watcher off the same batch.
                    if is_placement_watcher {
                        let num_key =
                            (card_id.u32_count() << 16) | ability_idx.u32_count();
                        if !Self::claim_batch_key(
                            &mut self.this_batch_triggered_ability_ids,
                            num_key,
                            None,
                            false,
                        ) {
                            continue;
                        }
                    }
                    log::debug!(
                        "[EVENT_BUS] DeckRefreshed match owner={} card={} ({}) ab#{}",
                        player_id,
                        card_id,
                        card.card_no,
                        ability_idx
                    );
                    to_enqueue.push((
                        card_id,
                        ability_idx,
                        card.card_no.clone(),
                        is_placement_watcher,
                    ));
                }
            }
        }

        // Placement entries carry the seeded deck AS their moved snapshot:
        // the global recently-moved batch can be overwritten by the other
        // seat's refresh (or cleared) before this entry resolves, which
        // would silently fizzle its placement condition. The entry snapshot
        // has precedence in `any_moved_card_in_zone`, mirroring how the
        // event scan snapshots its batch onto every entry it enqueues.
        let moved_snapshot: SmallVec<[i16; 4]> = owner_deck.iter().copied().collect();
        for (card_id, ability_idx, card_no, is_placement) in to_enqueue {
            self.trigger_auto_ability_by_index_refs(
                AbilityTrigger::Auto,
                player_id.clone(),
                Some(card_no),
                Some(card_id),
                ability_idx,
                if is_placement { Some(&moved_snapshot) } else { None },
                None,
            );
        }
    }

    /// Compute the active [`WatchMask`] for a mutation scan.
    ///
    /// Pure-push bits (`PLACED_IN_SUCCESS_ZONE`, `DECK_REFRESHED`) and
    /// `ABILITY_RESOLVED` are deliberately **excluded** — they fire only from
    /// explicit push events (`flush_events` / `trigger_each_time_for_member`).
    fn active_event_mask(&self, moved_cards: &[i16]) -> WatchMask {
        let mut mask = WatchMask::STATE_INVARIANT;
        if !moved_cards.is_empty() || !self.batch_movements().is_empty() {
            mask |= WatchMask::ZONE_CHANGE;
        }
        if self.yell_occurred || self.re_yell_occurred || !self.revealed_cards.is_empty() {
            mask |= WatchMask::YELL_REVEALED;
        }
        if !self.recently_state_changed.is_empty() {
            mask |= WatchMask::STATE_CHANGED;
        }
        if !self.recently_appeared_cards.is_empty()
            || !self.cards_appeared_this_turn.is_empty()
            || self.player1.debut_count_this_turn > 0
            || self.player2.debut_count_this_turn > 0
        {
            mask |= WatchMask::APPEARANCE;
        }
        if self.baton_touch_replaced_member_id.is_some()
            || self.baton_touch_arriving_card_id.is_some()
            || self.baton_touch_count_p1 > 0
            || self.baton_touch_count_p2 > 0
        {
            mask |= WatchMask::BATON_TOUCH;
        }
        if self.turn_area_movements().next().is_some()
            || !self.cards_moved_this_turn.is_empty()
            || !moved_cards.is_empty()
        {
            mask |= WatchMask::AREA_MOVED;
        }
        if self.last_energy_placed_by_effect()
            || !self.batch_movements().is_empty()
            || !moved_cards.is_empty()
        {
            mask |= WatchMask::ENERGY_PLACED;
        }
        if self.live_success_triggered_this_turn {
            mask |= WatchMask::LIVE_SUCCESS;
        }
        mask
    }

    /// Does this condition need pre-filtering during event dispatch?
    /// (Replaces the legacy `condition_is_event_based` recursion.)
    fn needs_dispatch_prefilter(watch_mask: WatchMask, cond: &Condition) -> bool {
        if watch_mask.intersects(
            WatchMask::AREA_MOVED
                | WatchMask::BATON_TOUCH
                | WatchMask::ENERGY_PLACED
                | WatchMask::STATE_CHANGED
                | WatchMask::LIVE_SUCCESS,
        ) {
            return true;
        }
        if matches!(cond, Condition::Location { .. }) && cond.get_location() != Some("revealed_cards")
        {
            return true;
        }
        if let Condition::Compound {
            conditions: Some(children),
            ..
        } = cond
        {
            return children.iter().any(|c| {
                matches!(&**c, Condition::State { .. })
                    || (matches!(&**c, Condition::Location { .. })
                        && c.get_location() != Some("revealed_cards"))
                    || matches!(
                        c.get_movement(),
                        Some("moved" | "moves" | "position_change" | "baton_touch" | "live_success")
                    )
            });
        }
        false
    }

    /// True if `ability` is an opponent-caused area-move watcher whose last move
    /// was already queued by `fire_opponent_cause_watchers_for_move`.
    fn already_hooked_foreign_area_move(
        &self,
        ability: &crate::card::Ability,
        card_id: i16,
        player_id: &str,
    ) -> bool {
        if !ability
            .effect
            .as_ref()
            .is_some_and(|e| e.fires_on_opponent_effects())
        {
            return false;
        }
        self.turn_movements
            .iter()
            .rev()
            .find(|m| Self::is_turn_area_move(m) && m.moved_card_id == card_id)
            .is_some_and(|rec| rec.cause_player_id != player_id)
    }

    fn claim_batch_key(
        triggered: &mut SmallVec<[u32; 16]>,
        num_key: u32,
        skip_key: Option<u32>,
        same_batch: bool,
    ) -> bool {
        if skip_key == Some(num_key) && same_batch {
            return false;
        }
        if triggered.contains(&num_key) {
            return false;
        }
        triggered.push(num_key);
        true
    }

    /// The shared scan tail (E7): ライブ成功時 per-event claim → batch claim →
    /// enqueue `multiplicity` times. Was copy-pasted verbatim in the stage,
    /// live-zone and off-board loops; the loops keep only their genuinely
    /// different guards. Field-disjoint params (no `&mut self`) because the
    /// caller still holds the ability borrowed from `card_database`.
    #[allow(clippy::too_many_arguments)]
    fn claim_scan_tail(
        triggered: &mut SmallVec<[u32; 16]>,
        fired_keys: &[(u32, u8)],
        claim_side: u8,
        card_id: i16,
        ability_idx: usize,
        watch_mask: WatchMask,
        multiplicity: u8,
        skip_key: Option<u32>,
        same_batch: bool,
        ls_claimed: &mut SmallVec<[u32; 4]>,
        to_enqueue: &mut SmallVec<[(i16, usize); 4]>,
    ) {
        let num_key = (card_id.u32_count() << 16) | ability_idx.u32_count();
        // ライブ成功時 watchers fire once per live-success event, not once
        // per movement batch (per-turn ledger: `live_success_fired_keys`).
        // Immutable check here; the claim is recorded after the scan.
        if watch_mask.contains(WatchMask::LIVE_SUCCESS) {
            if fired_keys.iter().any(|&(k, s)| k == num_key && s == claim_side) {
                return;
            }
            ls_claimed.push(num_key);
        }
        if !Self::claim_batch_key(triggered, num_key, skip_key, same_batch) {
            return;
        }
        for _ in 0..multiplicity {
            to_enqueue.push((card_id, ability_idx));
        }
    }

    /// Classify an off-board moved card's owning seat (`None` if on stage, in
    /// live zone, or not owned by any off-board zone).
    fn off_board_owner(&self, card_id: i16) -> Option<&'static str> {
        for player in [&self.player1, &self.player2] {
            if player.stage.stage.contains(&card_id)
                || player.live_card_zone.cards.contains(&card_id)
            {
                return None;
            }
        }
        for (player, id) in [(&self.player1, "p1"), (&self.player2, "p2")] {
            if player.hand.cards.contains(&card_id)
                || player.energy_zone.cards.contains(&card_id)
                || player.waitroom.cards.contains(&card_id)
            {
                return Some(id);
            }
        }
        None
    }

    /// Unified `自動` trigger dispatch: flushes pure-push [`GameEvent`]s, then
    /// evaluates only `自動` abilities whose [`WatchMask`] intersects the active
    /// event mask for this mutation batch.
    pub fn dispatch_event_scan(&mut self, player_id: &str, moved_cards: &[i16]) {
        #[cfg(not(feature = "no_std"))]
        let _timer = crate::timer::Timer::start("trig::auto_scan");

        // 1. Always flush explicit push events (PlacedInSuccessZone, DeckRefreshed,
        //    OrientationChanged, MemberAppeared, AreaMoved).
        let (_pushed_enqueued, pushed_mask) = self.flush_events_with_mask();

        let queued_before = self.ability_queue.len();
        let active_mask = self.active_event_mask(moved_cards) | pushed_mask;
        let skip_key = self.just_completed_ability_key;
        let same_batch = self.just_completed_batch_matches(moved_cards);
        log::debug!(
            "[DISPATCH_SCAN] player={} moved={:?} active_mask={:?} pushed_mask={:?} skip_key={:?} same_batch={} claimed={:?}",
            player_id, moved_cards, active_mask, pushed_mask, skip_key, same_batch,
            self.this_batch_triggered_ability_ids
        );
        let mut to_enqueue: SmallVec<[(i16, usize); 4]> = SmallVec::new();
        // ライブ成功時 claims found this scan, recorded after the scan ends
        // (recording mutates `self`, which cannot run while
        // `auto_ability_indices` still borrows the card database).
        let mut ls_claimed: SmallVec<[u32; 4]> = SmallVec::new();

        let (stage_ids, live_ids) = {
            let p = if player_id == self.player1.id {
                &self.player1
            } else {
                &self.player2
            };
            (
                p.stage.stage,
                p.live_card_zone.cards.iter().copied().collect::<SmallVec<[i16; 8]>>(),
            )
        };

        // E7: the condition prefilter + self-moved guard, shared by the
        // stage and live loops. A macro (not a helper fn) because the
        // condition is borrowed from the card database inside `self` —
        // a `&mut self` helper taking `&Condition` cannot borrow-check,
        // while inline expansion keeps the disjoint-field access legal.
        // `$live_two_loc`: the live loop's extra else-if (self-target with
        // exactly two locations skips when no prefilter applies).
        macro_rules! scan_cond_skip {
            ($cond:ident, $card_id:expr, $watch_mask:expr, $live_two_loc:expr) => {{
                let mut skip = false;
                if Self::needs_dispatch_prefilter($watch_mask, $cond) {
                    let saved = self.activating_card;
                    self.activating_card = Some($card_id);
                    let ctx = ConditionContext::with_moved_cards(self, moved_cards);
                    let passes = ctx.evaluate_condition($cond);
                    self.activating_card = saved;
                    if !passes {
                        skip = true;
                    }
                } else if $live_two_loc
                    && $cond.get_self_target().unwrap_or(false)
                    && $cond.get_locations().is_some_and(|l| l.len() == 2)
                {
                    skip = true;
                }
                if !skip
                    && $cond.get_self_target().unwrap_or(false)
                    && $cond.get_movement() == Some("moved")
                    && $cond.get_locations().is_none_or(|l| l.len() < 2)
                    && !moved_cards.contains(&$card_id)
                {
                    skip = true;
                }
                skip
            }};
        }

        // 2. Stage subscribers matching `active_mask`.
        for (slot, &card_id) in stage_ids.iter().enumerate() {
            if card_id == -1 {
                continue;
            }
            let card_pos = crate::ability::util::pos_to_area(slot);
            let auto_indices = self.card_database.auto_ability_indices(card_id);
            if auto_indices.is_empty() {
                continue;
            }
            if let Some(card) = self.card_database.get_card(card_id) {
                for &ability_idx_u16 in auto_indices {
                    let ability_idx = usize::from(ability_idx_u16);
                    let Some(ar) = card.abilities.get(ability_idx) else {
                        continue;
                    };
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    let watch_event = ability.watch_event();
                    let watch_mask = ability.watch_mask();
                    if !watch_mask.intersects(active_mask) {
                        continue;
                    }
                    // Self-leaves-stage (`stage -> discard`, `self_only`) cannot fire
                    // while the card is still sitting on stage.
                    if matches!(
                        watch_event,
                        WatchEvent::ZoneChange {
                            to: Some(ZoneId::Discard),
                            self_only: true,
                            ..
                        }
                    ) {
                        continue;
                    }
                    if !crate::zones::check_effect_position(
                        ability
                            .effect
                            .as_ref()
                            .and_then(|e| e.filter().activation_position.as_deref()),
                        card_pos,
                    ) {
                        continue;
                    }
                    if self.activating_card == Some(card_id)
                        && self.activating_ability_index == Some(ability_idx)
                    {
                        continue;
                    }
                    if self.already_hooked_foreign_area_move(&ability, card_id, player_id) {
                        continue;
                    }

                    let mut multiplicity = 1u8;
                    if let Some(ref effect) = ability.effect {
                        if let Some(ref cond) = effect.condition {
                            if scan_cond_skip!(cond, card_id, watch_mask, false) {
                                continue;
                            }
                        }
                        multiplicity =
                            self.trigger_instance_count(moved_cards, effect, &self.card_database);
                    }

                    Self::claim_scan_tail(
                        &mut self.this_batch_triggered_ability_ids,
                        &self.live_success_fired_keys,
                        self.live_success_claim_side,
                        card_id,
                        ability_idx,
                        watch_mask,
                        multiplicity,
                        skip_key,
                        same_batch,
                        &mut ls_claimed,
                        &mut to_enqueue,
                    );
                }
            }
        }

        // 3. Live-card-zone subscribers matching `active_mask`.
        for &card_id in &live_ids {
            let auto_indices = self.card_database.auto_ability_indices(card_id);
            if auto_indices.is_empty() {
                continue;
            }
            if let Some(card) = self.card_database.get_card(card_id) {
                for &ability_idx_u16 in auto_indices {
                    let ability_idx = usize::from(ability_idx_u16);
                    let Some(ar) = card.abilities.get(ability_idx) else {
                        continue;
                    };
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    let watch_mask = ability.watch_mask();
                    if !watch_mask.intersects(active_mask) {
                        continue;
                    }
                    if let Some(ref effect) = ability.effect {
                        if let Some(ref cond) = effect.condition {
                            if scan_cond_skip!(cond, card_id, watch_mask, true) {
                                continue;
                            }
                        }
                    }
                    // Same per-event gate as the stage section: a live card's
                    // ライブ成功時 watcher must not re-fire on every movement
                    // batch after its live success (audit_1D6A4Q g2 loop).
                    Self::claim_scan_tail(
                        &mut self.this_batch_triggered_ability_ids,
                        &self.live_success_fired_keys,
                        self.live_success_claim_side,
                        card_id,
                        ability_idx,
                        watch_mask,
                        1,
                        skip_key,
                        same_batch,
                        &mut ls_claimed,
                        &mut to_enqueue,
                    );
                }
            }
        }

        // 4. Moved off-board cards (hand / waitroom / energy_zone) — only when
        //    `ZONE_CHANGE` is active in this batch.
        if active_mask.contains(WatchMask::ZONE_CHANGE) {
            for &moved_card_id in moved_cards {
                if self.off_board_owner(moved_card_id) != Some(player_id) {
                    continue;
                }
                let auto_indices = self.card_database.auto_ability_indices(moved_card_id);
                if auto_indices.is_empty() {
                    continue;
                }
                if let Some(card) = self.card_database.get_card(moved_card_id) {
                    for &ability_idx_u16 in auto_indices {
                        let ability_idx = usize::from(ability_idx_u16);
                        let Some(ar) = card.abilities.get(ability_idx) else {
                            continue;
                        };
                        let ability_owned;
                        let ability = crate::resolve_ability!(ar, ability_owned);
                        let watch_mask = ability.watch_mask();
                        // Appearance triggers belong to cards ON stage, never
                        // off-board cards leaving stage.
                        if !watch_mask.intersects(active_mask)
                            || watch_mask.contains(WatchMask::APPEARANCE)
                        {
                            continue;
                        }
                        if let Some(ref cond) =
                            ability.effect.as_ref().and_then(|e| e.condition.as_ref())
                        {
                            let saved = self.activating_card;
                            self.activating_card = Some(moved_card_id);
                            let ctx = ConditionContext::with_moved_cards(self, moved_cards);
                            let passes = ctx.evaluate_condition(cond);
                            self.activating_card = saved;
                            if !passes {
                                continue;
                            }
                        }
                        Self::claim_scan_tail(
                            &mut self.this_batch_triggered_ability_ids,
                            &self.live_success_fired_keys,
                            self.live_success_claim_side,
                            moved_card_id,
                            ability_idx,
                            watch_mask,
                            1,
                            skip_key,
                            same_batch,
                            &mut ls_claimed,
                            &mut to_enqueue,
                        );
                    }
                }
            }
        }

        // 5. Enqueue matched abilities respecting use_limit.
        for key in ls_claimed {
            self.record_live_success_fire(key);
        }
        let moved = Some(SmallVec::<[i16; 4]>::from_slice(moved_cards));
        let mut cached_cid = None;
        let mut cached_cno = crate::core::types::ArcStr::default();
        for (card_id, ability_idx) in to_enqueue {
            if !self.ability_has_remaining_uses(card_id, ability_idx) {
                continue;
            }
            if cached_cid != Some(card_id) {
                cached_cid = Some(card_id);
                cached_cno = self
                    .card_database
                    .get_card(card_id)
                    .map(|c| c.card_no.clone())
                    .unwrap_or_default();
            }
            self.trigger_auto_ability_by_index_refs(
                AbilityTrigger::Auto,
                PlayerId::from(player_id),
                Some(cached_cno.clone()),
                Some(card_id),
                ability_idx,
                moved.as_ref(),
                None,
            );
        }

        let queued_new = self.ability_queue.len() > queued_before;
        if self.deck_emptied_by_effect.as_deref() == Some(player_id) {
            if queued_new {
                if player_id == self.player1.id {
                    self.player1.refresh(&self.card_database);
                } else {
                    self.player2.refresh(&self.card_database);
                }
                self.flush_events();
                log::debug!(
                    "[AUTO_REFRESH] queued_new={} player={} deck_emptied_by_effect=true",
                    self.ability_queue.len() - queued_before,
                    player_id
                );
            }
            self.deck_emptied_by_effect = None;
        }
    }
}
