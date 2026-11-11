use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

#[test]
fn pl_pr_020_pr_live_total_eight_grants_constant_score_ability() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-PR-020-PR");
    game.add_to_stage(MemberArea::Center, honoka);
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!SP-bp1-027-L"));
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-019-SD"));
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.new_id("PL!-sd1-019-SD"));
    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart00, 20);
    game.state.player1.stage_hearts = Some(BaseHeart { hearts: heart_map });
    fire_trigger(&mut game, honoka, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "score total ≥ 8 → gained 【常時】ライブの合計スコア+1"
    );
}

// ---------------------------------------------------------------------------
// The two things the test above cannot see.
//
// 「自分のライブカード置き場にあるライブカードのスコアの合計が**8以上**の場合」
// and the {{center.png|センター}} gate. The test above sits at CENTER with a total of
// exactly 8 (6+1+1), so it proves the ability fires — and is equally consistent with
// the threshold being `≥7`, with it being per-point, and with the position gate being
// ignored (`TEST_INVENTORY.json` scored this ability `has_negative: false`).
//
// Score-1 lives are used so the totals are arithmetic rather than incidental: N
// copies is a total of N, with no card-data drift possible.
// ---------------------------------------------------------------------------

/// A live with score 1 — N copies give a total of exactly N.
const UNIT_LIVE: &str = "PL!SP-bp1-023-L";

/// Put `honoka` at `area` with `n` score-1 lives in the live card zone and return the
/// constant total-score bonus after firing ライブ開始時.
fn bonus_with(n: usize, area: MemberArea) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-PR-020-PR");

    let unit = game.id(UNIT_LIVE);
    let unit_score = game
        .db
        .get_card(unit)
        .and_then(|c| c.score)
        .expect("the unit live must have a score");
    assert_eq!(
        unit_score, 1,
        "precondition: {UNIT_LIVE} must score exactly 1, or the totals below are wrong"
    );

    game.add_to_stage(area, honoka);
    for _ in 0..n {
        game.state.player1.live_card_zone.cards.push(unit);
    }

    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart00, 20);
    game.state.player1.stage_hearts = Some(BaseHeart { hearts: heart_map });
    fire_trigger(&mut game, honoka, AbilityTrigger::LiveStart, "ライブ開始時");
    game.state.mods.p1_constant_total_score_bonus
}

/// 「8以上」 is a threshold, not a suggestion: 7 is one short and must grant nothing.
#[test]
fn a_total_of_seven_grants_nothing() {
    assert_eq!(
        bonus_with(7, MemberArea::Center),
        0,
        "7 is below the printed 「8以上」 bound, so no constant score bonus is gained"
    );
}

/// The bound itself, stated independently of the 6+1+1 composition above.
#[test]
fn a_total_of_exactly_eight_grants_the_bonus() {
    assert_eq!(
        bonus_with(8, MemberArea::Center),
        1,
        "8 satisfies 「8以上」 — the bound is inclusive"
    );
}

/// The gain is a flat +1, not one point per point of live score.
#[test]
fn a_total_of_nine_still_grants_only_one() {
    assert_eq!(
        bonus_with(9, MemberArea::Center),
        1,
        "「ライブの合計スコアを＋1する」 — a flat +1, not scaled by the total"
    );
}

/// The {{center.png|センター}} gate: the same qualifying board off-centre grants
/// nothing. Without this the position restriction could be dropped silently and the
/// only symptom would be a bonus nobody notices is too large.
#[test]
fn a_qualifying_total_off_centre_grants_nothing() {
    for area in [MemberArea::LeftSide, MemberArea::RightSide] {
        assert_eq!(
            bonus_with(8, area),
            0,
            "{{center.png|センター}} — the ability only works from the centre area, \
             but {area:?} granted the bonus"
        );
    }
}
