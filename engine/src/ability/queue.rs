use crate::Arc;

use smallvec::SmallVec;

#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};

use crate::ability::resolver::AbilityResolver;
use crate::ability::types::Choice;
use crate::card::{Ability, AbilityEffect, Condition};
use crate::game_state::AbilityTrigger;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::String,
    vec::Vec,
};

/// Discriminator data for choice routing.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum ConditionalChoice {
    /// Plain string value (color name, sentinel like "pay_optional_cost")
    Str(String),
    /// Vec of string options (or_card_types, numeric options, heart colors)
    Strings(Vec<String>),
    /// Vec of ability effect options (choice routes)
    Effects(Vec<Box<AbilityEffect>>),
    /// A single ability effect (conditional_on_optional sub-effect)
    Effect(AbilityEffect),
}

/// Unique identifier for an ability instance in the queue.
///
/// Built as a formatted string for callers that need to name an ability, but
/// `AbilityQueueEntry` does not store one: the identity is already carried by
/// `card_no` + `ability_index` + `trigger_type`, avoiding the per-enqueue
/// heap allocations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityId(pub String);

impl AbilityId {
    /// The canonical string form, rebuilt from an entry's own fields.
    pub fn from_parts(
        card_no: &str,
        ability_index: usize,
        trigger_type: &crate::core::types::AbilityTrigger,
    ) -> Self {
        AbilityId(format!("{}_{}_{:?}", card_no, ability_index, trigger_type))
    }
}

/// Current state of ability queue processing
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum QueueState {
    /// Queue is idle, ready to process next ability
    Idle,
    /// Waiting for player to choose which auto ability resolves first (Rule 9.5.3).
    /// `Option` so the queue can hand the prompt to the resolver instead of
    /// deep-cloning it on every take/restore round trip.
    WaitingForAutoAbilityChoice { choice: Option<Choice> },
    /// Currently paying cost for an ability
    PayingCost { entry_index: usize },
    /// Waiting for user choice (cost payment, target selection, etc.)
    WaitingForChoice { entry_index: usize, choice: Option<Choice> },
    /// Executing the effect of an ability
    ExecutingEffect { entry_index: usize },
    /// Ability completed, will transition to Idle
    Completed { entry_index: usize },
}

/// Enqueue-time snapshots of the movement/appearance buffers that triggered an
/// ability.
///
/// These four buffers describe ONE trigger event, and are captured together
/// when the queue entry is built. Grouping them keeps the snapshots atomic
/// through `clone_from_reset` and makes it impossible to copy one half of a
/// trigger's history without the others.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct TriggerSnapshots {
    /// Card IDs that triggered this each_time auto ability (snapshot of
    /// `recently_moved_cards` at enqueue time). Used by source:"those_cards"
    /// to resolve to only the trigger cards, not the full discard pile.
    pub moved_cards: Option<SmallVec<[i16; 4]>>,
    /// Enqueue-time typed twin of `moved_cards` carrying `(card_id,
    /// owner_seat, from, to)`. Read first by `ConditionContext::moved_fact` so
    /// a second queued watcher on the same mill still sees the original
    /// `DeckTop -> Discard` fact even after the first watcher returns a card to
    /// hand (overwriting the live `recently_moved` batch).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub moved_typed: Option<SmallVec<[crate::types::MovedCard; 4]>>,
    /// Snapshot of `recently_appeared_cards` at enqueue time. The mirror of
    /// `moved_cards` for APPEARANCE events: a card played to stage records an
    /// appearance but NO movement, so `moved_cards` is empty for it. An
    /// effect-time condition re-check runs after the live appearance batch has
    /// been consumed, so a self-referential 「このメンバーが登場」 condition
    /// needs this snapshot to still see its own event.
    pub appeared_cards: SmallVec<[i16; 4]>,
    /// Snapshot of `batch_movements` at enqueue time so the "moves" and energy
    /// conditions can see what triggered the ability even after
    /// `clear_effect_tracking()` clears the global `batch_movements`.
    pub movements: SmallVec<[crate::types::MovementEvent; 4]>,
}

impl TriggerSnapshots {
    /// Reset to `other` reusing live container buffers (journal restore path).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.moved_cards.clone_from(&other.moved_cards);
        self.moved_typed.clone_from(&other.moved_typed);
        self.appeared_cards.clone_from(&other.appeared_cards);
        self.movements.clone_from(&other.movements);
    }
}

/// Everything an ability queue entry needs to remember about the choice it
/// has parked and the answer's continuation.
///
/// These five fields used to sit flat on `AbilityQueueEntry`, where
/// `choice_card_no` (the answer route), `conditional_choice` (the answer
/// payload), `choice_player_id` (who may answer), `choice_effect_text` (the
/// prompt text) and `choice_repeats_remaining` (the per-card re-prompt budget)
/// were written and cleared at different epilogues. Grouping them gives the
/// prompt/answer protocol one owner: routing is cleared atomically on answer
/// finalisation, repeat consumption is one named transition, and the default
/// answer seat has one write path.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct ChoiceContinuation {
    /// Typed discriminator for routing a choice answer to its handler.
    pub route: Option<crate::ability::types::ChoiceRoute>,
    /// Discriminator data for choice routing (option list, chosen string,
    /// pending effect, ...).
    pub conditional: Option<ConditionalChoice>,
    /// Player who must make the pending choice (if different from activating player).
    pub player_id: Option<crate::core::player::PlayerId>,
    /// Original effect text of a choice-type ability, used as the frontend's
    /// choice prompt (separate from the option labels).
    pub effect_text: Option<String>,
    /// How many MORE times a per-card choice is still to be offered.
    ///
    /// 「『X』のカード1枚につき、以下から1つを選ぶ」 offers the choice once per qualifying
    /// card. The multiplier is resolved once when the choice is first created
    /// (the qualifying cards can change as earlier choices resolve), stored here
    /// as the number of *remaining* offerings, and decremented each time an
    /// option is answered. Zero means the last choice has been taken.
    pub repeats_remaining: u8,
}

impl ChoiceContinuation {
    /// Clear the answer route and its payload, leaving the prompt metadata
    /// and repeat budget intact. Called when a choice is finalised.
    pub fn clear_routing(&mut self) {
        self.route = None;
        self.conditional = None;
    }

    /// Whether a per-card re-prompt is still owed.
    pub fn has_repeats(&self) -> bool {
        self.repeats_remaining > 0
    }

    /// Consume one per-card re-prompt offering, returning whether one was due.
    pub fn take_repeat(&mut self) -> bool {
        if self.repeats_remaining > 0 {
            self.repeats_remaining -= 1;
            true
        } else {
            false
        }
    }

    /// Set the player who must answer the pending choice.
    pub fn set_player_id(&mut self, player_id: crate::core::player::PlayerId) {
        self.player_id = Some(player_id);
    }

    /// Fill in a default answer seat only when no explicit choice maker was
    /// set by the executor.
    pub fn ensure_player_id(&mut self, player_id: crate::core::player::PlayerId) {
        if self.player_id.is_none() {
            self.player_id = Some(player_id);
        }
    }

    /// Reset to `other` reusing live container buffers (journal restore path).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.route.clone_from(&other.route);
        self.conditional.clone_from(&other.conditional);
        self.player_id.clone_from(&other.player_id);
        self.effect_text.clone_from(&other.effect_text);
        self.repeats_remaining = other.repeats_remaining;
    }
}

/// Cost-payment lifecycle of one activation on the ability queue.
///
/// Five flat fields on `AbilityQueueEntry` described one question — "was this
/// activation's cost settled, paid, waived or declined, and did its optional
/// moves actually happen?" — but were read and written from separate
/// executors, gates and answer epilogues. Grouping them keeps the cost phase's
/// state atomic across `clone_from_reset` and gives the settlement guards
/// (`mark_paid` / `mark_waived`) a single owner.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct CostSettlement {
    /// Whether the cost has been fully paid (for re-entry after cost choice).
    pub paid: bool,
    /// Whether this activation's cost was WAIVED rather than paid
    /// (「…能力をコストを支払わずに発動させる」, QA Q345). A waived cost is
    /// settled — the cost phase is over and must not run — but it is NOT a
    /// payment: a consequence gated on 「そうした場合」 still does not happen,
    /// which is why this is a separate flag from `paid` and why
    /// `conditional_on` reads the two differently (QA Q343).
    pub waived: bool,
    /// Stored choice result for resumption of a `SequentialCost`.
    pub paid_index: u8,
    /// Result of the optional cost evaluation.
    /// None = not evaluated, Some(true) = paid, Some(false) = skipped.
    pub optional_result: Option<bool>,
    /// For an accepted `conditional_on_optional` placement: whether every required
    /// optional move actually moved a card. `Some(true)` is armed when the player
    /// accepts; any optional move that resolves nothing (and offers no choice —
    /// e.g. a group missing from the discard pile) clears it to `Some(false)`.
    /// The trailing "そうしたとき" consequence (Q118: all-or-nothing) is gated on
    /// this, so the draw only fires if all required cards were actually placed.
    /// `None` = not inside a conditional_on_optional consequence (no gating).
    pub optional_moves_all_moved: Option<bool>,
}

impl CostSettlement {
    /// Reset to `other` (journal restore path).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.paid = other.paid;
        self.waived = other.waived;
        self.paid_index = other.paid_index;
        self.optional_result = other.optional_result;
        self.optional_moves_all_moved = other.optional_moves_all_moved;
    }
}

/// Entry in the ability queue
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityQueueEntry {
    pub card_no: crate::core::types::ArcStr,
    pub player_id: crate::core::player::PlayerId,
    pub ability: Arc<Ability>,
    pub ability_index: usize,
    pub card_id: Option<i16>,
    pub trigger_type: AbilityTrigger,
    /// Whether this ability has been completed
    pub completed: bool,
    /// Cost-payment lifecycle of this activation. See [`CostSettlement`].
    pub cost: CostSettlement,
    /// Route, payload, answer seat, prompt text and repeat budget of the
    /// currently parked choice. See [`ChoiceContinuation`].
    pub choice: ChoiceContinuation,
    /// Whether the effect has started executing (prevents re-processing)
    pub effect_started: bool,
    /// Whether this activation's use-limit consumption has already been recorded.
    /// Choice abilities resolve across multiple phases; this prevents the counter
    /// from incrementing more than once per activation.
    pub use_limit_recorded: bool,
    /// Enqueue-time movement/appearance snapshots of the triggering event.
    /// See [`TriggerSnapshots`].
    pub trigger_snapshots: TriggerSnapshots,
    /// Actions queued for sequential execution after a choice round-trip.
    pub pending_actions: Vec<AbilityEffect>,
    /// Persistent ability resolver — stays alive across choice round-trips
    /// instead of being destroyed and recreated. Eliminates manual save/restore.
    /// Boxed: the resolver carries ~1.9 KB of execution state that is only ever
    /// used by the CURRENT entry, so idle entries must not pay that inline.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub resolver: Option<Box<AbilityResolver>>,
    /// For each_time triggers: the stage member card ID whose resolution
    /// caused this each_time ability to fire. Used by effects like
    /// "gain all-heart" to target the correct member.
    pub triggering_member_id: Option<i16>,
    /// Cache for condition results that should be evaluated once and reused.
    /// Keyed by the condition VALUE (the enum derives `PartialEq`; derived
    /// `Debug` prints every field, so keying on it would allocate per entry),
    /// so string-key equality and value equality are the same relation while
    /// avoiding two full condition-tree Debug formats per cached evaluation.
    /// Populated by the first evaluation; subsequent evaluations return the
    /// cached value. The parser sets `"cache": true` on conditions that
    /// depend on mutable state (e.g. revealed_cards).
    pub condition_cache: SmallVec<[(Condition, bool); 2]>,
}

impl AbilityQueueEntry {
    /// Reset to `other` reusing live container buffers (journal
    /// restore path). Value-identical to `*self = other.clone()`.
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.card_no.clone_from(&other.card_no);
        self.player_id.clone_from(&other.player_id);
        self.ability.clone_from(&other.ability);
        self.ability_index = other.ability_index;
        self.card_id = other.card_id;
        self.trigger_type = other.trigger_type.clone();
        self.completed = other.completed;
        self.cost.clone_from_reset(&other.cost);
        self.choice.clone_from_reset(&other.choice);
        self.effect_started = other.effect_started;
        self.use_limit_recorded = other.use_limit_recorded;
        self.trigger_snapshots
            .clone_from_reset(&other.trigger_snapshots);
        self.pending_actions.clone_from(&other.pending_actions);
        self.resolver.clone_from(&other.resolver);
        self.triggering_member_id = other.triggering_member_id;
        self.condition_cache.clone_from(&other.condition_cache);
    }

    /// The single write path for `CostSettlement.paid`.
    ///
    /// "Settled" covers both a PAID cost and a DECLINED optional one — the
    /// cost phase is over either way. Declining does NOT count as a payment
    /// for trackers like 「コストを支払うため」; payment paths pair this with
    /// `GameState::record_cost_paid`, decline paths do not.
    ///
    /// Never call on an entry whose `SequentialCost` is half-paid
    /// (`AbilityQueue::has_unpaid_sequential_sub_cost`): leaving `paid`
    /// false is what lets the resume path re-enter `pay_ability_cost` at
    /// `paid_index`.
    pub fn mark_cost_paid(&mut self) {
        // Structural guard: a half-paid SequentialCost is NOT settled —
        // `paid_index` stops short of the action list, and marking here
        // would make the resume path short-circuit past the remaining
        // sub-costs (dropping the trailing move of 「公開し、デッキの一番下に
        // 置いてもよい」). Declines (Some(false)) settle by definition and pass.
        // `AbilityQueue::has_unpaid_sequential_sub_cost` mirrors this rule.
        if self.cost.optional_result != Some(false)
            && self.cost.paid_index > 0
            && self.ability.cost.as_ref().is_some_and(|c| {
                matches!(
                    c.action,
                    crate::ability::enums::ActionType::SequentialCost
                ) && c.actions()
                    .is_some_and(|a| a.len() > usize::from(self.cost.paid_index))
            })
        {
            log::debug!(
                "[COST_MARK] refusing premature mark_cost_paid: sequential sub-costs remain (index={})",
                self.cost.paid_index
            );
            return;
        }
        self.cost.paid = true;
    }

    /// The single write path for `CostSettlement.waived`.
    ///
    /// Used by an `activate_ability` effect that fires a gained ability
    /// 「コストを支払わずに」 (QA Q345): the cost phase is skipped entirely, so
    /// the entry is settled without being paid. Deliberately does NOT set
    /// `paid` — see the field docs.
    pub fn mark_cost_waived(&mut self) {
        self.cost.waived = true;
    }

    /// A placeholder entry whose stub `Ability` is never executed. Two callers
    /// need one: `pause_for_choice` uses it to carry a bare `Choice` when the
    /// queue is idle, and `push_constant_context` uses it to give
    /// `resolve_target_player` the activating player's context for a constant
    /// evaluation. The only way they differ is `player_id` (default vs the
    /// invoking player) and `ability.is_null` (false vs true).
    pub(crate) fn placeholder(
        player_id: crate::core::player::PlayerId,
        is_null: bool,
    ) -> Self {
        Self {
            card_no: crate::core::types::ArcStr::default(),
            player_id,
            ability: Arc::new(Ability {
                full_text: String::new(),
                triggerless_text: None,
                triggers: None,
                use_limit: None,
                is_null,
                cost: None,
                effect: None,
                keywords: None,
                #[cfg(not(feature = "no_std"))]
                trigger_mask: Default::default(),
                #[cfg(not(feature = "no_std"))]
                subscriptions: Default::default(),
                multiplicity: Default::default(),
            }),
            ability_index: 0,
            card_id: None,
            trigger_type: AbilityTrigger::Auto,
            completed: false,
            cost: CostSettlement::default(),
            choice: ChoiceContinuation::default(),
            effect_started: false,
            use_limit_recorded: false,
            pending_actions: Vec::new(),
            resolver: None,
            trigger_snapshots: TriggerSnapshots::default(),
            triggering_member_id: None,
            condition_cache: SmallVec::new(),
        }
    }
}

/// Per-op inverse journal state for one branch: scalars +
/// lengths captured at `begin_op_journal`, plus copy-on-write
/// snapshots of entries on their first mutable access in the
/// branch. Structural pushes are undone by truncation; scalar
/// state by the captured copy. `full_snapshot` is the fallback for
/// index-shifting removals (`clear_completed`, `promote_entry_by_abs`),
/// which invalidate touched indices.
#[derive(Debug, Clone)]
pub(crate) struct QueueBranchJournal {
    state: QueueState,
    current_index: usize,
    snapshot_requested: bool,
    entries_len: usize,
    context_stack_len: usize,
    touched: crate::HashMap<usize, AbilityQueueEntry>,
    full_snapshot: Option<Vec<AbilityQueueEntry>>,
}

/// Unified ability queue with proper state management
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityQueue {
    entries: Vec<AbilityQueueEntry>,
    pub state: QueueState,
    current_index: usize,
    /// Active per-op branch journal; `None` outside journaled
    /// search branches. Skipped on the wire like `resolver`.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    op_journal: Option<QueueBranchJournal>,
    /// Set by the resolver when a new pending choice is about to be stored.
    /// The web handler checks this after execute_main_phase_action to decide
    /// whether to push an additional history snapshot at the choice boundary.
    pub snapshot_requested: bool,
    /// LIFO stack of real `(QueueState, current_index)` values displaced by
    /// placeholder entries pushed for constant-effect player contexts.
    /// Constant effects can run while an ability is paused on a prompt, and
    /// can nest; the placeholders must not erase any outer pause or context.
    #[cfg_attr(feature = "serde_support", serde(default))]
    constant_context_stack: Vec<(QueueState, usize)>,
}

impl AbilityQueue {
    pub fn new() -> Self {
        AbilityQueue {
            entries: Vec::new(),
            state: QueueState::Idle,
            current_index: 0,
            op_journal: None,
            snapshot_requested: false,
            constant_context_stack: Vec::new(),
        }
    }

    /// Begin a per-op rollback branch: captures scalar state
    /// + lengths only — entries are snapshotted copy-on-write on
    /// first mutable access (`journal_touch`). Panics in debug if a
    /// branch is already active (branch nesting is the caller's
    /// snapshot journals' job, not this one's).
    pub fn begin_op_journal(&mut self) {
        debug_assert!(self.op_journal.is_none(), "op journal already active");
        // Non-empty at begin: index-shifting ops (clear_completed,
        // promote) may invalidate touched indices mid-branch, so the
        // only correct fallback is a begin-time full snapshot (paid only
        // mid-ability, never at roots where the queue is idle/empty).
        let full_snapshot = if self.entries.is_empty() {
            None
        } else {
            Some(self.entries.clone())
        };
        self.op_journal = Some(QueueBranchJournal {
            state: self.state.clone(),
            current_index: self.current_index,
            snapshot_requested: self.snapshot_requested,
            entries_len: self.entries.len(),
            context_stack_len: self.constant_context_stack.len(),
            touched: crate::HashMap::default(),
            full_snapshot,
        });
    }

    /// End the branch without rolling back (journal discarded).
    pub fn end_op_journal(&mut self) {
        self.op_journal = None;
    }

    /// Roll the queue back to `begin_op_journal` state, keeping the
    /// journal installed (sibling branches roll back repeatedly).
    /// Returns false only when no journal is active.
    pub fn rollback_op_journal(&mut self) -> bool {
        let Some(journal) = self.op_journal.take() else {
            return false;
        };
        if let Some(full) = &journal.full_snapshot {
            self.clone_from_reset_snapshot(full);
        } else {
            self.entries.truncate(journal.entries_len);
            for (idx, snap) in &journal.touched {
                if let Some(entry) = self.entries.get_mut(*idx) {
                    entry.clone_from_reset(snap);
                }
            }
        }
        self.state.clone_from(&journal.state);
        self.current_index = journal.current_index;
        self.snapshot_requested = journal.snapshot_requested;
        self.constant_context_stack
            .truncate(journal.context_stack_len);
        self.op_journal = Some(journal);
        true
    }

    /// Slot-wise reset from a plain entries slice (full-snapshot
    /// rollback path), reusing live entry buffers.
    fn clone_from_reset_snapshot(&mut self, other: &[AbilityQueueEntry]) {
        let common = self.entries.len().min(other.len());
        for i in 0..common {
            self.entries[i].clone_from_reset(&other[i]);
        }
        self.entries.truncate(common);
        self.entries.extend(other[common..].iter().cloned());
    }

    /// COW-snapshot entry `idx` before its first mutable access in
    /// this branch (no-op when unjournaled or already touched).
    fn journal_touch(&mut self, idx: usize) {
        if let Some(journal) = &mut self.op_journal {
            // Only pre-existing entries need COW snapshots: entries
            // enqueued during the branch are dropped by truncation.
            if journal.full_snapshot.is_none()
                && idx < journal.entries_len
                && !journal.touched.contains_key(&idx)
            {
                if let Some(entry) = self.entries.get(idx) {
                    let snap = entry.clone();
                    journal.touched.insert(idx, snap);
                }
            }
        }
    }


    /// Reset to `other` reusing live buffers (journal restore path):
    /// entries are refreshed slot-wise in place, so the entries Vec and
    /// per-entry containers keep their allocations. Value-identical to
    /// `*self = other.clone()`.
    pub fn clone_from_reset(&mut self, other: &Self) {
        let common = self.entries.len().min(other.entries.len());
        for i in 0..common {
            self.entries[i].clone_from_reset(&other.entries[i]);
        }
        self.entries.truncate(common);
        self.entries
            .extend(other.entries[common..].iter().cloned());
        self.state.clone_from(&other.state);
        self.current_index = other.current_index;
        self.snapshot_requested = other.snapshot_requested;
        self.constant_context_stack
            .clone_from(&other.constant_context_stack);
    }

    /// Hard-abort: drop all pending entries and return the queue to Idle.
    /// Used as a safety valve when a runaway loop is detected.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.state = QueueState::Idle;
        self.current_index = 0;
        self.constant_context_stack.clear();
    }

    /// Check if queue is idle (no ability being processed)
    pub fn is_idle(&self) -> bool {
        matches!(self.state, QueueState::Idle)
    }

    /// Check if queue is waiting for user choice
    pub fn is_waiting_for_choice(&self) -> Option<&Choice> {
        match &self.state {
            QueueState::WaitingForAutoAbilityChoice { choice } => choice.as_ref(),
            QueueState::WaitingForChoice { choice, .. } => choice.as_ref(),
            _ => None,
        }
    }

    pub fn take_waiting_choice(&mut self) -> Option<Choice> {
        match &mut self.state {
            QueueState::WaitingForChoice { choice, .. } => choice.take(),
            QueueState::WaitingForAutoAbilityChoice { choice } => choice.take(),
            _ => None,
        }
    }

    pub fn restore_waiting_choice(&mut self, pending: Choice) {
        match &mut self.state {
            QueueState::WaitingForChoice { choice, .. } => {
                if choice.is_none() {
                    *choice = Some(pending);
                }
            }
            QueueState::WaitingForAutoAbilityChoice { choice } => {
                if choice.is_none() {
                    *choice = Some(pending);
                }
            }
            QueueState::ExecutingEffect { entry_index } => {
                self.state = QueueState::WaitingForChoice {
                    entry_index: *entry_index,
                    choice: Some(pending),
                };
            }
            _ => {}
        }
    }

    /// Get current ability being processed
    pub fn current_entry(&self) -> Option<&AbilityQueueEntry> {
        match &self.state {
            QueueState::PayingCost { entry_index }
            | QueueState::WaitingForChoice { entry_index, .. }
            | QueueState::ExecutingEffect { entry_index }
            | QueueState::Completed { entry_index } => self.entries.get(*entry_index as usize),
            QueueState::Idle | QueueState::WaitingForAutoAbilityChoice { .. } => None,
        }
    }

    pub fn current_entry_mut(&mut self) -> Option<&mut AbilityQueueEntry> {
        let idx = match &self.state {
            QueueState::PayingCost { entry_index }
            | QueueState::WaitingForChoice { entry_index, .. }
            | QueueState::ExecutingEffect { entry_index }
            | QueueState::Completed { entry_index } => *entry_index as usize,
            QueueState::Idle | QueueState::WaitingForAutoAbilityChoice { .. } => return None,
        };
        self.journal_touch(idx);
        self.entries.get_mut(idx)
    }

    pub fn get_entry(&self, index: usize) -> Option<&AbilityQueueEntry> {
        self.entries.get(index)
    }

    /// Mark the CURRENT entry's cost settled (no-op when no entry is
    /// current). Single queue-level write path — see
    /// `AbilityQueueEntry::mark_cost_paid` for the rules.
    pub fn mark_cost_paid(&mut self) {
        if let Some(entry) = self.current_entry_mut() {
            entry.mark_cost_paid();
        }
    }

    /// True when the current entry's cost phase is OVER — paid, declined, or
    /// waived. This is the flow-control predicate: the cost step, the
    /// `effect_started` latch and the use-limit recording all key off "the
    /// cost phase is done", and a waived cost is done.
    /// (A payment actually happening for 「そうした場合」 is `e.cost.paid`.)
    pub fn current_cost_settled(&self) -> bool {
        self.current_entry()
            .is_some_and(|e| e.cost.paid || e.cost.waived)
    }

    /// Waive the cost of the entry that was JUST enqueued, if any.
    ///
    /// `activate_ability` fires a gained ability by enqueueing it through
    /// `trigger_auto_ability`, which appends rather than resolving inline, so
    /// the flag has to be applied to the tail — not to `current_entry`, which
    /// is still the ability doing the firing. Returns whether an entry was
    /// marked, so a caller can tell "fired" from "nothing to fire".
    pub fn mark_last_cost_waived(&mut self) -> bool {
        if !self.entries.is_empty() {
            let last = self.entries.len() - 1;
            self.journal_touch(last);
        }
        match self.entries.last_mut() {
            Some(entry) => {
                entry.mark_cost_waived();
                true
            }
            None => false,
        }
    }

    /// True while the current entry's cost is a `SequentialCost` that yielded
    /// mid-payment: at least one sub-cost has been paid
    /// (`cost.paid_index > 0`, recorded by `pay_cost_inner` before it returns
    /// on a pending choice) but not all of them.
    ///
    /// Rule 9.4.2 runs sub-costs in order, so such an entry's cost is NOT paid
    /// yet — the remaining sub-costs (e.g. the hand discard of 「メンバーを
    /// ウェイトにし、手札を1枚控え室に置く」) still have to run. Callers that
    /// would otherwise mark `cost.paid` on a cost choice must leave it false so
    /// the resume path re-enters `pay_ability_cost` at `cost.paid_index`.
    pub fn has_unpaid_sequential_sub_cost(&self) -> bool {
        let Some(entry) = self.current_entry() else {
            return false;
        };
        if entry.cost.paid_index == 0 {
            return false;
        }
        let Some(cost) = entry.ability.cost.as_ref() else {
            return false;
        };
        if !matches!(
            cost.action,
            crate::ability::enums::ActionType::SequentialCost
        ) {
            return false;
        }
        cost.actions()
            .is_some_and(|a| a.len() > usize::from(entry.cost.paid_index))
    }

    /// Number of entries pending or completed
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate over entries.
    pub fn iter(&self) -> impl Iterator<Item = &AbilityQueueEntry> {
        self.entries.iter()
    }

    /// Check if an entry with this ID already exists (completed or not).
    ///
    /// The entry does not store a prebuilt `AbilityId`; the identity is rebuilt
    /// from the stored fields. Only reached from tests, so the temporary
    /// formatting cost is irrelevant on the hot enqueue path.
    pub fn has_entry_with_id(&self, id: &AbilityId) -> bool {
        self.entries
            .iter()
            .any(|e| *id == AbilityId::from_parts(&e.card_no, e.ability_index, &e.trigger_type))
    }

    /// Add ability to queue
    pub fn enqueue(&mut self, entry: AbilityQueueEntry) {
        self.entries.push(entry);
    }

    /// Start processing next ability in queue
    /// Returns true if an ability was started, false if queue is empty
    pub fn start_next(&mut self) -> bool {
        // Don't start new ability if currently processing one
        if !matches!(self.state, QueueState::Idle) {
            return false;
        }

        // Find next uncompleted entry
        while (self.current_index as usize) < self.entries.len() {
            let entry = &self.entries[self.current_index as usize];
            if !entry.completed {
                self.state = QueueState::PayingCost {
                    entry_index: self.current_index,
                };
                return true;
            }
            // Saturating so a full scan past the u8-sized entry range cannot
            // wrap `current_index` back to 0 and restart the scan forever.
            self.current_index = self.current_index.saturating_add(1);
        }
        false
    }

    /// Pause for user choice during ability execution
    pub fn pause_for_choice(&mut self, choice: Choice) {
        match &mut self.state {
            QueueState::PayingCost { entry_index }
            | QueueState::ExecutingEffect { entry_index } => {
                let idx = *entry_index as usize;
                self.journal_touch(idx);
                // G1/G3: route choice to opponent when spawn context says opponent
                let mut opponent_unresolvable = false;
                let opponent_id: Option<crate::core::player::PlayerId> = self.entries.get(idx).and_then(|entry| {
                    if entry.choice.player_id.is_some() {
                        return None;
                    }
                    let is_opponent_choice = match &choice {
                        crate::ability::types::Choice::SelectCard {
                            target_player_id: Some(tpid),
                            ..
                        } => tpid == "opponent",
                        crate::ability::types::Choice::SelectTarget { target, .. } => {
                            target == "position|destination"
                        }
                        _ => false,
                    };
                    if !is_opponent_choice {
                        return None;
                    }
                    let is_spawn_opponent = entry
                        .resolver
                        .as_ref()
                        .and_then(|r| r.in_flight.spawn_context.target.as_deref())
                        == Some("opponent");
                    let is_route_opponent = entry
                        .choice.route
                        .as_ref()
                        .is_some_and(|route| route.is_position_change_opponent());
                    if !is_spawn_opponent && !is_route_opponent {
                        return None;
                    }
                    // Seat-resolved, never a p1/p2 literal: a Custom id
                    // ("player1", a wire id) would not equal the literal and
                    // would route the opponent choice to p1 regardless of seat.
                    match entry.player_id.seat() {
                        Some(seat) => Some(crate::core::player::PlayerId::from(
                            seat.opponent().as_str(),
                        )),
                        None => {
                            opponent_unresolvable = true;
                            log::error!(
                                "[QUEUE_ROUTE] unresolvable activator '{}' - refusing to set opponent choice_player_id (wrong-player guard)",
                                entry.player_id.as_str()
                            );
                            None
                        }
                    }
                });
                if let Some(pid) = opponent_id {
                    if let Some(entry) = self.entries.get_mut(idx) {
                        entry.choice.set_player_id(pid);
                    }
                }
                // Universal default: every paused choice gets an answer seat
                // - except an opponent-routed one whose activator could not be
                // resolved: defaulting it to the activator would target the
                // WRONG player (same rule as route_sub_choice_player).
                if !opponent_unresolvable {
                    if let Some(entry) = self.entries.get_mut(idx) {
                        entry.choice.ensure_player_id(entry.player_id.clone());
                    }
                }
                self.state = QueueState::WaitingForChoice {
                    entry_index: idx,
                    choice: Some(choice),
                };
            }
            QueueState::Idle | QueueState::Completed { .. } => {
                // Store the choice directly without an entry
                let dummy_entry = AbilityQueueEntry::placeholder(
                    crate::core::player::PlayerId::default(),
                    false,
                );
                self.entries.push(dummy_entry);
                self.state = QueueState::WaitingForChoice {
                    entry_index: self.entries.len() - 1,
                    choice: Some(choice),
                };
            }
            QueueState::WaitingForChoice { .. }
            | QueueState::WaitingForAutoAbilityChoice { .. } => {}
        }
    }

    pub fn pause_for_auto_ability_choice(&mut self, choice: Choice) {
        self.snapshot_requested = true;
        self.state = QueueState::WaitingForAutoAbilityChoice { choice: Some(choice) };
    }

    /// Resume after user provides choice result
    pub fn resume_with_choice(&mut self) {
        match &self.state {
            QueueState::WaitingForAutoAbilityChoice { .. } => {
                self.state = QueueState::Idle;
            }
            QueueState::WaitingForChoice { entry_index, .. } => {
                self.state = QueueState::ExecutingEffect {
                    entry_index: *entry_index,
                };
            }
            _ => {}
        }
    }

    /// Mark current ability as completed and move to idle state
    pub fn complete_current(&mut self) {
        let current_idx = match &self.state {
            QueueState::PayingCost { entry_index }
            | QueueState::WaitingForChoice { entry_index, .. }
            | QueueState::ExecutingEffect { entry_index }
            | QueueState::Completed { entry_index } => Some(*entry_index as usize),
            _ => None,
        };
        if let Some(idx) = current_idx {
            self.journal_touch(idx);
            if let Some(entry) = self.entries.get_mut(idx) {
                entry.completed = true;
            }
        }
        self.state = QueueState::Idle;
        // Saturating for the same reason as in `start_next`.
        self.current_index = self.current_index.saturating_add(1);
    }

    /// Clear completed entries to free memory.
    pub fn clear_completed(&mut self) {
        self.entries.retain(|e| !e.completed);
        if (self.current_index as usize) > self.entries.len() {
            self.current_index = 0;
        }
    }

    /// Push a temporary context entry for constant ability evaluation.
    /// This gives resolve_target_player (which reads ability_master_id)
    /// the correct player context when evaluating success zone constants
    /// outside the normal ability queue flow.
    pub fn push_constant_context(&mut self, player_id: crate::core::player::PlayerId) {
        let idx = self.entries.len();
        // A constant effect can be evaluated WHILE an ability is paused on a
        // prompt (`WaitingForChoice`), e.g. 南ことり `PL!-bp5-003-AR`'s
        // hand-discard cost while another permanent effect changes required
        // hearts. Overwriting `state` here would destroy that pause (the
        // resolver is taken from the wrong entry when the prompt is answered).
        // Stash both the state and the independent scan index, then restore
        // them verbatim on pop.
        // A stack, not one slot: constant evaluation can nest, and the inner
        // pop must leave the outer placeholder context intact.
        // `mem::replace`, not `clone`: `state` can carry a pending `Choice`
        // (the whole fat `SelectCard` payload), and this runs on every
        // success-zone constant evaluation. The stashed value is only ever
        // restored verbatim by `pop_constant_context`, so moving it out is
        // equivalent to cloning it and then overwriting it.
        let stashed = core::mem::replace(
            &mut self.state,
            QueueState::ExecutingEffect { entry_index: idx },
        );
        self.constant_context_stack
            .push((stashed, self.current_index));
        self.entries
            .push(AbilityQueueEntry::placeholder(player_id, true));
        self.current_index = idx;
    }

    /// Pop the temporary constant evaluation context and restore the state
    /// that was live before the push, not a blanket `Idle`.
    pub fn pop_constant_context(&mut self) {
        self.entries.pop();
        match self.constant_context_stack.pop() {
            Some((state, current_index)) => {
                self.state = state;
                self.current_index = current_index;
            }
            None => self.state = QueueState::Idle,
        }
    }

    /// Get queue state for debugging
    pub fn get_state(&self) -> &QueueState {
        &self.state
    }

    /// Get all pending entries
    pub fn pending_entries(&self) -> Vec<&AbilityQueueEntry> {
        self.pending_entries_iter().collect()
    }

    /// Iterate pending entries directly without materializing an intermediate collection.
    pub fn pending_entries_iter(&self) -> impl Iterator<Item = &AbilityQueueEntry> {
        self.entries.iter().filter(|e| !e.completed)
    }

    /// Replace pending actions on the current entry.
    pub fn set_pending_actions(&mut self, actions: Vec<AbilityEffect>) {
        if let Some(entry) = self.current_entry_mut() {
            entry.pending_actions = actions;
        }
    }

    /// Append actions to the existing pending actions.
    pub fn save_pending_actions(&mut self, actions: Vec<AbilityEffect>) {
        if actions.is_empty() {
            return;
        }
        if let Some(entry) = self.current_entry_mut() {
            entry.pending_actions.extend(actions);
        }
    }

    /// Drain and return pending actions from the current entry.
    pub fn take_pending_actions(&mut self) -> Vec<AbilityEffect> {
        if let Some(entry) = self.current_entry_mut() {
            core::mem::take(&mut entry.pending_actions)
        } else {
            Vec::new()
        }
    }

    /// Check if the current entry has pending actions.
    pub fn has_pending_actions(&self) -> bool {
        self.current_entry()
            .is_some_and(|e| !e.pending_actions.is_empty())
    }

    /// Check if an entry exists and is not completed.
    pub fn is_entry_available(&self, index: usize) -> bool {
        index < self.entries.len() && !self.entries[index].completed
    }

    /// Get the player_id of an entry.
    pub fn entry_player_id(&self, index: usize) -> Option<&str> {
        self.entries.get(index).map(|e| e.player_id.as_str())
    }

    /// Move an entry at an absolute index to position 0 and reset current_index.
    pub fn promote_entry_by_abs(&mut self, absolute: usize) {
        if absolute >= self.entries.len() || absolute == 0 {
            if absolute == 0 {
                self.current_index = 0;
            }
            return;
        }
        let entry = self.entries.remove(absolute);
        self.entries.insert(0, entry);
        self.current_index = 0;
    }

    /// Set the current index to a specific entry without reordering the queue
    /// (unlike promote_entry_by_abs which removes/inserts). Used by depth-first
    /// drain loops to process newly-queued entries in-place.
    pub fn set_current_entry(&mut self, absolute: usize) {
        if absolute < self.entries.len() {
            // `current_index`/`entry_index` are `usize`, so the index space is
            // not capped by a small integer type.
            self.current_index = absolute;
        }
    }

    /// Take the resolver out of the current entry (for use with game_state).
    pub fn take_resolver(&mut self) -> Option<Box<AbilityResolver>> {
        self.current_entry_mut().and_then(|e| e.resolver.take())
    }

    /// Put the resolver back into the current entry.
    pub fn set_resolver(&mut self, resolver: Box<AbilityResolver>) {
        if let Some(entry) = self.current_entry_mut() {
            entry.resolver = Some(resolver);
        }
    }

    /// Check if the current entry has a resolver (i.e. ability execution is in progress).
    pub fn has_resolver(&self) -> bool {
        self.current_entry()
            .and_then(|e| e.resolver.as_ref())
            .is_some()
    }

    /// Dump the current queue state as a multi-line string (for test debug).
    pub fn dump_state(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("state={:?}", self.state));
        s.push('\n');
        s.push_str(&format!("current_index={}", self.current_index));
        s.push('\n');
        s.push_str(&format!("entries={}", self.entries.len()));
        s.push('\n');
        for (pos, entry) in self.entries.iter().enumerate() {
            s.push_str(&format!(
                "  [pos={pos} ab#{}] card={} player={} completed={} cost_paid={} effect_started={} resolver={} optional_cost_result={:?} pending_actions={}\n",
                entry.ability_index,
                entry.card_no,
                entry.player_id,
                entry.completed,
                entry.cost.paid,
                entry.effect_started,
                entry.resolver.is_some(),
                entry.cost.optional_result,
                entry.pending_actions.len(),
            ));
        }
        s
    }
}

impl Default for AbilityQueue {
    fn default() -> Self {
        Self::new()
    }
}
