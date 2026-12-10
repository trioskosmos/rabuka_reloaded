//! 百生吟子 `PL!HS-sd1-004-SD` ab#1 (常時, idx 843):
//! while 日野下花帆, 徒町小鈴, or 安養寺姫芽 is on your stage, gain heart04.
//!
//! The named members are pinned by name (character condition), so the
//! positive cases stage each named character in turn; the negative
//! stages an unrelated member. Constants pass driven explicitly.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const GINKO: &str = "PL!HS-sd1-004-SD";
const KAHO: &str = "PL!HS-sd1-001-SD"; // 日野下花帆
const KOZUE: &str = "PL!HS-sd1-005-SD"; // 徒町小鈴
const HIME: &str = "PL!HS-sd1-006-SD"; // 安養寺姫芽
const OTHER: &str = "PL!-sd1-010-SD";

fn heart04_with(peers: &[&str]) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ginko = game.id(GINKO);
    game.assert_card_identity(ginko, GINKO);
    game.add_to_stage(MemberArea::Center, ginko);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in peers.iter().enumerate() {
        let id = game.id(no);
        game.add_to_stage(areas[i], id);
    }
    game.state.recalculate_constants();
    game.state.mods.get_heart_modifier(ginko, HeartColor::Heart04)
}

#[test]
fn ginko_sd1_004_alone_gains_no_heart04() {
    assert_eq!(heart04_with(&[]), 0, "no named member on stage -> no heart04");
}

#[test]
fn ginko_sd1_004_with_kaho_gains_heart04() {
    assert_eq!(heart04_with(&[KAHO]), 1, "日野下花帆 staged -> heart04 +1");
}

#[test]
fn ginko_sd1_004_with_kozue_gains_heart04() {
    assert_eq!(heart04_with(&[KOZUE]), 1, "徒町小鈴 staged -> heart04 +1");
}

#[test]
fn ginko_sd1_004_with_hime_gains_heart04() {
    assert_eq!(heart04_with(&[HIME]), 1, "安養寺姫芽 staged -> heart04 +1");
}

#[test]
fn ginko_sd1_004_with_unrelated_member_gains_no_heart04() {
    assert_eq!(
        heart04_with(&[OTHER]),
        0,
        "an unnamed member does not satisfy the character condition"
    );
}
