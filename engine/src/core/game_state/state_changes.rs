//! State-change bookkeeping: the ONE place that records, and the ONE place
//! that clears, orientation transitions.
//!
//! A printed watcher never says *which mechanism* flipped a member —
//! 「メンバーがウェイト状態になったとき」 fires whether the wait came from
//! paying a cost, resolving an effect, a move/transport, a stage-select
//! resume, a replacement rule, or an energy flip. So every orientation write
//! in the engine goes through [`GameState::set_orientation`], which appends to
//! two logs:
//!
//! * `recently_state_changed` — (card, from, to, cause_player). The
//!   visibility WINDOW: watchers that resolve right after the transition read
//!   it, so it is cleared as soon as nothing is waiting on it. See
//!   [`GameState::clear_state_change_window`] and its deferred twin.
//! * `turn_state_changes` — (source card, target, from, to). The TURN-SCOPED
//!   attributed log used by 「このターン…」 temporal clauses (Q203). Only the
//!   turn boundary clears it.
//!
//! Cards whose wait lives outside `mods.orientation_modifiers` — waited
//! ENERGY, tracked by `energy_zone`'s waited-set — call
//! [`GameState::record_state_change`] with an explicit `from` instead, because
//! the modifier lookup would see `active→active` and record nothing.
//!
//! Invariant: a transition is recorded exactly once, by the write that makes
//! it. `if from == to` is a no-op, so re-applying "wait" to an already-waiting
//! member never double-counts (multicity like `[ターン3回]` is computed from
//! the log, not from modifier writes).
//!
//! # Why the window stores `RecordedState`, not `String`
//!
//! Every orientation write goes through this file, and a cost payment flips
//! one. The window used to store `(i16, String, String, String, i16)` per
//! transition plus `(i16, i16, String, String)` in the turn log: **six heap
//! allocations per transition**, on a path that runs several times per action
//! (the 200-game allocation profile attributed ~1,350 B and nine allocations
//! to a single `clear_movement_tracking` window). The vocabulary is closed —
//! every writer passes `"active" | "wait" | "rest"` — so the states are a
//! `Copy` enum and the cause player is a `PlayerId` (`Arc<str>`, so the clone
//! is a refcount bump). Readers compare against the same enum instead of
//! comparing strings.

use super::GameState;

/// An orientation as recorded in the change window.
///
/// `mods.orientation_modifiers` stores [`CardOrientation`](crate::core::game_modifiers::CardOrientation),
/// which has only Active/Wait — `add_orientation_modifier` silently rejects
/// anything else. The window also sees `"rest"` (cost handlers pass it; the
/// modifier table drops it but the transition is still recorded), so this
/// enum is the window's own. Anything outside the vocabulary becomes `Other`,
/// which no condition's from/to state can equal — the same no-match result
/// an unknown string had before.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecordedState {
    Active,
    Wait,
    Rest,
    Other,
}

impl RecordedState {
    /// Parse a writer-side orientation string. Total: unknown input is
    /// `Other`, never a panic and never a silent fallback to a real state.
    #[inline]
    pub fn parse(state: &str) -> Self {
        match state {
            "active" => Self::Active,
            "wait" => Self::Wait,
            "rest" => Self::Rest,
            _ => Self::Other,
        }
    }

    /// Display form for logs. `Other` renders as `"other"` — it names no real
    /// state on purpose, so a log line cannot imply one was recorded.
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Wait => "wait",
            Self::Rest => "rest",
            Self::Other => "other",
        }
    }
}

impl core::fmt::Display for RecordedState {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

// Wire format: the window's fields used to be plain `String`s holding
// "active"/"wait"/"rest", so the enum serializes as exactly those strings.
// A derive would write variant names ("Active") and silently change the
// serialized form of every `GameState` snapshot; this keeps it byte-identical.
#[cfg(feature = "serde_support")]
impl serde::Serialize for RecordedState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[cfg(feature = "serde_support")]
impl<'de> serde::Deserialize<'de> for RecordedState {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <crate::types::ArcStr as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self::parse(s.as_ref()))
    }
}

impl GameState {
    /// Apply an orientation change AND record the transition.
    ///
    /// This is the only sanctioned way to change a card's orientation. Direct
    /// `mods.add_orientation_modifier(...)` calls are a bug unless the write
    /// is a turn-boundary reset that must stay invisible to watchers (the
    /// Active-phase wake-up in `turn/phases.rs`).
    pub fn set_orientation(&mut self, card_id: i16, to: &str) {
        // Parse BEFORE the modifier write: `get_orientation_modifier` borrows
        // the map that `add_orientation_modifier` mutates. This also drops the
        // old `.to_string()` on the current value — `as_str()` already hands
        // back a literal.
        let from = RecordedState::parse(
            self.mods
                .get_orientation_modifier(card_id)
                .unwrap_or("active"),
        );
        let to = RecordedState::parse(to);
        self.mods.add_orientation_modifier(card_id, to.as_str());
        if from == to {
            return;
        }
        self.record_state_change(card_id, from, to);
    }

    /// Apply an orientation change with the caller supplying `from`.
    ///
    /// For cards whose current state is tracked OUTSIDE the modifier table —
    /// waited ENERGY lives in `energy_zone`'s waited-set — a modifier lookup
    /// would report `active→active` and the transition would be lost. The
    /// caller knows the real origin, so it states it.
    pub fn set_orientation_from(&mut self, card_id: i16, from: &str, to: &str) {
        let from = RecordedState::parse(from);
        let to = RecordedState::parse(to);
        self.mods.add_orientation_modifier(card_id, to.as_str());
        self.record_state_change(card_id, from, to);
    }

    /// Record a transition that the modifier table cannot show on its own
    /// (energy-zone wait) or that a caller already knows precisely.
    ///
    /// `from`/`to` are parsed [`RecordedState`]s (see the module doc for why
    /// the window does not store strings); `cause` (the player who owns the
    /// activating card) is derived the same way the effect path does:
    /// activating card's owner, else the queue entry's player, else the empty
    /// id. `PlayerId` is an `Arc<str>` newtype, so the clone is a refcount bump
    /// — the old `to_string()` here was a heap allocation per transition.
    pub fn record_state_change(&mut self, card_id: i16, from: RecordedState, to: RecordedState) {
        if from == to {
            return;
        }
        let cause_pid = self
            .activating_card
            .and_then(|cid| {
                if self.player1.contains_card(cid) {
                    Some(self.player1.id.clone())
                } else if self.player2.contains_card(cid) {
                    Some(self.player2.id.clone())
                } else {
                    None
                }
            })
            .or_else(|| {
                self.ability_queue
                    .current_entry()
                    .map(|e| e.player_id.clone())
            })
            .unwrap_or_default();
        log::debug!(
            "[STATE_CHANGE] recorded: card={} {}→{} cause={}",
            card_id,
            from,
            to,
            cause_pid
        );
        self.recently_state_changed.push((
            card_id,
            from,
            to,
            cause_pid,
            self.activating_card.unwrap_or(-1),
        ));
        self.turn_state_changes.push((
            self.activating_card.unwrap_or(-1),
            card_id,
            from,
            to,
        ));
        let seat = self.play_zone_owner_seat(card_id).unwrap_or(0);
        self.emit_caused_event(
            seat,
            seat,
            super::EventKind::Oriented { card: card_id, from, to },
        );
    }

    /// Close the visibility window NOW — every watcher that could read these
    /// transitions has already resolved.
    pub fn clear_state_change_window(&mut self, reason: &str) {
        self.recently_state_changed.clear();
        log::debug!("[RSC_CLEAR] {} (state_changes.rs)", reason);
    }

    /// Close the visibility window only if nothing is waiting on it.
    ///
    /// Paying a cost inside `process_current_ability` can itself be a state
    /// change (「このメンバーをウェイトにする」), and the watcher queued
    /// behind the still-pending choice has to see that transition when the
    /// choice is answered. Clearing here would erase it first, so the clear is
    /// deferred until the queue is idle again.
    pub fn clear_state_change_window_deferred(&mut self, reason: &str) {
        // Q323 — a queued watcher re-evaluates its condition at resolution, so
        // the transition it was enqueued for must stay visible until that entry
        // resolves. Clearing after the FIRST ability in the batch made 絢瀬絵里's
        // 「メンバーがウェイトになるたび」 flip from pass to fail by the time she
        // resolved, even though PSYCHIC FIRE had really waited the foe.
        if self.has_pending_choice() || !self.ability_queue.is_empty() {
            log::debug!(
                "[RSC_CLEAR] {} deferred (choice={} queue_len={})",
                reason,
                self.has_pending_choice(),
                self.ability_queue.len()
            );
        } else {
            self.clear_state_change_window(reason);
        }
    }
}
