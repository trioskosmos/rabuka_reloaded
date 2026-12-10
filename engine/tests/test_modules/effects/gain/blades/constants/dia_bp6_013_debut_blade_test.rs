//! 黒澤ダイヤ `PL!S-bp6-013-N` ab#0 (登場, idx 966):
//! 「ブレードブレードを得る」— gain 2 blades (until live end).
//!
//! Real debut (cycle 100): the blade modifier lands on Dia herself
//! through the public play pipeline.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-bp6-013-N";

#[test]
fn dia_bp6_013_debut_gains_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);

    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    let cost = game.db.get_card(dia).and_then(|c| c.cost).unwrap_or(0);
    assert!(cost > 0, "fixture: Dia has a printed deploy cost (got {cost})");
    game.add_to_hand(dia);
    game.give_energy(30);

    game.play_to_stage(dia, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        dia,
        "precondition: Dia really debuted at Center"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(dia),
        2,
        "debut grants Dia exactly +2 blades"
    );
}
