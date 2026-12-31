//! PL!-pb2-018-P＋ 矢澤にこ ab#0 — 登場, an optional mass-activation and a per-member draw.
//!
//! {{toujyou.png|登場}}相手のステージにいるウェイト状態のメンバーを3人までアクティブに
//! してもよい。これによりアクティブにしたメンバー1人につき、カードを1枚引く。
//!
//! Two halves, and the second is scoped by the first:
//!
//!   1. 「ウェイト状態のメンバーを3人までアクティブにしてもよい」 — an optional
//!      player choice over the OPPONENT's stage. 「3人まで」 is a ceiling, so
//!      waking one member is legal.
//!   2. 「これによりアクティブにしたメンバー1人につき、カードを1枚引く」 — a payout
//!      whose count is the number the player actually activated.
//!
//! # Why this file drives the engine instead of reading the parse
//!
//! It used to assert on the decoded `Ability` tree: `offer.count == Some(3)`,
//! `offer.max == Some(true)`, `payout.filter().per_unit_type.as_deref() == Some("member")`. Those
//! assertions describe the SHAPE of `cards/abilities.json`, so they pass whenever
//! the file is shaped that way and say nothing about what the card does — and they
//! went green through a parser change that altered behaviour. AGENTS.md bans that
//! class outright ("NO JSON-READING TESTS").
//!
//! The tests below instead set up a board, debut the card, answer the prompt and
//! count what moved. Three numbers carry the whole card:
//!
//!   * waking TWO members draws exactly 2 — not 1 (the cap ignored), not 3 (the
//!     ceiling read as an exact count), not 0 (the payout detached from the offer);
//!   * the members that were waited are the ones that end up active;
//!   * declining draws 0 and leaves the board alone.
//!
//! # The prompt chain, and why the Pay branch is tested separately
//!
//! The parse is `sequential` + `conditional` (not `conditional_on_optional`),
//! because activating the opponent's members is an effect rather than a payment.
//! The engine's generic optional gate still front-loads a confirmation, so the
//! chain is:
//!
//! ```text
//! SelectTarget { target: "pay_optional_cost:skip_optional_cost" }   <- 「してもよい」
//! SelectCard   { zone: stage, count: 3, max }                        <- which members
//! ```
//!
//! Because the confirmation is COST-shaped, the dangerous branch is "Pay, then
//! activate nobody": if the payout hung off the confirmation instead of the
//! selection, that would draw cards for free.
//! `paying_the_offer_but_activating_nobody_draws_nothing` pins it.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const NIKO: &str = "PL!-pb2-018-P＋";
const DECK_FILLER: &str = "PL!-sd1-010-SD";
/// Two opponent members with no ability of their own, so nothing else moves.
const OPP_A: &str = "PL!-sd1-001-SD";
const OPP_B: &str = "PL!-sd1-002-SD";

fn orientation(game: &TestGame, cid: i16) -> Option<String> {
    game.state
        .mods
        .get_orientation_modifier(cid)
        .map(|s| s.to_string())
}

/// Niko in hand, a stocked deck, and the opponent's stage holding `waited` members
/// in the given WAIT state.
fn setup(waited: usize) -> (TestGame, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let niko = game.id(NIKO);
    game.assert_card_identity(niko, NIKO);
    game.state.player1.hand.cards.push(niko);

    let filler = game.id(DECK_FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(20);

    let mut opp = Vec::new();
    for card_no in [OPP_A, OPP_B].into_iter().take(waited) {
        let id = game.id(card_no);
        game.state.player2.stage.stage[opp.len()] = id;
        game.state.set_orientation(id, "wait");
        opp.push(id);
    }
    // A third, ACTIVE opponent member: it must never be a candidate, so the offer
    // is 「ウェイト状態のメンバー」 and not 「相手のステージのメンバー」.
    let active = game.id("PL!-sd1-003-SD");
    game.state.player2.stage.stage[2] = active;
    game.state.set_orientation(active, "active");

    (game, niko, opp)
}

/// Answer the ability, returning the prompt chain it raised.
///
/// The card asks 「…アクティブにしてもよい」, so the chain is
/// `SelectTarget { target: "conditional_optional" }` (Skip / Pay) followed by the
/// `SelectCard` over the opponent's waited members. Both are answered explicitly:
/// `select_option(1)` is **Pay**, `select_option(0)` is **Skip**, and passing an
/// empty `indices` means the player declines the whole offer.
fn answer_activation(game: &mut TestGame, indices: &[usize]) -> Vec<String> {
    let mut seen = Vec::new();

    let target = match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => target.clone(),
        other => panic!(
            "「ウェイト状態のメンバーを…アクティブにしてもよい」 must be offered first, \
             got {:?}",
            other
        ),
    };
    seen.push(format!("SelectTarget:{target}"));
    game.select_option(if indices.is_empty() { 0 } else { 1 });
    game.drain_auto_ability_choices();

    if !indices.is_empty() {
        match game.get_pending_choice() {
            Choice::SelectCard { .. } => {}
            other => panic!(
                "after paying, the members to activate must be selected, got {:?} \
                 (chain {:?})",
                other, seen
            ),
        }
        seen.push("SelectCard".to_string());
        game.select_indices(indices);
        game.drain_auto_ability_choices();
    }
    assert!(
        !game.has_pending_choice(),
        "the ability must fully resolve, still waiting on {:?} (chain {:?})",
        game.get_pending_choice(),
        seen
    );
    seen
}

#[test]
fn activating_two_waited_members_draws_two() {
    let (mut game, niko, opp) = setup(2);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();

    let chain = answer_activation(&mut game, &[0, 1]);
    assert_eq!(
        chain,
        vec![
            "SelectTarget:pay_optional_cost:skip_optional_cost".to_string(),
            "SelectCard".to_string()
        ],
        "the offer is confirmed first, then the waited members are chosen"
    );

    for (i, &id) in opp.iter().enumerate() {
        assert_eq!(
            orientation(&game, id).as_deref(),
            Some("active"),
            "opponent member {} must be ACTIVE after 「アクティブにしてもよい」",
            i
        );
    }
    // -1 for the debut, +2 for 「1人につき、カードを1枚引く」.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "two members activated → exactly two cards drawn (a cap read as an exact \
         count would draw 3; a detached payout would draw 0)"
    );
    assert!(!game.has_pending_choice(), "the ability must fully resolve");
}

#[test]
fn the_offer_excludes_members_that_are_already_active() {
    let (mut game, niko, _opp) = setup(2);

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();

    // Confirm the offer first, then inspect the candidate set it produces.
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } if target == "pay_optional_cost:skip_optional_cost" => {
            game.select_option(1)
        }
        other => panic!("expected the offer confirmation, got {:?}", other),
    }
    game.drain_auto_ability_choices();
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "the opponent's stage holds three members but only TWO are ウェイト状態 — \
         the offer must not include the active one"
    );
    game.select_indices(&[0, 1]);
    game.drain_auto_ability_choices();
    assert!(!game.has_pending_choice());
}

#[test]
fn activating_one_member_draws_one() {
    // 「3人まで」 is a CEILING. One is legal, and the payout follows the count.
    let (mut game, niko, opp) = setup(2);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();
    answer_activation(&mut game, &[0]);

    assert_eq!(
        orientation(&game, opp[0]).as_deref(),
        Some("active"),
        "the chosen member is activated"
    );
    assert_eq!(
        orientation(&game, opp[1]).as_deref(),
        Some("wait"),
        "the unchosen member stays waited"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "-1 debut, +1 for the single member activated"
    );
}

#[test]
fn declining_draws_nothing_and_leaves_the_opponent_waited() {    let (mut game, niko, opp) = setup(2);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();
    answer_activation(&mut game, &[]);

    for (i, &id) in opp.iter().enumerate() {
        assert_eq!(
            orientation(&game, id).as_deref(),
            Some("wait"),
            "declining activates nobody, so opponent member {} stays waited",
            i
        );
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "「これによりアクティブにしたメンバー1人につき」 — zero activated means zero \
         drawn. A cost-shaped parse (conditional_on_optional) would still draw here"
    );
    assert!(!game.has_pending_choice());
}

/// No waited members at all: the offer has no candidates, so nothing is asked and
/// nothing is drawn — the debut still happens.
#[test]
fn no_waited_members_offers_nothing_and_draws_nothing() {
    let (mut game, niko, _opp) = setup(0);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();

    // An empty `allowed` list makes ANY prompt a failure, so this is the assertion
    // that the engine offers no choice it has no candidate for.
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.stage.stage.contains(&niko),
        "precondition: the debut itself succeeded"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "nothing was activated, so nothing is drawn"
    );
}

/// The prompt says `pay_optional_cost:skip_optional_cost`, so the engine files the
/// offer as a COST. This is the test that keeps that filing honest.
///
/// The whole risk of a cost-shaped optional is that a player can "pay" without
/// doing anything: answer Pay, then activate nobody. The printed clause is
/// 「これによりアクティブにしたメンバー1人につき」, so zero activated must mean
/// zero drawn even on the Pay branch. If this ever draws, the payout has become
/// attached to the confirmation instead of to the selection.
#[test]
fn paying_the_offer_but_activating_nobody_draws_nothing() {
    let (mut game, niko, opp) = setup(2);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(niko, MemberArea::Center);
    game.drain_auto_ability_choices();

    // Pay the offer…
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } if target == "pay_optional_cost:skip_optional_cost" => {
            game.select_option(1)
        }
        other => panic!("expected the offer confirmation, got {:?}", other),
    }
    game.drain_auto_ability_choices();
    // …and then activate nobody.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the member selection must follow the confirmation"
    );
    game.select_indices(&[]);
    game.drain_auto_ability_choices();

    for (i, &id) in opp.iter().enumerate() {
        assert_eq!(
            orientation(&game, id).as_deref(),
            Some("wait"),
            "opponent member {} must stay waited — nothing was activated",
            i
        );
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "「アクティブにしたメンバー1人につき」 — paying the offer without activating \
         anyone draws nothing"
    );
    assert!(!game.has_pending_choice());
}
