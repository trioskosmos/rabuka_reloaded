//! Pin the relationship between the engine's 8-bucket heart index
//! (`HeartColor::index`) and the bot's 11-slot `Acc` space (`acc_slot`).
//!
//! They are two deliberate index spaces over the same enum, they meet in
//! `v8_model::feasible(pool, need)`, and until this test nothing checked that
//! they agreed on the colours both can represent. `acc_slot` is a refinement:
//! projecting it back with `heart_project` must give the engine index.

use rabuka_engine::bot::strategy_common::{acc_slot, heart_project};
use rabuka_engine::card::HeartColor;

const ALL: [HeartColor; 12] = [
    HeartColor::Heart00,
    HeartColor::Heart01,
    HeartColor::Heart02,
    HeartColor::Heart03,
    HeartColor::Heart04,
    HeartColor::Heart05,
    HeartColor::Heart06,
    HeartColor::BAll,
    HeartColor::Draw,
    HeartColor::Score,
    HeartColor::All,
    HeartColor::Orange,
];

#[test]
fn acc_slot_projects_back_to_the_engine_bucket_index() {
    for c in ALL {
        if c == HeartColor::Orange {
            // The one documented divergence: the Acc space has no orange slot
            // (it folds orange into the grey bucket), while the engine bucket
            // space gives orange its own index outside the 8-wide array.
            assert_eq!(acc_slot(c), 0, "Orange is folded to the grey Acc slot");
            assert_eq!(c.index(), 8, "the engine bucket index keeps Orange at 8");
            continue;
        }
        assert_eq!(
            heart_project(acc_slot(c)),
            c.index(),
            "{c:?}: acc_slot must be a refinement of the engine bucket index"
        );
    }
}

/// The spaces really are different - if they had accidentally become equal,
/// the projection test above would pass while hiding a semantic merge.
#[test]
fn the_two_spaces_differ_where_documented() {
    assert_eq!(HeartColor::BAll.index(), 0);
    assert_eq!(acc_slot(HeartColor::BAll), 7);
    assert_eq!(HeartColor::All.index(), 7);
    assert_eq!(acc_slot(HeartColor::All), 10);
    assert_eq!(HeartColor::Draw.index(), 0);
    assert_eq!(acc_slot(HeartColor::Draw), 8);
    assert_eq!(HeartColor::Score.index(), 0);
    assert_eq!(acc_slot(HeartColor::Score), 9);
}
