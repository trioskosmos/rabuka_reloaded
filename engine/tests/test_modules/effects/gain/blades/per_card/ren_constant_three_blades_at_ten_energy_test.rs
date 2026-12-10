//! 葉月 恋 `PL!SP-bp4-005-R＋` ab#1 常時 (idx 165):
//! 「自分のエネルギーが10枚以上あるかぎり、ブレード×3を得る。」
//!
//! Real staged evaluation: Ren on stage, `recalculate_constants()` in each
//! body (scanner token AND the actual 常時 re-evaluation), blades read via
//! `get_blade_modifier`. Branches: ≥10 grants exactly +3, =9 grants 0
//! (boundary), dropping below 10 revokes, Ren off-stage grants nothing.

use crate::helpers::*;

const REN: &str = "PL!SP-bp4-005-R＋";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame, energy: usize) -> i16 {
    fill_decks_default(game);
    let ren = game.id(REN);
    game.assert_card_identity(ren, REN);
    game.state.player1.stage.stage = [ren, -1, -1];
    game.give_energy(energy);
    ren
}

#[test]
fn ren_grants_three_blades_at_ten_energy() {
    let mut game = TestGame::new(load_real_database());
    let ren = setup(&mut game, 10);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ren),
        3,
        ">=10 energy: 常時 grants exactly +3 blades"
    );
}

#[test]
fn ren_grants_no_blades_at_nine_energy() {
    let mut game = TestGame::new(load_real_database());
    let ren = setup(&mut game, 9);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ren),
        0,
        "boundary: 9 energy is below the printed >=10 threshold"
    );
}

#[test]
fn ren_blades_revoke_when_energy_drops_below_ten() {
    let mut game = TestGame::new(load_real_database());
    let ren = setup(&mut game, 12);

    game.state.recalculate_constants();
    assert_eq!(game.state.mods.get_blade_modifier(ren), 3, "grant live at 12");

    // Spend down to 9 total in zone (remove 3 energy cards), recompute.
    for _ in 0..3 {
        game.state.player1.energy_zone.cards.pop();
    }
    assert_eq!(game.state.player1.energy_zone.cards.len(), 9);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(ren),
        0,
        "as_long_as condition: dropping below 10 revokes the blades"
    );
}

#[test]
fn ren_off_stage_grants_no_blades() {
    let mut game = TestGame::new(load_real_database());
    let ren = setup(&mut game, 12);
    // Ren leaves the stage to the waitroom before evaluation.
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.waitroom.cards.push(ren);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_blade_modifier(ren),
        0,
        "常時 on a staged member only: off-stage Ren carries no grant"
    );
    let _ = game.id(FILLER);
}
