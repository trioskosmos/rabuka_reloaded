//! Q291 — SELF CONTROL!!'s ライブ成功時 compares the number of lives each
//! player has REVEALED BY THE YELL, not the number currently sitting in the
//! live-card zone. If the first player's ability returns its revealed live to
//! hand before the second player's ability resolves, the second player still
//! scores +1 (own 1 > opponent 0).
//!
//! The condition is a `comparison_condition` with `card_type: live_card`,
//! `operator: ">"`, `comparison_target: opponent` and NO location — so the
//! engine must fall back to the owner-scoped yell reveal buffers.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::{Phase, RevealType};
use rabuka_engine::turn::TurnEngine;

const HOLIDAY: &str = "PL!HS-bp1-021-L"; // first player's live-success live mover
const SELF_CONTROL: &str = "PL!S-bp5-022-L"; // second player's score live
const FILLER: &str = "PL!-sd1-010-SD";

fn need_total(game: &TestGame, card_id: i16) -> u8 {
    game.db
        .get_card(card_id)
        .and_then(|c| c.need_heart.as_ref())
        .map(|nh| nh.hearts.values().copied().fold(0u8, |a, b| a.saturating_add(b)))
        .unwrap_or(1)
}

fn open_live_success(game: &mut TestGame, live: i16) {
    let mut h = BaseHeart { hearts: HeartMap::new() };
    h.hearts.insert(HeartColor::Heart00, need_total(game, live).max(1));
    game.state.player1.stage_hearts = Some(h);
    let mut h2 = BaseHeart { hearts: HeartMap::new() };
    h2.hearts.insert(HeartColor::Heart00, need_total(game, live).max(1));
    game.state.player2.stage_hearts = Some(h2);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.current_phase = Phase::LiveVictoryDetermination;
}

fn drain_all(game: &mut TestGame) {
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        match choice {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectTarget { .. } => game.select_choice_option(1),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
}

#[test]
fn q291_moving_the_first_players_revealed_live_does_not_erase_the_reveal_pool() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let f = game.new_id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
    let holiday = game.id(HOLIDAY);
    let self_control = game.id(SELF_CONTROL);
    game.assert_card_identity(holiday, HOLIDAY);
    game.assert_card_identity(self_control, SELF_CONTROL);
    open_live_success(&mut game, holiday);
    game.state.player2.live_card_zone.cards.push(self_control);

    // Both players yell-revealed exactly one live.
    game.state.reveal_cards(&[holiday], None, Some(0), RevealType::Yell, "yell");
    game.state.reveal_cards(&[self_control], None, Some(1), RevealType::Yell, "yell");
    assert!(game.state.should_trigger_live_success(&game.state.player1));
    assert!(game.state.should_trigger_live_success(&game.state.player2));

    // First attacker resolves: Holiday∞Holiday takes its revealed live to hand.
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    drain_all(&mut game);
    assert!(
        game.state.player1.hand.cards.contains(&holiday),
        "precondition: the first player's revealed live really moved to hand"
    );

    // Second player resolves: own revealed lives (1) > opponent's (0).
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p2");
    game.state.process_pending_auto_abilities("p2");
    drain_all(&mut game);
    assert_eq!(
        game.state.mods.get_score_modifier(self_control),
        1,
        "Q291: エールで公開された自分のライブカード(1) > 相手(0) → このカードのスコア＋１"
    );
}

#[test]
fn q291_equal_reveal_counts_do_not_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let holiday = game.id(HOLIDAY);
    let self_control = game.id(SELF_CONTROL);
    open_live_success(&mut game, holiday);
    game.state.player2.live_card_zone.cards.push(self_control);
    game.state.reveal_cards(&[holiday], None, Some(0), RevealType::Yell, "yell");
    game.state.reveal_cards(&[self_control], None, Some(1), RevealType::Yell, "yell");

    // No first-player move: both sides still have one revealed live.
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p2");
    game.state.process_pending_auto_abilities("p2");
    drain_all(&mut game);
    assert_eq!(
        game.state.mods.get_score_modifier(self_control),
        0,
        "control: 1 > 1 is false — the +1 must not fire on a tie"
    );
}
