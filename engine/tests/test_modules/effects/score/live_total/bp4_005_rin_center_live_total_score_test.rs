//! 星空凛 `PL!-bp4-005-R＋` ab#1 (常時, idx 33) — 4-print family.
//!
//! 「常時：センター：ライブの合計スコアを＋1する。」
//!
//! The modifier is a per-player constant (`p1_constant_total_score_bonus` /
//! `p2_constant_total_score_bonus`) derived from the stage by
//! `recalculate_constants`. Pins the center-position gate, the side-position
//! negative, and the fact that a centre Rin on the opponent's stage never
//! credits the player's own total.

use crate::helpers::*;

const RIN: &str = "PL!-bp4-005-R＋"; // 星空凛, cost 13
const FILLER: &str = "PL!-sd1-010-SD";

fn game_with_rin() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let rin = game.id(RIN);
    game.assert_card_identity(rin, RIN);
    (game, rin)
}

#[test]
fn rin_at_center_grants_one_live_total_score() {
    let (mut game, rin) = game_with_rin();
    // Stage slot order is [left, centre, right] — centre is index 1.
    game.state.player1.stage.stage = [-1, rin, -1];
    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        1,
        "センター: +1 to the live total while Rin occupies the centre"
    );
    assert_eq!(
        game.state.mods.p2_constant_total_score_bonus,
        0,
        "the opponent's total is untouched"
    );
}

#[test]
fn rin_off_center_grants_nothing() {
    let (mut game, rin) = game_with_rin();
    for side in [0usize, 2] {
        let mut stage = [-1, -1, -1];
        stage[side] = rin;
        game.state.player1.stage.stage = stage;
        game.state.recalculate_constants();

        assert_eq!(
            game.state.mods.p1_constant_total_score_bonus,
            0,
            "the printed センター qualifier excludes side position {side}"
        );
    }
}

#[test]
fn moving_rin_out_of_center_removes_the_bonus_and_putting_her_back_restores_it() {
    let (mut game, rin) = game_with_rin();
    game.state.player1.stage.stage = [-1, rin, -1];
    game.state.recalculate_constants();
    assert_eq!(game.state.mods.p1_constant_total_score_bonus, 1);

    game.state.player1.stage.stage = [rin, -1, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "a centre-only 常時 must not survive the position change"
    );

    game.state.player1.stage.stage = [-1, rin, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        1,
        "the bonus is recalculated from the current stage, not latched"
    );
}

#[test]
fn an_opponent_center_rin_credits_only_the_opponent() {
    let (mut game, rin) = game_with_rin();
    game.state.player2.stage.stage = [-1, rin, -1];
    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.p2_constant_total_score_bonus,
        1,
        "the opponent's centre Rin grants the opponent +1"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "the player's own stage has no centre Rin"
    );
}
