// Game setup and initialization functions
// This module contains shared game setup logic used by both the web server and bot modules

use crate::ability::enums::ZoneId;
use crate::core::constants::CountCast;
use crate::core::runtime_flags::action_display_enabled;
use crate::ability::types::Choice;
use crate::card::Card;
use crate::game_state::GameState;
use crate::game_state::{GameResult, Phase};
use crate::turn::TurnEngine;
use crate::zones::MemberArea;
use crate::types::ArcStr;
use crate::{Arc, HashSet};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};
#[cfg(not(feature = "no_std"))]
use std::vec::Vec;

/// Area label in both languages from ONE table. Previously two
/// copy-pasted matches (`area_label_en` / `area_label_ja`) that could
/// drift apart; the `ja` flag selects the column like describe.rs's
/// `*_inner` helpers.
fn area_label_inner(area: &str, ja: bool) -> &str {
    match (area, ja) {
        ("left" | "left_side", false) => "Left",
        ("center", false) => "Center",
        ("right" | "right_side", false) => "Right",
        ("left" | "left_side", true) => "左",
        ("center", true) => "センター",
        ("right" | "right_side", true) => "右",
        (other, _) => other,
    }
}

pub fn area_label_en(area: &str) -> &str {
    area_label_inner(area, false)
}

pub fn area_label_ja(area: &str) -> &str {
    area_label_inner(area, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub enum ActionType {
    Pass,
    RockChoice,           // Q16: RPS - choose Rock
    PaperChoice,          // Q16: RPS - choose Paper
    ScissorsChoice,       // Q16: RPS - choose Scissors
    ChooseFirstAttacker,  // Q16: RPS winner chooses to go first
    ChooseSecondAttacker, // Q16: RPS winner chooses to go second
    MulliganHeader,
    SelectMulligan,
    ConfirmMulligan,
    SkipMulligan,
    LiveCardHeader,
    SelectLiveCard,
    ConfirmLiveCardSet,
    SkipLiveCardSet,
    PlayMemberToStage,
    UseAbility,
    SetLiveCard,
    FinishLiveCardSet,
    DrawCard,
    // Choice action types for ability cost/effect prompts
    ChoiceDecision,
    ChoiceSelect,
    ChoiceSkip,
    ChoiceOption,
    ChoicePosition,
    EnergyCharge,
    PassRemaining,
    Concede,
}

impl ActionType {
    /// Every variant, in declaration order.
    ///
    /// Exists so counts can be checked against the enum instead of a
    /// hand-copied number (the NN's action-type table is the first user). A
    /// variant added to the enum but not here is caught by
    /// `unit_tests::action_type_encoding_tests`.
    pub const ALL: &'static [ActionType] = &[
        ActionType::Pass,
        ActionType::RockChoice,
        ActionType::PaperChoice,
        ActionType::ScissorsChoice,
        ActionType::ChooseFirstAttacker,
        ActionType::ChooseSecondAttacker,
        ActionType::MulliganHeader,
        ActionType::SelectMulligan,
        ActionType::ConfirmMulligan,
        ActionType::SkipMulligan,
        ActionType::LiveCardHeader,
        ActionType::SelectLiveCard,
        ActionType::ConfirmLiveCardSet,
        ActionType::SkipLiveCardSet,
        ActionType::PlayMemberToStage,
        ActionType::UseAbility,
        ActionType::SetLiveCard,
        ActionType::FinishLiveCardSet,
        ActionType::DrawCard,
        ActionType::ChoiceDecision,
        ActionType::ChoiceSelect,
        ActionType::ChoiceSkip,
        ActionType::ChoiceOption,
        ActionType::ChoicePosition,
        ActionType::EnergyCharge,
        ActionType::PassRemaining,
        ActionType::Concede,
    ];
}

impl core::fmt::Display for ActionType {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            ActionType::Pass => write!(f, "pass"),
            ActionType::RockChoice => write!(f, "rock_choice"),
            ActionType::PaperChoice => write!(f, "paper_choice"),
            ActionType::ScissorsChoice => write!(f, "scissors_choice"),
            ActionType::ChooseFirstAttacker => write!(f, "choose_first_attacker"),
            ActionType::ChooseSecondAttacker => write!(f, "choose_second_attacker"),
            ActionType::MulliganHeader => write!(f, "mulligan_header"),
            ActionType::SelectMulligan => write!(f, "select_mulligan"),
            ActionType::ConfirmMulligan => write!(f, "confirm_mulligan"),
            ActionType::SkipMulligan => write!(f, "skip_mulligan"),
            ActionType::LiveCardHeader => write!(f, "live_card_header"),
            ActionType::SelectLiveCard => write!(f, "select_live_card"),
            ActionType::ConfirmLiveCardSet => write!(f, "confirm_live_card_set"),
            ActionType::SkipLiveCardSet => write!(f, "skip_live_card_set"),
            ActionType::PlayMemberToStage => write!(f, "play_member_to_stage"),
            ActionType::UseAbility => write!(f, "use_ability"),
            ActionType::SetLiveCard => write!(f, "set_live_card"),
            ActionType::FinishLiveCardSet => write!(f, "finish_live_card_set"),
            ActionType::DrawCard => write!(f, "draw_card"),
            ActionType::ChoiceDecision => write!(f, "decision"),
            ActionType::ChoiceSelect => write!(f, "select_card"),
            ActionType::ChoiceSkip => write!(f, "select_skip"),
            ActionType::ChoiceOption => write!(f, "choose_option"),
            ActionType::ChoicePosition => write!(f, "select_position"),
            ActionType::EnergyCharge => write!(f, "energy_charge"),
            ActionType::PassRemaining => write!(f, "pass_remaining"),
            ActionType::Concede => write!(f, "concede"),
        }
    }
}

impl ActionType {
    /// Wire tag used by the 3DS multiplayer protocol (see `ActionSync::to_bytes`).
    /// Kept on the engine so the mapping stays in one place and breaks loudly
    /// (exhaustive match) if a new variant is added.
    pub fn to_tag(&self) -> u16 {
        match self {
            ActionType::RockChoice => 0,
            ActionType::PaperChoice => 1,
            ActionType::ScissorsChoice => 2,
            ActionType::ChooseFirstAttacker => 3,
            ActionType::SelectMulligan => 4,
            ActionType::SkipMulligan => 5,
            ActionType::PlayMemberToStage => 6,
            ActionType::SetLiveCard => 7,
            ActionType::FinishLiveCardSet => 8,
            ActionType::DrawCard => 24,
            ActionType::EnergyCharge => 9,
            ActionType::ChoiceDecision => 10,
            ActionType::ChoiceSelect => 11,
            ActionType::ChoiceSkip => 12,
            ActionType::ChoiceOption => 13,
            ActionType::ChoicePosition => 14,
            ActionType::UseAbility => 15,
            ActionType::ChooseSecondAttacker => 16,
            ActionType::ConfirmMulligan => 17,
            ActionType::SelectLiveCard => 18,
            ActionType::ConfirmLiveCardSet => 19,
            ActionType::SkipLiveCardSet => 20,
            ActionType::PassRemaining => 21,
            ActionType::Pass => 22,
            ActionType::Concede => 23,
            // Non-wire variants (menu headers) have no tag.
            ActionType::MulliganHeader | ActionType::LiveCardHeader => 0,
        }
    }

    /// Inverse of [`ActionType::to_tag`]. Unknown tags decode to `Pass`.
    pub fn from_tag(tag: u16) -> ActionType {
        match tag {
            0 => ActionType::RockChoice,
            1 => ActionType::PaperChoice,
            2 => ActionType::ScissorsChoice,
            3 => ActionType::ChooseFirstAttacker,
            4 => ActionType::SelectMulligan,
            5 => ActionType::SkipMulligan,
            6 => ActionType::PlayMemberToStage,
            7 => ActionType::SetLiveCard,
            8 => ActionType::FinishLiveCardSet,
            9 => ActionType::EnergyCharge,
            10 => ActionType::ChoiceDecision,
            11 => ActionType::ChoiceSelect,
            12 => ActionType::ChoiceSkip,
            13 => ActionType::ChoiceOption,
            14 => ActionType::ChoicePosition,
            15 => ActionType::UseAbility,
            16 => ActionType::ChooseSecondAttacker,
            17 => ActionType::ConfirmMulligan,
            18 => ActionType::SelectLiveCard,
            19 => ActionType::ConfirmLiveCardSet,
            20 => ActionType::SkipLiveCardSet,
            21 => ActionType::PassRemaining,
            22 => ActionType::Pass,
            23 => ActionType::Concede,
            24 => ActionType::DrawCard,
            _ => ActionType::Pass,
        }
    }
}

impl core::str::FromStr for ActionType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pass" => Ok(ActionType::Pass),
            "rock_choice" => Ok(ActionType::RockChoice),
            "paper_choice" => Ok(ActionType::PaperChoice),
            "scissors_choice" => Ok(ActionType::ScissorsChoice),
            "choose_first_attacker" => Ok(ActionType::ChooseFirstAttacker),
            "choose_second_attacker" => Ok(ActionType::ChooseSecondAttacker),
            "mulligan_header" => Ok(ActionType::MulliganHeader),
            "select_mulligan" => Ok(ActionType::SelectMulligan),
            "confirm_mulligan" => Ok(ActionType::ConfirmMulligan),
            "skip_mulligan" => Ok(ActionType::SkipMulligan),
            "live_card_header" => Ok(ActionType::LiveCardHeader),
            "select_live_card" => Ok(ActionType::SelectLiveCard),
            "confirm_live_card_set" => Ok(ActionType::ConfirmLiveCardSet),
            "skip_live_card_set" => Ok(ActionType::SkipLiveCardSet),
            "play_member_to_stage" => Ok(ActionType::PlayMemberToStage),
            "use_ability" => Ok(ActionType::UseAbility),
            "set_live_card" => Ok(ActionType::SetLiveCard),
            "finish_live_card_set" => Ok(ActionType::FinishLiveCardSet),
            "draw_card" => Ok(ActionType::DrawCard),
            "decision" => Ok(ActionType::ChoiceDecision),
            "select_card" => Ok(ActionType::ChoiceSelect),
            "select_skip" => Ok(ActionType::ChoiceSkip),
            "choose_option" => Ok(ActionType::ChoiceOption),
            "select_position" => Ok(ActionType::ChoicePosition),
            "energy_charge" => Ok(ActionType::EnergyCharge),
            "pass_remaining" => Ok(ActionType::PassRemaining),
            "concede" => Ok(ActionType::Concede),
            _ => Err(format!("Unknown action type: {}", s)),
        }
    }
}

macro_rules! action_desc {
    ($($arg:tt)*) => {{
        if cfg!(not(feature = "profiling")) && action_display_enabled() {
            format!($($arg)*)
        } else {
            String::new()
        }
    }};
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct Action {
    pub description: String,
    #[cfg_attr(
        feature = "serde_support",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub description_ja: Option<String>,
    pub action_type: ActionType,
    pub parameters: Option<ActionParameters>,
    #[cfg_attr(
        feature = "serde_support",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub selected: Option<bool>,
}

impl Action {
    pub fn with_ja(mut self, ja: impl Into<String>) -> Self {
        if action_display_enabled() {
            self.description_ja = Some(ja.into());
        }
        self
    }

    /// Resolve the display text for a UI language. Japanese falls back to
    /// the English description when no translation exists; every other
    /// language shows English (extension point: add `description_<code>`
    /// fields and match them here when a third language ships).
    pub fn display_desc_for(&self, lang: crate::game::language::Lang) -> &str {
        if lang == crate::game::language::Lang::Japanese {
            self.description_ja.as_deref().unwrap_or(&self.description)
        } else {
            &self.description
        }
    }

    pub fn display_desc(&self, is_ja: bool) -> &str {
        self.display_desc_for(if is_ja {
            crate::game::language::Lang::Japanese
        } else {
            crate::game::language::Lang::English
        })
    }
}

/// The display-only half of [`ActionParameters`].
///
/// These four fields are read by the UI, the web layer and debug dumps, never
/// by the play/search loop, yet as inline `Option<String>`s they cost 96 bytes
/// in every action - even in headless bot play where all of them are `None`.
/// Boxed behind one `Option` (see `ActionParameters::display`) the hot struct
/// pays 8 bytes instead. Access is transparent: `ActionParameters` derefs to
/// this struct, so `params.card_name` keeps working, and a write allocates the
/// box on demand.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde_support", serde(default))]
pub struct DisplayFields {
    pub stage_area: Option<String>, // "left", "center", "right"
    pub card_name: Option<String>,
    pub card_no: Option<String>,
    #[cfg_attr(
        feature = "serde_support",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub source_ability: Option<String>, // Full ability text block (for display)
}

impl DisplayFields {
    fn is_empty(&self) -> bool {
        self.stage_area.is_none()
            && self.card_name.is_none()
            && self.card_no.is_none()
            && self.source_ability.is_none()
    }
}

/// Flattened serialization of the display half that keeps the pre-boxing wire
/// shape byte-for-byte: when the box is absent the fields are still written
/// (as `null`, except `source_ability` which keeps its `skip_serializing_if`),
/// exactly as the four inline `Option<String>` fields used to.
#[cfg(feature = "serde_support")]
fn serialize_display<S: serde::Serializer>(
    display: &Option<Box<DisplayFields>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match display {
        Some(fields) => fields.as_ref().serialize(serializer),
        None => DisplayFields::default().serialize(serializer),
    }
}

/// Shared empty display half, returned by `ActionParameters::deref` when the
/// box was never allocated (the common headless case) so reads never panic.
static EMPTY_DISPLAY_FIELDS: DisplayFields = DisplayFields {
    stage_area: None,
    card_name: None,
    card_no: None,
    source_ability: None,
};

impl core::ops::Deref for ActionParameters {
    type Target = DisplayFields;
    #[inline]
    fn deref(&self) -> &DisplayFields {
        self.display.as_deref().unwrap_or(&EMPTY_DISPLAY_FIELDS)
    }
}

impl core::ops::DerefMut for ActionParameters {
    #[inline]
    fn deref_mut(&mut self) -> &mut DisplayFields {
        self.display.get_or_insert_with(Default::default)
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct ActionParameters {
    pub card_id: Option<i16>,      // Database card ID - reliable identifier
    pub card_index: Option<usize>, // Array position - kept for backward compatibility
    pub card_indices: Option<smallvec::SmallVec<[usize; 2]>>, // For selecting multiple cards (e.g., live cards); the 1-2 element cases (a hand index, a double-baton area pair) stay inline so the hot generation paths never touch the heap
    #[cfg_attr(feature = "serde_support", serde(skip))]
    pub stage_area_index: Option<u8>,
    pub use_baton_touch: Option<bool>, // Whether to use baton touch cost reduction
    pub ability_index: Option<usize>, // Which ability on the card (for use_ability actions)
    pub base_cost: Option<u8>,
    pub final_cost: Option<u8>,
    pub available_areas: Option<Arc<Vec<AreaInfo>>>,
    pub double_baton_pairs: Option<Arc<Vec<DoubleBatonPair>>>, // Available double baton pair+placement options
    #[cfg_attr(
        feature = "serde_support",
        serde(skip_serializing_if = "Option::is_none")
    )]
    pub disabled: Option<bool>, // Card is visible but not selectable (greyscale)
    /// Display-only fields, boxed (see [`DisplayFields`]). `None` in headless
    /// play. Serde keeps the historical flat wire shape: the boxed struct's
    /// fields are flattened into this object.
    #[cfg_attr(
        feature = "serde_support",
        serde(flatten, serialize_with = "serialize_display")
    )]
    pub display: Option<Box<DisplayFields>>,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AreaInfo {
    pub area: ArcStr,
    pub available: bool,
    pub cost: u8,
    pub is_baton_touch: bool,
    pub existing_member_name: Option<ArcStr>,
}

#[derive(Clone, Copy)]
struct DoubleBatonOption {
    areas: [MemberArea; 2],
    placement: MemberArea,
    cost: u8,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct DoubleBatonPair {
    pub areas: Vec<String>, // The 2 members to replace (e.g., ["left", "center"])
    pub placement: String,  // Where the card ends up (e.g., "left")
    pub cost: u8,           // Effective cost after both cost reductions
}

/// Build two (unshuffled) deck templates from card-number lists, with default
/// energy cards added.
/// Every engine bin previously inlined this same 6-step block; callers clone + shuffle
/// templates per game as needed.
pub fn build_two_decks(
    db: &mut crate::compat::Arc<crate::card::CardDatabase>,
    n1: &[String],
    n2: &[String],
) -> Result<(crate::deck_builder::Deck, crate::deck_builder::Deck), String> {
    // NOTE: `db` must be the caller's own uniquely-referenced Arc, passed as
    // `&mut`. The deck builders register per-copy card IDs via
    // `Arc::make_mut`, which silently deep-clones a shared Arc and throws the
    // copies away — leaving decks full of dangling card IDs if a temporary
    // clone is used here (that bug made every bin-built game unplayable).
    //
    // Every number must resolve. `build_deck_from_database` skips unknown
    // numbers with only a debug log, which turns a typo or a base number
    // without its rarity suffix into a SHORTER deck with no error: a 60-card
    // list built as 52 cards with ZERO live cards, and the resulting game
    // never ended (measured: 255 turns, no live ever in hand). A deck that
    // silently is not the deck you asked for invalidates every number
    // measured from it, so this is a hard error.
    for (label, numbers) in [("P1", n1), ("P2", n2)] {
        let missing: Vec<&str> = numbers
            .iter()
            .filter(|no| db.get_card_id(no).is_none())
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            let mut unique = missing.clone();
            unique.sort_unstable();
            unique.dedup();
            return Err(format!(
                "{label} deck: {} card number(s) not in the database ({} distinct): {:?}",
                missing.len(),
                unique.len(),
                &unique[..unique.len().min(6)]
            ));
        }
    }
    use crate::deck_builder::DeckBuilder;
    let mut t1 = DeckBuilder::build_deck_from_database(db, n1.to_vec())
        .map_err(|e| format!("P1 deck: {e}"))?;
    let mut t2 = DeckBuilder::build_deck_from_database(db, n2.to_vec())
        .map_err(|e| format!("P2 deck: {e}"))?;
    DeckBuilder::add_default_energy_cards_from_database(&mut t1, db).ok();
    DeckBuilder::add_default_energy_cards_from_database(&mut t2, db).ok();
    Ok((t1, t2))
}

pub fn setup_game(game_state: &mut GameState) {
    // Rule 6.2: Pre-Game Procedure
    // Rule 6.2.1.7: Each player moves top 3 cards of energy deck to energy zone
    crate::turn::TurnEngine::setup_initial_energy(game_state);
    // Start at RockPaperScissors phase - player will choose RPS option
    game_state.current_phase = crate::game_state::Phase::RockPaperScissors;
}

/// Returns true for phases that the engine advances automatically with no user input.
pub fn is_automatic_phase(game_state: &GameState) -> bool {
    matches!(
        game_state.current_phase,
        crate::game_state::Phase::Active
            | crate::game_state::Phase::Energy
            | crate::game_state::Phase::Draw
            | crate::game_state::Phase::FirstAttackerPerformance
            | crate::game_state::Phase::SecondAttackerPerformance
            | crate::game_state::Phase::LiveVictoryDetermination
    )
}

/// Advance exactly one automatic phase (no pending choice), returning true if
/// it did. Semantics identical to the inline `if !has_pending_choice { match
/// phase { auto => advance; continue } }` blocks each engine bin used to carry.
pub fn auto_advance_one(game_state: &mut GameState) -> bool {
    if game_state.has_pending_choice()
        || game_state.game_result != crate::game_state::GameResult::Ongoing
    {
        return false;
    }
    if is_automatic_phase(game_state) {
        crate::turn::TurnEngine::advance_phase(game_state);
        true
    } else {
        false
    }
}

/// Returns true for the live-card-set phases (user must act, but it's a distinct
/// kind of "must stop" from a normal human-decision phase).
pub fn is_live_card_set_phase(game_state: &GameState) -> bool {
    matches!(
        game_state.current_phase,
        crate::game_state::Phase::LiveCardSetFirstAttacker
            | crate::game_state::Phase::LiveCardSetSecondAttacker
    )
}

/// Drives the engine forward through all automatic phases until it reaches
/// a phase that requires user input (Main, Mulligan, LiveCardSet, etc.)
/// or a pending ability choice appears.
/// This is identical to the logic used by web_server.rs.
///
/// Returns `true` when the state reached a settled point — a pending choice, a
/// non-automatic phase, or a decided game that has no further transition.
/// Returns `false` only if the iteration guard tripped, which means an automatic
/// phase kept re-entering itself without progress; callers that care can treat
/// that as a stall instead of relying on the log line alone.
pub fn settle_single_player_state(game_state: &mut GameState) -> bool {
    let mut iters = 0u32;
    // NOTE: batching `check_timing` to once per settle was tried here and REMOVED. It
    // passed the whole suite, then shifted game trajectories by 34% (203,886 -> 134,482
    // actions), so the per-phase validations `advance_phase` performs are load-bearing, not
    // conventional.
    //
    // A leftover of that experiment then cost more than the experiment ever promised: the
    // `batched` flag and its trailing `check_timing` call stayed in this function after the
    // per-phase call sites were restored, so every settle ran an EXTRA full validation on
    // top of the per-arm ones. Measured at ~177k redundant `check_timing` calls per
    // 80-game sweep, ~5.7 us each — roughly a second of pure waste, and it inflated the
    // `check_timing` / `recalculate_constants` figures that the round's profiling was
    // reasoning about. A reverted change that leaves its scaffolding behind is worse than
    // the change.
    // NO extra `check_timing` here. `advance_phase` ends each of its five phase arms with
    // one, and that is the right place: the arms genuinely changed state.
    //
    // A batching experiment moved the validation to once per settle, suppressing the
    // per-arm calls and compensating here. It was written off on a 34% trajectory shift
    // which was cross-process noise, so it got a proper in-process interleaved A/B — and
    // measured as a 36% REGRESSION (4.337 s batched against 3.190 s unbatched). The
    // reasoning behind it was simply wrong: `settle_single_player_state` is called more
    // often than `advance_phase`, so "one check per settle" costs more than "one check per
    // phase arm", not less. Total actions differ by 0.04%, so nothing depends on it and
    // the unbatched form is both faster and closer to the original code.
    loop {
        iters += 1;
        if iters > 500 {
            log::error!(
                "infinite-loop guard hit after 500 iters, phase={:?}",
                game_state.current_phase
            );
            return false;
        }
        if game_state.has_pending_choice() {
            return true;
        }
        if game_state.pending_performance.is_some() {
            // Parked performance: the choice-park case already returned
            // above; this stops settle from resuming a replay-parked
            // performance (no pending choice) inside the same settle.
            return true;
        }
        if !is_automatic_phase(game_state) {
            return true;
        }
        let phase_before = game_state.current_phase;
        let turn_before = game_state.turn_number;
        crate::turn::TurnEngine::advance_phase(game_state);
        // A decided game whose current phase has no further transition would
        // otherwise re-enter the same arm until the guard tripped. The
        // LiveVictoryDetermination arm returns immediately once the result is
        // decided — deliberately, so the UI keeps showing "Live Result" — which
        // makes it a stable terminal phase, not a phase that still has work.
        // An advance that moves neither the phase nor the turn while the game is
        // over therefore means "settled", and stopping here is the only change:
        // the 500 no-op advances had no side effects, they just burned work and
        // logged an ERROR per call (measured 4 times in one full-suite run).
        if phase_before == game_state.current_phase
            && turn_before == game_state.turn_number
            && (game_state.game_ended
                || game_state.game_result != crate::game_state::GameResult::Ongoing)
        {
            return true;
        }
    }
}

/// Advance automatic phases until a human choice is needed or game ends.
/// Used by all platform main loops after executing an action.
pub fn settle_auto(gs: &mut GameState) {
    for i in 0..500 {
        if gs.has_pending_choice() || gs.game_result != GameResult::Ongoing {
            break;
        }
        // RPS / first-attacker are NOT automatic: `advance_phase` has no arm
        // for them (its match ends in `_ => {}`), so including them spun 500
        // no-op advances and logged [SETTLE_AUTO_CAP] on a normal opening.
        // Their actions are offered by `generate_possible_actions`, and the
        // sibling `settle_single_player_state` stops here too.
        if is_automatic_phase(gs) {
            TurnEngine::advance_phase(gs);
        } else {
            break;
        }
        if i == 499 {
            // The 500-iteration cap tripped: the auto-advance loop is spinning
            // without reaching a decision or a terminal result. Log the state
            // so the spinning phase/choice is diagnosable from RUST_LOG alone.
            log::debug!(
                "[SETTLE_AUTO_CAP] phase={:?} turn={} pending_choice={} result={:?} rule_log={}",
                gs.current_phase,
                gs.turn_number,
                gs.has_pending_choice(),
                gs.game_result,
                gs.rule_log.len()
            );
        }
    }
}

fn stage_area_from_parameters(params: &ActionParameters) -> Option<MemberArea> {
    params
        .stage_area_index
        .and_then(|index| MemberArea::from_index(index as usize))
        .or_else(|| params.stage_area.as_deref()?.parse().ok())
}

/// The LAST run of ASCII digits in `s`, parsed.
///
/// `s.matches(char::is_numeric).next_back()` yields the last numeric
/// CHARACTER, so a two-digit maximum was misread ("Draw up to 10 cards" ->
/// 0, and an order prompt for 10 cards produced an empty menu).
fn last_number<T: core::str::FromStr>(s: &str) -> Option<T> {
    let end = s.rfind(|c: char| c.is_ascii_digit())?;
    let start = s[..=end]
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |i| i + 1);
    s[start..=end].parse().ok()
}

/// Execute a game action extracted from the action parameters.
/// Returns Ok(()) on success, Err(message) on failure. Always resets loop detection.
pub fn execute_action(gs: &mut GameState, action: &Action) -> Result<(), String> {
    record_action_history(gs, action);
    if action.action_type == ActionType::Concede {
        let result = gs.concede(gs.active_player_index());
        gs.reset_loop_detection();
        return result;
    }
    let (card_id, card_indices, stage_area, use_baton_touch, ability_index) = action
        .parameters
        .as_ref()
        .map(|p| {
            (
                p.card_id,
                p.card_indices.clone(),
                stage_area_from_parameters(p),
                p.use_baton_touch,
                p.ability_index,
            )
        })
        .unwrap_or((None, None, None, None, None));
    let result = TurnEngine::execute_main_phase_action_with_ability_index(
        gs,
        &action.action_type,
        card_id,
        card_indices,
        stage_area,
        use_baton_touch,
        ability_index,
    );
    if result.is_ok()
        // Speculative bot simulations clear `game_state_history` when they are
        // cloned and never read it, so a full 20-zone hash + O(n) history scan
        // per action can only buy a Rule 12-1 protocol that cannot fire within
        // a search horizon. Real turns still record every boundary.
        && !crate::core::runtime_flags::is_search_quiet()
        && !gs.has_pending_choice()
        && !matches!(
            action.action_type,
            ActionType::RockChoice | ActionType::PaperChoice | ActionType::ScissorsChoice
        )
    {
        gs.record_action_boundary(action.action_type);
    }
    result
}

pub fn execute_action_for_player(
    gs: &mut GameState,
    action: &Action,
    player_id: u8,
) -> Result<(), String> {
    if action.action_type == ActionType::Concede {
        let result = gs.concede(player_id);
        gs.reset_loop_detection();
        result
    } else {
        execute_action(gs, action)
    }
}

/// Record one executed decision into the observation history ring (obs v2).
///
/// The acting seat mirrors the collector's `me` determination exactly
/// (`can_player_act`, falling back to the active player): a pending CHOICE can
/// belong to the non-active player, so `active_player()` alone would
/// mis-attribute steps — the same trap `bot_arena::decision_player` exists to
/// avoid. Concede and RPS gestures are recorded too: the RPS gestures carry no
/// information (blind simultaneous picks) but keep the stream monotone, and a
/// concede ends the game.
fn record_action_history(gs: &mut GameState, action: &Action) {
    use crate::core::game_state::HistoryEvent;
    let seat = if gs.can_player_act(0) {
        0u8
    } else if gs.can_player_act(1) {
        1
    } else if gs.active_player().id == gs.player1.id {
        0
    } else {
        1
    };
    let card = action
        .parameters
        .as_ref()
        .and_then(|p| p.card_id)
        .unwrap_or(-1);
    #[cfg(not(feature = "no_std"))]
    let action_type = crate::bot::encoding::action_type_index(&action.action_type)
        .unwrap_or(crate::bot::encoding::ACTION_TYPE_UNENCODED);
    #[cfg(feature = "no_std")]
    let action_type = 0;
    gs.push_action_history(HistoryEvent {
        turn: gs.turn_number,
        seat,
        action_type,
        card,
    });
}

/// Run a quick AI-vs-AI test game using the given cards and deck lists.
/// Returns the number of actions executed, or an error string.
pub fn test_ai_vs_ai(
    cards: &[crate::card::Card],
    d1: &crate::deck_parser::DeckList,
    d2: &crate::deck_parser::DeckList,
    max_turns: u8,
) -> Result<usize, String> {
    use crate::card::CardDatabase;
    use crate::compat::Arc;
    use crate::deck_parser::DeckParser;
    use crate::game::deck_builder::DeckBuilder;
    use crate::player::Player;

    let mut db = Arc::new(CardDatabase::load_or_create(cards.to_vec()));
    let n1 = DeckParser::deck_list_to_card_numbers(d1);
    let n2 = DeckParser::deck_list_to_card_numbers(d2);
    let mut pd1 =
        DeckBuilder::build_deck_from_database(&mut db, n1).map_err(|e| format!("D1:{}", e))?;
    DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
    let mut pd2 =
        DeckBuilder::build_deck_from_database(&mut db, n2).map_err(|e| format!("D2:{}", e))?;
    DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
    pd1.shuffle_main_deck();
    pd1.shuffle_energy_deck();
    pd2.shuffle_main_deck();
    pd2.shuffle_energy_deck();
    let mut p1 = Player::new("p1".into(), "P1".into(), true);
    p1.set_main_deck(pd1.main_deck);
    p1.set_energy_deck(pd1.energy_deck);
    let mut p2 = Player::new("p2".into(), "P2".into(), false);
    p2.set_main_deck(pd2.main_deck);
    p2.set_energy_deck(pd2.energy_deck);
    let mut gs = GameState::new(p1, p2, db);
    setup_game(&mut gs);
    let mut count = 0usize;
    let mut turns = 0u8;
    // Widen BEFORE multiplying: `max_turns` is a u8, so `max_turns * 40`
    // overflowed at 7 (panic in debug, wrap in release) and `max_turns * 2`
    // at 128. `turns` stays u8; saturate its bound to that type.
    let max_iter = usize::from(max_turns) * 40;
    let turn_cap = u8::try_from(usize::from(max_turns) * 2).unwrap_or(u8::MAX);
    while gs.game_result == GameResult::Ongoing && turns < turn_cap && count < max_iter {
        let acts = generate_possible_actions(&gs);
        if acts.is_empty() {
            break;
        }
        let _ = execute_action(&mut gs, &acts[0]);
        count += 1;
        while gs.game_result == GameResult::Ongoing && is_automatic_phase(&gs) {
            TurnEngine::advance_phase(&mut gs);
            turns += 1;
        }
        if gs.current_phase == Phase::Active || gs.current_phase == Phase::Draw {
            turns += 1;
        }
    }
    Ok(count)
}

/// Build an Action, blanking the description when action display is off.
///
/// The display switch is applied here rather than at each construction site, so
/// a new action cannot forget it and leak a description into a menu that is
/// supposed to show none.
fn make_action(action_type: ActionType, description: impl Into<String>) -> Action {
    Action {
        description: if action_display_enabled() {
            description.into()
        } else {
            String::new()
        },
        description_ja: None,
        action_type,
        parameters: None,
        selected: None,
    }
}

fn make_action_params(
    action_type: ActionType,
    description: impl Into<String>,
    params: ActionParameters,
) -> Action {
    Action {
        parameters: Some(params),
        ..make_action(action_type, description)
    }
}

fn make_params() -> ActionParameters {
    ActionParameters {
        card_id: None,
        card_index: None,
        card_indices: None,
        stage_area_index: None,
        use_baton_touch: None,
        ability_index: None,
        base_cost: None,
        final_cost: None,
        available_areas: None,
        double_baton_pairs: None,
        disabled: None,
        display: None,
    }
}

/// Build the display half for a struct literal, allocating only when at least
/// one field was actually set (headless play sets none).
fn display_fields(f: impl FnOnce(&mut DisplayFields)) -> Option<Box<DisplayFields>> {
    let mut d = DisplayFields::default();
    f(&mut d);
    if d.is_empty() {
        None
    } else {
        Some(Box::new(d))
    }
}

/// Materialize a display-only `card_no`/`card_name` string only when
/// action display is on. Returns `None` (no allocation) in headless
/// mode: `execute_action` and the bots route every action by `card_id`
/// alone, so these fields are read only by the web UI and by debug
/// output (which already falls back to `"-"`). Mirrors the gate that
/// `make_action`/`with_ja` apply to the description fields.
#[inline]
fn display_str<T: core::fmt::Display>(value: T) -> Option<String> {
    if action_display_enabled() {
        Some(value.to_string())
    } else {
        None
    }
}

pub fn generate_possible_actions(game_state: &GameState) -> Vec<Action> {
    #[cfg(not(feature = "no_std"))]
    let _timer = crate::timer::Timer::start("generate_possible_actions");
    #[cfg(feature = "alloc_tracker")]
    let _alloc_trace = crate::alloc_counter::maybe_arm("generate_possible_actions");
    if let Some(choice) = game_state.get_pending_choice() {
        return generate_pending_choice_actions(game_state, choice);
    }

    match game_state.current_phase {
        crate::game_state::Phase::RockPaperScissors => generate_rps_actions(),
        crate::game_state::Phase::ChooseFirstAttacker => {
            generate_choose_first_attacker_actions(game_state)
        }
        crate::game_state::Phase::MulliganFirstAttacker
        | crate::game_state::Phase::MulliganSecondAttacker => generate_mulligan_actions(game_state),
        crate::game_state::Phase::Active
        | crate::game_state::Phase::Energy
        | crate::game_state::Phase::Draw => Vec::new(),
        crate::game_state::Phase::Main => generate_main_phase_actions(game_state),
        crate::game_state::Phase::LiveCardSetFirstAttacker
        | crate::game_state::Phase::LiveCardSetSecondAttacker => {
            generate_live_card_set_actions(game_state)
        }
        crate::game_state::Phase::FirstAttackerPerformance
        | crate::game_state::Phase::SecondAttackerPerformance
        | crate::game_state::Phase::LiveVictoryDetermination => Vec::new(),
    }
}

fn make_choice_pair(action_type: ActionType, yes_text: &str, no_text: &str) -> Vec<Action> {
    vec![
        make_action_params(
            action_type,
            yes_text,
            ActionParameters {
                card_id: Some(1),
                display: display_fields(|d| d.card_no = display_str("yes")),
                ..make_params()
            },
        ),
        make_action_params(
            action_type,
            no_text,
            ActionParameters {
                card_id: Some(0),
                display: display_fields(|d| d.card_no = display_str("no")),
                ..make_params()
            },
        ),
    ]
}

/// `make_choice_pair` with the standard Japanese labels — the shared shape of
/// the "Yes/No" fallbacks in `generate_pending_choice_actions`.
fn yes_no_pair(action_type: ActionType) -> Vec<Action> {
    let mut pair = make_choice_pair(action_type, "Yes", "No");
    pair[0].description_ja = Some("はい".into());
    pair[1].description_ja = Some("いいえ".into());
    pair
}

/// Pay/skip (or yes/no) decision pair. ONE builder for the PAY_SKIP and
/// pay_cost_all arms of `generate_pending_choice_actions` below, which
/// only differ in labels and the pay card_no.
fn make_pay_skip_pair(
    pay_label: String,
    pay_label_ja: String,
    pay_card_no: &str,
    skip_label: String,
    skip_label_ja: String,
) -> Vec<Action> {
    vec![
        make_action_params(
            ActionType::ChoiceDecision,
            &pay_label,
            ActionParameters {
                card_id: Some(1),
                display: display_fields(|d| d.card_no = display_str(pay_card_no)),
                ..make_params()
            },
        )
        .with_ja(pay_label_ja),
        make_action_params(
            ActionType::ChoiceDecision,
            &skip_label,
            ActionParameters {
                card_id: Some(0),
                display: display_fields(|d| d.card_no = display_str("skip_optional_cost")),
                ..make_params()
            },
        )
        .with_ja(skip_label_ja),
    ]
}

/// One "hand card, toggled with A" row, shared by the mulligan and
/// live-card-set pickers (which differ only in `ActionType` and in the
/// selected-index set they read): the marker-prefixed description, the
/// hand-card `ActionParameters`, the `selected` flag, and the localized
/// description. `card` is the database entry for `card_id`, if any.
fn hand_card_toggle_row(
    action_type: ActionType,
    card: Option<&crate::card::Card>,
    card_id: i16,
    hand_index: usize,
    is_selected: bool,
) -> Action {
    let card_name = card.map(|c| c.name.as_ref()).unwrap_or("Unknown");
    let card_no: &str = card.map(|c| c.card_no.as_ref()).unwrap_or("");
    let desc = action_desc!(
        "[{}] {}",
        if is_selected { "x" } else { " " },
        card_name
    );
    let mut a = make_action_params(
        action_type,
        desc.clone(),
        ActionParameters {
            card_id: Some(card_id),
            card_index: Some(hand_index),
            card_indices: Some(smallvec::smallvec![hand_index]),
            display: display_fields(|d| {
                d.card_name = display_str(card_name);
                d.card_no = display_str(card_no);
            }),
            ..make_params()
        },
    );
    a.selected = Some(is_selected);
    if action_display_enabled() {
        a.description_ja = Some(desc);
    }
    a
}

/// Build one `ChoiceOption` action per option string, keyed by its index.
fn choice_option_actions(opts: &[String]) -> Vec<Action> {
    opts.iter()
        .enumerate()
        .map(|(i, opt)| {
            make_action_params(
                ActionType::ChoiceOption,
                opt,
                ActionParameters {
                    card_id: Some(i.i16_count()),
                    display: display_fields(|d| d.card_no = display_str(i)),
                    ..make_params()
                },
            )
        })
        .collect()
}

/// Option rows keyed by card name — auto-ability resolution order
/// (`SelectAutoAbility`, Rule 9.5.3) and the live→success-zone choice
/// (`SelectLiveSuccess`, Rule 8.4.7) render identically: label
/// `"<card name>: <prompt>"`, value = the option's index. They differ only in
/// the option struct's type, so the shared body takes the names as a slice.
fn named_option_actions<'a>(
    names: impl Iterator<Item = &'a str>,
    description: &str,
) -> Vec<Action> {
    names
        .enumerate()
        .map(|(i, name)| {
            make_action_params(
                ActionType::ChoiceOption,
                action_desc!("{}: {}", name, description),
                ActionParameters {
                    card_id: Some(i.i16_count()),
                    display: display_fields(|d| d.card_no = display_str(name)),
                    ..make_params()
                },
            )
        })
        .collect()
}

/// Candidate `(zone_index, card_id)` pairs offered by a `SelectCard` prompt,
/// resolved against the requesting player and the named zone.
fn select_card_candidates(game_state: &GameState, zone: &str, target: &str) -> Vec<(usize, i16)> {
    // Offer generation must never default to a seat: an unresolvable
    // target offers no candidates (the prompt itself is withheld
    // upstream on the same rule). ZoneId::LookedAt below is seatless and
    // stays available; the seat-scoped zones refuse here.
    let player = match game_state.try_resolve_target_player(target) {
        Some(player) => player,
        None => {
            return match ZoneId::from_str(zone) {
                Some(ZoneId::LookedAt) => game_state
                    .looked_at_cards
                    .iter()
                    .copied()
                    .enumerate()
                    .collect(),
                _ => Vec::new(),
            };
        }
    };
    match ZoneId::from_str(zone) {
        Some(ZoneId::Hand) => player.hand.cards.iter().copied().enumerate().collect(),
        Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
            player.waitroom.cards.iter().copied().enumerate().collect()
        }
        Some(ZoneId::Stage) => player
            .stage
            .stage
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, id)| id != -1)
            .collect(),
        Some(ZoneId::Energy) | Some(ZoneId::EnergyZone) => player
            .energy_zone
            .cards
            .iter()
            .copied()
            .enumerate()
            .collect(),
        Some(ZoneId::UnderMember) => {
            let mut ids = Vec::new();
            for si in 0..3 {
                for &cid in &player.stage.under_cards[si] {
                    ids.push((ids.len(), cid));
                }
            }
            ids
        }
        Some(ZoneId::LookedAt) => game_state
            .looked_at_cards
            .iter()
            .copied()
            .enumerate()
            .collect(),
        Some(ZoneId::RevealedCards) => {
            let cheer = game_state.cheer_revealed_cards();
            // Try to use game_state.revealed_cards when possible since it's
            // kept in sync with ability resolution (cheer buffer may be stale
            // after live_success check moves cards to waitroom).
            // Only use cheer buffer if revealed_cards is empty but cheer isn't.
            let use_gs_revealed = !game_state.revealed_cards.is_empty() || cheer.is_empty();
            if use_gs_revealed {
                // Offer-generation must never fall back to a default seat:
                // an unresolvable target offers no revealed candidates.
                let Some(player) = game_state.try_resolve_target_player(target) else {
                    return Vec::new();
                };
                // At the Rule 8.3.14 pause the yell cards live in the BOXED
                // `pending_performance.resolution_zone` (the live zone was
                // `mem::take`n into it), in no player zone at all. Accept
                // those too, or every candidate is filtered out and the
                // prompt can only offer empty-select + skip (measured:
                // `PL!HS-bp6-027-L` extra-yell discards went 0-for-32 in
                // arena audits — the bot literally had no pick actions).
                let in_pending_perf_zone = |cid: &i16| {
                    game_state
                        .pending_performance
                        .as_ref()
                        .is_some_and(|pp| pp.resolution_zone.cards.contains(cid))
                };
                let cands: Vec<(usize, i16)> = game_state
                    .revealed_cards
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(i, cid)| {
                        // Mirror the executor's eligibility (source.rs):
                        // limbo reveals re-homed to deck/hand/stage by a
                        // refresh or another effect are stale — offering
                        // them copies the card (arena_failure_g24).
                        !game_state.revealed_entry_rehomed(*i)
                            && (player.hand.cards.contains(cid)
                            || player.waitroom.cards.contains(cid)
                            || player.stage.stage.contains(cid)
                            || player.stage.under_cards.iter().any(|v| v.contains(cid))
                            || player.energy_zone.cards.contains(cid)
                            || player.main_deck.cards.contains(cid)
                            || player.energy_deck.cards.contains(cid)
                            || player.live_card_zone.cards.contains(cid)
                            || player.success_live_card_zone.cards.contains(cid)
                            || game_state.resolution_zone.cards.contains(cid)
                            || in_pending_perf_zone(cid))
                    })
                    .collect();
                log::debug!(
                    "[REVEALED_CANDS] revealed={} candidates={} pending_perf={}",
                    game_state.revealed_cards.len(),
                    cands.len(),
                    game_state.pending_performance.is_some()
                );
                cands
            } else {
                cheer.iter().copied().enumerate().collect()
            }
        }
        Some(ZoneId::SelectedCards) => game_state
            .ability_queue
            .current_entry()
            .and_then(|e| e.resolver.as_ref())
            .map(|r| r.selection.cards.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .collect(),
        // Missing arms here silently reduced the prompt to the empty
        // fallback action, so the bot could never legally pick from these
        // zones (measured: `success_live_zone` recover prompts answered
        // empty 26/26 in arena audits — `PL!-pb2-014-R`'s take leg).
        Some(ZoneId::SuccessLiveZone) => player
            .success_live_card_zone
            .cards
            .iter()
            .copied()
            .enumerate()
            .collect(),
        Some(ZoneId::LiveCardZone) => player
            .live_card_zone
            .cards
            .iter()
            .copied()
            .enumerate()
            .collect(),
        // The executor DOES have a Deck arm (`choice/select_card.rs`
        // `Some(ZoneId::Deck)` → `execute_selected_cards_from_zone`), so
        // generation mirrors it here. No corpus ability currently prompts
        // with zone=deck (tutors route through LookedAt; 0 occurrences in
        // 231k audited decisions) — latent symmetry, not live behaviour.
        // DeckTop/DeckBottom/EnergyDeck have NO executor arm, so they stay
        // unhandled below rather than offering unexecutable picks.
        Some(ZoneId::Deck) => player.main_deck.cards.iter().copied().enumerate().collect(),
        other => {
            log::debug!(
                "[SELECT_CANDS_UNHANDLED_ZONE] zone={zone:?} parsed={other:?} target={target:?}"
            );
            Vec::new()
        }
    }
}

fn generate_pending_choice_actions(game_state: &GameState, choice: &Choice) -> Vec<Action> {
    #[cfg(not(feature = "no_std"))]
    let _timer = crate::timer::Timer::start("generate_pending_choice_actions");
    match choice {
        Choice::SelectTarget {
            target,
            description,
            allow_skip,
            options,
            ..
} => {
            let kind = crate::ability::enums::SelectTargetKind::from_str(target);
            if kind == Some(crate::ability::enums::SelectTargetKind::PayOptionalCostSkipOptionalCost) {
                let desc_en = choice.description_en().unwrap_or(description);
                let desc_ja = choice.description_ja().unwrap_or(desc_en);
                // Use allow_skip to determine if this is a cost (skip) or yes/no (no)
                let is_cost = *allow_skip;
                let pay_label = if desc_en.is_empty() {
                    if is_cost { "Pay optional cost" } else { "Yes" }.to_string()
                } else {
                    desc_en.to_string()
                };
                let skip_label = if is_cost {
                    "Skip".to_string()
                } else {
                    "No".to_string()
                };
                let pay_label_ja = if desc_ja.is_empty() {
                    if is_cost { "オプショナルコストを支払う" } else { "はい" }.to_string()
                } else {
                    desc_ja.to_string()
                };
                let skip_label_ja = if is_cost {
                    "スキップ".to_string()
                } else {
                    "いいえ".to_string()
                };
                return make_pay_skip_pair(
                    pay_label,
                    pay_label_ja,
                    "pay_optional_cost",
                    skip_label,
                    skip_label_ja,
                );
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::PayCostAllDiscard) {
                let desc_en = choice.description_en().unwrap_or(description);
                let desc_ja = choice.description_ja().unwrap_or(desc_en);
                // This is always a cost, so use "Skip"
                let pay_label = if desc_en.is_empty() {
                    "Discard all hand".to_string()
                } else {
                    desc_en.to_string()
                };
                let skip_label = "Skip".to_string();
                let pay_label_ja = if desc_ja.is_empty() {
                    "手札をすべて控え室に置く".to_string()
                } else {
                    desc_ja.to_string()
                };
                let skip_label_ja = "スキップ".to_string();
                return make_pay_skip_pair(
                    pay_label,
                    pay_label_ja,
                    "pay_cost_all",
                    skip_label,
                    skip_label_ja,
                );
            }
            if matches!(
                kind,
                Some(crate::ability::enums::SelectTargetKind::PositionDestination)
                    | Some(crate::ability::enums::SelectTargetKind::AreaSelect)
            ) {
                let is_source = description == "Choose which member to move";
                // Extract source position from description e.g. "(currently at Center)"
                let from_pos = if is_source {
                    None
                } else {
                    description
                        .rsplit_once("currently at ")
                        .and_then(|(_, after)| after.split(')').next())
                        .map(|s| s.trim().to_lowercase())
                };
                let default_positions = vec!["left".into(), "center".into(), "right".into()];
                let positions = options.as_deref().unwrap_or(&default_positions);
                let mut actions: Vec<Action> = positions
                    .iter()
                    .enumerate()
                    .map(|(i, pos)| {
                        let idx = crate::ability::util::stage_position_index(pos);
                        let (stage_area, card_id) = match idx {
                            Some(0) => ("left".to_string(), i.i16_count()),
                            Some(1) => ("center".to_string(), i.i16_count()),
                            Some(2) => ("right".to_string(), i.i16_count()),
                            _ => (pos.clone(), i.i16_count()),
                        };
                        let capitalize = |s: &str| -> String {
                            let mut c = s.chars();
                            match c.next() {
                                None => String::new(),
                                Some(f) => f.to_uppercase().to_string() + c.as_str(),
                            }
                        };
                        let ja_area = area_label_ja(&stage_area);
                        // Rows are bare area names (the prompt already says what
                        // is being chosen); "Select " on every row is pure noise
                        // on 30-column screens.
                        let label = if is_source {
                            action_desc!("{}", capitalize(&stage_area))
                        } else if let Some(ref src) = from_pos {
                            action_desc!("{} → {}", capitalize(src), capitalize(&stage_area))
                        } else {
                            action_desc!("Move to {}", capitalize(&stage_area))
                        };
                        let label_ja = if is_source {
                            action_desc!("{}", ja_area)
                        } else if let Some(ref src) = from_pos {
                            // Source names here are Title-Case display names
                            // ("Center") or member names, lowercased above —
                            // all covered by the shared area table.
                            action_desc!("{} → {}", area_label_ja(src), ja_area)
                        } else {
                            action_desc!("{}に移動", ja_area)
                        };
                        make_action_params(
                            ActionType::ChoicePosition,
                            &label,
                            ActionParameters {
                                card_id: Some(card_id),
                                display: display_fields(|d| {
                                    d.stage_area = Some(stage_area);
                                    d.card_no = display_str("select");
                                }),
                                ..make_params()
                            },
                        )
                        .with_ja(label_ja)
                    })
                    .collect();
                if *allow_skip {
                    actions.push(
                        make_action_params(
                            ActionType::ChoiceSkip,
                            "Skip (don't change position)",
                            ActionParameters {
                                card_id: Some(-1),
                                display: display_fields(|d| d.card_no = display_str("skip")),
                                ..make_params()
                            },
                        )
                        .with_ja("スキップ (ポジション変更なし)"),
                    );
                }
                return actions;
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::DrawAnyNumber) {
                // The last RUN of digits, not the last digit: "Draw up to 10
                // cards" used to read as 0 (only the final '0').
                let max_count: i16 = last_number(&description).unwrap_or(5);
                return (0..=max_count)
                    .map(|n| {
                        let label = if n == 0 {
                            "Draw 0 (skip)".to_string()
                        } else {
                            action_desc!("Draw {}", n)
                        };
                        let label_ja = if n == 0 {
                            "0枚引く (スキップ)".to_string()
                        } else {
                            action_desc!("{}枚引く", n)
                        };
                        make_action_params(
                            ActionType::ChoiceDecision,
                            &label,
                            ActionParameters {
                                card_id: Some(n),
                                display: display_fields(|d| d.card_no = display_str(n)),
                                ..make_params()
                            },
                        )
                        .with_ja(label_ja)
                    })
                    .collect();
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::Order) {
                let count: usize = last_number(&description).unwrap_or(3);
                return (0..count)
                    .map(|n| {
                        let label = action_desc!("Move card {} to top", n + 1);
                        let label_ja = action_desc!("{}番目を山札上に移動", n + 1);
                        make_action_params(
                            ActionType::ChoiceDecision,
                            &label,
                            ActionParameters {
                                card_id: Some(n.i16_count()),
                                display: display_fields(|d| d.card_no = display_str(n)),
                                ..make_params()
                            },
                        )
                        .with_ja(label_ja)
                    })
                    .collect();
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::Choice) {
                // Bilingual options: EN from description_en, JA from
                // description (source text). Both split on " / " symmetric
                // with Choice creation; on any shape mismatch fall back to
                // the legacy JA-only actions so the choice never breaks.
                let en_parts: Vec<&str> = choice
                    .description_en()
                    .map(|en| en.split(" / ").collect())
                    .unwrap_or_default();
                let ja_parts: Vec<&str> = description.split(" / ").collect();
                let bilingual = en_parts.len() == ja_parts.len() && !ja_parts.is_empty();
                log::debug!(
                    "[CHOICE_BILINGUAL] target=choice opts={} bilingual={}",
                    ja_parts.len(),
                    bilingual
                );
                let mut actions: Vec<Action> = ja_parts
                    .iter()
                    .enumerate()
                    .map(|(i, opt_ja)| {
                        let a = make_action_params(
                            ActionType::ChoiceOption,
                            if bilingual { en_parts[i] } else { *opt_ja },
                            ActionParameters {
                                card_id: Some(i.i16_count()),
                                display: display_fields(|d| d.card_no = display_str(i)),
                                ..make_params()
                            },
                        );
                        if bilingual {
                            a.with_ja(*opt_ja)
                        } else {
                            a
                        }
                    })
                    .collect();
                if *allow_skip {
                    actions.push(
                        make_action_params(
                            ActionType::ChoiceSkip,
                            "Skip",
                            ActionParameters {
                                display: display_fields(|d| d.card_no = display_str("skip")),
                                ..make_params()
                            },
                        )
                        .with_ja("スキップ"),
                    );
                }
                return actions;
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::PrimaryAlternative) {
                return vec![
                    make_action_params(
                        ActionType::ChoiceOption,
                        action_desc!("Primary: {}", description),
                        ActionParameters {
                            card_id: Some(0),
                            display: display_fields(|d| d.card_no = display_str("primary")),
                            ..make_params()
                        },
                    )
                    .with_ja(action_desc!("主: {}", description)),
                    make_action_params(
                        ActionType::ChoiceOption,
                        action_desc!("Alternative: {}", description),
                        ActionParameters {
                            card_id: Some(1),
                            display: display_fields(|d| d.card_no = display_str("alternative")),
                            ..make_params()
                        },
                    )
                    .with_ja(action_desc!("副: {}", description)),
                ];
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::ApplyReplacement) {
                let mut pair =
                    make_choice_pair(ActionType::ChoiceOption, "Apply replacement", "Don't apply");
                pair[0].description_ja = Some("置き換えを適用".into());
                pair[1].description_ja = Some("適用しない".into());
                return pair;
            }
            if matches!(
                kind,
                Some(crate::ability::enums::SelectTargetKind::SelfOrOpponent)
                    | Some(crate::ability::enums::SelectTargetKind::ChoiceCondition)
            ) {
                let opts = options.as_ref().map(|v| v.as_slice()).unwrap_or(&[]);
                if !opts.is_empty() {
                    return choice_option_actions(opts);
                }
            }
            if kind == Some(crate::ability::enums::SelectTargetKind::Rule12_1) {
                return options
                    .as_ref()
                    .map(|opts| choice_option_actions(opts))
                    .unwrap_or_default();
            }
            if matches!(
                kind,
                Some(crate::ability::enums::SelectTargetKind::ChoiceString)
                    | Some(crate::ability::enums::SelectTargetKind::ConditionalOptional)
            ) {
                if let Some(ref opts) = options {
                    // Enumerate all options directly — no fallback to Yes/No+description
                    return choice_option_actions(opts);
                }
                return yes_no_pair(ActionType::ChoiceOption);
            }
            // Generic fallback for unrecognized targets
            yes_no_pair(ActionType::ChoiceDecision)
        }
        Choice::SelectCard {
            zone,
            card_type,
            description,
            count,
            allow_skip,
            ref filtered_indices,
            cost_limit,
            ref cost_limit_operator,
            ref cost_values,
            ref group,
            ref characters,
            ref target_player_id,
            ..
        } => {
            let mut actions = Vec::new();
            let card_ids = select_card_candidates(
                game_state,
                zone.as_str(),
                target_player_id.as_deref().unwrap_or("self"),
            );
            // filtered_indices (if set) narrows selectable set; otherwise all cards are candidates
            let fi_set: Option<HashSet<usize>> = match filtered_indices {
                Some(fi) if !fi.is_empty() => Some(fi.iter().copied().collect()),
                _ => None,
            };

            let is_look_zone = ZoneId::from_str(zone) == Some(ZoneId::LookedAt);

            for (zone_index, card_id) in &card_ids {
                let card = game_state.card_database.get_card(*card_id);
                let card_name = card.map(|c| c.name.as_ref()).unwrap_or("Unknown");
                let real_card_no = if action_display_enabled() {
                    card.map(|c| c.card_no.to_string()).unwrap_or_default()
                } else {
                    String::new()
                };

                // Hard filter: card_type mismatch → hide entirely
                // For looked_at zone (look abilities), skip this — show all cards,
                // non-matching ones get blacked out via disabled below.
                if !is_look_zone {
                    let matches_type = match card_type.as_deref() {
                        Some("member_card") => card.map(|c| c.is_member()).unwrap_or(false),
                        Some("live_card") => card.map(|c| c.is_live()).unwrap_or(false),
                        Some("energy_card") => card.map(|c| c.is_energy()).unwrap_or(false),
                        None => true,
                        _ => true,
                    };
                    if !matches_type {
                        continue;
                    }
                }

                // Soft filters: any failure → greyed out (look) or hidden (non-look)
                let in_fi = fi_set.as_ref().is_none_or(|s| s.contains(zone_index));
                let matches_chars = characters.as_ref().is_none_or(|chars| {
                    crate::ability::util::card_matches_characters(
                        &game_state.card_database,
                        *card_id,
                        Some(chars),
                    )
                });
                let matches_group = group.as_ref().is_none_or(|grp| {
                    crate::ability::util::card_matches_group_str(
                        &game_state.card_database,
                        *card_id,
                        Some(grp.as_str()),
                    )
                });
                let matches_cost = cost_limit.is_none_or(|lim| {
                    crate::ability::util::card_matches_cost_limit_op(
                        &game_state.card_database,
                        *card_id,
                        Some(lim),
                        cost_limit_operator.as_deref(),
                    )
                });
                let matches_cost_values = match cost_values {
                    Some(vals) if !vals.is_empty() => game_state
                        .card_database
                        .get_card(*card_id)
                        .and_then(|c| c.cost.or(c.score))
                        .is_some_and(|v| vals.contains(&v)),
                    _ => true,
                };
                let is_selectable =
                    in_fi && matches_chars && matches_group && matches_cost && matches_cost_values;

                // For non-look zones: skip non-selectable cards entirely
                if !is_look_zone && !is_selectable {
                    continue;
                }

                // Map to filtered-index positions for card_indices. A
                // filtered list may name the SAME card instance more than
                // once - a multi-name card's constituent choice (Q359:
                // 松浦果南 then 小原鞠莉 of the DUO) is one physical card with
                // two distinct ANSWER ordinals. Emitting one action per card
                // instance collapsed them and made the second unpickable.
                let fi_ordinals: Vec<usize> = match filtered_indices {
                    Some(fi) if !fi.is_empty() => fi
                        .iter()
                        .enumerate()
                        .filter(|(_, &x)| x == *zone_index)
                        .map(|(ord, _)| ord)
                        .collect(),
                    _ => vec![*zone_index],
                };

                for fi_index in fi_ordinals {
                    actions.push(make_action_params(
                        ActionType::ChoiceSelect,
                        card_name,
                        ActionParameters {
                            card_id: Some(*card_id),
                            card_index: Some(*zone_index),
                            card_indices: if is_selectable {
                                Some(smallvec::smallvec![fi_index])
                            } else {
                                None
                            },
                            display: display_fields(|d| {
                                d.card_name = display_str(card_name);
                                d.card_no = display_str(&real_card_no);
                            }),
                            disabled: if is_selectable { None } else { Some(true) },
                            ..make_params()
                        },
                    ));
                }
            }

            if actions.is_empty() {
                let mut a = make_action_params(
                    ActionType::ChoiceSelect,
                    action_desc!("Select card(s): {}", description),
                    ActionParameters {
                        card_indices: Some(smallvec::SmallVec::new()),
                        display: display_fields(|d| d.card_no = display_str("select")),
                        ..make_params()
                    },
                );
                a.description_ja = Some(
                    choice
                        .description_ja()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "カードを選択".into()),
                );
                actions.push(a);
            }
            if *allow_skip && *count != 0 {
                let mut a = make_action_params(
                    ActionType::ChoiceSkip,
                    "Skip",
                    ActionParameters {
                        display: display_fields(|d| d.card_no = display_str("skip")),
                        ..make_params()
                    },
                );
                a.description_ja = Some("スキップ".into());
                actions.push(a);
            }
            // A count-0 select means "any number, INCLUDING zero". Finishing
            // with zero is not the optional-cost skip: skip DECLINES the cost
            // (card_indices None), while an empty selection pays zero and
            // continues (Q217 - `if *count != 0` above exists exactly so the
            // two are not conflated). With no action carrying that empty
            // selection, paying-any-number prompts could only be left by
            // paying EVERY energy - there was no way to stop.
            if *allow_skip && *count == 0 {
                let mut a = make_action_params(
                    ActionType::ChoiceSelect,
                    "Done",
                    ActionParameters {
                        card_indices: Some(smallvec::SmallVec::new()),
                        display: display_fields(|d| d.card_no = display_str("done")),
                        ..make_params()
                    },
                );
                a.description_ja = Some("完了".into());
                actions.push(a);
            }
            actions
        }
        Choice::SelectPosition {
            position,
            ..
        } => {
            let choice_ja = choice.description_ja().map(|s| s.to_string());
            position
                .split(',')
                .map(|a| a.trim())
                .map(|area| {
                    let (stage_area_str, card_id) = match area {
                        "left" | "left_side" | "左サイドエリア" => {
                            (Some("left".to_string()), Some(0i16))
                        }
                        "center" | "センターエリア" => {
                            (Some("center".to_string()), Some(1i16))
                        }
                        "right" | "right_side" | "右サイドエリア" => {
                            (Some("right".to_string()), Some(2i16))
                        }
                        _ => (Some(area.to_string()), Some(1i16)),
                    };
                    let ja_area = match stage_area_str.as_deref() {
                        Some("left") => "左",
                        Some("center") => "センター",
                        Some("right") => "右",
                        _ => area,
                    };
                    let label = stage_area_str
                        .as_deref()
                        .map(|s| action_desc!("Place at {}", s))
                        .unwrap_or_else(|| action_desc!("Place at {}", area));
                    let mut a = make_action_params(
                        ActionType::ChoicePosition,
                        &label,
                        ActionParameters {
                            card_id,
                            display: display_fields(|d| {
                                d.stage_area = stage_area_str;
                                d.card_no = display_str("select");
                            }),
                            ..make_params()
                        },
                    );
                    a.description_ja = Some(
                        choice_ja
                            .clone()
                            .unwrap_or_else(|| action_desc!("{}に配置", ja_area)),
                    );
                    a
                })
                .collect()
        }
        Choice::SelectHeartColor {
            count: _,
            options,
            description,
            ..
        }
        | Choice::SelectHeartType {
            count: _,
            options,
            description,
            ..
        } => options
            .iter()
            .enumerate()
            .map(|(i, color)| {
                make_action_params(
                    ActionType::ChoiceOption,
                    action_desc!("{}  E{}", color, description),
                    ActionParameters {
                        card_id: Some(i.i16_count()),
                        display: display_fields(|d| d.card_no = display_str(color)),
                        ..make_params()
                    },
                )
            })
            .collect(),
        Choice::SelectLiveSuccess {
            options,
            description,
            ..
        } => named_option_actions(options.iter().map(|o| o.card_name.as_str()), description),
        Choice::SelectAutoAbility {
            options,
            description,
            ..
        } => named_option_actions(options.iter().map(|o| o.card_name.as_str()), description),
    }
}

fn generate_rps_actions() -> Vec<Action> {
    vec![
        make_action(ActionType::RockChoice, "Rock").with_ja("グー"),
        make_action(ActionType::PaperChoice, "Paper").with_ja("パー"),
        make_action(ActionType::ScissorsChoice, "Scissors").with_ja("チョキ"),
    ]
}

fn generate_choose_first_attacker_actions(game_state: &GameState) -> Vec<Action> {
    log::debug!(
        "DEBUG: ChooseFirstAttacker phase, rps_winner: {:?}",
        game_state.rps_winner
    );
    vec![
        make_action_params(ActionType::ChooseFirstAttacker, "Go first", make_params())
            .with_ja("先攻"),
        make_action_params(ActionType::ChooseSecondAttacker, "Go second", make_params())
            .with_ja("後攻"),
    ]
}

fn generate_mulligan_actions(game_state: &GameState) -> Vec<Action> {
    // The deciding player is always the active one (first attacker in the
    // first window, second attacker in the second).
    let player_name = if game_state.active_player_index() == 0 {
        "Player 1"
    } else {
        "Player 2"
    };
    let mulligan_player = game_state.active_player();

    let mut actions = vec![{
        let mut a = make_action_params(
            ActionType::ConfirmMulligan,
            action_desc!("Confirm {}'s mulligan", player_name),
            ActionParameters { ..make_params() },
        );
        if action_display_enabled() {
            a.description_ja = Some(action_desc!("{}のマリガンを確定", player_name));
        }
        a
    }];

    for (hand_index, card_id) in mulligan_player.hand.cards.iter().enumerate() {
        let is_selected = game_state
            .mulligan_selected_indices
            .contains(&hand_index.u8_count());
        let card = game_state.card_database.get_card(*card_id);
        // Marker-prefix convention (shared with the multi-pick menus):
        // state first, name second — the title already says mulligan.
        let a = hand_card_toggle_row(
            ActionType::SelectMulligan,
            card,
            *card_id,
            hand_index,
            is_selected,
        );
        actions.push(a);
    }

    actions
}

/// The cost of paying for `card_id` to be replaced, including the constant cost
/// modifiers it carries (e.g. 唐 可可 +2). Parity with core/player.rs baton
/// payment, so the two must not drift.
fn stage_play_cost(game_state: &GameState, card_id: i16, arriver_id: i16) -> u8 {
    game_state
        .card_database
        .get_card(card_id)
        .and_then(|c| c.cost)
        .map(|base| {
            // Q326: the +1 baton bonus only applies to a μ's arriver.
            let modifier = game_state.mods.get_cost_modifier(card_id)
                + crate::ability::util::baton_grant_adjustment(game_state, card_id, arriver_id);
            crate::constants::floored_cost(base, modifier)
        })
        .unwrap_or(0)
}

/// A stage area this card may baton-touch: `card_id` currently occupies it and
/// may legally be replaced this turn.
fn is_baton_touchable(
    active_player: &crate::player::Player,
    card_id: i16,
    protection: [bool; 3],
    slot: usize,
) -> bool {
    card_id != -1
        // Rule 9.6.2.1.2.1: the check follows the member, not the area — a
        // member deployed this turn cannot be baton-touched again.
        && !active_player.deployed_this_turn.contains(&card_id)
        && !protection[slot]
}

/// Every ordered pair of baton-touchable areas, for a member that can replace
/// two members at once. Each pair yields two options, one per placement area.
/// Empty when the card cannot double-baton or no pair is affordable.
fn double_baton_options(
    game_state: &GameState,
    active_player: &crate::player::Player,
    stage_card_ids: [i16; 3],
    baton_touch_protected: [bool; 3],
    effective_cost: u8,
    active_energy_count: u8,
    arriver_id: i16,
) -> Vec<DoubleBatonOption> {
    let mut occupied: [(usize, MemberArea, i16); 3] = [(0, MemberArea::Center, -1); 3];
    let mut occupied_count = 0;
    for (slot, &card_id) in stage_card_ids.iter().enumerate().take(3) {
        if is_baton_touchable(active_player, card_id, baton_touch_protected, slot) {
            occupied[occupied_count] = (slot, MemberArea::ALL[slot], card_id);
            occupied_count += 1;
        }
    }

    let mut pairs = Vec::new();
    for i in 0..occupied_count {
        for j in (i + 1)..occupied_count {
            let (_, area1, card1) = occupied[i];
            let (_, area2, card2) = occupied[j];
            let cost = effective_cost.saturating_sub(
                stage_play_cost(game_state, card1, arriver_id)
                    + stage_play_cost(game_state, card2, arriver_id),
            );
            if active_energy_count >= cost {
                pairs.push(DoubleBatonOption { areas: [area1, area2], placement: area1, cost });
                pairs.push(DoubleBatonOption { areas: [area1, area2], placement: area2, cost });
            }
        }
    }
    pairs
}

/// Whether `card` has a play_baton_touch effect that can replace more than one
/// member at a time.
/// What the main phase found for one stage area while considering one hand
/// member card: whether it can be placed there, at what price, and whether the
/// placement is a baton touch.
    struct AreaCandidate<'a> {
    available: bool,
    cost: u8,
    is_baton_touch: bool,
    existing_member_name: Option<&'a str>,
}

const AREA_NAMES: [&str; 3] = ["left", "center", "right"];

/// Per-process `Arc<str>` handles for the three stage-area names.
/// See the note at the use site in `generate_main_phase_actions`.
#[cfg(not(feature = "no_std"))]
static INTERNED_AREA_NAMES: std::sync::LazyLock<[ArcStr; 3]> =
    std::sync::LazyLock::new(|| {
        core::array::from_fn(|slot| ArcStr(Arc::from(AREA_NAMES[slot])))
    });

/// For each stage area, what placing `card` there would cost and whether it is
/// legal. Returns the three candidates plus whether any area is available at
/// all (an empty area costs the card's full reduced cost; an occupied one is a
/// baton touch priced at the card's cost minus the member it replaces).
#[allow(clippy::too_many_arguments)]
fn area_candidates_for<'a>(
    game_state: &'a GameState,
    active_player: &crate::player::Player,
    stage_card_ids: [i16; 3],
    stage_cards: [Option<&'a Card>; 3],
    baton_touch_protected: [bool; 3],
    card_cost: u8,
    effective_cost: u8,
    active_energy_count: u8,
    arriver_id: i16,
    display: bool,
) -> ([AreaCandidate<'a>; 3], bool) {
    let mut candidates: [AreaCandidate; 3] = core::array::from_fn(|_slot| AreaCandidate {
        available: false,
        cost: card_cost,
        is_baton_touch: false,
        existing_member_name: None,
    });
    let mut any_available = false;

    for slot in 0..3 {
        let existing_member_id = stage_card_ids[slot];
        let candidate = &mut candidates[slot];
        if existing_member_id == -1 {
            // Empty area: a normal debut, priced at the reduced cost.
            if active_energy_count >= effective_cost {
                candidate.available = true;
                candidate.cost = effective_cost;
                any_available = true;
            }
            continue;
        }
        if !is_baton_touchable(active_player, existing_member_id, baton_touch_protected, slot) {
            continue;
        }
        let Some(existing_member) = stage_cards[slot] else {
            continue;
        };
        let cost = effective_cost
            .saturating_sub(stage_play_cost(game_state, existing_member_id, arriver_id));
        if active_energy_count < cost {
            continue;
        }
        candidate.available = true;
        candidate.cost = cost;
        candidate.is_baton_touch = true;
        if display {
            candidate.existing_member_name = Some(existing_member.name.as_ref());
        }
        any_available = true;
    }

    (candidates, any_available)
}

/// Effective `(base, final)` activation cost, or `None` when a mandatory cost
/// cannot be paid — such abilities must not be offered (rules 9.4.2.3 / Q56).
/// Optional-payment components stay offerable so the player can skip just that
/// part (wakana/umi Q228).
///
/// Cost pricing AND the mandatory-cost check both read the unified
/// effective-cost tree (`util::effective_activation_cost`), so a per-unit
/// `modify_cost` discount (e.g. PL!-pb1-007's hand-discard reduction) is
/// judged against the reduced count, the same number payment charges.
fn activation_cost_if_payable(
    game_state: &GameState,
    ability: &crate::card::Ability,
    facts: crate::ability::util::ActivationCostFacts,
    active_energy: u8,
    card_id: i16,
) -> Option<(u8, u8)> {
    let (base_cost, effective_cost) =
        crate::ability::util::ability_effective_cost(ability, facts);
    if let Some(c) = ability.cost.as_ref() {
        if !c.has_optional_payment() && effective_cost > active_energy {
            return None;
        }
        let effective_tree = crate::ability::util::effective_activation_cost(ability, facts);
        let effective_cost_ref = effective_tree.as_deref().unwrap_or(&c.0);
        if crate::ability::resolver::AbilityResolver::validate_mandatory_cost(
            game_state,
            effective_cost_ref,
            Some(card_id),
        )
        .is_err()
        {
            return None;
        }
    }
    if ability
        .effect
        .as_ref()
        .and_then(|e| {
            crate::turn::TurnEngine::mandatory_multi_select_shortfall(
                game_state,
                e,
                Some(card_id),
            )
        })
        .is_some()
    {
        return None;
    }
    Some((base_cost, effective_cost))
}

/// Shared `PlayMemberToStage` constructor for the three offer sites in
/// `generate_main_phase_actions` (normal, no-baton, double-baton). The
/// sites differed only in description, base/final cost, stage area +
/// index, baton flag and card indices; every display-gated field
/// (card_name/card_no, available_areas clone, double_baton_pairs
/// elision) is identical and lives here once (D51).
#[allow(clippy::too_many_arguments)]
fn make_play_member_action(
    card: &crate::card::Card,
    card_id: i16,
    hand_index: usize,
    base_cost: u8,
    final_cost: u8,
    stage_area: Option<String>,
    stage_area_index: u8,
    use_baton_touch: Option<bool>,
    card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    display: bool,
    available_areas: &Option<Arc<Vec<AreaInfo>>>,
    display_pairs: &Option<Arc<Vec<DoubleBatonPair>>>,
    desc_en: String,
    desc_ja: Option<String>,
) -> Action {
    let mut a = make_action_params(
        ActionType::PlayMemberToStage,
        desc_en,
        ActionParameters {
            card_id: Some(card_id),
            card_index: Some(hand_index),
            display: display_fields(|d| {
                if cfg!(not(feature = "profiling")) && display {
                    d.card_name = Some(card.name.to_string());
                    d.card_no = Some(card.card_no.to_string());
                }
                d.stage_area = stage_area;
            }),
            base_cost: Some(base_cost),
            // Area-specific price (baton discount + play-cost reductions
            // applied). Mini buttons and headers read final_cost first.
            final_cost: Some(final_cost),
            stage_area_index: Some(stage_area_index),
            use_baton_touch,
            card_indices,
            // available_areas is decision data for baton vision, built only
            // when display is on (see construction in the caller) — this is
            // a clone of an existing Arc, not a new allocation.
            // double_baton_pairs is genuinely UI-only and stays gated.
            available_areas: available_areas.as_ref().map(Arc::clone),
            double_baton_pairs: if cfg!(feature = "profiling") || !display {
                None
            } else {
                display_pairs.clone()
            },
            ..make_params()
        },
    );
    if let Some(ja) = desc_ja {
        a.description_ja = Some(ja);
    }
    a
}

/// Shared offer gates for stage and discard activations: the
/// per-turn use limit, then the effective-cost payable check
/// (mandatory-unpayable withheld, optional stays offered). Both
/// loops ran this pair verbatim; the stage closure's additional
/// gates (suppression, position, debut-parity) stay at its site,
/// before this call, preserving gate order (D52).
fn activation_offer_cost(
    game_state: &GameState,
    ability: &crate::card::Ability,
    card_id: i16,
    ability_index: usize,
    cost_facts_cache: &mut Option<crate::ability::util::ActivationCostFacts>,
    active_player: &crate::player::Player,
) -> Option<(u8, u8)> {
    let ability_key = (card_id, ability_index, game_state.turn_number);
    if let Some(use_limit) = ability.use_limit {
        if !crate::ability::util::ability_under_use_limit(game_state, &ability_key, use_limit) {
            return None;
        }
    }
    let facts = *cost_facts_cache.get_or_insert_with(|| {
        crate::ability::util::ActivationCostFacts::for_player(game_state, active_player)
    });
    activation_cost_if_payable(
        game_state,
        ability,
        facts,
        active_player.energy_zone.active_count(),
        card_id,
    )
}

/// Shared state for the three generation scans below (X3 split of the
/// former 840-line `generate_main_phase_actions`): the borrowed game
/// state + active player, the actions being built, and the lazily
/// computed activation-cost facts cache shared by both activation scans.
struct GenCtx<'a> {
    game_state: &'a GameState,
    active_player: &'a crate::player::Player,
    actions: Vec<Action>,
    cost_facts_cache: Option<crate::ability::util::ActivationCostFacts>,
}

impl GenCtx<'_> {
    /// Hand-play scan (X3 verbatim move from `generate_main_phase_actions`):
    /// every playable hand member × area, incl. baton-touch and
    /// legal non-baton occupied-slot plays. Caller gates on the
    /// `play_member` prohibition.
    fn generate_hand_play_actions(&mut self, interned_area_names: &[ArcStr]) {
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("gen::hand_play");
        let game_state = self.game_state;
        let active_player = self.active_player;
        // Rule 7.7.2.2: Main Phase - Can play member cards to stage.
        // Bound the reserve so the largest burst right at the Main boundary
        // can't over-allocate past the 4MB DS heap before settling.
        let estimated = (active_player.hand.cards.len() * 3 + 1).min(64);
        self.actions.reserve(estimated);

        let display = action_display_enabled();

        // Cache stage card data: read once, not once per hand card
        let stage_card_ids = [
            active_player.stage.stage[0],
            active_player.stage.stage[1],
            active_player.stage.stage[2],
        ];
        let stage_cards: [Option<&crate::card::Card>; 3] = [
            game_state.card_database.get_card(stage_card_ids[0]),
            game_state.card_database.get_card(stage_card_ids[1]),
            game_state.card_database.get_card(stage_card_ids[2]),
        ];

        // `cannot_baton_touch` restrictions on the three stage members,
        // resolved ONCE per call rather than once per hand card.
        //
        // `has_cannot_baton_touch_protection` walks `resolved_abilities()`,
        // and each step is an `Arc::clone` of a cached `Ability` plus a walk of
        // its effect fields (a full re-decode on `no_std`). Inside the
        // hand-card loop that was up to 3 × (hand size) walks per call, all to
        // answer a question that depends on the incoming card only through a
        // group-membership test. Hoisting it to the stage — which cannot change
        // while this loop runs — turns that into 3 walks plus a cheap group
        // test per card. Most members carry no such restriction at all, and
        // `is_empty()` short-circuits those without touching the card database.
        let baton_protections: [crate::ability::util::BatonTouchProtection; 3] =
            core::array::from_fn(|slot| {
                stage_cards[slot].map_or_else(
                    crate::ability::util::BatonTouchProtection::none,
                    |card| {
                        game_state
                            .card_database
                            .baton_protection(stage_card_ids[slot], card)
                    },
                )
            });

        // Loop-invariant: depends only on `active_player`, not on the hand
        // card, so it is computed once instead of once per hand card.
        let active_energy_count = active_player.energy_zone.active_count();

        for (hand_index, card_id) in active_player.hand.cards.iter().enumerate() {
            if let Some(card) = game_state.card_database.get_card(*card_id) {
                if card.is_member() && !card.is_live() {
                    let card_cost = card.cost.unwrap_or(0);
                    // Full play cost via the single source of truth (conditions
                    // evaluated, set-override included) - generation, double
                    // baton and payment all read the same numbers now.
                    let effective_cost = {
                        #[cfg(not(feature = "no_std"))]
                        let _t = crate::timer::Timer::start("gen::cost_reduction");
                        #[cfg(feature = "alloc_tracker")]
                        let _alloc_trace =
                            crate::alloc_counter::maybe_arm("gen_cost_reduction");
                        crate::ability::util::compute_play_cost(
                            game_state,
                            *card_id,
                            &game_state.card_database,
                        )
                    };

                    // ver.1.09 (PL!HS-bp8-005): a constant 「このカードをプレイ
                    // できない」 restriction whose condition currently holds
                    // removes every play action for this card.
                    let cannot_play =
                        crate::ability::util::is_constant_cannot_play(game_state, *card_id);
                    if game_state.card_database.has_cannot_play_ability(*card_id)
                        || effective_cost != card_cost
                    {
                        log::debug!(
                            "[playgen] {} base={} effective={} active_energy={} cannot_play={}",
                            card.card_no,
                            card_cost,
                            effective_cost,
                            active_energy_count,
                            cannot_play
                        );
                    }
                    if cannot_play {
                        continue;
                    }

                    // Per-area baton-touch protection. The restriction walk is
                    // pre-resolved above; this is only the group test, which is
                    // the part that genuinely depends on the hand card.
                    let baton_touch_protected: [bool; 3] = core::array::from_fn(|slot| {
                        stage_card_ids[slot] != -1
                            && !baton_protections[slot].is_empty()
                            && !active_player
                                .deployed_this_turn
                                .contains(&stage_card_ids[slot])
                            && baton_protections[slot].blocks(
                                &game_state.card_database,
                                *card_id,
                            )
                    });

                    let (area_candidates, has_any_available) = {
                        #[cfg(not(feature = "no_std"))]
                        let _t = crate::timer::Timer::start("gen::area_candidates");
                        #[cfg(feature = "alloc_tracker")]
                        let _alloc_trace =
                            crate::alloc_counter::maybe_arm("gen_area_candidates");
                        area_candidates_for(
                            game_state,
                            active_player,
                            stage_card_ids,
                            stage_cards,
                            baton_touch_protected,
                            card_cost,
                            effective_cost,
                            active_energy_count,
                            *card_id,
                            display,
                        )
                    };

                    // Check if this card has play_baton_touch with count > 1 (double baton)
                    let double_baton_pairs = if game_state.card_database.has_double_baton_ability(*card_id) {
                        let pairs = double_baton_options(
                            game_state,
                            active_player,
                            stage_card_ids,
                            baton_touch_protected,
                            effective_cost,
                            active_energy_count,
                            *card_id,
                        );
                        if pairs.is_empty() {
                            None
                        } else {
                            Some(pairs)
                        }
                    } else {
                        None
                    };
                    let any_double_baton_available = double_baton_pairs.is_some();
                    let display_pairs = if display && cfg!(not(feature = "profiling")) {
                        double_baton_pairs.as_ref().map(|pairs| {
                            Arc::new(
                                pairs
                                    .iter()
                                    .map(|pair| DoubleBatonPair {
                                        areas: pair
                                            .areas
                                            .iter()
                                            .map(|area| area.to_string())
                                            .collect(),
                                        placement: pair.placement.to_string(),
                                        cost: pair.cost,
                                    })
                                    .collect(),
                            )
                        })
                    } else {
                        None
                    };
                    // `available_areas` is bot decision data (v7/v8 read it to
                    // know which areas are legal), not display data — so it is
                    // NOT elided by `display` like `double_baton_pairs` is.
                    // But it is only ever *read* when display is on (the bots
                    // run with display on; sim_bench runs with display off),
                    // so when display is off the whole `Arc<Vec<AreaInfo>>`
                    // is dead weight: one Vec + one Arc per hand card, plus
                    // one `Arc::clone` per generated action. Build it only
                    // when it can be read, and iterate the borrowed
                    // `area_candidates` directly otherwise.
                    let available_areas = if display
                        && (has_any_available || any_double_baton_available)
                    {
                        Some(Arc::new(
                            area_candidates
                                .iter()
                                .enumerate()
                                .map(|(slot, candidate)| AreaInfo {
                                    area: interned_area_names[slot].clone(),
                                    available: candidate.available,
                                    cost: candidate.cost,
                                    is_baton_touch: candidate.is_baton_touch,
                                    existing_member_name: candidate
                                        .existing_member_name
                                        .map(ArcStr::from),
                                })
                                .collect::<Vec<_>>(),
                        ))
                    } else {
                        None
                    };

                    if has_any_available || any_double_baton_available {
                        // `available_areas` is slot-indexed (built
                        // from `area_candidates.iter().enumerate()`),
                        // so the loop index IS the stage slot —
                        // `MemberArea`'s 0/1/2. The slot index is
                        // the area: no string parse of
                        // "left"/"center"/"right" per action.
                        for (slot, area) in area_candidates.iter().enumerate() {
                            if !area.available {
                                continue;
                            }
                            let area_label = area_label_en(AREA_NAMES[slot]);
                            let area_label_ja = area_label_ja(AREA_NAMES[slot]);
                            let cost_display = area.cost;
                            let bt = if area.is_baton_touch {
                                action_desc!(
                                    " bt from {}",
                                    area.existing_member_name.unwrap_or("?")
                                )
                            } else {
                                String::new()
                            };
                            let bt_ja = if area.is_baton_touch {
                                action_desc!(
                                    " バトン:{}から",
                                    area.existing_member_name.unwrap_or("?")
                                )
                            } else {
                                String::new()
                            };
                            let cost_str = if display {
                                cost_display.to_string()
                            } else {
                                String::new()
                            };
                            self.actions.push(make_play_member_action(
                                card,
                                *card_id,
                                hand_index,
                                card_cost,
                                cost_display,
                                if display {
                                    Some(AREA_NAMES[slot].to_string())
                                } else {
                                    None
                                },
                                slot.u8_count(),
                                if area.is_baton_touch {
                                    Some(true)
                                } else {
                                    None
                                },
                                None,
                                display,
                                &available_areas,
                                &display_pairs,
                                action_desc!(
                                    "E{} {} → {}{}",
                                    cost_display,
                                    card.name,
                                    area_label,
                                    bt
                                ),
                                if display {
                                    Some(action_desc!(
                                        "E{} {} → {}{}",
                                        cost_str,
                                        card.name,
                                        area_label_ja,
                                        bt_ja
                                    ))
                                } else {
                                    None
                                },
                            ));
                            // Q336: Legal non-baton play into an occupied area (Rule 9.6.2 +
                            // 10.5.1) — pay full `effective_cost`, place the arriver on stage,
                            // and rule-action the old occupant to waitroom without opening the
                            // baton-touch transient window. Offered whenever the slot is
                            // occupied, not deployed-this-turn locked, and full cost is affordable.
                            let occupied_slot = stage_card_ids[slot] != -1;
                            if occupied_slot
                                && !active_player
                                    .is_area_locked(crate::zones::MemberArea::ALL[slot])
                                && active_energy_count >= effective_cost
                            {
                                let full_cost_str = if display {
                                    effective_cost.to_string()
                                } else {
                                    String::new()
                                };
                                self.actions.push(make_play_member_action(
                                    card,
                                    *card_id,
                                    hand_index,
                                    card_cost,
                                    effective_cost,
                                    if display {
                                        Some(AREA_NAMES[slot].to_string())
                                    } else {
                                        None
                                    },
                                    slot.u8_count(),
                                    Some(false),
                                    None,
                                    display,
                                    &available_areas,
                                    &display_pairs,
                                    action_desc!(
                                        "E{} {} → {} (no baton)",
                                        effective_cost,
                                        card.name,
                                        area_label
                                    ),
                                    if display {
                                        Some(action_desc!(
                                            "E{} {} → {} (バトンなし)",
                                            full_cost_str,
                                            card.name,
                                            area_label_ja
                                        ))
                                    } else {
                                        None
                                    },
                                ));
                            }
                        }
                        if let Some(ref pairs) = double_baton_pairs {
                            for pair in pairs {
                                let area_indices: Vec<usize> = pair
                                    .areas
                                    .iter()
                                    .map(|area| area.to_index())
                                    .collect();
                                let (src0_en, src1_en, dst_en) = (
                                    area_label_en(pair.areas[0].as_str()),
                                    area_label_en(pair.areas[1].as_str()),
                                    area_label_en(pair.placement.as_str()),
                                );
                                let (src0_ja, src1_ja, dst_ja) = (
                                    area_label_ja(pair.areas[0].as_str()),
                                    area_label_ja(pair.areas[1].as_str()),
                                    area_label_ja(pair.placement.as_str()),
                                );
                                self.actions.push(make_play_member_action(
                                    card,
                                    *card_id,
                                    hand_index,
                                    pair.cost,
                                    pair.cost,
                                    if display {
                                        Some(pair.placement.to_string())
                                    } else {
                                        None
                                    },
                                    pair.placement.to_index().u8_count(),
                                    None,
                                    Some(area_indices.into()),
                                    display,
                                    &available_areas,
                                    &display_pairs,
                                    action_desc!(
                                        "E{} {} ({}+{})→{}",
                                        pair.cost,
                                        card.name,
                                        src0_en,
                                        src1_en,
                                        dst_en
                                    ),
                                    if display {
                                        Some(action_desc!(
                                            "E{} {} ({}+{})→{}",
                                            pair.cost,
                                            card.name,
                                            src0_ja,
                                            src1_ja,
                                            dst_ja
                                        ))
                                    } else {
                                        None
                                    },
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
}

fn generate_main_phase_actions(game_state: &GameState) -> Vec<Action> {
    #[cfg(not(feature = "no_std"))]
    let _timer = crate::timer::Timer::start("generate_main_phase_actions");
    let active_player = game_state.active_player();
    // Pre-size the buffer: `vec![Pass]` starts at capacity 1 and this
    // function pushes ~30 actions per call, so it was reallocating ~5
    // times per call (39,239 calls per benchmark) and memcpy-ing the
    // growing buffer each time. A hand card × 3 areas × 2 baton pairs
    // plus stage/waitroom activations plus Pass tops out well under 48.
    // `cost_facts_cache` is computed lazily on the first activatable
    // stage/discard ability rather than on every main-phase pass.
    let mut ctx = GenCtx {
        game_state,
        active_player,
        actions: Vec::with_capacity(48),
        cost_facts_cache: None,
    };
    ctx.actions.push(
        make_action(ActionType::Pass, "Pass - End Main Phase")
            .with_ja("パス - メインフェーズ終了"),
    );

    // The three stage-area names are compile-time constants, so their
    // `Arc<str>` handles are built once per call and then cloned — a refcount
    // bump — by the per-hand-card `available_areas` construction below. Only
    // borrowed on the clone path, so this costs three small allocations per
    // call instead of three per hand card.
    //
    // They are constants, so the handles themselves are built once per
    // process: a `LazyLock` static turns the three per-call allocations
    // (~590k over a 10 s bench run) into three refcount bumps. no_std
    // builds have no `LazyLock`, so they keep the per-call construction.
    #[cfg(not(feature = "no_std"))]
    let interned_area_names = &*INTERNED_AREA_NAMES;
    #[cfg(feature = "no_std")]
    let interned_area_names: [ArcStr; 3] =
        core::array::from_fn(|slot| ArcStr(Arc::from(AREA_NAMES[slot])));

    if !game_state.is_action_prohibited("play_member") {
        ctx.generate_hand_play_actions(interned_area_names.as_slice());
    }

    // Check stage cards for abilities that can be activated (skip entirely when
    // ability activation is prohibited by a restriction effect — mirrors
    // `handle_use_ability`).
    let activation_prohibited = game_state.is_action_prohibited("cannot_activate")
        || game_state.is_action_prohibited("cannot_activate_by_effect");
    ctx.generate_stage_activation_actions(activation_prohibited);
    ctx.generate_discard_activation_actions(activation_prohibited);

    // Stage and discard activation scans run via the ctx helpers (X3).

    ctx.actions
}

impl GenCtx<'_> {
    /// Stage activation scan (X3 verbatim move): offer every
    /// activatable ability of every stage member (printed + gained).
    fn generate_stage_activation_actions(&mut self, activation_prohibited: bool) {
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("gen::stage_scan");
        let game_state = self.game_state;
        let active_player = self.active_player;
        let stage_positions = [
            (active_player.stage.stage[0], "left"),
            (active_player.stage.stage[1], "center"),
            (active_player.stage.stage[2], "right"),
        ];

        if !activation_prohibited {
    for (slot, &(card_id, area_name)) in stage_positions.iter().enumerate() {
        if card_id == -1 {
            continue;
        }
        if let Some(card) = game_state.card_database.get_card(card_id) {
            // The slot index IS the area: `stage_positions` is ordered
            // left/center/right, which is `MemberArea::from_index`'s
            // 0/1/2 — no string parse (and no `String` allocation on
            // `from_str`'s error path) needed.
            let card_position = MemberArea::from_index(slot).unwrap_or(MemberArea::Center);
            // PRINTED abilities PLUS runtime-gained ones
            // (「…が持つ起動能力をすべて得る」). A gained activation is a real
            // activation — `handle_use_ability`'s `find_gained_activation`
            // resolves it — so it has to be OFFERED on the same terms. Only
            // `card.abilities` used to be walked here, which left a copied 起動
            // executable but invisible: a player, and the bot, could never pick
            // it. Gained slots carry the shared
            // `GAINED_ABILITY_INDEX_BASE + gained_idx` encoding, which is what
            // `handle_use_ability` decodes back to this exact entry.
            //
            // The gates and action construction run as a closure over the two
            // ability sources, so neither needs an intermediate collection:
            // printed abilities are `AbilityRef`s borrowed through `peek()`
            // (no atomic RMW after the first decode), and gained abilities are
            // borrowed straight from `gained_card_abilities` instead of being
            // deep-cloned into a fresh `Arc` on every pass.
            let mut offer_activation = |ability_index: usize, ability: &crate::card::Ability| {
                #[cfg(not(feature = "no_std"))]
                let _t = crate::timer::Timer::start("gen::stage_offer");
                if !crate::ability::util::ability_trigger_can_activate(ability) {
                    return;
                }
                // ver.1.09 (PL!HS-bp8-007-P): a 常時 「コスト4以下のメンバーの
                // 起動能力は起動できない」 lock. It applies to BOTH stages and is
                // re-evaluated live, so waiting/removing 桂城 泉 reopens the
                // activations on the very next action-generation pass. Only 起動
                // abilities are affected — メイン / 自動 stay available.
                if ability.has_trigger(crate::triggers::TriggerKind::Activation)
                    && crate::ability::util::start_ability_activation_suppressed(
                        game_state, card_id,
                    )
                {
                    return;
                }
                // 「…場合のみ起動できる」 — withhold the action when the gate does not hold.
                // The resolver enforces this too, but only at resolve time and only while
                // the cost is unpaid, so without this the player was offered an action that
                // could not be taken. See `ability_activation_gate_holds`.
                // Subject owner is known here (active player's own stage
                // slot), so thread it instead of paying a locate_card scan.
                if !crate::ability::util::ability_activation_gate_holds_for_player(
                    game_state,
                    ability,
                    card_id,
                    Some(active_player),
                ) {
                    return;
                }
                if !crate::zones::check_effect_position(
                    ability
                        .effect
                        .as_ref()
                        .and_then(|e| e.filter().activation_position.as_deref()),
                    card_position,
                ) {
                    return;
                }

                // Skip abilities that can only activate from the discard pile or hand
                if crate::ability::util::activates_from_discard(ability)
                    || crate::ability::util::activates_from_hand(ability)
                {
                    return;
                }

                let trigger_info = ability
                    .triggers
                    .as_ref()
                    .map(|t| action_desc!(" ({})", t))
                    .unwrap_or_default();

                // Use-limit + effective-cost payable gate, shared with
                // the discard loop (see activation_offer_cost).
                let offer_cost = {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("gen::stage_cost");
                    activation_offer_cost(
                        game_state,
                        ability,
                        card_id,
                        ability_index,
                        &mut self.cost_facts_cache,
                        active_player,
                    )
                };
                let Some((base_cost, effective_cost)) = offer_cost else {
                    return;
                };
                // Debut-from-waitroom activations (「控え室から…登場させる」,
                // idx 66 Sayaka bp5-002 ab#1): the effect is mandatory and
                // needs BOTH an eligible waitroom member and an empty
                // stage area. Without either, the offer would charge the
                // activation cost and then fizzle — mandatory components
                // that cannot be satisfied are NOT offered (same rule as
                // the payable check above; legal_action_parity pins).
                if let Some(eff) = ability.effect.as_deref() {
                    if eff.action == crate::ability::enums::ActionType::MoveCards
                        && eff.destination.map(|z| z.as_str()) == Some("empty_area")
                        && matches!(eff.source.map(|z| z.as_str()), Some("discard") | Some("waitroom"))
                    {
                        let has_empty_area = active_player
                            .stage
                            .stage
                            .iter()
                            .any(|&s| s == crate::constants::EMPTY_SLOT);
                        let wanted_type = eff.filter().card_type.as_ref();
                        let cost_limit = eff.filter().cost_limit;
                        let cost_op = eff.filter().cost_limit_operator;
                        let has_eligible = active_player.waitroom.cards.iter().any(|&cid| {
                            let Some(c) = game_state.card_database.get_card(cid) else {
                                return false;
                            };
                            if wanted_type.is_some_and(|ct| c.card_type != *ct) {
                                return false;
                            }
                            let Some(limit) = cost_limit else { return true };
                            let Some(cost) = c.cost.map(|v| v as i16) else {
                                return false;
                            };
                            let limit = limit as i16;
                            match cost_op {
                                Some(crate::card::Operator::Lte) | None => cost <= limit,
                                Some(crate::card::Operator::Gte) => cost >= limit,
                                Some(crate::card::Operator::Lt) => cost < limit,
                                Some(crate::card::Operator::Gt) => cost > limit,
                                Some(crate::card::Operator::Eq) => cost == limit,
                            }
                        });
                        if !has_empty_area || !has_eligible {
                            return;
                        }
                    }
                    // Self-move-to-group-area activations (idx 139 Seira
                    // bp5-111: 「『Aqours』か『Saint Snow』のメンバーが
                    // いるエリアにポジションチェンジする」): the effect
                    // needs ANOTHER area whose occupant matches the
                    // group filter. Without one the offer charges the
                    // cost and fizzles — same parity rule as above.
                    // Narrow to the self-move shape (exclude_self, no
                    // target_member): move-a-selected-member abilities
                    // (target_member="select") read their groups as a
                    // SOURCE filter instead and are not gated here.
                    if eff.action == crate::ability::enums::ActionType::PositionChange
                        && eff.filter().exclude_self.unwrap_or(false)
                        && eff.filter().target_member.as_deref().is_none()
                        && eff.filter().group_names.as_deref()
                            .is_some_and(|gs| !gs.is_empty())
                    {
                        let groups = eff.filter().group_names.as_deref().expect("checked non-empty");
                        let own_slot = card_position as usize;
                        let has_destination = active_player
                            .stage
                            .stage
                            .iter()
                            .enumerate()
                            .any(|(slot, &cid)| {
                                slot != own_slot
                                    && cid != crate::constants::EMPTY_SLOT
                                    && groups.iter().any(|g| {
                                        crate::ability::util::card_matches_group_str(
                                            &game_state.card_database,
                                            cid,
                                            Some(g.as_str()),
                                        )
                                    })
                            });
                        if !has_destination {
                            return;
                        }
                    }
                    // Activate-a-waited-member activations (idx 298
                    // Tsubasa: primary change_state active on either
                    // stage): with NO waited member on the targeted
                    // stage(s) the offer would charge the discard cost
                    // and fizzle — same parity rule as the gates above.
                    // Member-scoped only (card_type member_card):
                    // energy-activation effects share the action and
                    // must not be gated. Corpus runtime hits at this
                    // shape: idx298 (both) and idx305 (self, top-level).
                    let activate_primary: Option<&crate::card::AbilityEffect> =
                        if eff.action
                            == crate::ability::enums::ActionType::ConditionalOnResult
                        {
                            eff.primary_effect().map(|b| b.as_ref())
                        } else {
                            Some(eff)
                        };
                    if let Some(p) = activate_primary {
                        if p.action == crate::ability::enums::ActionType::ChangeState
                            && p.filter().state_change.as_ref().map(|s| s.as_str()) == Some("active")
                            && p.filter().card_type.as_ref()
                                .is_some_and(|ct| ct.as_card_str() == "member_card")
                        {
                            let has_waited = |player: &crate::player::Player| {
                                player.stage.stage.iter().any(|&cid| {
                                    cid != crate::constants::EMPTY_SLOT
                                        && game_state.mods.get_orientation_modifier(cid)
                                            == Some("wait")
                                })
                            };
                            let target = p.target.as_deref().unwrap_or("self");
                            // Fail-closed gate: an unresolvable opponent
                            // reads as not-met for the opponent side
                            // (`is_some_and` → false), so an opponent-only
                            // activation is not offered; a "both" activation
                            // still offers on the active player's own waited
                            // member. Wrong-player prompts never happen here.
                            let ok = match target {
                                "opponent" => game_state
                                    .try_resolve_target_player("opponent")
                                    .is_some_and(has_waited),
                                "both" => {
                                    has_waited(active_player)
                                        || game_state
                                            .try_resolve_target_player("opponent")
                                            .is_some_and(has_waited)
                                }
                                _ => has_waited(active_player),
                            };
                            log::debug!(
                                "[ACTIVATE_OFFER_GATE] card={} target={} has_waited_target={}",
                                card_id,
                                target,
                                ok
                            );
                            if !ok {
                                return;
                            }
                        }
                    }
                }
                let mut ua = make_action_params(
                    ActionType::UseAbility,
                    action_desc!(
                        "E{} {} ({}): {}{}",
                        effective_cost,
                        card.name,
                        area_name,
                        ability.full_text,
                        trigger_info
                    ),
                    ActionParameters {
                        card_id: Some(card_id),
                        // Display-only fields; bot routes UseAbility by card_id alone.
                        display: display_fields(|d| {
                            if cfg!(not(feature = "profiling")) && action_display_enabled() {
                                d.stage_area = Some(area_name.to_string());
                                d.card_name = Some(card.name.to_string());
                                d.card_no = Some(card.card_no.to_string());
                                d.source_ability = Some(ability.full_text.clone());
                            }
                        }),
                        ability_index: Some(ability_index),
                        base_cost: Some(base_cost),
                        final_cost: Some(effective_cost),
                        ..make_params()
                    },
                );
                if action_display_enabled() {
                    ua.description_ja = Some(action_desc!(
                        "E{} {} ({}): {}{}",
                        effective_cost,
                        card.name,
                        area_label_ja(area_name),
                        ability.full_text,
                        trigger_info
                    ));
                }
                self.actions.push(ua);
            };
            for (ability_index, ar) in card.abilities.iter().enumerate() {
// `peek()` — read-only, so repeat generation passes skip
                // the `resolve()` atomic entirely (see `AbilityRef::peek`).
let owned;
                let ability = crate::resolve_ability!(ar, owned);
                offer_activation(ability_index, ability);
            }
            if let Some(gained_list) = game_state.gained_card_abilities.get(&card_id) {
                for (gained_index, gained) in gained_list.iter().enumerate() {
                    offer_activation(
                        crate::ability::types::GAINED_ABILITY_INDEX_BASE + gained_index,
                        gained,
                    );
                }
            }
        }
    }
    } // end if !activation_prohibited (stage)
    }
}

impl GenCtx<'_> {
    /// Discard-pile activation scan (X3 verbatim move): offer every
    /// activatable ability of every waitroom card via the
    /// `discard_abilities` index.
    fn generate_discard_activation_actions(&mut self, activation_prohibited: bool) {
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("gen::discard_scan");
        let game_state = self.game_state;
        let active_player = self.active_player;
        if !activation_prohibited {
    for &card_id in &active_player.waitroom.cards {
        let discard_indices =
            game_state.card_database.discard_ability_indices(card_id);
        if discard_indices.is_empty() {
            continue;
        }
        if let Some(card) = game_state.card_database.get_card(card_id) {
            for &ability_index_u16 in discard_indices {
                let ability_index = usize::from(ability_index_u16);
                let Some(ar) = card.abilities.get(ability_index) else {
                    continue;
                };
                // `peek()` first: this loop runs once per waitroom ability on
                // every action-generation call, and `resolve()` costs an
                // `Arc::clone` (an atomic RMW on the decode slot shared by
                // every worker thread) purely to read a few fields. The
                // `resolve()` arm covers a not-yet-decoded slot.
                let owned;
                let ability = crate::resolve_ability!(ar, owned);
                if !crate::ability::util::ability_trigger_can_activate(&ability) {
                    continue;
                }
                // Same 「…のみ起動できる」 gate as the stage path above.
                // Subject owner known (active player's own waitroom).
                if !crate::ability::util::ability_activation_gate_holds_for_player(
                    game_state,
                    &ability,
                    card_id,
                    Some(active_player),
                ) {
                    continue;
                }

                // Same use-limit + effective-cost gate as stage
                // activations (see activation_offer_cost).
                let offer_cost = {
                    #[cfg(not(feature = "no_std"))]
                    let _t = crate::timer::Timer::start("gen::discard_cost");
                    activation_offer_cost(
                        game_state,
                        ability,
                        card_id,
                        ability_index,
                        &mut self.cost_facts_cache,
                        active_player,
                    )
                };
                let Some((base_cost, effective_cost)) = offer_cost else {
                    continue;
                };
                let mut ua = make_action_params(
                    ActionType::UseAbility,
                    action_desc!(
                        "E{} {} (discard, 起動): {}",
                        effective_cost,
                        card.name,
                        ability.full_text
                    ),
                    ActionParameters {
                        card_id: Some(card_id),
                        // Display-only fields; profiling/bot routes UseAbility by card_id.
                        display: display_fields(|d| {
                            if cfg!(not(feature = "profiling")) && action_display_enabled() {
                                d.card_name = Some(card.name.to_string());
                                d.card_no = Some(card.card_no.to_string());
                                d.source_ability = Some(ability.full_text.clone());
                            }
                        }),
                        ability_index: Some(ability_index),
                        base_cost: Some(base_cost),
                        final_cost: Some(effective_cost),
                        ..make_params()
                    },
                );
                if action_display_enabled() {
                    ua.description_ja = Some(action_desc!(
                        "E{} {} (控え室, 起動): {}",
                        effective_cost,
                        card.name,
                        ability.full_text
                    ));
                }
                self.actions.push(ua);
            }
        }
    }
    } // end if !activation_prohibited (discard)
    }
}

fn generate_live_card_set_actions(game_state: &GameState) -> Vec<Action> {
    #[cfg(not(feature = "no_std"))]
    let _timer = crate::timer::Timer::start("generate_live_card_set_actions");
    let active_player = game_state.active_player();

    // The deciding player is always the active one (first attacker in the
    // first window, second attacker in the second).
    let player_name = if game_state.active_player_index() == 0 {
        "Player 1"
    } else {
        "Player 2"
    };

    // Pre-size the buffer: this function runs once per live card set
    // window (407,533 calls per benchmark, the most-called function in
    // the profile) and `vec![ConfirmLiveCard]` starts at capacity 1
    // while pushing one action per hand card (~5-10), so it was
    // reallocating and memcpy-ing on every call. Hand cards are capped
    // by the deck, so 48 is a safe upper bound.
    let mut actions = Vec::with_capacity(48);
    actions.push({
        let mut a = make_action_params(
            ActionType::ConfirmLiveCardSet,
            action_desc!("Confirm {}'s live card set", player_name),
            ActionParameters { ..make_params() },
        );
        if action_display_enabled() {
            a.description_ja = Some(action_desc!("{}のライブカードセットを確定", player_name));
        }
        a
    });

    let max_live_cards = 3i32 - i32::from(active_player.live_card_set_limit_reduction);
    let already_selected = game_state.live_card_selected_indices.len();
    let max_allowed = max_live_cards.max(0).usize_count();
    for (hand_index, card_id) in active_player.hand.cards.iter().enumerate() {
        let is_selected = game_state
            .live_card_selected_indices
            .contains(&hand_index.u8_count());
        let at_limit = already_selected >= max_allowed;
        if at_limit && !is_selected {
            continue;
        }
        let card = game_state.card_database.get_card(*card_id);
        // Rule 8.2.2 / 8.2.4: 「自身の**手札のカード**を3枚まで選んで裏向きに
        // 自身のライブカード置き場に置き」 — ANY hand card may be set, not just
        // live cards. Non-live cards are legal here and are evicted later by
        // rule 8.3.4 (`check_invalid_live_cards` moves every non-live card in
        // the live card area to the waitroom at the start of the performance
        // phase). Filtering this list to `is_live()` was a rules violation.
        // Same marker-prefix convention as mulligan rows.
        let a = hand_card_toggle_row(
            ActionType::SelectLiveCard,
            card,
            *card_id,
            hand_index,
            is_selected,
        );
        actions.push(a);
    }

    actions
}
