//! Q327 — two ライブ開始時 blade-colour conversions resolve in the player's
//! chosen order; the LAST one applied wins (Q327, `qa_data.json:406`).
//!
//! ```text
//! 星空 凛 PL!-bp8-005-R＋    b_heart01/02/03/04/06 + ALL → b_heart05 (Yellow)
//! VIVID WORLD PL!N-bp4-025-L b_heart01/02/04/05/06 + ALL → b_heart03 (Blue)
//! ```
//!
//! The two conversions write `mods.blade_type_modifiers` on every stage member.
//! The official answer makes the LAST resolved conversion authoritative:
//! 凛→VIVID ⇒ all `[青ブレードハート]`/Blue, VIVID→凛 ⇒ all
//! `[黄ブレードハート]`/Yellow. The test drives the REAL `SelectAutoAbility`
//! ordering prompt raised by the live-start scan, picks each card by its
//! `card_id` (never by a positional guess), and reads the modifiers while the
//! `live_end` temporary effects are still live.
//!
//! Non-vacuity: the two orders must produce DIFFERENT colours. An engine that
//! silently dropped either ability would give the same colour in both orders,
//! so the pair is its own positive control. A third assertion pins that the
//! modifier reached all three stage members, not just the source card.

use crate::helpers::*;
use rabuka_engine::ability::types::{AutoAbilityOption, Choice};
use rabuka_engine::card::BladeColor;
use rabuka_engine::turn::TurnEngine;

const RIN: &str = "PL!-bp8-005-R\u{ff0b}";
const VIVID: &str = "PL!N-bp4-025-L";
const FILLER: &str = "PL!-sd1-010-SD";

/// Drive both live-start abilities and resolve them with `first` picked first.
/// Returns the final (card_id, colour) modifier pairs.
fn resolve_order(first_is_rin: bool) -> (i16, i16, Vec<(i16, BladeColor)>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rin = game.new_id(RIN);
    let vivid = game.new_id(VIVID);
    game.assert_card_identity(rin, RIN);
    game.assert_card_identity(vivid, VIVID);
    let m1 = game.new_id(FILLER);
    let m2 = game.new_id(FILLER);
    game.state.player1.stage.stage = [rin, m1, m2];
    game.state.player1.live_card_zone.cards.push(vivid);

    // The scan enqueues BOTH abilities before either resolves.
    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    let wanted = if first_is_rin { rin } else { vivid };
    match game.get_pending_choice().clone() {
        Choice::SelectAutoAbility { options, .. } => {
            assert_eq!(
                options.len(),
                2,
                "both live-start abilities must be pending — got {:?}",
                options
            );
            let idx = options
                .iter()
                .position(|o: &AutoAbilityOption| o.card_id == Some(wanted))
                .unwrap_or_else(|| {
                    panic!("Q327: the ordering prompt lacks {wanted}: {options:?}")
                });
            game.select_option(idx as i16);
        }
        other => panic!("Q327: expected the live-start ordering prompt, got {other:?}"),
    }
    // Answer any residual auto-order prompt without changing the resolution
    // order — there should be none after the first pick, but a loud fallback
    // keeps a soft guard out of the test.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q327: runaway ordering prompt");
        match choice {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("Q327: unexpected prompt after the pick: {other:?}"),
        }
    }

    let mods: Vec<(i16, BladeColor)> = game
        .state
        .mods
        .blade_type_modifiers
        .iter()
        .map(|(id, color)| (*id, *color))
        .collect();
    (rin, vivid, mods)
}

/// Q327 — 凛 → VIVID: VIVID resolves LAST, so its `b_heart03` (Blue) wins.
/// `qa_data.json:406` — all hearts become `[青ブレードハート]`.
#[test]
fn q327_rin_then_vivid_leaves_the_vivid_colour() {
    let (_rin, vivid, mods) = resolve_order(true);
    assert_eq!(mods.len(), 3, "all three stage members must carry the modifier");
    for (id, colour) in &mods {
        assert_eq!(
            *colour,
            BladeColor::Blue,
            "card {id} (vivid={vivid}) should end on VIVID's b_heart03 (Blue) — last resolved wins"
        );
    }
}

/// Q327 — VIVID → 凛: 凛 resolves LAST, so its `b_heart05` (Yellow) wins.
/// `qa_data.json:406` — all hearts become `[黄ブレードハート]`.
#[test]
fn q327_vivid_then_rin_leaves_the_rin_colour() {
    let (rin, _vivid, mods) = resolve_order(false);
    assert_eq!(mods.len(), 3, "all three stage members must carry the modifier");
    for (id, colour) in &mods {
        assert_eq!(
            *colour,
            BladeColor::Yellow,
            "card {id} (rin={rin}) should end on 星空 凛's b_heart05 (Yellow) — last resolved wins"
        );
    }
}

/// Q327 — the two orders cannot collapse to one colour. This is the positive
/// control that makes the two pins above evidence rather than tautologies.
#[test]
fn q327_player_chosen_order_changes_the_final_colour() {
    let (_, _, a) = resolve_order(true);
    let (_, _, b) = resolve_order(false);
    assert_eq!(a.len(), 3);
    assert_eq!(b.len(), 3);
    let ca = a[0].1;
    let cb = b[0].1;
    assert_ne!(
        ca, cb,
        "Q327: choosing the resolution order must change which conversion wins"
    );
    assert!(
        a.iter().all(|(_, c)| *c == ca) && b.iter().all(|(_, c)| *c == cb),
        "the conversion must reach the whole stage, not a single card"
    );
}
