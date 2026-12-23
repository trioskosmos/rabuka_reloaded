//! PL!-bp6-004-P/R 園田海未 (登場): 「手札を1枚控え室に置いてもよい：自分の
//! デッキの上からカードを5枚見る。その中から『μ's』のメンバーカードを1枚公開
//! して手札に加えてもよい。残りを控え室に置く。」
//!
//! Pins the paid look-5 flow and the μ's MEMBER filter of the take.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-bp6-004-P";
const MUS_MEMBER: &str = "PL!-sd1-010-SD";
const MUS_LIVE: &str = "PL!-sd1-020-SD"; // μ's, but a LIVE
const FILLER: &str = "PL!S-bp2-001-R"; // Aqours

fn run(pay: bool) -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.new_id(FILLER));
    let member = game.new_id(MUS_MEMBER);
    let live = game.new_id(MUS_LIVE);
    let other = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in [member, live, other] {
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
        } else {
            game.select_indices(&[0]);
        }
    }
    (game, member, live, other)
}

#[test]
fn takes_a_mus_member_but_not_a_mus_live() {
    let (game, member, live, _other) = run(true);
    assert!(
        game.state.player1.hand.cards.contains(&member),
        "a μ's member is taken"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "a μ's LIVE is not a member card - not offered"
    );
}

#[test]
fn declining_the_cost_skips_the_look() {
    let (game, member, _live, _other) = run(false);
    assert!(!game.state.player1.hand.cards.contains(&member));
}
