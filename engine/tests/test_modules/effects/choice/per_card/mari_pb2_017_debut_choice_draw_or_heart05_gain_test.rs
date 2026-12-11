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
