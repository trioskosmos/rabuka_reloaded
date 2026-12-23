use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

/// ノンフィクション!! `PL!SP-bp4-024-L` ab#1 (ライブ開始時):
///   自分のステージの左サイドエリアにいる『Liella!』のメンバーが
///   heart02を3つ以上持つ場合、そのメンバーは、ライブ終了時まで、ブレード2つを得る。
///
/// ab#0 of the same live card is the centre cost comparison, already pinned by
/// `live_start_center_cost_comparison_live_score_test.rs`; this is ab#1, the
/// second ライブ開始時 ability, so it is fired with `fire_trigger_nth(…, 1)`.
const NONFICTION: &str = "PL!SP-bp4-024-L";
/// Liella!, heart02 x3 exactly — the threshold.
const LIELLA_H2_3: &str = "PL!SP-pb1-012-N";
/// Liella!, heart02 x4 — above the threshold.
const LIELLA_H2_4: &str = "PL!SP-pb1-001-R";
/// Liella!, heart02 x2 — one short.
const LIELLA_H2_2: &str = "PL!SP-bp1-004-R";

fn granted_blades(member_no: &str, area: MemberArea) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(NONFICTION);
    game.assert_card_identity(live, NONFICTION);
    let member = game.id(member_no);
    game.assert_card_identity(member, member_no);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let mut stage = [-1i16; 3];
    stage[match area {
        MemberArea::LeftSide => 0,
        MemberArea::Center => 1,
        MemberArea::RightSide => 2,
    }] = member;
    game.state.player1.stage.stage = stage;

    fire_trigger_nth(
        &mut game,
        live,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
        1,
    );
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.state.mods.get_blade_modifier(member)
}

/// Exactly 3 heart02 meets 「3つ以上」 and grants exactly two blades.
#[test]
fn left_side_liella_with_three_heart02_gains_two_blades() {
    assert_eq!(
        granted_blades(LIELLA_H2_3, MemberArea::LeftSide),
        2,
        "heart02 x3 is the printed boundary → ブレード2つ"
    );
}

/// 4 heart02 is above the threshold: it must still be exactly two blades, not
/// one per heart.
#[test]
fn left_side_liella_with_four_heart02_still_gains_two_blades() {
    assert_eq!(
        granted_blades(LIELLA_H2_4, MemberArea::LeftSide),
        2,
        "the clause grants 2 blades once, not per heart02"
    );
}

/// 2 heart02 is one short: the gate must not round up.
#[test]
fn left_side_liella_with_two_heart02_gains_nothing() {
    assert_eq!(
        granted_blades(LIELLA_H2_2, MemberArea::LeftSide),
        0,
        "heart02 x2 is below 「3つ以上」"
    );
}

/// The member is Liella! with 3 heart02 but stands in the centre: the clause
/// names the LEFT SIDE area.
#[test]
fn centre_liella_with_three_heart02_gains_nothing() {
    assert_eq!(
        granted_blades(LIELLA_H2_3, MemberArea::Center),
        0,
        "position gate: only the left side area is read"
    );
}

/// The heart count is right (heart02 x3) and the area is right (left side),
/// but the member is 虹ヶ咲, not 『Liella!』 - the group gate must reject it.
#[test]
fn left_side_non_liella_with_three_heart02_gains_nothing() {
    assert_eq!(
        granted_blades("PL!N-sd1-005-SD", MemberArea::LeftSide),
        0,
        "the group gate is 『Liella!』, not any member"
    );
}
