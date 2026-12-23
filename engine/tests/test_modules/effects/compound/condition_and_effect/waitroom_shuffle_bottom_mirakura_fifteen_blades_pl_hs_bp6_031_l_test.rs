//! PL!HS-bp6-031-L (ライブ開始時): 「自分の控え室にあるすべてのメンバーカードを
//! シャッフルし、デッキの下に置いてもよい。これにより『みらくらぱーく！』の
//! カードを15枚以上デッキの下に置いた場合、ライブ終了時まで、自分のステージに
//! いる「安養寺姫芽」1人はブレード×3を得る。」
//!
//! Both sides of the 15-card gate and the optional decline.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!HS-bp6-031-L";
const HIME: &str = "PL!HS-PR-009-PR"; // 安養寺姫芽, みらくらぱーく！
// Three different みらくら prints so 15 physical instances stay inside the
// per-print copy pool (11) - one print alone cannot supply 15.
const MIRAKURA: [&str; 3] = ["PL!HS-PR-009-PR", "PL!HS-PR-005-PR", "PL!HS-PR-006-PR"];
const OTHER_MEMBER: &str = "PL!-sd1-010-SD";

/// Stage Hime, put `mirakura` みらくら members + fillers in the waitroom, fire.
/// `pay` selects the optional move's cards (accept) instead of declining.
fn run(mirakura: usize, pay: bool) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let hime = game.new_id(HIME);
    game.add_to_stage(MemberArea::Center, hime);
    for i in 0..mirakura {
        let id = game.new_id(MIRAKURA[i % MIRAKURA.len()]);
        game.state.player1.waitroom.cards.push(id);
    }
    for _ in 0..5 {
        let id = game.new_id(OTHER_MEMBER);
        game.state.player1.waitroom.cards.push(id);
    }
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway prompt chain: {:?}", game.pending_choice_summary());
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => {
                if pay {
                    // Take every offered card (the move is 「すべて」).
                    let offered = game
                        .get_pending_choice()
                        .clone();
                    if let rabuka_engine::ability::types::Choice::SelectCard { count, .. } = offered {
                        let n = (count as usize).max(1);
                        game.select_indices(&(0..n).collect::<Vec<_>>());
                    }
                } else {
                    game.select_indices(&[]);
                }
            }
            Some("SelectTarget") => {
                game.select_choice_option(if pay { 1 } else { 0 });
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    let _ = deck_before;
    (game, hime)
}

#[test]
fn fifteen_mirakura_cards_grant_three_blades() {
    let (game, hime) = run(15, true);
    assert_eq!(
        game.state.mods.get_blade_modifier(hime),
        3,
        "15 みらくら cards bottomed -> Hime gains 3 blades"
    );
}

#[test]
fn fourteen_mirakura_cards_grant_nothing() {
    let (game, hime) = run(14, true);
    assert_eq!(
        game.state.mods.get_blade_modifier(hime),
        0,
        "14 < 15 -> no blades"
    );
}

#[test]
fn declining_moves_nothing_and_grants_nothing() {
    let (game, hime) = run(15, false);
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        20,
        "declined: every waitroom card must stay in the waitroom"
    );
    assert_eq!(game.state.mods.get_blade_modifier(hime), 0);
}
