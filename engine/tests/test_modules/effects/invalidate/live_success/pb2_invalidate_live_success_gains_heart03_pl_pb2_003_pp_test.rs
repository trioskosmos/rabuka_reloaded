//! 南ことり `PL!-pb2-003-PP` (ライブ開始時)
//!
//! 相手のステージにいるメンバー1人のすべての{{live_success.png|ライブ成功時}}能力を、
//! ライブ終了時まで、無効にする。これにより無効にした場合、ライブ終了時まで、
//! {{heart_03.png|heart03}}を得る。
//!
//! Driven through a real live (cycle 61): Kotori is staged, a real live is
//! set, and the walk steps into `FirstAttackerPerformance`, where the
//! ライブ開始時 scan raises the invalidate-target prompt. Targeting is ANY
//! matching opponent member (Q316: a second copy may still choose the
//! already-invalidated member); the heart is conditional on the pick
//! actually newly invalidating a ライブ成功時 ability.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const KOTORI: &str = "PL!-pb2-003-PP";
/// An opponent member that HAS a ライブ成功時 ability.
const OPP_LIVE_SUCCESS: &str = "PL!-bp6-001-P"; // 高坂穂乃果, Printemps
/// An opponent member with no ライブ成功時 ability.
const OPP_PLAIN: &str = "PL!-bp6-017-N"; // 小泉花陽, Printemps
const FILLER: &str = "PL!-sd1-010-SD";
const L_CARD: &str = "PL!-sd1-019-SD"; // START:DASH!! live, score 1

fn fill_decks(game: &mut TestGame) {
    let f = game.id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

/// Stage `kotori_copies` Kotori copies on P1 and the given opponent centre,
/// set a real live, and step into FirstAttackerPerformance. Returns the
/// first Kotori copy id (the heart is read on the activating copy).
fn walk_to_invalidate_prompt(
    game: &mut TestGame,
    kotori_copies: usize,
    opponent: Option<&str>,
) -> Vec<i16> {
    fill_decks(game);
    let mut kotories = Vec::new();
    for _ in 0..kotori_copies {
        let k = game.new_id(KOTORI);
        kotories.push(k);
    }
    game.assert_card_identity(kotories[0], KOTORI);
    for (slot, &k) in kotories.iter().enumerate() {
        game.state.player1.stage.stage[slot] = k;
    }
    if let Some(opp_card) = opponent {
        let opp = game.id(opp_card);
        game.state.player2.stage.stage[1] = opp;
    }
    game.give_energy(20);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    let live = game.id(L_CARD);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    kotories
}

fn heart03(game: &TestGame, kotori: i16) -> i16 {
    game.state.mods.get_heart_modifier(kotori, HeartColor::Heart03)
}

/// Pin the fixture difference the whole test rests on: one target HAS a
/// ライブ成功時 ability, the other does not.
#[test]
fn fixture_live_success_abilities_differ() {
    let db = load_real_database();
    let game = TestGame::new(db);
    let has = game
        .db
        .get_card(game.id(OPP_LIVE_SUCCESS))
        .unwrap()
        .resolved_abilities()
        .any(|a| {
            a.triggers
                .as_deref()
                .is_some_and(|t| t.contains("ライブ成功時"))
        });
    let has_not = game
        .db
        .get_card(game.id(OPP_PLAIN))
        .unwrap()
        .resolved_abilities()
        .any(|a| {
            a.triggers
                .as_deref()
                .is_some_and(|t| t.contains("ライブ成功時"))
        });
    assert!(has, "{OPP_LIVE_SUCCESS} must have a ライブ成功時 ability to invalidate");
    assert!(
        !has_not,
        "{OPP_PLAIN} must have none, or the conditional heart could not be tested"
    );
}

#[test]
fn invalidating_a_live_success_ability_gains_heart03() {
    let mut game = TestGame::new(load_real_database());
    let kotories = walk_to_invalidate_prompt(&mut game, 1, Some(OPP_LIVE_SUCCESS));

    // The prompt is the invalidate TARGET. One opponent member → index 0.
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        heart03(&game, kotories[0]),
        1,
        "これにより無効にした場合 — a target that HAS a ライブ成功時 ability was \
         invalidated, so the conditional heart is granted"
    );
}

#[test]
fn choosing_a_member_with_no_live_success_ability_gains_nothing() {
    let mut game = TestGame::new(load_real_database());
    let kotories = walk_to_invalidate_prompt(&mut game, 1, Some(OPP_PLAIN));

    // Q316 printed targeting: ANY opponent member may be chosen; the pick
    // simply fails to invalidate anything, so no heart.
    assert!(
        game.has_pending_choice(),
        "the target prompt must be offered for any opponent member (Q316)"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        heart03(&game, kotories[0]),
        0,
        "これにより無効にした場合 — nothing was invalidated, so the conditional \
         heart must NOT be granted. This is the case the card text singles out."
    );
}

/// 相手のステージ — our own ライブ成功時 abilities are not targets.
#[test]
fn our_own_live_success_abilities_are_not_invalidated() {
    let mut game = TestGame::new(load_real_database());
    // walk helper stages Kotori in slot 0; seat the ally carrier in slot 2
    // BEFORE advancing (the ライブ開始時 scan fires on phase entry).
    let ally = game.id(OPP_LIVE_SUCCESS);
    game.state.player1.stage.stage[2] = ally;
    let kotories = walk_to_invalidate_prompt(&mut game, 1, None);
    assert_eq!(
        game.state.player1.stage.stage[2], ally,
        "fixture: ally carrier must be staged before the scan"
    );

    // No opponent member → nothing to target, no prompt, no heart.
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        heart03(&game, kotories[0]),
        0,
        "相手のステージにいるメンバー1人 — with no opponent member there is nothing to \
         invalidate, so the conditional heart is not granted"
    );
}

/// Q316: two Kotori copies; the second choosing the same (already
/// invalidated) member gains no second heart.
#[test]
fn q316_second_copy_choosing_same_member_gains_no_second_heart() {
    let mut game = TestGame::new(load_real_database());
    let kotories = walk_to_invalidate_prompt(&mut game, 2, Some(OPP_LIVE_SUCCESS));

    // Two ライブ開始時 scans enqueue two target prompts (possibly behind a
    // SelectAutoAbility ordering prompt first).
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0, 0]);

    assert_eq!(
        heart03(&game, kotories[0]),
        1,
        "Q316: first copy invalidates and gains heart03"
    );
    assert_eq!(
        heart03(&game, kotories[1]),
        0,
        "Q316: 無効である能力がさらに無効になることはない — second copy gains nothing"
    );
}
