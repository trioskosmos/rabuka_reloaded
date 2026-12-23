//! PL!-pb1-011-P＋/R 矢澤にこ (登場): 「自分のステージに名前の異なる『BiBi』の
//! メンバーが2人以上いる場合、相手のステージにいるコスト4以下のメンバー1人を
//! ウェイトにする。」
//!
//! Pins the DISTINCT-name 2-member gate and the cost-4 bound on the target.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-pb1-011-P＋";
const BIBI_A: &str = "PL!-bp6-006-P"; // 西木野真姫, BiBi
const BIBI_B: &str = "PL!-pb2-002-PP"; // 絢瀬絵里, BiBi
const COST4: &str = "PL!-sd1-010-SD"; // cost 4 - inside
const COST5: &str = "PL!S-bp3-004-P"; // cost 5 - outside
const FILLER: &str = "PL!-sd1-013-SD";

/// Stage `stage` members, fire the debut, drain. Returns whether COST4 / COST5
/// on the opponent's side are waited.
fn run(stage: &[&str]) -> (bool, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.state.player1.stage.stage[0] = game.new_id(FILLER);
    for (i, card) in stage.iter().enumerate() {
        let id = game.new_id(card);
        game.state.player1.stage.stage[1 + i.min(1)] = id;
    }
    let low = game.new_id(COST4);
    let high = game.new_id(COST5);
    game.state.player2.stage.stage = [low, -1, high];

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    while game.has_pending_choice() {
        game.select_indices(&[0]);
    }
    (
        game.state.mods.get_orientation_modifier(low) == Some("wait"),
        game.state.mods.get_orientation_modifier(high) == Some("wait"),
    )
}

#[test]
fn two_distinct_bibi_members_wait_only_the_cost_four_opponent() {
    let (low_waited, high_waited) = run(&[BIBI_A, BIBI_B]);
    assert!(low_waited, "cost 4 member is waited");
    assert!(!high_waited, "cost 5 member is outside 「コスト4以下」");
}

#[test]
fn one_bibi_member_waits_nobody() {
    let (low_waited, high_waited) = run(&[BIBI_A]);
    assert!(!low_waited && !high_waited, "below the 2-member gate");
}

#[test]
fn two_copies_of_one_name_wait_nobody() {
    let (low_waited, high_waited) = run(&[BIBI_A, BIBI_A]);
    assert!(
        !low_waited && !high_waited,
        "名前の異なる - the same name twice is one distinct name"
    );
}
