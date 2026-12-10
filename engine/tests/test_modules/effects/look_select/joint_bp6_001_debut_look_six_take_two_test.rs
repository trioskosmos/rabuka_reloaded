//! 南ことり＆黒澤ダイヤ＆徒町小鈴 `LL-bp6-001-R＋` ab#0 (登場, idx 674):
//! 「自分のデッキの上からカードを6枚見る。その中からカードを2枚手札に加え、
//! 残りを控え室に置く。」
//!
//! Driven by a real `play_to_stage` debut (cycle 85). The card's other
//! abilities (LiveStart/LiveSuccess arms pinned in
//! `joint_card_live_start_test.rs`) are not exercised here. Deck draws
//! from the FRONT (`MainDeck::draw()` remove(0)), so candidates go on
//! with `put_on_deck_top` in reverse order.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const JOINT: &str = "LL-bp6-001-R\u{ff0b}"; // cost 20
const FILLER: &str = "PL!-sd1-010-SD";

/// Card ids currently offered by the pending SelectCard, in menu order.
fn offered_ids(game: &TestGame) -> Vec<i16> {
    let json = game
        .state
        .get_pending_choice_json()
        .expect("a pending choice with a selection_cards array");
    json["selection_cards"]
        .as_array()
        .expect("selection_cards must be an array")
        .iter()
        .filter_map(|c| c.get("id").and_then(|v| v.as_i64()).map(|v| v as i16))
        .collect()
}

/// Stage the joint card in hand over a deck whose top is `top` (front
/// first), debut her for real, and stop with the look prompt open.
fn debut_with_top(game: &mut TestGame, top: &[i16]) {
    fill_decks_default(game);
    for &id in top.iter().rev() {
        put_on_deck_top(game, 0, id);
    }
    let joint = game.id(JOINT);
    game.assert_card_identity(joint, JOINT);
    assert_eq!(
        game.db.get_card(joint).and_then(|c| c.cost),
        Some(20),
        "fixture: joint card printed cost 20"
    );
    game.add_to_hand(joint);
    game.give_energy(30);

    game.play_to_stage(joint, MemberArea::Center);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        joint,
        "precondition: the joint card really debuted at Center"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the debut look must open a SelectCard prompt. state: {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        offered_ids(game),
        top.to_vec(),
        "all looked-at cards are offered, top-to-bottom"
    );
}

#[test]
fn joint_debut_looks_six_takes_chosen_two_rests_to_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let candidates: Vec<i16> = (0..6).map(|_| game.new_id(FILLER)).collect();
    debut_with_top(&mut game, &candidates);

    // Take the 2nd and 5th looked-at cards (positions 1 and 4).
    let offered = offered_ids(&game);
    let picks: Vec<usize> = [candidates[1], candidates[4]]
        .iter()
        .map(|want| {
            offered
                .iter()
                .position(|&id| id == *want)
                .expect("chosen card must be among those offered")
        })
        .collect();
    game.select_indices(&picks);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&candidates[1]),
        "chosen card 2 reaches hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&candidates[4]),
        "chosen card 5 reaches hand"
    );
    for &rest in [&candidates[0], &candidates[2], &candidates[3], &candidates[5]] {
        assert!(
            game.state.player1.waitroom.cards.contains(&rest),
            "unpicked looked-at cards go to the waitroom"
        );
        assert!(
            !game.state.player1.hand.cards.contains(&rest),
            "unpicked cards must not reach hand"
        );
    }
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        40,
        "40 seeded + 6 inserted on top, minus the 6 looked-at cards = 40"
    );
}

#[test]
fn joint_debut_with_short_deck_looks_at_what_remains() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let short: Vec<i16> = (0..3).map(|_| game.new_id(FILLER)).collect();
    game.state.player1.main_deck.cards.clear();
    for &id in short.iter().rev() {
        put_on_deck_top(&mut game, 0, id);
    }
    let joint = game.id(JOINT);
    game.add_to_hand(joint);
    game.give_energy(30);
    game.play_to_stage(joint, MemberArea::Center);
    game.drain_auto_ability_choices();

    assert_eq!(
        offered_ids(&game),
        short,
        "short deck: only the three remaining cards are looked at"
    );

    let offered = offered_ids(&game);
    let picks: Vec<usize> = [short[0], short[2]]
        .iter()
        .map(|want| {
            offered
                .iter()
                .position(|&id| id == *want)
                .expect("chosen card must be among those offered")
        })
        .collect();
    game.select_indices(&picks);
    game.drain_choices_strict(&[], &[]);

    assert!(game.state.player1.hand.cards.contains(&short[0]));
    assert!(game.state.player1.hand.cards.contains(&short[2]));
    assert!(
        game.state.player1.waitroom.cards.contains(&short[1]),
        "the one unpicked card goes to the waitroom"
    );
    assert!(
        game.state.player1.main_deck.cards.is_empty(),
        "short deck exhausted by the look"
    );
}
