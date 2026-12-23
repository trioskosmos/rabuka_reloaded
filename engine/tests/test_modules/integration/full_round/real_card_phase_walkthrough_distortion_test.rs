//! Distortion (PL!SP-pb1-023-L) + Ayumu/Kanon/Koko block split out of
//! `real_card_phase_walkthrough_and_ability_suite_test.rs` (T6). Assertions
//! unchanged; advance/assert helpers duplicated from that file's head.
use crate::helpers::*;

/// Advance from Main (turn 1) to LiveCardSetFirstAttacker.
/// This requires 5 passes: Main→P2Act→P2Ene→P2Drw→P2Main→LiveP1
fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn assert_energy(game: &TestGame, active: u8, total: usize) {
    assert_eq!(game.state.player1.energy_zone.active_count(), active);
    assert_eq!(game.state.player1.energy_zone.cards.len(), total);
}

// ====================================================================
//  ディストーション (PL!SP-pb1-023-L) — sequential conditional ability
// ====================================================================
// ライブ開始時:
//   自分のステージに名前の異なる『CatChu!』のメンバーが2人以上いる場合
//     → エネルギーを6枚までアクティブにする。
//   その後:
//     自分のエネルギーがすべてアクティブ状態の場合
//       → このカードのスコアを＋１する。
//
// Q97: CatChu!不足でも全エネルギーがアクティブならスコア＋１
// Q96: スコア＋１は永続、あとでエネルギーをウェイトにしても戻らない
// ====================================================================

#[test]
fn distortion_q97_all_active_no_catchu_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Give energy, ALL active — no wait energy
    game.give_energy(3);

    // NO CatChu! members on stage — condition for energy refresh NOT met

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    // Q97: CatChu!不足でもエネルギーが全アクティブなら＋１される
    assert!(!game.has_pending_choice(), "No pending choices expected");

    let live_card = game.state.player1.live_card_zone.cards[0];
    let score_mod = game.state.mods.get_score_modifier(live_card);
    assert_eq!(
        score_mod, 1,
        "Q97: score should be +1 when all energy active"
    );
}

#[test]
fn distortion_q96_score_permanent_after_energy_used() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let energy_id = game.id("LL-E-001-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Give energy, ALL active
    game.give_energy(3);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score should be +1 initially (Q96 precondition)"
    );

    // Q96: Later making energy non-all-active doesn't undo score +1
    game.state.player1.energy_zone.cards.push(energy_id);
    // active_energy_count stays at 3, cards.len() = 4, so not all active anymore
    assert!(
        (game.state.player1.energy_zone.active_count() as usize)
            < game.state.player1.energy_zone.cards.len(),
        "Energy should not be all-active anymore"
    );

    // Score modifier should still be +1
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score +1 is permanent even after energy becomes non-all-active (Q96)"
    );
}

#[test]
fn distortion_basic_energy_refresh_with_catchu() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let catchu_a = game.id("PL!SP-sd1-001-SD"); // かのん
    let catchu_b = game.id("PL!SP-sd1-004-SD"); // 可可（可可）
    let energy_id = game.id("LL-E-001-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // Two CatChu! members on stage with DIFFERENT names (condition met)
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;

    // Give 3 active + 4 wait energy (= 7 total, 4 wait)
    game.give_energy(3);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_eq!(game.state.player1.energy_zone.cards.len(), 7);
    assert_eq!(game.state.player1.energy_zone.active_count(), 3);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "3 active, 4 wait — not all active"
    );

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);

    // CatChu condition met → energy refresh should fire (up to 6, but only 4 wait)
    assert!(!game.has_pending_choice(), "No pending choices expected");

    // 4 wait cards should now be active
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        7,
        "All 7 energy should be active after refresh of 4 wait cards"
    );

    // Now all energy active → score +1 should fire
    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score should be +1 when all energy becomes active"
    );
}

#[test]
fn distortion_no_refresh_when_no_wait_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");

    // Card in hand
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);

    // CatChu! members on stage
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;

    // All energy already active (no wait)
    game.give_energy(6);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);

    // CatChu condition met, but no wait energy → nothing to refresh
    // All energy already active → score +1 should fire
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice(), "No pending choices expected");

    let live_card_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_card_id),
        1,
        "Score +1 even with no wait energy (all already active)"
    );
}

// ── Max cap: 8 wait → only 6 refreshed → 2 remain → no +1 ──────────

#[test]
fn distortion_max_cap_8_wait_refresh_6_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..8 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 8);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        6,
        "Only 6 of 8 wait cards should be refreshed (capped by max)"
    );
    assert_eq!(game.state.player1.energy_zone.cards.len(), 8);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        0,
        "Not all active -> no +1"
    );
}

// ── Exact max boundary: 6 wait → all refreshed → all active → +1 ────

#[test]
fn distortion_exact_max_boundary_6_wait_all_refreshed() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..6 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 6);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_energy(&game, 6, 6);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1
    );
}

// ── Same-name CatChu! → distinct condition NOT met → no refresh ─────

#[test]
fn distortion_same_name_catchu_condition_not_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let same_name = game.id("PL!SP-sd1-001-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = same_name;
    game.state.player1.stage.stage[2] = same_name;
    game.give_energy(3);
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 3, 7);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    assert_energy(&game, 3, 7);
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        0
    );
}

// ── Q103: 7 wait, two Distortions → only one gets +1 ──────────────

#[test]
fn distortion_q103_two_triggers_only_one_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion1 = game.id("PL!SP-pb1-023-L");
    let distortion2 = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion1);
    game.state.player1.hand.cards.push(distortion2);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..7 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 7);
    game.set_live_card(distortion1);
    game.set_live_card(distortion2);
    advance_to_live_start(&mut game);
    game.drain_auto_ability_choices();
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.energy_zone.active_count(), 7);
    let total_score: i16 = game
        .state
        .player1
        .live_card_zone
        .cards
        .iter()
        .map(|&cid| game.state.mods.get_score_modifier(cid))
        .sum();
    // Q103: only the second trigger sees all energy active → +1 on that card
    assert_eq!(
        total_score, 1,
        "Q103: only the second trigger's card gets +1"
    );
}

// ── 2 same-name + 1 different-name CatChu! → condition met ──────────

#[test]
fn distortion_two_same_one_diff_catchu_condition_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_same_a = game.id("PL!SP-sd1-001-SD");
    let catchu_same_b = game.id("PL!SP-sd1-001-SD");
    let catchu_diff = game.id("PL!SP-sd1-004-SD");
    let energy_id = game.id("LL-E-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    // 2 same-name (kanon) + 1 different-name (keke)
    game.state.player1.stage.stage[0] = catchu_same_a;
    game.state.player1.stage.stage[1] = catchu_same_b;
    game.state.player1.stage.stage[2] = catchu_diff;
    advance_to_live_card_set_p1(&mut game);
    for _ in 0..4 {
        game.state.player1.energy_zone.cards.push(energy_id);
    }
    assert_energy(&game, 0, 4);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    // 2 distinct CatChu! names → condition met → 4 wait activated
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "All 4 wait energy activated — distinct condition met (Kanon + Keke)"
    );
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1,
        "All active → score +1"
    );
}

// ── Same-name CatChu! only + all-active energy → only +1 (Q97 path) ───

#[test]
fn distortion_same_name_catchu_all_active_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let distortion = game.id("PL!SP-pb1-023-L");
    let filler = game.id("PL!-sd1-010-SD");
    let catchu_a = game.id("PL!SP-sd1-001-SD");
    let catchu_b = game.id("PL!SP-sd1-001-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(distortion);
    game.state.player1.hand.cards.push(filler);
    // Same-name CatChu! on stage (both Kanon)
    game.state.player1.stage.stage[0] = catchu_a;
    game.state.player1.stage.stage[2] = catchu_b;
    // All energy already active (no wait)
    game.give_energy(4);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(distortion);
    advance_to_live_start(&mut game);
    assert!(!game.has_pending_choice());
    // Distinct condition fails (only 1 unique name) → no energy activation
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "No wait energy added — distinct condition not met"
    );
    // But all energy active → score +1 (Q97 logic)
    assert_eq!(
        game.state
            .mods
            .get_score_modifier(game.state.player1.live_card_zone.cards[0]),
        1,
        "All active → score +1 even with same-name CatChu!"
    );
}

// ====================================================================
//  上原歩夢＆澁谷かのん＆日野下花帆 (LL-bp1-001-R+) — gain_ability
// ====================================================================
// 登場: 自分の控え室からメンバーカードを1枚手札に加える。
// ライブ開始時: 手札の「上原歩夢」と「澁谷かのん」と「日野下花帆」を、
//   好きな組み合わせで合計3枚まで、控え室に置いてもよい：
//   ライブ終了時まで、「常時ライブの合計スコアを＋３する。」を得る。
// ====================================================================

#[test]
fn ayumu_kanon_koko_debut_recover_from_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ayumu = game.id("LL-bp1-001-R\u{ff0b}");
    let member = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-013-SD");

    // Member card in discard
    game.state.player1.waitroom.cards.push(member);
    game.state.player1.hand.cards.push(ayumu);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(20);

    assert_eq!(game.state.player1.hand.cards.len(), 2);
    assert_eq!(game.state.player1.waitroom.cards.len(), 1);

    // Play the card to stage → debut ability triggers (auto: recover 1 member from discard)
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(ayumu, rabuka_engine::zones::MemberArea::Center);

    // Debut auto-triggers: single recovery candidate auto-resolves.
    assert!(
        !game.has_pending_choice(),
        "single-candidate recovery must not prompt"
    );

    // Verify the member card was recovered from discard to hand
    assert!(
        game.state.player1.hand.cards.contains(&member),
        "Member should be recovered from discard to hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member),
        "Member should no longer be in discard"
    );
}

// ── Q62: "&" in name means it has all individual names ──────────────

#[test]
fn ayumu_q62_and_name_has_individual_names() {
    let db = load_real_database();
    let ayumu = db
        .get_card_by_no("LL-bp1-001-R\u{ff0b}")
        .expect("Card should exist");
    let names: Vec<&str> = ayumu.name.split('&').collect();
    assert!(ayumu.name.contains('&'), "Name must contain '&' separator");
    assert_eq!(names.len(), 3, "Name should split into exactly 3 parts");
    assert_eq!(names[0], "上原歩夢", "First name should be 上原歩夢");
    assert_eq!(names[1], "澁谷かのん", "Second name should be 澁谷かのん");
    assert_eq!(names[2], "日野下花帆", "Third name should be 日野下花帆");

    // Verify the card has the expected abilities (debut recover + live_start gain_ability)
    let has_debut = ayumu
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some("登場"));
    let has_live_start = ayumu
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some("ライブ開始時"));
    assert!(has_debut, "Card should have a 登場 ability");
    assert!(has_live_start, "Card should have a ライブ開始時 ability");

    // Verify the live_start ability targets all 3 named characters specifically
    let live_start = ayumu
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("LiveStart ability exists");
    assert!(live_start.full_text.contains("上原歩夢"));
    assert!(live_start.full_text.contains("澁谷かのん"));
    assert!(live_start.full_text.contains("日野下花帆"));
}

// ── Live test: Ayumu on stage, LiveStart trigger fires ─────────────

#[test]
fn ayumu_live_start_triggers() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let ayumu = game.id("LL-bp1-001-R\u{ff0b}");
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Ayumu on stage, a copy of herself in hand as eligible named character
    game.state.player1.stage.stage[1] = ayumu;
    let ayumu_copy = game.new_id("LL-bp1-001-R\u{ff0b}");
    game.state.player1.hand.cards.push(ayumu_copy);

    // Live card to advance to LiveStart
    let filler_live = game.id("PL!-sd1-019-SD");
    game.state.player1.hand.cards.push(filler_live);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(filler_live);
    advance_to_live_start(&mut game);

    // The ability has an optional cost: discard named cards from hand to gain +3 score.
    // Since ayumu_copy contains the names 上原歩夢/澁谷かのん/日野下花帆, it should be eligible.
    assert!(
        game.has_pending_choice(),
        "LiveStart optional cost should prompt for named character discard"
    );

    // Pay the cost: discard the named copy (handling sequential prompts).
    // Take the first OFFERED action: the any-number cost re-prompts with the
    // remaining matching cards and finally with a "skip to finish" action, so
    // a blind [0] is not always legal (and used to be force-fed).
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        game.select_generated(0);
    }

    // Verify gain_ability effect: Ayumu should have gained the score +3 constant ability
    assert!(
        game.state.gained_abilities.contains_key(&ayumu),
        "Ayumu should have a gained ability from LiveStart effect"
    );
    let gained = &game.state.gained_abilities[&ayumu];
    assert!(
        gained
            .iter()
            .any(|t| t.contains("+3") || t.contains("＋３") || t.contains("スコア")),
        "Gained ability should be the score +3 constant (got: {:?})",
        gained
    );
}
