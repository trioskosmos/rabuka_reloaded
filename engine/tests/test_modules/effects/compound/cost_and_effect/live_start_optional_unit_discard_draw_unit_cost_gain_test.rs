use crate::helpers::*;

fn advance_to_live_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn finish_live_setup(game: &mut TestGame) {
    game.pass();
    game.pass();
}

#[test]
fn optional_unit_discard_draw_cost_gain_live_start_modify_cost_pick_applies_to_chosen_member_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sayaka = game.id("PL!HS-bp6-010-R"); // 村野さやか, activating card, unit=DOLLCHESTRA
    let doll = game.id("PL!HS-PR-008-PR"); // 徒町小鈴, unit=DOLLCHESTRA
    let non_doll = game.id("PL!HS-bp1-012-PR"); // 乙宗梢, unit=スリーズブーケ (not DOLLCHESTRA)
    let live = game.id("PL!-sd1-020-SD"); // live card
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [doll, sayaka, non_doll];
    // Hand: 1 DOLLCHESTRA card for cost + live card
    let cost_card = game.new_id("PL!HS-bp1-013-N"); // DOLLCHESTRA card
    game.add_to_hand(cost_card);
    game.add_to_hand(live);

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    // Pay optional cost: discard 1 DOLLCHESTRA card
    assert!(game.has_pending_choice(), "Should prompt for optional cost");
    game.select_indices(&[0]);

    // 「…メンバー1人のコストを＋５する」 names ONE chosen member: a pick prompt
    // must follow, offering exactly the two DOLLCHESTRA members on stage.
    assert!(
        game.has_pending_choice(),
        "Should prompt to choose 1 DOLLCHESTRA member"
    );
    game.select_indices(&[0]); // choose 徒町小鈴 (doll)

    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_cost_modifier(doll),
        5,
        "chosen DOLLCHESTRA member should get +5 cost"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(sayaka),
        0,
        "the other DOLLCHESTRA member must NOT also get +5"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(non_doll),
        0,
        "non-DOLLCHESTRA member should get 0 cost"
    );
}

#[test]
fn optional_unit_discard_draw_cost_gain_live_start_pick_can_choose_activating_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sayaka = game.id("PL!HS-bp6-010-R");
    let doll = game.id("PL!HS-PR-008-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [doll, sayaka, -1];
    let cost_card = game.new_id("PL!HS-bp1-013-N");
    game.add_to_hand(cost_card);
    game.add_to_hand(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice(), "Should prompt for optional cost");
    game.select_indices(&[0]);
    assert!(game.has_pending_choice(), "Should prompt to choose a member");
    game.select_indices(&[1]); // choose 村野さやか, the activating card
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_cost_modifier(sayaka),
        5,
        "activating card chosen by the pick should get +5"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(doll),
        0,
        "the unchosen DOLLCHESTRA member should get 0"
    );
}

#[test]
fn optional_unit_discard_draw_cost_gain_skip_cost_no_cost_modifier() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sayaka = game.id("PL!HS-bp6-010-R");
    let doll = game.id("PL!HS-PR-008-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [doll, sayaka, -1];
    let cost_card = game.new_id("PL!HS-bp1-013-N");
    game.add_to_hand(cost_card);
    game.add_to_hand(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Arrive at the ライブ開始時 window BY NAME and leave its prompt standing,
    // so the optional cost prompt below is the one the phase raised.
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    assert!(game.has_pending_choice(), "optional cost prompt expected");
    // Skip the cost (empty selection)
    game.select_indices(&[]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    // No draw, no cost mod when cost skipped
    assert_eq!(game.state.mods.get_cost_modifier(doll), 0, "skipped cost should give 0");
    assert_eq!(game.state.mods.get_cost_modifier(sayaka), 0, "skipped cost should give 0");
}
