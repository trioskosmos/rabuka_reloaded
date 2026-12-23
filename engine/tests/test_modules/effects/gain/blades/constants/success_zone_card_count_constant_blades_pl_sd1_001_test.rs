//! PL!-sd1-001-SD 高坂穂乃果 (常時): 「自分の成功ライブカード置き場にあるカード
//! 1枚につき、ブレードを得る。」 - one blade per card in the success zone, and
//! nothing from cards elsewhere.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-sd1-001-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn blade_with(success: usize, waitroom: usize) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    for _ in 0..success {
        let c = game.new_id("PL!-sd1-020-SD");
        game.state.player1.success_live_card_zone.cards.push(c);
    }
    for _ in 0..waitroom {
        let c = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(c);
    }
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(me)
}

#[test]
fn one_blade_per_success_zone_card() {
    assert_eq!(blade_with(0, 0), 0, "empty success zone -> no blades");
    assert_eq!(blade_with(2, 0), 2, "2 success cards -> +2 blades");
    assert_eq!(blade_with(3, 0), 3, "3 success cards -> +3 blades");
}

#[test]
fn cards_outside_the_success_zone_do_not_count() {
    assert_eq!(
        blade_with(1, 5),
        1,
        "5 waitroom cards add nothing - only the success zone counts"
    );
}
