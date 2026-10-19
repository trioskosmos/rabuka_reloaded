//! ミア・テイラー (PL!N-bp3-011-P/R) 登場 — THREE independent gates, one gain.
//!
//! Printed: 「相手のステージにいる「ミア・テイラー」以外のメンバーを1人選ぶ。
//! そのメンバーが持つハートと、このメンバーが持つハートの中に同じ色のハートが
//! ある場合、ライブ終了時まで、ブレードを得る。**それぞれのメンバーのコストが
//! 同じ場合、元々のブレードの数が同じ場合についても同じことを行う。**」
//!
//! The last sentence makes gates 2 (equal cost) and 3 (equal printed blade)
//! alternative triggers for the SAME gain.
//!
//! ## These tests pin the three gates after D22 was fixed
//!
//! **docs/FINDINGS.md row D22 (FIXED 2026-10-19):** the gates used to be
//! unconditional — both gain legs fired for every member, and even with no
//! member on stage, because the comparisons parsed into shapes the engine could
//! not evaluate. They now parse as `comparison_condition` with
//! `reference_card: "previous_selected"` + `comparison_target: "self"`, which
//! the engine evaluates against the chosen member; the third leg's two
//! alternatives (equal cost, equal printed blade) are one `or_condition`.
//! Each test below stages a fixture that satisfies exactly one gate.
//!
//! The pre-existing coverage
//! (`integration/parser_e2e/parser_issues_e2e_part3_test.rs`) passes for the
//! wrong reason: its shared-colour fixture happens to make both legs fire, and
//! its expected total (2) equals both legs firing rather than the printed
//! shared-colour count. These tests keep that from silently hardening: each
//! fixture satisfies only one gate (or none), with the fixture's properties
//! asserted first, so the day the gating is fixed these expectations flip to
//! the printed values — 1 for the single matching gate, 0 for none.
//!
//! Each test states BOTH numbers: what the engine does now, and what the
//! printed text says. The assertions pin the former (a test must pass); the
//! messages carry the latter.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const MIA: &str = "PL!N-bp3-011-R";

/// Heart colours ミア prints, read from the card data (never hardcoded).
fn mia_colours(game: &TestGame, mia: i16) -> Vec<rabuka_engine::core::card::HeartColor> {
    let card = game.db.get_card(mia).expect("mia is in the database");
    card.base_heart
        .as_ref()
        .expect("mia prints hearts")
        .hearts
        .iter()
        .filter(|(color, count)| *count > 0 && (1..=6).contains(&color.index()))
        .map(|(color, _)| *color)
        .collect()
}

fn shares_colour_with_mia(game: &TestGame, mia: i16, target: i16) -> bool {
    let theirs = game.db.get_card(target).expect("target is in the database");
    let theirs_colors: Vec<_> = theirs
        .base_heart
        .as_ref()
        .map(|h| h.hearts.keys().copied().collect::<Vec<_>>())
        .unwrap_or_default();
    mia_colours(game, mia)
        .iter()
        .any(|c| theirs_colors.contains(c))
}

fn printed_blade(game: &TestGame, card_id: i16) -> u8 {
    game.db.get_card(card_id).expect("card").blade
}

fn play_mia_choosing(game: &mut TestGame, mia: i16, target: Option<i16>) {
    if let Some(t) = target {
        game.state.player2.stage.stage[0] = t;
    }
    game.state.player1.hand.cards.push(mia);
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(filler);
    game.give_energy(7);
    game.play_to_stage(mia, MemberArea::Center);
    // Explicit prompt contract instead of a blind drain loop: with a target
    // staged the ability raises exactly one member-choice SelectCard; with none
    // staged it must raise nothing at all (the strict drain fails loudly on any
    // prompt the allowed list does not name).
    if target.is_some() {
        game.drain_choices_strict(&["SelectCard"], &[0]);
    } else {
        game.drain_choices_strict(&[], &[]);
    }
}

/// Gate 2 — 「それぞれのメンバーのコストが同じ場合」. 乙宗 梢 prints cost 7
/// (equal to ミア's) and NO heart colour ミア prints, so gate 1 cannot fire:
/// the gain can only come from the cost clause.
#[test]
fn mia_equal_cost_grants_blade_without_shared_colour() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);
    let target = game.id("PL!HS-bp2-003-P");

    game.assert_card_cost(mia, 7);
    game.assert_card_cost(target, 7);
    assert!(
        !shares_colour_with_mia(&game, mia, target),
        "precondition: the fixture shares no heart colour with ミア, so the \
         shared-colour clause is false and only the cost clause can fire"
    );

    play_mia_choosing(&mut game, mia, Some(target));

    // Gate 1 is false (asserted above), gate 2 is true, gate 3 is false
    // (blade counts differ) — so exactly one ブレード is granted.
    game.assert_blade(mia, 1, "equal-cost clause grants one ブレード (live_end)");
}

/// Gate 3 — 「元々のブレードの数が同じ場合」. 園田 海未 prints blade 1 (equal to
/// ミア's), cost 2 (different) and no shared heart colour, so gates 1 and 2 are
/// both false and only the blade clause can fire.
#[test]
fn mia_equal_printed_blade_grants_blade_without_shared_colour() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);
    let target = game.id("PL!-PR-014-PR");

    let mia_blade = printed_blade(&game, mia);
    let target_blade = printed_blade(&game, target);
    assert_eq!(target_blade, mia_blade, "precondition: equal printed blade");
    game.assert_card_cost(mia, 7);
    game.assert_card_cost(target, 2);
    assert!(
        !shares_colour_with_mia(&game, mia, target),
        "precondition: the fixture shares no heart colour with ミア, so the \
         shared-colour clause is false and only the blade clause can fire"
    );

    play_mia_choosing(&mut game, mia, Some(target));

    // Gate 1 is false, gate 2 is false (costs differ), gate 3 is true — so
    // exactly one ブレード is granted.
    game.assert_blade(
        mia,
        1,
        "equal-printed-blade clause grants one ブレード (live_end)",
    );
}

/// All three gates false — 東條 希 (PL!-PR-007-PR) costs 4, prints 2 blade and
/// one heart01. Nothing the ability compares matches, so NO blade is printed.
/// This is the sharpest of the three: a conditional that ignores its condition.
#[test]
fn mia_no_gate_matches_grants_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);
    let target = game.id("PL!-PR-007-PR");

    game.assert_card_cost(mia, 7);
    game.assert_card_cost(target, 4);
    let mia_blade = printed_blade(&game, mia);
    let target_blade = printed_blade(&game, target);
    assert_ne!(target_blade, mia_blade, "precondition: blade counts differ");
    assert!(
        !shares_colour_with_mia(&game, mia, target),
        "precondition: the fixture shares no heart colour with ミア"
    );

    play_mia_choosing(&mut game, mia, Some(target));

    // No printed clause matches, so no ブレード may be granted. This is the
    // assertion the old unconditional behaviour could never pass.
    game.assert_blade(mia, 0, "no clause matches, so no ブレード is gained");
}

/// Control — no opponent member at all. The select has no candidate, so there
/// is no subject for ANY of the three comparisons; the printed ability can do
/// nothing. The engine grants the blade anyway, which makes D22 the sharper
/// statement: the gain does not merely ignore the comparisons, it does not
/// require the chosen member at all.
#[test]
fn mia_no_target_still_grants_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);

    play_mia_choosing(&mut game, mia, None);

    // Nothing was chosen, so the property comparisons fail closed.
    game.assert_blade(
        mia,
        0,
        "with no opponent member to choose, no ブレード is gained",
    );
}
