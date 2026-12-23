//! Yell blade hearts contribute to a live check ONLY for the live being checked.
//!
//! `rebuild_stage_hearts_with_yell` used to fold in EVERY snapshot in
//! `performance_snapshots` - the whole game's history, which is never cleared
//! during a real game - so each live re-added all previous yells' blade hearts.
//! The stage heart pool grew monotonically and overflowed `u8` in long games
//! (measured 258-283 total on deck 10003 seed 1, with only ~85 hearts coming
//! from the stage itself). Every other snapshot reader already scopes by turn.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::types::{Breakdown, PerformanceSnapshot, YellCardResult};

const MEMBER: &str = "PL!-sd1-010-SD"; // 高坂穂乃果
const FILLER: &str = "PL!-sd1-013-SD";

fn snapshot_with_yell(turn: u8, owner: &str, heart01: u8) -> PerformanceSnapshot {
    PerformanceSnapshot {
        turn,
        player_id: owner.to_string(),
        lives: Vec::new(),
        member_contributions: Vec::new(),
        yell_cards: vec![YellCardResult {
            card_id: -1,
            blade_hearts: {
                let mut bh = [0u8; 8];
                bh[HeartColor::Heart01.index()] = heart01;
                bh
            },
            note_icons: 0,
            draw_icons: 0,
            card_no: rabuka_engine::core::types::ArcStr::from(FILLER),
        }],
        total_hearts: [0u8; 8],
        total_score: 0,
        success: true,
        note_icons: 0,
        yell_count: 1,
        breakdown: Breakdown {
            hearts: Vec::new(),
            blades: Vec::new(),
            allocations: Vec::new(),
            requirements: Vec::new(),
            transforms: Vec::new(),
            scores: Vec::new(),
        },
        triggered_abilities: Vec::new(),
        p0_wins: false,
        p1_wins: true,
        performance_need_heart_modifiers: Vec::new(),
        surplus_hearts: [0u8; 8],
        revealed_ids: Vec::new(),
        base_score_total: 0,
        card_bonus_total: 0,
    }
}

/// Stage one member, push a yell snapshot for `snap_turn`, set the game to
/// `game_turn`, run live determination, and return the heart01 total of
/// player 1's stage hearts.
fn stage_heart01_after_determination(snap_turn: u8, game_turn: u8, yell_heart01: u8) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let member = game.id(MEMBER);
    game.state.player1.stage.stage = [member, -1, -1];
    let p1_id = game.state.player1.id.to_string();
    game.state
        .push_performance_snapshot(snapshot_with_yell(snap_turn, &p1_id, yell_heart01));
    game.state.turn_number = game_turn;

    TurnEngine::execute_live_victory_determination(&mut game.state);

    game.state
        .player1
        .stage_hearts
        .as_ref()
        .map(|h| i16::from(h.hearts.get(&HeartColor::Heart01).copied().unwrap_or(0)))
        .expect("determination writes stage hearts")
}

#[test]
fn a_previous_turns_yell_hearts_do_not_count() {
    let base = {
        let game = TestGame::new(load_real_database());
        let member = game.id(MEMBER);
        game.db
            .get_card(member)
            .and_then(|c| c.base_heart.as_ref())
            .and_then(|b| b.hearts.get(&HeartColor::Heart01).copied())
            .unwrap_or(0)
    } as i16;
    // Snapshot is from turn 1; the live being checked is turn 2.
    let seen = stage_heart01_after_determination(1, 2, 30);
    assert_eq!(
        seen, base,
        "an OLD live's yell blade hearts must not be added again (base={base}, seen={seen})"
    );
}

#[test]
fn the_current_turns_yell_hearts_do_count() {
    let base = {
        let game = TestGame::new(load_real_database());
        let member = game.id(MEMBER);
        game.db
            .get_card(member)
            .and_then(|c| c.base_heart.as_ref())
            .and_then(|b| b.hearts.get(&HeartColor::Heart01).copied())
            .unwrap_or(0)
    } as i16;
    let seen = stage_heart01_after_determination(1, 1, 30);
    assert_eq!(
        seen,
        base + 30,
        "the CURRENT live's yell blade hearts are part of the check (base={base}, seen={seen})"
    );
}
