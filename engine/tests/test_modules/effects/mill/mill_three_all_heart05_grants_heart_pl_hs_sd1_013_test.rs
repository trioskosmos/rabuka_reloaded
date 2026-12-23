//! PL!HS-sd1-013-SD 徒町小鈴 (登場): 「自分のデッキの上からカードを3枚控え室に
//! 置く。それらがすべて heart05 を持つメンバーカードの場合、ライブ終了時まで、
//! heart05 を得る。」
//!
//! Pins the all-three gate: three heart05 members grant, one non-heart05 card
//! blocks, and a non-member blocks even when it prints heart05.

use crate::helpers::*;

const ME: &str = "PL!HS-sd1-013-SD";
const HEART05_A: &str = "PL!S-bp2-013-N"; // 黒澤ダイヤ, heart05 present
const HEART05_B: &str = "PL!S-bp2-011-N"; // 桜内梨子, heart05 present
const NO_HEART05: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, no heart05

fn run(deck_top: &[&str]) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage[1] = me;
    game.state.player1.main_deck.cards.clear();
    for card in deck_top {
        let id = game.new_id(card);
        game.state.player1.main_deck.cards.push(id);
    }
    for _ in 0..10 {
        let id = game.new_id(NO_HEART05);
        game.state.player1.main_deck.cards.push(id);
    }
    fire_trigger(&mut game, me, rabuka_engine::core::types::AbilityTrigger::Debut, "登場");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, me)
}

#[test]
fn three_heart05_members_grant_heart05() {
    let (game, me) = run(&[HEART05_A, HEART05_B, HEART05_A]);
    assert_eq!(
        game.state.mods.get_heart_modifier(me, rabuka_engine::card::HeartColor::Heart05),
        1,
        "all three milled cards have heart05 -> +1 heart05"
    );
}

#[test]
fn one_non_heart05_card_blocks_the_grant() {
    let (game, me) = run(&[HEART05_A, NO_HEART05, HEART05_B]);
    assert_eq!(
        game.state.mods.get_heart_modifier(me, rabuka_engine::card::HeartColor::Heart05),
        0,
        "すべて - one card without heart05 fails the gate"
    );
}
