//! PL!N-sd1-010-SD 三船栞子 ab#1 (ライブ開始時):
//! {{icon_energy.png|E}}{{icon_energy.png|E}}支払ってもよい：
//! ライブ終了時まで、{{heart_04.png|heart04}}を得る。
//!
//! The energy cost is OPTIONAL and exactly two: paying grants exactly one
//! heart04, declining grants none and spends none, and with exactly two energy
//! both are taken. ab#0 (登場 draw 2 / discard 1) is not this row and is not
//! re-tested here.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const SHIORIKO: &str = "PL!N-sd1-010-SD";

fn staged(energy: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(SHIORIKO);
    game.assert_card_identity(me, SHIORIKO);
    game.state.player1.stage.stage = [-1, me, -1];
    game.give_energy(energy);
    (game, me)
}

#[test]
fn paying_two_energy_grants_exactly_one_heart04() {
    let (mut game, me) = staged(3);

    fire_live_start(&mut game, me);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "支払ってもよい is optional, not absent: the pay/skip gate must be offered"
    );
    game.select_option(1);

    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        1,
        "E E paid → exactly one heart04"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "exactly two of three energy are spent"
    );
}

#[test]
fn exactly_two_energy_pays_both() {
    let (mut game, me) = staged(2);

    fire_live_start(&mut game, me);
    game.select_option(1);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "E E leaves nothing behind when only two were available"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        1,
        "the two-energy cost is exactly enough"
    );
}

#[test]
fn declining_grants_nothing_and_spends_nothing() {
    let (mut game, me) = staged(3);

    fire_live_start(&mut game, me);
    game.select_option(0);

    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        0,
        "支払ってもよい — declining grants no heart"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "declining spends no energy"
    );
}
