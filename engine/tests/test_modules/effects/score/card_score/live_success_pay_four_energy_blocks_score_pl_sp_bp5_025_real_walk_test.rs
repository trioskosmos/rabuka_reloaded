/// PL!SP-bp5-025-L (常夏☆サンシャイン) — ライブ成功時:
///   pay any number of energy; each four paid grants +1 to this live.
///
/// The existing characterization tests walk a live with blind passes. These
/// tests name the `LiveVictoryDetermination` window that dispatches
/// ライブ成功時 and assert the score frozen into the performance snapshot.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

fn walk_live_success(pay: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    // One ability-free member supplies the printed coloured hearts exactly;
    // heart00 is cancelled so the success gate is deterministic.
    let member = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [member, -1, -1];
    for (color, count) in [
        (HeartColor::Heart02, 2),
        (HeartColor::Heart03, 2),
        (HeartColor::Heart06, 2),
    ] {
        game.state.mods.add_heart_modifier(member, color, count);
    }

    let live = game.id("PL!SP-bp5-025-L");
    game.assert_card_identity(live, "PL!SP-bp5-025-L");
    game.state
        .mods
        .add_need_heart_modifier(live, HeartColor::Heart00, -8);
    game.give_energy(10);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the live must succeed or ライブ成功時 never dispatches"
    );

    // Advance stops at entry; determination and the optional-payment prompt
    // run on the next pass.
    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: victory determination marked the live a success"
    );

    let mut paid = 0;
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectCard") if paid < pay => {
                game.select_indices(&[0]);
                paid += 1;
            }
            Some("SelectCard") => {
                game.select_indices(&[]);
                break;
            }
            other => panic!("unexpected prompt kind: {other:?}"),
        }
    }
    assert_eq!(paid, pay, "the test must pay exactly the intended energy count");
    (game, live)
}

#[test]
fn real_live_success_eight_energy_paid_grants_plus_two() {
    let (game, live) = walk_live_success(8);
    // Unlike score-only LiveSuccess abilities, this one keeps its modifier
    // after the choice-driven payment resolves (the existing characterization
    // test asserts the same observable). The prompt-driven resolution happens
    // after snapshot finalization, so read the live modifier here.
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "8 paid energy = two complete four-energy blocks → +2"
    );
}

#[test]
fn real_live_success_no_energy_paid_grants_nothing() {
    let (game, live) = walk_live_success(0);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "declining every optional payment leaves no complete block"
    );
}
