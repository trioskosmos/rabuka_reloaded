//! 東條 希 `PL!-bp6-007-P` (ライブ成功時) — a four-print, previously untested
//! ability: reveal the top deck card to hand, and if it is a member card with
//! NO printed blade heart, add +1 to the LIVE TOTAL.
//!
//! The two tests differ only in the revealed card, so an engine that always
//! fires (or never fires) cannot pass both.

use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::Phase;
use rabuka_engine::turn::TurnEngine;

const NOZOMI: &str = "PL!-bp6-007-P";
const LIVE: &str = "PL!-bp4-026-L";
/// A member card with a printed blade heart.
const WITH_BLADE: &str = "PL!-bp3-001-P";
/// A member card without a printed blade heart.
const NO_BLADE: &str = "PL!-bp6-001-P";

fn score_for_top_card(top: &str) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nozomi = game.id(NOZOMI);
    let live = game.id(LIVE);
    let top_id = game.id(top);
    game.assert_card_identity(nozomi, NOZOMI);
    let card = game.db.get_card(top_id).unwrap_or_else(|| panic!("missing {top}"));
    assert_eq!(card.is_member(), true, "fixture: {top} must be a member card");

    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [nozomi, -1, -1];
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(top_id);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    let need_total: u8 = game
        .db
        .get_card(live)
        .and_then(|c| c.need_heart.as_ref())
        .map(|nh| nh.hearts.values().copied().fold(0u8, |a, b| a.saturating_add(b)))
        .unwrap_or(0);
    let mut hearts = BaseHeart { hearts: HeartMap::new() };
    for color in [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
        HeartColor::Heart00,
    ] {
        hearts.hearts.insert(color, need_total);
    }
    game.state.player1.stage_hearts = Some(hearts);
    game.state.current_phase = Phase::LiveVictoryDetermination;
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "fixture: the live-success window must be open"
    );

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&top_id),
        "the revealed top card must go to hand"
    );
    game.state.mods.p1_constant_total_score_bonus
}

#[test]
fn a_revealed_member_without_a_blade_heart_grants_one_live_total_score() {
    assert_eq!(
        score_for_top_card(NO_BLADE),
        1,
        "ブレードハートを持たないメンバーカード — +1 live total"
    );
}

#[test]
fn a_revealed_member_with_a_blade_heart_grants_nothing() {
    assert_eq!(
        score_for_top_card(WITH_BLADE),
        0,
        "a member WITH a printed blade heart must not grant the bonus"
    );
}
