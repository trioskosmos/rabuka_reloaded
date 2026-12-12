//! Q355 — 日野下花帆 `PL!HS-bp8-001-R` ab#1 (【自動】【ターン1回】自分の
//! 控え室にあるカードがデッキに置かれたとき、ライブ終了時までブレード×3):
//! if the refresh happens DURING the yell, the auto still triggers — but it
//! resolves only after the yell processing ends, so the granted blades do
//! NOT increase the number of cards revealed by that yell.
//!
//! Q339 already pins the trigger (refresh during yell fires the auto, once
//! per turn). This file pins Q355's second clause, in both directions:
//! refresh during the yell → yell count stays at the pre-grant blade total;
//! refresh BEFORE the yell → blades granted in time, yell count grows.
//! Board idiom copied from `q339_…_test.rs`.

use crate::helpers::*;

/// 日野下花帆 — printed blade 3.
const HANAHO: &str = "PL!HS-bp8-001-R";
const FILLER: &str = "PL!-sd1-010-SD";
const LIVE: &str = "PL!-sd1-022-SD";

fn board(deck_cards: usize, waitroom_cards: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.new_id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }

    let hanaho = game.new_id(HANAHO);
    game.state.player1.stage.stage = [-1, hanaho, -1];

    for _ in 0..deck_cards {
        let c = game.new_id(FILLER);
        game.state.player1.main_deck.cards.push(c);
    }
    for _ in 0..waitroom_cards {
        let c = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(c);
    }

    let live = game.new_id(LIVE);
    game.state.player1.hand.cards.push(live);

    (game, hanaho)
}

fn run_live(game: &mut TestGame) {
    let live = game.state.player1.hand.cards[0];
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

fn p1_snapshot(game: &TestGame) -> rabuka_engine::types::PerformanceSnapshot {
    game.state
        .performance_snapshots
        .iter()
        .rev()
        .find(|s| s.player_id == "p1")
        .cloned()
        .expect("Q355: a P1 performance snapshot must exist")
}

/// Q355 — refresh INSIDE the yell (deck = exactly the 3-card yell): the
/// auto fires and grants 3 blades, but the yell already fixed its count at
/// 花帆's printed 3 — exactly 3 cards are revealed, not 6.
#[test]
fn q355_refresh_during_yell_grants_after_the_count_is_fixed() {
    let (mut game, hanaho) = board(3, 6);
    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "premise: no refresh may have happened before the yell"
    );
    game.assert_blade(hanaho, 0, "premise: no granted blade yet");

    run_live(&mut game);

    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "premise: the yell forced a refresh"
    );
    let snap = p1_snapshot(&game);
    assert_eq!(
        snap.yell_count, 3,
        "Q355: the yell revealed 花帆's printed 3 — the mid-yell grant \
         resolves after the yell and cannot extend it"
    );
    assert_eq!(
        snap.yell_cards.len(),
        3,
        "Q355: exactly three yell cards were revealed"
    );
    assert_eq!(
        snap.revealed_ids.len(),
        3,
        "Q355: exactly three cards entered the revealed pool"
    );
    game.assert_blade(
        hanaho,
        3,
        "Q355: the auto DID trigger on the mid-yell refresh — blades granted \
         for the rest of the live, just too late for this yell",
    );
}

/// Q355 contrast — the same refresh BEFORE the yell (here: an explicit
/// pre-live refresh in the main phase) grants the blades in time, and the
/// yell grows to 6. This is what makes the first test's fixed count mean
/// "resolved after", not "blades never count".
#[test]
fn q355_refresh_before_the_yell_blades_do_count() {
    // Seven waitroom cards: the refresh makes a 7-card deck, the
    // LiveCardSet refill draw takes one, leaving exactly the six the
    // boosted yell will reveal.
    let (mut game, hanaho) = board(0, 7);
    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "premise: no refresh yet"
    );

    // Refresh now, before any live: check_timing refreshes both decks and
    // processes pending autos, so the waitroom shuffle grants the blades
    // in time for the yell.
    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);
    assert!(
        !game.has_pending_choice(),
        "premise: the pre-live refresh auto raises no prompt"
    );
    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "premise: the explicit refresh ran"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        7,
        "premise: the waitroom became the deck"
    );
    // Settle the auto queue the way a real action boundary would (the
    // bare check_timing call above refreshes but does not flush the
    // event bus): the DeckRefreshed event enqueues 花帆's auto and it
    // resolves now, before any live.
    scan_autos_both(&mut game);
    game.assert_blade(
        hanaho,
        3,
        "premise: the auto already granted its 3 blades before the live",
    );

    run_live(&mut game);

    let snap = p1_snapshot(&game);
    assert_eq!(
        snap.yell_count, 6,
        "Q355 contrast: granted BEFORE the yell, the +3 blades raise the \
         yell to 3 printed + 3 granted = 6"
    );
    assert_eq!(snap.yell_cards.len(), 6, "Q355 contrast: six cards revealed");
    game.assert_blade(
        hanaho,
        3,
        "Q355 contrast: still exactly one grant (ターン1回 already spent)",
    );
}

/// Q355 distractor — the OPPONENT's mid-yell refresh moves the opponent's
/// waitroom into THEIR deck: 花帆's trigger names HER OWN discard pile, so
/// nothing grants. (P1 performs first with a stocked deck — no refresh —
/// then P2's 1-blade yell empties P2's 1-card deck and refreshes.)
#[test]
fn q355_opponent_refresh_does_not_grant() {
    let (mut game, hanaho) = board(20, 0);

    // P2: one blade on stage, one-card deck, stocked waitroom.
    let p2_blade = game.new_id(FILLER); // blade 1, no abilities
    game.state.player2.stage.stage = [p2_blade, -1, -1];
    game.state.player2.main_deck.cards.clear();
    game.state.player2.main_deck.cards.push(game.new_id(FILLER));
    for _ in 0..6 {
        game.state.player2.waitroom.cards.push(game.new_id(FILLER));
    }

    run_live(&mut game);
    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "premise: P1's stocked deck never refreshed during her performance"
    );

    // P2's performance: her yell reveals her only deck card, then refreshes.
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert!(
        game.state.player2.deck_refreshed_this_turn,
        "premise: P2's deck DID refresh during her yell"
    );
    game.assert_blade(
        hanaho,
        0,
        "Q355: the opponent's waitroom-to-deck move is not 花帆's trigger",
    );
    let p2_snap = game
        .state
        .performance_snapshots
        .iter()
        .rev()
        .find(|s| s.player_id == "p2")
        .expect("Q355 distractor premise: P2's performance snapshot exists");
    assert_eq!(
        p2_snap.yell_count, 1,
        "Q355 distractor premise: P2's 1-blade yell revealed her only deck card, \
         forcing the refresh inside her performance"
    );
}

/// Q355 both-seats leg — BOTH decks refresh in the same check timing.
/// Each 花帆 must grant from her OWN seat's refresh: the seeded moved
/// batch is global scratch state, so without the per-entry snapshot the
/// second seat's seeding would clobber the first seat's entry and it
/// would fizzle at resolution.
#[test]
fn q355_both_seats_refresh_grant_their_own_hanaho() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanaho1 = game.new_id(HANAHO);
    let hanaho2 = game.new_id(HANAHO);
    game.assert_card_identity(hanaho1, HANAHO);
    game.assert_card_identity(hanaho2, HANAHO);
    game.state.player1.stage.stage = [-1, hanaho1, -1];
    game.state.player2.stage.stage = [-1, hanaho2, -1];
    let stock: Vec<i16> = (0..12).map(|_| game.new_id(FILLER)).collect();
    for (seat, p) in [&mut game.state.player1, &mut game.state.player2]
        .into_iter()
        .enumerate()
    {
        p.main_deck.cards.clear();
        p.waitroom.cards.clear();
        for &c in &stock[seat * 6..(seat + 1) * 6] {
            p.waitroom.cards.push(c);
        }
    }

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);
    assert!(game.state.player1.deck_refreshed_this_turn, "premise: P1 refreshed");
    assert!(game.state.player2.deck_refreshed_this_turn, "premise: P2 refreshed");
    scan_autos_both(&mut game);

    game.assert_blade(
        hanaho1,
        3,
        "Q355: P1's 花帆 grants from P1's own refresh even in a both-seat flush",
    );
    game.assert_blade(
        hanaho2,
        3,
        "Q355: P2's 花帆 grants from P2's own refresh even in a both-seat flush",
    );
}
