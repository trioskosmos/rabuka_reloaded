//! PL!HS-bp8-010-N 村野さやか — ライブ開始時: with 蓮ノ空 stage cost total ≥25,
//! recover a DOLLCHESTRA live from the discard. Split out of
//! `ver109_bp08_test.rs` (section 32); assertions unchanged.
use super::common::*;
use crate::helpers::{fire_live_start, TestGame};
use rabuka_engine::zones::MemberArea;

fn sayaka_fire(staged: &[&str], discard: &[&str], pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let sayaka = game.id(W7_SAYAKA);
    // Literal pin in this helper's body: the inventory follows const bindings
    // declared in the file, not ones imported through `super::common::*`.
    game.assert_card_identity(sayaka, "PL!HS-bp8-010-N");
    game.add_to_stage(MemberArea::Center, sayaka);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in staged.iter().enumerate() {
        game.add_to_stage(areas[i], game.id(no));
    }
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    fire_live_start(&mut game, sayaka);
    if pay {
        w7_pay_hand_cost(&mut game, 1);
    } else {
        assert!(game.has_pending_choice(), "optional cost must be offered");
        game.select_indices(&[]);
    }
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn sayaka_recovers_a_dollchestra_live_at_total_cost_thirty() {
    // Sayaka (4) + 11 + 15 = 30, all 蓮ノ空 → 「合計25以上」 holds.
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『DOLLCHESTRA』のライブカード1枚を手札に加える"
    );
}

#[test]
fn sayaka_does_not_recover_below_twenty_five() {
    // 4 + 4 + 4 = 12. THE DISCRIMINATOR for `cost_total: 25`.
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_4, W7_HASU_MEMBER_4],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「コストが合計25以上の場合」 — 12 is below the bound"
    );
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn sayaka_counts_only_hasonosora_members_towards_the_total() {
    // Sayaka (4) plus two μ's members worth 15 each = 34 if the group filter
    // were dropped, but only 4 if 「『蓮ノ空』のメンバー」 is honoured.
    let (game, ids) = sayaka_fire(
        &[W7_NOT_HASU_HIGH_A, W7_NOT_HASU_HIGH_B],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「自分のステージにいる『蓮ノ空』のメンバーのコスト」 — μ's members don't count"
    );
}

#[test]
fn sayaka_recovers_only_a_dollchestra_live() {
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_MUS_LIVE, W7_DOLL_LIVE],
        true,
    );
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「『DOLLCHESTRA』のライブカード」 — a μ's live is not one"
    );
}

#[test]
fn sayaka_declining_the_optional_cost_skips_the_recovery() {
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_DOLL_LIVE],
        false,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「置いてもよい：…」 — declining the cost declines the effect"
    );
}
