//! `gain_resource` - the largest single action family in the engine.
//!
//! 160 of the 936 unique abilities in `cards/abilities.json`
//! (`docs/ABILITY_MATRIX.md`), 17% of all ability behaviour. Everything
//! that grants, splits, filters or applies a granted heart or blade is here,
//! along with the request structs that turn one effect into its blade and
//! heart target lists.
use crate::core::constants::CountCast;
use super::super::enums::{TargetPlayer, ZoneId};
use super::super::resolver::AbilityResolver;

use super::super::util;
use crate::ability::queue::ConditionalChoice;
use crate::card::{AbilityEffect};

use crate::game_state::GameState;
use smallvec::SmallVec;

use crate::{HashMap, HashSet};

#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use super::target::{position_limited_targets, same_name_targets};

/// Normalized resource kind for gain_resource effects. Card data spells the
/// resource in English or Japanese; matching raw strings ad hoc at every use
/// site is how EN/JA divergence bugs happen. Normalize once, match on this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResourceKind {
    Blade,
    Heart,
    /// Any other resource string (surplus_heart, etc.).
    Other,
}

impl ResourceKind {
    fn from_str(s: &str) -> Self {
        match s {
            "blade" => ResourceKind::Blade,
            "heart" => ResourceKind::Heart,
            _ => ResourceKind::Other,
        }
    }
}

/// Target sets resolved by [`AbilityResolver::resolve_gain_resource_targets`].
struct GainTargets {
    blade_targets: SmallVec<[i16; 8]>,
    heart_targets: Vec<i16>,
    heart_color_str: Option<String>,
    final_count: u8,
}

/// Everything [`AbilityResolver::resolve_gain_resource_targets`] needs to turn
/// one gain-resource effect into its blade and heart target lists.
///
/// These were 26 positional parameters. At that width every call site was an
/// unlabelled wall of arguments in which two adjacent `&[i16]` or two adjacent
/// `Option<SmallVec<..>>` were indistinguishable, and reordering one was a
/// silent bug rather than a compile error. Grouping them by where each value
/// comes from makes the shape of the operation readable and makes the grouping
/// itself the documentation.
#[derive(Clone)]
struct GainResourceRequest<'a> {
    // ── What is being gained, and how much ──
    kind: ResourceKind,
    /// The resource name, for diagnostics only.
    resource: &'a str,
    count: u8,
    /// Per-unit scaling, e.g. 「1枚につき」.
    per_unit: bool,
    per_unit_type_str: Option<&'a str>,

    // ── Who it goes to ──
    target: &'a str,
    /// The effect applies to every member, not a chosen set.
    is_all: bool,
    /// The target is the activating player, so no count truncation.
    is_self_target: bool,
    card_type_filter: Option<&'a str>,
    group_filter: Option<&'a str>,

    // ── Cards a preceding step already chose ──
    activating_card_id: Option<i16>,
    exclude_self_id: Option<i16>,
    /// Everything chosen so far in this action.
    all_selected: &'a [i16],
    /// What the immediately preceding step chose.
    selected_for_current: &'a [i16],
    /// Cards that have appeared this turn.
    appeared_ids: &'a HashSet<i16>,

    // ── Multipliers measured before this step ran ──
    last_energy: u8,
    last_discard_count: u8,
    recently_moved: &'a Option<SmallVec<[i16; 4]>>,
    entry_snapshot: &'a Option<SmallVec<[i16; 4]>>,
    preceding_moved: &'a Option<SmallVec<[i16; 4]>>,
    /// Cards THIS ability moved — see `this_ability_moved` in
    /// `execute_gain_resource`. The pool 「これにより…」 clauses count over.
    this_ability_moved: &'a Option<SmallVec<[i16; 4]>>,
    orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,

    /// A heart colour fixed by an enclosing effect (e.g. an energy placed for
    /// heart05). Wins over the effect's own heart colour.
    single_fixed_heart: Option<String>,
}

/// What [`AbilityResolver::calculate_gain_multiplier`] needs to turn a
/// per-unit 「1枚につき」 into a concrete count.
///
/// Same reasoning as [`GainResourceRequest`]: these were 12 positional
/// arguments, four of which were adjacent `&Option<SmallVec<..>>` or `&str`
/// that were indistinguishable at the call site, so a mis-ordered pair was a
/// silent wrong count rather than a compile error. Grouped by origin.
#[derive(Clone)]
pub(crate) struct GainMultiplierRequest<'a> {
    // ── The effect's own shape ──
    per_unit: bool,
    base_count: u8,
    per_unit_type_str: Option<&'a str>,
    target: &'a str,

    // ── Counts measured before this step ran ──
    recently_moved: &'a Option<SmallVec<[i16; 4]>>,
    entry_snapshot: &'a Option<SmallVec<[i16; 4]>>,
    /// Cards THIS ability moved — the pool 「これにより…」 clauses count over.
    /// Distinct from `recently_moved`, which is a game-wide movement tracker only
    /// some placement paths populate.
    this_ability_moved: &'a Option<SmallVec<[i16; 4]>>,
    last_energy: u8,
    last_discard_count: u8,

    // ── Filters and modifiers in force ──
    orientation_modifiers: &'a HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    filter: &'a crate::ability::util::CardFilter<'a>,
}

/// The boolean facts about one gain-or-loss step.
///
/// These travelled as a run of adjacent `bool` parameters, where a swapped pair
/// compiles cleanly and silently means the opposite — the worst kind of bug to
/// have, because nothing about the call site says which flag was which. Grouping
/// them makes the call site name each one, and the compiler checks the grouping.
#[derive(Clone, Copy, Default)]
pub(crate) struct ResourceFlags {
    /// The target is the activating player, so the count is not truncated.
    pub(crate) self_target: bool,
    /// Applies to every member rather than a chosen set.
    pub(crate) all: bool,
    /// Undone when the effect's duration ends.
    pub(crate) temporary: bool,
    /// A loss rather than a gain.
    pub(crate) negative: bool,
}

impl ResourceFlags {
    /// The flags for a blade gain: `all` and `temporary` are the only two that
    /// apply, and both vary, so there is no shorter spelling to reach for.
    pub(crate) fn for_blade(all: bool, temporary: bool) -> Self {
        Self {
            all,
            temporary,
            ..Self::default()
        }
    }
}

/// The part of `selected` chosen BEFORE the distinct-choice save point.
///
/// A saved distinct action excludes what was already chosen before the choice
/// so a card cannot be picked twice, while a later step in the same action
/// targets what the choice added (see [`selected_after_save`]). With no save
/// point, or one at or past the end, the whole selection is on one side of the
/// split.
fn selected_before_save(selected: &[i16], save_len: Option<u8>) -> Vec<i16> {
    match save_len {
        Some(n) if (n as usize) < selected.len() => selected[..n as usize].to_vec(),
        _ => selected.to_vec(),
    }
}

/// The part of `selected` chosen AFTER the distinct-choice save point.
fn selected_after_save(selected: &[i16], save_len: Option<u8>) -> Vec<i16> {
    match save_len {
        Some(n) if (n as usize) < selected.len() => selected[n as usize..].to_vec(),
        _ => selected.to_vec(),
    }
}

/// EffectData items for a temporary heart grant: one item per (target, colour)
/// with a canonical colour spelling (`HeartColor::to_string()`), so expiry's
/// `parse_heart_color` resolves the same colour that was granted.
fn heart_effect_items(
    targets: &[i16],
    distribution: &[(crate::card::HeartColor, u8)],
    is_negative: bool,
) -> Vec<crate::core::types::CardEffectItem> {
    let mut items = Vec::with_capacity(targets.len() * distribution.len());
    for &card_id in targets {
        for &(color, count) in distribution {
            let amount = if is_negative {
                -i16::from(count)
            } else {
                i16::from(count)
            };
            items.push(crate::core::types::CardEffectItem {
                card_id,
                amount,
                color: Some(color.to_string()),
            });
        }
    }
    items
}

/// EffectData items for a single-colour temporary heart grant.
fn single_color_heart_items(
    targets: &[i16],
    amount: i16,
    color: &str,
) -> Vec<crate::core::types::CardEffectItem> {
    targets
        .iter()
        .map(|&card_id| crate::core::types::CardEffectItem {
            card_id,
            amount,
            color: Some(color.to_string()),
        })
        .collect()
}

impl AbilityResolver {

    /// Grant a heart-color distribution to one card through the traced
    /// modifier API. Shared by every heart-granting path so sign handling
    /// and trace attribution cannot drift apart between copies.
    fn grant_heart_distribution(
        gs: &mut GameState,
        effect_text: &str,
        card_id: i16,
        distribution: &[(crate::card::HeartColor, u8)],
        is_negative: bool,
    ) {
        for &(color, dist_count) in distribution {
            let dist_amount = if is_negative {
                -i16::from(dist_count)
            } else {
                i16::from(dist_count)
            };
            gs.mods.add_heart_modifier_with_trace(
                card_id,
                color,
                dist_amount,
                &mut gs.ability_applications,
                gs.activating_card.unwrap_or(-1),
                effect_text,
            );
        }
    }

    /// Grant `amount` blades to one card through the traced modifier API.
    fn grant_blade(gs: &mut GameState, effect: &AbilityEffect, card_id: i16, amount: i16) {
        log::debug!(
            "[GRANT_BLADE_DEBUG] before card_id={} amount={} mod_before={}",
            card_id,
            amount,
            gs.mods.get_blade_modifier(card_id)
        );
        gs.mods.add_blade_modifier_with_trace(
            card_id,
            amount,
            &mut gs.ability_applications,
            gs.activating_card.unwrap_or(-1),
            &effect.text,
        );
        log::debug!(
            "[GRANT_BLADE_DEBUG] after card_id={} amount={} mod_after={}",
            card_id,
            amount,
            gs.mods.get_blade_modifier(card_id)
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_heart_to_card(
        &mut self,
        gs: &mut GameState,
        card_id: i16,
        heart_distribution: &[(crate::card::HeartColor, u8)],
        is_negative: bool,
        is_temporary: bool,
        effect_data: &mut Option<crate::core::types::EffectData>,
        heart_color_str: &Option<String>,
        heart_to_add: i16,
        effect_text: &str,
    ) {
        Self::grant_heart_distribution(gs, effect_text, card_id, heart_distribution, is_negative);
        if is_temporary && effect_data.is_none() {
            if heart_distribution.len() > 1 {
                let items = heart_effect_items(&[card_id], heart_distribution, is_negative);
                *effect_data = Some(crate::core::types::EffectData::MultiCard { items });
            } else {
                let color_name = heart_color_str.as_deref().unwrap_or("heart01");
                *effect_data = Some(Self::make_card_effect_data(
                    card_id,
                    heart_to_add,
                    Some(color_name),
                ));
            }
        }
    }

    /// The distinct heart colours among cards that recently reached the
    /// discard. Member cards carry their colours in `base_heart`; `need_heart`
    /// exists only on live cards and would miss every member.
    fn distinct_discarded_colors(
        card_db: &crate::card::CardDatabase,
        moved: Option<&SmallVec<[i16; 4]>>,
    ) -> SmallVec<[crate::card::HeartColor; 8]> {
        let mut distinct_colors: SmallVec<[crate::card::HeartColor; 8]> = SmallVec::new();
        let Some(moved) = moved else {
            return distinct_colors;
        };
        for &cid in moved {
            let Some(bh) = card_db.get_card(cid).and_then(|c| c.base_heart.as_ref()) else {
                continue;
            };
            for &(color, amt) in &bh.hearts {
                if amt > 0 && !distinct_colors.contains(&color) {
                    distinct_colors.push(color);
                }
            }
        }
        distinct_colors
    }

    pub(crate) fn handle_distinct_discarded_heart_colors(
        &self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<bool, String> {
        // Parser-stamped `heart_colors_from_discarded_cards`: grant 1 heart of
        // each distinct colour among the cards this ability just discarded
        // (LL-bp6-001 ab#1). No longer detected from field shape.
        if !effect.filter().heart_colors_from_discarded_cards
            .unwrap_or(false)
        {
            return Ok(false);
        }

        let card_db = self.card_db();
        let duration = effect.filter().duration.as_deref();
        let is_temporary = util::is_temporary_duration(duration);
        let target = effect.target_name().to_string();
        let activating_card_id = gs.activating_card;

        let recently_moved = gs.recently_moved_cards();
        let distinct_colors = Self::distinct_discarded_colors(&card_db, recently_moved.as_ref());

        log::debug!(
            "[BP6_HEART] distinct colors from {} discarded cards: {:?}",
            recently_moved.as_ref().map(|v| v.len()).unwrap_or(0),
            distinct_colors
        );

        let Some(card_id) = activating_card_id else {
            return Ok(true);
        };
        for color in &distinct_colors {
            gs.mods.add_heart_modifier_with_trace(
                card_id,
                *color,
                1,
                &mut gs.ability_applications,
                gs.activating_card.unwrap_or(-1),
                &effect.text,
            );
            gs.record_ability_application(
                card_id,
                effect.text.to_string(),
                "heart_bonus",
                card_id,
                Some(color.index().u8_count()),
                1,
            );
        }
        if is_temporary && !distinct_colors.is_empty() {
            let color_names: Vec<String> = distinct_colors
                .iter()
                .map(|c| format!("{:?}", c).to_lowercase())
                .collect();
            let items: Vec<crate::core::types::CardEffectItem> = distinct_colors
                .iter()
                .map(|color| crate::core::types::CardEffectItem {
                    card_id,
                    amount: 1,
                    color: Some(color.to_string()),
                })
                .collect();
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::GainHeart,
                duration,
                &target,
                &format!("Gain 1 heart of each color: {}", color_names.join(", ")),
                Some(crate::core::types::EffectData::MultiCard { items }),
            );
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
pub(crate) fn execute_gain_surplus_heart(
        &self,
        gs: &mut GameState,
        _effect: &AbilityEffect,
        target: &str,
        is_temporary: bool,
        duration: Option<&str>,
        sign: Option<&str>,
        is_all: bool,
    ) -> Result<(), String> {
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let is_p1 = player.id == gs.player1.id;
        let old = if sign == Some("negative") && is_all {
            // Compute surplus from snapshot total_hearts minus requirements,
            // so test modifications to the snapshot (e.g. total_hearts)
            // are reflected in last_surplus_loss_count.
            let pid = if is_p1 {
                &gs.player1.id
            } else {
                &gs.player2.id
            };
            let v = gs
                .performance_snapshots
                .iter()
                .rev()
                .find(|s| &s.player_id == pid && s.turn == gs.turn_number)
                .map(|s| {
                    // A generated (but legal) deck can hold a live whose
                    // requirement exceeds the hearts in the snapshot; losing
                    // "all surplus hearts" then means losing none, not a panic.
                    // Keep the arithmetic in u32 and clamp before narrowing.
                    let total: u32 = s.total_hearts.iter().map(|&x| u32::from(x)).sum();
                    let required: u32 = s
                        .lives
                        .iter()
                        .flat_map(|l| l.required.iter())
                        .map(|&x| u32::from(x))
                        .sum();
                    u8::try_from(total.saturating_sub(required)).unwrap_or(u8::MAX)
                })
                .unwrap_or(if is_p1 {
                    gs.self_live_surplus_count
                } else {
                    gs.opponent_live_surplus_count
                });
            gs.mods.set_last_surplus_loss_count(v);
            if is_p1 {
                gs.self_live_surplus_count = 0;
            } else {
                gs.opponent_live_surplus_count = 0;
            }
            Some(v)
        } else {
            None
        };
        if is_temporary {
            let desc = format!(
                "{} all surplus hearts",
                if sign == Some("negative") {
                    "Lose"
                } else {
                    "Gain"
                }
            );
            let effect_data = old.map(|v| crate::core::types::EffectData::SurplusHeart {
                is_p1,
                old_value: v,
            });
            util::push_temporary_effect(
                gs,
            crate::core::types::TemporaryEffectKind::GainSurplusHeart,
            duration,
                target,
                &desc,
                effect_data,
            );
        }

        Ok(())
    }

    pub(crate) fn calculate_gain_multiplier(
        &self,
        gs: &GameState,
        effect: &AbilityEffect,
        req: &GainMultiplierRequest<'_>,
    ) -> u8 {
        let GainMultiplierRequest {
            per_unit,
            base_count,
            per_unit_type_str,
            target,
            recently_moved,
            entry_snapshot,
            last_energy,
            last_discard_count,
            this_ability_moved,
            orientation_modifiers,
            filter,
        } = req.clone();
        if !per_unit {
            return base_count;
        }
        let card_db = self.card_db();
        let Some(player) = gs.try_resolve_target_player(target) else {
            return 0;
        };

        // Shared per-unit resolution: member-with-energy, activated-history,
        // score, revealed, paid, tally, then source overrides, all in
        // util::resolve_per_unit_matching_count.
        let revealed = util::revealed_cards_of(gs, target);
        let matching_count = util::resolve_per_unit_matching_count(&util::PerUnitCountRequest::Gain(
            util::GainPerUnitRequest {
                effect,
                raw_per_unit_type: per_unit_type_str,
                player,
                card_db: &card_db,
                filter,
                orientation_modifiers,
                activated_this_turn: &gs.cards_activated_this_turn,
                revealed_cards: &revealed,
                recently_moved: recently_moved.as_ref(),
                entry_snapshot: entry_snapshot.as_ref(),
                this_ability_moved: this_ability_moved.as_ref(),
                last_energy,
                last_discard_count,
            },
        ));
        // `.max(1)`: `unwrap_or(1)` only covers an ABSENT field, so a decoded
        // `per_unit_count: 0` reached the division and panicked. Every other
        // per-unit site in the engine (ability/util.rs, effects/deck.rs) already
        // clamps; this was the odd one out.
        let per_unit_count_val = effect.filter().per_unit_count.unwrap_or(1).max(1);
        let mut units = matching_count / per_unit_count_val;
        if effect.max.unwrap_or(false) {
            if let Some(cap) = effect.count {
                units = units.min(cap);
            }
        }
        // Also cap by max_repeats (aliased as repeat_limit), used
        // when the parser sets it as the sole cap on per_unit effects
        // (e.g. "N枚までしか数えない" text constraints).
        if let Some(cap) = effect.filter().repeat_limit {
            units = units.min(cap);
        }
        let per_unit_base = if effect.max.unwrap_or(false) {
            1
        } else {
            effect.filter().resource_icon_count
                .unwrap_or(effect.count_or(1))
        };
        log::debug!(
            "[GAIN_MULT] matching={matching_count} per_unit_count_val={per_unit_count_val} units={units} base={per_unit_base}"
        );
        units * per_unit_base
    }

    fn gain_heart_colors_from_selected_card(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let card_db = self.card_db();
        // Read the debug flag once: it is a relaxed atomic load and this path
        // reads it on every traced mutation below.
        let debug =
            crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed);
        let target_ids: Vec<i16> = {
            let target_str = effect.target_name().to_string();
            let Some(player) = gs.try_resolve_target_player_mut(&target_str) else {
                return Err(format!(
                    "unresolvable target '{target_str}' — refusing (wrong-player guard)"
                ));
            };
            player
                .stage
                .stage
                .iter()
                .cloned()
                .filter(|&tid| {
                    tid != -1
                        && crate::ability::util::card_matches_characters(
                            &card_db,
                            tid,
                            effect.filter().characters.as_deref().map(|v| &**v),
                        )
                })
                .collect()
        };
        if debug {
            log::debug!("[GR_SELECTED_CARD] entering branch. selected_cards={:?} target_ids={:?} gs.activating={:?}",
                self.selection.cards, target_ids, gs.activating_card);
        }
        if let Some(&selected_id) = self.selection.cards.first() {
            if let Some(selected_card) = card_db.get_card(selected_id) {
                if debug {
                    log::debug!("[GR_SELECTED_BH] selected_id={} has_base_heart={} hearts_count={}",
                        selected_id,
                        selected_card.base_heart.is_some(),
                        selected_card
                            .base_heart
                            .as_ref()
                            .map(|bh| bh.hearts.len())
                            .unwrap_or(0));
                }
                if let Some(ref base_heart) = selected_card.base_heart {
                    for &target_id in &target_ids {
                        for &color in base_heart.hearts.keys() {
                            if debug {
                                log::debug!("[GR_APPLY] target={} color={:?} before={}",
                                    target_id,
                                    color,
                                    gs.mods.get_heart_modifier(target_id, color));
                            }
                            gs.mods.add_heart_modifier_with_trace(
                                target_id,
                                color,
                                1,
                                &mut gs.ability_applications,
                                target_id,
                                &effect.text,
                            );
                            if debug {
                                log::debug!("[GR_APPLY] target={} color={:?} after={}",
                                    target_id,
                                    color,
                                    gs.mods.get_heart_modifier(target_id, color));
                            }
                            if effect.filter().duration.as_deref() == Some("live_end") {
                                let effect_data = crate::core::types::EffectData::SingleCard {
                                    card_id: target_id,
                                    amount: 1,
                                    color: Some(color.to_string()),
                                };
                                crate::ability::util::push_temporary_effect(
                                    gs,
                                    crate::core::types::TemporaryEffectKind::GainHeart,
                                    Some("live_end"),
                                    "self",
                                    &format!("Gain +1 {:?} from selected card", color),
                                    Some(effect_data),
                                );
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn gain_heart_all_type(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let target_str = effect.target_name().to_string();
        // Capture values before mutable borrow of gs
        let triggering_member = gs
            .ability_queue
            .current_entry()
            .and_then(|e| e.triggering_member_id);
        let activating = gs.activating_card;
        let has_explicit_target = effect.target.as_deref().is_some();
        let Some(player) = gs.try_resolve_target_player_mut(&target_str) else {
            return Err(format!(
                "unresolvable target '{target_str}' — refusing (wrong-player guard)"
            ));
        };
        let card_id = triggering_member.or_else(|| {
            if let Some(pos) = effect.filter().position.as_deref() {
                let pos_str = pos.get_position()?;
                let idx = crate::ability::util::stage_position_index(pos_str)?;
                if idx < player.stage.stage.len() && player.stage.stage[idx] != -1 {
                    Some(player.stage.stage[idx])
                } else {
                    None
                }
            } else if has_explicit_target {
                player.stage.stage.iter().find(|&&id| id != -1).copied()
            } else {
                activating
            }
        });
        if let Some(card_id) = card_id {
            let amount = i16::from(effect.count_or(1));
            gs.mods.add_heart_modifier_with_trace(
                card_id,
                crate::card::HeartColor::All,
                amount,
                &mut gs.ability_applications,
                card_id,
                &effect.text,
            );
            if effect.filter().duration.as_deref() == Some("live_end") {
                let effect_data = crate::core::types::EffectData::SingleCard {
                    card_id,
                    amount,
                    color: Some("all".to_string()),
                };
                crate::ability::util::push_temporary_effect(
                    gs,
                    crate::core::types::TemporaryEffectKind::GainHeart,
                    Some("live_end"),
                    "self",
                    &format!("Gain {} all-heart", amount),
                    Some(effect_data),
                );
            }
        }
        Ok(())
    }

    /// E6 extraction: the moved-card pools a gain step counts over —
    /// `(recently_moved, entry_snapshot, this_ability_moved, preceding_moved)`.
    /// `this_ability_moved` reads the resolver's own record (not reset between
    /// steps, so a second step sees exactly the first step's cards); the
    /// global `recently_moved_cards` misses any-order deck placements, which
    /// is how PL!S-bp7-007-P credited blades for hand cards instead of the
    /// two placed 『Aqours』 members.
    fn moved_pools(
        &self,
        gs: &GameState,
    ) -> (
        Option<SmallVec<[i16; 4]>>,
        Option<SmallVec<[i16; 4]>>,
        Option<SmallVec<[i16; 4]>>,
        Option<SmallVec<[i16; 4]>>,
    ) {
        let recently_moved = gs.recently_moved_cards();
        let entry_snapshot = gs.entry_trigger_moved_cards();
        let last_cost_moved = gs.mods.last_cost_moved_card_ids.clone();
        let this_ability_moved: Option<SmallVec<[i16; 4]>> =
            if self.selection.moved_cards.is_empty() {
                None
            } else {
                Some(self.selection.moved_cards.iter().copied().collect())
            };
        let preceding_moved: Option<SmallVec<[i16; 4]>> = entry_snapshot
            .clone()
            .or_else(|| {
                let rm = recently_moved.clone()?;
                if rm.is_empty() {
                    None
                } else {
                    Some(rm)
                }
            })
            .or_else(|| {
                if last_cost_moved.is_empty() {
                    None
                } else {
                    Some(last_cost_moved.clone())
                }
            });
        (recently_moved, entry_snapshot, this_ability_moved, preceding_moved)
    }

    /// E6 extraction: accumulated selection, pre-filtered to this effect's
    /// characters to prevent cross-character leakage in sequential chains.
    /// Returns `(all_selected, selected_for_current)`.
    fn selected_for_current(
        &self,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
    ) -> (SmallVec<[i16; 8]>, Vec<i16>) {
        let all_selected: SmallVec<[i16; 8]> = self.selection.cards.iter().copied().collect();
        let selected_for_current: Vec<i16> = if !all_selected.is_empty() {
            if let Some(chars) = effect.filter().characters.as_deref() {
                all_selected
                    .iter()
                    .filter(|&&cid| {
                        crate::ability::util::card_matches_characters(card_db, cid, Some(chars))
                    })
                    .copied()
                    .collect()
            } else {
                all_selected.iter().copied().collect()
            }
        } else {
            Vec::new()
        };
        (all_selected, selected_for_current)
    }

    /// E6 extraction: the fixed-heart resolution prologue of
    /// `execute_gain_resource` (preceding select's chosen colour, else a
    /// heart-colour prompt for non-per-unit heart gains). `PromptOpened`
    /// means a choice is now pending and the caller must return Ok.
    fn resolve_single_fixed_heart(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        resource: &str,
        count: u8,
        per_unit: bool,
        kind: ResourceKind,
        heart_selection: bool,
    ) -> Result<Option<Option<String>>, String> {
        let existing_choice =
            gs.ability_queue
                .current_entry()
                .and_then(|e| match &e.conditional_choice {
                    Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                    _ => None,
                });
        if let Some(chosen) = existing_choice {
            return Ok(Some(Some(chosen)));
        }
        if per_unit && kind == ResourceKind::Heart {
            return Ok(Some(None));
        }
        let effective_heart_colors: Vec<String> = effect.filter().heart_color.as_deref()
            .map(|hc| vec![hc.to_string()])
            .unwrap_or_else(|| effect.filter().heart_colors.as_slice().to_vec());
        let result = self.resolve_gain_heart_color(
            gs,
            effect,
            resource,
            count,
            &effective_heart_colors,
            heart_selection,
        )?;
        if self.awaiting.choice.is_some() {
            return Ok(None);
        }
        Ok(Some(result.or_else(|| {
            if kind == ResourceKind::Heart {
                gs.ability_queue
                    .current_entry()
                    .and_then(|e| match &e.conditional_choice {
                        Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                        _ => None,
                    })
                    .or_else(|| {
                        // Fallback: conditional_on.rs records the chosen colour in
                        // prohibition_effects as "selected_heart_color:{color}" before
                        // clear_choice_meta resets conditional_choice.
                        gs.prohibition_effects
                            .iter()
                            .find_map(|e| e.selected_heart_color())
                            .map(|s| s.to_string())
                    })
            } else {
                None
            }
        })))
    }

    /// Whether this gain-resource effect targets ALL matching cards
    /// (E6 extraction from `execute_gain_resource`): the `all` flag, or a
    /// member-targeting clause with no source/count/exclude limits.
    fn gain_is_all_targets(effect: &AbilityEffect, is_self_target: bool) -> bool {
        effect.filter().all.unwrap_or(false)
            || (effect.source.map(|z| z.as_str()).is_none()
                && effect.filter().card_type.as_ref() == Some(&crate::card::CardType::Member)
                && matches!(
                    effect.target_name_player(),
                    Some(TargetPlayer::Self_) | Some(TargetPlayer::Opponent)
                )
                && !is_self_target
                && effect.filter().exclude_self.is_none()
                && effect.filter().target_count.is_none())
            // Also detect "all members" when the effect has no target_count limit
            // and targets "self"/"opponent" members (e.g. "自分のステージにいるメンバーは")
            || (effect.filter().card_type.as_ref() == Some(&crate::card::CardType::Member)
                && matches!(
                    effect.target_name_player(),
                    Some(TargetPlayer::Self_) | Some(TargetPlayer::Opponent)
                )
                && effect.filter().target_count.is_none()
                && effect.filter().distinct.as_deref().copied().is_none())
    }

    /// E6 extraction: appeared/moved-this-turn candidate set, pre-computed
    /// before the mutable player borrow in target resolution.
    fn precompute_appeared_ids(
        gs: &GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> HashSet<i16> {
        // Issue 6: Pre-compute appeared/moved-this-turn sets before mutable borrow
        if effect.filter().timing_condition.as_deref() == Some("appeared_this_turn") {
            let Some(p) = gs.try_resolve_target_player(target) else {
                return HashSet::default();
            };
            p.stage
                .stage
                .iter()
                .filter(|&&cid| cid != -1 && gs.has_card_appeared_this_turn(cid))
                .copied()
                .collect()
        } else if effect.filter().timing_condition.as_deref() == Some("moved_this_turn") {
            let area_moved_ids: HashSet<i16> = gs
                .turn_area_movements()
                .map(|m| m.moved_card_id)
                .collect();
            let Some(p) = gs.try_resolve_target_player(target) else {
                return HashSet::default();
            };
            p.stage
                .stage
                .iter()
                .filter(|&&cid| {
                    if cid == -1 {
                        return false;
                    }
                    // Prefer the derived turn-area view (precise area-move
                    // tracking), fall back to cards_moved_this_turn for compat.
                    if !area_moved_ids.is_empty() {
                        area_moved_ids.contains(&cid)
                    } else {
                        gs.cards_moved_this_turn.iter().any(|x| x == &cid)
                    }
                })
                .copied()
                .collect()
        } else {
            HashSet::default()
        }
    }

    /// E6 extraction: record resolved grant targets in the shared selection
    /// so the next sequential action can exclude them. Only when the effect
    /// carries an explicit selection limit (target_count/distinct), to avoid
    /// polluting all_selected for blanket effects.
    fn store_gain_selected_targets(
        &mut self,
        effect: &AbilityEffect,
        kind: ResourceKind,
        blade_targets: &[i16],
        heart_targets: &[i16],
    ) {
        if effect.filter().target_count.is_some() || effect.filter().distinct.as_deref().copied().is_some() {
            let selected_targets: Vec<i16> = if kind == ResourceKind::Blade {
                blade_targets.to_vec()
            } else {
                heart_targets.to_vec()
            };
            for &cid in &selected_targets {
                if !self.selection.cards.contains(&cid) {
                    self.selection.cards.push(cid);
                }
            }
        }
    }

    /// E6 extraction: heart distribution for fixed multi-color grants —
    /// distribute the count across all specified colors instead of using a
    /// single color.
    fn heart_distribution_for(
        effect: &AbilityEffect,
        resource: &str,
        heart_selection: bool,
        final_count: u8,
        heart_color_str: &Option<String>,
    ) -> Vec<(crate::card::HeartColor, u8)> {
        let heart_color_val = crate::card::parse_heart_color(
            heart_color_str
                .as_deref()
                .unwrap_or(crate::ability::util::HEART_ALL_KEY),
        );
        if resource == "heart"
            && !heart_selection
            && !effect.filter().heart_colors.as_slice().is_empty()
            && (final_count as usize) >= effect.filter().heart_colors.as_slice().len()
        {
            let colors = effect.filter().heart_colors.as_slice();
            let per_color = crate::ability::util::heart_gain_per_entry(
                i32::from(final_count),
                colors,
            )
            .u8_count();
            colors
                .iter()
                .map(|c| (crate::card::parse_heart_color(c), per_color))
                .collect()
        } else {
            vec![(heart_color_val, final_count)]
        }
    }

    /// E6 extraction: the self-target grant branch of
    /// `execute_gain_resource`. Returns None when there is no activating
    /// card (caller falls through), Some(Err) when the activating card is
    /// not on stage, Some(Ok) after granting + temporary registration.
    #[allow(clippy::too_many_arguments)]
    fn try_apply_self_target_gain(
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        target: &str,
        activating_card_id: Option<i16>,
        blades_to_add: i16,
        heart_distribution: &[(crate::card::HeartColor, u8)],
        is_negative: bool,
        is_temporary: bool,
        duration: Option<&str>,
        resource: &str,
        final_count: u8,
    ) -> Option<Result<(), String>> {
        let card_id = activating_card_id?;
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return Some(Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            )));
        };
        if !player.stage.stage.contains(&card_id) {
            return Some(Err(
                "Cannot use self_target on gain_resource: activating card not on stage"
                    .to_string(),
            ));
        }
        let mut effect_data: Option<crate::core::types::EffectData> = None;
        if kind == ResourceKind::Blade {
            Self::grant_blade(gs, effect, card_id, blades_to_add);
            if is_temporary {
                effect_data = Some(Self::make_card_effect_data(card_id, blades_to_add, None));
            }
        }
        if kind == ResourceKind::Heart {
            Self::grant_heart_distribution(
                gs,
                &effect.text,
                card_id,
                heart_distribution,
                is_negative,
            );
            if is_temporary && effect_data.is_none() {
                let items = heart_effect_items(&[card_id], heart_distribution, is_negative);
                effect_data = Some(crate::core::types::EffectData::MultiCard { items });
            }
        }
        if is_temporary {
            util::push_temporary_effect(
                gs,
                if kind == ResourceKind::Blade {
                    crate::core::types::TemporaryEffectKind::GainBlade
                } else {
                    crate::core::types::TemporaryEffectKind::GainHeart
                },
                duration,
                target,
                &format!("Gain {} {}", final_count, resource),
                effect_data,
            );
        }
        Some(Ok(()))
    }

    /// E6 extraction: group_reference "same_group_name" — filter heart
    /// targets to only include cards whose group name (c.group, card
    /// position ②) matches the group of the card discarded as cost
    /// (tracked in self.selection.moved_cards).
    fn filter_same_group_heart_targets(
        &self,
        gs: &GameState,
        effect: &AbilityEffect,
        heart_targets: &mut Vec<i16>,
    ) {
        if effect.filter().group_reference.as_deref() == Some("same_group_name") {
            log::debug!("[SAME_GROUP] moved_cards={:?}", self.selection.moved_cards);
            let ref_group: Option<String> = self
                .selection
                .moved_cards
                .first()
                .and_then(|cid| {
                    let c = gs.card_database.get_card(*cid);
                    log::debug!(
                        "[SAME_GROUP] cid={} card={:?}",
                        cid,
                        c.as_ref().map(|c| (&c.name, &c.group))
                    );
                    c
                })
                .map(|c| c.group.to_string());
            log::debug!("[SAME_GROUP] ref_group={:?}", ref_group);
            if let Some(ref group) = ref_group {
                let before = heart_targets.len();
                heart_targets.retain(|cid: &i16| {
                    let matches =
                        util::card_matches_group_str(&gs.card_database, *cid, Some(group.as_str()));
                    log::debug!(
                        "[SAME_GROUP] cid={} matches={} group={}",
                        cid,
                        matches,
                        group
                    );
                    matches
                });
                log::debug!(
                    "[SAME_GROUP] heart_targets: {} -> {}",
                    before,
                    heart_targets.len()
                );
            }
        }
    }

    /// E6 extraction: temporary-effect registration + rule-log tail of
    /// `execute_gain_resource`.
    #[allow(clippy::too_many_arguments)]
    fn finish_gain_resource_log(
        &self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        resource: &str,
        duration: Option<&str>,
        target: &str,
        final_count: u8,
        is_temporary: bool,
        effect_data: Option<crate::core::types::EffectData>,
    ) {
        // Resource gain details captured in structured ability_resolution entry
        if is_temporary {
            util::push_temporary_effect(
                gs,
                if kind == ResourceKind::Blade {
                    crate::core::types::TemporaryEffectKind::GainBlade
                } else {
                    crate::core::types::TemporaryEffectKind::GainHeart
                },
                duration,
                target,
                &format!("Gain {} {}", final_count, resource),
                effect_data,
            );
        }
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_gain_resource:n={},type={}]]",
            pp,
            act_name,
            effect.count.unwrap_or(1),
            effect.filter().resource.as_deref().unwrap_or("?")
        ));
    }

    pub fn execute_gain_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::debug!("[GR_ENTER] resource={:?} count={:?} target_count={:?} source={:?} card_type={:?} target={:?} exclude_self={:?} target_from_sel={:?}",
                effect.filter().resource.as_deref(), effect.count, effect.filter().target_count, effect.source.map(|z| z.as_str()), effect.filter().card_type.as_ref(), effect.target.as_deref(), effect.filter().exclude_self, effect.filter().target_from_selection);
        }
        // heart_colors_from_selected_card: gain 1 heart of each color
        // that the previously-selected card in the sequential has (base_heart).
        if effect.filter().resource.as_deref() == Some("heart")
            && effect.filter().heart_colors_from_selected_card
                .unwrap_or(false)
        {
            return self.gain_heart_colors_from_selected_card(gs, effect);
        }

        if effect.filter().resource.as_deref() == Some("heart")
            && effect.filter().heart_type.as_deref() == Some("all")
        {
            return self.gain_heart_all_type(gs, effect);
        }

        if self.handle_distinct_discarded_heart_colors(gs, effect)? {
            return Ok(());
        }
        let resource = effect.filter().resource.as_deref().unwrap_or("");
        // Normalize once — card data spells resources in EN or JA; ad-hoc
        // string matching scattered through this function is how the two
        // spellings drift apart.
        let kind = ResourceKind::from_str(&resource);
        let count = effect.filter().resource_icon_count
            .unwrap_or(effect.count_or(1));
        let target = effect.target_name();
        let duration = effect.filter().duration.as_deref();
        let is_temporary = util::is_temporary_duration(duration);
        let card_type_filter = effect.filter().card_type.as_ref().map(|s| s.as_card_str());
        let group_filter = effect.group_name();
        let per_unit_type_str = effect.filter().per_unit_type.as_deref();
        let heart_selection = effect.filter().heart_selection.unwrap_or(false);
        let per_unit = effect.filter().per_unit.unwrap_or(false);
        let sign_binding = effect.filter().sign.as_deref();
        let sign = sign_binding;
        let activating_card_id = gs.activating_card;
        let card_db = self.card_db();
        let is_self_target = effect.is_self_target();
        let last_discard_count = gs.mods.last_cost_discard_count;
        let is_all = Self::gain_is_all_targets(effect, is_self_target);

        if resource == "surplus_heart" {
            return self.execute_gain_surplus_heart(
                gs,
                effect,
                &target,
                is_temporary,
                duration,
                sign,
                is_all,
            );
        }

        // If a preceding select action already set the heart color in
        // conditional_choice, use it directly — skip any heart_colors prompt.
        // This handles both per_unit and non-per_unit gain_resource that
        // follow a select in a sequential effect.
        let single_fixed_heart = match self.resolve_single_fixed_heart(
            gs, effect, resource, count, per_unit, kind, heart_selection,
        )? {
            Some(fixed) => fixed,
            None => return Ok(()),
        };

        let (all_selected, selected_for_current) =
            self.selected_for_current(effect, &card_db);

        let (recently_moved, entry_snapshot, this_ability_moved, preceding_moved) =
            self.moved_pools(gs);

        let exclude_self_id = if effect.filter().exclude_self.unwrap_or(false) {
            gs.activating_card
        } else {
            None
        };

        let activating_is_member = activating_card_id
            .and_then(|cid| card_db.get_card(cid))
            .map_or(false, |c| c.is_member());
        let choice_created = self.try_create_target_selection_choice(
            gs,
            effect,
            kind,
            &resource,
            count,
            &target,
            is_self_target,
            activating_is_member,
            per_unit,
            exclude_self_id,
            &preceding_moved,
            all_selected.as_slice(),
            &selected_for_current,
        )?;
        if choice_created {
            return Ok(());
        }

        let orientation_modifiers = gs.mods.orientation_modifiers.clone();
        let last_energy = gs.mods.last_cost_energy_count;
        // Fail-closed: refuse here so an unresolvable target cannot reach
        // resolve_gain_resource_targets' empty-target fallback grants
        // (apply_blade_resource / apply_heart_resource) in this caller.
        if gs.try_resolve_target_player(target).is_none() {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        }
        let appeared_ids = Self::precompute_appeared_ids(gs, effect, &target);
        let GainTargets {
            blade_targets,
            mut heart_targets,
            heart_color_str,
            final_count,
        } = self.resolve_gain_resource_targets(
            gs,
            effect,
            &GainResourceRequest {
                kind,
                resource: resource,
                count,
                per_unit,
                per_unit_type_str,
                this_ability_moved: &this_ability_moved,
                target: target,
                is_all,
                is_self_target,
                card_type_filter: card_type_filter,
                group_filter: group_filter,
                activating_card_id,
                exclude_self_id,
                all_selected: &all_selected,
                selected_for_current: &selected_for_current,
                appeared_ids: &appeared_ids,
                last_energy,
                last_discard_count,
                recently_moved: &recently_moved,
                entry_snapshot: &entry_snapshot,
                preceding_moved: &preceding_moved,
                orientation_modifiers: &orientation_modifiers,
                single_fixed_heart: single_fixed_heart.clone(),
            },
        );

        self.store_gain_selected_targets(effect, kind, &blade_targets, &heart_targets);

        let mut effect_data: Option<crate::core::types::EffectData> = None;
        let is_negative = sign == Some("negative");
        let blades_to_add = if is_negative {
            -i16::from(final_count)
        } else {
            i16::from(final_count)
        };
        let heart_to_add = if is_negative {
            -i16::from(final_count)
        } else {
            i16::from(final_count)
        };
        let heart_distribution = Self::heart_distribution_for(
            effect,
            &resource,
            heart_selection,
            final_count,
            &heart_color_str,
        );

        if is_self_target {
            if let Some(result) = Self::try_apply_self_target_gain(
                gs,
                effect,
                kind,
                &target,
                activating_card_id,
                blades_to_add,
                &heart_distribution,
                is_negative,
                is_temporary,
                duration,
                &resource,
                final_count,
            ) {
                return result;
            }
        }

        let blade_targets_save = blade_targets.clone();
        if let Some(ed) = self.apply_blade_resource(
            gs,
            effect,
            kind,
            &blade_targets,
            activating_card_id,
            &all_selected,
            ResourceFlags::for_blade(is_all, is_temporary),
            final_count,
            blades_to_add,
        ) {
            effect_data = Some(ed);
        }

        self.filter_same_group_heart_targets(gs, effect, &mut heart_targets);

        if let Some(ed) = self.apply_heart_resource(
            gs,
            effect,
            kind,
            heart_targets,
            activating_card_id,
            ResourceFlags {
                self_target: is_self_target,
                all: is_all,
                temporary: is_temporary,
                negative: is_negative,
            },
            &heart_distribution,
            &heart_color_str,
            heart_to_add,
            final_count,
        ) {
            effect_data = Some(ed);
        }

        // Store effect_data for blade cleanup.
        if is_temporary && effect_data.is_none() && kind == ResourceKind::Blade {
            let items: Vec<crate::core::types::CardEffectItem> = blade_targets_save
                .iter()
                .map(|&cid| crate::core::types::CardEffectItem {
                    card_id: cid,
                    amount: final_count as i16,
                    color: None,
                })
                .collect();
            effect_data = Some(crate::core::types::EffectData::MultiCard { items });
        }

        self.finish_gain_resource_log(
            gs,
            effect,
            kind,
            &resource,
            duration,
            &target,
            final_count,
            is_temporary,
            effect_data,
        );
        Ok(())
    }

    /// Apply heart modifiers to the resolved targets. Returns the effect data
    /// to register for temporary-effect cleanup, if any. Extracted verbatim
    /// from `execute_gain_resource` — see docs/CODE_AUDIT_2026-08-23.md (C1).
    #[allow(clippy::too_many_arguments)]
    fn apply_heart_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        heart_targets: Vec<i16>,
        activating_card_id: Option<i16>,
        flags: ResourceFlags,
        heart_distribution: &[(crate::card::HeartColor, u8)],
        heart_color_str: &Option<String>,
        heart_to_add: i16,
        final_count: u8,
    ) -> Option<crate::core::types::EffectData> {
        let ResourceFlags {
            self_target: is_self_target,
            all: is_all,
            temporary: is_temporary,
            negative: is_negative,
        } = flags;
        if kind != ResourceKind::Heart {
            return None;
        }
        let mut effect_data: Option<crate::core::types::EffectData> = None;
        if heart_targets.is_empty() {
            if let Some(card_id) =
                Self::implicit_heart_target(gs, effect, is_self_target, activating_card_id)
            {
                self.apply_heart_to_card(
                    gs,
                    card_id,
                    heart_distribution,
                    is_negative,
                    is_temporary,
                    &mut effect_data,
                    heart_color_str,
                    heart_to_add,
                    &effect.text,
                );
            }
        } else if is_self_target
            || Self::is_broadly_self(effect, is_self_target, activating_card_id)
        {
            if let Some(card_id) = activating_card_id {
                self.apply_heart_to_card(
                    gs,
                    card_id,
                    heart_distribution,
                    is_negative,
                    is_temporary,
                    &mut effect_data,
                    heart_color_str,
                    heart_to_add,
                    &effect.text,
                );
            }
        } else {
            let targets: Vec<i16> =
                if is_all || effect.filter().multiple_targets.unwrap_or(false) {
                    heart_targets.clone()
                } else {
                    heart_targets
                        .into_iter()
                        .take(final_count as usize)
                        .collect()
                };
            log::debug!(
                "[HEART_APPLY] targets={:?} is_all={} final_count={}",
                targets,
                is_all,
                final_count
            );
            for &card_id in &targets {
                log::debug!(
                    "[HEART_APPLY] adding heart04 to card_id={}, activating={:?}",
                    card_id,
                    gs.activating_card
                );
                for &(color, _) in heart_distribution {
                    log::debug!(
                        "[HEART_APPLY]   color={:?} current_mod={}",
                        color,
                        gs.mods.get_heart_modifier(card_id, color)
                    );
                }
                Self::grant_heart_distribution(gs, &effect.text, card_id, heart_distribution, is_negative);
            }
            // Build effect_data for heart cleanup on expiry
            if is_temporary && effect_data.is_none() && !targets.is_empty() {
                let items = if heart_distribution.len() > 1 {
                    heart_effect_items(&targets, heart_distribution, is_negative)
                } else {
                    let color_name = heart_color_str.as_deref().unwrap_or("heart01");
                    single_color_heart_items(&targets, heart_to_add, color_name)
                };
                effect_data = Some(crate::core::types::EffectData::MultiCard { items });
            }
        }
        effect_data
    }

    /// Apply blade modifiers to the resolved targets. Returns the effect data
    /// to register for temporary-effect cleanup, if any. Extracted verbatim
    /// from `execute_gain_resource` — see docs/CODE_AUDIT_2026-08-23.md (C1).
    #[allow(clippy::too_many_arguments)]
    fn apply_blade_resource(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        kind: ResourceKind,
        blade_targets: &SmallVec<[i16; 8]>,
        activating_card_id: Option<i16>,
        all_selected: &[i16],
        flags: ResourceFlags,
        final_count: u8,
        blades_to_add: i16,
    ) -> Option<crate::core::types::EffectData> {
        let ResourceFlags {
            all: is_all,
            temporary: is_temporary,
            ..
        } = flags;
        if kind != ResourceKind::Blade {
            return None;
        }
        let mut effect_data: Option<crate::core::types::EffectData> = None;
        if blade_targets.is_empty() {
            if is_all
                && effect.filter().group_names.as_deref().is_none()
                && effect.filter().card_type.as_ref().is_none()
                && effect.filter().characters.as_deref().is_none()
                && effect.filter().timing_condition.as_deref().is_none()
                && effect.filter().position.as_deref().is_none()
            {
                let stage_ids: Vec<i16> = {
                    let Some(player) = gs.try_resolve_target_player(effect.target_name())
                    else {
                        return None;
                    };
                    player
                        .stage
                        .stage
                        .iter()
                        .copied()
                        .filter(|&id| id != -1)
                        .collect()
                };
                for card_id in stage_ids {
                    Self::grant_blade(gs, effect, card_id, blades_to_add);
                }
                if is_temporary {
                    effect_data = Some(crate::core::types::EffectData::AllCards {
                        amount: blades_to_add,
                    });
                }
            } else if effect.filter().position.as_deref().is_some() {
                // Position-based target: apply to the stage member at that position
                if let Some(pos_info) = effect.filter().position.as_deref().as_ref() {
                    if let Some(p) = pos_info.get_position() {
                        if let Some(stage_idx) = util::stage_position_index(p) {
                            let Some(player) =
                                gs.try_resolve_target_player_mut(effect.target_name())
                            else {
                                return None;
                            };
                            let card_id = player.stage.stage[stage_idx];
                            if card_id != -1 {
                                Self::grant_blade(gs, effect, card_id, blades_to_add);
                                if is_temporary {
                                    effect_data = Some(Self::make_card_effect_data(
                                        card_id,
                                        blades_to_add,
                                        None,
                                    ));
                                }
                            }
                        }
                    }
                }
            } else if effect.filter().target_count.is_none()
                // Fallback-to-self is for plain "this member gains N" shapes.
                // exclude_self effects (「ほかのメンバーは…」) must NEVER land
                // on the activating card when no other member qualifies.
                && !effect.filter().exclude_self.unwrap_or(false)
            {
                log::debug!(
                    "[BLADE_SELF_FALLBACK] activating_card_id={:?} blades_to_add={} text={}",
                    activating_card_id,
                    blades_to_add,
                    effect.text
                );
                if let Some(card_id) = activating_card_id {
                    Self::grant_blade(gs, effect, card_id, blades_to_add);
                    if is_temporary {
                        effect_data =
                            Some(Self::make_card_effect_data(card_id, blades_to_add, None));
                    }
                }
            }
        } else if !all_selected.is_empty() && effect.source.map(|z| z.as_str()).is_none() {
            // Pure sequential select→gain_resource: apply to ALL selected cards with full count
            for &card_id in blade_targets.iter() {
                Self::grant_blade(gs, effect, card_id, blades_to_add);
            }
        } else {
            let targets: Vec<i16> = if is_all {
                blade_targets.iter().copied().collect()
            } else {
                blade_targets
                    .iter()
                    .take(final_count as usize)
                    .copied()
                    .collect()
            };
            if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                log::debug!(
                    "[BLADE_APPLY] targets={:?} is_all={} final_count={} blades_to_add={}",
                    targets,
                    is_all,
                    final_count,
                    blades_to_add
                );
            }
            for &card_id in &targets {
                Self::grant_blade(gs, effect, card_id, blades_to_add);
            }
        }
        effect_data
    }

    /// Resolve which stage members receive the resource and in what amount.
    /// Extracted verbatim from `execute_gain_resource` — see the audit doc
    /// (docs/CODE_AUDIT_2026-08-23.md, C1).
    /// E6 extraction: the baton-touch arriver snapshot for gain targets.
    /// When the activating member was the REPLACED one (condition location
    /// discard/waitroom), the printed target is the ARRIVING member only.
    fn baton_arriver_for(
        effect: &AbilityEffect,
        gs: &GameState,
    ) -> SmallVec<[i16; 8]> {
        // 「このターンにバトンタッチして登場した…」 rides on
        // `baton_touch_trigger`, not on a condition: every member that arrived
        // by baton touch this turn is a candidate (turn-scoped, cleared at the
        // rollover). The field used to be decoded and dropped - Bouken's heart
        // option then targeted an arbitrary Aqours member.
        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            return gs
                .baton_touch_arrivals
                .iter()
                .map(|(arr, _)| *arr)
                .collect();
        }
        match effect.condition.as_deref() {
            Some(cond) if cond.get_movement() == Some("baton_touch") => {
                let loc = cond
                    .get_location()
                    .or_else(|| cond.get_trigger_event().and_then(|t| t.location.as_deref()))
                    .unwrap_or("");
                let self_replaced =
                    matches!(ZoneId::from_str(loc), Some(ZoneId::Discard | ZoneId::Waitroom));
                let arriving = gs.baton_touch_arriving_card_id;
                log::debug!(
                    "[BATON_ARRIVER] loc={} self_replaced={} arriving={:?}",
                    loc,
                    self_replaced,
                    arriving
                );
                let mut only: SmallVec<[i16; 8]> = SmallVec::new();
                if self_replaced {
                    if let Some(id) = arriving {
                        only.push(id);
                    }
                }
                only
            }
            _ => SmallVec::new(),
        }
    }

    /// E6 extraction: stage members eligible under a CURRENT-blade filter
    /// (snapshot before the mutable player borrow; `matches` only handles
    /// printed/original blade values).
    fn current_blade_eligible_snapshot(
        gs: &GameState,
        target: &str,
        filter: &crate::ability::util::CardFilter<'_>,
    ) -> SmallVec<[i16; 8]> {
        if filter.has_current_blade_filter() {
            let stage_ids: Vec<i16> = {
                let Some(p) = gs.try_resolve_target_player(target) else {
                    return SmallVec::new();
                };
                util::zone_cards(p, ZoneId::Stage.to_str()).to_vec()
            };
            util::filter_current_blade(
                stage_ids,
                gs,
                filter.current_blade_limit,
                filter.current_blade_operator,
            )
            .into()
        } else {
            SmallVec::new()
        }
    }

    /// E6 extraction: a raw selection stops being a valid RECIPIENT set once
    /// an earlier step MOVED those cards out of every grantable zone.
    fn selection_targets_still_valid(
        gs: &GameState,
        target: &str,
        selected_for_current: &[i16],
        moved_cards: &[i16],
    ) -> bool {
        let Some(player) = gs.try_resolve_target_player(target) else {
            return false;
        };
        let stage_ids: Vec<i16> = player
            .stage
            .stage
            .iter()
            .copied()
            .filter(|&cid| cid != -1)
            .collect();
        let still_grantable = |cid: i16| {
            stage_ids.contains(&cid)
                || player.live_card_zone.cards.contains(&cid)
                || player.success_live_card_zone.cards.contains(&cid)
        };
        !selected_for_current.is_empty()
            && !selected_for_current.iter().any(|&cid| {
                moved_cards.contains(&cid) && !still_grantable(cid)
            })
    }

    /// E6 extraction: blade recipient resolution for gain_resource.
    /// `all_candidates` is consumed (one arm truncates/moves it).
    fn resolve_blade_targets(
        &self,
        effect: &AbilityEffect,
        tc: Option<u8>,
        selected_for_current: &[i16],
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
        mut all_candidates: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        if effect.filter().target_from_selection.unwrap_or(false) {
            selected_for_current.iter().copied().collect()
        } else if let Some(tgt_count) = tc {
            // This effect's own target choice just collected its
            // recipients (per-unit saved effects keep target_count):
            // the after-save suffix IS the recipient set, never
            // the preceding discard selection.
            let after_save =
                selected_after_save(selected_for_current, self.selection.count_at_save);
            if self.selection.count_at_save.is_some()
                && !after_save.is_empty()
                && selection_targets_are_valid_recipients
            {
                after_save
                    .iter()
                    .take(tgt_count as usize)
                    .copied()
                    .collect()
            } else if !selected_for_current.is_empty() && all_candidates.is_empty() {
                // Pure-selection shapes with no filter-matched candidates:
                // inherit the preceding step's selection.
                selected_for_current
                    .iter()
                    .take(tgt_count as usize)
                    .copied()
                    .collect()
            } else {
                // The effect's own filter (card_type/group/location)
                // describes fresh targets — a preceding step's selection
                // must NOT leak into them (「そうした場合」 chains where
                // step 1's choice would otherwise hijack step 2).
                all_candidates.truncate(tgt_count as usize);
                all_candidates
            }
        } else if !selected_for_current.is_empty()
            && effect.filter().distinct.as_deref().copied().is_none()
            && !selection_is_count_source
            && selection_targets_are_valid_recipients
        {
            // Same reasoning as `use_raw` above: when the selection only supplies
            // the COUNT, the recipients are resolved from the effect's own
            // position/group filters (PL!S-cl1-010-CL).
            selected_for_current.iter().copied().collect()
        } else {
            all_candidates
        }
    }

    /// E6 extraction: heart-target finishing filters (position limit,
    /// energy-under membership, current-blade eligibility, heart-colour
    /// possession), applied in the original order.
    fn finish_heart_targets(
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        per_unit_type_str: Option<&str>,
        effect_position: Option<&str>,
        current_blade_eligible: &[i16],
        has_current_blade_filter: bool,
        mut heart_targets: Vec<i16>,
    ) -> Vec<i16> {
        heart_targets =
            position_limited_targets(player, effect_position, &heart_targets).to_vec();
        // 「エネルギーカードが下にある…メンバー1人につき、選んだハートを1つ得る」
        // (PL!N-bp8-007-P): recipients are the SAME members the printed unit
        // counts.
        if matches!(
            per_unit_type_str,
            Some("member_with_energy_under") | Some("energy_under_member")
        ) {
            heart_targets.retain(|cid| {
                player
                    .stage
                    .stage
                    .iter()
                    .position(|&id| id == *cid)
                    .is_some_and(|slot| {
                        player.stage.under_cards.get(slot).is_some_and(|under| {
                            under
                                .iter()
                                .any(|&u| card_db.get_card(u).is_some_and(|c| c.is_energy()))
                        })
                    })
            });
            log::debug!("[HEART_TARGET] energy-under recipients={:?}", heart_targets);
        }
        // "ブレードをNつ以上持つ" (no 元々) — heart targets resolved via a
        // SEPARATE matching_ids_filtered call get the same post-filter.
        if has_current_blade_filter {
            heart_targets.retain(|cid| current_blade_eligible.contains(cid));
        }
        // Heart-colour possession filter when the effect specifies it.
        if effect.filter().filter_targets_by_heart_colors.unwrap_or(false)
            && !effect.filter().heart_colors.as_slice().is_empty()
        {
            heart_targets.retain(|&id| {
                if effect.filter().require_all_heart_colors.unwrap_or(false) {
                    util::card_matches_all_heart_colors(card_db, id, effect.filter().heart_colors.as_slice())
                } else {
                    util::card_matches_heart_colors(card_db, id, effect.filter().heart_colors.as_slice())
                }
            });
        }
        heart_targets
    }

    /// E6 extraction: the `use_raw` shortcut predicate — the selection IS
    /// the target set. The long-form rationale lives at the call site in
    /// `resolve_gain_resource_targets`.
    fn use_raw_selection(
        effect: &AbilityEffect,
        all_selected: &[i16],
        has_selection_filter: bool,
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
    ) -> bool {
        !all_selected.is_empty()
            && !has_selection_filter
            && effect.filter().distinct.as_deref().copied().is_none()
            && !selection_is_count_source
            && selection_targets_are_valid_recipients
    }

    /// E6 extraction: candidate finishing shared by blade/heart resolution —
    /// current-blade eligibility, baton-arriver override, position limit,
    /// timing-condition retain, and same-name filter, in the original order.
    #[allow(clippy::too_many_arguments)]
    fn finish_gain_candidates(
        &self,
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        filter: &util::CardFilter<'_>,
        current_blade_eligible: &[i16],
        baton_arriver: SmallVec<[i16; 8]>,
        effect_position: Option<&str>,
        appeared_ids: &HashSet<i16>,
        mut all_candidates: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        // "ブレードをNつ以上持つ" (no 元々) — restrict to the snapshot of
        // current-blade-eligible stage members computed before the borrow.
        if filter.has_current_blade_filter() {
            all_candidates.retain(|cid| current_blade_eligible.contains(cid));
        }

        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            // Field-based baton filter: INTERSECT with the other filters (an
            // Aqours heart still must not land on a non-Aqours arrival), and
            // an empty arrival set correctly leaves no candidate at all.
            all_candidates.retain(|cid| baton_arriver.contains(cid));
        } else if !baton_arriver.is_empty() {
            log::debug!(
                "[BATON_ARRIVER] overriding {} stage candidate(s) with {:?}",
                all_candidates.len(),
                baton_arriver
            );
            all_candidates = baton_arriver;
        }
        // Filter by position if the effect specifies one (e.g. "center"). Read
        // once and applied to both the blade and the heart target list, so the
        // constraint cannot hold for one and be skipped for the other.
        all_candidates = position_limited_targets(player, effect_position, &all_candidates)
            .into();
        // Issue 6: Filter by timing_condition (e.g. "appeared_this_turn")
        log::debug!(
            "[APP_IDS] appeared_ids={:?} all_candidates before={:?}",
            appeared_ids,
            all_candidates
        );
        if effect.filter().timing_condition.as_deref().is_some() {
            all_candidates.retain(|cid| appeared_ids.contains(cid));
            log::debug!("[APP_IDS] all_candidates after={:?}", all_candidates);
        }
        // same_name: filter candidates to only members whose name matches
        // the card(s) moved as cost (self.moved_cards).
        if effect.filter().same_name.unwrap_or(false) {
            log::debug!(
                "[SAME_NAME] before={} candidates={}",
                self.selection.moved_cards.len(),
                all_candidates.len()
            );
            all_candidates = same_name_targets(&card_db, &self.selection.moved_cards, &all_candidates).into();
            log::debug!("[SAME_NAME] after={}", all_candidates.len());
        }
        all_candidates
    }

    /// E6 extraction: the heart-target resolution chain of
    /// `resolve_gain_resource_targets` (under-move hosts / selection
    /// shortcuts / matching-ids fallback), followed by the shared
    /// `finish_heart_targets` finishing filters.
    #[allow(clippy::too_many_arguments)]
    fn resolve_heart_targets(
        &self,
        player: &crate::player::Player,
        effect: &AbilityEffect,
        card_db: &crate::card::CardDatabase,
        filter: &util::CardFilter<'_>,
        kind: ResourceKind,
        use_raw: bool,
        selection_is_count_source: bool,
        selection_targets_are_valid_recipients: bool,
        selected_for_current: &[i16],
        all_selected: &[i16],
        activating_card_id: Option<i16>,
        under_move_hosts: &[i16],
        is_self_target: bool,
        is_all: bool,
        tc: Option<u8>,
        dn: Option<crate::card::DistinctType>,
        exclude: Option<&[i16]>,
        appeared_ids: &HashSet<i16>,
        per_unit_type_str: Option<&str>,
        effect_position: Option<&str>,
        current_blade_eligible: &[i16],
        has_current_blade_filter: bool,
        baton_arriver: &[i16],
    ) -> Vec<i16> {
        let heart_targets: Vec<i16> = if !under_move_hosts.is_empty() {
            under_move_hosts.to_vec()
        } else if effect.filter().target_from_selection.unwrap_or(false) {
            // Explicitly target only the cards selected by the preceding
            // sequential action (e.g. a change_state that activated a member).
            log::debug!(
                "[TARGET_FROM_SEL] heart: selected_cards={:?} selected_for_current={:?} all_selected={:?}",
                self.selection.cards, selected_for_current, all_selected
            );
            selected_for_current.to_vec()
        } else if use_raw && !selected_for_current.is_empty() && effect.filter().distinct.as_deref().copied().is_none() {
            if effect.filter().multiple_targets.unwrap_or(false) {
                let mut targets = selected_for_current.to_vec();
                if let Some(aid) = activating_card_id {
                    if !targets.contains(&aid) {
                        targets.push(aid);
                    }
                }
                targets
            } else {
                selected_for_current.to_vec()
            }
        } else if use_raw {
            all_selected.to_vec()
        } else if kind == ResourceKind::Heart {
            let mut h = if !selection_is_count_source
                && !selected_for_current.is_empty()
                && effect.filter().distinct.as_deref().copied().is_none()
                && selection_targets_are_valid_recipients
            {
                selected_for_current.to_vec()
            } else if !selected_for_current.is_empty()
                && effect.filter().target_count.is_none()
                && effect.filter().distinct.as_deref().copied().is_some()
            {
                // Saved action from distinct choice: target only the
                // NEWLY selected cards (after the pre-choice save point).
                selected_after_save(selected_for_current, self.selection.count_at_save)
            } else if effect.filter().card_type.as_ref().is_none()
                && effect.filter().group_names.as_deref().is_none()
                && effect.filter().characters.as_deref().is_none()
                && effect.filter().target_count.is_none()
                && effect.filter().distinct.as_deref().copied().is_none()
                && !is_all
            {
                // No targeting info: default to activating card only.
                // Prevents heart from leaking to all stage members when
                // no card_type/group/characters/target_count filter is set.
                activating_card_id.map_or(vec![], |id| vec![id])
            } else {
                util::matching_ids_filtered(
                    util::zone_cards(player, ZoneId::Stage.to_str()),
                    &card_db,
                    &filter,
                    true,
                    if is_self_target { None } else { tc },
                    dn,
                    exclude,
                )
                .to_vec()
            };
            if effect.filter().timing_condition.as_deref().is_some() {
                h.retain(|cid| appeared_ids.contains(cid));
            }
            // same_name: filter heart_targets to same-name members
            if effect.filter().same_name.unwrap_or(false) {
                h = same_name_targets(&card_db, &self.selection.moved_cards, &h);
            }
            h
        } else {
            vec![]
        };
        let mut heart_targets = heart_targets;
        if effect.filter().baton_touch_trigger.unwrap_or(false) {
            // Same field-based baton filter as the blade candidates: the heart
            // goes to a member that ARRIVED by baton touch this turn.
            heart_targets.retain(|cid| baton_arriver.contains(cid));
        }
        Self::finish_heart_targets(
            player,
            effect,
            &card_db,
            per_unit_type_str,
            effect_position,
            current_blade_eligible,
            has_current_blade_filter,
            heart_targets,
        )
    }

    /// E6 extraction: gain-resolution preparation — filter construction
    /// (with the caller's exclude-name list), the multiplier count, and the
    /// pre-borrow snapshots (current-blade eligibility, under-move hosts,
    /// selection-recipient validity). Returns
    /// (filter, final_count, current_blade_eligible, under_move_hosts,
    /// selection_targets_are_valid_recipients).
    fn prepare_gain_resolution<'x>(
        &mut self,
        gs: &mut GameState,
        effect: &'x AbilityEffect,
        req: &GainResourceRequest<'_>,
        exclude_names: &'x Vec<String>,
    ) -> (
        util::CardFilter<'x>,
        u8,
        SmallVec<[i16; 8]>,
        SmallVec<[i16; 4]>,
        bool,
    ) {
        let mut filter = effect.filter_subset();
        filter.exclude_self = req.exclude_self_id;
        // Resolved by the shared helper so `exclude_by_name_source` values this
        // path does not special-case ("activating_card", from
        // 「このメンバーと名前の異なる」) are still honoured rather than dropped.
        if !exclude_names.is_empty() {
            filter.exclude_names = Some(exclude_names);
        }

        let final_count = self.calculate_gain_multiplier(
            gs,
            effect,
            &GainMultiplierRequest {
                per_unit: req.per_unit,
                base_count: req.count,
                per_unit_type_str: req.per_unit_type_str,
                target: req.target,
                recently_moved: req.recently_moved,
                entry_snapshot: req.entry_snapshot,
                last_energy: req.last_energy,
                last_discard_count: req.last_discard_count,
                this_ability_moved: req.this_ability_moved,
                orientation_modifiers: req.orientation_modifiers,
                filter: &filter,
            },
        );

        // "ブレードをNつ以上持つ" (no 元々) — CURRENT blade total filter
        // (base or set + modifiers). Snapshot the eligible stage members
        // BEFORE the mutable `player` borrow (matches() only handles
        // printed/original blade values).
        let current_blade_eligible: SmallVec<[i16; 8]> =
            Self::current_blade_eligible_snapshot(gs, req.target, &filter);

        // 「そうした場合、そのメンバーは…」 (e.g. PL!N-bp3-025-L Awakening
        // Promise): a per-unit gain that follows an under_member→energy_deck
        // move targets THE HOST MEMBER(S) of the moved energy — never the
        // whole stage card_type-filter match set. Snapshot before the mutable
        // `player` borrow below.
        let under_move_hosts: SmallVec<[i16; 4]> = if req.kind == ResourceKind::Heart
            && req.per_unit
            && req.per_unit_type_str == Some("energy_deck")
        {
            gs.mods.last_under_move_host_ids.clone()
        } else {
            SmallVec::new()
        };
        if !under_move_hosts.is_empty() {
            log::debug!(
                "[UNDER_MOVE_HOSTS] targeting members {:?} for per-unit heart gain",
                under_move_hosts
            );
        }

        // A raw selection stops being a valid RECIPIENT set once an earlier
        // step has actually MOVED those cards out of every grantable zone.
        // That happened in PL!N-bp8-004-P 朝香果林: the revealed member was
        // topdecked, yet the following bare 「そのハートを1つ得る」 still
        // handed the heart to that deck card instead of the activating member.
        // A plain select (三船栞子's live-card pick) removes its card into
        // selection limbo but never records it in `moved_cards`, so it stays
        // a legitimate recipient here.
        let selection_targets_are_valid_recipients = Self::selection_targets_still_valid(
            gs,
            req.target,
            req.selected_for_current,
            &self.selection.moved_cards,
        );
        log::debug!(
            "[SELECTION_TARGETS] selected={:?} valid_recipients={}",
            req.selected_for_current,
            selection_targets_are_valid_recipients
        );

        (
            filter,
            final_count,
            current_blade_eligible,
            under_move_hosts,
            selection_targets_are_valid_recipients,
        )
    }

    fn resolve_gain_resource_targets(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        req: &GainResourceRequest<'_>,
    ) -> GainTargets {
        // Unpacked by value so the body below reads exactly as it did when
        // these were 26 positional parameters. The struct is the documentation.
        let GainResourceRequest {
            kind,
            resource,
            per_unit_type_str,
            target,
            is_all,
            is_self_target,
            card_type_filter,
            group_filter,
            activating_card_id,
            all_selected,
            selected_for_current,
            appeared_ids,
            preceding_moved,
            single_fixed_heart,
            // Read inside prepare_gain_resolution via `req` itself.
            count: _,
            per_unit: _,
            this_ability_moved: _,
            exclude_self_id: _,
            last_energy: _,
            last_discard_count: _,
            recently_moved: _,
            entry_snapshot: _,
            orientation_modifiers: _,
        } = req.clone();
        let card_db = self.card_db();
        // 「そのバトンタッチで登場したメンバーは…を得る」 (PL!-PR-025-PR, PL!S-PR-047-PR,
        // PL!HS-PR-040-PR): the activating member is the REPLACED one — her condition
        // carries trigger_event.location=discard — so the printed target is the member
        // that ARRIVED in that baton touch, never every member standing on stage.
        let baton_arriver: SmallVec<[i16; 8]> = Self::baton_arriver_for(effect, gs);
        // Resolved by the shared helper so `exclude_by_name_source` values this
        // path does not special-case ("activating_card", from
        // 「このメンバーと名前の異なる」) are still honoured rather than dropped.
        let exclude_names: Vec<String> = util::resolve_excluded_names_with_selection(
            gs,
            effect,
            preceding_moved.as_deref().unwrap_or(&[]),
            &selected_for_current,
        );
        let (
            filter,
            final_count,
            current_blade_eligible,
            under_move_hosts,
            selection_targets_are_valid_recipients,
        ) = self.prepare_gain_resolution(gs, effect, req, &exclude_names);

        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return GainTargets {
                blade_targets: SmallVec::new(),
                heart_targets: Vec::new(),
                heart_color_str: single_fixed_heart
                    .clone()
                    .or_else(|| effect.filter().heart_color.as_deref().map(|s| s.to_string()))
                    .or_else(|| effect.filter().heart_colors.as_slice().first().map(|s| s.to_string())),
                final_count,
            };
        };

        let has_selection_filter =
            effect.filter().target_count.is_some() || effect.filter().distinct.as_deref().copied().is_some();
        // When a distinct choice was saved (target_count cleared), exclude
        // only cards selected BEFORE the choice, not the card selected BY it.
        let saved_exclude: Option<SmallVec<[i16; 8]>> = if effect.filter().target_count.is_none()
            && effect.filter().distinct.as_deref().copied().is_some()
            && !all_selected.is_empty()
        {
            let before = selected_before_save(all_selected, self.selection.count_at_save);
            (!before.is_empty()).then(|| before.into())
        } else {
            None
        };
        let exclude: Option<&[i16]> = if let Some(ref saved) = saved_exclude {
            Some(saved.as_slice())
        } else if has_selection_filter && !all_selected.is_empty() {
            Some(all_selected)
        } else {
            None
        };
        let tc = effect.filter().target_count;
        let dn = effect.filter().distinct.as_deref().copied();

        let has_characters = effect.filter().characters.as_deref().is_some_and(|c| !c.is_empty());
        let has_blade_filter =
            card_type_filter.is_some() || group_filter.is_some() || has_characters;
        // When has_selection_filter is set (target_count/distinct), don't blindly
        // use all_selected — apply the filter with exclusion to find the right targets.
        // Only use all_selected directly for pure sequential select→gain_resource.
        // When distinct is set, the saved action must filter by exclude to
        // prevent cards selected in previous steps from also getting the resource.
        // `use_raw` is the "select X, then give X the resource" shortcut: the
        // selection IS the target set. It must not apply when the selection is only
        // the COUNT source — PL!S-cl1-010-CL selects LIVE cards from the 控え室 (to
        // count 「1枚につき」) and grants to the 『Aqours』 member at CENTRE, so
        // taking the selection as targets handed the blades to the moved live.
        //
        // 「これにより…置いたカードN枚につき」 ALWAYS makes the selection the count
        // source and never the recipient: the cards are in a different zone by the
        // time the grant resolves. The `position` qualifier this used to carry was
        // too narrow — PL!S-cl1-013-CL (「自分のステージにいる『Aqours』のメンバー
        // 1人は…」) names no area, so the predicate was false, `use_raw`/the heart
        // selection branch took the 6 moved 控え室 members as recipients and the
        // hearts landed on cards in the wrong zone. Same defect on
        // PL!S-bp7-007-P and LL-bp6-001-R＋. A selection-backed grant with no
        // per-unit count source keeps the shortcut (its own position-scoped cards
        // are the targets, e.g. the Syncrise constant-blade card).
        let selection_is_count_source =
            effect.filter().per_unit_source.as_deref() == Some("previous_moved_cards");
        let use_raw = Self::use_raw_selection(
            effect,
            all_selected,
            has_selection_filter,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
        );
        let mut all_candidates: SmallVec<[i16; 8]> = if use_raw {
            all_selected.iter().copied().collect()
        } else if has_blade_filter || is_all {
            util::matching_ids_filtered(
                util::zone_cards(player, ZoneId::Stage.to_str()),
                &card_db,
                &filter,
                true,
                None, // don't truncate yet — we may need a player choice
                if kind == ResourceKind::Blade { dn } else { None },
                exclude,
            )
            .into()
        } else {
            SmallVec::new()
        };

        // Filter by position if the effect specifies one (e.g. "center"). Read
        // once and applied to both the blade and the heart target list, so the
        // constraint cannot hold for one and be skipped for the other.
        let effect_position: Option<String> =
            effect.filter().position.as_deref().and_then(|p| p.get_position().map(str::to_string));
        all_candidates = self.finish_gain_candidates(
            player,
            effect,
            &card_db,
            &filter,
            &current_blade_eligible,
            baton_arriver.clone(),
            effect_position.as_deref(),
            appeared_ids,
            all_candidates,
        );
        // If target_count is set and more candidates than needed,
        // create a choice for the player (unless already selected via previous choice).
        log::debug!("[GAIN_RESOURCE] res={} is_all={} has_filter={} tc={:?} dn={:?} all_cand={} selected={}",
            resource, is_all, has_blade_filter, tc, dn, all_candidates.len(), self.selection.cards.len());
        log::debug!(
            "[GAIN_RESOURCE] blade_targets computation starts ({} candidates)",
            all_candidates.len()
        );
        let blade_targets: SmallVec<[i16; 8]> = self.resolve_blade_targets(
            effect,
            tc,
            &selected_for_current,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
            all_candidates,
        );

        let heart_color_inner = single_fixed_heart
            .clone()
            .or_else(|| effect.filter().heart_color.as_deref().map(|s| s.to_string()))
            .or_else(|| effect.filter().heart_colors.as_slice().first().map(|s| s.to_string()));
        let heart_targets = self.resolve_heart_targets(
            player,
            effect,
            &card_db,
            &filter,
            kind,
            use_raw,
            selection_is_count_source,
            selection_targets_are_valid_recipients,
            selected_for_current,
            all_selected,
            activating_card_id,
            &under_move_hosts,
            is_self_target,
            is_all,
            tc,
            dn,
            exclude,
            appeared_ids,
            per_unit_type_str,
            effect_position.as_deref(),
            &current_blade_eligible,
            filter.has_current_blade_filter(),
            &baton_arriver,
        );

        GainTargets {
            blade_targets,
            heart_targets,
            heart_color_str: heart_color_inner,
            final_count,
        }
    }
}