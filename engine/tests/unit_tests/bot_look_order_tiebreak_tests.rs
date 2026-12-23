//! Look-and-reorder prompts must not reverse the top of the deck.
//!
//! PL!N-bp1-002-P 中須かすみ ab#0 (登場): 「自分のデッキの上からカードを3枚見る。
//! その中から好きな枚数を好きな順番でデッキの上に置き、残りを控え室に置く。」
//!
//! The prompt is answered ONE CARD AT A TIME and each answer goes on TOP of the
//! deck, so picking in the displayed order reverses the looked group. With no
//! information distinguishing the cards (every option scores the same), v7 used
//! to do exactly that. `pick_best` now prefers the later looked card on exact
//! ties, which stacks the group back into its original order.
//!
//! Ordering the group by the bot's own card value was tried and measured
//! NEUTRAL (92-108 in both arms, 200 paired games, exact McNemar p = 1.000) and
//! was not shipped; preserving the existing order remains the policy.

use crate::helpers::*;
use rabuka_engine::bot::strategy_v7;
use rabuka_engine::game_setup;
use rabuka_engine::zones::MemberArea;

const KASUMI: &str = "PL!N-bp1-002-P";
const FILLER: &str = "PL!-sd1-010-SD";

/// Answer every pending choice with the v7 Main policy, dispatching on the
/// choice kind: the Kasumi reorder raises only `SelectCard` prompts, and any
/// other prompt is a failure, not something to answer blindly.
fn answer_with_v7(game: &mut TestGame, seat: u8) {
    use rabuka_engine::ability::types::Choice;
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 20, "the choice chain must terminate");
        match &choice {
            Choice::SelectCard { .. } => {}
            other => panic!(
                "the Kasumi reorder raises only SelectCard prompts; got {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
        let acts = game_setup::generate_possible_actions(&game.state);
        assert!(!acts.is_empty(), "a pending choice must offer actions");
        let chosen = strategy_v7::choose_action(&game.state, &acts, seat);
        game_setup::execute_action(&mut game.state, &chosen).expect("execute bot action");
        game_setup::settle_single_player_state(&mut game.state);
    }
}

#[test]
fn reorder_prompt_preserves_the_looked_order() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    game.add_to_hand(kasumi);
    game.give_energy(10);

    // Known deck top, three DISTINGUISHABLE cards.
    let a = game.new_id("PL!-sd1-013-SD");
    let b = game.new_id("PL!-sd1-019-SD");
    let c = game.new_id("PL!-sd1-020-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(a); // top
    game.state.player1.main_deck.cards.push(b);
    game.state.player1.main_deck.cards.push(c);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    }

    game.play_to_stage(kasumi, MemberArea::Center);
    assert!(
        game.has_pending_choice(),
        "the debut look-and-reorder must prompt"
    );
    answer_with_v7(&mut game, 0);

    let top3: Vec<i16> = game
        .state
        .player1
        .main_deck
        .cards
        .iter()
        .take(3)
        .copied()
        .collect();
    assert_eq!(
        top3,
        vec![a, b, c],
        "with every option tied, the looked order must be preserved, not reversed"
    );
}
