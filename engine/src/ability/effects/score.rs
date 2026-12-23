use super::super::enums::ZoneId;
use super::super::resolver::AbilityResolver;
use super::super::util;
use crate::card::{AbilityEffect, CardDatabase};
use crate::core::constants::CountCast;
use crate::game_state::GameState;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use smallvec::SmallVec;
///
/// `max` means the requirement is a ceiling rather than an increment, so each
/// qualifying unit is worth 1 instead of the stated value.
pub(crate) fn per_unit_base(max: bool, value: u8) -> u8 {
    if max {
        1
    } else {
        value
    }
}

/// How many units a 「〜Nにつき」 requirement counts, after the per-unit divisor
/// and the optional repeat cap.
pub(crate) fn capped_units(total: u8, per_unit_count: u8, repeat_limit: Option<u8>) -> u8 {
    let units = total / per_unit_count.max(1);
    match repeat_limit {
        Some(cap) => units.min(cap),
        None => units,
    }
}

/// The zone a per-unit requirement counts cards in. Anything unrecognised means
/// the stage, which is where members live.
pub(crate) fn per_unit_source_cards(player: &crate::player::Player, location: Option<&str>) -> Vec<i16> {
    match location {
        Some("success_live_zone") | Some("success_live_card_zone") => {
            player.success_live_card_zone.cards.to_vec()
        }
        Some("live_card_zone") | Some("live_zone") => player.live_card_zone.cards.to_vec(),
        _ => player
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .copied()
            .collect(),
    }
}

/// 「自分が持つ余剰ハートの heart02 2つにつき」 counts SURPLUS HEARTS, which
/// are not cards: no zone tally can see them. Their per-colour breakdown lives
/// on the performance snapshot written before ライブ成功時 abilities fire —
/// the same source `ConditionContext::count_surplus_heart` reads (Q174).
///
/// Without a colour filter, the engine's own surplus counters are the source
/// of truth. A colour filter with no snapshot is NOT silently widened to all
/// colours: that would score every surplus heart on the board. It fails
/// closed with a warning instead.
pub(crate) fn surplus_heart_count_for(
    gs: &GameState,
    player: &crate::player::Player,
    colors: &[String],
) -> u8 {
    if !colors.is_empty() {
        if !gs.live_surplus_ready_this_turn {
            log::warn!(
                "[SCORE_SURPLUS] per-colour surplus requested before live \
                 clearance; no snapshot available, counting 0"
            );
            return 0;
        }
        return gs
            .performance_snapshots
            .iter()
            .find(|snap| snap.player_id == player.id)
            .map(|snap| {
                colors
                    .iter()
                    .map(|hc| {
                        snap.surplus_hearts[crate::card::parse_heart_color(hc).index()]
                    })
                    .fold(0u8, u8::saturating_add)
            })
            .unwrap_or_else(|| {
                log::warn!(
                    "[SCORE_SURPLUS] no performance snapshot for {} with colours {:?}",
                    player.id,
                    colors
                );
                0
            });
    }
    if player.id == gs.player1.id {
        gs.self_live_surplus_count
    } else {
        gs.opponent_live_surplus_count
    }
}

/// How many units a per-unit `modify_score` requirement counts, resolving the
/// effective zone and the `"paid_energy"` / `"surplus_heart"` special cases.
/// Shared by the live-total and per-card paths, which otherwise duplicate the
/// whole block.
#[allow(clippy::too_many_arguments)]
pub(crate) fn per_unit_matching_count(
    player: &crate::player::Player,
    card_db: &CardDatabase,
    effect: &AbilityEffect,
    filter: &util::CardFilter,
    heart_colors: &[String],
    per_unit_type_str: Option<&str>,
    location: Option<&str>,
    orientation_modifiers: &crate::HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    last_energy: u8,
    // 「これによりウェイトにしたメンバー1人につき」: members waited by the cost
    // step that just resolved, recorded by the change_state cost handler.
    // Read by the caller from `gs.last_cost_waited_members` (same reason as
    // `last_energy`/`revealed`: the counting below holds a borrow of `player`).
    cost_waited: u8,
    // The owner-scoped reveal buffer, resolved by the caller because the reveal list
    // lives on the `GameState` and not on `player` (see `revealed_cards_of`).
    revealed: &[i16],
    // Surplus hearts likewise live on `GameState` (performance snapshots), and
    // the per-card path below holds a MUTABLE borrow of it while counting.
    // Resolve once in the caller and pass the number in.
    surplus_heart_count: Option<u8>,
) -> u8 {
    // 「これによりウェイトにしたメンバー1人につき」 counts the members waited BY
    // THIS COST, not a stage tally. The generic tally below counts every
    // matching member on stage regardless of orientation or group filter:
    // PL!N-sd2-027-P with 1 虹ヶ咲 + 1 non-group member granted +2 after
    // waiting only the 虹ヶ咲 one, and a pre-waited member inflated it too.
    if effect.per_unit_source_any() == Some("this_cost_waited") {
        log::debug!("[PER_UNIT_this_cost_waited] cost_waited={}", cost_waited);
        return cost_waited;
    }
    // Special pseudo-zones like "heart_colors" come from per_unit_type and take
    // priority; otherwise `location` overrides the zone (e.g. EMOTION has
    // per_unit_type="card" but location="success_live_zone").
    let effective_per_unit_zone = match per_unit_type_str {
        Some("heart_colors") => per_unit_type_str,
        _ => location.or(per_unit_type_str),
    };
    // 「エールにより公開された…N枚につき」 counts the REVEAL buffer, which lives on
    // the `GameState` and therefore cannot be reached through `player` or
    // `zone_cards`. Falling through would hand the zone to `per_unit_zone`, which
    // knows no reveal zone and returns `None` — and `None` is read as "count 1".
    // See docs/FINDINGS.md PUZ.
    if effective_per_unit_zone == Some("revealed_cards") {
        return util::count_filtered(revealed, card_db, filter, heart_colors, false);
    }
    // 「自分のステージのメンバーとエールにより公開された自分のメンバーカードの
    // 中にある、名前の異なる…1人につき」 counts the UNION of the stage and the
    // reveal buffer. The filter's `distinct` then keeps one unit per NAME across
    // both halves, which is exactly what 「名前の異なる」 asks for. Before this the
    // zone was `member` (stage only) and every revealed member was dropped.
    // See docs/FINDINGS.md PUZ.
    if effective_per_unit_zone == Some("stage_and_revealed_cards") {
        let mut cards: Vec<i16> = util::zone_cards(player, ZoneId::Stage.to_str())
            .iter()
            .copied()
            .filter(|&id| id != -1)
            .collect();
        cards.extend_from_slice(revealed);
        return util::count_filtered(&cards, card_db, filter, heart_colors, false);
    }
    if effective_per_unit_zone == Some("surplus_heart") {
        // PL!N-bp8-029-L Circle of Love: 「余剰ハートの heart02 2つにつき」.
        // Not a card zone and not an energy cost — the count was resolved from
        // the performance snapshot by the caller.
        surplus_heart_count.unwrap_or(0)
    } else if effective_per_unit_zone == Some("paid_energy") {
        // `paid_energy` = the generic 「Nつにつき」 counter applied to an energy
        // cost: the number of energy paid in the current cost step.
        log::debug!("[PER_UNIT_paid_energy] last_cost_energy_count={}", last_energy);
        last_energy
    } else {
        util::resolve_per_unit_count(
            true,
            effective_per_unit_zone,
            player,
            card_db,
            filter,
            heart_colors,
            effect.state_any(),
            orientation_modifiers,
            None,
        )
    }
}

/// Which cards count as one unit toward a 「〜1人につき」 requirement.
///
/// The criteria are cumulative and each is optional, which is why they are
/// gathered once into a value instead of being re-tested at each filter site.
pub(crate) struct PerUnitFilter<'a> {
    /// The activating card never counts against itself.
    pub(crate) exclude_self: bool,
    pub(crate) group: Option<&'a str>,
    /// Duplicate-named members count once (「名前の異なる『X』のメンバー1人につき」).
    pub(crate) distinct_names: bool,
    /// `appeared_or_moved_this_turn` requires the card to have moved or appeared.
    pub(crate) timing_condition: Option<&'a str>,
    /// Members whose ENTIRE printed heart set is in this list do not count.
    pub(crate) exclude_heart_colors: &'a [String],
}

impl PerUnitFilter<'_> {
    /// Does `card_id` count as one unit? `seen_names` carries the
    /// already-counted names across calls for the distinct-names rule.
    pub(crate) fn accepts(
        &self,
        gs: &GameState,
        card_db: &CardDatabase,
        card_id: i16,
        seen_names: &mut crate::HashSet<String>,
    ) -> bool {
        if self.exclude_self && gs.activating_card == Some(card_id) {
            return false;
        }
        if let Some(g) = self.group {
            if !util::card_matches_group_str(card_db, card_id, Some(g)) {
                return false;
            }
        }
        if self.distinct_names && !Self::claim_distinct_name(card_db, card_id, seen_names) {
            return false;
        }
        if self.timing_condition == Some("appeared_or_moved_this_turn")
            && !gs.has_card_moved_this_turn(card_id)
            && !gs.has_card_appeared_this_turn(card_id)
        {
            return false;
        }
        self.exclude_heart_colors.is_empty()
            || !Self::heart_set_all_excluded(card_db, card_id, self.exclude_heart_colors)
    }

    /// Claim `card_id`'s name, so a duplicate-named member is counted once.
    pub(crate) fn claim_distinct_name(
        card_db: &CardDatabase,
        card_id: i16,
        seen_names: &mut crate::HashSet<String>,
    ) -> bool {
        let Some(card) = card_db.get_card(card_id) else {
            return false;
        };
        // `name_key.replace('&', "|")` is exactly `card_name_parts().join("|")`
        // — split on '&', re-join with '|' — in ONE allocation instead of a
        // temporary Vec plus the String. This runs per member when counting
        // distinct names for score. `name_key` always yields at least one part
        // for a card that exists, so the old empty-parts fallback was dead.
        let key = card.name_key.replace('&', "|");
        seen_names.insert(key)
    }

    /// A member whose every printed heart is excluded does not count, so a
    /// member with one surviving colour still does.
    pub(crate) fn heart_set_all_excluded(
        card_db: &CardDatabase,
        card_id: i16,
        excluded: &[String],
    ) -> bool {
        card_db
            .get_card(card_id)
            .and_then(|card| card.base_heart.as_ref())
            .is_some_and(|base| {
                base.hearts
                    .keys()
                    .all(|hc| excluded.iter().any(|exc| &hc.to_string() == exc))
            })
    }
}

/// A 「元のスコアがN以上」 qualifier on a required-heart modification.
pub(crate) struct OriginalScoreFilter<'a> {
    pub(crate) enabled: bool,
    pub(crate) count: Option<u8>,
    pub(crate) operator: Option<&'a str>,
}

impl OriginalScoreFilter<'_> {
    /// Does `card_id` clear the original-score threshold? A card with no score,
    /// or a threshold the text did not fully state, is not filtered out.
    pub(crate) fn accepts(&self, db: &CardDatabase, card_id: i16) -> bool {
        if !self.enabled {
            return true;
        }
        let (Some(score), Some(threshold), Some(op)) = (
            db.get_card(card_id).and_then(|c| c.score),
            self.count,
            self.operator,
        ) else {
            return true;
        };
        crate::ability::util::compare_counts(Some(op), score, threshold)
    }
}



impl AbilityResolver {
    pub fn execute_modify_score(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let operation = effect.operation_typed_or(crate::card::Operation::Add);
        let value: u8 = effect.value_any().unwrap_or(0);
        let target = effect.target_name().to_string();
        let duration = effect.duration_any().map(|s| s.to_string());
        let card_type_filter = effect
            .card_type_any()
            .map(|ct| ct.as_card_str().to_string());
        let group_filter = effect.group_name().map(|s| s.to_string());
        let per_unit = effect.per_unit_any().unwrap_or(false);
        let per_unit_count_val = effect.per_unit_count_any().unwrap_or(1);
        let per_unit_type_str = effect.per_unit_type_any().map(|s| s.to_string());
        let location = effect.location_any().map(|s| s.to_string());
        let effect_constraint = effect.effect_constraint_any().map(|s| s.to_string());
        let self_target = effect.is_self_target();
        let heart_colors = effect.heart_colors_any();
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
            && crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) { log::debug!("[SCORE_DIAG] execute_modify_score called: value={} target={} op={} condition={:?}",
                value,
                target,
                operation.as_str(),
                effect.condition.is_some()); }
        let card_db = self.card_db();
        let exclude_self_id = if effect.exclude_self_any().unwrap_or(false) {
            gs.activating_card
        } else {
            None
        };

        let is_live_total = target == "live_total";
        // live_total is effect-scoped to the live owner (self), not a literal player id.
        let resolved_target = if is_live_total { "self" } else { target.as_str() };
        // `performance_snapshots` lives on GameState, and the per-card path
        // below holds a MUTABLE player borrow while it counts. Resolve the
        // surplus-heart total once, here, before that borrow exists.
        let surplus_heart_count = (per_unit_type_str.as_deref() == Some("surplus_heart"))
            .then_some(())
            .and_then(|()| gs.try_resolve_target_player(resolved_target))
            .map(|player| surplus_heart_count_for(gs, player, effect.per_unit_heart_colors_any()));
        let orientation_modifiers = gs.mods.orientation_modifiers.clone();
        let last_energy = gs.mods.last_cost_energy_count;
        let cost_waited = gs.last_cost_waited_members.len() as u8;
        let has_floor = is_live_total
            && (effect.effect_constraint_any() == Some("min:0")
                || effect.score_floor_any().is_some());
        if is_live_total {
            return self.execute_modify_score_live_total(
                gs,
                effect,
                resolved_target,
                has_floor,
                &orientation_modifiers,
                last_energy,
                cost_waited,
                surplus_heart_count,
                exclude_self_id,
            );
        }
        // The reveal buffer lives on the `GameState`, and the block below holds a
        // MUTABLE borrow of it, so the owner-scoped list is resolved first.
        let revealed_self = util::revealed_cards_of(gs, resolved_target);
        let (live_card_ids, final_value) = {
            let Some(player) = gs.try_resolve_target_player_mut(resolved_target) else {
                return Err(format!(
                    "unresolvable target '{resolved_target}' — refusing (wrong-player guard)"
                ));
            };

            // Use CardFilter::from_effect (not filter_subset) so that
            // need_heart_total, need_heart_operator, and other condition
            // fields are included in the filter.  filter_subset() drops
            // these fields intentionally — it's a minimal set for simple
            // lookups — but modify_score + per_unit needs the full filter
            // for accurate per-unit counting (e.g. 絶対的LOVER counts only
            // Liella! members with ≥4 hearts per Q149 rules).
            let mut filter = util::CardFilter::from_effect(effect);
            if let Some(ref ct) = card_type_filter {
                filter.card_type = Some(ct.as_str());
            }
            if let Some(ref g) = group_filter {
                filter.group = Some(g.as_str());
            }
            filter.exclude_self = exclude_self_id;

            // Target selection uses a filter WITHOUT negation: card_property +
            // negation on a modify_score describe the per-unit COUNT predicate
            // (e.g. "ブレードハートを持たない...2枚につき"), not which members
            // RECEIVE the modifier. Negated targets would wrongly exclude the
            // recipients (shiki: kanon has blade_heart, still gets the score).
            let mut target_filter = filter.clone();
            target_filter.negation = false;
            target_filter.card_property = None;

            let final_value = if per_unit {
                let matching_count = per_unit_matching_count(
                    player,
                    &card_db,
                    effect,
                    &filter,
                    heart_colors,
                    per_unit_type_str.as_deref(),
                    location.as_deref(),
                    &orientation_modifiers,
                    last_energy,
                    cost_waited,
                    &revealed_self,
                    surplus_heart_count,
                );
                // per_unit_count: apply value once per N units (e.g. 4 energy = +1)
                value * capped_units(matching_count, per_unit_count_val, effect.repeat_limit_any())
            } else {
                value
            };

            // A self-targeted score goes on 「このカード」, i.e. the activating
            // card, whatever the per-unit COUNT predicate filters. pb2-039 counts
            // 「名前の異なる『μ's』のメンバー」 (card_type: member_card) but pays
            // 「このカードのスコアを＋１する」 to a LIVE, so the member-only pool
            // below could never contain the recipient and the computed +N was
            // applied to nobody. Do not let a count predicate shape the
            // recipient pool.
            let candidate_ids: SmallVec<[i16; 8]> = if self_target {
                self.session.activating_card_id.into_iter().collect()
            } else {
                match card_type_filter.as_deref() {
                    Some("member_card") => util::matching_ids(
                        util::zone_cards(player, ZoneId::Stage.to_str()),
                        &card_db,
                        &target_filter,
                        true,
                    )
                    .into(),
                    _ => {
                        let mut ids: SmallVec<[i16; 8]> = player
                            .live_card_zone
                            .cards
                            .iter()
                            .chain(player.success_live_card_zone.cards.iter())
                            .copied()
                            .collect();
                        ids.extend(player.stage.stage.iter().filter(|&&id| id != -1).copied());
                        // A card id names ONE physical card, but the chain above can see
                        // the same id twice — a live being performed is both the live card
                        // and, once it has succeeded, an entry in the success live card
                        // zone. Without this the pool holds that card twice and a
                        // self-targeted effect applies once per occurrence:
                        // 「このカードのスコアを＋１する」 (PL!-pb2-041-L) scored +2 from a
                        // single activation. Order-preserving dedup keeps the first hit.
                        // `crate::HashSet` is `hashbrown::HashSet<_, PspHasher>` on
                        // `no_std` targets, which has no hasher-free constructor.
                        // `with_capacity_and_hasher(n, Default::default())` is the
                        // one spelling that is the same call in both
                        // configurations: on std it is exactly `with_capacity(n)`
                        // (`RandomState::default() == RandomState::new()`), so the
                        // capacity — and therefore the iteration order the engine
                        // depends on — is unchanged.
                        let cap = ids.len();
                        let mut seen: crate::HashSet<i16> =
                            crate::HashSet::with_capacity_and_hasher(cap, Default::default());
                        ids.retain(|id| seen.insert(*id));
                        ids
                    }
                }
            };
            let target_card_ids: Vec<(i16, i16)> = candidate_ids
                .iter()
                .filter(|&&card_id| {
                    // Same reasoning as the pool: on a self-target the filter
                    // fields are the per-unit COUNT predicate, so requiring the
                    // recipient (a LIVE) to match `card_type: member_card` would
                    // reject the only candidate. The id equality below is the
                    // whole recipient predicate.
                    if !self_target && !target_filter.matches(&card_db, card_id, false) {
                        return false;
                    }
                    if self_target {
                        match self.session.activating_card_id {
                            Some(activating_id) => card_id == activating_id,
                            None => false,
                        }
                    } else {
                        true
                    }
                })
                .map(|&card_id| {
                    if !matches!(
                        operation,
                        crate::card::Operation::Add
                            | crate::card::Operation::Remove
                            | crate::card::Operation::Set
                    ) {
                        log::warn!(
                            "[MODIFY_SCORE] unknown operation '{}' — delta 0",
                            operation.as_str()
                        );
                    }
                    let delta = match operation {
                        crate::card::Operation::Add => final_value as i16,
                        crate::card::Operation::Remove => -(final_value as i16),
                        crate::card::Operation::Set => final_value as i16,
                        _ => 0i16,
                    };
                    (card_id, delta)
                })
                .collect();

            log::debug!(
                "▶ Score {} {} {} {}: {} applied to [{}]",
                operation.as_str(),
                final_value,
                if self_target { "(self)" } else { "" },
                duration.as_deref().unwrap_or(""),
                final_value,
                target_card_ids
                    .iter()
                    .map(|(id, _)| self.fmt_card(*id))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            (target_card_ids, final_value)
        };

        let has_floor = effect.score_floor_any().is_some()
            || effect_constraint.as_deref() == Some("min:0");
        let mut count_applied = 0u8;
        // Only the cards ACTUALLY modified go into the revert record: the
        // floor check below can skip a card, and at expiry the recorded
        // amount is removed from every listed card - a skipped `-3` would be
        // SUBTRACTED (a +3) although it was never applied.
        let mut applied_items: Vec<crate::core::types::CardEffectItem> = Vec::new();
        for (card_id, delta) in &live_card_ids {
            if has_floor {
                let current_mod = gs.mods.get_score_modifier(*card_id);
                // `saturating_add` rather than `+`: a score modifier is a
                // running i16 total, and the floor test is asking whether the
                // delta would push it below zero — which must be false for a
                // wrapped-around value, not true.
                if current_mod.saturating_add(*delta) < 0 {
                    continue;
                }
            }
            applied_items.push(crate::core::types::CardEffectItem {
                card_id: *card_id,
                amount: *delta,
                color: None,
            });
            if operation == crate::card::Operation::Set {
                gs.mods.set_score_modifier(*card_id, *delta);
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "score_set",
                    *card_id,
                    None,
                    *delta,
                );
            } else {
                gs.mods.add_score_modifier(*card_id, *delta);
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "score_bonus",
                    *card_id,
                    None,
                    *delta,
                );
            }
            count_applied += 1;
        }

        let effect_data = {
            Some(crate::core::types::EffectData::MultiCard {
                items: applied_items,
            })
        };
        util::push_temporary_effect(
            gs,
            &format!("modify_score_{}", operation.as_str()),
            duration.as_deref(),
            &target,
            &format!(
                "Modify score by {} {} (applied to {} cards)",
                operation.as_str(), final_value, count_applied
            ),
            effect_data,
        );
        if crate::core::runtime_flags::logging_enabled() {
            let pp = gs.player_prefix_id().clone();
            let act_name = gs
                .activating_card
                .and_then(|id| gs.card_database.get_card(id))
                .map(|c| c.name.to_string())
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!(
                "{} {}: [[log_score_modify:op={},value={},applied={}]]",
                pp, act_name, operation.as_str(), final_value, count_applied
            ));
        }
        Ok(())
    }

    /// `live_total` arm of `execute_modify_score`, extracted verbatim
    /// (A12/D100). Effect locals are re-derived from `effect` exactly as
    /// the caller derives them; caller-owned state arrives as params.
    #[allow(clippy::too_many_arguments)]
    fn execute_modify_score_live_total(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        resolved_target: &str,
        has_floor: bool,
        orientation_modifiers: &crate::HashMap<i16, crate::core::game_modifiers::CardOrientation>,
        last_energy: u8,
        cost_waited: u8,
        surplus_heart_count: Option<u8>,
        exclude_self_id: Option<i16>,
    ) -> Result<(), String> {
        let operation = effect.operation_typed_or(crate::card::Operation::Add);
        let value: u8 = effect.value_any().unwrap_or(0);
        let target = effect.target_name().to_string();
        let duration = effect.duration_any().map(|s| s.to_string());
        let card_type_filter = effect
            .card_type_any()
            .map(|ct| ct.as_card_str().to_string());
        let group_filter = effect.group_name().map(|s| s.to_string());
        let per_unit = effect.per_unit_any().unwrap_or(false);
        let per_unit_count_val = effect.per_unit_count_any().unwrap_or(1);
        let per_unit_type_str = effect.per_unit_type_any().map(|s| s.to_string());
        let location = effect.location_any().map(|s| s.to_string());
        let heart_colors = effect.heart_colors_any();
        let card_db = self.card_db();
        let effective_value: u8 = if per_unit {
            let Some(player) = gs.try_resolve_target_player(resolved_target) else {
                return Err(format!(
                    "unresolvable target '{resolved_target}' — refusing (wrong-player guard)"
                ));
            };
            let mut filter = util::CardFilter::from_effect(effect);
            if let Some(ref ct) = card_type_filter {
                filter.card_type = Some(ct.as_str());
            }
            if let Some(ref g) = group_filter {
                filter.group = Some(g.as_str());
            }
            filter.exclude_self = exclude_self_id;
            let matching_count = per_unit_matching_count(
                player,
                &card_db,
                effect,
                &filter,
                heart_colors,
                per_unit_type_str.as_deref(),
                location.as_deref(),
                orientation_modifiers,
                last_energy,
                cost_waited,
                &util::revealed_cards_of(gs, resolved_target),
                surplus_heart_count,
            );
            value * capped_units(matching_count, per_unit_count_val, effect.repeat_limit_any())
        } else {
            value
        };
        let delta: i16 = match operation {
            crate::card::Operation::Add => effective_value as i16,
            crate::card::Operation::Remove => -(effective_value as i16),
            crate::card::Operation::Set => effective_value as i16,
            _ => {
                log::warn!(
                    "[MODIFY_SCORE] unknown operation '{}' — delta 0",
                    operation.as_str()
                );
                0
            }
        };
        // A `set` on live_total is NOT the same operation as a `set` on a card.
        //
        // The per-card path below calls `set_score_modifier`, which writes a
        // SEPARATE `set` field that replaces the printed score while leaving
        // `additive` alone. Here there is one shared accumulator,
        // `p*_constant_total_score_bonus`, fed by every constant ability, and
        // the code below only ever does `+=`. So a `set` used to be applied
        // additively — the same as `add` — which is the opposite of what
        // 「ライブの合計スコアがNになる」 says, and it fails silently.
        //
        // It is left unimplemented rather than guessed. "Set" is genuinely
        // ambiguous here: it could mean "this ability's contribution is N" (so
        // re-applying it replaces its own previous value) or "the total IS N"
        // (so every other constant ability's contribution is discarded). The
        // per-card model answers the analogous question with a distinct `set`
        // field, and the live total has no such field. No card in the corpus
        // uses it; adding one is a model change, not a bug fix.
        if operation == crate::card::Operation::Set {
            log::error!(
                "[MODIFY_SCORE] operation 'set' on target 'live_total' is not \
                 implemented and would silently behave as 'add' ({} points added \
                 to the shared total rather than replacing anything). p1={} p2={}. \
                 Either add a live-total set field alongside \
                 p*_constant_total_score_bonus, or map the printed phrase to 'add' \
                 in the parser if that is what it means.",
                effective_value,
                gs.mods.p1_constant_total_score_bonus,
                gs.mods.p2_constant_total_score_bonus,
            );
            return Ok(());
        }
        // Resolve correctly via player lookup: use resolved_target ("self") to pick owner
        let owner_is_p1 = {
            let Some(p) = gs.try_resolve_target_player(resolved_target) else {
                return Err(format!(
                    "unresolvable target '{resolved_target}' — refusing (wrong-player guard)"
                ));
            };
            p.id == gs.player1.id
        };
        let current_bonus = if owner_is_p1 {
            gs.mods.p1_constant_total_score_bonus
        } else {
            gs.mods.p2_constant_total_score_bonus
        };
        // Estimate live base total for floor check (live + success zones, since
        // LiveSuccess fires after cards may have been moved to success)
        let base_total: i32 = {
            let Some(player) = gs.try_resolve_target_player(resolved_target) else {
                return Err(format!(
                    "unresolvable target '{resolved_target}' — refusing (wrong-player guard)"
                ));
            };
            player
                .live_card_zone
                .cards
                .iter()
                .chain(player.success_live_card_zone.cards.iter())
                .filter_map(|&cid| gs.card_database.get_card(cid).map(|c| c.get_score() as i32))
                .sum()
        };
        let projected_total = base_total + current_bonus as i32 + delta as i32;
        let clamped_delta = if has_floor && projected_total < 0 {
            // Clamp so total stays >=0
            let max_negative = -(base_total + current_bonus as i32);
            max_negative.max(i32::from(delta)).i16_count()
        } else {
            delta
        };
        if clamped_delta == 0 && has_floor && delta < 0 {
            log::debug!("[SCORE_CLAMP] live_total floor 0 blocked delta {}", delta);
            // Still record but with 0 delta for audit
        } else {
            gs.mods.add_constant_total_score_bonus(owner_is_p1, clamped_delta);
        }
        let card_id = gs.activating_card.unwrap_or(-1);
        if crate::core::runtime_flags::logging_enabled() {
            let pp = gs.player_prefix_id().clone();
            let act_name = gs
                .activating_card
                .and_then(|id| gs.card_database.get_card(id))
                .map(|c| c.name.to_string())
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!(
                "{} {}: [[log_score_modify:op={},value={},applied={},live_total=true,floor={}]]",
                pp, act_name, operation.as_str(), effective_value, if clamped_delta != 0 {1} else {0}, has_floor
            ));
        }
        gs.record_ability_application(
            gs.activating_card.unwrap_or(-1),
            effect.text.to_string(),
            if operation == crate::card::Operation::Set { "score_set" } else { "score_bonus" },
            card_id,
            None,
            clamped_delta,
        );
        // Temporary effect for revert (live-scoped, will be cleared after live)
        let effect_data = Some(crate::core::types::EffectData::MultiCard {
            items: vec![crate::core::types::CardEffectItem {
                card_id,
                amount: clamped_delta,
                color: None,
            }],
        });
        util::push_temporary_effect(
            gs,
            &format!("modify_score_{}", operation.as_str()),
            duration.as_deref(),
            &target,
            &format!("Modify live_total by {} (clamped delta {})", effective_value, clamped_delta),
            effect_data,
        );
        return Ok(());
    }
}