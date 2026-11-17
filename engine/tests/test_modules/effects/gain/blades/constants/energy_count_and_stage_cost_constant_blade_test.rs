use crate::helpers::*;

#[test]
fn nico_pr021_constant_exactly_seven_energy_grants_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id("PL!-PR-021-PR");
    game.state.player1.stage.stage[1] = nico;

    // 6 energy → condition fails.
    game.give_energy(6);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(nico),
        0,
        "6 energy ≠ exactly 7 → no blades"
    );

    // 7 energy → exactly → +2 blades.
    game.give_energy(1);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(nico),
        2,
        "exactly 7 energy → ブレード2つ"
    );

    // 8 energy → past the boundary → back to 0 ("〜あるかぎり" is live state).
    game.give_energy(1);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(nico),
        0,
        "8 energy ≠ exactly 7 → blades lost again"
    );
}

#[test]
fn natsumi_sp_bp4_009_constant_cheaper_stage_total_grants_three_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-bp4-009-R"); // cost 9
    let big = game.id("PL!S-bp5-009-R"); // cost 15
    let small = game.id(CLEAN_KOTORI); // cost 5

    // `PL!-PR-021-PR` (nico, staged as the host in the first test) and
    // `PL!-pb1-021-PR` (this "clean kotori") share the `021` and differ only in
    // the `PR`/`pb1` transposition. This test's whole claim is a comparison
    // between the two SIDES' stage totals, so a transposed id would change the
    // opponent's cost and silently invert the comparison rather than fail it.
    game.assert_card_identity(small, CLEAN_KOTORI);
    game.assert_card_identity(game.id("PL!-PR-021-PR"), "PL!-PR-021-PR");
    game.assert_distinct_card_names(small, game.id("PL!-PR-021-PR"), "小鳥遊 and 小林実香");

    game.state.player1.stage.stage[1] = natsumi;
    game.state.player2.stage.stage[1] = big;
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        3,
        "my total 9 < opponent 15 → ブレード3つ"
    );

    game.state.player2.stage.stage[1] = small;
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        0,
        "my total 9 > opponent 5 → blades gone"
    );
}

/// The print is 「相手より低い」, a strict stage-cost comparison. The existing
/// negative emptied the opponent's stage (0), so a `<=` implementation passed.
/// These two members both cost exactly 9, isolating the tie.
#[test]
fn natsumi_equal_stage_cost_total_grants_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-bp4-009-R");
    let opponent = game.id("PL!HS-pb1-014-R");

    assert_eq!(
        game.db.get_card(natsumi).and_then(|c| c.cost),
        Some(9),
        "Natsumi must cost exactly nine"
    );
    assert_eq!(
        game.db.get_card(opponent).and_then(|c| c.cost),
        Some(9),
        "the opponent fixture must also cost exactly nine"
    );
    game.state.player1.stage.stage = [natsumi, -1, -1];
    game.state.player2.stage.stage = [opponent, -1, -1];
    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        0,
        "equal stage-cost totals are not 「相手より低い」"
    );
}

const CLEAN_KOTORI: &str = "PL!-pb1-021-PR";
