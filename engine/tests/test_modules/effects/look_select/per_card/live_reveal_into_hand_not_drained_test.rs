//! PL!SP-bp1-005-R 葉月 恋 — {{登場}}手札を1枚控え室に置いてもよい：自分のデッキの
//! 上からカードを5枚見る。その中から『Liella!』のカードを1枚まで**公開して手札に
//! 加えて**もよい。残りを控え室に置く。
//!
//! `game_state.revealed_cards` is not "the cards that were yelled". It is "the
//! cards the UI should show as revealed", and a reveal that does not MOVE a card
//! lands in it too. 「公開して手札に加える」 is exactly that: the card is
//! registered as revealed and then put into hand, so it is in a zone the whole
//! time.
//!
//! `execute_performance_phase` used to rebuild the resolution zone from
//! `revealed_cards` wholesale and let `check_live_success` drain it to the
//! waitroom. Every such in-place reveal therefore produced a phantom duplicate:
//! the original stayed in hand while a second copy was pushed into the waitroom.
//! The arena's card-conservation gate found it on a real game —
//! `card 2903: expected 1, found 2 at ["p1.hand", "p1.waitroom"]` — with 恋 on
//! stage and `PL!SP-pb2-022-R` the card she revealed into hand.
//!
//! Both halves are pinned: the in-place reveal must NOT be drained, and a card
//! that really was yelled off the deck still MUST be.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const REN: &str = "PL!SP-bp1-005-R";
/// Ability-free live card, so nothing but the reconcile step can move cards.
const LIVE: &str = "PL!-sd1-020-SD";
/// 澁谷かのん — the only 『Liella!』 card in the look window.
const PICK: &str = "PL!SP-bp1-012-N";
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    ren: i16,
    pick: i16,
}

fn setup() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ren = game.id(REN);
    let pick = game.id(PICK);
    let filler = game.id(FILLER);
    let live = game.id(LIVE);
    game.state.player1.stage.stage[0] = ren;
    // The look reads the top of the deck, and `pick` is the only 『Liella!』
    // card in that window, so "take the first option" takes `pick`.
    game.state.player1.main_deck.cards.insert(0, pick);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // One disposable hand card to pay 「手札を1枚控え室に置いてもよい」.
    game.state.player1.hand.cards.push(filler);
    game.state.player1.live_card_zone.cards.push(live);
    Fixture { game, ren, pick }
}

/// Fire 恋's debut and resolve it, taking the first option at every step so the
/// 『Liella!』 card is revealed and added to hand.
fn resolve_debut(game: &mut TestGame, ren: i16) {
    fire_trigger(game, ren, AbilityTrigger::Debut, "登場");
    game.drain_choices_taking(&["SelectCard"]);
}

#[test]
fn reveal_into_hand_is_not_drained_to_the_waitroom_by_the_live() {
    let Fixture {
        mut game,
        ren,
        pick,
    } = setup();
    resolve_debut(&mut game, ren);

    // Precondition, and it is the whole point: the card is revealed AND held.
    // If the parser ever stops emitting `reveal: true` on this select, the test
    // must fail here rather than pass vacuously.
    assert!(
        game.state.revealed_cards.contains(&pick),
        "「公開して手札に加える」 must register the card as revealed"
    );
    assert!(
        game.state.player1.hand.cards.contains(&pick),
        "the revealed card must be in hand"
    );

    // Run the first attacker's performance — the phase that reconciles
    // `revealed_cards` into the resolution zone and drains it.
    game.advance_to_phase(Phase::SecondAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        game.state.player1.hand.cards.contains(&pick),
        "the card was added to hand; the live must not take it away"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&pick),
        "the card is still in hand, so a copy must not be in the waitroom: \
         `revealed_cards` holds reveals that never left their zone, and draining \
         them duplicates the card"
    );
}

/// The guard for the fix above: it must not be implemented by simply not
/// draining. A card that really was yelled is off the deck and in no zone, so
/// it still has to reach the waitroom.
#[test]
fn yelled_cards_still_reach_the_waitroom() {
    let Fixture { mut game, .. } = setup();
    let deck_before: Vec<i16> = game.state.player1.main_deck.cards.to_vec();
    assert!(
        !deck_before.is_empty(),
        "fixture must stock the deck or there is no yell to test"
    );

    game.advance_to_phase(Phase::SecondAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .any(|card| deck_before.contains(card)),
        "a yelled deck card must still be drained to the waitroom"
    );
}
