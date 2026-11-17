use crate::helpers::*;

fn heart_mods(game: &TestGame, card: i16) -> [i16; 6] {
    use rabuka_engine::card::HeartColor;
    [
        game.state.mods.get_heart_modifier(card, HeartColor::Heart01),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart02),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart03),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart04),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart05),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart06),
    ]
}

/// 桜坂しずく `PL!N-bp1-003-R＋`, live-start ability: `{{E}}支払ってもよい：
/// 好きなハートの色を1つ指定する。ライブ終了時まで、そのハートを1つ得る。`
/// The cost is ONE active energy card, not the debut's hand discard.
fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let shizuku = game.id("PL!N-bp1-003-R＋");
    let filler = game.id("PL!-sd1-010-SD");
    let live_card = game.id("PL!-sd1-020-SD");

    game.state.player1.stage.stage = [-1, shizuku, -1];
    game.state.player1.hand.cards.push(live_card);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(20);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live_card);
    game.pass();
    game.pass();
    (game, shizuku)
}

fn assert_optional_gate(game: &TestGame) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the printed {{E}}支払ってもよい must ask Skip/Pay"
    );
}

/// Paying the energy buys the chosen heart: the energy zone really shrinks by
/// exactly one, and no other colour is granted.
#[test]
fn live_start_paying_one_energy_gains_chosen_heart04() {
    let (mut game, shizuku) = setup();
    let energy_before = game.state.player1.energy_zone.active_count();
    assert!(energy_before >= 1, "precondition: an energy card is available");

    assert_optional_gate(&game);
    game.select_option(1);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "the colour choice follows only the paid branch"
    );
    // SelectHeartColor options are [heart01..heart06], 0-indexed.
    game.select_option(3); // heart04
    game.drain_auto_ability_choices();
    assert!(!game.has_pending_choice());

    let after = heart_mods(&game, shizuku);
    assert_eq!(after[3], 1, "heart04 should have +1 modifier");
    assert_eq!(
        [after[0], after[1], after[2], after[4], after[5]],
        [0, 0, 0, 0, 0],
        "only the chosen colour is granted"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before - 1,
        "{{E}}支払ってもよい — paying the cost removes exactly one active energy"
    );
}

/// 「してもよい」 really is optional: declining spends nothing and grants no
/// heart. The old file only paid, so a build that made the cost mandatory was
/// indistinguishable from the correct one.
#[test]
fn live_start_declining_the_energy_cost_spends_nothing_and_grants_no_heart() {
    let (mut game, shizuku) = setup();
    let energy_before = game.state.player1.energy_zone.active_count();

    assert_optional_gate(&game);
    game.select_option(0); // Skip
    game.drain_auto_ability_choices();

    assert!(
        !game.has_pending_choice(),
        "declining the cost also skips the colour choice"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "declining the optional cost leaves every energy card active"
    );
    assert_eq!(
        heart_mods(&game, shizuku),
        [0; 6],
        "no heart is granted without paying"
    );
}
