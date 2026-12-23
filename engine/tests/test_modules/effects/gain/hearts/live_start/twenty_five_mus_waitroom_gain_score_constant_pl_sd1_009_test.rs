//! PL!-sd1-009-SD 矢澤にこ (ライブ開始時): 「自分の控え室に『μ's』のカードが
//! 25枚以上ある場合、ライブ終了時まで、『常時 ライブの合計スコアを＋１する。』
//! を得る。」
//!
//! Pins the 25-card threshold and the μ's filter on the waitroom count.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-sd1-009-SD";
const MUS: &[&str] = &["PL!-sd1-001-SD", "PL!-sd1-013-SD", "PL!-sd1-010-SD"];
const NON_MUS: &str = "PL!S-bp2-001-R"; // Aqours

/// Stage ME, fill the waitroom with `mus` μ's cards and `other` non-μ's cards,
/// fire LiveStart, recalc constants. Returns the gained-text count for ME.
fn gained_with(mus: usize, other: usize) -> usize {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    for i in 0..mus {
        let id = game.new_id(MUS[i % MUS.len()]);
        game.state.player1.waitroom.cards.push(id);
    }
    for _ in 0..other {
        let id = game.new_id(NON_MUS);
        game.state.player1.waitroom.cards.push(id);
    }
    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    game.state.recalculate_constants();
    game.state
        .gained_card_abilities
        .get(&me)
        .map_or(0, |v| v.len())
}

#[test]
fn twenty_five_mus_cards_gain_the_score_constant() {
    assert_eq!(
        gained_with(25, 0),
        1,
        "25 μ's in the waitroom -> the constant is gained"
    );
}

#[test]
fn twenty_four_mus_cards_gain_nothing() {
    assert_eq!(gained_with(24, 0), 0, "24 < 25 -> nothing gained");
}

#[test]
fn non_mus_cards_do_not_count_toward_the_threshold() {
    assert_eq!(
        gained_with(24, 1),
        0,
        "24 μ's + 1 Aqours card is still 24 μ's -> nothing gained"
    );
}
