//! PL!S-pb2-002-PP 桜坂しずく - 起動/ターン1回:
//! put up to 2 『Aqours』 live cards from your waitroom on the bottom of your
//! deck in any order: for each card put there this way, activate 1 energy.
//!
//! Same machinery as Awakening Promise: an any-number cost chain whose
//! per-unit payoff counts only the cards moved BY THIS cost
//! (`previous_moved_cards`). Faults to look for: counting pre-existing
//! deck-bottom cards, counting non-Aqours cards, activating energy that was
//! not waited, or activating for a declined cost.
use crate::helpers::*;

const SHIZUKU: &str = "PL!S-pb2-002-PP";
const AQOURS_LIVE: &str = "PL!S-bp3-022-L"; // Aqours live (score 5)
const NIJI_LIVE: &str = "PL!N-bp3-025-L"; // 虹ヶ咲 live - NOT Aqours
const ENERGY: &str = "LL-E-001-SD";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let card = game.id(SHIZUKU);
    game.state.player1.stage.stage[1] = card;
    (game, card)
}

/// WAIT energy (appended after the active prefix, per the zone convention).
fn give_wait_energy(game: &mut TestGame, n: usize) {
    for _ in 0..n {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.cards.push(e);
    }
}

fn active_count(game: &TestGame) -> usize {
    game.state.player1.energy_zone.active_count() as usize
}

/// Answer the any-number discard prompt with `picks` selections, then Done.
fn pay(game: &mut TestGame, picks: usize) {
    let mut left = picks;
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") if left > 0 => {
                game.select_indices(&[0]);
                left -= 1;
            }
            Some("SelectCard") => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
}

#[test]
fn two_aqours_lives_moved_activate_two_energy() {
    let (mut game, card) = setup();
    let aq1 = game.new_id(AQOURS_LIVE);
    let aq2 = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(aq1);
    game.state.player1.waitroom.cards.push(aq2);
    give_wait_energy(&mut game, 2);
    assert_eq!(active_count(&game), 0, "precondition: both energy cards are waited");

    game.activate_ability(card);
    pay(&mut game, 2);

    assert_eq!(active_count(&game), 2, "2 cards moved → 2 energy activated");
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "both Aqours live cards left the waitroom"
    );
    let bottom = &game.state.player1.main_deck.cards
        [game.state.player1.main_deck.cards.len() - 2..];
    assert!(bottom.contains(&aq1) && bottom.contains(&aq2), "both went to the deck bottom");
}

#[test]
fn one_card_moved_activates_one_energy() {
    let (mut game, card) = setup();
    let aq1 = game.new_id(AQOURS_LIVE);
    let aq2 = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(aq1);
    game.state.player1.waitroom.cards.push(aq2);
    give_wait_energy(&mut game, 2);

    game.activate_ability(card);
    pay(&mut game, 1);

    assert_eq!(active_count(&game), 1, "1 card moved → exactly 1 energy activated");
    assert_eq!(game.state.player1.waitroom.cards.len(), 1, "one live stays in the waitroom");
}

#[test]
fn declining_activates_nothing() {
    let (mut game, card) = setup();
    let aq1 = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(aq1);
    give_wait_energy(&mut game, 1);

    game.activate_ability(card);
    pay(&mut game, 0);

    assert_eq!(active_count(&game), 0, "declined cost → no energy activated");
    assert_eq!(game.state.player1.waitroom.cards.len(), 1, "nothing moved");
}

#[test]
fn non_aqours_lives_are_not_selectable() {
    let (mut game, card) = setup();
    let niji = game.new_id(NIJI_LIVE);
    game.state.player1.waitroom.cards.push(niji);
    give_wait_energy(&mut game, 1);

    game.activate_ability(card);
    // Only Done is offered: there is no selectable Aqours live card.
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
    assert!(selectable.is_empty(), "a non-Aqours live must not be selectable");
    pay(&mut game, 0);
    assert_eq!(active_count(&game), 0);
    assert_eq!(game.state.player1.waitroom.cards.len(), 1);
}

/// The per-unit count is what THIS cost moved: Aqours lives already on
/// the deck bottom must not inflate the activation.
#[test]
fn preexisting_deck_bottom_cards_do_not_count() {
    let (mut game, card) = setup();
    let old1 = game.new_id("PL!S-bp3-022-L");
    let old2 = game.new_id("PL!S-pb1-023-L");
    let aq = game.new_id("PL!S-bp2-019-L");
    assert!(old1 != old2 && old2 != aq && old1 != aq, "distinct card ids");
    game.state.player1.main_deck.cards.push(old1);
    game.state.player1.main_deck.cards.push(old2);
    game.state.player1.waitroom.cards.push(aq);
    give_wait_energy(&mut game, 2);

    game.activate_ability(card);
    pay(&mut game, 1);

    assert_eq!(
        active_count(&game),
        1,
        "only the 1 card moved by this cost counts, not the 2 already on the bottom"
    );
}

/// More cards moved than waited energy: activates what exists, never more.
#[test]
fn activation_is_capped_by_waited_energy() {
    let (mut game, card) = setup();
    let aq1 = game.new_id(AQOURS_LIVE);
    let aq2 = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(aq1);
    game.state.player1.waitroom.cards.push(aq2);
    give_wait_energy(&mut game, 1);

    game.activate_ability(card);
    pay(&mut game, 2);

    assert_eq!(active_count(&game), 1, "only 1 waited energy exists");
}

/// Exactly ONE Aqours live in the waitroom: 「2枚まで」 makes a 1-card payment
/// legal, so the prompt must appear and the card must activate 1 energy.
/// Before the availability fix the activation was silently refused (no prompt,
/// no move, no energy).
#[test]
fn one_available_card_still_offers_the_payment() {
    let (mut game, card) = setup();
    let aq = game.new_id(AQOURS_LIVE);
    game.state.player1.waitroom.cards.push(aq);
    give_wait_energy(&mut game, 2);

    game.activate_ability(card);
    assert!(
        game.has_pending_choice(),
        "a single matching card is a legal partial payment: the prompt must appear"
    );
    pay(&mut game, 1);

    assert_eq!(active_count(&game), 1, "1 card moved → 1 energy activated");
    assert_eq!(game.state.player1.waitroom.cards.len(), 0, "the card moved");
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(aq),
        "the moved card is on the deck bottom"
    );
}
