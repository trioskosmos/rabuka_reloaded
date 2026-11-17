use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!N-sd1-010-SD";

fn hearts(game: &TestGame, card: i16) -> [i16; 6] {
    [
        game.state.mods.get_heart_modifier(card, HeartColor::Heart01),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart02),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart03),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart04),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart05),
        game.state.mods.get_heart_modifier(card, HeartColor::Heart06),
    ]
}

fn setup() -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!N-bp7-012-R");
    // The printed cost is a 虹ヶ咲 member becoming waited, NOT energy.
    let payer = game.new_id(FILLER);
    game.assert_card_in_group(payer, "虹ヶ咲", "the wait-cost fixture");
    game.state.player1.stage.stage = [payer, me, -1];
    game.give_energy(3);
    (game, me, payer)
}

/// 「『虹ヶ咲』のメンバー1人をウェイトにしてもよい」 — the Yes answer must
/// actually wait the chosen member, spend no energy, and grant the chosen heart.
#[test]
fn pl_n_bp7_012_r_wait_cost_waits_a_nijigaku_member_then_grants_heart01() {
    let (mut game, me, payer) = setup();
    let energy_before = game.state.player1.energy_zone.active_count();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the optional wait must ask Yes/No rather than silently taking a member"
    );
    game.select_option(1);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "accepting the wait must ask WHICH 虹ヶ咲 member pays"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(payer).as_deref(),
        Some("wait"),
        "「メンバー1人をウェイトにする」 — the cost is paid by waiting that member"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "this card prints a wait cost, not an energy cost"
    );

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "only after the cost is paid does the heart-colour choice appear"
    );
    game.select_choice_option(0);
    game.drain_auto_ability_choices();
    assert!(
        !game.has_pending_choice(),
        "the ability must finish once both choices are answered"
    );

    let granted = hearts(&game, me);
    assert_eq!(granted[0], 1, "the first offered colour gains one heart");
    assert_eq!(
        [granted[1], granted[2], granted[3], granted[4], granted[5]],
        [0, 0, 0, 0, 0],
        "only the chosen colour is granted"
    );
}

/// 「してもよい」 has a No branch. The old file only ever paid, so a build
/// that granted the heart without waiting anybody was fully green.
#[test]
fn pl_n_bp7_012_r_declining_the_wait_grants_no_heart_and_waits_nobody() {
    let (mut game, me, payer) = setup();
    let energy_before = game.state.player1.energy_zone.active_count();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectTarget"));
    game.select_option(0); // decline
    game.drain_auto_ability_choices();

    assert!(
        !game.has_pending_choice(),
        "declining the cost must also skip the colour choice and finish"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(payer).as_deref(),
        Some("wait"),
        "nobody is waited when the optional cost is declined"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "no energy is spent either way on this card"
    );
    assert_eq!(hearts(&game, me), [0; 6], "no colour is granted on the No branch");
}
