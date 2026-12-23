//! PL!-bp3-026-L LovePeace (ライブ成功時): 「自分のステージにいるメンバーが持つ
//! ハートの総数が、相手のステージにいるメンバーが持つハートの総数より多い場合、
//! このカードのスコアを＋１する。」
//!
//! The comparison is strictly greater: more -> +1, equal -> 0, fewer -> 0.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!-bp3-026-L";
const MEMBER: &str = "PL!-sd1-010-SD"; // 高坂穂乃果

/// Stage `mine` members on p1 and `theirs` on p2, fire, return the score mod.
fn score_with(mine: usize, theirs: usize) -> i16 {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player2.stage.stage = [-1, -1, -1];
    for slot in 0..mine {
        game.state.player1.stage.stage[slot] = game.new_id(MEMBER);
    }
    for slot in 0..theirs {
        game.state.player2.stage.stage[slot] = game.new_id(MEMBER);
    }
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    game.state.mods.get_score_modifier(live)
}

#[test]
fn more_total_hearts_than_the_opponent_scores_one() {
    assert_eq!(score_with(2, 0), 1, "2 members vs 0 -> strictly more -> +1");
}

#[test]
fn equal_total_hearts_scores_nothing() {
    assert_eq!(score_with(1, 1), 0, "equal totals are NOT より多い");
}

#[test]
fn fewer_total_hearts_scores_nothing() {
    assert_eq!(score_with(0, 2), 0, "fewer -> nothing");
}
