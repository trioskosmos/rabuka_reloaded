//! PL!S-sd1-002-SD ab#0 (登場, idx 1056):
//!
//! 「手札を1枚控え室に置いてもよい：自分の控え室から『Aqours』のカードを
//!   1枚手札に加える。」
//!
//! The cost and the recovery read different zones, so "a card came back" cannot
//! tell a paid cost from an auto-paid one. The waitroom holds a NON-Aqours live
//! FIRST, then an Aqours member and an Aqours live, so an unfiltered `[0]`
//! answer takes the wrong card and a group-blind filter offers three.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!S-sd1-002-SD";
const AQOURS_MEMBER: &str = "PL!S-sd1-001-SD";
const AQOURS_LIVE: &str = "PL!S-bp2-024-L";
const OTHER_LIVE: &str = "PL!-sd1-019-SD"; // μ's series live
const FILLER: &str = "PL!-sd1-010-SD";

struct Staged {
    game: TestGame,
    other_live: i16,
    aqours_member: i16,
    aqours_live: i16,
    fodder: i16,
}

/// Play the card to the centre. Waitroom order: [non-Aqours live, Aqours
/// member, Aqours live] — only waitroom indices 1 and 2 are legal picks.
fn stage_and_play() -> Staged {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(me);
    game.state.player1.hand.cards.push(fodder);
    let other_live = game.new_id(OTHER_LIVE);
    let aqours_member = game.new_id(AQOURS_MEMBER);
    let aqours_live = game.new_id(AQOURS_LIVE);
    game.assert_card_in_group(aqours_member, "Aqours", "fixture: a legal pick");
    game.assert_card_in_group(aqours_live, "Aqours", "fixture: a legal pick");
    game.state
        .player1
        .waitroom
        .cards
        .extend([other_live, aqours_member, aqours_live]);
    game.give_energy(30);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(me, MemberArea::Center);
    Staged {
        game,
        other_live,
        aqours_member,
        aqours_live,
        fodder,
    }
}

/// Pay the optional cost and assert the recovery prompt is filtered to the
/// two Aqours cards.
fn pay_and_inspect(game: &mut TestGame) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the optional 「手札を1枚控え室に置いてもよい」 is offered first"
    );
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);

    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            filtered_indices,
            ..
        } => {
            assert_eq!(zone, "discard", "the source is the waitroom");
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[1, 2][..]),
                "only waitroom indices 1 and 2 (the Aqours cards) may be offered"
            );
        }
        other => panic!("expected the filtered recovery prompt, got {other:?}"),
    }
}

#[test]
fn paying_the_cost_recovers_only_an_aqours_card() {
    let Staged {
        mut game,
        other_live,
        aqours_member,
        aqours_live,
        fodder,
        ..
    } = stage_and_play();

    pay_and_inspect(&mut game);
    game.select_indices(&[0]);

    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&aqours_member), "the Aqours member reached hand");
    assert!(!hand.contains(&aqours_live), "1枚 — the second Aqours card stays");
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&other_live), "a non-Aqours live is filtered out");
    assert!(wr.contains(&aqours_live), "only one card was recovered");
    assert!(wr.contains(&fodder), "the discarded hand card is in the waitroom");
    assert!(!wr.contains(&aqours_member), "the recovered card left the waitroom");
}

/// The ANSWER decides, not the waitroom order: taking the second candidate
/// recovers the Aqours LIVE while the member stays put.
#[test]
fn the_answer_not_the_waitroom_order_decides() {
    let Staged {
        mut game,
        aqours_member,
        aqours_live,
        ..
    } = stage_and_play();

    pay_and_inspect(&mut game);
    game.select_indices(&[1]);

    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&aqours_live), "the Aqours live reached hand");
    assert!(!hand.contains(&aqours_member), "the member was not taken");
    assert!(game.state.player1.waitroom.cards.contains(&aqours_member));
}

#[test]
fn declining_the_cost_recovers_nothing() {
    let Staged {
        mut game,
        aqours_member,
        aqours_live,
        fodder,
        ..
    } = stage_and_play();

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard")
    );
    game.select_indices(&[]); // decline
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&aqours_member)
            && game.state.player1.waitroom.cards.contains(&aqours_live),
        "declined cost → nothing is recovered"
    );
    assert!(
        game.state.player1.hand.cards.contains(&fodder),
        "declined cost → the hand card is untouched"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&aqours_member)
            && !game.state.player1.hand.cards.contains(&aqours_live),
        "nothing reached hand"
    );
}
