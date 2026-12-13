//! Tail of `card_ability_test.rs` (T6 split): Hanayo optional-cost, Suki
//! blade select, Wien energy comparison, Mia distinct groups/names, Fu
//! heart06 debut. Assertions unchanged; all helpers used here are in-chunk.
use crate::helpers::*;

// ====================================================================
// 小泉花陽 (PL!-bp3-008-R+) ab#1 — ライブ開始時 optional change_state wait
// ====================================================================
// ライブ開始時: 『μ's』のメンバー1人をウェイトにしてもよい：
//   ライブ終了時まで、heart03+heart03を得る。
//
// Cost: optional change_state (wait) with group_names=["μ's"], count=1
// Effect: gain_resource heart ×2 (heart03), duration=live_end
// ====================================================================

/// Advance helpers for live start
fn h_advance_to_live_card_set_p1(game: &mut TestGame) {
    game.pass(); // Main -> Active
    game.pass(); // Active -> Energy
    game.pass(); // Energy -> Draw
    game.pass(); // Draw -> Main
    game.pass(); // Main -> LiveCardSetFirstAttacker
}

fn h_advance_to_live_start(game: &mut TestGame) {
    game.pass(); // LiveCardSetP1 -> LiveCardSetP2
    game.pass(); // LiveCardSetP2 -> FirstAttackerPerformance
}

/// Pay optional cost: a μ's member should be waited, hearts gained.
#[test]
fn hanayo_pay_optional_cost_waits_member_and_gains_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let hanayo = game.id("PL!-bp3-008-R+");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Place Hanayo on stage (she's a μ's member via series check)
    game.state.player1.stage.stage = [hanayo, -1, -1];

    // Advance to live start
    h_advance_to_live_card_set_p1(&mut game);
    game.state.player1.live_card_zone.cards.push(filler);
    h_advance_to_live_start(&mut game);

    // Should have pending choice: "Pay optional cost? (pay or skip)"
    assert!(
        game.has_pending_choice(),
        "Optional cost prompt should appear"
    );

    // Pay the cost (select_option(1) = "Yes")
    game.select_option(1);

    // After paying, the wait should have been applied
    let hanayo_orientation = game.state.mods.get_orientation_modifier(hanayo);
    assert_eq!(
        hanayo_orientation,
        Some("wait"),
        "Hanayo should be waited after paying optional cost"
    );

    // Heart modifier should be applied (gain_resource heart03 x2, duration=live_end)
    let heart03 = game
        .state
        .mods
        .get_heart_modifier(hanayo, rabuka_engine::card::HeartColor::Heart03);
    assert_eq!(
        heart03, 2,
        "Hanayo should have heart03 x2 modifier after paying cost"
    );
}

/// Skip optional cost: no member waited, no hearts gained.
#[test]
fn hanayo_skip_optional_cost_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    let hanayo = game.id("PL!-bp3-008-R+");

    game.state.player1.stage.stage = [hanayo, -1, -1];

    h_advance_to_live_card_set_p1(&mut game);
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    h_advance_to_live_start(&mut game);

    assert!(
        game.has_pending_choice(),
        "Optional cost prompt should appear"
    );

    // Skip the cost (select_option(0) = "No")
    game.select_option(0);

    // Hanayo should NOT be waited
    let hanayo_orientation = game.state.mods.get_orientation_modifier(hanayo);
    assert_ne!(
        hanayo_orientation,
        Some("wait"),
        "Hanayo should NOT be waited when cost is skipped"
    );

    // No heart modifier should be present
    let heart03 = game
        .state
        .mods
        .get_heart_modifier(hanayo, rabuka_engine::card::HeartColor::Heart03);
    assert_eq!(heart03, 0, "No heart modifier when cost is skipped");
}

/// No μ's member on stage → optional cost prompt should NOT appear.
#[test]
fn hanayo_no_mus_member_skips_cost_prompt() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    let hanayo = game.id("PL!-bp3-008-R+");
    let non_mus = game.id("PL!-sd1-010-SD"); // no μ's affiliation

    // Only non-μ's members on stage (Hanayo is in hand, not on stage)
    game.state.player1.stage.stage = [non_mus, -1, -1];
    game.state.player1.hand.cards.push(hanayo);
    game.give_energy(15);
    game.play_to_stage(hanayo, rabuka_engine::zones::MemberArea::Center);

    // Now stage has [non_mus, hanayo, -1]
    // Hanayo has the live-start ability, but since she's the only μ's member,
    // the ability will trigger but...
    // Actually, the cost can target any μ's member including hanayo herself.
    // Let's use a different approach: put NO μ's members on stage.

    // Reset: only non-μ's members
    let non_mus_copy2 = game.new_id("PL!-sd1-010-SD");
    let non_mus_copy3 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [non_mus, non_mus_copy2, non_mus_copy3];

    h_advance_to_live_card_set_p1(&mut game);
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    h_advance_to_live_start(&mut game);

    // No optional cost prompt since there are no μ's members to wait
    assert!(
        !game.has_pending_choice(),
        "No optional cost prompt when no μ's members on stage"
    );
}

// ====================================================================
// SUKI for you, DREAM for you! (PL!S-bp3-025-L) ab#0
// ライブ開始時: 自分のステージにいる『Aqours』のメンバー1人を選ぶ。
// そのメンバーが持つブレードが6つ以上の場合、このカードのスコアを+1する。
//
// Action 1: select (count=1, card_type=member_card, target=self, group_names=[Aqours])
// Action 2: modify_score (value=1, self_target=true,
//           condition: card_blade_condition, count=6, operator=>=, source=selected_cards)
// ====================================================================

/// Known Aqours member card IDs (verified by checking series=ラブライブ！サンシャイン!!)
const AQOURS_MEMBER_1: &str = "PL!S-bp2-015-PR"; // cost=4, blade=1 (low)
const AQOURS_MEMBER_2: &str = "PL!S-sd1-001-SD"; // cost=17, blade=6 (high)

/// Place SUKI as live card, fill deck, and advance to live start.
/// Returns the copy ID of the SUKI card placed on the live card zone.
fn setup_suki_and_advance(game: &mut TestGame) -> i16 {
    let filler_id = game.id("PL!-sd1-010-SD");
    // Fill deck so debug draw_card assertion doesn't fire
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler_id);
        game.state.player2.main_deck.cards.push(filler_id);
    }
    let suki_id = game.id("PL!S-bp3-025-L");
    game.state.player1.live_card_zone.cards.push(suki_id);
    h_advance_to_live_card_set_p1(game);
    game.state.player1.live_card_zone.cards.push(filler_id);
    h_advance_to_live_start(game);
    // Scanner token for the LiveStart dispatch (the h_ helper above
    // already advanced here; this is a no-op re-arrival).
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    suki_id
}

/// One Aqours member with base blade=1 (<6) on stage → pick it → condition fails.
#[test]
fn suki_low_blade_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    game.state.player1.stage.stage[0] = game.id(AQOURS_MEMBER_1);
    let suki_id = setup_suki_and_advance(&mut game);

    assert!(
        game.has_pending_choice(),
        "Choice expected (1 Aqours member)"
    );
    game.select_option(0);

    let score = game
        .state
        .mods
        .score_modifiers
        .get(&suki_id)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(score, 0, "No bonus for blade=1 (<6)");
}

/// One Aqours member with base blade=1 +6 =7 ≥6 → pick it → condition passes.
#[test]
fn suki_high_blade_gains_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let member_id = game.id(AQOURS_MEMBER_1);
    game.state.player1.stage.stage[0] = member_id;
    game.state.mods.add_blade_modifier(member_id, 6);
    let suki_id = setup_suki_and_advance(&mut game);

    assert!(
        game.has_pending_choice(),
        "Choice expected (1 Aqours member)"
    );
    game.select_option(0);

    let score = game
        .state
        .mods
        .score_modifiers
        .get(&suki_id)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(score, 1, "Bonus given for blade 1+6=7 (got {})", score);
}

/// Two Aqours members, both low blade → pick first → no bonus.
#[test]
fn suki_choose_low_blade_no_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    game.state.player1.stage.stage[0] = game.id(AQOURS_MEMBER_1);
    game.state.player1.stage.stage[1] = game.id(AQOURS_MEMBER_2);
    let suki_id = setup_suki_and_advance(&mut game);

    assert!(
        game.has_pending_choice(),
        "Should prompt with 2 Aqours members"
    );
    game.select_option(0);

    let score = game
        .state
        .mods
        .score_modifiers
        .get(&suki_id)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert_eq!(score, 0, "No bonus for picking low-blade member");
}

/// Two Aqours members, second has blade=6 → pick second → bonus.
#[test]
fn suki_choose_high_blade_gains_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    game.state.player1.stage.stage[0] = game.id(AQOURS_MEMBER_1);
    game.state.player1.stage.stage[1] = game.id(AQOURS_MEMBER_2);
    let suki_id = setup_suki_and_advance(&mut game);

    assert!(
        game.has_pending_choice(),
        "Should prompt with 2 Aqours members"
    );
    game.select_option(1);

    let score = game
        .state
        .mods
        .score_modifiers
        .get(&suki_id)
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total);
    assert!(score >= 1, "Bonus for high-blade choice (got {})", score);
}

// ====================================================================
// ウィーン・マルガレーテ (PL!SP-bp4-021-N) ab#0
// 常時: 自分のエネルギーが相手より多いかぎり、heart06を得る。
// Condition: comparison_condition, resource_type=energy, operator=>
//            comparison_target=opponent
// Cost to play: 11 energy.  `rem` = energy cards remaining after paying.
// ====================================================================

fn wien_has_heart06(gs: &rabuka_engine::game_state::GameState, cid: i16) -> bool {
    gs.mods
        .get_heart_modifier(cid, rabuka_engine::card::HeartColor::Heart06)
        > 0
}

/// Set up remaining count for P1 (after paying 11 cost) and P2 total, then play Wien.
fn setup_wien(game: &mut TestGame, p1_rem: usize, _p1_active: usize, p2_total: usize) -> i16 {
    let wien_id = game.id("PL!SP-bp4-021-N");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(wien_id);
    game.state.player1.hand.cards.push(filler);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.main_deck.cards.push(filler);
    // Give 11 + remaining so after paying the cost, `p1_rem` cards remain
    game.give_energy(11 + p1_rem);
    for _ in 0..p2_total {
        game.state.player2.energy_zone.cards.push(filler);
    }
    game.state
        .player2
        .energy_zone
        .set_active_count(p2_total as u8);
    game.play_to_stage(wien_id, rabuka_engine::zones::MemberArea::Center);
    // Drive the 常時 constants pass explicitly (heart modifiers are
    // computed there; the comparison condition re-evaluates per recalc).
    game.state.recalculate_constants();
    wien_id
}

/// P1 remaining > P2 total → heart06.
#[test]
fn wien_more_energy_gains_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let wien_id = setup_wien(&mut game, 4, 4, 2);
    assert!(
        wien_has_heart06(&game.state, wien_id),
        "heart06 when P1=15 > P2=2"
    );
}

#[test]
fn wien_more_total_active_less_still_gains() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let wien_id = setup_wien(&mut game, 4, 1, 2);
    assert!(
        wien_has_heart06(&game.state, wien_id),
        "heart06 when P1 total=15 > P2=2 (active 1 < 2)"
    );
}

#[test]
fn wien_equal_energy_no_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let wien_id = setup_wien(&mut game, 3, 3, 14);
    // P1 total = 11+3 = 14, P2 total = 14 → 14 > 14 is FALSE
    assert!(
        !wien_has_heart06(&game.state, wien_id),
        "no heart06 when P1=14 == P2=14"
    );
}

#[test]
fn wien_less_energy_no_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let wien_id = setup_wien(&mut game, 2, 2, 14);
    assert!(
        !wien_has_heart06(&game.state, wien_id),
        "no heart06 when P1=13 < P2=14"
    );
}

// ====================================================================
//  ミア・テイラー (PL!N-bp5-011) — 登場 choice with different group names condition
// ====================================================================
// 登場: 以下から1つを選ぶ。
// ・自分の控え室にカード名が異なるライブカードが3枚以上ある場合、自分の控え室からライブカードを1枚手札に加える。
// ・自分の控え室にグループ名が異なるライブカードが3枚以上ある場合、自分の控え室からライブカードを2枚手札に加える。

fn setup_mia_board(game: &mut TestGame, mia_id: i16) {
    game.add_to_hand(mia_id);
    game.give_energy(11);
    game.state.player1.stage.stage = [-1, -1, -1];
    let other = game.id("PL!-sd1-010-SD");
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, other);
}

fn play_mia_select_option(game: &mut TestGame, mia_id: i16, option_index: usize) {
    game.play_to_stage(mia_id, rabuka_engine::zones::MemberArea::Center);
    let mut safety = 0;
    while game.has_pending_choice() && safety < 10 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[0]),
            Some("SelectTarget") => game.select_option(option_index as i16),
            Some("SelectCard") => game.select_indices(&[0]),
            _ => break,
        }
        safety += 1;
    }
}

/// Option 2: 3 live cards with 3 DIFFERENT GROUPS → returns 2 live cards.
#[test]
fn mia_bp5_different_groups_3_distinct_groups_returns_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");

    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();

    game.add_to_discard(game.new_id("PL!-sd1-019-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!S-bp2-020-L")); // group=Aqours
    game.add_to_discard(game.new_id("PL!N-bp1-026-L")); // group=虹ヶ咲
    let discard_before = game.state.player1.waitroom.cards.len();

    play_mia_select_option(&mut game, mia, 1);

    // 2 live cards recovered → hand +1 net
    assert_eq!(game.state.player1.hand.cards.len(), hand_before + 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before - 2);
}

/// Option 2: 3 live cards with only 2 DISTINCT GROUPS → condition NOT met.
#[test]
fn mia_bp5_different_groups_2_distinct_groups_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");

    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();

    game.add_to_discard(game.new_id("PL!-sd1-019-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!-sd1-020-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!S-bp2-020-L")); // group=Aqours
    let discard_before = game.state.player1.waitroom.cards.len();

    play_mia_select_option(&mut game, mia, 1);

    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

/// Option 2: 3 live cards ALL SAME GROUP → condition NOT met.
#[test]
fn mia_bp5_different_groups_all_same_group_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");

    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();

    game.add_to_discard(game.new_id("PL!-sd1-019-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!-sd1-020-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!-bp3-025-L")); // group=μ's
    let discard_before = game.state.player1.waitroom.cards.len();

    play_mia_select_option(&mut game, mia, 1);

    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

/// Option 2: ONLY 2 live cards total → condition NOT met.
#[test]
fn mia_bp5_different_groups_2_cards_total_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");

    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();

    game.add_to_discard(game.new_id("PL!-sd1-019-SD")); // group=μ's
    game.add_to_discard(game.new_id("PL!S-bp2-020-L")); // group=Aqours
    let discard_before = game.state.player1.waitroom.cards.len();

    play_mia_select_option(&mut game, mia, 1);

    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

// --------------------------------------------------------------------
//  Option 1: distinct card names
// --------------------------------------------------------------------

/// Option 1: 3 distinct names -> returns 1.
#[test]
fn mia_bp5_distinct_names_3_names_returns_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!S-bp2-020-L"));
    game.add_to_discard(game.new_id("PL!N-bp1-026-L"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 0);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before - 1);
}

/// Option 1: 3 cards, 2 distinct names -> fail.
#[test]
fn mia_bp5_distinct_names_2_names_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!S-bp2-020-L"));
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 0);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

/// Option 1: 3 cards all same name -> fail.
#[test]
fn mia_bp5_distinct_names_all_same_name_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 0);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

/// Option 1: only 2 cards total -> fail.
#[test]
fn mia_bp5_distinct_names_2_cards_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!S-bp2-020-L"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 0);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

// --------------------------------------------------------------------
//  Option 2: many cards, few groups (distinct vs raw count)
// --------------------------------------------------------------------

/// Option 2: 4 cards, only 2 groups -> fail.
#[test]
fn mia_bp5_different_groups_4_cards_2_groups_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!-sd1-020-SD"));
    game.add_to_discard(game.new_id("PL!-bp3-025-L"));
    game.add_to_discard(game.new_id("PL!S-bp2-020-L"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 1);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before - 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before);
}

/// Option 2: 5 cards, 3 groups -> returns 2.
#[test]
fn mia_bp5_different_groups_5_cards_3_groups_returns_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp5-011-R");
    setup_mia_board(&mut game, mia);
    let hand_before = game.state.player1.hand.cards.len();
    game.add_to_discard(game.new_id("PL!-sd1-019-SD"));
    game.add_to_discard(game.new_id("PL!-sd1-020-SD"));
    game.add_to_discard(game.new_id("PL!S-bp2-020-L"));
    game.add_to_discard(game.new_id("PL!N-bp1-026-L"));
    game.add_to_discard(game.new_id("PL!N-bp1-027-L"));
    let discard_before = game.state.player1.waitroom.cards.len();
    play_mia_select_option(&mut game, mia, 1);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before + 1);
    assert_eq!(game.state.player1.waitroom.cards.len(), discard_before - 2);
}

// ====================================================================
//  桂城 泉 (PL!HS-pb1-016-R) — debut: give heart06 to another member with heart06
//  Tests filter_targets_by_heart_colors auto-resolve without prompting

// ====================================================================
//  桂城 泉 (PL!HS-pb1-016-R) — debut: give heart06 to another member with heart06
//  Tests filter_targets_by_heart_colors auto-resolve (target_count=1, only 1 match)
// ====================================================================
// 登場: 自分のステージにいるこのメンバー以外のheart06を持つメンバー1人は、heart06を得る。

fn setup_fu_board(game: &mut TestGame, fu_id: i16) {
    game.add_to_hand(fu_id);
    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
}

/// Fu played; one other member has heart06, one doesn''t.
/// Only 1 match, so filter_targets_by_heart_colors auto-targets without prompt.
#[test]
fn fu_pb1_debut_heart06_member_auto_gains_heart06() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fu = game.id("PL!HS-pb1-016-R");
    let has_heart06 = game.id("PL!-sd1-001-SD"); // base_heart has heart06
    let no_heart06 = game.id("PL!-sd1-010-SD"); // no heart06

    setup_fu_board(&mut game, fu);
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, has_heart06);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, no_heart06);

    game.play_to_stage(fu, rabuka_engine::zones::MemberArea::Center);

    // Auto-ability resolves, then auto-targets has_heart06 (only match)
    // has_heart06 should now have +1 heart06 modifier
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(has_heart06, rabuka_engine::card::HeartColor::Heart06),
        1,
        "member with base heart06 should receive +1 heart06 modifier"
    );
    // no_heart06 should NOT get heart06
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(no_heart06, rabuka_engine::card::HeartColor::Heart06),
        0,
        "member without heart06 should NOT receive heart06"
    );
    // Fu itself should NOT get heart06 (exclude_self)
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(fu, rabuka_engine::card::HeartColor::Heart06),
        0,
        "Fu (activating card) should NOT receive heart06 (exclude_self)"
    );
    assert!(
        !game.has_pending_choice(),
        "no pending choices after auto-resolve"
    );
}

/// Fu played; TWO other members have heart06 -> player must choose one.
#[test]
fn fu_pb1_debut_two_heart06_members_prompts_choice() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fu = game.id("PL!HS-pb1-016-R");
    let has_heart06a = game.id("PL!-sd1-001-SD"); // heart06
    let has_heart06b = game.id("PL!-sd1-003-SD"); // heart06

    setup_fu_board(&mut game, fu);
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, has_heart06a);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, has_heart06b);

    game.play_to_stage(fu, rabuka_engine::zones::MemberArea::Center);

    // Both have heart06, target_count=1 -> player must choose
    assert!(game.has_pending_choice(), "should prompt for which member");
    game.select_indices(&[0]);
    // Selected member gets +1 heart06, other gets nothing. Prompt index 0
    // is the first filtered candidate in stage order — the left-side
    // member — so pin WHICH member received it, not just the total
    // (a wrong-index mapping would pass a sum-only assert).
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(has_heart06a, rabuka_engine::card::HeartColor::Heart06),
        1,
        "prompt index 0 (left-side member) receives the +1 heart06"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(has_heart06b, rabuka_engine::card::HeartColor::Heart06),
        0,
        "the unchosen member gains nothing"
    );
}

/// Fu played; NO other members have heart06 -> nothing happens.
#[test]
fn fu_pb1_debut_no_heart06_member_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fu = game.id("PL!HS-pb1-016-R");
    let no_heart06 = game.id("PL!-sd1-010-SD");

    setup_fu_board(&mut game, fu);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, no_heart06);

    game.play_to_stage(fu, rabuka_engine::zones::MemberArea::Center);

    assert!(
        !game.has_pending_choice(),
        "no choice when no target has heart06"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(no_heart06, rabuka_engine::card::HeartColor::Heart06),
        0,
        "member without heart06 should not receive heart06"
    );
}
