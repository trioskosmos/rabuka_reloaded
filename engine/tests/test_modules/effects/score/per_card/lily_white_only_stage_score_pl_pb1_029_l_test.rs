//! PL!-pb1-029-L (ライブ開始時): 「自分の成功ライブカード置き場のカードが0枚で、
//! かつ自分のステージにいるメンバーが『lily white』のみの場合、このカードの
//! スコアを＋１する」.
//!
//! Both legs of the compound gate are pinned: a non-empty success zone and a
//! single non-lily-white member each block the +1, and the positive case has
//! both legs satisfied.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!-pb1-029-L";
const LW_MEMBER: &str = "PL!-bp3-004-P"; // 園田海未, lily white
const OTHER_MEMBER: &str = "PL!-bp6-006-P"; // 西木野真姫, BiBi (μ's, NOT lily white)

fn setup(game: &mut TestGame, stage: &[&str], success_lives: usize) -> i16 {
    fill_decks_default_n(game, 50);
    let live = game.id(LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    for (slot, card) in stage.iter().enumerate() {
        let id = game.new_id(card);
        game.state.player1.stage.stage[slot] = id;
    }
    for _ in 0..success_lives {
        let c = game.new_id("PL!-sd1-020-SD");
        game.state.player1.success_live_card_zone.cards.push(c);
    }
    live
}

fn fire(game: &mut TestGame, live: i16) {
    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[0]);
    }
}

#[test]
fn lily_white_only_stage_and_empty_success_scores_one() {
    let mut game = TestGame::new(load_real_database());
    let live = setup(&mut game, &[LW_MEMBER, LW_MEMBER], 0);
    fire(&mut game, live);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "all stage members lily white + empty success zone -> +1 score"
    );
}

#[test]
fn a_success_live_blocks_the_score() {
    let mut game = TestGame::new(load_real_database());
    let live = setup(&mut game, &[LW_MEMBER, LW_MEMBER], 1);
    fire(&mut game, live);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "one card in the success zone -> the 0枚 leg fails -> no score"
    );
}

#[test]
fn a_non_lily_white_member_blocks_the_score() {
    let mut game = TestGame::new(load_real_database());
    let live = setup(&mut game, &[LW_MEMBER, OTHER_MEMBER], 0);
    fire(&mut game, live);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "a non-lily-white member on stage -> the only-lily-white leg fails"
    );
}
