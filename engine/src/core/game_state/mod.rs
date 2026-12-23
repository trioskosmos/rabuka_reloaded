//! `GameState`: the whole mutable game, plus the operations on it.
//!
//! This file holds the state itself and the accessors. The `impl GameState`
//! blocks that DO something to it are split across three real submodules (they
//! were textual `include!()` splices once):
//!
//! - `modifiers` 窶・recalculating the derived modifier tables from cards.
//! - `abilities` 窶・playing cards, spending energy, resolving choices.
//! - `tracking` 窶・per-step bookkeeping (moves, reveals, baton touches).
//!
//! They are declared at the TOP of this file, not at the bottom: with three of
//! them split out, the declarations are the reader's index into a 1600-line
//! module, and burying them under the last `impl` block is what makes the
//! structure invisible.
mod abilities;
pub use abilities::event_bus::GameEvent;
mod conservation;
mod hygiene;
mod modifiers;
mod state_changes;
mod tracking;

use crate::ability::queue::AbilityQueue;
use crate::card::{CardDatabase, CardId};
use crate::core::constants::CountCast;
use crate::core::game_modifiers::GameModifiers;
use crate::player::{Player, PlayerId};
pub use self::state_changes::RecordedState;
use crate::zones::{MemberArea, ResolutionZone};
use crate::Arc;
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

/// Bound on plain-text rule log lines kept per state. Oldest lines are dropped
/// first so a long match cannot grow the buffer without limit.
///
/// The GBA is text-only and never renders a log-history screen, so it must not
/// accumulate a log buffer in RAM at all 窶・the log pushes would otherwise
/// reserve ~116KB just to hold strings that are never shown. Bounds are 0 there
/// (each push is immediately dropped). Other console targets keep a small
/// window; desktop keeps the full history.
#[cfg(feature = "gba")]
pub const LOG_BOUND_RULE: usize = 0;
#[cfg(all(feature = "compact_state", not(feature = "gba")))]
pub const LOG_BOUND_RULE: usize = 60;
#[cfg(not(feature = "compact_state"))]
pub const LOG_BOUND_RULE: usize = 500;
/// Bound on structured log entries kept per state. Oldest entries are dropped
/// first; the UI renders the newest window of game events.
#[cfg(feature = "gba")]
pub const LOG_BOUND_STRUCTURED: usize = 0;
#[cfg(all(feature = "compact_state", not(feature = "gba")))]
pub const LOG_BOUND_STRUCTURED: usize = 60;
#[cfg(not(feature = "compact_state"))]
pub const LOG_BOUND_STRUCTURED: usize = 500;

/// Tracking metadata for a single revealed card, kept in lockstep with the
/// `revealed_cards` / `revealed_cost_cards` id vectors. Consolidates the four
/// parallel `Vec` columns into one struct for better locality and fewer
/// allocator headers.
#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct RevealedCardMeta {
    pub source: Option<i16>,
    // No `source_name`: the card database is immutable and the source card's
    // name is a pure function of `source`, so the display layer resolves it
    // from the id. Storing it cost one `String` per reveal-with-source.
    pub is_private: bool,
    pub owner: Option<u8>,
    /// `Copy` enum over the closed set of reveal reasons — the old owned
    /// `String` cost one allocation per reveal. Serializes as the same plain
    /// lowercase string the wire format always carried.
    pub reveal_type: crate::core::types::RevealType,
}

pub use crate::types::{
    AbilityApplication, AbilityBonus, AbilityInvalidation, AbilityTrigger, Adjustment, Allocation,
    BladeSource, Breakdown, Duration, EffectEntry, GameResult, HeartSource, LiveCardResult,
    LogEntry, MemberContribution, MovementEvent, PerformanceSnapshot, Phase, ReplacementEffect,
    RevealType, ScoreLine, TemporaryEffect, TriggeredAbility, TurnPhase, YellCardResult,
};

#[derive(Debug, Clone)]
pub struct PermanentLoopProtocol {
    /// Only `choice` is ever read: the repetition count and state hash that
    /// gated its creation are used while building it and then discarded. The
    /// struct exists purely to hold the pending rules prompt.
    pub choice: crate::ability::types::Choice,
}

/// One heart a Live has handed to a member: (colour name, count).
pub type LiveOwnedHeart = (String, u8);
/// A member and the live-owned hearts it is currently holding.
pub type LiveOwnedHearts = (CardId, Vec<LiveOwnedHeart>);

/// choice (蟶ｸ譎ゅ後％縺ｮ繧ｫ繝ｼ繝峨ｒ繝励Ξ繧､縺吶ｋ髫帚ｦ繧ｳ繧ｹ繝医・貂帙ｋ縲・.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct PlayTimeCostPlay {
    pub card_id: i16,
    pub area: crate::zones::MemberArea,
    /// The baton-touch intent of the play that paused here.
    ///
    /// The resume path re-enters `handle_play_member_to_stage`, which recomputes
    /// the cost from scratch. Dropping this made the resumed play a plain
    /// (non-baton) deployment, so `PL!N-bp7-011-P` accepted its −2 while
    /// standing in for a cost-9 member and was charged 11 instead of 2 —
    /// "Could not pay 11 energy" out of a 6-energy board.
    pub use_baton_touch: Option<bool>,
    /// Double-baton area indices (`[area1, area2]`) of the paused play, if any.
    /// Lost on resume the play silently degraded to a single baton.
    pub card_indices: Option<Vec<usize>>,
}

/// A required-heart change printed on a 登場 ability whose effect is dated
/// 「相手のライブ開始時」 (`PL!S-bp5-010-N` / `PL!S-bp5-011-N`).
///
/// The debut evaluates the printed CONDITION now, but nothing touches the live
/// zone until that player's next live start. The 「1枚」 scope is resolved at
/// that later timing, against the zone AS IT EXISTS THEN — a live card set
/// after the debut is eligible.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct PendingOpponentLiveStartHeartMod {
    /// The player whose live start applies the modifier. Resolved from the
    /// print's 「相手」 relative to the acting player when the debut resolved.
    pub player_id: PlayerId,
    /// `Some(n)` = 「ライブカードn枚」, `None` = every live card.
    pub card_count: Option<u8>,
    pub value: u8,
    pub colors: Vec<String>,
    pub source_card_id: i16,
    pub effect_text: String,
}

/// One executed player decision, as recorded into [`GameState::action_history`].
///
/// This is the per-game event log the observation's history features are built
/// from (obs v2, schema v8): a stateless net could not represent "the opponent
/// baited last turn" or "they have passed twice" — the documented exploitable
/// weakness of PokéLLMon-class stateless policies. Recorded at the single
/// choke point [`crate::game_setup::execute_action`], so the collector, the
/// arena and the UI all see the same log.
///
/// `card` is the action's raw target card id; VISIBILITY filtering (what the
/// observer may see) happens at observation build time, not here — the log is
/// engine-internal and `serde(skip)`ped on the wire.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct HistoryEvent {
    pub turn: u8,
    /// 0 = player1 decided, 1 = player2 decided.
    pub seat: u8,
    /// `action_type_index` of the executed action (0..25), or
    /// `ACTION_TYPE_UNENCODED` (255) when the type is outside the encoded
    /// action set (Concede/DrawCard).
    pub action_type: u8,
    /// Target card id, or -1 when the action targets no card.
    pub card: i16,
}

/// Ring cap for [`GameState::action_history`]: 32 events is what the obs v2
/// history features consume (16 per seat), and a full game runs ~24 recorded
/// steps, so the cap is effectively "whole game" while still bounding memory.
pub const ACTION_HISTORY_CAP: usize = 64;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct GameState {
    // --- 8-byte aligned (Player, HashMap, HashSet, String, Vec, Arc, usize, Value) ---
    pub player1: Player,
    pub player2: Player,
    pub ability_queue: AbilityQueue,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub card_database: Arc<CardDatabase>,
    pub mods: GameModifiers,
    pub resolution_zone: ResolutionZone,
    /// Engine-internal loop-detection history. Skipped on the wire: the 3DS
    /// client never runs the engine and it only inflates every state transfer.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub game_state_history: Vec<u64>,
    pub rule_log: Vec<String>,
    /// Engine-internal structured log. Skipped on the wire: the client's game
    /// log overlay reads `rule_log`, not this.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub structured_log: Vec<LogEntry>,
    /// Always-on compact event trace for debugging (tests, support dumps).
    /// Records phase transitions, trigger firings and ability-queue outcomes
    /// as short strings. Capped ring: keeps the most recent
    /// [`DEBUG_TRACE_CAP`] entries. Skipped on the wire.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub debug_trace: Vec<String>,
    /// Per-decision event log for the observation's history features (obs v2,
    /// schema v8). See [`HistoryEvent`]. Capped ring: keeps the most recent
    /// [`ACTION_HISTORY_CAP`] entries. Skipped on the wire (the 3DS client
    /// never runs the net, and the log only inflates state transfers).
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub action_history: Vec<HistoryEvent>,
    /// Ability IDs played this turn (turn 1) 窶・CardId for zero-allocation tracking.
    pub turn1_abilities_played: SmallVec<[CardId; 8]>,
    /// Ability IDs played this turn (turn 2) 窶・CardId + count for limit tracking.
    pub turn2_abilities_played: SmallVec<[(CardId, u8); 8]>,
    /// Live-owned hearts per member 窶・CardId + (color, count) for display/UI.
    pub temporary_effects: SmallVec<[TemporaryEffect; 4]>,
    pub prohibition_effects: SmallVec<[String; 4]>,
    pub delayed_prohibition_effects: SmallVec<[String; 4]>,
    pub non_stackable_effects: SmallVec<[String; 16]>,
    // These two hold EITHER a player id OR a card-id string (see
    // modifiers.rs: a `cannot_activate_by_effect` pushes a player id, a
    // `cannot_activate` on self pushes a card id), so they stay `String` and
    // are discriminated by whether they parse as i16.
    pub cannot_activate_members: SmallVec<[String; 2]>,
    pub constant_cannot_activate_members: SmallVec<[String; 4]>,
    /// ver.1.09 PL!HS-bp8-005-*: card ids whose 常時 prints
    /// 「…いないかぎり、このカードをプレイできない」 and whose condition is
    /// currently met. Rebuilt from scratch by every `recalculate_constants`
    /// pass (the same lifecycle as `constant_cannot_activate_members`); read by
    /// play-action generation and by `handle_play_member_to_stage`.
    pub constant_cannot_play_members: SmallVec<[i16; 4]>,
    /// Player ids only.
    pub cannot_live_players: SmallVec<[PlayerId; 2]>,
    /// ver.1.09 rule 8.3.10: per-seat snapshot of whether the live card zone held
    /// a live card immediately BEFORE the ライブ開始時 abilities were processed.
    /// Rules 8.3.8/8.3.9 can remove the last live card (e.g. BP08 「ぶる～べりぃ♡
    /// とれいん」 returns itself to hand); when that happens the performance phase
    /// ends before the yell (8.3.11). A zone that was ALREADY empty is handled by
    /// 8.3.6's `empty_live_performance`, so only the true transition is recorded.
    pub live_start_had_live_cards: [bool; 2],
    /// (card_id, ability_index, turn) already enqueued by the live-start
    /// scan this live. The scan re-runs on phase-arm re-entry after a
    /// pending choice pauses processing mid-window; without this record
    /// a second scan enqueues duplicate entries (whose later skip
    /// completion can revert the first entry's grants). Turn-keyed, so
    /// stale entries are inert next turn. Engine-internal: skipped on
    /// the wire like the other bookkeeping fields.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub live_start_fired: Vec<(i16, usize, u8)>,
    /// Member cards that are immune to being put to WAIT by an OPPONENT's effect
    /// ("相手の効果によってはウェイトしない"), recorded as (member_id, owner_id) by
    /// the `cannot_wait_by_effect` restriction. Cleared at the end of the live.
    ///
    /// This holds the TRIGGERED registrations (a 登場/起動 restriction resolved by
    /// `effects/restriction.rs`). A 常時 version of the same protection is
    /// rebuilt on every `recalculate_constants` pass into
    /// [`Self::constant_wait_immune_members`], because a 常時 has to disappear
    /// again when its printed condition stops holding. Consult both through
    /// [`Self::is_wait_immune`].
    pub wait_immune_members: SmallVec<[(i16, String); 8]>,
    /// The 常時 half of the same protection (PL!HS-bp8-008-P 桂城 泉:
    /// 「自分のステージに「セラス 柳田 リリエンフェルト」がいるかぎり、この
    /// メンバーは、相手のカードの効果によってはウェイトしない」). Fully rebuilt by
    /// `recalculate_constants`, so the immunity vanishes the moment the printed
    /// condition stops holding. Kept separate from `wait_immune_members` so the
    /// rebuild cannot wipe a triggered registration that must survive the turn.
    pub constant_wait_immune_members: SmallVec<[(i16, String); 8]>,
    pub turn_limited_abilities_used: HashMap<(i16, usize, u8), u8>,
    pub mulligan_selected_indices: SmallVec<[u8; 6]>,
    pub live_card_selected_indices: SmallVec<[u8; 3]>,
    /// Auto-ability trigger counts per ability 窶・CardId for zero-allocation.
    pub auto_ability_trigger_counts: SmallVec<[(CardId, u8); 8]>,
    /// Turn-limit usage per ability 窶・CardId for zero-allocation.
    pub areas_placed_this_turn: SmallVec<[String; 8]>,
    pub cards_appeared_this_turn: SmallVec<[i16; 8]>,
    /// Members that were in WAIT and were ACTIVATED earlier in this turn.
    ///
    /// 縲後％縺ｮ繧ｿ繝ｼ繝ｳ荳ｭ縺ｫ閾ｪ蛻・・縲珊縲上・繧ｫ繝ｼ繝峨・蜉ｹ譫懊↓繧医▲縺ｦ繧ｦ繧ｧ繧､繝育憾諷九°繧峨い繧ｯ繝・ぅ繝悶↓
    /// 縺励※縺・◆繝｡繝ｳ繝舌・縲・(PL!-pb2-010-P・・鬮伜揩遨ゆｹ・棡, PL!-pb2-040-L Love marginal).
    /// The clause is neither "members in wait" nor "members in play" 窶・it is a
    /// per-turn history, and the engine had no such record, which is why both cards
    /// parsed into a `state: "wait"` per-unit count that could never be right.
    pub cards_activated_this_turn: SmallVec<[i16; 8]>,
    /// Members that paid the COST of one of their OWN abilities earlier this turn.
    ///
    /// 縲後％縺ｮ繝｡繝ｳ繝舌・縺後∬・蛻・・繧ｫ繝ｼ繝峨・閭ｽ蜉帙・繧ｳ繧ｹ繝医ｒ謾ｯ謇輔≧縺溘ａ縲・窶・PL!-pb2-021-N 蜊励％縺ｨ繧・
    /// Same shape of clause as the field above: a per-turn history, not a state filter. The
    /// parser had nowhere to put an EVENT, so it fell through to `comparison_condition` with
    /// `comparison_type: "cost"` and NO operator. `compare_counts` reads a missing operator
    /// as ">=" (`ability/util.rs`), and with no bound to compare against that is
    /// `cost >= 0` 窶・a tautology. Her 閾ｪ蜍・therefore fired EVERY turn, granting a blade for
    /// free, and the enclosing `or_condition` was satisfied no matter what happened.
    pub cards_paid_cost_this_turn: SmallVec<[i16; 8]>,
    pub card_appearance_source: SmallVec<[(i16, String); 4]>,
    pub cards_moved_this_turn: SmallVec<[i16; 16]>,
    pub gained_abilities: HashMap<i16, Vec<String>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_gained_abilities: HashMap<i16, Vec<String>>,
    /// Full Ability structs dynamically added to cards via gain_ability.
    /// These are scanned by the trigger pipeline alongside original card abilities.
    /// `Arc`-wrapped: readers borrow or bump the refcount — the old
    /// `Vec<Ability>` made every activation of a gained ability deep-clone
    /// the struct out of the map (§4.4b).
    pub gained_card_abilities: HashMap<i16, Vec<crate::Arc<crate::card::Ability>>>,
    /// Granting card id for each entry in gained_card_abilities (index-aligned
    /// per target card). Lets display/UI attribute a gained ability to the card
    /// that granted it.
    pub gained_ability_sources: HashMap<i16, Vec<i16>>,
    /// Gained effects that couldn't be evaluated at constant time (e.g. because
    /// they depend on revealed_cards from the yell).  Stored as `(card_id, effect)`
    /// and evaluated during `execute_live_victory_determination` when the yell
    /// results are available.
    pub delayed_gained_effects: SmallVec<[(i16, crate::card::AbilityEffect); 2]>,
    /// Scratch buffers for recalculate_constants 窶・reused across calls to avoid
    /// allocating 7+ HashMaps/Vecs on every state change. Swapped out via
    /// `core::mem::take` at the start of each call and swapped back at the end.
    /// All skipped on the wire: transient engine-internal buffers.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_exp_blade: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_exp_score: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_exp_heart: HashMap<i16, HashMap<String, i16>>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_entry_positions: HashMap<i16, Option<u8>>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_constant_effect_ids: Vec<(i16, usize)>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub scratch_constant_hand_ids: Vec<(i16, usize)>,
    /// Abilities resolved within the CURRENT resolution chain, for the runaway-loop guard
    /// in process_current_ability. Was a process-global static that nothing reset,
    /// which made it a cumulative budget rather than a per-chain one -- see that function.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub pca_calls_in_chain: u32,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_invalidations: SmallVec<[AbilityInvalidation; 4]>,
    pub replacement_effects: SmallVec<[ReplacementEffect; 2]>,
    pub constant_ability_statuses: SmallVec<[crate::types::ConstantAbilityStatus; 6]>,
    pub revealed_cards: SmallVec<[i16; 8]>,
    pub revealed_card_meta: SmallVec<[RevealedCardMeta; 8]>,
    pub revealed_cost_cards: SmallVec<[i16; 8]>,
    pub revealed_cost_card_meta: SmallVec<[RevealedCardMeta; 8]>,
    pub player1_cheer_revealed_cards: SmallVec<[i16; 8]>,
    pub player2_cheer_revealed_cards: SmallVec<[i16; 8]>,
    /// Cards revealed by the initial yell (saved before re-yell overwrites them).
    pub initial_yell_revealed_cards: SmallVec<[i16; 8]>,
    /// Owner seat per `initial_yell_revealed_cards` index (E9), parallel to it.
    pub initial_yell_revealed_card_owners: SmallVec<[Option<u8>; 8]>,
    /// Cards revealed by a re-yell (set after perform_yell draws new cards).
    pub re_yell_revealed_cards: SmallVec<[i16; 8]>,
    /// Owner seat per `re_yell_revealed_cards` index (E9), parallel to it.
    pub re_yell_revealed_card_owners: SmallVec<[Option<u8>; 8]>,
    /// Pending play-time cost-reduction resume state (蟶ｸ譎ゅ後％縺ｮ繧ｫ繝ｼ繝峨ｒ繝励Ξ繧､縺吶ｋ髫・    /// 窶ｦ繧ｳ繧ｹ繝医・貂帙ｋ縲・. Set when a play action offers the optional reduction choice;
    /// consumed on the re-entered play action after the choice is answered.
    pub play_time_cost_play: Option<PlayTimeCostPlay>,
    /// Whether the player accepted the play-time cost reduction choice.
    pub play_time_cost_reduction_accepted: Option<bool>,
    /// The stage SLOTS the player picked to PAY a play-time cost reduction,
    /// when the payment is a selection (「自分のステージにいる…のメンバーを2人
    /// ウェイトにする」). Slot indices, because that is what a `zone: "stage"`
    /// `SelectCard` answer carries. `None` while the pick is outstanding;
    /// consumed on the re-entered play action.
    pub play_time_cost_selection: Option<Vec<usize>>,
    pub looked_at_cards: SmallVec<[i16; 8]>,
    pub ability_applications: SmallVec<[crate::types::AbilityApplication; 4]>,
    /// Abilities that reached their condition gate during a
    /// performance window (see `types::ConsideredAbility`).
    /// Split by performer at each snapshot build, mirroring
    /// `ability_applications`; the remainder is cleared at
    /// the turn rollover.
    pub considered_abilities: SmallVec<[crate::types::ConsideredAbility; 4]>,
    /// The recently-moved batch (typed). This is the ONLY stored form:
    /// the id list readers used to consult is derived from these entries
    /// by `recently_moved_cards()` (E1 field deletion — the shadow
    /// `Option<SmallVec<i16>>` field is gone; writers always kept the
    /// two in lockstep). Watchers read THIS: a batch entry carries the
    /// owner and destination, so a 「自分のカードが…控え室に置かれるたび」
    /// condition never infers either from where the card sits now.
    ///
    /// `None` while no batch is open. Entries whose owner could not be
    /// determined (the card was in no zone when recorded) carry
    /// `owner_seat: None` and are treated as "unknown", never as "someone
    /// else's".
    pub(crate) recently_moved_typed: Option<SmallVec<[crate::types::MovedCard; 4]>>,
    /// Cards in each seat's hand that the OPPONENT watched arrive from a
    /// public zone (waitroom/stage/success/revealed-pool → hand), recorded
    /// at the movement choke point (`push_movement_event`) and removed when
    /// the card leaves the hand. Indexed by HAND OWNER seat: player `me`'s
    /// legal read is seat `1-me`'s list. Deck→hand entries are never
    /// recorded (private draws/looks). Consumed by bot belief
    /// (`opponent_known_hand_live_numbers`): a card publicly recovered to
    /// hand keeps its identity known instead of dissolving back into the
    /// hidden pool the moment it crosses the hand boundary.
    pub(crate) publicly_seen_hand_cards: [SmallVec<[i16; 4]>; 2],
    pub recently_appeared_cards: SmallVec<[i16; 4]>,
    pub recently_moved_from_zone: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub deck_emptied_by_effect: Option<String>,
    /// Explicit per-batch event log of stage-area-to-stage-area position changes.
    /// Each entry records the moved card, old/new position, and cause info.
    /// Replaces the fragile snapshot-based detection with direct event tracking.
    /// Cleared at the end of each ability batch process (after post-loop TAS scan
    /// in process_player_abilities), NOT in clear_effect_tracking.
    pub position_change_events: SmallVec<[crate::types::PositionChangeEvent; 2]>,

    /// C5: start index of the current batch window into `turn_movements`
    /// (cards moved in the current cost/effect batch). The batch itself is
    /// derived via `batch_movements()` — previously a second Vec cloned
    /// per movement. Serde-skipped: the window re-derives from the log.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub batch_start: usize,
    /// Turn-level stage→stage movements are DERIVED from `turn_movements`
    /// via [`GameState::turn_area_movements`] / `is_turn_area_move` (E1 field
    /// deletion: it was a strict subset view — every entry was also pushed
    /// to `turn_movements`, and both turned over in the same function).
    /// Turn-level record of ALL zone-to-zone movements.
    /// Accumulated across the entire turn (not cleared between ability batches).
    /// Used by movement conditions with source+destination zones
    /// (e.g. "member card went from live_card_zone to discard this turn").
    pub turn_movements: SmallVec<[MovementEvent; 8]>,
    /// Counter for assigning unique timestamps to MovementEvents within a turn.
    pub movement_event_counter: u16,
    /// After a change_state effect executes, records what actually changed:
    /// (card_id, from_state, to_state, cause_player_id, cause_card_id). The
    /// cause player is the owner of the activating card (falling back to the
    /// queue entry player), "" when unknown; the cause card is the activating
    /// card itself (-1 when unknown), which scopes the cause by GROUP (e.g.
    /// PL!-pb2-015 西木野真姫 must fire only for a BiBi card's effect).
    /// Needed for 自分のカードの効果 scoping (e.g. Maki pb1-015 ab#1 must
    /// ignore opponent-caused waits). Cleared after post-resolution TAS scan.
    pub recently_state_changed: SmallVec<[(i16, RecordedState, RecordedState, PlayerId, i16); 2]>,
    /// Turn-scoped state-change log WITH source attribution:
    /// (source activating card, target card, from_state, to_state).
    /// Unlike `recently_state_changed` this survives intermediate ability
    /// processing and is only cleared at the turn boundary, so 繝ｩ繧､繝夜幕蟋区凾
    /// conditions can look back across the whole turn 窶・e.g.
    /// 縲後％縺ｮ繧ｿ繝ｼ繝ｳ縲∬・蛻・・縲手匯繝ｶ蜥ｲ縲上・繧ｫ繝ｼ繝峨・蜉ｹ譫懊↓繧医▲縺ｦ繧ｦ繧ｧ繧､繝育憾諷九・
    /// 閾ｪ蛻・・繧ｨ繝阪Ν繧ｮ繝ｼ繧偵い繧ｯ繝・ぅ繝悶↓縺励※縺・◆蝣ｴ蜷医・PL!N-pb1-037-L Q203).
    pub turn_state_changes: Vec<(i16, i16, RecordedState, RecordedState)>,
    pub last_vacated_stage_area: Option<u8>,
    // --- 4-byte aligned (u8, Option<i32>) ---
    pub turn_number: u8,
    pub player1_cheer_blade_heart_count: u8,
    pub player2_cheer_blade_heart_count: u8,
    pub cheer_checks_required: u8,
    /// Blade count of the current live, set when the first cheer check runs.
    /// `None` between lives. The required count is derived from this base
    /// plus `yell_count_modifiers` 窶・never mutated directly by effects.
    pub cheer_check_base: Option<u8>,
    /// All modify_yell_count effects as (player_slot 1|2, delta). LiveEnd-
    /// scoped: cleared together with the base when a live-scoped effect
    /// expires. Derived total = max(0, base + ﾎ｣ deltas for the player).
    pub yell_count_modifiers: SmallVec<[(u8, i32); 4]>,
    pub cheer_checks_done: u8,
    pub baton_touch_count_p1: u8,
    pub baton_touch_count_p2: u8,
    pub baton_touch_arriving_card_ids: SmallVec<[i16; 2]>,
    /// Turn-scoped per-arrival baton records: (arriving card, replaced
    /// members displaced by THAT arrival). Multi-member gates
    /// (「メンバー2人からバトンタッチして登場」) read the record for the
    /// activating card instead of the singular last-replaced field,
    /// which cannot tell a mixed touch from a clean one.
    pub baton_touch_arrivals: Vec<(i16, SmallVec<[i16; 2]>)>,
    pub last_state_change_wait_to_active_count: u8,
    /// Members put to wait by the cost currently being paid, in payment order.
    /// Cleared at the start of each cost payment. Two consumers:
    /// - `.last()` 窶・Q266 dynamic blade-limit reference member.
    /// - `.len()` 窶・縲後％繧後↓繧医ｊ窶ｦ繧ｦ繧ｧ繧､繝育憾諷九↓縺励◆繝｡繝ｳ繝舌・1莠ｺ縺ｫ縺､縺阪・draws,
    ///   which must count only members newly waited BY THIS COST, not
    ///   members that were already waited beforehand.
    pub last_cost_waited_members: Vec<i16>,
    pub player1_rps_choice: Option<u8>,
    pub player2_rps_choice: Option<u8>,
    pub baton_touch_replaced_member_cost: Option<u8>,
    pub baton_touch_replaced_member_id: Option<i16>,
    pub baton_touch_arriving_card_id: Option<i16>,
    /// Energy actually charged by the most recent PlayMemberToStage, i.e. after
    /// the baton-touch discount and after any play-time cost reduction the
    /// player accepted at the mid-play prompt. `None` for every other action.
    ///
    /// The generated action's `final_cost` is only the price AT OFFER TIME: a
    /// play that pauses for 「このカードのプレイ時コスト軽減を使用しますか？」
    /// resumes and re-prices, so comparing energy spent against `final_cost`
    /// cannot tell a discount from an energy activation. The arena audit reads
    /// this field so the charged amount is recorded explicitly.
    pub last_play_cost_paid: Option<u8>,
    /// Set during the performance phase after a yell actually occurs
    /// (total_blade > 0 after modifiers). Checked by on_yell abilities.
    pub yell_occurred: bool,
    /// Set by execute_re_yell when a card's ability triggers a re-yell.
    /// The phase code checks this to re-compute yell data for live success.
    pub re_yell_occurred: bool,
    /// Stashed by execute_perform_yell: rebuilt yell tallies for the re-yelled
    /// cards, applied by the performance phase before its success check.
    /// Necessary because re-yell abilities can pause on a player choice AFTER
    /// the phase has already computed its original yell data.
    pub pending_reyell_rebuild: Option<crate::types::PendingReyellRebuild>,
    /// Suspended performance-phase state when Rule 8.3.14 yell auto-abilities
    /// pause on a player choice (re-yell discard, additional yell discard, etc.).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_performance: Option<Box<crate::types::PendingPerformance>>,
    /// 登場 heart increases dated 「相手のライブ開始時」. The condition is
    /// checked at debut; the modifier is applied at the named player's next
    /// live start, so the 「1枚」 scope sees the live zone at that moment.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_opponent_live_start_heart_mods:
        SmallVec<[PendingOpponentLiveStartHeartMod; 2]>,

    // --- 2-byte aligned (i16, Option<i16>) ---
    pub activating_card: Option<i16>,
    pub activating_ability_index: Option<usize>,
    /// Key of the most recently completed auto ability, used by the re-scan
    /// to prevent re-enqueueing the exact same ability while still allowing
    /// other abilities on the same card (e.g. each_time) to fire.
    /// Encoded as `(card_id as u8) << 16 | ability_index as u8`.
    pub just_completed_ability_key: Option<u32>,
    /// Movement batch the just-completed ability resolved on. The re-scan
    /// guard skips ONLY scans of this same batch (stale re-scans) 窶・a fresh
    /// batch (different moved cards, or any movement after an empty batch)
    /// may re-fire the ability, which turn2+ budgets require. Empty means
    /// "unknown batch": guard as before (skip on key match).
    pub just_completed_moved: SmallVec<[i16; 4]>,
    /// Batch-scoped set of ability IDs already enqueued during the current movement batch.
    /// Prevents each_time/movement abilities from being re-enqueued across multiple
    /// post-resolution TAS scans within the same batch. Cleared at post-loop batch scan.
    /// Each entry is `(card_id as u32) << 16 | ability_index as u32`.
    pub this_batch_triggered_ability_ids: SmallVec<[u32; 16]>,
    /// Typed event bus queue for event-driven `自動` triggers (see `docs/JIDOU_EVENT_BUS.md`).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_events: SmallVec<[abilities::event_bus::GameEvent; 8]>,
    /// Cutoff index for depth-first each_time drain. Entries enqueued at >= this index
    /// are newly-triggered (each_time watchers) and must be force-resolved before
    /// stale entries are offered to the player. Set by process_player_abilities and
    /// resume_queue_with_choice before calling process_current_ability.
    pub depth_first_cutoff: Option<u16>,
    // --- 1-byte aligned (bool, enum) ---
    pub rps_winner: Option<u8>,
    pub current_turn_phase: TurnPhase,
    pub current_phase: Phase,
    pub game_result: GameResult,
    pub cheer_check_completed: bool,
    pub baton_touch_zero_cost: bool,
    pub position_change_occurred_this_turn: bool,
    pub opponent_live_success_this_turn: bool,
    pub opponent_live_no_excess_heart_this_turn: bool,
    pub self_no_excess_heart_this_turn: bool,
    /// Per-seat live results (rules Q36: 繝ｩ繧､繝匁・蜉滓凾 resolves at victory
    /// determination, when BOTH performances are known). The legacy
    /// opponent_*/self_* fields above are attacker-order-relative; these are
    /// seat-relative so 縲檎嶌謇九′繝ｩ繧､繝悶ｒ謌仙粥縺輔○縺ｦ縺・◆蝣ｴ蜷医・can be evaluated
    /// from the activating card's OWNER (a P2-owned card's opponent is P1).
    pub p1_live_success_this_turn: bool,
    pub p1_live_success_no_excess: bool,
    pub p2_live_success_this_turn: bool,
    pub p2_live_success_no_excess: bool,
    pub opponent_live_surplus_count: u8,
    pub self_live_surplus_count: u8,
    pub formation_change_occurred_this_turn: bool,
    pub game_ended: bool,
    pub loop_detected: bool,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub pending_loop_protocol: Option<PermanentLoopProtocol>,
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub loop_last_action: Option<crate::game_setup::ActionType>,
    pub live_success_triggered_this_turn: bool,
    pub live_success_p2_fired: bool,
    pub live_success_p1_fired: bool,
    /// Which side's live-success scan is currently claiming fires (0 = p1,
    /// 1 = p2). Set by `resolve_live_success_extras` right before each
    /// `trigger_live_success_abilities` call so per-event claims
    /// (`live_success_fired_keys`) can be keyed to the right event.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub live_success_claim_side: u8,
    /// `(ability num_key, claim_side)` pairs already fired this turn. A
    /// ライブ成功時 watcher must enqueue at most once per live-success
    /// event; without this ledger the event-bus dispatch re-enqueued the
    /// same watcher on every subsequent movement batch (the turn-wide
    /// `live_success_triggered_this_turn` flag keeps `WatchMask::LIVE_SUCCESS`
    /// active all turn), producing the audit_1D6A4Q formation-change loop.
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub live_success_fired_keys: Vec<(u32, u8)>,
    pub live_success_p1_extra: u8,
    pub live_success_p2_extra: u8,
    pub live_surplus_ready_this_turn: bool,
    pub performance_snapshots: Vec<PerformanceSnapshot>,
    /// Trace from the last ability resolution (for debugging).
    pub last_ability_trace: Option<crate::ability::types::AbilityTraceNode>,
    /// Card ID being replaced by a success zone replacement effect (e.g. 骭ｯ隕咾ROSSROADS).
    /// Q301 — the card being replaced was revealed from HAND (e.g. 西木野真姫's
    /// 登場), so on an accepted success-zone replacement it returns concealed to
    /// hand rather than going to the waitroom.
    pub pending_success_replacement_return_to_hand: bool,
    pub pending_success_replacement_card_id: Option<i16>,
    /// Player ID of the player making the success zone replacement choice.
    pub pending_success_replacement_player_id: Option<String>,
    /// Transient: set by web_server for PVP RPS routing so the action handler
    /// knows which player sent the request (0=P1, 1=P2).
    pub pending_rps_player_id: Option<u8>,
}

impl GameState {
    /// Record that the ability currently resolving had its cost PAID, by the card that owns
    /// it. This is the writer behind `cards_paid_cost_this_turn`.
    ///
    /// 「このメンバーが、自分のカードの能力のコストを支払うため」 (PL!-pb2-021-N 南ことり) is
    /// scoped to the PAYER, and the payer is the entry's own card — a 自動 or 起動 on a member,
    /// paid for by that member's own ability. A set, not a tally: the clause is 「paid at least
    /// once this turn」, so two payments must not read as two cards.
    ///
    /// Called from the cost-payment paths only. A DECLINED optional cost also sets `cost_paid`
    /// (the cost phase is over either way) but must not record a payment, so callers invoke
    /// this alongside `optional_cost_result = Some(true)` and never on a `Some(false)` skip
    /// branch.
    pub fn record_cost_paid(&mut self) {
        if let Some(cid) = self
            .ability_queue
            .current_entry()
            .and_then(|e| e.card_id)
        {
            if !self.cards_paid_cost_this_turn.contains(&cid) {
                self.cards_paid_cost_this_turn.push(cid);
            }
        }
    }

    pub fn concede(&mut self, player_id: u8) -> Result<(), String> {
        if player_id > 1 {
            return Err("Invalid player seat".to_string());
        }
        self.reject_if_ended()?;
        let opponent_is_first = if player_id == 0 {
            !self.player1.is_first_attacker
        } else {
            self.player1.is_first_attacker
        };
        self.game_result = if opponent_is_first {
            GameResult::FirstAttackerWins
        } else {
            GameResult::SecondAttackerWins
        };
        self.game_ended = true;
        self.ability_queue.clear();
        self.pending_success_replacement_return_to_hand = false;
        self.pending_success_replacement_card_id = None;
        self.pending_success_replacement_player_id = None;
        Ok(())
    }

    pub fn concede_both(&mut self) -> Result<(), String> {
        self.reject_if_ended()?;
        self.game_result = GameResult::Draw;
        self.game_ended = true;
        self.ability_queue.clear();
        self.pending_success_replacement_return_to_hand = false;
        self.pending_success_replacement_card_id = None;
        self.pending_success_replacement_player_id = None;
        Ok(())
    }

    fn reject_if_ended(&self) -> Result<(), String> {
        if self.game_ended || self.game_result != GameResult::Ongoing {
            Err("Game has already ended".to_string())
        } else {
            Ok(())
        }
    }

    /// Whether the opponent (the player at index `1 - my_player_idx`) has
    /// performed their live this turn. Used to decide when the opponent's live
    /// zone / need-hearts may be revealed to the local player.
    pub fn opponent_has_performed(&self, my_player_idx: usize) -> bool {
        let opp_idx = 1 - my_player_idx;
        let opp_first = if opp_idx == 0 {
            self.player1.is_first_attacker
        } else {
            self.player2.is_first_attacker
        };
        matches!(
            self.current_phase,
            Phase::SecondAttackerPerformance | Phase::LiveVictoryDetermination
        ) || (matches!(self.current_phase, Phase::FirstAttackerPerformance) && opp_first)
    }

    /// Check if the given player (0=P1, 1=P2) can act right now.
    /// Accounts for pending choices (including SelectAutoAbility/SelectLiveSuccess),
    /// phase-specific rules, and active player checks.
    /// Whether the game is in its first round.
    ///
    /// DERIVED, not stored. This used to be a `bool` field initialised `true`
    /// at construction and never written again, so it was permanently `true`
    /// for the whole game 窶・a condition reading it could never be false, and
    /// the web UI's "Is First Turn" row showed `true` on every turn.
    ///
    /// Nothing broke only because the `first_turn` spelling is unreachable:
    /// the parser emits turn-scoped gates as `turn_number: N`, which is
    /// checked properly in `evaluate_temporal_condition`. Had a card been
    /// written as `temporal: "first_turn"`, its condition would have been
    /// permanently true.
    ///
    /// Kept as a method so the "is it round 1" question has exactly one
    /// answer, derived from the same counter everything else uses.
    #[inline]
    pub fn is_first_turn(&self) -> bool {
        self.turn_number == 1
    }

    pub fn can_player_act(&self, player_id: i32) -> bool {
        use crate::ability::types::Choice;
        let pid_str = || if player_id == 0 { "p1" } else { "p2" };
        if self.has_pending_choice() {
            // Authoritative: the ability queue stamps who must answer.
            // This is the single source of truth for pending-choice routing
            // and is the fix that previously lived ad-hoc in the web server
            // and 3DS input handler. Keeping it here makes every offline
            // target (DC wasm, 3DS, GBA) share the same contract without
            // per-platform re-routing.
            if let Some(cpid) = self.get_pending_choice_player_id() {
                let norm = match cpid.as_str() {
                    "player1" => "p1",
                    "player2" => "p2",
                    other => other,
                };
                return norm == pid_str();
            }
            // Fallback when the queue entry hasn't been stamped yet (older
            // abilities / tests that construct Choice directly). Prefer the
            // Choice's embedded picker/target over phase-based guessing.
            if let Some(choice) = self.get_pending_choice() {
                match choice {
                    Choice::SelectAutoAbility {
                        player_id: cpid, ..
                    }
                    | Choice::SelectLiveSuccess {
                        player_id: cpid, ..
                    } => {
                        return *cpid == pid_str();
                    }
                    Choice::SelectCard {
                        target_player_id: Some(cpid),
                        ..
                    }
                    | Choice::SelectCard {
                        picker: Some(cpid), ..
                    } => {
                        let norm = match cpid.as_str() {
                            "player1" => "p1",
                            "player2" => "p2",
                            other => other,
                        };
                        return norm == pid_str();
                    }
                    _ => {}
                }
            }
        }
        match self.current_phase {
            Phase::RockPaperScissors => {
                if player_id == 0 {
                    self.player1_rps_choice.is_none()
                } else {
                    self.player2_rps_choice.is_none()
                }
            }
            Phase::ChooseFirstAttacker => {
                let winner_idx = self.rps_winner;
                winner_idx == Some(if player_id == 0 { 1 } else { 2 })
            }
            Phase::MulliganFirstAttacker
            | Phase::LiveCardSetFirstAttacker
            | Phase::FirstAttackerPerformance => {
                (self.player1.is_first_attacker && player_id == 0)
                    || (!self.player1.is_first_attacker && player_id == 1)
            }
            Phase::MulliganSecondAttacker
            | Phase::LiveCardSetSecondAttacker
            | Phase::SecondAttackerPerformance => {
                (self.player1.is_first_attacker && player_id == 1)
                    || (!self.player1.is_first_attacker && player_id == 0)
            }
            _ => {
                let active = self.active_player();
                (active.id == self.player1.id) == (player_id == 0)
            }
        }
    }

    pub fn phase_invariant(&self) -> bool {
        if matches!(
            self.current_phase,
            Phase::RockPaperScissors
                | Phase::ChooseFirstAttacker
                | Phase::MulliganFirstAttacker
                | Phase::MulliganSecondAttacker
        ) {
            return true;
        }
        match self.current_turn_phase {
            TurnPhase::FirstAttackerNormal | TurnPhase::SecondAttackerNormal => {
                matches!(
                    self.current_phase,
                    Phase::Active | Phase::Energy | Phase::Draw | Phase::Main
                )
            }
            TurnPhase::Live => self.current_phase.is_live_phase(),
        }
    }

    pub fn new(player1: Player, player2: Player, card_database: Arc<CardDatabase>) -> Self {
        let state = GameState {
            player1,
            player2,
            ability_queue: AbilityQueue::new(),
            card_database,
            mods: GameModifiers::new(),
            resolution_zone: ResolutionZone::new(),
            game_state_history: Vec::new(),
            rule_log: Vec::new(),
            structured_log: Vec::new(),
            debug_trace: Vec::new(),
            action_history: Vec::new(),
            turn1_abilities_played: SmallVec::new(),
            turn2_abilities_played: SmallVec::new(),
            temporary_effects: SmallVec::new(),
            prohibition_effects: SmallVec::new(),
            delayed_prohibition_effects: SmallVec::new(),
            non_stackable_effects: SmallVec::new(),
            cannot_activate_members: SmallVec::new(),
            constant_cannot_activate_members: SmallVec::new(),
            constant_cannot_play_members: SmallVec::new(),
            cannot_live_players: SmallVec::new(),
            live_start_had_live_cards: [false; 2],
            live_start_fired: Vec::new(),
    wait_immune_members: SmallVec::new(),
    constant_wait_immune_members: SmallVec::new(),
            turn_limited_abilities_used: HashMap::default(),
            mulligan_selected_indices: SmallVec::new(),
            live_card_selected_indices: SmallVec::new(),
            auto_ability_trigger_counts: SmallVec::new(),
            areas_placed_this_turn: SmallVec::new(),
            cards_appeared_this_turn: SmallVec::new(),
        cards_activated_this_turn: SmallVec::new(),
        cards_paid_cost_this_turn: SmallVec::new(),
            card_appearance_source: SmallVec::new(),
            cards_moved_this_turn: SmallVec::new(),
            gained_abilities: HashMap::default(),
            constant_gained_abilities: HashMap::default(),
            gained_card_abilities: HashMap::default(),
            gained_ability_sources: HashMap::default(),
            delayed_gained_effects: SmallVec::new(),
            scratch_exp_blade: HashMap::default(),
            scratch_exp_score: HashMap::default(),
            scratch_exp_heart: HashMap::default(),
            scratch_entry_positions: HashMap::default(),
            scratch_constant_effect_ids: Vec::new(),
            scratch_constant_hand_ids: Vec::new(),
        pca_calls_in_chain: 0,
        // 常時 actually in play.
            ability_invalidations: SmallVec::new(),
             replacement_effects: SmallVec::new(),

            constant_ability_statuses: SmallVec::new(),
            revealed_cards: SmallVec::new(),
            revealed_card_meta: SmallVec::new(),
            revealed_cost_cards: SmallVec::new(),
            revealed_cost_card_meta: SmallVec::new(),
            player1_cheer_revealed_cards: SmallVec::new(),
            player2_cheer_revealed_cards: SmallVec::new(),
            initial_yell_revealed_cards: SmallVec::new(),
            initial_yell_revealed_card_owners: SmallVec::new(),
            re_yell_revealed_cards: SmallVec::new(),
            re_yell_revealed_card_owners: SmallVec::new(),
            play_time_cost_play: None,
            play_time_cost_reduction_accepted: None,
            play_time_cost_selection: None,
            looked_at_cards: SmallVec::new(),
             ability_applications: SmallVec::new(),
             considered_abilities: SmallVec::new(),
             recently_moved_typed: None,
             publicly_seen_hand_cards: Default::default(),
             recently_appeared_cards: SmallVec::new(),
             recently_moved_from_zone: None,
             deck_emptied_by_effect: None,
             position_change_events: SmallVec::new(),
             batch_start: 0,

            turn_movements: SmallVec::new(),
            movement_event_counter: 0,
            recently_state_changed: SmallVec::new(),
            turn_state_changes: Vec::new(),
            last_vacated_stage_area: None,
            // 4-byte aligned
            turn_number: 1,
            player1_cheer_blade_heart_count: 0,
            player2_cheer_blade_heart_count: 0,
            cheer_checks_required: 0,
            cheer_check_base: None,
            yell_count_modifiers: SmallVec::new(),
            cheer_checks_done: 0,
            baton_touch_count_p1: 0,
            baton_touch_count_p2: 0,
            baton_touch_arriving_card_ids: SmallVec::new(),
            baton_touch_arrivals: Vec::new(),
            last_state_change_wait_to_active_count: 0,
        last_cost_waited_members: Vec::new(),
            player1_rps_choice: None,
            player2_rps_choice: None,
            baton_touch_replaced_member_cost: None,
            baton_touch_replaced_member_id: None,
            baton_touch_arriving_card_id: None,
            last_play_cost_paid: None,
            yell_occurred: false,
            re_yell_occurred: false,
            pending_reyell_rebuild: None,
            pending_performance: None,
            pending_opponent_live_start_heart_mods: SmallVec::new(),
            // 2-byte aligned
            activating_card: None,
            activating_ability_index: None,
            just_completed_ability_key: None,
            just_completed_moved: SmallVec::new(),
            this_batch_triggered_ability_ids: SmallVec::new(),
            pending_events: SmallVec::new(),
            depth_first_cutoff: None,
            // 1-byte aligned
            rps_winner: None,
            current_turn_phase: TurnPhase::FirstAttackerNormal,
            current_phase: Phase::Active,
            game_result: GameResult::Ongoing,
            cheer_check_completed: false,
            baton_touch_zero_cost: false,
            position_change_occurred_this_turn: false,
            opponent_live_success_this_turn: false,
            opponent_live_no_excess_heart_this_turn: false,
            self_no_excess_heart_this_turn: false,
            p1_live_success_this_turn: false,
            p1_live_success_no_excess: false,
            p2_live_success_this_turn: false,
            p2_live_success_no_excess: false,
            opponent_live_surplus_count: 0,
            self_live_surplus_count: 0,
            formation_change_occurred_this_turn: false,
            game_ended: false,
            loop_detected: false,
            pending_loop_protocol: None,
            loop_last_action: None,
            live_success_triggered_this_turn: false,
            live_success_p2_fired: false,
            live_success_p1_fired: false,
            live_success_claim_side: 0,
            live_success_fired_keys: Vec::new(),
            live_success_p1_extra: 0,
            live_success_p2_extra: 0,
            live_surplus_ready_this_turn: false,
            performance_snapshots: Vec::new(),
            last_ability_trace: None,
            pending_success_replacement_return_to_hand: false,
            pending_success_replacement_card_id: None,
            pending_success_replacement_player_id: None,
            pending_rps_player_id: None,
        };
        debug_assert!(
            state.phase_invariant(),
            "GameState phase invariant violated after creation"
        );
        state
    }

    pub fn active_player(&self) -> &Player {
        match self.current_phase {
            Phase::MulliganFirstAttacker | Phase::LiveCardSetFirstAttacker => self.first_attacker(),
            Phase::MulliganSecondAttacker | Phase::LiveCardSetSecondAttacker => {
                self.second_attacker()
            }
            Phase::FirstAttackerPerformance | Phase::LiveVictoryDetermination => {
                self.first_attacker()
            }
            Phase::SecondAttackerPerformance => self.second_attacker(),
            _ => match self.current_turn_phase {
                TurnPhase::FirstAttackerNormal => self.first_attacker(),
                TurnPhase::SecondAttackerNormal => self.second_attacker(),
                TurnPhase::Live => self.first_attacker(),
            },
        }
    }

    pub fn active_player_mut(&mut self) -> &mut Player {
        match self.current_phase {
            Phase::MulliganFirstAttacker | Phase::LiveCardSetFirstAttacker => {
                self.first_attacker_mut()
            }
            Phase::MulliganSecondAttacker | Phase::LiveCardSetSecondAttacker => {
                self.second_attacker_mut()
            }
            Phase::FirstAttackerPerformance | Phase::LiveVictoryDetermination => {
                self.first_attacker_mut()
            }
            Phase::SecondAttackerPerformance => self.second_attacker_mut(),
            _ => match self.current_turn_phase {
                TurnPhase::FirstAttackerNormal => self.first_attacker_mut(),
                TurnPhase::SecondAttackerNormal => self.second_attacker_mut(),
                TurnPhase::Live => self.first_attacker_mut(),
            },
        }
    }

    /// Index of the player whose mulligan decision the current mulligan phase
    /// belongs to: 0 = player1, 1 = player2. `None` outside a mulligan phase.
    ///
    /// This exists because `active_player()` cannot answer the question when
    /// the mulligan is applied. `handle_mulligan_confirmation` advances the
    /// phase BEFORE it mutates a hand, so by the time it asks, `active_player()`
    /// already reports the other seat - and the mulligan removed the player's
    /// own selected cards from their OPPONENT's hand and dealt the
    /// replacements to the opponent. Observed directly while playing a side
    /// manually against v7: a two-card mulligan left the acting player's hand
    /// byte-identical while the opponent lost two cards and gained two.
    ///
    /// Callers must capture the owner BEFORE advancing the phase.
    pub fn mulligan_owner_index(&self) -> Option<usize> {
        match self.current_phase {
            Phase::MulliganFirstAttacker => Some(usize::from(!self.player1.is_first_attacker)),
            Phase::MulliganSecondAttacker => Some(usize::from(self.player1.is_first_attacker)),
            _ => None,
        }
    }

    pub fn first_attacker(&self) -> &Player {
        if self.player1.is_first_attacker {
            &self.player1
        } else {
            &self.player2
        }
    }

    pub fn first_attacker_mut(&mut self) -> &mut Player {
        if self.player1.is_first_attacker {
            &mut self.player1
        } else {
            &mut self.player2
        }
    }

    pub fn second_attacker(&self) -> &Player {
        if self.player1.is_first_attacker {
            &self.player2
        } else {
            &self.player1
        }
    }

    pub fn second_attacker_mut(&mut self) -> &mut Player {
        if self.player1.is_first_attacker {
            &mut self.player2
        } else {
            &mut self.player1
        }
    }

    /// Seat-indexed views. Seat 0 is player1, seat 1 is player2 窶・the same
    /// convention the live engine (`seat_index`) and the bots (`me: u8`)
    /// already use. ONE definition replaces the per-file `if me == 0` /
    /// `if seat_index == 0` chains (live.rs, strategy_v7.rs, ...).
    pub fn seat_player(&self, seat: u8) -> &Player {
        if seat == 0 {
            &self.player1
        } else {
            &self.player2
        }
    }

    pub fn seat_player_mut(&mut self, seat: u8) -> &mut Player {
        if seat == 0 {
            &mut self.player1
        } else {
            &mut self.player2
        }
    }

    /// `(me, opp)` pair for a seat index. Replaces the bot-local
    /// `player_ref` helpers and the inline `(me, opp)` tuples.
    pub fn seated_pair(&self, me: u8) -> (&Player, &Player) {
        if me == 0 {
            (&self.player1, &self.player2)
        } else {
            (&self.player2, &self.player1)
        }
    }

    /// Seat index of the active player (0 = player1). Replaces the
    /// `if active_player().id == player1.id { 0 } else { 1 }` chains.
    pub fn active_player_index(&self) -> u8 {
        if self.active_player().id == self.player1.id {
            0
        } else {
            1
        }
    }

    /// Borrow the player whose `id` matches, or `None` for unknown ids.
    /// Callers pick their own fallback (`unwrap_or`) so legacy defaults
    /// stay explicit at each site instead of hiding in a shared helper.
    pub fn try_player_by_id(&self, id: &str) -> Option<&Player> {
        if id == self.player1.id {
            Some(&self.player1)
        } else if id == self.player2.id {
            Some(&self.player2)
        } else {
            None
        }
    }

    pub fn try_player_by_id_mut(&mut self, id: &str) -> Option<&mut Player> {
        if id == self.player1.id {
            Some(&mut self.player1)
        } else if id == self.player2.id {
            Some(&mut self.player2)
        } else {
            None
        }
    }

    /// Cheer (note-icon) count banked for `player_id`'s last yell.
    /// Unknown ids log at error and read 0 (A1: the pre-A1 `else` arms
    /// silently read/wrote player2's count for any unrecognised id).
    pub fn cheer_count_by_id(&self, player_id: &str) -> u8 {
        match self.try_seat_index_by_id(player_id) {
            Some(0) => self.player1_cheer_blade_heart_count,
            Some(_) => self.player2_cheer_blade_heart_count,
            None => {
                log::error!("cheer_count_by_id unknown player id '{}' — reading 0", player_id);
                0
            }
        }
    }

    pub fn set_cheer_count_by_id(&mut self, player_id: &str, count: u8) {
        match self.try_seat_index_by_id(player_id) {
            Some(0) => self.player1_cheer_blade_heart_count = count,
            Some(_) => self.player2_cheer_blade_heart_count = count,
            None => log::error!(
                "set_cheer_count_by_id unknown player id '{}' — refusing to write either seat",
                player_id
            ),
        }
    }

    /// Constant total-score bonus banked for `player_id`. Unknown ids
    /// log at error and read 0 (A1, same `else`-seat class as cheer).
    pub fn score_bonus_by_id(&self, player_id: &str) -> i16 {
        match self.try_seat_index_by_id(player_id) {
            Some(0) => self.mods.p1_constant_total_score_bonus,
            Some(_) => self.mods.p2_constant_total_score_bonus,
            None => {
                log::error!("score_bonus_by_id unknown player id '{}' — reading 0", player_id);
                0
            }
        }
    }

    /// Seat index for a player id/label, or `None` when the id matches
    /// neither seat. Accepts each player's exact `id` as well as the
    /// literal labels `"p1"`/`"player1"` and `"p2"`/`"player2"` (the
    /// spellings queue entries and wire targets actually carry). This is
    /// the fail-closed replacement for the old `else { 1 }` default:
    /// unknown ids no longer silently read as seat 1.
    pub fn try_seat_index_by_id(&self, player_id: &str) -> Option<u8> {
        if player_id == self.player1.id
            || player_id == "p1"
            || player_id.eq_ignore_ascii_case("player1")
        {
            Some(0)
        } else if player_id == self.player2.id
            || player_id == "p2"
            || player_id.eq_ignore_ascii_case("player2")
        {
            Some(1)
        } else {
            None
        }
    }

    /// Is `member` protected from being put to WAIT by `controller`'s effect?
    ///
    /// The printed clause is 「相手のカードの効果によってはウェイトしない」, so the
    /// protection only ever applies against a controller who is NOT the member's
    /// owner: your own effects may still wait your own protected member.
    ///
    /// Two sources feed this. `wait_immune_members` carries TRIGGERED
    /// registrations (a 登場/起動 restriction that resolved once), while
    /// `constant_wait_immune_members` carries the 常時 ones and is rebuilt on
    /// every `recalculate_constants` pass. Reading only the first is what made
    /// PL!HS-bp8-008-P's printed 常時 inert: its restriction was parked as a
    /// `const_restriction:cannot_wait_by_effect,…` string that no wait check
    /// ever parsed.
    pub fn is_wait_immune(&self, member: i16, controller: Option<&str>) -> bool {
        self.wait_immune_members
            .iter()
            .chain(self.constant_wait_immune_members.iter())
            .any(|(m, owner)| *m == member && controller.is_some_and(|c| c != owner))
    }

    /// Mutable revealed-cheer buffer for `player_id`.
    pub fn cheer_revealed_cards_mut(
        &mut self,
        player_id: &str,
    ) -> &mut SmallVec<[i16; 8]> {
        if player_id == self.player1.id {
            &mut self.player1_cheer_revealed_cards
        } else {
            &mut self.player2_cheer_revealed_cards
        }
    }

    /// Seat-indexed cheer count (seat 0 = player1). For the live
    /// pre-trigger scoring triple.
    pub fn seat_cheer_count(&self, seat: u8) -> u8 {
        if seat == 0 {
            self.player1_cheer_blade_heart_count
        } else {
            self.player2_cheer_blade_heart_count
        }
    }

    /// Seat-indexed constant score bonus (seat 0 = player1).
    pub fn seat_score_bonus(&self, seat: u8) -> i16 {
        if seat == 0 {
            self.mods.p1_constant_total_score_bonus
        } else {
            self.mods.p2_constant_total_score_bonus
        }
    }

    /// Clear tracking fields that transiently live across effect resolution.
    /// Must be called whenever an ability completes (success or failure) and
    /// when post-choice state machine exits.
    pub fn find_card_stage_position(&self, card_id: i16) -> Option<MemberArea> {
        for (idx, &cid) in self.player1.stage.stage.iter().enumerate() {
            if cid == card_id {
                return MemberArea::from_index(idx);
            }
        }
        for (idx, &cid) in self.player2.stage.stage.iter().enumerate() {
            if cid == card_id {
                return MemberArea::from_index(idx);
            }
        }
        None
    }

    pub fn clear_effect_tracking(&mut self) {
        self.clear_batch_movements();
        self.mods.clear_last_cost_tracking();
        self.mods.clear_under_move_hosts();
    }

    /// E1: the one predicate defining a turn-area (stage→stage) movement.
    /// Both the writer gate in `push_movement_event` and every reader derive
    /// through this, so the derived view and the former field cannot drift.
    pub(crate) fn is_turn_area_move(m: &MovementEvent) -> bool {
        m.source_zone == crate::types::ZoneId::Stage
            && m.dest_zone == crate::types::ZoneId::Stage
    }

    /// E1 derived view: this turn's stage→stage movements, filtered from
    /// `turn_movements` (replaces the deleted `turn_area_movements` field —
    /// same turn turnover via `clear_card_movement_tracking`).
    pub fn turn_area_movements(&self) -> impl Iterator<Item = &MovementEvent> {
        self.turn_movements.iter().filter(|m| Self::is_turn_area_move(m))
    }

    /// E1: clear only the derived stage→stage view (test turn-boundary
    /// simulations); production turnover clears all of `turn_movements`.
    pub fn clear_turn_area_movements(&mut self) {
        // C5: retain shifts indices — rebase the batch window on the
        // retained prefix so the window keeps covering the same entries.
        let kept_before = self.turn_movements[..self.batch_start]
            .iter()
            .filter(|m| !Self::is_turn_area_move(m))
            .count();
        self.turn_movements.retain(|m| !Self::is_turn_area_move(m));
        self.batch_start = kept_before;
    }

    /// C5: the current batch window — `turn_movements[batch_start..]`
    /// (empty under the profiling feature, matching the former cfg-gated
    /// batch recording).
    pub fn batch_movements(&self) -> &[MovementEvent] {
        if cfg!(feature = "profiling") {
            &[]
        } else {
            &self.turn_movements[self.batch_start..]
        }
    }

    /// Close the current batch: the window moves to the log tail.
    pub fn clear_batch_movements(&mut self) {
        self.batch_start = self.turn_movements.len();
    }

    /// Backward-compat: the card that last moved areas (derived view).
    pub fn last_area_move_card_id(&self) -> Option<i16> {
        self.turn_area_movements().last().map(|m| m.moved_card_id)
    }
    /// The member put into wait state last while paying the current ability
    /// cost (Q266 dynamic blade-limit reference: limit = its original blade
    /// + offset). With multi-member costs this is the final member waited.
    pub fn last_cost_wait_member(&self) -> Option<i16> {
        self.last_cost_waited_members.last().copied()
    }
    /// Backward-compat: which player's effect caused the last area move.
    pub fn last_area_move_by_player(&self) -> Option<&str> {
        self.turn_area_movements()
            .last()
            .map(|m| &*m.cause_player_id)
    }
    /// Backward-compat: whether energy was placed by a card effect this batch.
    /// R1 slice 1b test-facing view of the recently-moved batch. Writes go
    /// through [`Self::set_recently_moved_cards`] /
    /// `accumulate_recently_moved` / `clear_recently_moved_batch`.
    pub fn recently_moved_cards(&self) -> Option<SmallVec<[i16; 4]>> {
        self.recently_moved_typed
            .as_ref()
            .map(|typed| typed.iter().map(|m| m.card_id).collect())
    }

    /// Cards in `seat`'s hand the opponent publicly watched arrive from a
    /// public zone. Player `me`'s legal belief input is seat `1 - me`'s
    /// list; the recorder removes each card when it leaves the hand.
    pub fn publicly_seen_hand_cards_for(&self, seat: usize) -> &[i16] {
        &self.publicly_seen_hand_cards[seat.min(1)]
    }

    /// R1-gated write view for the recently-moved batch (tests + internal).
    pub fn set_recently_moved_cards(&mut self, cards: Vec<i16>) {
        // Keep the typed twin in step: derive what the movement log knows and
        // leave the rest Unknown, so a fixture that seeds ids without moving
        // anything falls back to the zone scan instead of asserting a fact.
        let typed: SmallVec<[crate::types::MovedCard; 4]> = cards
            .iter()
            .map(|&card_id| match self
                .turn_movements
                .iter()
                .rev()
                .find(|m| m.moved_card_id == card_id)
            {
                Some(m) => crate::types::MovedCard {
                    card_id,
                    owner_seat: m.owner_seat,
                    from: m.source_zone,
                    to: m.dest_zone,
                },
                None => crate::types::MovedCard {
                    card_id,
                    owner_seat: None,
                    from: crate::types::ZoneId::Unknown,
                    to: crate::types::ZoneId::Unknown,
                },
            })
            .collect();
        self.recently_moved_typed = Some(typed);
    }

    /// Typed read view of the recently-moved batch. `None` while no batch is
    /// open; entries with `owner_seat: None` / `to: ZoneId::Unknown` carry no
    /// fact and the caller must consult the zones.
    pub fn recently_moved_typed(&self) -> Option<&SmallVec<[crate::types::MovedCard; 4]>> {
        self.recently_moved_typed.as_ref()
    }

    pub fn last_energy_placed_by_effect(&self) -> bool {
        self.batch_movements()
            .iter()
            .any(|m| (m.dest_zone == "energy" || m.dest_zone == "energy_zone" || m.dest_zone == "under_member") && m.effect_only)
    }
    /// Backward-compat: which player's effect caused the last energy placement.
    /// Most-recent match wins, effect-driven placements only: a mixed batch
    /// whose latest placement is opponent-caused must read back the opponent
    /// (the old first-match lookup misattributed it to self).
    pub fn last_energy_placed_by_player(&self) -> Option<&str> {
        self.batch_movements()
            .iter()
            .rev()
            .find(|m| {
                (m.dest_zone == "energy"
                    || m.dest_zone == "energy_zone"
                    || m.dest_zone == "under_member")
                    && m.effect_only
            })
            .map(|m| &*m.cause_player_id)
    }

    pub fn cheer_revealed_cards(&self) -> &SmallVec<[i16; 8]> {
        match self.ability_master_id() {
            Some("player2") | Some("p2") => &self.player2_cheer_revealed_cards,
            _ => &self.player1_cheer_revealed_cards,
        }
    }

    /// Cards `player` revealed by yell, counted for THAT seat alone.
    ///
    /// `cheer_revealed_cards()` picks one seat from whoever is resolving the
    /// ability, which is wrong for a two-sided differential: 渡辺曜
    /// 「エールにより公開された自分のカードの枚数が、相手がエールによって公開した
    /// カードの枚数より少ない場合」 (PL!S-bp3-005-R, ruling Q153) needs the LEFT
    /// from the ability's owner and the RIGHT from the other seat, and neither is
    /// "whoever is resolving". An opponent who never live'd has an empty list, so
    /// it counts as 0 — which is exactly what Q153 says.
    pub fn cheer_revealed_count_for_player(&self, player: &crate::player::Player) -> u8 {
        let list = if player.id == self.player2.id {
            &self.player2_cheer_revealed_cards
        } else {
            &self.player1_cheer_revealed_cards
        };
        list.len().u8_count()
    }

    /// Internal helper: push a card to a revealed list with metadata.
    #[allow(clippy::too_many_arguments)]
    fn push_revealed_internal(
        cards: &mut SmallVec<[i16; 8]>,
        meta: &mut SmallVec<[RevealedCardMeta; 8]>,
        card_id: i16,
        source_card_id: Option<i16>,
        is_private: bool,
        owner: Option<u8>,
        reveal_type: crate::core::types::RevealType,
    ) {
        cards.push(card_id);
        meta.push(RevealedCardMeta {
            source: source_card_id,
            is_private,
            owner,
            reveal_type,
        });
    }

    /// Push a card to revealed_cards with source/owner/private tracking.
    pub fn push_revealed_card(
        &mut self,
        card_id: i16,
        source_card_id: Option<i16>,
        is_private: bool,
        owner: Option<u8>,
        reveal_type: crate::core::types::RevealType,
    ) {
        Self::push_revealed_internal(
            &mut self.revealed_cards,
            &mut self.revealed_card_meta,
            card_id,
            source_card_id,
            is_private,
            owner,
            reveal_type,
        );
    }

    /// Reveal `cards` to both players as ONE event, attributed to `source`.
    ///
    /// This is the single door for a 公開. It pushes every card with its meta AND
    /// writes the rule-log line, so a reveal cannot be recorded without being
    /// shown, nor shown without a source.
    ///
    /// Why it exists: the yell path used to call [`Self::push_revealed_card`]
    /// directly with `source: None` and no log line at all. A yell is the most
    /// common reveal in the game, so the display could not say what caused the
    /// cards (the performed live does), and the rule log — where every other
    /// reveal path writes a `[[log_reveal_*]]` line — showed nothing at all.
    /// See docs/FINDINGS.md RVS.
    ///
    /// `note` is a short machine-readable reason (`"yell"`, `"re_yell"`,
    /// `"ability"`, `"cost"`) so a consumer can tell the reveal kinds apart
    /// without parsing the printed text.
    pub fn reveal_cards(
        &mut self,
        cards: &[i16],
        source: Option<i16>,
        owner: Option<u8>,
        kind: crate::core::types::RevealType,
        note: &str,
    ) {
        if cards.is_empty() {
            return;
        }
        for &card_id in cards {
            self.push_revealed_card(card_id, source, false, owner, kind);
        }
        let names: String = cards
            .iter()
            .filter_map(|&cid| self.card_database.get_card(cid))
            .map(|c| c.name.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let label = match owner {
            Some(0) => "P1",
            Some(_) => "P2",
            None => "-",
        };
        let turn = self.turn_number;
        let kind_str = kind.as_str();
        self.push_rule_log_fmt(format_args!(
            "[Turn {}] {} [[log_reveal:type={},source={}]] » {}",
            turn, label, kind_str, note, names
        ));
    }

    /// Push a card to revealed_cost_cards with source/owner/private tracking.
    pub fn push_revealed_cost_card(
        &mut self,
        card_id: i16,
        source_card_id: Option<i16>,
        is_private: bool,
        owner: Option<u8>,
        reveal_type: crate::core::types::RevealType,
    ) {
        Self::push_revealed_internal(
            &mut self.revealed_cost_cards,
            &mut self.revealed_cost_card_meta,
            card_id,
            source_card_id,
            is_private,
            owner,
            reveal_type,
        );
    }

    /// Get the source card ID from the current ability queue entry, if any.
    pub fn current_ability_source_card_id(&self) -> Option<i16> {
        self.ability_queue.current_entry().and_then(|e| e.card_id)
    }

    /// Push a log entry to both rule_log and structured_log.
    pub fn log_entry(
        &mut self,
        text: String,
        player_label: &str,
        source_card_id: Option<i16>,
        source_card_name: Option<String>,
        category: &str,
    ) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        log::debug!(
            target: "rabuka_engine::events",
            "[T{} {:?}] {} | event={} source={:?} card={:?}",
            self.turn_number,
            self.current_phase,
            text,
            category,
            source_card_id,
            source_card_name
        );
        let structured =
            crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed);
        if !structured {
            // Common path (Web UI, tests): move `text` directly instead of
            // cloning and immediately dropping the original.
            self.push_rule_log(text);
            return;
        }
        self.push_rule_log(text.clone());
        self.push_structured_log(LogEntry {
            text,
            turn: self.turn_number,
            player_label: player_label.to_string(),
            source_card_id,
            source_card_name,
            category: category.to_string(),
            metadata: None,
        });
    }

    /// Determine the player label (P1/P2) for the activating card.
    pub fn player_prefix(&self) -> String {
        self.player_prefix_id().to_string()
    }

    /// Same as [`Self::player_prefix`] but without materialising a `String`.
    /// Prefer this on any path that only compares or formats the id; the
    /// owned form allocates on every call and this is called constantly.
    pub fn player_prefix_id(&self) -> &PlayerId {
        if let Some(card_id) = self.activating_card {
            if self.player1.stage.stage.contains(&card_id)
                || self
                    .player1
                    .stage
                    .under_cards
                    .iter()
                    .any(|uc| uc.contains(&card_id))
            {
                return &self.player1.id;
            }
            if self.player2.stage.stage.contains(&card_id)
                || self
                    .player2
                    .stage
                    .under_cards
                    .iter()
                    .any(|uc| uc.contains(&card_id))
            {
                return &self.player2.id;
            }
        }
        &self.active_player().id
    }

    /// Snapshot current zone sizes for delta tracking.
    /// Commit an ability resolution to the structured log deterministically.
    ///
    /// Finds the NEWEST matching `trigger_evaluation` entry for this
    /// `(card_id, trigger_str, ability_index)` and overwrites its metadata in
    /// place (single entry 窶・no orphaned "pending" copy). Unlike the old logic
    /// this does NOT require `entry.turn == current turn`, so abilities that
    /// resolve across a turn boundary commit correctly. If no matching trigger
    /// entry exists (e.g. constant/activation abilities with no scan entry),
    /// falls back to pushing the supplied `fallback_entry`.
    pub fn commit_or_push_structured(
        &mut self,
        card_id: Option<i16>,
        trigger_str: &str,
        ability_index: Option<usize>,
        meta: crate::core::types::LogMetadata,
        fallback_entry: crate::types::LogEntry,
    ) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        if let Some(cid) = card_id {
            for entry in self.structured_log.iter_mut().rev() {
                if entry.category != "trigger_evaluation" {
                    continue;
                }
                if entry.source_card_id != Some(cid) {
                    continue;
                }
                let (t, ei) = match &entry.metadata {
                    Some(crate::core::types::LogMetadata::TriggerEvaluation {
                        trigger,
                        ability_index,
                        ..
                    }) => (trigger.as_str(), Some(*ability_index)),
                    _ => continue,
                };
                if t != trigger_str {
                    continue;
                }
                if let (Some(ai), Some(ei)) = (ability_index, ei) {
                    if ai != ei {
                        continue;
                    }
                }
                // Found the newest matching trigger 窶・commit in place. Replace
                // the text too so downstream consumers (e.g. tests probing for
                // "trigger_debut") see the resolution line, not the scan line.
                entry.metadata = Some(meta);
                entry.text = fallback_entry.text;
                return;
            }
        }
        // No matching pending trigger (or no card id): push a standalone entry.
        self.push_structured_log(fallback_entry);
    }

    /// Whether a zone is 髱槫・髢矩伜沺 (private / hidden): its card *identities*
    /// must never appear in a shared log. Per rules 4.8 (main deck), 4.9
    /// (energy deck) and 4.11 (hand). 蜈ｬ髢矩伜沺 (stage, live zone, energy zone,
    /// success zone, waitroom/discard, revealed, etc.) are public.
    pub fn zone_is_private(&self, zone: &str) -> bool {
        matches!(
            zone,
            "hand" | "deck" | "deck_top" | "deck_bottom" | "main_deck" | "energy_deck"
        )
    }

    /// Resolve a card index to a readable label, checking either player.
    /// Returns the card NAME only for public (蜈ｬ髢矩伜沺) zones. For private zones
    /// a neutral placeholder is returned so shared logs never leak identities.
    pub fn resolve_index_any_player(&self, zone: &str, idx: usize) -> String {
        if self.zone_is_private(zone) {
            return format!("#{idx}");
        }
        let p1 = self.resolve_card(&self.player1, zone, idx);
        if p1 != format!("#{idx}") {
            return p1;
        }
        self.resolve_card(&self.player2, zone, idx)
    }

    fn resolve_card(&self, player: &crate::player::Player, zone: &str, idx: usize) -> String {
        use crate::ability::util::resolve_indices_to_ids;
        let ids = resolve_indices_to_ids(player, zone, &[idx]);
        ids.first()
            .and_then(|&cid| self.card_database.get_card(cid))
            .map(|c| c.name.as_ref().to_string())
            .unwrap_or_else(|| format!("#{idx}"))
    }

    /// Human-readable labels for the options offered by a choice, resolving any
    /// card indices to real card names where possible.
    pub fn choice_offered_labels(&self, choice: &crate::ability::types::Choice) -> Vec<String> {
        use crate::ability::types::Choice as C;
        match choice {
            C::SelectCard {
                zone,
                count,
                description,
                card_type,
                filtered_indices,
                ..
            } => {
                let mut out = vec![format!("[{zone}] select {count} card(s): {description}")];
                if let Some(ct) = card_type {
                    out.push(format!("  type: {ct}"));
                }
                if let Some(fi) = filtered_indices {
                    for &idx in fi {
                        out.push(format!("  - {}", self.resolve_index_any_player(zone, idx)));
                    }
                }
                if filtered_indices.is_none() {
                    out.push(format!("  - candidates from {zone}"));
                }
                out
            }
            C::SelectTarget {
                description,
                options,
                allow_skip,
                ..
            } => {
                let mut out = vec![description.clone()];
                if let Some(opts) = options {
                    out.extend(opts.iter().map(|o| format!("  - {o}")));
                }
                out.push(format!("  (skip_allowed={allow_skip})"));
                out
            }
            C::SelectPosition {
                description,
                allow_skip,
                ..
            } => vec![
                format!("{description} (left/center/right)"),
                format!("  (skip allowed={allow_skip})"),
            ],
            C::SelectHeartColor { count, options, .. } => {
                let mut out = vec![format!("select {count} heart color(s)")];
                out.extend(options.iter().map(|o| format!("  - {o}")));
                out
            }
            C::SelectHeartType { count, options, .. } => {
                let mut out = vec![format!("select {count} heart type(s)")];
                out.extend(options.iter().map(|o| format!("  - {o}")));
                out
            }
            C::SelectAutoAbility {
                options, description, ..
            } => {
                let mut out = vec![description.clone()];
                for o in options {
                    out.push(format!("  - {} ({})", o.card_name, o.ability_text));
                }
                out
            }
            C::SelectLiveSuccess {
                options, description, ..
            } => {
                let mut out = vec![description.clone()];
                for o in options {
                    out.push(format!("  - {}", o.card_name));
                }
                out
            }
        }
    }

    /// Number of real options behind a choice (what the player picks from),
    /// as opposed to `choice_offered_labels().len()` which also counts the
    /// prompt header, `type:` and `skip_allowed` formatting lines. The rule
    /// log's "N謚・ count must use this, otherwise e.g. a 2-option
    /// self-or-opponent prompt reports "pick of 4".
    pub fn choice_option_count(&self, choice: &crate::ability::types::Choice) -> usize {
        use crate::ability::types::Choice as C;
        match choice {
            C::SelectCard { filtered_indices, count, .. } => {
                if let Some(fi) = filtered_indices {
                    fi.len()
                } else {
                    // Unfiltered: the player still picks `count` card(s); fall
                    // back to count so the log never shows 0 options.
                    (*count).max(1)
                }
            }
            C::SelectTarget { options, .. } => options.as_ref().map(|o| o.len()).unwrap_or(1).max(1),
            // left / center / right.
            C::SelectPosition { .. } => 3,
            C::SelectHeartColor { options, .. } | C::SelectHeartType { options, .. } => {
                options.len().max(1)
            }
            C::SelectAutoAbility { options, .. } => options.len().max(1),
            C::SelectLiveSuccess { options, .. } => options.len().max(1),
        }
    }

    /// Push a `choice_offered` structured entry capturing the options presented
    /// to the player at the moment the choice is stored/committed. Provides the
    /// "offered" half of the offer竊池esolve pairing in the log.
    pub fn push_choice_offered(&mut self, choice: &crate::ability::types::Choice) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        let offered = self.choice_offered_labels(choice);
        let skip_allowed = choice.allow_skip();
        let option_count = self.choice_option_count(choice);
        log::debug!(
            target: "rabuka_engine::events",
            "[T{} {:?}] Choice offered: {} | options={} skip_allowed={} source={:?} card={:?}",
            self.turn_number,
            self.current_phase,
            choice.description(),
            option_count,
            skip_allowed,
            self.activating_card,
            self.activating_card
                .and_then(|id| self.card_database.get_card(id))
                .map(|card| card.name.as_ref())
        );
        let entry = crate::types::LogEntry {
            text: format!(
                "[choice] offered: {} option(s){}",
                option_count,
                if skip_allowed { " (skip allowed)" } else { "" }
            ),
            turn: self.turn_number,
            player_label: self.player_prefix(),
            source_card_id: self.activating_card,
            source_card_name: self
                .activating_card
                .and_then(|id| self.card_database.get_card(id))
                .map(|c| c.name.as_ref().to_string()),
            category: "choice_offered".to_string(),
            metadata: Some(crate::core::types::LogMetadata::ChoiceOffered {
                offered,
                skip_allowed,
                prompt: choice.description().to_string(),
                prompt_ja: choice.description_ja().map(|s| s.to_string()),
            }),
        };
        self.push_structured_log(entry);
    }

    /// Push a `choice_resolved` structured entry capturing what was offered and
    /// what the player actually picked.
    pub fn push_choice_resolved(
        &mut self,
        choice: &crate::ability::types::Choice,
        chosen: Vec<String>,
        skipped: bool,
    ) {
        // Headless bot playouts never render choice history 窶・skip the
        // label/format work entirely. Training mode does the same at runtime.
        if cfg!(feature = "headless") || !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        let offered_count = self.choice_option_count(choice);
        let chosen_final = if skipped {
            vec!["skip".to_string()]
        } else {
            chosen
        };
        // One join serves all three consumers below (the debug line,
        // the structured entry text and the rule-log line); the
        // metadata takes `chosen_final` by move instead of cloning
        // it — the labels are only ever read here.
        let joined = chosen_final.join(", ");
        log::debug!(
            target: "rabuka_engine::events",
            "[T{} {:?}] {} answered '{}': {} | options={} skipped={} source={:?}",
            self.turn_number,
            self.current_phase,
            self.ability_queue.current_entry()
                .map(|entry| entry.choice_player_id.as_deref().unwrap_or(&entry.player_id))
                .unwrap_or(&self.active_player().id),
            choice.description(),
            joined,
            offered_count,
            skipped,
            self.activating_card
        );
        let entry = crate::types::LogEntry {
            text: format!(
                "[choice] resolved: offered {} option(s), picked {}",
                offered_count,
                joined
            ),
            turn: self.turn_number,
            player_label: self.player_prefix(),
            source_card_id: self.activating_card,
            source_card_name: self
                .activating_card
                .and_then(|id| self.card_database.get_card(id))
                .map(|c| c.name.as_ref().to_string()),
            category: "choice_resolved".to_string(),
            metadata: Some(crate::core::types::LogMetadata::ChoiceResolved {
                offered_count,
                chosen: chosen_final,
                skipped,
                prompt: choice.description().to_string(),
                prompt_ja: choice.description_ja().map(|s| s.to_string()),
            }),
        };
        self.push_structured_log(entry);
        // Also emit a plain-text line so text-only log consumers (e.g. the 3DS
        // game log history) surface the choice result without structured data.
        self.push_rule_log_fmt(format_args!(
            "[choice] resolved: offered {} option(s), picked {}",
            offered_count,
            joined
        ));
    }

    /// Push a line to the rule log. Bounded to a fixed window so memory can't
    /// grow unbounded during a long match.
    pub fn push_rule_log(&mut self, text: String) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        Self::push_rule_log_to(&mut self.rule_log, text);
    }

    /// Format-args push: no-ops before `format_args!` materializes a String
    /// when training mode has logs off.
    pub fn push_rule_log_fmt(&mut self, args: core::fmt::Arguments<'_>) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        Self::push_rule_log_to(&mut self.rule_log, args.to_string());
    }

    /// Push an entry to the structured log. Bounded to a fixed window (see
    /// `LOG_BOUND_STRUCTURED`); the newest entries are kept.
    pub fn push_structured_log(&mut self, entry: crate::types::LogEntry) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        Self::push_structured_log_to(&mut self.structured_log, entry);
    }

    /// Append a compact event to the always-on [`Self::debug_trace`] ring.
    /// Prefixes the turn number so dumps read chronologically across turns.
    /// Use for facts a test/support dump needs: phase transitions, trigger
    /// firings, queue outcomes 窶・not per-card hot-loop noise.
    pub fn push_debug_note(&mut self, text: String) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        const DEBUG_TRACE_CAP: usize = 600;
        let mut line = String::with_capacity(text.len() + 8);
        let _ = core::fmt::Write::write_fmt(&mut line, format_args!("[T{}]{}", self.turn_number, text));
        self.debug_trace.push(line);
        if self.debug_trace.len() > DEBUG_TRACE_CAP {
            self.debug_trace
                .drain(0..self.debug_trace.len() - DEBUG_TRACE_CAP);
        }
    }

    /// Format-args push for debug notes: skips materialization when logs are off,
    /// and formats directly into a single allocation when on.
    pub fn push_debug_note_fmt(&mut self, args: core::fmt::Arguments<'_>) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        const DEBUG_TRACE_CAP: usize = 600;
        let mut line = String::with_capacity(48);
        let _ = core::fmt::Write::write_fmt(&mut line, format_args!("[T{}]{}", self.turn_number, args));
        self.debug_trace.push(line);
        if self.debug_trace.len() > DEBUG_TRACE_CAP {
            self.debug_trace
                .drain(0..self.debug_trace.len() - DEBUG_TRACE_CAP);
        }
    }

    /// True when any debug-trace event contains `needle`.
    pub fn debug_trace_contains(&self, needle: &str) -> bool {
        self.debug_trace.iter().any(|e| e.contains(needle))
    }

    /// Field-level helper: push to a rule log Vec, keeping only the newest
    /// `LOG_BOUND_RULE` lines.
    pub fn push_rule_log_to(log: &mut Vec<String>, text: String) {
        log.push(text);
        Self::truncate_rule_log(log);
    }

    /// Field-level helper: push to a structured log Vec, keeping only the newest
    /// `LOG_BOUND_STRUCTURED` entries.
    pub fn push_structured_log_to(
        log: &mut Vec<crate::types::LogEntry>,
        entry: crate::types::LogEntry,
    ) {
        if !crate::core::runtime_flags::logging_enabled() {
            return;
        }
        log.push(entry);
        Self::truncate_structured_log(log);
    }

    fn truncate_rule_log(log: &mut Vec<String>) {
        if log.len() > LOG_BOUND_RULE {
            log.drain(0..log.len() - LOG_BOUND_RULE);
        }
    }

    fn truncate_structured_log(log: &mut Vec<crate::types::LogEntry>) {
        if log.len() > LOG_BOUND_STRUCTURED {
            log.drain(0..log.len() - LOG_BOUND_STRUCTURED);
        }
    }

    /// Push a performance snapshot.
    pub fn push_performance_snapshot(&mut self, snap: crate::types::PerformanceSnapshot) {
        self.performance_snapshots.push(snap);
    }

    /// Record an ability application for source-tracking in the performance snapshot.
    /// Called from effect handlers after applying a modifier.
    pub fn record_ability_application(
        &mut self,
        source_card_id: i16,
        ability_text: String,
        effect_type: &str,
        target_card_id: i16,
        heart_color: Option<u8>,
        amount: i16,
    ) {
        if !crate::core::runtime_flags::review_capture_enabled() {
            return;
        }
        self.ability_applications
            .push(crate::types::AbilityApplication {
                source_card_id,
                ability_text: ability_text.into(),
                effect_type: match effect_type {
                    "heart_bonus" => crate::types::EffectType::HeartBonus,
                    "blade_bonus" => crate::types::EffectType::BladeBonus,
                    "score_bonus" => crate::types::EffectType::ScoreBonus,
                    "score_set" => crate::types::EffectType::ScoreSet,
                    "transform" => crate::types::EffectType::Transform,
                    "need_heart_mod" | "need_heart_set" => crate::types::EffectType::NeedHeartMod,
                    "heart_override" => crate::types::EffectType::HeartOverride,
                    "cost_bonus" => crate::types::EffectType::CostBonus,
                    "cost_set" => crate::types::EffectType::CostSet,
                    "blade_set" => crate::types::EffectType::BladeSet,
                    "blade_type_set" => crate::types::EffectType::BladeTypeSet,
                    _ => crate::types::EffectType::HeartBonus,
                },
                target_card_id,
                heart_color,
                amount,
            });
    }
}


