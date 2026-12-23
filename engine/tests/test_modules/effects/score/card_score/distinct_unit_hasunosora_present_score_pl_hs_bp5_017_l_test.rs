//! PL!HS-bp5-017-L 104期Ver. (ライブ開始時): 「energyを支払ってもよい。自分の
//! ステージに『蓮ノ空』のメンバー1人を含むメンバーが3人以上おり、かつそれらの
//! メンバーのユニット名がそれぞれ異なる場合、このカードのスコアを＋１する。」
//!
//! Pins: the 3-member floor, the 蓮ノ空 presence, the distinct-UNIT leg, and
//! that the optional energy payment gates the whole effect.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!HS-bp5-017-L";
const DOLLCHESTRA: &str = "PL!HS-bp1-002-R"; // 蓮ノ空
const PRINTEMPS: &str = "PL!-sd1-010-SD";
const BIBI: &str = "PL!-bp6-006-P";
const LILY_WHITE: &str = "PL!-bp3-004-P";

/// Stage `members`, fire LiveStart, pay or decline the energy, return the
/// score modifier.
fn score_with(members: &[&str], pay: bool) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    for (slot, card) in members.iter().enumerate() {
        let id = game.new_id(card);
        game.add_to_stage(
            [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide][slot],
            id,
        );
    }
    game.give_energy(5);

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {:?}", game.pending_choice_summary());
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_choice_option(if pay { 1 } else { 0 }),
            Some("SelectCard") => {
                if pay {
                    game.select_indices(&[0]);
                } else {
                    game.select_indices(&[]);
                }
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    game.state.mods.get_score_modifier(live)
}

#[test]
fn three_distinct_units_including_hasunosora_scores_one() {
    assert_eq!(
        score_with(&[DOLLCHESTRA, PRINTEMPS, BIBI], true),
        1,
        "3 members, distinct units, one 蓮ノ空 -> +1"
    );
}

#[test]
fn duplicate_units_block_the_score() {
    assert_eq!(
        score_with(&[DOLLCHESTRA, DOLLCHESTRA, PRINTEMPS], true),
        0,
        "two DOLLCHESTRA members -> unit names are not all distinct"
    );
}

#[test]
fn without_a_hasunosora_member_no_score() {
    assert_eq!(
        score_with(&[PRINTEMPS, BIBI, LILY_WHITE], true),
        0,
        "distinct units but no 蓮ノ空 member -> +0"
    );
}

#[test]
fn declining_the_energy_payment_scores_nothing() {
    assert_eq!(
        score_with(&[DOLLCHESTRA, PRINTEMPS, BIBI], false),
        0,
        "the optional energy payment gates the effect"
    );
}
