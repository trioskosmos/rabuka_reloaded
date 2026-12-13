//! Typed continuation state machine for resuming an ability after a player
//! answers a pending choice.
//!
//! Replaces the ad-hoc `ResumeSnapshot` + `ResumeOutcome` flag-soup that used
//! to live in `turn/actions/mod.rs`:
//! - **Pure decision function** ([`classify_resume`]) maps a [`ResumeSignals`]
//!   truth-table struct to a [`ResumeDecision`] with zero `GameState` mutation,
//!   making every transition directly unit-testable.
//! - **Per-arm typed payloads** ([`ChoiceContinuation`]) carry only the fields
//!   that the chosen handler actually needs (e.g. `activating_card` only on
//!   `Reprocess`, trigger/card metadata only on `FinishPaid`), rather than a
//!   9-field bag where most fields are dead on any given branch.

use crate::ability::types::ChoiceRoute;
use crate::core::player::PlayerId;
use crate::game_state::{AbilityTrigger, GameState};

/// Why a choice-resumed ability short-circuited to skipped completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Player declined an optional cost prompt (`ChoiceRoute::OptionalCost` +
    /// `optional_cost_result == Some(false)`).
    OptionalDeclined,
    /// A pre-effect choice handler cleared `pending_actions` (e.g. optional
    /// draw skip), leaving no follow-up sequential work to run.
    PendingActionsCleared,
}

/// Pure inputs read from the current [`AbilityQueueEntry`](crate::ability::queue::AbilityQueueEntry)
/// and queue state when a choice finishes with no further sub-choice pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumeSignals {
    pub cost_paid: bool,
    pub effect_started: bool,
    pub had_pending_actions_before: bool,
    pub has_pending_actions_after: bool,
    pub optional_cost_result: Option<bool>,
    pub is_optional_cost_route: bool,
}

/// Pure decision produced by [`classify_resume`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeDecision {
    CompleteSkipped(SkipReason),
    Reprocess,
    FinishPaid,
    CompleteIdle,
}

/// Classify which continuation arm to run after a choice finishes with no new
/// pending sub-choice.
///
/// Priority order (explicit, non-overlapping):
/// 1. Optional cost declined -> [`ResumeDecision::CompleteSkipped(SkipReason::OptionalDeclined)`]
/// 2. Pre-effect pending actions cleared -> [`ResumeDecision::CompleteSkipped(SkipReason::PendingActionsCleared)`]
/// 3. Cost paid & effect not yet started (either ready to begin effect, or player
///    accepted an optional payment inside a sequential) -> [`ResumeDecision::Reprocess`]
/// 4. Cost paid & effect already ran -> [`ResumeDecision::FinishPaid`]
/// 5. No cost paid -> [`ResumeDecision::CompleteIdle`]
pub const fn classify_resume(s: ResumeSignals) -> ResumeDecision {
    if s.cost_paid && matches!(s.optional_cost_result, Some(false)) && s.is_optional_cost_route {
        return ResumeDecision::CompleteSkipped(SkipReason::OptionalDeclined);
    }
    if s.cost_paid
        && !s.effect_started
        && s.had_pending_actions_before
        && !s.has_pending_actions_after
    {
        return ResumeDecision::CompleteSkipped(SkipReason::PendingActionsCleared);
    }
    if s.cost_paid && !s.effect_started {
        let effect_ready = !s.had_pending_actions_before;
        let chose_to_pay_in_seq =
            s.had_pending_actions_before && matches!(s.optional_cost_result, Some(true));
        if effect_ready || chose_to_pay_in_seq {
            return ResumeDecision::Reprocess;
        }
    }
    if s.cost_paid && s.has_pending_actions_after {
        // Pending actions survived the choice — they must run, not be
        // finished-paid away (previously this cell fell through to
        // FinishPaid, completing the entry and recording use-limit while
        // sequential actions were still queued).
        return ResumeDecision::Reprocess;
    }
    if s.cost_paid {
        ResumeDecision::FinishPaid
    } else {
        ResumeDecision::CompleteIdle
    }
}

/// Shared metadata needed by every continuation arm after `complete_current()`
/// removes the entry from the queue.
#[derive(Debug, Clone)]
pub struct CompletionCommon {
    pub just_completed_key: Option<u32>,
    pub entry_player_id: Option<PlayerId>,
}

/// Typed continuation produced once a choice answer finishes with no new
/// sub-choice pending. Each variant carries only the exact data its handler
/// consumes.
#[derive(Debug, Clone)]
pub enum ChoiceContinuation {
    CompleteSkipped {
        common: CompletionCommon,
        reason: SkipReason,
    },
    Reprocess {
        common: CompletionCommon,
        activating_card: Option<i16>,
        activating_ability_index: Option<usize>,
    },
    FinishPaid {
        common: CompletionCommon,
        trigger: Option<AbilityTrigger>,
        card_id: Option<i16>,
        optional_cost_result: Option<bool>,
        is_optional_cost_route: bool,
        skipped_optional_position: bool,
    },
    CompleteIdle {
        common: CompletionCommon,
    },
}

impl ChoiceContinuation {
    /// Capture the current entry's signals and minimal per-arm payload, reset
    /// `game_state.activating_card` / `activating_ability_index`, and return
    /// the typed [`ChoiceContinuation`] to execute.
    pub fn capture(
        game_state: &mut GameState,
        had_pending_actions_before: bool,
        answered_optional_position_choice: bool,
    ) -> Self {
        let entry = game_state.ability_queue.current_entry();
        let signals = ResumeSignals {
            cost_paid: entry.is_some_and(|e| e.cost_paid),
            effect_started: entry.is_some_and(|e| e.effect_started),
            had_pending_actions_before,
            has_pending_actions_after: game_state.ability_queue.has_pending_actions(),
            optional_cost_result: entry.and_then(|e| e.optional_cost_result),
            is_optional_cost_route: entry
                .is_some_and(|e| e.choice_card_no == Some(ChoiceRoute::OptionalCost)),
        };

        let just_completed_key = entry.and_then(|e| {
            let cid = e.card_id?;
            let idx = e.ability_index;
            Some((u32::try_from(cid).ok()? << 16) | u32::try_from(idx).ok()?)
        });
        let entry_player_id = entry.map(|e| e.player_id.clone());
        let trigger = entry.map(|e| e.trigger_type.clone());
        let card_id = entry.and_then(|e| e.card_id);

        let saved_activating_card = game_state.activating_card.take();
        let saved_activating_ability_index = game_state.activating_ability_index.take();

        let decision = classify_resume(signals);
        // A skipped optional `position|destination` choice is a genuine no-op
        // (QA Q252: the card is left where it was), so it must not consume the
        // turn limit. Other effect-level skips can still resolve a real effect
        // — e.g. 津島善子 pb1-006 grants blade when the opponent declines the
        // discard — and those must consume it.
        let skipped_optional_position =
            answered_optional_position_choice && signals.optional_cost_result == Some(false);
        log::debug!(
            "[CHOICE_CONTINUATION] decision={:?} cost_paid={} effect_started={} had_pending={} has_pending={} opt_result={:?} opt_route={} skipped_optional_position={}",
            decision,
            signals.cost_paid,
            signals.effect_started,
            signals.had_pending_actions_before,
            signals.has_pending_actions_after,
            signals.optional_cost_result,
            signals.is_optional_cost_route,
            skipped_optional_position,
        );

        let common = CompletionCommon {
            just_completed_key,
            entry_player_id,
        };

        match decision {
            ResumeDecision::CompleteSkipped(reason) => {
                Self::CompleteSkipped { common, reason }
            }
            ResumeDecision::Reprocess => Self::Reprocess {
                common,
                activating_card: saved_activating_card,
                activating_ability_index: saved_activating_ability_index,
            },
            ResumeDecision::FinishPaid => Self::FinishPaid {
                common,
                trigger,
                card_id,
                optional_cost_result: signals.optional_cost_result,
                is_optional_cost_route: signals.is_optional_cost_route,
                skipped_optional_position,
            },
            ResumeDecision::CompleteIdle => Self::CompleteIdle { common },
        }
    }
}
