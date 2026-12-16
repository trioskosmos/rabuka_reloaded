//! 「自分のステージの**エリアすべてに**『虹ヶ咲』のメンバーがいて、かつそれらのコストの
//! 合計が20以上の場合」 — `PL!N-bp4-031-L` NEO SKY, NEO MAP! (ライブ開始時).
//!
//! The printed clause is an **area** requirement: all three areas must be occupied by a
//! 虹ヶ咲 member. The parser emits the node with BOTH markers:
//!
//! ```text
//! { type: group_condition, location: stage, card_type: member_card,
//!   group_names: ["虹ヶ咲"], all_areas: true, all_members: true }
//! ```
//!
//! and two independent evaluators consult `all_members` FIRST and return:
//!
//! * `condition/group.rs::evaluate_group_condition` — `all_members` → `return`
//! * `condition/location.rs::evaluate_location_condition` — `all_members` → `return`
//!
//! Both `all_areas` blocks sit *below* those returns, so for a node carrying both
//! markers the area requirement is unreachable and the clause degrades to "every
//! member currently on the stage is 虹ヶ咲" — satisfied by two members with the third
//! area empty.
//!
//! `PL!N-bp4-031-L` is the only card in the corpus whose node carries both markers on
//! a path that reaches these evaluators (the other two, `PL!S-bp2-008-*` and
//! `PL!HS-bp1-003-*`, are `appearance_condition` and use a different evaluator).
//!
//! The cost-total leg is the reason the defect stayed quiet: with fewer members the
//! total usually falls under 20 on its own. Two cost-15 members reach exactly 30, so
//! the empty third area is the only thing left to catch it.

use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::card::Condition;

/// The live card under test.
const CARD: &str = "PL!N-bp4-031-L";
/// 虹ヶ咲 member, cost 15 (DiverDiva).
const NIJI_15_A: &str = "PL!N-bp3-005-P";
/// 虹ヶ咲 member, cost 15 (R3BIRTH).
const NIJI_15_B: &str = "PL!N-bp1-012-P";
/// 虹ヶ咲 member, cost 2 (A・ZU・NA) — for the "three areas but under the cost bound" case.
const NIJI_2_A: &str = "PL!N-bp7-013-N";
const NIJI_2_B: &str = "PL!N-bp7-015-N";
const NIJI_2_C: &str = "PL!N-bp7-017-N";
/// A μ's member — not 虹ヶ咲.
const MUSE: &str = "PL!-PR-001-PR";

/// The ライブ開始時 gate, read from the COMPILED card data.
fn condition(game: &TestGame) -> Condition {
    let id = game.db.get_card_id(CARD).expect("card exists");
    let card = game.db.get_card(id).expect("card loaded");
    for ar in &card.abilities {
        let ab = ar.resolve();
        if let Some(eff) = ab.effect.as_ref() {
            if let Some(c) = eff.condition.as_deref() {
                return c.clone();
            }
        }
    }
    panic!("{CARD} must carry a gated ライブ開始時 ability");
}

/// Stage `slots` on player 1 and evaluate the gate.
///
/// A slot of `None` leaves that area EMPTY — that is the whole point of the file, so
/// the helper takes `Option<&str>` rather than a compacted list.
fn gate_with(slots: [Option<&str>; 3]) -> bool {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    pin_fixtures(&game);
    let cond = condition(&game);
    let mut stage = [-1i16; 3];
    for (dst, src) in stage.iter_mut().zip(slots.iter()) {
        if let Some(c) = src {
            *dst = game.id(c);
        }
    }
    game.state.player1.stage.stage = stage;
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    ctx.evaluate_condition(&cond)
}

/// Assert every fixture is what the test names claim, so a card-data edit cannot turn
/// a boundary case into a tautology.
fn pin_fixtures(game: &TestGame) {
    for (no, cost, group) in [
        (NIJI_15_A, 15u8, "虹ヶ咲"),
        (NIJI_15_B, 15, "虹ヶ咲"),
        (NIJI_2_A, 2, "虹ヶ咲"),
        (NIJI_2_B, 2, "虹ヶ咲"),
        (NIJI_2_C, 2, "虹ヶ咲"),
        (MUSE, 4, "μ's"),
    ] {
        let id = game
            .db
            .get_card_id(no)
            .unwrap_or_else(|| panic!("{no} missing"));
        let c = game.db.get_card(id).unwrap();
        assert_eq!(c.cost, Some(cost), "precondition: {no} cost");
        assert_eq!(c.group.as_ref(), group, "precondition: {no} group");
    }
}

// ---------------------------------------------------------------------------
// The area requirement — 「エリアすべてに」
// ---------------------------------------------------------------------------

/// The printed condition: every area holds a 虹ヶ咲 member, and the costs total ≥ 20.
/// Two cost-15 members occupy two areas; the third is empty.
#[test]
fn an_empty_area_fails_the_printed_clause() {
    assert!(
        !gate_with([Some(NIJI_15_A), Some(NIJI_15_B), None]),
        "「エリアすべてに『虹ヶ咲』のメンバーがいて」 — an EMPTY area is not 「いて」, \
         so the clause must fail even though both present members are 虹ヶ咲 and their \
         costs total 30"
    );
}

/// The positive control: the same two members plus a third 虹ヶ咲 member, so all three
/// areas are occupied and the total (32) clears the bound.
#[test]
fn three_occupied_areas_clear_the_clause() {
    assert!(
        gate_with([Some(NIJI_15_A), Some(NIJI_15_B), Some(NIJI_2_A)]),
        "three 虹ヶ咲 members, costs 15+15+2=32 — every part of the clause is met"
    );
}

/// A non-虹ヶ咲 member in one area fails the group requirement even with all areas
/// occupied.
#[test]
fn a_non_nijigasaki_member_in_one_area_fails_the_clause() {
    assert!(
        !gate_with([Some(NIJI_15_A), Some(NIJI_15_B), Some(MUSE)]),
        "『虹ヶ咲』のメンバー — a μ's member does not satisfy the group on its area"
    );
}

/// All areas occupied but the cost total is only 6, under the 20 bound.
#[test]
fn all_areas_occupied_but_under_the_cost_bound_fails_the_clause() {
    assert!(
        !gate_with([Some(NIJI_2_A), Some(NIJI_2_B), Some(NIJI_2_C)]),
        "「それらのコストの合計が20以上」 — 2+2+2=6 is below the bound"
    );
}
