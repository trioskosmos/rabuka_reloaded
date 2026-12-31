//! `PL!HS-bp2-021-L` 眩耀夜行 ab#0 (ライブ開始時): if two or more 『蓮ノ空』
//! members on my stage arrived by baton touch THIS TURN, this live's required
//! heart04 is reduced by 1.
//!
//! The card previously appeared only as a discard-count fixture for a different
//! live, so this live-start arm was never driven. Every test here performs real
//! `play_to_stage_baton` swaps before a real `set_live_card` + phase walk.
//!
//! @covers PL!HS-bp2-021 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!HS-bp2-021-L";
const HASU_A: &str = "PL!HS-sd1-001-SD"; // 日野下花帆
const HASU_B: &str = "PL!HS-sd1-005-SD"; // 徒町小鈴
const OUTSIDER: &str = "PL!-sd1-010-SD"; // μ's — baton toucher, wrong group
const OCCUPANT: &str = "PL!-sd1-011-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Set an occupant in an area, then baton-touch `arriver` into it for real.
fn baton_in(game: &mut TestGame, arriver: i16, area: MemberArea) {
    let occupant = game.new_id(OCCUPANT);
    game.state.player1.stage.set_area(area, occupant);
    game.state.player1.hand.cards.push(arriver);
    game.play_to_stage_baton(arriver, area);
}

/// Drive to live start with `touches` real baton-touch arrivals already on stage.
fn live_start_after_touches(touches: &[(i16, MemberArea)]) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.give_energy(15);
    for &(arriver, area) in touches {
        baton_in(&mut game, arriver, area);
    }
    assert_eq!(
        game.state.get_baton_touch_count("p1") as usize,
        touches.len(),
        "fixture must record every baton arrival before the live walk"
    );
    game.state.player1.hand.cards.push(live);
    let filler = game.id(FILLER);
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    // The two baton touches consume main-phase steps, so a fixed pass count is
    // not enough — walk until the live-card-set phase is actually reached.
    for _ in 0..20 {
        if game.state.current_phase.to_string().contains("LiveCardSet") {
            break;
        }
        // §4.6: answer any pending prompt (baton arrival debut abilities) instead
        // of the old fail-open empty `pass()`.
        game.pass_or_answer();
    }
    assert!(
        game.state.current_phase.to_string().contains("LiveCardSet"),
        "fixture must reach LiveCardSet before setting the live"
    );
    game.set_live_card(live);
    game.pass_or_answer();
    game.pass_or_answer();
    game.drain_auto_ability_choices();
    (game, live)
}

fn heart04_mod(game: &TestGame, live: i16) -> i16 {
    game.state
        .mods
        .get_need_heart_modifier(live, HeartColor::Heart04)
}

#[test]
fn two_hasunosora_baton_touches_reduce_required_heart04() {
    let db = load_real_database();
    let probe = TestGame::new(db);
    let a = probe.id(HASU_A);
    let b = probe.id(HASU_B);
    assert!(probe.db.get_card(a).unwrap().name.contains("花帆"));
    assert!(probe.db.get_card(b).unwrap().name.contains("小鈴"));
    drop(probe);

    let game = TestGame::new(load_real_database());
    let a = game.id(HASU_A);
    let b = game.id(HASU_B);
    let (game, live) = live_start_after_touches(&[
        (a, MemberArea::Center),
        (b, MemberArea::LeftSide),
    ]);

    assert_eq!(
        heart04_mod(&game, live),
        -1,
        "two same-turn 『蓮ノ空』 baton touches reduce required heart04 by exactly 1"
    );
}

#[test]
fn one_hasunosora_baton_touch_does_not_reduce() {
    let game = TestGame::new(load_real_database());
    let a = game.id(HASU_A);
    let (game, live) = live_start_after_touches(&[(a, MemberArea::Center)]);

    assert_eq!(
        heart04_mod(&game, live),
        0,
        "「2人以上」 is a real threshold: one baton touch must not reduce heart04"
    );
}

#[test]
fn two_non_hasunosora_baton_touches_do_not_reduce() {
    let game = TestGame::new(load_real_database());
    let outsider_a = game.new_id(OUTSIDER);
    let outsider_b = game.new_id(OUTSIDER);
    let (game, live) = live_start_after_touches(&[
        (outsider_a, MemberArea::Center),
        (outsider_b, MemberArea::LeftSide),
    ]);

    assert_eq!(
        heart04_mod(&game, live),
        0,
        "the two arrivals must be 『蓮ノ空』 members, not merely two baton touches"
    );
}
