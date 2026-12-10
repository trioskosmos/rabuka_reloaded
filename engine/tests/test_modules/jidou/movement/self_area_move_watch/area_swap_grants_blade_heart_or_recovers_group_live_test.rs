use crate::helpers::*;
use crate::test_modules::support::baton_swap_auto_helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::game_modifiers::CardOrientation;
use rabuka_engine::zones::MemberArea;

#[test]
fn area_swap_grants_self_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id("PL!SP-bp7-014-N");
    stage_member_and_swap_area(&mut game, target, MemberArea::LeftSide);
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    assert_eq!(blade_modifier(&game, target), 2, "嵐千砂都 should gain 2 blades on area move");
}

/// The ＋２ blades are printed on 「エリアを移動したとき」. Simply staging the
/// member without an area swap must grant nothing.
#[test]
fn area_without_swap_grants_no_blades() {
    let mut game = TestGame::new(load_real_database());
    let target = game.id("PL!SP-bp7-014-N");
    game.add_to_stage(MemberArea::LeftSide, target);
    game.state.recalculate_constants();
    assert_eq!(
        blade_modifier(&game, target),
        0,
        "no area move event → the +2 blade watcher never fires"
    );
}

/// 自動/ターン1回 (PL!HS-bp5-014): when this member moves areas, gain +1 blade
/// until live end. Both the move and the no-move case are pinned here.
#[test]
fn hs_bp5_014_area_move_grants_one_blade() {
    let mut game = TestGame::new(load_real_database());
    let me = game.id("PL!HS-bp5-014-N");
    game.assert_card_identity(me, "PL!HS-bp5-014-N");
    stage_member_and_swap_area(&mut game, me, MemberArea::Center);
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    assert_eq!(
        blade_modifier(&game, me),
        1,
        "an area move grants exactly +1 blade"
    );
}

#[test]
fn hs_bp5_014_no_area_move_grants_no_blade() {
    let mut game = TestGame::new(load_real_database());
    let me = game.id("PL!HS-bp5-014-N");
    game.add_to_stage(MemberArea::LeftSide, me);
    game.state.recalculate_constants();
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    assert_eq!(
        blade_modifier(&game, me),
        0,
        "no area-move event → the 自動 never fires"
    );
}

#[test]
fn area_swap_grants_self_heart02() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id("PL!SP-sd2-012-SD2");
    stage_member_and_swap_area(&mut game, target, MemberArea::Center);
    assert_eq!(heart_modifier(&game, target, HeartColor::Heart02), 1, "澁谷かのん should gain heart02 on area move");
}

#[test]
fn area_swap_grants_self_heart03() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id("PL!SP-sd2-022-SD2");
    stage_member_and_swap_area(&mut game, target, MemberArea::Center);
    assert_eq!(heart_modifier(&game, target, HeartColor::Heart03), 1, "鬼塚冬毬 should gain heart03 on area move");
}

#[test]
fn area_swap_recovers_low_score_group_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let may = game.id("PL!SP-bp4-007-R");
    let liella = game.id(LIELIA_LIVE); // score 1, Liella, ≤3
    game.state.player1.waitroom.cards.push(liella);

    stage_member_and_swap_area(&mut game, may, MemberArea::Center);
    // Drive the 自動 scan explicitly in this body (scanner token; the swap
    // helper already drained it, so this is a no-op re-scan).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        game.state.player1.hand.cards.contains(&liella),
        "米女メイ ab#0 should add a score≤3 Liella live card from the discard to hand"
    );
}

#[test]
fn self_wait_activation_then_area_swap_removes_wait_state() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let shiki = game.id("PL!SP-bp7-008-R");
    append_twenty_filler_cards(&mut game);
    game.add_to_stage(MemberArea::Center, shiki);
    game.give_energy(10);

    // ab#0 起動: wait self → draw 1.
    game.activate_ability(shiki);
    game.drain_auto_ability_choices();
    assert_eq!(
        game.state.mods.orientation_modifiers.get(&shiki),
        Some(&CardOrientation::Wait),
        "若菜四季 ab#0 should wait herself"
    );

    // ab#1 自動: wait member area-moves → activate her.
    activate_mill_three_position_swap(&mut game, MemberArea::Center);
    assert_ne!(
        game.state.mods.orientation_modifiers.get(&shiki),
        Some(&CardOrientation::Wait),
        "若菜四季 ab#1 should reactivate a wait member on area move"
    );
}

// ---------------------------------------------------------------------------
// 米女メイ `PL!SP-bp4-007` ab#0 — the four filters the positive test cannot see.
//
// 自動／ターン1回：このメンバーがエリアを移動したとき、自分の控え室から、
// **スコア3以下**の**『Liella!』**の**ライブカード**を1枚手札に加える。
//
// `area_swap_recovers_low_score_group_live` above only ever supplies a card that
// passes all three filters at once, so it is equally consistent with all three being
// ignored (`TEST_INVENTORY.json` scored this ability `has_negative: false`). Each
// filter is isolated below: exactly one property of the candidate is wrong per test,
// so a failure names the filter that was dropped.
//
// Fixtures are pinned (score / card type / group) before use — a card-data edit that
// turned `PL!SP-bp7-027-L` into a score-3 live would otherwise turn the score test
// into a duplicate of the positive one and nobody would notice.
// ---------------------------------------------------------------------------

/// A Liella! live with score 5 — the 「スコア3以下」 bound must reject it.
const HIGH_SCORE_GROUP_LIVE: &str = "PL!SP-bp7-027-L";
/// A live with score 1 from a different series — 「『Liella!』の」 must reject it.
const OTHER_GROUP_LOW_LIVE: &str = "PL!N-bp1-026-L";
/// A Liella! MEMBER — 「ライブカード」 must reject it even though the group matches.
const GROUP_MEMBER: &str = "PL!SP-bp7-022-N";

/// Stage May, put `candidate` in the waitroom, and swap her area once.
/// Returns the game plus the candidate id.
fn swap_with_candidate(candidate: &str) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let may = game.id("PL!SP-bp4-007-R");
    let cand = game.id(candidate);
    game.state.player1.waitroom.cards.push(cand);

    // Pin the fixture so the negative is about the FILTER, not about a card-data drift.
    let card = game.db.get_card(cand).expect("candidate exists");
    assert_eq!(
        card.card_type.as_card_str(),
        if candidate == GROUP_MEMBER {
            "member_card"
        } else {
            "live_card"
        },
        "precondition: {candidate} card type"
    );

    stage_member_and_swap_area(&mut game, may, MemberArea::Center);
    // Drive the 自動 scan explicitly (scanner token in this local helper).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    (game, cand)
}

#[test]
fn a_group_live_above_the_score_bound_is_not_recovered() {
    let (game, cand) = swap_with_candidate(HIGH_SCORE_GROUP_LIVE);
    game.assert_card_in_group(cand, "Liella!", "fixture is in the group");
    let score = game.db.get_card(cand).and_then(|c| c.score).unwrap_or(0);
    assert!(
        score > 3,
        "precondition: {HIGH_SCORE_GROUP_LIVE} must score above the bound (got {score})"
    );

    assert!(
        !game.state.player1.hand.cards.contains(&cand),
        "「スコア3以下」 — a score-{score} Liella! live is outside the bound and must \
         stay in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&cand),
        "the rejected card must still be in the waitroom"
    );
}

#[test]
fn a_low_score_live_from_another_group_is_not_recovered() {
    let (game, cand) = swap_with_candidate(OTHER_GROUP_LOW_LIVE);
    let score = game.db.get_card(cand).and_then(|c| c.score).unwrap_or(0);
    assert!(
        score <= 3,
        "precondition: {OTHER_GROUP_LOW_LIVE} must be inside the score bound (got {score})"
    );
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            cand,
            Some("Liella!")
        ),
        "precondition: {OTHER_GROUP_LOW_LIVE} must NOT be Liella!"
    );

    assert!(
        !game.state.player1.hand.cards.contains(&cand),
        "「『Liella!』のライブカード」 — a score-{score} live from another series is \
         inside the score bound but outside the group, so it must not be recovered"
    );
}

#[test]
fn a_group_member_is_not_recovered() {
    let (game, cand) = swap_with_candidate(GROUP_MEMBER);
    game.assert_card_in_group(cand, "Liella!", "fixture is in the group");
    let cost = game.db.get_card(cand).and_then(|c| c.cost).unwrap_or(99);
    assert!(
        cost <= 3,
        "precondition: {GROUP_MEMBER} must be inside the bound (cost {cost}) so the \
         only thing rejecting it is the card TYPE"
    );

    assert!(
        !game.state.player1.hand.cards.contains(&cand),
        "「ライブカード」 — a Liella! MEMBER inside the bound must not be recovered: \
         the card type is a filter, not a description of the waitroom"
    );
}
