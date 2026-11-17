use crate::helpers::*;

fn give_opp_energy(game: &mut TestGame, count: usize) {
    for _ in 0..count {
        let e = game.id("LL-E-001-SD");
        game.state.player2.energy_zone.cards.push(e);
    }
    game.state.player2.energy_zone.add_active(count as u8);
}

#[test]
fn constant_opponent_energy_ahead_grants_three_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!S-pb1-005-PR");
    game.state.player1.stage.stage = [member, -1, -1];
    // P1 has no energy, P2 has plenty
    game.state.player2.energy_zone
        .cards
        .push(game.id("LL-E-001-SD"));
    game.state.player2.energy_zone.add_active(3);
    game.state.recalculate_constants();

    let blade = game.state.mods.get_blade_modifier(member);
    assert_eq!(
        blade, 3,
        "opponent has more energy → +3 blade"
    );

    // Negative: give P1 energy so P2 doesn't have more. This used to
    // recalculate and assert nothing, so a constant that never cleared passed.
    game.give_energy(10);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(member),
        0,
        "once P1 energy overtakes P2, 「相手より多い」 is false"
    );
}

/// Equal totals are the sharp separator between 「多い」 and 「以上」.
#[test]
fn constant_opponent_energy_tied_grants_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let member = game.id("PL!S-pb1-005-PR");
    game.state.player1.stage.stage = [member, -1, -1];
    game.give_energy(2);
    give_opp_energy(&mut game, 2);

    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(member),
        0,
        "energy tied -> no blades; only a strict opponent lead grants them"
    );
}
