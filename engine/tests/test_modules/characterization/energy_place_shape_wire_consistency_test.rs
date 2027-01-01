//! Corpus gate for parser-emitted energy placement shapes (R9).
//!
//! `place_energy_under_member` covers five distinct runtime branches that used
//! to be sniffed from `source` / `destination` / `state_change` in `energy.rs`.
//! The parser now stamps `energy_place_shape` once on the IR
//! (`cards/ability_extraction/parser_energy.py`), and the executor fails closed
//! on a missing or unknown shape. This test drives decoded engine types to
//! assert every `place_energy_under_member` effect in the real card database
//! carries a valid shape consistent with its source/destination.

use crate::helpers::*;
use rabuka_engine::card::{AbilityEffect, EnergyPlaceShape};
use std::collections::BTreeMap;

#[test]
fn energy_place_shape_detector_distinguishes_stamped_from_unstamped() {
    let mut stamped = AbilityEffect::default();
    stamped.kind = Some(rabuka_engine::Arc::new(
        rabuka_engine::card::EffectFilter::default(),
    ));
    stamped.set_energy_place_shape(Some(EnergyPlaceShape::EnergyDeckToWait));
    assert_eq!(
        stamped.filter().energy_place_shape,
        Some(EnergyPlaceShape::EnergyDeckToWait)
    );
    assert_eq!(
        EnergyPlaceShape::from_wire("under_member_to_empty_area"),
        Some(EnergyPlaceShape::UnderMemberToEmptyArea)
    );
    assert_eq!(EnergyPlaceShape::from_wire("nonsense"), None);
    assert_eq!(
        AbilityEffect::default().filter().energy_place_shape,
        None
    );
}

#[test]
fn every_energy_placement_effect_in_the_corpus_carries_a_shape() {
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
        "{} place_energy_under_member effect(s) lack a valid parser-stamped \
         energy_place_shape: {offenders:?}",
        offenders.len()
    );
    assert!(
        seen.get("energy_deck_to_wait").copied().unwrap_or(0) >= 1
            && seen.get("under_member_to_empty_area").copied().unwrap_or(0) >= 1
            && seen.get("energy_deck_to_under_member").copied().unwrap_or(0) >= 1
            && seen.get("under_member_select").copied().unwrap_or(0) >= 1
            && seen.get("energy_zone_to_under_member").copied().unwrap_or(0) >= 1,
        "sanity: the corpus should exercise all five energy placement shapes: {seen:?}"
    );
}

fn scan_effect(
    eff: &AbilityEffect,
    card_no: &str,
    offenders: &mut Vec<String>,
    seen: &mut BTreeMap<&'static str, usize>,
) {
    if eff.action.to_str() == "place_energy_under_member" {
        let shape = eff.filter().energy_place_shape;
        match shape {
            Some(shape) => {
                let src = eff.source.map(|z| z.as_str());
                let consistent = match shape {
                    EnergyPlaceShape::EnergyDeckToWait => src == Some("energy_deck"),
                    EnergyPlaceShape::UnderMemberToEmptyArea => src == Some("under_member"),
                    EnergyPlaceShape::EnergyDeckToUnderMember => src == Some("energy_deck"),
                    EnergyPlaceShape::UnderMemberSelect => src == Some("under_member"),
                    EnergyPlaceShape::EnergyZoneToUnderMember => src == Some("energy_zone"),
                };
                if !consistent {
                    offenders.push(format!(
                        "{card_no}: shape={} inconsistent with source={src:?}",
                        shape.as_str()
                    ));
                }
                *seen.entry(shape.as_str()).or_default() += 1;
            }
            None => offenders.push(format!(
                "{card_no}: place_energy_under_member has no energy_place_shape"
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
