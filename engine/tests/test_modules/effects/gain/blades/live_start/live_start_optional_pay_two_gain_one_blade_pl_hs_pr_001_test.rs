//! `PL!HS-PR-001-PR` 日野下花帆 ab#1 (ライブ開始時):
//!
//!   {{icon_energy.png|E}}{{icon_energy.png|E}}支払ってもよい：
//!   ライブ終了時まで、{{icon_blade.png|ブレード}}を得る。
//!
//! Pinned: paying costs exactly TWO active energy and grants exactly one blade;
//! declining spends nothing and grants nothing.

use crate::helpers::*;

const KAHO: &str = "PL!HS-PR-001-PR";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let kaho = game.id(KAHO);
    game.assert_card_identity(kaho, KAHO);
    fill_decks_default(&mut game);
    game.state.player1.stage.stage = [-1, kaho, -1];
    game.give_energy(5);
    (game, kaho)
}

#[test]
fn kaho_live_start_pays_two_energy_for_one_blade() {
    let (mut game, kaho) = setup();
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, kaho);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional cost is offered as a pay/skip gate: {}",
        game.pending_choice_summary()
    );
    game.select_option(1); // pay
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "the printed cost is exactly two energy"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kaho),
        1,
        "the printed payoff is exactly one blade"
    );
}

#[test]
fn kaho_live_start_declining_the_cost_grants_nothing() {
    let (mut game, kaho) = setup();
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, kaho);
    game.select_option(0); // skip
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "declining spends no energy"
    );
    assert_eq!(game.state.mods.get_blade_modifier(kaho), 0, "no blade");
}
