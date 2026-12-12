use crate::helpers::*;
use rabuka_engine::zones::MemberArea;



fn pl_hs_bp5_021_l_advance_to_live_card_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

#[test]
fn pl_hs_bp5_021_l_three_mirakura_members_grant_score_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_card = game.id("PL!HS-bp5-021-L");
    let mirakura = game.id("PL!HS-sd1-003-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.give_energy(30);
    fill_decks(&mut game, filler);
    let mirakura_b = game.new_id("PL!HS-sd1-003-SD");
    let mirakura_c = game.new_id("PL!HS-sd1-003-SD");
    game.state.player1.hand.cards.push(mirakura);
    game.state.player1.hand.cards.push(mirakura_b);
    game.state.player1.hand.cards.push(mirakura_c);
    game.play_to_stage(mirakura, MemberArea::LeftSide);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.play_to_stage(mirakura_b, MemberArea::Center);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.play_to_stage(mirakura_c, MemberArea::RightSide);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.state.player1.hand.cards.push(live_card);
    pl_hs_bp5_021_l_advance_to_live_card_set(&mut game);
    game.set_live_card(live_card);
    game.pass();
    game.pass();
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
    let score_mod = game.state.mods.get_score_modifier(live_card);
    // 3人ならスコアを＋１する — exactly +1. `>= 1` also passes if the grant were
    // made per member, which is the shape this threshold exists to exclude.
    assert_eq!(
        score_mod, 1,
        "exactly +1 with 3 みらくらぱーく！ members (got {score_mod})"
    );
    assert_eq!(
        game.state.player1.stage.stage,
        [mirakura, mirakura_b, mirakura_c],
        "setup guard: three DISTINCT みらくらぱーく！ instances are on stage"
    );
}

#[test]
fn pl_hs_bp5_021_l_one_mirakura_member_no_score_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_card = game.id("PL!HS-bp5-021-L");
    let mirakura = game.id("PL!HS-sd1-003-SD");
    let other = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.give_energy(20);
    fill_decks(&mut game, filler);
    game.state.player1.hand.cards.push(mirakura);
    game.state.player1.hand.cards.push(other);
    game.play_to_stage(mirakura, MemberArea::Center);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.play_to_stage(other, MemberArea::LeftSide);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.state.player1.hand.cards.push(live_card);
    pl_hs_bp5_021_l_advance_to_live_card_set(&mut game);
    game.set_live_card(live_card);
    game.pass();
    game.pass();
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
    let score_mod = game.state.mods.get_score_modifier(live_card);
    assert_eq!(
        score_mod, 0,
        "Score should be +0 with only 1 みらくらぱーく！ member (got {})",
        score_mod
    );
}
