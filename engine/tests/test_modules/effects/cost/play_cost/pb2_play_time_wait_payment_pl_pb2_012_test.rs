//! 南ことり `PL!-pb2-012-P＋` — the pre-play PAYMENT step (docs/FINDINGS.md PLT).
//!
//! このカードをプレイする際、自分のステージにいる名前の異なる『Printemps』のメンバーを
//! 2人ウェイトにしてもよい。そうしたとき、このカードのコストは２減る。
//!
//! # What this file proves, and what the sibling file proves
//!
//! The sibling `pb2_optional_two_distinct_printemps_wait_costs_two_less_…_test.rs`
//! measures the *gate* (「2人」「名前の異なる」「『Printemps』」「ステージ」) and the
//! *parse shape*. Neither of those can show a discount, because until the payment
//! step existed nothing ever charged for one: `is_play_time_cost` keeps the
//! `modify_cost` out of the constant pass, so the −2 was simply unreachable.
//!
//! These tests close that loop end-to-end on the real card. The observable is the
//! **energy actually paid**, which is the only thing a cost reduction can change
//! that the player would notice:
//!
//! * 11 energy and a paid reduction → the play succeeds and all 11 is spent;
//! * 13 energy and a DECLINED reduction → 13 is spent, leaving nothing;
//! * 11 energy and a declined reduction → the play is refused.
//!
//! The last one is the one that would have passed silently under the old phantom
//! aura, so it is the guard: "costs 11" and "costs 13 unless you pay" are
//! different games, and only the decline case can tell them apart.
//!
//! # Why the payment members sit in the SIDE areas
//!
//! `stage.stage` is `[LeftSide, Center, RightSide]`, so putting the two payment
//! members in slots 0 and 1 would leave **Center occupied** — and a play into
//! Center is then a BATON TOUCH, which subtracts the replaced member's cost from
//! what you pay. That silently turns a 13-cost play into 13−2−4 = 7 and makes
//! every energy assertion measure the baton, not the reduction. The payment
//! members therefore go in the two side areas and Kotori is played into the
//! empty Center.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KOTORI: &str = "PL!-pb2-012-P＋"; // 南 ことり, printed cost 13
const P_HANAYOME: &str = "PL!-bp6-017-N"; // 小泉花陽, Printemps
const P_KOTORI2: &str = "PL!-bp5-012-N"; // 南 ことり, Printemps, a different name
const P_HONOKA: &str = "PL!-sd1-010-SD"; // 高坂 穂乃果, Printemps, a third name
const NON_PRINTEMPS: &str = "PL!S-bp5-012-N"; // 松浦果南, AZALEA

/// Kotori in hand, `own` staged into the given slots, and `energy` active energy.
/// Nothing else on the board.
fn setup_at(slots: &[(usize, &str)], energy: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    game.assert_card_cost(kotori, 13);
    for &(slot, card_no) in slots {
        game.state.player1.stage.stage[slot] = game.id(card_no);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(kotori);
    game.give_energy(energy);
    (game, kotori)
}

/// Two differently-named Printemps members in the SIDE areas, Center empty.
fn setup(energy: usize) -> (TestGame, i16) {
    setup_at(&[(0, P_HANAYOME), (2, P_KOTORI2)], energy)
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

/// Answer the two-step payment prompt: the Yes/No, then (on Yes) WHICH members.
///
/// Written as an explicit sequence rather than a `while has_pending_choice()`
/// drain loop: a drain loop answers whatever arrives with index 0, so a mistyped
/// prompt and a correct answer look identical. Here each step asserts the exact
/// prompt it expects and the whole thing ends by asserting that nothing is left
/// pending, so a prompt the payment did NOT ask for fails the test loudly.
fn answer(game: &mut TestGame, yes: bool, pick: &[usize]) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the play must pause on the Yes/No reduction prompt"
    );
    game.select_choice_option(if yes { 1 } else { 0 });
    if yes {
        assert_eq!(
            game.pending_choice_type().as_deref(),
            Some("SelectCard"),
            "accepting the reduction must ask WHICH members pay — a silent pick \
             would make waiting the wrong member impossible to decline"
        );
        game.select_indices(pick);
    }
    assert!(
        !game.has_pending_choice(),
        "the play must resume to completion once the payment is answered"
    );
}

/// Play Kotori into the empty centre and report whether it succeeded.
fn play_kotori(game: &mut TestGame, kotori: i16, yes: bool, pick: &[usize]) -> Result<(), String> {
    let r = game.try_play_to_stage(kotori, MemberArea::Center);
    if r.is_ok() {
        answer(game, yes, pick);
    }
    r
}

/// 「２減る」 is real: 11 energy is enough once the two members are waited.
#[test]
fn paying_two_waits_charges_two_less_than_the_printed_cost() {
    let (mut game, kotori) = setup(11);
    assert_eq!(active_energy(&game), 11, "precondition: exactly 11 energy");

    play_kotori(&mut game, kotori, true, &[0, 1])
        .expect("11 energy must cover a 13-cost card at −2");

    assert_eq!(
        active_energy(&game),
        0,
        "the discounted cost is 11, so all 11 energy is spent"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kotori),
        "the card must actually reach the stage — a refused play would also leave \
         the energy untouched"
    );
}

/// The payment is not free: both chosen members are waited by the act of playing.
#[test]
fn the_members_used_as_payment_are_wait_afterwards() {
    let (mut game, kotori) = setup(11);

    play_kotori(&mut game, kotori, true, &[0, 1]).expect("the play must succeed");

    for slot in [0, 2] {
        assert_eq!(
            orientation(&game, slot).as_deref(),
            Some("wait"),
            "「2人ウェイトにする」 — the members are the COST, so they end up waited"
        );
    }
}

/// The printed cost is still 13 when the reduction is declined — and that is
/// observable as ENERGY: 13 energy is spent to the last card, where the paid
/// reduction leaves 2 standing.
#[test]
fn declining_the_reduction_charges_the_printed_thirteen() {
    let (mut game, kotori) = setup(13);
    play_kotori(&mut game, kotori, false, &[]).expect("13 energy covers the printed cost");

    assert_eq!(
        active_energy(&game),
        0,
        "the full printed cost is paid, so all 13 energy is spent"
    );
    for slot in [0, 2] {
        assert_ne!(
            orientation(&game, slot).as_deref(),
            Some("wait"),
            "a declined reduction waits nobody"
        );
    }
}

/// The discount is the ONLY reason an 11-energy play is possible: decline it and
/// the same board and the same energy are not enough.
///
/// Answered through `TurnEngine::resume_with_choice` directly rather than the
/// `select_choice_option` helper, because that helper panics on a refused
/// resume — and the refusal is exactly what this test is about.
#[test]
fn without_the_discount_eleven_energy_is_not_enough() {
    use rabuka_engine::turn::TurnEngine;

    let (mut game, kotori) = setup(11);
    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("the play is accepted, then pauses for the optional reduction");
    assert!(game.has_pending_choice(), "the reduction must be offered");

    let r = TurnEngine::resume_with_choice(&mut game.state, Some(0), None);

    assert!(
        r.is_err(),
        "declining leaves the card at its printed 13, and only 11 energy is \
         available — the play must be refused, got Ok"
    );
    assert_eq!(active_energy(&game), 11, "a refused play pays nothing");
    assert!(
        game.state.player1.hand.cards.contains(&kotori),
        "the card never left the hand"
    );
}

/// 「2人」 — one Printemps member cannot pay, so the offer must not even be made.
#[test]
fn one_eligible_member_means_no_offer() {
    let (mut game, kotori) = setup_at(&[(0, P_HANAYOME)], 11);

    let r = game.try_play_to_stage(kotori, MemberArea::Center);
    assert!(
        !game.has_pending_choice(),
        "offering a discount whose payment cannot be made would be a lie the \
         resume path then has to refuse"
    );
    assert!(
        r.is_err(),
        "without a payable reduction the card costs 13 and 11 energy is short"
    );
}

/// 「名前の異なる」 — two copies of one character are one name, not two.
#[test]
fn two_copies_of_one_character_cannot_pay() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    game.state.player1.stage.stage[0] = game.id(P_HANAYOME);
    game.state.player1.stage.stage[2] = game.new_id(P_HANAYOME);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(kotori);
    game.give_energy(11);

    let r = game.try_play_to_stage(kotori, MemberArea::Center);
    assert!(
        !game.has_pending_choice(),
        "同じ名前の2人 cannot satisfy 「名前の異なる…2人」"
    );
    assert!(r.is_err(), "no payable reduction → 13 is required");
}

/// 『Printemps』 is a real filter: an AZALEA member cannot be paid.
#[test]
fn a_non_printemps_member_cannot_pay() {
    let (mut game, kotori) = setup_at(&[(0, P_HANAYOME), (2, NON_PRINTEMPS)], 11);

    let r = game.try_play_to_stage(kotori, MemberArea::Center);
    assert!(
        !game.has_pending_choice(),
        "an AZALEA member does not count toward 『Printemps』のメンバー2人"
    );
    assert!(r.is_err(), "no payable reduction → 13 is required");
}

/// A third eligible name is a real choice, not a tie: the player picks WHICH two
/// are waited, and only the picked ones are.
#[test]
/// Q320 — 「このカードをプレイする際、…メンバーをウェイトにしてもよい」 may
/// wait the very member that this play baton-touches out, because the play-time
/// cost window is resolved before the baton discard.
fn the_player_chooses_which_two_of_three_are_waited() {
    // Three names means all three areas are occupied, so the play is a baton
    // touch — the COST is then baton arithmetic, which is not what this test is
    // about. It only reads the orientation of the two picked SIDE members, which
    // the baton does not touch.
    let (mut game, kotori) = setup_at(&[(0, P_HANAYOME), (1, P_HONOKA), (2, P_KOTORI2)], 20);

    play_kotori(&mut game, kotori, true, &[0, 2]).expect("the play must succeed");

    for slot in [0, 2] {
        assert_eq!(
            orientation(&game, slot).as_deref(),
            Some("wait"),
            "the picked members are the ones that pay"
        );
    }
}

/// A 「2人」 payment is answered ONE member at a time by both the UI and the
/// bot — every other `SelectCard` prompt accumulates answers and re-prompts.
/// The old payment path required both indices in a single action and failed
/// forever after the first pick (audit_1D94BE g2 d95-d293).
#[test]
fn paying_one_member_per_answer_completes_the_reduction() {
    use rabuka_engine::ability::types::Choice;

    let (mut game, kotori) = setup(11);
    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("the play is accepted, then pauses for the optional reduction");
    game.select_choice_option(1);
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));

    // First answer: one of the two eligible slots.
    game.select_indices(&[0]);
    assert!(
        game.has_pending_choice(),
        "one of two payment members must leave a second prompt"
    );
    match game.get_pending_choice() {
        Choice::SelectCard {
            count,
            filtered_indices,
            ..
        } => {
            assert_eq!(*count, 1, "the second prompt asks for the missing member");
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[2][..]),
                "the already-chosen slot must not be offered again"
            );
        }
        other => panic!("expected a stage SelectCard, got {other:?}"),
    }

    // Second answer: the remaining slot, this time as answer index 0.
    game.select_indices(&[0]);
    assert!(
        !game.has_pending_choice(),
        "the play must resume once both payment members are chosen"
    );
    assert_eq!(active_energy(&game), 0, "the -2 discount was actually paid");
    assert!(
        game.state.player1.stage.stage.contains(&kotori),
        "the card must reach the stage"
    );
    for slot in [0, 2] {
        assert_eq!(
            orientation(&game, slot).as_deref(),
            Some("wait"),
            "both incrementally chosen members are the cost"
        );
    }
}

/// The selection prompt offers only eligible members, so an ineligible one is
/// not a legal answer even if the player tries.
#[test]
fn the_payment_prompt_only_offers_eligible_members() {
    use rabuka_engine::ability::types::Choice;

    let (mut game, kotori) = setup_at(&[(0, P_HANAYOME), (1, NON_PRINTEMPS), (2, P_KOTORI2)], 11);
    game.try_play_to_stage(kotori, MemberArea::Center)
        .expect("the play is accepted, then pauses for the payment");
    // Accept the reduction → the card-selection prompt follows.
    game.select_choice_option(1);
    assert!(
        game.has_pending_choice(),
        "the payment selection must be asked"
    );

    let filtered = match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            filtered_indices,
            count,
            ..
        } => {
            assert_eq!(zone, "stage", "the payment is made on the stage");
            assert_eq!(*count, 2, "「2人」");
            filtered_indices
                .clone()
                .expect("the eligible slots must be advertised to the UI")
        }
        other => panic!("expected a stage SelectCard, got {other:?}"),
    };
    assert_eq!(
        filtered,
        vec![0, 2],
        "only the two Printemps slots may be picked; the AZALEA member in the \
         centre is not a legal payment"
    );
}
