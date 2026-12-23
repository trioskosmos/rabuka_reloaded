//! PL!SP-pb1-005-P＋ / -R 葉月 恋 (ab#0, 登場):
//! 「自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。」
//!
//! The existing 葉月 恋 watcher tests pin that the placement happens (energy
//! zone +1) as a side effect of measuring the auto trigger. This file pins the
//! placement itself: the card comes from the ENERGY DECK and it lands WAITED
//! (the positional convention), which is the printed oddity.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KAHO: &str = "PL!SP-pb1-005-P＋"; // 葉月 恋, cost 13

#[test]
fn debut_places_one_energy_from_energy_deck_in_wait_state() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    // fill_energy_deck takes a 0-BASED player index: 0 = player1.
    fill_energy_deck(&mut game, 0, 1);
    game.give_energy(20); // cost 13 + spare active energy to observe
    let zone_before = game.state.player1.energy_zone.cards.len();
    let active_before = game.state.player1.energy_zone.active_count();
    let deck_before = game.state.player1.energy_deck.cards.len();
    assert_eq!(active_before, 20, "fixture: all given energy is active");
    assert_eq!(deck_before, 1, "fixture: one energy card in the energy deck");

    let kaho = game.id(KAHO);
    game.assert_card_identity(kaho, KAHO);
    game.assert_card_cost(kaho, 13);
    game.add_to_hand(kaho);
    game.play_to_stage(kaho, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 1,
        "the debut places exactly one energy card (paying a cost taps cards, \
         it never removes them from the zone)"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before - 1,
        "the placed card is taken from the energy deck"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 13,
        "the play cost is paid; the placed card must NOT be active \
         (ウェイト状態で置く)"
    );
}
