//! Fail-closed behaviour of the two heart-colour predicates in `ability::util`.
//!
//! An id absent from the card database (the `-1` empty-stage sentinel, a stale
//! id, a corrupt card_no) must not satisfy 「heartNNを持つ」 predicates. The old
//! `is_none_or` implementation returned TRUE for such an id, so an invalid id
//! could inflate a count and look like a legitimate match.
//!
//! Each negative is paired with a positive on the SAME database and colour so
//! a predicate that simply returns false would fail: the positives prove the
//! loader and the colour spelling are sound.

use crate::helpers::{card_id, load_real_database};
use rabuka_engine::ability::util::{card_matches_all_heart_colors, card_matches_heart_colors};

#[test]
fn unknown_card_id_does_not_match_any_heart_colour() {
    let db = load_real_database();
    let colours = ["heart01".to_string()];
    assert!(
        !card_matches_heart_colors(&db, -1, &colours),
        "the -1 empty-slot sentinel must not match a colour filter"
    );
    assert!(
        !card_matches_heart_colors(&db, i16::MAX, &colours),
        "an out-of-range id must not match a colour filter"
    );
}

#[test]
fn unknown_card_id_does_not_match_all_heart_colours() {
    let db = load_real_database();
    let colours = ["heart01".to_string(), "heart04".to_string()];
    assert!(
        !card_matches_all_heart_colors(&db, -1, &colours),
        "the -1 empty-slot sentinel must not match a require-all filter"
    );
    assert!(
        !card_matches_all_heart_colors(&db, i16::MAX, &colours),
        "an out-of-range id must not match a require-all filter"
    );
}

#[test]
fn empty_colour_filter_still_matches_unknown_ids() {
    let db = load_real_database();
    // No named colour means "no colour constraint", not "exclude everything".
    // Zone filters rely on this: an empty filter must stay a no-op.
    assert!(card_matches_heart_colors(&db, -1, &[]));
    assert!(card_matches_all_heart_colors(&db, -1, &[]));
}

#[test]
fn a_real_card_with_the_named_colour_still_matches() {
    let db = load_real_database();
    // PL!S-sd1-001-SD prints base hearts heart02:3 / heart04:2 / heart05:2.
    let id = card_id(&db, "PL!S-sd1-001-SD");
    let printed = ["heart02".to_string()];
    let absent = ["heart01".to_string()];

    assert!(
        card_matches_heart_colors(&db, id, &printed),
        "positive control: a card that prints heart02 must still match"
    );
    assert!(
        card_matches_all_heart_colors(&db, id, &printed),
        "positive control: require-all with one printed colour is the same predicate"
    );
    assert!(
        !card_matches_heart_colors(&db, id, &absent),
        "negative control: the same real card must not match a colour it lacks"
    );
}
