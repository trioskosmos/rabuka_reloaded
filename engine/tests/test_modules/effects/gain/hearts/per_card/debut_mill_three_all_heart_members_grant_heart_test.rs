//! PL!HS-PR-019-PR 百生吟子 / PL!HS-PR-021-PR 安養寺姫芽 ab#0 (登場):
//! mill three from the deck top; if ALL THREE milled cards are member cards
//! carrying heart04 (resp. heart01), gain that heart until live end.
//!
//! `unmet_card_count_comparison_and_location_conditions_skip_effects_test.rs`
//! only pins the CLOSED gate for PR-019. These pin the OPEN gate and the exact
//! heart granted, and give PR-021 its first behavioural test.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

/// Stage `actor` with a scripted deck top of three (first entry = top card).
fn setup(actor: &str, top_three: &[&str]) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(actor);
    game.assert_card_identity(me, actor);
    game.add_to_stage(MemberArea::Center, me);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    for no in top_three.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, me)
}

#[test]
fn ginko_pr019_three_heart04_members_mill_and_grant_heart04() {
    let (mut game, me) = setup(
        "PL!HS-PR-019-PR",
        &["PL!HS-PR-019-RM", "PL!HS-PR-019-RM", "PL!HS-PR-019-RM"],
    );
    let wait_before = game.state.player1.waitroom.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait_before + 3,
        "「デッキの上からカードを3枚控え室に置く」"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        1,
        "all three are heart04 member cards → exactly one heart04"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart01),
        0,
        "only heart04 is granted"
    );
}

#[test]
fn hime_pr021_three_heart01_members_mill_and_grant_heart01() {
    let (mut game, me) = setup(
        "PL!HS-PR-021-PR",
        &["PL!HS-PR-021-RM", "PL!HS-PR-021-RM", "PL!HS-PR-021-RM"],
    );
    let wait_before = game.state.player1.waitroom.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait_before + 3,
        "「デッキの上からカードを3枚控え室に置く」"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart01),
        1,
        "all three are heart01 member cards → exactly one heart01"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        0,
        "only heart01 is granted"
    );
}

#[test]
fn hime_pr021_one_member_without_heart01_closes_the_gate() {
    // Two heart01 members and one heart04 member: 「それらがすべて」 is false.
    let (mut game, me) = setup(
        "PL!HS-PR-021-PR",
        &["PL!HS-PR-021-RM", "PL!HS-PR-019-RM", "PL!HS-PR-021-RM"],
    );
    let wait_before = game.state.player1.waitroom.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait_before + 3,
        "the mill itself is unconditional"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart01),
        0,
        "one non-heart01 member among the three → no heart01"
    );
}
