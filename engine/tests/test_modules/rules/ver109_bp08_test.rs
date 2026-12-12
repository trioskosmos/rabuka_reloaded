//! ver.1.09 / BP08 end-to-end behaviour pins — the four effects that used to
//! fall through to the parser's `custom` no-op:
//!
//! 1. **PL!N-bp8-005-P** — hand cost +1 per card in own energy deck
//!    (常時 `modify_cost`, `operation: "add"`, `per_unit_location: "energy_deck"`).
//! 2. **PL!HS-bp8-005-P** — cannot play unless a 『DOLLCHESTRA』 member is on own
//!    stage (常時 `restriction`, `restriction_type: "cannot_play"`).
//! 3. **PL!-bp8-023-SECL** (Snow halation) — until live end, yell-revealed own
//!    members with cost ≤4 and no blade heart count as carrying the orange
//!    blade heart `b_heart08` (`grant_blade_heart`), and ab#1 scores +2 when
//!    ≥6 revealed cards carry it.
//! 4. **PL!-bp8-013-N** — while own success live card zone has cards, whenever
//!    own card effects reference the success-zone live-card score total, that
//!    total is +2 (`modify_score`, `target: "success_zone_score_ref"`).
//!
//! Sections 5–9 pin the SECOND wave of BP08 fixes, where the generic parser
//! rules had inverted or silently dropped a printed clause:
//!
//! 5. **PL!HS-bp8-004-P** — the extra draw only after a baton touch with
//!    「日野下花帆」 (と-form baton source used to be dropped).
//! 6. **PL!-bp8-020-L** — activate a WAITED 「南 ことり」, then 「そうしたとき」
//!    wait a cost ≤4 opponent member (was one unconditional `change_state`).
//! 7. **PL!HS-bp8-007-P** — live 起動 lock on cost ≤4 members of BOTH stages
//!    while an active 「桂城 泉」 is on the owner's stage (was `activate_ability`).
//! 8. **LL-bp8-001-R＋** — copy 起動/ライブ開始時 only from under-cards of the
//!    three NAMED characters (the character list was not applied).
//! 9. **PL!N-bp8-001-P** — one energy under this member AND one under another
//!    『虹ヶ咲』 member (「それぞれ1枚まで」), not both under one.
//!
//! Each test asserts the rule as WRITTEN on the card, with the negative cases
//! that pin the boundaries (empty energy deck, staged DOLLCHESTRA present,
//! cost > 4 members, empty success zone, the opponent's side staying clean).
//!
//! Sections 10+ extend the same nine fixes to the BP08 cards whose generic
//! handlers already existed but had never been driven by a test:
//!
//! 10. **PL!-bp8-003-P** — 起動: wait this member + discard a hand card, then
//!     look at the top 2 and take exactly one (the rest to the discard).
//! 11. **PL!-bp8-005-P** — ライブ開始時 `set_blade_type`: every coloured blade
//!     heart on a yell-revealed own card becomes yellow until live end.
//! 12. **PL!HS-bp8-012-N** — 登場: shuffle every member card in the discard to
//!     the deck bottom, then gain heart04 ×2 only if ≥3 『スリーズブーケ』
//!     members actually went there.
//! 13. **PL!HS-bp8-008-P** — 常時: with 「セラス 柳田 リリエンフェルト」 on the
//!     owner's stage, this member cannot be waited by the opponent's effects.
//!
//! Sections 14–18 add the cards whose generic handlers existed but whose printed
//! BOUND was dropped somewhere between parser and engine:
//!
//! 14. **PL!HS-bp8-008-P ab#1** — 起動: sacrifice another 『Edel Note』 member,
//!     then return THAT card to the area it left (`preceding_moved` must not
//!     pick the card the COST discarded).
//! 15. **PL!N-bp8-027-L** — ライブ成功時: choose one of two branches (a
//!     『虹ヶ咲』 discard card to the deck top, or an energy card from the energy
//!     deck under a 『虹ヶ咲』 member).
//! 16. **PL!-bp8-001-P** — 常時 required-heart reduction, gated by the
//!     success-zone score total (≥6) AND each target's PRINTED score (≤4).
//! 17. **PL!HS-bp8-013-N** — ライブ開始時: 3 blades while a 『DOLLCHESTRA』 live
//!     sits in the live-card zone.
//! 18. **PL!HS-bp8-001-P** — 登場: mill 3, and only if ALL THREE are
//!     『スリーズブーケ』 activate 2 energy.
//!
//! Section 19 starts the fourth wave: cards whose ENCODING is still wrong even
//! though every freshness gate is clean.
//!
//! 19. **PL!HS-bp8-002-P** — 常時 「このメンバーのコスト５につき、ブレードを
//!     得る」. The parser emitted `per_unit_type: "member"` (a stage-member
//!     tally) because the bare-keyword pass overwrote the correct `"cost"`
//!     branch. The engine now divides the HOST's effective cost by 5.
//! 20. **PL!N-bp8-031-L** — ライブ成功時: only the member with MORE hearts
//!     than every other member on BOTH stages gains 「常時 ライブの合計スコア
//!     ＋１」. The superlative was dropped entirely from the encoding.
//! 21. **PL!N-bp8-029-L** — ライブ成功時: +1 score per TWO OWN heart02
//!     surplus hearts, capped at +3, then lose ALL surplus hearts. The
//!     「2つにつき」 counter was encoded as `paid_energy` and the printed
//!     score cap landed on the surplus-LOSS leg instead of the score leg.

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



