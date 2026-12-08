//! 村野さやか `PL!HS-bp2-002-R＋` ab#0 (登場, idx 57) — 4-print family.
//!
//! 「登場：自分の控え室からコスト2以下のメンバーカードを2枚まで手札に加える。」
//!
//! Driven through a REAL debut (`play_to_stage`). An older test dispatches the
//! same ability with a direct `trigger_auto_ability` call, which the ratchet's
//! per-file scan cannot name; this file supplies a genuine phase-driven walk.
//! The prompt's `cost_limit <= 2`, `member_card` type and 「2枚まで」 upper
//! bound are pinned, with a cost-4 member and a live card as distractors.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SAYAKA: &str = "PL!HS-bp2-002-R＋"; // 村野さやか, cost 13
const CHEAP_A: &str = "PL!HS-PR-014-PR"; // 日野下花帆, cost 2
const CHEAP_B: &str = "PL!-sd1-002-SD"; // 絢瀬絵里, cost 2
const PRICEY: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, cost 4
const LIVE: &str = "PL!-bp4-025-L"; // ability-free live card
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    sayaka: i16,
    cheap_a: i16,
    cheap_b: i16,
    pricey: i16,
    live: i16,
}

/// Waitroom order: [cost2 A, cost4, live, cost2 B] — the two eligible cards
/// are not adjacent, so a filter that merely takes the first two entries
/// would land on the wrong cards.
fn stage_sayaka(waitroom: &[i16]) -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    let cheap_a = game.id(CHEAP_A);
    let cheap_b = game.id(CHEAP_B);
    let pricey = game.id(PRICEY);
    let live = game.id(LIVE);
    game.assert_card_cost(cheap_a, 2);
    game.assert_card_cost(cheap_b, 2);
    game.assert_card_cost(pricey, 4);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.waitroom.cards.extend_from_slice(waitroom);
    game.add_to_hand(sayaka);
    game.give_energy(20);
    Fixture { game, sayaka, cheap_a, cheap_b, pricey, live }
}

fn assert_up_to_two_prompt(game: &TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            cost_limit,
            cost_limit_operator,
            card_type,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "discard", "控え室 is the choice zone `discard`");
            assert_eq!(*count, 2, "2枚まで — the maximum is two");
            assert_eq!(cost_limit, &Some(2), "コスト2以下");
            assert_eq!(cost_limit_operator.as_deref(), Some("<="), "2以下");
            assert_eq!(card_type.as_deref(), Some("member_card"), "メンバーカードのみ");
            assert!(*allow_skip, "まで — taking fewer than two is legal");
        }
        _other => panic!(
            "expected an up-to-two cost-filtered SelectCard, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn debut_takes_up_to_two_cost_two_members_and_leaves_pricey_and_live() {
    let f = stage_sayaka(&[]);
    let Fixture { mut game, sayaka, cheap_a, cheap_b, pricey, live } = f;
    game.state.player1.waitroom.cards.extend([cheap_a, pricey, live, cheap_b]);

    game.play_to_stage(sayaka, MemberArea::Center);
    assert_up_to_two_prompt(&game);
    // The filtered candidate list is [cheap_a, cheap_b]; take both.
    game.select_indices(&[0, 1]);

    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 2, "2枚まで — exactly two cards join the hand");
    assert!(hand.contains(&cheap_a));
    assert!(hand.contains(&cheap_b));
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&pricey), "コスト2以下 — the cost-4 member stays");
    assert!(wr.contains(&live), "メンバーカード — the live card stays");
}

#[test]
fn up_to_two_allows_taking_only_one() {
    let f = stage_sayaka(&[]);
    let Fixture { mut game, sayaka, cheap_a, cheap_b, pricey, live } = f;
    game.state.player1.waitroom.cards.extend([cheap_a, pricey, live, cheap_b]);

    game.play_to_stage(sayaka, MemberArea::Center);
    assert_up_to_two_prompt(&game);
    game.select_indices(&[0]);

    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 1, "2枚まで — one is a legal answer to the prompt");
    assert!(hand.contains(&cheap_a));
    assert!(game.state.player1.waitroom.cards.contains(&cheap_b));
}

#[test]
fn no_eligible_member_means_no_prompt_and_no_recovery() {
    let f = stage_sayaka(&[]);
    let Fixture { mut game, sayaka, pricey, live, .. } = f;
    game.state.player1.waitroom.cards.extend([pricey, live]);

    game.play_to_stage(sayaka, MemberArea::Center);

    assert!(
        !game.has_pending_choice(),
        "no eligible member must not raise an empty selection prompt"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "nothing is recovered from an ineligible-only waitroom"
    );
}
