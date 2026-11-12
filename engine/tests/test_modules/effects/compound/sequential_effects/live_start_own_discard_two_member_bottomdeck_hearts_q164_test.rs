/// Q164: 天王寺璃奈 (PL!N-bp3-009-R＋) — LiveStart: put 2 member cards from
/// YOUR discard to the deck bottom. Only your own discard qualifies.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

fn advance_to_live_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

#[test]
fn live_start_bottomdeck_two_members_q164_uses_own_discard_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rina = game.id("PL!N-bp3-009-R＋");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("LL-bp5-001-L");

    fill_decks(&mut game, filler);

    // Two member cards in OUR discard.
    let member_a = game.id("PL!-sd1-002-SD");
    let member_b = game.id("PL!-sd1-005-SD");
    game.state.player1.waitroom.cards.push(member_a);
    game.state.player1.waitroom.cards.push(member_b);

    // A DISTINCT copy in the opponent discard must stay untouched.
    let opp_copy = game.new_id("PL!-sd1-002-SD");
    game.state.player2.waitroom.cards.push(opp_copy);

    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [rina, filler, filler_copy2];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // 「…置いてもよい」 is an OFFER, not a forced payment. Answer every prompt
    // this ability can raise explicitly: the pay/skip gate, one selection per
    // cost member, and the 「好きな順番で」 placement order. An unexpected prompt
    // panics with the live choice instead of being drained by a catch-all —
    // the old loop's `_ => select_indices(&[0])` could answer a prompt that
    // never belonged to this ability and still leave the test green.
    let mut answered = 0usize;
    let mut saw_gate = false;
    let mut saw_order = false;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        answered += 1;
        assert!(
            answered <= 20,
            "runaway prompts while paying Q164's optional cost: {}",
            game.pending_choice_summary()
        );
        match choice {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectTarget { ref target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                saw_gate = true;
                game.select_choice_option(1); // pay
            }
            Choice::SelectTarget { ref target, .. } if target == "order" => {
                saw_order = true;
                game.select_indices(&[0, 1]);
            }
            // With more eligible cards than the cost asks for the engine offers
            // the choice; with exactly two it takes both (SELECTION_RESULT
            // Exact([0, 1])) and asks only for the placement order.
            Choice::SelectCard { ref zone, .. } if zone == "discard" || zone == "waitroom" => {
                game.select_indices(&[0]);
            }
            other => panic!(
                "unexpected prompt while paying Q164's optional cost: {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(
        saw_gate,
        "Q164: 「…置いてもよい」 must ASK before taking either member"
    );
    assert!(
        saw_order,
        "Q164: 「好きな順番で」 must ask for the deck-bottom placement order"
    );

    let deck = &game.state.player1.main_deck.cards;
    let n = deck.len();
    assert!(
        n >= 2 && deck[n - 2..].contains(&member_a) && deck[n - 2..].contains(&member_b),
        "Q164: BOTH own-discard members moved to the DECK BOTTOM, tail={:?}",
        &deck[n.saturating_sub(2)..]
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&opp_copy),
        "Q164: the OPPONENT's identical-card copy stays in THEIR discard"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "own discard emptied by the move"
    );
}