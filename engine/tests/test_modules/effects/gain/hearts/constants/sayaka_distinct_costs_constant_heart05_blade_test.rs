//! 村野さやか `PL!HS-bp5-002-R＋` ab#0 (常時, idx 65 — Anniversary2026 QA):
//! 「自分のステージにコストがそれぞれ異なるメンバーが3人以上いる
//! かぎり、{{heart05}}{{blade}}を得る」 — while at least 3 members
//! with mutually DISTINCT costs are on my stage, Sayaka gains
//! +1 heart05 AND +1 blade (a two-action sequential constant).
//!
//! The blade leg is pinned by `distinct_stage_costs_constant_blade_test`
//! (via a modified-cost trick); this file pins BOTH legs on printed
//! costs, since the heart05 leg had no assertion anywhere.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const SAYAKA: &str = "PL!HS-bp5-002-R\u{ff0b}"; // cost 15
const COST2_A: &str = "PL!-sd1-002-SD"; // cost 2
const COST2_B: &str = "PL!HS-bp2-004-R"; // 藤島慈, cost 2
const COST10: &str = "PL!-bp5-005-R"; // 星空凛, cost 10

fn gains(game: &TestGame, sayaka: i16) -> (i16, i16) {
    (
        game.state.mods.get_blade_modifier(sayaka),
        game.state
            .mods
            .get_heart_modifier(sayaka, HeartColor::Heart05),
    )
}

fn staged(game: &mut TestGame, members: Vec<i16>) {
    let mut stage = [-1i16; 3];
    for (i, m) in members.iter().enumerate() {
        stage[i] = *m;
    }
    game.state.player1.stage.stage = stage;
    game.state.recalculate_constants();
}

fn cost_of(game: &TestGame, id: i16) -> Option<i16> {
    game.db.get_card(id).and_then(|c| c.cost.map(|v| v as i16))
}

#[test]
fn sayaka_gains_heart05_and_blade_with_three_distinct_costs() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    let c2 = game.id(COST2_A);
    let c10 = game.id(COST10);
    assert_eq!(cost_of(&game, sayaka), Some(15), "fixture: Sayaka cost 15");
    assert_eq!(cost_of(&game, c2), Some(2), "fixture: partner cost 2");
    assert_eq!(cost_of(&game, c10), Some(10), "fixture: partner cost 10");

    staged(&mut game, vec![sayaka, c2, c10]);

    assert_eq!(
        gains(&game, sayaka),
        (1, 1),
        "costs [15, 2, 10] all distinct: +1 blade AND +1 heart05"
    );
}

#[test]
fn sayaka_gains_nothing_with_duplicate_costs() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    let c2a = game.id(COST2_A);
    let c2b = game.id(COST2_B);
    assert_eq!(cost_of(&game, c2a), Some(2), "fixture: partner A cost 2");
    assert_eq!(cost_of(&game, c2b), Some(2), "fixture: partner B cost 2");

    // Three bodies, costs [15, 2, 2]: distinct-cost count is 2 < 3.
    staged(&mut game, vec![sayaka, c2a, c2b]);

    assert_eq!(
        gains(&game, sayaka),
        (0, 0),
        "duplicate cost: neither leg of the constant switches on"
    );
}

#[test]
fn sayaka_constant_revokes_below_three_distinct_costs() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    let c2 = game.id(COST2_A);
    let c10 = game.id(COST10);

    staged(&mut game, vec![sayaka, c2, c10]);
    assert_eq!(gains(&game, sayaka), (1, 1), "precondition: constant on");

    staged(&mut game, vec![sayaka, c2]);

    assert_eq!(
        gains(&game, sayaka),
        (0, 0),
        "「いるかぎり」: dropping below 3 distinct costs revokes both legs"
    );
}
