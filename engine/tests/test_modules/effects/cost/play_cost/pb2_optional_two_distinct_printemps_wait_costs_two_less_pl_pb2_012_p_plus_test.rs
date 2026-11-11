//! 南ことり `PL!-pb2-012-P＋` / `-R` (このカードをプレイする際)
//!
//! このカードをプレイする際、自分のステージにいる名前の異なる『Printemps』のメンバーを
//! 2人ウェイトにしてもよい。そうしたとき、このカードのコストは２減る。
//!
//! # What this file measures, and what the sibling file measures
//!
//! The reduction is earned by **waiting** two differently-named Printemps members during
//! the play. Until 2026-10-30 the engine did not have a pre-play payment step, so the
//! constant pass applied the −2 as a passive 常時 aura whenever the board merely
//! *matched* — and half of this file asserted that phantom as the expected value
//! (`docs/FINDINGS.md` **PLT**).
//!
//! `is_play_time_cost` now keeps any `modify_cost` whose text carries 「プレイする際」 out
//! of the constant pass, and `phases.rs` charges the payment before the cost is paid.
//! **The end-to-end discount is measured in the sibling
//! `pb2_play_time_wait_payment_pl_pb2_012_test.rs`**, which plays the card for real and
//! reads the energy spent. This file stays on the two things that file cannot isolate:
//!
//! 1. The **gate** (`count: 2` + `distinct: card_name` + `『Printemps』` +
//!    `location: stage`), evaluated directly, so "the parse degraded" and "the engine
//!    misread the parse" fail differently.
//! 2. The **PLT regression guard**: `get_cost_modifier` stays 0 across every board. A
//!    passive aura would still show up here even if the payment step worked, because
//!    the modifier is written only during the play and cleared when it ends.
//!
//! A dedicated test (`no_board_state_produces_a_phantom_discount`) is the PLT regression
//! guard: it asserts the modifier stays 0 across every board below.

use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::card::{Condition, DistinctInfo};

const KOTORI: &str = "PL!-pb2-012-P＋";
/// Two DIFFERENTLY-NAMED Printemps members with no abilities of their own, so
/// nothing else contributes a cost change.
const P_HANAYOME: &str = "PL!-bp6-017-N"; // 小泉花陽
const P_KOTORI2: &str = "PL!-bp5-012-N"; // 南 ことり
/// A third distinct name, for the "does not scale" case.
const P_HONOKA: &str = "PL!-sd1-010-SD"; // 高坂 穂乃果
/// Not Printemps.
const NON_PRINTEMPS: &str = "PL!S-bp5-012-N"; // 松浦果南, AZALEA

/// The `modify_cost` effect on Kotori, read from the COMPILED card data.
fn effect(game: &TestGame) -> Box<rabuka_engine::card::AbilityEffect> {
    use rabuka_engine::ability::enums::ActionType;
    let id = game.db.get_card_id(KOTORI).expect("card exists");
    let card = game.db.get_card(id).expect("card loaded");
    card.abilities
        .iter()
        .filter_map(|ar| ar.resolve().effect.clone())
        .find(|eff| eff.action == ActionType::ModifyCost)
        .expect("the card must carry a modify_cost effect")
}

/// The gate that the payment step consumes.
fn gate(game: &TestGame) -> Condition {
    effect(game)
        .condition
        .as_deref()
        .cloned()
        .expect("the reduction is gated by a condition")
}

/// Stage `own` on player 1 and evaluate the gate.
///
/// The gate reads `location: stage`, so the fixtures have to BE on the stage; staging
/// them anywhere else would leave the stage empty and every case would fail for the
/// trivial reason instead of for the reason under test.
fn gate_with(own: &[&str]) -> bool {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let cond = gate(&game);
    let mut slots = [-1i16; 3];
    for (slot, c) in slots.iter_mut().zip(own.iter()) {
        *slot = game.id(c);
    }
    game.state.player1.stage.stage = slots;
    let ctx = ConditionContext::new(&game.state);
    ctx.evaluate_condition(&cond)
}

/// Stage `own`, hold Kotori in hand, and return her cost modifier.
/// She must be IN HAND: the constant cost scan only considers stage and hand card
/// ids, so a card in neither zone is never evaluated and silently reports 0.
fn cost_mod_with(own: &[&str]) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    for (i, c) in own.iter().enumerate() {
        game.state.player1.stage.stage[i] = game.id(c);
    }
    game.state.player1.hand.cards.push(kotori);
    game.state.recalculate_constants();
    game.state.mods.get_cost_modifier(kotori)
}

// ---------------------------------------------------------------------------
// The gate: 「自分のステージにいる名前の異なる『Printemps』のメンバーを2人」
// ---------------------------------------------------------------------------

#[test]
fn two_distinctly_named_printemps_members_satisfy_the_gate() {
    let probe = TestGame::new(load_real_database());
    probe.assert_card_in_group(probe.id(P_HANAYOME), "Printemps", "ally fixture");
    probe.assert_card_in_group(probe.id(P_KOTORI2), "Printemps", "ally fixture");
    probe.assert_distinct_card_names(probe.id(P_HANAYOME), probe.id(P_KOTORI2), "ally fixture");

    assert!(
        gate_with(&[P_HANAYOME, P_KOTORI2]),
        "2人 — two differently-named Printemps members are exactly the printed condition"
    );
}

#[test]
fn no_staged_members_means_the_gate_fails() {
    assert!(
        !gate_with(&[]),
        "自分のステージにいる…2人 — an empty stage cannot satisfy the count"
    );
}

#[test]
fn one_printemps_member_alone_is_not_enough() {
    assert!(
        !gate_with(&[P_HANAYOME]),
        "2人 — a single staged Printemps member does not meet the count"
    );
}

/// 名前が異なる — the same character twice is one name, not two.
#[test]
fn two_prints_of_the_same_character_are_not_distinct() {
    let probe = TestGame::new(load_real_database());
    let a = probe.id(P_HANAYOME);
    let b = probe.new_id(P_HANAYOME);
    probe.assert_same_card_name(a, b, "duplicate fixture");
    probe.assert_card_in_group(a, "Printemps", "ally fixture");

    let db = load_real_database();
    let mut game = TestGame::new(db);
    let cond = gate(&game);
    game.state.player1.stage.stage[0] = a;
    game.state.player1.stage.stage[1] = b;
    let ctx = ConditionContext::new(&game.state);
    assert!(
        !ctx.evaluate_condition(&cond),
        "名前の異なる — two copies of one character are not two distinct names"
    );
}

#[test]
fn a_non_printemps_ally_does_not_count() {
    let probe = TestGame::new(load_real_database());
    probe.assert_card_in_group(probe.id(P_HANAYOME), "Printemps", "ally fixture");
    let n = probe.id(NON_PRINTEMPS);
    assert_eq!(
        probe.db.get_card(n).and_then(|c| c.unit.as_deref()),
        Some("AZALEA"),
        "precondition: the second ally is not Printemps"
    );

    assert!(
        !gate_with(&[P_HANAYOME, NON_PRINTEMPS]),
        "『Printemps』のメンバー — an AZALEA member does not count toward the 2人"
    );
}

/// 「2人」 is a threshold, not an exact count: a third eligible member does not make the
/// gate fail, and the reduction it would buy is still a flat −2.
#[test]
fn a_third_eligible_member_does_not_break_the_gate() {
    assert!(
        gate_with(&[P_HANAYOME, P_KOTORI2, P_HONOKA]),
        "2人以上 is satisfied by three eligible members as much as by two"
    );
}

// ---------------------------------------------------------------------------
// PLT regression guard
// ---------------------------------------------------------------------------

/// The printed cost is 13 and **no board state below produces a modifier**. This is the
/// guard for PLT's phantom half: before `is_play_time_cost`, staging two Printemps
/// members — who were never waited — was enough to display −2.
#[test]
fn no_board_state_produces_a_phantom_discount() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    game.assert_card_cost(kotori, 13);

    let boards: [&[&str]; 5] = [
        &[],
        &[P_HANAYOME],
        &[P_HANAYOME, P_KOTORI2],
        &[P_HANAYOME, P_KOTORI2, P_HONOKA],
        &[P_HANAYOME, NON_PRINTEMPS],
    ];
    for board in boards {
        assert_eq!(
            cost_mod_with(board),
            0,
            "board {board:?}: the −2 is earned by WAITING the members during the play; \
             no board state alone may display it"
        );
    }
}

// ---------------------------------------------------------------------------
// Shape of the effect the payment step will consume
// ---------------------------------------------------------------------------

/// The payment step consumes this shape, so it must not drift while nobody is looking:
///
/// * `count: 2` — 「2人」, not 1 and not 3;
/// * `distinct: card_name` — 「名前の異なる」, so the same character twice is one name;
/// * `group_names: [Printemps]` — 「『Printemps』のメンバー」;
/// * `location: stage` — 「自分のステージにいる」;
/// * `value: 2` / `operation: subtract` — 「コストは2減る」, a flat amount.
///
/// Without this, the gate tests above would still pass if the parse degraded to
/// `count: 1` — no, worse: they would *fail*, but the failure would look like an engine
/// bug. Pinning the parse separates "the parse is wrong" from "the engine is wrong".
#[test]
fn the_parse_pins_the_wait_shape_the_payment_will_need() {
    let game = TestGame::new(load_real_database());
    let eff = effect(&game);

    assert_eq!(
        eff.value_any(),
        Some(2),
        "「このカードのコストは2減る」 — a flat 2, and `operation` says which way"
    );
    assert_eq!(
        eff.operation_any(),
        Some("subtract"),
        "「減る」 must decode as subtract, not add"
    );

    let cond = gate(&game);
    assert_eq!(cond.get_count(), Some(2), "「2人」");
    assert_eq!(
        cond.get_distinct(),
        Some(&DistinctInfo::String("card_name".to_string())),
        "「名前の異なる」 — same character twice is one name"
    );
    assert_eq!(
        cond.get_location(),
        Some("stage"),
        "「自分のステージにいる」"
    );
    let groups = cond.get_group_names().expect("「『Printemps』の」");
    assert!(
        groups.iter().any(|g| g == "Printemps"),
        "the group filter must name Printemps, got {groups:?}"
    );
}
