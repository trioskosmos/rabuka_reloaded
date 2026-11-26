//! PL!HS-bp8-016-N 桂城 泉 — ライブ成功時: recover a score≤3 蓮ノ空 live from
//! the discard. Split out of `ver109_bp08_test.rs` (section 34); assertions
//! unchanged. The boundary is INCLUSIVE at 3.
use super::common::*;
use crate::helpers::{fire_trigger, TestGame};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn izumi_fire(discard: &[&str], pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let izumi = game.id(W7_IZUMI);
    game.assert_card_identity(izumi, "PL!HS-bp8-016-N");
    game.add_to_stage(MemberArea::Center, izumi);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    for _ in 0..3 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    fire_trigger(&mut game, izumi, AbilityTrigger::LiveSuccess, "ライブ成功時");
    if pay {
        w7_pay_hand_cost(&mut game, 2);
    } else {
        assert!(game.has_pending_choice(), "optional cost must be offered");
        game.select_indices(&[]);
    }
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn izumi_recovers_the_score_three_live_and_not_the_score_six() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_6, W7_HASU_LIVE_3], true);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "score 3 satisfies 「スコア3以下」"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "score 6 is above the bound"
    );
}

#[test]
fn izumi_boundary_is_three_not_four() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_4, W7_HASU_LIVE_3], true);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「スコア3以下」 — a score-4 live is excluded by <="
    );
}

#[test]
fn izumi_excludes_lives_of_another_group() {
    // A μ's live with score 2 would pass a score-only filter.
    let (game, ids) = izumi_fire(&[W7_MUS_LIVE, W7_HASU_LIVE_3], true);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(!game.state.player1.hand.cards.contains(&ids[0]));
}

#[test]
fn izumi_excludes_member_cards() {
    let (game, ids) = izumi_fire(&[W7_MUS_MEMBER], true);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード」 — a member card is not a legal pick"
    );
}

#[test]
fn izumi_declining_the_optional_cost_skips_the_recovery() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_3], false);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「手札を2枚控え室に置いてもよい：…」 — declining skips the effect"
    );
}
