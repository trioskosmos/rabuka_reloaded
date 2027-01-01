pub mod trigger;
pub mod bus_index;
pub mod event_bus;
pub(crate) mod typed_dispatch;
pub mod queue;
pub mod choice;
pub mod effects;
pub mod loop_detect;

use crate::core::constants::CountCast;
use crate::core::game_state::GameState;
use crate::core::types::Phase;
use crate::player::{Player, Seat};
use smallvec::SmallVec;
use crate::ability::enums::ZoneId;
// `Vec`/`ToString` are in the std prelude but not the `no_std`
// one; the gated import keeps the ungated code below (the
// prohibition split and the ability-resolution log builder)
// compiling on console targets.
#[cfg(feature = "no_std")]
use alloc::{string::ToString, vec::Vec};

fn _prohibition_destination_blocks(dest: &str, zone: &str) -> bool {
    if dest.is_empty() {
        return zone == ZoneId::SuccessLiveZone.to_str();
    }
    let dest_zone = ZoneId::from_str(dest);
    let target_zone = ZoneId::from_str(zone);
    dest_zone == target_zone
        || (dest_zone == Some(ZoneId::LiveCardZone) && target_zone == Some(ZoneId::SuccessLiveZone))
        || (dest_zone == Some(ZoneId::SuccessLiveZone) && target_zone == Some(ZoneId::LiveCardZone))
}

impl GameState {

    /// Canonical trigger key for the ability being resolved.
    ///
    /// The queue entry records the trigger that actually fired (the scan that
    /// enqueued it), so prefer it over scanning the ability's whole `triggers`
    /// text: a multi-trigger ability like `ライブ開始時, 登場` would otherwise
    /// always come out as `debut` from the text scan regardless of which
    /// trigger fired, mislabelling the `trigger_evaluation`/`ability_resolution`
    /// pair. The text scan stays as the fallback for resolutions with no queue
    /// entry (constants, standalone pushes).
    pub fn resolving_trigger_key(&self, triggers: Option<&str>) -> String {
        if let Some(entry) = self.ability_queue.current_entry() {
            return entry.trigger_type.canonical_key().to_string();
        }
        match triggers {
            Some(raw) => crate::triggers::canonical_trigger(raw),
            None => "unknown".to_string(),
        }
    }

    /// Negated-ability skip logging/completion. Logging-only: it never
    /// touches the resolver borrow the doc below warns about.
    fn skip_negated_ability(
        &mut self,
        card_id: Option<i16>,
        ability: &crate::card::Ability,
        ability_index: usize,
    ) {
        log::debug!(
            "[NEGATED] card_id={:?} is negated -- skipping ability resolution",
            card_id
        );
        // Update the matching trigger_evaluation entry so it doesn't stay "pending"
        let card_name = card_id
            .and_then(|id| self.card_database.get_card(id))
            .map(|c| c.name.to_string())
            .unwrap_or_default();
        let pp = self.player_prefix_id().clone();
        let trigger_str = self.resolving_trigger_key(ability.triggers.as_deref());
        let ability_text = ability.full_text.clone();
        let zone = card_id
            .map(|cid| {
                if self.player1.stage.stage.contains(&cid) {
                    "stage"
                } else if self.player1.live_card_zone.cards.contains(&cid) {
                    "live_card_zone"
                } else if self.player2.stage.stage.contains(&cid) {
                    "stage"
                } else if self.player2.live_card_zone.cards.contains(&cid) {
                    "live_card_zone"
                } else {
                    "?"
                }
            })
            .unwrap_or("?");
        // Push ability_resolution entry
        if crate::core::runtime_flags::logging_enabled()
            || crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
        {
            let log_text = format!(
                "{pp} {card_name} [{zone}]: [[log_ability_result:trigger=trigger_{trigger_str},result=result_skipped_negated]]"
            );
            self.push_rule_log_fmt(format_args!("{}", log_text));
            if !crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                self.ability_queue.complete_current();
                self.activating_card = None;
                self.activating_ability_index = None;
                return;
            }
            let fallback_entry = crate::types::LogEntry {
                text: log_text,
                turn: self.turn_number,
                player_label: pp.to_string(),
                source_card_id: card_id,
                source_card_name: Some(card_name),
                category: "ability_resolution".to_string(),
                metadata: Some(crate::core::types::LogMetadata::AbilityResolution {
                    result: "skipped".to_string(),
                    trigger: trigger_str.clone(),
                    #[cfg(feature = "serde_support")]
                    items: Vec::new(),
                    ability_text: ability_text.to_string(),
                    zone: zone.to_string(),
                    error: Some("cards".to_string()),
                    resolved: Some(false),
                }),
            };
            // Commit to the matching trigger_evaluation entry, or push standalone.
            self.commit_or_push_structured(
                card_id,
                &trigger_str,
                Some(ability_index),
                crate::core::types::LogMetadata::AbilityResolution {
                    result: "skipped".to_string(),
                    trigger: trigger_str.clone(),
                    #[cfg(feature = "serde_support")]
                    items: Vec::new(),
                    ability_text: ability_text.to_string(),
                    zone: zone.to_string(),
                    error: Some("card negated".to_string()),
                    resolved: Some(false),
                },
                fallback_entry,
            );
        }
        self.ability_queue.complete_current();
        self.activating_card = None;
        self.activating_ability_index = None;
    }

    /// Resolve the active queue entry while keeping its resolver and completion
    /// state in one borrow of `GameState`. A helper split is not safe without
    /// transferring part of that state out: `resolve_ability` mutably borrows
    /// `GameState`, while the same flow must read and update queue entry flags,
    /// store the resolver for choice resume, and preserve the exact post-resolve
    /// scan and debug-log ordering. Keep this ownership boundary intact.
    pub(crate) fn process_current_ability(&mut self) {
        #[cfg(not(feature = "no_std"))]
        let _timer = crate::timer::Timer::start("resolve::current_ability");
        // Scoped allocation trace. Free unless `RABUKA_TRACE_AT` names this
        // site, and compiled out entirely without the feature. This one is
        // reached from inside `execute_and_settle`, so the bench cannot arm it
        // from outside — and it is the largest self-time site in the engine.
        #[cfg(feature = "alloc_tracker")]
        let _alloc_trace = crate::alloc_counter::maybe_arm("process_current_ability");
        // Safety timeout: a runaway ability re-trigger loop (e.g. an each_time
        // watcher re-queued by its own effect's movement) must never spin forever.
        // Abort resolution past an absurd number of calls instead of hanging or
        // overflowing a counter.
        //
        // SCOPED TO ONE RESOLUTION CHAIN, and that scoping is load-bearing: a
        // process-lifetime counter would abort every later game/sweep once the
        // cumulative total crossed the budget, silently discarding pending
        // abilities. The counter is reset whenever a fresh settle begins.
        if self.pca_calls_in_chain > 200_000 {
            log::error!(
                "[PCA_TIMEOUT] exceeded 200k process_current_ability calls in one resolution \
                 chain; aborting to break runaway loop"
            );
            self.ability_queue.clear();
            return;
        }
        self.pca_calls_in_chain += 1;
        let (card_id, card_no, ability, ability_index, trigger_type, cost_already_paid) = {
            let entry = match self.ability_queue.current_entry() {
                Some(e) => e,
                None => return,
            };
            log::debug!(target: "rabuka_engine::events",
                "{} resolving {} ({}, id={:?}) ability={} trigger={:?} resume={} cost_paid={} effect_started={}",
                entry.player_id,
                entry.card_id.and_then(|cid| self.card_database.get_card(cid))
                    .map(|c| c.name.as_ref()).unwrap_or("unknown"),
                entry.card_no,
                entry.card_id,
                entry.ability_index,
                entry.trigger_type,
                self.ability_queue.has_resolver(),
                entry.cost.paid,
                entry.effect_started
            );
            (
                entry.card_id,
                entry.card_no.clone(),
                entry.ability.clone(),
                entry.ability_index,
                entry.trigger_type.clone(),
                entry.cost.paid,
            )
        };

        if card_id.is_some_and(|id| self.is_ability_invalidated(id, &trigger_type)) {
            self.skip_negated_ability(card_id, &ability, ability_index);
            return;
        }

        crate::core::runtime_flags::trace_resolve(
            &card_no,
            card_id,
            ability_index,
            trigger_type.canonical_key(),
        );

        self.activating_card = card_id;
        self.activating_ability_index = Some(ability_index);

        // Check if a resolver already exists (e.g., cost phase completed, effect needs to run).
        // If so, reuse it -- it carries state (revealed_cost_cards, etc.) needed by the effect.
        let mut resolver = if self.ability_queue.has_resolver() {
            let mut r = self.ability_queue.take_resolver().unwrap();
            // Don't reset moved_cards/selected_cards -- the effect may need
            // them for cost_reference (e.g. previous_moved_card) or conditions.
            r.selection.cards.clear();
            // Preserve spawn_context.target across resolver re-use:
            // when resume_pending_commands sets it for an opponent route and
            // process_current_ability is called again, it must survive the
            // reset so the opponent-choice routing can still see it.
            let saved_target = r.in_flight.spawn_context.target.clone();
            r.in_flight.spawn_context = crate::ability::types::EffectSpawnContext::default();
            r.in_flight.spawn_context.target = saved_target;
            r.awaiting.stage_cards = SmallVec::new();
            r.in_flight.execution_context = crate::ability::types::ExecutionContext::None;
            // Clear pending_choice: the previous call stored it in the queue,
            // and it must not block re-execution of the effect on the next pass.
            r.awaiting.choice = None;
            // Deferred binary sub-costs belong to the finished cost payment;
            // never carry a stale vec across a resolver re-use.
            r.awaiting.deferred.clear_deferred_costs();
            r
        } else {
            crate::Box::new(crate::ability::resolver::AbilityResolver::new(
                self.card_database.clone(),
                card_id,
            ))
        };

        resolver.session.debug_trace =
            crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed);

        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("resolve::resolve_ability_total");
        let resolve_result = resolver.resolve_ability(self, ability.clone(), card_id, ability_index);
        #[cfg(not(feature = "no_std"))]
        drop(_t);
        match resolve_result {
            Ok(()) => {
                self.push_debug_note_fmt(format_args!(
                    "resolve ok card={:?} idx={} pending_choice={}",
                    card_id,
                    ability_index,
                    resolver.awaiting.choice.is_some()
                ));
            }
            Err(e) => {
                self.push_debug_note_fmt(format_args!(
                    "resolve FAIL card={:?} idx={} err={}",
                    card_id, ability_index, e
                ));
                log::debug!("[ABILITY_RESOLUTION] card={:?} ability={} error={}", card_id, ability_index, e);
                self.ability_queue.complete_current();
                self.clear_effect_tracking();
                return;
            }
        }
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!(
                "[ABILITY_RESOLUTION] card={:?} ability={} status={}",
                card_id,
                ability_index,
                if resolver.awaiting.choice.is_some() { "waiting_for_choice" } else { "finished" }
            );
        }

        // Sync resolver state to GameState before the resolver may be dropped.
        // The condition system and other subsystems read GameState directly.
        if resolver.session.debug_trace {
            self.last_ability_trace = Some(resolver.in_flight.pipeline.trace.clone());
        }

        if let Some(ref c) = resolver.awaiting.choice {
            let is_choice_type = self
                .ability_queue
                .current_entry()
                .and_then(|e| e.choice.route.as_ref())
                == Some(&crate::ability::types::ChoiceRoute::Choice);

            // Don't set cost_paid for is_select_action choices -- those are
            // "select which target" prompts (e.g. change_state wait) where
            // the actual state change is applied during choice resolution.
            // Setting cost_paid here would prevent the cost handler from
            // re-entering to apply the change.
            let is_deferred = matches!(
                c,
                crate::ability::types::Choice::SelectCard {
                    is_select_action: true,
                    ..
                }
            );
            if !cost_already_paid && !is_deferred {
                if let Some(e) = self.ability_queue.current_entry_mut() {
                    e.mark_cost_paid();
                }
            }
            if let Some(e) = self.ability_queue.current_entry_mut() {
                if (cost_already_paid || ability.cost.is_none()) && !is_choice_type {
                    e.effect_started = true;
                }
            }

            // If the resolver was executing for opponent (handle_both_targets,
            // execute_move_cards_both, or opponent_action wrapper), route the choice
            // to the opponent player.
            let route_targets_opponent = self
                .ability_queue
                .current_entry()
                .and_then(|entry| entry.choice.route.as_ref())
                .is_some_and(|route| route.is_position_change_opponent());
            let targets_opponent = match c {
                crate::ability::types::Choice::SelectCard {
                    target_player_id: Some(tpid),
                    ..
                } if tpid == "opponent"
                    && resolver.in_flight.spawn_context.target.as_deref() == Some("opponent") =>
                {
                    true
                }
                crate::ability::types::Choice::SelectPosition { .. }
                    if matches!(
                        resolver.in_flight.execution_context,
                        crate::ability::types::ExecutionContext::MoveCardsPosition { ref target, .. }
                        if target == "opponent"
                    ) =>
                {
                    true
                }
                crate::ability::types::Choice::SelectTarget { target, .. }
                    if target == "position|destination"
                        && (resolver.in_flight.spawn_context.target.as_deref() == Some("opponent")
                            || route_targets_opponent) =>
                {
                    true
                }
                _ => false,
            };

            // If the choice has an explicit picker, use that to determine who makes the choice
            let picker = match c {
                crate::ability::types::Choice::SelectCard { picker: Some(ref p), .. } => Some(p.as_str()),
                _ => None,
            };
            if let Some(entry) = self.ability_queue.current_entry_mut() {
                let preserved_picker = entry.choice.player_id.is_some();
                // Preserve the answer seat if already set by the executor
                // (e.g. execute_choice uses choice_maker).
                if entry.choice.player_id.is_none() {
                    let choice_player = if let Some(p) = picker {
                        if p == "opponent" {
                            if entry.player_id == "p1" { "p2" } else { "p1" }
                        } else {
                            &entry.player_id
                        }
                    } else if targets_opponent {
                        if entry.player_id == "p1" { "p2" } else { "p1" }
                    } else {
                        &entry.player_id
                    };
                    entry.choice.set_player_id(crate::core::player::PlayerId::from(choice_player));
                }
                log::debug!(
                    "[CHOICE_ROUTING] owner={} picker={:?} explicit_picker={:?} preserved={} targets_opponent={} spawn={:?} action={:?}",
                    entry.player_id,
                    entry.choice.player_id,
                    picker,
                    preserved_picker,
                    targets_opponent,
                    resolver.in_flight.spawn_context.target,
                    resolver.owner.executing.as_ref().map(|e| e.action)
                );
            }

            resolver.store_pending_choice(self);
            // MOVE the choice into the queue instead of deep-cloning it: a
            // `SelectCard` prompt owns several description strings, an options
            // vector and resolved card lists. The stored resolver's
            // `awaiting.choice` is never read afterwards — re-entry clears it
            // (see the `has_resolver` branch above), and `QueueState` is the
            // single owner of the presented prompt.
            let choice = resolver
                .awaiting
                .choice
                .take()
                .expect("pending choice vanished while pausing the queue");
            self.ability_queue.set_resolver(resolver);
            self.ability_queue.pause_for_choice(choice);
        } else {
            // Capture card_no and player_id BEFORE complete_current()
            // resets the queue.
            let current_pid = self
                .ability_queue
                .current_entry()
                .map(|e| e.player_id.clone())
                .unwrap_or_default();

            // Capture info for post-resolution each_time trigger
            let resolved_trigger_type = self
                .ability_queue
                .current_entry()
                .map(|e| e.trigger_type.clone());
            let resolved_card_id = self.ability_queue.current_entry().and_then(|e| e.card_id);
            let resolved_optional_cost = self
                .ability_queue
                .current_entry()
                .and_then(|e| e.cost.optional_result);

            // Build the ability key for the just-completed ability so the
            // re-scan can skip re-enqueueing this SPECIFIC ability while
            // still allowing OTHER abilities (e.g. each_time) on the same
            // card to fire.
            let just_completed_key: Option<u32> =
                self.ability_queue.current_entry().and_then(|e| {
        let cid = e.card_id?.u32_count();
        let idx = e.ability_index.u32_count();
                    Some((cid << 16) | idx)
                });

            self.ability_queue.complete_current();
            // Keep activating_card/ability_index alive through the post-resolution
            // TAS scan below -- the re-enqueue guard uses them to prevent
            // re-enqueueing the exact same ability (e.g. each_time watchers that
            // would re-trigger on the same movement batch that just queued them).
            // Cleared AFTER the TAS scan, before process_pending_auto_abilities.
            // Scan stage watchers (e.g. each_time triggers) BEFORE clearing
            // recently_moved_cards so their preceding_moved conditions pass.
            // Trigger types: each_time:discard, each_time:area_move, each_time:energy_placed
            if self.recently_moved_cards().is_some()
                || self.last_energy_placed_by_effect()
                || !self.recently_appeared_cards.is_empty()
            {
                if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
                {
                    log::trace!(
                        "[AUTO_SCAN] scanning stage watchers pid={} moved={:?}",
                        current_pid,
                        self.recently_moved_cards()
                    );
                }
                let moved = self.recently_moved_cards().unwrap_or_default();
                self.set_just_completed(just_completed_key);
                self.trigger_auto_abilities_for_player_with_event(&current_pid, &moved);
                // just_completed_ability_key intentionally NOT cleared here --
                // process_pending_auto_abilities' post-loop TAS also needs the
                // guard to prevent re-enqueueing the same each_time watcher on
                // stale movement data.

                // TAS scan above already caught all AUTO abilities including
                // trigger_type: "each_time". No separate each_time scan needed.
            }
            // Clear activating_card AFTER the TAS scan (the re-enqueue guard
            // uses it to prevent re-enqueueing the just-completed ability).
            self.activating_card = None;
            self.activating_ability_index = None;
            // Post-resolution each_time trigger for LiveStart/LiveSuccess.
            // Only fires if the effect was actually executed (cost was paid
            // or no optional cost was declined).
            if resolved_optional_cost != Some(false) {
                if let Some(crate::game_state::AbilityTrigger::LiveStart) = resolved_trigger_type {
                    if let Some(cid) = resolved_card_id {
                        self.trigger_each_time_for_member(
                            &current_pid,
                            crate::triggers::LIVE_START,
                            cid,
                        );
                    }
                } else if let Some(crate::game_state::AbilityTrigger::LiveSuccess) =
                    resolved_trigger_type
                {
                    if let Some(cid) = resolved_card_id {
                        self.trigger_each_time_for_member(
                            &current_pid,
                            crate::triggers::LIVE_SUCCESS,
                            cid,
                        );
                    }
                }
            }
            self.clear_effect_tracking();
        }
    }

    /// Pending ability-queue depth. Exposed so the bot's `project_live_start`
    /// can tell "the live-start scan queued nothing" apart from "it queued
    /// abilities that resolved to nothing" — the two are indistinguishable from
    /// the projected board alone, and both look like a bit-identical null.
    pub fn ability_queue_len(&self) -> usize {
        self.ability_queue.len()
    }

    pub fn entry_effect(&self) -> Option<&crate::card::AbilityEffect> {
        self.ability_queue
            .current_entry()
            .and_then(|e| e.ability.effect.as_deref())
    }

    pub fn entry_cost(&self) -> Option<&crate::card::AbilityCost> {
        self.ability_queue
            .current_entry()
            .and_then(|e| e.ability.cost.as_deref())
    }

    /// `&'static str` because both arms are `ZoneId::to_str()` over the closed
    /// zone enum — no allocation, and no borrow of `gs`.
    pub fn entry_destination(&self) -> Option<&'static str> {
        if let Some(entry) = self.ability_queue.current_entry() {
            if !entry.effect_started {
                if let Some(ref cost) = entry.ability.cost {
                    if let Some(dest) = cost.destination {
                        return Some(dest.to_str());
                    }
                }
            }
        }
        self.entry_effect().and_then(|e| e.destination.map(|d| d.to_str()))
    }

    pub fn entry_choice_card_no(&self) -> Option<crate::ability::types::ChoiceRoute> {
        self.ability_queue
            .current_entry()
            .and_then(|e| e.choice.route.clone())
    }

    pub fn entry_conditional_choice(&self) -> Option<crate::ability::queue::ConditionalChoice> {
        self.ability_queue
            .current_entry()
            .and_then(|e| e.choice.conditional.clone())
    }

    /// Read trigger_moved_cards from the current queue entry (snapshot of
    /// recently_moved_cards at enqueue time). Used by source:"those_cards"
    /// in batch conditions to resolve to only the trigger cards.
    pub fn entry_trigger_moved_cards(&self) -> Option<SmallVec<[i16; 4]>> {
        self.ability_queue
            .current_entry()
            .and_then(|e| e.trigger_snapshots.moved_cards.clone())
    }

    /// Read `trigger_appeared_cards` from the current queue entry (the enqueue-time
    /// appearance snapshot). The appearance mirror of `entry_trigger_moved_cards`:
    /// a self-referential 登場/移動 condition re-evaluated at effect time finds the
    /// live appearance batch already consumed, so it falls back to this snapshot to
    /// decide which card appeared to trigger the ability.
    pub fn entry_trigger_appeared_cards(&self) -> Option<SmallVec<[i16; 4]>> {
        self.ability_queue
            .current_entry()
            .map(|e| e.trigger_snapshots.appeared_cards.clone())
    }

    /// Find the latest area move (stage→stage) in the entry's snapshot_movements.
    pub fn entry_snapshot_last_area_move_card_id(&self) -> Option<i16> {
        self.ability_queue
            .current_entry()
            .and_then(|e| {
                e.trigger_snapshots.movements.iter().rev().find(|m| {
                    m.source_zone == crate::types::ZoneId::Stage
                        && m.dest_zone == crate::types::ZoneId::Stage
                })
            })
            .map(|m| m.moved_card_id)
    }

    pub fn entry_snapshot_last_area_move_by_player(&self) -> Option<crate::core::types::ArcStr> {
        self.ability_queue
            .current_entry()
            .and_then(|e| {
                e.trigger_snapshots
                    .movements
                    .iter()
                    .rev()
                    .find(|m| m.source_zone == "stage" && m.dest_zone == "stage")
            })
            .map(|m| m.cause_player_id.clone())
    }

    /// Resolve which player "self" refers to based on the ability master's player_id.
    /// The ability queue entry stores which player activated this ability.
    ///
    /// Borrows rather than returning an owned `String`: callers only compare
    /// the value against seat labels, and this runs on hot resolution paths.
    #[inline]
    pub fn ability_master_id(&self) -> Option<&str> {
        self.ability_queue
            .current_entry()
            .map(|e| e.player_id.as_str())
            // An idle-queue pause synthesises a placeholder entry with an
            // EMPTY player_id (queue.rs pause_for_choice). `Some("")` must
            // not shadow the activating-card fallback in
            // `resolve_master_id` — and label resolvers read any `Some(_)`
            // master as seat 0, so "" would silently mean player1.
            .filter(|s| !s.is_empty())
    }

    /// Shared master-player resolution — used by both mut/non-mut variants.
    /// Checks the queue entry (ability_master_id) first, then falls back to the
    /// owning player of the activating card, so both arms agree on "both".
    fn resolve_master_id(&self) -> Option<&str> {
        self.ability_master_id().or_else(|| {
            self.activating_card.and_then(|cid| {
                // locate_card covers decks/exclusion/under-cards too; the
                // narrower owner_of_card misses e.g. a P2 activating card
                // sitting in its main deck, which then resolved "self" to
                // P1 and inverted "opponent". owner_of_card keeps serving
                // its physical-zone callers (movement recorder preference).
                self.locate_card(cid).map(|(seat, _)| {
                    if seat == 0 {
                        self.player1.id.as_str()
                    } else {
                        self.player2.id.as_str()
                    }
                })
            })
        })
    }

    /// The one seat-resolution rule: explicit seat labels resolve
    /// directly; `"self"`/`"opponent"` resolve through the ability master
    /// (queue entry, else the activating card's located owner — see
    /// [`Self::resolve_master_id`]). EVERYTHING else is `None`: unknown
    /// master, unrecognised master id, `"both"` (a single-`&Player` API
    /// cannot honour it — use `execute_for_targets`), or an unrecognised
    /// target label. Callers must refuse on `None`; there is deliberately
    /// no default seat, because defaulting is exactly how an ability
    /// choice ended up offered to the wrong player.
    pub fn resolve_target_seat(&self, target: &str) -> Option<u8> {
        if let Some(seat) = Seat::from_label(target) {
            return Some(seat.index());
        }
        match target {
            "self" => self
                .resolve_master_id()
                .and_then(|m| self.try_seat_index_by_id(m)),
            "opponent" => self
                .resolve_master_id()
                .and_then(|m| self.try_seat_index_by_id(m))
                .map(|s| 1 - s),
            _ => None,
        }
    }

    /// Fail-closed target resolution: `None` (error-logged) when the seat
    /// cannot be resolved. Choice/cost/effect execution paths must use
    /// this and refuse to act on `None` — never fall back to a seat.
    pub fn try_resolve_target_player_mut(&mut self, target: &str) -> Option<&mut Player> {
        match self.resolve_target_seat(target) {
            Some(0) => Some(&mut self.player1),
            Some(1) => Some(&mut self.player2),
            _ => {
                log::error!(
                    "try_resolve_target_player_mut unresolvable target '{}' (master={:?}, activating={:?}) — refusing, no seat defaulted",
                    target,
                    self.resolve_master_id(),
                    self.activating_card
                );
                None
            }
        }
    }

    /// Which player owns `card_id`, and which zone currently holds it.
    ///
    /// [`Self::owner_of_card`] answers "whose card is this" for the zones card
    /// abilities care about. This one also covers the decks, the exclusion
    /// zone and stage under-cards, and returns the ZONE as well, because the
    /// movement recorder runs right after a card lands anywhere at all and
    /// needs both facts to build a typed [`crate::types::MovedCard`].
    ///
    /// `None` means "in no zone" — a card parked in a transient buffer (a
    /// look-at pool, a resolver `ordered` list) or sitting in the shared
    /// resolution zone, which has no owner. Callers must not read `None` as
    /// "the other player's card".
    pub fn locate_card(&self, card_id: i16) -> Option<(u8, crate::types::ZoneId)> {
        use crate::types::ZoneId;
        for (seat, player) in [(0u8, &self.player1), (1u8, &self.player2)] {
            if player.stage.stage.contains(&card_id) {
                return Some((seat, ZoneId::Stage));
            }
            if player.hand.cards.contains(&card_id) {
                return Some((seat, ZoneId::Hand));
            }
            if player.waitroom.cards.contains(&card_id) {
                return Some((seat, ZoneId::Waitroom));
            }
            if player.live_card_zone.cards.contains(&card_id) {
                return Some((seat, ZoneId::LiveCardZone));
            }
            if player.success_live_card_zone.cards.contains(&card_id) {
                return Some((seat, ZoneId::SuccessLiveZone));
            }
            if player.energy_zone.cards.contains(&card_id) {
                return Some((seat, ZoneId::EnergyZone));
            }
            if player.main_deck.cards.contains(&card_id) {
                return Some((seat, ZoneId::Deck));
            }
            if player.energy_deck.cards.contains(&card_id) {
                return Some((seat, ZoneId::EnergyDeck));
            }
            if player.exclusion_zone.cards.contains(&card_id) {
                return Some((seat, ZoneId::ExclusionZone));
            }
            if player
                .stage
                .under_cards
                .iter()
                .any(|under| under.contains(&card_id))
            {
                return Some((seat, ZoneId::UnderMember));
            }
        }
        None
    }

    /// Drop every snapshot entry for `card_id` from the revealed-cards lists.
    ///
    /// `revealed_cards` (+ parallel meta, + per-seat cheer buffers) is a
    /// *visibility record*, not a second home for the card: after a yell
    /// the same ids legitimately also sit in the waitroom. But once an
    /// effect physically transfers the card (waitroom → deck_top, hand →
    /// stage, …) the snapshot entry is stale — a later revealed-source
    /// effect would copy the card a second time, duplicating one card into
    /// two zones. Callers: every physical-transfer primitive, right after
    /// the take succeeds.
    pub fn purge_revealed_snapshot(&mut self, card_id: i16) {
        let _ = self.remove_revealed_card_all(card_id);
        self.player1_cheer_revealed_cards.retain(|c| *c != card_id);
        self.player2_cheer_revealed_cards.retain(|c| *c != card_id);
    }

    /// Is snapshot entry `idx` stale because its card has been re-homed
    /// into a main deck or a hand since the reveal?
    ///
    /// Only limbo-originated kinds (Yell/ReYell/Untracked — cards taken
    /// off the deck into the resolution limbo, then drained to the
    /// waitroom) can go stale this way: a deck refresh shuffles the
    /// drained waitroom copy back into the deck, or another effect moves
    /// it there (deck_top), while the snapshot entry persists. Offered
    /// picks must then be excluded — executing them would copy the card
    /// (e.g. a refreshed card duplicated into deck + hand).
    /// Ability/Cost in-place reveals keep the card legitimately in place
    /// and are never excluded here. Only the Deck zone triggers this:
    /// locate-by-id cannot tell aliased sibling copies apart (fixtures
    /// push one id into stage/hand/deck simultaneously), and other
    /// re-homes (hand/stage/…) are already covered by
    /// `purge_revealed_snapshot` at the transfer primitives.
    pub fn revealed_entry_rehomed(&self, idx: usize) -> bool {
        use crate::types::{Phase, RevealType, ZoneId};
        // Staleness is an LVD-window hazard only: during Performance the
        // limbo pool is legitimately offered (Dia/Mitsuki discard-reveals,
        // extra-yell picks), and locate-by-id cannot tell aliased sibling
        // copies apart in synthetic fixtures (one id pushed 60× into a
        // deck reads as "in deck" for every snapshot entry).
        if self.current_phase != Phase::LiveVictoryDetermination {
            return false;
        }
        let Some(cid) = self.revealed_cards.get(idx).copied() else {
            return false;
        };
        let Some(meta) = self.revealed_card_meta.get(idx) else {
            return false;
        };
        if !matches!(
            meta.reveal_type,
            RevealType::Yell | RevealType::ReYell | RevealType::Untracked
        ) {
            return false;
        }
        match self.locate_card(cid) {
            // Deck: refresh / deck_top re-homes (g24, g7). Hand: a
            // look-and-select pick or tutor already took this copy
            // (g195: Honoka's dig added it, START!!'s revealed move then
            // copied it to deck_top). Stage is deliberately excluded:
            // fixtures alias one id onto stage + snapshot, and stage
            // re-homes from effects go through the purging transfer
            // primitives.
            Some((_, zone)) => zone == ZoneId::Deck || zone == ZoneId::Hand,
            None => false,
        }
    }

    /// The single seat-ownership lookup for a card id.
    ///
    /// Physical zones come from [`Self::locate_card`] (stage, under-cards,
    /// hand, waitroom, live/success/energy zones, decks, exclusion). A card
    /// that is currently in flight is resolved from its owner record instead:
    /// the shared resolution zone's parallel `owners` vec, then the revealed
    /// pool's per-entry metadata. `None` means the card is in no zone and has
    /// no recorded owner — callers must not read that as "the other player".
    pub fn card_owner_seat(&self, card_id: i16) -> Option<u8> {
        // Play zones first, in the historical precedence of `owner_of_card`
        // (stage, hand, live, energy, success, waitroom): a card sitting in a
        // seat's play area belongs to that seat even if a synthetic fixture
        // aliases the same id into another zone.
        if let Some(seat) = self.play_zone_owner_seat(card_id) {
            return Some(seat);
        }
        // Extended homes: decks, exclusion, under-cards.
        if let Some((seat, _)) = self.locate_card(card_id) {
            return Some(seat);
        }
        if let Some(pos) = self.resolution_zone.cards.iter().position(|&c| c == card_id) {
            if let Some(&owner) = self.resolution_zone.owners.get(pos) {
                return Some(owner);
            }
        }
        if let Some(pos) = self.revealed_cards.iter().position(|&c| c == card_id) {
            if let Some(owner) = self.revealed_card_meta.get(pos).and_then(|m| m.owner) {
                return Some(owner);
            }
        }
        None
    }

    /// Seat owning `card_id` from the six play zones only (stage, hand, live,
    /// energy, success, waitroom). Decks/exclusion/under-cards are excluded on
    /// purpose: the movement recorder calls this before the destination push,
    /// and an aliased copy in the other player's main deck must not shadow the
    /// `cause_player_id` fallback.
    pub(crate) fn play_zone_owner_seat(&self, card_id: i16) -> Option<u8> {
        let holds = |p: &Player| {
            p.stage.stage.contains(&card_id)
                || p.hand.cards.contains(&card_id)
                || p.live_card_zone.cards.contains(&card_id)
                || p.energy_zone.cards.contains(&card_id)
                || p.success_live_card_zone.cards.contains(&card_id)
                || p.waitroom.cards.contains(&card_id)
        };
        if holds(&self.player1) {
            Some(0)
        } else if holds(&self.player2) {
            Some(1)
        } else {
            None
        }
    }

    /// Which player owns `card_id`, checked across the play zones.
    /// Single source of truth for play-zone owner lookups — used by
    /// [`Self::resolve_target_player`] and by the condition layer's
    /// `resolve_condition_player` so their zone lists cannot diverge.
    pub fn owner_of_card(&self, card_id: i16) -> Option<&Player> {
        self.play_zone_owner_seat(card_id)
            .map(|seat| self.seat_player(seat))
    }

    /// Fail-closed target resolution: `None` (error-logged) when the seat
    /// cannot be resolved. See [`Self::try_resolve_target_player_mut`].
    pub fn try_resolve_target_player(&self, target: &str) -> Option<&Player> {
        match self.resolve_target_seat(target) {
            Some(0) => Some(&self.player1),
            Some(1) => Some(&self.player2),
            _ => {
                log::error!(
                    "try_resolve_target_player unresolvable target '{}' (master={:?}, activating={:?}) — refusing, no seat defaulted",
                    target,
                    self.resolve_master_id(),
                    self.activating_card
                );
                None
            }
        }
    }

    /// The opponent's player ID given a player ID: `None` when
    /// `player_id` matches neither seat (exact ids and
    /// `p1`/`player1`/`p2`/`player2` labels). Returns a cloned
    /// [`PlayerId`] (cheap to clone) rather than an owned `String`: callers
    /// hold the result across a `&mut game_state` use, so a borrow of the
    /// game state will not do, but an allocation is unnecessary. Code that sets
    /// `choice_player_id` from this must refuse on `None` — an unknown id
    /// must never silently become the other player's choice.
    pub fn try_opponent_id(&self, player_id: &str) -> Option<crate::core::player::PlayerId> {
        match self.try_seat_index_by_id(player_id)? {
            0 => Some(self.player2.id.clone()),
            _ => Some(self.player1.id.clone()),
        }
    }

    /// Number of DISTINCT group names among `player_id`'s stage members.
    /// Single source of truth for "グループ名1種類につき、コストを-1" cost reductions —
    /// used by the resolver's runtime cost adjustment AND by action
    /// generation's effective-cost display/gating.
    ///
    /// Membership is resolved through [`crate::ability::util::card_matches_group_str_card`]
    /// so multi-name joint cards (Q228: LL-bp1-001-R＋ carries 虹ヶ咲 +
    /// Liella! + 蓮ノ空 through its three names) contribute every group they
    /// belong to, not just a single `card.group` field.
    ///
    /// One pass over the three slots — one card resolution each — instead
    /// of a full stage scan per group; a group that has already matched is
    /// never tested again.
    pub fn distinct_stage_groups(&self, player_id: &str) -> u8 {
        // Resolve through the seat rule — callers pass real ids,
        // seat labels, AND the literal target "self" (resolver cost
        // adjustment, where the queue master names the activator). An
        // argument matching neither seat nor target logs and counts 0
        // groups instead of silently counting player1's stage.
        let seat = self
            .resolve_target_seat(player_id)
            .or_else(|| self.try_seat_index_by_id(player_id));
        let player = match seat {
            Some(0) => &self.player1,
            Some(_) => &self.player2,
            None => {
                log::error!(
                    "distinct_stage_groups unresolvable player '{}' — counting 0 groups",
                    player_id
                );
                return 0;
            }
        };
        // Bitset over the canonical groups: bit i is set once any
        // stage member matches group i.
        let mut matched = 0u8;
        for &cid in player.stage.stage.iter() {
            if cid == -1 {
                continue;
            }
            // Fast path: the load-time canonical-group bitset (one
            // byte per card id, see `ability::util::card_group_bits`).
            // Group membership is a pure function of the card's printed
            // data, computed once at load, so this avoids the
            // per-(member, group) `card_matches_group_str_card` match
            // (string normalization plus a `SetCardIdentity` ability walk)
            // on every call.
            if let Some(&bits) = self
                .card_database
                .card_group_bits
                .get(cid.max(0) as usize)
            {
                matched |= bits;
                continue;
            }
            // Fallback: a database whose bitset was not built at
            // load (a hand-constructed fixture or a snapshot
            // restore) still answers correctly via the original
            // on-the-fly match.
            let Some(card) = self.card_database.get_card(cid) else {
                continue;
            };
            for (i, group) in crate::ability::util::CANONICAL_GROUPS
                .iter()
                .enumerate()
            {
                let bit = 1u8 << i;
                if matched & bit != 0 {
                    continue;
                }
                if crate::ability::util::card_matches_group_str_card(
                    &self.card_database,
                    card,
                    cid,
                    group,
                ) {
                    matched |= bit;
                }
            }
        }
        matched.count_ones() as u8
    }

    /// Board facts that price an activation for `player_id`: distinct stage
    /// groups and the payer's success-live count. Generation gating, cost
    /// display and the execution pre-check all price through the single
    /// evaluator (`ability::util::effective_activation_cost`) fed by these
    /// facts, so they cannot diverge.
    ///
    /// An unresolvable id yields zero groups and a fail-closed success-live
    /// count (`None`): the per-unit discount is skipped rather than pricing
    /// the wrong player's zone.
    pub fn activation_cost_facts(
        &self,
        player_id: &str,
    ) -> crate::ability::util::ActivationCostFacts {
        let seat = self
            .resolve_target_seat(player_id)
            .or_else(|| self.try_seat_index_by_id(player_id));
        match seat {
            Some(0) => crate::ability::util::ActivationCostFacts {
                groups_on_stage: self.distinct_stage_groups(player_id),
                success_live_count: Some(
                    self.player1.success_live_card_zone.cards.len().u8_count(),
                ),
            },
            Some(_) => crate::ability::util::ActivationCostFacts {
                groups_on_stage: self.distinct_stage_groups(player_id),
                success_live_count: Some(
                    self.player2.success_live_card_zone.cards.len().u8_count(),
                ),
            },
            None => {
                log::error!(
                    "activation_cost_facts unresolvable player '{}' — pricing with zero facts",
                    player_id
                );
                crate::ability::util::ActivationCostFacts::unresolvable()
            }
        }
    }

    /// Set just_completed_ability_key, process pending auto abilities, then clear it.
    pub fn process_with_completed_key(&mut self, key: Option<u32>, player_id: &str) {
        self.set_just_completed(key);
        self.process_pending_auto_abilities(player_id);
        self.just_completed_ability_key = None;
    }

    /// Clear movement tracking state after ability resolution.
    pub fn clear_movement_tracking(&mut self) {
        self.clear_recently_moved_batch();
        self.recently_appeared_cards.clear();
        self.clear_state_change_window("clear_movement_tracking");
    }

    /// Movement/appearance cleanup that PRESERVES the state-change record.
    ///
    /// Used when the queue paused for a choice (the 「複数の自動能力が同時に発動
    /// しました」 ordering prompt) right after a scan: the entries enqueued from
    /// `recently_state_changed` still have to re-evaluate it at resolution, and
    /// clearing it here dropped every one of them. Movement batches do not need
    /// this — they ride on their queue entry (`trigger_moved_cards`).
    pub fn clear_movement_tracking_keep_state_changes(&mut self) {
        self.clear_recently_moved_batch();
        self.recently_appeared_cards.clear();
    }

    pub fn should_trigger_live_success(&self, player: &Player) -> bool {
        // Rule 8.3.15-8.3.16: Heart requirements gate whether the live succeeds.
        // If the live card's need_heart isn't satisfied by stage hearts, the live fails
        // and all cards leave the zone. By the time we reach LiveVictoryDetermination
        // (8.4.4), only cards that passed the heart check remain. However, since some
        // test scenarios may skip the performance phase pipeline, we re-check here.
        if self.current_phase != Phase::LiveVictoryDetermination {
            return false;
        }
        if player.live_card_zone.cards.is_empty() {
            return false;
        }
        // stage_hearts is set in execute_live_victory_determination to include
        // yell blade hearts, matching the total the performance heart check used.
        // Fallback uses heart_color_multiplier from mods to include blade cheering.
        let stage_hearts = player.stage_hearts.clone().unwrap_or_else(|| {
            player.calculate_stage_hearts(
                &self.card_database,
                &self.mods.heart_color_multiplier,
                &self.mods.heart_override,
                &self.mods.heart_modifiers,
                &self.mods.heart_copy,
            )
        });
        for card_id in &player.live_card_zone.cards {
            if let Some(card) = self.card_database.get_card(*card_id) {
                if let Some(ref need_heart) = card.need_heart {
                    // Q115/Q127: start from the base requirements for every
                    // colour, then apply this card's need-heart modifiers.
                    let mut per_colour = [0u8; 8];
                    for (color, count) in &need_heart.hearts {
                        if let Some(slot) = per_colour.get_mut(color.index()) {
                            *slot = *count;
                        }
                    }
                    if let Some(color_mods) = self.mods.need_heart_modifiers.get(card_id) {
                        crate::core::game_modifiers::apply_need_heart_modifiers(
                            &mut per_colour,
                            color_mods,
                        );
                    }
                    // Back to a HeartMap for check_heart_requirement. A colour
                    // at zero is dropped: it can never fail a >= check, and
                    // check_heart_requirement short-circuits on an empty table.
                    let mut effective_need = crate::card::BaseHeart {
                        hearts: crate::card::HeartMap::new(),
                    };
                    for (idx, &n) in per_colour.iter().enumerate() {
                        if n != 0 {
                            effective_need
                                .hearts
                                .insert(crate::card::HeartColor::from_index(idx), n);
                        }
                    }
                    if crate::card::check_heart_requirement(&effective_need, &stage_hearts) {
                        return true;
                    }
                } else {
                    return true;
                }
            }
        }
        false
    }

    // Q89: Multi-name cards (e.g. "A&B&C") have each constituent name
    // but do NOT have unit/group names not written on the card.
    //
    // Rule 8.4.7 / Q125: may `card_id` be placed into `zone`? Two independent
    // halves, each exposed separately because some callers can only see one of
    // them:
    //   * the card's own printed 常時 「〜に置くことができない」 restriction —
    //     `util::card_printed_place_restriction`, which needs only the card
    //     database, so a caller already holding `&mut Player` can still ask;
    //   * a runtime zone-wide prohibition — `Self::zone_placement_prohibited`,
    //     a single bool a caller can snapshot before taking that borrow.
    // `player_id` is unused: neither restriction is player-specific.
    pub fn can_place_card_in_zone(&self, card_id: i16, zone: &str, _player_id: &str) -> bool {
        !crate::ability::util::card_printed_place_restriction(&self.card_database, card_id, zone)
            && !self.zone_placement_prohibited(zone)
    }

    /// Zone-wide half of [`Self::can_place_card_in_zone`]: `true` when a runtime
    /// prohibition bars EVERY card from `zone` right now (e.g. the turn-long
    /// 「成功ライブカード置き場に置くことができない」 from 逃走迷走メビウスループ).
    ///
    /// Split out so a caller that already holds `&mut Player` can snapshot this
    /// one bool before taking the borrow and still honour the rule.
    pub fn zone_placement_prohibited(&self, zone: &str) -> bool {
        let blocked = self.prohibition_effects.iter().any(|p| {
            p.cannot_place_destination()
                .is_some_and(|dest| _prohibition_destination_blocks(dest, zone))
        });
        if blocked {
            log::debug!("Zone {} is closed by a dynamic prohibition", zone);
        }
        blocked
    }
}
