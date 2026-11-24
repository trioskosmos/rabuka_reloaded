//! PL!N-bp7-011 (ミア・テイラー) — 「このカードをプレイする際、自分の控え室にあるすべての
//! メンバーカードをシャッフルし、デッキの下に置いてもよい。そうしたとき、このカードの
//! コストは２減る。」
//!
//! A play-time OPTIONAL action that reduces the card's own cost. The parser emits it as a
//! 常時 `modify_cost` gated by a `location_condition`:
//!
//! ```text
//! condition: { type: location_condition, target: self, location: discard,
//!              locations: [discard, deck], card_type: member_card,
//!              shuffle: true, all: true }
//! action:    { action: modify_cost, operation: subtract, value: 2, self_target: true }
//! ```
//!
//! A `location_condition` is a *board-state* predicate. It cannot express "the controller
//! may choose to do this while paying", so the constant pass used to apply the −2 as a
//! passive aura whenever the board state matched — and `locations: [discard, deck]` made
//! it match on an EMPTY discard, because `evaluate_multi_location_condition` reads that
//! pair as a union of zones to count in and finds member cards in the deck.
//!
//! That is now prevented at the source: `recalculate_constant_cost_modifiers_with_ids`
//! skips any `modify_cost` whose text carries 「プレイする際」/「プレイに際し」, because such
//! a cost change belongs to the *act* of playing and not to the card's constant state.
//! So the displayed cost (and the baton-replace cost, which reads the same field) stay at
//! the printed 13 unless the controller actually performs the shuffle.
//!
//! What is charged at play time is a separate path: the reduction is only reachable
//! through `calculate_play_cost_reduction`, which requires the effect to carry
//! `location: hand`, and this one does not. That path is therefore still unreachable for
//! this card — a real pre-play payment step is the remaining work, tracked in
//! `docs/FINDINGS.md` as **PLT**.

use crate::helpers::*;

const MIA: &str = "PL!N-bp7-011-P"; // cost 13, 常時: may shuffle discard → cost −2
const FILLER: &str = "PL!-sd1-010-SD";
const NIJI_MEMBER: &str = "PL!N-bp1-001-R"; // a 虹ヶ咲 member for the discard pile

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Precondition for everything below: the card really does print cost 13, and the
/// engine's play-cost path really does charge 13.
///
/// This is the half that is CORRECT today, and it is the reason the defect is a phantom
/// discount rather than a free play. `compute_play_cost` does not consult
/// `mods.get_cost_modifier`, so the wrongly-applied −2 never reaches the payment.
#[test]
fn playing_the_card_charges_the_printed_thirteen() {
    let mut game = setup();
    let mia = game.id(MIA);
    game.assert_card_identity(mia, MIA);
    game.assert_card_cost(mia, 13);
    game.add_to_hand(mia);

    let charged = rabuka_engine::ability::util::compute_play_cost(&game.state, mia, &game.db);
    assert_eq!(
        charged, 13,
        "the shuffle-to-bottom discount was never paid for, so the play must cost the \
         printed 13 — the −2 is not a free play"
    );
}

/// The discount must NOT be free. The card is in hand, the discard is empty, and the
/// controller has not shuffled anything, so there is nothing to pay for the reduction.
#[test]
/// Q309 — an empty 控え室 is not an error: the static constant is correctly 0;
/// the −2 is offered at PLAY time through the shuffle payment (the two facts
/// together are the ruling's answer 「はい、可能です」).
fn no_discount_without_shuffling_anything() {
    let mut game = setup();
    let mia = game.id(MIA);
    game.add_to_hand(mia);

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(mia),
        0,
        "nothing was shuffled, so the displayed cost must stay at its printed 13"
    );
}

/// With member cards sitting in the discard the condition is even more clearly unmet:
/// they are still there, so the "shuffle them to the bottom" action did not happen.
#[test]
fn no_discount_with_members_still_in_the_discard() {
    let mut game = setup();
    let mia = game.id(MIA);
    game.add_to_hand(mia);
    for _ in 0..3 {
        let m = game.id(NIJI_MEMBER);
        game.add_to_discard(m);
    }

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(mia),
        0,
        "the members are still in the discard, so the shuffle never happened"
    );
}
