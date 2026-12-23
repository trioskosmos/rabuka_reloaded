//! `PL!-bp3-003-P` 南 ことり ab#0 (登場):
//!
//!   このメンバーをウェイトにしてもよい：自分の控え室から『μ's』の
//!   メンバーカードを1枚手札に加える。
//!
//! Pinned: the cost is OPTIONAL self-wait; the recovery is filtered to 『μ's』
//! member cards (a non-μ's member in the same 控え室 is never taken), and
//! declining the cost leaves the member active with the 控え室 untouched.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KOTORI: &str = "PL!-bp3-003-P";
/// Two distinct 『μ's』 members, so the recovery prompt is a real choice.
const MUS_A: &str = "PL!-sd1-001-SD";
const MUS_B: &str = "PL!-sd1-003-SD";
/// Aqours member — must never be offered by the 『μ's』 filter.
const NON_MUS: &str = "PL!S-sd1-001-SD";

fn pay_optional_cost(game: &mut TestGame) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. }
            if target.starts_with("pay_optional_cost") || target == "conditional_optional" =>
        {
            game.select_option(1); // pay
        }
        other => panic!(
            "expected the optional self-wait cost gate, got {other:?}\n{}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn paying_the_self_wait_recovers_a_mus_member_only() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let mus_a = game.new_id(MUS_A);
    let mus_b = game.new_id(MUS_B);
    let non_mus = game.new_id(NON_MUS);
    // Non-μ's FIRST, so a dropped group filter would visibly take it.
    game.state.player1.waitroom.cards.push(non_mus);
    game.state.player1.waitroom.cards.push(mus_a);
    game.state.player1.waitroom.cards.push(mus_b);
    game.add_to_hand(kotori);
    game.give_energy(11);

    game.play_to_stage(kotori, MemberArea::Center);
    pay_optional_cost(&mut game);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "two eligible μ's members → the recovery asks which one: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "the accepted cost waits this member"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(
        hand.iter().filter(|id| **id == mus_a || **id == mus_b).count(),
        1,
        "exactly one 『μ's』 member reached the hand"
    );
    assert!(
        !hand.contains(&non_mus),
        "the Aqours member is filtered out of the 『μ's』 recovery"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non_mus),
        "and stays in the 控え室"
    );
    assert_eq!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .filter(|id| **id == mus_a || **id == mus_b)
            .count(),
        1,
        "the other μ's candidate stays behind"
    );
}

#[test]
fn declining_the_self_wait_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let mus = game.new_id(MUS_A);
    game.state.player1.waitroom.cards.push(mus);
    game.add_to_hand(kotori);
    game.give_energy(11);

    game.play_to_stage(kotori, MemberArea::Center);
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. }
            if target.starts_with("pay_optional_cost") || target == "conditional_optional" =>
        {
            game.select_option(0); // skip
        }
        other => panic!("expected the optional self-wait cost gate, got {other:?}"),
    }
    game.drain_choices_strict(&[], &[]);

    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "declined: the member stays active"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&mus),
        "declined: nothing is recovered"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mus),
        "declined: no card entered the hand"
    );
}

#[test]
fn with_no_mus_member_the_paid_cost_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    let non_mus = game.new_id(NON_MUS);
    game.state.player1.waitroom.cards.push(non_mus);
    game.add_to_hand(kotori);
    game.give_energy(11);

    game.play_to_stage(kotori, MemberArea::Center);
    pay_optional_cost(&mut game);
    // No eligible target: the effect must resolve without a prompt.
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "Q145: the optional self-wait is payable even when nothing can be recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non_mus),
        "the non-μ's member is never taken"
    );
}
