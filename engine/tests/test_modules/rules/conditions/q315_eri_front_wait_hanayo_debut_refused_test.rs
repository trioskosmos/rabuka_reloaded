//! Q315 — 絢瀬絵里 `PL!-pb2-002-R` 常時 × 小泉花陽 `PL!-pb2-008-R` 登場.
//!
//! Eri's printed rule: 「このメンバーの正面のエリアには、元々持つハートの数が
//! 4つ以下のメンバーは、ウェイト状態で登場する。」
//! Hanayo (1 printed heart) appears in that front area and is therefore ALREADY
//! waited when her 登場 cost 「このメンバーをウェイトにしてもよい」 would be
//! paid. Q315 answers いいえ: the cost is unpayable, so the 登場 ability is
//! refused and its look-at-four produces no effect at all.
//!
//! The control places the same Hanayo outside Eri's front area: she appears
//! active, the self-wait cost prompt IS offered, and the very same deck is
//! looked through. That is the positive control proving the main test's
//! absence is caused by the wait, not by an inert fixture.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

const ERI: &str = "PL!-pb2-002-R";
const HANAYO: &str = "PL!-pb2-008-R";
const FILLER: &str = "PL!-sd1-010-SD";
/// μ's live with need_heart total 14 (>= the printed 8) — a valid 登場 target.
const MUS_LIVE: &str = "PL!-bp3-021-L";

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    let eri = game.id(ERI);
    let hanayo = game.id(HANAYO);
    let mus_live = game.id(MUS_LIVE);
    game.assert_card_identity(eri, ERI);
    game.assert_card_identity(hanayo, HANAYO);
    game.assert_card_in_group(hanayo, "μ's", "Hanayo is μ's");
    game.assert_card_in_group(mus_live, "μ's", "the 登場 target is a μ's live");
    game.assert_card_type(mus_live, "live_card", "the 登場 target is a live card");

    // Premise of the ≤4 bound: Hanayo's PRINTED heart total is within it.
    let printed = game
        .db
        .get_card(hanayo)
        .unwrap()
        .base_heart
        .as_ref()
        .map(|h| h.hearts.values().sum::<u8>())
        .unwrap_or(0);
    assert!(
        printed <= 4,
        "Q315 fixture: Hanayo must print at most 4 hearts, got {printed}"
    );

    game.state.player1.hand.cards.push(eri);
    game.state.player1.hand.cards.push(hanayo);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(mus_live);
    for _ in 0..3 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(game.id(FILLER));
    }
    game.give_energy(10);
    (eri, hanayo, mus_live)
}

/// Q315 — Hanayo appears in Eri's front (centre). She arrives waited, and the
/// 登場 ability refuses: no cost prompt, no look, no hand addition.
#[test]
fn q315_front_hanayo_is_wait_and_debut_effect_does_not_run() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (eri, hanayo, mus_live) = setup(&mut game);

    // Eri must already be on the board when Hanayo appears.
    game.play_to_stage(eri, MemberArea::RightSide);
    assert_eq!(
        game.state.mods.get_orientation_modifier(eri),
        None,
        "Eri herself appears active"
    );

    let deck_before = game.state.player1.main_deck.cards.clone();
    let hand_before = game.state.player1.hand.cards.clone();
    let wait_before = game.state.player1.waitroom.cards.len();

    game.play_to_stage(hanayo, MemberArea::Center);

    assert_eq!(
        game.state.mods.get_orientation_modifier(hanayo).map(|s| s.to_string()),
        Some("wait".to_string()),
        "Q315: Eri's replacement rule waits Hanayo on appearance"
    );
    assert!(
        game.state.player1.stage.stage.contains(&hanayo),
        "Hanayo is on stage (waited), not discarded"
    );
    assert!(
        !game.has_pending_choice(),
        "Q315: an already-waited member cannot offer the self-wait 登場 cost, \
         so the whole ability is refused — got {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "the look-at-four must not happen when the ability is refused"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait_before,
        "no revealed cards were discarded"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mus_live),
        "the μ's live stayed in the deck: the 登場 reward clause never ran"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before.len() - 1,
        "only Hanayo left hand (to the stage); nothing was added by the 登場"
    );
}

/// Q315 positive control — the SAME Hanayo and SAME deck, but she appears in a
/// side slot (not Eri's front). She is active, so the self-wait cost CAN be
/// paid and the look-at-four resolves, adding the μ's live to hand.
#[test]
fn q315_control_hanayo_outside_front_pays_cost_and_debut_runs() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (eri, hanayo, mus_live) = setup(&mut game);

    game.play_to_stage(eri, MemberArea::RightSide);
    game.play_to_stage(hanayo, MemberArea::LeftSide);

    assert_eq!(
        game.state.mods.get_orientation_modifier(hanayo),
        None,
        "control: outside Eri's front, Hanayo appears active"
    );
    assert!(
        game.has_pending_choice(),
        "control: the optional self-wait 登場 cost must be offered"
    );
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => {
            assert_eq!(
                target, "pay_optional_cost:skip_optional_cost",
                "the 'てもよい' cost prompt"
            );
        }
        other => panic!("Q315 control: unexpected 登場 cost prompt: {other:?}"),
    }
    game.select_option(1); // pay the self-wait cost

    assert_eq!(
        game.state.mods.get_orientation_modifier(hanayo).map(|s| s.to_string()),
        Some("wait".to_string()),
        "control: paying the cost waits Hanayo"
    );

    // The look-at-four selection must now be pending; take the μ's live by
    // generated-action identity, not by ordinal.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "control: the look-and-select must run"
    );
    let action = game
        .generated_actions()
        .into_iter()
        .find(|a| {
            a.action_type == ActionType::ChoiceSelect
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(mus_live)
                && a.parameters.as_ref().and_then(|p| p.disabled) != Some(true)
        })
        .expect("generated action for the qualifying μ's live");
    let idx = action
        .parameters
        .as_ref()
        .and_then(|p| p.card_index)
        .expect("index of the μ's live in the looked-at cards");
    TurnEngine::resume_with_choice(&mut game.state, None, Some(vec![idx].into()))
        .expect("take the μ's live");

    assert!(
        game.state.player1.hand.cards.contains(&mus_live),
        "control: the μ's live reached hand — the 登場 effect really runs \
         when the cost is payable"
    );
    assert!(
        game.state.player1.waitroom.cards.len() >= 3,
        "control: the other three looked-at cards go to the waitroom"
    );
    assert_eq!(game.pending_choice_type(), None, "control fully resolves");
}
