use super::super::debug::AbDebug;
use super::super::enums::{ActionType, ZoneId};
use crate::core::constants::CountCast;
use super::super::resolver::AbilityResolver;
use super::super::types::{Choice, ChoiceRoute};
use crate::ability::util;
use crate::ability::queue::ConditionalChoice;
use crate::card::AbilityEffect;
use crate::game_state::GameState;
use crate::HashMap;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

impl AbilityResolver {
    /// Pay all deferred costs that were stored during sequential_cost handler.
    /// Clears the list after paying. Returns error if any cost cannot be paid.
    pub fn pay_deferred_costs(&mut self, gs: &mut GameState) -> Result<(), String> {
        let costs = self.awaiting.deferred.take_deferred_costs();
        for cost in &costs {
            self.pay_cost(gs, cost)?;
        }
        Ok(())
    }

    /// Drop deferred costs without paying them.
    ///
    /// Rule 9.4.2.2, as the `SequentialCost` arm above already documents: the
    /// binary sub-costs deferred ahead of a choice sub-cost are skipped as a WHOLE
    /// when that choice is declined. Paying them anyway would apply
    /// 「このメンバーをウェイトにし」 on a cost the player refused, so the member
    /// ends up waited for a discard that never happened.
    pub fn discard_deferred_costs(&mut self) {
        self.awaiting.deferred.clear_deferred_costs();
    }

    /// E11: settle deferred binary sub-costs by an EXPLICIT verdict from
    /// the caller (`pay=true` pays, `false` drops them whole per Rule
    /// 9.4.2.2). This is the single settlement implementation: every
    /// cost-choice epilogue passes the verdict it actually observed
    /// (confirmed payment, recorded decline, auto-decline) instead of
    /// re-reading `optional_cost_result` under divergent None defaults
    /// (pay-on-None here vs discard-on-None in the hand-payment finishes).
    /// Resume sites that bypass `finalize_choice` must call this — an
    /// unsettled list otherwise leaks into the next choice/entry, where an
    /// unrelated confirm would pay costs the player never agreed to (or a
    /// later clear would silently drop costs the player DID agree to).
    pub fn settle_deferred_costs(
        &mut self,
        gs: &mut GameState,
        pay: bool,
    ) -> Result<(), String> {
        if pay {
            log::debug!(
                "[COST] settle deferred: paying deferred_costs={}",
                self.awaiting.deferred.deferred_costs_len()
            );
            self.pay_deferred_costs(gs)?;
        } else {
            log::debug!(
                "[COST] settle deferred: verdict=declined discarding deferred_costs={}",
                self.awaiting.deferred.deferred_costs_len()
            );
            self.discard_deferred_costs();
        }
        Ok(())
    }
}

/// Returns true if the given cost type creates a "pay or skip" prompt.
/// Costs without a prompt (pay_energy with fixed count, change_state with
/// self_cost=true) don't require choosing — they just apply a fixed effect.
/// In sequential_cost, prompt-less costs before a choice-based cost are
/// auto-paid without a "pay or skip" prompt.
fn has_skip_prompt(cost: &AbilityEffect) -> bool {
    match cost.action {
        ActionType::PayEnergy => !cost.filter().any_number.unwrap_or(false),
        ActionType::ChangeState => cost.filter().self_cost == Some(true),
        _ => false,
    }
}

/// Cards a `Reveal` cost could legally reveal, shared by pay-time validation
/// and the optional-cost auto-decline check. A `self_cost` reveal names the
/// activating card itself; other reveals filter the source zone by printed
/// card type / cost values / group names.
/// Resolve the player referenced by a cost target ("self" / "opponent"),
/// preferring the owner of `activating_card` when supplied. Offer generation
/// runs before `gs.activating_card` is updated (so `gs.activating_card` may
/// still hold the previous turn's player1 card during player2's Main phase).
fn resolve_cost_player<'a>(
    gs: &'a GameState,
    target: &str,
    activating_card: Option<i16>,
) -> Option<&'a crate::core::player::Player> {
    if let Some(cid) = activating_card {
        if let Some((seat, _)) = gs.locate_card(cid) {
            return match (target, seat) {
                ("self", 1) | ("opponent", 0) => Some(&gs.player2),
                ("self", _) | ("opponent", _) => Some(&gs.player1),
                _ => gs.try_resolve_target_player(target),
            };
        }
    }
    gs.try_resolve_target_player(target)
}

fn reveal_cost_candidates(gs: &GameState, cost: &AbilityEffect) -> Vec<i16> {
    reveal_cost_candidates_for(gs, cost, gs.current_ability_source_card_id())
}

fn reveal_cost_candidates_for(
    gs: &GameState,
    cost: &AbilityEffect,
    activating_card: Option<i16>,
) -> Vec<i16> {
    let source = cost.source_str().unwrap_or(ZoneId::Hand.to_str());
    let target = cost.target.as_deref().unwrap_or("self");
    let card_type = cost.filter().card_type.as_ref().map(|s| s.to_string());
    let self_reveal = cost.filter().self_cost.unwrap_or(false);
    let self_card = activating_card.or_else(|| gs.current_ability_source_card_id());

    let mut card_ids: Vec<i16> = {
        let Some(player) = resolve_cost_player(gs, target, activating_card) else {
            return Vec::new();
        };
        if self_reveal {
            self_card
                .filter(|&cid| player.hand.cards.contains(&cid))
                .into_iter()
                .collect()
        } else {
            let card_db = &gs.card_database;
            match ZoneId::from_str(source) {
                Some(ZoneId::Hand) => player
                    .hand
                    .cards
                    .iter()
                    .filter(|&&id| {
                        util::card_matches_type(card_db, id, card_type.as_deref())
                            && match cost.filter().cost_values.as_ref() {
                                Some(vals) if !vals.is_empty() => card_db
                                    .get_card(id)
                                    .and_then(|c| c.cost.or(c.score))
                                    .is_some_and(|v| vals.contains(&v)),
                                _ => true,
                            }
                            && match cost.filter().group_names.as_deref().as_ref() {
                                Some(groups) if !groups.is_empty() => groups.iter().any(|g| {
                                    util::card_matches_group_str(card_db, id, Some(g.as_str()))
                                }),
                                _ => true,
                            }
                    })
                    .copied()
                    .collect(),
                _ => vec![],
            }
        }
    };
    card_ids.sort();
    card_ids.dedup();
    card_ids
}

/// Auto-decline an optional reveal cost whose source zone has no eligible card.
///
/// A printed 「〜してもよい」 reveal is not payable when the hand contains no
/// matching card. The engine settles that decline immediately (the same way it
/// settles an unaffordable optional energy cost), so the resolver sees
/// `optional_cost_result = Some(false)` and finishes the ability as a clean
/// no-op instead of reporting `No cards to reveal`.
fn auto_decline_optional_reveal(gs: &mut GameState, cost: &AbilityEffect) -> bool {
    if !cost.optional.unwrap_or(false)
        || !matches!(cost.action, ActionType::Reveal)
        || !reveal_cost_candidates(gs, cost).is_empty()
    {
        return false;
    }

    if let Some(entry) = gs.ability_queue.current_entry_mut() {
        entry.mark_cost_paid();
        entry.optional_cost_result = Some(false);
    }
    let pp = gs.player_prefix_id().clone();
    gs.push_rule_log_fmt(format_args!(
        "{}: [[log_cost_skip:reason=no_cards_to_reveal]]",
        pp
    ));
    true
}

#[allow(clippy::too_many_arguments)]
fn get_change_state_candidates(
    gs: &GameState,
    target: &str,
    card_type: Option<&str>,
    group_names: Option<&Vec<String>>,
    exclude_self: bool,
    self_cost: bool,
    check_name: bool,
    state: Option<&str>,
    activating_card: Option<i16>,
) -> Vec<i16> {
    let Some(player) = resolve_cost_player(gs, target, activating_card) else {
        return Vec::new();
    };
    let card_db = &gs.card_database;
    let activating_id = activating_card;

    player
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1)
        .copied()
        .filter(|&id| {
            if self_cost {
                activating_id == Some(id)
            } else {
                !(exclude_self && activating_id == Some(id))
            }
        })
        .filter(|&id| util::card_matches_type(card_db, id, card_type))
        .filter(|&id| match group_names {
            Some(gn) => {
                let group_ok = gn
                    .iter()
                    .any(|g| util::card_matches_group_str(card_db, id, Some(g.as_str())));
                if check_name {
                    group_ok || util::card_matches_characters(card_db, id, Some(gn))
                } else {
                    group_ok
                }
            }
            None => true,
        })
        .filter(|&id| match state {
            Some(s) => gs
                .mods
                .get_orientation_modifier(id)
                .map_or(s == "active", |o| o == s),
            None => true,
        })
        .collect()
}

/// Player-friendly EN description of a move_cards cost's filters.
/// Written once here — previously copy-pasted per choice site.
fn cost_filter_desc_en(cost: &AbilityEffect) -> String {
    let mut parts = Vec::new();
    // Card type (e.g., "member", "live card")
    if let Some(ct) = cost.filter().card_type.as_ref() {
        parts.push(util::card_type_label(ct.as_card_str()).to_string());
    }
    // Group names (e.g., "Liella!", "Aqours")
    if let Some(groups) = cost.filter().group_names.as_deref() {
        if !groups.is_empty() {
            parts.push(groups.join(" / "));
        }
    }
    // Characters (e.g., "Chika", "Riko")
    if let Some(chars) = cost.filter().characters.as_deref() {
        if !chars.is_empty() {
            parts.push(chars.join(" / "));
        }
    }
    // Cost limit (e.g., "cost 4 or less")
    if let Some(limit) = cost.filter().cost_limit {
        let op = cost.filter().cost_limit_operator.unwrap_or(crate::card::Operator::Lte);
        let op_str = match op {
            crate::card::Operator::Lte => "or less",
            crate::card::Operator::Lt => "less than",
            crate::card::Operator::Gte => "or more",
            crate::card::Operator::Gt => "more than",
            crate::card::Operator::Eq => "equal to",
        };
        parts.push(format!("cost {} {}", op_str, limit));
    }
    if parts.is_empty() { String::new() } else { format!(" ({})", parts.join(", ")) }
}

/// Player-friendly JA description of a move_cards cost's filters.
/// Written once here — previously copy-pasted per choice site.
fn cost_filter_desc_ja(cost: &AbilityEffect) -> String {
    let mut parts = Vec::new();
    if let Some(ct) = cost.filter().card_type.as_ref() {
        parts.push(util::card_type_label_ja(ct.as_card_str()).to_string());
    }
    if let Some(groups) = cost.filter().group_names.as_deref() {
        if !groups.is_empty() { parts.push(groups.join(" / ")); }
    }
    if let Some(chars) = cost.filter().characters.as_deref() {
        if !chars.is_empty() { parts.push(chars.join(" / ")); }
    }
    if let Some(limit) = cost.filter().cost_limit {
        let op = cost.filter().cost_limit_operator.unwrap_or(crate::card::Operator::Lte);
        let op_str = match op {
            crate::card::Operator::Lte => "以下",
            crate::card::Operator::Lt => "未満",
            crate::card::Operator::Gte => "以上",
            crate::card::Operator::Gt => "超",
            crate::card::Operator::Eq => "ちょうど",
        };
        parts.push(format!("コスト{} {}", op_str, limit));
    }
    if parts.is_empty() { String::new() } else { format!("（{}）", parts.join("、")) }
}

/// The destination phrase for a hand-cost prompt, from the cost node's own
/// `destination`. Defaults to the 控え室, which is what every pre-cl1 hand cost
/// used; PL!S-cl1-006-CL's 「手札を1枚デッキの一番下に置いてもよい」 is the first
/// cost that bottoms the deck instead, and the prompt must say so.
fn cost_dest_phrase_ja(cost: &AbilityEffect) -> String {
    match cost.destination.map(|z| z.as_str()) {
        Some("deck_bottom") => "デッキの一番下に置く".to_string(),
        Some("deck_top") => "デッキの一番上に置く".to_string(),
        Some("energy_deck") => "エネルギーデッキに置く".to_string(),
        _ => "控え室に置く".to_string(),
    }
}

impl AbilityResolver {
    pub fn validate_cost(&self, gs: &mut GameState, cost: &AbilityEffect) -> Result<(), String> {
        match cost.action {
            ActionType::SequentialCost => {
                if let Some(costs) = cost.actions() {
                    for sub_cost in costs.iter().map(|b| b.as_ref()) {
                        self.validate_cost(gs, sub_cost)?;
                    }
                }
                Ok(())
            }
            _ => Self::validate_leaf_cost(gs, cost),
        }
    }

    /// Leaf validation shared by `validate_cost` (pay time) and
    /// `validate_mandatory_cost` (offer/activation time). Read-only.
    fn validate_leaf_cost(gs: &GameState, cost: &AbilityEffect) -> Result<(), String> {
        Self::validate_leaf_cost_for(gs, cost, gs.activating_card)
    }

    /// Leaf validation with an explicit activating card (offer/activation
    /// time run before `gs.activating_card` is set, so callers pass the
    /// card under consideration for self_cost/exclude_self filtering).
    fn validate_leaf_cost_for(
        gs: &GameState,
        cost: &AbilityEffect,
        activating_card: Option<i16>,
    ) -> Result<(), String> {
        match cost.action {
            // Sequential trees are unwrapped by the callers (validate_cost
            // strictly, validate_mandatory_cost skipping optional parts).
            ActionType::SequentialCost => {
                unreachable!("sequential costs are unwrapped by the caller")
            }
            ActionType::ChoiceCondition => Ok(()),
            ActionType::MoveCards => {
                let count = cost.count.unwrap_or(1) as usize;
                let source = cost.source_str().unwrap_or("");
                let target_str = cost.target.as_deref().unwrap_or("self");
                let Some(player) = resolve_cost_player(gs, target_str, activating_card) else {
                    return Err(format!(
                        "unresolvable target '{target_str}' — refusing (wrong-player guard)"
                    ));
                };
                // `source: "discard"` decodes to ZoneId::Discard, not
                // ZoneId::Waitroom. Both name the 控え室. Leaving Discard out
                // made every mandatory discard-sourced cost skip the upfront
                // check: PL!-bp8-004-P's exact 2-card cost was accepted at
                // activation time and only refused later inside the ability
                // queue, so `try_activate_ability` reported Ok while nothing
                // happened (FINDINGS W10-DCV).
                if !matches!(
                    ZoneId::from_str(source),
                    Some(
                        ZoneId::Hand
                            | ZoneId::Stage
                            | ZoneId::Waitroom
                            | ZoneId::Discard
                            | ZoneId::Energy
                            | ZoneId::EnergyZone
                            | ZoneId::Deck
                            | ZoneId::DeckTop
                            | ZoneId::DeckBottom
                    )
                ) {
                    log::debug!(
                        "[COST_VALIDATE] source={} count={} skipped=true reason=zone_not_validated",
                        source,
                        count
                    );
                    return Ok(());
                }
                // Filter-aware: "discard a Liella! card" is unpayable when
                // the hand has cards but none match the cost filter.
                // Deck-sourced mills draw on the refresh pool: when the
                // deck runs out mid-mill the waitroom shuffles back in
                // (idx 176 Hazuki: mill-3 with deck+waitroom both empty
                // was accepted and fizzled instead of refused).
                let filter = cost.filter_subset();
                let available = if matches!(
                    ZoneId::from_str(source),
                    Some(ZoneId::Deck | ZoneId::DeckTop | ZoneId::DeckBottom)
                ) {
                    (util::count_in_zone(player, source, &filter, &gs.card_database)
                        + util::count_in_zone(player, "waitroom", &filter, &gs.card_database))
                        as usize
                } else {
                    util::count_in_zone(player, source, &filter, &gs.card_database) as usize
                };
                let verdict = if available < count { "unpayable" } else { "payable" };
                log::debug!(
                    "[COST_VALIDATE] source={} count={} available={} filtered={} verdict={}",
                    source,
                    count,
                    available,
                    filter.has_filter(),
                    verdict
                );
                // Rule 9.4.2.3 / Q56: Costs must be paid in full.
                // If even one sub-cost cannot be fully paid, the entire
                // cost is impossible and the ability cannot be activated.
                if available < count {
                    return Err(format!(
                        "Not enough cards in {} matching cost filter: need {}, have {}",
                        source, count, available
                    ));
                }
                Ok(())
            }
            ActionType::EnergyCondition => {
                let count = cost.count.unwrap_or(1) as usize;
                let Some(player) = resolve_cost_player(gs, "self", activating_card) else {
                    return Err(format!(
                        "unresolvable target 'self' — refusing (wrong-player guard)"
                    ));
                };
                if player.energy_zone.cards.len() < count {
                    return Err(format!(
                        "Not enough energy cards: need {}, have {}",
                        count,
                        player.energy_zone.cards.len()
                    ));
                }
                Ok(())
            }
            // Q137: 「ウェイトにする」はアクティブ状態のメンバーをウェイト状態にすること
            // を意味します。既にウェイト状態のメンバーをコストで「ウェイトにする」ことは
            // できません。対象がいない場合、そのコストは支払えません。
            ActionType::ChangeState => {
                let state_change_binding = cost.filter().state_change.as_ref().map(|s| s.as_str());
                let state_change = state_change_binding.unwrap_or("");
                if state_change == "wait" {
                    let target = cost.target.as_deref().unwrap_or("self");
                    let exclude_self = cost.filter().exclude_self.unwrap_or(false);
                    let candidates = get_change_state_candidates(
                        gs,
                        target,
                        cost.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
                        cost.filter().group_names.as_deref(),
                        exclude_self,
                        cost.filter().self_cost.unwrap_or(false),
                        false,
                        Some("active"),
                        activating_card,
                    );
                    if candidates.is_empty() {
                        return Err("No active members on stage to wait (Q137)".to_string());
                    }
                }
                Ok(())
            }
            // A mandatory hand-reveal cost (「手札の…を1枚公開する：…」) is
            // unpayable when the hand holds no matching card. Without this
            // arm the ability was offered, activated, and only then refused
            // with "No cards to reveal" inside the queue (audit_U16MA g3
            // d48-d49, 嵐 千砂都 PL!SP-bp7-003-P). Self-reveals and
            // non-hand sources keep the pay-time handling.
            ActionType::Reveal => {
                // Optional reveals auto-decline at pay time
                // (auto_decline_optional_reveal); "up to N" reveals pay with
                // whatever exists; 「好きな枚数」 reveals have NO explicit
                // count and pay with a count-0 (skippable) choice — 0 is a
                // legal payment; self-reveals (「このカードを手札から公開
                // する」) are gated by their own use condition and resolved
                // from the live ability source at pay time. Only a MANDATORY
                // count-N hand reveal is unpayable here.
                if cost.optional.unwrap_or(false)
                    || cost.max.unwrap_or(false)
                    || cost.filter().any_number.unwrap_or(false)
                    || cost.filter().self_cost.unwrap_or(false)
                    || cost.count.is_none()
                    || ZoneId::from_str(cost.source_str().unwrap_or("")) != Some(ZoneId::Hand)
                {
                    return Ok(());
                }
                let count = cost.count.unwrap() as usize;
                let available = reveal_cost_candidates_for(gs, cost, activating_card).len();
                if available < count {
                    return Err(format!(
                        "Not enough cards in hand matching reveal cost: need {}, have {}",
                        count, available
                    ));
                }
                Ok(())
            }
            // 「エナジー置き場にあるエナジー1枚をこのメンバーの下に置く」
            // costs are mandatory payments of energy-zone cards. Without
            // this arm the leaf defaulted to Ok: an empty energy zone
            // still activated (idx 105 Lanzhu tested draw+heart for
            // free), violating full payment (9.4.2.3/Q56). All six
            // corpus place-under costs are mandatory, so no optional
            // shape is gated off here.
            ActionType::PlaceEnergyUnderMember => {
                let count = cost.count.unwrap_or(1) as usize;
                let target_str = cost.target.as_deref().unwrap_or("self");
                let Some(player) = resolve_cost_player(gs, target_str, activating_card) else {
                    return Err(format!(
                        "unresolvable target '{target_str}' — refusing (wrong-player guard)"
                    ));
                };
                let available = player.energy_zone.cards.len();
                log::debug!(
                    "[COST_VALIDATE] place_energy_under count={} available={} verdict={}",
                    count,
                    available,
                    if available < count { "unpayable" } else { "payable" }
                );
                if available < count {
                    return Err(format!(
                        "Not enough energy cards to place under: need {}, have {}",
                        count, available
                    ));
                }
                Ok(())
            }
            _ => {
                // Visibility only: every corpus cost action has an arm
                // above, so reaching here is a new/parser-gap shape.
                // Validation stays permissive (the pay tail refuses);
                // pre-D40 this silently validated as payable.
                log::warn!(
                    "[COST_VALIDATE] unhandled cost action {:?} — validating as payable",
                    cost.action
                );
                Ok(())
            }
        }
    }

    /// Whether one branch of a `choice_condition` cost can actually be
    /// paid right now. The corpus branch shapes are judged against the
    /// same candidate rules their pay arms use — wait-self
    /// (`このメンバーをウェイトにする`), group-wait (PL!-pb2-012-P＋:
    /// 「『Printemps』のメンバーを2人ウェイトにする」),
    /// discard-from-hand, and pay-energy (PL!S-bp6-007: 「{{E}}{{E}}を
    /// 支払うか、手札を2枚…」). Unknown shapes default to payable (so a
    /// future shape is never gated off by guesswork) but log a warn —
    /// the pre-D40 `_ => true` also silently counted the two shapes
    /// above as payable, offering branches that then failed at payment.
    /// Shared by validation (refuse the activation when NO branch is
    /// payable) and prompt creation (offer only payable branches), so
    /// the two can never diverge.
    pub(crate) fn choice_cost_branch_payable(
        gs: &GameState,
        branch: &AbilityEffect,
        activating_card: Option<i16>,
    ) -> bool {
        Self::choice_cost_branch_payable_inner(gs, branch, activating_card, false)
    }

    /// `choice_cost_branch_payable` with sequential-payment context:
    /// `self_pre_waited` means an earlier leg of the same sequential
    /// cost waits the activating member, so at validation time they
    /// must not be counted as an active candidate for a later
    /// group-wait branch (PL!-pb2-012-P＋: the declared self-wait is
    /// leg 1, the wait-2-Printemps choice is leg 2 — counting Kotori
    /// herself at validation offered the activation, paid leg 1, then
    /// fizzled at leg 2 with only one candidate left).
    fn choice_cost_branch_payable_inner(
        gs: &GameState,
        branch: &AbilityEffect,
        activating_card: Option<i16>,
        self_pre_waited: bool,
    ) -> bool {
        match branch.action {
            ActionType::ChangeState
                if branch.filter().state_change.as_ref().map(|s| s.as_str()) == Some("wait")
                    && branch.filter().self_cost.unwrap_or(false) =>
            {
                activating_card.is_some_and(|cid| {
                    gs.mods.get_orientation_modifier(cid) != Some("wait")
                })
            }
            ActionType::ChangeState if branch.filter().state_change.as_ref().map(|s| s.as_str()) == Some("wait") => {
                // Group/other wait: payable iff enough ACTIVE candidates
                // exist for the printed count (exact 「2人」, or ≥1 for a
                // 「…まで」 ceiling) — the same exact-count rule
                // `pay_cost_change_state` enforces at payment.
                let target = branch.target.as_deref().unwrap_or("self");
                let candidates = get_change_state_candidates(
                    gs,
                    target,
                    branch.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
                    branch.filter().group_names.as_deref(),
                    branch.filter().exclude_self.unwrap_or(false) || self_pre_waited,
                    false,
                    true,
                    Some("active"),
                    activating_card,
                );
                let is_exact =
                    !branch.max.unwrap_or(false) && !branch.filter().any_number.unwrap_or(false);
                if is_exact {
                    candidates.len() >= branch.count.unwrap_or(1) as usize
                } else {
                    !candidates.is_empty()
                }
            }
            ActionType::MoveCards if branch.source_str() == Some("hand") => {
                let count = branch.count.unwrap_or(1) as usize;
                let target_str = branch.target.as_deref().unwrap_or("self");
                let Some(player) = resolve_cost_player(gs, target_str, activating_card) else {
                    return false;
                };
                player.hand.cards.len() >= count
            }
            ActionType::PayEnergy => {
                let energy = branch.filter().energy_count.unwrap_or(0) as usize;
                let target_str = branch.target.as_deref().unwrap_or("self");
                let Some(player) = resolve_cost_player(gs, target_str, activating_card) else {
                    return false;
                };
                usize::from(player.energy_zone.active_count()) >= energy
            }
            _ => {
                log::warn!(
                    "[CHOICE_COST] unjudged branch shape action={:?} text={:?} — defaulting to payable",
                    branch.action,
                    branch.text
                );
                true
            }
        }
    }

    /// Upfront mandatory-cost check for offer generation and activation.
    /// Optional sub-costs skip at pay time via gates (wakana bp2-008, umi
    /// Q228) and are excluded here; "any number"/"up to N" sub-costs are
    /// payable with whatever is available; PayEnergy is owned by the energy
    /// gates (incl. optional-energy and cost-reduction semantics).
    /// Everything else uses the same leaf rules as pay time, so a
    /// mandatory-unpayable ability is refused (Rule 9.4.2.3/Q56) instead of
    /// fizzling at resolution after partial payment.
    pub fn validate_mandatory_cost(
        gs: &GameState,
        cost: &AbilityEffect,
        activating_card: Option<i16>,
    ) -> Result<(), String> {
        Self::validate_mandatory_cost_inner(gs, cost, activating_card, false)
    }

    /// `validate_mandatory_cost` with sequential-payment context:
    /// `self_pre_waited` records that an earlier leg of the enclosing
    /// sequential cost waits the activating member, so later legs are
    /// judged against the post-leg-1 state (see
    /// `choice_cost_branch_payable_inner`).
    fn validate_mandatory_cost_inner(
        gs: &GameState,
        cost: &AbilityEffect,
        activating_card: Option<i16>,
        self_pre_waited: bool,
    ) -> Result<(), String> {
        // Whole optional/any-number/max costs resolve to pay-zero-or-skip.
        if cost.optional.unwrap_or(false)
            || cost.filter().any_number.unwrap_or(false)
            || cost.max.unwrap_or(false)
        {
            return Ok(());
        }
        match cost.action {
            ActionType::SequentialCost => {
                if let Some(costs) = cost.actions() {
                    let mut pre_waited = self_pre_waited;
                    for sub_cost in costs.iter().map(|b| b.as_ref()) {
                        Self::validate_mandatory_cost_inner(
                            gs,
                            sub_cost,
                            activating_card,
                            pre_waited,
                        )?;
                        if sub_cost.action == ActionType::ChangeState
                            && sub_cost.filter().state_change.as_ref().map(|s| s.as_str()) == Some("wait")
                            && sub_cost.filter().self_cost.unwrap_or(false)
                        {
                            pre_waited = true;
                        }
                    }
                }
                Ok(())
            }
            // Choice branches are validated as a SET: at least one branch
            // must be payable, or the activation is refused outright
            // (idx 171 Kanon: waited self + empty hand made both
            // branches unpayable, yet the ability was offered, charged
            // nothing, and fizzled). Single-branch filtering happens at
            // prompt creation via the same predicate.
            ActionType::ChoiceCondition => {
                let Some(options) = cost.actions() else {
                    return Ok(());
                };
                if options.is_empty() {
                    return Ok(());
                }
                let any_payable = options.iter().any(|b| {
                    Self::choice_cost_branch_payable_inner(gs, b, activating_card, self_pre_waited)
                });
                log::debug!(
                    "[COST_VALIDATE] choice_condition branches={} any_payable={}",
                    options.len(),
                    any_payable
                );
                if any_payable {
                    Ok(())
                } else {
                    Err("No payable option in choice cost".to_string())
                }
            }
            // Owned by the energy gates (check_mandatory_activation_cost +
            // the offer-site energy filter).
            ActionType::PayEnergy => Ok(()),
            _ => Self::validate_leaf_cost_for(gs, cost, activating_card),
        }
    }

    /// 「〜してもよい」 zone-move costs: ask pay/skip FIRST, mirroring the
    /// optional energy gate. Returns true when handled (caller returns early).
    ///
    /// STAGE was the only zone with a gate. The same printed shape exists with a
    /// DISCARD source — PL!-bp8-014-N 星空 凛 prints 「控え室にあるブレードハート
    /// を持たない『μ's』のメンバーカード2枚を好きな順番でデッキの下に置いて
    /// もよい：カードを1枚引く」. With no gate the cost was executed
    /// unconditionally: the player was never offered the choice, and the gated
    /// draw fired whether or not anything was paid. Any other zone keeps the old
    /// (ungated) path rather than guessing at eligibility.
    fn gate_optional_zone_cost(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
        count: usize,
    ) -> bool {
        let source = cost.source_str().unwrap_or("");
        let zone = match ZoneId::from_str(source) {
            Some(z @ (ZoneId::Stage | ZoneId::Discard)) => z,
            _ => return false,
        };
        let target = cost.target.as_deref().unwrap_or("self");
        let card_db = &gs.card_database;
        let Some(player) = gs.try_resolve_target_player(target) else {
            return false;
        };
        // `filter_subset` is the full CardFilter (card_type / group / cost bounds
        // / card_property + negation), so the eligibility count below sees the
        // same cards the pay-time selection will.
        let filter = cost.filter_subset();
        let matching = match zone {
            ZoneId::Stage => player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1 && filter.matches(card_db, id, true))
                .count(),
            _ => player
                .waitroom
                .cards
                .iter()
                .filter(|&&id| filter.matches(card_db, id, true))
                .count(),
        };
        log::debug!(
            "[OPT_ZONE_COST_GATE] zone={:?} count={} matching={} source={} dest={:?}",
            zone,
            count,
            matching,
            source,
            cost.destination.map(|z| z.as_str())
        );
        if matching < count {
            // Nothing eligible to pay with — treat as declined.
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.mark_cost_paid();
                entry.optional_cost_result = Some(false);
                entry.pending_actions.clear();
            }
            return true;
        }
        let dest = cost.destination.map(|z| z.as_str()).unwrap_or("discard");
        let (en, ja) = match zone {
            ZoneId::Stage => (
                format!("Put {} member(s) from stage to the waitroom (or skip)?", count),
                format!("ステージのメンバー{}人を控え室に置く（支払う/スキップ）？", count),
            ),
            _ => (
                format!(
                    "Put {} card(s) from the waiting room to {} (or skip)?",
                    count, dest
                ),
                format!("控え室のカード{}枚を{}に置く（支払う/スキップ）？", count, dest),
            ),
        };
        self.emit_pay_skip_gate(gs, Some(ChoiceRoute::OptionalCost), en, ja, true, None);
        true
    }

    /// "手札をすべて控え室に置く" — discard the ENTIRE hand as a cost.
    /// Offers the yes/no choice, or auto-skips an empty hand. Always handles
    /// the cost when called (caller returns early).
    fn offer_all_hand_discard(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
        optional: bool,
        is_any_number: bool,
        is_activation: bool,
    ) {
        // NOTE: this cost colon-gates the effect. When skipped (or empty-hand
        // auto-skip), the resolver's cost_was_skipped path prevents the gated
        // effect from firing (e.g. "手札をすべて控え室に置いてもよい：カードを6枚引く").
        let target_str = cost.target.as_deref().unwrap_or("self");
        let Some(player) = gs.try_resolve_target_player(target_str) else {
            return;
        };
        let hand_len = player.hand.cards.len();
        let is_optional = (optional || is_any_number) && !is_activation;
        if hand_len == 0 {
            log::debug!("  └─ skip (optional all-hand discard, hand is empty)");
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.mark_cost_paid();
                entry.optional_cost_result = Some(false);
            }
            return;
        }
        self.awaiting.choice = Some(Choice::SelectTarget {
            target: "pay_cost_all:discard_all".to_string(),
            description: format!("Discard entire hand ({} cards)?", hand_len),
            description_en: Some(format!("Discard entire hand ({} cards)?", hand_len)),
            description_ja: Some(format!(
                "手札をすべて控え室に置く（{}枚）？",
                hand_len
            )),
            allow_skip: is_optional,
            options: None,
        });
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::OptionalCost);
        }
    }

    /// Hand-cost matching indices. `same_group_name` costs allow only cards
    /// from groups with at least `count` members; otherwise the cost filter
    /// applies. Returns `(indices, is_same_group_name)`.
    fn hand_cost_matching_indices(
        gs: &GameState,
        cost: &AbilityEffect,
        card_type: Option<&str>,
        count: usize,
    ) -> (Vec<usize>, bool) {
        let target_str = cost.target.as_deref().unwrap_or("self");
        let Some(pl) = gs.try_resolve_target_player(target_str) else {
            return (Vec::new(), false);
        };
        let card_db = &gs.card_database;
        let is_same_group_name =
            cost.filter().group_reference.as_deref() == Some("same_group_name");
        let indices: Vec<usize> = if is_same_group_name {
            // "same_group_name" = 2 cards from hand that share a group name
            // with each other (any group, not necessarily the activating card's).
            // Build a group→count map, then only allow cards from groups with
            // at least `count` members.
            let mut group_counts: HashMap<&str, Vec<usize>> = HashMap::default();
            for (i, &cid) in pl.hand.cards.iter().enumerate() {
                if let Some(card) = card_db.get_card(cid) {
                    if !card.group.is_empty() {
                        // Borrowed, not `card.group.to_string()`: `group` is an
                        // `ArcStr` in the database, so the clone was a heap
                        // allocation AND a SipHash of a String per hand card,
                        // for a map that is discarded at the end of this block.
                        // The `&str` borrows `card_db`, which outlives the block.
                        group_counts.entry(&*card.group).or_default().push(i);
                    }
                }
            }
            let needed = count;
            // ONE qualifying group, not the union of all of them: the Choice
            // carries no group_reference and the answer path has no cross-card
            // check, so a union let a player pay with two cards from DIFFERENT
            // groups although the cost prints 「同じグループを持つカード2枚」.
            // The group with the most members wins (ties by name, for
            // determinism).
            let mut best: Option<(&str, &Vec<usize>)> = None;
            for (group, members) in &group_counts {
                if members.len() < needed {
                    continue;
                }
                let better = match best {
                    None => true,
                    Some((best_group, best_members)) => {
                        members.len() > best_members.len()
                            || (members.len() == best_members.len() && *group < best_group)
                    }
                };
                if better {
                    best = Some((group, members));
                }
            }
            match best {
                Some((group, members)) => {
                    if group_counts.len() > 1 {
                        log::debug!(
                            "[SAME_GROUP_COST] {} qualifying groups, offering '{}' ({} cards)",
                            group_counts.len(),
                            group,
                            members.len()
                        );
                    }
                    let mut indices = members.clone();
                    indices.sort_unstable();
                    indices
                }
                None => Vec::new(),
            }
        } else {
            let mut filter = cost.filter_subset();
            filter.card_type = card_type;
            filter.cost_limit = cost.filter().cost_limit;
            log::debug!(
                "[HAND_COST_FILTER] target={} card_type={:?} group={:?} groups={:?} cost_limit={:?} exclude_self={:?} characters={:?} names={:?} hand={:?}",
                target_str,
                filter.card_type,
                filter.group,
                filter.groups,
                filter.cost_limit,
                filter.exclude_self,
                filter.characters,
                filter.name_fragments,
                pl.hand.cards
            );
            for (i, &cid) in pl.hand.cards.iter().enumerate() {
                log::debug!(
                    "[HAND_COST_FILTER] index={} cid={} matches={}",
                    i,
                    cid,
                    filter.matches(card_db, cid, false)
                );
            }
            pl.hand
                .cards
                .iter()
                .enumerate()
                .filter(|(_, &cid)| filter.matches(card_db, cid, false))
                .map(|(i, _)| i)
                .collect()
        };

        // 「名前の異なる…のメンバーカード」 — the COST compares printed NAMES, not card
        // numbers, so two prints of one character count once. `PL!-pb2-018-P＋`
        // (手札の名前の異なる『BiBi』のメンバーカードを3枚控え室に置いてもよい) otherwise paid
        // 絢瀬絵里 -P and 絢瀬絵里 -R as two of its three cards, which 名前の異なる forbids.
        //
        // Deduping the CANDIDATE SET (rather than filtering after the selection) also means
        // the duplicate is never offered, so the player cannot select it. `move_cards` already
        // dedupes the effect path at `effects/move/mod.rs:2281`; this is the cost path.
        let indices = if crate::ability::util::distinct_should_dedupe(cost.filter().distinct.as_deref().copied()) {
            crate::ability::util::dedupe_by_normalized_name(&indices, |&i| pl.hand.cards[i], card_db)
        } else {
            indices
        };

        (indices, is_same_group_name)
    }

    /// Hand cost-payment choice (fixed-count and any_number).
    /// Returns `Ok(true)` when handled (caller returns early), `Ok(false)`
    /// to fall through to the generic zone path, `Err` when the mandatory
    /// cost cannot be paid.
    #[allow(clippy::too_many_arguments)]
    fn offer_hand_cost_choice(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
        source: &str,
        count: usize,
        card_type: Option<String>,
        optional: bool,
        is_activation: bool,
        is_any_number: bool,
    ) -> Result<bool, String> {
        let (matching_indices, is_same_group_name) =
            Self::hand_cost_matching_indices(gs, cost, card_type.as_deref(), count);
        let target_str = cost.target.as_deref().unwrap_or("self");
        let Some(pl) = gs.try_resolve_target_player(target_str) else {
            return Err(format!(
                "unresolvable target '{target_str}' — refusing (wrong-player guard)"
            ));
        };
        let card_db = &gs.card_database;
        // Built only for the `log::debug!` below — one String per eligible hand
        // card plus the join, per hand-discard cost, whenever the log level is
        // off. Gate the construction with the same flag the macro checks.
        let match_names: Vec<String> = if log::log_enabled!(log::Level::Debug) {
            matching_indices
                .iter()
                .filter_map(|&i| {
                    if i < pl.hand.cards.len() {
                        card_db
                            .get_card(pl.hand.cards[i])
                            .map(|c| c.name.to_string())
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let is_optional = (optional || is_any_number) && !is_activation;
        // For "any number" costs, the effective count is 0 (any number)
        // unless `max` is also set, in which case count caps the max.
        let effective_count = if is_any_number { 0 } else { count };
        log::debug!(
            "▶ cost(move_cards, {}=>discard, effective_count={}, any_number={}, optional={})",
            source,
            effective_count,
            is_any_number,
            is_optional
        );
        log::debug!(
            "  ├─ hand[{}] → {} match{}: [{}]",
            pl.hand.cards.len(),
            matching_indices.len(),
            if matching_indices.len() == 1 {
                ""
            } else {
                "es"
            },
            match_names.join(", ")
        );

        if !is_any_number && matching_indices.len() < count {
            if is_optional {
                // If optional cost, we should auto-skip if the hand is completely empty or doesn't have enough matching cards for name-restricted costs.
                // But if we just don't have enough cards in hand for a general optional cost (like having 0 cards when needing 1), we should auto-skip it.
                log::debug!("  └─ skip (optional, not enough eligible cards in hand)");
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.mark_cost_paid();
                    entry.optional_cost_result = Some(false);
                }
                return Ok(true);
            }
            // Non-optional and not enough matching cards -> cannot pay the cost
            return Err(format!(
                "Not enough matching cards in hand to pay cost. Needs {}, has {}",
                count,
                matching_indices.len()
            ));
        }
        if is_any_number && matching_indices.is_empty() {
            if is_optional {
                log::debug!("  └─ skip (optional any_number, no eligible cards in hand)");
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.mark_cost_paid();
                    entry.optional_cost_result = Some(false);
                }
                return Ok(true);
            }
            // Non-optional, any_number requires at least 0? Wait, standard any_number normally allows 0. But if matching_indices is empty we just skip.
            return Ok(true);
        }
        if matching_indices.is_empty() {
            // Non-optional, no matches — fall through to the generic path's error
            return Ok(false);
        }
        let source_zone = ZoneId::from_str(source);
        let dest_opt = cost.destination.map(|z| z.as_str());
        let is_hand_to_waitroom = source_zone == Some(ZoneId::Hand) && matches!(dest_opt, Some("discard") | Some("waitroom"));
        let dest_str = if is_hand_to_waitroom { " to waitroom" } else { "" };
        // A hand cost is not always a discard: PL!S-cl1-006-CL bottoms the deck.
        // The prompt names the destination the cost node carries so the offer
        // matches what paying it will actually do.
        let dest_str = if source_zone == Some(ZoneId::Hand) {
            match dest_opt {
                Some("deck_bottom") => " to the bottom of the deck",
                Some("deck_top") => " to the top of the deck",
                Some("energy_deck") => " to the energy deck",
                _ => dest_str,
            }
        } else {
            dest_str
        };
        let filter_desc = cost_filter_desc_en(cost);
        let desc = if is_any_number {
            let max_str = if cost.max.unwrap_or(false) {
                count.min(matching_indices.len())
            } else {
                matching_indices.len()
            };
            format!(
                "Select any number of {}{} from hand (0-{}){} (or skip)",
                util::card_plural(max_str),
                filter_desc,
                max_str,
                dest_str
            )
        } else {
            format!(
                "Select {} {}{}{}{}",
                effective_count,
                util::card_plural(effective_count),
                filter_desc,
                dest_str,
                if is_optional { " (or skip)" } else { "" }
            )
        };
        log::debug!("  └─ choice created (allow_skip={})", is_optional);
        if optional {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.choice_card_no = Some(ChoiceRoute::OptionalCost);
            }
        }
        let filtered = if is_same_group_name {
            Some(matching_indices.clone())
        } else {
            None
        };
        let desc_ja = if is_any_number {
            format!(
                "手札から任意枚{}{}（スキップ可）",
                cost_filter_desc_ja(cost),
                cost_dest_phrase_ja(cost)
            )
        } else {
            format!(
                "手札から{}枚{}{}{}",
                effective_count,
                cost_filter_desc_ja(cost),
                cost_dest_phrase_ja(cost),
                if is_optional { "（スキップ可）" } else { "" }
            )
        };
        self.awaiting.choice = Some(
            Choice::select_cards(source.to_string(), effective_count, desc, is_optional)
                .description_ja(Some(desc_ja))
                .card_type(card_type)
                .cost_limit(
                    cost.filter().cost_limit,
                    cost.filter().cost_limit_operator.map(|s| s.to_string()),
                )
                .group(
                    None::<String>
                        .or_else(|| cost.filter().group_names.as_deref().map(|v| v.join(","))),
                )
                .characters(cost.filter().characters.as_deref().cloned())
                .target_player_id(Some(
                    cost.target.as_deref().unwrap_or("self").to_string(),
                ))
                .filtered_indices(filtered)
                .build(),
        );
        Ok(true)
    }

    /// Same-unit hand cost ("同名ユニットN枚"): offer the first card, filtered
    /// to units with enough members.
    fn offer_same_unit_cost(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
        count: usize,
        optional: bool,
        is_activation: bool,
        target: &str,
    ) -> Result<(), String> {
        let card_db = gs.card_database.clone();
        let Some(player_ref) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let hand_cards = player_ref.hand.cards.clone();
        let card_type_owned = cost.filter().card_type.as_ref().map(|s| s.to_string());
        let mut filter = cost.filter_subset();
        filter.card_type = card_type_owned.as_deref();
        // Group hand cards by unit name
        let mut unit_groups: HashMap<String, Vec<i16>> = HashMap::default();
        for &cid in &hand_cards {
            if filter.matches(&card_db, cid, false) {
                let unit = card_db
                    .get_card(cid)
                    .and_then(|c| c.unit.clone().map(|s| s.to_string()))
                    .unwrap_or_default();
                unit_groups.entry(unit).or_default().push(cid);
            }
        }
        // Collect ALL hand indices from units with >= count members
        let eligible_indices: Vec<usize> = hand_cards
            .iter()
            .enumerate()
            .filter(|(_, &cid)| {
                if let Some(card) = card_db.get_card(cid) {
                    let unit = card.unit.as_deref().unwrap_or("");
                    unit_groups.get(unit).is_some_and(|g| g.len() >= count)
                } else {
                    false
                }
            })
            .map(|(idx, _)| idx)
            .collect();
        if eligible_indices.is_empty() {
            if optional && !is_activation {
                return Ok(());
            }
            return Err(format!(
                "Cannot pay cost: no unit has {} cards matching filter",
                count
            ));
        }
        let is_optional = optional && !is_activation;
        let desc_en = format!("Select 1 card (need {} with the same unit name)", count);
        let desc_ja = format!("同名ユニットが{}枚必要なカードを1枚選択", count);
        self.awaiting.choice = Some(
            Choice::select_cards(ZoneId::Hand.to_str(), 1, desc_en, is_optional)
                .description_ja(Some(desc_ja))
                .card_type(cost.filter().card_type.as_ref().map(|s| s.to_string()))
                .target_player_id(Some(
                    cost.target.as_deref().unwrap_or("self").to_string(),
                ))
                .filtered_indices(Some(eligible_indices))
                .build(),
        );
        Ok(())
    }

    /// Availability gate for the generic (non-hand) zone path, including the
    /// Q104 deck_top refresh rule. Errors when the cost cannot be paid.
    fn check_zone_cost_availability(
        gs: &GameState,
        cost: &AbilityEffect,
        source: &str,
        count: usize,
    ) -> Result<(), String> {
        let target = cost.target.as_deref().unwrap_or("self");
        let cost_limit = cost.filter().cost_limit;
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let card_db = &gs.card_database;
        let card_type_owned = cost.filter().card_type.as_ref().map(|s| s.to_string());
        let mut filter = cost.filter_subset();
        filter.card_type = card_type_owned.as_deref();
        filter.cost_limit = cost_limit;

        let zone_name = if ZoneId::from_str(source) == Some(ZoneId::DeckTop) {
            ZoneId::Deck.to_str()
        } else {
            source
        };
        let src_zone = ZoneId::from_str(source);
        let matching_count = if src_zone == Some(ZoneId::RevealedCards) {
            // Cost legs chained after a reveal (「公開し、〜に置いてもよい」)
            // draw from the GameState revealed pool, not a player zone —
            // count_in_zone sees none of them and refused the payment.
            util::revealed_cards_of(gs, target)
                .iter()
                .filter(|&&cid| filter.matches(card_db, cid, false))
                .count()
        } else {
            util::count_in_zone(player, zone_name, &filter, card_db) as usize
        };

        // Q104 / Rule 10.2.1 / Q332: For deck draws (top OR bottom), if the
        // deck has fewer cards than needed but the waitroom has cards, allow
        // the cost to proceed — the drawing loop refreshes mid-draw and
        // continues. Only fail if both deck AND waitroom are truly empty.
        let is_deck_draw = src_zone == Some(ZoneId::DeckTop) || src_zone == Some(ZoneId::DeckBottom);
        // 「N枚まで」 (any_number / max) costs are payable with FEWER than N:
        // the printed count is a ceiling. Requiring `count` matching cards
        // refused a legal 1-card payment outright (PL!S-pb2-002-PP with
        // exactly one Aqours live in the waitroom: the activation silently
        // did nothing - no prompt, no move, no energy activated).
        let required = if cost.filter().any_number.unwrap_or(false) || cost.max.unwrap_or(false) {
            1
        } else {
            count
        };
        if matching_count < required && !is_deck_draw {
            return Err(format!(
                "Cannot pay cost: {} has only {} cards matching cost limit {}, need {}",
                source,
                matching_count,
                cost_limit
                    .map(|l| l.to_string())
                    .unwrap_or("none".to_string()),
                required
            ));
        }
        if matching_count < required && is_deck_draw {
            let waitroom_matching =
                util::count_in_zone(player, ZoneId::Waitroom.to_str(), &filter, card_db) as usize;
            log::debug!(
                "[COST_AVAIL] source={} deck_matching={} waitroom_matching={} need={}",
                source,
                matching_count,
                waitroom_matching,
                required
            );
            if matching_count + waitroom_matching < required {
                return Err(format!(
                    "Cannot pay cost: {} and waitroom have only {} cards matching cost limit {}, need {}",
                    source,
                    matching_count + waitroom_matching,
                    cost_limit
                        .map(|l| l.to_string())
                        .unwrap_or("none".to_string()),
                    required
                ));
            }
        }
        Ok(())
    }

    fn pay_cost_move_cards(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
    ) -> Result<(), String> {
        // The selection-answer handler resolves its zone-operation
        // target from spawn_context.target, falling back to the ENTRY
        // (payoff) effect's target. For a cost whose payoff targets the
        // opponent (PL!S-pb2-026-N: wait an opponent member), that
        // fallback routed the cost's own waitroom picks against the
        // OPPONENT's empty waitroom and silently rejected every index.
        // Pin the spawn target to the COST's target for this payment.
        self.in_flight.spawn_context.target =
            Some(crate::types::ArcStr::from(cost.target_name()));
        log::debug!(
            "[COST_MOVE] spawn target pinned to cost target={:?} source={:?} dest={:?}",
            cost.target_name(),
            cost.source_str(),
            cost.destination.map(|z| z.as_str())
        );
        let source = cost.source_str().unwrap_or("");
        // any_number means player chooses 0..N
        let is_any_number = cost.filter().any_number.unwrap_or(false);
        let count = cost.count.unwrap_or(1) as usize;
        let card_type = cost.filter().card_type.as_ref().map(|s| s.to_string());
        let optional = cost.optional.unwrap_or(false);
        let is_activation = self.current_ability_is_activation();

        let same_unit = cost.filter().same_unit_name.unwrap_or(false);
        let is_from_hand = ZoneId::from_str(source) == Some(ZoneId::Hand) && !same_unit;
        let hand_self_cost = is_from_hand
            && cost.filter().self_cost.unwrap_or(false)
            && !optional
            && !is_any_number;
        let is_all = cost.filter().all.unwrap_or(false);

        // 「〜してもよい」 zone-move costs (e.g. 『μ's』のメンバー1人をステージから
        // 控え室に置いてもよい：…, 控え室の…メンバーカード2枚をデッキの下に置いて
        // もよい：…): ask pay/skip FIRST, mirroring the optional energy gate.
        // Without this the player was forced to pay a cost that is printed as
        // optional. On "pay", handle_optional_cost_payment re-enters here with
        // optional stripped.
        if optional && !is_activation && !is_from_hand
            && self.gate_optional_zone_cost(gs, cost, count)
        {
            return Ok(());
        }

        if is_from_hand && is_all {
            // "手札をすべて控え室に置く" — discard the ENTIRE hand as an optional
            // cost. Only offer the yes/no (discard all or skip) choice when there
            // are cards in hand; if the hand is empty, auto-skip.
            self.offer_all_hand_discard(gs, cost, optional, is_any_number, is_activation);
            return Ok(());
        }
        if is_from_hand && !hand_self_cost {
            if self.offer_hand_cost_choice(
                gs,
                cost,
                source,
                count,
                card_type.clone(),
                optional,
                is_activation,
                is_any_number,
            )? {
                return Ok(());
            }
        } else if hand_self_cost {
            log::debug!(
                "[HAND_SELF_COST] source={} count={} card={:?}",
                source,
                count,
                gs.current_ability_source_card_id()
            );
        }
        if !source.is_empty() {
            let target = cost.target.as_deref().unwrap_or("self");

            if same_unit {
                self.offer_same_unit_cost(gs, cost, count, optional, is_activation, target)?;
                return Ok(());
            }

            Self::check_zone_cost_availability(gs, cost, source, count)?;
        }

        // Execute from a FULL clone of the parsed cost. The previous
        // hand-picked 7-field copy dropped every card-filter field
        // (exclude_characters, group_names, characters, ...), so e.g.
        // Fuyumari's stage cost offered HERSELF as the sacrifice despite
        // the parsed 「鬼塚冬毬」以外 exclusion.
        let effect = cost.clone();
        self.execute_move_cards(gs, &effect)?;
        // Q332 — when paying a deck-bottom cost empties the deck, refresh NOW,
        // before the ability's sequential effect builds its waitroom
        // selection. The deferred post-loop refresh runs too late. Scoped to
        // costs: ordinary deck-top/bottom mills inside EFFECTS keep their own
        // timing (Q267 and the BP7 bottom-mill pins).
        if gs.deck_emptied_by_effect.is_some()
            && cost.source.map(|z| z.as_str()) == Some("deck_bottom")
        {
            let pid = gs.deck_emptied_by_effect.clone().unwrap_or_default();
            if pid == gs.player1.id {
                gs.player1.refresh(&gs.card_database);
            } else if pid == gs.player2.id {
                gs.player2.refresh(&gs.card_database);
            }
            log::debug!("[Q332_COST_REFRESH] player={}", pid);
            gs.deck_emptied_by_effect = None;
        }
        Ok(())
    }

    fn pay_cost_change_state(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
    ) -> Result<(), String> {
        // 「これにより…したメンバー1人につき」 effects read this list right
        // after their own cost resolves; starting a new cost payment always
        // resets it so a previous ability's waits can never leak in.
        gs.last_cost_waited_members.clear();
        let state_change_binding = cost.filter().state_change.as_ref().map(|s| s.as_str());
        let state_change = state_change_binding.unwrap_or("");
        let target = cost.target.as_deref().unwrap_or("self");
        let optional = cost.optional.unwrap_or(false);
        let is_activation = self.current_ability_is_activation();

        if optional && !is_activation {
            // Q137: 「ウェイトにする」とは、アクティブ状態のメンバーをウェイト
            // 状態にすることを意味します。既にウェイト状態のメンバーをコストで
            // 「ウェイトにする」ことはできません。
            // Verify active candidates exist before prompting — applies to
            // both self_cost and non-self_cost.
            if state_change == "wait" {
                let exclude_self = cost.filter().exclude_self.unwrap_or(false);
                let candidates = get_change_state_candidates(
                    gs,
                    target,
                    cost.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
                    cost.filter().group_names.as_deref(),
                    exclude_self,
                    cost.filter().self_cost.unwrap_or(false),
                        false,
                        Some("active"),
                        gs.activating_card,
                    );
                // 「メンバー2人をウェイトにしてもよい」 (PL!HS-bp8-020-L) names an
                // EXACT count: without `max`/`any_number` the cost cannot be
                // paid with fewer members, so the offer must not be made at all.
                // 「3人まで」 (PL!-pb1-008-P＋) carries both flags and stays a
                // ceiling, payable with any number ≥1.
                let required = cost.count.unwrap_or(1) as usize;
                let is_exact =
                    !cost.max.unwrap_or(false) && !cost.filter().any_number.unwrap_or(false);
                if candidates.is_empty() || (is_exact && candidates.len() < required) {
                    // No legal payment exists, so the offer is never made — and
                    // the effect must NOT run for free. Resolve the entry as a
                    // DECLINE, exactly like an answered `skip_optional_cost`
                    // (including any 「unless you pay」 alternative).
                    if let Some(entry) = gs.ability_queue.current_entry_mut() {
                        let alt = entry
                            .ability
                            .cost
                            .as_ref()
                            .and_then(|c| c.filter().alternative_effect.as_deref())
                            .cloned();
                        entry.effect_started = false;
                        // Verdict before mark (decline exception in the
                        // mark_cost_paid sequential guard).
                        entry.optional_cost_result = Some(false);
                        entry.mark_cost_paid();
                        if let Some(alt_effect) = alt {
                            entry.pending_actions = vec![alt_effect.clone()];
                        } else {
                            entry.pending_actions.clear();
                        }
                    }
                    // E11: this decline just recorded Some(false) — settle
                    // deferred binaries by verdict (discard) like
                    // skip_optional_cost does, or they leak past the resume.
                    self.settle_deferred_costs(gs, false)?;
                    return self.resume_pending_actions(gs);
                }
            }
        let cost_description = if state_change == "wait" {
            "Put this member to wait state"
        } else {
            "Pay cost"
        };
        let desc_ja = if state_change == "wait" {
            "このメンバーをレスト状態にする（支払う/スキップ）？".to_string()
        } else {
            "コストを支払う（支払う/スキップ）？".to_string()
        };
        self.emit_pay_skip_gate(
            gs,
            Some(ChoiceRoute::OptionalCost),
            format!("Pay optional cost: {}? (pay or skip)", cost_description),
            desc_ja,
            true,
            None,
        );
        return Ok(());
    }

        if state_change == "wait" {
            let count = cost.count.unwrap_or(1) as usize;
            let exclude_self = cost.filter().exclude_self.unwrap_or(false);
            let candidates = get_change_state_candidates(
                gs,
                target,
                cost.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
                cost.filter().group_names.as_deref(),
                exclude_self,
                cost.filter().self_cost.unwrap_or(false),
                true,
                Some("active"),
                gs.activating_card,
            );
            log::debug!("[CHANGE_STATE] candidates={:?}", candidates);

            // Q137: 「ウェイトにする」はアクティブ状態のメンバーをウェイト状態に
            // することを意味します。対象がいない場合、その行為自体が行われません。
            // For mandatory costs this means the cost cannot be paid.
            if candidates.is_empty() {
                return Err("No matching members on stage to change state".to_string());
            }
            // Exact-count guard (see the optional-gate above): 「2人」 needs two
            // candidates; only a 「…まで」 ceiling may be paid short.
            let is_exact = !cost.max.unwrap_or(false) && !cost.filter().any_number.unwrap_or(false);
            if is_exact && candidates.len() < count {
                return Err(format!(
                    "Not enough members to pay the exact wait cost ({} < {})",
                    candidates.len(),
                    count
                ));
            }

            if candidates.len() <= count {
                for &card_id in &candidates {
                    log::debug!(
                        "[TRACE_COST_WAIT] setting card {} to wait, stage before={:?}",
                        card_id,
                        gs.player1.stage.stage
                    );
                    gs.set_orientation(card_id, "wait");
                    gs.last_cost_waited_members.push(card_id);
                }
            } else {
                let desc_ja = format!("ウェイトにするステージメンバーを{}体選択", count);
                self.awaiting.choice = Some(
                    Choice::select_cards(
                        ZoneId::Stage.to_str(),
                        count,
                        format!("Select {} stage member(s) to wait", count),
                        false,
                    )
                    .description_ja(Some(desc_ja))
                    .card_type(cost.filter().card_type.as_ref().map(|s| s.to_string()))
                    .is_select_action(true)
                    .target_player_id(Some(cost.target.as_deref().unwrap_or("self").to_string()))
                    .build(),
                );
                self.awaiting.stage_select
                    .begin(crate::ability::types::StageSelectIntent::ChangeStateWait);
                return Ok(());
            }
        }
        Ok(())
    }

    /// E6 extraction: the `SequentialCost` arm of `pay_cost_inner`
    /// (validate-all, binary-subcost deferral, choice yield/resume).
    fn pay_sequential_cost(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
    ) -> Result<(), String> {
        if let Some(costs) = cost.actions() {
            let start_idx =
                gs.ability_queue
                    .current_entry()
                    .map_or(0, |e| e.cost_paid_index) as usize;
            for cost_item in &costs[start_idx..] {
                if let Err(e) = self.validate_cost(gs, cost_item) {
                    return Err(format!("Cannot pay sequential cost: {}", e));
                }
            }
            let whole_cost_optional = cost.optional.unwrap_or(false);
            let mut had_binary_auto_pay = false;
            for i in start_idx..costs.len() {
                let sub_cost = &costs[i];
                // An unpayable optional reveal settles the whole
                // 「〜してもよい」 cost as declined. Do not fall through
                // to the later sub-costs after the auto-decline.
                if whole_cost_optional && auto_decline_optional_reveal(gs, sub_cost) {
                    return Ok(());
                }
                // Rule 9.4.2.2: costs execute in order.
                // Binary sub-costs (pay_energy w/ fixed count, change_state w/
                // self_cost=true) that are optional AND precede a choice-based
                // sub-cost are auto-paid without a "pay or skip" prompt.
                // The choice sub-cost's skip handles skipping the entire cost.
                let is_binary =
                    sub_cost.optional.unwrap_or(false) && has_skip_prompt(sub_cost);
                let has_choice_ahead =
                    (i + 1..costs.len()).any(|j| !has_skip_prompt(&costs[j]));
                if is_binary && has_choice_ahead {
                    // If a deferred optional PayEnergy sub-cost cannot
                    // be paid (e.g. E2 + discard 1 with <2 active
                    // energy), auto-decline the whole optional cost now
                    // instead of opening a doomed hand SelectCard prompt.
                    if sub_cost.action == ActionType::PayEnergy {
                        let energy_needed = sub_cost.filter().energy_count.unwrap_or(0);
                        let target = sub_cost.target.as_deref().unwrap_or("self");
                        let Some(seq_player) = gs.try_resolve_target_player(target) else {
                            return Err(format!(
                                "unresolvable target '{target}' — refusing (wrong-player guard)"
                            ));
                        };
                        let active_energy = seq_player.energy_zone.active_count();
                        if energy_needed > 0 && active_energy < energy_needed {
                            log::debug!(
                                "[COST_AUTO_DECLINE] deferred optional PayEnergy unpayable: need={} have={}",
                                energy_needed,
                                active_energy
                            );
                            self.discard_deferred_costs();
                            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                                // Verdict before mark (decline exception in
                                // the mark_cost_paid sequential guard).
                                entry.optional_cost_result = Some(false);
                                entry.mark_cost_paid();
                            }
                            return Ok(());
                        }
                    }
                    let mut auto = crate::Arc::new((**sub_cost).clone());
                    crate::Arc::make_mut(&mut auto).set_optional(Some(false));
                    self.awaiting.deferred.push_deferred_cost(auto);
                    had_binary_auto_pay = true;
                } else {
                    self.pay_cost(gs, sub_cost)?;
                }
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.cost_paid_index = (i + 1).u8_count();
                }
                if self.awaiting.choice.is_some() {
                    // If we auto-paid binary costs before this choice, override
                    // the choice description to show the combined cost.
                    if had_binary_auto_pay {
                        let combined_en =
                            crate::ability::describe::describe_sequential_cost_en(costs, i);
                        let combined_ja =
                            crate::ability::describe::describe_sequential_cost_ja(costs, i);
                        if let Some(ref mut choice) = self.awaiting.choice {
                            choice.set_description(combined_en.clone());
                            choice.set_bilingual_descriptions(
                                Some(combined_en),
                                Some(combined_ja),
                            );
                        }
                    }
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Offer only the choice-condition branches payable right now; the
    /// resolver re-derives the same filtered list, so indices mate.
    fn pay_cost_choice_condition(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
    ) -> Result<(), String> {
        let texts: Vec<String> = cost
            .compound_branch()
            .and_then(|c| c.actions.as_ref())
            .map(|o| {
                o.iter()
                    .filter(|opt| Self::choice_cost_branch_payable(gs, opt, gs.activating_card))
                    .map(|opt| opt.text.to_string())
                    .collect()
            })
            .unwrap_or_default();
        if texts.is_empty() {
            // Auto abilities reach payment without the activation-time
            // validation, so an all-unpayable choice can still arrive
            // here. Offering zero options would soft-lock the prompt;
            // refuse like the other unpayable leaf costs instead.
            log::warn!("[CHOICE_COST] no payable branch to offer — refusing payment");
            return Err("No payable option in choice cost".to_string());
        }
        self.awaiting.choice = Some(Choice::SelectTarget {
            target: "choice_condition".to_string(),
            description: format!("Choose cost option: {}", texts.join(" OR ")),
            description_en: Some(format!("Choose cost option: {}", texts.join(" OR "))),
            description_ja: Some(format!(
                "コストオプションを選択: {}",
                texts.join(" または ")
            )),
            allow_skip: false,
            options: Some(texts),
        });
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::ChoiceCost);
        }
        Ok(())
    }

    /// Offer the any-number energy payment one card at a time (skippable).
    /// Returns `true` when handled (caller must return): either nothing was
    /// payable (recorded as a skip) or the selection prompt is now queued.
    fn offer_any_number_energy_payment(
        &mut self,
        gs: &mut GameState,
        target: &str,
    ) -> Result<bool, String> {
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let active_count = player.energy_zone.active_count();
        if active_count == 0 {
            // No energy to pay — treat as skip
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.mark_cost_paid();
                entry.optional_cost_result = Some(false);
            }
            let pp = gs.player_prefix_id().clone();
            gs.push_rule_log_fmt(format_args!(
                "{}: [[log_cost_skip:reason=no_active_energy,need=any,active=0]]",
                pp
            ));
            return Ok(true);
        }
        // Show active energy cards for selection (one by one with skip).
        // Waited cards are never offerable for payment — only the
        // active prefix (see active_energy_indices).
        let filtered_indices = util::active_energy_indices(player);
        self.awaiting.choice = Some(
            Choice::select_cards(
                ZoneId::Energy.to_str().to_string(),
                0,
                format!(
                    "Select energy card to pay (active: {}). Skip when done",
                    active_count
                ),
                true,
            )
            .description_ja(Some(format!(
                "エネルギーカードを選択（アクティブ: {}）完了でスキップ",
                active_count
            )))
            .filtered_indices(Some(filtered_indices))
            .target_player_id(Some(target.to_string()))
            .build(),
        );
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::OptionalCost);
        }
        Ok(true)
    }

    fn pay_cost_energy(&mut self, gs: &mut GameState, cost: &AbilityEffect) -> Result<(), String> {
        let energy = cost.filter().energy_count.unwrap_or(0);
        let target = cost.target.as_deref().unwrap_or("self");
        let optional = cost.optional.unwrap_or(false);
        let any_number = cost.filter().any_number.unwrap_or(false);
        // 「EをNつまで支払ってもよい」 is an any-number payment with a cap: the
        // player picks how many (1..=N) from the one-by-one selection. Routed
        // only through the yes/no gate below, the engine paid exactly one
        // energy and the printed maximum was unreachable (PL!SP-bp4-022-N).
        let capped = cost.max.unwrap_or(false);
        let is_activation = self.current_ability_is_activation();

        if (any_number || capped) && (optional || !is_activation) {
            if self.offer_any_number_energy_payment(gs, target)? {
                return Ok(());
            }
        }

        if optional && !is_activation {
            let Some(player) = gs.try_resolve_target_player(target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            let active = player.energy_zone.active_count();
            if active < energy {
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.mark_cost_paid();
                    entry.optional_cost_result = Some(false);
                }
                let pp = gs.player_prefix_id().clone();
                gs.push_rule_log_fmt(format_args!(
                    "{}: [[log_cost_skip:reason=insufficient_energy,need={},active={}]]",
                    pp, energy, active
                ));
                return Ok(());
            }
            self.emit_pay_skip_gate(
                gs,
                Some(ChoiceRoute::OptionalCost),
                format!("Pay {} energy (or skip)?", energy),
                format!("{}エネルギー支払う（スキップ可）？", energy),
                true,
                None,
            );
            return Ok(());
        }

        if gs.baton_touch_zero_cost && energy > 0 {
            log::debug!(
                "Skipping pay_energy cost of {} due to baton touch zero cost",
                energy
            );
            return Ok(());
        }

        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };

        if energy > 0 {
            player.energy_zone.pay_energy(energy)?
        }
        // Energy-count constants (「エネルギーがちょうどN枚あるかぎり」)
        // are live state — re-evaluate right after the payment.
        gs.recalculate_constants();
        Ok(())
    }

    fn pay_cost_energy_condition(
        &mut self,
        gs: &mut GameState,
        cost: &AbilityEffect,
    ) -> Result<(), String> {
        let count = cost.count.unwrap_or(1) as usize;
        let target = cost.target.as_deref().unwrap_or("self");
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        if player.energy_zone.cards.len() < count {
            return Err(format!(
                "Not enough energy cards: need {}, have {}",
                count,
                player.energy_zone.cards.len()
            ));
        }
        for _ in 0..count {
            // Pop from the end; remove_at keeps the counter honest about
            // whether the popped card was active (old code blindly
            // decremented even for waited cards).
            if player.energy_zone.cards.is_empty() {
                break;
            }
            let tail = player.energy_zone.cards.len() - 1;
            if let Some(card) = player.energy_zone.remove_at(tail) {
                player.energy_deck.add_card(card);
            }
        }
        Ok(())
    }

    /// Auto-reveal every candidate when the cost is mandatory, count-explicit
    /// and exactly satisfiable — no prompt needed. Returns `true` when applied.
    fn auto_reveal_all_cost_cards(
        &mut self,
        gs: &mut GameState,
        target: &str,
        card_ids: &[i16],
    ) -> bool {
        let cost_source = gs.current_ability_source_card_id();
        let cost_owner = util::target_player_index(target, gs.ability_master_id());
        for &card_id in card_ids {
            gs.push_revealed_card(
                card_id,
                cost_source,
                false,
                cost_owner,
                crate::game_state::RevealType::Cost,
            );
            gs.push_revealed_cost_card(
                card_id,
                cost_source,
                false,
                cost_owner,
                crate::game_state::RevealType::Cost,
            );
        }
        let effect_uses_selected = gs
            .entry_effect()
            .as_ref()
            .is_some_and(|effect| util::effect_uses_selected_cards(effect))
            || gs
                .ability_queue
                .current_entry()
                .and_then(|entry| entry.ability.effect.as_deref())
                .is_some_and(util::effect_uses_selected_cards);
        if effect_uses_selected {
            self.selection.cards = card_ids.iter().copied().collect();
        }
        true
    }

    fn pay_cost_reveal(&mut self, gs: &mut GameState, cost: &AbilityEffect) -> Result<(), String> {
        let source = cost.source_str().unwrap_or(ZoneId::Hand.to_str());
        let target = cost.target.as_deref().unwrap_or("self");
        let card_type = cost.filter().card_type.as_ref().map(|s| s.to_string());
        // 「このカードを手札から公開する」 names the activating card
        // itself. The encoder carries that as `self_cost`, not an
        // explicit `count`, so the generic hand filter below saw no
        // candidates and rejected the whole ability with
        // "No cards to reveal" (PL!N-bp8-008-P エマ・ヴェルデ).
        let self_reveal = cost.filter().self_cost.unwrap_or(false);
        let self_card = gs.current_ability_source_card_id();

        // One shared candidate filter keeps pay-time validation and the
        // optional auto-decline in agreement about what is revealable.
        let card_ids = reveal_cost_candidates(gs, cost);

        let Some(reveal_player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        log::debug!(
            "[REVEAL_COST_SELF] self_reveal={} source_card={:?} activating={:?} hand={:?} candidates={:?}",
            self_reveal,
            self_card,
            gs.activating_card,
            reveal_player.hand.cards,
            card_ids
        );
        if card_ids.is_empty() {
            if auto_decline_optional_reveal(gs, cost) {
                return Ok(());
            }
            return Err("No cards to reveal".to_string());
        }

        let has_explicit_count = self_reveal || cost.count.is_some();
        let explicit_count = if self_reveal {
            1
        } else {
            cost.count.unwrap_or(1) as usize
        };
        log::debug!(
            "[REVEAL_COST] card_ids={:?} self_reveal={} has_explicit_count={} explicit_count={} group={:?} card_type={:?}",
            card_ids,
            self_reveal,
            has_explicit_count,
            explicit_count,
            cost.filter().group_names.as_deref(),
            card_type
        );

        if !cost.optional.unwrap_or(false)
            && has_explicit_count
            && card_ids.len() == explicit_count
        {
            self.auto_reveal_all_cost_cards(gs, target, &card_ids);
            return Ok(());
        }
        let group = cost.filter().group_names.as_deref()
            .as_ref()
            .and_then(|gn| gn.first().cloned());
        self.awaiting.choice = Some(
            Choice::select_cards(
                source.to_string(),
                if has_explicit_count {
                    explicit_count
                } else {
                    0
                },
                "Select cards to reveal from hand".to_string(),
                true,
            )
            .description_ja(Some("手札からカードを選択して公開".to_string()))
            .card_type(card_type.clone())
            .cost_limit(
                cost.filter().cost_limit,
                cost.filter().cost_limit_operator.map(|s| s.to_string()),
            )
            .cost_values(cost.filter().cost_values.as_ref().cloned())
            .group(group)
            .characters(cost.filter().characters.as_deref().cloned())
            .target_player_id(Some(
                cost.target.as_deref().unwrap_or("self").to_string(),
            ))
            .is_reveal(true)
            .build(),
        );
        Ok(())
    }

    fn pay_cost_inner(&mut self, gs: &mut GameState, cost: &AbilityEffect) -> Result<(), String> {
        let mut dbg = AbDebug::new();
        dbg.cost_pay(cost, true);
        match cost.action {
            // Rule 9.4.2 / Q234: Sequential cost — each sub-cost is paid in order.
            // Sub-costs are validated first (ALL must be payable), then paid one
            // by one. If any sub-cost creates a pending_choice, we yield and resume
            // from cost_paid_index on the next invocation.
            //
            // Q234: "Deck has only 2 cards, can I pay this cost?" → No.
            //   The cost requires drawing 3+ cards from deck. If the resource
            //   is insufficient, validate_cost rejects the entire cost.
            ActionType::SequentialCost => self.pay_sequential_cost(gs, cost),
            ActionType::ChoiceCondition => self.pay_cost_choice_condition(gs, cost),
            ActionType::MoveCards => self.pay_cost_move_cards(gs, cost),
            // Q144 / Q145 / Q183 / Q257: Change state cost (wait/rest)
            //
            // Q144: "Can I wait 1 member when only 1 eligible exists even
            //   though the ability says 'up to 2'?" → Yes. "Up to N" allows
            //   choosing any number ≤ N.
            //
            // Q145: "Can I activate an ability that waits a member when
            //   there are no eligible targets?" → Yes, as long as the cost
            //   is optional. The ability proceeds without effect.
            //
            // Q183: "Does change_state target my member or the opponent's?"
            //   → Always your own stage. "Select a member" without qualifier
            //   means your own stage.
            //
            // Q257: "Do I have to wait the member even if target is gone?"
            //   → Yes, if the cost is mandatory. Costs are paid regardless
            //   of whether the effect can resolve (Rule 9.4.2).
            ActionType::ChangeState => self.pay_cost_change_state(gs, cost),
            // Rule 5.9 / Rule 9.4.2 / Q215: Pay energy cost
            //
            // Rule 5.9: Paying N energy means tapping N active energy cards
            //   (changing them from active to wait state).
            //
            // Rule 9.4.2.3: If the required energy can't be paid (not enough
            //   active energy), the entire cost is impossible and the ability
            //   cannot activate. For optional costs, this means auto-skip.
            //
            // Q215: "Can I place wait-state energy under a member as cost?"
            //   → Yes, energy state (active/wait) doesn't restrict placement.
            //   However, pay_energy specifically only taps ACTIVE energy.
            ActionType::PayEnergy => self.pay_cost_energy(gs, cost),
            ActionType::EnergyCondition => self.pay_cost_energy_condition(gs, cost),
            ActionType::Reveal => self.pay_cost_reveal(gs, cost),
            ActionType::PlaceEnergyUnderMember => {
                self.execute_place_energy_under_member(gs, cost);
                Ok(())
            }
            ActionType::Custom => {
                if cost.destination == Some(ZoneId::UnderMember) {
                    self.execute_place_energy_under_member(gs, cost);
                }
                Ok(())
            }
            _ => {
                // Fail closed (D40): every corpus cost action has an arm
                // above, so an unhandled action reaching payment is a
                // parser gap. The pre-D40 silent Ok paid it for free.
                log::warn!(
                    "[COST_PAY] unhandled cost action {:?} — refusing payment",
                    cost.action
                );
                Err(format!("unhandled cost action {:?}", cost.action))
            }
        }
    }

    pub fn pay_cost(&mut self, gs: &mut GameState, cost: &AbilityEffect) -> Result<(), String> {
        let result = self.pay_cost_inner(gs, cost);
        if result.is_ok()
            && self.awaiting.choice.is_none()
            && crate::core::runtime_flags::logging_enabled()
        {
            let pp = gs.player_prefix_id().clone();
            let act_name = gs
                .activating_card
                .and_then(|id| gs.card_database.get_card(id))
                .map(|c| c.name.to_string());
            let cost_desc = cost.text.split("}}").last().unwrap_or(&cost.text).trim();
            gs.log_entry(
                format!(
                    "{pp} {}: [cost] {} ✓",
                    act_name.as_deref().unwrap_or(""),
                    cost_desc
                ),
                &pp,
                gs.activating_card,
                act_name,
                "cost",
            );
        }
        result
    }

    /// Run an accepted optional move-cost and mark the cost paid.
    ///
    /// Optionality is stripped before the move runs: left in place, the move
    /// would re-enter this same gate and ask the player again.
    fn accept_optional_move_cost(
        &mut self,
        gs: &mut GameState,
        cost: &crate::card::AbilityCost,
    ) -> Result<(), String> {
        let mut committed = cost.clone();
        committed.set_optional(Some(false));
        self.pay_cost_move_cards(gs, &committed)?;
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.mark_cost_paid();
            entry.optional_cost_result = Some(true);
        }
        gs.record_cost_paid();
        Ok(())
    }

    /// Settle a SKIP answer to the optional-cost prompt (Rule 9.4.2.2).
    fn skip_optional_cost(&mut self, gs: &mut GameState) -> Result<(), String> {
        // Rule 9.4.2.2: a skipped optional cost drops deferred binary
        // sub-costs (optional_cost_result=Some(false) below).
        log::debug!("[COST] optional cost skipped: discarding deferred_costs={}", self.awaiting.deferred.deferred_costs_len());
        self.discard_deferred_costs();
        self.awaiting.choice = None;
        self.awaiting.deferred.clear_energy_payment();
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.mark_cost_paid();
            // If the cost has an alternative_effect ("unless you pay"),
            // schedule it as a pending command so it fires after skip.
            let alt = entry
                .ability
                .cost
                .as_ref()
                .and_then(|c| c.filter().alternative_effect.as_deref());
            entry.effect_started = false;
            entry.optional_cost_result = Some(false);
            if let Some(alt_effect) = alt {
                entry.pending_actions = vec![alt_effect.clone()];
            } else {
                entry.pending_actions.clear();
            }
        }
        self.resume_pending_actions(gs)
    }

    /// Settle an energy prepayment recorded at gate time. Returns `true`
    /// when the prepayment was unpayable and the caller must resume (the
    /// remaining commands have already been cancelled here).
    fn settle_optional_energy_prepayment(&mut self, gs: &mut GameState) -> Result<bool, String> {
        if let Some(count) = self.awaiting.deferred.take_energy_payment() {
            let Some(player) = gs.try_resolve_target_player_mut("self") else {
                return Err(format!(
                    "unresolvable target 'self' — refusing (wrong-player guard)"
                ));
            };
            if player.energy_zone.active_count() >= count {
                player.energy_zone.pay_energy(count)?;
            } else {
                // Insufficient energy: clear remaining commands and return
                log::debug!("[COST] optional energy cost unpayable: discarding deferred_costs={}", self.awaiting.deferred.deferred_costs_len());
                self.discard_deferred_costs();
                self.in_flight.cancel_remaining_commands = true;
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.pending_actions.clear();
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Is the pending effect (or a pending action) a shared-gate move whose
    /// optional gate re-enters the resolver with the effect still pending?
    /// See `move_cards::optional_gate_source`; dedicated handlers like
    /// PlaceEnergyUnderMember manage their own optionality and must NOT be
    /// marked (double-executes otherwise).
    fn optional_gate_is_pending(gs: &GameState) -> bool {
        let gated_move = |a: &AbilityEffect| {
            a.source.is_some_and(Self::optional_gate_source)
                && matches!(
                    a.action,
                    ActionType::MoveCards | ActionType::Sequential
                )
        };
        gs.entry_effect().is_some_and(&gated_move)
            || gs
                .ability_queue
                .current_entry()
                .map(|e| e.pending_actions.iter().any(&gated_move))
                .unwrap_or(false)
    }

    /// Mark the accepted optional cost on the queue entry. On "pay" the
    /// gated-effect-move branch marks decided (conditional_choice) so the
    /// second pass executes instead of re-asking; its
    /// `optional_cost_result` resets to None because the cost is still
    /// OUTSTANDING until the player answers the follow-up — recording a
    /// payment there would let PL!-pb2-021-N's 自動 fire for a cost that
    /// was never settled, so `record_cost_paid` runs only when a cost was
    /// actually paid (`has_cost`).
    fn mark_optional_cost_accepted(gs: &mut GameState, has_cost: bool) {
        let is_gated_effect_move = Self::optional_gate_is_pending(gs);
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.mark_cost_paid();
            entry.optional_cost_result = Some(true);
            if !has_cost && is_gated_effect_move {
                entry.effect_started = false;
                entry.conditional_choice =
                    Some(ConditionalChoice::Str("pay_optional_cost".to_string()));
                entry.optional_cost_result = None;
            }
        }
        if has_cost {
            gs.record_cost_paid();
        }
    }

    /// Pay an accepted optional 「ウェイトにしてもよい」 cost. Returns `true`
    /// when paying needs a selection prompt (now queued in
    /// `awaiting.choice`) and the caller must stop here.
    fn pay_optional_wait_costs(
        &mut self,
        gs: &mut GameState,
        cost: &crate::card::AbilityCost,
    ) -> Result<bool, String> {
        if cost.filter().state_change.as_ref().map(|s| s.as_str()) != Some("wait") {
            return Ok(false);
        }
        if cost.filter().self_cost == Some(true) {
            if let Some(id) = gs.activating_card {
                // Q159: The card must be on stage to be put to wait.
                // When activated from discard (e.g. via activate_ability),
                // the card is not on stage, so the cost cannot be paid.
                let Some(self_player) = gs.try_resolve_target_player_mut("self") else {
                    return Err(format!(
                        "unresolvable target 'self' — refusing (wrong-player guard)"
                    ));
                };
                let on_stage = self_player.stage.stage.contains(&id);
                if !on_stage {
                    return Err("Cannot pay cost: member is not on stage".to_string());
                }
                // Q137: 「ウェイトにする」はアクティブ状態のメンバーをウェイト
                // 状態にすることを意味します。既にウェイト状態の場合、
                // その行為自体が行われません（Rule 1.3.2.1）。
                let already_waited = gs
                    .mods
                    .get_orientation_modifier(id)
                    .is_some_and(|o| o == "wait");
                if !already_waited {
                    gs.set_orientation(id, "wait");
                }
            }
            return Ok(false);
        }
        let target = cost.target.as_deref().unwrap_or("self");
        let count = cost.count.unwrap_or(1) as usize;
        let exclude_self = cost.filter().exclude_self.unwrap_or(false);
        let state_change_binding = cost.filter().state_change.as_ref().map(|s| s.as_str());
        let state_change = state_change_binding.unwrap_or("");

        let candidates = get_change_state_candidates(
            gs,
            target,
            cost.filter().card_type.as_ref().map(|ct| ct.as_card_str()),
            cost.filter().group_names.as_deref(),
            exclude_self,
            false,
            false,
            Some("active"),
            gs.activating_card,
        );

        // Q137 / Rule 1.3.2.1: No active members to wait — cost cannot be paid.
        if candidates.is_empty() {
            return Err("No matching members on stage to change state".to_string());
        }
        // Exact-count guard, same rule as pay_cost_change_state:
        // 「メンバー2人をウェイトにしてもよい」 needs two candidates;
        // only a 「…まで」 ceiling (max/any_number) may be paid short.
        let is_exact = !cost.max.unwrap_or(false) && !cost.filter().any_number.unwrap_or(false);
        if is_exact && candidates.len() < count {
            return Err(format!(
                "Not enough members to pay the exact wait cost ({} < {})",
                candidates.len(),
                count
            ));
        }

        if candidates.len() <= count {
            for &card_id in &candidates {
                if state_change == "wait" {
                    gs.set_orientation(card_id, "wait");
                    gs.last_cost_waited_members.push(card_id);
                } else if state_change == "rest" || state_change == "rested" {
                    gs.set_orientation(card_id, "rest");
                }
            }
            return Ok(false);
        }
        self.awaiting.choice = Some(
            Choice::select_cards(
                crate::ability::enums::ZoneId::Stage.to_str(),
                count,
                format!("Select {} stage member(s) to {}", count, state_change,),
                false,
            )
            .description_ja(Some(format!(
                "ステージのメンバーを{}人{}にする",
                count,
                crate::ability::describe::state_verb_ja(Some(state_change)),
            )))
            .card_type(cost.filter().card_type.as_ref().map(|s| s.to_string()))
            .group(cost.filter().group_names.as_deref().map(|v| v.join(",")))
            .target_player_id(Some(cost.target.as_deref().unwrap_or("self").to_string()))
            .is_select_action(true)
            .build(),
        );
        self.awaiting.stage_select
            .begin(crate::ability::types::StageSelectIntent::ChangeStateWait);
        Ok(true)
    }

    pub fn handle_optional_cost_payment(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        // Fresh cost-payment attempt: reset the by-this-cost wait tracking
        // (see pay_cost_change_state). A skip leaves the list empty so the
        // following effect draws nothing.
        gs.last_cost_waited_members.clear();
        if selected == "skip_optional_cost" || selected == "0" {
            return self.skip_optional_cost(gs);
        }
        // "pay_optional_cost" or "1" from select_option(1)
        self.awaiting.choice = None;
        if self.settle_optional_energy_prepayment(gs)? {
            return self.resume_pending_actions(gs);
        }
        let has_pending = gs.ability_queue.has_pending_actions();
        let has_cost = gs.entry_cost().is_some();
        Self::mark_optional_cost_accepted(gs, has_cost);
        if has_pending {
            return self.resume_pending_actions(gs);
        }
        if let Some(cost) = gs.entry_cost().cloned() {
            if let Some(energy) = cost.filter().energy_count {
                if energy > 0 {
                    let tgt = cost.target.as_deref().unwrap_or("self");
                    let Some(energy_player) = gs.try_resolve_target_player_mut(tgt) else {
                        return Err(format!(
                            "unresolvable target '{tgt}' — refusing (wrong-player guard)"
                        ));
                    };
                    energy_player.energy_zone.pay_energy(energy)?;
                }
            }
            if self.pay_optional_wait_costs(gs, &cost)? {
                return Ok(());
            }
            if let Some(result) = self.try_accept_optional_move_cost(gs, &cost) {
                return result;
            }
            // Handle sequential_cost sub-costs — pay each after user confirmed
            if self.pay_optional_sequential_subcosts(gs, &cost) {
                return Ok(());
            }
            log::debug!(
                "[OPT_COST] checking cost_type: {:?}, entry_cost: {:?}, entry_effect_action: {:?}",
                cost.action,
                gs.entry_cost().is_some(),
                gs.entry_effect().map(|e| e.action)
            );
            if cost.action == ActionType::PlaceEnergyUnderMember {
                self.execute_place_energy_under_member_non_optional(gs, &cost.0);
            }
        }
        self.awaiting.choice = None;
        self.execute_effect_after_optional_cost(gs);
        Ok(())
    }

    /// Run an accepted optional MOVE cost now. `Some(result)` when the
    /// cost's source is one of the gated set (stage | discard | deck
    /// bottom | energy→energy-deck); `None` when this arm does not apply.
    ///
    /// Both shapes are the same work with a different source:
    /// 「メンバーを控え室に置いてもよい：…」 and
    /// 「エネルギー置き場にあるエネルギー1枚をエネルギーデッキに置いても
    /// よい：…」. The player accepted, so run the move now with
    /// optionality stripped, or it loops back to this gate.
    fn try_accept_optional_move_cost(
        &mut self,
        gs: &mut GameState,
        cost: &crate::card::AbilityCost,
    ) -> Option<Result<(), String>> {
        if cost.action != ActionType::MoveCards {
            return None;
        }
        let source = ZoneId::from_str(cost.source_str().unwrap_or(""));
        let from_stage = source == Some(ZoneId::Stage);
        // A WAITROOM-sourced optional move (PL!-bp8-014-N 「控え室にある
        // ブレードハートを持たない『μ's』のメンバーカード2枚を…デッキの下に
        // 置いてもよい：カードを1枚引く」) is offered by
        // `gate_optional_zone_cost`, so accepting it must actually RUN the
        // move. Without this arm the player answers the yes/no, the gated
        // draw fires, and the two cards stay in the 控え室 — the cost was
        // charged in name only. Same set as the gate: stage | discard.
        let from_discard = source == Some(ZoneId::Discard);
        // 「デッキの一番下のカードを控え室に置いてもよい」 (PL!N-bp8-009-P
        // ab#1): accepting the gate must actually mill the bottom card,
        // or the following 「これにより控え室に置いたカードが…」 reads an
        // empty `preceding_moved` and the whole payoff is skipped.
        let from_deck_bottom = source == Some(ZoneId::DeckBottom);
        let energy_to_deck = source.is_some_and(|z| z.equivalent(&ZoneId::Energy))
            && cost.destination.map(|z| z.as_str()) == Some("energy_deck");
        if from_stage || from_discard || from_deck_bottom || energy_to_deck {
            log::debug!(
                "[OPT_ZONE_COST_GATE] accepted source={:?} dest={:?} cost_paid via accept_optional_move_cost",
                source,
                cost.destination.map(|z| z.as_str())
            );
            return Some(self.accept_optional_move_cost(gs, cost));
        }
        None
    }

    /// Pay each sub-cost of an accepted sequential optional cost. Returns
    /// `true` when a sub-cost queued a choice prompt and the caller must
    /// stop (the prompt is awaiting the player's answer).
    fn pay_optional_sequential_subcosts(
        &mut self,
        gs: &mut GameState,
        cost: &crate::card::AbilityCost,
    ) -> bool {
        if let Some(costs) = cost.actions() {
            for sub_cost in costs.iter().map(|b| b.as_ref()) {
                if sub_cost.filter().state_change.as_ref().map(|s| s.as_str()) == Some("wait")
                    && sub_cost.filter().self_cost == Some(true)
                {
                    if let Some(id) = gs.activating_card {
                        gs.set_orientation(id, "wait");
                    }
                } else if let Err(e) = self.pay_cost(gs, sub_cost) {
                    log::debug!("Warning: sub-cost payment error: {}", e);
                }
                if self.awaiting.choice.is_some() {
                    return true;
                }
            }
        }
        false
    }

    /// After an accepted optional cost, run the entry effect (or resume
    /// pending actions) exactly once.
    fn execute_effect_after_optional_cost(&mut self, gs: &mut GameState) {
        let is_effect_optional = gs.entry_choice_card_no() == Some(ChoiceRoute::OptionalCost);
        log::debug!(
            "[HANDLE_OPT_COST] entry_cost={:?} entry_effect={:?} effect_action={:?}",
            gs.entry_cost().and_then(|c| c.filter().state_change.as_ref().map(|s| s.as_str())),
            gs.entry_effect().map(|e| e.action),
            gs.entry_effect().map(|e| e.action)
        );
        log::debug!(
            "[HANDLE_OPT_COST2] entering if: entry_cost.is_some={}",
            gs.entry_cost().is_some()
        );
        let effect_started = gs
            .ability_queue
            .current_entry()
            .is_some_and(|e| e.effect_started);
        if gs.entry_cost().is_some() && !effect_started {
            log::debug!(
                "[HANDLE_OPT_COST2] inside if: entry_effect.is_some={}",
                gs.entry_effect().is_some()
            );
            if let Some(effect) = gs.entry_effect().cloned() {
                log::debug!(
                    "[HANDLE_OPT_COST2] calling execute_effect with action={}",
                    effect.action
                );
                // For PlaceEnergyUnderMember, call directly with optional=false
                // to avoid re-creating the optional cost choice (infinite loop).
                if effect.action == ActionType::PlaceEnergyUnderMember {
                    self.execute_place_energy_under_member_non_optional(gs, &effect);
                } else if let Err(e) = self.execute_effect(gs, &effect) {
                    log::debug!("Failed to execute effect after optional cost: {}", e);
                }
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.effect_started = true;
                }
            }
        } else if gs.ability_queue.has_pending_actions() {
            if let Err(e) = self.resume_pending_actions(gs) {
                log::debug!("Failed to execute action after optional: {}", e);
            }
        } else if is_effect_optional {
            if let Some(effect) = gs.entry_effect().cloned() {
                self.execute_place_energy_under_member_non_optional(gs, &effect);
            }
        }
    }

    /// Handle the "discard entire hand" optional cost choice
    /// (`pay_cost_all:discard_all`). `selected` is "1"/"pay_cost_all"
    /// to accept, "0"/"skip_optional_cost" to skip.
    pub fn handle_pay_cost_all_discard(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        self.awaiting.choice = None;
        self.awaiting.deferred.clear_energy_payment();
        let accepted = selected != "skip_optional_cost" && selected != "0";
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.mark_cost_paid();
            entry.optional_cost_result = Some(accepted);
        }
        if accepted {
            let cost = gs
                .ability_queue
                .current_entry()
                .and_then(|e| e.ability.cost.clone());
            let target_str = cost
                .as_ref()
                .and_then(|c| c.target.as_deref())
                .unwrap_or("self");
            let source = cost
                .as_ref()
                .and_then(|c| c.source_str())
                .unwrap_or("hand");
            let Some(player) = gs.try_resolve_target_player_mut(target_str) else {
                return Err(format!(
                    "unresolvable target '{target_str}' — refusing (wrong-player guard)"
                ));
            };
            let hand_ids: Vec<i16> = player.hand.take_all().into_iter().collect();
            player.waitroom.add_cards(hand_ids.iter().copied());
            for &cid in &hand_ids {
                // Cost payment ⇒ effect_only=false (mirrors choice.rs:544).
                // 「カードの効果によって」 triggers must not see cost moves
                // as effect-caused; costs are player actions, not effects.
                gs.push_movement_event(cid, source, "discard", None, target_str, false);
            }
        }
        // Rule 9.4.2.2: settle deferred binary sub-costs with the verdict.
        if accepted {
            log::debug!("[COST] pay-cost-all accepted: paying deferred_costs={}", self.awaiting.deferred.deferred_costs_len());
            self.pay_deferred_costs(gs)?;
        } else {
            log::debug!("[COST] pay-cost-all skipped: discarding deferred_costs={}", self.awaiting.deferred.deferred_costs_len());
            self.discard_deferred_costs();
        }
        // After the optional cost is settled, only execute the ability's effect
        // if the cost was paid. Per the colon-gated pattern ("may discard X:
        // draw Y"), skipping the optional cost means the effect does not run.
        self.awaiting.choice = None;
        if accepted {
            let effect_started = gs
                .ability_queue
                .current_entry()
                .is_some_and(|e| e.effect_started);
            if gs.entry_cost().is_some() && !effect_started {
                if let Some(effect) = gs.entry_effect().cloned() {
                    if effect.action == ActionType::PlaceEnergyUnderMember {
                        self.execute_place_energy_under_member_non_optional(gs, &effect);
                    } else if let Err(e) = self.execute_effect(gs, &effect) {
                        log::debug!(
                            "Failed to execute effect after all-hand discard cost: {}",
                            e
                        );
                    }
                    if let Some(entry) = gs.ability_queue.current_entry_mut() {
                        entry.effect_started = true;
                    }
                }
            } else if gs.ability_queue.has_pending_actions() {
                if let Err(e) = self.resume_pending_actions(gs) {
                    log::debug!(
                        "Failed to execute action after all-hand discard cost: {}",
                        e
                    );
                }
            }
        }
        Ok(())
    }
}

