pub mod choice_resume;

use choice_resume::{ChoiceContinuation, CompletionCommon, SkipReason};
use crate::ability::enums::{ActionType, ConditionType, ZoneId};
use crate::ability::types::ChoiceRoute;
#[cfg(not(feature = "no_std"))]
use crate::bot::solver::variant;
use crate::card::CardDatabase;
use crate::game_state::GameState;
use crate::game_state::Phase;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "3ds")]
extern "C" {
    fn _3ds_tdbg(msg: *const u8);
}

#[cfg(feature = "3ds")]
macro_rules! tdbg {
    ($($arg:tt)*) => {{
        let msg = format!($($arg)*);
        let s = format!("{}\0", msg);
        unsafe { _3ds_tdbg(s.as_ptr()); }
    }};
}
#[cfg(not(feature = "3ds"))]
macro_rules! tdbg {
    ($($arg:tt)*) => {};
}

/// A resolved activatable ability: index, parsed ability, and the zone
/// it activates from. Shared by the printed-ability and gained-ability
/// paths of `handle_use_ability`.
struct AbilityActivation {
    idx: usize,
    ability: crate::Arc<crate::card::Ability>,
    loc: ZoneId,
}

impl super::TurnEngine {
    /// Q306 — 渡辺曜's 起動 selects TWO stage members (herself + another Aqours
    /// member). A resolver-side clamp silently honoured it with one member while
    /// still paying the hand cost. Only MULTI-member mandatory selects are
    /// validated here: count-1 selects legitimately resolve with an empty pool
    /// in many abilities (「1枚まで」, conditional sequentials), and validating
    /// those broke 26 unrelated tests.
    pub(crate) fn mandatory_multi_select_shortfall(
        gs: &crate::game_state::GameState,
        effect: &crate::card::AbilityEffect,
        activating_card: Option<i16>,
    ) -> Option<String> {
        use crate::ability::enums::ActionType;
        if effect.action == ActionType::Select
            && !effect.max.unwrap_or(false)
            && !effect.optional.unwrap_or(false)
            && effect.count_or(1) > 1
        {
            let src = effect.source_or("hand");
            let count = effect.count_or(1) as usize;
            let target = effect.target_name();
            let player = if let Some((seat, _)) = activating_card.and_then(|c| gs.locate_card(c)) {
                match (target, seat) {
                    ("self", 1) | ("opponent", 0) => Some(&gs.player2),
                    ("self", _) | ("opponent", _) => Some(&gs.player1),
                    _ => gs.try_resolve_target_player(target),
                }
            } else {
                gs.try_resolve_target_player(target)
            };
            let Some(player) = player else {
                return Some(format!(
                    "mandatory select target '{target}' unresolvable"
                ));
            };
            let db = &gs.card_database;
            let filter = crate::ability::util::CardFilter::from_effect(effect);
            let pool = crate::ability::util::zone_cards(player, src);
            let matching = pool
                .iter()
                .filter(|&&id| id != -1 && filter.matches(db, id, false))
                .count();
            if matching < count {
                return Some(format!(
                    "mandatory select needs {} cards but only {} are available",
                    count, matching
                ));
            }
        }
        effect
            .actions()
            .and_then(|acts| {
                acts.iter().find_map(|a| {
                    Self::mandatory_multi_select_shortfall(gs, a.as_ref(), activating_card)
                })
            })
    }

    pub fn execute_main_phase_action(
        game_state: &mut GameState,
        action: &crate::game_setup::ActionType,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
        stage_area: Option<crate::zones::MemberArea>,
        use_baton_touch: Option<bool>,
    ) -> Result<(), String> {
        Self::execute_main_phase_action_with_ability_index(
            game_state,
            action,
            card_id,
            card_indices,
            stage_area,
            use_baton_touch,
            None,
        )
    }

    /// Refill hand from live zone on pass during live-card-set phases.
    /// Shared by the FirstAttacker / SecondAttacker pass arms, which differ
    /// only in tag and next phase.
    fn refill_live_zone_hand(game_state: &mut GameState, tag: &str) {
        let player = game_state.active_player_mut();
        let cards_placed = player.live_card_zone.cards.len();
        for _ in 0..cards_placed {
            let _ = player.draw_card();
        }
        game_state.push_debug_note_fmt(format_args!(
            "pass live_card_set({}): refill +{} from live zone",
            tag, cards_placed
        ));
    }

    /// Numeric RPS value for a choice action.
    fn rps_choice_value(action: &crate::game_setup::ActionType) -> u8 {
        match action {
            crate::game_setup::ActionType::RockChoice => 0,
            crate::game_setup::ActionType::PaperChoice => 1,
            crate::game_setup::ActionType::ScissorsChoice => 2,
            _ => unreachable!(),
        }
    }

    /// Route an RPS pick: PVP sessions use the stored player id, sandbox
    /// plays P1 then P2 sequentially.
    fn handle_rps_choice(game_state: &mut GameState, choice_value: u8) -> Result<(), String> {
        // PVP: route by player_id from session
        if let Some(pid) = game_state.pending_rps_player_id {
            let r = if pid == 0 {
                Self::handle_rps_choice_p1(game_state, choice_value)
            } else {
                Self::handle_rps_choice_p2(game_state, choice_value)
            };
            game_state.pending_rps_player_id = None;
            r
        } else {
            // Sandbox / no player context: sequential (P1 then P2)
            if game_state.player1_rps_choice.is_none() {
                let result = Self::handle_rps_choice_p1(game_state, choice_value);
                game_state.pending_rps_player_id = Some(1);
                result
            } else {
                Self::handle_rps_choice_p2(game_state, choice_value)
            }
        }
    }

    /// First/second attacker choice: set flags, draw 6 each, enter mulligan.
    /// The two arms differ only in the RPS-winner polarity.
    fn handle_choose_attacker(game_state: &mut GameState, p1_first: bool) -> Result<(), String> {
        game_state.player1.is_first_attacker = p1_first;
        game_state.player2.is_first_attacker = !p1_first;
        for _ in 0..6 {
            game_state.player1.draw_card();
            game_state.player2.draw_card();
        }
        game_state.current_phase = Phase::MulliganFirstAttacker;
        game_state.mulligan_selected_indices.clear();
        Ok(())
    }

    pub fn execute_main_phase_action_with_ability_index(
        game_state: &mut GameState,
        action: &crate::game_setup::ActionType,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
        stage_area: Option<crate::zones::MemberArea>,
        use_baton_touch: Option<bool>,
        ability_index: Option<usize>,
    ) -> Result<(), String> {
        let _direct_guard = crate::core::runtime_flags::trace_direct_main_action_enter(
            game_state,
            action,
            card_id,
            card_indices.as_deref(),
            stage_area,
            use_baton_touch,
            ability_index,
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("execute_main_phase_action");
        // UseAbility must check activation legality independently  Enever
        // route through resume_with_choice, even when another ability's choice
        // is pending (e.g. a debut look-and-select from play_to_stage).
        if matches!(action, crate::game_setup::ActionType::UseAbility) {
            if game_state.has_pending_choice() {
                return Err("Cannot activate ability while another choice is pending".to_string());
            }
            return {
                #[cfg(not(feature = "no_std"))]
                let _t = crate::timer::Timer::start("exec::use_ability");
                Self::handle_use_ability(game_state, card_id, ability_index)
            };
        }

        if game_state.has_pending_choice() {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("exec::resume_with_choice");
            return Self::resume_with_choice(game_state, card_id, card_indices);
        }

        match action {
            crate::game_setup::ActionType::Pass => match game_state.current_phase {
                Phase::LiveCardSetFirstAttacker => {
                    Self::refill_live_zone_hand(game_state, "FA");
                    game_state.current_phase = Phase::LiveCardSetSecondAttacker;
                    Ok(())
                }
                Phase::LiveCardSetSecondAttacker => {
                    Self::refill_live_zone_hand(game_state, "SA");
                    Self::advance_phase(game_state);
                    Ok(())
                }
                _ => {
                    Self::advance_phase(game_state);
                    Ok(())
                }
            },
            crate::game_setup::ActionType::MulliganHeader => Ok(()),
            crate::game_setup::ActionType::RockChoice
            | crate::game_setup::ActionType::PaperChoice
            | crate::game_setup::ActionType::ScissorsChoice => {
                Self::handle_rps_choice(game_state, Self::rps_choice_value(action))
            }
            crate::game_setup::ActionType::ChooseFirstAttacker => {
                Self::handle_choose_attacker(game_state, game_state.rps_winner != Some(2))
            }
            crate::game_setup::ActionType::ChooseSecondAttacker => {
                Self::handle_choose_attacker(game_state, game_state.rps_winner == Some(2))
            }
            crate::game_setup::ActionType::SelectMulligan => {
                Self::handle_mulligan_selection(game_state, card_id, card_indices)
            }
            crate::game_setup::ActionType::ConfirmMulligan => {
                Self::handle_mulligan_confirmation(game_state, card_indices.clone())
            }
            crate::game_setup::ActionType::SkipMulligan => Self::handle_mulligan_skip(game_state),
            crate::game_setup::ActionType::PlayMemberToStage => {
                #[cfg(not(feature = "no_std"))]
                let _t = crate::timer::Timer::start("exec::play_member_to_stage");
                Self::handle_play_member_to_stage(
                    game_state,
                    card_id,
                    card_indices.clone(),
                    stage_area,
                    use_baton_touch,
                )
            }
            crate::game_setup::ActionType::SetLiveCard => {
                Self::handle_set_live_card(game_state, card_id)
            }
            crate::game_setup::ActionType::LiveCardHeader => Ok(()),
            crate::game_setup::ActionType::SelectLiveCard => {
                Self::handle_live_card_selection(game_state, card_id, card_indices)
            }
            crate::game_setup::ActionType::ConfirmLiveCardSet => {
                Self::handle_live_card_confirmation(game_state, card_indices.clone())
            }
            crate::game_setup::ActionType::SkipLiveCardSet => {
                Self::handle_live_card_skip(game_state)
            }
            crate::game_setup::ActionType::FinishLiveCardSet => {
                Err("FinishLiveCardSet action is obsolete - use Pass instead".into())
            }
            crate::game_setup::ActionType::UseAbility => {
                Self::handle_use_ability(game_state, card_id, ability_index)
            }
            // Choice answers are owned by `resume_with_choice` when a prompt is
            // pending (the early return above). A duplicate answer arriving with
            // nothing pending is an inert acknowledgement, not a state change.
            crate::game_setup::ActionType::ChoiceDecision
            | crate::game_setup::ActionType::ChoiceSelect
            | crate::game_setup::ActionType::ChoiceSkip
            | crate::game_setup::ActionType::ChoiceOption
            | crate::game_setup::ActionType::ChoicePosition => Ok(()),
            // Handled by the callers that know which player conceded
            // (`game_setup::execute_action[_for_player]`, the web server).
            // The dispatcher itself has no player context.
            crate::game_setup::ActionType::Concede => Ok(()),
            // Never valid main-phase actions. Returning Ok here used to let a
            // direct caller believe an action happened when nothing did.
            crate::game_setup::ActionType::DrawCard
            | crate::game_setup::ActionType::EnergyCharge
            | crate::game_setup::ActionType::PassRemaining => {
                Err(format!("unhandled action type in main phase: {action}"))
            }
        }
    }

    /// Zone an activation ability plays from: explicit location condition
    /// (hand/discard) or stage by default.
    fn activation_location(ability: &crate::card::Ability) -> ZoneId {
        ability
            .effect
            .as_ref()
            .and_then(|e| e.filter().activation_condition_parsed .as_deref())
            .and_then(|c| {
                if c.condition_type() == Some(ConditionType::LocationCondition)
                    || matches!(c.get_location(), Some("hand") | Some("discard"))
                {
                    ZoneId::from_str(c.get_location().unwrap_or(""))
                } else {
                    None
                }
            })
            .unwrap_or(ZoneId::Stage)
    }

    fn cost_has_hand_self_action(cost: &crate::card::AbilityEffect) -> bool {
        match cost.action {
            ActionType::MoveCards | ActionType::Reveal => {
                // 「このカードを手札から控え室に置く」 AND
                // 「このカードを手札から公開する」 both name the activating
                // card itself. The latter is a reveal, not a zone move, but
                // it must defer the generic hand-activation discard just the
                // same (PL!N-bp8-008-P エマ・ヴェルデ).
                cost.source_zone() == Some(ZoneId::Hand) && cost.filter().self_cost.unwrap_or(false)
            }
            ActionType::SequentialCost => cost.actions().is_some_and(|actions| {
                actions
                    .iter()
                    .any(|action| Self::cost_has_hand_self_action(action.as_ref()))
            }),
            _ => false,
        }
    }

    /// Can this card activate this ability from `loc` right now?
    fn can_activate_at_location(
        player: &crate::player::Player,
        ability: &crate::card::Ability,
        card_id: i16,
        loc: ZoneId,
    ) -> bool {
        match loc {
            ZoneId::Hand => player.hand.cards.contains(&card_id),
            ZoneId::Discard => player.waitroom.cards.contains(&card_id),
            ZoneId::Stage => {
                let stage_position = player.stage.stage.iter().position(|&id| id == card_id);
                if let Some(pos) = stage_position {
                    let stage_area = crate::ability::util::pos_to_area(pos);
                    crate::zones::check_effect_position(
                        ability
                            .effect
                            .as_ref()
                            .and_then(|e| e.filter().activation_position.as_deref()),
                        stage_area,
                    )
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Mandatory-cost affordability pre-check: same evaluator as generation
    /// (rules 9.6.2.3 — an unpayable cost is not a legal activation).
    /// Optional payments may be skipped, so they never block here.
    fn check_mandatory_activation_cost(
        game_state: &GameState,
        player_id: &str,
        ability: &crate::card::Ability,
        active_energy: u8,
    ) -> Result<(), String> {
        if let Some(ref cost) = ability.cost {
            let facts = game_state.activation_cost_facts(player_id);
            let effective = crate::ability::util::effective_activation_cost(ability, facts)
                .map_or(0, |c| c.energy_cost_total()) as u32;
            if !cost.has_optional_payment() && effective > u32::from(active_energy) {
                return Err(format!(
                    "Cannot activate: cost {} energy exceeds active {}",
                    effective, active_energy
                ));
            }
        }
        Ok(())
    }

    /// Gained-ability fallback: an Activation trigger granted to this card
    /// by another effect (indexed past GAINED_ABILITY_INDEX_BASE).
    ///
    /// `requested` identifies ONE ability. A gained index selects THAT copy
    /// (generation offers each as BASE + i); a printed index selects nothing
    /// here - the fallback must not silently replace a requested printed
    /// ability with a gained one.
    fn find_gained_activation(
        game_state: &GameState,
        player: &crate::player::Player,
        card_id: i16,
        requested: Option<usize>,
    ) -> Option<AbilityActivation> {
        let only_gained: Option<usize> = match requested {
            Some(r) => {
                Some(r.checked_sub(crate::ability::types::GAINED_ABILITY_INDEX_BASE)?)
            }
            None => None,
        };
        let (gained_idx, gained) =
            game_state
                .gained_card_abilities
                .get(&card_id)
                .and_then(|list| {
                    list.iter()
                        .enumerate()
                        .filter(|(i, _)| only_gained.is_none_or(|want| want == *i))
                        // Q311 — each gained copy has its OWN ターン1回 budget,
                        // indexed by its position in `gained_card_abilities`.
                        // Always taking the first one made two distinct copies
                        // under 葉月恋 share a single use.
                        .find(|(i, a)| {
                            a.has_trigger(crate::triggers::TriggerKind::Activation)
                                && a.use_limit.is_none_or(|limit| {
                                    game_state.ability_uses_used(
                                        card_id,
                                        crate::ability::types::GAINED_ABILITY_INDEX_BASE + i,
                                    ) < limit
                                })
                        })
                        .map(|(i, a)| (i, crate::Arc::clone(a)))
                })?;
        if !player.stage.stage.contains(&card_id) {
            return None;
        }
        Some(AbilityActivation {
            idx: crate::ability::types::GAINED_ABILITY_INDEX_BASE + gained_idx,
            ability: gained,
            loc: ZoneId::Stage,
        })
    }

    /// Queue id for the activation: gained abilities use the
    /// "card_no_gained_{idx}" format so trigger_auto_ability's
    /// gained-ability code path can find and enqueue them.
    fn activation_ability_id(
        game_state: &GameState,
        card_no: &str,
        card_id: i16,
        idx: usize,
        ability: &crate::card::Ability,
    ) -> String {
        if let Some(gidx) = crate::ability::types::gained_ability_index(idx) {
            debug_assert!(
                game_state.gained_card_abilities.contains_key(&card_id),
                "gained ability index but no gained_card_abilities entry"
            );
            format!("{}_gained_{}", card_no, gidx)
        } else {
            format!("{}_{}", card_no, ability.full_text)
        }
    }

    fn handle_use_ability(
        game_state: &mut GameState,
        card_id: Option<i16>,
        requested_ability_index: Option<usize>,
    ) -> Result<(), String> {
        let card_id = card_id.ok_or("No card specified for ability activation")?;
        if game_state.is_action_prohibited("cannot_activate")
            || game_state.is_action_prohibited("cannot_activate_by_effect")
        {
            return Err("Ability activation is prohibited by a restriction effect".to_string());
        }
        // ver.1.09 (PL!HS-bp8-007-P): execution-time twin of the
        // action-generation gate in game_setup.rs. `handle_use_ability` only
        // accepts 起動 abilities, so the live cost/stage lock applies to every
        // ability this path can execute. Keeping both gates means an action
        // already queued before 桂城 泉 became active cannot slip through.
        if crate::ability::util::start_ability_activation_suppressed(game_state, card_id) {
            return Err(format!(
                "Card {} cannot activate its 起動 ability (block_start_abilities restriction active)",
                card_id
            ));
        }
        let card_db = game_state.card_database.clone();
        let card = card_db
            .get_card(card_id)
            .ok_or("Card not found in database")?;
        if !card.is_member() {
            return Err("Only member cards can activate abilities".to_string());
        }
        let player = game_state.active_player();
        let player_id = player.id.clone();
        let log_prefix = if player_id == "p1" || player_id == "player1" {
            "P1"
        } else {
            "P2"
        };

        // Find the requested ability, or the first one for legacy callers, that can
        // be activated from the current location.
        let mut ability_to_activate: Option<AbilityActivation> = None;
        // First unaffordable cost, kept for the final message: an unpayable
        // ability must not abort the search (a later ability on the same card
        // can be payable), the same way the use-limit arm above `continue`s.
        let mut first_cost_error: Option<String> = None;
        for (idx, ar) in card.abilities.iter().enumerate() {
            if requested_ability_index.is_some_and(|requested| requested != idx) {
                continue;
            }
            let ability = ar.resolve();
            if ability.has_trigger(crate::triggers::TriggerKind::Activation) {
                let loc = Self::activation_location(&ability);

                log::debug!(
                    "[ACTIVATE_CHECK] ability idx={} triggers={:?} loc={:?} card_pos={:?}",
                    idx,
                    ability.triggers,
                    loc,
                    player.stage.stage.iter().position(|&id| id == card_id)
                );
                if Self::can_activate_at_location(player, &ability, card_id, loc) {
                    // Check use limit
                    if let Some(use_limit) = ability.use_limit {
                        let key = (card_id, idx, game_state.turn_number);
                        if !crate::ability::util::ability_under_use_limit(
                            game_state, &key, use_limit,
                        ) {
                            continue;
                        }
                    }
                    if let Err(err) = Self::check_mandatory_activation_cost(
                        game_state,
                        &player_id,
                        &ability,
                        player.energy_zone.active_count(),
                    ) {
                        log::debug!(
                            "[ACTIVATE_CHECK] ability idx={} unpayable: {} - trying the next",
                            idx,
                            err
                        );
                        first_cost_error.get_or_insert(err);
                        continue;
                    }
                    ability_to_activate = Some(AbilityActivation { idx, ability, loc });
                    break;
                }
            }
        }

        if ability_to_activate.is_none() {
            ability_to_activate =
                Self::find_gained_activation(game_state, player, card_id, requested_ability_index);
        }

        let AbilityActivation { ability, loc, idx } = ability_to_activate
            .ok_or_else(|| {
                first_cost_error.unwrap_or_else(|| {
                    "No activatable ability found for this card at its current location"
                        .to_string()
                })
            })?;

        // The activating card is known from here on: record it before any
        // cost logic so self-referential filters resolve to this card.
        game_state.activating_card = Some(card_id);

        // Mandatory costs must be fully payable BEFORE anything happens
        // (Rule 9.4.2.3 / Q56): a mandatory-unpayable activation is refused
        // here, never fizzled at resolution. Optional components skip at pay
        // time (wakana bp2-008, umi Q228) and are excluded from this check;
        // energy stays owned by check_mandatory_activation_cost above.
        if let Some(ref cost) = ability.cost {
            // Judge the EFFECTIVE cost tree — the same one offer generation
            // priced and payment charges, so a per-unit `modify_cost` discount
            // (e.g. PL!-pb1-007's reduced hand discard) is validated against
            // the reduced count.
            let facts = game_state.activation_cost_facts(&player_id);
            let effective = crate::ability::util::effective_activation_cost(&ability, facts);
            crate::ability::resolver::AbilityResolver::validate_mandatory_cost(
                game_state,
                effective.as_deref().unwrap_or(&cost.0),
                Some(card_id),
            )?;
        }
        if let Some(shortfall) = ability
            .effect
            .as_ref()
            .and_then(|e| Self::mandatory_multi_select_shortfall(game_state, e, Some(card_id)))
        {
            return Err(shortfall);
        }

        let hand_self_cost = ability
            .cost
            .as_ref()
            .is_some_and(|cost| Self::cost_has_hand_self_action(&cost.0));
        if loc == ZoneId::Hand && !hand_self_cost {
            let player = game_state.active_player_mut();
            player.hand.retain_cards(|id| *id != card_id);
            player.waitroom.add_card(card_id);
        } else if loc == ZoneId::Hand {
            log::debug!("[HAND_ACTIVATION] card={} defer_self_cost=true", card_id);
        }

        // Queue the activation. A printed ability enqueues by index
        // directly: `trigger_auto_ability_by_index` addresses
        // `card.abilities[idx]` without the `format!("{}_{}", card_no,
        // full_text)` key and without the full-text linear scan
        // `find_printed_ability` runs to recover that same index. The
        // two are provably identical here — `full_text` uniquely
        // identifies the ability index (no card in the corpus carries
        // duplicate ability texts), and `ability_matches_trigger(..,
        // Activation)` is exactly the `has_trigger(Activation)` test
        // this loop already gated on, so the by-index enqueue lands on
        // the same queue entry. A gained ability keeps the
        // `{card_no}_gained_{idx}` key: its index sits past
        // `GAINED_ABILITY_INDEX_BASE`, so `card.abilities[idx]` does
        // not address it and `trigger_auto_ability`'s gained path must
        // parse the key to find it.
        if crate::ability::types::gained_ability_index(idx).is_some() {
            let ability_id = Self::activation_ability_id(
                game_state,
                &card.card_no,
                card_id,
                idx,
                &ability,
            );
            game_state.trigger_auto_ability(
                ability_id,
                crate::game_state::AbilityTrigger::Activation,
                player_id.as_str(),
                Some(card.card_no.clone()),
                Some(card_id),
                None,
                None,
            );
        } else {
            game_state.trigger_auto_ability_by_index(
                crate::game_state::AbilityTrigger::Activation,
                player_id.as_str(),
                Some(card.card_no.as_deref()),
                Some(card_id),
                idx,
                None,
                None,
            );
        }
        game_state.process_pending_auto_abilities(&player_id);
        game_state.push_rule_log_fmt(format_args!(
            "{} [[log_activation]] {}: {}",
            log_prefix, card.name, ability.full_text
        ));
        Ok(())
    }

    /// Best-effort labels for what the player picked, resolving card indices to
    /// card names where possible. Mirrors the decision logic in
    /// `build_choice_result` without mutating game state.
    fn profile_chosen_labels(
        game_state: &GameState,
        choice: &crate::ability::types::Choice,
        card_id: Option<i16>,
        card_indices: Option<&[usize]>,
    ) -> Vec<String> {
        use crate::ability::types::Choice as C;
        match choice {
            C::SelectCard { zone, .. } => {
                let idxs = card_indices
                    .map(|v| v.to_vec())
                    .or_else(|| {
                        card_id
                            .and_then(|id| usize::try_from(id).ok())
                        .map(|id| vec![id])
                    })
                    .unwrap_or_default();
                if idxs.is_empty() {
                    vec!["(none)".to_string()]
                } else {
                    let name = |i: usize| game_state.resolve_index_any_player(zone, i);
                    idxs.iter().map(|&i| name(i)).collect()
                }
            }
            C::SelectTarget {
                options, target, ..
            } => {
                let chosen = match card_id {
                    Some(-1) => Some("skip".to_string()),
                    Some(id)
                        if target != "choice"
                            && target != "choice_string"
                            && target != "conditional_optional" =>
                    {
                        // Use the option text when it's a labelled option.
                        if let Some(ref o) = options {
                            if id >= 0 {
                                if let Ok(idx) = usize::try_from(id) {
                                    if idx < o.len() {
                                        Some(o[idx].clone())
                                    } else {
                                        Some(id.to_string())
                                    }
                                } else {
                                    Some(id.to_string())
                                }
                            } else {
                                Some(id.to_string())
                            }
                        } else {
                            Some(id.to_string())
                        }
                    }
                    Some(id) => Some(id.to_string()),
                    None if card_indices.is_none_or(|v| v.is_empty()) => {
                        None // may be skipped; handled by skip flag
                    }
                    None => card_indices
                        .and_then(|v| v.first())
                        .and_then(|&i| options.as_ref().and_then(|o| o.get(i).cloned())),
                };
                chosen.map(|s| vec![s]).unwrap_or_default()
            }
            C::SelectPosition { .. } => card_id
                .map(|id| {
                    vec![match id {
                        0 => "left".to_string(),
                        1 => "center".to_string(),
                        2 => "right".to_string(),
                        _ => "center".to_string(),
                    }]
                })
                .unwrap_or_default(),
            C::SelectHeartColor { options, .. } | C::SelectHeartType { options, .. } => card_id
                .map(|id| {
                    if id >= 0 {
                        if let Ok(idx) = usize::try_from(id) {
                            if idx < options.len() {
                                vec![options[idx].clone()]
                            } else {
                                vec!["heart00".to_string()]
                            }
                        } else {
                            vec!["heart00".to_string()]
                        }
                    } else {
                        vec!["heart00".to_string()]
                    }
                })
                .or_else(|| {
                    card_indices.and_then(|v| v.first().copied()).map(|idx| {
                        if idx < options.len() {
                            vec![options[idx].clone()]
                        } else {
                            vec!["heart00".to_string()]
                        }
                    })
                })
                .unwrap_or_default(),
            C::SelectAutoAbility { options, .. } => card_id
                .map(|id| {
                    if id >= 0 {
                        if let Ok(idx) = usize::try_from(id) {
                            if idx < options.len() {
                                vec![options[idx].card_name.clone()]
                            } else {
                                vec![format!("#{id}")]
                            }
                        } else {
                            vec![format!("#{id}")]
                        }
                    } else {
                        vec![format!("#{id}")]
                    }
                })
                .unwrap_or_default(),
            C::SelectLiveSuccess { options, .. } => {
                let idx = card_indices
                    .and_then(|v| v.first().copied())
                    .or_else(|| card_id.and_then(|id| usize::try_from(id).ok()))
                    .unwrap_or(0);
                if idx < options.len() {
                    vec![options[idx].card_name.clone()]
                } else {
                    vec![format!("#{idx}")]
                }
            }
        }
    }

    /// Whether the raw resume inputs map to a "skip" outcome.
    fn profile_choice_is_skip(
        choice: &crate::ability::types::Choice,
        card_id: Option<i16>,
        card_indices: Option<&[usize]>,
    ) -> bool {
        use crate::ability::types::Choice as C;
        match choice {
            C::SelectCard { .. } => {
                card_indices.is_some_and(|v| v.is_empty())
                    || (card_indices.is_none() && card_id.is_none())
            }
            C::SelectTarget {
                target, allow_skip, ..
            } => {
                if !allow_skip {
                    return false;
                }
                match target.as_str() {
                    "primary|alternative" => card_id == Some(2),
                    crate::ability::types::PAY_SKIP_TARGET => card_id == Some(2),
                    "pay_cost_all:discard_all" => card_id == Some(2),
                    "choice" | "choice_string" | "conditional_optional" => {
                        card_id.is_none() && card_indices.is_none_or(|v| v.is_empty())
                    }
                    _ => card_id == Some(-1),
                }
            }
            C::SelectPosition { allow_skip, .. } => *allow_skip && card_id.is_none(),
            C::SelectHeartColor { .. } | C::SelectHeartType { .. } => false,
            C::SelectAutoAbility { .. } | C::SelectLiveSuccess { .. } => false,
        }
    }

    pub fn resume_with_choice(
        game_state: &mut GameState,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<(), String> {
        let _trace_direct = crate::core::runtime_flags::trace_direct_resume_enter(
            game_state,
            card_id,
            card_indices.as_deref(),
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        if game_state.pending_loop_protocol.is_some() {
            let choice = game_state
                .pending_loop_protocol
                .as_ref()
                .map(|protocol| protocol.choice.clone())
                .ok_or("No pending choice to resume")?;
            if let crate::ability::types::Choice::SelectTarget { options, .. } = &choice {
                let selected = card_id
                    .and_then(|id| usize::try_from(id).ok())
                    .and_then(|idx| options.as_ref().and_then(|values| values.get(idx)));
                match selected {
                    Some(value) if value == "Continue" => {
                        game_state.resolve_loop_protocol(true);
                        return Ok(());
                    }
                    Some(value) if value == "Stop" => {
                        game_state.resolve_loop_protocol(false);
                        return Ok(());
                    }
                    _ => return Err("Invalid Rule 12.1 protocol choice".to_string()),
                }
            }
        }
        let choice = game_state
            .ability_queue
            .take_waiting_choice()
            .ok_or("No pending choice to resume")?;

        // Robustness (P3): a NON-skippable prompt must never receive an
        // empty answer. Previously such answers fell through to handlers
        // that silently no-opped (e.g. position|destination resolving to
        // "Unknown source position"), dropping cards without any error.
        {
            let empty_answer =
                card_id.is_none() && card_indices.as_deref().is_none_or(|v| v.is_empty());
            // Legacy fail-open: the four mandatory variants carry no
            // `allow_skip` field, so empty answers are treated as skippable to
            // preserve the default-0 decline idiom (121 tests depend on it).
            // `choice.allow_skip()` is the exhaustive type-level verdict.
            let skippable = match &choice {
                crate::ability::types::Choice::SelectCard { allow_skip, .. }
                | crate::ability::types::Choice::SelectTarget { allow_skip, .. }
                | crate::ability::types::Choice::SelectPosition { allow_skip, .. } => *allow_skip,
                _ => true,
            };
            // D41 visibility-only: SelectHeartColor/Type,
            // SelectAutoAbility and SelectLiveSuccess carry no
            // allow_skip field (always mandatory), yet empty answers
            // reach them as the decline idiom (test drain helpers and
            // legacy callers). Failing closed here was attempted in
            // D41 and broke 121 tests — the empty-answer/default-0
            // handling is load-bearing legacy. Warn so the path stays
            // visible instead of silent.
            // `skippable` above stays fail-open for legacy callers; the type's
            // own exhaustive verdict names the mandatory prompts explicitly.
            if empty_answer && !choice.allow_skip() {
                log::warn!(
                    "[CHOICE] empty answer to mandatory prompt — legacy decline/default handling applies"
                );
            }
            if empty_answer && !skippable {
                let kind = match &choice {
                    crate::ability::types::Choice::SelectCard { .. } => "SelectCard",
                    crate::ability::types::Choice::SelectTarget { .. } => "SelectTarget",
                    crate::ability::types::Choice::SelectPosition { .. } => "SelectPosition",
                    crate::ability::types::Choice::SelectHeartColor { .. } => "SelectHeartColor",
                    crate::ability::types::Choice::SelectHeartType { .. } => "SelectHeartType",
                    crate::ability::types::Choice::SelectAutoAbility { .. } => "SelectAutoAbility",
                    crate::ability::types::Choice::SelectLiveSuccess { .. } => "SelectLiveSuccess",
                };
                if matches!(choice, crate::ability::types::Choice::SelectCard { .. }) {
                    game_state.ability_queue.restore_waiting_choice(choice);
                    let offered = crate::game_setup::generate_possible_actions(game_state);
                    let has_selectable = offered.iter().any(|a| {
                        a.action_type == crate::game_setup::ActionType::ChoiceSelect
                            && a.parameters.as_ref().and_then(|p| p.disabled) != Some(true)
                            && a.parameters
                                .as_ref()
                                .and_then(|p| p.card_indices.as_deref())
                                .is_some_and(|v| !v.is_empty())
                    });
                    let choice = game_state
                        .ability_queue
                        .take_waiting_choice()
                        .ok_or("No pending choice to resume")?;
                    if !has_selectable {
                        log::debug!(
                            "[CHOICE] empty non-skippable SelectCard with no eligible cards — auto-skip (was: {kind})"
                        );
                        return Self::resume_queue_with_choice(
                            game_state,
                            choice,
                            crate::ability::types::ChoiceResult::Skip,
                        );
                    }
                    game_state.ability_queue.restore_waiting_choice(choice);
                } else {
                    game_state.ability_queue.restore_waiting_choice(choice);
                }
                return Err(format!(
                    "non-skippable {kind} prompt requires a selection - empty answer rejected",
                ));
            }
        }

        // Record a structured `choice_resolved` entry: what was offered vs chosen.
        // Skipped under `headless`  Ethe label computation itself allocates.
        #[cfg(not(feature = "headless"))]
        if crate::core::runtime_flags::logging_enabled() {
            game_state.push_choice_resolved(
                &choice,
                Self::profile_chosen_labels(game_state, &choice, card_id, card_indices.as_deref()),
                Self::profile_choice_is_skip(&choice, card_id, card_indices.as_deref()),
            );
        }
        #[cfg(feature = "headless")]
        {
            let _ = (&choice, &card_id, &card_indices);
        }

        // Handle non-ability choices early (live success, etc.)
        if matches!(
            choice,
            crate::ability::types::Choice::SelectLiveSuccess { .. }
        ) {
            let result = Self::build_choice_result(&choice, card_id, card_indices.clone(), None)?;
            if let crate::ability::types::ChoiceResult::LiveSuccessSelected { card_index } = &result
            {
                let player_id = match &choice {
                    crate::ability::types::Choice::SelectLiveSuccess { player_id, .. } => {
                        player_id.clone()
                    }
                    _ => return Err("Wrong choice type".to_string()),
                };
                let moved = super::TurnEngine::handle_live_success_choice(
                    game_state,
                    *card_index,
                    &player_id,
                )?;
                game_state.ability_queue.complete_current();
                if !game_state.game_ended {
                    super::TurnEngine::cleanup_and_trigger_post_live_placement_autos(
                        game_state,
                        moved,
                    );
                }
                return Ok(());
            }
        }

        // Handle success zone replacement choices (e.g. 錯覚CROSSROADS)
        if let Some(replaced_card_id) = game_state.pending_success_replacement_card_id.take() {
            let Some(player_id) = game_state.pending_success_replacement_player_id.take() else {
                // Producers set card+player together; a missing player
                // is a flow gap. The pre-D41 default literal "player1"
                // never equalled player1.id ("p1"), silently picking P2.
                log::error!("[SUCCESS_REPLACEMENT] replacement without player — refusing");
                game_state.pending_success_replacement_return_to_hand = false;
                return Err("success replacement without player".to_string());
            };
            let result = Self::build_choice_result(&choice, card_id, card_indices, None)?;
            let filtered_indices = match &choice {
                crate::ability::types::Choice::SelectCard {
                    filtered_indices, ..
                } => filtered_indices.as_ref(),
                _ => None,
            };
            let physical_idx = match &result {
                crate::ability::types::ChoiceResult::CardSelected { indices } => {
                    indices.first().map(|index| {
                        filtered_indices
                            .and_then(|filtered| filtered.get(*index))
                            .copied()
                            .unwrap_or(*index)
                    })
                }
                _ => None,
            };
            // Q301 — a card whose 常時 prints 「このカードを成功ライブカード置き場に
            // 置く場合、代わりに…」 (錯覚CROSSROADS, `conditional_alternative` with a
            // success-zone location condition) was revealed from hand and never
            // belongs in the waitroom: when the alternative is accepted it returns
            // concealed to the hand. Compute this BEFORE borrowing the player mutably.
            let returns_to_hand = game_state.pending_success_replacement_return_to_hand;
            game_state.pending_success_replacement_return_to_hand = false;
            let player = match game_state.try_player_by_id_mut(&player_id) {
                Some(p) => p,
                None => {
                    game_state.pending_success_replacement_return_to_hand = false;
                    return Err(format!(
                        "success replacement for unknown player '{player_id}'"
                    ));
                }
            };
            // Deferred placement: the card that ends up in the success zone is
            // decided below, but `can_place_card_in_zone` needs `&GameState`
            // while `player` is a mutable borrow — so record the id and apply it
            // after the borrow ends. A prohibited card (printed 常時
            // cannot_place / 逃走迷走メビウスループ) goes to the waitroom.
            let mut success_card: Option<i16> = None;
            match result {
                crate::ability::types::ChoiceResult::CardSelected { indices }
                    if !indices.is_empty() =>
                {
                    // Player chose a card from discard  Emove it to success zone,
                    // and put the original card in waitroom.
                    if let Some(selected_idx) = physical_idx {
                        if selected_idx < player.waitroom.cards.len() {
                            let selected_card_id = player.waitroom.remove_at(selected_idx);
                            // Remove the original card from live_card_zone if present
                            player
                                .live_card_zone
                                .cards
                                .retain(|cid| *cid != replaced_card_id);
                            if returns_to_hand {
                                player.hand.add_card(replaced_card_id);
                            } else {
                                player.waitroom.add_card(replaced_card_id);
                            }
                            // Move selected card to success zone (deferred, see
                            // `success_card` above)
                            success_card = Some(selected_card_id);
                        }
                    }
                    // Move any remaining live cards to waitroom
                    while !player.live_card_zone.cards.is_empty() {
                        player
                            .waitroom
                            .add_card(player.live_card_zone.remove_at(0));
                    }
                }
                _ => {
                    // Player declined replacement (Skip or empty indices)  E                    // place original card in success zone normally
                    player
                        .live_card_zone
                        .cards
                        .retain(|cid| *cid != replaced_card_id);
                    success_card = Some(replaced_card_id);
                    while !player.live_card_zone.cards.is_empty() {
                        player
                            .waitroom
                            .add_card(player.live_card_zone.remove_at(0));
                    }
                }
            }
            if let Some(cid) = success_card {
                let placeable = game_state.can_place_card_in_zone(
                    cid,
                    "success_live_card_zone",
                    &player_id,
                );
                let player = if player_id == game_state.player1.id {
                    &mut game_state.player1
                } else {
                    &mut game_state.player2
                };
                if placeable {
                    player.success_live_card_zone.add_card(cid);
                } else {
                    log::debug!(
                        "[SUCCESS_REPLACEMENT] card={} cannot be placed in the success zone — waitroom",
                        cid
                    );
                    player.waitroom.add_card(cid);
                }
            }
            game_state.ability_queue.complete_current();
            return Ok(());
        }

        // Play-time cost reduction choice (play-time cost reduction):
        if let crate::ability::types::Choice::SelectTarget { target, .. } = &choice {
            if target == "play_time_cost_reduction" {
                let accepted = card_id == Some(1); // option "Yes"
                game_state.play_time_cost_reduction_accepted = Some(accepted);
                let play = game_state
                    .play_time_cost_play
                    .clone()
                    .ok_or("No pending play-time cost play to resume")?;
                game_state.ability_queue.complete_current();
                return Self::handle_play_member_to_stage(
                    game_state,
                    Some(play.card_id),
                    play.card_indices
                        .clone()
                        .map(smallvec::SmallVec::from_vec),
                    Some(play.area),
                    play.use_baton_touch,
                );
            }
        }

        // Play-time cost PAYMENT selection — 「…のメンバーを2人ウェイトにする」.
        // The Yes/No above accepts the reduction; this answers *with what*. It
        // must be routed before the generic path, because the play is paused
        // mid-`handle_play_member_to_stage` and has to resume through it.
        if matches!(choice, crate::ability::types::Choice::SelectCard { .. })
            && game_state.play_time_cost_play.is_some()
            && game_state.play_time_cost_reduction_accepted == Some(true)
        {
            // Answer positions are indices INTO `filtered_indices`, which is the
            // same translation the success-replacement path below performs.
            let filtered = match &choice {
                crate::ability::types::Choice::SelectCard {
                    filtered_indices, ..
                } => filtered_indices.as_ref(),
                _ => None,
            };
            let picked: Vec<usize> = card_indices
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|&answer_index| {
                    filtered
                        .and_then(|f| f.get(answer_index).copied())
                        .unwrap_or(answer_index)
                })
                .collect();
            // Every other `SelectCard` prompt accumulates one answer per
            // action and re-prompts for the remainder. This payment path used
            // to require ALL positions in a single action, which neither the
            // bot's action generator nor the UI ever sends: a 「2人」 reduction
            // therefore always failed with "needs more members than were
            // selected" (audit_1D94BE g2 d95-d293). Accumulate like the
            // resolver does and re-arm the prompt for the missing slots.
            let required_this_step = match &choice {
                crate::ability::types::Choice::SelectCard { count, .. } => *count,
                _ => 0,
            };
            let mut accumulated = game_state.play_time_cost_selection.take().unwrap_or_default();
            let before_len = accumulated.len();
            for &idx in &picked {
                if !accumulated.contains(&idx) {
                    accumulated.push(idx);
                }
            }
            let added_this_step = accumulated.len() - before_len;
            if added_this_step < required_this_step {
                let remaining = required_this_step - added_this_step;
                let mut next_choice = choice.clone();
                if let crate::ability::types::Choice::SelectCard {
                    count,
                    description,
                    description_ja,
                    filtered_indices,
                    ..
                } = &mut next_choice
                {
                    *count = remaining;
                    *description = format!("Select {remaining} member(s) to wait as the play cost");
                    *description_ja = Some(format!(
                        "プレイ時コストとしてウェイトにするメンバーを{remaining}人選んでください"
                    ));
                    if let Some(fi) = filtered_indices {
                        fi.retain(|idx| !accumulated.contains(idx));
                    }
                }
                game_state.play_time_cost_selection = Some(accumulated);
                game_state.ability_queue.restore_waiting_choice(next_choice);
                return Ok(());
            }
            let play = game_state
                .play_time_cost_play
                .clone()
                .ok_or("No pending play-time cost play to resume")?;
            game_state.play_time_cost_selection = Some(accumulated);
            game_state.ability_queue.complete_current();
            return Self::handle_play_member_to_stage(
                game_state,
                Some(play.card_id),
                play.card_indices
                    .clone()
                    .map(smallvec::SmallVec::from_vec),
                Some(play.area),
                play.use_baton_touch,
            );
        }

        let choice_card_no = game_state
            .ability_queue
            .current_entry()
            .and_then(|e| e.choice_card_no.clone());
        let result =
            Self::build_choice_result(&choice, card_id, card_indices, choice_card_no.as_ref())?;
        Self::resume_queue_with_choice(game_state, choice, result)
    }

    /// Binary yes/no-style targets (`pay` vs `skip`). ONE table for the
    /// PAY_SKIP / pay_cost_all / primary|alternative arms, which only differ
    /// in labels. Returns `None` for non-binary targets.
    fn binary_target_result(target: &str, card_id: Option<i16>) -> Option<String> {
        const ROWS: &[(&str, &str, &str)] = &[
            (
                crate::ability::types::PAY_SKIP_TARGET,
                "pay_optional_cost",
                "skip_optional_cost",
            ),
            (
                "pay_cost_all:discard_all",
                "pay_cost_all",
                "skip_optional_cost",
            ),
            ("primary|alternative", "alternative", "primary"),
        ];
        ROWS.iter()
            .find(|(t, _, _)| *t == target)
            .map(|(_, one, other)| {
                if card_id == Some(1) {
                    one.to_string()
                } else {
                    other.to_string()
                }
            })
    }

    /// Map an answer (indices channel first, then card id) through an option
    /// list. Shared by the position|destination / area_select /
    /// double_baton_touch / self_or_opponent arms: before this helper each
    /// spelled the same nested lookup, and an indices-channel answer that
    /// fell through became the raw number as destination ("0" matches no
    /// zone — the card was silently dropped).
    fn lookup_option_target(
        options: Option<&Vec<String>>,
        card_id: Option<i16>,
        card_indices: &Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Option<String> {
        let opts = options?;
        if let Some(&idx) = card_indices.as_deref().and_then(|v| v.first()) {
            if idx < opts.len() {
                return Some(opts[idx].clone());
            }
        }
        if let Some(id) = card_id {
            if id >= 0 {
                if let Ok(idx) = usize::try_from(id) {
                    if idx < opts.len() {
                        return Some(opts[idx].clone());
                    }
                }
            }
        }
        None
    }

    /// Bounds-checked option pick. Shared by the
    /// SelectHeartColor / SelectHeartType arms. An answer that does
    /// not name an offered option is an error (the SelectLiveSuccess
    /// contract below) — it used to fall back to options[0] / the
    /// literal "heart00", silently substituting a colour the player
    /// never chose. A MISSING answer still defaults to index 0,
    /// mirroring `answer_index`.
    fn pick_heart_option(options: &[String], card_id: Option<i16>) -> Result<String, String> {
        let idx = card_id.and_then(|id| usize::try_from(id).ok()).unwrap_or(0);
        options.get(idx).cloned().ok_or_else(|| {
            format!(
                "heart option answer {idx} is out of range ({} option(s) offered)",
                options.len()
            )
        })
    }

    /// Answer index, indices channel first, then card id, else 0. Shared by
    /// the SelectLiveSuccess / SelectAutoAbility arms.
    fn answer_index(card_id: Option<i16>, card_indices: &Option<smallvec::SmallVec<[usize; 2]>>) -> usize {
        card_indices
            .as_ref()
            .and_then(|v| v.first().copied())
            .or_else(|| card_id.and_then(|id| usize::try_from(id).ok()))
            .unwrap_or(0)
    }

    // Per-variant result builders (X4 verbatim extraction from
    // `build_choice_result`'s match): one helper per Choice variant
    // so the dispatch below reads as a table. Heart arms stay inline
    // — they are already one-liners over the shared
    // `pick_heart_option`.
    fn build_choice_result_select_card(
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        let indices = card_indices.unwrap_or_else(|| {
            card_id
                .and_then(|id| usize::try_from(id).ok())
                .map(|id| smallvec::smallvec![id])
                .unwrap_or_default()
        });
        Ok(crate::ability::types::ChoiceResult::CardSelected { indices })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_choice_result_select_target(
        target: &str,
        options: Option<&Vec<String>>,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
        choice_card_no: Option<&ChoiceRoute>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        log::debug!(
            "[BCR] SelectTarget target={} card_id={:?} card_indices={:?} options={:?}",
            target,
            card_id,
            card_indices,
            options
        );
        let selected = match target {
            t @ (crate::ability::types::PAY_SKIP_TARGET
            | "pay_cost_all:discard_all"
            | "primary|alternative") => {
                Self::binary_target_result(t, card_id).unwrap_or_default()
            }
            "choice" | "choice_string" | "conditional_optional" => {
                // card_id=None + card_indices absent/empty means skip
                if card_id.is_none() && card_indices.as_deref().is_none_or(|v| v.is_empty())
                {
                    return Ok(crate::ability::types::ChoiceResult::Skip);
                }
                card_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "0".into())
            }
            _ => {
                // For position_change:opponent choices, use card_id as option index
                // to look up the actual option string instead of the raw index.
                if choice_card_no
                    .as_ref()
                    .is_some_and(|route| route.is_position_change_front())
                {
                    if let Some(found) =
                        Self::lookup_option_target(options, card_id, &None)
                    {
                        return Ok(crate::ability::types::ChoiceResult::TargetSelected {
                            target: found,
                        });
                    }
                }
                // For position|destination choices, look up the option text in the
                // options array by index.  The options array contains the actual
                // position names (e.g. "left", "center", "right") that the handler
                // expects, not raw numeric indices.
                // double_baton_touch likewise: its handler parses the option
                // text as an "area1,area2" pair and cannot read numeric ids.
                // self_or_opponent likewise: its options are the two player
                // names, not a zone.
                //
                // Indices channel (select_indices / web UI): map the
                // first index through the option list. Before this arm
                // existed, an indices-channel answer fell through and
                // the raw number became the destination string ("0"),
                // which matches no zone — the card was silently dropped
                // (found by zone_change_gate_test riko_responds_only_to_own_side).
                let target_needs_option_text = matches!(
                    target,
                    "position|destination" | "area_select" | "double_baton_touch" | "self_or_opponent"
                );
                if target_needs_option_text {
                    if let Some(found) =
                        Self::lookup_option_target(options, card_id, &card_indices)
                    {
                        return Ok(crate::ability::types::ChoiceResult::TargetSelected {
                            target: found,
                        });
                    }
                    // An EMPTY answer is a decline. This is deliberately narrower
                    // than "no option was resolved": an out-of-range index
                    // (`card_indices: Some([2])` against `options: ["center"]`) also
                    // fails the lookup, but that is a malformed answer from a caller,
                    // not a player declining, and the existing `None => "0"`
                    // first-option fallback is a separate concern. Conflating them
                    // changed accept-path behaviour, because
                    // formation_change_test::stay_in_place_no_new_move answers its
                    // third prompt with index 2 when only one destination is offered.
                    //
                    // An empty answer can only mean "declined" because a
                    // non-skippable prompt with an empty answer is rejected upstream
                    // ("non-skippable {kind} prompt requires a selection"), and
                    // accepting always names an option.
                    //
                    // Before this, declining フォーメーションチェンジ fell through to
                    // `None => "0".into()` and `handle_position_change_choice` maps
                    // `"0" => "left"` — so declining SELECTED THE LEFT AREA. That is
                    // card-destroying, not cosmetic: the plan was armed, advanced to
                    // the next member, and `finalize_formation_change` dropped every
                    // planned member whose destination was still empty, removing them
                    // from the stage into no zone while `cards_moved_this_turn`
                    // recorded them as moved.
                    //
                    // Routed as `TargetSelected { target: "skip" }` rather than
                    // `ChoiceResult::Skip` on purpose: `handle_position_change_choice`
                    // already has the correct decline branch (clear the formation
                    // plan, drop the pending actions, resume), whereas
                    // `handle_general_skip` does not clear the carried plan. The
                    // other three option-text targets are left alone — their handlers
                    // do not read "skip" (`handle_area_select` falls back to the first
                    // option), so a blanket change would be wrong for them.
                    let declined = card_id.is_none()
                        && card_indices.as_deref().is_none_or(|v| v.is_empty());
                    if target == "position|destination" && declined {
                        return Ok(crate::ability::types::ChoiceResult::TargetSelected {
                            target: "skip".to_string(),
                        });
                    }
                }
                match card_id {
                    Some(-1) => "skip".to_string(),
                    Some(id) => id.to_string(),
                    None => "0".into(),
                }
            }
        };
        Ok(crate::ability::types::ChoiceResult::TargetSelected { target: selected })
    }

    fn build_choice_result_select_position(
        position: &str,
        card_id: Option<i16>,
        card_indices: &Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        // Two answer channels, each with its own encoding:
        // generated ChoicePosition actions carry the GLOBAL
        // slot (0=left, 1=center, 2=right) in card_id; the
        // indices channel is an ORDINAL into the offered
        // positions (`position` csv). Out-of-range on either
        // channel is an error (C2), mirroring SelectLiveSuccess.
        let pos = if let Some(&idx) = card_indices.as_deref().and_then(|v| v.first()) {
            let offered: Vec<&str> = position.split(',').map(|a| a.trim()).collect();
            let area = offered.get(idx).copied().ok_or_else(|| {
                format!(
                    "position answer {idx} is out of range ({} option(s) offered)",
                    offered.len()
                )
            })?;
            // Normalize to the canonical names the generated
            // actions produce (game_setup.rs area mapping);
            // unknown tokens pass through unchanged.
            match area {
                "left" | "left_side" | "左サイドエリア" => "left",
                "center" | "センターエリア" => "center",
                "right" | "right_side" | "右サイドエリア" => "right",
                other => other,
            }
            .to_string()
        } else if let Some(id) = card_id {
            let idx = usize::try_from(id).map_err(|_| {
                format!("position answer {id} is out of range (0=left, 1=center, 2=right)")
            })?;
            ["left", "center", "right"]
                .get(idx)
                .copied()
                .ok_or_else(|| {
                    format!(
                        "position answer {idx} is out of range (0=left, 1=center, 2=right)"
                    )
                })?
                .to_string()
        } else {
            return Err("position answer missing".to_string());
        };
        Ok(crate::ability::types::ChoiceResult::PositionSelected { position: pos })
    }

    fn build_choice_result_select_live_success(
        options: &[crate::ability::types::LiveSuccessOption],
        card_id: Option<i16>,
        card_indices: &Option<smallvec::SmallVec<[usize; 2]>>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        let idx = Self::answer_index(card_id, card_indices);
        // `unwrap_or(0)` here used to mean "if the answer does not name an
        // option, place whatever is at live-zone index 0" — a silent
        // substitution that could hand the success zone a card the player
        // never chose (and, before the picker filtered them, a prohibited
        // one). An answer that does not name an offered option is an error.
        let card_index = options
            .get(idx)
            .map(|o| o.card_index)
            .ok_or_else(|| {
                format!(
                    "live success answer {idx} is out of range ({} option(s) offered)",
                    options.len()
                )
            })?;
        Ok(crate::ability::types::ChoiceResult::LiveSuccessSelected { card_index })
    }

    fn build_choice_result_select_auto_ability(
        options: &[crate::ability::types::AutoAbilityOption],
        card_id: Option<i16>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        // NOTE: card_id only (no indices channel) — preserved as-is.
        // Out-of-range is an error (C2): queue entry 0 need not be
        // one of the offered options, let alone the chosen one.
        let idx = card_id.and_then(|id| usize::try_from(id).ok()).unwrap_or(0);
        let queue_idx = options
            .get(idx)
            .map(|o| o.queue_index)
            .ok_or_else(|| {
                format!(
                    "auto-ability answer {idx} is out of range ({} option(s) offered)",
                    options.len()
                )
            })?;
        Ok(crate::ability::types::ChoiceResult::AutoAbilitySelected {
            queue_index: queue_idx,
        })
    }

    fn build_choice_result(
        choice: &crate::ability::types::Choice,
        card_id: Option<i16>,
        card_indices: Option<smallvec::SmallVec<[usize; 2]>>,
        choice_card_no: Option<&ChoiceRoute>,
    ) -> Result<crate::ability::types::ChoiceResult, String> {
        match choice {
            crate::ability::types::Choice::SelectCard { .. } => {
                Self::build_choice_result_select_card(card_id, card_indices)
            }
            crate::ability::types::Choice::SelectTarget {
                target, options, ..
            } => Self::build_choice_result_select_target(
                target,
                options.as_ref(),
                card_id,
                card_indices,
                choice_card_no,
            ),
            crate::ability::types::Choice::SelectPosition { position, .. } => {
                Self::build_choice_result_select_position(position, card_id, &card_indices)
            }
            crate::ability::types::Choice::SelectHeartColor {
                count: _, options, ..
            } => Ok(crate::ability::types::ChoiceResult::HeartColorSelected {
                colors: vec![Self::pick_heart_option(options, card_id)?],
            }),
            crate::ability::types::Choice::SelectHeartType {
                count: _, options, ..
            } => Ok(crate::ability::types::ChoiceResult::HeartTypeSelected {
                types: vec![Self::pick_heart_option(options, card_id)?],
            }),
            crate::ability::types::Choice::SelectLiveSuccess { options, .. } => {
                Self::build_choice_result_select_live_success(options, card_id, &card_indices)
            }
            crate::ability::types::Choice::SelectAutoAbility { options, .. } => {
                Self::build_choice_result_select_auto_ability(options, card_id)
            }
        }
    }

    /// `entry_player_id.clone().unwrap_or_else(|| "p1")` appears at every
    /// completion site below. ONE fallback for "no entry, assume p1".
    /// Shared completion head (X4): finish the current entry and clear
    /// per-batch tracking. The watcher-processing tails differ per
    /// completion route (skipped / scanned / paid) and stay at their
    /// call sites; `finish_paid_ability` guards completion on
    /// `!has_pending_choice` and does not use this.
    fn finish_entry_and_clear_tracking(game_state: &mut GameState) {
        game_state.ability_queue.complete_current();
        game_state.clear_effect_tracking();
    }

    /// The completing entry's player, resolved fail-closed (C7/X2):
    /// the snapshot id must name a real seat in `game_state`.
    /// `None` (no snapshot, empty dummy id, or unresolvable id) means
    /// completion processing must SKIP its watcher scans — the old
    /// helper substituted "p1", silently firing P1's watchers for a
    /// P2 (or dummy-entry) completion and vice versa. Returns the
    /// canonical stored id (owned; `PlayerId` clone is an Arc bump).
    fn entry_player(
        game_state: &GameState,
        entry_player_id: &Option<crate::core::player::PlayerId>,
    ) -> Option<crate::core::player::PlayerId> {
        let raw = entry_player_id.as_deref()?;
        if raw.is_empty() {
            return None;
        }
        game_state.try_player_by_id(raw).map(|p| p.id.clone())
    }

    /// AutoAbility-choice fast path of `resume_queue_with_choice`: promote
    /// the chosen entry and run it, then drain stale same-player entries.
    /// Returns `Ok(true)` when this path handled the answer.
    fn resume_auto_ability_choice(
        game_state: &mut GameState,
        choice: &crate::ability::types::Choice,
        result: &crate::ability::types::ChoiceResult,
    ) -> Result<bool, String> {
        if let crate::ability::queue::QueueState::WaitingForAutoAbilityChoice { .. } =
            game_state.ability_queue.get_state()
        {
            if let crate::ability::types::ChoiceResult::AutoAbilitySelected { queue_index } = result
            {
                let queue_index = *queue_index;
                let player_id = if let crate::ability::types::Choice::SelectAutoAbility {
                    ref player_id,
                    ..
                } = choice
                {
                    player_id.clone()
                } else {
                    String::new()
                };
                game_state.ability_queue.resume_with_choice();
                // Set depth-first cutoff BEFORE resolution so entries queued by
                // process_current_ability (each_time watchers) are excluded from
                // the stale-entries pool when process_player_abilities re-enters.
                let cutoff = game_state.ability_queue.len();
                game_state.depth_first_cutoff = Some(u16::try_from(cutoff).unwrap());
                game_state.ability_queue.promote_entry_by_abs(queue_index);
                if game_state.ability_queue.start_next() {
                    let saved_moved_typed = game_state.recently_moved_typed.take();
                    let saved_from_zone = game_state.recently_moved_from_zone.take();
                    // `recently_state_changed` is deliberately NOT cleared here.
                    // Movement batches are carried on their queue entry
                    // (`trigger_moved_cards`), so hiding the global one is free —
                    // but state-change entries carry nothing, and the entries this
                    // path resolves were created FROM this batch
                    // (「メンバーがウェイト状態になるたび、ブレードを得る」): clearing before
                    // resolution made every one of them re-evaluate against an
                    // empty record and drop. The normal path clears it after
                    // processing (abilities.rs process_current_ability).
                    game_state.process_current_ability();
                    if game_state.recently_moved_typed.is_none() {
                        game_state.recently_moved_typed = saved_moved_typed;
                        game_state.recently_moved_from_zone = saved_from_zone;
                    }
                }
                // If the ability completed without pausing, drain newly-queued
                // entries (each_time watchers) immediately. If it paused (e.g.,
                // sequential effect sub-choice), the cutoff carries forward to
                // the next process_player_abilities entry.
                if !game_state.has_pending_choice() && game_state.ability_queue.is_idle() {
                    Self::drain_stale_auto_entries(game_state, cutoff, &player_id);
                }
                if !game_state.has_pending_choice() && !player_id.is_empty() {
                    game_state.process_pending_auto_abilities(&player_id);
                }
                return Ok(true);
            }
            return Err("Expected AutoAbilitySelected result".to_string());
        }
        Ok(false)
    }

    /// Drain stale same-player entries queued past `cutoff` (each_time
    /// watchers), stopping at the first pending choice or after 50 rounds.
    fn drain_stale_auto_entries(game_state: &mut GameState, cutoff: usize, pid: &str) {
        let mut drain_iters = 0;
        while !game_state.has_pending_choice() && game_state.ability_queue.is_idle() {
            drain_iters += 1;
            if drain_iters > 50 {
                break;
            }
            let new_idx = (cutoff..game_state.ability_queue.len()).find(|&i| {
                game_state.ability_queue.is_entry_available(i)
                    && game_state
                        .ability_queue
                        .entry_player_id(i)
                        .is_some_and(|id| id == pid)
            });
            match new_idx {
                Some(idx) => {
                    game_state.ability_queue.set_current_entry(idx);
                    if !game_state.ability_queue.start_next() {
                        break;
                    }
                    game_state.process_current_ability();
                    if game_state.has_pending_choice() {
                        break;
                    }
                }
                None => break,
            }
        }
    }

    /// Take the persistent resolver off the queue entry. Fails when the
    /// entry carries none (cannot resume an answer without resolver state).
    fn take_queue_resolver(
        game_state: &mut GameState,
    ) -> Result<Box<crate::ability::resolver::AbilityResolver>, String> {
        match game_state.ability_queue.take_resolver() {
            Some(mut r) => {
                // Only log a take that actually carried a take. Resuming with
                // nothing moved and nothing selected is the common path and
                // printed an all-empty line ~1.9k times per suite, burying the
                // ~600 resumes that had state worth inspecting.
                if !r.selection.moved_cards.is_empty() || !r.selection.cards.is_empty() {
                    log::debug!(
                        "[RWC] took resolver: moved_cards={:?} selected={:?}",
                        r.selection.moved_cards,
                        r.selection.cards
                    );
                }
                r.in_flight.sub_choice_created = false;
                Ok(r)
            }
            None => {
                // A paused prompt must always find its resolver on the CURRENT
                // entry. When it does not, dump the whole queue: the useful
                // question is whether the resolver is on a DIFFERENT entry
                // (index drift) or nowhere at all (dropped during re-entry).
                // ERROR level, not debug: in a normal arena run debug is off,
                // exactly when this dump is needed.
                let len = game_state.ability_queue.len();
                let dump = game_state.ability_queue.dump_state();
                log::error!("[RESOLVER_MISSING] len={} queue={}", len, dump);
                Err(format!(
                    "No resolver found on queue entry (len={}) - queue dump in the error log",
                    len
                ))
            }
        }
    }

    /// G1/G3: does a pending sub-choice target the opponent? ONE predicate
    /// for the SelectCard (target_player_id + spawn context) and
    /// SelectPosition (MoveCardsPosition context) shapes.
    fn sub_choice_targets_opponent(
        resolver: &crate::ability::resolver::AbilityResolver,
        sub_choice: &crate::ability::types::Choice,
    ) -> bool {
        let targets = match sub_choice {
            crate::ability::types::Choice::SelectCard {
                target_player_id: Some(tpid),
                ..
            } if tpid == "opponent"
                && resolver.in_flight.spawn_context.target.as_deref() == Some("opponent") =>
            {
                true
            }
            crate::ability::types::Choice::SelectPosition { .. }
                if matches!(
                    resolver.in_flight.execution_context,
                    crate::ability::types::ExecutionContext::MoveCardsPosition { ref target, .. }
                    if target == "opponent"
                ) =>
            {
                true
            }
            crate::ability::types::Choice::SelectTarget { target, .. }
                if target == "position|destination"
                    && resolver.in_flight.spawn_context.target.as_deref() == Some("opponent") =>
            {
                true
            }
            _ => false,
        };
        log::debug!(
            "[RWC_G1] tpid_opp={} spawn={:?} choice={:?}",
            targets,
            resolver.in_flight.spawn_context.target,
            sub_choice
        );
        targets
    }

    /// Route the paused choice to the right player: opponent choices go to
    /// the opponent (via the canonical `opponent_id`, not a p1/p2 literal),
    /// self-targeted SelectCards reset to the activator.
    fn route_sub_choice_player(
        game_state: &mut GameState,
        sub_choice: &crate::ability::types::Choice,
        targets_opponent: bool,
    ) {
        let current_pid = game_state
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone());
        let Some(current) = current_pid else {
            return;
        };
        let route = game_state
            .ability_queue
            .current_entry()
            .and_then(|entry| entry.choice_card_no.as_ref());
        let self_position_route = route.is_some_and(|r| r.is_position_change_self());
        let self_targeted = matches!(sub_choice, crate::ability::types::Choice::SelectCard { target_player_id: Some(tpid), .. } if tpid == "self")
            || self_position_route;
        log::debug!(
            "[RWC_G1_ROUTE] route={:?} self_targeted={} targets_opponent={}",
            route.map(|r| r.to_string()),
            self_targeted,
            targets_opponent
        );
        if targets_opponent {
            // Fail-closed: never set `choice_player_id` from an
            // unresolvable activator id (the legacy `opponent_id`
            // silently substituted player1): error-log and leave
            // `choice_player_id` untouched so the choice cannot be
            // routed to the wrong player.
            match game_state.try_opponent_id(&current) {
                Some(opponent_id) => {
                    log::debug!("[RWC_G1] SET choice_player_id={}", opponent_id);
                    if let Some(entry) = game_state.ability_queue.current_entry_mut() {
                        entry.choice_player_id = Some(opponent_id);
                    }
                }
                None => {
                    log::error!(
                        "[RWC_G1] unresolvable activator '{}' — refusing to set opponent choice_player_id (wrong-player guard)",
                        current
                    );
                }
            }
        } else if self_targeted {
            log::debug!("[RWC_G1] RESET choice_player_id to activator={}", current);
            if let Some(entry) = game_state.ability_queue.current_entry_mut() {
                entry.choice_player_id = Some(current);
            }
        }
    }

    /// Skipped-optional / stranded-sequential completion: finish the entry,
    /// clear tracking, and resume pending autos for the completing player.
    fn complete_skipped_ability(
        game_state: &mut GameState,
        common: &CompletionCommon,
        reason: SkipReason,
    ) {
        log::debug!("[RWC] completing skipped ability reason={:?}", reason);
        Self::finish_entry_and_clear_tracking(game_state);
        game_state.set_just_completed(common.just_completed_key);
        match Self::entry_player(game_state, &common.entry_player_id) {
            Some(player_id) => game_state.process_pending_auto_abilities(&player_id),
            None => log::error!(
                "[RWC] completing entry has no resolvable player (snapshot={:?}) — skipping pending-auto processing (wrong-player guard)",
                common.entry_player_id
            ),
        }
        game_state.just_completed_ability_key = None;
        Self::clear_tracking_preserving_queued_triggers(game_state);
    }

    /// Post-completion tracking cleanup. A paused queue (ordering prompt)
    /// means entries created from the state-change record are still waiting
    /// to resolve against it, so the record has to outlive this call.
    fn clear_tracking_preserving_queued_triggers(game_state: &mut GameState) {
        if game_state.has_pending_choice() {
            game_state.clear_movement_tracking_keep_state_changes();
        } else {
            game_state.clear_movement_tracking();
        }
    }

    /// Reprocess path: the ability is still executing, so restore the saved
    /// activating card, store the resolver back, and re-enter processing.
    fn reprocess_ability(
        game_state: &mut GameState,
        resolver: Box<crate::ability::resolver::AbilityResolver>,
        common: &CompletionCommon,
        activating_card: Option<i16>,
        activating_ability_index: Option<usize>,
    ) {
        // Restore activating_card — the ability is still executing.
        game_state.activating_card = activating_card;
        game_state.activating_ability_index = activating_ability_index;
        log::debug!("[RWC] continuation=Reprocess: storing resolver and calling PCA");
        game_state.ability_queue.set_resolver(resolver);
        game_state.process_current_ability();
        if game_state.has_pending_choice() {
            // Fail-closed (C7/X2): no current entry / unresolvable id
            // skips completed-key processing instead of defaulting to P1.
            let current_pid = game_state
                .ability_queue
                .current_entry()
                .map(|e| e.player_id.clone());
            match Self::entry_player(game_state, &current_pid) {
                Some(player_id) => {
                    game_state.process_with_completed_key(common.just_completed_key, &player_id)
                }
                None => log::error!(
                    "[RWC] reprocess: current entry has no resolvable player (snapshot={current_pid:?}) — skipping completed-key processing (wrong-player guard)"
                ),
            }
        } else {
            // Effect completed without sub-choice — process any newly
            // enqueued watcher abilities (e.g. each_time triggers).
            match Self::entry_player(game_state, &common.entry_player_id) {
                Some(player_id) => {
                    game_state.process_with_completed_key(common.just_completed_key, &player_id)
                }
                None => log::error!(
                    "[RWC] completing entry has no resolvable player (snapshot={:?}) — skipping completed-key processing (wrong-player guard)",
                    common.entry_player_id
                ),
            }
        }
    }

    /// Shared completion tail: finish the entry, fire movement/event-based
    /// triggers (event bus scan), and resume. Used by `FinishPaid` and `CompleteIdle`.
    fn complete_and_scan(game_state: &mut GameState, common: &CompletionCommon) {
        Self::finish_entry_and_clear_tracking(game_state);
        // Fail-closed (C7/X2): an unresolvable completing player skips
        // BOTH watcher scans below (logged) instead of firing P1's.
        let player_id = Self::entry_player(game_state, &common.entry_player_id);
        if player_id.is_none() {
            log::error!(
                "[RWC] completing entry has no resolvable player (snapshot={:?}) — skipping post-completion watcher scans (wrong-player guard)",
                common.entry_player_id
            );
        }
        // Post-resolution event-bus scan for movement/event triggers.
        // Mirrors process_current_ability's post-resolution scan, which is
        // NOT called when a resolver completes via this path.
        // Must run AFTER complete_current() to match process_current_ability ordering.
        if let Some(player_id) = &player_id {
            if game_state.recently_moved_cards().is_some()
                || game_state.last_energy_placed_by_effect()
                || !game_state.recently_appeared_cards.is_empty()
                || !game_state.pending_events.is_empty()
            {
                // Inline for batches of <= 4 cards, so no allocation in the common case.
                let moved = game_state.recently_moved_cards().unwrap_or_default();
                game_state.set_just_completed(common.just_completed_key);
                game_state.trigger_auto_abilities_for_player_with_event(player_id, &moved);
                game_state.just_completed_ability_key = None;
            }
            game_state.process_with_completed_key(common.just_completed_key, player_id);
        }
        Self::clear_tracking_preserving_queued_triggers(game_state);
    }

    /// Paid-finish path: record use-limit, fire post-resolution each_time
    /// triggers, then complete (unless a sub-choice is pending).
    /// Returns true when the caller must return early.
    fn finish_paid_ability(
        game_state: &mut GameState,
        common: &CompletionCommon,
        trigger: Option<crate::game_state::AbilityTrigger>,
        card_id: Option<i16>,
        optional_cost_result: Option<bool>,
        is_optional_cost_route: bool,
        skipped_optional_position: bool,
    ) -> bool {
        // Only a skip that leaves the ability as a no-op should spare the
        // turn limit: a declined OptionalCost, or a skipped optional
        // `position|destination` placement (QA Q252, card stays put).
        // Other effect-level skips still resolve a real effect — e.g. 津島善子
        // pb1-006 grants blade when the opponent declines the discard — and
        // treating those as no-ops let a ターン1回 ability fire repeatedly.
        let noop_optional_skip = optional_cost_result == Some(false)
            && (is_optional_cost_route || skipped_optional_position);
        log::debug!(
            "[FINISH_PAID] card={:?} opt_result={:?} opt_cost_route={} skipped_optional_position={} noop_optional_skip={}",
            card_id,
            optional_cost_result,
            is_optional_cost_route,
            skipped_optional_position,
            noop_optional_skip
        );
        // Record use_limit when ability completes (cost+effect both resolved).
        if !noop_optional_skip {
            if let Some(entry) = game_state.ability_queue.current_entry() {
                if let Some(cid) = entry.card_id {
                    let turn = game_state.turn_number;
                    let key = (cid, entry.ability_index, turn);
                    game_state.record_ability_use(key);
                }
            }
        }
        // Post-resolution each_time for LiveStart/LiveSuccess
        // (fail-closed on the completing player, C7/X2).
        if !noop_optional_skip {
            match Self::entry_player(game_state, &common.entry_player_id) {
                Some(pid) => {
                    if let Some(crate::game_state::AbilityTrigger::LiveStart) = trigger {
                        if let Some(cid) = card_id {
                            game_state.trigger_each_time_for_member(
                                &pid,
                                crate::triggers::LIVE_START,
                                cid,
                            );
                        }
                    } else if let Some(crate::game_state::AbilityTrigger::LiveSuccess) = trigger {
                        if let Some(cid) = card_id {
                            game_state.trigger_each_time_for_member(
                                &pid,
                                crate::triggers::LIVE_SUCCESS,
                                cid,
                            );
                        }
                    }
                }
                None => log::error!(
                    "[FINISH_PAID] completing entry has no resolvable player (snapshot={:?}) — skipping each_time triggers (wrong-player guard)",
                    common.entry_player_id
                ),
            }
        }
        // Don't complete if a pending choice (e.g. SelectPosition) was
        // created by the current effect — it would be orphaned.
        if game_state.has_pending_choice() {
            log::debug!("[RWC] skipping complete_current — pending choice exists");
            return true;
        }
        Self::complete_and_scan(game_state, common);
        false
    }

    fn resume_queue_with_choice(
        game_state: &mut GameState,
        choice: crate::ability::types::Choice,
        result: crate::ability::types::ChoiceResult,
    ) -> Result<(), String> {
        if Self::resume_auto_ability_choice(game_state, &choice, &result)? {
            if !game_state.has_pending_choice() {
                if let Some(is_first) = game_state.pending_performance.as_ref().map(|p| p.is_first)
                {
                    Self::execute_performance_phase(game_state, is_first);
                }
            }
            return Ok(());
        }

        game_state.ability_queue.resume_with_choice();
        let had_pending_sequential = game_state.ability_queue.has_pending_actions();

        // QA Q252: a skipped optional `position|destination` choice is a real
        // no-op (the card stays where it was) and must leave the turn limit
        // unconsumed. Compute the signal *before* moving `choice` into the
        // resolver; `ChoiceContinuation::capture` combines it with the entry's
        // `optional_cost_result == Some(false)` after the answer is processed.
        // Other optional-effect skips (e.g. 津島善子 pb1-006's opponent discard)
        // still resolve a real effect and must consume the limit.
        let answered_optional_position_choice = matches!(
            choice,
            crate::ability::types::Choice::SelectTarget { ref target, .. }
                if target == "position|destination"
        ) && game_state
            .ability_queue
            .current_entry()
            .and_then(|e| e.ability.effect.as_ref())
            .is_some_and(|e| e.optional.unwrap_or(false));

        // Take the persistent resolver from the queue entry
        let mut resolver = Self::take_queue_resolver(game_state)?;
        resolver.awaiting.choice = Some(choice);
        let res = resolver.provide_choice_result(game_state, result);

        if let Err(e) = res {
            log::debug!("[RWC_ERROR] provide_choice_result failed: {}", e);
            game_state.ability_queue.complete_current();
            return Err(e);
        }

        // If inner processing (e.g. depth-first trigger scan) created a
        // pending choice on the game-state level (a different queue entry),
        // don't touch it  Ereturn immediately.
        if game_state.has_pending_choice() {
            log::debug!("[RWC] inner processing created pending choice  Ereturning early");
            return Ok(());
        }

        log::debug!(
            "[RWC] after provide: pending_choice={:?} moved_cards={:?} selected={:?}",
            resolver.awaiting.choice.is_some(),
            resolver.selection.moved_cards,
            resolver.selection.cards
        );

        if resolver.awaiting.choice.is_some() {
            // Sub-choice created — store resolver back on entry and pause queue.
            // Route from the staged choice, let `store_pending_choice` record it
            // (its last read of `awaiting.choice`), then MOVE it into the queue.
            // The old `.clone().unwrap()` deep-copied a prompt that owns several
            // description strings, an options vector and resolved card lists on
            // every sub-choice pause, and `QueueState` is the presented prompt's
            // single owner once the queue is paused.
            let targets_opponent = resolver
                .awaiting
                .choice
                .as_ref()
                .is_some_and(|sub_choice| Self::sub_choice_targets_opponent(&resolver, sub_choice));
            if let Some(sub_choice) = resolver.awaiting.choice.as_ref() {
                Self::route_sub_choice_player(game_state, sub_choice, targets_opponent);
            }
            resolver.store_pending_choice(game_state);
            let sub_choice = resolver
                .awaiting
                .choice
                .take()
                .expect("sub-choice vanished while pausing the queue");
            game_state.ability_queue.set_resolver(resolver);
            game_state.ability_queue.pause_for_choice(sub_choice);
        } else {
            // No more choices — dispatch on the typed continuation.
            match ChoiceContinuation::capture(
                game_state,
                had_pending_sequential,
                answered_optional_position_choice,
            ) {
                ChoiceContinuation::CompleteSkipped { common, reason } => {
                    Self::complete_skipped_ability(game_state, &common, reason);
                }
                ChoiceContinuation::Reprocess {
                    common,
                    activating_card,
                    activating_ability_index,
                } => {
                    Self::reprocess_ability(
                        game_state,
                        resolver,
                        &common,
                        activating_card,
                        activating_ability_index,
                    );
                }
                ChoiceContinuation::FinishPaid {
                    common,
                    trigger,
                    card_id,
                    optional_cost_result,
                    is_optional_cost_route,
                    skipped_optional_position,
                } => {
                    if Self::finish_paid_ability(
                        game_state,
                        &common,
                        trigger,
                        card_id,
                        optional_cost_result,
                        is_optional_cost_route,
                        skipped_optional_position,
                    ) {
                        return Ok(());
                    }
                }
                ChoiceContinuation::CompleteIdle { common } => {
                    Self::complete_and_scan(game_state, &common);
                }
            }
        }
        if !game_state.has_pending_choice() {
            if let Some(is_first) = game_state.pending_performance.as_ref().map(|p| p.is_first) {
                Self::execute_performance_phase(game_state, is_first);
            }
        }
        Ok(())
    }

    pub fn check_timing(game_state: &mut GameState) {
        let _trace_guard = crate::core::runtime_flags::trace_direct_scan_enter(
            game_state,
            "check_timing",
            None,
        );
        let _action_guard = crate::core::runtime_flags::EngineActionGuard::enter();
        #[cfg(not(feature = "no_std"))]
        let _t = crate::timer::Timer::start("check_timing");
        #[cfg(feature = "alloc_tracker")]
        let _alloc_trace = crate::alloc_counter::maybe_arm("check_timing");
        // These five repair steps are NOT a rarely-taken safety net, which is worth
        // recording because it killed a family of plausible optimisations.
        //
        // `ab_flag("repair_steps")` skipping all five was measured behind an in-process
        // interleaved A/B expecting `identical_games=true` (on a legal board none of them
        // should move a card). It came back VOID at 168,347 actions against 141,807 — the
        // game changes by 16%, so they fire constantly under random-policy play. The suite
        // agrees in kind if not in scale: with them off, 5 tests fail.
        //
        // So `check_invalid_energy_cards`, `check_invalid_live_cards` and
        // `check_orphaned_under_cards` do real work on most calls, and the empty-input
        // short-circuits that measured well on paper — a `SmallVec` here, an empty-queue
        // skip there — have nothing to skip. The type bitset landed on this path is worth
        // its ~0.5% precisely BECAUSE the path is hot.
        Self::check_duplicate_members(&mut game_state.player1, &game_state.card_database);
        Self::check_duplicate_members(&mut game_state.player2, &game_state.card_database);
        tdbg!("CHECK_TIMING:0");
        if game_state.player1.is_first_attacker {
            game_state.player1.refresh(&game_state.card_database);
            game_state.player2.refresh(&game_state.card_database);
        } else {
            game_state.player2.refresh(&game_state.card_database);
            game_state.player1.refresh(&game_state.card_database);
        }
        tdbg!("CHECK_TIMING:1 refresh OK");
        tdbg!("CHECK_TIMING:3 refresh done");
        {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("check_timing::check_victory_condition");
            Self::check_victory_condition(game_state);
        }
        if game_state.game_ended {
            return;
        }
        tdbg!("CHECK_TIMING:4 victory OK");
        {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("check_timing::check_invalid_live_cards");
            // ver.1.09 rule 10.5.1: 「メインフェイズ、ライブフェイズ以外の間に」
            // — illegal-card rule processing is now explicitly excluded from the
            // main and live phases. During the live phase 8.3.4 is the authority
            // (and `evict_non_live_from_live_slot` is called directly from
            // `turn::phases` BEFORE ライブ開始時 abilities, per Q213), so running
            // this repair step there would remove a card that an in-flight effect
            // legitimately placed. Keep the guard here rather than inside
            // `check_invalid_live_cards` so that the direct Q213 caller is unaffected.
            let in_main_or_live = matches!(
                game_state.current_turn_phase,
                crate::game_state::TurnPhase::Live
            ) || game_state.current_phase == Phase::Main;
            if in_main_or_live {
                log::debug!(
                    "[RULE_1051] skipping 10.5.1 cleanup in {:?}/{:?}",
                    game_state.current_turn_phase,
                    game_state.current_phase
                );
            } else {
                Self::check_invalid_live_cards(game_state, true);
                Self::check_invalid_live_cards(game_state, false);
            }
        }
        tdbg!("CHECK_TIMING:5 invalid live p1 OK");
        Self::check_invalid_energy_cards(&mut game_state.player1, &game_state.card_database);
        Self::check_invalid_energy_cards(&mut game_state.player2, &game_state.card_database);
        tdbg!("CHECK_TIMING:7 invalid energy OK");
        Self::check_orphaned_under_cards(&mut game_state.player1, &game_state.card_database);
        Self::check_orphaned_under_cards(&mut game_state.player2, &game_state.card_database);
        tdbg!("CHECK_TIMING:8 orphaned under OK");
        {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("check_timing::recalculate_constants");
            game_state.recalculate_constants();
        }
        tdbg!("CHECK_TIMING:9 recalc_constants OK");
        Self::check_invalid_resolution_zone(game_state);
        tdbg!("CHECK_TIMING:10 invalid resolution OK");
        tdbg!("CHECK_TIMING:11 perm_loop OK");
        // NOTE: check_victory_condition already ran above; the steps between
        // (invalid-card cleanup, recalculate_constants, resolution-zone check,
        // permanent-loop detection) cannot add success-zone cards, so a second
        // pass would be a no-op.
        let active_player_id = game_state.active_player().id.clone();
        {
            #[cfg(not(feature = "no_std"))]
            let _t = crate::timer::Timer::start("check_timing::process_pending_auto_abilities");
            game_state.process_pending_auto_abilities(&active_player_id);
        }
        tdbg!("CHECK_TIMING:13 auto_abilities OK");
    }

    pub fn check_victory_condition(game_state: &mut GameState) {
        let p1_success_count = game_state.player1.success_live_card_zone.cards.len();
        let p2_success_count = game_state.player2.success_live_card_zone.cards.len();

        // Q54: If 3+ cards end up in success zone simultaneously, game is a draw.
        // Q49: Turn order stays same if no player won. Q50: Same if both placed.
        // Q51: Turn order swaps to the player who placed (if only one did).
        // Q52: Turn order stays same if both had 2+ already and neither could place.
        // Rule 1.2.1.1: Player wins with 3+ cards when opponent has 2- cards
        // Rule 1.2.1.2: Draw if both players have 3+ cards simultaneously
        if p1_success_count >= crate::constants::VICTORY_CARD_COUNT
            && p2_success_count >= crate::constants::VICTORY_CARD_COUNT
        {
            // Both players have 3+ cards - draw
            game_state.game_result = crate::game_state::GameResult::Draw;
            game_state.game_ended = true;
        } else if p1_success_count >= crate::constants::VICTORY_CARD_COUNT && p2_success_count <= 2
        {
            // Player 1 has 3+ cards, player 2 has 2- cards - player 1 wins
            game_state.game_result = if game_state.player1.is_first_attacker {
                crate::game_state::GameResult::FirstAttackerWins
            } else {
                crate::game_state::GameResult::SecondAttackerWins
            };
            game_state.game_ended = true;
        } else if p2_success_count >= crate::constants::VICTORY_CARD_COUNT && p1_success_count <= 2
        {
            // Player 2 has 3+ cards, player 1 has 2- cards - player 2 wins
            game_state.game_result = if game_state.player2.is_first_attacker {
                crate::game_state::GameResult::FirstAttackerWins
            } else {
                crate::game_state::GameResult::SecondAttackerWins
            };
            game_state.game_ended = true;
        }
    }

    // Q88: Players cannot voluntarily discard, retire members, move members,
    // or weigh active cards without an effect or cost.

    /// Rule 10.5.1: Non-live cards in live card zone ↁEmoved to discard.
    /// Also records movement events so turn-level tracking (turn_movements)
    /// captures which cards moved where, enabling "from live_card_zone to
    /// discard" conditions.
    ///
    /// `is_p1` selects the player; the id String is only cloned on the rare
    /// path where a card actually moves (needed for the movement event).
    fn check_invalid_live_cards(game_state: &mut GameState, is_p1: bool) {
        let seat = if is_p1 { 0 } else { 1 };
        if !game_state.seat_player(seat).live_card_zone.face_up {
            return;
        }
        Self::evict_non_live_from_live_slot(game_state, seat);
    }

    /// Rule 10.5.1 / official ruling Q213: every non-live card in a live card zone is
    /// moved out — a member to the 控え室, an energy to the energy deck — and the move is
    /// recorded as a movement event so "from live_card_zone to discard" conditions see it.
    ///
    /// **Split out of `check_invalid_live_cards` for Q213, and that is the whole point.**
    /// The eviction used to be reachable only behind `live_card_zone.face_up`, and
    /// `face_up` is set at the top of `execute_performance_phase` (`turn/phases.rs`) —
    /// which runs *after* `trigger_live_start_abilities`. So an illegally-placed member
    /// was still sitting in the live slot when the ライブ開始時 abilities read it, and a
    /// requirement-reduction gated on 「『蓮ノ空』のライブカード1枚につき」 counted it.
    ///
    /// The ruling is explicit that the card MOVES first:
    /// 「ライブ開始時能力が発動する前にメンバーカードは控え室に移動します。そのため、
    /// メンバーカードでは減りません。」 So the eviction has to happen *before* the
    /// trigger, not merely before the count is read — a filter at the counting site would
    /// produce the right number while leaving the card in a zone it should not be in, and
    /// the ruling says it moves.
    ///
    /// Returns whether anything moved, so a caller can re-derive constants only when the
    /// zone membership actually changed.
    pub(crate) fn evict_non_live_from_live_slot(game_state: &mut GameState, seat: u8) -> bool {
        let invalids: Vec<(usize, i16, bool)> = {
            let player = game_state.seat_player(seat);
            player
                .live_card_zone
                .cards
                .iter()
                .enumerate()
                .filter_map(|(i, &card_id)| {
                    let db = &game_state.card_database;
                    let (is_live, is_energy) =
                        (db.is_live_card(card_id), db.is_energy_card(card_id));
                    if !is_live {
                        Some((i, card_id, is_energy))
                    } else {
                        None
                    }
                })
                .collect()
        };
        #[cfg(not(feature = "no_std"))]
        if variant::env_flag("V15_TRACE_EVICT") {
            eprintln!(
                "[Q213_EVICT] t{} phase={:?} seat={} zone={:?} invalids={:?}",
                game_state.turn_number,
                game_state.current_phase,
                seat,
                game_state.seat_player(seat).live_card_zone.cards,
                invalids.iter().map(|&(_, id, _)| id).collect::<Vec<_>>()
            );
        }
        if invalids.is_empty() {
            log::debug!(
                "[Q213_EVICT] seat={seat} live_zone={:?} — nothing to evict, all live",
                game_state.seat_player(seat).live_card_zone.cards
            );
            return false;
        }
        let player_id = game_state.seat_player(seat).id.clone();
        log::debug!(
            "[Q213_EVICT] seat={seat} player={player_id} evicting {:?} from the live zone \
             before ライブ開始時",
            invalids.iter().map(|&(_, id, _)| id).collect::<Vec<_>>()
        );
        // Live-zone membership changed ↁEconstant outputs may differ.
        let mut moved = Vec::new();
        for &(i, card_id, is_energy) in invalids.iter().rev() {
            let player = game_state.seat_player_mut(seat);
            if i < player.live_card_zone.cards.len() {
                player.live_card_zone.remove_at(i);
                if is_energy {
                    player.energy_deck.add_card(card_id);
                    moved.push((card_id, "energy_deck"));
                } else {
                    player.waitroom.add_card(card_id);
                    moved.push((card_id, "waitroom"));
                }
            }
        }
        for (card_id, dest_zone) in moved {
            game_state.push_movement_event(
                card_id,
                "live_card_zone",
                dest_zone,
                None,
                player_id.as_str(),
                false,
            );
        }
        true
    }

    fn check_duplicate_members(
        player: &mut crate::player::Player,
        card_db: &CardDatabase,
    ) -> usize {
        let mut moved = 0;
        for area in crate::zones::MemberArea::ALL {
            let pending = player.stage.take_pending_duplicate_members(area);
            for (member_id, under_cards) in pending {
                log::debug!(
                    "[DUPLICATE_MEMBER] player={} area={} member={}",
                    player.id,
                    area,
                    member_id
                );
                player.waitroom.add_card(member_id);
                moved += 1;
                for card_id in under_cards {
                    if card_db.is_energy_card(card_id) {
                        player.energy_deck.add_card(card_id);
                    } else {
                        player.waitroom.add_card(card_id);
                    }
                    moved += 1;
                }
            }
        }
        moved
    }

    /// Rule 10.5.2: Non-energy cards in energy zone ↁEmoved to discard.
    fn check_invalid_energy_cards(
        player: &mut crate::player::Player,
        card_db: &CardDatabase,
    ) -> usize {
        // `Vec::new()`, deliberately. This looked like an obvious win — it runs twice per
        // `check_timing`, ~1.1M times per sweep, "so the Vec must be allocating" — and an
        // in-process interleaved A/B put it within noise (+3.0%, +1.0%, and one -14.9%
        // outlier). `Vec::new()` does not allocate until first push, so on a legal energy
        // zone this function allocated nothing to begin with. A `SmallVec` here is
        // unmeasurable and not worth the type.
        let mut invalid_indices: Vec<usize> = Vec::new();
        for (i, card_id) in player.energy_zone.cards.iter().enumerate() {
            // Array index instead of a `cards` hash lookup; see
            // `CardDatabase::energy_ids`. Kept unconditionally and NOT behind
            // `ab_flag`: that reads a process-global `Mutex`, so testing it per card would
            // cost more than the lookup it replaces. The measurement that justified
            // keeping this is recorded on `CardDatabase::live_ids`.
            if !card_db.is_energy_card(*card_id) {
                invalid_indices.push(i);
            }
        }
        let mut moved = 0;
        for &i in invalid_indices.iter().rev() {
            if i < player.energy_zone.cards.len() {
                let card_id = player
                    .energy_zone
                    .remove_at(i)
                    .expect("energy_zone remove_at index in range");
                player.waitroom.add_card(card_id);
                moved += 1;
            }
        }
        moved
    }

    /// Rule 10.5.3-4: Orphaned cards under members.
    /// When a member leaves its area, any member cards under it go to discard (10.5.3)
    /// and any energy cards under it go to energy deck (10.5.4).
    fn check_orphaned_under_cards(
        player: &mut crate::player::Player,
        card_db: &CardDatabase,
    ) -> usize {
        let mut moved = 0;
        for area_idx in 0..3 {
            let top = player.stage.stage[area_idx];
            if top == -1 {
                let under = player.stage.take_under(area_idx);
                for cid in under {
                    if card_db.is_energy_card(cid) {
                        player.energy_deck.add_card(cid);
                    } else {
                        player.waitroom.add_card(cid);
                    }
                    moved += 1;
                }
            }
        }
        moved
    }

    pub(crate) fn check_invalid_resolution_zone(game_state: &mut GameState) {
        let taken_zone = game_state.resolution_zone.take_zone();
        let cards = taken_zone.cards;
        let owners = taken_zone.owners;
        if cards.is_empty() {
            return;
        }
        // Active player is one of the two Player objects by construction.
        let active_seat = if core::ptr::eq(game_state.active_player(), &game_state.player1) {
            0u8
        } else {
            1u8
        };
        for (index, card_id) in cards.into_iter().enumerate() {
            let owner = owners.get(index).copied().unwrap_or(active_seat);
            let player = if owner == 0 {
                &mut game_state.player1
            } else {
                &mut game_state.player2
            };
            let is_energy = game_state.card_database.is_energy_card(card_id);
            log::debug!(
                "[RESOLUTION_CLEANUP] card={} owner={} energy={}",
                card_id,
                owner,
                is_energy
            );
            if is_energy {
                player.energy_deck.add_card(card_id);
            } else {
                player.waitroom.add_card(card_id);
            }
        }
    }
}
