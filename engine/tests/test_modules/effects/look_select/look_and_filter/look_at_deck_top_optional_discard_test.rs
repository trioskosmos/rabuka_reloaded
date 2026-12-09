/// @covers PL!HS-pb1-027 trigger = ライブ成功時
use crate::helpers::*;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn kaho_inspect_deck_top() -> (TestGame, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    let cards: [i16; 6] = std::array::from_fn(|_| game.id("PL!-sd1-010-SD"));
    let opponent_cards: [i16; 4] = std::array::from_fn(|_| game.id("PL!-sd1-015-SD"));
    game.state.player1.main_deck.cards = cards.to_vec().into();
    game.state.player2.main_deck.cards = opponent_cards.to_vec().into();
    let kaho = game.id("PL!HS-cl1-001-CL");
    game.add_to_hand(kaho);
    game.give_energy(20);
    game.play_to_stage(kaho, rabuka_engine::zones::MemberArea::Center);
    assert!(!game.has_pending_choice());
    for _ in 0..6 {
        game.pass();
        assert!(!game.has_pending_choice());
    }
    let deck = game.state.player1.main_deck.cards.to_vec();
    game.pass();
    game.assert_select_card("looked_at", 1, true);
    assert_eq!(game.state.looked_at_cards.as_slice(), &deck[..1]);
    assert!(game.state.player1.stage.stage.contains(&kaho));
    (game, deck)
}

#[test]
fn looked_at_discard_player_discards() {
    let (mut game, deck) = kaho_inspect_deck_top();
    let hand = game.state.player1.hand.cards.clone();
    let opponent_deck = game.state.player2.main_deck.cards.clone();
    game.select_indices(&[0]);
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.main_deck.cards.as_slice(), &deck[1..]);
    assert_eq!(game.state.player1.waitroom.cards.as_slice(), &deck[..1]);
    assert_eq!(game.state.player1.hand.cards, hand);
    assert_eq!(game.state.player2.main_deck.cards, opponent_deck);
    assert!(game.state.player2.waitroom.cards.is_empty());
}

#[test]
fn looked_at_discard_player_skips() {
    let (mut game, deck) = kaho_inspect_deck_top();
    let hand = game.state.player1.hand.cards.clone();
    let opponent_deck = game.state.player2.main_deck.cards.clone();
    game.select_indices(&[]);
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.main_deck.cards.as_slice(), deck.as_slice());
    assert!(game.state.player1.waitroom.cards.is_empty());
    assert_eq!(game.state.player1.hand.cards, hand);
    assert_eq!(game.state.player2.main_deck.cards, opponent_deck);
    assert!(game.state.player2.waitroom.cards.is_empty());
}

/// Card PL!HS-pb1-027-L (ユメワズライ):
///   ライブ成功時：自分のステージに『スリーズブーケ』のメンバーがいる場合、
///   自分のデッキの上からカードを4枚控え室に置いてもよい。
///
/// Verifies: group_names does NOT leak from condition onto action.
/// The discard has no group filter (deck_top is an independent source).
#[test]
fn live_success_discard_4_from_deck_unconditionally() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let yumewazurai = game.id("PL!HS-pb1-027-L");
    let member = game.id("PL!HS-PR-007-PR");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = member;
    game.state.player1.stage.stage[0] = member;
    game.state.player1.hand.cards.push(yumewazurai);
    game.state.player1.hand.cards.push(filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Follow exactly the awake_test phase pattern
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(yumewazurai);
    advance_to_live_start(&mut game);
    game.pass(); // Performance
    let deck_before = game.state.player1.main_deck.cards.len();
    let wr_before = game.state.player1.waitroom.cards.len();
    game.pass(); // SecondAttackerPerformance → LiveVictoryDetermination
    game.pass(); // LiveVictoryDetermination processing (LiveSuccess fires, choice created)

    // Answer "Yes" to the optional discard before advancing further
    if let Some(rabuka_engine::ability::types::Choice::SelectTarget { ref target, .. }) =
        game.state.get_pending_choice()
    {
        if target == "pay_optional_cost:skip_optional_cost" {
            rabuka_engine::turn::TurnEngine::resume_with_choice(&mut game.state, Some(1), None)
                .expect("accept optional discard");
        }
    }
    game.pass(); // post-LiveVictory

    // Exactly 4 cards discarded from deck top to waitroom
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 4,
        "Deck lost exactly 4 cards (was {}, now {})",
        deck_before,
        game.state.player1.main_deck.cards.len()
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wr_before + 4,
        "Waitroom gained exactly 4 cards (was {}, now {})",
        wr_before,
        game.state.player1.waitroom.cards.len()
    );
}

/// The GATE, which the test above cannot see.
///
/// 「自分のステージに『スリーズブーケ』のメンバーがいる場合」 — the discard is
/// conditional. The test above stages three スリーズブーケ members, so it proves the
/// effect works when the gate is OPEN; it is equally consistent with the gate being
/// ignored entirely (`TEST_INVENTORY.json` scored this ability `has_negative: false`).
///
/// The sharp edge here: `PL!HS-pb1-027-L` (ユメワズライ) is ITSELF a スリーズブーケ
/// card. It sits in the live card zone, not on the stage, so it must not satisfy its
/// own gate. If the engine read the group from any zone the card occupies, or from the
/// live card itself, the discard would fire here and this test would catch it.
#[test]
fn live_success_discard_is_gated_on_a_suiseibouquet_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let yumewazurai = game.id("PL!HS-pb1-027-L");
    // Printemps — deliberately NOT スリーズブーケ.
    let outsider = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Precondition, so a card-data edit cannot turn this into a same-group case.
    game.assert_card_in_group(yumewazurai, "スリーズブーケ", "the live card itself");
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &db,
            outsider,
            Some("スリーズブーケ")
        ),
        "the staged member must NOT be スリーズブーケ, or this test is a tautology"
    );

    game.state.player1.stage.stage[0] = outsider;
    game.state.player1.stage.stage[1] = outsider;
    game.state.player1.stage.stage[2] = outsider;
    game.state.player1.hand.cards.push(yumewazurai);
    game.state.player1.hand.cards.push(filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(yumewazurai);
    advance_to_live_start(&mut game);
    game.pass(); // Performance
    let deck_before = game.state.player1.main_deck.cards.len();
    let wr_before = game.state.player1.waitroom.cards.len();
    game.pass(); // SecondAttackerPerformance → LiveVictoryDetermination
    game.pass(); // LiveVictoryDetermination processing

    // The optional discard must NOT be offered: the gate is closed.
    let offered = matches!(
        game.state.get_pending_choice(),
        Some(rabuka_engine::ability::types::Choice::SelectTarget { target, .. })
            if target == "pay_optional_cost:skip_optional_cost"
    );
    assert!(
        !offered,
        "no スリーズブーケ member is on the stage, so 「…がいる場合」 is false and the \
         optional discard must not be offered"
    );

    game.pass(); // post-LiveVictory

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "the deck must be untouched — the gate never opened"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wr_before,
        "nothing was milled into the waitroom"
    );
}
