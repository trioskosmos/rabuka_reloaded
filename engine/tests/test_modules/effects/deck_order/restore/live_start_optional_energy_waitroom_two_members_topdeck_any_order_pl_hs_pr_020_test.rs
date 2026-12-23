//! `PL!HS-PR-020-PR` 徒町小鈴 ab#0 (ライブ開始時):
//!
//!   {{E}}支払ってもよい：自分の控え室にあるメンバーカード2枚を
//!   好きな順番でデッキの一番上に置く。
//!
//! Pinned: the energy cost is OPTIONAL; the move takes exactly TWO MEMBER
//! cards (a live card in the same 控え室 is filtered out); and the
//! 「好きな順番で」 order prompt decides the final top-of-deck sequence, not
//! the order the cards were selected in.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_setup::ActionType;

const SUZU: &str = "PL!HS-PR-020-PR";

fn setup() -> (TestGame, i16, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let suzu = game.id(SUZU);
    game.assert_card_identity(suzu, SUZU);
    fill_decks_default(&mut game);
    game.state.player1.live_card_zone.cards.push(suzu);
    game.give_energy(2);
    let member_a = game.new_id("PL!-sd1-010-SD");
    let member_b = game.new_id("PL!S-sd1-001-SD");
    let non_member = game.new_id("PL!-sd1-020-SD"); // live card
    game.state.player1.waitroom.cards.push(member_a);
    game.state.player1.waitroom.cards.push(member_b);
    game.state.player1.waitroom.cards.push(non_member);
    (game, suzu, member_a, member_b, non_member)
}

fn pay_optional_energy(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. }
            if target.starts_with("pay_optional_cost") || target == "conditional_optional" =>
        {
            game.select_option(if pay { 1 } else { 0 });
        }
        other => panic!(
            "expected the optional energy cost gate, got {other:?}\n{}",
            game.pending_choice_summary()
        ),
    }
}

/// Answer the 「好きな順番で」 prompt with the LAST card of the engine's order
/// pool and return that pool.
///
/// The pool (`looked_at_cards`) is the engine's own candidate order, and the
/// prompt's generated actions expose a candidate's pool position through
/// `parameters.card_id` (the contract `live_success_look_three_reorder_any_order_test`
/// pins). Answering with the last card makes the assertion below discriminate:
/// the resulting deck order must be the ANSWER's, not the pool's.
fn answer_order_with_last_and_return_pool(game: &mut TestGame) -> Vec<i16> {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => assert_eq!(target, "order"),
        other => panic!("expected the order prompt, got {other:?}"),
    }
    let pool: Vec<i16> = game.state.looked_at_cards.to_vec();
    assert!(pool.len() > 1, "the order prompt needs at least two cards");
    let pick = pool.len() - 1;
    let actions = game.generated_actions();
    let offered = actions
        .iter()
        .position(|a| {
            a.action_type == ActionType::ChoiceDecision
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(pick as i16)
        })
        .unwrap_or_else(|| panic!("pool position {pick} must be offered for ordering"));
    game.select_generated(offered);
    pool
}

#[test]
fn paying_energy_topdecks_two_members_in_the_chosen_order() {
    let (mut game, suzu, member_a, member_b, non_member) = setup();
    let deck_before = game.state.player1.main_deck.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, suzu);
    pay_optional_energy(&mut game, true);

    // Exactly two member cards are candidates, so they are taken whole and the
    // only remaining prompt is the placement order.
    let pool = answer_order_with_last_and_return_pool(&mut game);
    // The last card is fixed by the first answer; nothing may remain.
    game.drain_choices_strict(&[], &[]);

    assert!(
        pool.contains(&member_a) && pool.contains(&member_b),
        "both member cards are in the order pool, got {pool:?}"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "the optional {{E}} cost consumed one active energy"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before + 2,
        "both members moved onto the deck"
    );
    assert_eq!(
        &game.state.player1.main_deck.cards[..2],
        &[pool[1], pool[0]],
        "the order answer names the group TOP-to-BOTTOM: picking the pool's last \
         card first must put it at index 0, not preserve the pool order"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non_member),
        "the live card is not a member card and stays in the 控え室"
    );
}

#[test]
fn declining_the_energy_cost_moves_nothing() {
    let (mut game, suzu, member_a, member_b, _non_member) = setup();
    let deck_before = game.state.player1.main_deck.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();

    fire_live_start(&mut game, suzu);
    pay_optional_energy(&mut game, false);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "declined: energy untouched"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "declined: deck untouched"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member_a)
            && game.state.player1.waitroom.cards.contains(&member_b),
        "declined: both members stay in the 控え室"
    );
}
