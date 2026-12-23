//! PL!S-bp2-001-P/R 千歌 (常時): 「自分の成功ライブカード置き場のカードが0枚で、
//! かつ相手の成功ライブカード置き場にカードが1枚以上ある場合、ブレードを3つ得る」.
//!
//! Both legs of the compound gate are pinned independently: own success zone
//! must be EMPTY and the opponent's must be NON-empty.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-bp2-001-P";

fn blade_with(own_success: usize, opp_success: usize) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(CHIKA);
    game.assert_card_identity(me, CHIKA);
    game.add_to_stage(MemberArea::Center, me);
    for _ in 0..own_success {
        let c = game.new_id("PL!-sd1-020-SD");
        game.state.player1.success_live_card_zone.cards.push(c);
    }
    for _ in 0..opp_success {
        let c = game.new_id("PL!-sd1-020-SD");
        game.state.player2.success_live_card_zone.cards.push(c);
    }
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(me)
}

#[test]
fn empty_own_zone_and_nonempty_opponent_zone_gives_three_blades() {
    assert_eq!(blade_with(0, 1), 3, "0 own / 1 opponent -> +3 blades");
    assert_eq!(blade_with(0, 2), 3, "the opponent leg is 1枚以上, not exactly 1");
}

#[test]
fn a_card_in_the_own_success_zone_blocks_it() {
    assert_eq!(blade_with(1, 1), 0, "own success zone non-empty -> no blades");
}

#[test]
fn an_empty_opponent_success_zone_blocks_it() {
    assert_eq!(blade_with(0, 0), 0, "opponent success zone empty -> no blades");
}
