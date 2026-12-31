//! Corpus gate for parser-emitted condition routes (§2.2).
//!
//! The four shape-routed condition families (`Location`, `Comparison`,
//! `Resource`, `State`) dispatch on the parser-stamped `condition_route`
//! (`cards/ability_extraction/parser_routes.py` →
//! `core/card/condition.rs::ConditionRoute`). The engine router fails
//! closed on a missing or wrong-family route, so a condition the parser
//! forgot to stamp (or stamped for the wrong family) silently evaluates
//! to `false` in game while the suite stays green — the same silent-dead
//! failure mode as `corpus_decode_coverage_test.rs`, one layer down.
//!
//! This gate walks every decoded ability in the real card database and
//! asserts that every condition of the four families carries a
//! family-matching route. It drives the decoded engine types, not the
//! JSON pipeline artifact.

use crate::helpers::*;
use rabuka_engine::card::{AbilityEffect, Condition, ConditionRoute};
use std::collections::BTreeSet;

/// Pin the premise the gate rests on: a hand-built condition with no
/// stamped route really does report `None`, so the gate below can tell a
/// stamped corpus condition from an unstamped one.
#[test]
fn the_route_detector_distinguishes_stamped_from_unstamped() {
    use rabuka_engine::card::ConditionCommon;

    let unstamped = Condition::Location {
        common: Box::new(ConditionCommon::default()),
        unit: None,
        group_reference: None,
        heart_type: None,
        state: None,
        ability_filter: None,
        sub_checks: None,
    };
    assert_eq!(
        unstamped.condition_route(),
        None,
        "a hand-built condition with no stamped route reads as None"
    );

    let stamped = Condition::Location {
        common: Box::new(ConditionCommon {
            condition_route: Some(ConditionRoute::LocationPlain),
            ..Default::default()
        }),
        unit: None,
        group_reference: None,
        heart_type: None,
        state: None,
        ability_filter: None,
        sub_checks: None,
    };
    assert_eq!(
        stamped.condition_route(),
        Some(ConditionRoute::LocationPlain),
        "a stamped route round-trips through the accessor the router uses"
    );
}

/// Every `Location`/`Comparison`/`Resource`/`State` condition in the
/// decoded corpus carries a route from its own family.
#[test]
fn every_routed_family_condition_in_the_corpus_carries_a_family_route() {
    let db = load_real_database();
    let mut offenders: BTreeSet<String> = BTreeSet::new();
    let mut seen = [0usize; 4]; // location, comparison, resource, state

    for card in db.cards.iter().flatten() {
        for ab in card.resolved_abilities() {
            if let Some(eff) = ab.effect.as_deref() {
                scan_effect(eff, card.card_no.as_ref(), &mut offenders, &mut seen);
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "{} condition(s) in the decoded corpus have a missing or wrong-family \
         condition_route, so the engine router fails them closed and the clause \
         never fires: {offenders:?}. Stamp the route in \
         cards/ability_extraction/parser_routes.py (or fix the family sets there).",
        offenders.len()
    );
    assert!(
        seen[0] > 100 && seen[1] > 100 && seen[2] > 10 && seen[3] > 10,
        "sanity: the corpus should exercise all four routed families, saw \
         location={} comparison={} resource={} state={}",
        seen[0],
        seen[1],
        seen[2],
        seen[3]
    );
}

fn scan_effect(
    eff: &AbilityEffect,
    card_no: &str,
    offenders: &mut BTreeSet<String>,
    seen: &mut [usize; 4],
) {
    if let Some(cond) = eff.condition.as_deref() {
        scan_condition(cond, card_no, offenders, seen);
    }
    if let Some(cond) = eff.filter().activation_condition_parsed.as_deref() {
        scan_condition(cond, card_no, offenders, seen);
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
        if let Some(cond) = branch.alternative_condition.as_deref() {
            scan_effects_condition(cond, card_no, offenders, seen);
        }
        if let Some(cond) = branch.result_condition.as_deref() {
            scan_effects_condition(cond, card_no, offenders, seen);
        }
    }
}

/// Conditions held by a compound branch (`alternative_condition` /
/// `result_condition`) are `Arc<Condition>`, same node type as everywhere.
fn scan_effects_condition(
    cond: &Condition,
    card_no: &str,
    offenders: &mut BTreeSet<String>,
    seen: &mut [usize; 4],
) {
    scan_condition(cond, card_no, offenders, seen);
}

fn scan_condition(
    cond: &Condition,
    card_no: &str,
    offenders: &mut BTreeSet<String>,
    seen: &mut [usize; 4],
) {
    let family: Option<(usize, &str, &[ConditionRoute])> = match cond {
        Condition::Location { .. } => Some((
            0,
            "location",
            &[
                ConditionRoute::LocationPlain,
                ConditionRoute::LocationCardCount,
                ConditionRoute::LocationMultiLocation,
            ],
        )),
        Condition::Comparison { .. } => Some((
            1,
            "comparison",
            &[
                ConditionRoute::ComparisonSelectedStatSuperlative,
                ConditionRoute::ComparisonBladeSuperlative,
                ConditionRoute::ComparisonBoth,
                ConditionRoute::ComparisonHighestCostOnStage,
                ConditionRoute::ComparisonAllCost,
                ConditionRoute::ComparisonGeneric,
            ],
        )),
        Condition::Resource { .. } => Some((
            2,
            "resource",
            &[
                ConditionRoute::ResourceResource,
                ConditionRoute::ResourceCardBlade,
            ],
        )),
        Condition::State { .. } => Some((
            3,
            "state",
            &[
                ConditionRoute::StateStateChange,
                ConditionRoute::StateEnergyState,
                ConditionRoute::StateStageState,
            ],
        )),
        _ => None,
    };
    if let Some((idx, name, allowed)) = family {
        seen[idx] += 1;
        match cond.condition_route() {
            Some(route) if allowed.contains(&route) => {}
            other => {
                offenders.insert(format!(
                    "{card_no}: {name} condition route={other:?} (allowed {allowed:?})"
                ));
            }
        }
    }
    if let Some(children) = cond.get_conditions() {
        for child in children {
            scan_condition(child, card_no, offenders, seen);
        }
    }
    if let Some(inner) = cond.get_condition() {
        scan_condition(inner, card_no, offenders, seen);
    }
    if let Some(cause) = cond.get_cause() {
        scan_condition(cause, card_no, offenders, seen);
    }
    if let Some(effect) = cond.get_effect() {
        scan_effect(effect, card_no, offenders, seen);
    }
}
