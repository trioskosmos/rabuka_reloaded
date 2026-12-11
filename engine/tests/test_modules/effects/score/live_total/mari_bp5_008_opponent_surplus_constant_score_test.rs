//! 小原鞠莉 `PL!S-bp5-008-R` ab#0 (常時, idx 237 — Anniversary2026 QA):
//! 「相手の余剰ハートが2つ以上あるかぎり、自分のライブの合計
//! スコアを+1する」 — while the OPPONENT's surplus hearts ≥ 2,
//! my live total score +1.

use crate::helpers::*;

const MARI: &str = "PL!S-bp5-008-R";

fn bonus(game: &TestGame) -> i16 {
    game.state.mods.p1_constant_total_score_bonus
}

fn staged(game: &mut TestGame, mari: i16, opp_surplus: u8, own_surplus: u8) {
    game.state.player1.stage.stage = [mari, -1, -1];
    game.state.live_surplus_ready_this_turn = true;
    game.state.opponent_live_surplus_count = opp_surplus;
    game.state.self_live_surplus_count = own_surplus;
    game.state.recalculate_constants();
}

#[test]
fn mari_bonus_at_opponent_surplus_exactly_two() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);

    staged(&mut game, mari, 2, 0);

    assert_eq!(
        bonus(&game),
        1,
        "opponent surplus exactly 2 (>=): +1 live total"
    );
}

#[test]
fn mari_no_bonus_below_two_opponent_surplus() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);

    staged(&mut game, mari, 1, 0);

    assert_eq!(bonus(&game), 0, "opponent surplus 1 < 2: no bonus");
}

#[test]
fn mari_own_surplus_does_not_count() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);

    // Own surplus is plentiful; opponent's is short.
    staged(&mut game, mari, 1, 5);

    assert_eq!(
        bonus(&game),
        0,
        "condition targets the OPPONENT's surplus — own 5 does not substitute"
    );
}

#[test]
fn mari_bonus_revokes_when_opponent_surplus_drops() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);

    staged(&mut game, mari, 3, 0);
    assert_eq!(bonus(&game), 1, "precondition: bonus on at opponent surplus 3");

    staged(&mut game, mari, 1, 0);
    assert_eq!(
        bonus(&game),
        0,
        "「あるかぎり」: opponent surplus dropping to 1 revokes the bonus"
    );
}
