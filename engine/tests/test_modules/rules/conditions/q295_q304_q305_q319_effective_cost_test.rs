//! Q295 / Q305 — a cost CHANGED by a 常時 ability is what later cost auras
//! price against.
//!
//! * Q295 — Chisato's −2 applies to `LL-bp2-001-R＋` once its own hand-size
//!   aura has brought it to 10; an 11-card hand then costs 8, not 10.
//! * Q305 — the same −2 applies to `LL-bp7-001-R＋` after its play-time clause
//!   sets the cost to 10; again 8, not 10.
//!
//! Q304 / Q319 (baton watchers reading the effective cost) are pinned in the
//! two baton test files that already own the proven fixture.

use crate::helpers::*;
use rabuka_engine::ability::util::compute_play_cost;

const CHISATO: &str = "PL!SP-bp5-003-R＋";
const HAND_TRIPLE: &str = "LL-bp2-001-R＋"; // printed 20, hand-size aura → 10
const COST_SET_TRIPLE: &str = "LL-bp7-001-R＋"; // printed 15, play-time set → 10
const FILLER: &str = "PL!-sd1-010-SD";

fn game_with_chisato() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chisato = game.id(CHISATO);
    game.assert_card_identity(chisato, CHISATO);
    game.state.player1.stage.stage = [chisato, -1, -1];
    game
}

#[test]
fn q295_eleven_card_hand_and_chisato_make_the_triple_cost_eight() {
    let mut game = game_with_chisato();
    let triple = game.id(HAND_TRIPLE);
    game.assert_card_identity(triple, HAND_TRIPLE);
    assert_eq!(game.db.get_card(triple).and_then(|c| c.cost), Some(20));
    // 11 cards in hand INCLUDING the played card → 10 other cards → −10.
    game.state.player1.hand.cards.push(triple);
    for _ in 0..10 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.state.recalculate_constants();
    assert_eq!(
        game.state.player1.hand.cards.len(),
        11,
        "precondition: 11-card hand"
    );
    assert_eq!(
        compute_play_cost(&game.state, triple, &game.db),
        8,
        "Q295: 20 − 10 (other hand cards) − 2 (Chisato, whose cost_limit:10 \
         must read the EFFECTIVE cost 10) = 8"
    );
}

#[test]
fn q295_control_without_chisato_the_triple_costs_ten() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let triple = game.id(HAND_TRIPLE);
    game.state.player1.hand.cards.push(triple);
    for _ in 0..10 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.state.recalculate_constants();
    assert_eq!(compute_play_cost(&game.state, triple, &game.db), 10);
}

#[test]
fn q305_chisato_discount_applies_to_a_play_time_cost_ten_triple() {
    let mut game = game_with_chisato();
    let triple = game.id(COST_SET_TRIPLE);
    game.assert_card_identity(triple, COST_SET_TRIPLE);
    assert_eq!(game.db.get_card(triple).and_then(|c| c.cost), Some(15));
    // The printed 常時 sets the play cost to 10 when the three named cards were
    // discarded; model that state directly so the cost arithmetic is isolated.
    game.state.mods.set_cost_modifier(triple, 10);
    assert_eq!(game.db.get_card(triple).and_then(|c| c.cost), Some(15));
    assert_eq!(game.state.mods.get_cost_modifier_set(triple), Some(10));
    // PL!S-bp7-005 has P / P+ / R+ / SEC prints but NO bare "-R". Using the
    // nonexistent literal silently fell back to another print. Use a real one
    // and pin identity so a transposition fails loudly.
    let named = game.new_id("PL!S-bp7-005-R＋");
    game.assert_card_identity(named, "PL!S-bp7-005-R＋");
    game.state.player1.hand.cards.push(named);
    assert_eq!(
        compute_play_cost(&game.state, triple, &game.db),
        8,
        "Q305: the 10 set by the play-time clause is the cost Chisato's \
         `cost_limit: 10` must compare against"
    );
}
