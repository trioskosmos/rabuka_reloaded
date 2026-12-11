//! 小泉花陽 `PL!-bp5-008-R` ab#0 (常時, idx 202 — Anniversary2026 QA):
//! 「自分の成功ライブカード置き場にあるカードのスコアの合計が6以上
//! であるかぎり、{{heart03}}{{heart03}}を得る」 — while the total
//! score in my success zone is ≥ 6, gain heart03 ×2.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const HANAYO: &str = "PL!-bp5-008-R";
/// Plain score-3 live with NO abilities (bp4-019-L's effective score
/// is inflated by its own score constant — never fixture with it).
const SCORE3: &str = "PL!-sd1-021-SD"; // score 3
const SCORE5: &str = "PL!-bp3-022-L"; // score 5

fn heart03(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_heart_modifier(card, HeartColor::Heart03)
}

fn score_of(game: &TestGame, id: i16) -> i32 {
    game.db.get_card(id).and_then(|c| c.score).map(|s| s as i32).unwrap_or(0)
}

fn staged(game: &mut TestGame, hanayo: i16, zone: Vec<i16>) {
    game.state.player1.stage.stage = [hanayo, -1, -1];
    game.state.player1.success_live_card_zone.cards = zone.into();
    game.state.recalculate_constants();
}

#[test]
fn hanayo_gains_two_heart03_at_success_score_exactly_six() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    let s3a = game.id(SCORE3);
    let s3b = game.id(SCORE3);
    assert_ne!(s3a, s3b, "two distinct physical copies");
    assert_eq!(score_of(&game, s3a), 3, "fixture: zone cards score 3 each (3+3=6)");

    staged(&mut game, hanayo, vec![s3a, s3b]);

    assert_eq!(
        heart03(&game, hanayo),
        2,
        "success-zone total exactly 6: +2 heart03"
    );
}

#[test]
fn hanayo_no_heart03_below_six_success_score() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    let s5 = game.id(SCORE5);
    assert_eq!(score_of(&game, s5), 5, "fixture: zone card scores 5");

    staged(&mut game, hanayo, vec![s5]);

    assert_eq!(
        heart03(&game, hanayo),
        0,
        "success-zone total 5 < 6: no gain"
    );
}

#[test]
fn hanayo_constant_revokes_when_success_score_drops_below_six() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    let s3a = game.id(SCORE3);
    let s3b = game.id(SCORE3);

    staged(&mut game, hanayo, vec![s3a, s3b]);
    assert_eq!(heart03(&game, hanayo), 2, "precondition: constant on at 6");

    staged(&mut game, hanayo, vec![s3b]);

    assert_eq!(
        heart03(&game, hanayo),
        0,
        "「であるかぎり」: dropping to 3 revokes the gain"
    );
}
