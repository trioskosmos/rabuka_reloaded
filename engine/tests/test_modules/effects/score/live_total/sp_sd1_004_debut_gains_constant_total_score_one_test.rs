//! PL!SP-sd1-004-SD 平安名すみれ ab#0 (登場, idx 1131):
//! ライブ終了時まで、「{{jyouji.png|常時}}ライブの合計スコアを＋１する。」を得る。
//!
//! The debut grants a constant ability, so the observable is the constant
//! live-total bonus the score calculation reads - not a one-shot modifier.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const SUMIRE: &str = "PL!SP-sd1-004-SD";

#[test]
fn sumire_debut_gains_constant_live_total_score_one() {
    let mut game = TestGame::new(load_real_database());
    let sumire = game.id(SUMIRE);
    game.assert_card_identity(sumire, SUMIRE);
    fill_decks_default(&mut game);
    game.add_to_hand(sumire);
    game.give_energy(15);
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "baseline: no constant live-total bonus"
    );

    game.play_to_stage(sumire, MemberArea::Center);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "the gained 常時 ability adds exactly +1 to the live total score"
    );
}
