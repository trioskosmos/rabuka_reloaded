//! 南 ことり `PL!-sd1-003-SD` ab#1 (ライブ開始時, idx 788):
//! optional discard 1 from hand; choose 1 of heart01/03/06; until live end,
//! gain 1 of the chosen heart.
//!
//! The card is a ubiquitous fixture elsewhere in the suite, so every mention
//! of it is an incidental staging. This file drives her OWN live-start ability
//! through the real window: the optional cost prompt is answered, the colour
//! choice asserts the exact printed palette, and the granted heart is read
//! per colour so a wrong option mapping cannot pass.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const KOTORI: &str = "PL!-sd1-003-SD";
const FILLER: &str = "PL!-sd1-010-SD";
const LIVE: &str = "PL!-bp4-026-L"; // score 1, no abilities

const PALETTE: [HeartColor; 3] = [
    HeartColor::Heart01,
    HeartColor::Heart03,
    HeartColor::Heart06,
];

/// Stage ことり, walk to the performance window where ライブ開始時 is scanned,
/// and return her id. The fodder added to hand is the only hand card left by
/// then (the live moves to the live zone via `set_live_card`).
fn setup_walk(game: &mut TestGame) -> i16 {
    fill_decks_default(game);
    let me = game.id(KOTORI);
    game.assert_card_identity(me, KOTORI);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.id(FILLER));
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    me
}

/// Drive the live-start chain. `pick` = Some(colour) pays the optional discard
/// and chooses that colour; None declines the cost. Returns the colour-prompt
/// options when the prompt was reached.
fn drive(game: &mut TestGame, pick: Option<HeartColor>) -> Option<Vec<String>> {
    let mut saw_cost = false;
    let mut colour_options = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 10, "Kotori LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(allow_skip, "「手札を1枚控え室に置いてもよい」 is optional");
                saw_cost = true;
                if pick.is_some() {
                    game.select_indices(&[0]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectHeartColor {
                options, count, ..
            } => {
                assert_eq!(count, 1, "「1つを選ぶ」 picks exactly one");
                assert_eq!(
                    options,
                    vec![
                        "heart01".to_string(),
                        "heart03".to_string(),
                        "heart06".to_string()
                    ],
                    "the printed palette is heart01 / heart03 / heart06"
                );
                let want = pick.expect("declining the cost must skip the colour choice");
                let idx = PALETTE.iter().position(|c| *c == want).unwrap();
                colour_options = Some(options);
                game.select_option(idx as i16);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Kotori LiveStart chain: {other:?}"),
        }
    }
    assert!(
        saw_cost,
        "the optional hand-discard must be offered before anything else"
    );
    colour_options
}

/// Each of the three printed colours is granted exactly, with the other two
/// left at zero - an off-by-one option mapping would swap two of them.
#[test]
fn kotori_live_start_grants_exactly_the_chosen_heart() {
    for chosen in PALETTE {
        let mut game = TestGame::new(load_real_database());
        let me = setup_walk(&mut game);
        let wait_before = game.state.player1.waitroom.cards.len();
        // The walk's Draw phase leaves extra cards in hand, so pin the delta
        // and the identity of the card the cost prompt consumed.
        let hand_before = game.state.player1.hand.cards.len();
        let discarded = game.state.player1.hand.cards[0];

        let options = drive(&mut game, Some(chosen)).expect("colour choice must be offered");
        assert_eq!(options.len(), 3);

        assert_eq!(
            game.state.player1.hand.cards.len(),
            hand_before - 1,
            "exactly one hand card paid the cost"
        );
        assert_eq!(
            game.state.player1.waitroom.cards.len(),
            wait_before + 1,
            "the discarded card reached the waitroom"
        );
        assert!(
            game.state.player1.waitroom.cards.contains(&discarded),
            "the card offered to the cost prompt is the one that moved"
        );
        for colour in PALETTE {
            assert_eq!(
                game.state.mods.get_heart_modifier(me, colour),
                if colour == chosen { 1 } else { 0 },
                "chose {chosen:?}: {colour:?} must be {}",
                if colour == chosen { 1 } else { 0 }
            );
        }
    }
}

/// Declining the optional discard ends the ability: no colour prompt, no
/// heart, the fodder stays in hand.
#[test]
fn kotori_live_start_declining_the_discard_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let me = setup_walk(&mut game);
    let hand_before = game.state.player1.hand.cards.len();

    let options = drive(&mut game, None);
    assert!(
        options.is_none(),
        "a declined cost must not reach the colour choice, got {options:?}"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declining keeps every hand card"
    );
    for colour in PALETTE {
        assert_eq!(
            game.state.mods.get_heart_modifier(me, colour),
            0,
            "declined cost: nobody gains {colour:?}"
        );
    }
}
