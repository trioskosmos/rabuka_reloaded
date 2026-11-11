use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn pl_s_bp7_002_r_cost_nine_aqours_on_stage_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let riko = game.id("PL!S-bp7-002-R");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.add_to_stage(MemberArea::Center, riko);
    game.add_to_stage(MemberArea::LeftSide, game.id("PL!S-pb1-007-R"));
    let hand_before = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, riko, AbilityTrigger::Debut, "登場");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "cost 9 (boundary >=) Aqours member present → draw 1"
    );
}

#[test]
fn pl_s_bp7_002_r_wrong_group_or_low_cost_stage_member_does_not_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let riko = game.id("PL!S-bp7-002-R");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.add_to_stage(MemberArea::Center, riko);
    game.add_to_stage(MemberArea::LeftSide, game.id("PL!HS-bp6-002-R"));
    let hand_before = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, riko, AbilityTrigger::Debut, "登場");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "cost 9 but NOT 『Aqours』 → no draw"
    );
    game.add_to_stage(MemberArea::LeftSide, game.id("PL!S-PR-025-PR"));
    fire_trigger(&mut game, riko, AbilityTrigger::Debut, "登場");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "『Aqours』 but cost 2 < 9 → no draw"
    );
}
