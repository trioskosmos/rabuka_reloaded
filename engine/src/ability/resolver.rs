use super::debug::AbDebug;
use crate::core::constants::CountCast;
#[cfg(not(feature = "no_std"))]
use super::log::{drain_verdicts, push_verdict, AbilityLogItem};
use smallvec::SmallVec;

// PSP stubs — no debug logging on console
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "no_std")]
#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize))]
pub struct AbilityLogItem;
#[cfg(feature = "no_std")]
fn drain_verdicts() -> Vec<AbilityLogItem> {
    Vec::new()
}

use super::gates::{
    check_ability_gates, check_effect_gates, record_use_limit, handle_pending_choice,
    GateResult, EFFECT_GATES, POST_COST_GATES, PRE_COST_GATES, UseLimitPhase,
};
use super::types::{
    Choice, EffectPipeline, EffectSpawnContext, ExecutionContext, StepState, ZoneSnapshot,
};
use crate::card::{Ability, AbilityEffect, CardDatabase, Condition, Keyword};
use crate::game_state::{GameState, Phase};
use crate::types::LogEntry;
use crate::zones::MemberArea;
use crate::Arc;

/// Identity of one presented offer: the skip flag plus the labels the player
/// sees. Compared structurally to detect "the same offer re-presented" and
/// dedup `choice_offered` structured entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferSignature {
    skip_allowed: bool,
    labels: Vec<String>,
}

impl OfferSignature {
    fn new(labels: Vec<String>, skip_allowed: bool) -> Self {
        Self { skip_allowed, labels }
    }
}

/// The ability execution engine. ONE resolver instance drives a whole game;
/// per-ability scratch state below is reset by `resolve_ability` phases
/// (resolver.rs) so concurrent/queued abilities never see stale data.
///
/// Data flow (see `resolve_ability` → `execute_effect` in effects/mod.rs):
///   queue entry → gates (use-limit, keywords, cost) → `execute_effect`
///     → ActionType match → per-action handler (move_cards.rs, cost.rs,
///       look.rs, effects/*, compound.rs for Sequential/Conditional*)
///     → pending `Choice` (choice.rs builds, `answer_choice` resumes)
///     → movement/results recorded on `GameState` (mods, queues, logs).
///
/// Cross-step communication rides on `GameState` (moved/selected cards,
/// revealed pools, queue entries), never on globals.
///
/// # How the fields group
///
/// Resolution is a small state machine — *resolving* an effect, *awaiting* a
/// choice, then *settling* — and these are its parts. They were accumulated one
/// `pub` field at a time, which is why "which effect is in flight?" had no
/// single answer and why several fields existed only to remember what a caller
/// could not pass down.
///
/// | group | lifetime | holds |
/// |---|---|---|
/// | [`owner`] | per effect step | which effect we act for: `executing`, `parent`, `of_pending_choice` |
/// | [`session`] | the whole ability | `card_database`, `activating_card_id`, `current_ability(_index)`, `duration_effects`, `debug_trace`, `log_items` |
/// | `in_flight` | while effects run | `execution_context`, `step_state`, `pipeline`, `spawn_context`, `control` (typed [`FlowControl`]) |
/// | `awaiting` | while a choice is parked | `choice`, `deferred` (typed [`DeferredWork`]), `stage_cards`, `stage_select`, `replacement` (typed [`ReplacementState`]) |
/// | `selection` | after an answer | `cards`, `changed_state_members`, `area`, `moved_cards`, `count_at_save`, the `keep_shuffle_*` family |
/// | `carried` | between steps | `memos` (typed [`StepMemos`]), `formation_plan`, `looked_at`, `last_known_members` |
///
/// The split is not cosmetic — it is what lets a reader answer "is this
/// meaningful right now?" instead of guessing. `awaiting.choice` is only
/// readable while something is parked; `in_flight` is only readable while
/// effects run; `session` holds nothing that changes. When adding a field, put
/// it in the group whose lifetime it actually has, and if none fits, that is
/// usually a sign the value should be passed down rather than stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastKnownMemberInfo {
    pub blades: u8,
    pub area: MemberArea,
}

/// Which effect the engine is currently acting on behalf of.
///
/// These were three free-floating fields on `AbilityResolver`
/// (`current_effect`, `parent_effect`, `pending_choice_owner`) with no stated
/// relationship to each other. That missing relationship was the whole problem:
/// because nothing said which one was authoritative, answer-time code had to
/// GUESS which effect a pending choice belonged to, and every call site guessed
/// slightly differently — the root cause of the picker-routing bug class.
///
/// Three lifetimes, one concept. The rule is short:
///
///   * asking "what am I executing?"  -> [`executing`]
///   * asking "whose question is this?" -> [`of_pending_choice`]
///
/// `executing` is the second because it is written by *every* executor as it
/// starts, so while a choice is parked it names whichever effect ran last, not
/// the one whose question is being answered. `of_pending_choice` is snapshotted
/// when the choice is offered and cleared when the answer is finalised, so it is
/// stable across the entire wait.
#[derive(Clone, Debug, Default)]
pub struct EffectOwner {
    /// The effect executing right now. Advances as sub-effects run; NOT stable
    /// while a choice is pending.
    pub executing: Option<AbilityEffect>,
    /// The outer effect when a sub-effect took over [`executing`] — e.g. a
    /// look_and_select whose `or_card_types` must stay reachable after its own
    /// sub-effects overwrite it. Set at the nesting point, read by the
    /// conditional-on handlers.
    pub parent: Option<AbilityEffect>,
    /// The effect that built the currently-pending choice, captured when the
    /// choice is offered (`capture_choice_owner`) and dropped by
    /// `finalize_choice`. This is the one answer-time lookups want.
    pub of_pending_choice: Option<AbilityEffect>,
}

/// Session-scoped facts: set once when an ability starts resolving and valid
/// for every phase of it.
///
/// Separated because none of these change while the ability runs — reading
/// "which card is activating this?" is not a question about the current effect,
/// and having it on the same struct as `owner` invited exactly that confusion.
#[derive(Clone, Debug)]
pub struct ResolverSession {
    pub card_database: Arc<CardDatabase>,
    pub activating_card_id: Option<i16>,
    /// Shared, not owned: `AbilityQueueEntry.ability` is already an
    /// `Arc<Ability>`, so holding a clone of THAT is a refcount bump where
    /// holding an owned `Ability` was a deep copy of the whole effect tree
    /// (measured 1.2-2.3 us on every one of ~23k resolutions per 500-game run).
    pub current_ability: Option<Arc<crate::card::Ability>>,
    /// The index of `current_ability` within the card's abilities list.
    /// Stored directly (not read from queue) because the queue's current entry
    /// may change during effect execution (e.g. process_pending_auto_abilities).
    pub current_ability_index: Option<usize>,
    pub debug_trace: bool,
}

/// One-shot control signals raised while effects run and consumed at an
/// answer-time epilogue.
///
/// These three booleans used to sit flat on `InFlight`, where each was read
/// and cleared at a different epilogue (some read-only, some read-then-clear).
/// Grouping them makes each transition a named operation: a nested choice
/// claims the answer path, a deferred gate consumes the next selection, or a
/// cancellation drops the remaining pending commands.
#[derive(Clone, Debug, Default)]
pub struct FlowControl {
    /// A nested choice was created by the effect currently running, so the
    /// answer path must hand control to it rather than resume the parent.
    sub_choice_created: bool,
    /// A parent-conditional (そうした場合) sequential paused on a choice whose
    /// outcome decides the gate: an empty/skip answer drops the remaining
    /// actions, a real selection lets them run.
    deferred_conditional_gate: bool,
    /// Suppress execution of the remaining pending commands after this answer.
    cancel_remaining_commands: bool,
}

impl FlowControl {
    /// Signal that a nested choice took over the answer path.
    pub fn mark_sub_choice(&mut self) {
        self.sub_choice_created = true;
    }

    /// Whether a nested choice is parked (read without consuming).
    pub fn sub_choice_created(&self) -> bool {
        self.sub_choice_created
    }

    /// Consume the nested-choice signal at the answer epilogue.
    pub fn take_sub_choice_created(&mut self) -> bool {
        core::mem::take(&mut self.sub_choice_created)
    }

    /// Clear the nested-choice signal unconditionally (resolver handoff).
    pub fn clear_sub_choice_created(&mut self) {
        self.sub_choice_created = false;
    }

    /// Park a parent-conditional gate on the upcoming choice.
    pub fn defer_conditional_gate(&mut self) {
        self.deferred_conditional_gate = true;
    }

    /// Whether a parent-conditional gate is parked (read without consuming).
    pub fn deferred_conditional_gate(&self) -> bool {
        self.deferred_conditional_gate
    }

    /// Consume the parked gate signal, if any.
    pub fn take_deferred_conditional_gate(&mut self) -> bool {
        core::mem::take(&mut self.deferred_conditional_gate)
    }

    /// Request cancellation of the remaining pending commands.
    pub fn cancel_commands(&mut self) {
        self.cancel_remaining_commands = true;
    }

    /// Consume the cancellation request, if any.
    pub fn take_cancel_commands(&mut self) -> bool {
        core::mem::take(&mut self.cancel_remaining_commands)
    }
}

/// What is executing right now.
///
/// Only meaningful while the resolver is running effects — not while a choice
/// is parked on the player, and not after one has been finalised.
#[derive(Clone, Debug)]
pub struct InFlight {
    pub execution_context: ExecutionContext,
    /// Cross-step data flow machinery — see `StepState` for the per-step
    /// output map, last-draw-count, and looked-at-total-count fields.
    pub step_state: StepState,
    pub pipeline: EffectPipeline,
    pub spawn_context: EffectSpawnContext,
    /// One-shot answer-time signals. See [`FlowControl`].
    pub control: FlowControl,
}

/// Work that is parked on the player.
///
/// Everything here is "offered, waiting for an answer". These fields are read
/// by answer handlers, which is exactly why they were previously read
/// defensively (with `or_else` fallbacks): the code had no way to know whether
/// it was looking at pending work or at a resolver with nothing pending.
#[derive(Clone, Debug, Default)]
pub struct AwaitingChoice {
    /// The question currently on screen, if any.
    pub choice: Option<Choice>,
    /// Continuation work held until the current choice is answered.
    /// See [`DeferredWork`].
    pub deferred: DeferredWork,
    pub stage_cards: SmallVec<[(i16, String); 2]>,
    /// Declared continuation of the pending `is_select_action` Stage choice.
    /// See [`StageSelectState`].
    pub stage_select: StageSelectState,
    /// Replacement-effect decision state. See [`ReplacementState`].
    pub replacement: ReplacementState,
}

/// Work to perform *after* the currently parked choice is answered.
///
/// Four flat `AwaitingChoice` fields belonged to this one continuation:
/// `reprompt` (the question to restore once pending actions finish),
/// `repeat_actions` (actions fed one per iteration), `deferred_costs` (binary
/// sub-costs held until a choice sub-cost is confirmed — paid on confirm,
/// discarded on skip), and `energy_payment` (the prepaid energy count captured
/// when the optional cost was offered). They were cleared and consumed at
/// different answer-time epilogues, so a skipped cost could leave a stale
/// reprompt, energy count, or deferred sub-cost behind. Keeping them behind
/// one typed state gives each transition a named operation and keeps
/// `AwaitingChoice` free of rule-specific scratch fields.
#[derive(Clone, Debug, Default)]
pub struct DeferredWork {
    reprompt: Option<Choice>,
    deferred_costs: Vec<crate::Arc<AbilityEffect>>,
    repeat_actions: Vec<crate::Arc<AbilityEffect>>,
    energy_payment: Option<u8>,
}

impl DeferredWork {
    /// Park a re-prompt question for after the pending actions finish.
    pub fn set_reprompt(&mut self, choice: Choice) {
        self.reprompt = Some(choice);
    }

    /// Consume the parked re-prompt question, if any.
    pub fn take_reprompt(&mut self) -> Option<Choice> {
        self.reprompt.take()
    }

    pub fn clear_repeat_actions(&mut self) {
        self.repeat_actions.clear();
    }

    pub fn has_repeat_actions(&self) -> bool {
        !self.repeat_actions.is_empty()
    }

    pub fn repeat_actions_len(&self) -> usize {
        self.repeat_actions.len()
    }

    /// Queue one iteration's worth of repeat actions.
    pub fn extend_repeat_actions(
        &mut self,
        actions: impl IntoIterator<Item = crate::Arc<AbilityEffect>>,
    ) {
        self.repeat_actions.extend(actions);
    }

    /// Take the next repeat action, preserving the order of the remainder.
    pub fn take_next_repeat_action(&mut self) -> Option<crate::Arc<AbilityEffect>> {
        if self.repeat_actions.is_empty() {
            None
        } else {
            Some(self.repeat_actions.remove(0))
        }
    }

    /// Defer a binary sub-cost until the player answers the choice sub-cost.
    pub fn push_deferred_cost(&mut self, cost: crate::Arc<AbilityEffect>) {
        self.deferred_costs.push(cost);
    }

    /// Take every deferred sub-cost for payment, leaving none behind.
    pub fn take_deferred_costs(&mut self) -> Vec<crate::Arc<AbilityEffect>> {
        core::mem::take(&mut self.deferred_costs)
    }

    pub fn clear_deferred_costs(&mut self) {
        self.deferred_costs.clear();
    }

    pub fn deferred_costs_len(&self) -> usize {
        self.deferred_costs.len()
    }

    /// Stash the prepaid energy count for the optional cost being offered.
    pub fn set_energy_payment(&mut self, count: u8) {
        self.energy_payment = Some(count);
    }

    /// Consume the stashed energy count so it cannot be charged twice.
    pub fn take_energy_payment(&mut self) -> Option<u8> {
        self.energy_payment.take()
    }

    pub fn clear_energy_payment(&mut self) {
        self.energy_payment = None;
    }
}

/// Scoped continuation state for a replacement ("instead of this action")
/// choice and the re-entrant original execution that follows it.
///
/// The parked `(index, original_effect)` payload and the two re-entrancy /
/// suppression flags always describe the same replacement decision. Grouping
/// them keeps the decision atomic and keeps `AwaitingChoice`'s flat field list
/// free of rule-specific flags.
#[derive(Clone, Debug, Default)]
pub struct ReplacementState {
    /// `(replacement_index, original_effect)` parked while the player decides.
    pub pending: Option<(usize, AbilityEffect)>,
    /// Guards against re-entering the replacement scan while executing the
    /// original effect it replaced.
    pub resolving: bool,
    /// Whether the accepted replacement suppressed the original action.
    pub original_suppressed: bool,
}

impl ReplacementState {
    /// Park a replacement choice on the player.
    pub fn park(&mut self, index: usize, original: AbilityEffect) {
        self.pending = Some((index, original));
    }

    /// Take the parked decision when the answer arrives.
    pub fn take_parked(&mut self) -> Option<(usize, AbilityEffect)> {
        self.pending.take()
    }

    /// Consume the suppression verdict once, at original-effect execution time.
    pub fn take_original_suppressed(&mut self) -> bool {
        core::mem::take(&mut self.original_suppressed)
    }
}

/// Phase of the C6 keep-N-shuffle-rest continuation (both hands).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeepShufflePhase {
    #[default]
    Idle,
    AwaitingSelf,
    AwaitingOpponent,
}

/// Scoped continuation state for 「手札をN枚残し、残りをデッキ下に置く」.
///
/// Kept out of `Selection`'s flat field list: one state machine owns the phase,
/// the count, both hand snapshots, and the kept hand positions, so reset and
/// phase transitions cannot desync from each other.
#[derive(Clone, Debug, Default)]
pub struct KeepShuffleState {
    phase: KeepShufflePhase,
    pub count: u8,
    pub snapshots: SmallVec<[Vec<i16>; 2]>,
    /// The hand POSITIONS each player chose to KEEP (per keep-shuffle phase).
    /// Stored as positions, not card ids, because a hand can hold multiple
    /// copies of the same card id (e.g. test fillers).
    pub selected: SmallVec<[u8; 8]>,
}

impl KeepShuffleState {
    pub fn is_active(&self) -> bool {
        self.phase != KeepShufflePhase::Idle
    }

    pub fn awaiting_self(&self) -> bool {
        self.phase == KeepShufflePhase::AwaitingSelf
    }

    pub fn awaiting_opponent(&self) -> bool {
        self.phase == KeepShufflePhase::AwaitingOpponent
    }

    pub fn phase(&self) -> KeepShufflePhase {
        self.phase
    }

    /// Start a fresh two-seat keep-shuffle with self's hand snapshot.
    pub fn begin_self(&mut self, count: u8, snapshot: Vec<i16>) {
        self.reset();
        self.count = count;
        self.snapshots.push(snapshot);
        self.phase = KeepShufflePhase::AwaitingSelf;
    }

    /// Self's pick finished: record opponent's snapshot and advance.
    pub fn advance_to_opponent(&mut self, snapshot: Vec<i16>) {
        self.selected.clear();
        self.snapshots.push(snapshot);
        self.phase = KeepShufflePhase::AwaitingOpponent;
    }

    pub fn finish(&mut self) {
        self.reset();
    }

    fn reset(&mut self) {
        self.phase = KeepShufflePhase::Idle;
        self.snapshots.clear();
        self.selected.clear();
    }
}

/// Scoped budget for a both-targets member ACTIVATION split into self /
/// opponent halves (idx298): the printed clause activates ONE member total,
/// but the halves execute independently — a sole own candidate auto-applied
/// AND the opponent half then applied too. `pending_self` marks a self-half
/// prompt in flight; `spent` is set when the self half actually applies a
/// change, and the opponent half then no-ops.
#[derive(Clone, Copy, Debug, Default)]
pub struct BothActivationBudget {
    pub pending_self: bool,
    pub spent: bool,
}

impl BothActivationBudget {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn begin_self_half(&mut self) {
        self.pending_self = true;
    }

    pub fn clear_pending_self(&mut self) {
        self.pending_self = false;
    }

    pub fn mark_spent(&mut self) {
        self.spent = true;
    }
}

/// Scoped continuation state for one `looked_at` pool and the repeated
/// "select up to N more" answers that consume it.
///
/// The four fields describe a single pool's lifetime: where it came from
/// (rule 5.7 — a DECLINED optional move returns them there), the numeric deck
/// position captured when the optional choice was spawned, the cumulative take
/// count across every answer of this look, and the per-series tally for
/// `max_per_group` caps. They used to be four independent `Carried` fields, so
/// a fresh pool could inherit a stale origin, deck position, or cap tally;
/// `begin_pool` and `reset_caps` make those transitions atomic.
#[derive(Clone, Debug, Default)]
pub struct LookedAtState {
    origin: Option<String>,
    deck_position: Option<usize>,
    taken: usize,
    taken_series: Vec<(String, u8)>,
}

impl LookedAtState {
    /// Begin a fresh looked-at pool: record its origin and clear every cap
    /// tally and any numeric deck position from the previous look.
    pub fn begin_pool(&mut self, origin: &str) {
        *self = Self {
            origin: Some(origin.to_string()),
            ..Self::default()
        };
    }

    /// Override the return origin for the current pool.
    pub fn set_origin(&mut self, origin: &str) {
        self.origin = Some(origin.to_string());
    }

    /// Origin to return declined cards to; deck top when no look recorded one.
    pub fn origin(&self) -> String {
        self.origin
            .clone()
            .unwrap_or_else(|| crate::types::ZoneId::DeckTop.to_str().to_string())
    }

    /// Capture the numeric deck position for the currently pending choice.
    pub fn set_deck_position(&mut self, position: Option<usize>) {
        self.deck_position = position;
    }

    /// Consume the stashed deck position so it cannot leak into a later answer.
    pub fn take_deck_position(&mut self) -> Option<usize> {
        self.deck_position.take()
    }

    /// Clear the cap tallies when a fresh pool is offered from an existing state.
    pub fn reset_caps(&mut self) {
        self.taken = 0;
        self.taken_series.clear();
    }

    /// Cumulative cards taken out of the current pool across all answers.
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// Count cards actually taken (post cost-limit retain) toward the printed cap.
    pub fn record_taken(&mut self, count: usize) {
        self.taken = self.taken.saturating_add(count);
    }

    /// Per-series tallies for `max_per_group` re-prompt filtering and validation.
    pub fn taken_series(&self) -> &[(String, u8)] {
        &self.taken_series
    }

    /// Record one actually-taken card from `series` (empty series untracked).
    pub fn record_series(&mut self, series: &str) {
        match self.taken_series.iter_mut().find(|(s, _)| s == series) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => self.taken_series.push((series.to_string(), 1)),
        }
    }

    /// How many cards of `series` were taken from this pool so far.
    pub fn series_taken(&self, series: &str) -> u8 {
        self.taken_series
            .iter()
            .find(|(s, _)| s == series)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    }
}

/// Declared continuation of one `is_select_action` Stage choice.
///
/// Every producer of a Stage SelectCard choice declares an explicit intent so
/// the answer handler never has to sniff the queue/effect context (which
/// mis-routed selections into under-member energy moves and stage exits).
/// The `UnderMemberMove` producer additionally stashes the per-prompt drain
/// budget: 「エネルギーカード1枚」 (PL!N-bp8-001-P) caps the drain, whereas
/// 「すべての…」 (Burn!!) drains all. Grouping the two fields makes declaring a
/// fresh prompt one atomic write and prevents a stale drain limit from
/// surviving into an unrelated stage selection.
#[derive(Clone, Debug, Default)]
pub struct StageSelectState {
    intent: Option<crate::ability::types::StageSelectIntent>,
    drain_limit: Option<Option<usize>>,
}

impl StageSelectState {
    /// Declare a Stage selection intent with no under-member drain budget.
    pub fn begin(&mut self, intent: crate::ability::types::StageSelectIntent) {
        *self = Self {
            intent: Some(intent),
            drain_limit: None,
        };
    }

    /// Declare an `UnderMemberMove` selection and its drain budget.
    /// `None` budget means "drain all".
    pub fn begin_under_member_move(&mut self, drain_limit: Option<usize>) {
        *self = Self {
            intent: Some(crate::ability::types::StageSelectIntent::UnderMemberMove),
            drain_limit: Some(drain_limit),
        };
    }

    /// Intent declared by the currently parked Stage choice.
    pub fn intent(&self) -> Option<crate::ability::types::StageSelectIntent> {
        self.intent
    }

    /// Consume the declared intent when the answer is handled.
    pub fn take_intent(&mut self) -> Option<crate::ability::types::StageSelectIntent> {
        self.intent.take()
    }

    /// Consume the stashed drain limit (`None` = all), if this prompt had one.
    pub fn take_drain_limit(&mut self) -> Option<usize> {
        self.drain_limit.take().unwrap_or(None)
    }
}

/// What the player chose, as recorded by the handler that consumed the answer.
///
/// Written when a choice is finalised, read by the steps that run after it.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub cards: SmallVec<[i16; 4]>,
    /// Constituent names chosen alongside `cards` (parallel indices,
    /// Q359): when a name-choice pick lands on a multi-name card through
    /// one of its duplicated pool entries, this records WHICH constituent
    /// name was chosen, so downstream name matches compare constituents
    /// instead of inferring intent from the representative instance.
    pub chosen_names: SmallVec<[crate::core::types::ArcStr; 4]>,
    /// Member card IDs actually changed state by the most recent change_state
    /// member-op step of THIS ability (e.g. members waited). Used by a
    /// following delayed restriction step ("そのメンバーは次のターンの…アクティブ
    /// しない") to key the flag on the waited victims instead of falling back
    /// to recently_moved_cards/activating_card.
    pub changed_state_members: SmallVec<[i16; 4]>,
    pub area: Option<String>,
    pub moved_cards: SmallVec<[i16; 4]>,
    /// Snapshot of `cards.len()` taken when a choice is created by a
    /// distinct/target_count action. Used by the saved action to exclude cards
    /// selected BEFORE the choice, without excluding the card selected BY it.
    pub count_at_save: Option<u8>,
    /// C6 keep-N-shuffle-rest continuation state (phase, count, snapshots,
    /// kept positions). See [`KeepShuffleState`].
    pub keep_shuffle: KeepShuffleState,
}

/// Borrowed projection of a finished pick: the picked card ids plus the
/// constituent names chosen alongside them (parallel indices, Q359).
/// The ONE resolver for `previous_selected` semantics (E8): condition sites
/// consume [`PreviousSelected::last_with_chosen`], the activate-ability
/// effect consumes [`PreviousSelected::all_ids`]. The lockstep guard lives
/// here only — a desynced name list yields `chosen = None` (legacy
/// full-instance comparison) instead of governing a match it does not own.
pub struct PreviousSelected<'a> {
    pub ids: &'a [i16],
    pub chosen_names: &'a [crate::core::types::ArcStr],
}

impl PreviousSelected<'_> {
    /// Last pick plus its chosen constituent, iff the name list is in
    /// lockstep with the ids (`names.len() == ids.len()`).
    pub fn last_with_chosen(&self) -> Option<(i16, Option<&crate::core::types::ArcStr>)> {
        let id = self.ids.last().copied()?;
        let chosen = (self.chosen_names.len() == self.ids.len())
            .then(|| self.chosen_names.last())
            .flatten();
        Some((id, chosen))
    }

    /// Every picked id (activate-ability fires each selected card).
    pub fn all_ids(&self) -> &[i16] {
        self.ids
    }
}

impl Selection {
    /// The `previous_selected` projection of this selection.
    pub fn previous_selected(&self) -> PreviousSelected<'_> {
        PreviousSelected {
            ids: &self.cards,
            chosen_names: &self.chosen_names,
        }
    }
}

/// One member's pending move in a formation change (ポジション変更).
///
/// Keyed by the SLOT the member occupied when the plan was built, not by card
/// id. A card id is normally unique (the deck builder gives every copy its own
/// `create_copy` id), but the plan must not *depend* on that: an id-keyed plan
/// cannot tell which of two equal ids a prompt belongs to, because
/// `position(|id| id == member)` always returns the first slot. audit_1D6A4Q g2
/// hit exactly that — a board with `[2979, 2979, 2995]` (an upstream
/// zone-duplication defect) made every destination answer land in slot 0, the
/// next slot never filled, and the prompts looped until the arena's same-turn
/// iteration cap. Slot identity is also the precise key for a permutation: the
/// swap is `from -> dest`, not `card -> dest`.
#[derive(Clone, Debug, Default)]
pub struct FormationEntry {
    /// Slot index (0..3) the member occupied when the plan was built.
    pub from: u8,
    pub card_id: i16,
    /// Chosen stage destination. `None` until the player answers for this entry.
    pub dest: Option<MemberArea>,
}

/// Memoised "last result" values read by the step or choice that follows.
///
/// These five fields are not a bag of independent caches: each one answers a
/// "did the previous step do X?" question for the very next step
/// (`last_move_moved_any` gates the `when_you_do_so` pattern, `last_action_result`
/// gates the conditional-alternative branch, `last_gain_effect_data` lets expiry
/// revert a gained ability by id, and the two `last_*_sig` fields suppress
/// duplicate offer logging). Treating them as one typed state keeps the
/// read-then-clear protocol of a step explicit and impossible for a caller to
/// half-update.
#[derive(Clone, Debug, Default)]
pub struct StepMemos {
    /// Signature of the last `choice_offered` structured entry emitted.
    pub last_offered_sig: Option<OfferSignature>,
    pub last_debug_choice_sig: Option<String>,
    /// Whether the most recent "those_cards" move actually moved a card.
    pub last_move_moved_any: Option<bool>,
    pub last_action_result: Option<(crate::ability::enums::ActionType, bool)>,
    /// Structured EffectData from the most recent gain_ability registration.
    pub last_gain_effect_data: Option<crate::core::types::EffectData>,
}

impl StepMemos {
    /// Clear the "previous step did X" verdicts, keeping the logging
    /// signatures so a re-offered prompt is still not re-logged.
    pub fn clear_step_verdicts(&mut self) {
        self.last_move_moved_any = None;
        self.last_action_result = None;
        self.last_gain_effect_data = None;
    }
}

/// Results memoised for the next step or the next choice.
///
/// These outlive a single effect step but not the ability. They exist so a
/// following step can ask "did the move before me do anything?" without
/// recomputing it.
#[derive(Clone, Debug, Default)]
pub struct Carried {
    /// Last-result memos read by the following step. See [`StepMemos`].
    pub memos: StepMemos,
    /// Formation change plan: one entry per OCCUPIED SLOT (source slot, member
    /// id, chosen destination) accumulated across sequential choices. All swaps
    /// execute as a batch at the end. Slot-keyed — see [`FormationEntry`].
    pub formation_plan: SmallVec<[FormationEntry; 2]>,
    /// Continuation state for the current `looked_at` pool and its repeated
    /// selection answers. See [`LookedAtState`].
    pub looked_at: LookedAtState,
    /// Both-targets activation budget; cleared when a both-target
    /// activation enters `handle_both_targets`. See [`BothActivationBudget`].
    pub both_activation: BothActivationBudget,
    pub last_known_members: SmallVec<[(i16, LastKnownMemberInfo); 2]>,
}

#[derive(Clone, Debug)]
pub struct AbilityResolver {
    /// Which effect we are acting for. See [`EffectOwner`].
    pub owner: EffectOwner,
    /// Valid for the whole ability. See [`ResolverSession`].
    pub session: ResolverSession,
    /// Meaningful only while effects are running. See [`InFlight`].
    pub in_flight: InFlight,
    /// Work parked on the player. See [`AwaitingChoice`].
    pub awaiting: AwaitingChoice,
    /// What the player chose. See [`Selection`].
    pub selection: Selection,
    /// Memoised results between steps. See [`Carried`].
    pub carried: Carried,
}

impl AbilityResolver {
    /// The effect that owns the work in flight, for lookups made while an
    /// effect is RUNNING (not while a choice is parked).
    ///
    /// Resolution order, most specific first:
    ///   1. `owner.executing` — the executor running right now
    ///   2. `gs.entry_effect()` — the queue entry's root effect
    ///
    /// Deliberately only two links. Several call sites used to open-code this
    /// chain by hand, and they did not agree: `handle_select_card` also fell
    /// through to the ability's own effect, so the same question had two
    /// different answers depending on which site asked it. That one site now
    /// spells its wider chain out explicitly rather than sharing a helper whose
    /// contract overlaps this one.
    ///
    /// Inside an answer path prefer [`Self::answering_effect`]: `executing`
    /// names whatever ran last, not the effect being continued.
    /// Borrowed, not owned: an `AbilityEffect` deep clone is ~1.7 KB across
    /// four allocations plus a pool `Mutex` round-trip, because `compound` is
    /// an unconditional `Box` and `kind` is a pool box wrapping a ~1.2 KB
    /// `EffectFilter`. This accessor is on the innermost resolution path and
    /// is called from the answer-time choice handlers, so returning by value
    /// paid that cost per read for a value every caller only inspects.
    ///
    /// This is the same fix already applied to
    /// [`ResolverSession::current_ability`], which is why that field is an
    /// `Arc`; the same reasoning applies here and it was missed.
    pub fn owning_effect<'a>(&'a self, gs: &'a GameState) -> Option<&'a AbilityEffect> {
        self.owner
            .executing
            .as_ref()
            .or_else(|| gs.entry_effect())
    }

    /// The effect that asked the question now being answered.
    ///
    /// This is the answer-time accessor. While a choice waits, executors keep
    /// overwriting `owner.executing`, so that slot answers "what ran last" —
    /// not "what is being answered". Once `finalize_choice` runs the snapshot is
    /// gone and [`Self::owning_effect`] is right again, so the two differ only
    /// while a choice is pending.
    pub fn answering_effect<'a>(&'a self, gs: &'a GameState) -> Option<&'a AbilityEffect> {
        self.owner
            .of_pending_choice
            .as_ref()
            .or_else(|| self.owning_effect(gs))
    }

    /// Whether the ability currently being resolved is a 起動 (activation).
    /// Single source of truth for the trigger check previously copy-pasted at
    /// every optional-cost site.
    pub(crate) fn current_ability_is_activation(&self) -> bool {
        self.session.current_ability
            .as_ref()
            .is_some_and(|a| a.has_trigger(crate::triggers::TriggerKind::Activation))
    }

    /// Emit the shared 「〜してもよい／支払う？」 SelectTarget gate
    /// (target = pay_optional_cost:skip_optional_cost). ONE construction
    /// point for every optional-action question across costs, effect moves,
    /// look steps and energy placements; answers route through
    /// handle_optional_cost_payment. `route` selects the resume handler;
    /// None leaves any existing route untouched. The "Repeat effect?"
    /// prompts intentionally do NOT use this (different resume semantics).
    pub(crate) fn emit_pay_skip_gate(
        &mut self,
        gs: &mut GameState,
        route: Option<crate::ability::types::ChoiceRoute>,
        description_en: String,
        description_ja: String,
        allow_skip: bool,
        options: Option<Vec<String>>,
    ) {
        log::debug!(
            "[CHOICE] source={:?} optional payment: {} route={:?} retain_route={} allow_skip={}",
            self.session.activating_card_id,
            description_en,
            route.as_ref().or_else(|| gs.ability_queue.current_entry().and_then(|e| e.choice.route.as_ref())),
            route.is_none(),
            allow_skip
        );
        self.awaiting.choice = Some(crate::ability::types::Choice::SelectTarget {
            target: crate::ability::types::PAY_SKIP_TARGET.to_string(),
            description: description_en.clone(),
            description_en: Some(description_en),
            description_ja: Some(description_ja),
            allow_skip,
            options,
        });
        if let Some(route) = route {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.choice.route = Some(route);
            }
        }
    }

    pub fn new(card_database: Arc<CardDatabase>, activating_card_id: Option<i16>) -> Self {
        AbilityResolver {
            owner: EffectOwner::default(),
            session: ResolverSession {
                card_database: card_database.clone(),
                current_ability: None,
                current_ability_index: None,
                activating_card_id,
                debug_trace: false,
            },
            in_flight: InFlight {
                execution_context: ExecutionContext::None,
                step_state: StepState::new(),
                pipeline: EffectPipeline::new(),
                spawn_context: EffectSpawnContext::default(),
                control: FlowControl::default(),
            },
            awaiting: AwaitingChoice::default(),
            selection: Selection::default(),
            carried: Carried::default(),
        }
    }

    pub(crate) fn record_member_last_known(
        &mut self,
        card_id: i16,
        card_db: &CardDatabase,
        blade_modifiers: &crate::HashMap<i16, crate::core::game_modifiers::ModifierEntry>,
        area: MemberArea,
    ) {
        let entry = blade_modifiers.get(&card_id).copied().unwrap_or_default();
        let blades = crate::core::stats_pipeline::effective_blade(card_db, card_id, entry);
        self.carried.last_known_members.retain(|entry| entry.0 != card_id);
        self.carried.last_known_members
            .push((card_id, LastKnownMemberInfo { blades, area }));
        log::debug!(
            "[LKI] card={} blades={} area={:?} stored=true",
            card_id,
            blades,
            area
        );
    }

    pub fn last_known_member_info(
        &self,
        gs: &GameState,
        card_id: i16,
    ) -> Option<LastKnownMemberInfo> {
        let current = [&gs.player1, &gs.player2]
            .iter()
            .any(|player| player.stage.stage.contains(&card_id));
        let info = self
            .carried.last_known_members
            .iter()
            .find_map(|&(id, info)| (id == card_id).then_some(info));
        log::debug!(
            "[LKI] card={} current={} resolved={:?}",
            card_id,
            current,
            info
        );
        (!current).then_some(info).flatten()
    }

    pub fn get_pending_choice(&self) -> Option<&Choice> {
        self.awaiting.choice.as_ref()
    }

    /// Cached verdict for a condition marked `cache: true` on the current
    /// queue entry, if one was stored earlier in this ability's resolution.
    /// ONE definition of the cache lookup — used by the main condition gate
    /// (can_activate_effect) and the sequential step loop (compound.rs).
    pub fn cached_condition_verdict(
        &self,
        gs: &GameState,
        condition: &Condition,
    ) -> Option<bool> {
        if !condition.get_cache().unwrap_or(false) {
            return None;
        }
        let entry = gs.ability_queue.current_entry()?;
        entry
            .condition_cache
            .iter()
            .find(|(c, _)| c == condition)
            .map(|(_, v)| *v)
    }

    /// Store a verdict for a condition marked `cache: true` on the current
    /// queue entry. Replaces any previously stored verdict for the same key.
    pub fn store_condition_verdict(&self, gs: &mut GameState, condition: &Condition, passed: bool) {
        if !condition.get_cache().unwrap_or(false) {
            return;
        }
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.condition_cache.retain(|(c, _)| c != condition);
            entry.condition_cache.push((condition.clone(), passed));
        }
    }

    pub fn can_activate_effect(&self, gs: &mut GameState, effect: &AbilityEffect) -> bool {
        log::trace!(
            "[EFFECT] activation check: source={:?} action={} has_condition={}",
            self.session.activating_card_id,
            effect.action,
            effect.condition.is_some()
        );
        let base_ctx = super::condition::ConditionContext::with_moved_selected_names(
            gs,
            &self.selection.moved_cards,
            &self.selection.cards,
            &self.selection.chosen_names,
        );
        let mut dbg = AbDebug::new();
        dbg.effect(effect);

        // `settled`, not `paid`: a waived cost (「コストを支払わずに発動させる」,
        // QA Q345) has also finished its cost phase, so the activation-condition
        // branch below must not re-enter as if the cost were still owed.
        let cost_already_paid = gs.ability_queue.current_cost_settled();

        if !cost_already_paid {
            if let Some(activation_condition) = effect.filter().activation_condition_parsed .as_deref() {
                let ctx = base_ctx.with_effect_context(activation_condition, effect);
                // Fall through to the main condition gate as well — abilities with
                // BOTH a parenthetical activation-position restriction and a real
                // condition (e.g. 「このターン、このメンバーがエリアを移動している場合」)
                // must satisfy both.
                if !ctx.evaluate_condition(activation_condition) {
                    return false;
                }
            }
        }
        if let Some(ref condition) = effect.condition {
            if effect.action == crate::ability::enums::ActionType::ConditionalAlternative {
                // skip — condition is a branch selector, not a gate
            } else {
                // Check cache first — avoids re-evaluation against stale state
                // (e.g. revealed_cards modified by a prior select_cards filter).
                if let Some(cached) = self.cached_condition_verdict(gs, condition) {
                    log::debug!("[CONDITION] source={:?} action={} passed={} verdict=cached type={:?}", self.session.activating_card_id, effect.action, cached, condition.condition_type());
                    return cached;
                }
                let ctx = base_ctx.with_effect_context(condition, effect);
                let passed = ctx.evaluate_condition(condition);
                // Cache the result if the condition asks for it
                self.store_condition_verdict(gs, condition, passed);
                // Performance review: log every ability that reached
                // its condition gate during a performance window,
                // whether the gate passed or failed, so the review
                // can explain abilities that were considered but
                // did not contribute (failed condition, or an
                // effect that produced no hearts/blades).
                // LiveVictoryDetermination is part of the window:
                // ライブ成功時 abilities gate there, and a failed
                // live_success condition must surface too.
                if crate::core::runtime_flags::review_capture_enabled()
                    && matches!(
                        gs.current_phase,
                        Phase::FirstAttackerPerformance
                            | Phase::SecondAttackerPerformance
                            | Phase::LiveVictoryDetermination
                    )
                {
                    gs.considered_abilities.push(crate::types::ConsideredAbility {
                        source_card_id: gs.activating_card.unwrap_or(-1),
                        effect_text: effect.text.clone(),
                        condition_passed: passed,
                    });
                    // Rule log: the chronological log must show what
                    // was involved in the performance too — not only
                    // the abilities that applied. Gated HERE (like
                    // `rule_log_activated`) because the card-name
                    // lookup below is wasted work when logs are off.
                    if crate::core::runtime_flags::logging_enabled() {
                        let pp = self.player_prefix(gs);
                        let cn = gs
                            .activating_card
                            .and_then(|id| gs.card_database.get_card(id))
                            .map(|c| c.name.to_string())
                            .unwrap_or_default();
                        gs.push_rule_log_fmt(format_args!(
                            "{} {}: [[log_ability_considered:passed={}]] {}",
                            pp,
                            cn,
                            if passed { "result_pass" } else { "result_fail" },
                            effect.text,
                        ));
                    }
                }
                if !passed {
                    let act = gs.activating_card;
                    let act_pos = effect.action.to_str();
                    let ct = condition.condition_type();
                    let loc = condition.get_location();
                    gs.push_debug_note_fmt(format_args!(
                        "gate BLOCK card={:?} action={} cond_type={:?} location={:?}",
                        act, act_pos, ct, loc
                    ));
                    log::debug!("[CONDITION] source={:?} action={} passed=false type={:?} location={:?} group={:?} exclude={:?}",
                        self.session.activating_card_id, effect.action, condition.condition_type(), condition.get_location(), condition.get_group_names(), condition.get_exclude_characters());
                    return false;
                }
            }
        }
        // Q240: Standalone activation_position check for effects with no condition.
        if effect.condition.is_none() {
            if let Some(ref act_pos) = effect.filter().activation_position.as_deref() {
                let card_id = gs.activating_card;
                let passes = gs.try_resolve_target_player("self").is_some_and(|player| {
                    super::condition::activation_position_gate_holds(player, card_id, act_pos)
                });
                if !passes {
                    log::debug!(
                        "[CONDITION] source={:?} action={} passed=false activation_position={:?}",
                        card_id,
                        effect.action,
                        act_pos
                    );
                    return false;
                }
            }
        }
        true
    }

    pub fn check_keywords(
        &self,
        gs: &mut GameState,
        keywords: &[Keyword],
        card_position: Option<MemberArea>,
    ) -> bool {
        for keyword in keywords {
            match keyword {
                Keyword::Center => {
                    if card_position != Some(MemberArea::Center) {
                        return false;
                    }
                }
                Keyword::LeftSide => {
                    if card_position != Some(MemberArea::LeftSide) {
                        return false;
                    }
                }
                Keyword::RightSide => {
                    if card_position != Some(MemberArea::RightSide) {
                        return false;
                    }
                }
                Keyword::Turn1 | Keyword::Turn2 => {
                    // ターン1回/ターン2回 are per-turn USE LIMITS, not turn-number
                    // restrictions (rule 11.2). The limit is owned by
                    // `use_limit` / `turn_limited_abilities_used`; reading them
                    // as "the game is on turn 1/2" locked the ability to the
                    // opening turn. Nothing to check here.
                }
                Keyword::Debut => {
                    if let Some(pos) = card_position {
                        let master = gs.ability_master_id();
                        let stage = if master == Some("player2") || master == Some("p2") {
                            &gs.player2.stage.stage
                        } else {
                            &gs.player1.stage.stage
                        };
                        let card_id = match pos {
                            MemberArea::Center => stage[1],
                            MemberArea::LeftSide => stage[0],
                            MemberArea::RightSide => stage[2],
                        };
                        if card_id == -1 {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
                Keyword::LiveStart => {
                    if !matches!(
                        gs.current_phase,
                        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
                    ) {
                        return false;
                    }
                }
                Keyword::LiveSuccess => {
                    if !matches!(gs.current_phase, Phase::LiveVictoryDetermination) {
                        return false;
                    }
                }
                Keyword::PositionChange => {
                    // AND, not return: every other arm gates and continues,
                    // and returning the flag skipped any keyword after it.
                    if !gs.position_change_occurred_this_turn {
                        return false;
                    }
                }
                Keyword::FormationChange => {
                    if !gs.formation_change_occurred_this_turn {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Snapshot the effect that is building a choice right now.
    ///
    /// Every path that puts a choice in front of the player must call this, or
    /// the answer-time `answering_effect` lookup silently degrades to guessing
    /// among `current_effect` / `entry_effect()`.
    ///
    /// Separate from `store_pending_choice` because most paths assign
    /// `pending_choice` and *then* store it, while some set it directly. Two
    /// rules:
    /// - the reprompt restore deliberately does NOT re-capture: its owner was
    ///   captured (and possibly cleared) on the original offer;
    /// - every direct setter must call this itself. `select_card`'s
    ///   re-selection offer, `look.rs`'s choice-string offer and
    ///   `maybe_prompt_deck_order` do.
    pub(crate) fn capture_choice_owner(&mut self) {
        if self.owner.of_pending_choice.is_none() {
            self.owner.of_pending_choice = self.owner.executing.clone();
        }
    }

    pub(crate) fn store_pending_choice(&mut self, gs: &mut GameState) {
        gs.ability_queue.snapshot_requested = true;
        // Capture the owner ONCE, here, where the pending choice is entered.
        // `current_effect` keeps moving while the choice waits, so capturing it
        // at answer time (as the handlers used to) reports whichever executor
        // ran last instead of the effect that asked the question.
        self.capture_choice_owner();
        if let Some(ref choice) = self.awaiting.choice {
            // Record a `choice_offered` structured entry at presentation time so
            // the log captures what options were actually shown (before the
            // game state may shift ahead of the player's eventual resolution).
            // Dedup: re-storing the SAME pending choice (re-prompt, or an
            // auto-ability processed in between) must not emit a second, identical
            // offer block. Only a genuinely different presentation is a new offer.
            // The offer signature exists ONLY to feed `push_choice_offered`
            // (gated on `logging_enabled()`) and the debug-choice log below
            // (gated on `log_enabled!(Debug)`). When neither is on, the label
            // materialization — a `Vec<String>` plus a resolved card name per
            // candidate — is pure waste, and this is the largest allocation
            // site in ability resolution: ~30 of the ~84 allocations of a
            // choice-storing ability on the bench deck.
            let is_new_offer = if crate::core::runtime_flags::logging_enabled()
                || log::log_enabled!(log::Level::Debug)
            {
                let offered = gs.choice_offered_labels(choice);
                let sig = OfferSignature::new(offered, choice.allow_skip());
                let is_new_offer = self.carried.memos.last_offered_sig.as_ref() != Some(&sig);
                if is_new_offer {
                    gs.push_choice_offered(choice);
                    self.carried.memos.last_offered_sig = Some(sig);
                }
                is_new_offer
            } else {
                false
            };
            let debug_choice_changed = if log::log_enabled!(log::Level::Debug) {
                let sig = format!("{:?}|{:?}|{:?}|{:?}|{:?}|{:?}", choice,
                    self.session.activating_card_id, self.session.current_ability_index,
                    gs.ability_queue.current_entry().and_then(|e| e.choice.route.as_ref()),
                    self.in_flight.spawn_context, self.in_flight.execution_context);
                let changed = is_new_offer || self.carried.memos.last_debug_choice_sig.as_ref() != Some(&sig);
                self.carried.memos.last_debug_choice_sig = Some(sig);
                changed
            } else {
                false
            };
            if debug_choice_changed {
                log::debug!("[CHOICE] source={:?} route={:?} context={:?}", self.session.activating_card_id,
                    gs.ability_queue.current_entry().and_then(|e| e.choice.route.as_ref()), self.in_flight.execution_context);
                match choice {
                    crate::ability::types::Choice::SelectCard {
                        zone,
                        card_type,
                        count,
                        description,
                        allow_skip,
                        group,
                        is_select_action,
                        heart_colors,
                        target_player_id,
                        filtered_indices,
                        picker,
                        destination,
                        cost_limit,
                        cost_limit_operator,
                        cost_total,
                        cost_total_operator,
                        cost_values,
                        characters,
                        require_all_heart_colors,
                        name_fragments,
                        blind,
                        is_reveal,
                        discard_remaining,
                        ..
                    } => {
                        log::debug!("[CHOICE] select cards: source={:?} zone={} count={} allow_skip={} group={:?} card_type={:?} select_only={} heart_colors={:?} target_player={:?} picker={:?} destination={:?} indices={:?} prompt={}", self.session.activating_card_id, zone, count, allow_skip, group, card_type, is_select_action, heart_colors, target_player_id, picker, destination, filtered_indices, description);
                        log::debug!("[CHOICE] filters: cost_limit={:?} operator={:?} cost_total={:?} total_operator={:?} cost_values={:?} characters={:?} all_hearts={:?} names={:?} blind={} reveal={} discard_remaining={:?}", cost_limit, cost_limit_operator, cost_total, cost_total_operator, cost_values, characters, require_all_heart_colors, name_fragments, blind, is_reveal, discard_remaining);
                    }
                    crate::ability::types::Choice::SelectHeartColor {
                        count,
                        options,
                        description,
                        ..
                    } => {
                    log::debug!("[CHOICE] source={:?} heart colors: count={} options={:?} prompt={}", self.session.activating_card_id, count, options, description);
                    }
                    crate::ability::types::Choice::SelectTarget {
                        target,
                        description,
                        options,
                        allow_skip,
                        ..
                    } => {
                        log::debug!("[CHOICE] source={:?} target: target={} options={:?} allow_skip={} prompt={}", self.session.activating_card_id, target, options, allow_skip, description);
                    }
                    crate::ability::types::Choice::SelectPosition { description, .. } => {
                        log::debug!("[CHOICE] source={:?} position: prompt={}", self.session.activating_card_id, description);
                    }
                    crate::ability::types::Choice::SelectHeartType {
                        count,
                        options,
                        description,
                        ..
                    } => {
                        log::debug!(
                            "[CHOICE] SelectHeartType count={} options={:?} description={}",
                            count,
                            options,
                            description
                        );
                    }
                    crate::ability::types::Choice::SelectAutoAbility { options, .. } => {
                        log::debug!("[CHOICE] SelectAutoAbility options={:?}", options);
                    }
                    crate::ability::types::Choice::SelectLiveSuccess { description, .. } => {
                        log::debug!(
                            "[CHOICE] SelectLiveSuccess description={}",
                            description
                        );
                    }
                }
            }
            // NOTE: the `choice.to_frontend_json()` +
            // `inject_choice_ability_context` block that used to sit
            // here was dead work and is GONE. It built the complete
            // frontend JSON for the pending choice — including the
            // per-card `selection_cards` array, which alone is one
            // `serde_json::Value` per card in the target zone — and
            // then dropped it: the local `json` was never stored,
            // returned, or logged. The only consumers of that JSON are
            // the UI layers, which rebuild it on demand through
            // `GameState::get_pending_choice_json` (display.rs), so
            // nothing could observe this copy. Measured on the bench:
            // ~140 of the ~231 allocations of a choice-creating action
            // were this block, and it re-ran on every re-store of the
            // same pending choice (each recursion level of ability
            // resolution re-stores). `inject_choice_ability_context`
            // itself is still used by `get_pending_choice_json`.
        }
    }

    fn zone_for_card(gs: &GameState, card_id: i16) -> String {
        for player in [&gs.player1, &gs.player2] {
            if player.stage.stage.contains(&card_id) {
                return "stage".to_string();
            }
            if player.live_card_zone.cards.contains(&card_id) {
                return "live_card_zone".to_string();
            }
            if player.success_live_card_zone.cards.contains(&card_id) {
                return "success_live_card_zone".to_string();
            }
            if player.hand.cards.contains(&card_id) {
                return "hand".to_string();
            }
            if player.waitroom.cards.contains(&card_id) {
                return "waitroom".to_string();
            }
            if player.energy_zone.cards.contains(&card_id) {
                return "energy_zone".to_string();
            }
        }
        "?".to_string()
    }

    /// Push a structured ability_resolution log entry with the given result and items.
    fn push_ability_result(
        &self,
        gs: &mut GameState,
        result: &str,
        items: Vec<AbilityLogItem>,
        error: Option<&str>,
    ) {
        #[cfg(not(feature = "serde_support"))]
        let _ = &items;
        // Everything below only feeds the rule log / structured log, so gate
        // BEFORE building any of it. The gate used to sit at the bottom of the
        // body, which meant every ability result paid for a card-name String,
        // a canonical-trigger String, a full ability-text clone and six more
        // Strings inside LogMetadata — then discarded all of them. That is
        // ~7 allocations per resolution on a path disabled for every bench,
        // rollout and training run.
        if !crate::core::runtime_flags::logging_enabled()
            && !crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let pp = gs.player_prefix_id().clone();
        let card_id = gs.activating_card;
        let card_name = card_id
            .and_then(|id| gs.card_database.get_card(id))
            .map(|c| c.name.to_string())
            .unwrap_or_default();
        let raw_trigger = self
            .session
            .current_ability
            .as_ref()
            .and_then(|a| a.triggers.as_deref());
        // Canonical trigger key (shared with triggers.rs scan + negated-skip).
        // The queue entry knows which trigger actually fired; the text scan is
        // only the fallback (see `resolving_trigger_key`).
        let trigger_str = gs.resolving_trigger_key(raw_trigger);
        let ability_text = self
            .session.current_ability
            .as_ref()
            .map(|a| a.full_text.clone())
            .unwrap_or_default();
        let zone = card_id
            .map(|cid| Self::zone_for_card(gs, cid))
            .unwrap_or_default();
        #[cfg(feature = "serde_support")]
        let items_json: Vec<serde_json::Value> = items
            .iter()
            .map(|i| serde_json::to_value(i).unwrap_or_default())
            .collect();
        let meta = crate::core::types::LogMetadata::AbilityResolution {
            result: result.to_string(),
            trigger: trigger_str.clone(),
            #[cfg(feature = "serde_support")]
            items: items_json.clone(),
            ability_text: ability_text.clone(),
            zone: zone.clone(),
            error: error.map(|e| e.to_string()),
            resolved: None,
        };
        {
            let log_text = format!(
                "{pp} {card_name} [{zone}]: [[log_ability_result:trigger=trigger_{trigger_str},result=result_{}]]",
                result
            );
            gs.push_rule_log_fmt(format_args!("{}", log_text));
            if !crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let fallback_entry = LogEntry {
                text: log_text,
                turn: gs.turn_number,
                player_label: pp.to_string(),
                source_card_id: card_id,
                source_card_name: Some(card_name),
                category: "ability_resolution".to_string(),
                metadata: Some(meta),
            };
            // Commit to the matching trigger_evaluation entry (or push standalone).
            // Use the resolver's stored index (or the queue's current entry) because
            // the queue entry may have changed during effect execution.
            gs.commit_or_push_structured(
                card_id,
                &trigger_str,
                self.session.current_ability_index,
                crate::core::types::LogMetadata::AbilityResolution {
                    result: result.to_string(),
                    trigger: trigger_str.clone(),
                    #[cfg(feature = "serde_support")]
                    items: items_json.clone(),
                    ability_text: ability_text.clone(),
                    zone: zone.clone(),
                    error: error.map(|e| e.to_string()),
                    resolved: Some(true),
                },
                fallback_entry,
            );
        }
    }

    /// USE-LIMIT RECORDING MAP (resolver + choice.rs) — when the key gets
    /// inserted depends on WHERE in the resolution lifecycle the attempt ends:
    ///
    /// | lifecycle moment                              | record? | why |
    /// |-----------------------------------------------|---------|-----|
    /// | trigger accepted, no cost/choice pending      | yes (guarded by can_activate) | premature auto triggers must not consume |
    /// | effect condition fails, 起動 ability          | yes | player deliberately paid; attempt counts |
    /// | effect condition fails, auto ability          | no  | preserve budget until state satisfies |
    /// | pending choice = conditional_optional         | deferred to choice answer | player decides whether to pay |
    /// | pending choice = position|destination (optional) | deferred | may-place: count only if placed |
    /// | pending choice = other                        | yes | choice is part of the paid effect |
    /// | normal completion                             | yes (guarded) | fallback for paths above |
    ///
    /// choice.rs adds two more variants for OPTIONAL effects whose recording
    /// happens inside the choice resume handler (accepted → record, declined
    /// → never). Any consolidation must keep these distinctions.
    ///
    /// The check/record primitives all live in `gates.rs` (`use_limit_gate`,
    /// `record_use_limit`, `post_cost_position_gate`); `pre_cost_gates` and
    /// `resolve_ability` call them directly. There used to be a second set of
    /// pre-composite wrappers here for "direct callers", but there were none —
    /// every one of them was unreachable, so they are gone.
    fn pay_ability_cost(
        &mut self,
        gs: &mut GameState,
        ability: &Ability,
        cost_already_paid: bool,
        dbg: &mut AbDebug,
    ) -> Result<(), String> {
        log::debug!(
            "[PAY_COST] source={:?} already_paid={} has_cost={}",
            gs.activating_card,
            cost_already_paid,
            ability.cost.is_some()
        );
        if cost_already_paid {
            return Ok(());
        }
        // 「コストを支払わずに発動させる」 (QA Q345): the cost phase is over
        // without a payment. The ability's effect still resolves as printed;
        // what must not happen is any part of the cost — 桂城泉's self-wait and
        // hand discard are both skipped — and any 「そうした場合」 consequence
        // (Q343), which `conditional_on` gates on `cost_paid`, still false here.
        if gs
            .ability_queue
            .current_entry()
            .is_some_and(|e| e.cost_waived)
        {
            dbg.p("RESULT", "cost waived ✓");
            return Ok(());
        }
        let Some(ref cost) = ability.cost else {
            return Ok(());
        };
        let cost_ref: &AbilityEffect = cost;
        // ONE effective-cost evaluator for every route (offer generation,
        // affordability, payment): the parser-promoted per-group discount on
        // `pay_energy` and any declarative per-unit `modify_cost` leaf are
        // materialised here, so what is charged is exactly what was offered.
        // `Cow::Borrowed` in the common case — no clone.
        let facts = self.activation_cost_facts_for_payment(gs);
        let effective = crate::ability::util::effective_activation_cost(ability, facts);
        let cost = effective.as_deref().unwrap_or(cost_ref);
        if let Err(e) = self.pay_cost(gs, cost) {
            dbg.p("RESULT", format_args!("COST FAILED: {}", e));
            let items = drain_verdicts();
            self.push_ability_result(gs, "cost_fail", items, Some(&e));
            return Err(e);
        }
        dbg.p("RESULT", "cost paid ✓");
        // Gated on the verdict gate, not on `not(no_std)`: `push_verdict` is
        // itself gated, but these two `String`s and the formatting of the
        // source/destination/count fields were built on every costed ability
        // resolution and then discarded.
        #[cfg(not(feature = "no_std"))]
        if crate::ability::log::debug_enabled() {
            let cost_desc = format!(
                "{}: {}→{} {}",
                cost.action,
                cost.source.map(|z| z.as_str()).unwrap_or("?"),
                cost.destination.map(|z| z.as_str()).unwrap_or("?"),
                cost.count.unwrap_or(cost.filter().energy_count.unwrap_or(1))
            );
            push_verdict(AbilityLogItem::Cost {
                text: cost.text.to_string(),
                expectation: cost_desc,
                actual: "支払済".into(),
                passed: true,
                optional: cost.optional.unwrap_or(false),
            });
        }
        Ok(())
    }

    /// Resume a sequential cost that yielded mid-payment.
    ///
    /// `pay_cost_inner` records `cost_paid_index` and returns as soon as a
    /// sub-cost creates a choice (Rule 9.4.2: sub-costs run in order), so the
    /// choice that just resolved may have been only the FIRST half of the
    /// cost. `finalize_choice` calls this before marking the cost paid: any
    /// sub-cost still outstanding (e.g. the hand discard of 「メンバーを
    /// ウェイトにし、手札を1枚控え室に置く」) is paid here, and may pause
    /// again for its own prompt — the outer `resume_queue_with_choice` then
    /// stores that new choice and we come back later.
    ///
    /// No-op unless a sequential cost is genuinely half-paid
    /// (`cost_paid_index > 0` and `< len`), so single-cost and costless
    /// abilities keep their old path untouched.
    pub(super) fn resume_sequential_cost(&mut self, gs: &mut GameState) -> Result<(), String> {
        let ability = {
            let Some(entry) = gs.ability_queue.current_entry() else {
                log::debug!("[COST_RESUME] no current queue entry — nothing to resume");
                return Ok(());
            };
            if entry.cost_paid || entry.effect_started {
                log::debug!(
                    "[COST_RESUME] bail: cost_paid={} effect_started={} (already settled)",
                    entry.cost_paid, entry.effect_started
                );
                return Ok(());
            }
            if !gs.ability_queue.has_unpaid_sequential_sub_cost() {
                log::debug!(
                    "[COST_RESUME] bail: not a half-paid sequential cost (cost_paid_index={})",
                    entry.cost_paid_index
                );
                return Ok(());
            }
            let total = entry
                .ability
                .cost
                .as_ref()
                .and_then(|c| c.compound_branch().and_then(|c| c.actions.as_ref()))
                .map_or(0, |a| a.len());
            log::debug!(
                "[COST_RESUME] source={:?} sequential sub-costs {}..{} still unpaid — resuming payment",
                entry.card_id,
                entry.cost_paid_index,
                total
            );
            entry.ability.clone()
        };
        let mut dbg = AbDebug::new();
        self.pay_ability_cost(gs, &ability, false, &mut dbg)
    }

    /// Record the turn-limit key early (before the effect runs) unless the
    /// effect is still undecided (conditional_on_optional / optional effect).
    /// Pre-composite phase helper: the live path inlines
    /// `gates::record_use_limit(Early)` directly; this stays for direct
    /// callers that resolve an ability without the full pipeline.
    fn run_ability_effect(
        &mut self,
        gs: &mut GameState,
        ability: &Ability,
        ability_key: Option<(i16, usize, u8)>,
        activating_card: Option<i16>,
        cost_already_paid: bool,
        pre_gated: bool,
        dbg: &mut AbDebug,
    ) -> Result<bool, String> {
        let Some(ref effect) = ability.effect else {
            return Ok(false);
        };
        
        // Effect-level gates
        let gate_result = check_effect_gates(EFFECT_GATES, self, gs, effect);
        if let GateResult::Stop(outcome) = gate_result {
            let items = drain_verdicts();
            self.push_ability_result(gs, outcome.result_type(), items, Some(&outcome.reason()));
            return Ok(true);
        }
        
        // Check the effect's condition BEFORE executing. The condition must
        // be met in the current game state (after cost payment). This prevents
        // effects like "choice" from being shown when the condition fails.
        // Skipped when the Early pass already proved it against this state.
        if !pre_gated
            && (effect.condition.is_some() || effect.filter().activation_condition_parsed .as_deref().is_some())
        {
            let passed = self.can_activate_effect(gs, effect);
            if !passed {
                // For 起動 (activation) abilities, the player deliberately paid the
                // cost, so the attempt counts toward the turn limit even when the
                // effect's condition isn't met.  AUTO-triggered abilities preserve
                // their use_limit for when the board state actually satisfies the
                // condition.
                if ability.use_limit.is_some()
                    && ability.has_trigger(crate::triggers::TriggerKind::Activation)
                {
                    if let Some(ref key) = ability_key {
                        gs.record_ability_use(*key);
                    }
                }
                dbg.p("RESULT", "effect condition not met — skipped");
                let items = drain_verdicts();
                self.push_ability_result(gs, "failure", items, None);
                return Ok(true);
            }
        }
        if let Err(e) = self.execute_effect_with_verdict(gs, effect, pre_gated) {
            dbg.p("RESULT", format_args!("EFFECT FAILED: {}", e));
            let items = drain_verdicts();
            self.push_ability_result(gs, "failure", items, Some(&e));
            return Err(e);
        }
        log::trace!(
            "[EFFECT] source={:?} action={} returned: pending={}",
            activating_card,
            effect.action,
            self.awaiting.choice.is_some()
        );
        if self.awaiting.choice.is_none() {
            dbg.p("RESULT", "effect applied ✓");
            let items = drain_verdicts();
            self.push_ability_result(gs, "success", items, None);
            return Ok(false);
        }
        if !cost_already_paid {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.mark_cost_paid();
            }
            // Don't record use_limit yet when the pending choice is:
            // - "conditional_optional" (may pay) — player decides at choice
            // - "position|destination" for optional effects (may place)
            //   Record after the choice resolves if they actually did it.
            let is_optional_pos = matches!(
                self.awaiting.choice,
                Some(Choice::SelectTarget { ref target, .. })
                if target == "position|destination"
            ) && ability
                .effect
                .as_ref()
                .is_some_and(|e| e.optional.unwrap_or(false));
            let skip_use_limit = matches!(
                self.awaiting.choice,
                Some(Choice::SelectTarget { ref target, .. })
                if target == "conditional_optional"
            ) || is_optional_pos;
            if let Some(ref key) = ability_key {
                if ability.use_limit.is_some() && !skip_use_limit {
                    gs.record_ability_use(*key);
                }
            }
        }
        // Mark effect as started when a pending choice comes from effect
        // execution (not cost). This prevents RWC from re-entering the
        // ability after the effect's choice resolves.
        let is_paid = cost_already_paid || gs.ability_queue.current_cost_settled();
        if is_paid {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.effect_started = true;
            }
        }
        self.store_pending_choice(gs);
        Ok(true)
    }

    /// Phase: final turn-limit accounting after the effect ran.
    /// Pre-composite phase helper: the live path inlines
    /// `gates::record_use_limit(Final)` directly; this stays for direct
    /// callers.
    fn finish_ability_resolution(&mut self, gs: &mut GameState) {
        gs.activating_card = None;
        self.session.current_ability = None;
        self.session.current_ability_index = None;
        self.carried.last_known_members.clear();

        if self.session.debug_trace {
            self.in_flight.pipeline.trace.after = Some(ZoneSnapshot::from_game_state(gs));
        }
    }

    pub fn resolve_ability(
        &mut self,
        gs: &mut GameState,
        ability: Arc<Ability>,
        activating_card: Option<i16>,
        ability_index: usize,
    ) -> Result<(), String> {
        let mut dbg = AbDebug::new();
        self.carried.memos.last_action_result = None;
        self.carried.last_known_members.clear();
        // Clear structured verdict buffer from any previous ability
        #[cfg(not(feature = "no_std"))]
        crate::ability::log::clear_verdicts();

        // Card info for debug (owned Strings to avoid borrowing gs across mutation)
        //
        // These three Strings are read ONLY by the debug trace and by
        // AbDebug::ability, and both are off on every shipping path — yet they
        // were heap-allocated on every ability resolution and thrown away.
        // `String::new()` does not allocate, so the debug-off path is free.
        let card_data = activating_card.and_then(|id| gs.card_database.get_card(id));
        let debug_on = self.session.debug_trace
            || crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed);
        let card_name = if debug_on {
            card_data.map(|c| c.name.to_string()).unwrap_or_default()
        } else {
            String::new()
        };
        let card_no = if debug_on {
            card_data.map(|c| c.card_no.to_string()).unwrap_or_default()
        } else {
            String::new()
        };
        let card_id_str = if debug_on {
            activating_card.map(|id| id.to_string()).unwrap_or_default()
        } else {
            String::new()
        };

        // Initialize root trace node with ability information
        if self.session.debug_trace {
            self.in_flight.pipeline.trace.label = format!(
                "ability[{}]: {}",
                ability_index,
                ability.full_text.chars().take(60).collect::<String>()
            );
            self.in_flight.pipeline.trace.card = Some(card_name.to_string());
            self.in_flight.pipeline.trace.before = Some(ZoneSnapshot::from_game_state(gs));
        }

        dbg.ability(&card_name, &card_no, &card_id_str, &ability);

        // Check use_limit before cost, but don't insert until after effect runs
        let ability_key = activating_card.map(|card_id| (card_id, ability_index, gs.turn_number));

        // Set these early so push_ability_result can access them on early exits
        // `ability` is already the shared Arc from the queue entry, so this is a
        // refcount bump rather than a deep copy of the ability.
        self.session.current_ability = Some(ability.clone());
        self.session.current_ability_index = Some(ability_index);
        gs.activating_card = activating_card;

        // Pre-cost gates
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("resolve::pre_gates");
        let pre_gate_result = check_ability_gates(PRE_COST_GATES, self, gs, &ability);
        #[cfg(not(feature = "no_std"))]
        drop(_t);
        if let GateResult::Stop(outcome) = pre_gate_result {
            let items = drain_verdicts();
            self.push_ability_result(gs, outcome.result_type(), items, Some(&outcome.reason()));
            // A standby (自動) entry can legitimately be a no-op:
            // trigger_instance_count counts EVERY matching from→to transition
            // in the event batch and defers the scope filters (target /
            // cost limit / self_effect_only) to resolution, so when one
            // batch holds several transitions and only some satisfy the
            // scope, the surplus instances of a ターン1回 ability that
            // already resolved this turn stop here at the use_limit gate.
            // That skip is the documented §9.7.2.1 over-count behavior, not
            // a failed activation — complete the entry normally instead of
            // reporting `resolve FAIL ... Ability already used` (audit_b29
            // audit_401K3 g2 d89, 西木野真姫 PL!-pb1-015-P＋ ab#1).
            if outcome.is_skipped()
                && gs.ability_queue.current_entry().is_some_and(|e| {
                    matches!(e.trigger_type, crate::core::types::AbilityTrigger::Auto)
                })
            {
                return Ok(());
            }
            return Err(outcome.reason());
        }

        // Settled covers paid, declined and waived. `pay_ability_cost` then
        // skips payment for the waived case specifically (it re-reads the
        // entry), so a waived cost is neither charged nor treated as unpaid.
        let cost_already_paid = gs.ability_queue.current_cost_settled();

        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("resolve::pay_cost");
        self.pay_ability_cost(gs, &ability, cost_already_paid, &mut dbg)?;
        #[cfg(not(feature = "no_std"))]
        drop(_t);

        // Early use limit recording; thread its verdict downstream so
        // the run/execute gates don't re-evaluate the same condition
        // against unchanged state (post-cost gates above are pure
        // predicates; handle_pending_choice returns before execution).
        let pre_gated = record_use_limit(
            self,
            gs,
            &ability,
            ability_key,
            cost_already_paid,
            UseLimitPhase::Early,
            None,
        ) == Some(true);

        if handle_pending_choice(self, gs, &ability, ability_key, cost_already_paid, true) {
            return Ok(());
        }

        // Post-cost gates
        let post_gate_result = check_ability_gates(POST_COST_GATES, self, gs, &ability);
        if let GateResult::Stop(outcome) = post_gate_result {
            let items = drain_verdicts();
            self.push_ability_result(gs, outcome.result_type(), items, Some(&outcome.reason()));
            // An optional cost the engine settles itself (e.g. insufficient
            // energy in `pay_cost`) marks the entry declined and then hits this
            // gate with no prompt ever offered. That is a clean no-op, not a
            // failed activation. An explicit player decline goes through the
            // choice-resume path and never reaches this gate, so seeing the
            // gate stop here identifies the auto-decline case. Return Ok and
            // let process_current_ability complete the entry normally instead
            // of logging `resolve FAIL ... optional cost not paid`.
            let auto_declined = outcome == crate::ability::gates::GateOutcome::OptionalCostNotPaid
                && gs
                    .ability_queue
                    .current_entry()
                    .is_some_and(|e| e.optional_cost_result == Some(false));
            if auto_declined {
                log::debug!(
                    "[ABILITY_RESOLUTION] card={:?} ability={} optional cost auto-declined ({}) -- clean no-op",
                    activating_card,
                    ability_index,
                    outcome.reason()
                );
                return Ok(());
            }
            return Err(outcome.reason());
        }

        // Mark cost as paid when it auto-resolved without creating a pending choice.
        if !cost_already_paid && ability.cost.is_some() && self.awaiting.choice.is_none() {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.mark_cost_paid();
            }
        }

        if handle_pending_choice(self, gs, &ability, ability_key, cost_already_paid, true) {
            return Ok(());
        }

        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("resolve::run_effect");
        if self.run_ability_effect(
            gs,
            &ability,
            ability_key,
            activating_card,
            cost_already_paid,
            pre_gated,
            &mut dbg,
        )? {
            #[cfg(not(feature = "no_std"))]
            drop(_t);
            return Ok(());
        }
        #[cfg(not(feature = "no_std"))]
        drop(_t);

        // Final use limit recording (Final phase returns None by design —
        // named binding, not a discard).
        let _final_verdict = record_use_limit(self, gs, &ability, ability_key, cost_already_paid, UseLimitPhase::Final, None);
        self.finish_ability_resolution(gs);

        Ok(())
    }

    /// Board facts for pricing the activation cost currently being paid.
    ///
    /// The distinct stage groups resolve through the queue master (`"self"`),
    /// matching how the offer path resolves the payer. The success-live count
    /// comes from the queue entry's player ONLY; when there is no entry or
    /// the id is unresolvable the count is `None`, so the per-unit success
    /// discount fails closed instead of pricing the wrong player's zone
    /// (the evaluator logs the guard when such a discount is actually
    /// present).
    fn activation_cost_facts_for_payment(
        &self,
        gs: &GameState,
    ) -> crate::ability::util::ActivationCostFacts {
        let success_live_count = gs
            .ability_queue
            .current_entry()
            .and_then(|e| gs.try_player_by_id(&e.player_id))
            .map(|p| p.success_live_card_zone.cards.len().u8_count());
        crate::ability::util::ActivationCostFacts {
            groups_on_stage: gs.distinct_stage_groups("self"),
            success_live_count,
        }
    }

    pub fn card_db(&self) -> Arc<CardDatabase> {
        self.session.card_database.clone()
    }

    pub fn fmt_card(&self, cid: i16) -> String {
        self.session.card_database
            .get_card(cid)
            .map(|c| c.name.as_ref())
            .unwrap_or("?")
            .to_string()
    }

    pub(crate) fn player_prefix(&self, gs: &GameState) -> &'static str {
        if gs.player_prefix_id() == &gs.player1.id {
            "P1"
        } else {
            "P2"
        }
    }

    pub(crate) fn card_name(&self, card_id: i16) -> String {
        self.card_db()
            .get_card(card_id)
            .map(|c| c.name.to_string())
            .unwrap_or_else(|| format!("Card#{}", card_id))
    }
}