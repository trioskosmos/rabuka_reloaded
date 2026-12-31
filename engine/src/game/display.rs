#[cfg(not(feature = "no_std"))]
use crate::core::constants::CountCast;
use crate::ability::debug::AbDebug;
use crate::ability::queue::QueueState;
use crate::card::{CardDatabase, CardId};
use crate::card::HeartColor;
use crate::game_state::{GameState, LOG_BOUND_RULE, LOG_BOUND_STRUCTURED};
use crate::player::Player;
use crate::types::PerformanceSnapshot;
use crate::zones::Orientation;
use crate::{HashMap, HashSet};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "serde_support")]
use serde::{Deserialize, Serialize};

/// Index into the 8-slot display heart arrays, or None when the colour has no
/// slot there.
///
/// `HeartColor::index()` is 8 for Orange - OUTSIDE the 8-wide arrays every
/// caller indexes - so Orange must be dropped here like BAll/Draw/Score, or
/// the display panics out of bounds. The engine's heart space is the 8-bucket
/// one (see `HeartColor::index`); Orange is a printed marker colour that never
/// belongs to it.
fn heart_color_index(color: &HeartColor) -> Option<usize> {
    match color {
        HeartColor::BAll | HeartColor::Draw | HeartColor::Score | HeartColor::Orange => None,
        HeartColor::All => Some(color.index()),
        other => Some(other.index()).filter(|&i| i < 8),
    }
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct TempEffectDisplay {
    pub effect_type: String,
    pub duration: String,
    pub created_turn: u8,
    pub target_player_id: String,
    pub description: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    #[cfg(feature = "serde_support")]
    pub effect_data: Option<serde_json::Value>,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct ReplacementEffectDisplay {
    pub card_id: i16,
    pub player_id: String,
    pub original_event: String,
    pub is_choice_based: bool,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityQueueEntryDisplay {
    pub card_no: String,
    pub player_id: String,
    pub trigger_type: String,
    pub completed: bool,
    pub cost_paid: bool,
    pub effect_started: bool,
    pub choice_player_id: Option<String>,
    pub ability_text: String,
    pub card_id: Option<i16>,
    pub ability_index: usize,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct DebutTriggerDisplay {
    pub ability_key: String,
    pub card_id: i16,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct AbilityApplicationDisplay {
    pub source_card_id: i16,
    pub effect_type: String,
    pub target_card_id: i16,
    pub amount: i16,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_text: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub heart_color: Option<u8>,
}

/// UI-facing attribution entry: one bonus on one card, attributed to the
/// card/ability that granted it. Keyed by target card id in
/// GameStateDisplay::effect_attribution.
#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct BonusSourceDisplay {
    pub source_card_id: i16,
    pub ability_text: String,
    /// Bonus category: blade | heart | score | score_set | cost | cost_set |
    /// need_heart | gained_ability
    pub kind: String,
    /// `i16`, matching `ModifierEntry` — this is a projected modifier, not a
    /// computed score. Serde writes it as the same JSON number either way, so
    /// narrowing costs the wire nothing.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub amount: i16,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub color: Option<String>,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct CardDisplay {
    pub card_no: String,
    pub name: String,
    #[cfg_attr(feature = "serde_support", serde(rename = "type"))]
    pub card_type: String,
    pub orientation: Option<String>,
    pub base_heart: Option<HashMap<String, u8>>,
    pub blade: u8,
    pub total_blade: u8,
    pub id: i16,
    pub ability_text: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub hidden: bool,

    // ════════════════════════════════════════════════════════════════
    // Texticon / status badge fields
    //
    // These are rendered as small image badges on the card in the UI.
    // There are TWO categories:
    //
    //  1. Additive bonuses (bonus_*) — from Modify* / GainResource actions
    //     → shown with +/- prefix: e.g. "+2 Blade", "-1 Cost", "+3 Score"
    //     → appears when the value is non-zero
    //
    //  2. Set/override values (set_*) — from Set* actions
    //     → shown with PLAIN number (no +/-): e.g. "5 Blade", "3 Hearts"
    //     → represents an absolute override, not an incremental change
    //
    //  3. Trigger badges (bonus_triggers) — from GainAbility actions
    //     → shown as trigger-type texticon: jyouji.png, live_success.png, etc.
    //     → no numeric value, just the icon
    //
    // ════════════════════════════════════════════════════════════════

    // ── Additive bonuses (ModifyBlade, GainResource blade) ──
    // Shows icon_blade.png with "+N" or "-N"
    //
    // Every numeric badge field from here down is an `i8`, for one shared
    // reason: each is a projected `ModifierEntry` total or set value — a delta
    // on a printed stat, not a computed total. They were `i32` because
    // `ModifierEntry::total()` used to widen, and then `i16` because that is
    // the engine's storage width. `i8` is the width the VALUE actually has:
    // the largest single modifier anywhere in `abilities.json` is 17, and
    // these are render-only figures for a badge on one card.
    //
    // The narrowing is CLAMPING, never `as`. An `as i8` on a value past 127
    // would wrap to a negative number and render as e.g. "-129 Blade"; the
    // `i8_count()` used when building these clamps to 127 instead, so the
    // badge shows the largest meaningful figure. The engine's own i16 values
    // are untouched, so nothing about the rules depends on this.
    //
    // On the wire they are unchanged — serde emits the same JSON number for an
    // i8 as for an i32.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub bonus_blade: i8,

    // ── Additive heart bonuses (ModifyHeart, GainResource heart) ──
    // Shows per-color heart icons with "+N" or "-N"
    //
    // `Vec<i8>` rather than `Vec<i16>`: a heart requirement is 0..=6, so
    // these halve the per-card heap for the same reason the scalars above
    // are `i8`. This vector is allocated per card, per zone, per display
    // refresh — it is the hottest allocation in the display path.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub bonus_hearts: Vec<i8>,

    // ── Additive score bonus (ModifyScore, GainAbility score) ──
    // Shows icon_score.png with "+N" or "-N"
    // NOTE: GainAbility(constant trigger) contributes to this via
    // recalculate_constants → score_modifier, but does NOT add a
    // jyouji.png trigger icon. The trigger type is in bonus_triggers.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub bonus_score: i8,

    // ── Additive cost modifier (ModifyCost) ──
    // Shows icon_energy.png with "+N" or "-N"
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub bonus_cost: i8,

    // ── Set/override blade (SetBladeCount, SetBladeType) ──
    // Shows icon_blade.png with plain "N" (no +/-)
    // Separate from bonus_blade so both can appear simultaneously:
    // e.g. set_blade=5 (base) + bonus_blade=+2 (modifier)
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub set_blade: i8,

    // ── Set/override hearts (SetHeartType) ──
    // Shows per-color heart icons with plain "N" (no +/-)
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub set_hearts: Vec<i8>,

    // ── Set/override score (SetScore) ──
    // Shows icon_score.png with plain "N" (no +/-)
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub set_score: i8,

    // ── Set/override cost (SetCost, SetCostToUse) ──
    // Shows icon_energy.png with plain "N" (no +/-)
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub set_cost: i8,

    // ── Gained ability trigger texticons (GainAbility) ──
    // Populated from gained_card_abilities in game_state_to_display.
    // Each entry is a trigger type name like "jyouji", "live_success",
    // "toujyou", "kidou", "jidou" — the frontend maps these to texticon
    // images.
    // Without this field, gain_ability effects would have NO texticon
    // indicator on the card, even though they grant persistent abilities.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub bonus_triggers: Vec<String>,

    // ── Heart color transform (SetHeartType → "transform heart to X") ──
    // Shows a heart texticon overlay indicating all hearts now count as
    // that color.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub heart_transform: Option<String>,

    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cost: Option<u8>,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct ZoneDisplay {
    pub cards: Vec<CardDisplay>,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct PlayerDisplay {
    pub hand: ZoneDisplay,
    pub energy: ZoneDisplay,
    pub stage: StageDisplay,
    pub live_zone: ZoneDisplay,
    pub success_live_card_zone: ZoneDisplay,
    pub waitroom: ZoneDisplay,
    pub discard: ZoneDisplay,
    pub main_deck_count: usize,
    pub energy_deck_count: usize,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_resolution_cards: Vec<CardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub score_modifiers: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub total_hearts: Vec<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_need_hearts: Vec<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub selected_need_hearts: Vec<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub current_score: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_card_scores: HashMap<String, u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub gained_abilities: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub active_restrictions: Vec<String>,
    // Same reasoning as the per-card badge fields on `CardDisplay`: these are
    // projected modifier values rendered as figures, so they are `i8` and are
    // clamped (never `as`-truncated) at the point they are built.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub need_heart_modifiers: HashMap<String, Vec<i8>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub mulligan_selection: Option<Vec<usize>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_card_selection: Option<Vec<usize>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub blade_buffs: Vec<i8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub heart_buffs: Vec<Vec<i8>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cost_reduction: i8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub prevent_baton_touch: i8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub prevent_baton: i8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub deployed_this_turn: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub debut_count_this_turn: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub id: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub name: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub is_first_attacker: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub exclusion_zone: ZoneDisplay,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub energy_active_count: usize,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub stage_hearts: Option<HashMap<String, u8>>,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct StageDisplay {
    pub left_side: Option<CardDisplay>,
    pub center: Option<CardDisplay>,
    pub right_side: Option<CardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub left_under: Vec<CardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub center_under: Vec<CardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub right_under: Vec<CardDisplay>,
}

#[derive(Clone)]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct RevealedCardDisplay {
    pub card_id: i16,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub source_card_id: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub source_card_name: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub owner: i8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub is_private: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub reveal_type: String,
}

impl RevealedCardDisplay {
    pub fn from_card_and_meta(
        card_id: i16,
        meta: Option<&crate::core::game_state::RevealedCardMeta>,
        card_database: &CardDatabase,
    ) -> Self {
        RevealedCardDisplay {
            card_id,
            source_card_id: meta.and_then(|m| m.source),
            // The meta no longer stores the source card's name: it is a pure
            // function of `source` over the immutable card database, so it is
            // resolved here, once per display, instead of once per reveal.
            source_card_name: meta
                .and_then(|m| m.source)
                .and_then(|sid| card_database.get_card(sid))
                .map(|c| c.name.to_string()),
            owner: meta
                .and_then(|m| m.owner)
                .and_then(|o| i8::try_from(o).ok())
                .unwrap_or(-1i8),
            is_private: meta.map(|m| m.is_private).unwrap_or(false),
            reveal_type: meta
                .map(|m| m.reveal_type.as_str().to_string())
                .unwrap_or_default(),
        }
    }
}

#[derive()]
#[cfg_attr(feature = "serde_support", derive(Serialize, Deserialize))]
pub struct GameStateDisplay {
    pub turn: u8,
    pub phase: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub active_player: String,
    pub player1: PlayerDisplay,
    pub player2: PlayerDisplay,
    #[cfg(feature = "serde_support")]
    pub pending_choice: Option<serde_json::Value>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub looked_cards: ZoneDisplay,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub rule_log: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub structured_log: Vec<crate::types::LogEntry>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub performance_results: Option<HashMap<String, PerformanceSnapshot>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub performance_history: Vec<PerformanceSnapshot>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub game_over: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub winner: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub waiting_for_opponent: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub mode: String,
    // --- Internal tracking fields for game state modal ---
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub current_turn_phase: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub game_result: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub is_first_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub baton_touch_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub baton_touch_zero_cost: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub baton_touch_replaced_member_cost: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub baton_touch_replaced_member_id: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub baton_touch_arriving_card_id: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub loop_detected: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cards_moved_this_turn: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cards_appeared_this_turn: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub areas_placed_this_turn: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_area_move_card_id: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_area_move_by_player: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_energy_placed_by_effect: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub batch_movements: Vec<crate::types::MovementEvent>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_energy_placed_by_player: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub position_change_occurred_this_turn: bool,
    /// Batch-level stage-area-to-stage-area position changes in execution
    /// order. Each entry records one card's movement between left/center/right
    /// positions on stage. A swap between two cards produces 2 entries.
    /// Cleared per ability batch (after all triggered abilities resolve).
    ///
    /// UI use: drive position-change animations on the stage display. Iterate
    /// in order and animate each card from old_position → new_position
    /// (0=left, 1=center, 2=right). All entries in this list are one batch
    /// and should animate together (e.g. a formation change where all 3 cards
    /// rearrange produces 4-6 entries).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub position_changes: Vec<crate::types::PositionChangeEvent>,
    /// Same data as position_changes but keyed by card ID for per-card
    /// lookups. Each card's entry is its full position-change history
    /// within this batch — useful when a card moves multiple times
    /// (e.g. left→center in one swap, then center→right in another).
    ///
    /// UI use: display a "card moved" badge/tooltip on individual member
    /// cards showing where it moved. Check if a card ID appears here to
    /// highlight it as "moved this batch". The Vec length tells you how
    /// many times it moved (usually 1, up to 3 for a full rotation).
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub position_changes_by_card: HashMap<i16, Vec<crate::types::PositionChangeEvent>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub formation_change_occurred_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub opponent_live_success_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub opponent_live_no_excess_heart_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub self_no_excess_heart_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub opponent_live_surplus_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub self_live_surplus_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_success_triggered_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_surplus_ready_this_turn: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cheer_checks_required: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cheer_checks_done: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub turn_limited_abilities_used: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub auto_ability_trigger_counts: HashMap<CardId, u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub non_stackable_effects: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub prohibition_effects: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub delayed_prohibition_effects: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cannot_live_players: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cannot_activate_members: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_cannot_activate_members: Vec<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_ability_statuses: Vec<crate::types::ConstantAbilityStatus>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub negated_abilities: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub temporary_effects: Vec<TempEffectDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub replacement_effects: Vec<ReplacementEffectDisplay>,

    // === New comprehensive fields ===
    // Ability Queue
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_queue_state: String,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_queue_current_index: usize,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_queue_entries: Vec<AbilityQueueEntryDisplay>,

    // RPS
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub rps_winner: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player1_rps_choice: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player2_rps_choice: Option<u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_rps_player_id: Option<u8>,

    // Card/Ability Runtime
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub activating_card: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub activating_ability_index: Option<usize>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub just_completed_ability_key: Option<u32>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub this_batch_triggered_ability_ids: Vec<u32>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub turn1_abilities_played: Vec<CardId>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub turn2_abilities_played: HashMap<CardId, u8>,
    // Move Tracking
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub recently_moved_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub recently_moved_from_zone: Option<String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_vacated_stage_area: Option<String>,

    // Live/Cheer
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub cheer_check_completed: bool,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player1_cheer_blade_heart_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player2_cheer_blade_heart_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player1_cheer_revealed_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub player2_cheer_revealed_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub revealed_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub initial_yell_revealed_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub re_yell_revealed_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub revealed_card_info: Vec<RevealedCardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub revealed_cost_card_info: Vec<RevealedCardDisplay>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_success_replacement_card_id: Option<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub pending_success_replacement_player_id: Option<String>,

    // Resolution/Misc
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub resolution_zone_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub revealed_cost_cards: Vec<i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub ability_applications: Vec<AbilityApplicationDisplay>,
    /// Per-target-card bonus attribution (source card + ability text for every
    /// persistent bonus on the card). Built from the constant/success-zone
    /// source maps and gained-ability provenance.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub effect_attribution: HashMap<i16, Vec<BonusSourceDisplay>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_state_change_wait_to_active_count: u8,

    // GameModifiers constant* breakdown
    //
    // These mirror the engine's own `constant_*_bonuses` fields one-for-one,
    // and those are `i16` modifiers. Copying them into `i32` here meant every
    // value was widened on the way into the display and never used at the
    // wider width. Serde emits the same JSON number either way, so the wire
    // format is unchanged.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_blade_bonuses: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_cost_bonuses: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_score_bonuses: HashMap<i16, i16>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_heart_bonuses: HashMap<i16, HashMap<String, i16>>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_global_need_heart: Vec<[String; 3]>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub constant_score_sources: Vec<[String; 3]>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub blade_type_modifiers: HashMap<i16, String>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub heart_override: HashMap<i16, [String; 2]>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub delayed_cannot_active: HashMap<i16, u8>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_cost_discard_count: u8,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub last_cost_energy_count: u8,

    // Cheer/Blade heart tracking
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub mulligan_selected_indices: Vec<usize>,
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub live_success_total_score: Option<u8>,
}

pub fn card_to_display(
    card_id: i16,
    card_db: &CardDatabase,
    orientation: Option<Orientation>,
    blade_modifier: i16,
) -> Option<CardDisplay> {
    use crate::constants::CountCast;
    card_db.get_card(card_id).map(|card| {
        let base_heart = card.base_heart.as_ref().map(|bh| {
            bh.hearts
                .iter()
                .map(|(color, count)| (color.as_str().to_string(), *count))
                .collect()
        });
        // No set figures are available on this reduced path, so the printed
        // blade is always the base — but the total still goes through
        // `effective_stat` so the saturation rule matches the full builder
        // rather than being restated here.
        let total_blade = crate::constants::effective_stat(card.blade, blade_modifier);
        CardDisplay {
            card_no: card.card_no.to_string(),
            name: card.name.to_string(),
            card_type: format!("{:?}", card.card_type),
            orientation: orientation.map(|o| format!("{:?}", o)),
            base_heart,
            blade: card.blade,
            total_blade: if orientation == Some(Orientation::Wait) {
                0
            } else {
                total_blade
            },
            id: card_id,
            ability_text: Some(card.ability_text().to_string()),
            bonus_blade: blade_modifier.i8_count(),
            bonus_hearts: Vec::new(),
            bonus_score: 0,
            bonus_cost: 0,
            set_blade: 0,
            set_hearts: Vec::new(),
            set_score: 0,
            set_cost: 0,
            bonus_triggers: Vec::new(),
            heart_transform: None,
            hidden: false,
            cost: card.cost,
        }
    })
}

/// Build a CardDisplay with both additive and set/override modifiers.
///
/// ── Texticon status indicator summary ──
///
/// Ability Action          | bonus_* (with +/-) | set_* (plain) | bonus_triggers
/// ────────────────────────┼────────────────────┼───────────────┼───────────────
/// ModifyBlade             | bonus_blade        | —             | —
/// GainResource(blade)     | bonus_blade        | —             | —
/// SetBladeCount           | —                  | set_blade     | —
/// SetBladeType            | —                  | set_blade     | —
/// ModifyHeart             | bonus_hearts       | —             | —
/// GainResource(heart)     | bonus_hearts       | —             | —
/// SetHeartType            | —                  | set_hearts    | —
/// ModifyScore             | bonus_score        | —             | —
/// SetScore                | —                  | set_score     | —
/// ModifyCost              | bonus_cost         | —             | —
/// SetCost / SetCostToUse  | —                  | set_cost      | —
/// GainAbility(constant)   | bonus_score*       | —             | "jyouji"
/// GainAbility(live_start) | —                  | —             | "live_start"
/// GainAbility(live_success)| —                 | —             | "live_success"
/// GainAbility(debut)      | —                  | —             | "toujyou"
///
/// * GainAbility with constant trigger also adds bonus_score in
///   recalculate_constants (via score_modifier), but the trigger
///   texticon is only in bonus_triggers.
///
/// One-shot actions (Draw, Discard, Look, Reveal, Charge, Move,
/// PositionChange, ChangeState, etc.) produce NO texticon because
/// they have no persistent status on the card.
///
/// Restriction / Prohibition actions affect game rules but are tracked
/// in prohibition_effects internally, not as card texticons.
///
/// One card's effective figures, pulled out of the modifier tables.
///
/// Modifiers live in a dozen parallel maps keyed by card id. Passing them as a
/// dozen positional arguments meant a reader had to know that argument six was
/// `score_additive` and argument seven `heart_additive`; passing this instead
/// means the call site says `mods.of(id)` and the lookup lives in one place.
///
/// The heart maps and trigger list are owned rather than borrowed because a
/// card absent from a table yields an empty map, and a borrow of that
/// temporary would not outlive the call.
///
/// Every figure is `i8`: each one IS a `ModifierEntry` total or set value
/// pulled straight out of the modifier tables, and the largest single modifier
/// in `abilities.json` is 17. The maps stay `i16` (the engine's own width) —
/// this struct is the CLAMPING point, so a pathological accumulated value
/// saturates at ±127 here instead of wrapping into a wrong-signed badge.
pub struct CardFigures {
    /// Additive modifiers (accumulated via `add_*` / `+=`) — shown with a
    /// +/- prefix.
    pub blade: i8,
    pub score: i8,
    pub heart: HashMap<crate::card::HeartColor, i8>,
    pub cost: i8,
    /// Absolute set/override modifiers (set via `set_*`) — shown without a
    /// +/- prefix. A non-zero value replaces the printed figure outright
    /// rather than adjusting it.
    pub blade_set: i8,
    pub score_set: i8,
    pub heart_set: HashMap<crate::card::HeartColor, i8>,
    pub cost_set: i8,
    /// 「ハートをXに変える」 — the whole heart set becomes this colour.
    pub heart_transform: Option<crate::card::HeartColor>,
    /// Trigger texticon badges for gained abilities (e.g. "jyouji").
    pub bonus_triggers: Vec<String>,
}

/// The per-card modifier tables the display layer reads.
///
/// `i16` throughout, matching `ModifierEntry` and `SharedDisplay`. The
/// `*_additive` tables are derived as `total - set`, so they are modifier
/// values too, not computed figures.
pub struct DisplayModifiers<'a> {
    pub blade_additive: &'a HashMap<i16, i16>,
    pub blade_set: &'a HashMap<i16, i16>,
    pub score_additive: &'a HashMap<i16, i16>,
    pub score_set: &'a HashMap<i16, i16>,
    pub heart_additive: &'a HashMap<i16, HashMap<crate::card::HeartColor, i16>>,
    pub heart_set: &'a HashMap<i16, HashMap<crate::card::HeartColor, i16>>,
    pub heart_color_multiplier: &'a HashMap<i16, crate::card::HeartColor>,
    pub cost_additive: &'a HashMap<i16, i16>,
    pub cost_set: &'a HashMap<i16, i16>,
    pub bonus_triggers: &'a HashMap<i16, Vec<String>>,
}

/// Clamp a per-colour heart modifier table from the engine's `i16` to the
/// `i8` the display renders. An absent card yields an empty map, which is what
/// "no heart modifiers" means.
fn clamp_heart_map(
    src: Option<&HashMap<crate::card::HeartColor, i16>>,
) -> HashMap<crate::card::HeartColor, i8> {
    use crate::constants::CountCast;
    src.map(|m| {
        m.iter()
            .map(|(&c, &v)| (c, v.i8_count()))
            .collect()
    })
    .unwrap_or_default()
}

impl DisplayModifiers<'_> {
    /// The figures for `card_id`. A card absent from every table gets zeros,
    /// which is exactly what having no modifiers means.
    ///
    /// This is THE narrowing point from the engine's `i16` modifier tables to
    /// the `i8` figures `CardFigures` carries for rendering. Every value
    /// crosses here and nowhere else, which is what makes the saturating
    /// behaviour a property of one function instead of a property to check at
    /// each of a dozen assignment sites. `i8_count` clamps; an `as i8` would
    /// wrap, and a wrapped modifier flips the SIGN of a badge — a 200-point
    /// blade bonus rendering as "-56 Blade", which reads as a penalty.
    fn of(&self, card_id: i16) -> CardFigures {
        use crate::constants::CountCast;
        CardFigures {
            blade: self.blade_additive.get(&card_id).copied().unwrap_or(0).i8_count(),
            score: self.score_additive.get(&card_id).copied().unwrap_or(0).i8_count(),
            heart: clamp_heart_map(self.heart_additive.get(&card_id)),
            cost: self.cost_additive.get(&card_id).copied().unwrap_or(0).i8_count(),
            blade_set: self.blade_set.get(&card_id).copied().unwrap_or(0).i8_count(),
            score_set: self.score_set.get(&card_id).copied().unwrap_or(0).i8_count(),
            heart_set: clamp_heart_map(self.heart_set.get(&card_id)),
            cost_set: self.cost_set.get(&card_id).copied().unwrap_or(0).i8_count(),
            heart_transform: self.heart_color_multiplier.get(&card_id).copied(),
            bonus_triggers: self
                .bonus_triggers
                .get(&card_id)
                .cloned()
                .unwrap_or_default(),
        }
    }
}

pub fn card_to_display_full(
    card_id: i16,
    card_db: &CardDatabase,
    orientation: Option<Orientation>,
    figures: &CardFigures,
) -> Option<CardDisplay> {
    let CardFigures {
        blade: blade_additive,
        score: score_additive,
        cost: cost_additive,
        blade_set,
        score_set,
        cost_set,
        heart_transform,
        ref bonus_triggers,
        ..
    } = *figures;
    let heart_additive = &figures.heart;
    let heart_set = &figures.heart_set;
    card_db.get_card(card_id).map(|card| {
        let base_heart = card.base_heart.as_ref().map(|bh| {
            bh.hearts
                .iter()
                .map(|(color, count)| (color.as_str().to_string(), *count))
                .collect()
        });
        // Additive hearts (shown with +/-)
        let mut bonus_hearts = vec![0i8; 8];
        for (color, val) in heart_additive {
            if let Some(idx) = heart_color_index(color) {
                bonus_hearts[idx] = bonus_hearts[idx].saturating_add(*val);
            }
        }
        // Set/override hearts (shown without +/-)
        let mut set_hearts = vec![0i8; 8];
        for (color, val) in heart_set {
            if let Some(idx) = heart_color_index(color) {
                set_hearts[idx] = set_hearts[idx].saturating_add(*val);
            }
        }
        // A non-zero set replaces the printed blade outright, so the two are
        // selected rather than added — otherwise a set of 5 plus a +2 additive
        // would report 7 blades instead of 5.
        //
        // `CardFigures` is already clamped to `i8`, so widening back to `i16`
        // here is lossless and `i16::from` is exact. The helpers stay typed on
        // the engine's width.
        let (blade_set_i16, blade_additive_i16) = (i16::from(blade_set), i16::from(blade_additive));
        let total_blade = if blade_set != 0 {
            crate::constants::overridden_stat(blade_set_i16, blade_additive_i16)
        } else {
            crate::constants::effective_stat(card.blade, blade_additive_i16)
        };
        let transform_str = heart_transform.map(|hc| hc.as_str().to_string());
        CardDisplay {
            card_no: card.card_no.to_string(),
            name: card.name.to_string(),
            card_type: format!("{:?}", card.card_type),
            orientation: orientation.map(|o| format!("{:?}", o)),
            base_heart,
            blade: card.blade,
            total_blade: if orientation == Some(Orientation::Wait) {
                0
            } else {
                total_blade
            },
            id: card_id,
            ability_text: Some(card.ability_text().to_string()),
            // ── Additive bonuses (shown with +/- prefix) ──────────────
            // ModifyBlade / GainResource(blade) → icon_blade.png "+N"/"-N"
            bonus_blade: blade_additive,
            // ModifyHeart / GainResource(heart) → heart_X.png "+N"/"-N"
            bonus_hearts,
            // ModifyScore / GainAbility(score)   → icon_score.png "+N"/"-N"
            // GainAbility(constant) sets this via recalculate_constants.
            bonus_score: score_additive,
            // ModifyCost → icon_energy.png "+N"/"-N"
            bonus_cost: cost_additive,
            // ── Set/override values (shown as plain number, no +/-) ──
            // SetBladeCount/SetBladeType → icon_blade.png "N"
            set_blade: blade_set,
            // SetHeartType → heart_X.png "N"
            set_hearts,
            // SetScore → icon_score.png "N"
            set_score: score_set,
            // SetCost/SetCostToUse → icon_energy.png "N"
            set_cost: cost_set,
            // ── Gained ability trigger texticons ─────────────────────
            // gain_ability → e.g. jyouji.png, live_success.png, etc.
            // Populated from game_state.gained_card_abilities.
            bonus_triggers: bonus_triggers.to_vec(),
            // ── Heart transform overlay ──────────────────────────────
            // SetHeartType("transform heart to X") → heart_X.png overlay
            heart_transform: transform_str,
            hidden: false,
            cost: card.cost,
        }
    })
}

pub fn zone_to_display(card_ids: &[i16], card_db: &CardDatabase) -> ZoneDisplay {
    ZoneDisplay {
        cards: card_ids
            .iter()
            .filter_map(|&id| card_to_display(id, card_db, None, 0))
            .collect(),
    }
}

pub fn zone_to_display_full(
    card_ids: &[i16],
    card_db: &CardDatabase,
    mods: &DisplayModifiers<'_>,
) -> ZoneDisplay {
    ZoneDisplay {
        cards: card_ids
            .iter()
            .filter_map(|&id| card_to_display_full(id, card_db, None, &mods.of(id)))
            .collect(),
    }
}

/// Build the stage display from the shared modifier tables.
///
/// Takes [`DisplayModifiers`] rather than re-listing its ten fields: the ten
/// parameters this used to take were exactly that struct, hand-expanded at
/// every call site, and a field added to one but not the other would not fail
/// to compile — it would just read zeros.
pub fn stage_to_display(
    stage: &crate::zones::Stage,
    card_db: &CardDatabase,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    mods: &DisplayModifiers<'_>,
) -> StageDisplay {
    let orientation_of = |cid: i16| {
        orientation_modifiers.get(&cid).map(|o| match o {
            crate::core::game_modifiers::CardOrientation::Wait => Orientation::Wait,
            _ => Orientation::Active,
        })
    };
    // The three stage slots differ only in their index.
    let slot = |idx: usize| {
        let cid = stage.stage[idx];
        if cid == -1 {
            return None;
        }
        card_to_display_full(cid, card_db, orientation_of(cid), &mods.of(cid))
    };
    let under = |idx: usize| -> Vec<CardDisplay> {
        stage.under_cards[idx]
            .iter()
            .filter_map(|&id| card_to_display(id, card_db, None, 0))
            .collect()
    };
    StageDisplay {
        left_side: slot(0),
        center: slot(1),
        right_side: slot(2),
        left_under: under(0),
        center_under: under(1),
        right_under: under(2),
    }
}

/// Add every printed heart in `hearts` to the per-colour totals. A colour with
/// no slot index (a colour the board does not track) is skipped.
fn add_hearts(totals: &mut [u8], hearts: &crate::card::HeartMap) {
    for (color, count) in hearts {
        if let Some(idx) = heart_color_index(color) {
            totals[idx] = totals[idx].saturating_add(*count);
        }
    }
}

/// Add signed per-colour heart modifiers to the totals, saturating at 0 and
/// 255 so a bad modifier cannot wrap the display.
fn add_modified_hearts(
    totals: &mut [u8],
    modifiers: &HashMap<crate::card::HeartColor, i16>,
) {
    for (color, modifier) in modifiers {
        if let Some(idx) = heart_color_index(color) {
            totals[idx] = crate::constants::effective_stat(totals[idx], *modifier);
        }
    }
}

/// The game-wide collections every player's display reads.
///
/// `player_to_display` took nineteen parameters, of which sixteen are the same
/// tables for both seats. Re-listing them at each of the two call sites is how
/// they fall out of step; here they are named once.
///
/// Note the two kinds of modifier map are deliberately distinct: the
/// `*_modifiers` totals are additive **plus** set (what a stat is actually
/// worth, used for the score maths), while the `*_set` maps are the set
/// portion alone (what the card badge should show, without a +/-).
pub struct SharedDisplay<'a> {
    pub card_db: &'a CardDatabase,
    // Combined modifier totals (additive + set) — for stat computations.
    //
    // `i16` throughout, matching `ModifierEntry`. Every one of these maps is a
    // projection of the engine's own modifier tables, so the display layer
    // holding them any wider meant every consumer here re-widened them.
    pub blade_modifiers: &'a HashMap<i16, i16>,
    pub score_modifiers: &'a HashMap<i16, i16>,
    pub heart_modifiers: &'a HashMap<i16, HashMap<crate::card::HeartColor, i16>>,
    // The "set" portion of each ModifierEntry (absolute overrides), extracted
    // so card badges can display them without a +/-. See the CardDisplay doc
    // for the full additive-vs-set breakdown.
    pub blade_set: &'a HashMap<i16, i16>,
    pub score_set: &'a HashMap<i16, i16>,
    pub heart_set: &'a HashMap<i16, HashMap<crate::card::HeartColor, i16>>,
    pub orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    pub gained_abilities: &'a HashMap<i16, Vec<String>>,
    pub need_heart_modifiers: &'a HashMap<i16, HashMap<crate::card::HeartColor, i16>>,
    pub prohibition_effects: &'a [crate::core::types::Prohibition],
    pub cannot_activate_members: &'a [String],
    pub heart_color_multiplier: &'a HashMap<i16, crate::card::HeartColor>,
    // Cost modifier totals (additive + set) and the set portion.
    pub cost_modifiers: &'a HashMap<i16, i16>,
    pub cost_set: &'a HashMap<i16, i16>,
    /// Gained-ability trigger texticon badges, from gained_card_abilities.
    /// Each entry is a trigger type name; the frontend renders a texticon.
    /// `gain_ability` without this would leave no icon on the card.
    pub bonus_triggers: &'a HashMap<i16, Vec<String>>,
}

pub fn player_to_display(
    player: &Player,
    shared: &SharedDisplay<'_>,
    mulligan_selection: Option<&[usize]>,
    live_card_selection: Option<&[usize]>,
) -> PlayerDisplay {
    let SharedDisplay {
        card_db,
        blade_modifiers,
        score_modifiers,
        heart_modifiers,
        blade_set,
        score_set,
        heart_set,
        orientation_modifiers,
        gained_abilities,
        need_heart_modifiers,
        prohibition_effects,
        cannot_activate_members,
        heart_color_multiplier,
        cost_modifiers,
        cost_set,
        bonus_triggers,
    } = *shared;
    let energy_cards: Vec<(i16, Option<Orientation>)> = player
        .energy_zone
        .cards
        .iter()
        .enumerate()
        .map(|(i, &card_id)| {
            let orientation = if i < player.energy_zone.active_count() as usize {
                Some(Orientation::Active)
            } else {
                Some(Orientation::Wait)
            };
            (card_id, orientation)
        })
        .collect();

    let energy_display = ZoneDisplay {
        cards: energy_cards
            .iter()
            .filter_map(|(card_id, orientation)| {
                card_to_display(*card_id, card_db, *orientation, 0)
            })
            .collect(),
    };

    let waitroom_display = zone_to_display(&player.waitroom.cards, card_db);

    // Calculate total hearts including modifiers (7 elements: heart00-heart06)
    let mut total_hearts = vec![0u8; 8];

    // Add base hearts from stage cards (accounting for heart_color_multiplier transforms)
    for &card_id in &player.stage.stage {
        if card_id == -1 {
            continue;
        }
        if let Some(card) = card_db.get_card(card_id) {
            if let Some(ref base_heart) = card.base_heart {
                if let Some(&override_color) = heart_color_multiplier.get(&card_id) {
                    // Heart transform: sum all base hearts into the override color
                    if let Some(idx) = heart_color_index(&override_color) {
                        let total: u8 = base_heart.hearts.values_sum();
                        total_hearts[idx] += total;
                    }
                } else {
                    add_hearts(&mut total_hearts, &base_heart.hearts);
                }
            }
        }
    }

    // Add heart modifiers from stage cards
    for &card_id in &player.stage.stage {
        if card_id == -1 {
            continue;
        }
        if let Some(card_heart_modifiers) = heart_modifiers.get(&card_id) {
            add_modified_hearts(&mut total_hearts, card_heart_modifiers);
        }
    }

    // Compute live_need_hearts: sum of need_heart from cards in live_card_zone
    let mut live_need_hearts = vec![0u8; 8];
    for &cid in &player.live_card_zone.cards {
        if let Some(card) = card_db.get_card(cid) {
            if let Some(ref need) = card.need_heart {
                add_hearts(&mut live_need_hearts, &need.hearts);
            }
        }
    }

    // Apply need_heart_modifiers to live_need_hearts
    for (&cid, colors) in need_heart_modifiers {
        if player.live_card_zone.cards.contains(&cid) {
            add_modified_hearts(&mut live_need_hearts, colors);
        }
    }

    // Compute selected_need_hearts: sum of need_heart from selected hand cards (preview)
    let mut selected_need_hearts = vec![0u8; 8];
    if let Some(selected) = live_card_selection {
        for &idx in selected {
            if idx >= player.hand.cards.len() {
                continue;
            }
            let cid = player.hand.cards[idx];
            if let Some(card) = card_db.get_card(cid) {
                if let Some(ref need) = card.need_heart {
                    add_hearts(&mut selected_need_hearts, &need.hearts);
                }
            }
            // Apply need_heart_modifiers to selected hand card
            if let Some(colors) = need_heart_modifiers.get(&cid) {
                add_modified_hearts(&mut selected_need_hearts, colors);
            }
        }
    }

    // Compute live_card_scores: card_no -> total score. The live-set zone and
    // the success zone are the same computation over the same table, so they
    // share one pass; a card in both is simply written twice with the same
    // value, exactly as the two separate loops did.
    let mut live_card_scores = HashMap::default();
    for &cid in player
        .live_card_zone
        .cards
        .iter()
        .chain(player.success_live_card_zone.cards.iter())
    {
        if let Some(card) = card_db.get_card(cid) {
            let bonus = score_modifiers.get(&cid).copied().unwrap_or(0);
            live_card_scores.insert(
                card.card_no.to_string(),
                crate::constants::effective_stat(card.score.unwrap_or(0), bonus),
            );
        }
    }

    // Compute current_score: sum of stage member base scores + score modifiers
    // on THIS player's cards.
    let mut current_score = 0u8;
    for &cid in &player.stage.stage {
        if let Some(card) = card_db.get_card(cid) {
            current_score = current_score.saturating_add(card.score.unwrap_or(0));
        }
    }
    // `score_modifiers` is the game-wide table, keyed by card id for BOTH
    // seats - folding all of it made each player's display include the
    // opponent's modifiers (and both displays showed the same wrong aggregate).
    let owned: HashSet<i16> = player.all_card_ids().into_iter().collect();
    for (&cid, &val) in score_modifiers {
        if owned.contains(&cid) {
            current_score = crate::constants::effective_stat(current_score, val);
        }
    }

    // Collect gained abilities for this player's cards
    let player_card_ids: HashSet<i16> = player
        .stage
        .stage
        .iter()
        .chain(&player.hand.cards)
        .chain(&player.live_card_zone.cards)
        .chain(&player.success_live_card_zone.cards)
        .copied()
        .filter(|&id| id != -1)
        .collect();
    let mut my_gained: Vec<String> = Vec::new();
    for (cid, abilities) in gained_abilities {
        if player_card_ids.contains(cid) {
            for a in abilities {
                my_gained.push(format!("Card#{}: {}", cid, a));
            }
        }
    }

    // Collect need_heart_modifiers for live cards (card_no -> [h00..h06] modifiers)
    let mut nh_mods = HashMap::default();
    for (&cid, colors) in need_heart_modifiers {
        if player.live_card_zone.cards.contains(&cid)
            || player.success_live_card_zone.cards.contains(&cid)
        {
            if let Some(card) = card_db.get_card(cid) {
                use crate::constants::CountCast;
                let mut arr = vec![0i8; 8];
                for (color, &val) in colors {
                    if let Some(idx) = heart_color_index(color) {
                        arr[idx] = val.i8_count();
                    }
                }
                nh_mods.insert(card.card_no.to_string(), arr);
            }
        }
    }

    // Collect active restrictions for this player
    let mut restrictions: Vec<String> = Vec::new();
    for pe in prohibition_effects.iter() {
        restrictions.push(pe.to_string());
    }
    if cannot_activate_members
        .iter()
        .any(|t| t == "self" || t == &player.id)
    {
        restrictions.push("cannot_activate_members".to_string());
    }

    let stage_hearts_display = player.stage_hearts.as_ref().map(|sh| {
        sh.hearts
            .iter()
            .map(|(color, count)| (color.as_str().to_string(), *count))
            .collect()
    });

    // Compute additive maps = total - set (for bonus_* display). Subtraction
    // in i16 via the shared totals, saturating so a large total against a
    // large set cannot wrap into a bogus positive badge.
    let blade_additive: HashMap<i16, i16> = blade_modifiers
        .iter()
        .map(|(&k, &total)| {
            (
                k,
                total.saturating_sub(blade_set.get(&k).copied().unwrap_or(0)),
            )
        })
        .collect();
    let score_additive: HashMap<i16, i16> = score_modifiers
        .iter()
        .map(|(&k, &total)| {
            (
                k,
                total.saturating_sub(score_set.get(&k).copied().unwrap_or(0)),
            )
        })
        .collect();
    let heart_additive: HashMap<i16, HashMap<crate::card::HeartColor, i16>> = heart_modifiers
        .iter()
        .map(|(&k, colors)| {
            let set_colors = heart_set.get(&k).cloned().unwrap_or_default();
            let add: HashMap<crate::card::HeartColor, i16> = colors
                .iter()
                .map(|(&c, &total)| {
                    (
                        c,
                        total.saturating_sub(set_colors.get(&c).copied().unwrap_or(0)),
                    )
                })
                .collect();
            (k, add)
        })
        .collect();
    let cost_additive: HashMap<i16, i16> = cost_modifiers
        .iter()
        .map(|(&k, &total)| {
            (k, total.saturating_sub(cost_set.get(&k).copied().unwrap_or(0)))
        })
        .collect();

    let prevent_baton = if restrictions
        .iter()
        .any(|r| r.contains("cannot_baton") || r.contains("prevent_baton"))
    {
        1
    } else {
        0
    };

    // The modifier tables, bound once. Every zone below reads the same set, so
    // naming it here beats re-listing all ten at each of the four call sites.
    let mods = DisplayModifiers {
        blade_additive: &blade_additive,
        blade_set,
        score_additive: &score_additive,
        score_set,
        heart_additive: &heart_additive,
        heart_set,
        heart_color_multiplier,
        cost_additive: &cost_additive,
        cost_set,
        bonus_triggers,
    };

    PlayerDisplay {
        energy: energy_display,
        hand: zone_to_display_full(&player.hand.cards, card_db, &mods),
        stage: stage_to_display(&player.stage, card_db, orientation_modifiers, &mods),
        live_zone: zone_to_display_full(&player.live_card_zone.cards, card_db, &mods),
        success_live_card_zone: zone_to_display_full(
            &player.success_live_card_zone.cards,
            card_db,
            &mods,
        ),
        waitroom: waitroom_display.clone(),
        discard: waitroom_display,
        main_deck_count: player.main_deck.len(),
        energy_deck_count: player.energy_deck.cards.len(),
        last_resolution_cards: player
            .last_resolution_cards
            .iter()
            .filter_map(|&id| card_to_display(id, card_db, None, 0))
            .collect(),
        score_modifiers: score_modifiers.clone(),
        total_hearts,
        live_need_hearts,
        selected_need_hearts,
        current_score,
        live_card_scores,
        gained_abilities: my_gained,
        active_restrictions: restrictions.clone(),
        need_heart_modifiers: nh_mods,
        mulligan_selection: mulligan_selection.map(|v| v.to_vec()),
        live_card_selection: live_card_selection.map(|v| v.to_vec()),
        // Derive display fields from existing modifier data
        //
        // Both clamp from the engine's `i16` tables into the `i8` the display
        // renders, via `i8_count`. The per-colour Heart01..Heart06 → index
        // mapping is spelled out rather than calling `heart_color_index`,
        // because this vec is 6 wide (six real colours) while the badge
        // vectors above are 8 (including Heart00 and All) — a shared helper
        // would silently index the wrong array.
        blade_buffs: player
            .stage
            .stage
            .iter()
            .map(|&cid| {
                use crate::constants::CountCast;
                if cid != -1 {
                    blade_modifiers.get(&cid).copied().unwrap_or(0).i8_count()
                } else {
                    0
                }
            })
            .collect(),
        heart_buffs: player
            .stage
            .stage
            .iter()
            .map(|&cid| {
                use crate::constants::CountCast;
                if cid == -1 {
                    return vec![0i8; 6];
                }
                let mut arr = vec![0i8; 6];
                if let Some(card_hm) = heart_modifiers.get(&cid) {
                    for (color, modifier) in card_hm {
                        let idx = match color {
                            crate::card::HeartColor::Heart01 => 0,
                            crate::card::HeartColor::Heart02 => 1,
                            crate::card::HeartColor::Heart03 => 2,
                            crate::card::HeartColor::Heart04 => 3,
                            crate::card::HeartColor::Heart05 => 4,
                            crate::card::HeartColor::Heart06 => 5,
                            _ => continue,
                        };
                        arr[idx] = (*modifier).i8_count();
                    }
                }
                arr
            })
            .collect(),
        cost_reduction: 0,
        prevent_baton_touch: prevent_baton,
        prevent_baton,
        deployed_this_turn: player.deployed_this_turn.iter().copied().collect(),
        debut_count_this_turn: player.debut_count_this_turn,
        id: player.id.to_string(),
        name: player.name.to_string(),
        is_first_attacker: player.is_first_attacker,
        exclusion_zone: zone_to_display(&player.exclusion_zone.cards, card_db),
        energy_active_count: player.energy_zone.active_count() as usize,
        stage_hearts: stage_hearts_display,
    }
}

/// Split a flat per-card `ModifierEntry` map into the two maps the UI reads:
/// the additive `total()` and the `set` replacement value. Shared by the blade,
/// score and cost projections below, which were byte-identical.
fn modifier_totals_and_sets(
    mods: &HashMap<i16, crate::core::game_modifiers::ModifierEntry>,
) -> (HashMap<i16, i16>, HashMap<i16, i16>) {
    let mut totals = HashMap::with_capacity_and_hasher(mods.len(), Default::default());
    let mut sets = HashMap::with_capacity_and_hasher(mods.len(), Default::default());
    for (&k, v) in mods {
        totals.insert(k, v.total());
        sets.insert(k, v.set);
    }
    (totals, sets)
}

/// Publicly visible revealed/looked-at card ids plus any pending-choice
/// selection cards, sorted + deduped. Extracted verbatim (D54).
fn collect_looked_ids(game_state: &GameState) -> Vec<i16> {
    let mut looked_ids: Vec<i16> = game_state.looked_at_cards.to_vec();
    looked_ids.extend(&game_state.revealed_cards);
    #[cfg(feature = "serde_support")]
    {
        if let Some(ref pc) = game_state.get_pending_choice_json() {
            if let Some(cards) = pc.get("selection_cards").and_then(|v| v.as_array()) {
                for val in cards {
                    if let Some(id) = val
                        .get("id")
                        .and_then(|v| v.as_i64())
                        .or_else(|| val.as_i64())
                    {
                        looked_ids.push(id.i16_count());
                    }
                }
            }
        }
    }
    looked_ids.sort();
    looked_ids.dedup();
    looked_ids
}

/// Which player acts in a first/second-attacker phase pair: the first
/// attacker in `first`, the other player in `second`. Extracted from
/// the two identical matches in `game_state_to_display` (D54).
fn phase_actor_id(
    game_state: &GameState,
    first: crate::game_state::Phase,
    second: crate::game_state::Phase,
) -> Option<String> {
    match game_state.current_phase {
        p if p == first => Some(game_state.first_attacker().id.to_string()),
        p if p == second => {
            Some(if game_state.first_attacker().id == game_state.player1.id {
                game_state.player2.id.to_string()
            } else {
                game_state.player1.id.to_string()
            })
        }
        _ => None,
    }
}

/// Bonus-trigger texticons for gained abilities (flat-text scan, then
/// structured entries preferred, deduped). Extracted verbatim (D54).
fn build_bonus_triggers(game_state: &GameState) -> HashMap<i16, Vec<String>> {
    let mut bonus_triggers: HashMap<i16, Vec<String>> = HashMap::default();
    // Also scan gained_abilities (flat strings, used by older code path)
    // for trigger keywords and record matching texticons.
    for (&card_id, texts) in &game_state.gained_abilities {
        for text in texts {
            if text.contains("【常時】") || text.contains("[Always]") || text.contains("常時")
            {
                bonus_triggers
                    .entry(card_id)
                    .or_default()
                    .push("jyouji".to_string());
            } else if text.contains("【ライブ成功時】") || text.contains("live_success") {
                bonus_triggers
                    .entry(card_id)
                    .or_default()
                    .push("live_success".to_string());
            }
        }
    }
    // Prefer structured Ability entries (LIVE_SUCCESS trigger path in
    // execute_gain_ability) over the flat text scan above.
    for (&card_id, abilities) in &game_state.gained_card_abilities {
        for ability in abilities {
            if let Some(ref triggers) = ability.triggers {
                let icon_name = crate::triggers::trigger_to_texticon(triggers);
                bonus_triggers.entry(card_id).or_default().push(icon_name);
            }
        }
    }
    // De-duplicate trigger texticons so a trigger (e.g. "常時" → jyouji) renders
    // exactly one badge no matter how many times the gained ability was recorded
    // or how many recalculate_constants passes ran.
    for triggers in bonus_triggers.values_mut() {
        let mut seen: HashSet<String> = HashSet::default();
        triggers.retain(|t| seen.insert(t.clone()));
    }
    bonus_triggers
}

pub fn game_state_to_display(game_state: &GameState) -> GameStateDisplay {
    // Collect publicly visible revealed cards + pending_choice selection cards
    let looked_ids = collect_looked_ids(game_state);

    // Create a mutable copy of rule_log to add ability debug logs
    let mut rule_log = game_state.rule_log.clone();
    AbDebug::flush_to_rule_log(&mut rule_log);
    // Cap rule_log to prevent unbounded growth
    if rule_log.len() > LOG_BOUND_RULE {
        rule_log.drain(0..rule_log.len() - LOG_BOUND_RULE);
    }

    // Structured log for rich UI rendering
    let mut structured_log = game_state.structured_log.clone();
    AbDebug::flush_to_structured_log(&mut structured_log, game_state.turn_number);
    if structured_log.len() > LOG_BOUND_STRUCTURED {
        structured_log.drain(0..structured_log.len() - LOG_BOUND_STRUCTURED);
    }

    // Build performance results (grouped by player_id)
    let perf_history = game_state.performance_snapshots.clone();
    let mut perf_results: Option<HashMap<String, PerformanceSnapshot>> = None;
    if !perf_history.is_empty() {
        let mut map = HashMap::default();
        for snap in &perf_history {
            map.insert(snap.player_id.clone(), snap.clone());
        }
        perf_results = Some(map);
    }

    let mulligan_player_id = phase_actor_id(
        game_state,
        crate::game_state::Phase::MulliganFirstAttacker,
        crate::game_state::Phase::MulliganSecondAttacker,
    );
    let mulligan_indices_usize: Vec<usize> = game_state
        .mulligan_selected_indices
        .iter()
        .map(|&i| i as usize)
        .collect();
    let live_indices_usize: Vec<usize> = game_state
        .live_card_selected_indices
        .iter()
        .map(|&i| i as usize)
        .collect();
    let p1_mulligan = mulligan_player_id
        .as_ref()
        .is_some_and(|id| *id == game_state.player1.id)
        .then_some(mulligan_indices_usize.as_slice());
    let p2_mulligan = mulligan_player_id
        .as_ref()
        .is_some_and(|id| *id == game_state.player2.id)
        .then_some(mulligan_indices_usize.as_slice());

    let live_card_player_id = phase_actor_id(
        game_state,
        crate::game_state::Phase::LiveCardSetFirstAttacker,
        crate::game_state::Phase::LiveCardSetSecondAttacker,
    );
    let p1_live_selection = live_card_player_id
        .as_ref()
        .is_some_and(|id| *id == game_state.player1.id)
        .then_some(live_indices_usize.as_slice());
    let p2_live_selection = live_card_player_id
        .as_ref()
        .is_some_and(|id| *id == game_state.player2.id)
        .then_some(live_indices_usize.as_slice());

    // Every map below is a straight projection of `ModifierEntry` into
    // something the UI can read per-card. All of them are `i16` for the reason
    // the entries are: the value IS the entry total, so keeping it wider only
    // bought a cast on the way out and a `try_from` on the way into JSON.
    let (blade_flat, blade_set_flat) =
        modifier_totals_and_sets(&game_state.mods.blade_modifiers);

    let (mut score_flat, score_set_flat) =
        modifier_totals_and_sets(&game_state.mods.score_modifiers);

    // Gained constant abilities (gain_ability 常時 → +N live score) apply
    // through constant_score_sources / constant_total_score_bonus so they are
    // counted once in the live total. Surface the same value as the hosting
    // card's bonus_score so it renders with a normal "+N score" badge.
    for (cid, _text, val) in &game_state.mods.constant_score_sources {
        if *val != 0 {
            *score_flat.entry(*cid).or_insert(0) = score_flat
                .get(cid)
                .copied()
                .unwrap_or(0)
                .saturating_add(*val);
        }
    }

    let mut heart_flat: HashMap<i16, HashMap<crate::card::HeartColor, i16>> =
        HashMap::with_capacity_and_hasher(
            game_state.mods.heart_modifiers.len(),
            Default::default(),
        );
    let mut heart_set_flat: HashMap<i16, HashMap<crate::card::HeartColor, i16>> =
        HashMap::with_capacity_and_hasher(
            game_state.mods.heart_modifiers.len(),
            Default::default(),
        );
    for (&k, colors) in &game_state.mods.heart_modifiers {
        let total: HashMap<crate::card::HeartColor, i16> =
            colors.iter().map(|(&c, e)| (c, e.total())).collect();
        let set: HashMap<crate::card::HeartColor, i16> =
            colors.iter().map(|(&c, e)| (c, e.set)).collect();
        heart_flat.insert(k, total);
        heart_set_flat.insert(k, set);
    }
    let need_heart_flat: HashMap<i16, HashMap<crate::card::HeartColor, i16>> = game_state
        .mods
        .need_heart_modifiers
        .iter()
        .map(|(&k, colors)| {
            let flat: HashMap<crate::card::HeartColor, i16> =
                colors.iter().map(|(&c, e)| (c, e.total())).collect();
            (k, flat)
        })
        .collect();

    let (cost_flat, cost_set_flat) =
        modifier_totals_and_sets(&game_state.mods.cost_modifiers);

    // ── Build bonus_triggers map from gained_card_abilities ────────
    // gain_ability and gain_ability_from_source store the gained ability
    // as an Ability struct in gained_card_abilities.  Each ability has a
    // triggers field ("常時", "ライブ成功時", etc.) that maps to a
    // texticon filename via trigger_to_texticon().
    //
    // The frontend renders these as trigger texticon badges on the card.
    // Without this, gain_ability effects would leave NO visible indicator
    // that the card has a gained ability, even though the effect (e.g.
    // +1 score, extra blade) applies.
    let bonus_triggers = build_bonus_triggers(game_state);
    let temp_effects: Vec<TempEffectDisplay> = game_state
        .temporary_effects
        .iter()
        .map(|te| TempEffectDisplay {
            effect_type: te.effect_type.as_str().to_string(),
            duration: format!("{:?}", te.duration),
            created_turn: te.created_turn,
            target_player_id: te.target_player_id.clone(),
            description: te.description.clone(),
            #[cfg(feature = "serde_support")]
            effect_data: te
                .effect_data
                .as_ref()
                .and_then(|d| serde_json::to_value(d).ok()),
        })
        .collect();

    let repl_effects: Vec<ReplacementEffectDisplay> = game_state
        .replacement_effects
        .iter()
        .map(|re| ReplacementEffectDisplay {
            card_id: re.card_id,
            player_id: re.player_id.clone(),
            original_event: re.original_event.clone(),
            is_choice_based: re.is_choice_based,
        })
        .collect();

    let turn_phase_str = format!("{:?}", game_state.current_turn_phase);
    let game_result_str = format!("{:?}", game_state.game_result);

    // Ability queue
    let queue_entries: Vec<AbilityQueueEntryDisplay> = game_state
        .ability_queue
        .iter()
        .map(|entry| {
            let trigger_str = format!("{:?}", entry.trigger_type);
            AbilityQueueEntryDisplay {
                card_no: entry.card_no.to_string(),
                player_id: entry.player_id.to_string(),
                trigger_type: trigger_str,
                completed: entry.completed,
                cost_paid: entry.cost.paid,
                effect_started: entry.effect_started,
                choice_player_id: entry.choice.player_id.as_ref().map(|p| p.to_string()),
                ability_text: entry.ability.full_text.clone(),
                card_id: entry.card_id,
                ability_index: entry.ability_index,
            }
        })
        .collect();
    let queue_state_str = format!("{:?}", game_state.ability_queue.get_state());
    let queue_current_idx = match game_state.ability_queue.get_state() {
        QueueState::Idle => 0,
        QueueState::WaitingForAutoAbilityChoice { .. } => 0,
        QueueState::PayingCost { entry_index } => *entry_index as usize,
        QueueState::WaitingForChoice { entry_index, .. } => *entry_index as usize,
        QueueState::ExecutingEffect { entry_index } => *entry_index as usize,
        QueueState::Completed { entry_index } => *entry_index as usize,
    };

    // Ability applications
    let ability_apps: Vec<AbilityApplicationDisplay> = game_state
        .ability_applications
        .iter()
        .map(|app| AbilityApplicationDisplay {
            source_card_id: app.source_card_id,
            effect_type: app.effect_type.as_str().to_string(),
            target_card_id: app.target_card_id,
            amount: app.amount,
            ability_text: Some(app.ability_text.to_string()),
            heart_color: app.heart_color,
        })
        .collect();

    // ── Per-card bonus attribution ────────────────────────────────────
    // Merge every per-source bonus record into one lookup keyed by target
    // card id so the frontend can show WHERE each bonus comes from.
    let mut effect_attribution: HashMap<i16, Vec<BonusSourceDisplay>> = HashMap::default();
    {
        let push =
            |attr: &mut HashMap<i16, Vec<BonusSourceDisplay>>,
             src: &crate::core::game_modifiers::BonusSource| {
                attr.entry(src.target_card_id).or_default().push(BonusSourceDisplay {
                    source_card_id: src.source_card_id,
                    ability_text: src.ability_text.clone(),
                    kind: src.kind.clone(),
                    amount: src.amount,
                    color: src.color.clone(),
                });
            };
        // Seven lists, one push. Naming them in an array keeps the merge in a
        // single pass and makes the set of attributed sources a list you can
        // read in one line, rather than seven near-identical loops that have
        // to be kept in step by hand. Same order, same records, same output.
        //
        // (There is no `success_zone_cost_sources` — cost bonuses in the
        // success zone are recorded as `constant_cost_sources` above.)
        for sources in [
            &game_state.mods.constant_blade_sources,
            &game_state.mods.constant_heart_sources,
            &game_state.mods.constant_cost_sources,
            &game_state.mods.constant_need_heart_sources,
            &game_state.mods.success_zone_blade_sources,
            &game_state.mods.success_zone_heart_sources,
            &game_state.mods.success_zone_score_sources,
        ] {
            for s in sources {
                push(&mut effect_attribution, s);
            }
        }
        // Constant score bonuses (existing tuple records).
        for (cid, text, val) in &game_state.mods.constant_score_sources {
            effect_attribution.entry(*cid).or_default().push(BonusSourceDisplay {
                source_card_id: *cid,
                ability_text: text.clone(),
                kind: "score".to_string(),
                amount: *val,
                color: None,
            });
        }
        // Gained abilities: attribute the gained trigger to the granting card.
        for (target, sources) in &game_state.gained_ability_sources {
            if let Some(abilities) = game_state.gained_card_abilities.get(target) {
                for (i, src_cid) in sources.iter().enumerate() {
                    if let Some(ability) = abilities.get(i) {
                        effect_attribution.entry(*target).or_default().push(BonusSourceDisplay {
                            source_card_id: *src_cid,
                            ability_text: ability.full_text.clone(),
                            kind: "gained_ability".to_string(),
                            amount: 0,
                            color: None,
                        });
                    }
                }
            }
        }
    }
    log::debug!(
        "[ATTR] effect_attribution targets={} entries={}",
        effect_attribution.len(),
        effect_attribution.values().map(Vec::len).sum::<usize>()
    );

    // Delayed cannot active: HashMap<i16, u8>
    let delayed_cannot: HashMap<i16, u8> = game_state.mods.delayed_cannot_active.clone();

    // Last vacated stage area
    let last_vacated = game_state.last_vacated_stage_area.map(|idx| match idx {
        0 => "LeftSide".to_string(),
        1 => "Center".to_string(),
        2 => "RightSide".to_string(),
        _ => format!("Slot{}", idx),
    });

    // Mulligan indices
    let mulligan_indices: Vec<usize> = game_state
        .mulligan_selected_indices
        .iter()
        .map(|&i| i as usize)
        .collect();

    // The tables both seats read, named once.
    let shared = SharedDisplay {
        card_db: &game_state.card_database,
        blade_modifiers: &blade_flat,
        score_modifiers: &score_flat,
        heart_modifiers: &heart_flat,
        blade_set: &blade_set_flat,
        score_set: &score_set_flat,
        heart_set: &heart_set_flat,
        orientation_modifiers: &game_state.mods.orientation_modifiers,
        gained_abilities: &game_state.gained_abilities,
        need_heart_modifiers: &need_heart_flat,
        prohibition_effects: &game_state.prohibition_effects,
        cannot_activate_members: &game_state.cannot_activate_members,
        heart_color_multiplier: &game_state.mods.heart_color_multiplier,
        cost_modifiers: &cost_flat,
        cost_set: &cost_set_flat,
        bonus_triggers: &bonus_triggers,
    };
    let player1 = player_to_display(
        &game_state.player1,
        &shared,
        p1_mulligan,
        p1_live_selection,
    );
    let player2 = player_to_display(
        &game_state.player2,
        &shared,
        p2_mulligan,
        p2_live_selection,
    );

    GameStateDisplay {
        turn: game_state.turn_number,
        phase: format!("{:?}", game_state.current_phase),
        active_player: game_state.active_player().id.to_string(),
        player1,
        player2,
        #[cfg(feature = "serde_support")]
        pending_choice: game_state.get_pending_choice_json(),
        looked_cards: zone_to_display(&looked_ids, &game_state.card_database),
        rule_log,
        structured_log,
        performance_results: perf_results,
        performance_history: perf_history,
        game_over: game_state.game_ended,
        waiting_for_opponent: false,
        mode: String::new(),
        winner: match game_state.game_result {
            crate::types::GameResult::FirstAttackerWins => {
                Some(game_state.first_attacker().id.to_string())
            }
            crate::types::GameResult::SecondAttackerWins => {
                Some(if game_state.player1.is_first_attacker {
                    game_state.player2.id.to_string()
                } else {
                    game_state.player1.id.to_string()
                })
            }
            _ => None,
        },
        current_turn_phase: turn_phase_str,
        game_result: game_result_str,
        is_first_turn: game_state.is_first_turn(),
        baton_touch_count: game_state.baton_touch_count_p1 + game_state.baton_touch_count_p2,
        baton_touch_zero_cost: game_state.baton_touch_zero_cost,
        baton_touch_replaced_member_cost: game_state.baton_touch_replaced_member_cost,
        baton_touch_replaced_member_id: game_state.baton_touch_replaced_member_id,
        baton_touch_arriving_card_id: game_state.baton_touch_arriving_card_id,
        loop_detected: game_state.loop_detected,
        cards_moved_this_turn: game_state.cards_moved_this_turn.iter().copied().collect(),
        cards_appeared_this_turn: game_state
            .cards_appeared_this_turn
            .iter()
            .copied()
            .collect(),
        areas_placed_this_turn: game_state.areas_placed_this_turn.iter().cloned().collect(),
        last_area_move_card_id: game_state.last_area_move_card_id(),
        last_area_move_by_player: game_state.last_area_move_by_player().map(|s| s.to_string()),
        last_energy_placed_by_effect: game_state.last_energy_placed_by_effect(),
        batch_movements: game_state.batch_movements().to_vec(),
        last_energy_placed_by_player: game_state
            .last_energy_placed_by_player()
            .map(|s| s.to_string()),
        position_change_occurred_this_turn: game_state.position_change_occurred_this_turn,
        position_changes: game_state.position_change_events.to_vec(),
        position_changes_by_card: {
            let mut map = HashMap::default();
            for event in &game_state.position_change_events {
                map.entry(event.moved_card_id)
                    .or_insert_with(Vec::new)
                    .push(event.clone());
            }
            map
        },
        formation_change_occurred_this_turn: game_state.formation_change_occurred_this_turn,
        opponent_live_success_this_turn: game_state.opponent_live_success_this_turn,
        opponent_live_no_excess_heart_this_turn: game_state.opponent_live_no_excess_heart_this_turn,
        self_no_excess_heart_this_turn: game_state.self_no_excess_heart_this_turn,
        opponent_live_surplus_count: game_state.opponent_live_surplus_count,
        self_live_surplus_count: game_state.self_live_surplus_count,
        live_success_triggered_this_turn: game_state.live_success_triggered_this_turn,
        live_surplus_ready_this_turn: game_state.live_surplus_ready_this_turn,
        cheer_checks_required: game_state.cheer_checks_required,
        cheer_checks_done: game_state.cheer_checks_done,
        turn_limited_abilities_used: game_state
            .turn_limited_abilities_used
            .iter()
            .map(|((card_id, ability_index, turn), _v)| {
                format!("{}_{}_{}", card_id, ability_index, turn)
            })
            .collect(),
        auto_ability_trigger_counts: game_state
            .auto_ability_trigger_counts
            .iter()
            .cloned()
            .collect(),
        non_stackable_effects: game_state.non_stackable_effects.iter().cloned().collect(),
        prohibition_effects: game_state.prohibition_effects.iter().map(|p| p.to_string()).collect(),
        delayed_prohibition_effects: game_state
            .delayed_prohibition_effects
            .iter()
            .map(|p| p.to_string())
            .collect(),
        cannot_live_players: game_state
            .cannot_live_players
            .iter()
            .map(|p| p.to_string())
            .collect(),
        cannot_activate_members: game_state.cannot_activate_members.to_vec(),
        constant_cannot_activate_members: game_state
            .constant_cannot_activate_members
            .iter()
            .cloned()
            .collect(),
        constant_ability_statuses: game_state.constant_ability_statuses.to_vec(),
        negated_abilities: game_state
            .ability_invalidations
            .iter()
            .map(|entry| entry.card_id)
            .collect(),
        temporary_effects: temp_effects,
        replacement_effects: repl_effects,
        ability_queue_state: queue_state_str,
        ability_queue_current_index: queue_current_idx,
        ability_queue_entries: queue_entries,
        rps_winner: game_state.rps_winner,
        player1_rps_choice: game_state.player1_rps_choice,
        player2_rps_choice: game_state.player2_rps_choice,
        pending_rps_player_id: game_state.pending_rps_player_id,
        activating_card: game_state.activating_card,
        activating_ability_index: game_state.activating_ability_index,
        just_completed_ability_key: game_state.just_completed_ability_key,
        this_batch_triggered_ability_ids: game_state
            .this_batch_triggered_ability_ids
            .iter()
            .copied()
            .collect(),
        turn1_abilities_played: game_state.turn1_abilities_played.iter().copied().collect(),
        turn2_abilities_played: game_state
            .turn2_abilities_played
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect(),
        recently_moved_cards: game_state
            .recently_moved_cards()
            .unwrap_or_default()
            .to_vec(),
        recently_moved_from_zone: game_state.recently_moved_from_zone.clone(),
        last_vacated_stage_area: last_vacated,
        cheer_check_completed: game_state.cheer_check_completed,
        player1_cheer_blade_heart_count: game_state.player1_cheer_blade_heart_count,
        player2_cheer_blade_heart_count: game_state.player2_cheer_blade_heart_count,
        player1_cheer_revealed_cards: game_state.player1_cheer_revealed_cards.to_vec(),
        player2_cheer_revealed_cards: game_state.player2_cheer_revealed_cards.to_vec(),
        revealed_cards: game_state.revealed_cards.to_vec(),
        revealed_card_info: game_state
            .revealed_cards
            .iter()
            .enumerate()
            .map(|(i, &cid)| {
                RevealedCardDisplay::from_card_and_meta(
                    cid,
                    game_state.revealed_card_meta.get(i),
                    &game_state.card_database,
                )
            })
            .collect(),
        initial_yell_revealed_cards: game_state.initial_yell_revealed_cards.to_vec(),
        re_yell_revealed_cards: game_state.re_yell_revealed_cards.to_vec(),
        pending_success_replacement_card_id: game_state.pending_success_replacement_card_id,
        pending_success_replacement_player_id: game_state
            .pending_success_replacement_player_id
            .clone(),
        resolution_zone_cards: game_state.resolution_zone.cards.iter().copied().collect(),
        revealed_cost_cards: game_state.revealed_cost_cards.to_vec(),
        revealed_cost_card_info: game_state
            .revealed_cost_cards
            .iter()
            .enumerate()
            .map(|(i, &cid)| {
                RevealedCardDisplay::from_card_and_meta(
                    cid,
                    game_state.revealed_cost_card_meta.get(i),
                    &game_state.card_database,
                )
            })
            .collect(),
        ability_applications: ability_apps,
        effect_attribution,
        last_state_change_wait_to_active_count: game_state.last_state_change_wait_to_active_count,
        // All four constant maps are already the exact `i16` shape the
        // `PlayerDisplay` fields want, so these are straight clones. They were
        // re-collected through `map(|v| v as i32)` purely to widen each value
        // back out again, which is four allocations per display for no gain.
        constant_blade_bonuses: game_state.mods.constant_blade_bonuses.clone(),
        constant_cost_bonuses: game_state.mods.constant_cost_bonuses.clone(),
        constant_score_bonuses: game_state.mods.constant_score_bonuses.clone(),
        constant_heart_bonuses: game_state.mods.constant_heart_bonuses.clone(),
        constant_global_need_heart: game_state
            .mods
            .constant_global_need_heart
            .iter()
            .map(|(cid, s, v)| [cid.to_string(), s.clone(), v.to_string()])
            .collect(),
        constant_score_sources: game_state
            .mods
            .constant_score_sources
            .iter()
            .map(|(cid, s, v)| [cid.to_string(), s.clone(), v.to_string()])
            .collect(),
        blade_type_modifiers: game_state
            .mods
            .blade_type_modifiers
            .iter()
            .map(|(k, v)| (*k, format!("{:?}", v)))
            .collect(),
        heart_override: game_state
            .mods
            .heart_override
            .iter()
            .map(|(k, (hc, v))| (*k, [format!("{:?}", hc), v.to_string()]))
            .collect(),
        delayed_cannot_active: delayed_cannot,
        last_cost_discard_count: game_state.mods.last_cost_discard_count,
        last_cost_energy_count: game_state.mods.last_cost_energy_count,
        mulligan_selected_indices: mulligan_indices,
        // The UI renders this row when non-null; hardcoding None made the
        // "Last Live Total Score" line dead on both ends. The last
        // PerformanceSnapshot is the last resolved live.
        live_success_total_score: game_state.performance_snapshots.last().map(|s| s.total_score),
    }
}
