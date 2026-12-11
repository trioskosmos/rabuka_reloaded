//! 日野下花帆 `PL!HS-bp5-001-R＋` ab#0 (登場, idx 63 — Anniversary2026 QA):
//! 「自分のデッキの上からカードを4枚控え室に置く。それらの中に
//! ライブカードがある場合、ライブ終了時まで、{{blade}}{{blade}}を得る」
//! — mill the top 4; if any of them is a live card, gain 2 blades
//! until live end.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KAHO: &str = "PL!HS-bp5-001-R\u{ff0b}";
const LIVE_SEED: &str = "PL!-sd1-020-SD"; // a live card (score 2, no abilities)
/// Distinct member prototypes for the non-live mill slots (same-prototype
/// copies alias past the physical-copy pool depth).
const MEMBER_SEEDS: [&str; 4] = [
    "PL!-sd1-001-SD",
    "PL!-sd1-002-SD",
    "PL!-sd1-003-SD",
    "PL!-sd1-004-SD",
];

/// Real debut with the top 4 deck cards replaced by `top4` (front
/// first), a fifth distinct card below the window. Returns
/// (kaho, below).
fn debut_with_top4(game: &mut TestGame, top4: Vec<i16>) -> (i16, i16) {
    fill_decks_default(game);
    let below = game.id(MEMBER_SEEDS[3]);
    game.state.player1.main_deck.cards.clear();
    for id in &top4 {
        game.state.player1.main_deck.cards.push(*id);
    }
    // One distinct card below the look window + filler beneath it.
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..35 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let kaho = game.id(KAHO);
    game.assert_card_identity(kaho, KAHO);
    game.add_to_hand(kaho);
    game.give_energy(20);
    game.play_to_stage(kaho, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    (kaho, below)
}

#[test]
fn kaho_debut_mill_four_with_a_live_grants_two_blades() {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE_SEED);
    game.assert_card_identity(live, LIVE_SEED);
    let members: Vec<i16> = MEMBER_SEEDS[..3].iter().map(|no| game.id(no)).collect();
    // Live sits third among the four milled.
    let top4 = vec![members[0], members[1], live, members[2]];

    let expected_milled = top4.clone();
    let (kaho, below) = debut_with_top4(&mut game, top4);

    for &milled in &expected_milled {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "exactly the top four are milled to the waitroom"
        );
    }
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "the fifth card below the mill window stays on the deck"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        36,
        "40 stocked (4 + below + 35 filler) - 4 milled = 36 remain"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kaho),
        2,
        "a live card among the four milled: +2 blades until live end"
    );
}

#[test]
fn kaho_debut_mill_four_without_a_live_grants_no_blades() {
    let mut game = TestGame::new(load_real_database());
    let members: Vec<i16> = MEMBER_SEEDS.iter().map(|no| game.id(no)).collect();
    let top4 = members.clone();

    let (kaho, below) = debut_with_top4(&mut game, top4);

    for &milled in &members {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "the mill itself still happens without a live card"
        );
    }
    assert!(game.state.player1.main_deck.cards.contains(&below));
    assert_eq!(
        game.state.mods.get_blade_modifier(kaho),
        0,
        "no live card among the four milled: no blade gain"
    );
}
