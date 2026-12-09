//! Red/green pins for the phase-boundary hygiene invariant.
//!
//! `conservation.rs` has a multiset oracle; this module pins the second half:
//! a transient yell/reveal/performance flag must not survive the live that
//! created it. The check is invoked by `advance_phase` at turn rollover, so
//! these tests cover both the oracle itself and the wiring.

use crate::helpers::{load_real_database, TestGame};
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

#[test]
fn fresh_state_passes_the_boundary_check() {
    let game = TestGame::new(load_real_database());
    assert!(
        game.state.check_phase_boundary_hygiene().is_ok(),
        "a game that has not run a live must have no transient state to leak"
    );
}

#[test]
fn every_leaked_transient_is_named_by_the_check() {
    let mut game = TestGame::new(load_real_database());
    let card = game.id("PL!-sd1-010-SD");

    game.state.yell_occurred = true;
    game.state.re_yell_occurred = true;
    game.state.revealed_cards.push(card);
    game.state.yell_count_modifiers.push((1, 1));
    game.state.cheer_check_base = Some(4);
    game.state
        .mods
        .heart_color_multiplier
        .insert(card, HeartColor::Heart03);
    game.state.mods.orange_blade_grant[0] = true;

    let leaks = game.state.phase_boundary_leaks();
    for expected in [
        "yell_occurred",
        "re_yell_occurred",
        "revealed_cards",
        "yell_count_modifiers",
        "cheer_check_base",
        "mods.heart_color_multiplier",
        "mods.orange_blade_grant",
    ] {
        assert!(
            leaks.contains(&expected),
            "a leaked {expected} must be named by the invariant, got {leaks:?}"
        );
    }
    assert!(
        game.state.check_phase_boundary_hygiene().is_err(),
        "the hard form must reject the same state"
    );
}

#[test]
fn turn_rollover_enforces_the_invariant() {
    let mut game = TestGame::new(load_real_database());
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.drain_choices();
    // Inject the exact class of leak the invariant exists for — a yell flag
    // still armed after the live closed. The engine's rollover check must
    // abort the phase transition rather than carry it into the next turn.
    game.state.yell_occurred = true;
    let rollover = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| game.pass()));
    assert!(
        rollover.is_err(),
        "turn rollover must reject a leaked yell flag instead of entering the next turn with it"
    );
    // The refusal is a debug abort at the END of the rollover mutation block
    // (there is no rollback), so the positive pin is that the invariant still
    // SEES the leak afterwards — i.e. the abort was attributed to this flag
    // and not to some unrelated transient the rollover happened to leave.
    let leaks = game.state.phase_boundary_leaks();
    assert!(
        leaks.contains(&"yell_occurred"),
        "the leaked flag must still be named after the refusal, got {leaks:?}"
    );
}

#[test]
fn yell_count_modifiers_cleared_at_rollover_even_without_temporary_effects() {
    let mut game = TestGame::new(load_real_database());
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.drain_choices();
    // Simulate `modify_yell_count` firing during a live where NO live-scoped
    // TemporaryEffect was registered (caught by the 30-deck real-deck arena
    // sweep). Turn rollover must clear it unconditionally instead of skipping
    // cleanup when `temporary_effects` is empty.
    game.state.temporary_effects.clear();
    game.state.add_yell_count_modifier(1, 2);
    game.state.cheer_check_base = Some(3);

    game.pass();

    assert!(
        game.state.yell_count_modifiers.is_empty(),
        "yell_count_modifiers must be cleared at turn rollover even with no TemporaryEffect"
    );
    assert_eq!(
        game.state.cheer_check_base, None,
        "cheer_check_base must be cleared at turn rollover even with no TemporaryEffect"
    );
    assert!(
        game.state.check_phase_boundary_hygiene().is_ok(),
        "phase-boundary hygiene must pass after turn rollover"
    );
}

#[test]
fn main_phase_reveals_do_not_bleed_into_live_phase() {
    let mut game = TestGame::new(load_real_database());
    let card = game.id("PL!HS-bp5-001-SEC");
    game.advance_to_phase(Phase::Main);
    // Simulate a Main-phase look-and-reveal-into-hand leaving an Ability reveal
    // in revealed_cards. Entering LiveCardSetFirstAttacker must clear it so a
    // LiveStart reveal ability cannot offer the stale hand card and duplicate it.
    game.state.player1.hand.cards.push(card);
    game.state.push_revealed_card(
        card,
        None,
        false,
        Some(0),
        rabuka_engine::game_state::RevealType::Ability,
    );
    assert_eq!(game.state.revealed_cards.len(), 1);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    assert!(
        game.state.revealed_cards.is_empty(),
        "Main-phase reveals must be cleared upon entering LiveCardSetFirstAttacker"
    );
}

#[test]
fn deck_refresh_prunes_refreshed_yell_cards_from_revealed_cards() {
    let mut game = TestGame::new(load_real_database());
    let card = game.new_id("PL!HS-bp8-006-R");
    // Card yelled and drained to waitroom, then player1 refreshes waitroom into main_deck.
    game.state.player1.main_deck.cards.clear();
    game.state.player1.waitroom.cards.push(card);
    game.state.push_revealed_card(
        card,
        None,
        false,
        Some(0),
        rabuka_engine::game_state::RevealType::Yell,
    );
    assert_eq!(game.state.revealed_cards.len(), 1);

    game.state.player1.refresh();
    game.state.collect_pending_player_events();

    assert!(
        game.state.player1.main_deck.cards.contains(&card),
        "refresh must shuffle waitroom card back into main_deck"
    );
    assert!(
        !game.state.revealed_cards.contains(&card),
        "refreshed yell card must be pruned from revealed_cards so LiveSuccess cannot duplicate it"
    );
}
