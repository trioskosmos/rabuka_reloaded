use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

fn setup(live_count: usize) -> (TestGame, i16, [i16; 2], i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let ginko = game.id("PL!HS-pb1-020-N");
    assert_eq!(game.db.get_card(ginko).unwrap().card_no, "PL!HS-pb1-020-N");
    let cost = [game.new_id("PL!-sd1-010-SD"), game.new_id("PL!-sd1-010-SD")];
    let member = game.id("PL!HS-sd1-001-SD");
    let wrong_member = game.id("PL!HS-sd1-002-SD");
    let live = game.id("PL!HS-pb1-026-L");
    let other_live = game.id("PL!-sd1-019-SD");
    game.state.player1.stage.stage[1] = ginko;
    game.state.player1.hand.cards.extend(cost);
    game.state.player1.waitroom.cards.extend([wrong_member, member]);
    if live_count > 0 {
        game.state.player1.waitroom.cards.push(live);
    }
    for _ in 1..live_count {
        let copy = game.new_id("PL!-sd1-019-SD");
        game.state.player1.waitroom.cards.push(copy);
    }
    fill_decks(&mut game, other_live);
    (game, ginko, cost, member, wrong_member, live)
}

#[test]
fn ginko_three_lives_pay_two_recovers_only_cerise_member_and_hasunosora_live() {
    let (mut game, ginko, cost, member, wrong_member, live) = setup(3);
    fire_trigger(&mut game, ginko, AbilityTrigger::Debut, "登場");
    game.select_indices(&[0, 1]);
    // Each recovery has a single candidate and the print carries no 「まで」, so
    // both are MANDATORY and resolve without asking. A skippable (up-to) parse
    // would leave a prompt parked here.
    assert!(
        !game.has_pending_choice(),
        "mandatory single-candidate recoveries must not prompt: {}",
        game.pending_choice_summary()
    );
    assert_eq!(game.state.player1.hand.cards.len(), 2);
    assert!(game.state.player1.hand.cards.contains(&member));
    assert!(game.state.player1.hand.cards.contains(&live));
    assert!(game.state.player1.waitroom.cards.contains(&wrong_member));
    for cid in cost {
        assert!(game.state.player1.waitroom.cards.contains(&cid));
    }
    assert!(!game.state.player1.waitroom.cards.contains(&member));
    assert!(!game.state.player1.waitroom.cards.contains(&live));
}

#[test]
fn ginko_member_recovery_forces_a_pick_and_is_not_skippable() {
    // Two 『スリーズブーケ』 members turn the recovery into a real two-way pick:
    // a mandatory recovery must offer it (allow_skip = false) and move exactly
    // one; an up-to parse would let the player take none.
    let (mut game, ginko, _cost, _member, wrong_member, live) = setup(3);
    let extra = game.new_id("PL!HS-sd1-001-SD");
    game.state.player1.waitroom.cards.push(extra);
    fire_trigger(&mut game, ginko, AbilityTrigger::Debut, "登場");
    game.select_indices(&[0, 1]);

    assert!(
        game.has_pending_choice(),
        "two 『スリーズブーケ』 members must produce a pick"
    );
    let skippable = game.get_pending_choice().allow_skip();
    assert!(
        !skippable,
        "the 『スリーズブーケ』 recovery is mandatory and must not be skippable: {}",
        game.pending_choice_summary()
    );

    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(!game.has_pending_choice());
    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 2, "one member + one live recovered: {hand:?}");
    assert!(hand.contains(&live), "the 『蓮ノ空』 live came to hand: {hand:?}");
    assert!(
        hand.iter().any(|&c| game
            .db
            .get_card(c)
            .unwrap()
            .card_no
            .starts_with("PL!HS-sd1-001")),
        "one of the two 『スリーズブーケ』 members came to hand: {hand:?}"
    );
    assert!(game.state.player1.waitroom.cards.contains(&extra));
    assert!(game.state.player1.waitroom.cards.contains(&wrong_member));
}

#[test]
fn ginko_declines_pay_two_and_recovers_nothing() {
    let (mut game, ginko, cost, member, wrong_member, live) = setup(3);
    let waitroom = game.state.player1.waitroom.cards.clone();
    fire_trigger(&mut game, ginko, AbilityTrigger::Debut, "登場");
    game.select_indices(&[]);
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.hand.cards.as_slice(), cost.as_slice());
    assert_eq!(game.state.player1.waitroom.cards, waitroom);
    assert!(game.state.player1.waitroom.cards.contains(&member));
    assert!(game.state.player1.waitroom.cards.contains(&wrong_member));
    assert!(game.state.player1.waitroom.cards.contains(&live));
}

#[test]
fn ginko_two_waitroom_lives_do_not_offer_cost_or_recovery() {
    let (mut game, ginko, cost, _, _, _) = setup(2);
    let waitroom = game.state.player1.waitroom.cards.clone();
    fire_trigger(&mut game, ginko, AbilityTrigger::Debut, "登場");
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.hand.cards.as_slice(), cost.as_slice());
    assert_eq!(game.state.player1.waitroom.cards, waitroom);
}
