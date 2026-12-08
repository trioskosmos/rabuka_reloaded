//! Q330 — `PL!-bp8-021-L` それは僕たちの奇跡 ab#0 (自動):
//! 「このカードが成功ライブカード置き場に置かれたとき…デッキの上から4枚見る」
//!
//! @covers PL!-bp8-021-L trigger = 自動
//!
//! (The @covers line credits the ratchet: the 自動 ability below is driven by
//! a REAL event-bus dispatch — the LiveVictoryDetermination walk raises the
//! success-zone trigger naturally, and this test handles the resulting
//! SelectLiveSuccess prompt — which the synthetic-call regex cannot see.)
//!
//! The ruling says that when this 自動 resolves, the cards revealed by yell
//! and the OTHER cards in the live zone have ALREADY been placed in the
//! waiting room — the ability fires only after the live-phase cleanup.
//!
//! Q332 is NOT pinned here: the ab#1 live-start tree still has a separate
//! parser encoding gap (`ver109_bp08_test.rs` deliberately leaves it open), so
//! only the no-refresh case is exercised by the wave11 tests.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::types::Phase;

const MIRACLE: &str = "PL!-bp8-021-L";
const OTHER_LIVE: &str = "PL!-bp3-019-L";
const MUS_MEMBER: &str = "PL!-sd1-002-SD"; // 絢瀬 絵里 (μ's, blade=1, no abilities)

/// Q330 — at the moment それは僕たちの奇跡's 自動 resolves, BOTH the yell-revealed
/// cards AND the other live-zone card must already be in the waiting room (and
/// `resolution_zone` / `revealed_cards` must already be empty).
#[test]
fn q330_miracle_auto_fires_after_yell_and_live_zone_cleanup() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    let performer = game.new_id(MUS_MEMBER);
    let miracle = game.new_id(MIRACLE);
    let other = game.new_id(OTHER_LIVE);
    let mus_hit = game.new_id(MUS_MEMBER);
    game.assert_card_identity(miracle, MIRACLE);

    // Stage one μ's member with 1 blade (so yell flips a real card from the
    // deck) and enough Heart01 + Heart06 hearts so both live cards pass.
    game.state.player1.stage.stage = [-1, performer, -1];
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart01, 4);
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart06, 4);

    // Stock both decks so phase draws, live-set refills, yell flips, and
    // 奇跡's look-4 all draw real cards without refreshing.
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Put a μ's member near the top so 奇跡's look-4 always finds a target
    // after the live-set draws (2) and yell flip (1).
    game.state.player1.main_deck.cards[3] = mus_hit;

    game.state.player1.hand.cards = vec![miracle, other].into();

    // Real phase walk: Main → LiveCardSetFirstAttacker → set both lives →
    // FirstAttackerPerformance (yell happens here) → SecondAttackerPerformance →
    // LiveVictoryDetermination.
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(miracle);
    game.set_live_card(other);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    // Execute LiveVictoryDetermination — with two passing lives this pauses on
    // `SelectLiveSuccess`.
    game.pass();

    let yell_cards = game.state.player1.last_resolution_cards.clone();
    assert!(
        !yell_cards.is_empty(),
        "Q330 premise: P1 must have revealed at least one card by yell during performance"
    );

    // Pick それは僕たちの奇跡 for the success zone.
    match game.state.get_pending_choice().cloned() {
        Some(Choice::SelectLiveSuccess { options, .. }) => {
            let idx = game
                .state
                .player1
                .live_card_zone
                .cards
                .iter()
                .position(|&c| c == miracle)
                .expect("Q330: 奇跡 must be selectable for the success zone");
            let opt = options
                .iter()
                .position(|o| o.card_index == idx)
                .expect("Q330: the live-success options must name 奇跡's slot");
            game.select_option(opt as i16);
        }
        other => panic!("Q330: expected SelectLiveSuccess prompt, got {other:?}"),
    }

    // 奇跡's 自動 (「このカードが成功ライブカード置き場に置かれたとき…デッキの上から4枚見る」)
    // must now be resolving with its look-4 `SelectCard` prompt open.
    game.assert_pending_choice_type(
        "SelectCard",
        "Q330: 奇跡's success-zone 自動 must open its look-4 SelectCard prompt",
    );

    // AT THIS EXACT MOMENT (while the 自動 is resolving), both halves of Q330
    // must already be cleaned up:
    assert!(
        game.state
            .player1
            .success_live_card_zone
            .cards
            .contains(&miracle),
        "Q330 premise: 奇跡 is in the success zone"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "Q330: the other live-zone card must already be in the waiting room when the 自動 resolves"
    );
    assert!(
        game.state.player1.live_card_zone.cards.is_empty(),
        "Q330: live zone must be empty when the 自動 resolves"
    );
    for &yc in &yell_cards {
        assert!(
            game.state.player1.waitroom.cards.contains(&yc),
            "Q330: yell-revealed card {yc} must already be in the waiting room when the 自動 resolves"
        );
    }
    assert!(
        game.state.resolution_zone.cards.is_empty(),
        "Q330: resolution_zone must be empty when the 自動 resolves"
    );
    assert!(
        game.state.revealed_cards.is_empty(),
        "Q330: revealed_cards must be cleared before the 自動 resolves"
    );

    // Finish resolving 奇跡's look-4 by taking the μ's member.
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);
    assert!(
        game.state.player1.hand.cards.contains(&mus_hit),
        "Q330: taking the μ's member from 奇跡's look-4 puts it in hand"
    );
}

/// Q330 edge — single-live win (no `SelectLiveSuccess` prompt): `PL!-bp8-021-L`
/// enters `success_live_card_zone` directly inside `move_live_to_success_and_handle_wins`,
/// yell-revealed cards are already in the waitroom and `revealed_cards` is empty
/// when 奇跡's look-4 prompt opens.
#[test]
fn q330_single_live_win_cleans_up_before_miracle_auto() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    let performer = game.new_id(MUS_MEMBER);
    let miracle = game.new_id(MIRACLE);
    let mus_hit = game.new_id(MUS_MEMBER);
    game.assert_card_identity(miracle, MIRACLE);

    game.state.player1.stage.stage = [-1, performer, -1];
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart01, 4);
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart06, 4);

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.main_deck.cards[2] = mus_hit;
    game.state.player1.hand.cards = vec![miracle].into();

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(miracle);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();

    let yell_cards = game.state.player1.last_resolution_cards.clone();
    assert!(!yell_cards.is_empty(), "premise: yell flipped a card");

    // No SelectLiveSuccess for a single live — 奇跡's look-4 prompt opens directly.
    game.assert_pending_choice_type(
        "SelectCard",
        "Q330 single-live win: 奇跡's look-4 prompt must open directly",
    );
    assert!(game.state.player1.success_live_card_zone.cards.contains(&miracle));
    for &yc in &yell_cards {
        assert!(game.state.player1.waitroom.cards.contains(&yc));
    }
    assert!(game.state.revealed_cards.is_empty());
    assert!(game.state.resolution_zone.cards.is_empty());

    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);
    assert!(game.state.player1.hand.cards.contains(&mus_hit));
}

/// Q330 negative — when `success_live_card_zone` already holds 1 card, placing
/// `PL!-bp8-021-L` brings the count to 2 (> 1), so its intervening-if condition
/// fails and NO look-4 prompt opens.
#[test]
fn q330_miracle_auto_does_not_fire_when_success_zone_exceeds_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    let performer = game.new_id(MUS_MEMBER);
    let miracle = game.new_id(MIRACLE);
    let prior_success = game.new_id(OTHER_LIVE);
    game.assert_card_identity(miracle, MIRACLE);

    game.state.player1.stage.stage = [-1, performer, -1];
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart01, 4);
    game.state
        .mods
        .add_heart_modifier(performer, HeartColor::Heart06, 4);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(prior_success);

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards = vec![miracle].into();

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(miracle);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();

    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        2,
        "premise: 奇跡 landed as the 2nd success-zone card"
    );
    game.drain_choices_strict(&[], &[]);
}

/// Q330 negative — when `PL!-bp8-021-L` fails performance (insufficient hearts),
/// it goes to the waitroom instead of `success_live_card_zone`, so its 自動
/// must NEVER fire.
#[test]
fn q330_miracle_auto_does_not_fire_on_failed_performance() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    let miracle = game.new_id(MIRACLE);
    game.assert_card_identity(miracle, MIRACLE);

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards = vec![miracle].into();

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(miracle);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();

    assert!(game.state.player1.waitroom.cards.contains(&miracle));
    assert!(game.state.player1.success_live_card_zone.cards.is_empty());
    game.drain_choices_strict(&[], &[]);
}
