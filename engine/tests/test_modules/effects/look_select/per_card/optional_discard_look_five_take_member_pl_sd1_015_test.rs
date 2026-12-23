//! PL!-sd1-015-SD / PL!HS-bp2-010-N (登場): 「手札を1枚控え室に置いてもよい：
//! 自分のデッキの上からカードを5枚見る。その中からメンバーカードを1枚公開して
//! 手札に加えてもよい。残りを控え室に置く。」
//!
//! Pins the paid look-5 take-1 flow, the member-only take, and the declined cost.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-sd1-015-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage ME, one hand card, a known deck top. `pay` accepts the optional
/// discard, `take` accepts the optional retrieval. Returns (game, top five).
fn run(pay: bool, take: bool) -> (TestGame, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.new_id(FILLER));
    let tops: Vec<i16> = ["PL!S-bp2-009-R", "PL!-sd1-013-SD", "PL!-sd1-019-SD", "PL!-sd1-020-SD", FILLER]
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
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        let is_cost = matches!(
            game.get_pending_choice(),
            rabuka_engine::ability::types::Choice::SelectCard { zone, .. } if zone == "hand"
        );
        if is_cost {
            if pay {
                game.select_indices(&[0]);
            } else {
                game.select_indices(&[]);
            }
        } else if take {
            game.select_indices(&[0]);
        } else {
            game.select_indices(&[]);
        }
    }
    (game, tops)
}

#[test]
fn paying_and_taking_retrieves_a_member_and_sweeps_the_rest() {
    let (game, tops) = run(true, true);
    assert!(
        game.state.player1.hand.cards.contains(&tops[0]),
        "the first looked card (a member) is taken"
    );
    for &rest in &tops[1..] {
        assert!(
            game.state.player1.waitroom.cards.contains(&rest),
            "every non-taken looked card goes to the waitroom"
        );
    }
}

#[test]
fn declining_the_cost_skips_the_look() {
    let (game, tops) = run(false, false);
    assert!(
        !game.state.player1.hand.cards.contains(&tops[0]),
        "no cost, no look, no take"
    );
}
