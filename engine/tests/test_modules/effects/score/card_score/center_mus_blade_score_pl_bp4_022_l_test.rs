//! PL!-bp4-022-L No brand girls (ライブ開始時): 「自分のセンターエリアに
//! ブレードを9つ以上持つ『μ's』のメンバーがいる場合、このカードのスコアを＋２する。」
//!
//! Pins all three legs: CENTER area, μ's group, blade >= 9 (a printed blade of 3
//! plus a staged +6 modifier reaches the bound; +5 does not).

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!-bp4-022-L";
const MUS_MEMBER: &str = "PL!-sd1-014-SD"; // 高坂穂乃果 (μ's)
const NON_MUS: &str = "PL!SP-sd1-001-SD"; // 澁谷かのん, Liella!

/// Stage `card` in `slot` (0 left, 1 center, 2 right) with `blade_bonus` extra
/// blades, fire, return score mod.
fn score_with(card: &str, slot: usize, blade_bonus: i16) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    let member = game.new_id(card);
    game.state.player1.stage.stage[slot] = member;
    if blade_bonus != 0 {
        game.state.mods.add_blade_modifier(member, blade_bonus);
    }
    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    game.state.mods.get_score_modifier(live)
}

#[test]
fn a_mus_member_with_nine_blades_in_center_scores_two() {
    // printed 3 + 6 = 9
    assert_eq!(
        score_with(MUS_MEMBER, 1, 6),
        2,
        "center μ's with 9 effective blades -> +2"
    );
}

#[test]
fn eight_blades_are_below_the_bound() {
    assert_eq!(score_with(MUS_MEMBER, 1, 5), 0, "3 + 5 = 8 < 9 -> no");
}

#[test]
fn the_side_areas_do_not_qualify() {
    assert_eq!(score_with(MUS_MEMBER, 0, 6), 0, "left side -> no");
    assert_eq!(score_with(MUS_MEMBER, 2, 6), 0, "right side -> no");
}

#[test]
fn a_non_mus_center_member_does_not_qualify() {
    assert_eq!(score_with(NON_MUS, 1, 6), 0, "center but not μ's -> no");
}
