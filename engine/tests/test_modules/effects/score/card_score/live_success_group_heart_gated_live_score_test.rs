use crate::helpers::*;
use rabuka_engine::core::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

fn setup_live_success(game: &mut TestGame, revealed: &[i16]) -> i16 {
    let live = game.new_id("PL!S-bp7-022-L");
    let mut stage_hearts = BaseHeart {
        hearts: HeartMap::new(),
    };
    stage_hearts.hearts.insert(HeartColor::Heart02, 3);
    stage_hearts.hearts.insert(HeartColor::Heart04, 3);
    stage_hearts.hearts.insert(HeartColor::Heart05, 3);
    stage_hearts.hearts.insert(HeartColor::Heart00, 10);
    game.state.player1.stage_hearts = Some(stage_hearts);
    game.state.player1.live_card_zone.cards.push(live);
    for &cid in revealed {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }
    game.state.current_phase = Phase::LiveVictoryDetermination;
    // The wildcard hearts, the zoned live card and the phase above are what OPEN
    // the ライブ成功時 window both tests dispatch through. Asserted here, once, so
    // `aquarium_live_success_non_aqours_hearts_do_not_score` — a NEGATIVE — cannot
    // pass on a closed window and be read as the group filter working.
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN, or the dispatch in the \
         callers below does nothing and the negative is vacuous"
    );
    live
}

#[test]
fn aquarium_live_success_aqours_hearts_score_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let revealed = game.new_id("PL!S-sd1-001-SD");
    let live = setup_live_success(&mut game, &[revealed]);

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(game.state.mods.get_score_modifier(live), 1);
}

#[test]
fn aquarium_live_success_non_aqours_hearts_do_not_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rina = game.new_id("PL!N-PR-026-PR");
    let rika = game.new_id("PL!N-bp1-021-N");
    let live = setup_live_success(&mut game, &[rina, rika]);

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(game.state.mods.get_score_modifier(live), 0);
}

/// 「heart02、heart04、heart05を持つ …メンバーカードがそれぞれある場合」 is
/// three existence clauses over the revealed set, not one card holding all
/// three. The old suite used a single all-three card, so an OR-per-card
/// implementation passed. Here the colours are split across two Aqours cards.
#[test]
fn aquarium_live_success_three_colours_split_across_two_members_scores_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let h02_h04 = game.new_id("PL!S-PR-015-PR"); // heart02 + heart04, no heart05
    let h05 = game.new_id("PL!S-sd1-011-SD"); // heart05 only
    let live = setup_live_success(&mut game, &[h02_h04, h05]);

    let first = game.db.get_card(h02_h04).unwrap();
    let first_hearts = &first.base_heart.as_ref().unwrap().hearts;
    assert!(first_hearts.contains_key(&HeartColor::Heart02));
    assert!(first_hearts.contains_key(&HeartColor::Heart04));
    assert!(!first_hearts.contains_key(&HeartColor::Heart05));
    let second = game.db.get_card(h05).unwrap();
    let second_hearts = &second.base_heart.as_ref().unwrap().hearts;
    assert!(second_hearts.contains_key(&HeartColor::Heart05));

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "three colours across two Aqours members satisfy それぞれある"
    );
}

#[test]
fn aquarium_live_success_two_of_three_colours_do_not_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let h02_h04 = game.new_id("PL!S-PR-015-PR"); // no heart05
    let live = setup_live_success(&mut game, &[h02_h04]);

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "heart02 and heart04 alone are not それぞれある"
    );
}
