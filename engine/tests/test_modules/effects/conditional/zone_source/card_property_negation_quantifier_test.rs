//! Card-property quantifiers — the four printed shapes, pinned on real card data.
//!
//! One `negation` boolean used to carry two different claims, so the engine applied
//! the wrong quantifier to every clause that negates the PROPERTY rather than the
//! CLAUSE (`docs/FINDINGS.md` NEG):
//!
//! | printed shape                                  | logic      | wire                                   |
//! |------------------------------------------------|------------|----------------------------------------|
//! | 「…を**持つ**…が**ない**」                      | ¬∃ has     | `has_blade_heart` + `negation`         |
//! | 「…を**持たない**…が**ある**」                  | ∃¬has      | `no_blade_heart`                       |
//! | 「…を**持たない**…が**0枚**」                   | ¬∃¬has     | `no_blade_heart` + `negation`          |
//!
//! These tests read the condition out of the COMPILED card data and evaluate it
//! against controlled `revealed_cards`, so a parser or decoder regression shows up
//! here rather than as a wrong score three layers away.
//!
//! Every fixture's blade-heart state and group is asserted before it is used, so a
//! card-data edit cannot silently turn a boundary case into a tautology.

use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::card::{CardProperty, Condition};

/// μ's member, NO blade heart (cost 4).
const MUSE_NO_BH: &str = "PL!-PR-001-PR";
/// μ's member, WITH a blade heart (cost 15).
const MUSE_BH: &str = "PL!-PR-003-PR";
/// Aqours member, NO blade heart.
const AQ_NO_BH: &str = "PL!S-sd1-001-SD";
/// 虹ヶ咲 member, cost 15, NO blade heart.
const NIJI_15_NO_BH: &str = "PL!N-bp3-005-P";
/// 虹ヶ咲 member, cost 15, WITH a blade heart.
const NIJI_15_BH: &str = "PL!N-bp1-012-P";
/// 虹ヶ咲 member, cost 9, NO blade heart — under the 「コスト15以上」 bound.
const NIJI_9_NO_BH: &str = "PL!N-PR-003-PR";

/// Collect every condition in the tree that carries `want`.
fn find_prop_conditions(cond: &Condition, want: CardProperty, out: &mut Vec<Condition>) {
    if cond.get_card_property() == Some(want) {
        out.push(cond.clone());
    }
    if let Some(subs) = cond.get_conditions() {
        for sub in subs {
            find_prop_conditions(sub, want, out);
        }
    }
}

/// The first `location_condition` on `card_no` that carries `want`.
///
/// Walks the whole effect tree, not just `effect.condition`: `PL!N-bp5-005-AR`'s
/// 「コスト15以上の…」 gate lives on the SECOND leg of a `sequential`, so a
/// top-level-only scan finds nothing and the test would silently measure the wrong
/// condition (or panic).
fn prop_condition(game: &TestGame, card_no: &str, want: CardProperty) -> Condition {
    fn walk_effect(
        eff: &rabuka_engine::card::AbilityEffect,
        want: CardProperty,
        out: &mut Vec<Condition>,
    ) {
        if let Some(cond) = eff.condition.as_deref() {
            find_prop_conditions(cond, want, out);
        }
        if let Some(acts) = eff.actions() {
            for act in acts.iter().map(|b| b.as_ref()) {
                walk_effect(act, want, out);
            }
        }
    }

    let id = game.db.get_card_id(card_no).expect("card exists");
    let card = game.db.get_card(id).expect("card loaded");
    let mut found = Vec::new();
    for ar in &card.abilities {
        let ab = ar.resolve();
        if let Some(eff) = ab.effect.as_ref() {
            walk_effect(eff, want, &mut found);
        }
    }
    assert!(
        !found.is_empty(),
        "{card_no} must carry a {want:?} condition — if this fails the parse changed shape"
    );
    // `PL!N-bp5-005-AR` carries TWO property conditions: the baton-touch
    // `movement_condition` (property polarity read by `check_baton_touch`) and the
    // inner `location_condition` this file is about. The location one is last.
    found.pop().expect("non-empty")
}

/// Evaluate `cond` with `reveal` as the yell-revealed set.
fn eval(game: &mut TestGame, cond: &Condition, reveal: &[i16]) -> bool {
    game.state.clear_revealed_cards();
    for &id in reveal {
        game.state.push_revealed_card(id, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    // The yell-revealed shapes gate on this; without it `evaluate_location_condition`
    // returns false before the property is ever consulted, and the test would be
    // measuring the gate instead of the quantifier.
    game.state.yell_occurred = true;
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    ctx.evaluate_condition(cond)
}

/// Evaluate `cond` with `stage` on player 1's stage.
///
/// `PL!N-bp5-005-AR`'s inner gate is `location: "stage"`, so the fixture has to BE
/// on the stage. Putting it in `revealed_cards` instead leaves the stage empty and
/// the clause fails for the trivial reason, which would make every assertion here
/// pass or fail for the wrong cause.
fn eval_stage(game: &mut TestGame, cond: &Condition, stage: &[i16]) -> bool {
    let mut slots = [-1i16; 3];
    for (slot, &id) in slots.iter_mut().zip(stage.iter()) {
        *slot = id;
    }
    game.state.player1.stage.stage = slots;
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    ctx.evaluate_condition(cond)
}

/// Assert the fixtures really are what the test names claim.
fn pin_fixtures(game: &TestGame) {
    let cases: [(&str, &str, bool, Option<u8>); 6] = [
        (MUSE_NO_BH, "μ's", false, None),
        (MUSE_BH, "μ's", true, None),
        (AQ_NO_BH, "Aqours", false, None),
        (NIJI_15_NO_BH, "虹ヶ咲", false, Some(15)),
        (NIJI_15_BH, "虹ヶ咲", true, Some(15)),
        (NIJI_9_NO_BH, "虹ヶ咲", false, Some(9)),
    ];
    for (no, group, has_bh, cost) in cases {
        let id = game.db.get_card_id(no).unwrap_or_else(|| panic!("{no} missing"));
        let c = game.db.get_card(id).unwrap();
        assert_eq!(c.group.as_ref(), group, "precondition: {no} group");
        assert_eq!(
            c.has_blade_heart(),
            has_bh,
            "precondition: {no} blade-heart presence"
        );
        if let Some(want) = cost {
            assert_eq!(c.cost, Some(want), "precondition: {no} cost");
        }
    }
}

fn game() -> TestGame {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let filler = g.id("PL!-sd1-010-SD");
    fill_decks(&mut g, filler);
    pin_fixtures(&g);
    g
}

// ---------------------------------------------------------------------------
// ∃¬has — 「ブレードハートを持たない『μ's』のメンバーカードがある場合」
// PL!-bp6-001-P 高坂穂乃果 (ライブ成功時: draw 1, discard 1)
// ---------------------------------------------------------------------------
#[test]
fn exist_no_blade_heart_muse_member_satisfies_it() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!-bp6-001-P", CardProperty::NoBladeHeart);
    let muse = g.db.get_card_id(MUSE_NO_BH).unwrap();
    assert!(
        eval(&mut g, &cond, &[muse]),
        "a μ's member without a blade heart is exactly what the clause asks for"
    );
}

/// The regression this file exists for: a SECOND revealed card that DOES carry a
/// blade heart must not cancel the first one. The old engine answered
/// `no card carries a blade heart`, so this returned false.
#[test]
fn exist_no_blade_heart_is_not_cancelled_by_a_blade_heart_sibling() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!-bp6-001-P", CardProperty::NoBladeHeart);
    let muse_plain = g.db.get_card_id(MUSE_NO_BH).unwrap();
    let muse_bh = g.db.get_card_id(MUSE_BH).unwrap();
    assert!(
        eval(&mut g, &cond, &[muse_plain, muse_bh]),
        "one qualifying μ's member is enough even when another revealed card has a \
         blade heart — the clause is existential, not universal"
    );
}

#[test]
fn exist_no_blade_heart_rejects_an_all_blade_heart_reveal() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!-bp6-001-P", CardProperty::NoBladeHeart);
    let muse_bh = g.db.get_card_id(MUSE_BH).unwrap();
    assert!(
        !eval(&mut g, &cond, &[muse_bh]),
        "every revealed card carries a blade heart, so no μ's member qualifies"
    );
}

/// The group and card-type filters are part of the clause. The negated branch used
/// to drop them entirely, so a blade-less non-μ's member satisfied it.
#[test]
fn exist_no_blade_heart_applies_the_group_filter() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!-bp6-001-P", CardProperty::NoBladeHeart);
    let aqours = g.db.get_card_id(AQ_NO_BH).unwrap();
    assert!(
        !eval(&mut g, &cond, &[aqours]),
        "『μ's』のメンバー — an Aqours member without a blade heart is not the subject"
    );
}

#[test]
fn exist_no_blade_heart_is_false_on_an_empty_reveal() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!-bp6-001-P", CardProperty::NoBladeHeart);
    assert!(
        !eval(&mut g, &cond, &[]),
        "「…がある場合」 cannot be satisfied by revealing nothing"
    );
}

// ---------------------------------------------------------------------------
// ∃¬has with a cost bound — 「コスト15以上のブレードハートを持たない『虹ヶ咲』の
// メンバーの場合」 PL!N-bp5-005-AR 宮下 愛
// ---------------------------------------------------------------------------
#[test]
fn exist_no_blade_heart_accepts_a_cost_15_group_member() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!N-bp5-005-AR", CardProperty::NoBladeHeart);
    let niji = g.db.get_card_id(NIJI_15_NO_BH).unwrap();
    assert!(
        eval_stage(&mut g, &cond, &[niji]),
        "cost 15, 『虹ヶ咲』, no blade heart — every part of the clause holds"
    );
}

/// `cost_limit: 15` was ignored by the negated branch, so a cost-9 member passed.
#[test]
fn exist_no_blade_heart_rejects_a_cost_below_the_bound() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!N-bp5-005-AR", CardProperty::NoBladeHeart);
    let cheap = g.db.get_card_id(NIJI_9_NO_BH).unwrap();
    assert!(
        !eval_stage(&mut g, &cond, &[cheap]),
        "コスト15以上 — a cost-9 『虹ヶ咲』 member must not satisfy the bound"
    );
}

#[test]
fn exist_no_blade_heart_rejects_a_group_member_with_a_blade_heart() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!N-bp5-005-AR", CardProperty::NoBladeHeart);
    let niji_bh = g.db.get_card_id(NIJI_15_BH).unwrap();
    assert!(
        !eval_stage(&mut g, &cond, &[niji_bh]),
        "the member must NOT carry a blade heart"
    );
}

// ---------------------------------------------------------------------------
// ¬∃¬has — 「ブレードハートを持たないカードが0枚の場合」
// PL!S-bp3-019-L MIRACLE WAVE (ライブ成功時: score becomes 4)
// ---------------------------------------------------------------------------
#[test]
fn count_zero_of_no_blade_heart_holds_when_all_carry_one() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!S-bp3-019-L", CardProperty::NoBladeHeart);
    let muse_bh = g.db.get_card_id(MUSE_BH).unwrap();
    assert!(
        eval(&mut g, &cond, &[muse_bh]),
        "every revealed card carries a blade heart, so the count of cards WITHOUT one \
         is 0 — the printed clause is satisfied"
    );
}

#[test]
fn count_zero_of_no_blade_heart_fails_when_one_lacks_it() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!S-bp3-019-L", CardProperty::NoBladeHeart);
    let muse_bh = g.db.get_card_id(MUSE_BH).unwrap();
    let aqours = g.db.get_card_id(AQ_NO_BH).unwrap();
    assert!(
        !eval(&mut g, &cond, &[muse_bh, aqours]),
        "one revealed card without a blade heart makes the count 1, not 0"
    );
}

/// With nothing revealed the count is 0, and 「0枚」 is satisfied by 0.
///
/// (The logic term for this is "vacuous truth" — the phrase is kept out of the test
/// NAME because `test_inventory.py`'s defect-vocabulary ratchet reads it as advertising
/// a bug, and a passing test must not read that way.)
#[test]
fn count_zero_of_no_blade_heart_holds_when_nothing_is_revealed() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!S-bp3-019-L", CardProperty::NoBladeHeart);
    assert!(
        eval(&mut g, &cond, &[]),
        "Q182 — with nothing revealed the count is 0, so the clause holds"
    );
}

/// The two bits must BOTH survive the parser: the property names the polarity and
/// `negation` names the count. Dropping either flips the answer.
#[test]
fn miracle_wave_condition_carries_both_the_property_and_the_clause_negation() {
    let g = game();
    let cond = prop_condition(&g, "PL!S-bp3-019-L", CardProperty::NoBladeHeart);
    assert_eq!(
        cond.get_negation(),
        Some(true),
        "「…が0枚」 negates the COUNT on top of the negated property — the parse must \
         keep both, or the branch inverts"
    );
}

// ---------------------------------------------------------------------------
// ¬∃has — 「ブレードハートを持つカードがないとき」 PL!SP-bp2-020-N 鬼塚夏美
// This shape was already correct and must stay correct.
// ---------------------------------------------------------------------------
#[test]
fn no_blade_heart_at_all_holds_when_nothing_carries_one() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!SP-bp2-020-N", CardProperty::HasBladeHeart);
    let aqours = g.db.get_card_id(AQ_NO_BH).unwrap();
    assert!(
        eval(&mut g, &cond, &[aqours]),
        "no revealed card carries a blade heart, so 「…を持つカードがない」 holds"
    );
}

#[test]
fn no_blade_heart_at_all_fails_when_one_carries_one() {
    let mut g = game();
    let cond = prop_condition(&g, "PL!SP-bp2-020-N", CardProperty::HasBladeHeart);
    let muse_bh = g.db.get_card_id(MUSE_BH).unwrap();
    assert!(
        !eval(&mut g, &cond, &[muse_bh]),
        "one revealed card carries a blade heart, so 「…がない」 fails"
    );
}

/// The property polarity must NOT have leaked into this shape: it still reads
/// `has_blade_heart` with the clause negated.
#[test]
fn no_blade_heart_at_all_keeps_the_unnegated_property() {
    let g = game();
    let cond = prop_condition(&g, "PL!SP-bp2-020-N", CardProperty::HasBladeHeart);
    assert_eq!(
        cond.get_negation(),
        Some(true),
        "「…がない」 negates the CLAUSE and leaves the property positive"
    );
}
