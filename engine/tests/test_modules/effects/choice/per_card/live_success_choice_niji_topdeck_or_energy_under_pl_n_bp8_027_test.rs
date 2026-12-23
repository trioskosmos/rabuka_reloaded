//! PL!N-bp8-027-L 秘密になれ僕らの夢 - ライブ成功時: choose one:
//!   * put 1 『虹ヶ咲』 card from your waitroom on top of your deck;
//!   * place 1 energy card from your energy deck under a 『虹ヶ咲』 member on
//!     your stage.
//!
//! This was the only card in the odd-ability sweep with zero test references.
//! It is also an Awakening Promise enabler (it stocks energy under a member),
//! so a fault here would silently starve AP decks too.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const JB: &str = "PL!N-bp8-027-L";
const NIJI: &str = "PL!N-sd1-004-SD";
const NON_NIJI: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "LL-E-001-SD";

/// Fire ab#0 (ライブ成功時) on a card directly.
fn trigger_success(game: &mut TestGame) {
    let jb = game.id(JB);
    game.state.player1.live_card_zone.cards.push(jb);
    let card = game.db.get_card(jb).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .expect("card should have a ライブ成功時 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(jb),
        None,
        None,
    );
    game.state.activating_card = Some(jb);
    game.state.process_pending_auto_abilities(&pid);
}

fn under_total(game: &TestGame) -> usize {
    game.state
        .player1
        .stage
        .under_cards
        .iter()
        .map(|v| v.len())
        .sum()
}

#[test]
fn option_one_puts_a_niji_waitroom_card_on_top() {
    let mut game = TestGame::new(load_real_database());
    let niji = game.new_id(NIJI);
    let non = game.new_id(NON_NIJI);
    game.state.player1.waitroom.cards.push(niji);
    game.state.player1.waitroom.cards.push(non);

    trigger_success(&mut game);
    assert!(game.has_pending_choice(), "the live-success choice must be offered");
    game.select_choice_option(0);

    if game.has_pending_choice() {
        // Only the 虹ヶ咲 card may be selectable.
        let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
        let selectable: Vec<_> = actions
            .iter()
            .filter(|a| {
                a.parameters
                    .as_ref()
                    .and_then(|p| p.card_indices.as_ref())
                    .is_some_and(|i| !i.is_empty())
            })
            .collect();
        assert_eq!(selectable.len(), 1, "exactly the 虹ヶ咲 card is selectable");
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(niji),
        "the 虹ヶ咲 waitroom card must be on top of the deck"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non),
        "the non-虹ヶ咲 card must stay in the waitroom"
    );
}

#[test]
fn option_two_places_energy_from_energy_deck_under_member() {
    let mut game = TestGame::new(load_real_database());
    let member = game.id(NIJI);
    game.state.player1.stage.stage = [member, -1, -1];
    let e = game.id(ENERGY);
    game.state.player1.energy_deck.cards.push(e);
    game.state.player1.energy_deck.cards.push(e);

    trigger_success(&mut game);
    assert!(game.has_pending_choice(), "the live-success choice must be offered");
    game.select_choice_option(1);

    if game.has_pending_choice() {
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        1,
        "exactly one energy card leaves the energy deck"
    );
    assert_eq!(under_total(&game), 1, "one energy card goes under the member");
}

#[test]
fn option_two_without_a_niji_member_places_nothing() {
    let mut game = TestGame::new(load_real_database());
    // No 虹ヶ咲 member on stage - only a non-虹ヶ咲 one.
    let member = game.id(NON_NIJI);
    game.state.player1.stage.stage = [member, -1, -1];
    let e = game.id(ENERGY);
    game.state.player1.energy_deck.cards.push(e);

    trigger_success(&mut game);
    assert!(game.has_pending_choice());
    game.select_choice_option(1);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        1,
        "no eligible member: the energy deck must be untouched"
    );
    assert_eq!(under_total(&game), 0, "no energy may go under a non-虹ヶ咲 member");
}

#[test]
fn option_one_without_a_niji_waitroom_card_moves_nothing() {
    let mut game = TestGame::new(load_real_database());
    let non = game.new_id(NON_NIJI);
    game.state.player1.waitroom.cards.push(non);
    let before_top = game.state.player1.main_deck.cards.first().copied();

    trigger_success(&mut game);
    assert!(game.has_pending_choice());
    game.select_choice_option(0);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        before_top,
        "no 虹ヶ咲 card in the waitroom: the deck top must not change"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non),
        "the non-虹ヶ咲 card must stay in the waitroom"
    );
}
