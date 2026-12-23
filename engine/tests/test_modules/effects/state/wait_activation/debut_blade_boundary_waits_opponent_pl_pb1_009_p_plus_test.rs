//! `PL!-pb1-009-P＋` / `-R` 矢澤にこ ab#0 (登場):
//!
//!   相手のステージにいる元々持つ{{icon_blade.png|ブレード}}の数が1つ以下の
//!   メンバー1人をウェイトにする。
//!
//! The bound reads ORIGINAL blades: blade 0 and blade 1 qualify, blade 2 does
//! not. Each fixture's printed blade count is pinned in the test, because a
//! wrong fixture would make the bound pass or fail for the wrong reason.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const NICO: &str = "PL!-pb1-009-P＋";
/// Opponent members by PRINTED blade count.
const IN_0: &str = "PL!-sd1-008-SD"; // blade 0 (no printed blade)
const IN_1: &str = "PL!-PR-014-PR"; // blade 1 — the boundary
const OUT_2: &str = "PL!-bp3-012-PR"; // blade 2
const OUT_4: &str = "PL!N-bp5-001-AR"; // blade 4

fn fire_debut(game: &mut TestGame, cid: i16) {
    fire_trigger(game, cid, AbilityTrigger::Debut, "登場");
}

fn setup(theirs: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let ids: Vec<i16> = theirs.iter().map(|c| game.id(c)).collect();
    for (i, &id) in ids.iter().enumerate() {
        game.state.player2.stage.stage[i] = id;
    }
    let nico = game.id(NICO);
    game.assert_card_identity(nico, NICO);
    game.state.player1.stage.stage[1] = nico;
    (game, nico, ids)
}

fn waited(game: &TestGame, ids: &[i16]) -> Vec<bool> {
    ids.iter()
        .map(|&id| game.state.mods.get_orientation_modifier(id) == Some("wait"))
        .collect()
}

#[test]
fn fixture_blade_counts_are_what_the_test_assumes() {
    let game = TestGame::new(load_real_database());
    for (card_no, want) in [(IN_0, 0u8), (IN_1, 1), (OUT_2, 2), (OUT_4, 4)] {
        assert_eq!(
            game.db.get_card(game.id(card_no)).map(|c| c.blade),
            Some(want),
            "{card_no} must print {want} blade or the boundary test means nothing"
        );
    }
}

#[test]
fn blade_one_qualifies_and_blade_two_does_not() {
    let (mut game, nico, ids) = setup(&[IN_1, OUT_2]);
    fire_debut(&mut game, nico);
    // One eligible member → the wait auto-resolves.
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        waited(&game, &ids),
        vec![true, false],
        "original blade ≤ 1 is waited; 2 is one over the bound"
    );
}

#[test]
fn blade_zero_qualifies() {
    let (mut game, nico, ids) = setup(&[IN_0]);
    fire_debut(&mut game, nico);
    game.drain_choices_strict(&[], &[]);
    assert_eq!(waited(&game, &ids), vec![true], "0 blades is under the bound");
}

#[test]
fn two_eligible_members_force_a_choice_and_only_the_chosen_one_waits() {
    let (mut game, nico, ids) = setup(&[IN_0, IN_1]);
    fire_debut(&mut game, nico);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "two eligible members → the player picks one: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        waited(&game, &ids),
        vec![true, false],
        "exactly one opponent member is waited"
    );
}

#[test]
fn blade_four_is_never_offered() {
    let (mut game, nico, ids) = setup(&[OUT_4]);
    fire_debut(&mut game, nico);
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        waited(&game, &ids),
        vec![false],
        "no member over the bound → no prompt and no wait"
    );
}
