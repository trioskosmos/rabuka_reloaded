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
        // These seven were open-coded here while `clear_baton_touch_tracking`
        // sat uncalled in modifiers.rs — two copies of one reset, free to
        // drift. Note the split from `clear_play_scoped_baton_touch`, which
        // deliberately preserves the turn-scoped counts and arriving ids so
        // 「このターン中にバトンタッチして登場したメンバーが2人以上」 can
        // accumulate across two plays within one turn.
        self.clear_baton_touch_tracking();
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

        let owner = if player_id == self.player1.id { 0 } else { 1 };
        let player = if player_id == self.player1.id {
            &mut self.player1
        } else {
            &mut self.player2
        };

        // Q104 / Rule 10.2.1: refresh from waitroom when deck runs out mid-draw.
        let from_bottom = player.yell_from_bottom;
        for _ in 0..blade_count {
            if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() {
                player.refresh();
            }
            // G8: 恋になりたいAQUARIUM makes the yell reveal from the deck bottom.
            let card_id = if from_bottom {
                player.main_deck.draw_bottom()
            } else {
                player.main_deck.draw()
            };
            if let Some(card_id) = card_id {
                self.resolution_zone.add_card_for_owner(card_id, owner);
                self.cheer_checks_done += 1;
            }
        }

        if self.cheer_checks_done >= self.cheer_checks_required {
            self.cheer_check_completed = true;
        }
        Ok(())
    }

    pub fn is_action_prohibited(&self, action: &str) -> bool {
        self.prohibition_effects.iter().any(|e| e.contains(action))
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

}
