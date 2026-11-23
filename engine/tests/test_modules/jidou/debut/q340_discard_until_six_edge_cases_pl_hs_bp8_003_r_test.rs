//! Q340 — 大沢瑠璃乃 `PL!HS-bp8-003-R` 登場:
//! 「自分と相手はそれぞれ自身の手札の枚数が6枚になるまで手札を控え室に置く。」
//!
//! Official QA Q340: 「このメンバーの【登場】能力を解決する際、手札が5枚以下の
//! プレイヤーはどうなりますか？」 → 「手札を控え室に置かず、何もおきません。」
//!
//! The boundary is therefore 「6枚になるまで」, not 「6枚以下なら捨てる」.  Three
//! cases pin it, because the interesting failure is the engine treating the
//! printed 6 as a *minimum* (discard when below) or off-by-one at exactly 6:
//!
//! * hand ≤ 5 → nothing (Q340's literal case)
//! * hand == 6 → nothing (the boundary itself)
//! * hand == 8 → exactly 2, for BOTH players

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const RURINO: &str = "PL!HS-bp8-003-R";
const FILLER: &str = "PL!-sd1-010-SD";

/// Ability-free member prints used to stock a HAND.
///
/// `new_id` aliases onto the shared template id once the per-card copy pool is
/// exhausted (the pool is derived from the free i16 id space — about ten copies
/// per print).  A hand holding nine copies of ONE id is not a board state that
/// can occur, and the discard selection maps by ZONE INDEX, so an aliased
/// fixture silently discards the wrong number of cards.  Rotating across
/// several prints keeps every hand card a distinct instance.
const HAND_FILLERS: [&str; 5] = [
    "PL!-sd1-010-SD",
    "PL!-sd1-013-SD",
    "PL!-sd1-014-SD",
    "PL!-sd1-017-SD",
    "PL!-sd1-018-SD",
];

fn distinct_hand_cards(game: &mut TestGame, n: usize) -> Vec<i16> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(game.id(HAND_FILLERS[i % HAND_FILLERS.len()]));
    }
    out
}

/// Play 瑠璃乃 with `p1_hand` filler cards and `p2_hand` filler cards in hand
/// (the played card itself leaves the hand first), then return
/// `(p1_hand_after, p2_hand_after, p1_waitroom_after, p2_waitroom_after)`.
fn play_with_hands(p1_hand: usize, p2_hand: usize) -> (usize, usize, usize, usize) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Waitroom starts with one marker each, so "did anything move" is readable
    // even when the discard count is zero.
    let p1_marker = game.new_id(FILLER);
    let p2_marker = game.new_id(FILLER);
    game.state.player1.waitroom.cards.push(p1_marker);
    game.state.player2.waitroom.cards.push(p2_marker);

    let rurino = game.new_id(RURINO);
    game.add_to_hand(rurino);
    let p1_cards = distinct_hand_cards(&mut game, p1_hand);
    let p2_cards = distinct_hand_cards(&mut game, p2_hand);

    // Fixture premise: every hand card must be a DISTINCT instance, or the
    // discard-by-index mapping below measures an impossible board.
    let mut seen = std::collections::HashSet::new();
    for &c in p1_cards.iter().chain(p2_cards.iter()) {
        assert!(seen.insert(c), "fixture bug: hand card id {c} is aliased");
    }

    game.state.player1.hand.cards.extend(p1_cards);
    game.state.player2.hand.cards.extend(p2_cards);

    game.give_energy(20);
    game.play_to_stage(rurino, MemberArea::Center);

    // The ability may prompt for WHICH cards the controller discards.
    // `drain_choices_taking` no-ops on an empty queue, so no guard is needed —
    // and a guard would silently skip a prompt the fixture did not expect.
    game.drain_choices_taking(&["SelectCard"]);

    (
        game.state.player1.hand.cards.len(),
        game.state.player2.hand.cards.len(),
        game.state.player1.waitroom.cards.len(),
        game.state.player2.waitroom.cards.len(),
    )
}

/// Q340 literal case: hand ≤ 5 → no discard, nothing happens.
#[test]
fn q340_hand_at_or_below_five_discards_nothing() {
    // 5 fillers + 瑠璃乃 played → 5 remain in hand.
    let (p1_hand, p2_hand, p1_wait, p2_wait) = play_with_hands(5, 4);
    assert_eq!(p1_hand, 5, "Q340: a 5-card hand is untouched");
    assert_eq!(p2_hand, 4, "Q340: a 4-card hand is untouched");
    assert_eq!(p1_wait, 1, "Q340: nothing reached p1's waitroom (marker only)");
    assert_eq!(p2_wait, 1, "Q340: nothing reached p2's waitroom (marker only)");
}

/// Q340 boundary: hand == 6 → still nothing.  「6枚になるまで」 is already
/// satisfied, so the ability must not discard a seventh.
#[test]
fn q340_hand_exactly_six_discards_nothing() {
    let (p1_hand, p2_hand, p1_wait, p2_wait) = play_with_hands(6, 6);
    assert_eq!(p1_hand, 6, "Q340: exactly 6 → no discard for p1");
    assert_eq!(p2_hand, 6, "Q340: exactly 6 → no discard for p2");
    assert_eq!(p1_wait, 1, "Q340: p1 waitroom unchanged at the boundary");
    assert_eq!(p2_wait, 1, "Q340: p2 waitroom unchanged at the boundary");
}

/// Q340 upper case: 8 cards → exactly 2 discarded, and the OPPONENT is trimmed
/// too (「自分と相手はそれぞれ」).
#[test]
fn q340_hand_above_six_discards_down_to_six_for_both_players() {
    let (p1_hand, p2_hand, p1_wait, p2_wait) = play_with_hands(8, 9);
    assert_eq!(p1_hand, 6, "Q340: p1 discards exactly 2");
    assert_eq!(p2_hand, 6, "Q340: p2 discards exactly 3");
    assert_eq!(p1_wait, 1 + 2, "Q340: exactly 2 cards reached p1's waitroom");
    assert_eq!(p2_wait, 1 + 3, "Q340: exactly 3 cards reached p2's waitroom");
}
