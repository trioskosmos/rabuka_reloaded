//! PL!-bp8-009-P 矢澤にこ — 常時: one step per DISTINCT under-member cost.
//! Split out of `ver109_bp08_test.rs` (section 23); assertions unchanged.
//!
//! 「コストの異なる」 is a DISTINCTNESS constraint over the stacked member cards:
//! three cards sharing one cost are ONE unit, not three. The encoding had no
//! distinctness at all, and both legs sat inside nested `sequential` blocks.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const NICO_BP8: &str = "PL!-bp8-009-P"; // cost 11
/// Abilityless members at four different printed costs.
const MEMBER_COST_2: &str = "PL!-PR-014-PR";
const MEMBER_COST_5: &str = "PL!-bp5-010-N";
const MEMBER_COST_9: &str = "PL!-PR-005-PR";
const MEMBER_COST_13: &str = "PL!SP-bp1-022-N";
/// An abilityless LIVE card — not a メンバーカード, so it must never be a unit.
const NON_MEMBER_UNDER: &str = "PL!-sd1-019-SD";

/// Returns (cost modifier, blade modifier, heart01 modifier) on 矢澤にこ.
/// `under` goes under HER (center, index 1); `elsewhere` goes under a different
/// staged member (left, index 0) to pin host scoping.
fn nico_aura(under: &[&str], elsewhere: &[&str]) -> (i16, i16, i16) {
    let mut game = setup();
    let nico = game.id(NICO_BP8);
    game.add_to_stage(MemberArea::Center, nico);
    assert_eq!(
        game.state.player1.stage.stage[1], nico,
        "center must hold 矢澤にこ — under_cards[1] is her stack"
    );
    if !elsewhere.is_empty() {
        let other_host = game.id(FILLER);
        game.add_to_stage(MemberArea::LeftSide, other_host);
        for &no in elsewhere {
            let c = game.id(no);
            game.state.player1.stage.under_cards[0].push(c);
        }
    }
    for &no in under {
        let c = game.id(no);
        game.state.player1.stage.under_cards[1].push(c);
    }
    game.state.recalculate_constants();
    (
        game.state.mods.get_cost_modifier(nico),
        game.state.mods.get_blade_modifier(nico),
        game.state.mods.get_heart_modifier(nico, HeartColor::Heart01),
    )
}

#[test]
fn nico_with_an_empty_stack_has_no_aura() {
    assert_eq!(
        nico_aura(&[], &[]),
        (0, 0, 0),
        "zero distinct costs → no cost/blade/heart at all"
    );
}

#[test]
fn nico_scales_one_step_per_distinct_cost() {
    assert_eq!(nico_aura(&[MEMBER_COST_5], &[]), (2, 1, 1));
    assert_eq!(
        nico_aura(&[MEMBER_COST_2, MEMBER_COST_9, MEMBER_COST_13], &[]),
        (6, 3, 3)
    );
    assert_eq!(
        nico_aura(
            &[MEMBER_COST_2, FILLER, MEMBER_COST_5, MEMBER_COST_9, MEMBER_COST_13],
            &[]
        ),
        (10, 5, 5)
    );
}

#[test]
fn nico_duplicate_costs_count_once_not_once_per_card() {
    assert_eq!(
        nico_aura(&[FILLER, FILLER, FILLER], &[]),
        (2, 1, 1),
        "「コストの異なる」 — three cost-4 cards are ONE unit"
    );
    assert_eq!(
        nico_aura(&[FILLER, FILLER, MEMBER_COST_9], &[]),
        (4, 2, 2)
    );
}

/// Q328 — one cost-11 card and two cost-2 cards under にこ: three cards but
/// only TWO distinct costs → two steps, not three.
#[test]
fn q328_cost_eleven_plus_two_cost_twos_counts_as_two_units() {
    let cost_eleven = "PL!-bp8-009-R＋"; // the rarer printing of 矢澤にこ, cost 11
    assert_eq!(
        nico_aura(&[cost_eleven, MEMBER_COST_2, MEMBER_COST_2], &[]),
        (4, 2, 2),
        "「異なるコストの種類を参照」 — costs 11, 2, 2 are two distinct kinds"
    );
    assert_eq!(nico_aura(&[MEMBER_COST_2, MEMBER_COST_2], &[]), (2, 1, 1));
}

#[test]
fn nico_ignores_non_members_under_her() {
    assert_eq!(
        nico_aura(&[NON_MEMBER_UNDER], &[]),
        (0, 0, 0),
        "「メンバーカード1枚につき」 — a live card is not a unit"
    );
    assert_eq!(
        nico_aura(&[FILLER, NON_MEMBER_UNDER], &[]),
        (2, 1, 1),
        "the live card must not add a second unit"
    );
}

#[test]
fn nico_counts_only_the_cards_under_herself() {
    assert_eq!(
        nico_aura(&[FILLER], &[MEMBER_COST_2, MEMBER_COST_5, MEMBER_COST_9]),
        (2, 1, 1),
        "「このメンバーの下に置かれている」 is host-scoped"
    );
    assert_eq!(
        nico_aura(&[], &[MEMBER_COST_2, MEMBER_COST_5, MEMBER_COST_9]),
        (0, 0, 0),
        "another member's stack grants 矢澤にこ nothing"
    );
}
