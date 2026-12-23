//! `HeartMap::values_sum` must never overflow.
//!
//! Found by playing a real game (v8 mirror, deck 10003, seed 1): the stage's
//! provided hearts summed past 255 and the old plain `u8` `sum()` panicked in
//! debug builds (`attempt to add with overflow`) inside
//! `check_heart_requirement` during live victory determination. In a release
//! build it would have WRAPPED instead - a silent wrong live result.

use rabuka_engine::card::{check_heart_requirement, BaseHeart, HeartColor, HeartMap};

#[test]
fn values_sum_saturates_instead_of_overflowing() {
    let mut h = HeartMap::new();
    // 3 colours x 100 = 300 > u8::MAX.
    h.insert(HeartColor::Heart01, 100);
    h.insert(HeartColor::Heart02, 100);
    h.insert(HeartColor::Heart03, 100);
    assert_eq!(h.values_sum(), u8::MAX);
}

#[test]
fn values_sum_is_exact_below_the_cap() {
    let mut h = HeartMap::new();
    h.insert(HeartColor::Heart01, 2);
    h.insert(HeartColor::Heart04, 3);
    assert_eq!(h.values_sum(), 5);
}

/// The comparison that crashed: a huge provided total still satisfies a small
/// requirement, and saturation does not change the verdict.
#[test]
fn an_over_cap_provided_total_still_satisfies_a_small_requirement() {
    let mut need = HeartMap::new();
    need.insert(HeartColor::Heart02, 2);
    let need = BaseHeart { hearts: need };

    let mut provided = HeartMap::new();
    provided.insert(HeartColor::Heart01, 100);
    provided.insert(HeartColor::Heart02, 100);
    provided.insert(HeartColor::Heart03, 100);
    let provided = BaseHeart { hearts: provided };

    assert!(check_heart_requirement(&need, &provided));
}
