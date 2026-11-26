//! PL!-bp8-007-P 東條 希 — 登場: mill 4, then a conditional blade.
//! Split out of `ver109_bp08_test.rs` (section 22); assertions unchanged.
//!
//! Printed: 「登場 自分のデッキの上からカードを4枚控え室に置く。それらの中に
//! 『μ's』のライブカードがある場合、ライブ終了時まで、ブレードを得る。」
//!
//! The gate is over `preceding_moved` — only the four cards THIS effect milled,
//! restricted to a 『μ's』 LIVE card. A μ's member or a live from another group
//! must not open it, and the mill itself is unconditional.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const NOZOMI_BP8: &str = "PL!-bp8-007-P";
const MUSE_LIVE: &str = "PL!-bp8-021-L"; // それは僕たちの奇跡
const OTHER_GROUP_LIVE: &str = "PL!HS-bp8-020-L"; // アイシイ (蓮ノ空)

fn nozomi_mill_board(top_four: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let nozomi = game.id(NOZOMI_BP8);
    game.add_to_stage(MemberArea::Center, nozomi);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    for no in top_four.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, nozomi)
}

fn nozomi_debut(top_four: &[&str]) -> (i16, usize) {
    let (mut game, nozomi) = nozomi_mill_board(top_four);
    let before = game.state.mods.get_blade_modifier(nozomi);
    fire_trigger(&mut game, nozomi, AbilityTrigger::Debut, "登場");
    let blades = game.state.mods.get_blade_modifier(nozomi) - before;
    (blades, game.state.player1.waitroom.cards.len())
}

#[test]
fn nozomi_mills_exactly_four_and_gains_a_blade_for_a_muse_live() {
    let (blades, milled) = nozomi_debut(&[FILLER, FILLER, MUSE_LIVE, FILLER]);
    assert_eq!(milled, 4, "「デッキの上からカードを4枚控え室に置く」");
    assert_eq!(blades, 1, "one 『μ's』 live among the four → exactly one blade");
}

#[test]
fn nozomi_gains_no_blade_without_a_muse_live_among_the_four() {
    let (blades, milled) = nozomi_debut(&[FILLER, FILLER, FILLER, FILLER]);
    assert_eq!(milled, 4, "the mill is unconditional");
    assert_eq!(blades, 0, "four μ's MEMBERS are not a μ's LIVE card");
}

#[test]
fn nozomi_gate_rejects_a_live_card_of_another_group() {
    let (blades, milled) = nozomi_debut(&[OTHER_GROUP_LIVE, FILLER, FILLER, FILLER]);
    assert_eq!(milled, 4);
    assert_eq!(blades, 0, "a 蓮ノ空 live is not a 『μ's』 live card");
}
