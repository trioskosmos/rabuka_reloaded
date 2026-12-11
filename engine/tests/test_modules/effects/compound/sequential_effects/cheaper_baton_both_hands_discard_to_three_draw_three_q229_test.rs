/// Tests for 東條 希 (PL!-bp5-007-R) — Debut ability via baton touch:
///
/// このメンバーがコストが低いメンバーからバトンタッチして登場した場合、
/// 自分と相手はそれぞれ自身の手札の枚数が3枚になるまで手札を控え室に置き、
/// その後、自分と相手はそれぞれカードを3枚引く。
///
/// Q229: If a player has 3 or fewer cards in hand at debut,
/// do they still draw 3 cards? A: Yes — discard step skipped, draw still happens.
use crate::helpers::*;

fn give_p2_hand(game: &mut TestGame, card_id: i16, count: usize) {
    for _ in 0..count {
        game.state.player2.hand.cards.push(card_id);
    }
}

/// Q229: Baton touch debut fires discard-to-3 then draw-3.
/// P1 has 5 cards (discard 2→3 then draw 3 = 6).
/// P2 has 2 cards (skip discard, draw 3 = 5).
#[test]
fn cheaper_baton_hand_reset_q229_baton_touch_triggers_discard_then_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..5 {
        game.state.player1.hand.cards.push(filler);
    }
    give_p2_hand(&mut game, filler, 2);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[1] = cheap;
    game.give_energy(13);
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    // P1 must discard down to 3 (mandatory SelectCard from hand).
    assert!(
        game.has_pending_choice(),
        "P1 discard-to-3 prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard (discard to 3)"
    );
    game.try_select_indices(&[0, 1]).unwrap();

    assert_eq!(
        game.state.player1.hand.cards.len(),
        6,
        "P1: 6 cards after discard 2 + draw 3"
    );
    assert_eq!(game.state.player2.hand.cards.len(), 5, "P2: 2 + draw 3 = 5");
    assert!(game.state.player1.stage.stage.contains(&nozomi));
}

/// Q229: Both already at 3 hand cards → no discard, both draw 3.
#[test]
fn cheaper_baton_hand_reset_q229_both_at_3_no_discard_draw_3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..3 {
        game.state.player1.hand.cards.push(filler);
    }
    give_p2_hand(&mut game, filler, 3);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[1] = cheap;
    game.give_energy(13);
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(game.state.player1.hand.cards.len(), 6, "P1: 4-1+3 = 6");
    assert_eq!(game.state.player2.hand.cards.len(), 6, "P2: 3+3 = 6");
}

#[test]
fn cheaper_baton_hand_reset_q229_both_at_3_all_rarities() {
    for suffix in ["AR", "P", "R"] {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let card_no = format!("PL!-bp5-007-{suffix}");
        let nozomi = game.id(&card_no);
        let cheap = game.id("PL!SP-sd1-019-SD");
        let filler = game.id("PL!-sd1-010-SD");

        game.state.player1.hand.cards.push(nozomi);
        for _ in 0..3 {
            game.state.player1.hand.cards.push(filler);
        }
        give_p2_hand(&mut game, filler, 3);
        for _ in 0..10 {
            game.state.player1.main_deck.cards.push(filler);
            game.state.player2.main_deck.cards.push(filler);
        }

        game.state.player1.stage.stage[1] = cheap;
        game.give_energy(13);
        game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

        assert_eq!(game.state.player1.hand.cards.len(), 6, "{card_no}: P1 draw");
        assert_eq!(game.state.player2.hand.cards.len(), 6, "{card_no}: P2 draw");
    }
}

/// Equal-cost baton touch: replacing a card with the SAME cost.
/// The condition has operator: "<" (replaced cost < new card cost).
/// Equal cost should NOT satisfy "<" → ability does NOT fire.
#[test]
fn cheaper_baton_hand_reset_edge_equal_cost_baton_touch_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    // 東條希 costs 13. Use a cost-13 card on stage (any cost-13 member).
    let same_cost = game.id("PL!SP-sd1-009-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..3 {
        game.state.player1.hand.cards.push(filler);
    }
    game.give_energy(13);

    // Stage has a cost-13 card at Center
    game.state.player1.stage.stage[1] = same_cost;
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    // Baton touch occurs (equal cost → cost_paid = 13-13 = 0)
    // But the ability's operator is "<" (replaced < new)
    // 13 < 13 is false → condition should fail → no draw
    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "4 hand -1 played = 3, equal-cost baton touch should not trigger ability"
    );
}

/// Higher-cost baton touch: replacing a MORE EXPENSIVE member
/// (cost 15 > Nozomi's 13) also fails the "<" comparison — no reset.
#[test]
fn cheaper_baton_hand_reset_edge_higher_cost_baton_touch_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    game.assert_card_identity(nozomi, "PL!-bp5-007-R");
    assert_eq!(
        game.db.get_card(nozomi).and_then(|c| c.cost),
        Some(13),
        "fixture: Nozomi costs 13"
    );
    let pricier = game.id("PL!S-bp5-009-R"); // Ruby, cost 15
    game.assert_card_identity(pricier, "PL!S-bp5-009-R");
    assert_eq!(
        game.db.get_card(pricier).and_then(|c| c.cost),
        Some(15),
        "fixture: replaced member costs 15 > 13"
    );
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..3 {
        game.state.player1.hand.cards.push(filler);
    }
    give_p2_hand(&mut game, filler, 4);
    game.give_energy(13);

    game.state.player1.stage.stage[1] = pricier;
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "4 hand -1 played = 3: higher-cost baton does not trigger the reset (15 < 13 false)"
    );
    assert_eq!(
        game.state.player2.hand.cards.len(),
        4,
        "opponent hand also untouched (no discard-to-3, no draw)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&pricier),
        "the replaced pricier member went to the waitroom via the baton itself"
    );
}

/// Play to empty area (no baton touch) → ability condition fails → no draw.
#[test]
fn cheaper_baton_hand_reset_edge_play_to_empty_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..3 {
        game.state.player1.hand.cards.push(filler);
    }
    game.give_energy(13);

    game.state.player1.stage.stage[1] = -1;
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "4 hand - 1 played = 3, no draw from ability"
    );
}

#[test]
fn cheaper_baton_hand_reset_q229_both_over_3_discard_in_order_then_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id("PL!-bp5-007-R");
    let cheap = game.id("PL!SP-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    assert_eq!(
        game.db.get_card(nozomi).unwrap().card_no.as_ref(),
        "PL!-bp5-007-R"
    );

    game.state.player1.hand.cards.push(nozomi);
    for _ in 0..5 {
        game.state.player1.hand.cards.push(filler);
    }
    give_p2_hand(&mut game, filler, 5);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[1] = cheap;
    game.give_energy(13);
    game.play_to_stage_baton(nozomi, rabuka_engine::zones::MemberArea::Center);

    assert_eq!(game.state.player1.stage.stage[1], nozomi);
    assert_eq!(
        game.db.get_card(nozomi).unwrap().card_no.as_ref(),
        "PL!-bp5-007-R"
    );
    game.assert_select_card("hand", 2, false);
    assert_eq!(
        game.state.get_pending_choice_player_id().as_deref(),
        Some("p1")
    );
    game.try_select_indices(&[0, 1]).unwrap();

    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert_eq!(game.state.player2.hand.cards.len(), 5);

    assert!(game.has_pending_choice());
    game.assert_select_card("hand", 2, false);
    assert_eq!(
        game.state.get_pending_choice_player_id().as_deref(),
        Some("p2")
    );
    game.try_select_indices(&[0, 1]).unwrap();

    assert_eq!(game.state.player1.hand.cards.len(), 6);
    assert_eq!(game.state.player2.hand.cards.len(), 6);
}
