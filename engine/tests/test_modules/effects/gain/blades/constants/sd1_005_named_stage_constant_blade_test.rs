//! 徒町小鈴 `PL!HS-sd1-005-SD` ab#1 (常時, idx 888):
//! while 村野さやか, 百生吟子, or 安養寺姫芽 is on your stage, gain 1 blade.
//!
//! The condition is name-keyed, so each printed name is staged in turn; an
//! unrelated member proves it is not a bare "any member" check, and the
//! withdrawal case proves the grant is re-derived each scan, not latched.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KOZUZU: &str = "PL!HS-sd1-005-SD"; // 徒町小鈴
const SAYAKA: &str = "PL!HS-sd1-002-SD"; // 村野さやか
const GINKO: &str = "PL!HS-sd1-004-SD"; // 百生吟子
const HIME: &str = "PL!HS-sd1-006-SD"; // 安養寺姫芽
const OTHER: &str = "PL!-sd1-010-SD"; // μ's filler, none of the three names

/// Stage KOZUZU in the centre plus `peers` on the sides and return her blade.
fn blade_with(peers: &[&str]) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kozuzu = game.id(KOZUZU);
    game.assert_card_identity(kozuzu, KOZUZU);
    game.add_to_stage(MemberArea::Center, kozuzu);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in peers.iter().enumerate() {
        let id = game.id(no);
        game.add_to_stage(areas[i], id);
    }
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(kozuzu)
}

#[test]
fn kozuzu_alone_gains_no_blade() {
    assert_eq!(blade_with(&[]), 0, "no named member on stage -> no blade");
}

#[test]
fn kozuzu_with_sayaka_gains_one_blade() {
    assert_eq!(
        blade_with(&[SAYAKA]),
        1,
        "「村野さやか」 on stage -> exactly 1 blade"
    );
}

#[test]
fn kozuzu_with_ginko_gains_one_blade() {
    assert_eq!(
        blade_with(&[GINKO]),
        1,
        "「百生吟子」 on stage -> exactly 1 blade"
    );
}

#[test]
fn kozuzu_with_hime_gains_one_blade() {
    assert_eq!(
        blade_with(&[HIME]),
        1,
        "「安養寺姫芽」 on stage -> exactly 1 blade"
    );
}

#[test]
fn kozuzu_with_unrelated_member_gains_no_blade() {
    assert_eq!(
        blade_with(&[OTHER]),
        0,
        "an unnamed member does not satisfy the character condition"
    );
}

/// The ability is 「…かぎり」 (as_long_as): removing the named member withdraws
/// the blade on the next scan.
#[test]
fn kozuzu_blade_is_withdrawn_when_the_named_member_leaves() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kozuzu = game.id(KOZUZU);
    let hime = game.id(HIME);
    game.add_to_stage(MemberArea::Center, kozuzu);
    game.add_to_stage(MemberArea::LeftSide, hime);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(kozuzu),
        1,
        "precondition: the named member is present, so the blade is granted"
    );

    game.state.player1.stage.stage[MemberArea::LeftSide.to_index()] = -1;
    game.state.on_cards_left_zones(&[hime]);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(kozuzu),
        0,
        "かぎり is re-derived: once the named member is gone the blade is too"
    );
}
