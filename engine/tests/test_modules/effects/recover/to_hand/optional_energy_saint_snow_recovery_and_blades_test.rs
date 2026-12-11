//! 黒澤ルビィ `PL!S-bp5-009-R` ab#0 (登場, idx 238):
//! optional pay E1 → recover 1 『Saint Snow』 card from waitroom;
//! if so, +2 blades until live end. Real debut plays.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

fn setup_ruby_debut(game: &mut TestGame) -> (i16, i16, i16) {
    setup_ruby_debut_with_saint(game, true)
}

fn setup_ruby_debut_with_saint(game: &mut TestGame, with_saint: bool) -> (i16, i16, i16) {
    fill_decks_default(game);
    let ruby = game.id("PL!S-bp5-009-R");
    game.assert_card_identity(ruby, "PL!S-bp5-009-R");
    let saint = game.id("PL!S-pb1-054-SRE"); // 鹿角聖良 unit=SaintSnow
    if with_saint {
        game.state.player1.waitroom.cards.push(saint);
    }
    // Non-SaintSnow decoy always waits alongside: group leg distractor.
    let decoy = game.id("PL!-sd1-020-SD");
    game.state.player1.waitroom.cards.push(decoy);
    game.add_to_hand(ruby);
    // 17 energy: 15 for the debut, 2 left — 1 for the optional payment.
    game.give_energy(17);
    game.play_to_stage(ruby, MemberArea::Center);
    (ruby, saint, decoy)
}

#[test]
fn ruby_s_bp5_009_debut_declined_energy_payment_skips_recovery_and_blades() {
    let mut game = TestGame::new(load_real_database());
    let (ruby, saint, _decoy) = setup_ruby_debut(&mut game);
    let hand_before = game.state.player1.hand.cards.len();

    assert!(game.has_pending_choice(), "optional E payment prompts");
    game.select_option(0); // decline
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declined payment → no SaintSnow fetch"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(ruby),
        0,
        "declined payment → no blades"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&saint),
        "SaintSnow stays in the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "no energy spent on the declined payment (17 - 15 debut = 2)"
    );
}

#[test]
fn ruby_s_bp5_009_debut_paid_energy_recovers_saint_snow_and_grants_two_blades() {
    let mut game = TestGame::new(load_real_database());
    let (ruby, saint, decoy) = setup_ruby_debut(&mut game);
    let hand_before = game.state.player1.hand.cards.len();

    assert!(game.has_pending_choice(), "optional E payment prompts");
    game.select_option(1); // pay
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "SaintSnow moves from waitroom to hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&saint),
        "fetched card left the waitroom"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(ruby),
        2,
        "そうした場合 → 2 blades until live end"
    );
    assert_eq!(game.state.player1.energy_zone.active_count(), 1, "paid 1 E");
    assert!(
        game.state.player1.waitroom.cards.contains(&decoy),
        "the non-SaintSnow decoy was NOT recovered (group leg)"
    );
}

/// Whiff branch (idx 238): pay gate accepted, but NO Saint Snow card
/// waits — the recovery moves nothing and the blade followup must
/// NOT grant (sequential conditional on the move succeeding).
#[test]
fn ruby_s_bp5_009_paid_but_no_saint_snow_no_blades() {
    let mut game = TestGame::new(load_real_database());
    let (ruby, _saint, decoy) = setup_ruby_debut_with_saint(&mut game, false);
    let hand_before = game.state.player1.hand.cards.len();

    assert!(game.has_pending_choice(), "optional E payment prompts");
    game.select_option(1); // pay
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "nothing recovered: no Saint Snow card in the waitroom"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(ruby),
        0,
        "recovery whiffed → the +2 blades followup does not grant"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "the optional E1 was still paid (17 - 15 debut - 1 payment)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&decoy),
        "the non-SaintSnow decoy was not recovered"
    );
}
