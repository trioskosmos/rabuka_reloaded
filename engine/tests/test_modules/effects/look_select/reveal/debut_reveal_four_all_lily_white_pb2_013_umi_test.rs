//! PL!-pb2-013 園田海未 ab#0 (登場) — reveal four from deck top; if all four
//! are 『lily white』, take one lily-white live to hand and sweep the rest
//! to the waitroom.
//!
//! Driven by a real `play_to_stage` debut. The card previously appeared in the
//! corpus only as a fixture for a different ability, so the reveal-all gate and
//! the surviving-card movement were never exercised.
//!
//! @covers PL!-pb2-013 trigger = 登場
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const UMI: &str = "PL!-pb2-013-R"; // 園田海未, lily white, cost 2
const FILLER: &str = "PL!-sd1-010-SD"; // 高坂穂乃果 — μ's Printemps
const LW_LIVE_A: &str = "PL!-pb1-029-L";
const LW_LIVE_B: &str = "PL!-bp4-025-L";
const LW_MEMBER: &str = "PL!-pb2-034-N"; // 東條 希, lily white

/// Debut Umi with exactly `top` waiting on the deck (first entry is the top card).
fn debut_with_top(top: &[&str]) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    let umi = game.id(UMI);
    game.assert_card_identity(umi, UMI);
    game.assert_card_in_group(umi, "lily white", "the acting member");
    game.state.player1.hand.cards.push(umi);
    game.give_energy(10);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for &card in top.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, game.new_id(card));
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(umi, MemberArea::Center);
    (game, umi)
}

fn hand_has(game: &TestGame, card: &str) -> bool {
    game.state.player1.hand.cards.iter().any(|&id| {
        game.db
            .get_card(id)
            .is_some_and(|c| c.card_no == card)
    })
}

#[test]
fn four_lily_white_revealed_takes_one_live_and_sweeps_the_rest() {
    let (mut game, _) = debut_with_top(&[LW_LIVE_A, LW_LIVE_B, LW_MEMBER, LW_LIVE_A]);

    assert!(
        game.has_pending_choice(),
        "the all-lily-white gate must offer a lily-white live selection: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);

    game.drain_choices_strict(&["SelectCard"], &[0]);
    assert!(
        hand_has(&game, LW_LIVE_A) || hand_has(&game, LW_LIVE_B),
        "one of the revealed lily-white lives reaches hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.is_empty(),
        "the unrevealed remainder is swept to the waitroom"
    );
    assert!(!game.has_pending_choice(), "the chain fully resolves");
}

#[test]
fn a_non_lily_white_card_in_the_four_gates_off_the_take() {
    let (mut game, _) = debut_with_top(&[LW_LIVE_A, FILLER, LW_LIVE_B, LW_MEMBER]);

    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);
    assert!(
        !hand_has(&game, LW_LIVE_A) && !hand_has(&game, LW_LIVE_B),
        "「それらがすべて『lily white』」 is false: neither live may be taken"
    );
    assert!(!game.has_pending_choice(), "no prompt is left parked mid-ability");
}
