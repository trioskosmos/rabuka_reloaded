use crate::card::{BaseHeart, CardDatabase, HeartColor};
use crate::core::constants::CountCast;
use crate::core::game_modifiers::ModifierEntry;
use crate::HashMap;
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

/// Nesting depth of throwaway simulations on this thread.
///
/// A determinized world represents N copies of a card by N entries of one id,
/// so world code legitimately writes ids its zones already hold. The
/// conservation probe in [`MainDeck::warn_if_duplicate`] reads this to stay
/// quiet inside simulations; the REAL game's authority is
/// `GameState::physical_card_multiset`, which is unaffected.
thread_local! {
    static SIM_DEPTH: core::cell::Cell<u32> = const { core::cell::Cell::new(0) };
}

/// Marks the enclosing scope as a throwaway simulation (RAII, nestable).
pub struct SimGuard(());

impl SimGuard {
    /// Enter a simulation scope for as long as the returned guard lives.
    pub fn enter() -> Self {
        SIM_DEPTH.with(|d| d.set(d.get() + 1));
        SimGuard(())
    }

    /// Is a simulation scope active on this thread right now?
    ///
    /// For callers that must conserve real-game invariants (one id per
    /// physical card) but must NOT change simulation fidelity - a
    /// determinized world represents N copies by N entries of one id, so
    /// de-duplicating there would silently shrink its hands.
    pub fn active() -> bool {
        SIM_DEPTH.with(|d| d.get() > 0)
    }
}

impl Drop for SimGuard {
    fn drop(&mut self) {
        SIM_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Warn once per call site instead of on every draw. An empty deck is a legal
/// state that one effect can hit repeatedly; warning per call buried the signal
/// under ~1.2k identical lines in a full `cargo test` run.
#[cfg(target_has_atomic = "ptr")]
mod empty_deck_warn {
    use core::sync::atomic::{AtomicBool, Ordering};
    pub struct OnceFlag(AtomicBool);
    impl OnceFlag {
        pub const fn new() -> Self {
            OnceFlag(AtomicBool::new(false))
        }
        /// True on the first call only.
        pub fn first_call(&self) -> bool {
            !self.0.swap(true, Ordering::Relaxed)
        }
    }
}

/// No-ptr-atomic targets (PS1 R3000/MIPS-I): stay silent, matching the
/// compile-time-false `ABILITY_DEBUG` flag in `ability::debug`.
#[cfg(not(target_has_atomic = "ptr"))]
mod empty_deck_warn {
    pub struct OnceFlag;
    impl OnceFlag {
        pub const fn new() -> Self {
            OnceFlag
        }
        pub fn first_call(&self) -> bool {
            false
        }
    }
}

use empty_deck_warn::OnceFlag;

static MAIN_DECK_DRAW_WARNED: OnceFlag = OnceFlag::new();
static MAIN_DECK_DRAW_BOTTOM_WARNED: OnceFlag = OnceFlag::new();
static ENERGY_DECK_DRAW_WARNED: OnceFlag = OnceFlag::new();

// ============== PER-OP ZONE JOURNAL (D197) ==============
//
// Ptr-keyed copy-on-write recorder for the journaled fast loop
// (`GameStateUndo`, mirroring the D196 mods recorder): begin installs
// an empty capture map; every zone mutator calls `journal_touch()`
// first, snapshotting the whole zone value the first time a given
// instance (by address) is written in the branch; rollback restores
// captured snapshots via `clone_from_reset` (buffer-reusing) and the
// capture map clears for sibling branches. Same-instance contract:
// the owned search state never moves during a branch, so instance
// addresses are stable between begin and rollback. Outside journaled
// branches the recorder is `None` and touches are a thread-local
// check + return.
#[derive(Clone)]
enum ZoneSnapshot {
    Stage(Stage),
    LiveCardZone(LiveCardZone),
    EnergyZone(EnergyZone),
    MainDeck(MainDeck),
    EnergyDeck(EnergyDeck),
    Hand(Hand),
    Waitroom(Waitroom),
    SuccessLiveCardZone(SuccessLiveCardZone),
    ExclusionZone(ExclusionZone),
    ResolutionZone(ResolutionZone),
}

thread_local! {
    static ZONE_OP_LOG: core::cell::RefCell<Option<crate::HashMap<usize, ZoneSnapshot>>> =
        const { core::cell::RefCell::new(None) };
}

/// Begin a per-op zone rollback branch (replaces any leaked recorder;
/// begin/end symmetry in the fast loop prevents leaks entirely).
pub fn begin_zone_op_journal() {
    ZONE_OP_LOG.with(|log| *log.borrow_mut() = Some(crate::HashMap::default()));
}

/// End the branch without rolling back.
pub fn end_zone_op_journal() {
    ZONE_OP_LOG.with(|log| *log.borrow_mut() = None);
}

pub fn zone_op_journal_active() -> bool {
    ZONE_OP_LOG.with(|log| log.borrow().is_some())
}

/// Reset captures for the next sibling branch (snapshots themselves
/// are restored from before this is called).
pub fn clear_zone_op_journal() {
    ZONE_OP_LOG.with(|log| {
        if let Some(map) = log.borrow_mut().as_mut() {
            map.clear();
        }
    });
}

fn zone_journal_touch(ptr: usize, make: impl FnOnce() -> ZoneSnapshot) {
    ZONE_OP_LOG.with(|log| {
        let mut slot = log.borrow_mut();
        if let Some(map) = slot.as_mut() {
            if !map.contains_key(&ptr) {
                map.insert(ptr, make());
            }
        }
    });
}

fn zone_journal_snapshot(ptr: usize) -> Option<ZoneSnapshot> {
    ZONE_OP_LOG.with(|log| {
        log.borrow()
            .as_ref()
            .and_then(|map| map.get(&ptr).cloned())
    })
}

macro_rules! impl_zone_op_journal {
    ($($zone:ty => $variant:ident),+ $(,)?) => {
        $(
            impl $zone {
                /// COW-capture this instance before its first in-branch
                /// mutation (no-op outside journaled branches).
                fn journal_touch(&mut self) {
                    let ptr = self as *const Self as usize;
                    zone_journal_touch(ptr, || ZoneSnapshot::$variant(self.clone()));
                }

                /// Restore the captured begin-of-branch value, if this
                /// instance was touched. Returns true when restored.
                pub fn rollback_op_journal(&mut self) -> bool {
                    let ptr = self as *const Self as usize;
                    match zone_journal_snapshot(ptr) {
                        Some(ZoneSnapshot::$variant(snap)) => {
                            self.clone_from_reset(&snap);
                            true
                        }
                        _ => false,
                    }
                }
            }
        )+
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum Orientation {
    Active,
    Wait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde_support", serde(rename_all = "lowercase"))]
pub enum MemberArea {
    LeftSide,
    Center,
    RightSide,
}

impl MemberArea {
    /// All stage areas in slot order. ONE definition for the
    /// `[LeftSide, Center, RightSide]` literal previously copy-pasted at
    /// every per-area loop (game_setup estimates, phases double-baton).
    pub const ALL: [MemberArea; 3] = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            MemberArea::LeftSide => "left",
            MemberArea::Center => "center",
            MemberArea::RightSide => "right",
        }
    }

    /// Returns the opposing player's front area for this area.
    /// Rule 4.5.7: Left side face opponent's right side, center faces center, right side faces opponent's left side.
    pub fn front_area(&self) -> MemberArea {
        match self {
            MemberArea::LeftSide => MemberArea::RightSide,
            MemberArea::Center => MemberArea::Center,
            MemberArea::RightSide => MemberArea::LeftSide,
        }
    }

    /// Stage slot index (0=left, 1=center, 2=right).
    pub fn to_index(&self) -> usize {
        match self {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        }
    }

    /// Inverse of [`MemberArea::to_index`]. Returns None for unknown indices.
    pub fn from_index(idx: usize) -> Option<MemberArea> {
        match idx {
            0 => Some(MemberArea::LeftSide),
            1 => Some(MemberArea::Center),
            2 => Some(MemberArea::RightSide),
            _ => None,
        }
    }

    /// Wire tag used by the 3DS multiplayer protocol (1=left, 2=center, 3=right).
    pub fn to_tag(&self) -> u8 {
        match self {
            MemberArea::LeftSide => 1,
            MemberArea::Center => 2,
            MemberArea::RightSide => 3,
        }
    }

    /// Inverse of [`MemberArea::to_tag`]. Returns None for unknown tags.
    pub fn from_tag(tag: u8) -> Option<MemberArea> {
        match tag {
            1 => Some(MemberArea::LeftSide),
            2 => Some(MemberArea::Center),
            3 => Some(MemberArea::RightSide),
            _ => None,
        }
    }
}

impl core::fmt::Display for MemberArea {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            MemberArea::LeftSide => write!(f, "left"),
            MemberArea::Center => write!(f, "center"),
            MemberArea::RightSide => write!(f, "right"),
        }
    }
}

impl core::str::FromStr for MemberArea {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "left" => Ok(MemberArea::LeftSide),
            "center" => Ok(MemberArea::Center),
            "right" => Ok(MemberArea::RightSide),
            _ => Err(format!("Invalid area: {}", s)),
        }
    }
}

// Q143: Center symbol means the ability is only effective when the member is in the center area.
/// Check if a card at the given stage position can activate an ability
/// whose trigger string contains position requirements (左サイド/右サイド/センター).
pub fn check_trigger_position(triggers: Option<&str>, card_position: MemberArea) -> bool {
    let trig = match triggers {
        Some(t) => t,
        None => return true,
    };
    // Check each position requirement
    if trig.contains("左サイド") && card_position != MemberArea::LeftSide {
        return false;
    }
    if trig.contains("右サイド") && card_position != MemberArea::RightSide {
        return false;
    }
    if trig.contains("センター") && card_position != MemberArea::Center {
        return false;
    }
    true
}

/// The stage-position requirements embedded in an ability's
/// trigger text (左サイド/右サイド/センター), precomputed so
/// action generation tests bits instead of running three
/// substring scans of the text per stage card. The cached
/// form of [`check_trigger_position`]; a pure function of
/// the `triggers` field, so it is safe to cache inside
/// `Ability` (see `Ability::trigger_position_mask`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TriggerPositionMask(u8);

impl TriggerPositionMask {
    /// Scan a `triggers` field for the position keywords.
    pub fn parse(triggers: &str) -> Self {
        let mut mask = 0u8;
        if triggers.contains("左サイド") {
            mask |= 1;
        }
        if triggers.contains("センター") {
            mask |= 2;
        }
        if triggers.contains("右サイド") {
            mask |= 4;
        }
        Self(mask)
    }

    /// Whether a card in `area` satisfies every requirement
    /// the text carries — [`check_trigger_position`]'s exact
    /// semantics: each present keyword must match the card's
    /// area (so two different requirements are unsatisfable),
    /// and no requirements at all is always true.
    pub fn allows(self, area: MemberArea) -> bool {
        let area_bit = match area {
            MemberArea::LeftSide => 1,
            MemberArea::Center => 2,
            MemberArea::RightSide => 4,
        };
        self.0 & !area_bit == 0
    }
}

/// Check if a card matches the required stage position from a parsed
/// `activation_position` field (e.g. "center", "left", "right", or comma-separated "left_side,right_side").
pub fn check_effect_position(effect_pos: Option<&str>, card_position: MemberArea) -> bool {
    let pos = match effect_pos {
        Some(p) => p,
        None => return true,
    };
    // Support comma-separated multiple positions (e.g. "left_side,right_side")
    if pos.contains(',') {
        return pos.split(',').any(|p| {
            let trimmed = p.trim();
            matches!(
                (trimmed, card_position),
                ("center", MemberArea::Center)
                    | ("left" | "left_side", MemberArea::LeftSide)
                    | ("right" | "right_side", MemberArea::RightSide)
            )
        });
    }
    match (pos, card_position) {
        ("center", MemberArea::Center) => true,
        ("left" | "left_side", MemberArea::LeftSide) => true,
        ("right" | "right_side", MemberArea::RightSide) => true,
        _ => {
            !(pos == "center"
                || pos == "left"
                || pos == "right"
                || pos == "left_side"
                || pos == "right_side")
        }
    }
}

// CardInZone removed for performance - use i16 IDs directly
use crate::constants::{EMPTY_SLOT, STAGE_SIZE};

// Orientation and other state tracked in GameState modifiers

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Stage {
    // Rule 5.3: Stage - Where member cards are placed during Main Phase
    // Has three areas: Left Side, Center, Right Side
    // Use EMPTY_SLOT to indicate empty slot (like old engine)
    pub stage: [i16; STAGE_SIZE], // [left_side, center, right_side]
    // Rule 4.5.5: Cards (member or energy) placed under a member card
    // Index 0 = left side, 1 = center, 2 = right side
    pub under_cards: [SmallVec<[i16; 4]>; STAGE_SIZE],
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_duplicate_members: [Vec<(i16, SmallVec<[i16; 4]>)>; STAGE_SIZE],
}

impl Default for Stage {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage {
    pub fn new() -> Self {
        Stage {
            stage: [EMPTY_SLOT, EMPTY_SLOT, EMPTY_SLOT], // [left_side, center, right_side], EMPTY_SLOT indicates empty
            under_cards: [SmallVec::new(), SmallVec::new(), SmallVec::new()],
            pending_duplicate_members: [Vec::new(), Vec::new(), Vec::new()],
        }
    }

    /// Invariant check: stage must always have exactly STAGE_SIZE positions
    pub fn invariant(&self) -> bool {
        self.stage.len() == STAGE_SIZE
            && self.under_cards.len() == STAGE_SIZE
            && self.pending_duplicate_members.len() == STAGE_SIZE
    }

    pub fn get_area(&self, area: MemberArea) -> Option<i16> {
        debug_assert!(self.invariant(), "Stage invariant violated");
        let index = match area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        let card_id = self.stage[index];
        if card_id == EMPTY_SLOT {
            None
        } else {
            Some(card_id)
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    /// Value-identical to `*self = other.clone()`.
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.stage = other.stage;
        for i in 0..STAGE_SIZE {
            self.under_cards[i].clone_from(&other.under_cards[i]);
            self.pending_duplicate_members[i].clone_from(&other.pending_duplicate_members[i]);
        }
    }

    /// Write a slot by raw index (panics out of range, like the
    /// direct `stage[idx] = …` this replaces — D192 mutation funnel).
    pub fn set_slot(&mut self, index: usize, card_id: i16) {
        self.journal_touch();
        self.stage[index] = card_id;
    }

    /// Replace all three slots wholesale (D197 — formation apply).
    pub fn replace_slots(&mut self, slots: [i16; STAGE_SIZE]) {
        self.journal_touch();
        self.stage = slots;
    }

    /// Take every slot's under-cards, leaving all empty (D197).
    pub fn take_all_under(&mut self) -> [SmallVec<[i16; 4]>; STAGE_SIZE] {
        self.journal_touch();
        core::mem::take(&mut self.under_cards)
    }

    /// Replace every slot's under-cards wholesale (D197).
    pub fn replace_under_all(&mut self, under: [SmallVec<[i16; 4]>; STAGE_SIZE]) {
        self.journal_touch();
        self.under_cards = under;
    }

    /// Append a card under the member at `index` (D193).
    pub fn push_under(&mut self, index: usize, card_id: i16) {
        self.journal_touch();
        self.under_cards[index].push(card_id);
    }

    /// Clear all cards under the member at `index` (D193).
    pub fn clear_under(&mut self, index: usize) {
        self.journal_touch();
        self.under_cards[index].clear();
    }

    /// Replace the under-cards of `index` wholesale (D193).
    pub fn set_under(&mut self, index: usize, cards: SmallVec<[i16; 4]>) {
        self.journal_touch();
        self.under_cards[index] = cards;
    }

    /// Drop under-cards satisfying `keep == false` (D193).
    pub fn retain_under(&mut self, index: usize, keep: impl FnMut(&mut i16) -> bool) {
        self.journal_touch();
        self.under_cards[index].retain(keep);
    }

    /// Take all under-cards of `index`, leaving the slot empty (D193).
    pub fn take_under(&mut self, index: usize) -> SmallVec<[i16; 4]> {
        self.journal_touch();
        core::mem::take(&mut self.under_cards[index])
    }

    pub fn set_area(&mut self, area: MemberArea, card_id: i16) {
        self.journal_touch();
        debug_assert!(self.invariant(), "Stage invariant violated before set");
        let index = match area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        self.stage[index] = card_id;
        debug_assert!(self.invariant(), "Stage invariant violated after set");
    }

    pub fn stage_member_for_check_timing(&mut self, area: MemberArea, card_id: i16) {
        self.journal_touch();
        let index = area.to_index();
        log::debug!(
            "[DUPLICATE_STAGE] area={} older={} newest={}",
            area,
            self.stage[index],
            card_id
        );
        if self.stage[index] != EMPTY_SLOT {
            let older = self.stage[index];
            let under_cards = core::mem::take(&mut self.under_cards[index]);
            self.pending_duplicate_members[index].push((older, under_cards));
        }
        self.stage[index] = card_id;
    }

    pub fn take_pending_duplicate_members(
        &mut self,
        area: MemberArea,
    ) -> Vec<(i16, SmallVec<[i16; 4]>)> {
        self.journal_touch();
        core::mem::take(&mut self.pending_duplicate_members[area.to_index()])
    }

    pub fn place_under_card(&mut self, area: MemberArea, card_id: i16) {
        self.journal_touch();
        let index = match area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        self.under_cards[index].push(card_id);
    }

    /// Get all cards under the member at the given area.
    pub fn get_under_cards(&self, area: MemberArea) -> &[i16] {
        let index = match area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        &self.under_cards[index]
    }

    /// Iterate (under_card, host_member) pairs for every card stacked beneath a
    /// member on this stage.
    pub fn under_cards_with_hosts(&self) -> Vec<(i16, i16)>
    where
        Self: Sized,
    {
        let mut out = Vec::new();
        for idx in 0..STAGE_SIZE {
            let host = self.stage[idx];
            if host == EMPTY_SLOT {
                continue;
            }
            for &uc in &self.under_cards[idx] {
                out.push((uc, host));
            }
        }
        out
    }

    // Q140/Q141: Energy under a member goes to energy deck when the member leaves stage.
    /// Rule 10.5.3-10.5.4: When a member leaves its area, recycle under-cards:
    /// - Member cards under → go to waitroom
    /// - Energy cards under → go to energy deck
    ///
    /// Returns (waitroom_cards, energy_deck_cards)
    pub fn recycle_under_cards(
        &mut self,
        area: MemberArea,
        card_db: &CardDatabase,
    ) -> (SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
        self.journal_touch();
        let index = match area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        let cards = core::mem::take(&mut self.under_cards[index]);
        let mut waitroom = SmallVec::new();
        let mut energy_deck = SmallVec::new();
        for card_id in cards {
            if card_db.get_card(card_id).is_some_and(|c| c.is_energy()) {
                energy_deck.push(card_id);
            } else {
                waitroom.push(card_id);
            }
        }
        (waitroom, energy_deck)
    }

    pub fn position_change(
        &mut self,
        from_area: MemberArea,
        to_area: MemberArea,
    ) -> Result<i16, String> {
        // Rule 11.10: Position Change - move member to different area
        // Rule 11.10.2: If destination has a member, it swaps positions
        // Rule 4.5.5.3: Under-cards move with the member
        if from_area == to_area {
            return Err("Cannot move to same area".to_string());
        }
        self.journal_touch();

        let from_index = match from_area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };
        let to_index = match to_area {
            MemberArea::LeftSide => 0,
            MemberArea::Center => 1,
            MemberArea::RightSide => 2,
        };

        let card_id = self.stage[from_index];
        if card_id == -1 {
            return Err("No card in source area".to_string());
        }

        // Swap under-cards along with the members (Rule 4.5.5.3)
        let from_under = core::mem::take(&mut self.under_cards[from_index]);
        let to_under = core::mem::take(&mut self.under_cards[to_index]);
        self.under_cards[from_index] = to_under;
        self.under_cards[to_index] = from_under;

        let dest_card_id = self.stage[to_index];

        if dest_card_id != -1 {
            // Swap: move destination card to source
            self.stage[from_index] = dest_card_id;
            self.stage[to_index] = card_id;
        } else {
            // Move: place source card in destination
            self.stage[to_index] = card_id;
            self.stage[from_index] = -1;
        }

        Ok(card_id)
    }

    // Q133: Weighed members' blades do NOT count toward yell reveal count.
    // Q134: Baton touch with a weighed member is allowed; the new member enters active.
    // Q136: A weighed member moving areas remains weighed.
    /// Q148: `include_waited` controls whether waited members count.
    /// - `false` for yell draws (Rule 9.9: only active members yell)
    /// - `true` for condition checks ("ステージにいるメンバーが持つブレードの合計"
    ///   includes waited members per Q148)
    pub fn total_blades(
        &self,
        card_db: &CardDatabase,
        blade_entries: &HashMap<i16, ModifierEntry>,
        orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
        include_waited: bool,
    ) -> u8 {
        // Compute wide: three 255-capped per-card blades can exceed u8. The
        // old `let mut total = 0` inferred u8 and panicked (debug) / wrapped
        // (release) once the stage summed past 255.
        let mut total: i32 = 0;
        for &card_id in &self.stage {
            if card_id != -1 {
                if !include_waited
                    && orientation_modifiers
                        .get(&card_id)
                        .map(|o| *o == crate::core::game_modifiers::CardOrientation::Wait)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                if card_db.get_card(card_id).is_some() {
                    // A2: use unified effective_blade
                    let entry = blade_entries.get(&card_id).copied().unwrap_or_default();
                    total += i32::from(crate::core::stats_pipeline::effective_blade(
                        card_db, card_id, entry,
                    ));
                    log::debug!(
                        "[BLADE_PIPELINE] card={} entry={:?} effective={}",
                        card_id,
                        entry,
                        crate::core::stats_pipeline::effective_blade(card_db, card_id, entry)
                    );
                }
            }
        }
        crate::core::constants::saturate_u8(total)
    }

    pub fn can_place_card(&self, card_db: &CardDatabase, card_id: i16) -> bool {
        // Rule 8.2.2: Only member cards can be placed on the stage
        // Live cards cannot be played on main stage
        if let Some(card) = card_db.get_card(card_id) {
            !card.is_live()
        } else {
            false
        }
    }

    pub fn get_available_hearts(
        &self,
        card_db: &CardDatabase,
        heart_override: &HashMap<i16, (HeartColor, u8)>,
        heart_modifiers: &HashMap<
            i16,
            HashMap<HeartColor, crate::core::game_modifiers::ModifierEntry>,
        >,
        heart_color_multiplier: &HashMap<i16, HeartColor>,
        heart_copy: &HashMap<i16, i16>,
    ) -> BaseHeart {
        // A1: single source of truth via stats_pipeline::stage_hearts
        crate::core::stats_pipeline::stage_hearts(
            &self.stage,
            card_db,
            heart_override,
            heart_copy,
            heart_color_multiplier,
            heart_modifiers,
        )
    }
}

// Removed: use crate::card::parse_heart_color directly

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct LiveCardZone {
    // Rule 5.2: Live Card Zone - Where member and live cards are placed during Live Card Set Phase
    pub cards: SmallVec<[i16; MAX_LIVE_CARDS]>, // Card IDs - stack-allocated for up to MAX_LIVE_CARDS cards
    pub face_up: bool,
}

impl Default for LiveCardZone {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveCardZone {
    pub fn new() -> Self {
        LiveCardZone {
            cards: SmallVec::new(),
            face_up: false,
        }
    }

    pub fn can_place_card(&self, _card_db: &CardDatabase, _card_id: i16) -> bool {
        // Rule 8.2: During Live Card Set Phase, any card from hand can be placed in Live Card Zone
        true
    }

    /// Append a card to the live card zone. Validation-free on purpose
    /// (A11/D115): `can_place_card` above is unconditionally true
    /// (Rule 8.2 — any hand card may be set), so the former
    /// `Result`-returning, db-taking form only ever pushed; callers
    /// discarded the `Ok` at every site. Query `can_place_card` where
    /// a check is actually needed.
    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
        self.face_up = other.face_up;
    }

    pub fn set_face_up(&mut self, face_up: bool) {
        self.journal_touch();
        self.face_up = face_up;
    }

    pub fn add_card(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Remove and return the card at `index` (panics out of range,
    /// exactly like the raw `cards.remove` this replaces — D191
    /// mutation-funnel conversion).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }

    /// Append many cards in iteration order (D194).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id);
        }
    }

    /// Replace the whole live-zone contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; MAX_LIVE_CARDS]>) {
        self.journal_touch();
        self.cards = cards;
    }

    pub fn clear(&mut self) -> SmallVec<[i16; 3]> {
        self.journal_touch();
        core::mem::take(&mut self.cards)
    }

    pub fn calculate_live_score(
        &self,
        card_db: &CardDatabase,
        cheer_blade_heart_count: u8,
        stage_hearts: Option<&crate::card::BaseHeart>,
        need_heart_modifiers: Option<
            &HashMap<i16, HashMap<crate::card::HeartColor, ModifierEntry>>,
        >,
        // `i16`, matching `ModifierEntry::total`. The map is built by mapping
        // `total()` straight out of the modifier map at each of its three call
        // sites, so an `i32` here meant three local bindings that had to be
        // widened to match and then narrowed back when summed against the
        // printed score.
        score_modifiers: Option<&HashMap<i16, i16>>,
        constant_total_score_bonus: i16,
    ) -> u8 {
        // i32 accumulator, saturated once at the return: `effective_stat`
        // already saturates EACH card at u8::MAX, so a u8 running total
        // overflows with two large cards (panic in debug, wrap in release).
        // `total_blades` in this file was fixed the same way.
        let mut total_score: i32 = 0;

        for card_id in &self.cards {
            if let Some(card) = card_db.get_card(*card_id) {
                let modifier = score_modifiers
                    .and_then(|sm| sm.get(card_id))
                    .copied()
                    .unwrap_or(0);
                let card_score =
                    crate::constants::effective_stat(card.get_score(), modifier);

                // A4: use unified effective_need_heart + check_heart_requirement
                let heart_needs_satisfied = if let Some(ref need_heart) = card.need_heart {
                    if need_heart.hearts.is_empty() {
                        true
                    } else if let Some(sh) = stage_hearts {
                        let eff = if let Some(mods) = need_heart_modifiers {
                            crate::core::stats_pipeline::effective_need_heart(
                                Some(need_heart),
                                *card_id,
                                mods,
                            )
                        } else {
                            Some(need_heart.clone())
                        };
                        eff.as_ref()
                            .is_some_and(|need| crate::card::check_heart_requirement(need, sh))
                    } else {
                        false
                    }
                } else {
                    true
                };

                if heart_needs_satisfied {
                    total_score += i32::from(card_score);
                }
            }
        }

        crate::constants::saturate_u8(
            total_score
                + i32::from(cheer_blade_heart_count)
                + i32::from(crate::constants::saturate_u8(i32::from(
                    constant_total_score_bonus,
                ))),
        )
    }
}

use crate::constants::{MAX_ENERGY_CARDS, MAX_LIVE_CARDS};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct EnergyZone {
    // Rule 5.1: Energy Zone - Where energy cards are placed and activated
    // Q15: Energy deck cards are face-down; energy zone cards are face-up.
    //
    // POSITIONAL CONVENTION (canonical for counts): cards[0..active_energy_count]
    // are active, the rest waited. Every mutation below preserves it — state
    // changes swap cards across the boundary instead of leaving
    // active/waited cards intermixed. Menus and filters rely on
    // util::{active,waited}_energy_indices, which encode the same rule.
    pub cards: SmallVec<[i16; MAX_ENERGY_CARDS]>,
    pub active_energy_count: u8,
}

impl Default for EnergyZone {
    fn default() -> Self {
        Self::new()
    }
}

impl EnergyZone {
    pub fn new() -> Self {
        EnergyZone {
            cards: SmallVec::new(),
            active_energy_count: 0,
        }
    }

    pub fn can_place_card(&self, card_db: &CardDatabase, card_id: i16) -> bool {
        // Rule 7.2: Only energy cards can be placed in Energy Zone
        card_db
            .get_card(card_id)
            .map(|c| c.is_energy())
            .unwrap_or_else(|| false)
    }

    pub fn add_card(&mut self, card_id: i16, card_db: &CardDatabase) -> Result<(), String> {
        // Rule 7.2: Only energy cards can be placed in Energy Zone
        if !card_db
            .get_card(card_id)
            .map(|c| c.is_energy())
            .unwrap_or_else(|| false)
        {
            return Err("Only energy cards can be placed in Energy Zone".to_string());
        }

        // New energy cards start in Active state (Rule 7.4)
        self.journal_touch();
        self.cards.push(card_id);
        self.active_energy_count += 1;
        Ok(())
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
        self.active_energy_count = other.active_energy_count;
    }

    /// Append a card in WAIT state: lands past the active boundary
    /// (`cards[0..active_energy_count]` are active), so the active
    /// count is untouched. The named form of the raw push the
    /// wait-placement sites used (A11/D116) — `add_card` above would
    /// start the card ACTIVE instead.
    pub fn add_card_wait(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Append many WAIT-state cards in iteration order (D194).
    pub fn add_cards_wait(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card_wait(id);
        }
    }

    /// Pop the last card, adjusting the active count only when the
    /// popped card was in the active prefix (D194 — replaces the
    /// raw `cards.pop()` + unconditional decrement at the
    /// zone→energy_deck take site, which decremented even for
    /// waited pops).
    pub fn pop_back(&mut self) -> Option<i16> {
        let idx = self.cards.len().checked_sub(1)?;
        self.journal_touch();
        if idx < self.active_energy_count as usize {
            self.active_energy_count = self.active_energy_count.saturating_sub(1);
        }
        self.cards.pop()
    }

    pub fn active_count(&self) -> u8 {
        self.active_energy_count
    }

    pub fn set_active_count(&mut self, count: u8) {
        self.journal_touch();
        self.active_energy_count = count;
    }

    pub fn add_active(&mut self, delta: u8) {
        self.journal_touch();
        self.active_energy_count = self.active_energy_count.saturating_add(delta);
    }

    pub fn sub_active(&mut self, delta: u8) {
        self.journal_touch();
        self.active_energy_count = self.active_energy_count.saturating_sub(delta);
    }

    pub fn pay_energy(&mut self, amount: u8) -> Result<(), String> {
        // Rule 5.9: Pay energy by decrementing active count
        // log::debug!("pay_energy called: amount={}, active_energy_count={}", amount, self.active_energy_count);

        if self.active_energy_count >= amount {
            self.journal_touch();
            self.active_energy_count -= amount;
            // log::debug!("pay_energy result: success, remaining active_energy_count={}", self.active_energy_count);
            Ok(())
        } else {
            // log::debug!("pay_energy result: failed, active_energy_count={}", self.active_energy_count);
            Err(format!(
                "Could not pay {} energy (only {} active energy available, {} total energy cards)",
                amount,
                self.active_energy_count,
                self.cards.len()
            ))
        }
    }

    pub fn activate_all(&mut self) {
        self.journal_touch();
        // Set all energy cards to active state
        self.active_energy_count = self.cards.len().u8_count();
        // log::debug!("Activated {} energy cards (active_energy_count={})", self.cards.len(), self.active_energy_count);
    }

    /// Push an ACTIVE card while preserving the positional convention:
    /// inserted at the active/wait boundary (not appended — appending an
    /// active card past waited ones would corrupt the prefix).
    pub fn push_active(&mut self, card_id: i16) {
        self.journal_touch();
        let at = (self.active_energy_count as usize).min(self.cards.len());
        self.cards.insert(at, card_id);
        self.active_energy_count = self.active_energy_count.saturating_add(1);
    }

    /// Push a WAITED card: appended past the active prefix (no count change).
    /// NOTE: prefer the batch `set_indices_*` below for multi-index changes —
    /// per-index swaps re-point later indices, which alias under duplicate ids.
    /// Set exactly the given INDICES to waited, preserving relative order:
    /// rebuilds as [still-active in order] ++ [rest in order] and recounts.
    /// Fully positional — duplicate ids are harmless. Indices out of range
    /// are ignored; already-waited indices are no-ops.
    pub fn set_indices_waited(&mut self, indices: &[usize]) {
        self.journal_touch();
        // Two passes into one inline `SmallVec`: the previous version built TWO
        // heap `Vec`s (both `with_capacity(len)`) and then copied their contents
        // back into the zone, so every batch index change paid 3 allocations and
        // 2 full-length copies. A realistic energy zone has <= MAX_ENERGY_CARDS
        // entries, so the rebuild stays on the stack.
        let active = (self.active_energy_count as usize).min(self.cards.len());
        let mut reordered: SmallVec<[i16; MAX_ENERGY_CARDS]> = SmallVec::new();
        for (i, &cid) in self.cards.iter().enumerate() {
            if i < active && !indices.contains(&i) {
                reordered.push(cid);
            }
        }
        let new_active = reordered.len();
        for (i, &cid) in self.cards.iter().enumerate() {
            if !(i < active && !indices.contains(&i)) {
                reordered.push(cid);
            }
        }
        self.cards = reordered;
        self.active_energy_count = new_active.u8_count();
    }

    /// Set exactly the given INDICES to active (mirror of `set_indices_waited`):
    /// rebuilds as [newly + still-active in order] ++ [rest in order].
    pub fn set_indices_active(&mut self, indices: &[usize]) {
        self.journal_touch();
        // Same single-inline-buffer rebuild as `set_indices_waited`.
        let active = (self.active_energy_count as usize).min(self.cards.len());
        let mut reordered: SmallVec<[i16; MAX_ENERGY_CARDS]> = SmallVec::new();
        for (i, &cid) in self.cards.iter().enumerate() {
            if i < active || indices.contains(&i) {
                reordered.push(cid);
            }
        }
        let new_active = reordered.len();
        for (i, &cid) in self.cards.iter().enumerate() {
            if !(i < active || indices.contains(&i)) {
                reordered.push(cid);
            }
        }
        self.cards = reordered;
        self.active_energy_count = new_active.u8_count();
    }

    /// Remove and return the card at `index`, adjusting the counter only when
    /// an actually-active card leaves (positional check BEFORE removal).
    /// Returns None when out of range.
    pub fn remove_at(&mut self, index: usize) -> Option<i16> {
        if index >= self.cards.len() {
            return None;
        }
        self.journal_touch();
        if index < self.active_energy_count as usize {
            self.active_energy_count = self.active_energy_count.saturating_sub(1);
        }
        Some(self.cards.remove(index))
    }

    /// Replace contents + active count together (D196 — llcg clone
    /// convention: active is a prefix of the card list).
    pub fn replace_cards(&mut self, active_count: u8, cards: impl IntoIterator<Item = i16>) {
        self.journal_touch();
        self.cards = cards.into_iter().collect();
        self.active_energy_count = active_count;
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct MainDeck {
    /// Card IDs. **Index 0 = top of deck.** Drawing/peeking reads from index 0.
    /// Pushing to the end (`cards.push()`) adds to the bottom.
    /// To put a card on top, use `cards.insert(0, id)`.
    pub cards: SmallVec<[i16; 64]>,
}

impl Default for MainDeck {
    fn default() -> Self {
        Self::new()
    }
}

impl MainDeck {
    pub fn new() -> Self {
        MainDeck {
            cards: SmallVec::new(),
        }
    }

    /// Permanent diagnostic: one physical card exists once in the game
    /// (`GameState::physical_card_multiset`). Inserting an id the deck already
    /// holds is exactly the shape of the conservation failures this project
    /// has hunted, so report it at the WRITE that causes it instead of at the
    /// later multiset check, where the culprit action is no longer identifiable.
    ///
    /// SILENCED inside a [`SimGuard`]: a determinized world represents N
    /// copies of a card by N entries of one id (across zones too), so a world
    /// legitimately writes an id its deck already holds - measured as the only
    /// source of these lines (one-ply arm 0, solver arm 31, all `copies=1`).
    /// The real game's authority is `physical_card_multiset`, not this probe.
    fn warn_if_duplicate(&self, card_id: i16, op: &str) {
        if SIM_DEPTH.with(|d| d.get()) > 0 {
            return;
        }
        if card_id >= 0 && self.cards.contains(&card_id) {
            let copies = self.cards.iter().filter(|&&c| c == card_id).count();
            log::error!(
                "[DECK_DUP] {} card {} but main_deck already holds it (len={}, copies={})",
                op,
                card_id,
                self.cards.len(),
                copies
            );
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    pub fn shuffle(&mut self) {
        self.journal_touch();
        crate::rng::shuffle_slice(&mut self.cards);
    }

    /// Draw the top card (index 0). Returns None if deck is empty.
    pub fn draw(&mut self) -> Option<i16> {
        if self.cards.is_empty() {
            if MAIN_DECK_DRAW_WARNED.first_call() {
                log::warn!("[EMPTY_DECK_DRAW] main_deck.draw() on EMPTY deck — effect silently does nothing; test setups must stock main_deck");
            }
            None
        } else {
            self.journal_touch();
            Some(self.cards.remove(0))
        }
    }

    /// Draw the bottom card (last index). Returns None if deck is empty.
    pub fn draw_bottom(&mut self) -> Option<i16> {
        if self.cards.is_empty() {
            if MAIN_DECK_DRAW_BOTTOM_WARNED.first_call() {
                log::warn!("[EMPTY_DECK_DRAW] main_deck.draw_bottom() on EMPTY deck — effect silently does nothing; test setups must stock main_deck");
            }
            None
        } else {
            self.journal_touch();
            self.cards.pop()
        }
    }

    /// Place a card on the bottom of the deck (append; index 0 is top).
    /// The named form of `cards.push` for bottom placement (A11/D111):
    /// bottom-placement sites previously went through the raw vec push,
    /// whose bottom semantics live only in the field doc above.
    pub fn add_to_bottom(&mut self, card_id: i16) {
        self.warn_if_duplicate(card_id, "add_to_bottom");
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Append WITHOUT the conservation diagnostic.
    ///
    /// Only for throwaway simulations. A determinization world deliberately
    /// pads by repeating an id until the deck reaches its public size, so the
    /// duplicate is the intended construction - routing that through
    /// `add_to_bottom` made the [DECK_DUP] ERROR (which exists to mark real
    /// conservation failures) fire on correct code.
    pub fn add_to_bottom_simulated(&mut self, card_id: i16) {
        self.cards.push(card_id);
    }

    pub fn draw_multiple(&mut self, count: usize) -> Vec<i16> {
        (0..count).filter_map(|_| self.draw()).collect()
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }

    /// Append many cards to the bottom in iteration order (D193).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_to_bottom(id);
        }
    }

    /// Place a card on the top of the deck (insert at index 0 — the
    /// named form of the raw `cards.insert(0, …)`, D193).
    pub fn add_to_top(&mut self, card_id: i16) {
        self.warn_if_duplicate(card_id, "add_to_top");
        self.journal_touch();
        self.cards.insert(0, card_id);
    }

    /// Insert a card at `index` (panics out of range like
    /// `Vec::insert` — D195).
    pub fn insert_at(&mut self, index: usize, card_id: i16) {
        self.warn_if_duplicate(card_id, "insert_at");
        self.journal_touch();
        self.cards.insert(index, card_id);
    }

    /// Drain cards from `start..` to the end, returning them (D195).
    pub fn drain_from(&mut self, start: usize) -> Vec<i16> {
        self.journal_touch();
        self.cards.drain(start..).collect()
    }

    /// Pop the last card (bottom) (D195).
    pub fn pop_back(&mut self) -> Option<i16> {
        self.journal_touch();
        self.cards.pop()
    }

    /// Remove the card at `index` by swapping the last card into its
    /// place (panics out of range like `Vec::swap_remove` — D195).
    pub fn swap_remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.swap_remove(index)
    }

    /// Discard every card (D194).
    pub fn clear(&mut self) {
        self.journal_touch();
        self.cards.clear();
    }

    /// Replace the whole deck contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; 64]>) {
        self.journal_touch();
        self.cards = cards;
    }

    /// Resize to `len`, filling with `fill` (D196).
    pub fn resize_cards(&mut self, len: usize, fill: i16) {
        self.journal_touch();
        self.cards.resize(len, fill);
    }

    /// Swap two positions (D196 — determinization shuffle path).
    pub fn swap_cards(&mut self, i: usize, j: usize) {
        self.journal_touch();
        self.cards.swap(i, j);
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct EnergyDeck {
    pub cards: SmallVec<[i16; 20]>,
}

impl Default for EnergyDeck {
    fn default() -> Self {
        Self::new()
    }
}

impl EnergyDeck {
    pub fn new() -> Self {
        EnergyDeck {
            cards: SmallVec::new(),
        }
    }

    pub fn draw(&mut self) -> Option<i16> {
        if self.cards.is_empty() {
            if ENERGY_DECK_DRAW_WARNED.first_call() {
                log::warn!("[EMPTY_DECK_DRAW] energy_deck.draw() on EMPTY deck — effect silently does nothing; test setups must stock energy_deck (give_energy fills the ZONE, not the deck)");
            }
            None
        } else {
            self.journal_touch();
            Some(self.cards.remove(0))
        }
    }

    /// Shuffle the energy deck (D197 — named form of the raw
    /// `shuffle_slice(&mut cards)` deck.rs used).
    pub fn shuffle(&mut self) {
        self.journal_touch();
        crate::rng::shuffle_slice(&mut self.cards);
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    /// Add a card to the energy deck (append — `draw` reads index 0, so
    /// appended cards come up last). Named form of the raw push every
    /// other zone already exposes as `add_card` (A11/D112).
    pub fn add_card(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Append many cards in iteration order (D194).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id);
        }
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }

    /// Replace the whole energy-deck contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; 20]>) {
        self.journal_touch();
        self.cards = cards;
    }

    /// Resize to `len`, filling with `fill` (D196).
    pub fn resize_cards(&mut self, len: usize, fill: i16) {
        self.journal_touch();
        self.cards.resize(len, fill);
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Hand {
    // Rule 5.4: Hand - Where cards drawn from main deck are held
    pub cards: SmallVec<[i16; 7]>, // Card IDs - stack-allocated for up to 7 cards
}

impl Default for Hand {
    fn default() -> Self {
        Self::new()
    }
}

impl Hand {
    pub fn new() -> Self {
        Hand {
            cards: SmallVec::new(),
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    pub fn add_card(&mut self, card_id: i16) {
        // Same write-site conservation probe as `MainDeck::warn_if_duplicate`:
        // one physical card exists once in the game, so a hand that already
        // holds this id means some effect put the same card in twice without
        // removing it from its previous zone. Reported here, where the
        // culprit action is still identifiable, not at the later multiset
        // check. Silent inside a simulation, where ids stand for N copies.
        if card_id >= 0
            && SIM_DEPTH.with(|d| d.get()) == 0
            && self.cards.contains(&card_id)
        {
            let copies = self.cards.iter().filter(|&&c| c == card_id).count();
            log::error!(
                "[HAND_DUP] add_card card {} but hand already holds it (len={}, copies={})",
                card_id,
                self.cards.len(),
                copies
            );
            if std::env::var_os("RUST_BACKTRACE").is_some() {
                eprintln!("{}", std::backtrace::Backtrace::force_capture());
            }
        }
        self.journal_touch();
        self.cards.push(card_id);
    }

    pub fn remove_card(&mut self, index: usize) -> Option<i16> {
        if index < self.cards.len() {
            self.journal_touch();
            Some(self.cards.remove(index))
        } else {
            None
        }
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191; distinct
    /// from the bounds-checked `remove_card` above).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }

    /// Take every card, leaving the hand empty (D193).
    pub fn take_all(&mut self) -> SmallVec<[i16; 7]> {
        self.journal_touch();
        core::mem::take(&mut self.cards)
    }

    /// Discard every card (D194).
    pub fn clear(&mut self) {
        self.journal_touch();
        self.cards.clear();
    }

    /// Append many cards in iteration order (D193).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id);
        }
    }

    /// Drop cards satisfying `keep == false` (D193).
    pub fn retain_cards(&mut self, keep: impl FnMut(&mut i16) -> bool) {
        self.journal_touch();
        self.cards.retain(keep);
    }

    /// Insert a card at `index` (panics out of range like
    /// `Vec::insert` — D195).
    pub fn insert_at(&mut self, index: usize, card_id: i16) {
        self.journal_touch();
        self.cards.insert(index, card_id);
    }

    /// Replace the whole hand contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; 7]>) {
        self.journal_touch();
        self.cards = cards;
    }

    /// Resize to `len`, filling with `fill` (D196).
    pub fn resize_cards(&mut self, len: usize, fill: i16) {
        self.journal_touch();
        self.cards.resize(len, fill);
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Waitroom {
    // Rule 5.5: Waitroom - Where used cards are placed
    // Used for refresh when main deck is empty
    pub cards: SmallVec<[i16; 30]>, // Card IDs - stack-allocated for typical sizes
}

impl Default for Waitroom {
    fn default() -> Self {
        Self::new()
    }
}

impl Waitroom {
    pub fn new() -> Self {
        Waitroom {
            cards: SmallVec::new(),
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    pub fn add_card(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Append many cards in iteration order (D193).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id);
        }
    }

    /// Drop cards satisfying `keep == false` (D193).
    pub fn retain_cards(&mut self, keep: impl FnMut(&mut i16) -> bool) {
        self.journal_touch();
        self.cards.retain(keep);
    }

    /// Insert a card at `index` (panics out of range like
    /// `Vec::insert` — D195).
    pub fn insert_at(&mut self, index: usize, card_id: i16) {
        self.journal_touch();
        self.cards.insert(index, card_id);
    }

    /// Pop the last card (D195).
    pub fn pop_back(&mut self) -> Option<i16> {
        self.journal_touch();
        self.cards.pop()
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }

    pub fn take_all(&mut self) -> SmallVec<[i16; 30]> {
        self.journal_touch();
        core::mem::take(&mut self.cards)
    }

    /// Replace the whole waitroom contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; 30]>) {
        self.journal_touch();
        self.cards = cards;
    }

    pub fn shuffle(&mut self) {
        self.journal_touch();
        crate::rng::shuffle_slice(&mut self.cards);
    }

    pub fn remove_card(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.retain(|c| *c != card_id);
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct SuccessLiveCardZone {
    // Rule 5.6: Success Live Card Zone - Where won live cards are placed
    // Victory condition: 3 cards in this zone
    pub cards: SmallVec<[i16; 3]>, // Card IDs - stack-allocated for victory condition (max 3)
}

impl Default for SuccessLiveCardZone {
    fn default() -> Self {
        Self::new()
    }
}

impl SuccessLiveCardZone {
    pub fn new() -> Self {
        SuccessLiveCardZone {
            cards: SmallVec::new(),
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    pub fn add_card(&mut self, card_id: i16) {
        self.journal_touch();
        self.cards.push(card_id);
    }

    /// Append many cards in iteration order (D194).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id);
        }
    }

    /// Replace the whole success-zone contents (D196).
    pub fn replace_cards(&mut self, cards: SmallVec<[i16; 3]>) {
        self.journal_touch();
        self.cards = cards;
    }

    /// Discard every card (D196).
    pub fn clear(&mut self) {
        self.journal_touch();
        self.cards.clear();
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ExclusionZone {
    // Rule 5.7: Exclusion Zone - Where excluded cards are placed
    pub cards: SmallVec<[i16; 10]>, // Card IDs - stack-allocated for up to 10 cards
}

impl Default for ExclusionZone {
    fn default() -> Self {
        Self::new()
    }
}

impl ExclusionZone {
    pub fn new() -> Self {
        ExclusionZone {
            cards: SmallVec::new(),
        }
    }

    /// Reset to `other` reusing live buffers (D197 journal restore).
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
    }

    pub fn add_card(&mut self, card_id: i16, _face_up: bool) {
        self.journal_touch();
        // Face state tracking moved to GameState modifiers
        self.cards.push(card_id);
    }

    /// Append many cards in iteration order (D194).
    pub fn add_cards(&mut self, ids: impl IntoIterator<Item = i16>) {
        for id in ids {
            self.add_card(id, true);
        }
    }

    /// Remove and return the card at `index` (panics out of range,
    /// like the raw `cards.remove` this replaces — D191).
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.cards.remove(index)
    }
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ResolutionZone {
    // Rule 5.8: Resolution Zone - Temporary holding area for cards being resolved
    pub cards: SmallVec<[i16; 10]>, // Card IDs - stack-allocated for up to 10 cards
    pub owners: SmallVec<[u8; 10]>,
}

impl ResolutionZone {
    pub fn new() -> Self {
        ResolutionZone {
            cards: SmallVec::new(),
            owners: SmallVec::new(),
        }
    }

    /// Owner defaults to seat 0 (P1) — prefer `add_card_for_owner`
    /// whenever the owner is known (determinization does, via the
    /// observation's parallel owners vec, C8).
    pub fn add_card(&mut self, card_id: i16) {
        self.add_card_for_owner(card_id, 0);
    }

    /// Reset to `other` reusing live buffers (D197 journal restore):
    /// both parallel vecs.
    pub fn clone_from_reset(&mut self, other: &Self) {
        self.cards.clone_from(&other.cards);
        self.owners.clone_from(&other.owners);
    }

    /// Take the whole zone, leaving an empty one (D197 — named form
    /// of the `mem::take` performance-phase site).
    pub fn take_zone(&mut self) -> ResolutionZone {
        self.journal_touch();
        core::mem::take(self)
    }

    pub fn add_card_for_owner(&mut self, card_id: i16, owner: u8) {
        self.journal_touch();
        self.cards.push(card_id);
        self.owners.push(owner);
    }

    pub fn swap_slots(&mut self, left_slot: usize, right_slot: usize) -> Result<(), String> {
        if left_slot == right_slot {
            return Err("Cannot swap the same Resolution Zone slot".to_string());
        }
        self.cards
            .get(left_slot)
            .ok_or_else(|| "Left Resolution Zone slot is out of bounds".to_string())?;
        self.cards
            .get(right_slot)
            .ok_or_else(|| "Right Resolution Zone slot is out of bounds".to_string())?;
        self.owners
            .get(left_slot)
            .ok_or_else(|| "Left Resolution Zone slot has no owner".to_string())?;
        self.owners
            .get(right_slot)
            .ok_or_else(|| "Right Resolution Zone slot has no owner".to_string())?;

        self.journal_touch();
        self.cards.swap(left_slot, right_slot);
        self.owners.swap(left_slot, right_slot);
        Ok(())
    }

    pub fn clear(&mut self) -> SmallVec<[i16; 10]> {
        self.journal_touch();
        self.owners.clear();
        core::mem::take(&mut self.cards)
    }

    /// Remove and return the card at `index` together with its owner
    /// tag (D191: keeps the parallel vecs aligned, which the raw
    /// `cards.remove` did not). Panics out of range like `Vec::remove`.
    pub fn remove_at(&mut self, index: usize) -> i16 {
        self.journal_touch();
        self.owners.remove(index);
        self.cards.remove(index)
    }
}

/// Every zone's `len`/`is_empty` is the same forward to its `cards` vector, so
/// they are generated once here rather than copy-pasted into six `impl` blocks.
macro_rules! impl_zone_len_is_empty {
    ($($zone:ty),+ $(,)?) => {
        $(
            impl $zone {
                pub fn len(&self) -> usize {
                    self.cards.len()
                }

                pub fn is_empty(&self) -> bool {
                    self.cards.is_empty()
                }
            }
        )+
    };
}

impl_zone_len_is_empty!(
    LiveCardZone,
    MainDeck,
    Hand,
    Waitroom,
    SuccessLiveCardZone,
    ResolutionZone,
);

impl_zone_op_journal!(
    Stage => Stage,
    LiveCardZone => LiveCardZone,
    EnergyZone => EnergyZone,
    MainDeck => MainDeck,
    EnergyDeck => EnergyDeck,
    Hand => Hand,
    Waitroom => Waitroom,
    SuccessLiveCardZone => SuccessLiveCardZone,
    ExclusionZone => ExclusionZone,
    ResolutionZone => ResolutionZone,
);
