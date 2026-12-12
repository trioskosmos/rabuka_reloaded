//! 高海千歌 `PL!S-sd1-001-SD` (自動・ターン1回)
//!
//! {{jidou.png|自動}}{{turn1.png|ターン1回}}自分がエールしたとき、ライブ終了時まで、
//! エールにより公開された自分のカードの中のライブカード1枚につき、
//! {{heart_02.png|heart02}}を得る。この能力では{{heart_02.png|heart02}}は3つまでしか
//! 得られない。
//!
//! The counted zone is the REVEAL buffer. It used to resolve to the HAND, because the
//! parser derived `per_unit_type` from the counter noun alone and the clause names no
//! zone the old mapping knew. So the ability granted one heart per live card sitting in
//! hand — a set the printed text never mentions — and granted nothing off a yell.
//! `lives_in_hand_are_not_counted` is the regression guard for that half; docs/FINDINGS.md
//! PUZ has the measurement.
//!
//! The 「ライブカード」 qualifier used to be dropped by the parse as well, so the count
//! admitted every revealed card. `a_revealed_member_card_is_not_counted` pins the fix:
//! the clause now carries `card_type: live_card`.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const CHIKA: &str = "PL!S-sd1-001-SD";
/// A live card (未来の僕らは知ってるよ) — 「ライブカード1枚につき」 counts these.
const LIVE: &str = "PL!S-sd1-019-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn trigger_auto(game: &mut TestGame, chika: i16) {
    let card = game.state.card_database.get_card(chika).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("自動"))
        .expect("PL!S-sd1-001-SD should have a 自動 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(chika),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

fn board() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.state.player1.stage.stage = [-1, chika, -1];
    let filler = game.id(FILLER);
    for _ in 0..15 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.yell_occurred = true;
    game.state.current_phase = Phase::Main;
    (game, chika)
}

fn reveal_lives(game: &mut TestGame, count: usize) {
    let live = game.id(LIVE);
    for _ in 0..count {
        game.state.push_revealed_card(live, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
}

/// heart02 granted to Chika for a board with `revealed` lives revealed and
/// `in_hand` lives in hand.
fn heart02(revealed: usize, in_hand: usize) -> i16 {
    let (mut game, chika) = board();
    reveal_lives(&mut game, revealed);
    let live = game.id(LIVE);
    for _ in 0..in_hand {
        game.state.player1.hand.cards.push(live);
    }
    trigger_auto(&mut game, chika);
    game.state.mods.get_heart_modifier(chika, HeartColor::Heart02)
}

#[test]
fn one_revealed_live_grants_one_heart02() {
    assert_eq!(
        heart02(1, 0),
        1,
        "「ライブカード1枚につき」 — one revealed live is one heart02"
    );
}

#[test]
fn three_revealed_lives_grant_three_heart02() {
    assert_eq!(
        heart02(3, 0),
        3,
        "three revealed lives are three heart02, right at the printed cap"
    );
}

/// 「3つまでしか得られない」 — the cap is `max_repeats: 3`.
#[test]
fn five_revealed_lives_are_capped_at_three() {
    assert_eq!(
        heart02(5, 0),
        3,
        "5 revealed lives are capped at 3 heart02 by 「3つまでしか得られない」"
    );
}

#[test]
fn no_revealed_live_grants_nothing() {
    assert_eq!(
        heart02(0, 0),
        0,
        "nothing revealed means the 「エールにより公開された…」 clause is empty"
    );
}

/// The regression guard for PUZ: lives sitting in HAND are not reveals. Before the
/// fix this exact board granted 3 heart02, because the clause resolved to the hand.
#[test]
fn lives_in_hand_are_not_counted() {
    assert_eq!(
        heart02(0, 5),
        0,
        "「エールにより公開された自分のカードの中」 counts the reveal buffer — five \
         lives in hand are not revealed by a yell, so nothing is counted"
    );
}

/// Paired with the guard above: the same five lives ARE counted once revealed, so the
/// zero is the zone and not a broken fixture.
#[test]
fn the_same_lives_do_count_once_revealed() {
    assert_eq!(
        heart02(5, 0),
        3,
        "control: five revealed lives reach the cap, so the hand case is the zone"
    );
}

/// 「ライブカード1枚につき」 — a revealed MEMBER is not a live card. Before the
/// `card_type` qualifier was extracted this granted a heart per revealed member,
/// and a yell usually reveals members.
#[test]
fn a_revealed_member_card_is_not_counted() {
    let (mut game, chika) = board();
    let member = game.id(FILLER);
    for _ in 0..5 {
        game.state.push_revealed_card(member, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    trigger_auto(&mut game, chika);
    assert_eq!(
        game.state.mods.get_heart_modifier(chika, HeartColor::Heart02),
        0,
        "five revealed MEMBER cards fail 「ライブカード」, so the count is 0"
    );
}

/// Mixed reveal: only the live cards count.
#[test]
fn a_mixed_reveal_counts_only_the_live_cards() {
    let (mut game, chika) = board();
    let live = game.id(LIVE);
    let member = game.id(FILLER);
    for _ in 0..3 {
        game.state.push_revealed_card(member, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    for _ in 0..2 {
        game.state.push_revealed_card(live, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    trigger_auto(&mut game, chika);
    assert_eq!(
        game.state.mods.get_heart_modifier(chika, HeartColor::Heart02),
        2,
        "of five revealed cards only the two live cards count"
    );
}
