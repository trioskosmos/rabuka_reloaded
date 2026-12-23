//! Shared ability idx 2 (22 prints, e.g. PL!-sd1-011-PR 絢瀬絵里, PL!HS-PR-001-PR
//! 日野下花帆): 登場 - 「手札を1枚控え室に置いてもよい：自分のデッキの上から
//! カードを3枚見る。その中から1枚を手札に加え、残りを控え室に置く。」
//!
//! Pins the paid look-3 take-1 flow and the declined-cost path.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-sd1-011-PR";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage ME, one hand card, a known deck top. `pay` accepts the optional
/// discard; returns (game, top three deck ids).
fn run(pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.new_id(FILLER));
    let tops: Vec<i16> = ["PL!-sd1-013-SD", "PL!-sd1-019-SD", "PL!-sd1-020-SD"]
        .iter()
        .map(|no| game.new_id(no))
        .collect();
    game.state.player1.main_deck.cards.clear();
    for &id in &tops {
        game.state.player1.main_deck.cards.push(id);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    }

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    if game.has_pending_choice() {
        if pay {
            game.select_indices(&[0]);
        } else {
            game.select_indices(&[]);
        }
    }
    if pay && game.has_pending_choice() {
        game.select_indices(&[0]); // take the first looked card
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, tops)
}

#[test]
fn paying_takes_one_of_three_and_discards_the_rest() {
    let waitroom_base = {
        let mut g = TestGame::new(load_real_database());
        fill_decks_default(&mut g);
        g.state.player1.waitroom.cards.len()
    };
    let (game, tops) = run(true);
    assert!(
        game.state.player1.hand.cards.contains(&tops[0]),
        "the first looked card is taken"
    );
    // one discarded cost card + two looked remainders
    assert_eq!(
        game.state.player1.waitroom.cards.len() - waitroom_base,
        3,
        "cost card + the two non-taken looked cards"
    );
}

#[test]
fn declining_the_cost_skips_the_look() {
    let (game, tops) = run(false);
    assert!(
        !game.state.player1.hand.cards.contains(&tops[0]),
        "no cost, no look, no take"
    );
}
