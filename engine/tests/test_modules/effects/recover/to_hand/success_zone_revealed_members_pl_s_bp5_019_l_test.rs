use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!N-sd1-010-SD";

#[test]
fn pl_s_bp5_019_l_two_own_success_cards_retrieve_two_revealed_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let live = game.id("PL!S-bp5-019-L");
    game.add_to_hand(live);
    game.set_live_card(live);
    for no in ["PL!-sd1-019-SD", "PL!HS-bp2-020-L"] {
        let s = game.new_id(no);
        game.state.player1.success_live_card_zone.cards.push(s);
    }
    let m1 = game.new_id("PL!N-sd1-006-P");
    let m2 = game.new_id("PL!N-bp1-009-R");
    game.state.clear_revealed_cards();
    game.state.push_revealed_card(m1, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(m2, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        game.has_pending_choice(),
        "up-to-2 member selection prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard (revealed_cards, count=2)"
    );
    game.select_indices(&[0, 1]);
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        game.assert_choice_kind(&["SelectCard"]);
        guard += 1;
        game.select_indices(&[0]);
    }
    assert!(
        game.state.player1.hand.cards.contains(&m1) && game.state.player1.hand.cards.contains(&m2),
        "gate met -> up to 2 members retrieved to hand"
    );
}

#[test]
fn p2_success_zone_gate_allows_partial_own_revealed_member_retrieval() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let live = game.id("PL!S-bp5-019-L");
    game.add_to_hand(live);
    game.set_live_card(live);

    game.state.player2.success_live_card_zone.cards.push(game.new_id("PL!-sd1-019-SD"));
    game.state.player2.success_live_card_zone.cards.push(game.new_id("PL!HS-bp2-020-L"));
    let member_a = game.new_id("PL!N-sd1-006-P");
    let member_b = game.new_id("PL!N-bp1-009-R");
    let non_member = game.new_id("PL!-sd1-019-SD");
    for cid in [member_a, non_member, member_b] {
        // A reveal does not move the card: keep it in a real zone (yell
        // resolution) so the engine's candidate filter can offer it.
        game.state.resolution_zone.cards.push(cid);
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(game.has_pending_choice());
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    let filtered = match game.state.get_pending_choice() {
        Some(rabuka_engine::ability::types::Choice::SelectCard {
            filtered_indices: Some(indices),
            ..
        }) => indices.clone(),
        _ => panic!("expected filtered SelectCard choice"),
    };
    assert_eq!(filtered, vec![0, 2]);
    game.select_indices(&[0]);

    assert!(game.state.player1.hand.cards.contains(&member_a));
    assert!(!game.state.player1.hand.cards.contains(&member_b));
    assert!(game.state.revealed_cards.contains(&member_b));
    assert!(game.state.revealed_cards.contains(&non_member));
    assert_eq!(game.state.player2.success_live_card_zone.cards.len(), 2);
}

#[test]
fn pl_s_bp5_019_l_zero_or_one_success_card_does_not_retrieve() {
    for success_count in 0..=1 {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let filler = game.new_id(FILLER);
        let live = game.id("PL!S-bp5-019-L");
        let member = game.new_id("PL!N-sd1-006-P");
        fill_decks(&mut game, filler);
        game.add_to_hand(live);
        game.set_live_card(live);
        for _ in 0..success_count {
            game.state
                .player1
                .success_live_card_zone
                .cards
                .push(game.new_id("PL!-sd1-019-SD"));
        }
        game.state.resolution_zone.cards.push(member);
        game.state.push_revealed_card(member, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);

        fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");

        assert!(!game.has_pending_choice(), "success_count={success_count}");
        assert!(!game.state.player1.hand.cards.contains(&member));
        assert!(game.state.revealed_cards.contains(&member));
    }
}
