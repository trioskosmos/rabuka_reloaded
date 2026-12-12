//! Q352 — 天王寺璃奈 `PL!N-bp8-009-R＋`'s ライブ開始時 ability can leave its
//! own player's live-card zone EMPTY, and then the player does **not** yell.
//!
//! The ability: optionally mill the deck-bottom card; if it was a live card,
//! move a score≤2 『虹ヶ咲』 live from the live zone to the deck top; if
//! that happened, place a live card from the waitroom face-up into the live
//! zone. In the ruling's exact shape — deck holds only that one live card,
//! zone holds only one score≤2 live — paying the cost empties the deck, the
//! refresh shuffles the waitroom (just-milled card included) back into the
//! deck, leg 2 then has nothing to place, and the zone ends up empty. Rule
//! 8.3.10 (already implemented) ends the performance phase before the yell:
//! no snapshot, no revealed cards.
//!
//! Hard edges, one by one:
//! * the ruling scenario itself (zone empty, P1 performance skipped);
//! * control: deck has a second card, so no refresh intervenes, leg 2
//!   refills the zone, and the yell DOES happen (snapshot with one life);
//! * distractor: deck-bottom card is not a live card → leg 1 never opens,
//!   zone intact, yell happens;
//! * distractor: the zone live scores 3 (> 2) → leg 1 cannot move it,
//!   zone intact, yell happens;
//! * decline the optional cost → nothing moves, yell happens.
//!
//! Drive shape copied from `q287_…_test.rs` (same ability, same refresh
//! mechanism) plus the phase-machine drive of
//! `attacker_order_performance_test.rs`: enter at LiveCardSetSecondAttacker,
//! let the snapshot+trigger arm run, answer prompts strictly, then pass
//! into the performance phase.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::Phase;

const RINA: &str = "PL!N-bp8-009-R＋";
/// Score-2 『虹ヶ咲』 live — leg 1's only eligible zone occupant here.
const ZONE_LIVE2: &str = "PL!N-bp3-027-L";
/// Score-3 live with no abilities — fails leg 1's score≤2 gate.
const ZONE_LIVE3: &str = "PL!N-bp3-029-L";
/// The single deck-bottom live card of the ruling scenario.
const DECK_LIVE: &str = "PL!-sd1-020-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(zone_live: &str, deck: &[&str]) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rina = game.new_id(RINA);
    game.assert_card_identity(rina, RINA);
    game.state.player1.stage.stage = [-1, rina, -1];

    let zone_live_id = game.new_id(zone_live);
    game.assert_card_identity(zone_live_id, zone_live);
    game.state.player1.live_card_zone.cards.push(zone_live_id);

    game.state.player1.main_deck.cards.clear();
    for no in deck {
        game.state.player1.main_deck.cards.push(game.new_id(no));
    }
    game.state.player1.waitroom.cards.clear();

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }
    // Enter the live phase at the arm that snapshots the zones (8.3.6),
    // triggers ライブ開始時 (8.3.8) and hands over to the performance phase.
    // Both phase fields move together: `phase_invariant` requires
    // TurnPhase::Live for any live phase.
    game.state.current_turn_phase = rabuka_engine::game_state::TurnPhase::Live;
    game.state.current_phase = Phase::LiveCardSetSecondAttacker;
    (game, rina, zone_live_id)
}

/// Advance into the live-start window and strictly answer every prompt the
/// ability raises. Ends with the phase at FirstAttackerPerformance.
fn resolve_live_start(game: &mut TestGame, pay_cost: bool) {
    game.pass();
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 12, "Q352: runaway prompt loop");
        match choice {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" => {
                    game.select_option(if pay_cost { 1 } else { 0 });
                }
            Choice::SelectCard { zone, .. } if zone.as_str() == "deck_bottom" => {
                game.select_indices(&[0]);
            }
            other => panic!("Q352: unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        game.state.current_phase,
        Phase::FirstAttackerPerformance,
        "Q352: after the prompts the phase must sit at the first performance"
    );
}

fn p1_snapshot_lives(game: &TestGame) -> Option<usize> {
    game.state
        .performance_snapshots
        .iter()
        .rev()
        .find(|s| s.player_id == "p1")
        .map(|s| s.lives.len())
}

/// Q352 — the ruling itself. Deck = the one live card; zone = one score-2
/// live. Paying the cost refreshes the deck, leg 2 finds nothing, the zone
/// stays empty, and the first performance ends with NO yell and NO P1
/// snapshot at all (rule 8.3.10's early end).
#[test]
fn q352_refreshed_away_zone_means_no_yell_and_no_snapshot() {
    let (mut game, _rina, zone_live) = setup(ZONE_LIVE2, &[DECK_LIVE]);
    game.assert_card_score(zone_live, 2);
    assert_eq!(
        game.state.live_start_had_live_cards,
        [false, false],
        "premise: no snapshot exists before the live-start window"
    );

    resolve_live_start(&mut game, true);

    assert_eq!(
        game.state.live_start_had_live_cards,
        [true, false],
        "Q352 premise: the zone DID hold a live card at the 8.3.6 snapshot"
    );
    assert!(
        game.state.player1.live_card_zone.cards.is_empty(),
        "Q352 premise: Rina's own ability left the zone empty"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(zone_live),
        "Q352 premise: leg 1 moved the zone live to the deck top"
    );
    assert!(
        game.state.player1.waitroom.cards.is_empty(),
        "Q352 premise: the refresh shuffled the milled live back into the deck"
    );

    game.pass();

    assert_eq!(
        game.state.current_phase,
        Phase::SecondAttackerPerformance,
        "Q352: the first performance must END (8.3.10), moving to the second"
    );
    assert!(
        game.state.revealed_cards.is_empty(),
        "Q352: no yell happened — nothing was revealed"
    );
    assert_eq!(
        p1_snapshot_lives(&game),
        None,
        "Q352: no P1 performance snapshot may exist — the yell was skipped, \
         not merely scored zero"
    );
}

/// Q352 control — same shape, but the deck holds a second card so paying
/// the cost does NOT refresh: leg 2 places the milled live face-up into the
/// zone, and the yell proceeds (a judged life appears in P1's snapshot).
#[test]
fn q352_without_the_refresh_leg_two_refills_and_the_yell_happens() {
    let (mut game, _rina, zone_live) = setup(
        ZONE_LIVE2,
        &[FILLER, FILLER, FILLER, FILLER, FILLER, FILLER, FILLER, FILLER, FILLER, DECK_LIVE],
    );

    resolve_live_start(&mut game, true);

    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        1,
        "Q352 control premise: leg 2 refilled the zone with the milled live"
    );
    assert_ne!(
        game.state.player1.live_card_zone.cards[0], zone_live,
        "Q352 control premise: the refilled card is the milled deck-bottom \
         live, not the original zone live (leg 1 moved that one out)"
    );

    game.pass();

    assert_eq!(
        p1_snapshot_lives(&game),
        Some(1),
        "Q352 control: with a live card in the zone the performance runs and \
         judges exactly one life"
    );
}

/// Q352 distractor — the deck-bottom card is a MEMBER, not a live card:
/// leg 1's 「これにより控え室に置いたカードがライブカードの場合」 gate
/// never opens, the zone live is never moved, and the yell happens.
#[test]
fn q352_non_live_bottom_card_leaves_the_zone_intact_and_yells() {
    let (mut game, _rina, zone_live) = setup(ZONE_LIVE2, &[FILLER]);

    resolve_live_start(&mut game, true);

    assert!(
        game.state.player1.live_card_zone.cards.contains(&zone_live),
        "Q352: a non-live bottom card must not move the zone live"
    );

    game.pass();

    assert_eq!(
        p1_snapshot_lives(&game),
        Some(1),
        "Q352: the intact zone performs normally"
    );
}

/// Q352 distractor — the zone live scores 3, above leg 1's 「スコア2以下」:
/// even with a live milled, leg 1 cannot move it, so the zone stays intact
/// and the yell happens with that very card.
#[test]
fn q352_score_three_zone_live_is_not_moved_and_yells() {
    let (mut game, _rina, zone_live) = setup(ZONE_LIVE3, &[DECK_LIVE]);
    game.assert_card_score(zone_live, 3);

    resolve_live_start(&mut game, true);

    assert!(
        game.state.player1.live_card_zone.cards.contains(&zone_live),
        "Q352: a score-3 live is not leg 1's target — it stays in the zone"
    );

    game.pass();

    assert_eq!(
        p1_snapshot_lives(&game),
        Some(1),
        "Q352: the score-3 live is performed (and judged) normally"
    );
}

/// Q352 decline branch — the mill is optional (「置いてもよい」): declining
/// leaves deck, waitroom and zone untouched, and the yell happens.
#[test]
fn q352_declining_the_optional_mill_yells_normally() {
    let (mut game, _rina, zone_live) = setup(ZONE_LIVE2, &[DECK_LIVE]);
    let deck_before = game.state.player1.main_deck.cards.clone();

    resolve_live_start(&mut game, false);

    assert!(
        game.state.player1.live_card_zone.cards.contains(&zone_live),
        "Q352: declined — the zone live never moved"
    );
    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "Q352: declined — the deck-bottom card was never milled"
    );
    assert!(
        game.state.player1.waitroom.cards.is_empty(),
        "Q352: declined — nothing reached the waitroom"
    );

    game.pass();

    assert_eq!(
        p1_snapshot_lives(&game),
        Some(1),
        "Q352: declining still performs the intact zone"
    );
}

/// Q352 symmetric seat — P2 is the first attacker and HER zone empties:
/// the snapshot is seat-indexed, so the skip must land on P2's performance
/// (is_first=true, performer=p2), not P1's.
#[test]
fn q352_second_seat_empty_zone_skips_her_performance() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    game.state.player1.is_first_attacker = false;
    game.state.player2.is_first_attacker = true;

    let rina = game.new_id(RINA);
    game.assert_card_identity(rina, RINA);
    game.state.player2.stage.stage = [-1, rina, -1];
    let zone_live = game.new_id(ZONE_LIVE2);
    game.state.player2.live_card_zone.cards.push(zone_live);
    game.state.player2.main_deck.cards.clear();
    game.state.player2.main_deck.cards.push(game.new_id(DECK_LIVE));
    game.state.player2.waitroom.cards.clear();
    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.current_turn_phase = rabuka_engine::game_state::TurnPhase::Live;
    game.state.current_phase = Phase::LiveCardSetSecondAttacker;

    resolve_live_start(&mut game, true);

    assert_eq!(
        game.state.live_start_had_live_cards,
        [false, true],
        "Q352 premise: the snapshot recorded P2's zone, seat-indexed"
    );
    assert!(
        game.state.player2.live_card_zone.cards.is_empty(),
        "Q352 premise: P2's zone was emptied by her own Rina"
    );

    game.pass();

    assert_eq!(
        game.state.current_phase,
        Phase::SecondAttackerPerformance,
        "Q352: P2's first performance ends via 8.3.10"
    );
    assert!(
        game.state.revealed_cards.is_empty(),
        "Q352: P2 did not yell"
    );
    assert!(
        game.state
            .performance_snapshots
            .iter()
            .all(|s| s.player_id != "p2"),
        "Q352: no P2 snapshot may exist — her yell was skipped"
    );
}
