//! 小原鞠莉 `PL!S-bp7-017-N` ab#0 (登場, idx 981):
//! 「自分のデッキの一番下のカードを控え室に置く。それがコスト10以上の
//! メンバーカードの場合、ライブ終了時まで、heart02 heart05を得る」
//!
//! Real debuts (cycle 102). Deck draws from the FRONT, so the bottom
//! card is the deck's last element; fixtures are cost-pinned.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const MARI: &str = "PL!S-bp7-017-N"; // cost 4
const EXPENSIVE: &str = "PL!SP-bp1-008-R"; // 若菜四季, cost 13
const CHEAP: &str = "PL!-sd1-010-SD"; // filler, cost 4

fn debut_with_bottom(game: &mut TestGame, bottom_no: &str) -> (i16, i16) {
    fill_decks_default(game);
    let bottom = game.id(bottom_no);
    // Deck bottom = last element (draws remove index 0).
    game.state.player1.main_deck.cards.push(bottom);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);
    game.add_to_hand(mari);
    game.give_energy(20);

    game.play_to_stage(mari, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    (mari, bottom)
}

#[test]
fn mari_debut_bottom_cost_ten_member_grants_hearts() {
    let mut game = TestGame::new(load_real_database());
    let (mari, bottom) = debut_with_bottom(&mut game, EXPENSIVE);
    let cost = game.db.get_card(bottom).and_then(|c| c.cost).unwrap_or(0);
    assert!(cost >= 10, "precondition: bottom fixture costs ≥10 (got {cost})");

    assert!(
        game.state.player1.waitroom.cards.contains(&bottom),
        "deck-bottom card moved to the waitroom"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(mari, HeartColor::Heart02),
        1,
        "cost≥10 member on bottom -> Mari gains heart02"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(mari, HeartColor::Heart05),
        1,
        "cost≥10 member on bottom -> Mari gains heart05"
    );
}

#[test]
fn mari_debut_bottom_cheap_card_grants_no_hearts() {
    let mut game = TestGame::new(load_real_database());
    let (mari, bottom) = debut_with_bottom(&mut game, CHEAP);
    let cost = game.db.get_card(bottom).and_then(|c| c.cost).unwrap_or(99);
    assert!(cost < 10, "precondition: bottom fixture costs <10 (got {cost})");

    assert!(
        game.state.player1.waitroom.cards.contains(&bottom),
        "deck-bottom card still moves to the waitroom"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(mari, HeartColor::Heart02),
        0,
        "cheap bottom card -> no heart02"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(mari, HeartColor::Heart05),
        0,
        "cheap bottom card -> no heart05"
    );
}
