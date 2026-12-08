//! 星空凛 `PL!-bp4-005-R＋` ab#0 (登場, idx 32) — 4-print family.
//!
//! 「登場：自分の控え室からコスト2以下のメンバーカードを1枚手札に加える。」
//!
//! Driven through the REAL debut (`play_to_stage`). The two filters are pinned
//! independently: `card_type: member_card` excludes the live card, and the
//! `cost_limit: 2` bound excludes a cost-4 member. Two cost-2 members are seeded
//! so the engine must prompt rather than resolving by "only one candidate".
//! A no-eligible-candidate run pins that the debut does not raise a prompt.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const RIN: &str = "PL!-bp4-005-R＋"; // 星空凛, cost 13
const CHEAP_A: &str = "PL!-sd1-002-SD"; // 絢瀬絵里, cost 2
const CHEAP_B: &str = "PL!-bp6-017-N"; // 小泉花陽, cost 2
const PRICEY: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, cost 4
const LIVE: &str = "PL!-bp4-025-L"; // ability-free live card
const FILLER: &str = "PL!-sd1-010-SD";

fn assert_cost_two_prompt(game: &TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            cost_limit,
            cost_limit_operator,
            card_type,
            ..
        } => {
            // The printed 控え室 is the state's `waitroom` but the choice zone
            // is canonically named "discard".
            assert_eq!(zone, "discard", "the recovery source is the waitroom");
            assert_eq!(*count, 1, "コスト2以下のメンバーカードを1枚");
            assert_eq!(cost_limit, &Some(2), "the printed cost bound is 2");
            assert_eq!(
                cost_limit_operator.as_deref(),
                Some("<="),
                "2以下 — exactly 2 qualifies"
            );
            assert_eq!(
                card_type.as_deref(),
                Some("member_card"),
                "live cards are not legal picks"
            );
        }
        _other => panic!(
            "expected a cost-filtered waitroom SelectCard, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn debut_takes_one_cost_two_member_and_leaves_cost_four_and_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let cheap_a = game.id(CHEAP_A);
    let cheap_b = game.id(CHEAP_B);
    let pricey = game.id(PRICEY);
    let live = game.id(LIVE);
    game.assert_card_cost(cheap_a, 2);
    game.assert_card_cost(cheap_b, 2);
    game.assert_card_cost(pricey, 4);

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let rin = game.id(RIN);
    game.state.player1.waitroom.cards.extend([cheap_a, cheap_b, pricey, live]);
    game.add_to_hand(rin);
    game.give_energy(20);
    game.play_to_stage(rin, MemberArea::Center);
    assert_cost_two_prompt(&game);

    // Waitroom order: [cheap_a, cheap_b, pricey, live]. Take exactly cheap_a.
    game.select_indices(&[0]);

    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&cheap_a), "the selected cost-2 member joins the hand");
    assert!(!hand.contains(&cheap_b), "1枚 — the second cost-2 member stays");
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&cheap_b), "only one member is taken");
    assert!(wr.contains(&pricey), "cost 4 exceeds コスト2以下");
    assert!(wr.contains(&live), "a live card is not a member card");
}

#[test]
fn no_cost_two_member_means_no_prompt_and_no_recovery() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pricey = game.id(PRICEY);
    let live = game.id(LIVE);

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let rin = game.id(RIN);
    game.state.player1.waitroom.cards.extend([pricey, live]);
    game.add_to_hand(rin);
    game.give_energy(20);
    let hand_before = game.state.player1.hand.cards.len();
    game.play_to_stage(rin, MemberArea::Center);

    assert!(
        !game.has_pending_choice(),
        "no legal cost<=2 member: the debut must not ask an empty question"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "the play itself consumes Rin; no card is recovered from an empty pool"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        2,
        "both non-qualifying cards stay in the waitroom"
    );
}
