//! PL!SP-bp4-026-L / -SRL Wish Song ab#1 (ライブ成功時):
//! 自分のエネルギーが11枚以上ある場合、カードを2枚引き、手札を1枚控え室に置く。
//!
//! ab#0 (five distinct 『Liella!』 revealed → score +1) is pinned by
//! `revealed_distinct_liella_score_test.rs`; ab#1 had no coverage. The condition
//! is a card-count comparison on the energy ZONE (>= 11), and the effect is a
//! mandatory sequential [draw 2, discard 1] - exercised here at the boundary,
//! above it, and one below.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!SP-bp4-026-L";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Wish Song in the live zone, fill a deep deck, and give `energy`
/// active energy cards.
fn setup(energy: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    }
    game.give_energy(energy);
    (game, live)
}

/// Fire ab#1 specifically: ab#0 shares the ライブ成功時 trigger.
fn fire_ab1(game: &mut TestGame, live: i16) {
    fire_trigger_nth(game, live, AbilityTrigger::LiveSuccess, "ライブ成功時", 1);
}

#[test]
fn eleven_energy_draws_two_and_discards_one() {
    let (mut game, live) = setup(11);
    // Mark the two top cards so the draws are attributable, not just "the deck shrank".
    let top_a = game.new_id(FILLER);
    let top_b = game.new_id(FILLER);
    game.state.player1.main_deck.cards.insert(0, top_b);
    game.state.player1.main_deck.cards.insert(0, top_a);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    fire_ab1(&mut game, live);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 2,
        "カードを2枚引き"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top_a),
        "the first top card reached hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top_b),
        "the second top card reached hand"
    );
    // The discard is mandatory: it must be a real prompt, answered by identity.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "手札を1枚控え室に置く is a mandatory hand pick"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 2 - 1,
        "net +1: drew 2, discarded exactly 1"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 1,
        "exactly one card reached the waitroom"
    );
}

#[test]
fn ten_energy_does_nothing() {
    let (mut game, live) = setup(10);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    fire_ab1(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "10 < 11 → the whole sequential is skipped, no prompt"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before, "no draw");
    assert_eq!(game.state.player1.hand.cards.len(), hand_before, "no draw");
    assert_eq!(game.state.player1.waitroom.cards.len(), waitroom_before, "no discard");
}

#[test]
fn twelve_energy_still_fires() {
    let (mut game, live) = setup(12);
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_ab1(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 2,
        "11枚以上 is a floor, not an equality: 12 also draws 2"
    );
}
