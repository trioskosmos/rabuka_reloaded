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
/// (Q298); effective cost is only threaded through the constant chain's
/// `mods` for the distinct-cost arm.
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

/// The intentionally pinned legacy precedence policies (E10 round 2).
///
/// Keeping them as named values makes the four divergences auditable in one
/// place: which sources are consulted, in what order, and which `terminal` is
/// returned when every source misses. Callers remain thin wrappers; the
/// discarded-batch policy carries borrowed pool data so it is built inline.
mod policies {
    use super::CountSource;

    /// `calculate_per_unit_multiplier`: raw lengths, no filter, terminal 1.
    pub(super) const RAW_MULTIPLIER: &[CountSource<'static>] = &[
        CountSource::UnitGate,
        CountSource::MemberWithEnergyUnder,
        CountSource::RawZoneCount,
    ];

    /// `resolve_per_unit_count`: unit gate, heart-colour pseudo-zone,
    /// host-dropping zone tally, terminal 1.
    pub(super) const TALLY: &[CountSource<'static>] = &[
        CountSource::UnitGate,
        CountSource::HeartColors,
        CountSource::ZoneTally,
    ];

    /// `resolve_per_unit_score_sum`: printed score sum only, terminal 0.
    pub(super) const SCORE_SUM: &[CountSource<'static>] = &[CountSource::ZoneScoreSum];

    pub(super) const RAW_MULTIPLIER_TERMINAL: u8 = 1;
    pub(super) const TALLY_TERMINAL: u8 = 1;
    pub(super) const SCORE_SUM_TERMINAL: u8 = 0;
    pub(super) const DISCARD_BATCH_TERMINAL: u8 = 0;
}

/// The one predicate for "does this stage slot count as a per-unit member?".
///
/// The raw-multiplier, draw-chain group member count, and shared
/// `per_unit_zone_cards` stage retain used to open-code the same four
/// predicates (non-empty slot, orientation state, group membership, host
/// exclusion) with slightly different subsets. Explicit `Option` parameters
/// make each legacy divergence visible at its call site instead of hiding it
/// in three copies.
fn stage_slot_matches(
    cid: i16,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    group_names: Option<&[String]>,
    card_db: Option<&CardDatabase>,
    exclude_card_id: Option<i16>,
) -> bool {
    if cid == -1 || Some(cid) == exclude_card_id {
        return false;
    }
    if let Some(state) = state_filter {
        if !orientation_matches_state(
            orientation_modifiers.get(&cid).map(|o| o.as_str()),
            state,
        ) {
            return false;
        }
    }
    if let (Some(groups), Some(db)) = (group_names.filter(|g| !g.is_empty()), card_db) {
        if !groups
            .iter()
            .any(|g| card_matches_group_str(db, cid, Some(g.as_str())))
        {
            return false;
        }
    }
    true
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
                    .copied()
                    .filter(|&cid| stage_slot_matches(cid, state, om, None, None, None))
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

/// Input for the shared per-unit resolution used by the gain (resource.rs),
/// constant (hearts.rs) and draw (deck.rs) chains. Each variant carries only
/// the state its caller actually has; the resolver preserves the branch order
/// each caller relied on. Scaling, caps and `per_unit` gates stay caller-side.
/// `mods` is honoured only by the constant chain's distinct-cost branch
/// (every tally/score stays printed cost — Q298).
pub(crate) enum PerUnitCountRequest<'a> {
    Gain(GainPerUnitRequest<'a>),
    Constant(ConstantPerUnitRequest<'a>),
    Draw(DrawPerUnitRequest<'a>),
}

pub(crate) struct GainPerUnitRequest<'a> {
    pub effect: &'a crate::card::AbilityEffect,
    pub raw_per_unit_type: Option<&'a str>,
    pub player: &'a crate::player::Player,
    pub card_db: &'a CardDatabase,
    pub filter: &'a CardFilter<'a>,
    pub orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    pub activated_this_turn: &'a [i16],
    pub revealed_cards: &'a [i16],
    pub recently_moved: Option<&'a SmallVec<[i16; 4]>>,
    pub entry_snapshot: Option<&'a SmallVec<[i16; 4]>>,
    pub this_ability_moved: Option<&'a SmallVec<[i16; 4]>>,
    pub last_energy: u8,
    pub last_discard_count: u8,
}

pub(crate) struct ConstantPerUnitRequest<'a> {
    pub effect: &'a crate::card::AbilityEffect,
    pub raw_per_unit_type: Option<&'a str>,
    pub player: &'a crate::player::Player,
    pub card_db: &'a CardDatabase,
    pub filter: &'a CardFilter<'a>,
    pub orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    pub mods: &'a crate::core::game_modifiers::GameModifiers,
    pub host_card_id: i16,
    pub host_cost: u8,
}

pub(crate) struct DrawPerUnitRequest<'a> {
    pub effect: &'a crate::card::AbilityEffect,
    pub raw_per_unit_type: Option<&'a str>,
    pub player: &'a crate::player::Player,
    pub card_db: &'a CardDatabase,
    pub orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    pub recently_moved: Option<&'a SmallVec<[i16; 4]>>,
    pub entry_snapshot: Option<&'a SmallVec<[i16; 4]>>,
    pub cost_waited_members: &'a [i16],
    pub changed_state_members: &'a [i16],
    pub activating_card_id: Option<i16>,
    pub last_discard_count: u8,
}

/// Shared raw matching-count resolution for the gain (resource.rs),
/// constant (hearts.rs) and draw (deck.rs) per-unit chains. Scaling,
/// caps and per_unit gates stay at the call sites.
pub(crate) fn resolve_per_unit_matching_count(req: &PerUnitCountRequest<'_>) -> u8 {
    match req {
        PerUnitCountRequest::Gain(r) => resolve_gain_per_unit(r),
        PerUnitCountRequest::Constant(r) => resolve_constant_per_unit(r),
        PerUnitCountRequest::Draw(r) => resolve_draw_per_unit(r),
    }
}

fn resolve_gain_per_unit(req: &GainPerUnitRequest<'_>) -> u8 {
    let effect = req.effect;
    let db = req.card_db;
    let effective = effect.filter().location.as_deref().or(req.raw_per_unit_type);
    // Parser-stamped mode (§5.2): the branch family was classified at
    // extraction (`parser_per_unit.py`) from this node's fields; the
    // precedence chain that used to live here is the parser's now. A
    // missing/unexpected mode on a hand-built effect logs an error and
    // falls back to the tally policy (the corpus gate pins stamped data).
    let tally = |req: &GainPerUnitRequest<'_>| {
        resolve_per_unit_count(
            true,
            effective,
            req.player,
            db,
            req.filter,
            &[],
            effect.filter().state.as_ref().map(|s| s.as_str()),
            req.orientation_modifiers,
            None,
        )
    };
    match effect.filter().per_unit_mode {
        Some(crate::card::PerUnitMode::MemberWithEnergyUnder) => {
            let n = calculate_per_unit_multiplier(
                true,
                effective,
                req.player,
                db,
                req.orientation_modifiers,
                effect.filter().state.as_ref().map(|s| s.as_str()),
                effect.filter().group_names.as_deref().map(|g| g.as_slice()),
            );
            log::debug!(
                "[GAIN_MULT] member_with_energy_under -> {} (group={:?})",
                n,
                effect.filter().group_names.as_deref()
            );
            n
        }
        Some(crate::card::PerUnitMode::ActivatedThisTurn) => req
            .activated_this_turn
            .iter()
            .copied()
            .filter(|cid| match effective {
                Some("member") | Some("members") | None => {
                    db.get_card(*cid).is_some_and(|c| c.is_member())
                }
                _ => true,
            })
            .filter(|cid| {
                effect.filter().group_names.as_deref()
                    .is_none_or(|gs| gs.is_empty())
                    || effect.filter().group_names.as_deref().is_some_and(|gs| {
                        gs.iter()
                            .any(|g| card_matches_group_str(db, *cid, Some(g)))
                    })
            })
            .count() as u8,
        Some(crate::card::PerUnitMode::ScoreSum) => resolve_per_unit_score_sum(
            effective,
            req.player,
            db,
            req.filter,
            effect.filter().state.as_ref().map(|s| s.as_str()),
            req.orientation_modifiers,
            None,
        ),
        Some(crate::card::PerUnitMode::RevealedFiltered) => {
            count_filtered(req.revealed_cards, db, req.filter, &[], false)
        }
        Some(crate::card::PerUnitMode::PaidEnergy) => req.last_energy,
        Some(crate::card::PerUnitMode::DiscardBatchThis) => {
            // With a recipient position named, `card_type` describes the
            // RECIPIENT, not the counted cards — clear it (group kept).
            let mut count_filter = req.filter.clone();
            if effect.filter().position.as_deref().is_some() {
                count_filter.card_type = None;
            }
            resolve_discard_per_unit_count(
                req.this_ability_moved,
                req.last_discard_count,
                db,
                &count_filter,
            )
        }
        Some(crate::card::PerUnitMode::DiscardBatchTracked) => {
            let tracked = req.recently_moved.or(req.entry_snapshot);
            resolve_discard_per_unit_count(
                tracked,
                req.last_discard_count,
                db,
                req.filter,
            )
        }
        Some(crate::card::PerUnitMode::WaitroomDiscardBatch) => {
            if req.last_discard_count > 0 || req.recently_moved.is_some() {
                resolve_discard_per_unit_count(
                    req.recently_moved,
                    req.last_discard_count,
                    db,
                    req.filter,
                )
            } else {
                tally(req)
            }
        }
        Some(crate::card::PerUnitMode::EnergyDeckMoved) => match req.recently_moved {
            Some(moved) => moved.len().u8_count(),
            None => 0,
        },
        Some(crate::card::PerUnitMode::Tally) => tally(req),
        other => {
            log::error!(
                "[PER_UNIT] gain chain: per_unit_mode={other:?} is missing or not a gain mode — falling back to tally"
            );
            tally(req)
        }
    }
}

fn resolve_constant_per_unit(req: &ConstantPerUnitRequest<'_>) -> u8 {
    let effect = req.effect;
    let effective = effect.filter().location.as_deref()
        .or(req.raw_per_unit_type)
        .or(Some(ZoneId::Hand.to_str()));
    // Parser-stamped mode (§5.2): HostCost → DistinctCost → ScoreSum →
    // tally precedence is classified at extraction now. A missing or
    // unexpected mode logs an error and falls back to the tally policy.
    match effect.filter().per_unit_mode {
        Some(crate::card::PerUnitMode::HostCost) => {
            // 「このメンバーのコストNにつき」 measures the HOST member's cost.
            req.host_cost
        }
        Some(crate::card::PerUnitMode::DistinctCost) => super::distinct_cost_units(
            effect,
            req.player,
            req.card_db,
            req.mods,
            req.host_card_id,
        ),
        Some(crate::card::PerUnitMode::ScoreSum) => resolve_per_unit_score_sum(
            effective,
            req.player,
            req.card_db,
            req.filter,
            effect.filter().state.as_ref().map(|s| s.as_str()),
            req.orientation_modifiers,
            Some(req.host_card_id),
        ),
        Some(crate::card::PerUnitMode::Tally) => resolve_per_unit_count(
            true,
            effective,
            req.player,
            req.card_db,
            req.filter,
            &[],
            effect.filter().state.as_ref().map(|s| s.as_str()),
            req.orientation_modifiers,
            Some(req.host_card_id),
        ),
        other => {
            log::error!(
                "[PER_UNIT] constant chain: per_unit_mode={other:?} is missing or not a constant mode — falling back to tally"
            );
            resolve_per_unit_count(
                true,
                effective,
                req.player,
                req.card_db,
                req.filter,
                &[],
                effect.filter().state.as_ref().map(|s| s.as_str()),
                req.orientation_modifiers,
                Some(req.host_card_id),
            )
        }
    }
}

fn resolve_draw_per_unit(req: &DrawPerUnitRequest<'_>) -> u8 {
    let effect = req.effect;
    let db = req.card_db;
    let raw = req.raw_per_unit_type;
    // Parser-stamped mode (§5.2): branch family classified at extraction.
    // The draw_member sub-branches (changed-state runtime set vs
    // group-filtered stage count) stay live-state reads under their mode.
    // A missing/unexpected mode logs an error and falls back to the raw
    // multiplier, the old chain's fallthrough.
    let raw_multiplier = |req: &DrawPerUnitRequest<'_>| {
        calculate_per_unit_multiplier(
            true,
            raw,
            req.player,
            db,
            req.orientation_modifiers,
            effect.filter().state.as_ref().map(|s| s.as_str()),
            effect.filter().group_names.as_deref().map(|g| g.as_slice()),
        )
    };
    match effect.filter().per_unit_mode {
        Some(crate::card::PerUnitMode::DiscardBatchTracked) => {
            let tracked = req.recently_moved.or(req.entry_snapshot);
            let tracked_filter = CardFilter::from_effect(effect);
            resolve_discard_per_unit_count(
                tracked,
                req.last_discard_count,
                db,
                &tracked_filter,
            )
        }
        Some(crate::card::PerUnitMode::ThisCostWaited) => {
            req.cost_waited_members.len().u8_count()
        }
        Some(crate::card::PerUnitMode::DrawMember) => {
            if raw == Some("member")
                && !req.changed_state_members.is_empty()
                && effect.filter().group_names.as_deref().is_none_or(|v| v.is_empty())
            {
                req.changed_state_members.len().u8_count()
            } else if matches!(raw, Some("member") | Some("members")) {
                match effect.filter().group_names.as_deref() {
                    Some(groups) if !groups.is_empty() => {
                        let exclude_self = effect.filter().exclude_self.unwrap_or(false);
                        let state_filter = effect.filter().state.as_ref().map(|s| s.as_str());
                        let om = req.orientation_modifiers;
                        let exclude = exclude_self.then_some(req.activating_card_id).flatten();
                        let n = req
                            .player
                            .stage
                            .stage
                            .iter()
                            .copied()
                            .filter(|&cid| {
                                stage_slot_matches(
                                    cid,
                                    state_filter,
                                    om,
                                    Some(groups),
                                    Some(db),
                                    exclude,
                                )
                            })
                            .count();
                        log::debug!(
                            "[PER_UNIT_DRAW] group member count={} groups={:?} exclude_self={} activating={:?}",
                            n,
                            groups,
                            exclude_self,
                            req.activating_card_id
                        );
                        n.u8_count()
                    }
                    _ => raw_multiplier(req),
                }
            } else {
                raw_multiplier(req)
            }
        }
        Some(crate::card::PerUnitMode::RawMultiplier) => raw_multiplier(req),
        other => {
            log::error!(
                "[PER_UNIT] draw chain: per_unit_mode={other:?} is missing or not a draw mode — falling back to raw multiplier"
            );
            raw_multiplier(req)
        }
    }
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
        policies::RAW_MULTIPLIER,
        policies::RAW_MULTIPLIER_TERMINAL,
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
    resolve_per_unit(&req, policies::TALLY, policies::TALLY_TERMINAL)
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
        let drop_host = (drop_host_exclude && filter.exclude_self == Some(-1))
            .then_some(host_card_id)
            .flatten();
        cards.to_mut().retain(|&cid| {
            stage_slot_matches(cid, state_filter, orientation_modifiers, None, None, drop_host)
        });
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
/// 「…のスコアの合計Nにつき」. Used by the gain and constant chains.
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
    resolve_per_unit(
        &req,
        policies::SCORE_SUM,
        policies::SCORE_SUM_TERMINAL,
    )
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
        policies::DISCARD_BATCH_TERMINAL,
    )
}
