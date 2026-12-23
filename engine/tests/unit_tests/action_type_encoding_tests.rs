//! Pin the NN action-type encoding to the `ActionType` enum (C260).
//!
//! The encoding table is a hand-written match over the enum, and the model's
//! embedding is sized by a separate constant - two places that used to drift
//! silently: `Concede` and `DrawCard` shared row 0 with `Pass` (so conceding,
//! drawing and passing were indistinguishable to the policy net) and an
//! out-of-range index was clamped into the last row.

use rabuka_engine::bot::encoding::{action_type_index, ACTION_TYPE_COUNT};
use rabuka_engine::game_setup::ActionType;

#[test]
fn every_variant_is_either_encoded_once_or_explicitly_unencodable() {
    let mut rows: Vec<u8> = Vec::new();
    let mut unencodable: Vec<ActionType> = Vec::new();
    for &t in ActionType::ALL {
        match action_type_index(&t) {
            Some(row) => {
                assert!(
                    usize::from(row) < ACTION_TYPE_COUNT,
                    "{t:?} maps to row {row}, outside the {ACTION_TYPE_COUNT}-row table"
                );
                assert!(!rows.contains(&row), "{t:?} reuses row {row}");
                rows.push(row);
            }
            None => unencodable.push(t),
        }
    }
    assert_eq!(
        rows.len(),
        ACTION_TYPE_COUNT,
        "one distinct row per encoded variant - if the enum grew by a real \
         action, the embedding size must be revisited deliberately"
    );
    // The only two types outside the encoded action set: they are wire /
    // ability-internal actions the policy is never asked to choose between.
    assert_eq!(unencodable, vec![ActionType::DrawCard, ActionType::Concede]);
}

#[test]
fn the_string_form_round_trips_for_every_variant() {
    for &t in ActionType::ALL {
        let s = t.to_string();
        assert_eq!(
            s.parse::<ActionType>(),
            Ok(t),
            "Display/FromStr drift for {t:?} ({s})"
        );
    }
}
