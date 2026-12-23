//! PL!HS-bp1-006-P (ライブ開始時): 「手札を1枚控え室に置いてもよい。自分の
//! ステージにほかのメンバーがいる場合、好きなハートの色1つを指定する。
//! ライブ終了時まで、そのハートを1つ得る。」
//!
//! Pins: the colour granted is the one CHOSEN (not a fixed default), the
//! optional discard can be declined (no colour prompt, no heart), and the
//! 「ほかのメンバーがいる場合」 gate withholds the colour choice when the
//! stage holds only the activating member.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const ME: &str = "PL!HS-bp1-006-P";
const OTHER_MEMBER: &str = "PL!-sd1-010-SD";

/// Boosted colours on the activating member, as (colour, amount) pairs.
fn boosts(game: &TestGame, me: i16) -> Vec<(HeartColor, i16)> {
    [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
    ]
    .iter()
    .map(|c| (*c, game.state.mods.get_heart_modifier(me, *c)))
    .filter(|(_, n)| *n > 0)
    .collect()
}

/// Stage `ME` (slot 1), optionally another member, one hand card, then fire.
/// `pay_and_option` = Some(option) pays the discard (when offered) and picks
/// that colour option; None declines any prompt.
/// Returns (me, boosts, did a SelectHeartColor prompt appear).
fn run(
    other_member: bool,
    pay_and_option: Option<i16>,
) -> (i16, Vec<(HeartColor, i16)>, bool) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage[1] = me;
    if other_member {
        game.state.player1.stage.stage[0] = game.new_id(OTHER_MEMBER);
    }
    game.add_to_hand(game.new_id(OTHER_MEMBER));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut saw_color = false;
    match (pay_and_option, game.pending_choice_type().as_deref()) {
        (Some(option), Some("SelectCard")) => {
            game.select_indices(&[0]);
            if game.has_pending_choice() {
                assert_eq!(
                    game.pending_choice_type().as_deref(),
                    Some("SelectHeartColor"),
                    "after paying, the next prompt must be the colour choice"
                );
                saw_color = true;
                game.select_option(option);
            }
        }
        (Some(option), Some("SelectHeartColor")) => {
            saw_color = true;
            game.select_option(option);
        }
        (Some(_), other) => panic!("unexpected prompt {other:?} after firing"),
        (None, Some(_)) => {
            game.select_indices(&[]);
        }
        (None, None) => {}
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (me, boosts(&game, me), saw_color)
}

#[test]
fn the_chosen_colour_is_the_one_granted() {
    let (_me, b, saw) = run(true, Some(2));
    assert!(saw, "the colour prompt must appear with another member present");
    assert_eq!(
        b,
        vec![(HeartColor::Heart03, 1)],
        "option 2 of heart01..heart06 is heart03: exactly that colour, exactly +1"
    );
}

#[test]
fn a_different_option_grants_a_different_colour() {
    let (_me, b, saw) = run(true, Some(5));
    assert!(saw, "the colour prompt must appear with another member present");
    assert_eq!(
        b,
        vec![(HeartColor::Heart06, 1)],
        "option 5 is heart06 - a second option proves the selection is read, \
         not a fixed default"
    );
}

#[test]
fn declining_the_optional_discard_grants_nothing() {
    let (_me, b, saw) = run(true, None);
    assert!(!saw, "declined cost -> no colour prompt");
    assert!(b.is_empty(), "declined cost -> no heart, got {b:?}");
}

#[test]
fn without_another_member_no_colour_is_granted() {
    // The effect is gated on another member: even when the cost prompt is
    // paid (or is not offered at all - the engine gates before the cost),
    // no colour may be granted.
    let (_me, b, saw) = run(false, Some(0));
    assert!(
        !saw,
        "「ほかのメンバーがいる場合」 is false with only the activating \
         member on stage -> no colour choice"
    );
    assert!(b.is_empty(), "no colour choice -> no heart, got {b:?}");
}
