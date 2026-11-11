use crate::helpers::*;

#[test]
fn pl_hs_cl1_010_cl_cost_fifteen_hasunosora_member_gains_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let live = game.id("PL!HS-cl1-010-CL");
    game.state.player1.live_card_zone.cards.push(live);
    let big = game.id("PL!HS-bp5-004-R");
    game.state.player1.stage.stage[1] = big;
    fire_live_start(&mut game, live);
    assert_eq!(
        game.state.mods.get_blade_modifier(big),
        2,
        "cost-15 Hasunosora member gains +2 blades"
    );
}

#[test]
fn pl_hs_cl1_010_cl_cost_five_hasunosora_member_gains_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let live = game.id("PL!HS-cl1-010-CL");
    game.state.player1.live_card_zone.cards.push(live);
    let low = game.id("PL!HS-cl1-002-CL");
    game.state.player1.stage.stage[1] = low;
    fire_live_start(&mut game, live);
    assert_eq!(
        game.state.mods.get_blade_modifier(low),
        0,
        "cost-5 member does not meet the >=10 threshold"
    );
}
