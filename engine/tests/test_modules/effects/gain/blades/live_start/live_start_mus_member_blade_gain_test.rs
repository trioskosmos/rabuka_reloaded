use crate::helpers::*;

#[test]
fn pl_bp4_024_l_mus_member_gains_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let live = game.id("PL!-bp4-024-L");
    game.state.player1.live_card_zone.cards.push(live);
    let mus_mate = game.id("PL!S-sd1-001-SD");
    game.state.player1.stage.stage[1] = mus_mate;
    let mus_member = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage[0] = mus_member;
    fire_live_start(&mut game, live);
    assert_eq!(game.state.mods.get_blade_modifier(mus_member), 1);
}

#[test]
fn pl_bp4_024_l_no_mus_member_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let live = game.id("PL!-bp4-024-L");
    game.state.player1.live_card_zone.cards.push(live);
    let aq = game.id("PL!S-sd1-001-SD");
    game.state.player1.stage.stage[0] = aq;
    fire_live_start(&mut game, live);
    assert_eq!(game.state.mods.get_blade_modifier(aq), 0);
}
