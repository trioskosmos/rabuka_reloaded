//! Q350 — two cost reductions stack on ONE baton-touch play, and the engine
//! must charge their sum exactly once each.
//!
//! Scenario (official Q350): 南ことり `PL!-bp8-003-R＋` (cost 4) and 小泉花陽
//! `PL!-pb2-035-N` (cost 2, 『Printemps』) are on the stage, both ACTIVE.
//! 南ことり `PL!-pb2-012-R` (cost 13) is in hand. Playing her:
//!
//! 1. her own 「このカードをプレイする際」 payment waits the two
//!    differently-named Printemps members → −2 (now both are WAITED);
//! 2. baton-touching the waited ことり into the play takes the granted
//!    reduction 「コストに1足した値」 = 4 + 1 = 5 instead of the ordinary 4.
//!
//! Total paid: 13 − 2 − 5 = **6** — the ruling's answer. Each leg is pinned
//! in isolation below (payment only → 7; grant only → 8), so a 6 that came
//! from double-counting one leg and dropping the other cannot pass.
//!
//! Idiom copied from the sibling `pb2_play_time_wait_payment_…_test.rs`
//! (the payment prompt sequence) and `q326_…_test.rs` (the grant).

use crate::helpers::*;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

/// 南ことり `PL!-pb2-012-R` — printed cost 13, the card being played.
const KOTORI13: &str = "PL!-pb2-012-R";
/// 南ことり `PL!-bp8-003-R＋` — cost 4, prints the baton grant. Centre lane:
/// the baton source.
const GRANT_KOTORI: &str = "PL!-bp8-003-R＋";
/// 小泉花陽 `PL!-pb2-035-N` — cost 2, 『Printemps』, the second payment member.
const HANAYO: &str = "PL!-pb2-035-N";
/// 高坂穂乃果 `PL!-sd1-010-SD` — cost 4, 『Printemps』, NO grant print: the
/// payment-only control's baton source.
const PLAIN4: &str = "PL!-sd1-010-SD";
/// 松浦果南 `PL!S-bp5-012-N` — AZALEA, not Printemps: cannot pay.
const NON_PRINTEMPS: &str = "PL!S-bp5-012-N";

/// Stage `left` (slot 0) and `centre` (slot 1), centre waited iff
/// `centre_waited`; the 13-cost Kotori in hand; `energy` active energy.
/// Returns the game, the hand card's id, and the centre member's id.
fn setup(left: &str, centre: &str, centre_waited: bool, energy: usize) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI13);
    game.assert_card_identity(kotori, KOTORI13);
    game.assert_card_cost(kotori, 13);
    let l = game.id(left);
    let c = game.id(centre);
    game.assert_card_identity(l, left);
    game.assert_card_identity(c, centre);
    assert_eq!(
        game.db.get_card(c).and_then(|card| card.cost),
        Some(4),
        "premise: the baton source costs 4 in every leg of this file"
    );
    game.state.player1.stage.stage = [l, c, -1];
    if centre_waited {
        game.state.mods.add_orientation_modifier(c, "wait");
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(kotori);
    game.give_energy(energy);
    game.state.recalculate_constants();
    (game, kotori, c)
}

fn active_energy(game: &TestGame) -> usize {
    usize::from(game.state.player1.energy_zone.active_count())
}

fn orientation(game: &TestGame, slot: usize) -> Option<String> {
    let cid = game.state.player1.stage.stage[slot];
    game.state
        .mods
        .get_orientation_modifier(cid)
        .map(|s| s.to_string())
}

/// Answer the payment prompt sequence exactly as the sibling file does:
/// Yes/No (`SelectTarget`), then which members (`SelectCard`), then nothing.
fn answer_payment(game: &mut TestGame, yes: bool, pick: &[usize]) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "Q350: the play must pause on the Yes/No payment prompt"
    );
    game.select_choice_option(if yes { 1 } else { 0 });
    if yes {
        assert_eq!(
            game.pending_choice_type().as_deref(),
            Some("SelectCard"),
            "Q350: accepting must ask WHICH two members pay"
        );
        game.select_indices(pick);
    }
    assert!(
        !game.has_pending_choice(),
        "Q350: the play must run to completion once the payment is answered"
    );
}

/// Q350 — the ruling itself. Both reductions apply: 13 − 2 (payment) − 5
/// (granted baton reduction over the just-waited ことり) = 6 for exactly 6
/// energy. The payment waits 花陽 and ことり; the baton then discards ことり.
#[test]
fn q350_both_reductions_apply_and_six_is_paid() {
    let (mut game, kotori, grant_kotori) = setup(HANAYO, GRANT_KOTORI, false, 6);
    assert_eq!(active_energy(&game), 6, "premise: exactly six active energy");

    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("Q350: the play is accepted, then pauses for the payment prompt");
    answer_payment(&mut game, true, &[0, 1]);

    assert_eq!(
        game.state.player1.stage.stage[1],
        kotori,
        "Q350: the 13-cost Kotori lands in the centre lane"
    );
    assert_eq!(
        active_energy(&game),
        0,
        "Q350: 13 − 2 − (4 + 1) = 6 — all six energy are paid, via BOTH legs"
    );
    assert_eq!(
        orientation(&game, 0).as_deref(),
        Some("wait"),
        "Q350: 花陽 paid the −2 by being waited, and stays on stage"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&grant_kotori),
        "Q350: the waited grant-Kotori was discarded by the baton touch"
    );
}

/// Q350 leg isolation — payment only. No grant print anywhere on the board:
/// centre source is a plain cost-4 Printemps. 13 − 2 − 4 = 7.
#[test]
fn q350_payment_without_the_grant_costs_seven() {
    let (mut game, kotori, _plain4) = setup(HANAYO, PLAIN4, false, 7);

    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("Q350 control: the play pauses for the payment prompt");
    answer_payment(&mut game, true, &[0, 1]);

    assert_eq!(
        game.state.player1.stage.stage[1],
        kotori,
        "Q350 control: the play lands in the centre lane"
    );
    assert_eq!(
        active_energy(&game),
        0,
        "Q350 control: 13 − 2 − 4 = 7 with no grant on the board"
    );
}

/// Q350 leg isolation — grant only. The grant-Kotori is already WAITED, so
/// her baton reduction is 5; the payment is DECLINED, so no −2:
/// 13 − 5 = 8, and nobody is waited by the play.
#[test]
fn q350_grant_without_the_payment_costs_eight() {
    let (mut game, kotori, _grant_kotori) = setup(HANAYO, GRANT_KOTORI, true, 8);

    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("Q350 control: the play pauses for the payment prompt");
    answer_payment(&mut game, false, &[]);

    assert_eq!(
        game.state.player1.stage.stage[1],
        kotori,
        "Q350 control: the play lands in the centre lane"
    );
    assert_eq!(
        active_energy(&game),
        0,
        "Q350 control: 13 − (4 + 1) = 8 with the payment declined"
    );
    assert_ne!(
        orientation(&game, 0).as_deref(),
        Some("wait"),
        "Q350 control: declining the payment waits nobody — 花陽 stays active"
    );
}

/// Q350 refusal edge — 5 energy cannot pay the stacked 6. Accepting the
/// payment after the fact must still refuse at the energy check: nothing is
/// spent and the card never leaves the hand.
#[test]
fn q350_five_energy_cannot_pay_the_stacked_six() {
    let (mut game, kotori, _grant_kotori) = setup(HANAYO, GRANT_KOTORI, false, 5);

    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("Q350: the play is accepted, then pauses for the payment prompt");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "Q350: the payment offer must be made before any energy check"
    );
    let r = TurnEngine::resume_with_choice(&mut game.state, Some(1), None);
    assert!(r.is_ok(), "Q350: accepting the payment advances to the member pick: {r:?}");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Q350: the member pick must follow the acceptance"
    );
    let r = TurnEngine::resume_with_choice(
        &mut game.state,
        None,
        Some(smallvec::smallvec![0usize, 1]),
    );
    assert!(
        r.is_err(),
        "Q350: 13 − 2 − 5 = 6 > 5 energy — the resumed play must be refused"
    );
    assert_eq!(active_energy(&game), 5, "Q350: a refused play pays nothing");
    assert!(
        game.state.player1.hand.cards.contains(&kotori),
        "Q350: the card never left the hand"
    );
}

/// Q350 distractor — the second staged member is AZALEA, not Printemps, so
/// the payment cannot be made at all: no offer is raised, and the (active)
/// grant-Kotori baton costs the ordinary 13 − 4 = 9.
#[test]
fn q350_non_printemps_second_member_means_no_payment_offer() {
    let (mut game, kotori, _grant_kotori) = setup(NON_PRINTEMPS, GRANT_KOTORI, false, 9);

    let r = game.try_play_to_stage(kotori, MemberArea::Center);
    assert!(
        !game.has_pending_choice(),
        "Q350: one Printemps member cannot pay — no offer may be raised"
    );
    r.expect("Q350: 9 energy covers 13 − 4 with no reduction available");
    assert_eq!(
        active_energy(&game),
        0,
        "Q350: the ordinary baton price 9 is charged"
    );
    assert_eq!(
        game.state.player1.stage.stage[1],
        kotori,
        "Q350: the play lands in the centre lane"
    );
}
