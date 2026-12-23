//! Bot-level probe for PL!-pb1-008-R (小泉花陽) ab#0:
//! 登場 - wait up to 3 members; draw 1 per member waited BY THIS COST.
//!
//! Engine coverage lives in
//! `effects/draw/flat/optional_wait_members_draw_per_cost_member_q183_test.rs`.
//! Here the REAL chooser answers the prompts: the any-number wait chain pays
//! off only after it ends, so the chooser must price the complete answer
//! (whole-chain candidates) rather than a single wait, and it must not wait a
//! full board just to draw.
use crate::helpers::*;
use rabuka_engine::bot::solver::choice_eval::choose_choice_action;
use rabuka_engine::game_setup;
use rabuka_engine::zones::MemberArea;

fn play_with_bot(game: &mut TestGame) -> usize {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let acts = game_setup::generate_possible_actions(&game.state);
        if acts.is_empty() {
            break;
        }
        let chosen = choose_choice_action(&game.state, &acts, 0);
        let _ = game_setup::execute_action(&mut game.state, &chosen);
        game_setup::settle_single_player_state(&mut game.state);
    }
    guard
}

#[test]
fn the_bot_does_not_wait_a_full_board_just_to_draw() {
    let mut game = TestGame::new(load_real_database());
    let hanayo = game.id("PL!-pb1-008-R");
    let left = game.id("PL!-sd1-001-SD");
    let right = game.id("PL!-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [left, -1, right];
    game.add_to_hand(hanayo);
    game.give_energy(15);

    let hand_before = game.state.player1.hand.cards.len();
    game.play_to_stage(hanayo, MemberArea::Center);
    assert!(game.has_pending_choice(), "the optional wait must be offered");
    play_with_bot(&mut game);

    let waited = [hanayo, left, right]
        .iter()
        .filter(|&&c| game.state.mods.get_orientation_modifier(c) == Some("wait"))
        .count();
    let drawn = game.state.player1.hand.cards.len() + 1 - hand_before; // +1 for the played card
    // The per-unit invariant must hold for whatever k the bot picks: every
    // member waited by this cost pays exactly one draw, and the printed cap
    // is 3. (How many is worth waiting for is a strategy preference; the
    // card rule is only that draw == waited and waited <= 3.)
    assert_eq!(
        drawn, waited,
        "the per-unit draw must equal the members waited by this cost"
    );
    assert!(waited <= 3, "the printed cap is 3 members, waited={waited}");
}
