//! PL!N-bp8-030-L Stay — 「それらの中に」 must read the FIVE cards just milled,
//! and 「ブレードハートを持たない」 is a property filter, not a numeric
//! comparison. Split out of `ver109_bp08_test.rs` (section 25) so the mega-file
//! stays navigable; the behavioral assertions are unchanged.
//!
//! Printed (ab#1):
//!   ライブ成功時 自分のデッキの上からカードを5枚控え室に置く。それらの中に
//!   コスト9以上のブレードハートを持たない『虹ヶ咲』のメンバーカードがある
//!   場合、このカードのスコアを＋１する。
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const STAY: &str = "PL!N-bp8-030-L";
/// 虹ヶ咲, cost 9, NO blade heart — the printed qualifier.
const NIJI_COST_9_NO_BH: &str = "PL!N-bp1-018-N";
/// 虹ヶ咲, cost 10, WITH a blade heart — fails 「ブレードハートを持たない」.
const NIJI_COST_10_BH: &str = "PL!N-bp1-003-P";
/// 虹ヶ咲, cost 2, no blade heart — fails 「コスト9以上」.
const NIJI_COST_2_NO_BH: &str = "PL!N-bp1-002-P";
/// Cost 13, no blade heart, but NOT 虹ヶ咲 (5yncri5e!).
const OUTSIDE_COST_13: &str = "PL!SP-bp1-022-N";

/// Stay in the live-card zone with a controlled deck top.
fn stay_board(top_five: &[&str], sixth: Option<&str>) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(STAY);
    game.state.player1.live_card_zone.cards.push(live);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    // Build the top from the bottom up so `top_five[0]` ends up on top.
    if let Some(no) = sixth {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(5, c);
    }
    for no in top_five.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, live)
}

fn stay_fire(top_five: &[&str], sixth: Option<&str>) -> (i16, i16, usize) {
    let (mut game, live) = stay_board(top_five, sixth);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (
        game.state.mods.get_score_modifier(live),
        live,
        game.state.player1.waitroom.cards.len(),
    )
}

/// Stay's OTHER printing (ab#0) has no behavioural test at all:
/// 「このカードが**控え室からライブカード置き場に置かれたとき**、このカードの
/// 必要ハートをheart00 heart00 heart00減らす」.
///
/// The parsed condition is a `card_count_condition` with `trigger_event:
/// zone_change`, `source: discard`, `self_target: true`. Drive the real movement
/// path (typed event + actual zone change), not a manual ability fire, so a
/// watcher that ignores the FROM zone cannot pass.
#[test]
fn stay_placed_from_waitroom_into_live_zone_reduces_its_own_need_heart_by_three() {
    let mut game = setup();
    let stay = game.id(STAY);
    game.assert_card_identity(stay, STAY);
    game.state.player1.waitroom.cards.push(stay);

    let before = game
        .state
        .mods
        .get_need_heart_modifier(stay, HeartColor::Heart00);
    assert_eq!(before, 0, "fixture: no pre-existing heart modifier");

    game.state
        .push_movement_event(stay, "discard", "live_card_zone", None, "p1", true);
    game.state.player1.waitroom.cards.retain(|c| *c != stay);
    game.state.player1.live_card_zone.cards.push(stay);
    game.state.dispatch_event_scan("p1", &[stay]);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(stay, HeartColor::Heart00),
        -3,
        "控え室からライブカード置き場に置かれたとき: own heart00 requirement -3"
    );
}

#[test]
fn stay_mills_five_and_scores_for_a_qualifying_nijigasaki_member() {
    let (score, _live, milled) = stay_fire(
        &[NIJI_COST_9_NO_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5, "「デッキの上からカードを5枚控え室に置く」");
    assert_eq!(
        score, 1,
        "a cost-9 虹ヶ咲 member with no blade heart is among the five → ＋1"
    );
}

#[test]
fn stay_does_not_score_when_the_nijigasaki_member_has_a_blade_heart() {
    // Drive the board directly (rather than through stay_fire) so this card is
    // named in the test body — the inventory follows only one helper deep.
    let (mut game, live) = stay_board(
        &[NIJI_COST_10_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    game.assert_card_identity(live, STAY);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「ブレードハートを持たない」 — the blade heart disqualifies the card"
    );
}

#[test]
fn stay_does_not_score_when_the_nijigasaki_member_costs_less_than_nine() {
    let (score, _live, milled) = stay_fire(
        &[NIJI_COST_2_NO_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5);
    assert_eq!(score, 0, "「コスト9以上」 — cost 2 is below the bound");
}

#[test]
fn stay_does_not_score_for_a_member_of_another_group() {
    let (score, _live, milled) = stay_fire(
        &[OUTSIDE_COST_13, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5);
    assert_eq!(score, 0, "「『虹ヶ咲』のメンバーカード」 — 5yncri5e! is not it");
}

#[test]
fn stay_ignores_a_qualifying_card_below_the_top_five() {
    // The qualifier sits SIXTH: it stays in the deck, so it is not one of
    // 「それら」. A zone-wide scan would still find it.
    let (score, _live, milled) = stay_fire(
        &[FILLER, FILLER, FILLER, FILLER, FILLER],
        Some(NIJI_COST_9_NO_BH),
    );
    assert_eq!(milled, 5, "exactly the top five are milled");
    assert_eq!(
        score, 0,
        "「それらの中に」 is scoped to the moved cards, not to the deck or discard"
    );
}
