//! Behavioural probe: at the real `FirstAttackerPerformance` prompt for
//! `PL!HS-bp5-021-L` (ジョーショーキリュー)'s heart-conversion ability, the bot's
//! full performance chooser (`choice_eval::choose_choice_action`) must pick
//! the member whose conversion actually gains the most `heart01`.
//!
//! Fixture: one already-all-pink member (`PL!HS-bp1-009-P`, heart01 x2,
//! conversion gain 0) next to `PL!HS-bp6-006-P` (heart01 x6 / heart04 x1 /
//! heart06 x1, conversion gain +2 pink). Unconverted pink totals 8 < the
//! live's heart01 x10 need; converting the second member reaches exactly
//! 10, converting the first stays at 8. The filler deck is half pink-free,
//! half pink x1, so the wrong pick's exact pass probability is interior
//! while the right pick's is 1.0. A correct chooser converts the second
//! member.

use rabuka_engine::ability::types::Choice;
use rabuka_engine::bot::solver::choice_eval::choose_choice_action;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

use crate::helpers::{load_real_database, TestGame};

#[test]
fn bot_converts_member_with_most_non_pink_hearts_under_josho() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!HS-bp5-021-L");
    let pink_only = game.id("PL!HS-bp1-009-P");
    let mixed = game.id("PL!HS-bp6-006-P");
    // Half the deck prints no heart01, half prints heart01 x1 (ability-free
    // vanilla `PL!N-bp3-016-N` / `PL!-sd1-010-SD` as flip fodder). With 6
    // blades the wrong conversion (pink 8) still needs 2+ pink flips, so
    // its exact pass probability is interior (~0.9) while the right one
    // (pink 10) is 1.0 — a single realized yell sample ties them, the exact
    // DP does not.
    let filler_zero = game.id("PL!N-bp3-016-N");
    let filler_pink = game.id("PL!-sd1-010-SD");
    game.give_energy(30);
    for _ in 0..15 {
        game.state.player1.main_deck.cards.push(filler_zero);
        game.state.player1.main_deck.cards.push(filler_pink);
        game.state.player2.main_deck.cards.push(filler_zero);
        game.state.player2.main_deck.cards.push(filler_pink);
    }
    game.state.player1.hand.cards.push(pink_only);
    game.state.player1.hand.cards.push(mixed);
    game.play_to_stage(pink_only, MemberArea::LeftSide);
    game.drain_choices();
    game.play_to_stage(mixed, MemberArea::Center);
    game.drain_choices();
    game.state.player1.hand.cards.push(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    // Walk the LiveStart prompts with the REAL bot chooser. The only
    // assertion that matters is which member the conversion lands on.
    let mut converted: Option<i16> = None;
    let mut converted_to_pink = false;
    for _ in 0..12 {
        if !game.state.has_pending_choice() {
            break;
        }
        let acts = game_setup::generate_possible_actions(&game.state);
        if acts.is_empty() {
            break;
        }
        let is_conversion_prompt = matches!(
            game.state.get_pending_choice(),
            Some(Choice::SelectCard { zone, .. }) if zone == "stage"
        ) && game
            .state
            .mods
            .heart_color_multiplier
            .is_empty();
        let chosen = if is_conversion_prompt {
            let a = choose_choice_action(&game.state, &acts, 0);
            converted = a.parameters.as_ref().and_then(|p| p.card_id);
            a
        } else {
            // Ordering/other prompts: let the bot pick too, so the walk
            // reaches the conversion prompt through the production path.
            choose_choice_action(&game.state, &acts, 0)
        };
        let _ = game_setup::execute_action(&mut game.state, &chosen);
        if is_conversion_prompt {
            // The conversion modifier is live-end scoped: read it NOW, before
            // settling advances the game past the live check and clears it.
            converted_to_pink = game
                .state
                .mods
                .heart_color_multiplier
                .get(&mixed)
                .copied()
                == Some(rabuka_engine::card::HeartColor::Heart01);
        }
        game_setup::settle_single_player_state(&mut game.state);
        if !converted.is_some() {
            if let Some(&cid) = game.state.mods.heart_color_multiplier.keys().next() {
                // Auto-select path (single candidate) — not expected with 2
                // eligible members, but record it rather than spinning.
                converted = Some(cid);
                break;
            }
        }
    }

    assert_eq!(
        converted,
        Some(mixed),
        "bot must convert the member with 2 non-pink hearts (bp6-006-P id {mixed}), \
         not the already-all-pink one (bp1-009-P id {pink_only}); \
         multiplier keys now: {:?}",
        game.state.mods.heart_color_multiplier.keys().collect::<Vec<_>>()
    );
    assert!(
        converted_to_pink,
        "the mixed member's hearts must become heart01 immediately after the conversion resolves"
    );
}

/// Leaf-pricing probe for `PL!HS-bp2-025-L` (ココン東西): with two same-turn
/// Baton Touch arrivals on stage and exactly 4 pink available, the
/// end-of-Main leaf must price the live HIGHER than the identical state
/// with baton tracking cleared (need heart01 5 -> 4 after the discount).
/// Identical values mean the projection never prices the discount and no
/// Main-phase exploration arm can ever prefer the second baton.
#[test]
fn leaf_prices_two_baton_discount_for_kokon() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // Filler flips give heart03 (surplus -> heart00 bucket) but no pink, so
    // the only pink source is the board: exactly 4.
    let filler = game.id("PL!-PR-012-PR");
    game.give_energy(60);
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Seed the two arrivals directly: real baton plays would lock the slots
    // (deployed-this-turn), and the leaf only reads stage + baton tracking.
    let b1 = game.new_id("PL!HS-bp1-015-N");
    let b2 = game.new_id("PL!HS-bp6-014-R");
    game.state.player1.stage.stage = [b1, b2, -1];
    game.state.record_baton_touch("p1", Some(b1));
    game.state.record_baton_touch("p1", Some(b2));

    // Board pink: b1/b2 print heart01 x1 each; lift both by +1 so the board
    // holds exactly 4 pink — passes only WITH the -1 discount.
    game.state
        .mods
        .add_heart_modifier(b1, rabuka_engine::card::HeartColor::Heart01, 1);
    game.state
        .mods
        .add_heart_modifier(b2, rabuka_engine::card::HeartColor::Heart01, 1);

    let kokon = game.id("PL!HS-bp2-025-L");
    game.state.player1.hand.cards.push(kokon);
    game.state.current_phase = Phase::Main;

    let db_ref = game.state.card_database.clone();
    let (live_with, _, _) = rabuka_engine::bot::solver::main_dag::evaluate_end_of_main_parts(
        &game.state,
        None,
        false,
        0,
        &db_ref,
    );
    let mut cleared = game.state.sim_clone();
    cleared.clear_baton_touch_tracking();
    let (live_without, _, _) = rabuka_engine::bot::solver::main_dag::evaluate_end_of_main_parts(
        &cleared,
        None,
        false,
        0,
        &db_ref,
    );
    assert!(
        live_with > live_without,
        "leaf must price the two-baton -1 heart01 discount: with={live_with:.4} without={live_without:.4}"
    );
}
