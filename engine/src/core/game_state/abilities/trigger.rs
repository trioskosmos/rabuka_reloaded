use crate::core::constants::CountCast;
use crate::core::game_state::GameState;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};
use crate::core::types::{AbilityTrigger, Duration};
use crate::player::Player;
use smallvec::SmallVec;

/// What caused an ability to be enqueued, carried as one value rather than
/// three positional parameters that only ever travel together.
struct AbilityTriggerContext {
    trigger_type: AbilityTrigger,
    trigger_moved_cards: Option<SmallVec<[i16; 4]>>,
    triggering_member_id: Option<i16>,
}

impl GameState {
    fn stage_card_ids(&self) -> impl Iterator<Item = i16> + '_ {
        self.player1
            .stage
            .stage
            .iter()
            .chain(self.player2.stage.stage.iter())
            .copied()
            .filter(|cid| *cid != -1)
    }

    pub(crate) fn ability_matches_trigger(
        ability: &crate::card::Ability,
        trigger: &crate::game_state::AbilityTrigger,
    ) -> bool {
        use crate::triggers::TriggerKind;
        match trigger {
            crate::game_state::AbilityTrigger::Activation => {
                ability.has_trigger(TriggerKind::Activation)
            }
            crate::game_state::AbilityTrigger::Debut => ability.has_trigger(TriggerKind::Debut),
            crate::game_state::AbilityTrigger::LiveStart => {
                ability.has_trigger(TriggerKind::LiveStart)
            }
            crate::game_state::AbilityTrigger::LiveSuccess => {
                ability.has_trigger(TriggerKind::LiveSuccess)
            }
            crate::game_state::AbilityTrigger::Constant => {
                ability.has_trigger(TriggerKind::Constant)
            }
            crate::game_state::AbilityTrigger::Auto => ability.has_trigger(TriggerKind::Auto),
        }
    }

    /// Record a live-success fire without gating (used by the canonical
    /// `trigger_live_success_abilities` enqueue paths, which must always
    /// enqueue but still have to occupy the claim so the dispatch's
    /// re-scan cannot double-fire the same event).
    pub(crate) fn record_live_success_fire(&mut self, num_key: u32) {
        let side = self.live_success_claim_side;
        if !self
            .live_success_fired_keys
            .iter()
            .any(|&(k, s)| k == num_key && s == side)
        {
            self.live_success_fired_keys.push((num_key, side));
        }
    }

    pub fn is_ability_invalidated(&self, card_id: i16, trigger: &AbilityTrigger) -> bool {
        // Negation is recorded in `ability_invalidations` (see
        // `record_ability_invalidation`). This used to OR in a second store,
        // `negated_abilities`, that nothing ever populated — so the term was
        // permanently false, and its presence implied negation worked two ways
        // when it never did.
        self.ability_invalidations
            .iter()
            .any(|entry| entry.card_id == card_id && &entry.trigger == trigger)
    }

    pub fn card_has_ability_trigger(&self, card_id: i16, trigger: &AbilityTrigger) -> bool {
        self.card_database
            .get_card(card_id)
            .is_some_and(|card| {
                card.abilities
                    .iter()
                    .any(|ability| ability.with_ability(|a| Self::ability_matches_trigger(a, trigger)))
            })
            || self
                .gained_card_abilities
                .get(&card_id)
                .is_some_and(|abilities| {
                    abilities
                        .iter()
                        .any(|ability| Self::ability_matches_trigger(ability, trigger))
                })
    }

    pub fn try_add_ability_invalidation(
        &mut self,
        card_id: i16,
        trigger: AbilityTrigger,
        duration: Duration,
    ) -> bool {
        let already_invalidated = self.is_ability_invalidated(card_id, &trigger);
        let has_trigger = self.card_has_ability_trigger(card_id, &trigger);
        log::debug!(
            "[INVALIDATE_REGISTER] card_id={} trigger={:?} duration={:?} already_invalidated={} has_trigger={}",
            card_id,
            trigger,
            duration,
            already_invalidated,
            has_trigger
        );
        if already_invalidated || !has_trigger {
            return false;
        }
        let created_turn = self.turn_number;
        self.ability_invalidations
            .push(crate::core::types::AbilityInvalidation {
                card_id,
                trigger: trigger.clone(),
                duration,
                created_turn,
            });
        log::debug!(
            "[INVALIDATE_REGISTERED] card_id={} trigger={:?} duration={:?} created_turn={}",
            card_id,
            trigger,
            duration,
            created_turn
        );
        true
    }

    /// Uses of `(card_id, ability_index)` already consumed this turn.
    pub fn ability_uses_used(&self, card_id: i16, ability_index: usize) -> u8 {
        self.turn_limited_abilities_used
            .get(&(card_id, ability_index, self.turn_number))
            .copied()
            .unwrap_or(0)
    }

    /// True if the ability may still be used this turn (below its per-turn limit).
    /// Abilities without a limit are always allowed. This is the single source of
    /// truth for the trigger-time gate (see `trigger_auto_abilities_for_player_with_event`)
    /// and the resolution-time gate (see `resolver.rs`): keeping them in sync is what
    /// prevents a once-per-turn each_time watcher from being re-queued forever.
    pub fn ability_has_remaining_uses(&self, card_id: i16, ability_index: usize) -> bool {
        // `peek()` rather than `resolve()`: this reads a single `u8`, and
        // `resolve()` would pay an `Arc::clone` (an atomic RMW on a line shared
        // by every worker thread) for it. Both arms copy the `u8` out rather
        // than binding a reference, because the `Arc` from `resolve()` is a
        // temporary that dies at the end of the statement. On `no_std` `peek()`
        // always returns `None`, so the `resolve()` arm is the only live path.
        let limit = self
            .card_database
            .get_card(card_id)
            .and_then(|c| c.abilities.get(ability_index))
            .and_then(|ar| match ar.peek() {
                Some(a) => a.use_limit,
                None => ar.resolve().use_limit,
            });
        let Some(limit) = limit else {
            return true;
        };
        self.ability_uses_used(card_id, ability_index) < limit
    }

    /// Record a completed ability for the re-scan guard, snapshotting the
    /// current movement batch alongside the key. The guard (see
    /// `just_completed_batch_matches`) skips only re-scans of this same
    /// batch — a fresh batch may re-fire the ability (turn2+ budgets).
    pub fn set_just_completed(&mut self, key: Option<u32>) {
        self.just_completed_ability_key = key;
        self.just_completed_moved = self.recently_moved_cards().unwrap_or_default();
    }

    /// Re-scan guard predicate: skip the just-completed ability only when the
    /// scan shows the SAME movement batch it resolved on (stale re-scan) or
    /// when either side is empty (batch unknown — preserve legacy caution).
    /// A scan with a DIFFERENT non-empty batch is a fresh event and may
    /// re-fire the ability (turn2+ budgets). This is the only behavior change
    /// vs the old skip-on-key-match: same-key + different-nonempty-batch now
    /// fires instead of being silently swallowed.
    pub(crate) fn just_completed_batch_matches(&self, moved: &[i16]) -> bool {
        if self.just_completed_moved.is_empty() || moved.is_empty() {
            return true;
        }
        self.just_completed_moved.as_slice() == moved
    }

    /// Record one use of a limited ability this turn. This is the **only** method
    /// that mutates `turn_limited_abilities_used`.
    ///
    /// Two guarantees make the per-turn limit robust regardless of how the caller
    /// reached us:
    ///   - *Once-per-activation*: a single activation that resolves across several
    ///     phases/choices (cost -- effect -- optional follow-up) consumes exactly one
    ///     use. Callers may invoke this from any branch point; the current queue
    ///     entry's `use_limit_recorded` flag deduplicates them.
    ///   - *Overflow-proof*: the count saturates, so a runaway caller can never
    ///     overflow the `u8` counter (and once saturated the enqueue gate keeps
    ///     rejecting the ability).
    ///
    /// Returns true iff this call actually consumed a (new) use.
    pub(crate) fn record_ability_use(&mut self, key: (i16, usize, u8)) -> bool {
        if self
            .ability_queue
            .current_entry()
            .is_some_and(|e| e.use_limit_recorded)
        {
            log::trace!("[use_limit] {key:?} already recorded this activation -- skipping");
            return false;
        }
        let entry = self.turn_limited_abilities_used.entry(key).or_insert(0);
        *entry = entry.saturating_add(1);
        if let Some(e) = self.ability_queue.current_entry_mut() {
            e.use_limit_recorded = true;
        }
        true
    }

    fn build_ability_queue_entry(
        &self,
        card_no: crate::core::types::ArcStr,
        ability_index: usize,
        ability: crate::Arc<crate::card::Ability>,
        card_id: Option<i16>,
        player_id: crate::core::player::PlayerId,
        trigger: AbilityTriggerContext,
    ) -> crate::ability::queue::AbilityQueueEntry {
        let AbilityTriggerContext {
            trigger_type,
            trigger_moved_cards,
            triggering_member_id,
        } = trigger;
        // Enqueue-time TYPED snapshot of the movement batch that triggered this
        // entry. `trigger_moved_cards` above is the same set as bare ids; this
        // twin carries the owner and both zones, so a watcher asks "did SEAT's
        // card go TO the waitroom" instead of inferring either half from where
        // the card sits now.
        //
        // It must be captured HERE, not read live: two copies of 葉月恋 both
        // trigger on one mill, and once the first copy takes a card back to
        // hand the live batch describes a hand move. An ability has to see the
        // world as it was when it triggered.
        let trigger_moved_typed: Option<SmallVec<[crate::types::MovedCard; 4]>> = trigger_moved_cards
            .as_ref()
            .map(|ids| ids.iter().map(|&cid| self.moved_fact_now(cid)).collect());
        crate::ability::queue::AbilityQueueEntry {
            card_no,
            // Normalise "player1"/"player2" to "p1"/"p2" exactly as before,
            // but the incoming PlayerId is moved through untouched in the common
            // case where it is already canonical — the old `match` rebuilt an
            // identical String on every single enqueue.
            player_id: if player_id == "player1" {
                crate::core::player::PlayerId::p1().clone()
            } else if player_id == "player2" {
                crate::core::player::PlayerId::p2().clone()
            } else {
                player_id
            },
            ability,
            ability_index,
            card_id,
            trigger_type,
            completed: false,
            cost_paid: false,
            cost_waived: false,
            cost_paid_index: 0,
            choice_card_no: None,
            conditional_choice: None,
            effect_started: false,
            use_limit_recorded: false,
            optional_cost_result: None,
            optional_moves_all_moved: None,
            choice_player_id: None,
            pending_actions: Vec::new(),
            resolver: None,
            trigger_moved_cards,
            trigger_moved_typed,
            // Enqueue-time snapshot of the appearance batch. This is the single
            // central capture point: every ability queue entry is built here, so
            // the snapshot always reflects the event that triggered THIS entry.
            // A card played to stage records an appearance but no movement, and
            // the effect-time condition re-check runs after the live appearance
            // batch is consumed — so this is what lets a self-referential
            // 「このメンバーが登場」 condition still see its own event. See
            // docs/JIDOU_COMBINATION_WORK.md §6.
            trigger_appeared_cards: self.recently_appeared_cards.clone(),
            triggering_member_id,
            // Movement snapshot captured here too (A8/D104): the three
            // enqueue callers previously overwrote this after building.
            snapshot_movements: self.batch_movements().iter().cloned().collect(),
            choice_effect_text: None,
            choice_repeats_remaining: 0,
            condition_cache: SmallVec::new(),
        }
    }

    fn collect_constant_ids_for(
        &self,
        cids: impl IntoIterator<Item = i16>,
    ) -> Vec<(i16, usize)> {
        let mut ids = Vec::new();
        self.collect_constant_ids_for_into(cids, &mut ids);
        ids
    }

    fn collect_constant_ids_for_into(
        &self,
        cids: impl IntoIterator<Item = i16>,
        ids: &mut Vec<(i16, usize)>,
    ) {
        for cid in cids {
            // Dense flag first: a card carrying no 常時 ability cannot
            // contribute a printed constant entry, so skip the ability walk.
            // Gained abilities below are checked separately. `None` (index
            // never built) keeps the old walk.
            if self.card_database.constant_ability_flag(cid) != Some(false) {
                if let Some(card) = self.card_database.get_card(cid) {
                    for (idx, ar) in card.abilities.iter().enumerate() {
                        // `peek()` first, same shape as
                        // `collect_reusable_constant_stage_effect_ids` (modifiers.rs):
                        // a read-only predicate, so both arms compute the boolean
                        // rather than binding a reference — the `Arc` from
                        // `resolve()` is a temporary that dies at the end of the
                        // `let`, and an `Arc::clone` is an atomic RMW on a cache
                        // line shared by every worker thread. The `resolve()` arm
                        // is the not-yet-decoded-slot fallback on std and the only
                        // path on `no_std` (no slot cache).
                        let is_constant = match ar.peek() {
                            Some(a) => {
                                Self::ability_matches_trigger(
                                    a,
                                    &crate::game_state::AbilityTrigger::Constant,
                                ) && a.effect.is_some()
                            }
                            None => {
                                let a = ar.resolve();
                                Self::ability_matches_trigger(
                                    &a,
                                    &crate::game_state::AbilityTrigger::Constant,
                                ) && a.effect.is_some()
                            }
                        };
                        if is_constant {
                            ids.push((cid, idx));
                        }
                    }
                }
            }
            // Runtime-gained abilities (「…を得る、Egrants a 常晁Eetc.) live in
            // gained_card_abilities, not the card database. Encode them with an
            // offset base so resolve_constant_ability can tell them apart;
            // resolve() filters by trigger like printed abilities.
            for (gidx, ability) in self
                .gained_card_abilities
                .get(&cid)
                .into_iter()
                .flatten()
                .enumerate()
            {
                if Self::ability_matches_trigger(
                    ability,
                    &crate::game_state::AbilityTrigger::Constant,
                ) && ability.effect.is_some()
                {
                    ids.push((cid, crate::ability::types::GAINED_ABILITY_INDEX_BASE + gidx));
                }
            }
        }
    }

    /// Like collect_constant_stage_effect_ids but for hand cards.
    pub(crate) fn collect_constant_hand_effect_ids(&self) -> Vec<(i16, usize)> {
        self.collect_constant_ids_for(
            self.player1
                .hand
                .cards
                .iter()
                .chain(self.player2.hand.cards.iter())
                .copied(),
        )
    }

    /// `collect_constant_hand_effect_ids` into a caller-owned buffer
    /// (the recalculate_constants commit path ping-pongs a scratch Vec
    /// the same way it does for stage entries, instead of allocating
    /// per pass). The buffer is appended to, not cleared — callers
    /// own the lifecycle, mirroring `collect_reusable_constant_*`.
    pub(crate) fn collect_constant_hand_effect_ids_into(
        &self,
        out: &mut Vec<(i16, usize)>,
    ) {
        self.collect_constant_ids_for_into(
            self.player1
                .hand
                .cards
                .iter()
                .chain(self.player2.hand.cards.iter())
                .copied(),
            out,
        )
    }

    /// Collect (card_id, ability_index) pairs for constant abilities on stage.
    /// Returns lightweight index pairs instead of cloned AbilityEffects --
    /// callers re-lookup through the card_database Arc to avoid 152B clones.
    pub(crate) fn collect_constant_stage_effect_ids(&self) -> Vec<(i16, usize)> {
        self.collect_constant_ids_for(self.stage_card_ids())
    }

    /// Helper: look up and resolve a constant ability by (card_id, ability_index).
    /// Returns the resolved Arc<Ability> so the caller can borrow effect from it.
    /// Indices >= [`Self::GAINED_ABILITY_INDEX_BASE`] address runtime-gained
    /// abilities (see collect_constant_ids_for).
    pub(crate) fn resolve_constant_ability(
        &self,
        card_id: i16,
        ability_idx: usize,
    ) -> Option<crate::Arc<crate::card::Ability>> {
        if let Some(gidx) = crate::ability::types::gained_ability_index(ability_idx) {
            return self
                .gained_card_abilities
                .get(&card_id)?
                .get(gidx)
                .map(crate::Arc::clone);
        }
        let ar = self.card_database.get_card(card_id)?.abilities.get(ability_idx)?;
        Some(ar.resolve())
    }

    /// Scan a player's stage and enqueue auto abilities for that player.
    /// Guards against triggering discard-location abilities when the card isn't in discard.
    ///
    /// Trigger types scanned:
    ///   Stage cards: all auto abilities.  The `condition` field is evaluated
    ///     during scanning for movement/appearance sub-types to ensure the
    ///     triggering event has actually occurred ("このメンバーがエリアを移動したとき"
    ///     should not queue if the card hasn't moved).
    ///   Live cards: non-each_time auto abilities only.
    ///     all auto abilities (including each_time) handled by one TAS scan.
    ///
    /// Called from:
    ///   - process_current_ability() post-resolve scan (line ~753)
    ///   - process_player_abilities() post-loop batch scan (line ~503)
    ///   - execute_performance_phase() for yell/performance triggers (line ~350)
    ///   - debut placement in phases.rs
    ///   - state change effects in effects/state.rs
    ///
    /// Check if a condition describes an event that can be evaluated at
    /// scanning time.  Event-based conditions depend on tracking flags
    /// (recently_moved_cards, cards_moved_this_turn, cards_appeared_this_turn)
    /// that are set before TAS runs.  Other types (state, position, group,
    /// comparison) depend on game state that may change between TAS and
    /// ability resolution, so they are deferred.
    /// Wrapper: dispatches event-driven `自動` triggers for `player_id` using
    /// the current `recently_moved_cards` batch.
    pub fn trigger_auto_abilities_for_player(&mut self, player_id: &str) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            self,
            "scan_auto",
            Some(player_id),
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        let moved = self.recently_moved_cards().unwrap_or_default();
        self.dispatch_event_scan(player_id, &moved);
    }

    /// Post-movement wrapper: dispatches event-driven `自動` triggers with the
    /// current `recently_moved_cards` batch.
    pub fn trigger_auto_abilities_for_movement(&mut self, player_id: &str) {
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        let moved = self.recently_moved_cards().unwrap_or_default();
        self.dispatch_event_scan(player_id, &moved);
    }

    /// Same as [`Self::trigger_auto_abilities_for_movement`] for the active
    /// ability-queue entry's owner.
    pub fn trigger_auto_abilities_for_movement_current(&mut self) {
        let pid = self
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_default();
        self.trigger_auto_abilities_for_movement(&pid);
    }

    /// Delegates directly to [`GameState::dispatch_event_scan`] in `event_bus.rs`.
    /// The legacy polling scanner (`condition_is_event_based`,
    /// `is_stale_discard_condition`, `AutoScanZone`, etc.) has been removed.
    pub fn trigger_auto_abilities_for_player_with_event(
        &mut self,
        player_id: &str,
        moved_cards: &[i16],
    ) {
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        self.dispatch_event_scan(player_id, moved_cards);
    }

    /// §9.7.2.1: Count how many standby entries to create for a trigger event.
    ///
    /// For `state_change_condition`, counts the transitions in the current
    /// batch that match its from/to — 「メンバーがウェイト状態になるたび、ブレードを
    /// 得る」 (PL!-PR-023-PR) awards ONE blade per member that turned wait,
    /// including several turned wait by a single effect, so a single standby
    /// entry would pay only once for the whole batch. Scope/group filters are
    /// re-checked at resolution (can_activate_effect), so counting on
    /// from/to + "still on a stage" can cost an extra no-op entry, never a
    /// missed trigger.
    ///
    /// For `card_count_condition` with `source: "preceding_moved"`, counts
    /// cards in the event batch matching the condition's filters.  Returns 1
    /// for batch patterns ("すべて", "1枚以丁E, self_target, count=1+op=>=).
    /// All other condition types return 1 (single standby instance).
    pub(crate) fn trigger_instance_count(
        &self,
        moved_cards: &[i16],
        effect: &crate::card::AbilityEffect,
        card_db: &crate::card::CardDatabase,
    ) -> u8 {
        let condition = match &effect.condition {
            Some(c) => c,
            None => return 1,
        };
        if matches!(condition.as_ref(), crate::card::Condition::State { .. })
            && (condition.get_from_state().is_some() || condition.get_to_state().is_some())
            // Event triggers only: a temporal look-back (「このターン中に…アクティブに
            // していたメンバー1人につき」) counts its own members, not this batch.
            && condition.get_temporal().is_none()
        {
            let from = condition.get_from_state();
            let to = condition.get_to_state();
            let matched = self
                .recently_state_changed
                .iter()
                .filter(|(cid, cfrom, cto, _, _)| {
                    *cid >= 0
                        && from.is_some_and(|f| *cfrom == crate::core::game_state::RecordedState::parse(f))
                        && to.is_some_and(|t| *cto == crate::core::game_state::RecordedState::parse(t))
                        && (self.player1.stage.stage.contains(cid)
                            || self.player2.stage.stage.contains(cid))
                })
                .count()
                .u8_count();
            log::debug!(
                "[TRIGGER_MULT] state_change {}→{} matched={} in batch of {}",
                from.unwrap_or("?"),
                to.unwrap_or("?"),
                matched,
                self.recently_state_changed.len()
            );
            return matched.max(1);
        }
        // Q358: an `each_time` effect whose condition names a concrete
        // source zone (「…置かれるたび、そのカードを…」) fires once PER
        // matching moved card — Chika's watcher must enqueue three times
        // for three failed lives placed together, or only one of them can
        // ever go under her. The boundary is the condition's source:
        // `preceding_moved` shapes are once-per-BATCH by ruling (Q241:
        // a batch hand-discard is one event for 瑠璃乃's watcher), so the
        // batch-pattern exceptions below still apply to those even when
        // they carry `each_time`.
        let is_each_time = effect.filter().trigger_type.as_deref() == Some("each_time");
        let per_card_each_time = is_each_time
            && condition.get_source().is_some()
            && condition.get_source() != Some("preceding_moved");
        if !matches!(condition.as_ref(), crate::card::Condition::Location { .. })
            || (condition.get_source() != Some("preceding_moved") && !per_card_each_time)
        {
            return 1;
        }
        let match_count = moved_cards
            .iter()
            .filter(|&&cid| {
                if cid == -1 {
                    return false;
                }
                if let Some(ct) = condition.get_card_type() {
                    if !crate::ability::util::card_matches_type(card_db, cid, Some(&*ct)) {
                        return false;
                    }
                }
                if let Some(groups) = condition.get_group_names() {
                    if !groups.is_empty()
                        && !groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(
                                card_db,
                                cid,
                                Some(g),
                            )
                        })
                    {
                        return false;
                    }
                }
                if let Some(hc) = condition.get_heart_colors() {
                    if !hc.is_empty()
                        && !crate::ability::util::card_matches_heart_colors(card_db, cid, hc)
                    {
                        return false;
                    }
                }
                true
            })
            .count()
            .u8_count();
        log::debug!(
            "[TRIGGER_MULT] per_card_each_time={} matched={} in batch of {}",
            per_card_each_time,
            match_count,
            moved_cards.len()
        );
        if match_count <= 1 {
            return match_count;
        }
        if !per_card_each_time && condition.get_count() == Some(1) && condition.get_operator() == Some(">=") {
            return 1;
        }
        if !per_card_each_time && condition.get_self_target().unwrap_or(false) {
            return 1;
        }
        match_count
    }

    /// Per-move dedupe identity for opponent-cause watchers: folds the
    /// ability key, the moved card, and the movement sequence number into one
    /// u64. The same watcher arms once PER MOVE -- distinct moves (even within
    /// one turn) each get their own key.
    ///
    /// The three fields are packed into DISJOINT bit ranges (32 + 16 + 16).
    /// They used to be XORed with overlapping shifts, which is not injective:
    /// `num_key = 1<<20, card = 0` and `num_key = 0, card = 0x10` produced the
    /// same key, so the dedupe suppressed a legitimate second firing.
    pub(crate) fn opp_cause_key(num_key: u32, moved_card_id: i16, seq: u16) -> u64 {
        (u64::from(num_key) << 32)
            | (u64::from(moved_card_id as u16) << 16)
            | u64::from(seq)
    }

    /// Read-only test for the opponent-caused watcher shape: AUTO ability whose
    /// effect carries the 「対戦相手のカードの効果でも発動する。」 extension and a
    /// condition. Mirrors the checks the firing loop used to inline, so the loop
    /// can pre-scan with `AbilityRef::with_ability` without resolving everything.
    fn is_opponent_cause_watcher(ability: &crate::card::Ability) -> bool {
        ability
            .triggers
            .as_ref()
            .is_some_and(|t| &**t == crate::triggers::AUTO)
            && ability.effect.as_ref().is_some_and(|e| {
                e.fires_on_opponent_effects() && e.condition.is_some()
            })
    }

    /// Opponent-caused trigger arm: 「(対戦相手のカードの効果でも発動する。)」
    ///
    /// Called from `push_movement_event` for every stage→stage area move whose
    /// cause player differs from the moved card's owner. Scans the OWNER's
    /// staged AUTO abilities that carry the parenthetical extension and
    /// enqueues matching watchers with the move as their trigger batch.
    pub fn fire_opponent_cause_watchers_for_move(
        &mut self,
        moved_card_id: i16,
        causer_player_id: &str,
    ) {
        let owner_pid = if self.player1.contains_card(moved_card_id) {
            self.player1.id.clone()
        } else if self.player2.contains_card(moved_card_id) {
            self.player2.id.clone()
        } else {
            return;
        };
        if owner_pid == causer_player_id {
            return; // own-side cause: the normal owner-side TAS handles it
        }
        // `[i16; 3]` is `Copy`: clone the array, not a heap Vec, so the
        // per-move scan allocates nothing before it knows a watcher exists.
        let stage_cards: [i16; 3] = if owner_pid == self.player1.id {
            self.player1.stage.stage
        } else {
            self.player2.stage.stage
        };
        for &watcher_id in &stage_cards {
            if watcher_id == -1 {
                continue;
            }
            // Read-only pre-scan. The old code deep-cloned the ability list and
            // built TWO fresh `String`s (`name`, `card_no`) per watcher on every
            // opponent-caused move, before it even knew whether the card had a
            // matching watcher. `Card::name`/`card_no` are already `ArcStr`, so
            // clone the handles, and use `with_ability` (a cache peek, no
            // `Arc::clone`) to test the trigger/effect fields. `AbilityRef` is
            // `Copy`, so `matched` carries the 2-byte handle rather than an
            // owned `Arc` per match — the loop below only reads the ability.
            let (card_name, card_no, matched): (
                crate::core::types::ArcStr,
                crate::core::types::ArcStr,
                SmallVec<[(usize, crate::ability::ability_store::AbilityRef); 2]>,
            ) = match self.card_database.get_card(watcher_id) {
                Some(c) => {
                    let mut matched = SmallVec::new();
                    for (ability_idx, ar) in c.abilities.iter().enumerate() {
                        if ar.with_ability(Self::is_opponent_cause_watcher) {
                            matched.push((ability_idx, *ar));
                        }
                    }
                    (c.name.clone(), c.card_no.clone(), matched)
                }
                None => continue,
            };
            for (ability_idx, ar) in &matched {
                let ability_owned;
                let ability = crate::resolve_ability!(ar, ability_owned);
                let effect = match ability.effect.as_ref() {
                    Some(e) => e,
                    None => continue,
                };
                let condition = match effect.condition.as_ref() {
                    Some(c) => c,
                    None => continue,
                };
                let saved_activating = self.activating_card;
                self.activating_card = Some(watcher_id);
                let moved_one: SmallVec<[i16; 4]> = smallvec::smallvec![moved_card_id];
                let ctx = crate::ability::condition::ConditionContext::with_moved_cards(
                    self,
                    &moved_one,
                );
                let passes = ctx.evaluate_condition(condition);
                self.activating_card = saved_activating;
                if !passes {
                    continue;
                }
                let num_key =
            (watcher_id.u32_count() << 16) | ability_idx.u32_count();
                let ekey = Self::opp_cause_key(
                    num_key,
                    moved_card_id,
                    self.movement_event_counter,
                );
                if !self.mods.record_opp_cause_fired(ekey) {
                    continue;
                }
                // Also claim the plain batch key so empty-batch rescan passes
                // (which bypass movement gating for composites) cannot
                // re-fire this watcher after the hook already did.
                if !self.this_batch_triggered_ability_ids.contains(&num_key) {
                    self.this_batch_triggered_ability_ids.push(num_key);
                }
                log::debug!(
                    "[OPP_CAUSE_WATCHER] firing {} (seat {}) on opponent-caused move of {}",
                    card_name,
                    owner_pid,
                    moved_card_id
                );
                self.trigger_auto_ability_by_index_refs(
                    AbilityTrigger::Auto,
                    owner_pid.clone(),
                    Some(card_no.clone()),
                    Some(watcher_id),
                    *ability_idx,
                    Some(&smallvec::smallvec![moved_card_id]),
                    None,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
pub fn trigger_auto_ability(
        &mut self,
        ability_id: String,
        trigger_type: AbilityTrigger,
        // Accepts a `PlayerId`, a `String`, or a `&str` so callers can pass an
        // already-shared id instead of allocating a throwaway copy of
        // "p1"/"p2" purely to hand it over.
        player_id: impl Into<crate::core::player::PlayerId>,
        // Same ergonomics: a `String`, a `&str`, or an already-shared
        // `ArcStr`. Callers holding the card's `card_no` (which IS an
        // `ArcStr` in the database) now pass the handle instead of allocating
        // a copy. The body only borrows the value.
        source_card_id: Option<impl Into<crate::core::types::ArcStr>>,
        explicit_card_id: Option<i16>,
        trigger_moved_cards: Option<SmallVec<[i16; 4]>>,
        triggering_member_id: Option<i16>,
    ) {
        // Resolve the card once, then try the ability printed on it and finally
        // the abilities it gained. Written as early returns rather than a nest
        // of if-lets so the three steps read in order. Each step searches with
        // `&self` and enqueues with `&mut self`, so the card borrow ends before
        // anything is queued.
        let Some(card_no) = source_card_id.map(Into::into) else {
            return;
        };
        let player_id = player_id.into();
        let card_id = explicit_card_id
            .or_else(|| self.find_card_by_number_for_player(&card_no, &player_id).1);
        let Some(cid) = card_id else {
            return;
        };
        let Some(card) = self.card_database.get_card(cid) else {
            return;
        };

        if let Some((ability_index, ability)) = self.find_printed_ability(
            &ability_id,
            &card_no,
            card,
            cid,
            &trigger_type,
        ) {
            self.enqueue_printed_ability(
                &ability_id,
                &card_no,
                cid,
                ability_index,
                ability,
                &player_id,
                &trigger_type,
                &trigger_moved_cards,
                triggering_member_id,
            );
            return;
        }
        self.enqueue_gained_ability(
            &ability_id,
            &card_no,
            cid,
            &player_id,
            &trigger_type,
            &trigger_moved_cards,
            triggering_member_id,
        );
    }

    /// The printed ability `ability_id` names, if `card` has it and the trigger
    /// is live on it. `ability_id` is `{card_no}_{text}`, so the text after the
    /// card number is what distinguishes two abilities on the same card.
    fn find_printed_ability(
        &self,
        ability_id: &str,
        card_no: &str,
        card: &crate::card::Card,
        cid: i16,
        trigger_type: &AbilityTrigger,
    ) -> Option<(usize, crate::Arc<crate::card::Ability>)> {
        let requested_text = ability_id
            .strip_prefix(card_no)
            .and_then(|suffix| suffix.strip_prefix('_'));
        for (ability_index, ability) in card.abilities.iter().enumerate() {
            let resolved_ability = ability.resolve();
            if Self::ability_matches_trigger(&resolved_ability, trigger_type)
                && requested_text == Some(resolved_ability.full_text.as_str())
                && !self.is_ability_invalidated(cid, trigger_type)
            {
                // `resolved_ability` is already the `Arc<Ability>`; calling
                // `ability.resolve()` again here would re-run the decode-slot
                // lookup and a second `Arc::clone` (an atomic increment) for a
                // value already in hand. One refcount bump per enqueue, removed.
                return Some((ability_index, resolved_ability));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_printed_ability(
        &mut self,
        ability_id: &str,
        card_no: &str,
        cid: i16,
        ability_index: usize,
        ability: crate::Arc<crate::card::Ability>,
        player_id: &str,
        trigger_type: &AbilityTrigger,
        trigger_moved_cards: &Option<SmallVec<[i16; 4]>>,
        triggering_member_id: Option<i16>,
    ) {
        crate::core::runtime_flags::trace_direct_trigger_enter(
            self,
            cid,
            ability_index,
            trigger_type.canonical_key(),
            player_id,
            trigger_moved_cards.as_deref().unwrap_or(&[]),
            triggering_member_id,
        );
        let entry = self.build_ability_queue_entry(
            crate::core::types::ArcStr::from(card_no),
            ability_index,
            ability,
            Some(cid),
            crate::core::player::PlayerId::from(player_id),
            AbilityTriggerContext {
                trigger_type: trigger_type.clone(),
                trigger_moved_cards: trigger_moved_cards.clone(),
                triggering_member_id,
            },
        );
        self.push_debug_note_fmt(format_args!(
            "queue+ {} card={} trigger={:?}",
            ability_id, entry.card_no, entry.trigger_type
        ));
        // snapshot_movements is captured in build_ability_queue_entry (A8/D104).
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!(
                "[ABILITY_QUEUE] enqueue owner={} card={} id={:?} ability={} trigger={:?}",
                entry.player_id,
                entry.card_no,
                entry.card_id,
                entry.ability_index,
                entry.trigger_type
            );
        }
        if *trigger_type == AbilityTrigger::LiveSuccess {
            self.record_live_success_fire((cid.u32_count() << 16) | ability_index.u32_count());
        }
        self.ability_queue.enqueue(entry);
        crate::core::runtime_flags::trace_direct_leave(self);
    }

    /// Enqueue a gained ability `ability_id` names (`{card_no}_gained_{idx}`),
    /// if this card has it and the trigger is live.
    #[allow(clippy::too_many_arguments)]
    fn enqueue_gained_ability(
        &mut self,
        ability_id: &str,
        card_no: &str,
        cid: i16,
        player_id: &str,
        trigger_type: &AbilityTrigger,
        trigger_moved_cards: &Option<SmallVec<[i16; 4]>>,
        triggering_member_id: Option<i16>,
    ) {
        if !ability_id.contains("_gained_") {
            return;
        }
        // The gained index is the last underscore-separated field.
        let Some(idx_str) = ability_id.rsplit('_').next() else {
            return;
        };
        let Ok(gidx) = idx_str.parse::<usize>() else {
            return;
        };
        // Search before mutating: the gained list is borrowed from self.
        let matched = self.gained_card_abilities.get(&cid).and_then(|list| {
            let ability = list.get(gidx)?;
            (Self::ability_matches_trigger(ability, trigger_type)
                && !self.is_ability_invalidated(cid, trigger_type))
                .then(|| crate::Arc::clone(ability))
        });
        let Some(ability) = matched else {
            return;
        };
        crate::core::runtime_flags::trace_direct_trigger_enter(
            self,
            cid,
            crate::ability::types::GAINED_ABILITY_INDEX_BASE + gidx,
            trigger_type.canonical_key(),
            player_id,
            trigger_moved_cards.as_deref().unwrap_or(&[]),
            triggering_member_id,
        );
        let entry = self.build_ability_queue_entry(
            crate::core::types::ArcStr::from(card_no),
            crate::ability::types::GAINED_ABILITY_INDEX_BASE + gidx,
            ability,
            Some(cid),
            crate::core::player::PlayerId::from(player_id),
            AbilityTriggerContext {
                trigger_type: trigger_type.clone(),
                trigger_moved_cards: trigger_moved_cards.clone(),
                triggering_member_id,
            },
        );
        if *trigger_type == AbilityTrigger::LiveSuccess {
            let ability_index = crate::ability::types::GAINED_ABILITY_INDEX_BASE + gidx;
            self.record_live_success_fire((cid.u32_count() << 16) | ability_index.u32_count());
        }
        self.ability_queue.enqueue(entry);
        crate::core::runtime_flags::trace_direct_leave(self);
    }

    /// Hot-path version of trigger_auto_ability that takes a numeric ability index
    /// instead of a string key. Avoids format!() allocations in the TAS scan loop.
    ///
    /// `source_card_id` is borrowed (`&str`) rather than owned: every caller
    /// already holds the card number as an `ArcStr`/`String` it is about to
    /// drop, and `build_ability_queue_entry` re-materialises an owned `String`
    /// for the entry anyway — so an owned `Option<String>` here would be a
    /// throwaway allocation that is only ever read as `&str`.
    ///
    /// `trigger_moved_cards` is likewise borrowed (`&SmallVec`): the scan
    /// loop clones the movement snapshot once, then re-cloned it per
    /// triggered ability only for `_refs` to clone it a second time into
    /// the queue entry. Passing a reference removes that per-ability clone
    /// (the entry's owned copy is the one that is actually stored).
    #[allow(clippy::too_many_arguments)]
pub fn trigger_auto_ability_by_index(
        &mut self,
        trigger_type: AbilityTrigger,
        player_id: impl Into<crate::core::player::PlayerId>,
        source_card_id: Option<&str>,
        explicit_card_id: Option<i16>,
        ability_index: usize,
        trigger_moved_cards: Option<&SmallVec<[i16; 4]>>,
        triggering_member_id: Option<i16>,
    ) {
        self.trigger_auto_ability_by_index_refs(
            trigger_type,
            player_id.into(),
            source_card_id.map(crate::core::types::ArcStr::from),
            explicit_card_id,
            ability_index,
            trigger_moved_cards,
            triggering_member_id,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn trigger_auto_ability_by_index_refs(
        &mut self,
        trigger_type: AbilityTrigger,
        player_id: crate::core::player::PlayerId,
        source_card_id: Option<crate::core::types::ArcStr>,
        explicit_card_id: Option<i16>,
        ability_index: usize,
        trigger_moved_cards: Option<&SmallVec<[i16; 4]>>,
        triggering_member_id: Option<i16>,
    ) {
        if let Some(card_id) = explicit_card_id {
            if self.is_ability_invalidated(card_id, &trigger_type) {
                return;
            }
            if let Some(card) = self.card_database.get_card(card_id) {
                if let Some(ar) = card.abilities.get(ability_index) {
                    let entry = self.build_ability_queue_entry(
                        source_card_id.unwrap_or_default(),
                        ability_index,
                        ar.resolve(),
                        Some(card_id),
                        player_id,
                        AbilityTriggerContext {
                            trigger_type: trigger_type.clone(),
                            trigger_moved_cards: trigger_moved_cards.map(|mc| mc.clone()),
                            triggering_member_id,
                        },
                    );
                    if crate::ability::debug::ABILITY_DEBUG
                        .load(core::sync::atomic::Ordering::Relaxed)
                    {
                        log::debug!(
                            "[ABILITY_QUEUE] enqueue owner={} card={} id={:?} ability={} trigger={:?}",
                            entry.player_id,
                            entry.card_no,
                            entry.card_id,
                            entry.ability_index,
                            entry.trigger_type
                        );
                    }
                    if trigger_type == AbilityTrigger::LiveSuccess {
                        self.record_live_success_fire(
                            (card_id.u32_count() << 16) | ability_index.u32_count(),
                        );
                    }
                    self.ability_queue.enqueue(entry);
                }
            }
        }
    }

    /// Search for a card in the specified player's zones first, fall back to the other player.
    /// Returns (card_database_id, instance_card_id) instead of cloning the full Card.
    fn find_card_by_number_for_player(
        &self,
        card_no: &str,
        player_id: &str,
    ) -> (Option<i16>, Option<i16>) {
        let preferred = if player_id == self.player1.id || player_id == "p1" {
            &self.player1
        } else {
            &self.player2
        };
        let other = if core::ptr::eq(preferred, &self.player1) {
            &self.player2
        } else {
            &self.player1
        };
        let result = self.search_player_zones_for_card(card_no, preferred);
        if result.0.is_some() {
            return result;
        }
        self.search_player_zones_for_card(card_no, other)
    }

    /// Search for a card by card_no in the specified player's zones.
    /// Returns (card_database_id, instance_card_id) instead of cloning the full Card.
    fn search_player_zones_for_card(
        &self,
        card_no: &str,
        player: &Player,
    ) -> (Option<i16>, Option<i16>) {
        for id in &player.hand.cards {
            if let Some(card) = self.card_database.get_card(*id) {
                if card.card_no == card_no {
                    return (Some(*id), Some(*id));
                }
            }
        }
        for stage_card_id in &player.stage.stage {
            if *stage_card_id != -1 {
                if let Some(card) = self.card_database.get_card(*stage_card_id) {
                    if card.card_no == card_no {
                        return (Some(*stage_card_id), Some(*stage_card_id));
                    }
                }
            }
        }
        for waitroom_card_id in &player.waitroom.cards {
            if let Some(card) = self.card_database.get_card(*waitroom_card_id) {
                if card.card_no == card_no {
                    return (Some(*waitroom_card_id), Some(*waitroom_card_id));
                }
            }
        }
        for live_card_id in &player.live_card_zone.cards {
            if let Some(card) = self.card_database.get_card(*live_card_id) {
                if card.card_no == card_no {
                    return (Some(*live_card_id), Some(*live_card_id));
                }
            }
        }
        for success_card_id in &player.success_live_card_zone.cards {
            if let Some(card) = self.card_database.get_card(*success_card_id) {
                if card.card_no == card_no {
                    return (Some(*success_card_id), Some(*success_card_id));
                }
            }
        }
        (None, None)
    }

    /// Recursive condition-tree search: first non-empty group filter found.
    fn condition_tree_group_names(
        cond: &crate::card::Condition,
    ) -> Option<&[String]> {
        if let Some(g) = cond.get_group_names() {
            if !g.is_empty() {
                return Some(g);
            }
        }
        if let Some(children) = cond.get_conditions() {
            for c in children {
                if let Some(g) = Self::condition_tree_group_names(c) {
                    return Some(g);
                }
            }
        }
        None
    }

    /// Internal: Process all standby abilities for a single player.
    /// Stops early if an ability creates a pending choice.
    /// Trigger each_time abilities on live cards for a specific member's resolution.
    /// Called after a LiveStart/LiveSuccess ability resolves successfully.
    /// Only fires when the resolved card is a STAGE MEMBER (not a live card in the
    /// live_card_zone), matching the "メンバーの" (member's) condition in each_time text.
    /// Enqueues each matching each_time ability with `triggering_member_id` set to `member_card_id`.
    pub fn trigger_each_time_for_member(
        &mut self,
        player_id: &str,
        trigger_substring: &str,
        member_card_id: i16,
    ) {
        // Only fire for stage member cards -- live cards' own LiveStart/LiveSuccess
        // must NOT trigger each_time (each_time watches "メンバーの" = member's abilities).
        let player = if player_id == self.player1.id || player_id == "p1" {
            &self.player1
        } else {
            &self.player2
        };
        let is_on_stage = player.stage.stage.contains(&member_card_id);
        if !is_on_stage {
            return;
        }
        let mut abilities: Vec<(i16, usize, i16)> = Vec::new();
        for &card_id in &player.live_card_zone.cards {
            if let Some(card) = self.card_database.get_card(card_id) {
                for (ability_idx, ar) in card.abilities.iter().enumerate() {
                    // Borrow, don't own: the each_time scan resolves every
                    // ability of every live card on each resolution-watcher
                    // event; `resolve()` is an atomic RMW per ability for a
                    // field read.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    if ability.triggers.as_deref() != Some(crate::triggers::AUTO) {
                        continue;
                    }
                    let effect = match &ability.effect {
                        Some(e) => e,
                        None => continue,
                    };
                    if effect.filter().trigger_type.as_deref() != Some("each_time") {
                        continue;
                    }
                    // Parser-stamped watched trigger label; no condition-text scan.
                    if effect.filter().watched_trigger.as_deref() != Some(trigger_substring) {
                        continue;
                    }
                    // The triggering member must satisfy the watcher's GROUP
                    // filter (e.g. 『μ's』のメンバーの…能力が解決したとき).
                    // Q255 keeps the position requirement loose — the member
                    // may already have left center by resolution time — so
                    // only group identity is enforced here.
                    if let Some(groups) = effect
                        .condition
                        .as_ref()
                        .and_then(|c| Self::condition_tree_group_names(c))
                    {
                        let member_matches = groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(
                                &self.card_database,
                                member_card_id,
                                Some(g.as_str()),
                            )
                        });
                        log::debug!(
                            "[RESOLVE_WATCHER] card={} member={} groups={:?} match={}",
                            card.card_no,
                            member_card_id,
                            groups,
                            member_matches
                        );
                        if !member_matches {
                            continue;
                        }
                    }
                    abilities.push((card_id, ability_idx, card_id));
                }
            }
        }
        for (cid, ability_idx, _) in abilities {
            let card_no = self
                .card_database
                .get_card(cid)
                .map(|c| c.card_no.clone())
                .unwrap_or_default();
            self.trigger_auto_ability_by_index_refs(
                crate::game_state::AbilityTrigger::Auto,
                crate::core::player::PlayerId::from(player_id),
                Some(card_no.clone()),
                Some(cid),
                ability_idx,
                None,
                Some(member_card_id),
            );
        }
    }
}
