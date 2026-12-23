//! PL!S-pb1-003-P＋ 松浦果南 ab#1 (ライブ成功時): from your own yell-revealed
//! cards, add one LIVE card to hand.
//!
//! `b9_more_tiny_stars_test.rs` only asserts the card has non-empty ability
//! text (not a behavioural check), so this drives the real LiveSuccess and
//! pins the card-type filter against a member reveal.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::RevealType;

const KANAN: &str = "PL!S-pb1-003-P＋";
const FILLER: &str = "PL!-sd1-010-SD"; // member
const LIVE_A: &str = "PL!-sd1-020-SD";
const LIVE_B: &str = "PL!-sd1-021-SD";

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(KANAN);
    game.assert_card_identity(me, KANAN);
    game.state.player1.hand.cards.push(me);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game.state.clear_revealed_cards();
    (game, me)
}

fn reveal_yell(game: &mut TestGame, no: &str) -> i16 {
    let id = game.new_id(no);
    game.state.resolution_zone.cards.push(id);
    game.state
        .push_revealed_card(id, None, false, Some(0), RevealType::Yell);
    id
}

#[test]
fn kanan_takes_exactly_one_live_from_two_revealed_lives() {
    let (mut game, me) = setup();
    let live_a = reveal_yell(&mut game, LIVE_A);
    let live_b = reveal_yell(&mut game, LIVE_B);
    game.state.yell_occurred = true;

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&["SelectCard"], &[0]);

    let hand = &game.state.player1.hand.cards;
    let taken = [live_a, live_b].iter().filter(|&&id| hand.contains(&id)).count();
    assert_eq!(taken, 1, "「ライブカードを1枚手札に加える」 — exactly one");
}

#[test]
fn kanan_does_not_take_a_member_reveal() {
    let (mut game, me) = setup();
    let member = reveal_yell(&mut game, FILLER);
    game.state.yell_occurred = true;

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert!(
        !game.state.player1.hand.cards.contains(&member),
        "a member reveal is not a ライブカード"
    );
}
