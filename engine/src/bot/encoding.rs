use super::observation::PublicObservation;
use crate::core::constants::CountCast;
use crate::game_setup::{Action, ActionType};

pub const CARD_EMBED_DIM: usize = 128;
pub const ZONE_EMBED_DIM: usize = 16;
pub const ACTION_TYPE_EMBED_DIM: usize = 16;
/// Rows of the action-type embedding - the size of the ENCODED action set
/// (`action_type_index` returns an index in `0..ACTION_TYPE_COUNT`; `Concede`
/// and `DrawCard` have no row). It is a model-shape constant, so it is not
/// literally derived from the enum (that would silently reshape every trained
/// model when a variant is added); `unit_tests::action_type_encoding_tests`
/// pins it to `ActionType::ALL` instead.
pub const ACTION_TYPE_COUNT: usize = 25;
pub const POSITION_FEATURES: usize = 4;
pub const STAGE_ABILITY_FEATURES: usize = 13;
pub const ACTION_EXTRA_FEATURES: usize = 9;
pub const GLOBAL_FEATURES: usize = 98;
/// obs v2 (schema v8): 32 recent decisions x 4 dims
/// [seat_is_p2, action_type/25, card_revealed, turn_delta/30].
pub const HISTORY_FEATURES: usize = 128;
/// obs v2: precomputed damage-calc block (observation.rs `damage_features`).
pub const DAMAGE_FEATURES: usize = 12;
/// obs v2: revealed-information belief counters. The obs already carries the
/// opponent's public zones as lists; these summarize them into the counts a
/// card-counter would track (Foul Play's BSS models the opponent; this is the
/// cheap deterministic core of that).
pub const BELIEF_FEATURES: usize = 10;
/// Train-time-only oracle block (Suphx guiding): appended to the state vector
/// in TRAJECTORIES ONLY — the collector writes it, the trainer consumes it
/// with an annealed dropout mask, and the EXPORTED schema never includes it
/// (the Rust net's state_dim below stays oracle-free).
pub const ORACLE_DIM: usize = CARD_EMBED_DIM + 4;
pub const SCHEMA_VERSION: f32 = 11.0;
pub const CARD_ATTR_DIM: usize = 28;
pub const HAND_ATTR_SLOTS: usize = 10;
pub const CARD_SLOT_ATTR_FEATURES: usize = (HAND_ATTR_SLOTS + 3 + 3 + 3) * CARD_ATTR_DIM;
pub const SELECTED_HAND_FEATURES: usize = HAND_ATTR_SLOTS;
pub const ACTION_ENC_DIM: usize = ACTION_TYPE_EMBED_DIM
    + CARD_EMBED_DIM
    + ZONE_EMBED_DIM
    + POSITION_FEATURES
    + ACTION_EXTRA_FEATURES
    + CARD_ATTR_DIM;

pub const NUM_ZONES: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodedZone {
    MyHand = 0,
    MyStagePos0 = 1,
    MyStagePos1 = 2,
    MyStagePos2 = 3,
    MyEnergy = 4,
    MyWaitroom = 5,
    MyLive = 6,
    MySuccess = 7,
    OppStagePos0 = 8,
    OppStagePos1 = 9,
    OppStagePos2 = 10,
    OppEnergy = 11,
    OppWaitroom = 12,
    OppLive = 13,
    OppSuccess = 14,
}

impl EncodedZone {
    pub fn all() -> [Self; NUM_ZONES] {
        [
            Self::MyHand,
            Self::MyStagePos0,
            Self::MyStagePos1,
            Self::MyStagePos2,
            Self::MyEnergy,
            Self::MyWaitroom,
            Self::MyLive,
            Self::MySuccess,
            Self::OppStagePos0,
            Self::OppStagePos1,
            Self::OppStagePos2,
            Self::OppEnergy,
            Self::OppWaitroom,
            Self::OppLive,
            Self::OppSuccess,
        ]
    }

}

pub struct EncodedState {
    pub my_hand: Vec<f32>,
    pub my_stage: [Vec<f32>; 3],
    pub my_energy: Vec<f32>,
    pub my_waitroom: Vec<f32>,
    pub my_live: Vec<f32>,
    pub my_success: Vec<f32>,
    pub my_deck: Vec<f32>,
    pub opp_stage: [Vec<f32>; 3],
    pub opp_energy: Vec<f32>,
    pub opp_waitroom: Vec<f32>,
    pub opp_live: Vec<f32>,
    pub opp_success: Vec<f32>,
    pub globals: Vec<f32>,
    /// obs v2: recent-decision history summary (see HISTORY_FEATURES).
    pub history: Vec<f32>,
    /// obs v2: damage-calc block (see DAMAGE_FEATURES).
    pub damage: Vec<f32>,
    /// obs v2: revealed-info belief counters (see BELIEF_FEATURES).
    pub belief: Vec<f32>,
    /// schema v10: fixed per-slot card attribute features (hand 10, my stage 3,
    /// opp stage 3, my live zone 3) so the trunk directly sees printed costs,
    /// blades, heart colors, scores, and ability bits for cards in hand/board.
    pub card_slots: Vec<f32>,
    /// schema v11: bit flags (0/1) for hand slots 0..HAND_ATTR_SLOTS indicating
    /// which cards are currently toggled selected during Mulligan or LiveCardSet.
    pub selected_hand: Vec<f32>,
}

impl EncodedState {
    pub fn flatten(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(EncodedState::state_dim());
        out.extend(&self.my_hand);
        for pos in &self.my_stage {
            out.extend(pos);
        }
        out.extend(&self.my_energy);
        out.extend(&self.my_waitroom);
        out.extend(&self.my_live);
        out.extend(&self.my_success);
        out.extend(&self.my_deck);
        for pos in &self.opp_stage {
            out.extend(pos);
        }
        out.extend(&self.opp_energy);
        out.extend(&self.opp_waitroom);
        out.extend(&self.opp_live);
        out.extend(&self.opp_success);
        out.extend(&self.globals);
        // obs v2 blocks appended LAST: existing indices are untouched, and the
        // trainer mirrors this exact order (damage, history, belief, card_slots, selected_hand).
        out.extend(&self.damage);
        out.extend(&self.history);
        out.extend(&self.belief);
        out.extend(&self.card_slots);
        out.extend(&self.selected_hand);
        out
    }

    pub fn state_dim() -> usize {
        10 * CARD_EMBED_DIM
            + 6 * (CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES)
            + GLOBAL_FEATURES
            + DAMAGE_FEATURES
            + HISTORY_FEATURES
            + BELIEF_FEATURES
            + CARD_SLOT_ATTR_FEATURES
            + SELECTED_HAND_FEATURES
    }

}

/// obs v2 history summary: per event [seat_is_p2, action_type/25,
/// card_revealed, turn_delta/30] over the observation's last events, oldest
/// first, zero-padded to HISTORY_FEATURES/4 events. This is the memory the
/// stateless net lacked — "the opponent passed twice last turn" and "they
/// dumped two lives into the live zone" are now representable (the
/// PokéLLMon-documented exploitable weakness of stateless policies).
pub fn history_features(obs: &PublicObservation) -> Vec<f32> {
    const DIMS: usize = 4;
    let events = HISTORY_FEATURES / DIMS;
    let mut v = vec![0.0f32; HISTORY_FEATURES];
    // `obs.history` is NEWEST-first (observation.rs builds it with
    // `.rev()`), so the newest event is the reference for each event's age,
    // and the window is reversed so events are encoded OLDEST first as this
    // function documents. Measuring from `.last()` (the OLDEST event) made
    // every delta negative and saturate to 0 - the turn dimension was
    // constant zero in every encoded state.
    let newest_turn = obs.history.first().map_or(0, |e| e.turn);
    let start = obs.history.len().min(events);
    for (i, event) in obs.history[..start].iter().rev().enumerate() {
        let base = i * DIMS;
        v[base] = f32::from(event.seat);
        // The encoded row, or the reserved 1.0 slot for an action outside the
        // encoded set (Concede/DrawCard, stored as ACTION_TYPE_UNENCODED).
        // Every real row is <= 24/25 = 0.96, so 1.0 is unambiguous - and it is
        // not Pass's row, which is what the old aliasing produced.
        v[base + 1] = if event.action_type == ACTION_TYPE_UNENCODED {
            1.0
        } else {
            f32::from(event.action_type) / 25.0
        };
        v[base + 2] = if event.card >= 0 { 1.0 } else { 0.0 };
        let turn_delta = newest_turn.saturating_sub(event.turn);
        v[base + 3] = f32::from(turn_delta) / 30.0;
    }
    v
}

/// obs v2 belief counters from the observation's public zones (no card
/// database needed — pure counting):
/// 0 opp waitroom distinct ids /20
/// 1 opp energy-zone distinct ids /20
/// 2 opp stage+under distinct ids /12
/// 3 opp live+success distinct ids /8
/// 4 total distinct opp revealed ids /40
/// 5 my deck distinct ids /40
/// 6 my-deck distinct ids ALSO revealed in opp zones /30 (copies of my deck
///   I can account for — the card-counting core)
/// 7 total copies of my deck's cards sitting in opp public zones /20
/// 8 opp hand_size /10 (repeated from globals for local convenience)
/// 9 opp main_deck_size /60 (same)
pub fn belief_features(obs: &PublicObservation) -> Vec<f32> {
    let mut opp_revealed: std::collections::HashSet<i16> = std::collections::HashSet::new();
    let add = |cards: &[i16], set: &mut std::collections::HashSet<i16>| {
        for &cid in cards {
            if cid >= 0 {
                set.insert(cid);
            }
        }
    };
    add(&obs.opp.waitroom, &mut opp_revealed);
    add(&obs.opp.energy_zone, &mut opp_revealed);
    for pos in 0..3 {
        if obs.opp.stage[pos] >= 0 {
            opp_revealed.insert(obs.opp.stage[pos]);
        }
        add(&obs.opp.under_cards[pos], &mut opp_revealed);
    }
    add(&obs.opp.live_zone, &mut opp_revealed);
    add(&obs.opp.success_zone, &mut opp_revealed);

    let mut my_deck: std::collections::HashSet<i16> = std::collections::HashSet::new();
    add(&obs.me.main_deck_composition, &mut my_deck);
    let overlap_ids = my_deck.intersection(&opp_revealed).count();
    // Copies: how many of the cards in my deck list appear anywhere in the
    // opponent's public zones (each occurrence counts).
    let mut overlap_copies = 0usize;
    for &cid in &obs.me.main_deck_composition {
        if opp_revealed.contains(&cid) {
            overlap_copies += 1;
        }
    }

    let distinct = |cards: &[i16]| -> usize {
        cards.iter().copied().filter(|&c| c >= 0).collect::<std::collections::HashSet<i16>>().len()
    };
    let mut opp_stage_under = obs.opp.stage.to_vec();
    for under in &obs.opp.under_cards {
        opp_stage_under.extend_from_slice(under);
    }
    let mut opp_live_success = obs.opp.live_zone.clone();
    opp_live_success.extend_from_slice(&obs.opp.success_zone);

    vec![
        distinct(&obs.opp.waitroom) as f32 / 20.0,
        distinct(&obs.opp.energy_zone) as f32 / 20.0,
        distinct(&opp_stage_under) as f32 / 12.0,
        distinct(&opp_live_success) as f32 / 8.0,
        opp_revealed.len() as f32 / 40.0,
        my_deck.len() as f32 / 40.0,
        overlap_ids as f32 / 30.0,
        overlap_copies as f32 / 20.0,
        obs.opp.hand_size as f32 / 10.0,
        obs.opp.main_deck_size as f32 / 60.0,
    ]
}

pub struct ActionEncoding {
    pub action_type: u8,
    pub target_card_id: i16,
    pub target_zone: u8,
    pub position: u8,
    pub ability_index: u8,
    // `card_index` indexes a hand / choice option list, so it is bounded by the
    // hand size (a deck is 60 cards, well inside a `u8`) and this struct is
    // built once per candidate action inside the MCTS rollout loop.
    //
    // Its "absent" sentinel is checked for below, which is what makes the
    // narrowing safe: the guard maps absent to 0.0 BEFORE the divide, so the
    // feature value is identical in both widths.
    //
    // `choice_option` uses `u16::MAX` as its "absent" sentinel. `encode()`
    // guards `u16::MAX -> 0.0` (matching `card_index` and `final_cost`) and
    // sets the `has_choice_option` presence bit in the second position slot so
    // `choice_option == 0` stays distinct from absent. Schema v8 pushed
    // `u16::MAX / 16.0` (4095.9) unguarded, which crushed Pass/Confirm/
    // UseAbility/ChoiceSkip/ChoicePosition by ~600 logits against card actions.
    pub choice_option: u16,
    pub flags: u8,
    pub final_cost: u8,
    pub card_index: u8,
    pub card_indices_count: u8,
}

fn card_visible_to_observer(obs: &PublicObservation, card_id: i16) -> bool {
    if card_id < 0 {
        return false;
    }
    let me = &obs.me;
    let opp = &obs.opp;
    me.hand.contains(&card_id)
        || me.stage.contains(&card_id)
        || me.under_cards.iter().any(|cards| cards.contains(&card_id))
        || me.energy_zone.contains(&card_id)
        || me.waitroom.contains(&card_id)
        || me.live_zone.contains(&card_id)
        || me.success_zone.contains(&card_id)
        || opp.stage.contains(&card_id)
        || opp.under_cards.iter().any(|cards| cards.contains(&card_id))
        || opp.energy_zone.contains(&card_id)
        || opp.waitroom.contains(&card_id)
        || opp.live_zone.contains(&card_id)
        || opp.success_zone.contains(&card_id)
}

impl ActionEncoding {
    pub fn from_action(action: &Action, obs: &PublicObservation) -> Self {
        let target = action_target_zone(action, obs);
        let params = action.parameters.as_ref();
        let position = params
            .and_then(|p| p.stage_area_index)
            .or_else(|| {
                params
                    .and_then(|p| p.stage_area.as_deref())
                    .map(|area| match area {
                        "center" => 1,
                        "right" => 2,
                        _ => 0,
                    })
            })
            .unwrap_or(target.position);
        let raw_card_id = params.and_then(|p| p.card_id);
        // OPTION-STYLE ACTIONS CARRY THEIR INDEX IN `card_id`.
        //
        // `make_choice_pair` (Yes/No), `choice_option_actions` (rule 12-1's
        // Stop/Continue, self/opponent, apply/don't-apply) and
        // `make_pay_skip_pair` all build their alternatives by stamping the
        // option's POSITION into `card_id` — the "card" is a label, not a
        // card — and none of them set `card_index`. `choice_option` below used
        // to be read from `card_index` alone, so every option in every one of
        // those prompts encoded as `65535` and every alternative produced a
        // BYTE-IDENTICAL action row.
        //
        // The consequence is not cosmetic: the policy cannot tell "Stop" from
        // "Continue", so the Rule 12-1 loop prompt is a permanent 50/50 and
        // half the self-play games end in a turn-1 draw — measured, 60/60
        // draws, mean reward -0.5, and no PPO update ever changes it. The same
        // blindness applied to every yes/no ability cost and every enumerated
        // option list in the game.
        let is_option_action = matches!(
            action.action_type,
            ActionType::ChoiceOption | ActionType::ChoiceDecision | ActionType::ChoiceSkip
        );
        let option_index = is_option_action
            .then(|| params.and_then(|p| p.card_id))
            .flatten()
            .and_then(|id| usize::try_from(id).ok());
        let target_visible = !is_option_action
            && raw_card_id.is_some_and(|card_id| card_visible_to_observer(obs, card_id));
        let mut flags = 0u8;
        if action.selected.unwrap_or(false) {
            flags |= 1;
        }
        if params.and_then(|p| p.disabled).unwrap_or(false) {
            flags |= 2;
        }
        if params.and_then(|p| p.use_baton_touch).unwrap_or(false) {
            flags |= 4;
        }
        if raw_card_id.is_some() && !target_visible {
            flags |= 8;
        }
        Self {
            action_type: action_type_index(&action.action_type).unwrap_or(ACTION_TYPE_UNENCODED),
            target_card_id: if target_visible { raw_card_id.unwrap_or(-1) } else { -1 },
            target_zone: (target.zone as usize).u8_count(),
            position,
            ability_index: params
                .and_then(|p| p.ability_index)
                .unwrap_or(0)
                .u8_count(),
            choice_option: params
                .and_then(|p| p.card_index)
                .or(option_index)
                .unwrap_or(usize::MAX)
                .u16_count(),
            flags,
            final_cost: params.and_then(|p| p.final_cost).unwrap_or(u8::MAX),
            card_index: params
                .and_then(|p| p.card_index)
                .unwrap_or(usize::MAX)
                .u8_count(),
            card_indices_count: params
                .and_then(|p| p.card_indices.as_ref())
                .map_or(0, |indices| indices.len().u8_count()),
        }
    }

    pub fn encode(
        &self,
        card_embed: &[f32],
        zone_embed: &[f32],
        action_type_embed: &[f32],
    ) -> Vec<f32> {
        self.encode_with_attrs(card_embed, zone_embed, action_type_embed, &[])
    }

    pub fn encode_with_attrs(
        &self,
        card_embed: &[f32],
        zone_embed: &[f32],
        action_type_embed: &[f32],
        card_attrs: &[f32],
    ) -> Vec<f32> {
        let mut v = Vec::with_capacity(ACTION_ENC_DIM);
        // No clamp: an index outside the table means the encoder and the model
        // disagree, and folding it into the last row would train a wrong
        // embedding silently (`action_type_index` has no row for the
        // unencodable types in the first place).
        assert!(
            usize::from(self.action_type) < ACTION_TYPE_COUNT,
            "action_type {} outside the {}-row embedding",
            self.action_type,
            ACTION_TYPE_COUNT
        );
        let action_row = usize::from(self.action_type) * ACTION_TYPE_EMBED_DIM;
        let action_end = action_row + ACTION_TYPE_EMBED_DIM;
        if action_end <= action_type_embed.len() {
            v.extend_from_slice(&action_type_embed[action_row..action_end]);
        } else {
            v.extend_from_slice(&action_type_embed[..ACTION_TYPE_EMBED_DIM]);
        }
        if self.target_card_id < 0 {
            v.extend(vec![0.0f32; CARD_EMBED_DIM]);
        } else {
            let cid = self.target_card_id.usize_count();
            let base = cid * CARD_EMBED_DIM;
            let ce = if base + CARD_EMBED_DIM <= card_embed.len() {
                &card_embed[base..base + CARD_EMBED_DIM]
            } else {
                &card_embed[..CARD_EMBED_DIM]
            };
            v.extend_from_slice(ce);
        }
        let zid = usize::from(self.target_zone).min(NUM_ZONES - 1);
        let zbase = zid * ZONE_EMBED_DIM;
        v.extend_from_slice(&zone_embed[zbase..zbase + ZONE_EMBED_DIM]);
        v.push((self.position as f32) / 3.0);
        // Presence bit for `choice_option` (repurposed from zero padding so
        // `ACTION_ENC_DIM` is unchanged while option 0 stays distinct from
        // absent).
        v.push(if self.choice_option == u16::MAX { 0.0 } else { 1.0 });
        v.push(0.0);
        v.push(0.0);
        v.push(self.ability_index as f32 / 8.0);
        v.push(if self.choice_option == u16::MAX {
            0.0
        } else {
            self.choice_option as f32 / 16.0
        });
        // Guarded, so the `u8` width is invisible in the feature value: an
        // absent index contributes 0.0 here, and a present one is a hand
        // position that was always inside a byte.
        v.push(if self.card_index == u8::MAX {
            0.0
        } else {
            self.card_index as f32 / 16.0
        });
        v.push(self.card_indices_count as f32 / 8.0);
        v.push(if self.flags & 1 != 0 { 1.0 } else { 0.0 });
        v.push(if self.flags & 2 != 0 { 1.0 } else { 0.0 });
        v.push(if self.flags & 4 != 0 { 1.0 } else { 0.0 });
        v.push(if self.flags & 8 != 0 { 1.0 } else { 0.0 });
        v.push(if self.final_cost == u8::MAX {
            0.0
        } else {
            self.final_cost as f32 / 12.0
        });
        if self.target_card_id >= 0 {
            let base = self.target_card_id.usize_count() * CARD_ATTR_DIM;
            if base + CARD_ATTR_DIM <= card_attrs.len() {
                v.extend_from_slice(&card_attrs[base..base + CARD_ATTR_DIM]);
                return v;
            }
        }
        v.resize(v.len() + CARD_ATTR_DIM, 0.0);
        v
    }
}

#[derive(Debug, Clone)]
pub struct ActionTargetZone {
    pub zone: EncodedZone,
    pub position: u8,
}

/// Determine the target zone for an action.
pub fn action_target_zone(action: &Action, obs: &PublicObservation) -> ActionTargetZone {
    use crate::game_setup::ActionType;
    let card_zone = |card_id: i16| -> ActionTargetZone {
        for (position, &stage_card) in obs.me.stage.iter().enumerate() {
            if stage_card == card_id
                || obs.me.under_cards[position].contains(&card_id)
            {
                return ActionTargetZone {
                    zone: match position {
                        1 => EncodedZone::MyStagePos1,
                        2 => EncodedZone::MyStagePos2,
                        _ => EncodedZone::MyStagePos0,
                    },
                    position: position.u8_count(),
                };
            }
        }
        if obs.me.hand.contains(&card_id) {
            return ActionTargetZone { zone: EncodedZone::MyHand, position: 0 };
        }
        if obs.me.energy_zone.contains(&card_id) {
            return ActionTargetZone { zone: EncodedZone::MyEnergy, position: 0 };
        }
        if obs.me.waitroom.contains(&card_id) {
            return ActionTargetZone { zone: EncodedZone::MyWaitroom, position: 0 };
        }
        if obs.me.live_zone.contains(&card_id) {
            return ActionTargetZone { zone: EncodedZone::MyLive, position: 0 };
        }
        if obs.me.success_zone.contains(&card_id) {
            return ActionTargetZone { zone: EncodedZone::MySuccess, position: 0 };
        }
        ActionTargetZone { zone: EncodedZone::MyHand, position: 0 }
    };
    let position = |action: &Action| -> u8 {
        action
            .parameters
            .as_ref()
            .and_then(|p| {
                p.stage_area_index.or_else(|| {
                    p.stage_area.as_deref().and_then(|area| match area {
                        "center" => Some(1),
                        "right" => Some(2),
                        "left" => Some(0),
                        _ => None,
                    })
                })
            })
            .unwrap_or(0)
    };
    match action.action_type {
        ActionType::PlayMemberToStage => {
            let pos = position(action);
            let zone = match pos {
                1 => EncodedZone::MyStagePos1,
                2 => EncodedZone::MyStagePos2,
                _ => EncodedZone::MyStagePos0,
            };
            ActionTargetZone { zone, position: pos }
        }
        ActionType::UseAbility
        | ActionType::ChoiceSelect
        | ActionType::ChoiceOption
        | ActionType::ChoiceDecision => action
            .parameters
            .as_ref()
            .and_then(|p| p.card_id)
            .map(card_zone)
            .unwrap_or(ActionTargetZone { zone: EncodedZone::MyHand, position: 0 }),
        ActionType::SetLiveCard | ActionType::SelectLiveCard | ActionType::SelectMulligan => {
            ActionTargetZone { zone: EncodedZone::MyHand, position: 0 }
        }
        ActionType::ConfirmLiveCardSet
        | ActionType::FinishLiveCardSet
        | ActionType::SkipLiveCardSet => {
            ActionTargetZone { zone: EncodedZone::MyLive, position: 0 }
        }
        ActionType::ChoicePosition => {
            let pos = position(action);
            let zone = match pos {
                1 => EncodedZone::MyStagePos1,
                2 => EncodedZone::MyStagePos2,
                _ => EncodedZone::MyStagePos0,
            };
            ActionTargetZone { zone, position: pos }
        }
        ActionType::EnergyCharge => ActionTargetZone { zone: EncodedZone::MyEnergy, position: 0 },
        ActionType::Pass | ActionType::PassRemaining => {
            ActionTargetZone { zone: EncodedZone::MyHand, position: 0 }
        }
        _ => ActionTargetZone { zone: EncodedZone::MyHand, position: 0 },
    }
}

/// No row: the action type is outside the encoded action set (Concede /
/// DrawCard). Stored in `u8` history fields where the encoded index lives;
/// the NN feature writers map it to a reserved value beyond every real row.
pub const ACTION_TYPE_UNENCODED: u8 = u8::MAX;

/// Map an [`ActionType`] to the NN policy's action-type embedding row.
/// Shared by the data-generating bins (collect_data, ppo_collect) so the
/// indexing stays in one place.
///
/// Returns `None` for the types that are NOT part of the encoded action set:
/// `Concede` and `DrawCard` are wire / ability-internal actions that the
/// policy is never asked to choose between (they never appear in
/// `generate_possible_actions`). They used to share row 0 with `Pass`, which
/// made conceding, drawing and passing indistinguishable to the net in
/// training data, inference and search at once. Giving them their own rows
/// would change the embedding shape and invalidate every trained model, so
/// the honest encoding is "this action has no row".
///
/// `ACTION_TYPE_COUNT` must equal the number of `Some` answers over
/// [`crate::game_setup::ActionType::ALL`] - pinned by
/// `unit_tests::action_type_encoding_tests`.
pub fn action_type_index(t: &crate::game_setup::ActionType) -> Option<u8> {
    use crate::game_setup::ActionType;
    Some(match t {
        ActionType::Pass => 0,
        ActionType::RockChoice => 1,
        ActionType::PaperChoice => 2,
        ActionType::ScissorsChoice => 3,
        ActionType::ChooseFirstAttacker => 4,
        ActionType::ChooseSecondAttacker => 5,
        ActionType::MulliganHeader => 6,
        ActionType::SelectMulligan => 7,
        ActionType::ConfirmMulligan => 8,
        ActionType::SkipMulligan => 9,
        ActionType::LiveCardHeader => 10,
        ActionType::SelectLiveCard => 11,
        ActionType::ConfirmLiveCardSet => 12,
        ActionType::SkipLiveCardSet => 13,
        ActionType::PlayMemberToStage => 14,
        ActionType::UseAbility => 15,
        ActionType::SetLiveCard => 16,
        ActionType::FinishLiveCardSet => 17,
        ActionType::ChoiceDecision => 18,
        ActionType::ChoiceSelect => 19,
        ActionType::ChoiceSkip => 20,
        ActionType::ChoiceOption => 21,
        ActionType::ChoicePosition => 22,
        ActionType::EnergyCharge => 23,
        ActionType::PassRemaining => 24,
        // Not part of the encoded action set (see the doc above).
        ActionType::Concede | ActionType::DrawCard => return None,
    })
}

/// LOCM-style attribute card encoding, ported from gym-locm's
/// `LOCMEnv.encode_card` (github.com/ronaldosvieira/gym-locm, MIT)  Ethe
/// encoding behind ByteRL's COG2022 double championship.
///
/// It is deliberately INVERSE to this repo's default:
///
///   LOCM : 17 fixed dims per card  E4 type one-hots, 6 numerics, 6 ability
///          KEYWORD BITS, 1 area  Ewith **card ID excluded on purpose**.
///   Here: a 128-dim LEARNED embedding looked up by card ID, and no ability
///          bits at all outside on-stage positions.
///
/// Two choices transfer, and the second is the one that matters here:
///
/// 1. Attribute features instead of ID. arXiv 2407.05879 measured this on
///    Magic: "Even random vectors as card representations and one-hot
///    encodings yield similar results as encoding a card's semantics"  Eso ID
///    carries no in-distribution strength, only generalisation to unseen cards,
///    which this fixed deck does not need. Copied for the reason below, not
///    this one.
/// 2. **Explicit ability bits in the card vector.** LOCM's 6 keywords sit
///    inside the per-card vector. This repo's `AbilityFeatures` (13 fields) is
///    attached ONLY to on-stage positions, so **a card in hand has no ability
///    representation at all**  Eand hand is precisely where the live set is
///    chosen. §21.3's three negative results were about adding ability features
///    to a representation that already had them per zone; here they are absent
///    from the zone that decides commitment.
///
/// The vocabulary is mapped, not copied  ELOCM's 6 keywords are game-specific.
/// A bit is set only where the underlying card carries that trigger class.
pub const LOCM_CARD_FEATURES: usize = 17;

/// Encode one card in LOCM's attribute style. `cid < 0` (an empty slot) encodes
/// as all zeros, matching LOCM's `fill_cards` dummy padding.
pub fn locm_card_features(card_db: &crate::card::CardDatabase, cid: i16) -> [f32; LOCM_CARD_FEATURES] {
    use crate::card::CardType;

    let mut v = [0.0f32; LOCM_CARD_FEATURES];
    if cid < 0 {
        return v;
    }
    let Some(card) = card_db.get_card(cid) else {
        return v;
    };

    // [0..4) card type one-hot.
    let type_slot = match card.card_type {
        CardType::Live => 0,
        CardType::Member => 1,
        CardType::Energy => 2,
    };
    v[type_slot] = 1.0;

    let base_total = card
        .base_heart
        .as_ref()
        .map(|h| h.hearts.values().map(|x| i32::from(*x)).sum::<i32>())
        .unwrap_or(0) as f32;
    let need_total = card
        .need_heart
        .as_ref()
        .map(|h| h.hearts.values().map(|x| i32::from(*x)).sum::<i32>())
        .unwrap_or(0) as f32;

    // [4..10) numerics. LOCM divides by 12 for cost/attack/defense; this game's
    // members run to cost 17 and lives to need 15, so the divisors differ. The
    // SHAPE transfers, not the constants.
    v[4] = f32::from(card.cost.unwrap_or(0)) / 20.0;
    v[5] = base_total / 12.0;
    v[6] = f32::from(card.score.unwrap_or(0)) / 12.0; // live score ~ LOCM attack
    v[7] = need_total / 16.0;
    v[8] = f32::from(card.blade) / 8.0;
    v[9] = 0.0; // LOCM's `enemy_hp` modifier; no counterpart here.

    // [10..16) ability keyword bits, mapped to LOCM's vocabulary:
    //   0 "B" breakthrough -> a live, i.e. something that changes zone state
    //   1 "C" charge       -> a member with a Debut ability
    //   2 "D" drain        -> a permanent board modifier
    //   3 "G" guard        -> a heavyweight member
    //   4 "L" lethal       -> a life that can close a check on its own
    //   5 "W" ward         -> an energy card
    //
    // `card.abilities` is `Vec<AbilityRef>` into the ability bytecode table;
    // `peek()` borrows without the atomic refcount `resolve()` costs, which
    // matters in a per-card encoding loop.
    use crate::triggers::TriggerKind;
    let mut has_debut = false;
    let mut has_permanent = false;
    for aref in card.abilities.iter() {
        let Some(ability) = aref.peek() else { continue };
        if ability.has_trigger(TriggerKind::Debut) {
            has_debut = true;
        }
        if ability.has_trigger(TriggerKind::Constant)
            || ability.has_trigger(TriggerKind::LiveStart)
            || ability.has_trigger(TriggerKind::Auto)
        {
            has_permanent = true;
        }
    }
    match card.card_type {
        CardType::Live => {
            v[10] = 1.0;
            // "Lethal": a requirement a real board can already meet.
            v[14] = if need_total <= 7.0 { 1.0 } else { 0.0 };
        }
        CardType::Member => {
            v[11] = if has_debut { 1.0 } else { 0.0 };
            v[12] = if has_permanent { 1.0 } else { 0.0 };
            v[13] = if card.cost.unwrap_or(0) >= 11 { 1.0 } else { 0.0 };
        }
        CardType::Energy => {
            v[15] = 1.0;
        }
    }

    // [16) area of effect: LOCM 1.5's single enum float. This game has no
    // equivalent, so it stays 0 rather than inventing one.
    v
}

/// Fixed 28-dim card attribute & ability signature (schema v10).
/// Gives hand/stage/live slots and action encodings direct printed card stats
/// (type, cost, score, blade, 8 base heart colors, 8 need heart colors, and 4
/// ability trigger bits) without waiting for raw card_id embeddings to memorize
/// them from scratch.
pub fn card_attr_features(
    card_db: &crate::card::CardDatabase,
    cid: i16,
) -> [f32; CARD_ATTR_DIM] {
    use crate::card::CardType;
    use crate::triggers::TriggerKind;

    let mut v = [0.0f32; CARD_ATTR_DIM];
    if cid < 0 {
        return v;
    }
    let Some(card) = card_db.get_card(cid) else {
        return v;
    };

    match card.card_type {
        CardType::Live => v[0] = 1.0,
        CardType::Member => v[1] = 1.0,
        CardType::Energy => v[2] = 1.0,
    }

    let base_total = card
        .base_heart
        .as_ref()
        .map(|h| h.hearts.values().map(|x| i32::from(*x)).sum::<i32>())
        .unwrap_or(0) as f32;
    let need_total = card
        .need_heart
        .as_ref()
        .map(|h| h.hearts.values().map(|x| i32::from(*x)).sum::<i32>())
        .unwrap_or(0) as f32;

    v[3] = f32::from(card.cost.unwrap_or(0)) / 20.0;
    v[4] = f32::from(card.score.unwrap_or(0)) / 12.0;
    v[5] = f32::from(card.blade) / 8.0;
    v[6] = base_total / 12.0;
    v[7] = need_total / 16.0;

    if let Some(ref bh) = card.base_heart {
        for &(color, count) in bh.hearts.iter() {
            let idx = color.index();
            if idx < 8 {
                v[8 + idx] += f32::from(count) / 6.0;
            }
        }
    }
    if let Some(ref nh) = card.need_heart {
        for &(color, count) in nh.hearts.iter() {
            let idx = color.index();
            if idx < 8 {
                v[16 + idx] += f32::from(count) / 8.0;
            }
        }
    }

    for aref in card.abilities.iter() {
        let Some(ability) = aref.peek() else { continue };
        if ability.has_trigger(TriggerKind::Debut) {
            v[24] = 1.0;
        }
        if ability.has_trigger(TriggerKind::LiveStart) {
            v[25] = 1.0;
        }
        if ability.has_trigger(TriggerKind::Activation) {
            v[26] = 1.0;
        }
        if ability.has_trigger(TriggerKind::Constant)
            || ability.has_trigger(TriggerKind::Auto)
            || ability.has_trigger(TriggerKind::LiveSuccess)
        {
            v[27] = 1.0;
        }
    }

    v
}