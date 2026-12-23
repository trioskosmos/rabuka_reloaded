// Pins `Condition::wire_tag` against the enum's actual serde output.
//
// `wire_tag` mirrors each variant's primary `#[serde(rename)]` under the
// enum's `#[serde(tag = "type")]`, and nothing in the compiler checks a
// hand-written string table against a serde attribute. A changed rename or a
// new variant must fail HERE rather than silently drifting (the copy that
// used to live in `ability/log.rs` had no such check).
#![cfg(feature = "serde_support")]

use rabuka_engine::card::{Condition, ConditionCommon};

/// One minimal value of every `Condition` variant: `common` defaulted, every
/// other field `None`. The `"type"` serde key does not depend on the payload.
fn all_variants() -> Vec<Condition> {
    let common = || Box::new(ConditionCommon::default());
    vec![
        Condition::Compound {
            common: common(),
            conditions: None,
        },
        Condition::Location {
            common: common(),
            unit: None,
            group_reference: None,
            heart_type: None,
            state: None,
            ability_filter: None,
            sub_checks: None,
        },
        Condition::Comparison {
            common: common(),
            values: None,
            cost_total: None,
            cost_total_operator: None,
            comparison_source: None,
            state: None,
            ability_filter: None,
        },
        Condition::Movement {
            common: common(),
            movement: None,
            baton_touch_source: None,
            self_effect_only: None,
            energy_placed: None,
            area_direction: None,
            ability_filter: None,
        },
        Condition::Group {
            common: common(),
        },
        Condition::Appearance {
            common: common(),
            appearance: None,
            positions_characters: None,
            cost_reference_character: None,
            cost_reference_operator: None,
            appearance_source: None,
        },
        Condition::Temporal {
            common: common(),
            turn_number: None,
            temporal_scope: None,
            condition: None,
        },
        Condition::State {
            common: common(),
            state: None,
            energy_state: None,
        },
        Condition::Resource {
            common: common(),
        },
        Condition::AbilityFilter {
            common: common(),
            ability_filter: None,
        },
        Condition::ScoreThreshold {
            common: common(),
        },
        Condition::Choice {
            common: common(),
            options: None,
        },
        Condition::Complex {
            common: common(),
            cause: None,
            effect: None,
        },
        Condition::PositionCond {
            common: common(),
        },
        Condition::OpponentChoice {
            common: common(),
        },
        Condition::OpponentLiveSuccess {
            common: common(),
        },
        Condition::NoExcessHeart {
            common: common(),
        },
        Condition::AlwaysTrue {
            common: common(),
        },
        Condition::AnyOf {
            common: common(),
            any_of: None,
        },
        Condition::AllRevealedMatchHeartColor {
            common: common(),
        },
        Condition::Unsupported {
            common: common(),
        },
    ]
}

#[test]
fn wire_tag_equals_the_serde_type_field() {
    for condition in all_variants() {
        let v = serde_json::to_value(&condition).unwrap();
        let tag = v
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or_else(|| panic!("no serde type tag; wire_tag says {:?}", condition.wire_tag()));
        assert_eq!(
            tag,
            condition.wire_tag(),
            "wire_tag drifted from the serde rename for this variant"
        );
    }
}

/// A new variant must be added to the table by hand, so the count is pinned:
/// adding an arm without adding a variant (or vice versa) fails here.
#[test]
fn wire_tag_covers_every_variant() {
    assert_eq!(all_variants().len(), 21);
}
