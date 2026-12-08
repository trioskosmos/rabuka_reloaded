//! 小泉花陽 `PL!-bp3-008-R+` ab#1 (ライブ開始時, idx 27) — 4-print family.
//!
//! 「ライブ開始時：『μ's』のメンバー1人をウェイトにしてもよい：ライブ終了時まで、
//! heart03 heart03 を得る。」
//!
//! @covers PL!-bp3-008 trigger = ライブ開始時
//!
//! The ライブ開始時 trigger is driven by the REAL phase walk (Main -> ... ->
//! FirstAttackerPerformance), not by a synthetic trigger call. The ratchet's
//! synthetic-call regex cannot see that walk, hence the narrow per-trigger
//! annotation above; the card's other (起動) ability is deliberately NOT
//! credited by it.
//!
//! `card_ability_test.rs` already pins pay / decline / no-μ's-member with
//! Hanayo alone on stage. This file pins what that setup could not:
//!
//! 1. When two μ's members are active, accepting the optional cost raises a
//!    real stage SelectCard and the player may wait the OTHER μ's member —
//!    the printed clause says 「『μ's』のメンバー1人」, not 「このメンバー」.
//! 2. A non-μ's member beside them never widens the candidate pool (group filter).
//! 3. The +2 heart03 still lands on Hanayo (the ability's owner), regardless
//!    of which μ's member paid the cost.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;

const HANAYO: &str = "PL!-bp3-008-R＋"; // 小泉花陽, μ's, cost 15
const ELI: &str = "PL!-sd1-002-SD"; // 絢瀬絵里, μ's, 起動 only
const CHIKA: &str = "PL!S-sd1-001-SD"; // 高海千歌, Aqours, 自動 only — distractor
const FILLER: &str = "PL!-sd1-010-SD";
const LIVE: &str = "PL!-bp4-025-L"; // ability-free live card

fn new_game() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Walk the real phase machine: Main -> ... -> LiveCardSetFirstAttacker ->
/// LiveCardSetP2 -> FirstAttackerPerformance (no synthetic trigger call).
fn advance_to_live_start(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
    game.state.player1.live_card_zone.cards.push(game.id(LIVE));
    for _ in 0..2 {
        game.pass();
    }
}

/// Stage [Hanayo, Eli, Chika] and walk to live start.
fn setup_live_start() -> (TestGame, i16, i16, i16) {
    let mut game = new_game();
    let hanayo = game.id(HANAYO);
    let eli = game.id(ELI);
    let chika = game.id(CHIKA);
    game.assert_card_identity(hanayo, HANAYO);
    game.assert_card_identity(eli, ELI);
    game.assert_card_identity(chika, CHIKA);
    game.state.player1.stage.stage = [hanayo, eli, chika];
    advance_to_live_start(&mut game);
    (game, hanayo, eli, chika)
}

fn assert_pay_gate_offered(game: &TestGame) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "ライブ開始時: the optional wait cost must always be offered"
    );
}

fn assert_wait_target_prompt(game: &TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            group,
            ..
        } => {
            assert_eq!(zone, "stage", "a stage member is waited");
            assert_eq!(*count, 1, "『μ's』のメンバー1人 — exactly one");
            assert!(
                !allow_skip,
                "once the pay gate is accepted, the target itself is mandatory"
            );
            assert_eq!(
                group.as_deref(),
                Some("μ's"),
                "the offered pool must be group-filtered to μ's"
            );
        }
        _other => panic!(
            "expected a stage SelectCard for the optional wait, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn paying_may_wait_the_other_mus_member_and_still_grants_two_heart03() {
    let (mut game, hanayo, eli, chika) = setup_live_start();
    assert_pay_gate_offered(&game);

    game.select_option(1); // pay the optional cost
    assert_wait_target_prompt(&game);

    // Stage index 1 is Eli, not the ability's owner at index 0.
    game.select_indices(&[1]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(eli),
        Some("wait"),
        "『μ's』のメンバー1人 — the player may wait a DIFFERENT μ's member"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(hanayo),
        Some("wait"),
        "「このメンバー」は印刷されていない: Hanayo is not the forced target"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(chika),
        None,
        "the Aqours distractor is outside the μ's group filter"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(hanayo, HeartColor::Heart03),
        2,
        "heart03 x2 belongs to the ability's owner even when Eli pays"
    );
}

#[test]
fn a_non_mus_neighbour_is_never_the_wait_target() {
    let mut game = new_game();
    let hanayo = game.id(HANAYO);
    let chika = game.id(CHIKA);
    game.state.player1.stage.stage = [hanayo, chika, -1];
    advance_to_live_start(&mut game);
    assert_pay_gate_offered(&game);

    game.select_option(1);

    // Only one μ's member is eligible, so there is no second selection prompt:
    // the Aqours neighbour must not widen the candidate pool.
    assert!(
        !game.has_pending_choice(),
        "the Aqours member must not be offered as an alternative wait target"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(hanayo),
        Some("wait"),
        "with exactly one eligible μ's member, Hanayo is waited automatically"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(chika),
        None,
        "the non-μ's neighbour is outside the group filter"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(hanayo, HeartColor::Heart03),
        2,
        "the expense is real: heart03 x2 is granted once the cost is paid"
    );
}
