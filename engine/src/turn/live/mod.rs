use crate::ability::debug::ABILITY_DEBUG;
use crate::card::{CardDatabase, HeartColor};
use crate::core::game_modifiers::ModifierEntry;
use crate::types::{
    ArcStr, LivePerformanceData,
    MemberContribution,
};
use crate::HashSet;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::sync::atomic::Ordering;

use scoring::EMPTY_H8;
// ============== SNAPSHOT BUILDING ==============

/// Look up the condition that gates the ability whose effect
/// text is `ability_text` on card `source_card_id`.
///
/// The performance review surfaces the condition so a viewer can
/// see WHY an ability contributed. `AbilityApplication` carries
/// only the effect text, so the condition is recovered by matching
/// the recorded effect text back to the card's decoded abilities.
/// Returns `(condition_text, has_condition)` — `has_condition` is
/// false when the ability (or none of its sub-steps) carries a
/// condition, so the caller can distinguish "no condition" from
/// "condition present but its text was not decodable".
fn find_ability_condition(
    card_db: &CardDatabase,
    source_card_id: i16,
    ability_text: &ArcStr,
) -> (Option<String>, bool) {
    let Some(card) = card_db.get_card(source_card_id) else {
        return (None, false);
    };
    for ability in card.resolved_abilities() {
        let Some(effect) = ability.effect.as_ref() else {
            continue;
        };
        if effect.text != *ability_text {
            continue;
        }
        return ability_condition_text(effect);
    }
    (None, false)
}

/// Extract the gate condition text from an effect, descending into
/// sequential/compound sub-steps when the top-level effect carries
/// no condition of its own (e.g. a 「…場合」 gate the parser
/// attached to the first action of a sequential).
fn ability_condition_text(effect: &crate::card::AbilityEffect) -> (Option<String>, bool) {
    if let Some(cond) = effect.condition.as_ref() {
        return (cond.get_text().map(str::to_string), true);
    }
    if let Some(steps) = effect.effect_steps.as_ref() {
        for step in steps {
            let (text, has) = ability_condition_text(step);
            if has {
                return (text, true);
            }
        }
    }
    if let Some(compound) = effect.compound_branch() {
        let sub_effects: Vec<&crate::card::AbilityEffect> = compound
            .actions
            .as_ref()
            .map(|v| v.iter().map(|b| b.as_ref()).collect())
            .unwrap_or_default();
        // The compound branch also carries single sub-effects
        // (primary/followup/optional/conditional/look/select)
        // that may hold the gate condition.
        let mut singles: Vec<&crate::card::AbilityEffect> = Vec::new();
        for field in [
            compound.primary_effect.as_deref(),
            compound.followup_action.as_deref(),
            compound.optional_action.as_deref(),
            compound.conditional_action.as_deref(),
            compound.look_action.as_deref(),
            compound.select_action.as_deref(),
        ] {
            if let Some(se) = field {
                singles.push(se);
            }
        }
        for step in sub_effects.iter().chain(singles.iter()) {
            let (text, has) = ability_condition_text(step);
            if has {
                return (text, true);
            }
        }
    }
    (None, false)
}

/// Process the ability_applications recorded during the live performance
/// and populate MemberContribution ability bonuses, score lines, etc.
///
/// `considered` carries the abilities that reached their condition
/// gate during the same window without producing an application
/// (failed condition, or an effect that grants no hearts/blades).
/// They are appended to `triggered_abilities` so the review can
/// explain abilities that were considered but did not contribute.
pub fn enrich_from_applications(
    member_contributions: &mut [MemberContribution],
    breakdown: &mut crate::types::Breakdown,
    triggered_abilities: &mut Vec<crate::types::TriggeredAbility>,
    applications: &[crate::types::AbilityApplication],
    considered: &[crate::types::ConsideredAbility],
    card_db: &crate::card::CardDatabase,
) {
    let mut seen = HashSet::<(i16, &ArcStr)>::default();
    for app in applications {
        if let Some(mc) = member_contributions
            .iter_mut()
            .find(|m| m.source_id == app.target_card_id)
        {
            match app.effect_type {
                crate::types::EffectType::HeartBonus => {
                    mc.ability_heart_bonuses.push(crate::types::AbilityBonus {
                        source: bonus_source(card_db, app.source_card_id),
                        amount: u8::try_from(app.amount.unsigned_abs()).unwrap(),
                        color: app.heart_color,
                        ability_text: app.ability_text.clone(),
                    });
                }
                crate::types::EffectType::BladeBonus => {
                    mc.ability_blade_bonuses.push(crate::types::AbilityBonus {
                        source: bonus_source(card_db, app.source_card_id),
                        amount: u8::try_from(app.amount.unsigned_abs()).unwrap(),
                        color: app.heart_color,
                        ability_text: app.ability_text.clone(),
                    });
                }
                _ => {}
            }
        }
        match app.effect_type {
            crate::types::EffectType::ScoreBonus | crate::types::EffectType::ScoreSet => {
                breakdown.scores.push(crate::types::ScoreLine {
                    source: debug_label(|| app.ability_text.to_string()),
                    value: u8::try_from(app.amount.unsigned_abs()).unwrap(),
                });
            }
            crate::types::EffectType::Transform => {
                breakdown.transforms.push(crate::types::EffectEntry {
                    source: debug_label(|| app.ability_text.to_string()),
                    desc: debug_label(|| {
                        format!("All hearts become type {}", app.heart_color.unwrap_or(0))
                    }),
                    value: String::new(),
                });
            }
            _ => {}
        }
        let key = (app.source_card_id, &app.ability_text);
        if seen.insert(key) && !app.ability_text.is_empty() {
            let card = card_db.get_card(app.source_card_id);
            // An application is only recorded once the ability's
            // condition gate passed, so the verdict is Some(true)
            // whenever a condition exists.
            let (condition_text, has_condition) =
                find_ability_condition(card_db, app.source_card_id, &app.ability_text);
            triggered_abilities.push(crate::types::TriggeredAbility {
                source_card_id: app.source_card_id,
                name: debug_label(|| format!("Ability #{}", triggered_abilities.len() + 1)),
                card_name: card
                    .map(|c| crate::types::ArcStr::from(c.name.as_ref()))
                    .unwrap_or_default(),
                effect_text: app.ability_text.clone(),
                condition_text,
                condition_passed: has_condition.then_some(true),
                applied: true,
                is_public: true,
            });
        }
    }
    // Considered-but-not-applied: abilities that reached their
    // condition gate during the window but recorded no
    // application — a failed condition, or an effect that
    // grants no hearts/blades. `seen` already holds every
    // (source, text) pair that applied, so only genuinely
    // non-contributing abilities are appended here.
    for c in considered {
        if c.effect_text.is_empty() {
            continue;
        }
        let key = (c.source_card_id, &c.effect_text);
        if !seen.insert(key) {
            continue;
        }
        let card = card_db.get_card(c.source_card_id);
        let (condition_text, has_condition) =
            find_ability_condition(card_db, c.source_card_id, &c.effect_text);
        triggered_abilities.push(crate::types::TriggeredAbility {
            source_card_id: c.source_card_id,
            name: debug_label(|| format!("Ability #{}", triggered_abilities.len() + 1)),
            card_name: card
                .map(|c| crate::types::ArcStr::from(c.name.as_ref()))
                .unwrap_or_default(),
            effect_text: c.effect_text.clone(),
            condition_text,
            condition_passed: has_condition.then_some(c.condition_passed),
            applied: false,
            is_public: true,
        });
    }
}

/// Compute a debug-only label, or the empty default when ABILITY_DEBUG is off.
///
/// These labels exist for the live breakdown log and nothing else. They are
/// built from `make` lazily so the formatting cost is not paid on the normal
/// path, and so every call site spells the flag check the same way rather than
/// each one re-deriving "is the debug build on?".
pub(crate) fn debug_label(make: impl FnOnce() -> String) -> String {
    if ABILITY_DEBUG.load(Ordering::Relaxed) {
        make()
    } else {
        String::new()
    }
}

/// The `Ability: <name>` source label for a recorded bonus, or empty when
/// ABILITY_DEBUG is off.
pub(crate) fn bonus_source(card_db: &CardDatabase, source_card_id: i16) -> crate::types::ArcStr {
    if !ABILITY_DEBUG.load(Ordering::Relaxed) {
        return crate::types::ArcStr::default();
    }
    let name = card_db
        .get_card(source_card_id)
        .map(|c| c.name.to_string())
        .unwrap_or_else(|| format!("#{}", source_card_id));
    format!("Ability: {}", name).into()
}

/// True when `filled` hearts satisfy `required`. Both are 8-wide: index 0 is
/// the colorless/heart0 bucket, 1..=6 are the six colours, and index 7 is
/// `icon_all`.
///
/// COLORLESS hearts (`filled[0]`, e.g. from a b_heart07) and `icon_all` cover
/// the heart0 bucket, but a specific-colour deficit can only be paid by
/// `icon_all` — never by a colorless heart. One definition, shared by live
/// resolution and live scoring so the two cannot drift.
pub(crate) fn hearts_satisfy(filled: &[u8; 8], required: &[u8; 8]) -> bool {
    if filled
        .iter()
        .fold(0u8, |a, &v| a.saturating_add(v))
        < required.iter().fold(0u8, |a, &v| a.saturating_add(v))
    {
        return false;
    }
    let mut icon_all = filled[7];
    if required[0] > 0 {
        let any_hearts: u8 = filled[1..7]
            .iter()
            .fold(filled[0], |a, &v| a.saturating_add(v));
        if any_hearts + icon_all < required[0] {
            return false;
        }
        icon_all = icon_all.saturating_sub(required[0].saturating_sub(any_hearts));
    }
    for (idx, (&f, &r)) in filled[1..7].iter().zip(required[1..7].iter()).enumerate() {
        if f < r {
            let actual_idx = idx + 1;
            let deficit = required[actual_idx] - filled[actual_idx];
            if icon_all >= deficit {
                icon_all -= deficit;
            } else {
                return false;
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn build_snapshot(
    turn: u8,
    player_id: &str,
    perf: LivePerformanceData,
    card_db: &CardDatabase,
    note_icons: u8,
    performance_need_heart_modifiers: &[(i16, HeartColor, ModifierEntry)],
    member_contributions: Vec<crate::types::MemberContribution>,
    breakdown: crate::types::Breakdown,
    triggered_abilities: Vec<crate::types::TriggeredAbility>,
) -> crate::types::PerformanceSnapshot {
    let mut lives = Vec::new();
    // Use perf.live_card_ids (captured before heart check cleared the zone)
    for &lc_id in &perf.live_card_ids {
        let score = card_db.get_card(lc_id).map(|c| c.get_score()).unwrap_or(0);
        let card_no = card_db
            .get_card(lc_id)
            .map(|c| crate::types::ArcStr::from(c.card_no.as_ref()))
            .unwrap_or_default();
        lives.push(crate::types::LiveCardResult {
            passed: false,
            score,
            base_score: score,
            spare: EMPTY_H8,
            required: EMPTY_H8,
            filled: EMPTY_H8,
            adjustments: Vec::new(),
            card_id: lc_id,
            card_no,
        });
    }

    crate::types::PerformanceSnapshot {
        turn,
        player_id: player_id.to_string(),
        lives,
        member_contributions,
        yell_cards: perf.yell_cards,
        total_hearts: perf.total_hearts,
        total_score: 0,
        success: false,
        note_icons,
        yell_count: perf.yell_count,
        breakdown,
        triggered_abilities,
        surplus_hearts: [0; 8],
        revealed_ids: perf.revealed_ids,
        p0_wins: false,
        p1_wins: false,
        performance_need_heart_modifiers: performance_need_heart_modifiers.to_vec(),
        base_score_total: 0,
        card_bonus_total: 0,
    }
}

pub(crate) fn fmt_player_id(id: &str) -> String {
    let mut digits = id.chars().filter(|c| c.is_ascii_digit());
    match digits.next() {
        None => "?".to_string(),
        Some(first) => {
            let mut s = String::with_capacity(8);
            s.push('P');
            s.push(first);
            s.extend(digits);
            s
        }
    }
}

mod scoring;
mod cheer;
mod resolution;

pub use scoring::{blade_color_to_heart, blade_type_override_for_stage};
pub use cheer::{process_yell_revealed_card_icons, YellIconOutcome};
