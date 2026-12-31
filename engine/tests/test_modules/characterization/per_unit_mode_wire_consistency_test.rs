//! Corpus gate for parser-emitted per-unit modes (§5.2).
//!
//! The gain/constant/draw per-unit chains dispatch on the parser-stamped
//! `per_unit_mode` (`cards/ability_extraction/parser_per_unit.py` →
//! `core/card/effect.rs::PerUnitMode`). A per-unit effect the parser
//! forgot to stamp falls back to the tally policy with an error log, so
//! its clause counts the wrong set while the suite stays green — the
//! same silent-degradation shape `corpus_decode_coverage_test.rs` gates
//! at the action layer, one layer down.
//!
//! This gate walks every decoded ability in the real card database and
//! asserts that every effect with `per_unit` set carries a mode. It
//! drives the decoded engine types, not the JSON pipeline artifact.

use crate::helpers::*;
use rabuka_engine::card::{AbilityEffect, PerUnitMode};
use std::collections::BTreeMap;

/// Pin the premise the gate rests on: an unstamped hand-built effect
/// really does report `per_unit_mode == None`, so the gate below can
/// tell stamped corpus effects from unstamped ones.
#[test]
fn the_mode_detector_distinguishes_stamped_from_unstamped() {
    // `filter_setter!` writes through `kind`, so give the effect a filter
    // box first (the decoder does the same via `build_filter`).
    let mut unstamped = AbilityEffect::default();
    unstamped.kind = Some(rabuka_engine::Arc::new(
        rabuka_engine::card::EffectFilter::default(),
    ));
    unstamped.set_per_unit_mode(Some(PerUnitMode::Tally));
    assert_eq!(
        unstamped.filter().per_unit_mode,
        Some(PerUnitMode::Tally),
        "a stamped mode round-trips through the accessor the chains use"
    );

    let plain = AbilityEffect::default();
    assert_eq!(
        plain.filter().per_unit_mode,
        None,
        "an effect with no stamped mode reads as None"
    );
}

/// Every per-unit effect in the decoded corpus carries a stamped mode.
#[test]
fn every_per_unit_effect_in_the_corpus_carries_a_mode() {
    let db = load_real_database();
    let mut offenders: Vec<String> = Vec::new();
    let mut seen: BTreeMap<&'static str, usize> = BTreeMap::new();

    for card in db.cards.iter().flatten() {
        for ab in card.resolved_abilities() {
            if let Some(eff) = ab.effect.as_deref() {
                scan_effect(eff, card.card_no.as_ref(), &mut offenders, &mut seen);
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "{} per-unit effect(s) in the decoded corpus carry no per_unit_mode, so \
         the chains fall back to the tally policy and the clause counts the \
         wrong set: {offenders:?}. Stamp the mode in \
         cards/ability_extraction/parser_per_unit.py.",
        offenders.len()
    );
    let tally = seen.get("tally").copied().unwrap_or(0);
    let total: usize = seen.values().sum();
    assert!(
        tally > 50 && total > 80,
        "sanity: the corpus should exercise the per-unit modes widely, saw \
         total={total} tally={tally} modes={seen:?}"
    );
}

fn scan_effect(
    eff: &AbilityEffect,
    card_no: &str,
    offenders: &mut Vec<String>,
    seen: &mut BTreeMap<&'static str, usize>,
) {
    if eff.filter().per_unit == Some(true) {
        match eff.filter().per_unit_mode {
            Some(mode) => *seen.entry(mode.as_str()).or_default() += 1,
            None => offenders.push(format!(
                "{card_no}: action={:?} per_unit_type={:?} has no per_unit_mode",
                eff.action,
                eff.filter().per_unit_type.as_deref()
            )),
        }
    }
    if let Some(gained) = eff.filter().gained_effect.as_deref() {
        scan_effect(gained, card_no, offenders, seen);
    }
    if let Some(steps) = eff.effect_steps.as_deref() {
        for step in steps {
            scan_effect(step, card_no, offenders, seen);
        }
    }
    if let Some(branch) = eff.compound_branch() {
        if let Some(actions) = branch.actions.as_ref() {
            for sub in actions {
                scan_effect(sub, card_no, offenders, seen);
            }
        }
        if let Some(primary) = branch.primary_effect.as_deref() {
            scan_effect(primary, card_no, offenders, seen);
        }
        if let Some(followup) = branch.followup_action.as_deref() {
            scan_effect(followup, card_no, offenders, seen);
        }
        if let Some(optional) = branch.optional_action.as_deref() {
            scan_effect(optional, card_no, offenders, seen);
        }
        if let Some(conditional) = branch.conditional_action.as_deref() {
            scan_effect(conditional, card_no, offenders, seen);
        }
    }
}
