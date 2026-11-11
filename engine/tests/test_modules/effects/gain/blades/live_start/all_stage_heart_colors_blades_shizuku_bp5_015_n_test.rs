use crate::helpers::*;

#[test]
fn shizuku_bp5_015_n_all_six_stage_heart_colors_grant_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let shizuku = game.id("PL!N-bp5-015-N");
    game.state.player1.stage.stage[0] = shizuku;
    let honoka = game.id("PL!-sd1-001-SD");
    let kanan = game.id("PL!S-sd1-003-SD");
    game.state.player1.stage.stage[1] = honoka;
    game.state.player1.stage.stage[2] = kanan;

    fire_live_start(&mut game, shizuku);

    assert_eq!(
        game.state.mods.get_blade_modifier(shizuku),
        2,
        "all six colors present across members -> +2 blades"
    );
}

#[test]
fn shizuku_bp5_015_n_missing_stage_heart_colors_grant_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let shizuku = game.id("PL!N-bp5-015-N");
    game.state.player1.stage.stage[0] = shizuku;
    let honoka = game.id("PL!-sd1-001-SD");
    game.state.player1.stage.stage[1] = honoka;

    fire_live_start(&mut game, shizuku);

    assert_eq!(
        game.state.mods.get_blade_modifier(shizuku),
        0,
        "colors 02/04/05 missing -> no blades"
    );
}
