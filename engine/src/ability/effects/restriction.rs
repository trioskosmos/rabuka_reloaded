//! `restriction`, `activation_restriction`, `modify_limit` and
//! `reduce_live_card_set_limit`.
//!
//! 8 of the 936 unique abilities emit `restriction`; the other three are the
//! limit-changing actions that share the mechanism.


use super::super::resolver::AbilityResolver;



use crate::card::{AbilityEffect};

use crate::game_state::GameState;



#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl AbilityResolver {

    pub(crate) fn execute_restriction(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let restriction_type_binding = effect.filter().restriction_type.as_deref();
        let restriction_type = restriction_type_binding;
        let restricted_dest_binding = effect.filter().restricted_destination.as_deref();
        let restricted_destination = restricted_dest_binding
            .or(effect.destination.map(|z| z.as_str()));
        let target = effect.target_name();
        let delayed = effect.filter().delayed.unwrap_or(false);
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: [[log_restriction]]", pp, act_name));
        }
        let restriction = crate::core::types::Prohibition::Restriction {
            kind: restriction_type.unwrap_or("unknown").to_string(),
            destination: restricted_destination.unwrap_or("").to_string(),
        };
        if delayed {
            gs.delayed_prohibition_effects.push(restriction);
        } else {
            gs.prohibition_effects.push(restriction);
        }
        // Handle cannot_activate restrictions — store for checking during Active phase
        //
        // ONE normalized type reaches here: the parser collapses every
        // 「アクティブにならない」 spelling to `cannot_activate`, with `delayed`
        // as the orthogonal 「次のターン」 marker (HS-PR-038 ab#1 and the bp7
        // energy/member wait cards). A standing (non-delayed) effect-emitted
        // `cannot_activate` stays owned by the constants path
        // (game_state/modifiers.rs); routing it into the non-delayed arm here
        // would block EVERY member of the target player instead of the one
        // card. `cannot_activate_by_effect` is the separate effect-only
        // spelling (「効果によってはアクティブにならない」).
        if restriction_type == Some("cannot_activate_by_effect")
            || (delayed && restriction_type == Some("cannot_activate"))
        {
            if delayed {
                // Per-card "next turn only" cannot_active flag.
                // Q280: the restriction's "それらのエネルギーカード" refers to the cards
                // this ability just moved (e.g. energy placed in wait), NOT the card
                // that owns the ability. Key the flag on the recently-moved cards so
                // it survives being later activated/waited by other effects.
                // A preceding change_state member-op step (e.g. "メンバーを2人まで
                // ウェイトにする。そのメンバーは次のターンの…アクティブしない") records
                // its victims in changed_state_members — those take precedence since
                // they were populated most recently by THIS ability's steps and no
                // move-based flow touches that field.
                // Fall back to the activating card for member "次のターンにアクティブしない"
                // restrictions where the target is the ability's own member.
                //
                // 「これによりウェイトにしたメンバーは…」 (PL!HS-bp8-020-L アイシイ)
                // is the third shape: the victims are the members the OPTIONAL
                // COST put to wait, which the cost handler already records in
                // `last_cost_waited_members`. The parser tags the restriction
                // with `anaphora: "cost_waited"`, so it must win over the other
                // two sources — the cost's waits are the only ones this clause
                // can mean, and `changed_state_members` is empty here because
                // the effect itself no longer changes any state.
                let refs_cost_wait = effect.filter().anaphora.as_deref() == Some("cost_waited");
                let cost_waited: Vec<i16> = if refs_cost_wait {
                    gs.last_cost_waited_members.clone()
                } else {
                    Vec::new()
                };
                if !cost_waited.is_empty() {
                    for &cid in cost_waited.iter() {
                        if cid != -1 {
                            gs.mods.add_delayed_cannot_active(cid, 1);
                            log::debug!(
                                "[RESTRICT_DELAYED] keyed on last_cost_waited_members: cid={}",
                                cid
                            );
                        }
                    }
                } else if !self.selection.changed_state_members.is_empty() {
                    for &cid in self.selection.changed_state_members.iter() {
                        if cid != -1 {
                            gs.mods.add_delayed_cannot_active(cid, 1);
                            log::debug!(
                                "[RESTRICT_DELAYED] keyed on changed_state_members: cid={}",
                                cid
                            );
                        }
                    }
                    self.selection.changed_state_members.clear();
                } else if let Some(moved) = gs.recently_moved_cards().as_ref() {
                    for &cid in moved.iter() {
                        if cid != -1 {
                            gs.mods.add_delayed_cannot_active(cid, 1);
                        }
                    }
                } else if let Some(card_id) = gs.activating_card {
                    gs.mods.add_delayed_cannot_active(card_id, 1);
                }
            } else {
                let Some(player) = gs.try_resolve_target_player(target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                let resolved = player.id.to_string();
                if !gs.cannot_activate_members.contains(&resolved) {
                    gs.cannot_activate_members.push(resolved);
                }
            }
        }
        // Handle cannot_live restrictions — store per-player
        if restriction_type == Some("cannot_live") {
            let Some(player) = gs.try_resolve_target_player(target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            let resolved = player.id.clone();
            if !gs.cannot_live_players.contains(&resolved) {
                gs.cannot_live_players.push(resolved);
            }
        }
        // Handle cannot_wait_by_effect — record the protected member cards.
        // "…は相手の効果によってはウェイトしない" — the members matching the
        // restriction's filter (group + blade-limit) on the CONTROLLER'S OWN stage
        // are immune to wait effects from the opponent. The restriction protects
        // the owner's own members ("自分のステージにいる…"), so resolve the owner
        // from the ability controller, not the parsed (often misleading) target.
        if restriction_type == Some("cannot_wait_by_effect") {
            let master = gs.ability_master_id();
            let owner_is_p2 = matches!(
                master,
                Some("player2") | Some("p2")
            );
            let (owner_stage, owner_id): (Vec<i16>, String) = if owner_is_p2 {
                (
                    gs.player2.stage.stage.to_vec(),
                    gs.player2.id.to_string(),
                )
            } else {
                (
                    gs.player1.stage.stage.to_vec(),
                    gs.player1.id.to_string(),
                )
            };
            let card_db = &gs.card_database;
            let groups: Vec<String> = effect.filter().group_names.as_deref()
                .map(|g| g.to_vec())
                .unwrap_or_default();
            let ct = effect.filter().card_type.as_ref().map(|c| c.as_card_str());
            let blade_limit = effect.filter().blade_limit.unwrap_or(u8::MAX);
            let blade_op = effect.filter().blade_limit_operator.map(|o| o.as_str());
            let original_blade = effect.filter().original_value.unwrap_or(false);
            let mut to_protect: Vec<i16> = Vec::new();
            for &cid in &owner_stage {
                if cid == -1 {
                    continue;
                }
                let base_blade = card_db.get_card(cid).map(|c| c.blade).unwrap_or(0);
                if let Some(t) = ct {
                    if !crate::ability::util::card_matches_type(card_db, cid, Some(t)) {
                        continue;
                    }
                }
                if !groups.is_empty()
                    && !groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(card_db, cid, Some(g))
                    })
                {
                    continue;
                }
                // `i32` for the same reason as the limit being compared against
                // it: a negative modifier is a legal blade value here and must
                // survive the addition rather than floor at zero.
                let current_blade = gs.mods.effective_blade_signed(cid, base_blade);
                let blade = if original_blade {
                    i32::from(base_blade)
                } else {
                    current_blade
                };
                log::debug!(
                    "[WAIT_IMMUNITY_FILTER] member={} printed_blade={} current_blade={} limit={} original_value={}",
                    cid,
                    base_blade,
                    current_blade,
                    blade_limit,
                    original_blade
                );
                if crate::ability::util::compare_counts(
                    blade_op,
                    crate::constants::saturate_u8(blade),
                    blade_limit,
                ) {
                    to_protect.push(cid);
                }
            }
            // Store as (member_id, owner_id) so the wait check knows whose member
            // is protected; opponents' wait effects on that member are blocked.
            for cid in to_protect {
                if !gs
                    .wait_immune_members
                    .iter()
                    .any(|(m, _)| *m == cid)
                {
                    gs.wait_immune_members.push((cid, owner_id.clone()));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn execute_activation_restriction(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let target = effect.target_name();
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_activation_restriction:target={}]]",
            pp, act_name, target
        ));
        gs.prohibition_effects
            .push(crate::core::types::Prohibition::ActivationRestriction(
                target.to_string(),
            ));
    }

    pub(crate) fn execute_reduce_live_card_set_limit(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let count: u8 = effect.count_or(1);
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_reduce_live_set_limit:n={}]]",
            pp, act_name, count
        ));
        let Some(player) = gs.try_resolve_target_player_mut("self") else {
            return;
        };
        player.live_card_set_limit_reduction += count;
    }

    pub(crate) fn execute_modify_limit(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let operation = effect.operation_typed_or(crate::card::Operation::Decrease);
        let count: u8 = effect.count_or(0);
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_stage_limit:op={},n={}]]",
            pp, act_name, operation.as_str(), count
        ));
        match operation {
            crate::card::Operation::Decrease => {
                gs.prohibition_effects
                    .push(crate::core::types::Prohibition::LimitDecrease(count));
            }
            crate::card::Operation::Increase => {
                gs.prohibition_effects
                    .push(crate::core::types::Prohibition::LimitIncrease(count));
            }
            other => {
                log::warn!(
                    "[MODIFY_LIMIT] unknown operation '{}' — no-op",
                    other.as_str()
                );
            }
        }
        Ok(())
    }
}