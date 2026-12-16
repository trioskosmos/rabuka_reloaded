//! Undo-journal prototype for search-state checkpointing (D134/D135).
//!
//! Search currently clones the whole `GameState` per node
//! (`clone_for_search` / `take_pooled_sim` in `main_dag`, raw clones in
//! `pimc`): ~5.7µs per clone at ~390k clone-executions per 20 v15 games
//! (HOT_PATH_AUDIT). The alternative is one mutable state plus a journal
//! of inverse operations, rolled back on backtrack instead of copied.
//!
//! This module is the deliberately narrow first slices: checkpoint /
//! rollback for ONE zone type at a time — `EnergyZone` (D134),
//! `Hand` (D135), `Waitroom` (D136), both decks (D137), the live
//! pair (D138), `ExclusionZone` and `Stage` (D139),
//! `ResolutionZone` (D140) — and, since D141, the first non-zone
//! state area, `GameModifiers` (the modifier maps) — behind the
//! shared snapshot core [`ZoneUndo`]. All fit snapshot
//! checkpointing: bounded,
//! inline-`SmallVec` storage (EnergyZone ≤12 cards / Hand ≤7 inline /
//! Waitroom ≤30 inline / MainDeck ≤64 inline / EnergyDeck ≤20 inline
//! / LiveCardZone ≤3 inline + `face_up` bool / SuccessLiveCardZone ≤3
//! inline / ExclusionZone ≤10 inline / Stage = 3 slots + ≤4-per-stack
//! inline under-cards + pending-duplicate stacks / ResolutionZone
//! ≤10 inline ×2 parallel owner-tagged vecs; Hand spills to heap
//! beyond 7, still trivial next to a whole-`GameState` clone), and
//! snapshot restore is
//! indifferent to *how* the zone was mutated (API calls, direct field
//! writes, positional rebuilds — the classes of mutation a missed
//! inverse-op would silently corrupt, cf. the D129 finalize fix).
//! Snapshot-based checkpointing proves the mark/rollback semantics and
//! the equivalence-harness shape before anyone pays for per-op
//! inverse records.
//!
//! RNG STREAM CONTRACT (D136). `ZoneUndo` restores zone *values* only.
//! It does not rewind the global RNG stream (`crate::rng` state is
//! thread-local; `Waitroom::shuffle` consumes it). A search caller
//! that needs branch-reproducible shuffles must checkpoint/restore
//! the RNG separately — the existing guard pattern in bot code
//! (`rng::checkpoint` / `rng::restore`, cf. `RngGuard`) — exactly as
//! clone-based search already relies on explicit seeding. Pinned by
//! `waitroom_journal_restores_shuffle_order_but_not_rng_stream`.
//!
//! Mark semantics (the search use case): `checkpoint` pushes a snapshot
//! and returns its index ("mark"). `rollback_to(mark)` restores that
//! snapshot and truncates everything above it, but KEEPS the mark —
//! sibling branches explored from the same parent each roll back to
//! the same mark. `undo()` pops and restores only the latest snapshot.
//! Marks from a truncated suffix are invalid (`rollback_to` returns
//! false and changes nothing).
//!
//! MOVEMENT LOGS (D142) are the first truncation-shaped area, so
//! [`MovementLogUndo`] is not a `ZoneUndo`: the append-only logs
//! (`turn_movements`, `batch_movements`, `position_change_events`)
//! are restored by length truncation — no event clones — with the
//! counter rewound and the small wholesale-replaced views (typed
//! batch, from-zone marker, publicly-seen hand cards, recently
//! appeared) snapshotted. Precondition: marks are only valid while
//! the logs still contain the marked prefixes (same turn / batch
//! regime). Length alone cannot prove that — a mid-branch clear
//! followed by regrowth past the marked length would truncate onto
//! wrong contents — so each mark also carries the last event's
//! fingerprint per log (monotonic push timestamp; position events
//! have no timestamp, so their last event's identity tuple), and
//! rollback refuses cleanly when any fingerprint differs. (u16
//! timestamps wrap after 65k events in one branch; branch lengths
//! in search are orders of magnitude below that.) Deliberately NOT
//! covered: `push_movement_event`'s side effects on gained abilities
//! and turn-limited uses (stage-exit branches) belong to the
//! mods/queue areas; the RNG stream contract above applies unchanged.
//!
//! NOT yet wired into any search path: this is scaffolding with an
//! equivalence harness (`unit_tests/journal_equivalence_tests.rs`).
//! A production journal still needs, per state area: every zone
//! type is now covered, and `GameModifiers` snapshot checkpointing
//! landed in D141 (whole-struct clone per checkpoint — HashMap
//! snapshots allocate per populated map, still trivial next to a
//! whole-`GameState` clone; per-entry inverse records remain a
//! later refinement); movement logs landed in D142 (above), the
//! ability queue in D143, the loop-protocol prompt in D144,
//! activating/loop state in D145, the RNG stream in D146, and the
//! remaining Player/GameState misc fields in D161 (S3 Milestone 0:
//! [`PlayerMiscUndo`] + [`GameStateMiscUndo`] snapshot journals, with
//! the field lists pinned by a GameState-level randomized
//! execute/rollback equivalence harness in the tests);
//! what remains is wiring these journals into the search paths —
//! each area with the same apply+undo ≡ identity proof
//! before it can be trusted. Estimated ceiling if completed:
//! ~1.3–1.8× on solver policies (the clone share), not a multiple —
//! execution itself remains.

use crate::core::game_modifiers::GameModifiers;
use crate::zones::{
    EnergyDeck, EnergyZone, ExclusionZone, Hand, LiveCardZone, MainDeck, ResolutionZone, Stage,
    SuccessLiveCardZone, Waitroom,
};

/// Snapshot checkpoint stack for one zone value (see module doc for
/// mark semantics).
#[derive(Debug)]
pub struct ZoneUndo<T> {
    saved: Vec<T>,
}

impl<T> Default for ZoneUndo<T> {
    fn default() -> Self {
        Self { saved: Vec::new() }
    }
}

impl<T: Clone> ZoneUndo<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot `zone`; returns the mark identifying this checkpoint.
    pub fn checkpoint(&mut self, zone: &T) -> usize {
        self.saved.push(zone.clone());
        self.saved.len() - 1
    }

    /// Number of live checkpoints (valid marks are `0..depth`).
    pub fn depth(&self) -> usize {
        self.saved.len()
    }

    /// Restore `zone` to `mark`'s snapshot, truncating all checkpoints
    /// above it. The mark itself stays valid for repeated rollbacks
    /// (sibling branches). Returns false — changing nothing — when
    /// `mark` is out of range (already truncated away).
    ///
    /// Capacity-reusing restore (D185): swap the live zone with the
    /// snapshot (zero allocation for the live side), then
    /// `clone_from` the checkpoint values back into the journal slot
    /// (reusing the slot's existing container buffers where the
    /// container's `clone_from` does — Vec/String/SmallVec do).
    pub fn rollback_to(&mut self, zone: &mut T, mark: usize) -> bool {
        let Some(snapshot) = self.saved.get_mut(mark) else {
            return false;
        };
        core::mem::swap(zone, snapshot);
        snapshot.clone_from(zone);
        self.saved.truncate(mark + 1);
        true
    }

    /// Undo only the latest checkpoint. Returns false when empty.
    pub fn undo(&mut self, zone: &mut T) -> bool {
        let Some(snapshot) = self.saved.pop() else {
            return false;
        };
        *zone = snapshot;
        true
    }
}

/// Checkpoint journal for a player's energy zone (D134).
pub type EnergyZoneUndo = ZoneUndo<EnergyZone>;

/// Checkpoint journal for a player's hand (D135).
pub type HandUndo = ZoneUndo<Hand>;

/// Checkpoint journal for a player's waitroom (D136).
pub type WaitroomUndo = ZoneUndo<Waitroom>;

/// Checkpoint journal for a player's main deck (D137).
pub type MainDeckUndo = ZoneUndo<MainDeck>;

/// Checkpoint journal for a player's energy deck (D137).
pub type EnergyDeckUndo = ZoneUndo<EnergyDeck>;

/// Checkpoint journal for a player's live card zone (D138;
/// snapshot includes the `face_up` flag).
pub type LiveCardZoneUndo = ZoneUndo<LiveCardZone>;

/// Checkpoint journal for a player's success live card zone (D138).
pub type SuccessLiveCardZoneUndo = ZoneUndo<SuccessLiveCardZone>;

/// Checkpoint journal for a player's exclusion zone (D139).
pub type ExclusionZoneUndo = ZoneUndo<ExclusionZone>;

/// Checkpoint journal for a player's stage — slots, under-card
/// stacks and pending-duplicate members together (D139).
pub type StageUndo = ZoneUndo<Stage>;

/// Checkpoint journal for the shared resolution zone (D140;
/// snapshot covers both parallel vecs — cards and owner tags).
pub type ResolutionZoneUndo = ZoneUndo<ResolutionZone>;

/// Checkpoint journal for the whole `GameModifiers` map state
/// (D141; snapshot is a struct clone — populated maps allocate,
/// empty ones do not, and both are trivial next to a
/// whole-`GameState` clone).
pub type GameModifiersUndo = ZoneUndo<GameModifiers>;

/// Checkpoint journal for the ability queue (D143; snapshot is a
/// struct clone — entries, queue state (incl. any waiting choice),
/// current index and the constant-context stack all ride along).
/// The GameState-level `pending_loop_protocol` choice is a separate
/// field with its own journal below (D144).
pub type AbilityQueueUndo = ZoneUndo<crate::ability::queue::AbilityQueue>;

/// Checkpoint journal for the GameState-level pending loop-protocol
/// prompt (D144). The journaled VALUE is the field itself
/// (`Option<PermanentLoopProtocol>`), so the generic snapshot core
/// applies unchanged; side effects of the writers
/// (`record_action_boundary` history pushes, `resolve_loop_protocol`'s
/// game-result write) are GameState lifecycle state outside this
/// journal, exactly like the RNG stream.
pub type LoopProtocolUndo = ZoneUndo<Option<crate::game_state::PermanentLoopProtocol>>;

// ============== MOVEMENT LOGS (D142, truncation-shaped) ==============

use crate::game_state::GameState;
use crate::types::MovedCard;
use smallvec::SmallVec;

// Imports for the misc snapshot journals (S3 Milestone 0, below).
use crate::card::BaseHeart;
use crate::game_state::{
    GameResult, HistoryEvent, PendingOpponentLiveStartHeartMod, Phase, PlayTimeCostPlay,
    RecordedState, RevealedCardMeta, TurnPhase,
};
use crate::player::{Player, PlayerId};
use crate::types::{
    AbilityApplication, AbilityInvalidation, ConsideredAbility, ConstantAbilityStatus, LogEntry,
    PendingPerformance, PendingReyellRebuild, PerformanceSnapshot, ReplacementEffect,
    TemporaryEffect,
};
use std::collections::HashMap;

/// One movement-log checkpoint: lengths of the three append-only logs
/// plus snapshots of the small wholesale-replaced views. See the
/// module doc for the validity precondition (logs must still hold at
/// least the marked lengths).
#[derive(Debug, Clone)]
struct MovementLogMark {
    turn_len: usize,
    batch_len: usize,
    position_len: usize,
    /// Fingerprints of the first+last turn/batch events at mark time
    /// ((card, push timestamp) pairs) — detects clear+regrow past
    /// the mark, where neither end of the prefix survives.
    turn_first: Option<(i16, u16)>,
    turn_last: Option<(i16, u16)>,
    batch_first: Option<(i16, u16)>,
    batch_last: Option<(i16, u16)>,
    /// Fingerprints of the first+last position events at mark time
    /// (position events carry no timestamp).
    position_first: Option<(i16, u8, u8, Option<i16>)>,
    position_last: Option<(i16, u8, u8, Option<i16>)>,
    counter: u16,
    typed: Option<SmallVec<[MovedCard; 4]>>,
    from_zone: Option<String>,
    publicly_seen: [SmallVec<[i16; 4]>; 2],
    recently_appeared: SmallVec<[i16; 4]>,
}

/// Checkpoint stack for the GameState movement logs. Operates on the
/// whole `GameState` (the logs live there, not in a zone value);
/// same mark semantics as [`ZoneUndo`].
#[derive(Debug, Default)]
pub struct MovementLogUndo {
    marks: Vec<MovementLogMark>,
}

impl MovementLogUndo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the current log lengths/views; returns the mark.
    pub fn checkpoint(&mut self, gs: &GameState) -> usize {
        self.marks.push(MovementLogMark {
            turn_len: gs.turn_movements.len(),
            batch_len: gs.batch_movements.len(),
            position_len: gs.position_change_events.len(),
            turn_first: gs.turn_movements.first().map(|e| (e.moved_card_id, e.timestamp)),
            turn_last: gs.turn_movements.last().map(|e| (e.moved_card_id, e.timestamp)),
            batch_first: gs.batch_movements.first().map(|e| (e.moved_card_id, e.timestamp)),
            batch_last: gs.batch_movements.last().map(|e| (e.moved_card_id, e.timestamp)),
            position_first: gs.position_change_events.first().map(|e| {
                (e.moved_card_id, e.old_position, e.new_position, e.cause_card_id)
            }),
            position_last: gs.position_change_events.last().map(|e| {
                (e.moved_card_id, e.old_position, e.new_position, e.cause_card_id)
            }),
            counter: gs.movement_event_counter,
            typed: gs.recently_moved_typed.clone(),
            from_zone: gs.recently_moved_from_zone.clone(),
            publicly_seen: gs.publicly_seen_hand_cards.clone(),
            recently_appeared: gs.recently_appeared_cards.clone(),
        });
        self.marks.len() - 1
    }

    /// Number of live checkpoints (valid marks are `0..depth`).
    pub fn depth(&self) -> usize {
        self.marks.len()
    }

    fn apply_mark(gs: &mut GameState, mark: &MovementLogMark) -> bool {
        if gs.turn_movements.len() < mark.turn_len
            || gs.batch_movements.len() < mark.batch_len
            || gs.position_change_events.len() < mark.position_len
        {
            return false;
        }
        // Clear+regrow guard: the marked prefix must still BEGIN and
        // END with the mark-time events in each log (lengths alone
        // would let a cleared-and-regrown log truncate onto wrong
        // contents; a single-end fingerprint can collide when a
        // regrown log re-stamps the same counter value).
        if let Some(fp) = mark.turn_first {
            let e = &gs.turn_movements[0];
            if (e.moved_card_id, e.timestamp) != fp {
                return false;
            }
        }
        if let Some(fp) = mark.turn_last {
            let e = &gs.turn_movements[mark.turn_len - 1];
            if (e.moved_card_id, e.timestamp) != fp {
                return false;
            }
        }
        if let Some(fp) = mark.batch_first {
            let e = &gs.batch_movements[0];
            if (e.moved_card_id, e.timestamp) != fp {
                return false;
            }
        }
        if let Some(fp) = mark.batch_last {
            let e = &gs.batch_movements[mark.batch_len - 1];
            if (e.moved_card_id, e.timestamp) != fp {
                return false;
            }
        }
        if let Some(fp) = mark.position_first {
            let e = &gs.position_change_events[0];
            if (e.moved_card_id, e.old_position, e.new_position, e.cause_card_id) != fp {
                return false;
            }
        }
        if let Some(fp) = mark.position_last {
            let e = &gs.position_change_events[mark.position_len - 1];
            if (e.moved_card_id, e.old_position, e.new_position, e.cause_card_id) != fp {
                return false;
            }
        }
        gs.turn_movements.truncate(mark.turn_len);
        gs.batch_movements.truncate(mark.batch_len);
        gs.position_change_events.truncate(mark.position_len);
        gs.movement_event_counter = mark.counter;
        gs.recently_moved_typed = mark.typed.clone();
        gs.recently_moved_from_zone = mark.from_zone.clone();
        gs.publicly_seen_hand_cards = mark.publicly_seen.clone();
        gs.recently_appeared_cards = mark.recently_appeared.clone();
        true
    }

    /// Restore the logs to `mark` (truncating all three append-only
    /// logs), keeping the mark for sibling rollbacks. Returns false
    /// — changing nothing, stack intact — when the mark is out of
    /// range or a log no longer reaches the marked length.
    pub fn rollback_to(&mut self, gs: &mut GameState, mark: usize) -> bool {
        let Some(m) = self.marks.get(mark) else {
            return false;
        };
        if !Self::apply_mark(gs, m) {
            return false;
        }
        self.marks.truncate(mark + 1);
        true
    }

    /// Undo only the latest checkpoint. Returns false when empty or
    /// when the latest mark no longer applies (mark retained then).
    pub fn undo(&mut self, gs: &mut GameState) -> bool {
        let Some(m) = self.marks.last() else {
            return false;
        };
        if !Self::apply_mark(gs, m) {
            return false;
        }
        self.marks.pop();
        true
    }
}

// ============== ACTIVATING / LOOP STATE (D145, snapshot) ==============

/// One activating/loop-state checkpoint: the fields every
/// self/master resolution and the Rule 12-1 loop protocol read.
/// (`resolve_master_id` has no stored master field — it derives from
/// the queue entry, journalled in D143, else the activating card's
/// located owner — so this field set closes the master question.)
#[derive(Debug, Clone)]
struct ActivatingMark {
    activating_card: Option<i16>,
    activating_ability_index: Option<usize>,
    just_completed_ability_key: Option<u32>,
    just_completed_moved: SmallVec<[i16; 4]>,
    this_batch_triggered_ability_ids: SmallVec<[u32; 16]>,
    loop_detected: bool,
    loop_last_action: Option<crate::game_setup::ActionType>,
    game_state_history: Vec<u64>,
}

/// Checkpoint stack for the GameState activating/loop fields.
/// Snapshot-shaped (the history vec is cleared on action changes,
/// so truncation would need the D142 fingerprint guard; a clone of
/// ≤ turn-length hashes is trivial next to a GameState clone and
/// exact under every writer, clears included). Same mark semantics
/// as [`ZoneUndo`]. Operates on the whole `GameState`.
#[derive(Debug, Default)]
pub struct ActivatingStateUndo {
    marks: Vec<ActivatingMark>,
}

impl ActivatingStateUndo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot the activating/loop fields; returns the mark.
    pub fn checkpoint(&mut self, gs: &GameState) -> usize {
        self.marks.push(ActivatingMark {
            activating_card: gs.activating_card,
            activating_ability_index: gs.activating_ability_index,
            just_completed_ability_key: gs.just_completed_ability_key,
            just_completed_moved: gs.just_completed_moved.clone(),
            this_batch_triggered_ability_ids: gs.this_batch_triggered_ability_ids.clone(),
            loop_detected: gs.loop_detected,
            loop_last_action: gs.loop_last_action,
            game_state_history: gs.game_state_history.clone(),
        });
        self.marks.len() - 1
    }

    /// Number of live checkpoints (valid marks are `0..depth`).
    pub fn depth(&self) -> usize {
        self.marks.len()
    }

    fn apply_mark(gs: &mut GameState, mark: &ActivatingMark) {
        gs.activating_card = mark.activating_card;
        gs.activating_ability_index = mark.activating_ability_index;
        gs.just_completed_ability_key = mark.just_completed_ability_key;
        gs.just_completed_moved = mark.just_completed_moved.clone();
        gs.this_batch_triggered_ability_ids =
            mark.this_batch_triggered_ability_ids.clone();
        gs.loop_detected = mark.loop_detected;
        gs.loop_last_action = mark.loop_last_action;
        gs.game_state_history = mark.game_state_history.clone();
    }

    /// Restore the fields to `mark`, keeping the mark valid for
    /// sibling rollbacks. Returns false on an out-of-range mark.
    pub fn rollback_to(&mut self, gs: &mut GameState, mark: usize) -> bool {
        let Some(m) = self.marks.get(mark) else {
            return false;
        };
        Self::apply_mark(gs, m);
        self.marks.truncate(mark + 1);
        true
    }

    /// Undo only the latest checkpoint. Returns false when empty.
    pub fn undo(&mut self, gs: &mut GameState) -> bool {
        let Some(m) = self.marks.pop() else {
            return false;
        };
        Self::apply_mark(gs, &m);
        true
    }
}

// ============== RNG STREAM (D146, checkpoint/restore) ==============

/// Checkpoint stack for the thread-local RNG stream — the last
/// journal area. Marks are raw `crate::rng` states (`u32`):
/// `checkpoint` captures the current stream state, `rollback_to` /
/// `undo` restore it via `crate::rng::restore`. Same mark semantics
/// as [`ZoneUndo`] (sibling marks retained; bogus marks refused
/// unchanged).
///
/// Threading contract: the std RNG state is thread-local, and a
/// mark is just a `u32` — restoring it on a different thread sets
/// THAT thread's stream to the saved state. Journals are therefore
/// per-thread objects, matching how search lanes already run
/// (each worker thread owns its stream; cf. `RngGuard`).
///
/// `cfg(not(no_std))`: `checkpoint`/`restore` exist only on the std
/// RNG path (the PSP `no_std` inner has no state getter), and solver
/// search does not run on the console ports.
#[cfg(not(feature = "no_std"))]
#[derive(Debug, Default)]
pub struct RngUndo {
    saved: Vec<u32>,
}

#[cfg(not(feature = "no_std"))]
impl RngUndo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Capture the current RNG stream state; returns the mark.
    pub fn checkpoint(&mut self) -> usize {
        self.saved.push(crate::rng::checkpoint());
        self.saved.len() - 1
    }

    /// Number of live checkpoints (valid marks are `0..depth`).
    pub fn depth(&self) -> usize {
        self.saved.len()
    }

    /// Rewind the RNG stream to `mark`'s state, keeping the mark for
    /// sibling rollbacks. Returns false on an out-of-range mark.
    pub fn rollback_to(&mut self, mark: usize) -> bool {
        let Some(state) = self.saved.get(mark).copied() else {
            return false;
        };
        crate::rng::restore(state);
        self.saved.truncate(mark + 1);
        true
    }

    /// Rewind to the latest checkpoint only. Returns false when empty.
    pub fn undo(&mut self) -> bool {
        let Some(state) = self.saved.pop() else {
            return false;
        };
        crate::rng::restore(state);
        true
    }
}

// ============== PLAYER / GAMESTATE MISC (S3 Milestone 0, snapshot) ==============

/// Snapshot of every mutable non-zone `Player` field (S3 Milestone 0).
/// Zone fields are covered by the per-zone journals above; `id` is
/// identity (assigned at construction, never reassigned — seat
/// resolution keys on it), so it is the one deliberate exclusion.
/// `is_first_attacker` IS assigned in flow (RPS/live setup), so it
/// rides along. Completeness is pinned by the GameState-level
/// equivalence harness, which compares full-state Debug after
/// rollback — an omitted mutable field would diverge there.
#[derive(Debug, Clone)]
pub struct PlayerMiscSnapshot {
    pub name: String,
    pub is_first_attacker: bool,
    pub yell_from_bottom: bool,
    pub timed_yell_from_bottom: bool,
    pub deployed_this_turn: SmallVec<[i16; 4]>,
    pub stage_hearts: Option<BaseHeart>,
    pub debut_count_this_turn: u8,
    pub deck_refreshed_this_turn: bool,
    pub deck_refresh_pending_event: bool,
    pub live_card_set_limit_reduction: u8,
    pub last_resolution_cards: SmallVec<[i16; 4]>,
}

impl PlayerMiscSnapshot {
    pub fn capture(p: &Player) -> Self {
        Self {
            name: p.name.clone(),
            is_first_attacker: p.is_first_attacker,
            yell_from_bottom: p.yell_from_bottom,
            timed_yell_from_bottom: p.timed_yell_from_bottom,
            deployed_this_turn: p.deployed_this_turn.clone(),
            stage_hearts: p.stage_hearts.clone(),
            debut_count_this_turn: p.debut_count_this_turn,
            deck_refreshed_this_turn: p.deck_refreshed_this_turn,
            deck_refresh_pending_event: p.deck_refresh_pending_event,
            live_card_set_limit_reduction: p.live_card_set_limit_reduction,
            last_resolution_cards: p.last_resolution_cards.clone(),
        }
    }

    pub fn restore(&self, p: &mut Player) {
        // clone_from reuses live container buffers (D185).
        p.name.clone_from(&self.name);
        p.is_first_attacker = self.is_first_attacker;
        p.yell_from_bottom = self.yell_from_bottom;
        p.timed_yell_from_bottom = self.timed_yell_from_bottom;
        p.deployed_this_turn.clone_from(&self.deployed_this_turn);
        p.stage_hearts.clone_from(&self.stage_hearts);
        p.debut_count_this_turn = self.debut_count_this_turn;
        p.deck_refreshed_this_turn = self.deck_refreshed_this_turn;
        p.deck_refresh_pending_event = self.deck_refresh_pending_event;
        p.live_card_set_limit_reduction = self.live_card_set_limit_reduction;
        p.last_resolution_cards.clone_from(&self.last_resolution_cards);
    }
}

/// Checkpoint stack for both players' misc fields (one mark covers
/// both seats, matching how branches mutate the whole state). Same
/// mark semantics as [`ZoneUndo`]; operates on the whole `GameState`.
#[derive(Debug, Default)]
pub struct PlayerMiscUndo {
    marks: Vec<(PlayerMiscSnapshot, PlayerMiscSnapshot)>,
}

impl PlayerMiscUndo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn checkpoint(&mut self, gs: &GameState) -> usize {
        self.marks.push((
            PlayerMiscSnapshot::capture(&gs.player1),
            PlayerMiscSnapshot::capture(&gs.player2),
        ));
        self.marks.len() - 1
    }

    pub fn depth(&self) -> usize {
        self.marks.len()
    }

    fn apply_mark(gs: &mut GameState, mark: &(PlayerMiscSnapshot, PlayerMiscSnapshot)) {
        mark.0.restore(&mut gs.player1);
        mark.1.restore(&mut gs.player2);
    }

    pub fn rollback_to(&mut self, gs: &mut GameState, mark: usize) -> bool {
        let Some(m) = self.marks.get(mark) else {
            return false;
        };
        Self::apply_mark(gs, m);
        self.marks.truncate(mark + 1);
        true
    }

    pub fn undo(&mut self, gs: &mut GameState) -> bool {
        let Some(m) = self.marks.pop() else {
            return false;
        };
        Self::apply_mark(gs, &m);
        true
    }
}

/// Snapshot of every `GameState` field NOT covered by another journal
/// (S3 Milestone 0): the zones/mods/queue/resolution areas (D134–D141,
/// D143), the movement logs (D142), the loop-protocol prompt (D144),
/// the activating/loop fields (D145) and the RNG stream (D146) each
/// have their own journal; `card_database` is an immutable `Arc`.
/// Everything else — turn/phase scalars, per-turn tracking ledgers,
/// revealed/looked-at pools, gained-ability maps, scratch buffers,
/// logs (rule/structured/debug/action history), live-success and
/// performance transients — rides here. Field order follows the
/// `GameState` definition; the equivalence harness's full-state
/// Debug comparison is the omission detector.
#[derive(Debug, Clone)]
pub struct GameStateMiscSnapshot {
    pub rule_log: Vec<String>,
    pub structured_log: Vec<LogEntry>,
    pub debug_trace: Vec<String>,
    pub action_history: Vec<HistoryEvent>,
    pub turn1_abilities_played: SmallVec<[crate::card::CardId; 8]>,
    pub turn2_abilities_played: SmallVec<[(crate::card::CardId, u8); 8]>,
    pub temporary_effects: SmallVec<[TemporaryEffect; 4]>,
    pub prohibition_effects: SmallVec<[String; 4]>,
    pub delayed_prohibition_effects: SmallVec<[String; 4]>,
    pub non_stackable_effects: SmallVec<[String; 16]>,
    pub cannot_activate_members: SmallVec<[String; 2]>,
    pub constant_cannot_activate_members: SmallVec<[String; 4]>,
    pub constant_cannot_play_members: SmallVec<[i16; 4]>,
    pub cannot_live_players: SmallVec<[PlayerId; 2]>,
    pub live_start_had_live_cards: [bool; 2],
    pub live_start_fired: Vec<(i16, usize, u8)>,
    pub wait_immune_members: SmallVec<[(i16, String); 8]>,
    pub constant_wait_immune_members: SmallVec<[(i16, String); 8]>,
    pub turn_limited_abilities_used: HashMap<(i16, usize, u8), u8>,
    pub mulligan_selected_indices: SmallVec<[u8; 6]>,
    pub live_card_selected_indices: SmallVec<[u8; 3]>,
    pub auto_ability_trigger_counts: SmallVec<[(crate::card::CardId, u8); 8]>,
    pub areas_placed_this_turn: SmallVec<[String; 8]>,
    pub cards_appeared_this_turn: SmallVec<[i16; 8]>,
    pub cards_activated_this_turn: SmallVec<[i16; 8]>,
    pub cards_paid_cost_this_turn: SmallVec<[i16; 8]>,
    pub card_appearance_source: SmallVec<[(i16, String); 4]>,
    pub cards_moved_this_turn: SmallVec<[i16; 16]>,
    pub gained_abilities: HashMap<i16, Vec<String>>,
    pub constant_gained_abilities: HashMap<i16, Vec<String>>,
    pub gained_card_abilities: HashMap<i16, Vec<crate::Arc<crate::card::Ability>>>,
    pub gained_ability_sources: HashMap<i16, Vec<i16>>,
    pub delayed_gained_effects: SmallVec<[(i16, crate::card::AbilityEffect); 2]>,
    pub scratch_exp_blade: HashMap<i16, i16>,
    pub scratch_exp_score: HashMap<i16, i16>,
    pub scratch_exp_heart: HashMap<i16, HashMap<String, i16>>,
    pub scratch_entry_positions: HashMap<i16, Option<u8>>,
    pub scratch_constant_effect_ids: Vec<(i16, usize)>,
    pub scratch_constant_hand_ids: Vec<(i16, usize)>,
    pub pca_calls_in_chain: u32,
    pub ability_invalidations: SmallVec<[AbilityInvalidation; 4]>,
    pub replacement_effects: SmallVec<[ReplacementEffect; 2]>,
    pub constant_ability_statuses: SmallVec<[ConstantAbilityStatus; 6]>,
    pub revealed_cards: SmallVec<[i16; 8]>,
    pub revealed_card_meta: SmallVec<[RevealedCardMeta; 8]>,
    pub revealed_cost_cards: SmallVec<[i16; 8]>,
    pub revealed_cost_card_meta: SmallVec<[RevealedCardMeta; 8]>,
    pub player1_cheer_revealed_cards: SmallVec<[i16; 8]>,
    pub player2_cheer_revealed_cards: SmallVec<[i16; 8]>,
    pub initial_yell_revealed_cards: SmallVec<[i16; 8]>,
    pub initial_yell_revealed_card_owners: SmallVec<[Option<u8>; 8]>,
    pub re_yell_revealed_cards: SmallVec<[i16; 8]>,
    pub re_yell_revealed_card_owners: SmallVec<[Option<u8>; 8]>,
    pub play_time_cost_play: Option<PlayTimeCostPlay>,
    pub play_time_cost_reduction_accepted: Option<bool>,
    pub play_time_cost_selection: Option<Vec<usize>>,
    pub looked_at_cards: SmallVec<[i16; 8]>,
    pub ability_applications: SmallVec<[AbilityApplication; 4]>,
    pub considered_abilities: SmallVec<[ConsideredAbility; 4]>,
    pub deck_emptied_by_effect: Option<String>,
    pub recently_state_changed: SmallVec<[(i16, RecordedState, RecordedState, PlayerId, i16); 2]>,
    pub turn_state_changes: Vec<(i16, i16, RecordedState, RecordedState)>,
    pub last_vacated_stage_area: Option<u8>,
    pub turn_number: u8,
    pub player1_cheer_blade_heart_count: u8,
    pub player2_cheer_blade_heart_count: u8,
    pub cheer_checks_required: u8,
    pub cheer_check_base: Option<u8>,
    pub yell_count_modifiers: SmallVec<[(u8, i32); 4]>,
    pub cheer_checks_done: u8,
    pub baton_touch_count_p1: u8,
    pub baton_touch_count_p2: u8,
    pub baton_touch_arriving_card_ids: SmallVec<[i16; 2]>,
    pub baton_touch_arrivals: Vec<(i16, SmallVec<[i16; 2]>)>,
    pub last_state_change_wait_to_active_count: u8,
    pub last_cost_waited_members: Vec<i16>,
    pub player1_rps_choice: Option<u8>,
    pub player2_rps_choice: Option<u8>,
    pub baton_touch_replaced_member_cost: Option<u8>,
    pub baton_touch_replaced_member_id: Option<i16>,
    pub baton_touch_arriving_card_id: Option<i16>,
    pub last_play_cost_paid: Option<u8>,
    pub yell_occurred: bool,
    pub re_yell_occurred: bool,
    pub pending_reyell_rebuild: Option<PendingReyellRebuild>,
    pub pending_performance: Option<Box<PendingPerformance>>,
    pub pending_opponent_live_start_heart_mods: SmallVec<[PendingOpponentLiveStartHeartMod; 2]>,
    pub pending_events: SmallVec<[crate::game_state::GameEvent; 8]>,
    pub depth_first_cutoff: Option<u16>,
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
    pub p1_live_success_this_turn: bool,
    pub p1_live_success_no_excess: bool,
    pub p2_live_success_this_turn: bool,
    pub p2_live_success_no_excess: bool,
    pub opponent_live_surplus_count: u8,
    pub self_live_surplus_count: u8,
    pub formation_change_occurred_this_turn: bool,
    pub game_ended: bool,
    pub live_success_triggered_this_turn: bool,
    pub live_success_p2_fired: bool,
    pub live_success_p1_fired: bool,
    pub live_success_claim_side: u8,
    pub live_success_fired_keys: Vec<(u32, u8)>,
    pub live_success_p1_extra: u8,
    pub live_success_p2_extra: u8,
    pub live_surplus_ready_this_turn: bool,
    pub performance_snapshots: Vec<PerformanceSnapshot>,
    pub last_ability_trace: Option<crate::ability::types::AbilityTraceNode>,
    pub pending_success_replacement_return_to_hand: bool,
    pub pending_success_replacement_card_id: Option<i16>,
    pub pending_success_replacement_player_id: Option<String>,
    pub pending_rps_player_id: Option<u8>,
}

impl GameStateMiscSnapshot {
    pub fn capture(gs: &GameState) -> Self {
        Self {
            rule_log: gs.rule_log.clone(),
            structured_log: gs.structured_log.clone(),
            debug_trace: gs.debug_trace.clone(),
            action_history: gs.action_history.clone(),
            turn1_abilities_played: gs.turn1_abilities_played.clone(),
            turn2_abilities_played: gs.turn2_abilities_played.clone(),
            temporary_effects: gs.temporary_effects.clone(),
            prohibition_effects: gs.prohibition_effects.clone(),
            delayed_prohibition_effects: gs.delayed_prohibition_effects.clone(),
            non_stackable_effects: gs.non_stackable_effects.clone(),
            cannot_activate_members: gs.cannot_activate_members.clone(),
            constant_cannot_activate_members: gs.constant_cannot_activate_members.clone(),
            constant_cannot_play_members: gs.constant_cannot_play_members.clone(),
            cannot_live_players: gs.cannot_live_players.clone(),
            live_start_had_live_cards: gs.live_start_had_live_cards,
            live_start_fired: gs.live_start_fired.clone(),
            wait_immune_members: gs.wait_immune_members.clone(),
            constant_wait_immune_members: gs.constant_wait_immune_members.clone(),
            turn_limited_abilities_used: gs.turn_limited_abilities_used.clone(),
            mulligan_selected_indices: gs.mulligan_selected_indices.clone(),
            live_card_selected_indices: gs.live_card_selected_indices.clone(),
            auto_ability_trigger_counts: gs.auto_ability_trigger_counts.clone(),
            areas_placed_this_turn: gs.areas_placed_this_turn.clone(),
            cards_appeared_this_turn: gs.cards_appeared_this_turn.clone(),
            cards_activated_this_turn: gs.cards_activated_this_turn.clone(),
            cards_paid_cost_this_turn: gs.cards_paid_cost_this_turn.clone(),
            card_appearance_source: gs.card_appearance_source.clone(),
            cards_moved_this_turn: gs.cards_moved_this_turn.clone(),
            gained_abilities: gs.gained_abilities.clone(),
            constant_gained_abilities: gs.constant_gained_abilities.clone(),
            gained_card_abilities: gs.gained_card_abilities.clone(),
            gained_ability_sources: gs.gained_ability_sources.clone(),
            delayed_gained_effects: gs.delayed_gained_effects.clone(),
            scratch_exp_blade: gs.scratch_exp_blade.clone(),
            scratch_exp_score: gs.scratch_exp_score.clone(),
            scratch_exp_heart: gs.scratch_exp_heart.clone(),
            scratch_entry_positions: gs.scratch_entry_positions.clone(),
            scratch_constant_effect_ids: gs.scratch_constant_effect_ids.clone(),
            scratch_constant_hand_ids: gs.scratch_constant_hand_ids.clone(),
            pca_calls_in_chain: gs.pca_calls_in_chain,
            ability_invalidations: gs.ability_invalidations.clone(),
            replacement_effects: gs.replacement_effects.clone(),
            constant_ability_statuses: gs.constant_ability_statuses.clone(),
            revealed_cards: gs.revealed_cards.clone(),
            revealed_card_meta: gs.revealed_card_meta.clone(),
            revealed_cost_cards: gs.revealed_cost_cards.clone(),
            revealed_cost_card_meta: gs.revealed_cost_card_meta.clone(),
            player1_cheer_revealed_cards: gs.player1_cheer_revealed_cards.clone(),
            player2_cheer_revealed_cards: gs.player2_cheer_revealed_cards.clone(),
            initial_yell_revealed_cards: gs.initial_yell_revealed_cards.clone(),
            initial_yell_revealed_card_owners: gs.initial_yell_revealed_card_owners.clone(),
            re_yell_revealed_cards: gs.re_yell_revealed_cards.clone(),
            re_yell_revealed_card_owners: gs.re_yell_revealed_card_owners.clone(),
            play_time_cost_play: gs.play_time_cost_play.clone(),
            play_time_cost_reduction_accepted: gs.play_time_cost_reduction_accepted,
            play_time_cost_selection: gs.play_time_cost_selection.clone(),
            looked_at_cards: gs.looked_at_cards.clone(),
            ability_applications: gs.ability_applications.clone(),
            considered_abilities: gs.considered_abilities.clone(),
            deck_emptied_by_effect: gs.deck_emptied_by_effect.clone(),
            recently_state_changed: gs.recently_state_changed.clone(),
            turn_state_changes: gs.turn_state_changes.clone(),
            last_vacated_stage_area: gs.last_vacated_stage_area,
            turn_number: gs.turn_number,
            player1_cheer_blade_heart_count: gs.player1_cheer_blade_heart_count,
            player2_cheer_blade_heart_count: gs.player2_cheer_blade_heart_count,
            cheer_checks_required: gs.cheer_checks_required,
            cheer_check_base: gs.cheer_check_base,
            yell_count_modifiers: gs.yell_count_modifiers.clone(),
            cheer_checks_done: gs.cheer_checks_done,
            baton_touch_count_p1: gs.baton_touch_count_p1,
            baton_touch_count_p2: gs.baton_touch_count_p2,
            baton_touch_arriving_card_ids: gs.baton_touch_arriving_card_ids.clone(),
            baton_touch_arrivals: gs.baton_touch_arrivals.clone(),
            last_state_change_wait_to_active_count: gs.last_state_change_wait_to_active_count,
            last_cost_waited_members: gs.last_cost_waited_members.clone(),
            player1_rps_choice: gs.player1_rps_choice,
            player2_rps_choice: gs.player2_rps_choice,
            baton_touch_replaced_member_cost: gs.baton_touch_replaced_member_cost,
            baton_touch_replaced_member_id: gs.baton_touch_replaced_member_id,
            baton_touch_arriving_card_id: gs.baton_touch_arriving_card_id,
            last_play_cost_paid: gs.last_play_cost_paid,
            yell_occurred: gs.yell_occurred,
            re_yell_occurred: gs.re_yell_occurred,
            pending_reyell_rebuild: gs.pending_reyell_rebuild.clone(),
            pending_performance: gs.pending_performance.clone(),
            pending_opponent_live_start_heart_mods: gs
                .pending_opponent_live_start_heart_mods
                .clone(),
            pending_events: gs.pending_events.clone(),
            depth_first_cutoff: gs.depth_first_cutoff,
            rps_winner: gs.rps_winner,
            current_turn_phase: gs.current_turn_phase,
            current_phase: gs.current_phase,
            game_result: gs.game_result.clone(),
            cheer_check_completed: gs.cheer_check_completed,
            baton_touch_zero_cost: gs.baton_touch_zero_cost,
            position_change_occurred_this_turn: gs.position_change_occurred_this_turn,
            opponent_live_success_this_turn: gs.opponent_live_success_this_turn,
            opponent_live_no_excess_heart_this_turn: gs.opponent_live_no_excess_heart_this_turn,
            self_no_excess_heart_this_turn: gs.self_no_excess_heart_this_turn,
            p1_live_success_this_turn: gs.p1_live_success_this_turn,
            p1_live_success_no_excess: gs.p1_live_success_no_excess,
            p2_live_success_this_turn: gs.p2_live_success_this_turn,
            p2_live_success_no_excess: gs.p2_live_success_no_excess,
            opponent_live_surplus_count: gs.opponent_live_surplus_count,
            self_live_surplus_count: gs.self_live_surplus_count,
            formation_change_occurred_this_turn: gs.formation_change_occurred_this_turn,
            game_ended: gs.game_ended,
            live_success_triggered_this_turn: gs.live_success_triggered_this_turn,
            live_success_p2_fired: gs.live_success_p2_fired,
            live_success_p1_fired: gs.live_success_p1_fired,
            live_success_claim_side: gs.live_success_claim_side,
            live_success_fired_keys: gs.live_success_fired_keys.clone(),
            live_success_p1_extra: gs.live_success_p1_extra,
            live_success_p2_extra: gs.live_success_p2_extra,
            live_surplus_ready_this_turn: gs.live_surplus_ready_this_turn,
            performance_snapshots: gs.performance_snapshots.clone(),
            last_ability_trace: gs.last_ability_trace.clone(),
            pending_success_replacement_return_to_hand: gs
                .pending_success_replacement_return_to_hand,
            pending_success_replacement_card_id: gs.pending_success_replacement_card_id,
            pending_success_replacement_player_id: gs
                .pending_success_replacement_player_id
                .clone(),
            pending_rps_player_id: gs.pending_rps_player_id,
        }
    }

    pub fn restore(&self, gs: &mut GameState) {
        // clone_from reuses live container buffers (D185) — restore
        // must not re-allocate the log/map fields on every rollback.
        gs.rule_log.clone_from(&self.rule_log);
        gs.structured_log.clone_from(&self.structured_log);
        gs.debug_trace.clone_from(&self.debug_trace);
        gs.action_history.clone_from(&self.action_history);
        gs.turn1_abilities_played.clone_from(&self.turn1_abilities_played);
        gs.turn2_abilities_played.clone_from(&self.turn2_abilities_played);
        gs.temporary_effects.clone_from(&self.temporary_effects);
        gs.prohibition_effects.clone_from(&self.prohibition_effects);
        gs.delayed_prohibition_effects.clone_from(&self.delayed_prohibition_effects);
        gs.non_stackable_effects.clone_from(&self.non_stackable_effects);
        gs.cannot_activate_members.clone_from(&self.cannot_activate_members);
        gs.constant_cannot_activate_members.clone_from(&self.constant_cannot_activate_members);
        gs.constant_cannot_play_members.clone_from(&self.constant_cannot_play_members);
        gs.cannot_live_players.clone_from(&self.cannot_live_players);
        gs.live_start_had_live_cards = self.live_start_had_live_cards;
        gs.live_start_fired.clone_from(&self.live_start_fired);
        gs.wait_immune_members.clone_from(&self.wait_immune_members);
        gs.constant_wait_immune_members.clone_from(&self.constant_wait_immune_members);
        gs.turn_limited_abilities_used.clone_from(&self.turn_limited_abilities_used);
        gs.mulligan_selected_indices.clone_from(&self.mulligan_selected_indices);
        gs.live_card_selected_indices.clone_from(&self.live_card_selected_indices);
        gs.auto_ability_trigger_counts.clone_from(&self.auto_ability_trigger_counts);
        gs.areas_placed_this_turn.clone_from(&self.areas_placed_this_turn);
        gs.cards_appeared_this_turn.clone_from(&self.cards_appeared_this_turn);
        gs.cards_activated_this_turn.clone_from(&self.cards_activated_this_turn);
        gs.cards_paid_cost_this_turn.clone_from(&self.cards_paid_cost_this_turn);
        gs.card_appearance_source.clone_from(&self.card_appearance_source);
        gs.cards_moved_this_turn.clone_from(&self.cards_moved_this_turn);
        gs.gained_abilities.clone_from(&self.gained_abilities);
        gs.constant_gained_abilities.clone_from(&self.constant_gained_abilities);
        gs.gained_card_abilities.clone_from(&self.gained_card_abilities);
        gs.gained_ability_sources.clone_from(&self.gained_ability_sources);
        gs.delayed_gained_effects.clone_from(&self.delayed_gained_effects);
        gs.scratch_exp_blade.clone_from(&self.scratch_exp_blade);
        gs.scratch_exp_score.clone_from(&self.scratch_exp_score);
        gs.scratch_exp_heart.clone_from(&self.scratch_exp_heart);
        gs.scratch_entry_positions.clone_from(&self.scratch_entry_positions);
        gs.scratch_constant_effect_ids.clone_from(&self.scratch_constant_effect_ids);
        gs.scratch_constant_hand_ids.clone_from(&self.scratch_constant_hand_ids);
        gs.pca_calls_in_chain = self.pca_calls_in_chain;
        gs.ability_invalidations.clone_from(&self.ability_invalidations);
        gs.replacement_effects.clone_from(&self.replacement_effects);
        gs.constant_ability_statuses.clone_from(&self.constant_ability_statuses);
        gs.revealed_cards.clone_from(&self.revealed_cards);
        gs.revealed_card_meta.clone_from(&self.revealed_card_meta);
        gs.revealed_cost_cards.clone_from(&self.revealed_cost_cards);
        gs.revealed_cost_card_meta.clone_from(&self.revealed_cost_card_meta);
        gs.player1_cheer_revealed_cards.clone_from(&self.player1_cheer_revealed_cards);
        gs.player2_cheer_revealed_cards.clone_from(&self.player2_cheer_revealed_cards);
        gs.initial_yell_revealed_cards.clone_from(&self.initial_yell_revealed_cards);
        gs.initial_yell_revealed_card_owners.clone_from(&self.initial_yell_revealed_card_owners);
        gs.re_yell_revealed_cards.clone_from(&self.re_yell_revealed_cards);
        gs.re_yell_revealed_card_owners.clone_from(&self.re_yell_revealed_card_owners);
        gs.play_time_cost_play.clone_from(&self.play_time_cost_play);
        gs.play_time_cost_reduction_accepted = self.play_time_cost_reduction_accepted;
        gs.play_time_cost_selection.clone_from(&self.play_time_cost_selection);
        gs.looked_at_cards.clone_from(&self.looked_at_cards);
        gs.ability_applications.clone_from(&self.ability_applications);
        gs.considered_abilities.clone_from(&self.considered_abilities);
        gs.deck_emptied_by_effect.clone_from(&self.deck_emptied_by_effect);
        gs.recently_state_changed.clone_from(&self.recently_state_changed);
        gs.turn_state_changes.clone_from(&self.turn_state_changes);
        gs.last_vacated_stage_area = self.last_vacated_stage_area;
        gs.turn_number = self.turn_number;
        gs.player1_cheer_blade_heart_count = self.player1_cheer_blade_heart_count;
        gs.player2_cheer_blade_heart_count = self.player2_cheer_blade_heart_count;
        gs.cheer_checks_required = self.cheer_checks_required;
        gs.cheer_check_base = self.cheer_check_base;
        gs.yell_count_modifiers.clone_from(&self.yell_count_modifiers);
        gs.cheer_checks_done = self.cheer_checks_done;
        gs.baton_touch_count_p1 = self.baton_touch_count_p1;
        gs.baton_touch_count_p2 = self.baton_touch_count_p2;
        gs.baton_touch_arriving_card_ids.clone_from(&self.baton_touch_arriving_card_ids);
        gs.baton_touch_arrivals.clone_from(&self.baton_touch_arrivals);
        gs.last_state_change_wait_to_active_count = self.last_state_change_wait_to_active_count;
        gs.last_cost_waited_members.clone_from(&self.last_cost_waited_members);
        gs.player1_rps_choice = self.player1_rps_choice;
        gs.player2_rps_choice = self.player2_rps_choice;
        gs.baton_touch_replaced_member_cost = self.baton_touch_replaced_member_cost;
        gs.baton_touch_replaced_member_id = self.baton_touch_replaced_member_id;
        gs.baton_touch_arriving_card_id = self.baton_touch_arriving_card_id;
        gs.last_play_cost_paid = self.last_play_cost_paid;
        gs.yell_occurred = self.yell_occurred;
        gs.re_yell_occurred = self.re_yell_occurred;
        gs.pending_reyell_rebuild.clone_from(&self.pending_reyell_rebuild);
        gs.pending_performance.clone_from(&self.pending_performance);
        gs.pending_opponent_live_start_heart_mods
            .clone_from(&self.pending_opponent_live_start_heart_mods);
        gs.pending_events.clone_from(&self.pending_events);
        gs.depth_first_cutoff = self.depth_first_cutoff;
        gs.rps_winner = self.rps_winner;
        gs.current_turn_phase = self.current_turn_phase;
        gs.current_phase = self.current_phase;
        gs.game_result.clone_from(&self.game_result);
        gs.cheer_check_completed = self.cheer_check_completed;
        gs.baton_touch_zero_cost = self.baton_touch_zero_cost;
        gs.position_change_occurred_this_turn = self.position_change_occurred_this_turn;
        gs.opponent_live_success_this_turn = self.opponent_live_success_this_turn;
        gs.opponent_live_no_excess_heart_this_turn =
            self.opponent_live_no_excess_heart_this_turn;
        gs.self_no_excess_heart_this_turn = self.self_no_excess_heart_this_turn;
        gs.p1_live_success_this_turn = self.p1_live_success_this_turn;
        gs.p1_live_success_no_excess = self.p1_live_success_no_excess;
        gs.p2_live_success_this_turn = self.p2_live_success_this_turn;
        gs.p2_live_success_no_excess = self.p2_live_success_no_excess;
        gs.opponent_live_surplus_count = self.opponent_live_surplus_count;
        gs.self_live_surplus_count = self.self_live_surplus_count;
        gs.formation_change_occurred_this_turn = self.formation_change_occurred_this_turn;
        gs.game_ended = self.game_ended;
        gs.live_success_triggered_this_turn = self.live_success_triggered_this_turn;
        gs.live_success_p2_fired = self.live_success_p2_fired;
        gs.live_success_p1_fired = self.live_success_p1_fired;
        gs.live_success_claim_side = self.live_success_claim_side;
        gs.live_success_fired_keys.clone_from(&self.live_success_fired_keys);
        gs.live_success_p1_extra = self.live_success_p1_extra;
        gs.live_success_p2_extra = self.live_success_p2_extra;
        gs.live_surplus_ready_this_turn = self.live_surplus_ready_this_turn;
        gs.performance_snapshots.clone_from(&self.performance_snapshots);
        gs.last_ability_trace.clone_from(&self.last_ability_trace);
        gs.pending_success_replacement_return_to_hand =
            self.pending_success_replacement_return_to_hand;
        gs.pending_success_replacement_card_id = self.pending_success_replacement_card_id;
        gs.pending_success_replacement_player_id
            .clone_from(&self.pending_success_replacement_player_id);
        gs.pending_rps_player_id = self.pending_rps_player_id;
    }
}

/// Checkpoint stack for the GameState misc fields. Snapshot-shaped
/// like [`ActivatingStateUndo`]; same mark semantics as [`ZoneUndo`].
#[derive(Debug, Default)]
pub struct GameStateMiscUndo {
    marks: Vec<GameStateMiscSnapshot>,
}

impl GameStateMiscUndo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn checkpoint(&mut self, gs: &GameState) -> usize {
        self.marks.push(GameStateMiscSnapshot::capture(gs));
        self.marks.len() - 1
    }

    pub fn depth(&self) -> usize {
        self.marks.len()
    }

    pub fn rollback_to(&mut self, gs: &mut GameState, mark: usize) -> bool {
        let Some(m) = self.marks.get(mark) else {
            return false;
        };
        m.restore(gs);
        self.marks.truncate(mark + 1);
        true
    }

    pub fn undo(&mut self, gs: &mut GameState) -> bool {
        let Some(m) = self.marks.pop() else {
            return false;
        };
        m.restore(gs);
        true
    }
}

// ============== COMPOSITE (S3 Milestone 1 wiring) ==============

/// Composite journal over EVERY state area (S3 Milestone 1): one mark
/// checkpoints the whole `GameState` — both players' zones, the
/// resolution zone, mods, ability queue, loop-protocol prompt,
/// movement logs, activating/loop state, player misc and GameState
/// misc. The RNG stream is deliberately NOT part of the composite:
/// the pooled-clone search paths it replaces advance one shared
/// thread-local stream across sibling branches, and only an
/// untouched stream keeps their draws bit-identical (callers that
/// need stream rewinds checkpoint [`RngUndo`] separately, as the
/// D161 harness does). Rollback order matters: the movement log
/// rolls back FIRST because its clear+regrow refusal (D142) must
/// abort the composite before any snapshot area is touched, leaving
/// the state fully at the branch tip for a wholesale resync.
#[derive(Debug, Default)]
pub struct GameStateUndo {
    // Zone areas are per-op recorder-backed (D197, ptr-keyed COW in
    // `crate::zones`); the standalone `ZoneUndo<T>` snapshot journals
    // remain for their own callers/tests.
    loop_protocol: LoopProtocolUndo,
    movement: MovementLogUndo,
    activating: ActivatingStateUndo,
    player_misc: PlayerMiscUndo,
    gs_misc: GameStateMiscUndo,
}

impl GameStateUndo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Checkpoint every area; returns the shared mark (all area
    /// stacks advance in lockstep by construction). The zone areas
    /// begin their per-op recorder (D197), the queue its per-op
    /// journal (D188) and mods theirs (D196) instead of
    /// snapshotting — hence `&mut GameState`.
    pub fn checkpoint_all(&mut self, gs: &mut GameState) -> usize {
        crate::zones::begin_zone_op_journal();
        gs.ability_queue.begin_op_journal();
        gs.mods.begin_op_journal();
        let mut marks = vec![
            self.loop_protocol.checkpoint(&gs.pending_loop_protocol),
            self.movement.checkpoint(gs),
            self.activating.checkpoint(gs),
            self.player_misc.checkpoint(gs),
            self.gs_misc.checkpoint(gs),
        ];
        let mark = marks.remove(0);
        assert!(
            marks.iter().all(|&m| m == mark),
            "GameStateUndo marks diverged: {mark} vs {marks:?}"
        );
        mark
    }

    /// Roll back every area to `mark` (retained for siblings).
    /// Returns false — touching nothing — when the movement log
    /// refuses (clear+regrow past the mark, D142); snapshot journals
    /// refusing a lockstep mark is a programming error and asserts.
    pub fn rollback_all(&mut self, gs: &mut GameState, mark: usize) -> bool {
        if !self.movement.rollback_to(gs, mark) {
            return false;
        }
        // Mods: per-op recorder rollback (D196 — COW captures +
        // begin snapshots; begun at checkpoint_all).
        assert!(
            gs.mods.rollback_op_journal(),
            "GameStateUndo mods op journal not active at rollback"
        );
        // Queue: per-op journal rollback (D188 — COW entry snapshots
        // + structural truncation; begun at checkpoint_all).
        assert!(
            gs.ability_queue.rollback_op_journal(),
            "GameStateUndo queue op journal not active at rollback"
        );
        // Zones: per-op recorder rollback (D197 — ptr-keyed COW
        // whole-zone snapshots on first in-branch write; untouched
        // zones restore nothing). Captures clear for siblings.
        assert!(
            crate::zones::zone_op_journal_active(),
            "GameStateUndo zone op journal not active at rollback"
        );
        gs.player1.energy_zone.rollback_op_journal();
        gs.player2.energy_zone.rollback_op_journal();
        gs.player1.hand.rollback_op_journal();
        gs.player2.hand.rollback_op_journal();
        gs.player1.waitroom.rollback_op_journal();
        gs.player2.waitroom.rollback_op_journal();
        gs.player1.main_deck.rollback_op_journal();
        gs.player2.main_deck.rollback_op_journal();
        gs.player1.energy_deck.rollback_op_journal();
        gs.player2.energy_deck.rollback_op_journal();
        gs.player1.live_card_zone.rollback_op_journal();
        gs.player2.live_card_zone.rollback_op_journal();
        gs.player1.success_live_card_zone.rollback_op_journal();
        gs.player2.success_live_card_zone.rollback_op_journal();
        gs.player1.exclusion_zone.rollback_op_journal();
        gs.player2.exclusion_zone.rollback_op_journal();
        gs.player1.stage.rollback_op_journal();
        gs.player2.stage.rollback_op_journal();
        gs.resolution_zone.rollback_op_journal();
        crate::zones::clear_zone_op_journal();
        let ok = [
            self.loop_protocol.rollback_to(&mut gs.pending_loop_protocol, mark),
            self.activating.rollback_to(gs, mark),
            self.player_misc.rollback_to(gs, mark),
            self.gs_misc.rollback_to(gs, mark),
        ];
        assert!(ok.iter().all(|&r| r), "GameStateUndo mark {mark} refused by a snapshot journal");
        true
    }
}
