//! `gain_resource` - the largest single action family in the engine.
//!
//! 160 of the 936 unique abilities in `cards/abilities.json`
//! (`docs/ABILITY_MATRIX.md`), 17% of all ability behaviour. Everything
//! that grants, splits, filters or applies a granted heart or blade is here,
//! along with the request structs that turn one effect into its blade and
//! heart target lists.
//!
//! `special_cases` owns the printed clauses that bypass the canonical grant
//! path; `execute_gain_resource` stays a linear orchestration of those early
//! returns plus the normal target resolution / application phases.
mod special_cases;
mod targets;
mod apply;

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
}
