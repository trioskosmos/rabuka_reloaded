use super::{GameState, ACTION_HISTORY_CAP, HistoryEvent};
#[cfg(feature = "no_std")]
use alloc::string::String;

impl GameState {
    pub fn reset_keyword_tracking(&mut self) {
        self.turn1_abilities_played.clear();
        self.turn2_abilities_played.clear();
        // NOTE: debut_count_this_turn and appearance tracking are NOT cleared
        // here. This method runs on every Active-phase entry — twice per round
        // (each player's normal phase) — but 「このターン」 spans the WHOLE
        // round. Clearing here truncated first-attacker-window facts before
        // live-start/live-success conditions could read them
        // (e.g. PL!N-pb1-037-L Q203, PL!N-bp3-005-R＋, PL!HS-bp2-021-L).
        // Round-scoped trackers now clear together at the turn rollover in
        // advance_phase (victory determination), alongside
        // clear_card_movement_tracking().
        self.player1_cheer_blade_heart_count = 0;
        self.player2_cheer_blade_heart_count = 0;
        self.player1.deck_refreshed_this_turn = false;
        self.player2.deck_refreshed_this_turn = false;
        self.player1.last_resolution_cards.clear();
        self.player2.last_resolution_cards.clear();
        self.clear_auto_ability_trigger_tracking();
        self.reset_change_flags();
        self.cheer_check_completed = false;
        self.reset_loop_detection();
        // Baton-touch history is turn-scoped, NOT Active-phase-scoped: this
        // method runs on every Active-phase entry (twice per round), but
        // 「このターン中にバトンタッチして登場したメンバーが2人以上」 (e.g.
        // PL!HS-bp2-021-L) must still see first-attacker arrivals at live
        // start. Clearing here erased them at the second attacker's Active
        // boundary. `clear_play_scoped_baton_touch` already drops only the
        // play-scoped fields between plays; the full clear now happens at the
        // real turn rollover in `clear_card_movement_tracking`.
        self.clear_area_placement_tracking();
    }

    /// Register a modify_yell_count effect: (player_slot 1|2, delta).
    /// Modifiers are data; the required count is derived on read.
    pub fn add_yell_count_modifier(&mut self, player_slot: u8, delta: i32) {
        self.yell_count_modifiers.push((player_slot, delta));
    }

    /// Derived cheer checks required for `player_id`:
    /// max(0, base + Σ deltas registered for that player).
    pub fn effective_cheer_checks_required(&self, player_id: &str, base: u8) -> u8 {
        let slot = if player_id == self.player1.id || player_id == "p1" {
            1u8
        } else {
            2u8
        };
        let base = self.cheer_check_base.unwrap_or(base);
        let sum: i32 = self
            .yell_count_modifiers
            .iter()
            .filter(|m| m.0 == slot)
            .map(|m| m.1)
            .sum();
        crate::constants::saturate_u8(base as i32 + sum)
    }

    /// Rule 10.2.2.1 + QA Q339 — shuffle the seat's waitroom onto the deck and
    /// record every moved card as a `waitroom → main_deck` movement event.
    ///
    /// A refresh is a card movement like any other, so
    /// 「自分の控え室にあるカードがデッキに置かれたとき」 must see it
    /// (Q339: はい、誘発します).  Recording the event here — rather than in
    /// `Player::refresh`, which has no access to the movement log — keeps the
    /// rules query and the state change in one place.
    pub(crate) fn refresh_seat_recording_moves(&mut self, player_id: &str) {
        let seat_is_p1 = player_id == self.player1.id;
        let (deck_empty, waitroom, pid) = if seat_is_p1 {
            (
                self.player1.main_deck.cards.is_empty(),
                self.player1.waitroom.cards.clone(),
                self.player1.id.clone(),
            )
        } else {
            (
                self.player2.main_deck.cards.is_empty(),
                self.player2.waitroom.cards.clone(),
                self.player2.id.clone(),
            )
        };
        if !deck_empty || waitroom.is_empty() {
            return;
        }
        if seat_is_p1 {
            self.player1.refresh(&self.card_database);
        } else {
            self.player2.refresh(&self.card_database);
        }
        log::debug!(
            "[REFRESH_MOVES] player={} moved={} waitroom->main_deck",
            player_id,
            waitroom.len()
        );
        for cid in waitroom {
            self.push_movement_event(cid, "waitroom", "main_deck", None, &pid, false);
        }
    }

    pub fn perform_cheer_check(&mut self, player_id: &str, blade_count: u8) -> Result<(), String> {
        // The required count is always DERIVED: base (the live's blade count,
        // fixed at the first check) plus every modify_yell_count modifier for
        // this player, whenever it was applied. There is no initialization
        // order dependency: a LiveStart modifier registered before the base
        // exists is simply included in the sum.
        if self.cheer_check_base.is_none() {
            self.cheer_check_base = Some(blade_count);
        }
        self.cheer_checks_required = self.effective_cheer_checks_required(player_id, blade_count);

        let seat_is_p1 = player_id == self.player1.id;
        let owner = if seat_is_p1 { 0 } else { 1 };

        // Q104 / Rule 10.2.1: refresh from waitroom when deck runs out mid-draw.
        let from_bottom = if seat_is_p1 {
            self.player1.yell_from_bottom
        } else {
            self.player2.yell_from_bottom
        };
        for _ in 0..blade_count {
            let needs_refresh = if seat_is_p1 {
                self.player1.main_deck.cards.is_empty() && !self.player1.waitroom.cards.is_empty()
            } else {
                self.player2.main_deck.cards.is_empty() && !self.player2.waitroom.cards.is_empty()
            };
            if needs_refresh {
                // QA Q339: a refresh moves waitroom cards into the deck, which
                // IS 「自分の控え室にあるカードがデッキに置かれたとき」.  The
                // movement has to be recorded as an event or the trigger scan
                // has nothing to match and the ruling silently does nothing.
                self.refresh_seat_recording_moves(player_id);
            }
            // G8: 恋になりたいAQUARIUM makes the yell reveal from the deck bottom.
            let card_id = if seat_is_p1 {
                if from_bottom {
                    self.player1.main_deck.draw_bottom()
                } else {
                    self.player1.main_deck.draw()
                }
            } else if from_bottom {
                self.player2.main_deck.draw_bottom()
            } else {
                self.player2.main_deck.draw()
            };
            if let Some(card_id) = card_id {
                self.resolution_zone.add_card_for_owner(card_id, owner);
                self.cheer_checks_done += 1;
            }
        }
        // Exact-empty boundary (mirrors reveal_yell_cards): last yell
        // card emptied the deck — refresh now, while yell cards are
        // still in the resolution zone, not after they drain to the
        // waitroom.
        if blade_count > 0 {
            let needs_refresh = if seat_is_p1 {
                self.player1.main_deck.cards.is_empty()
                    && !self.player1.waitroom.cards.is_empty()
            } else {
                self.player2.main_deck.cards.is_empty()
                    && !self.player2.waitroom.cards.is_empty()
            };
            if needs_refresh {
                self.refresh_seat_recording_moves(player_id);
            }
        }

        if self.cheer_checks_done >= self.cheer_checks_required {
            self.cheer_check_completed = true;
        }
        Ok(())
    }

    pub fn is_action_prohibited(&self, action: &str) -> bool {
        self.prohibition_effects.iter().any(|e| e.contains_action(action))
    }

    /// Append one decision to the observation history ring (obs v2).
    ///
    /// Called from `game_setup::execute_action` only — the single choke point
    /// every binary (collector, arena, UI) routes decisions through — so the
    /// log cannot drift between the training and evaluation paths.
    pub fn push_action_history(&mut self, event: HistoryEvent) {
        if self.action_history.len() >= ACTION_HISTORY_CAP {
            self.action_history.remove(0);
        }
        self.action_history.push(event);
    }

    /// Clone for speculative play: every field the rules read, with the
    /// per-game bookkeeping dropped.
    ///
    /// A search node is a *position*, but `GameState` also carries the record
    /// of how we arrived at it — the three logs, and `game_state_history`,
    /// the Rule 12-1 repetition hashes. Carrying that into a rollout is not
    /// merely wasteful: a cloned history makes the simulation believe the
    /// position has already repeated, so the repetition check fires on a game
    /// nobody is watching and the rollout stalls or aborts.
    ///
    /// Every bot path therefore had to clone and then surgically drop the same
    /// four fields — six hand-written copies of that list, three of them the
    /// same `fn compact_clone` under the same name in three files, and one
    /// (`v7_ismcts::compact`) that kept a 96-line log window instead of
    /// clearing. Two of the six had already drifted apart. This is that list,
    /// once.
    ///
    /// The window is gone rather than parameterised: nothing under `bot/` ever
    /// reads `rule_log`, `structured_log` or `debug_trace` — the only
    /// references in that tree were the clears themselves — so keeping 96
    /// lines was cloning and trimming strings no simulation could observe.
    pub fn sim_clone(&self) -> GameState {
        let mut sim = self.clone();
        sim.bound_sim_bookkeeping();
        sim
    }

    /// Bound the bookkeeping a speculative game accumulates, in place.
    ///
    /// `game_state_history` is a full state hash per action plus an O(n) scan,
    /// so a 90-tick rollout would pay for a Rule 12-1 repetition check that can
    /// never fire in a game about to be discarded. `debug_trace` is per-move
    /// diagnostic text. Neither is read by any simulation.
    ///
    /// `action_history` is deliberately untouched: it is not bookkeeping about
    /// how we got here but the observation's own history features
    /// (`PublicObservation::history`), which a rollout still needs.
    pub fn bound_sim_bookkeeping(&mut self) {
        self.debug_trace.clear();
        self.rule_log.clear();
        self.structured_log.clear();
        self.game_state_history.clear();
        // C4 (POST_TECH_DEBT): snapshots are per-live display/replay history
        // (readers: display, replay/live_calibrate bins, llcg on its own
        // reconstructed state — none route through here); a speculative
        // clone would otherwise copy the ever-growing Vec + its 12-vec
        // entries per node. The trace is debug-session-only diagnostics.
        self.performance_snapshots.clear();
        self.last_ability_trace = None;
    }
}
