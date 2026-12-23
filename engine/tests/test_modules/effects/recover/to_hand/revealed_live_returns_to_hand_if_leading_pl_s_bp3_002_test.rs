//! PL!S-bp3-002-P/R 桜内梨子 (ライブ成功時): 「ライブの合計スコアが相手より高い
//! 場合、このカードを手札に加えてもよい。この能力は、このカードが自分のエール
//! によって公開されている場合のみ発動する。」
//!
//! The card is a LIVE that returns ITSELF from the yell reveal to the hand. Pins
//! both gates: the score comparison (higher than the opponent) and the
//! 「自分のエールによって公開されている場合のみ」 source gate.

use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::{Phase, RevealType};

const LIVE: &str = "PL!S-bp3-002-P";
const OPP_LIVE: &str = "PL!-sd1-020-SD";

/// Returns (game, live, was a prompt offered).
fn run(revealed: bool, my_lead: bool) -> (TestGame, i16, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let opp = game.new_id(OPP_LIVE);
    game.state.player2.live_card_zone.cards.push(opp);
    // Make the score comparison decisive in the requested direction.
    if my_lead {
        game.state.mods.add_score_modifier(live, 30);
    } else {
        game.state.mods.add_score_modifier(opp, 30);
    }
    if revealed {
        game.state.push_revealed_card(
            live,
            None,
            false,
            Some(0),
            RevealType::Yell,
        );
    }
    game.state.current_phase = Phase::LiveVictoryDetermination;
    let mut h = BaseHeart {
        hearts: HeartMap::new(),
    };
    h.hearts.insert(HeartColor::Heart00, 20);
    game.state.player1.stage_hearts = Some(h);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let offered = game.has_pending_choice();
    if offered {
        game.select_indices(&[0]);
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, live, offered)
}

#[test]
fn a_revealed_live_with_a_higher_score_returns_to_hand() {
    let (game, live, offered) = run(true, true);
    assert!(offered, "score higher + revealed -> the optional take is offered");
    assert!(
        game.state.player1.hand.cards.contains(&live),
        "the live itself goes from the reveal to the hand"
    );
    assert!(
        !game.state.revealed_cards.contains(&live),
        "and leaves the revealed zone"
    );
}

#[test]
fn a_lower_score_withholds_the_take() {
    let (game, live, offered) = run(true, false);
    assert!(
        !offered,
        "live total score is NOT higher than the opponent's -> the condition fails"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "nothing taken"
    );
}

#[test]
fn not_revealed_by_own_yell_withholds_the_take() {
    let (game, live, offered) = run(false, true);
    assert!(
        !offered,
        "「自分のエールによって公開されている場合のみ発動する」 - not revealed -> no ability"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "nothing taken"
    );
}
