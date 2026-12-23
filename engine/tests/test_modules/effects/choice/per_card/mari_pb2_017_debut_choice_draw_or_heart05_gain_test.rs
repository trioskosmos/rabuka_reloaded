//! 小原鞠莉 `PL!S-pb2-017-P＋` ab#0 (登場, idx 609 — PBLS02 QA):
//! if another 『Guilty Kiss』 member is on your stage, choose 1:
//! draw 1 card, OR until end of live gain heart05 + the auto ability
//! 「at the end of the opponent's performance phase, the opponent
//! loses all surplus hearts」.
//!
//! The gain branch used to merge heart05 onto the gain_ability node
//! (engine ignores heart_colors there) — heart05 was never granted
//! (diag-proven). The parser now splits it into
//! [gain_resource heart, gain_ability].

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const MARI: &str = "PL!S-pb2-017-P＋";
const YOSHIKO: &str = "PL!S-PR-018-PR"; // Guilty Kiss
const MUS_MEMBER: &str = "PL!-sd1-001-SD";

struct Staged {
    mari: i16,
    deck_top: i16,
}

/// Stage Mari (center) + optional other, fire Debut, answer the
/// choice prompt with `pick` (0 = draw, 1 = heart05+ability).
/// Returns whether the choice prompt appeared.
fn setup_fire(game: &mut TestGame, other: Option<&str>, pick: i16) -> (Staged, bool) {
    fill_decks_default(game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);
    game.add_to_stage(MemberArea::Center, mari);
    if let Some(no) = other {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(MemberArea::LeftSide, id);
    }
    let deck_top = game.state.player1.main_deck.cards[0];

    fire_trigger(game, mari, AbilityTrigger::Debut, "登場");

    let mut saw = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "choice chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. } if target == "choice" => {
                saw = true;
                game.select_option(pick);
            }
            other => panic!("unexpected prompt in Mari choice chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (Staged { mari, deck_top }, saw)
}

#[test]
fn mari_pb2_017_draw_branch_draws_deck_top_no_heart() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(&mut game, Some(YOSHIKO), 0);

    assert!(saw, "choice must be offered with another GK member present");
    assert!(
        game.state.player1.hand.cards.contains(&s.deck_top),
        "draw branch: deck top drawn"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart05),
        0,
        "draw branch grants no heart05"
    );
    assert!(
        !game.state.gained_abilities.contains_key(&s.mari),
        "draw branch grants no ability"
    );
}

#[test]
fn mari_pb2_017_gain_branch_grants_heart05_and_ability() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(&mut game, Some(YOSHIKO), 1);

    assert!(saw, "choice must be offered with another GK member present");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "gain branch draws nothing"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart05),
        1,
        "gain branch: +1 heart05 until live end (self)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart02),
        0,
        "only heart05 is granted"
    );
    assert!(
        game.state.gained_abilities.contains_key(&s.mari),
        "gain branch registers the gained auto ability on Mari"
    );
}

#[test]
fn mari_pb2_017_no_other_gk_no_choice() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(&mut game, None, 0);

    assert!(!saw, "alone (self excluded) — no choice offered");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "nothing drawn");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart05),
        0,
        "no heart05 without the choice"
    );
}

#[test]
fn mari_pb2_017_mus_other_no_choice() {
    let mut game = TestGame::new(load_real_database());
    let decoy = game.new_id(MUS_MEMBER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            decoy,
            Some("Guilty Kiss")
        ),
        "precondition: decoy not Guilty Kiss"
    );
    let (s, saw) = setup_fire(&mut game, Some(MUS_MEMBER), 1);

    assert!(!saw, "μ's other member does not arm the choice");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart05),
        0,
        "no heart05"
    );
}

/// The second option's gained auto is 「相手のパフォーマンスフェイズ終了時、
/// 相手の余剰ハートをすべて失う」. Probe WHEN it fires: an arbitrary auto scan
/// long before the opponent's performance must not clear their surplus. If it
/// does, the ability carries no timing gate and fires at every scan.
#[test]
fn mari_pb2_017_gained_auto_timing_probe() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_fire(&mut game, Some(YOSHIKO), 1);
    assert!(saw, "choice offered");
    assert!(
        game.state
            .gained_card_abilities
            .get(&s.mari)
            .is_some_and(|v| !v.is_empty()),
        "the gained effect must compile into a real ability"
    );
    game.state.opponent_live_surplus_count = 5;
    game.state.trigger_auto_abilities_for_player("p1");
    game.state.process_pending_auto_abilities("p1");
    assert_eq!(
        game.state.opponent_live_surplus_count, 5,
        "「相手のパフォーマンスフェイズ終了時」 must not clear the opponent's \
         surplus at an arbitrary earlier scan"
    );
}

/// Walk a real live to the determination boundary (the LVD arm has not run
/// yet when this returns) with a plain live card.
fn walk_to_live_victory_determination(game: &mut TestGame) -> i16 {
    use rabuka_engine::game_state::Phase;
    let live = game.id("PL!-sd1-020-SD"); // plain live, no abilities
    game.state.player1.hand.cards.push(live);
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.pass();
    game.pass();
    game.drain_choices_taking(&["SelectAutoAbility"]);
    game.pass();
    game.drain_choices_taking(&["SelectAutoAbility"]);
    game.pass();
    assert_eq!(
        game.state.current_phase,
        Phase::LiveVictoryDetermination,
        "walk must reach the determination boundary"
    );
    live
}

/// The gained auto 「相手のパフォーマンスフェイズ終了時、相手の余剰ハートを
/// すべて失う」 must actually resolve: it is the only `自動` gained ability in
/// the pool, and gained autos are not scanned by the printed-ability event bus,
/// so it used to be registered and then never fire (the loss was unreachable).
///
/// It is realised at live determination, after the surplus counters are
/// computed and before ライブ成功時 abilities resolve, which is where its
/// timing is observable. `last_surplus_loss_count` records the amount lost.
#[test]
fn mari_pb2_017_gained_auto_loses_opponent_surplus_at_live_determination() {
    use rabuka_engine::turn::TurnEngine;

    // With the gained ability (option 1).
    let mut game = TestGame::new(load_real_database());
    let (_s, saw) = setup_fire(&mut game, Some(YOSHIKO), 1);
    assert!(saw, "choice offered");
    walk_to_live_victory_determination(&mut game);
    // Give the opponent's performance snapshot a surplus the determination
    // will recompute: 5 hearts, no required hearts in its lives.
    let p2_id = game.state.player2.id.to_string();
    for snap in game.state.performance_snapshots.iter_mut() {
        if snap.player_id == p2_id {
            snap.total_hearts = [5, 0, 0, 0, 0, 0, 0, 0];
        }
    }
    TurnEngine::execute_live_victory_determination(&mut game.state);
    assert_eq!(
        game.state.mods.last_surplus_loss_count, 5,
        "the gained auto must lose the opponent's 5 surplus hearts"
    );

    // Without it (option 0: draw a card instead) the same board loses nothing.
    let mut game = TestGame::new(load_real_database());
    let (_s, saw) = setup_fire(&mut game, Some(YOSHIKO), 0);
    assert!(saw, "choice offered");
    walk_to_live_victory_determination(&mut game);
    let p2_id = game.state.player2.id.to_string();
    for snap in game.state.performance_snapshots.iter_mut() {
        if snap.player_id == p2_id {
            snap.total_hearts = [5, 0, 0, 0, 0, 0, 0, 0];
        }
    }
    TurnEngine::execute_live_victory_determination(&mut game.state);
    assert_eq!(
        game.state.mods.last_surplus_loss_count, 0,
        "without the gained ability nothing loses the opponent's surplus"
    );
}
