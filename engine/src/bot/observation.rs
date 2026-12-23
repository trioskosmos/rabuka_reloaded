use std::hash::{Hash, Hasher};
use crate::core::constants::CountCast;

use crate::ability::types::Choice;
use crate::game_state::{GameResult, GameState, Phase, TurnPhase};

/// Math features (see `math_features`). The obs-v2 damage-calc block lives in
/// the SEPARATE `damage_features` field (serde has no [f32; 44] impl and the
/// web UI consumes math_features - a new field is additive-safe there).
pub const MATH_FEATURES: usize = 32;
/// obs v2 damage-calc dims (see `damage_features`).
pub const DAMAGE_FEATURES: usize = 12;

/// How many history events the observation exposes (16 per seat at the cap).
/// The event log itself keeps 64; the observation truncates to the most
/// recent 32 — deep past matters less than recent turns and it bounds the
/// per-leaf cost inside MCTS.
pub const OBS_HISTORY_EVENTS: usize = 32;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct PublicObservation {
    pub me: PlayerView,
    pub opp: PlayerView,
    pub current_phase: Phase,
    pub current_turn_phase: TurnPhase,
    pub turn_number: u8,
    pub game_result: GameResult,
    pub active_player: u8,
    pub can_current_player_act: bool,
    pub pending_choice: bool,
    pub pending_choice_kind: Option<String>,
    pub pending_choice_option_count: usize,
    pub pending_choice_allow_skip: bool,
    pub pending_choice_player: Option<u8>,
    pub pending_choice_for_viewer: bool,
    pub mulligan_selected_count: u8,
    pub live_card_selected_count: u8,
    pub selected_hand_mask: u16,
    pub ability_queue_len: u8,
    pub ability_queue_waiting: bool,
    pub ability_queue_current_card: Option<i16>,
    pub ability_queue_current_ability: Option<u8>,
    pub ability_queue_current_trigger: Option<u8>,
    pub math_features: [f32; MATH_FEATURES],
    /// obs v2 damage-calc block (see `damage_features`).
    pub damage_features: Vec<f32>,
    pub resolution_zone: Vec<i16>,
    /// Owner seat (0/1, absolute) per `resolution_zone` entry,
    /// parallel to it (C8): determinization tags sampled resolution
    /// cards with their real owners instead of defaulting every tag
    /// to P1. Sourced from the zone's own owners vec; a desynced
    /// zone (direct card pushes) pads/shortens exactly as stored.
    #[cfg_attr(feature = "serde_support", serde(default))]
    pub resolution_zone_owners: Vec<u8>,
    /// Last [`OBS_HISTORY_EVENTS`] decisions, filtered to what this observer
    /// may see: `card` ids of hidden cards are masked to -1 (the action TYPE
    /// of a public-zone action is public information — board changes are
    /// visible — but the CARD an opponent played from hand is not).
    pub history: Vec<crate::core::game_state::HistoryEvent>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct PlayerView {
    pub hand: Vec<i16>,
    pub hand_size: usize,
    pub stage: [i16; 3],
    pub stage_waited: [bool; 3],
    pub under_cards: [Vec<i16>; 3],
    pub energy_zone: Vec<i16>,
    pub active_energy_count: usize,
    pub waitroom: Vec<i16>,
    pub success_zone: Vec<i16>,
    pub live_zone: Vec<i16>,
    pub main_deck_size: usize,
    pub main_deck_composition: Vec<i16>,
    pub energy_deck_size: usize,
    pub is_first_attacker: bool,
    pub features: PlayerFeatures,
    pub stage_abilities: [AbilityFeatures; 3],
}

#[derive(Debug, Clone, Copy, Default, Hash)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct AbilityFeatures {
    pub printed: u8,
    pub gained: u8,
    pub activation: u8,
    pub debut: u8,
    pub live_start: u8,
    pub live_success: u8,
    pub constant: u8,
    pub auto: u8,
    pub invalidated: u8,
    pub usable_activation: u8,
    pub limited_total: u8,
    pub limited_used: u8,
    pub queued: u8,
}

#[derive(Debug, Clone, Default, Hash)]
#[cfg_attr(feature = "serde_support", derive(serde::Serialize, serde::Deserialize))]
pub struct PlayerFeatures {
    pub stage_cost: u16,
    pub active_blades: u8,
    pub total_blades: u8,
    pub stage_hearts: u16,
    pub active_stage_slots: u8,
    pub waited_stage_slots: u8,
    pub under_member_count: u8,
    pub under_energy_count: u8,
    pub live_score: u16,
    pub success_count: u8,
    pub abilities: AbilityFeatures,
}

fn add_ability_trigger_count(features: &mut AbilityFeatures, ability: &crate::card::Ability) {
    use crate::triggers::TriggerKind;
    if ability.has_trigger(TriggerKind::Activation) {
        features.activation = features.activation.saturating_add(1);
    }
    if ability.has_trigger(TriggerKind::Debut) {
        features.debut = features.debut.saturating_add(1);
    }
    if ability.has_trigger(TriggerKind::LiveStart) {
        features.live_start = features.live_start.saturating_add(1);
    }
    if ability.has_trigger(TriggerKind::LiveSuccess) {
        features.live_success = features.live_success.saturating_add(1);
    }
    if ability.has_trigger(TriggerKind::Constant) {
        features.constant = features.constant.saturating_add(1);
    }
    if ability.has_trigger(TriggerKind::Auto) {
        features.auto = features.auto.saturating_add(1);
    }
}

fn merge_ability_features(dst: &mut AbilityFeatures, src: AbilityFeatures) {
    dst.printed = dst.printed.saturating_add(src.printed);
    dst.gained = dst.gained.saturating_add(src.gained);
    dst.activation = dst.activation.saturating_add(src.activation);
    dst.debut = dst.debut.saturating_add(src.debut);
    dst.live_start = dst.live_start.saturating_add(src.live_start);
    dst.live_success = dst.live_success.saturating_add(src.live_success);
    dst.constant = dst.constant.saturating_add(src.constant);
    dst.auto = dst.auto.saturating_add(src.auto);
    dst.invalidated = dst.invalidated.saturating_add(src.invalidated);
    dst.usable_activation = dst.usable_activation.saturating_add(src.usable_activation);
    dst.limited_total = dst.limited_total.saturating_add(src.limited_total);
    dst.limited_used = dst.limited_used.saturating_add(src.limited_used);
    dst.queued = dst.queued.saturating_add(src.queued);
}

fn card_ability_features(state: &GameState, card_id: i16, include_runtime: bool) -> AbilityFeatures {
    let mut features = AbilityFeatures::default();
    let Some(card) = state.card_database.get_card(card_id) else {
        return features;
    };
    // Invalidation verdicts depend only on (card, trigger kind), so they
    // are computed once per card here instead of up to 7 linear scans
    // per ability below.
    let inv_activation =
        state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::Activation);
    let inv_any = inv_activation
        || state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::Debut)
        || state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::LiveStart)
        || state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::LiveSuccess)
        || state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::Constant)
        || state.is_ability_invalidated(card_id, &crate::core::types::AbilityTrigger::Auto);
    for (ability_index, ar) in card.abilities.iter().enumerate() {
        // Peek-borrowed read (see `resolve_ability!`): feature computation
        // is read-only, and `resolved_abilities()` paid an Arc clone
        // (atomic RMW on the shared decode slot) per ability per card
        // per observation.
        let owned;
        let ability = crate::resolve_ability!(ar, owned);
        features.printed = features.printed.saturating_add(1);
        add_ability_trigger_count(&mut features, ability);
        if let Some(limit) = ability.use_limit {
            features.limited_total = features.limited_total.saturating_add(limit);
            features.limited_used = features
                .limited_used
                .saturating_add(state.ability_uses_used(card_id, ability_index));
        }
        if ability.has_trigger(crate::triggers::TriggerKind::Activation)
            && !inv_activation
            && state.ability_has_remaining_uses(card_id, ability_index)
        {
            features.usable_activation = features.usable_activation.saturating_add(1);
        }
        if inv_any {
            features.invalidated = features.invalidated.saturating_add(1);
        }
    }
    if include_runtime {
        if let Some(gained) = state.gained_card_abilities.get(&card_id) {
            for (gained_pos, ability) in gained.iter().enumerate() {
                // Use counters are keyed by the SAME index the queue records:
                // GAINED_ABILITY_INDEX_BASE + list position. Reading them with
                // the bare position returned the PRINTED ability's counter at
                // that position (or 0), so limited_used/usable_activation were
                // wrong whenever a card had both printed and gained limited
                // abilities.
                let ability_index =
                    crate::ability::types::GAINED_ABILITY_INDEX_BASE + gained_pos;
                features.gained = features.gained.saturating_add(1);
                add_ability_trigger_count(&mut features, ability);
                if let Some(limit) = ability.use_limit {
                    features.limited_total = features.limited_total.saturating_add(limit);
                    features.limited_used = features
                        .limited_used
                        .saturating_add(state.ability_uses_used(card_id, ability_index));
                }
                if ability.has_trigger(crate::triggers::TriggerKind::Activation)
                    && state.ability_uses_used(card_id, ability_index)
                        < ability.use_limit.unwrap_or(u8::MAX)
                {
                    features.usable_activation = features.usable_activation.saturating_add(1);
                }
            }
        }
        for entry in state.ability_queue.iter() {
            if entry.card_id == Some(card_id) {
                features.queued = features.queued.saturating_add(1);
            }
        }
    }
    features
}

fn aggregate_ability_features(
    state: &GameState,
    card_ids: &[i16],
    include_runtime: bool,
) -> AbilityFeatures {
    let mut features = AbilityFeatures::default();
    for &card_id in card_ids {
        if card_id >= 0 {
            merge_ability_features(
                &mut features,
                card_ability_features(state, card_id, include_runtime),
            );
        }
    }
    features
}

fn player_features(
    state: &GameState,
    player: &crate::player::Player,
    live_cards: &[i16],
    ability_cards: &[i16],
    include_runtime: bool,
) -> PlayerFeatures {
    let stage = &player.stage;
    let stage_cost = stage
        .stage
        .iter()
        .filter_map(|&card_id| {
            state
                .card_database
                .get_card(card_id)
                .and_then(|card| card.cost)
        })
        .fold(0u16, |sum, cost| sum.saturating_add(u16::from(cost)));
    let active_blades = stage.total_blades(
        &state.card_database,
        &state.mods.blade_modifiers,
        &state.mods.orientation_modifiers,
        false,
    );
    let total_blades = stage.total_blades(
        &state.card_database,
        &state.mods.blade_modifiers,
        &state.mods.orientation_modifiers,
        true,
    );
    let hearts = player.calculate_stage_hearts(
        &state.card_database,
        &state.mods.heart_color_multiplier,
        &state.mods.heart_override,
        &state.mods.heart_modifiers,
        &state.mods.heart_copy,
    );
    let mut features = PlayerFeatures {
        stage_cost,
        active_blades,
        total_blades,
        stage_hearts: u16::from(hearts.hearts.values_sum()),
        ..PlayerFeatures::default()
    };
    features.abilities = aggregate_ability_features(state, ability_cards, include_runtime);
    for &card_id in &stage.stage {
        if card_id == -1 {
            continue;
        }
        let waited = state
            .mods
            .orientation_modifiers
            .get(&card_id)
            .map(|orientation| *orientation == crate::core::game_modifiers::CardOrientation::Wait)
            .unwrap_or(false);
        if waited {
            features.waited_stage_slots = features.waited_stage_slots.saturating_add(1);
        } else {
            features.active_stage_slots = features.active_stage_slots.saturating_add(1);
        }
    }
    for under in &stage.under_cards {
        for &card_id in under {
            if state
                .card_database
                .get_card(card_id)
                .is_some_and(|card| card.is_member())
            {
                features.under_member_count = features.under_member_count.saturating_add(1);
            } else {
                features.under_energy_count = features.under_energy_count.saturating_add(1);
            }
        }
    }
    for &card_id in live_cards {
        let Some(card) = state.card_database.get_card(card_id) else {
            continue;
        };
        // The engine's single source of truth: an active `set` override
        // replaces the printed score and `additive` STILL stacks on top
        // (overridden_stat). Re-deriving it here used to drop the additive
        // whenever a set was active, so this feature scored the live LOWER
        // than the engine does. The per-card clamp is the engine's own; the
        // feature SUM stays wide.
        let effective = i32::from(state.mods.effective_score(card_id, card.get_score()));
        features.live_score = features
            .live_score
            .saturating_add(effective.max(0).u16_count());
    }
    features.success_count = player.success_live_card_zone.cards.len().u8_count();
    features
}

/// Total missing hearts between `required` and `pool_board`, allowing surplus
/// colored hearts and `pool_board[0]` wildcards to satisfy `required[0]` ("any color").
fn live_heart_shortfall(pool_board: &[i16; 11], required: &[i16; 11]) -> i32 {
    let mut color_shortfall = 0i32;
    let mut surplus = i32::from(pool_board[0].max(0));
    for color in 1..=6 {
        let need_c = i32::from(required[color].max(0));
        let have_c = i32::from(pool_board[color].max(0));
        color_shortfall += (need_c - have_c).max(0);
        surplus += (have_c - need_c).max(0);
    }
    color_shortfall + (i32::from(required[0].max(0)) - surplus).max(0)
}

fn math_features(
    state: &GameState,
    perspective_player: u8,
    pool_board: &[i16; 11],
) -> [f32; MATH_FEATURES] {
    use crate::bot::strategy_common::{acc_add, requirements_met, Acc};
    use crate::bot::strategy_common;
    use crate::card::CardType;
    use crate::core::stats_pipeline;

    let me = if perspective_player == 0 { &state.player1 } else { &state.player2 };
    let opp = if perspective_player == 0 { &state.player2 } else { &state.player1 };
    let db = &state.card_database;
    let (blades, density) = strategy_common::flip_stats(state, perspective_player, db);
    // `pool_board` is computed once by the caller and shared with the
    // damage block (identical args); expected units reuse this call's
    // blade count instead of re-running `flip_stats` inside.
    let expected =
        strategy_common::expected_flip_units_with_blades(state, perspective_player, db, blades);
    let mut out = [0.0f32; MATH_FEATURES];
    let stage_cost: i32 = me
        .stage
        .stage
        .iter()
        .filter_map(|&id| db.get_card(id).and_then(|card| card.cost))
        .map(i32::from)
        .sum();
    let active_slots = me
        .stage
        .stage
        .iter()
        .filter(|&&id| id >= 0)
        .filter(|&&id| state.mods.get_orientation_modifier(id) != Some("wait"))
        .count();
    let waited_slots = me.stage.stage.iter().filter(|&&id| id >= 0).count() - active_slots;
    out[0] = stage_cost as f32 / 30.0;
    out[1] = blades as f32 / 12.0;
    out[2] = me
        .stage
        .total_blades(db, &state.mods.blade_modifiers, &state.mods.orientation_modifiers, true) as f32
        / 12.0;
    out[3] = me.energy_zone.active_count() as f32 / 15.0;
    out[4] = me.energy_zone.cards.len() as f32 / 20.0;
    out[5] = me.hand.cards.len() as f32 / 10.0;
    out[7] = me.success_live_card_zone.cards.len() as f32 / 3.0;
    out[8] = opp.success_live_card_zone.cards.len() as f32 / 3.0;
    out[9] = if me.is_first_attacker { 1.0 } else { 0.0 };
    out[10] = crate::constants::f32_count(density);
    out[13] = strategy_common::estimate_opp_score(state, perspective_player, db) as f32 / 12.0;
    out[14] = active_slots as f32 / 3.0;
    out[15] = waited_slots as f32 / 3.0;
    out[16] = crate::constants::f32_count(
        expected[0] + expected[1] + expected[2] + expected[3] + expected[4] + expected[5] + expected[6]
            + expected[10],
    ) / 12.0;
    for i in 0..6 {
        out[17 + i] = crate::constants::f32_count(expected[i + 1]) / 8.0;
        out[23 + i] = pool_board[i + 1] as f32 / 8.0;
    }
    let mut live_count = 0usize;
    let mut passable_count = 0usize;
    let mut best_live_prob = 0.0f32;
    let mut max_live_score = 0u8;
    for &card_id in &me.hand.cards {
        let Some(card) = db.get_card(card_id) else { continue };
        if card.card_type != CardType::Live {
            continue;
        }
        live_count += 1;
        max_live_score = max_live_score.max(card.get_score());
        let need = stats_pipeline::effective_need_heart(
            card.need_heart.as_ref(),
            card_id,
            &state.mods.need_heart_modifiers,
        );
        let mut required: Acc = [0; 11];
        if let Some(need) = need {
            acc_add(&mut required, &need.hearts);
        }
        let deterministic = requirements_met(&pool_board, &required);
        if deterministic {
            passable_count += 1;
            best_live_prob = 1.0;
            continue;
        }
        let shortfall = live_heart_shortfall(&pool_board, &required);
        let probability = crate::constants::f32_count(strategy_common::binom_ge(blades, shortfall, density));
        best_live_prob = best_live_prob.max(probability);
    }
    out[6] = live_count as f32 / 8.0;
    out[11] = best_live_prob;
    out[12] = max_live_score as f32 / 10.0;
    out[29] = passable_count as f32 / 8.0;
    let mut hand_reserve = 0i32;
    for &card_id in &me.hand.cards {
        if let Some(card) = db.get_card(card_id) {
            if card.card_type == CardType::Member {
                let hearts = card
                    .base_heart
                    .as_ref()
                    .map(|heart| heart.hearts.values_sum())
                    .unwrap_or(0);
                hand_reserve += 2 * i32::from(card.cost.unwrap_or(0))
                    + 2 * i32::from(card.blade)
                    + i32::from(hearts);
            }
        }
    }
    out[30] = hand_reserve as f32 / 100.0;
    out
}

/// obs v2 damage-calc block (DAMAGE_FEATURES dims). Precomputed matchup math
/// the net previously had to re-derive from raw card ids (Foul Play's engine
/// is a damage calculator at heart; Jaxcalibur spends 24 tokens on exactly
/// this).
fn damage_features(
    state: &GameState,
    perspective_player: u8,
    pool_board: &[i16; 11],
) -> Vec<f32> {
    use crate::bot::strategy_common::{acc_add, Acc};
    use crate::card::CardType;
    use crate::core::stats_pipeline;

    let me = if perspective_player == 0 { &state.player1 } else { &state.player2 };
    let opp = if perspective_player == 0 { &state.player2 } else { &state.player1 };
    let db = &state.card_database;
    // `pool_board` shared with the math block (computed once by caller).
    let mut out = vec![0.0f32; DAMAGE_FEATURES];
    let opp_blades = opp.stage.total_blades(
        db,
        &state.mods.blade_modifiers,
        &state.mods.orientation_modifiers,
        false,
    );
    let my_blades = me
        .stage
        .total_blades(db, &state.mods.blade_modifiers, &state.mods.orientation_modifiers, false);
    // [0..3): margin of MY blade count over each OPPONENT member's heart
    // total ("can I break that member this live"). Empty slot -> 0.
    for (i, &cid) in opp.stage.stage.iter().enumerate() {
        let hearts = db
            .get_card(cid)
            .and_then(|card| card.base_heart.as_ref())
            .map(|h| h.hearts.values_sum())
            .unwrap_or(0);
        out[i] = (i32::from(my_blades) - i32::from(hearts)) as f32 / 12.0;
    }
    // [3..6): mirror - OPPONENT blades over MY members' hearts.
    for (i, &cid) in me.stage.stage.iter().enumerate() {
        let hearts = db
            .get_card(cid)
            .and_then(|card| card.base_heart.as_ref())
            .map(|h| h.hearts.values_sum())
            .unwrap_or(0);
        out[3 + i] = (i32::from(opp_blades) - i32::from(hearts)) as f32 / 12.0;
    }
    // [6..12): per-card live math for MY hand, best three by score:
    // score/12 then shortfall/8 (hearts still missing after the board pool).
    let mut my_lives: Vec<(i32, i32)> = Vec::new();
    for &card_id in &me.hand.cards {
        let Some(card) = db.get_card(card_id) else { continue };
        if card.card_type != CardType::Live {
            continue;
        }
        let need = stats_pipeline::effective_need_heart(
            card.need_heart.as_ref(),
            card_id,
            &state.mods.need_heart_modifiers,
        );
        let mut required: Acc = [0; 11];
        if let Some(need) = need {
            acc_add(&mut required, &need.hearts);
        }
        let shortfall = live_heart_shortfall(&pool_board, &required);
        my_lives.push((i32::from(card.get_score()), shortfall));
    }
    my_lives.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for i in 0..3 {
        if let Some(&(score, shortfall)) = my_lives.get(i) {
            out[6 + i] = score as f32 / 12.0;
            out[9 + i] = shortfall as f32 / 8.0;
        }
    }
    out
}

fn pending_choice_features(state: &GameState) -> (Option<&'static str>, usize, bool) {
    match state.get_pending_choice() {
        Some(Choice::SelectCard { count, allow_skip, .. }) => {
            (Some("SelectCard"), *count, *allow_skip)
        }
        Some(Choice::SelectTarget { options, allow_skip, .. }) => {
            (Some("SelectTarget"), options.as_ref().map_or(0, Vec::len), *allow_skip)
        }
        Some(Choice::SelectPosition { allow_skip, .. }) => {
            (Some("SelectPosition"), 3, *allow_skip)
        }
        Some(Choice::SelectHeartColor { options, .. }) => {
            (Some("SelectHeartColor"), options.len(), false)
        }
        Some(Choice::SelectHeartType { options, .. }) => {
            (Some("SelectHeartType"), options.len(), false)
        }
        Some(Choice::SelectAutoAbility { options, .. }) => {
            (Some("SelectAutoAbility"), options.len(), false)
        }
        Some(Choice::SelectLiveSuccess { options, .. }) => {
            (Some("SelectLiveSuccess"), options.len(), false)
        }
        None => (None, 0, false),
    }
}

fn pending_choice_player_index(state: &GameState) -> Option<u8> {
    state
        .get_pending_choice_player_id()
        .and_then(|id| match id.as_str() {
            "p1" | "player1" => Some(0),
            "p2" | "player2" => Some(1),
            _ => None,
        })
        .or_else(|| match state.get_pending_choice() {
            Some(Choice::SelectAutoAbility { player_id, .. })
            | Some(Choice::SelectLiveSuccess { player_id, .. }) => match player_id.as_str() {
                "p1" | "player1" => Some(0),
                "p2" | "player2" => Some(1),
                _ => None,
            },
            Some(Choice::SelectCard {
                target_player_id,
                picker,
                ..
            }) => target_player_id
                .as_deref()
                .or(picker.as_deref())
                .and_then(|id| match id {
                    "p1" | "player1" => Some(0),
                    "p2" | "player2" => Some(1),
                    _ => None,
                }),
            _ => None,
        })
}

fn ability_trigger_index(trigger: &crate::core::types::AbilityTrigger) -> u8 {
    match trigger {
        crate::core::types::AbilityTrigger::Activation => 0,
        crate::core::types::AbilityTrigger::Debut => 1,
        crate::core::types::AbilityTrigger::LiveStart => 2,
        crate::core::types::AbilityTrigger::LiveSuccess => 3,
        crate::core::types::AbilityTrigger::Constant => 4,
        crate::core::types::AbilityTrigger::Auto => 5,
    }
}

fn queue_owner_index(player_id: &str) -> Option<u8> {
    match player_id {
        "p1" | "player1" => Some(0),
        "p2" | "player2" => Some(1),
        _ => None,
    }
}

fn public_card_id(state: &GameState, card_id: Option<i16>, perspective_player: u8) -> bool {
    let Some(card_id) = card_id else {
        return false;
    };
    let players = if perspective_player == 0 {
        [&state.player1, &state.player2]
    } else {
        [&state.player2, &state.player1]
    };
    let own_id = if perspective_player == 0 {
        &state.player1.id
    } else {
        &state.player2.id
    };
    players.iter().any(|player| {
        player.stage.stage.contains(&card_id)
            || player.stage.under_cards.iter().any(|z| z.contains(&card_id))
            || player.waitroom.cards.contains(&card_id)
            // Live-set commits stay FACE-DOWN until the performance (8.2.2),
            // so membership alone is not public: without this a recorded
            // opponent SelectLiveCard id leaked into the other seat's
            // observation history before the performance.
            || (player.live_card_zone.face_up && player.live_card_zone.cards.contains(&card_id))
            || player.success_live_card_zone.cards.contains(&card_id)
            || (player.id == *own_id && player.hand.cards.contains(&card_id))
    })
}

fn resolution_visible_to(state: &GameState, perspective_player: u8) -> bool {
    match state.current_phase {
        Phase::FirstAttackerPerformance => {
            (perspective_player == 0) == state.player1.is_first_attacker
        }
        Phase::SecondAttackerPerformance => {
            (perspective_player == 0) != state.player1.is_first_attacker
        }
        Phase::LiveVictoryDetermination => true,
        _ => false,
    }
}

fn is_waited(state: &GameState, card_id: i16) -> bool {
    state
        .mods
        .orientation_modifiers
        .get(&card_id)
        .map(|orientation| *orientation == crate::core::game_modifiers::CardOrientation::Wait)
        .unwrap_or(false)
}

impl PublicObservation {
    /// Build a PVP-correct observation from the perspective of `perspective_player` (0 or 1).
    pub fn from_state(state: &GameState, perspective_player: u8) -> Self {
        let (my_data, opp_data) = if perspective_player == 0 {
            (&state.player1, &state.player2)
        } else {
            (&state.player2, &state.player1)
        };

        let opponent_is_first_attacker = if perspective_player == 0 {
            state.player2.is_first_attacker
        } else {
            state.player1.is_first_attacker
        };

        let opponent_performed = match state.current_phase {
            Phase::LiveVictoryDetermination | Phase::SecondAttackerPerformance => true,
            Phase::FirstAttackerPerformance => opponent_is_first_attacker,
            _ => false,
        };

        let me_live = my_data.live_card_zone.cards.clone();
        let mut me_ability_cards = my_data.hand.cards.to_vec();
        me_ability_cards.extend_from_slice(&my_data.stage.stage);
        for under in &my_data.stage.under_cards {
            me_ability_cards.extend_from_slice(under);
        }
        me_ability_cards.extend_from_slice(&my_data.waitroom.cards);
        me_ability_cards.extend_from_slice(&me_live);
        me_ability_cards.extend_from_slice(&my_data.success_live_card_zone.cards);
        let me_features = player_features(state, my_data, &me_live, &me_ability_cards, true);
        let me_stage_abilities = [
            card_ability_features(state, my_data.stage.stage[0], true),
            card_ability_features(state, my_data.stage.stage[1], true),
            card_ability_features(state, my_data.stage.stage[2], true),
        ];
        let me_waited = [
            is_waited(state, my_data.stage.stage[0]),
            is_waited(state, my_data.stage.stage[1]),
            is_waited(state, my_data.stage.stage[2]),
        ];
        let mut my_main_deck_composition = my_data.main_deck.cards.to_vec();
        my_main_deck_composition.sort_unstable();
        let me = PlayerView {
            hand: my_data.hand.cards.to_vec(),
            hand_size: my_data.hand.cards.len(),
            stage: my_data.stage.stage,
            stage_waited: me_waited,
            under_cards: [
                my_data.stage.under_cards[0].to_vec(),
                my_data.stage.under_cards[1].to_vec(),
                my_data.stage.under_cards[2].to_vec(),
            ],
            energy_zone: my_data.energy_zone.cards.to_vec(),
            active_energy_count: usize::from(my_data.energy_zone.active_count()),
            waitroom: my_data.waitroom.cards.to_vec(),
            success_zone: my_data.success_live_card_zone.cards.to_vec(),
            live_zone: me_live.to_vec(),
            main_deck_size: my_data.main_deck.cards.len(),
            main_deck_composition: my_main_deck_composition,
            energy_deck_size: my_data.energy_deck.cards.len(),
            is_first_attacker: my_data.is_first_attacker,
            features: me_features,
            stage_abilities: me_stage_abilities,
        };

        let opp_live = if opponent_performed {
            opp_data.live_card_zone.cards.to_vec()
        } else {
            Vec::new()
        };
        let mut opp_ability_cards = opp_data.stage.stage.to_vec();
        for under in &opp_data.stage.under_cards {
            opp_ability_cards.extend_from_slice(under);
        }
        opp_ability_cards.extend_from_slice(&opp_data.waitroom.cards);
        opp_ability_cards.extend_from_slice(&opp_live);
        opp_ability_cards.extend_from_slice(&opp_data.success_live_card_zone.cards);
        let opp_features = player_features(state, opp_data, &opp_live, &opp_ability_cards, false);
        let opp_stage_abilities = [
            card_ability_features(state, opp_data.stage.stage[0], false),
            card_ability_features(state, opp_data.stage.stage[1], false),
            card_ability_features(state, opp_data.stage.stage[2], false),
        ];
        let opp_waited = [
            is_waited(state, opp_data.stage.stage[0]),
            is_waited(state, opp_data.stage.stage[1]),
            is_waited(state, opp_data.stage.stage[2]),
        ];

        let opp = PlayerView {
            hand: Vec::new(),
            hand_size: opp_data.hand.cards.len(),
            stage: opp_data.stage.stage,
            stage_waited: opp_waited,
            under_cards: [
                opp_data.stage.under_cards[0].to_vec(),
                opp_data.stage.under_cards[1].to_vec(),
                opp_data.stage.under_cards[2].to_vec(),
            ],
            energy_zone: opp_data.energy_zone.cards.to_vec(),
            active_energy_count: usize::from(opp_data.energy_zone.active_count()),
            waitroom: opp_data.waitroom.cards.to_vec(),
            success_zone: opp_data.success_live_card_zone.cards.to_vec(),
            live_zone: opp_live,
            main_deck_size: opp_data.main_deck.cards.len(),
            main_deck_composition: Vec::new(),
            energy_deck_size: opp_data.energy_deck.cards.len(),
            is_first_attacker: opp_data.is_first_attacker,
            features: opp_features,
            stage_abilities: opp_stage_abilities,
        };

        let active_player = if state.active_player().id == state.player1.id {
            0
        } else {
            1
        };
        let pending_choice_owner = pending_choice_player_index(state);
        let pending_choice_for_viewer = pending_choice_owner == Some(perspective_player);
        let pending_choice_player = pending_choice_for_viewer.then_some(perspective_player);
        let (pending_choice_kind, pending_choice_option_count, pending_choice_allow_skip) =
            if pending_choice_for_viewer {
                pending_choice_features(state)
            } else {
                (None, 0, false)
            };
        let ability_queue_current = state
            .ability_queue
            .current_entry()
            .filter(|entry| {
                queue_owner_index(&entry.player_id) == Some(perspective_player)
                    && public_card_id(state, entry.card_id, perspective_player)
            });
        let ability_queue_current_card = ability_queue_current.and_then(|entry| entry.card_id);
        let ability_queue_current_ability = ability_queue_current.map(|entry| {
            // A gained ability's index is 10_000+, which does not fit a u8:
            // `.u8_count()` saturated EVERY gained ability to 255, so the
            // feature could not tell a gained 起動 from a gained 常時.
            // High bit = gained, low 7 bits = its list position. Printed
            // indices are small, so the two spaces cannot collide.
            match entry
                .ability_index
                .checked_sub(crate::ability::types::GAINED_ABILITY_INDEX_BASE)
            {
                Some(gained) => 0x80 | (gained.min(0x7F) as u8),
                None => entry.ability_index.u8_count(),
            }
        });
        let ability_queue_current_trigger = ability_queue_current
            .map(|entry| ability_trigger_index(&entry.trigger_type));
        let resolution_visible = resolution_visible_to(state, perspective_player);
        let resolution_zone = if resolution_visible {
            state.resolution_zone.cards.to_vec()
        } else {
            Vec::new()
        };
        let resolution_zone_owners = if resolution_visible {
            state.resolution_zone.owners.to_vec()
        } else {
            Vec::new()
        };
        // One heart-pool fold shared by the math and damage blocks
        // (identical state/perspective/confidence args).
        let pool_board = crate::bot::strategy_common::heart_pool_inner(
            state,
            perspective_player,
            &state.card_database,
            0.0,
        );
        let mut public_math = math_features(state, perspective_player, &pool_board);
        public_math[31] = if pending_choice_for_viewer { 1.0 } else { 0.0 };
        let public_damage = damage_features(state, perspective_player, &pool_board);

        // History: the most recent OBS_HISTORY_EVENTS decisions, visibility-
        // filtered. A card the observer cannot see (opponent hand plays) is
        // masked to -1; the action TYPE stays (board changes are public).
        let history: Vec<crate::core::game_state::HistoryEvent> = state
            .action_history
            .iter()
            .rev()
            .take(OBS_HISTORY_EVENTS)
            .map(|event| crate::core::game_state::HistoryEvent {
                turn: event.turn,
                seat: event.seat,
                action_type: event.action_type,
                card: if public_card_id(state, Some(event.card), perspective_player) {
                    event.card
                } else {
                    -1
                },
            })
            .collect();

        let can_current_player_act = state.can_player_act(i32::from(perspective_player));
        let mut selected_hand_mask = 0u16;
        if can_current_player_act {
            let indices: &[u8] = if matches!(
                state.current_phase,
                Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
            ) {
                &state.live_card_selected_indices
            } else if matches!(
                state.current_phase,
                Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
            ) {
                &state.mulligan_selected_indices
            } else {
                &[]
            };
            for &idx in indices {
                if idx < 16 {
                    selected_hand_mask |= 1u16 << idx;
                }
            }
        }

        Self {
            me,
            opp,
            current_phase: state.current_phase,
            current_turn_phase: state.current_turn_phase,
            turn_number: state.turn_number,
            game_result: state.game_result.clone(),
            active_player,
            can_current_player_act,
            pending_choice: state.has_pending_choice(),
            pending_choice_kind: pending_choice_kind.map(str::to_owned),
            pending_choice_option_count,
            pending_choice_allow_skip,
            pending_choice_player,
            pending_choice_for_viewer,
            mulligan_selected_count: state.mulligan_selected_indices.len().u8_count(),
            live_card_selected_count: state.live_card_selected_indices.len().u8_count(),
            selected_hand_mask,
            ability_queue_len: state
                .ability_queue
                .iter()
                .filter(|entry| queue_owner_index(&entry.player_id) == Some(perspective_player))
                .count()
                .u8_count(),
            ability_queue_waiting: pending_choice_for_viewer
                && state.ability_queue.is_waiting_for_choice().is_some(),
            ability_queue_current_card,
            ability_queue_current_ability,
            ability_queue_current_trigger,
            math_features: public_math,
            damage_features: public_damage,
            resolution_zone,
            resolution_zone_owners,
            history,
        }
    }
}

impl Hash for PublicObservation {
    fn hash<H: Hasher>(&self, state: &mut H) {
        phase_u8(&self.current_phase).hash(state);
        self.current_turn_phase.hash(state);
        self.turn_number.hash(state);
        game_result_u8(&self.game_result).hash(state);
        self.active_player.hash(state);
        self.can_current_player_act.hash(state);
        self.pending_choice.hash(state);
        self.pending_choice_kind.hash(state);
        self.pending_choice_option_count.hash(state);
        self.pending_choice_allow_skip.hash(state);
        self.pending_choice_player.hash(state);
        self.pending_choice_for_viewer.hash(state);
        self.mulligan_selected_count.hash(state);
        self.live_card_selected_count.hash(state);
        self.selected_hand_mask.hash(state);
        self.ability_queue_len.hash(state);
        self.ability_queue_waiting.hash(state);
        self.ability_queue_current_card.hash(state);
        self.ability_queue_current_ability.hash(state);
        self.ability_queue_current_trigger.hash(state);
        for value in self.math_features {
            value.to_bits().hash(state);
        }
        for value in &self.damage_features {
            value.to_bits().hash(state);
        }
        self.resolution_zone.hash(state);
        self.resolution_zone_owners.hash(state);
        for event in &self.history {
            event.turn.hash(state);
            event.seat.hash(state);
            event.action_type.hash(state);
            event.card.hash(state);
        }
        hash_view(&self.me, state);
        hash_view(&self.opp, state);
    }
}

fn hash_view<H: Hasher>(p: &PlayerView, state: &mut H) {
    p.hand.hash(state);
    p.hand_size.hash(state);
    p.stage.hash(state);
    p.stage_waited.hash(state);
    for uc in &p.under_cards {
        uc.hash(state);
    }
    p.energy_zone.hash(state);
    p.active_energy_count.hash(state);
    p.waitroom.hash(state);
    p.success_zone.hash(state);
    p.live_zone.hash(state);
    p.main_deck_size.hash(state);
    p.main_deck_composition.hash(state);
    p.energy_deck_size.hash(state);
    p.is_first_attacker.hash(state);
    p.features.hash(state);
    p.stage_abilities.hash(state);
}

fn phase_u8(p: &Phase) -> u8 {
    match p {
        Phase::RockPaperScissors => 0,
        Phase::ChooseFirstAttacker => 1,
        Phase::MulliganFirstAttacker => 2,
        Phase::MulliganSecondAttacker => 3,
        Phase::Active => 4,
        Phase::Energy => 5,
        Phase::Draw => 6,
        Phase::Main => 7,
        Phase::LiveCardSetFirstAttacker => 8,
        Phase::LiveCardSetSecondAttacker => 9,
        Phase::FirstAttackerPerformance => 10,
        Phase::SecondAttackerPerformance => 11,
        Phase::LiveVictoryDetermination => 12,
    }
}

fn game_result_u8(r: &GameResult) -> u8 {
    match r {
        GameResult::Ongoing => 0,
        GameResult::FirstAttackerWins => 1,
        GameResult::SecondAttackerWins => 2,
        GameResult::Draw => 3,
    }
}
