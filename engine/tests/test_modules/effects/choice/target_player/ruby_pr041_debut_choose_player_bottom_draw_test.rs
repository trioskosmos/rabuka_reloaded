//! 黒澤ルビィ `PL!S-PR-041-PR` ab#0 (登場, idx 939):
//! 「自分か相手を選ぶ。自分は、そのプレイヤーの控え室にあるライブ
//! カードを1枚、そのプレイヤーのデッキの一番下に置く。そうした場合、
//! 自分はカードを1枚引く」
//!
//! Real debuts (cycle 106). Choosing self bottoms your waitroom live
//! under your deck; choosing opponent bottoms theirs under theirs.
//! Either way you draw 1.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const RUBY: &str = "PL!S-PR-041-PR";
const LIVE_CARD: &str = "PL!-sd1-019-SD";

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    fill_decks_default(game);
    let ruby = game.id(RUBY);
    game.assert_card_identity(ruby, RUBY);
    let cost = game.db.get_card(ruby).and_then(|c| c.cost).unwrap_or(0);
    assert!(cost > 0, "fixture: Ruby has a printed deploy cost (got {cost})");
    game.add_to_hand(ruby);
    game.give_energy(30);
    let p1_live = game.id(LIVE_CARD);
    game.add_to_discard(p1_live);
    let p2_live = game.id(LIVE_CARD);
    game.state.player2.waitroom.cards.push(p2_live);
    (ruby, p1_live, p2_live)
}

/// Debut Ruby for real and answer her prompt chain: player pick
/// (`option`: 0 = self, 1 = opponent), then the waitroom-live pick.
fn debut_choose(game: &mut TestGame, ruby: i16, option: i16) {
    game.play_to_stage(ruby, MemberArea::Center);
    game.drain_auto_ability_choices();
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_option(option),
            Some("SelectCard") => game.select_indices(&[0]),
            Some("SelectAutoAbility") => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Ruby debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn ruby_choose_self_bottoms_own_live_and_draws() {
    let mut game = TestGame::new(load_real_database());
    let (ruby, p1_live, p2_live) = setup(&mut game);
    let hand_before = game.state.player1.hand.cards.len();

    debut_choose(&mut game, ruby, 0);

    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(p1_live),
        "chosen self live placed under own deck"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&p1_live),
        "own live left the waitroom"
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&p2_live),
        "opponent live untouched on self pick"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "Ruby played (-1) then drew 1 -> hand size restored"
    );
}

#[test]
fn ruby_choose_opponent_bottoms_their_live_and_draws() {
    let mut game = TestGame::new(load_real_database());
    let (ruby, p1_live, p2_live) = setup(&mut game);
    let hand_before = game.state.player1.hand.cards.len();

    debut_choose(&mut game, ruby, 1);

    assert_eq!(
        game.state.player2.main_deck.cards.last().copied(),
        Some(p2_live),
        "chosen opponent live placed under opponent deck"
    );
    assert!(
        !game.state.player2.waitroom.cards.contains(&p2_live),
        "opponent live left their waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&p1_live),
        "own live untouched on opponent pick"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "Ruby played (-1) then drew 1 -> hand size restored"
    );
}
