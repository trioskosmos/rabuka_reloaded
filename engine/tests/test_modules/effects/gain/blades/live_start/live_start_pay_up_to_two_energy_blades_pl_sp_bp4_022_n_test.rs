use crate::helpers::*;
use rabuka_engine::game_state::Phase;

/// PL!SP-bp4-022-N 鬼塚冬毬 ab#0 (ライブ開始時):
/// {{E}}を2つまで支払ってもよい：ライブ終了まで、支払った{{E}}につき、ブレードを得る。
///
/// Structural features: an "up to N" energy cost whose payment count feeds a
/// per-unit payoff. The payment is the any-number energy selection: one energy
/// per answer, re-prompted until the player skips OR the printed cap of 2 is
/// reached. The cap used to be unreachable (the cost gate paid exactly one
/// energy - UP-TO-2-ENERGY-PAYS-ONLY-ONE in docs/FINDINGS.md).
fn setup(energy: usize) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tobimaru = game.id("PL!SP-bp4-022-N");
    game.assert_card_identity(tobimaru, "PL!SP-bp4-022-N");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [-1, tobimaru, -1];
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game, filler);
    game.give_energy(energy);
    (game, tobimaru, live)
}

fn reveal_live_and_reach_live_start(game: &mut TestGame, live: i16) {
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
}

/// Paying one energy gains one blade.
#[test]
fn paying_one_energy_gains_one_blade() {
    let (mut game, tobimaru, live) = setup(20);
    let active_before = game.state.player1.energy_zone.active_count();
    reveal_live_and_reach_live_start(&mut game, live);

    game.assert_pending_choice_type("SelectCard", "energy selection");
    game.select_indices(&[0]); // pay 1
    game.select_indices(&[]); // then stop

    game.assert_blade(tobimaru, 1, "支払ったエネルギー1枚につきブレード1枚");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "exactly one energy was paid"
    );
}

/// 「2つまで」 is a real maximum: the second energy can be paid, granting a
/// second blade, and the prompt then ends on its own at the cap.
#[test]
fn paying_two_energy_gains_two_blades() {
    let (mut game, tobimaru, live) = setup(20);
    let active_before = game.state.player1.energy_zone.active_count();
    reveal_live_and_reach_live_start(&mut game, live);

    game.assert_pending_choice_type("SelectCard", "energy selection");
    game.select_indices(&[0]); // pay 1 - re-prompt
    game.assert_pending_choice_type("SelectCard", "second energy still within the cap");
    game.select_indices(&[0]); // pay 2 - cap reached

    game.assert_blade(tobimaru, 2, "支払ったエネルギー2枚につきブレード2枚");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "exactly two energy cards were paid"
    );
    assert!(
        !game.has_pending_choice(),
        "the cap of 2 ends the payment - no third prompt"
    );
}

/// Declining the optional cost gains nothing and pays nothing.
#[test]
fn declining_the_cost_gains_no_blade() {
    let (mut game, tobimaru, live) = setup(20);
    let active_before = game.state.player1.energy_zone.active_count();
    reveal_live_and_reach_live_start(&mut game, live);

    game.assert_pending_choice_type("SelectCard", "energy selection");
    game.select_indices(&[]); // skip

    game.assert_blade(tobimaru, 0, "no payment, no blade");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "declining pays nothing"
    );
}
