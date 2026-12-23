//! PL!SP-sd2-002-P 唐 可可 ab#0 (起動, idx 701, ターン1回):
//! {{icon_energy.png|E}}{{icon_energy.png|E}}：このメンバーをポジションチェンジする。
//!
//! Pins the 2-energy activation cost together with the swap: Keke moves to the
//! chosen area and the occupant moves back to the area she left.

use crate::helpers::*;

const KEKE: &str = "PL!SP-sd2-002-P";

#[test]
fn keke_pays_two_energy_and_swaps_areas() {
    let mut game = TestGame::new(load_real_database());
    let keke = game.id(KEKE);
    game.assert_card_identity(keke, KEKE);
    let partner = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [partner, keke, -1];
    game.give_energy(5);
    let energy_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(keke);
    assert!(
        game.has_pending_choice(),
        "position change must ask where to move"
    );

    let actions = game.generated_actions();
    let left = actions
        .iter()
        .position(|a| {
            a.parameters
                .as_ref()
                .and_then(|p| p.stage_area.as_deref())
                .is_some_and(|area| area == "left")
        })
        .expect("the occupied left area must be offered");
    game.select_generated(left);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.player1.stage.stage[0], keke,
        "Keke moved to the left area"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], partner,
        "the left occupant moved back to Keke's old area"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before - 2,
        "exactly two energy was paid"
    );
}
