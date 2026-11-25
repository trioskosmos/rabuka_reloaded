use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// PL!N-pb1-017 Miyashita Ai — 登場 E2 optional → hand Miyashita cost≤4 → stage
#[test]
fn miyashita_pay_2e_deploys() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let miya = game.id("PL!N-pb1-017-R");
    let miya_hand = game.new_id("PL!N-bp1-017-N");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(miya);
    game.state.player1.hand.cards.push(miya_hand);
    game.give_energy(15);
    for _ in 0..5 { game.state.player1.main_deck.cards.push(filler); }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(miya, MemberArea::Center);
    assert!(game.has_pending_choice(), "pay 2E prompt");
    game.select_option(1);
    let mut s=0; while game.has_pending_choice() && s<5 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectPosition"]);
        s+=1; game.select_indices(&[0]);
    }
    assert!(game.state.player1.stage.stage.contains(&miya_hand));
}
#[test]
fn miyashita_skip_no_deploy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let miya = game.id("PL!N-pb1-017-R");
    let miya_hand = game.new_id("PL!N-bp1-017-N");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(miya);
    game.state.player1.hand.cards.push(miya_hand);
    game.give_energy(15);
    for _ in 0..5 { game.state.player1.main_deck.cards.push(filler); }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(miya, MemberArea::Center);
    assert!(game.has_pending_choice());
    game.select_option(0);
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectTarget"]);
        game.select_indices(&[]);
    }
    assert!(game.state.player1.hand.cards.contains(&miya_hand));
}
#[test]
fn miyashita_no_eligible_no_deploy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let miya = game.id("PL!N-pb1-017-R");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(miya);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(15);
    for _ in 0..5 { game.state.player1.main_deck.cards.push(filler); }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(miya, MemberArea::Center);
    assert!(game.has_pending_choice());
    game.select_option(1);
    // The old double-`try_` loop discarded both Results and answered twice per
    // iteration. This bounded loop names the prompt kinds and declines them,
    // failing loudly on anything unexpected.
    let mut s=0;
    while game.has_pending_choice() && s<5 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        s+=1;
        game.select_indices(&[]);
    }
    assert!(game.state.player1.hand.cards.contains(&filler));
}
#[test]
fn miyashita_insufficient_energy_cannot_play() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let miya = game.id("PL!N-pb1-017-R");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(miya);
    game.give_energy(1);
    for _ in 0..5 { game.state.player1.main_deck.cards.push(filler); }
    game.state.player1.stage.stage = [-1, -1, -1];
    let res = game.try_play_to_stage(miya, MemberArea::Center);
    assert!(res.is_err(), "cannot afford 宮下 after her cost reduction");
    game.assert_energy_untouched_after_refusal(1, "insufficient energy to play 宮下");
    assert!(
        game.state.player1.hand.cards.contains(&miya),
        "a refused play leaves the card in hand"
    );
    assert_eq!(
        game.state.player1.stage.stage,
        [-1, -1, -1],
        "a refused play must leave the stage empty"
    );
}
