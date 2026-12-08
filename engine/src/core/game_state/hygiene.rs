//! Phase-boundary hygiene invariant.
//!
//! `conservation.rs` proves that no card is duplicated or lost. It cannot see
//! a **transient flag or modifier** that outlives the window it belongs to: a
//! pending performance that was never resumed, a yell flag left armed after
//! the live closed, a reveal buffer that was never drained. Those leaks are
//! silent — the next live reads them as if the previous one were still open,
//! so a condition fires (or fails to fire) for a reason no card text explains.
//!
//! The check runs at the exact turn rollover in `advance_phase`, after
//! `LiveVictoryDetermination` has finished and before the next Active phase.
//! Only state that is *unconditionally* owned by the live/performance window
//! is asserted here. Constant or permanent modifiers (`mods.score_modifiers`,
//! gained abilities, success-zone bonuses) legitimately survive the boundary
//! and are deliberately not part of this list.

#[cfg(feature = "no_std")]
use alloc::format;
#[cfg(feature = "no_std")]
use alloc::string::String;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

use super::GameState;

impl GameState {
    /// Names of transient fields still set at a turn rollover, or empty.
    ///
    /// Each name is a concrete field so a failure says what leaked, not just
    /// "hygiene failed". The list is intentionally small: adding a field here
    /// means "no legal game can reach the next turn with this set".
    pub fn phase_boundary_leaks(&self) -> Vec<&'static str> {
        let mut leaks = Vec::new();
        if self.pending_performance.is_some() {
            leaks.push("pending_performance");
        }
        if self.pending_reyell_rebuild.is_some() {
            leaks.push("pending_reyell_rebuild");
        }
        if self.yell_occurred {
            leaks.push("yell_occurred");
        }
        if self.re_yell_occurred {
            leaks.push("re_yell_occurred");
        }
        if !self.revealed_cards.is_empty() {
            leaks.push("revealed_cards");
        }
        if !self.revealed_card_meta.is_empty() {
            leaks.push("revealed_card_meta");
        }
        if !self.yell_count_modifiers.is_empty() {
            leaks.push("yell_count_modifiers");
        }
        if self.cheer_check_base.is_some() {
            leaks.push("cheer_check_base");
        }
        // The only `mods` entries with a LiveEnd lifetime. Everything else in
        // `GameModifiers` is constant, permanent, or a per-action scratch
        // field cleared by its own consumer.
        if !self.mods.heart_color_multiplier.is_empty() {
            leaks.push("mods.heart_color_multiplier");
        }
        if self.mods.orange_blade_grant.iter().any(|&on| on) {
            leaks.push("mods.orange_blade_grant");
        }
        leaks
    }

    /// Hard form of [`Self::phase_boundary_leaks`], mirroring
    /// `check_card_conservation` so callers can use the same `?` pattern.
    pub fn check_phase_boundary_hygiene(&self) -> Result<(), String> {
        let leaks = self.phase_boundary_leaks();
        if leaks.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "phase-boundary hygiene violated at turn {}: {:?} still set",
                self.turn_number, leaks
            ))
        }
    }
}
