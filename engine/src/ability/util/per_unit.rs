//! Per-unit tally resolution (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so existing paths are unchanged).
//! Precedence between moved-card/batch/scalar sources lives at the call
//! sites (E10); these fns keep their historical per-fn semantics.

use super::{
    apply_distinct_filter, card_matches_group_str, card_matches_heart_colors, count_matching,
    count_matching_distinct_with_mods, orientation_matches_state, zone_cards,
    CardDatabase, CardFilter,
};
use crate::ability::enums::ZoneId;
use crate::card::parse_heart_color;
use crate::core::constants::CountCast;
use crate::{HashMap, HashSet};
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

// ============== PER-UNIT CALCULATION ==============

/// `max` means the requirement is a ceiling rather than an increment, so each
/// qualifying unit is worth 1 instead of the stated value.
pub(crate) fn per_unit_base(max: bool, value: u8) -> u8 {
    if max { 1 } else { value }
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
pub(crate) fn per_unit_source_cards(
    player: &crate::player::Player,
    location: Option<&str>,
) -> Vec<i16> {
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

/// The cumulative unit criteria shared by modify_score and
/// modify_required_hearts (exclude self, group, distinct names, timing gate,
/// excluded heart colours).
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
    /// Does `card_id` count as one unit? `seen_names` carries the already-counted
    /// names across calls for the distinct-names rule.
    pub(crate) fn accepts(
        &self,
        gs: &crate::game_state::GameState,
        card_db: &CardDatabase,
        card_id: i16,
        seen_names: &mut crate::HashSet<String>,
    ) -> bool {
        if self.exclude_self && gs.activating_card == Some(card_id) {
            return false;
        }
        if let Some(g) = self.group {
            if !card_matches_group_str(card_db, card_id, Some(g)) {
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

/// Dress Code (PL!N-bp8-028-L): the heart COLOURS of the member card just
/// moved to the waitroom, intersected with the union of heart colours held by
/// the target player's stage members.
///
/// Returns `(all_included, included_count)`. `all_included` gates the printed
/// 「すべて含まれる場合」; `included_count` is the per-unit multiplier for
/// 「その含まれるハートの色1つにつき」. Both sides read printed colours from
/// `base_heart` — the clause is about which colours the member card HAS, not
/// about how many heart icons are on stage.
pub(crate) fn moved_member_included_colours(
    gs: &crate::game_state::GameState,
    moved: &[i16],
    target: &str,
) -> (bool, usize) {
    let db = &gs.card_database;
    let mut moved_colours: crate::HashSet<crate::card::HeartColor> = crate::HashSet::default();
    for &id in moved {
        let Some(card) = db.get_card(id) else { continue };
        if !card.is_member() {
            continue;
        }
        if let Some(base) = &card.base_heart {
            for (color, count) in &base.hearts {
                if *count > 0 {
                    moved_colours.insert(*color);
                }
            }
        }
    }
    if moved_colours.is_empty() {
        return (false, 0);
    }
    let Some(player) = gs.try_resolve_target_player(target) else {
        return (false, 0);
    };
    let mut stage_colours: crate::HashSet<crate::card::HeartColor> = crate::HashSet::default();
    for &id in player.stage.stage.iter() {
        if id == -1 {
            continue;
        }
        let Some(card) = db.get_card(id) else { continue };
        if !card.is_member() {
            continue;
        }
        if let Some(base) = &card.base_heart {
            for (color, count) in &base.hearts {
                if *count > 0 {
                    stage_colours.insert(*color);
                }
            }
        }
    }
    let included = moved_colours
        .iter()
        .filter(|&&c| stage_colours.contains(&c))
        .count();
    (included == moved_colours.len(), included)
}

/// One link in a per-unit fallback chain (unified resolver, E10 round 2).
/// `None` = miss, try the next source. Each variant's semantics (filter,
/// distinct, host-drop, mods) are fixed by the variant — callers pin
/// behaviour by choosing variants + precedence, never by flags. The four
/// legacy fns below are thin wrappers pinning precedence + terminal; the
/// divergences they preserve are documented on each wrapper.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CountSource<'a> {
    /// `!per_unit` → Some(1). (tally/calc gate; score/discard/dynamic omit it)
    UnitGate,
    /// `cost_waived` → Some(0). (dynamic previous_moved_cards, QA Q345)
    WaivedZero,
    /// `per_unit_type == "heart_colors"` → unique-colour tally over matching
    /// stage cards (base_heart OR need_heart, skip_empty=true). Else miss.
    HeartColors,
    /// Zone tally: `per_unit_zone` → `count_filtered_with_mods` over the
    /// zone cards (host-drop=TRUE for the -1 sentinel). No zone → miss.
    ZoneTally,
    /// Score sum: `per_unit_zone` → Σ printed score of matches (host-drop
    /// FALSE, distinct ignored, clamp u8::MAX). No zone → miss.
    ZoneScoreSum,
    /// `calculate_per_unit_multiplier` raw arms verbatim (member state count;
    /// hand/card/energy/live_card_zone/discard/under_member raw lengths).
    RawZoneCount,
    /// `member_with_energy_under` arm verbatim (group filter here only,
    /// state_filter ignored). Else miss.
    MemberWithEnergyUnder,
    /// Some(pool) → plain `count_matching` (no distinct, printed cost);
    /// None → scalar fallback UNFILTERED (preserve: discard-fn semantics).
    MovedBatchFiltered { pool: Option<&'a [i16]>, fallback: u8 },
    /// Some(pool) → pool length (incl. Some(empty) → 0 terminal); None → miss.
    RawLen { pool: Option<&'a [i16]> },
    /// Non-empty pool → its length; else miss.
    MovedNonEmpty { pool: &'a [i16] },
    /// Always `last_discard_count` from the request.
    LastDiscardScalar,
    /// `last_draw_count > 0` → it; else miss.
    LastDrawPositive,
}

/// Inputs for [`resolve_per_unit`]. The per-unit tally counts PRINTED costs
/// (Q298); effective cost is only threaded through `GainCountRequest::mods`
/// for the distinct-cost arm.
#[derive(Clone, Default)]
pub(crate) struct PerUnitRequest<'a> {
    pub per_unit: bool,
    pub per_unit_type: Option<&'a str>,
    pub player: Option<&'a crate::player::Player>,
    pub card_db: Option<&'a CardDatabase>,
    pub filter: Option<&'a CardFilter<'a>>,
    pub heart_colors: &'a [String],
    pub state_filter: Option<&'a str>,
    pub orientation_modifiers: Option<&'a HashMap<i16, crate::core::game_modifiers::CardOrientation>>,
    pub host_card_id: Option<i16>,
    pub group_names: Option<&'a [String]>,
    pub recently_moved: Option<smallvec::SmallVec<[i16; 4]>>,
    pub last_discard_count: u8,
    pub last_draw_count: u8,
    pub cost_waived: bool,
}

/// First `Some` in `precedence` wins; exhaustion yields `terminal` (the
/// pin that differs per legacy fn: tally/calc = 1, score/dynamic = 0).
pub(crate) fn resolve_per_unit(
    req: &PerUnitRequest<'_>,
    precedence: &[CountSource<'_>],
    terminal: u8,
) -> u8 {
    for &source in precedence {
        if let Some(n) = eval_count_source(req, source) {
            log::debug!("[PER_UNIT] precedence={:?} -> {} via {:?}", precedence, n, source);
            return n;
        }
    }
    terminal
}

fn eval_count_source(req: &PerUnitRequest<'_>, source: CountSource<'_>) -> Option<u8> {
    match source {
        CountSource::UnitGate => (!req.per_unit).then_some(1),
        CountSource::WaivedZero => req.cost_waived.then_some(0),
        CountSource::HeartColors => {
            if req.per_unit_type != Some("heart_colors") {
                return None;
            }
            let (player, card_db, filter) = (req.player?, req.card_db?, req.filter?);
            let mut colors_found: HashSet<crate::card::HeartColor> = HashSet::default();
            let stage_cards = zone_cards(player, ZoneId::Stage.to_str());
            for &cid in stage_cards {
                if filter.matches(card_db, cid, true) {
                    if let Some(card) = card_db.get_card(cid) {
                        for color_str in req.heart_colors {
                            let hc = parse_heart_color(color_str);
                            let has = card
                                .base_heart
                                .as_ref()
                                .is_some_and(|bh| bh.hearts.contains_key(&hc))
                                || card
                                    .need_heart
                                    .as_ref()
                                    .is_some_and(|nh| nh.hearts.contains_key(&hc));
                            if has {
                                colors_found.insert(hc);
                            }
                        }
                    }
                }
            }
            Some(colors_found.len().u8_count())
        }
        CountSource::ZoneTally => {
            let (player, card_db, filter, om) = (
                req.player?,
                req.card_db?,
                req.filter?,
                req.orientation_modifiers?,
            );
            let zone = per_unit_zone(req.per_unit_type)?;
            let (cards, is_stage) = per_unit_zone_cards(
                player, zone, req.state_filter, om, req.host_card_id, filter, true,
            );
            Some(count_filtered(
                &cards, card_db, filter, req.heart_colors, is_stage,
            ))
        }
        CountSource::ZoneScoreSum => {
            let (player, card_db, filter, om) = (
                req.player?,
                req.card_db?,
                req.filter?,
                req.orientation_modifiers?,
            );
            let zone = per_unit_zone(req.per_unit_type)?;
            let (cards, is_stage) = per_unit_zone_cards(
                player, zone, req.state_filter, om, req.host_card_id, filter, false,
            );
            let total: u32 = cards
                .iter()
                .copied()
                .filter(|&cid| filter.matches(card_db, cid, is_stage))
                .filter_map(|cid| card_db.get_card(cid).and_then(|c| c.score))
                .map(u32::from)
                .sum();
            // Clamp, not wrap: a wrapped small total would grant fewer blades.
            Some(total.min(u32::from(u8::MAX)) as u8)
        }
        CountSource::RawZoneCount => {
            let (player, om) = (req.player?, req.orientation_modifiers?);
            let stage_count = |state: Option<&str>| -> u8 {
                player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&c| c != -1)
                    .filter(|&&cid| match state {
                        Some(s) => {
                            om.get(&cid).map_or(s == "active", |o| o.as_str() == s)
                        }
                        None => true,
                    })
                    .count()
                    .u8_count()
            };
            match req.per_unit_type {
                Some("member") | Some("members") => Some(stage_count(req.state_filter)),
                Some("hand") | Some("card") => Some(player.hand.cards.len().u8_count()),
                Some("energy") => Some(player.energy_zone.cards.len().u8_count()),
                Some("live_card_zone") => Some(player.live_card_zone.cards.len().u8_count()),
                Some("discard") => Some(player.waitroom.cards.len().u8_count()),
                Some("under_member") | Some("下") => Some(
                    player
                        .stage
                        .under_cards
                        .iter()
                        .map(|sv| sv.len())
                        .sum::<usize>()
                        .u8_count(),
                ),
                _ => None,
            }
        }
        CountSource::MemberWithEnergyUnder => {
            let (player, card_db) = (req.player?, req.card_db?);
            match req.per_unit_type {
                Some("member_with_energy_under") | Some("energy_under_member") => {
                    Some(
                        player
                            .stage
                            .stage
                            .iter()
                            .enumerate()
                            .filter(|&(_, &cid)| cid != -1)
                            .filter(|&(_, &cid)| match req.group_names {
                                Some(groups) if !groups.is_empty() => groups.iter().any(|g| {
                                    card_matches_group_str(card_db, cid, Some(g.as_str()))
                                }),
                                _ => true,
                            })
                            .filter(|&(slot, _)| {
                                player.stage.under_cards.get(slot).is_some_and(|under| {
                                    under
                                        .iter()
                                        .any(|&u| card_db.get_card(u).is_some_and(|c| c.is_energy()))
                                })
                            })
                            .count()
                            .u8_count(),
                    )
                }
                _ => None,
            }
        }
        CountSource::MovedBatchFiltered { pool, fallback } => {
            let (card_db, filter) = (req.card_db?, req.filter?);
            Some(match pool {
                Some(moved) => count_matching(moved, card_db, filter, false),
                None => fallback,
            })
        }
        CountSource::RawLen { pool } => pool.map(|p| p.len().u8_count()),
        CountSource::MovedNonEmpty { pool } => {
            (!pool.is_empty()).then(|| pool.len().u8_count())
        }
        CountSource::LastDiscardScalar => Some(req.last_discard_count),
        CountSource::LastDrawPositive => {
            (req.last_draw_count > 0).then_some(req.last_draw_count)
        }
    }
}

/// One primary arm of the shared gain/draw/constant dispatch (E6/E10
/// round 3). Arms are evaluated in profile order; a non-matching arm
/// misses. Every profile ends in a terminal arm (`FilteredZoneTally` /
/// `UnfilteredMultiplier`) that always hits, so resolution never falls off.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PerUnitArm {
    HostCost,
    DistinctCost,
    MemberWithEnergyUnder,
    ActivatedThisTurn,
    ScoreSum,
    RevealedCards,
    PaidEnergy,
    TrackedDiscardPreempt,
    ThisCostWaited,
    ChangedStateMembers,
    GroupedStageMembers,
    FilteredZoneTally,
    UnfilteredMultiplier,
}

/// Post-primary source overrides (gain chain only): evaluated in order
/// after the primary winner, overwriting it when the predicate holds.
/// Keyed on the RAW per-unit type, exactly as the original chain was.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PerUnitOverride {
    PreviousMovedCards,
    TrackedDiscardRecentOrEntry,
    TrackedWaitroomRecentOnly,
    RecentlyMovedLen,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum EffectiveTypeMode {
    LocationOrRaw,
    LocationOrRawOrHand,
    RawOnly,
}

pub(crate) struct PerUnitProfile {
    pub primary: &'static [PerUnitArm],
    pub overrides: &'static [PerUnitOverride],
    pub effective: EffectiveTypeMode,
}

pub(crate) const GAIN_PROFILE: PerUnitProfile = PerUnitProfile {
    primary: &[
        PerUnitArm::MemberWithEnergyUnder,
        PerUnitArm::ActivatedThisTurn,
        PerUnitArm::ScoreSum,
        PerUnitArm::RevealedCards,
        PerUnitArm::PaidEnergy,
        PerUnitArm::FilteredZoneTally,
    ],
    overrides: &[
        PerUnitOverride::PreviousMovedCards,
        PerUnitOverride::TrackedDiscardRecentOrEntry,
        PerUnitOverride::TrackedWaitroomRecentOnly,
        PerUnitOverride::RecentlyMovedLen,
    ],
    effective: EffectiveTypeMode::LocationOrRaw,
};

pub(crate) const CONSTANT_PROFILE: PerUnitProfile = PerUnitProfile {
    primary: &[
        PerUnitArm::HostCost,
        PerUnitArm::DistinctCost,
        PerUnitArm::ScoreSum,
        PerUnitArm::FilteredZoneTally,
    ],
    overrides: &[],
    effective: EffectiveTypeMode::LocationOrRawOrHand,
};

pub(crate) const DRAW_PROFILE: PerUnitProfile = PerUnitProfile {
    primary: &[
        PerUnitArm::TrackedDiscardPreempt,
        PerUnitArm::ThisCostWaited,
        PerUnitArm::ChangedStateMembers,
        PerUnitArm::GroupedStageMembers,
        PerUnitArm::UnfilteredMultiplier,
    ],
    overrides: &[],
    effective: EffectiveTypeMode::RawOnly,
};

/// Everything the shared dispatch needs. Pools/scalars a profile doesn't
/// use stay `None`/0. `mods` is honoured ONLY by the DistinctCost arm
/// (every tally/score caller pins printed cost — Q298).
#[allow(clippy::too_many_arguments)]
pub(crate) struct GainCountRequest<'a> {
    pub effect: &'a crate::card::AbilityEffect,
    pub raw_per_unit_type: Option<&'a str>,
    pub player: &'a crate::player::Player,
    pub card_db: &'a CardDatabase,
    pub filter: &'a CardFilter<'a>,
    pub tracked_filter: Option<&'a CardFilter<'a>>,
    pub orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    pub mods: Option<&'a crate::core::game_modifiers::GameModifiers>,
    pub host: Option<(i16, u8)>,
    pub activated_this_turn: Option<&'a [i16]>,
    pub revealed_cards: Option<&'a [i16]>,
    pub recently_moved: Option<&'a SmallVec<[i16; 4]>>,
    pub entry_snapshot: Option<&'a SmallVec<[i16; 4]>>,
    pub this_ability_moved: Option<&'a SmallVec<[i16; 4]>>,
    pub cost_waited_members: Option<&'a [i16]>,
    pub changed_state_members: Option<&'a [i16]>,
    pub activating_card_id: Option<i16>,
    pub last_energy: u8,
    pub last_discard_count: u8,
    pub profile: &'static PerUnitProfile,
}

fn eval_per_unit_arm(req: &GainCountRequest<'_>, arm: PerUnitArm, effective: Option<&str>) -> Option<u8> {
    let effect = req.effect;
    let db = req.card_db;
    match arm {
        PerUnitArm::HostCost => {
            if req.raw_per_unit_type == Some("cost") {
                req.host.map(|h| h.1)
            } else {
                None
            }
        }
        PerUnitArm::DistinctCost => {
            if effect.per_unit_aggregate_any().as_deref() == Some("distinct_cost") {
                let (host_id, _) = req.host?;
                let mods = req.mods?;
                Some(super::distinct_cost_units(effect, req.player, db, mods, host_id))
            } else {
                None
            }
        }
        PerUnitArm::MemberWithEnergyUnder => {
            if matches!(effective, Some("member_with_energy_under") | Some("energy_under_member")) {
                let n = calculate_per_unit_multiplier(
                    true,
                    effective,
                    req.player,
                    db,
                    req.orientation_modifiers,
                    effect.state_any(),
                    effect.group_names_any().map(|g| g.as_slice()),
                );
                log::debug!(
                    "[GAIN_MULT] member_with_energy_under -> {} (group={:?})",
                    n,
                    effect.group_names_any()
                );
                Some(n)
            } else {
                None
            }
        }
        PerUnitArm::ActivatedThisTurn => {
            if effect.activated_this_turn_any() != Some(true) {
                return None;
            }
            let history = req.activated_this_turn?;
            Some(
                history
                    .iter()
                    .copied()
                    .filter(|cid| match effective {
                        Some("member") | Some("members") | None => {
                            db.get_card(*cid).is_some_and(|c| c.is_member())
                        }
                        _ => true,
                    })
                    .filter(|cid| {
                        effect
                            .group_names_any()
                            .is_none_or(|gs| gs.is_empty())
                            || effect.group_names_any().is_some_and(|gs| {
                                gs.iter()
                                    .any(|g| card_matches_group_str(db, *cid, Some(g)))
                            })
                    })
                    .count() as u8,
            )
        }
        PerUnitArm::ScoreSum => {
            if effect.per_unit_aggregate_any().as_deref() == Some("score") {
                Some(resolve_per_unit_score_sum(
                    effective,
                    req.player,
                    db,
                    req.filter,
                    effect.state_any(),
                    req.orientation_modifiers,
                    req.host.map(|h| h.0),
                ))
            } else {
                None
            }
        }
        PerUnitArm::RevealedCards => {
            if effective == Some("revealed_cards") {
                let revealed = req.revealed_cards?;
                Some(count_filtered(revealed, db, req.filter, &[], false))
            } else {
                None
            }
        }
        PerUnitArm::PaidEnergy => {
            if effective == Some("paid_energy") {
                Some(req.last_energy)
            } else {
                None
            }
        }
        PerUnitArm::TrackedDiscardPreempt => {
            if req.raw_per_unit_type == Some("discard") {
                let tracked = req.recently_moved.or(req.entry_snapshot);
                Some(resolve_discard_per_unit_count(
                    tracked,
                    req.last_discard_count,
                    db,
                    req.tracked_filter.unwrap_or(req.filter),
                ))
            } else {
                None
            }
        }
        PerUnitArm::ThisCostWaited => {
            if effect.per_unit_source_any() == Some("this_cost_waited") {
                Some(req.cost_waited_members?.len().u8_count())
            } else {
                None
            }
        }
        PerUnitArm::ChangedStateMembers => {
            let changed = req.changed_state_members?;
            if req.raw_per_unit_type == Some("member")
                && !changed.is_empty()
                && effect.group_names_any().is_none_or(|v| v.is_empty())
            {
                Some(changed.len().u8_count())
            } else {
                None
            }
        }
        PerUnitArm::GroupedStageMembers => {
            let groups = effect.group_names_any()?;
            if !matches!(req.raw_per_unit_type, Some("member") | Some("members")) || groups.is_empty() {
                return None;
            }
            let exclude_self = effect.exclude_self_any().unwrap_or(false);
            let state_filter = effect.state_any();
            let om = req.orientation_modifiers;
            let n = req
                .player
                .stage
                .stage
                .iter()
                .filter(|&&cid| cid != -1)
                .filter(|&&cid| match state_filter {
                    Some(s) => om.get(&cid).map_or(s == "active", |o| o.as_str() == s),
                    None => true,
                })
                .filter(|&&cid| !exclude_self || Some(cid) != req.activating_card_id)
                .filter(|&&cid| {
                    groups
                        .iter()
                        .any(|g| card_matches_group_str(db, cid, Some(g.as_str())))
                })
                .count();
            log::debug!(
                "[PER_UNIT_DRAW] group member count={} groups={:?} exclude_self={} activating={:?}",
                n,
                groups,
                exclude_self,
                req.activating_card_id
            );
            Some(n.u8_count())
        }
        PerUnitArm::FilteredZoneTally => Some(resolve_per_unit_count(
            true,
            effective,
            req.player,
            db,
            req.filter,
            &[],
            effect.state_any(),
            req.orientation_modifiers,
            req.host.map(|h| h.0),
        )),
        PerUnitArm::UnfilteredMultiplier => Some(calculate_per_unit_multiplier(
            true,
            req.raw_per_unit_type,
            req.player,
            db,
            req.orientation_modifiers,
            effect.state_any(),
            effect.group_names_any().map(|g| g.as_slice()),
        )),
    }
}

fn eval_per_unit_override(
    req: &GainCountRequest<'_>,
    ov: PerUnitOverride,
) -> Option<u8> {
    let effect = req.effect;
    let raw = req.raw_per_unit_type;
    let db = req.card_db;
    match ov {
        PerUnitOverride::PreviousMovedCards => {
            if effect.per_unit_source_any() != Some("previous_moved_cards") {
                return None;
            }
            // With a recipient position named, `card_type` describes the
            // RECIPIENT, not the counted cards — clear it (group kept).
            let mut count_filter = req.filter.clone();
            if effect.position_any().is_some() {
                count_filter.card_type = None;
            }
            Some(resolve_discard_per_unit_count(
                req.this_ability_moved,
                req.last_discard_count,
                db,
                &count_filter,
            ))
        }
        PerUnitOverride::TrackedDiscardRecentOrEntry => {
            if ZoneId::from_str(raw.unwrap_or("")) == Some(ZoneId::Discard) {
                let tracked = req.recently_moved.or(req.entry_snapshot);
                Some(resolve_discard_per_unit_count(
                    tracked,
                    req.last_discard_count,
                    db,
                    req.filter,
                ))
            } else {
                None
            }
        }
        PerUnitOverride::TrackedWaitroomRecentOnly => {
            if (ZoneId::from_str(raw.unwrap_or("")) == Some(ZoneId::Waitroom)
                || raw == Some("waitroom_card"))
                && (req.last_discard_count > 0 || req.recently_moved.is_some())
            {
                Some(resolve_discard_per_unit_count(
                    req.recently_moved,
                    req.last_discard_count,
                    db,
                    req.filter,
                ))
            } else {
                None
            }
        }
        PerUnitOverride::RecentlyMovedLen => {
            if raw == Some("energy_deck") {
                Some(match req.recently_moved {
                    Some(moved) => moved.len().u8_count(),
                    None => 0,
                })
            } else {
                None
            }
        }
    }
}

/// Shared raw matching-count resolution for the gain (resource.rs),
/// constant (hearts.rs) and draw (deck.rs) per-unit chains. Scaling,
/// caps and per_unit gates stay at the call sites. See `PerUnitProfile`.
pub(crate) fn resolve_per_unit_matching_count(req: &GainCountRequest<'_>) -> u8 {
    let effect = req.effect;
    let effective = match req.profile.effective {
        EffectiveTypeMode::LocationOrRaw => effect.location_any().or(req.raw_per_unit_type),
        EffectiveTypeMode::LocationOrRawOrHand => effect.location_any().or(req.raw_per_unit_type).or(Some(ZoneId::Hand.to_str())),
        EffectiveTypeMode::RawOnly => req.raw_per_unit_type,
    };
    let mut matching_count = 1;
    for &arm in req.profile.primary {
        if let Some(n) = eval_per_unit_arm(req, arm, effective) {
            matching_count = n;
            break;
        }
    }
    for &ov in req.profile.overrides {
        if let Some(n) = eval_per_unit_override(req, ov) {
            matching_count = n;
            break;
        }
    }
    matching_count
}

fn calculate_per_unit_multiplier(
    per_unit: bool,
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    state_filter: Option<&str>,
    group_names: Option<&[String]>,
) -> u8 {
    // Unified-resolver wrapper (E10): raw lengths only, no filter exists in
    // this signature. Divergences preserved: terminal 1, group_names only
    // in MemberWithEnergyUnder, "discard" = FULL waitroom raw len,
    // under_member = ALL members raw sum (not host-scoped).
    let req = PerUnitRequest {
        per_unit,
        per_unit_type,
        player: Some(player),
        card_db: Some(card_db),
        orientation_modifiers: Some(orientation_modifiers),
        state_filter,
        group_names,
        ..Default::default()
    };
    resolve_per_unit(
        &req,
        &[
            CountSource::UnitGate,
            CountSource::MemberWithEnergyUnder,
            CountSource::RawZoneCount,
        ],
        1,
    )
}

/// Resolve per-unit count with optional card type / group / heart color filtering.
/// Returns the effective count multiplier.
#[allow(clippy::too_many_arguments)]
pub fn resolve_per_unit_count(
    per_unit: bool,
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
) -> u8 {
    // Unified-resolver wrapper (E10): UnitGate → HeartColors pseudo-zone →
    // ZoneTally (host-drop TRUE), terminal 1 on unknown zone.
    let req = PerUnitRequest {
        per_unit,
        per_unit_type,
        player: Some(player),
        card_db: Some(card_db),
        filter: Some(filter),
        heart_colors,
        state_filter,
        orientation_modifiers: Some(orientation_modifiers),
        host_card_id,
        ..Default::default()
    };
    resolve_per_unit(
        &req,
        &[
            CountSource::UnitGate,
            CountSource::HeartColors,
            CountSource::ZoneTally,
        ],
        1,
    )
}

/// Shared zone + stage-state resolution for the per-unit tally and the
/// score-sum (E10). `drop_host_exclude` preserves the one documented
/// divergence: the tally drops the host when `exclude_self` is the -1
/// sentinel (「ほかの…」); the score-sum relies on `matches` alone.
#[allow(clippy::too_many_arguments)]
fn per_unit_zone_cards<'a>(
    player: &'a crate::player::Player,
    zone: &str,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
    filter: &CardFilter,
    drop_host_exclude: bool,
) -> (alloc::borrow::Cow<'a, [i16]>, bool) {
    if ZoneId::from_str(zone) == Some(ZoneId::UnderMember) {
        return (
            alloc::borrow::Cow::Owned(under_member_cards(player, host_card_id)),
            false,
        );
    }
    // Borrowed unless a retain below actually fires (stage state/host
    // filters) — the common tally path only iterates.
    let mut cards: alloc::borrow::Cow<'a, [i16]> =
        alloc::borrow::Cow::Borrowed(zone_cards(player, zone));
    let is_stage = ZoneId::from_str(zone) == Some(ZoneId::Stage);
    if is_stage {
        if let Some(state) = state_filter {
            let owned = cards.to_mut();
            owned.retain(|&cid| {
                orientation_matches_state(
                    orientation_modifiers.get(&cid).map(|o| o.as_str()),
                    state,
                )
            });
        }
        if drop_host_exclude && filter.exclude_self == Some(-1) {
            if let Some(host) = host_card_id {
                cards.to_mut().retain(|&cid| cid != host);
            }
        }
    }
    (cards, is_stage)
}

/// Which zone a per-unit clause counts over. `None` means the clause names no zone
/// this engine can count, and the caller treats the count as 1.
fn per_unit_zone(per_unit_type: Option<&str>) -> Option<&'static str> {
    Some(match per_unit_type {
        Some("stage") | Some("member") | Some("members") => ZoneId::Stage.to_str(),
        Some("hand") | Some("card") => ZoneId::Hand.to_str(),
        Some("under_member") => ZoneId::UnderMember.to_str(),
        Some("discard") => ZoneId::Waitroom.to_str(),
        // 「自分のエネルギーデッキのカード1枚につき」 (PL!N-bp8-005-*): the
        // energy deck is a first-class per-unit counting zone.
        Some("energy_deck") => ZoneId::EnergyDeck.to_str(),
        Some("live_card_zone") => ZoneId::LiveCardZone.to_str(),
        Some("success_live_zone") | Some("success_live_card_zone") => ZoneId::SuccessLiveZone.to_str(),
        _ => return None,
    })
}

/// The SUM of the printed scores of the cards a per-unit clause matches, for
/// 「…のスコアの合計Nにつき」. Used by [`PerUnitArm::ScoreSum`].
fn resolve_per_unit_score_sum(
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
) -> u8 {
    let req = PerUnitRequest {
        per_unit_type,
        player: Some(player),
        card_db: Some(card_db),
        filter: Some(filter),
        state_filter,
        orientation_modifiers: Some(orientation_modifiers),
        host_card_id,
        ..Default::default()
    };
    resolve_per_unit(&req, &[CountSource::ZoneScoreSum], 0)
}

/// The cards sitting under a member: one member's under-cards when the caller
/// knows which member's ability this is, otherwise every member's.
///
/// The scoping matters. 「このメンバーの下に置かれているカード1枚につき」 counts
/// ONE member's under-cards; falling back to the whole field would multiply
/// the effect by every member on stage.
pub(crate) fn under_member_cards(player: &crate::player::Player, host_card_id: Option<i16>) -> Vec<i16> {
    let host_slot = host_card_id
        .and_then(|host| player.stage.stage.iter().position(|&id| id == host))
        .filter(|&idx| idx < player.stage.under_cards.len());
    match host_slot {
        Some(idx) => player.stage.under_cards[idx].iter().copied().collect(),
        None => player
            .stage
            .under_cards
            .iter()
            .flat_map(|under| under.iter())
            .copied()
            .collect(),
    }
}

/// How many of `cards` the effect's filter admits. When the effect named no
/// heart colours the filter alone decides; when it did, a card must also carry
/// one of them.
pub(crate) fn count_filtered(
    cards: &[i16],
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    is_stage: bool,
) -> u8 {
    count_filtered_with_mods(cards, card_db, filter, heart_colors, is_stage, None)
}

/// [`count_filtered`] with effective cost when supplied (E2).
pub(crate) fn count_filtered_with_mods(
    cards: &[i16],
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    is_stage: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    if heart_colors.is_empty() {
        return count_matching_distinct_with_mods(cards, card_db, filter, is_stage, mods);
    }
    let matching: Vec<i16> = cards
        .iter()
        .filter(|&&id| {
            filter.matches_with_mods(card_db, id, is_stage, mods)
                && card_matches_heart_colors(card_db, id, heart_colors)
        })
        .copied()
        .collect();
    let matching = apply_distinct_filter(&matching, filter.distinct, card_db);
    matching.len().u8_count()
}


/// For per_unit_type="discard": count recently-moved cards matching a filter,
/// falling back to last_cost_discard_count when no recent moves are tracked.
/// This is the correct behavior for both draw and gain_resource — they should
/// count only cards moved by the current cost/effect batch, not the full waitroom.
fn resolve_discard_per_unit_count(
    recently_moved: Option<&SmallVec<[i16; 4]>>,
    last_discard_count: u8,
    card_db: &CardDatabase,
    filter: &CardFilter,
) -> u8 {
    // Unified-resolver wrapper (E10): tracked batch filtered, scalar
    // fallback UNFILTERED (preserve), Some(empty) → 0 via count_matching.
    let req = PerUnitRequest {
        card_db: Some(card_db),
        filter: Some(filter),
        last_discard_count,
        ..Default::default()
    };
    resolve_per_unit(
        &req,
        &[CountSource::MovedBatchFiltered {
            pool: recently_moved.map(|v| v.as_slice()),
            fallback: last_discard_count,
        }],
        0,
    )
}
