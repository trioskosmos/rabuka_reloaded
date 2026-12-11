//! 南ことり `PL!-bp5-003-R＋` ab#0 (常時, idx 36 — Anniversary2026 QA):
//! 「自分のステージに名前が異なるメンバーが3人以上いるかぎり、
//! {{heart03}}を得る」 — while at least 3 DISTINCT-NAME members are on
//! my stage, Kotori gains +1 heart03 (base heart03 3 → effective 4).
//!
//! The discriminating boundary is NAME distinctness, not headcount:
//! three bodies with only two distinct names must NOT switch it on.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const KOTORI: &str = "PL!-bp5-003-R\u{ff0b}";
const PARTNER_A: &str = "PL!-sd1-004-SD"; // 園田海未
const PARTNER_B: &str = "PL!-sd1-001-SD"; // 高坂穂乃果

fn heart03(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_heart_modifier(card, HeartColor::Heart03)
}

fn staged(game: &mut TestGame, members: Vec<i16>) {
    let mut stage = [-1i16; 3];
    for (i, m) in members.iter().enumerate() {
        stage[i] = *m;
    }
    game.state.player1.stage.stage = stage;
    game.state.recalculate_constants();
}

#[test]
fn kotori_gains_heart03_with_three_distinct_names_on_stage() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let a = game.id(PARTNER_A);
    let b = game.id(PARTNER_B);
    game.assert_distinct_card_names(kotori, a, "Kotori vs partner A");
    game.assert_distinct_card_names(kotori, b, "Kotori vs partner B");
    game.assert_distinct_card_names(a, b, "partner A vs partner B");

    staged(&mut game, vec![kotori, a, b]);

    assert_eq!(
        heart03(&game, kotori),
        1,
        "3 distinct names on my stage: Kotori gains +1 heart03"
    );
    assert_eq!(
        heart03(&game, a),
        0,
        "the constant is self-scoped: partners gain nothing"
    );
}

#[test]
fn kotori_no_heart03_with_only_two_distinct_names() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let kotori_copy = game.new_id(KOTORI);
    assert_ne!(kotori, kotori_copy, "two physical Kotori instances");
    assert_eq!(
        game.db.get_card(kotori).unwrap().card_no,
        game.db.get_card(kotori_copy).unwrap().card_no,
        "same printing — same NAME, so distinct-name count stays 2"
    );
    let a = game.id(PARTNER_A);
    game.assert_distinct_card_names(kotori, a, "Kotori vs partner A");

    // Three bodies, two names: headcount alone must not switch it on.
    staged(&mut game, vec![kotori, kotori_copy, a]);

    assert_eq!(
        heart03(&game, kotori),
        0,
        "only 2 distinct names among 3 members: no heart03 gain"
    );
}

#[test]
fn kotori_no_heart03_below_three_members() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let a = game.id(PARTNER_A);
    game.assert_distinct_card_names(kotori, a, "Kotori vs partner A");

    staged(&mut game, vec![kotori, a]);

    assert_eq!(heart03(&game, kotori), 0, "2 distinct names < 3: no gain");
}

#[test]
fn kotori_no_heart03_from_opponent_stage_distinct_names() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let opp_a = game.id(PARTNER_A);
    let opp_b = game.id(PARTNER_B);
    game.assert_distinct_card_names(opp_a, opp_b, "opponent partners");

    // Three distinct names exist — but on the OPPONENT's stage. The
    // printed condition reads 「自分のステージ」.
    game.state.player1.stage.stage = [kotori, -1, -1];
    game.state.player2.stage.stage = [opp_a, opp_b, -1];
    game.state.recalculate_constants();

    assert_eq!(
        heart03(&game, kotori),
        0,
        "opponent-stage distinct names do not switch on my constant"
    );
}

#[test]
fn kotori_constant_revokes_when_distinct_names_drop_below_three() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let a = game.id(PARTNER_A);
    let b = game.id(PARTNER_B);

    staged(&mut game, vec![kotori, a, b]);
    assert_eq!(heart03(&game, kotori), 1, "precondition: constant is on");

    // One distinct-name member leaves the stage: the as_long_as
    // constant must switch off on the next scan, not latch.
    staged(&mut game, vec![kotori, a]);

    assert_eq!(
        heart03(&game, kotori),
        0,
        "「いるかぎり」: dropping below 3 distinct names revokes the gain"
    );
}
