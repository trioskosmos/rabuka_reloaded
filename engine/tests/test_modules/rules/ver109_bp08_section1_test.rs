//! Section 1 of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs` (T6,
//! final extraction; the mega-file is retired): PL!N-bp8-005-P hand-cost
//! +1 per card in own energy deck. Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const AI_COST: &str = "PL!N-bp8-005-P"; // cost 10, ab#0: energy-deck cost add
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 1. PL!N-bp8-005-P — cost +1 per energy deck card (as written: 増える, ADD)
// ---------------------------------------------------------------------------

#[test]
fn hand_cost_adds_one_per_energy_deck_card() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    game.add_to_hand(ai);

    // Empty energy deck: printed cost only.
    game.state.recalculate_constants();
    let cost0 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost0, 10,
        "with an empty energy deck the play cost is the printed 10"
    );

    // Three cards in the energy deck: +3.
    fill_energy_deck(&mut game, 0, 3);
    game.state.recalculate_constants();
    let cost3 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost3, 13,
        "each energy deck card adds exactly 1 to the hand cost (増える is ADD, not subtract)"
    );

    // Eight MORE cards: `fill_energy_deck` APPENDS, so the deck now holds
    // 3 + 8 = 11 cards. Pin that before reading the cost, otherwise the
    // assertion silently tests a different board than its message claims.
    fill_energy_deck(&mut game, 0, 8);
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        11,
        "fill_energy_deck is additive: 3 + 8 = 11 energy deck cards"
    );
    game.state.recalculate_constants();
    let cost11 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(cost11, 21, "11 energy deck cards total → 10 + 11");
}

#[test]
fn energy_deck_cost_add_stays_in_hand_only() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    // `play_to_stage` is a real main-phase action: the card must be in hand
    // and its cost 10 must be payable.
    game.add_to_hand(ai);
    game.give_energy(12);

    // On the stage the 常時 condition (手札にある) does not hold.
    game.play_to_stage(ai, MemberArea::Center);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_cost_modifier(ai),
        0,
        "the per-unit cost add is a hand-only aura"
    );
}

#[test]
fn energy_deck_cost_add_is_per_player() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    game.add_to_hand(ai);
    // Only P2's energy deck is filled — P1's copy must not grow.
    fill_energy_deck(&mut game, 1, 4);
    game.state.recalculate_constants();
    let cost = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost, 10,
        "the opponent's energy deck must not inflate MY hand cost"
    );
}

// Section 25 (PL!N-bp8-030-L Stay) moved to `ver109_bp08_stay_test.rs`.
