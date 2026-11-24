//! Q287 — several ライブ開始時 abilities are standing by. One of them
//! (exemplified by 天王寺璃奈 `PL!N-bp8-009-R＋`) leaves the live-card zone
//! with no cards. The OTHER queued ライブ開始時 abilities must still resolve.
//!
//! The rule is about the QUEUE, not about re-validating a live card at
//! resolution time: the scan enqueues every live-start ability before any of
//! them runs, so emptying the zone cannot retroactively cancel a sibling that
//! is already waiting. The test drives the real scan, asserts the
//! `SelectAutoAbility` ordering prompt, empties the live zone while both
//! abilities are still queued, then resolves both and reads the observable of
//! the non-emptying ability (星空 凛's `blade_type_modifier`).
//!
//! Non-vacuity: a positive control with the zone intact proves the harness can
//! observe 凛's modifier, and an explicit assertion proves the zone was empty
//! when the sibling resolved.

use crate::helpers::*;
use rabuka_engine::ability::types::{AutoAbilityOption, Choice};
use rabuka_engine::card::BladeColor;
use rabuka_engine::turn::TurnEngine;

const RIN: &str = "PL!-bp8-005-R\u{ff0b}";
const RINNE: &str = "PL!N-bp8-009-R\u{ff0b}";
const LIVE: &str = "PL!-sd1-020-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn run(empty_zone: bool) -> (bool, Vec<(i16, BladeColor)>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rin = game.new_id(RIN);
    let rinne = game.new_id(RINNE);
    game.assert_card_identity(rin, RIN);
    game.assert_card_identity(rinne, RINNE);
    let m1 = game.new_id(FILLER);
    game.state.player1.stage.stage = [rin, rinne, m1];
    let live = game.id(LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // The scan must batch BOTH abilities before either resolves.
    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    let options = match game.get_pending_choice().clone() {
        Choice::SelectAutoAbility { options, .. } => options,
        other => panic!("Q287: expected both live-start abilities pending, got {other:?}"),
    };
    assert_eq!(options.len(), 2, "both live-start abilities must be queued");
    assert!(
        options.iter().any(|o: &AutoAbilityOption| o.card_id == Some(rin))
            && options.iter().any(|o: &AutoAbilityOption| o.card_id == Some(rinne)),
        "the prompt must contain both Rin and Rinne, got {options:?}"
    );

    if empty_zone {
        // Model the Q287 situation: one queued ability has emptied the live
        // card zone. The sibling is still standing by in the queue.
        game.state.player1.live_card_zone.cards.clear();
        assert!(
            game.state.player1.live_card_zone.cards.is_empty(),
            "observable precondition: the zone really is empty before resolution"
        );
    }

    // Pick Rin from the ordering prompt. The queue then drains BOTH abilities
    // in sequence — no second ordering prompt is raised once only one entry is
    // left. Answer every downstream prompt strictly rather than with a soft
    // guard: a skipped optional cost would silently cancel Rinne's zone effect.
    match game.get_pending_choice().clone() {
        Choice::SelectAutoAbility { options, .. } => {
            let idx = options
                .iter()
                .position(|o: &AutoAbilityOption| o.card_id == Some(rin))
                .unwrap_or_else(|| panic!("Q287: Rin vanished from the ordering prompt"));
            game.select_option(idx as i16);
        }
        other => panic!("Q287: expected the ordering prompt, got {other:?}"),
    }
    let mut prompts = 0usize;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        prompts += 1;
        assert!(prompts < 12, "Q287: runaway prompt loop");
        match choice {
            // 璃奈's live-start has an optional 「デッキの一番下を控え室に」 cost.
            Choice::SelectTarget {
                target,
                options: Some(opts),
                ..
            } if target.as_str() == "pay_optional_cost:skip_optional_cost" => {
                let yes = opts
                    .iter()
                    .position(|o| o.eq_ignore_ascii_case("yes"))
                    .unwrap_or(opts.len().saturating_sub(1));
                game.select_choice_option(yes);
            }
            Choice::SelectCard { zone, .. } if zone.as_str() == "deck_bottom" => {
                game.select_indices(&[0]);
            }
            other => panic!("Q287: unexpected downstream prompt: {other:?}"),
        }
    }

    // Both abilities really resolved: Rinne's cost moved a card off the deck
    // bottom, and Rin installed its conversion on the whole stage.
    assert!(
        !game.state.player1.waitroom.cards.is_empty(),
        "Rinne's live-start cost must have placed a card in the waitroom"
    );

    let mods: Vec<(i16, BladeColor)> = game
        .state
        .mods
        .blade_type_modifiers
        .iter()
        .map(|(id, c)| (*id, *c))
        .collect();
    (empty_zone, mods)
}

/// Q287 — 星空 凛's live-start conversion still resolves after the live zone
/// has been emptied, and reaches every stage member.
#[test]
fn q287_other_live_start_ability_resolves_after_zone_is_emptied() {
    let (was_empty, mods) = run(true);
    assert!(was_empty, "the scenario under test is the emptied-zone one");
    assert_eq!(
        mods.len(),
        3,
        "Q287: the sibling ライブ開始時 ability must still process and reach \
         the whole stage — got {mods:?}"
    );
    assert!(
        mods.iter().all(|(_, c)| *c == BladeColor::Yellow),
        "凛's b_heart05 conversion must be applied in full: {mods:?}"
    );
}

/// Q287 positive control — the same observable with the live zone intact.
/// Without this the pin above could pass against an engine that applies 凛's
/// modifier through some unrelated path.
#[test]
fn q287_control_the_sibling_resolves_with_the_zone_intact_too() {
    let (was_empty, mods) = run(false);
    assert!(!was_empty);
    assert_eq!(mods.len(), 3, "the control must show the same effect observable");
    assert!(mods.iter().all(|(_, c)| *c == BladeColor::Yellow));
}

/// Q287 driven behaviorally: Rinne's OWN live-start ability empties the live
/// zone (leg 1 moves the only live-zone card to the deck top), and the sibling
/// 凛 conversion still resolves. No manual `live_card_zone.clear()` here —
/// the engine produces the emptied state the ruling describes.
#[test]
fn q287_rinne_empties_the_zone_and_the_sibling_still_resolves() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rin = game.new_id(RIN);
    let rinne = game.new_id(RINNE);
    let m1 = game.new_id(FILLER);
    game.state.player1.stage.stage = [rin, rinne, m1];

    // One score≤2 虹ヶ咲 live is the only occupant, so Rinne's leg 1 empties
    // the zone when it moves that card to the deck top.
    let niji_live = game.id("PL!N-bp3-027-L");
    game.state.player1.live_card_zone.cards.push(niji_live);
    game.assert_card_score(niji_live, 2);

    // Rinne's optional cost mills the deck bottom; make it a live so the
    // 「これにより…」 gate opens.
    // Exactly one live in deck: the cost empties the deck, the refresh puts
    // that live back into the deck and leaves the waitroom empty, so leg 2 has
    // nothing to place and the zone STAYS empty (Q332's own mechanism).
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(game.new_id("PL!-sd1-020-SD"));

    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    match game.get_pending_choice().clone() {
        Choice::SelectAutoAbility { options, .. } => {
            let idx = options
                .iter()
                .position(|o| o.card_id == Some(rinne))
                .expect("Q287: Rinne must be in the ordering prompt");
            game.select_option(idx as i16);
        }
        other => panic!("Q287: expected the ordering prompt, got {other:?}"),
    }

    // Strictly answer Rinne's optional cost and any downstream pick.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 12, "Q287: runaway prompt");
        match choice {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" => game.select_option(1),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_option(0),
            other => panic!("Q287: unexpected prompt: {other:?}"),
        }
    }

    assert!(
        game.state.player1.live_card_zone.cards.is_empty(),
        "Q287 premise: Rinne's own ability emptied the live zone"
    );
    let mods: Vec<BladeColor> = game
        .state
        .mods
        .blade_type_modifiers
        .values()
        .copied()
        .collect();
    assert_eq!(
        mods.len(),
        3,
        "Q287: 凛's conversion still reaches all three stage members"
    );
    assert!(
        mods.iter().all(|c| *c == BladeColor::Yellow),
        "Q287: the full b_heart05 conversion must land: {mods:?}"
    );
}
