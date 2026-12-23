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

    game.state.player1.refresh(&game.db);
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

#[test]
fn resolve_target_player_honors_explicit_p2_id_and_main_clears_reveals() {
    let mut game = TestGame::new(load_real_database());
    // Explicit "p2" / "player2" must resolve to player2, never default to player1
    // (caught by 100-deck sweep where P2's move_from_revealed gave cards to P1).
    assert_eq!(
        game.state.try_resolve_target_player("p2").expect("explicit p2 resolves").id.as_ref(),
        "p2"
    );
    assert_eq!(
        game.state.try_resolve_target_player_mut("p2").expect("explicit p2 resolves").id.as_ref(),
        "p2"
    );
    assert_eq!(
        game.state.try_resolve_target_player("p1").expect("explicit p1 resolves").id.as_ref(),
        "p1"
    );

    // P1's Main-phase reveals must clear when transitioning to P2's turn.
    let card = game.new_id("PL!-bp6-003-R＋");
    game.advance_to_phase(Phase::Main);
    game.state.push_revealed_card(
        card,
        None,
        false,
        Some(0),
        rabuka_engine::game_state::RevealType::Ability,
    );
    assert_eq!(game.state.revealed_cards.len(), 1);
    game.pass(); // FirstAttackerNormal Main -> SecondAttackerNormal Active
    assert!(
        game.state.revealed_cards.is_empty(),
        "P1 Main-phase reveals must be cleared when entering SecondAttackerNormal"
    );
}

/// A1 (E11 residual): an unresolvable "self"/"opponent" must NEVER be
/// silently attributed to a real seat — that default offered P2's
/// ability choices to P1. The only resolvers are fail-closed (`None`);
/// the legacy defaulting wrappers were deleted in wave 2 so no caller
/// can fall back to a guessed seat.
#[test]
fn unresolvable_target_never_defaults_to_a_real_seat() {
    let mut game = TestGame::new(load_real_database());
    // No queue entry, no activating card: "self"/"opponent" have no truthful seat.
    assert_eq!(game.state.resolve_target_seat("self"), None);
    assert_eq!(game.state.resolve_target_seat("opponent"), None);
    assert_eq!(game.state.resolve_target_seat("both"), None);
    assert_eq!(game.state.resolve_target_seat("bogus"), None);
    assert!(game.state.try_resolve_target_player("self").is_none());
    assert!(game.state.try_resolve_target_player_mut("opponent").is_none());
    assert!(game.state.try_opponent_id("bogus").is_none());
    assert_eq!(game.state.try_seat_index_by_id(""), None);
    assert_eq!(game.state.try_seat_index_by_id("nobody"), None);

    // No master, no located activating card: nothing resolved, and both
    // real hands are untouched (a refusal must not mutate anyone).
    assert!(game.state.player1.hand.cards.is_empty());
    assert!(game.state.player2.hand.cards.is_empty());

    // Once the activating card is locatable in P2's zones, "self" IS P2
    // and "opponent" IS P1 — resolution follows evidence, not defaults.
    let p2_card = lane_card(&mut game);
    game.state.player2.hand.cards.push(p2_card);
    game.state.activating_card = Some(p2_card);
    assert_eq!(game.state.resolve_target_seat("self"), Some(1));
    assert_eq!(game.state.resolve_target_seat("opponent"), Some(0));
    assert_eq!(
        game.state.try_resolve_target_player("self").unwrap().id.as_ref(),
        game.state.player2.id.as_ref()
    );
    assert_eq!(
        game.state.try_opponent_id("p2").unwrap().as_ref(),
        game.state.player1.id.as_ref()
    );
    // Explicit seat labels always resolve without any master.
    assert_eq!(game.state.resolve_target_seat("p1"), Some(0));
    assert_eq!(game.state.resolve_target_seat("player2"), Some(1));
}

/// Mint one pooled card id for `unresolvable_target_never_defaults_to_a_real_seat`.
fn lane_card(game: &mut TestGame) -> i16 {
    game.new_id("PL!-sd1-010-SD")
}

#[test]
fn deck_reveal_prunes_stale_other_ability_reveals_without_touching_p1_hand() {
    let mut game = TestGame::new(load_real_database());
    let maki_p2 = game.new_id("PL!-bp6-006-R＋");
    let other_src = game.new_id("PL!-PR-014-PR");
    let p1_hand_card = game.new_id("PL!-sd1-010-SD");
    let p2_cost_card = game.new_id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");
    crate::helpers::fill_decks(&mut game, filler);

    game.state.player2.stage.stage = [maki_p2, -1, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(p1_hand_card);
    game.state.player2.hand.cards.clear();
    game.state.player2.hand.cards.push(p2_cost_card);
    game.advance_to_phase(Phase::Main);
    game.set_active_side(crate::helpers::Side::P2);

    // Seed a stale `RevealType::Ability` entry from an earlier ability (e.g. Umi
    // revealing P1's hand) plus a Yell entry that must survive.
    let yell_card = game.new_id("PL!-sd1-010-SD");
    game.state.push_revealed_card(
        p1_hand_card,
        Some(other_src),
        false,
        Some(0),
        rabuka_engine::game_state::RevealType::Ability,
    );
    game.state.push_revealed_card(
        yell_card,
        None,
        false,
        Some(1),
        rabuka_engine::game_state::RevealType::Yell,
    );

    // Activate Maki's 起動 (discard 1 -> choose color -> reveal 5 from deck_top ->
    // sweep remaining revealed_cards to P2's waitroom).
    game.activate_ability_for(crate::helpers::Side::P2, maki_p2)
        .expect("Maki 起動 must activate");
    // Discard 1 from P2's hand, then choose a heart color, then finish any select.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "runaway choice loop while resolving Maki");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. }
            | rabuka_engine::ability::types::Choice::SelectHeartColor { .. } => {
                game.select_generated(0);
            }
            other => panic!("unexpected choice while resolving Maki: {:?}", other),
        }
    }

    assert!(
        game.state.player1.hand.cards.contains(&p1_hand_card),
        "P1's hand card must remain in P1's hand"
    );
    assert!(
        !game.state.player2.waitroom.cards.contains(&p1_hand_card),
        "stale RevealType::Ability entry from another card must be pruned before Maki's deck reveal so P1's hand card is never duplicated into P2's waitroom"
    );
    assert!(
        !game.state.revealed_cards.contains(&p1_hand_card),
        "stale RevealType::Ability entry must no longer be in revealed_cards"
    );
}
