//! `PL!S-PR-016-PR` 黒澤ダイヤ ab#0 (登場):
//!
//!   ライブ終了時まで、{{icon_blade.png|ブレード}}を得る。
//!
//! Exactly one blade on the member itself; a second copy grants its own one
//! rather than doubling the first.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-PR-016-PR";
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn dia_debut_grants_exactly_one_blade_per_copy() {
    let mut game = TestGame::new(load_real_database());
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.add_to_hand(dia);

    game.play_to_stage(dia, MemberArea::Center);
    assert_eq!(
        game.state.mods.get_blade_modifier(dia),
        1,
        "登場 grants exactly one blade"
    );

    let dia2 = game.new_id(DIA);
    game.assert_card_identity(dia2, DIA);
    game.add_to_hand(dia2);
    game.play_to_stage(dia2, MemberArea::LeftSide);

    assert_eq!(
        game.state.mods.get_blade_modifier(dia),
        1,
        "the second copy does not add to the first"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(dia2),
        1,
        "the second copy gains its own one"
    );
}
