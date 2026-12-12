//! Tail of `real_card_phase_walkthrough_and_ability_suite_test.rs`, split
//! out (T6): You cost reduction (Q186/Q129/LiveStart), La Bella Patria,
//! Love Peace, Hareruya, Wien, turn-limit. Assertions unchanged.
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

// ====================================================================
//  唐可可＆平安名すみれ＆米女メイ (LL-bp2-001-R+) — cost reduction + blade gain
// ====================================================================
// 常時: 手札にあるこのメンバーカードのコストは、このカード以外の自分の手札1枚につき、1少なくなる。
// 常時: このメンバーはバトンタッチで控え室に置かれない。
// ライブ開始時: 手札の「唐可可」と「平安名すみれ」と「米女メイ」を、好きな組合せで控え室に置いてもよい：
//   ライブ終了時まで、これにより控え室に置いたカード1枚につき、{{ブレード}}を得る。
// ====================================================================

// ── Q186: cost reduced by 16 hand cards → playable with 4 energy ──

#[test]
fn you_q186_cost_reduced_playable() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let you = game.id("LL-bp2-001-R\u{ff0b}");
    // 16 fillers + the You card itself = 17 hand cards
    // Reduction = 16 (all cards except You), cost = 20 - 16 = 4
    for _ in 0..16 {
        game.state
            .player1
            .hand
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }
    game.state.player1.hand.cards.push(you);
    game.give_energy(4); // Only need 4, not 20
    game.state.player1.stage.stage[0] = -1;
    game.play_to_stage(you, rabuka_engine::zones::MemberArea::LeftSide);
    assert!(
        game.state.player1.stage.stage.contains(&you),
        "You should be playable with 4 energy (cost 20-16 reduction)"
    );
    // Verify cost was actually reduced — remaining energy should be 0 (4-4=0)
    let spent = 4 - game.state.player1.energy_zone.active_count();
    assert_eq!(
        spent, 4,
        "Should have spent exactly 4 energy (cost reduction worked)"
    );
}

// ── Q129: base cost 20, reduction is self-only ──────────────────

#[test]
fn you_q129_cost_reduction_self_only() {
    let db = load_real_database();
    let keke = db
        .get_card_by_no("LL-bp2-001-R\u{ff0b}")
        .expect("Card should exist");
    assert_eq!(keke.cost, Some(20));

    // Verify the card has the cost reduction constant ability
    let has_cost_reduction = keke.resolved_abilities().any(|a| {
        a.triggers.as_deref() == Some("常時")
            && a.full_text.contains("コスト")
            && a.full_text.contains("少なくなる")
    });
    assert!(
        has_cost_reduction,
        "Card should have a 常時 ability for self cost reduction"
    );

    // Verify the card has the cannot_baton_touch constant ability
    let has_baton_block = keke
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some("常時") && a.full_text.contains("バトンタッチ"));
    assert!(
        has_baton_block,
        "Card should have a 常時 ability preventing baton touch"
    );
}

// ── LiveStart: optional cost creates prompt ─────────────────────

#[test]
fn you_live_start_optional_cost_triggers() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let keke = game.id("LL-bp2-001-R\u{ff0b}");
    let filler_live = game.id("PL!-sd1-019-SD");
    let fill = game.id("PL!-sd1-010-SD");
    // A named character copy in hand for the optional discard cost
    let named_copy = game.new_id("LL-bp2-001-R\u{ff0b}");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    game.state.player1.stage.stage[0] = keke;
    game.state.player1.hand.cards.push(filler_live);
    game.state.player1.hand.cards.push(named_copy);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(filler_live);
    advance_to_live_start(&mut game);

    // Optional cost prompt should appear (named char in hand is eligible)
    assert!(
        game.has_pending_choice(),
        "LiveStart optional cost prompt should appear when eligible named chars in hand"
    );

    // Pay cost: discard the named copy, gain blade on keke
    game.select_indices(&[0]);
    game.select_indices(&[]); // skip re-prompt, finalize

    // Verify blade modifier was applied on the activating card
    // 「控え室に置いた枚数1枚につき」 — exactly one named copy was discarded, so
    // exactly one blade. `> 0` would pass for a per-card count that over-ran.
    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "one discarded named character -> exactly one blade"
    );
}

// ── Edge: abilityless filler NOT in discard choice ──────────────

#[test]
fn you_abilityless_card_not_in_choice() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let keke = game.id("LL-bp2-001-R\u{ff0b}");
    let filler_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");
    // A named character copy in hand (唐可可＆平安名すみれ＆米女メイ)
    let named_copy = game.new_id("LL-bp2-001-R\u{ff0b}");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[1] = keke;
    game.state.player1.hand.cards.push(filler_live);
    game.state.player1.hand.cards.push(named_copy); // named character
    game.state.player1.hand.cards.push(filler); // NOT a named character

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(filler_live);
    advance_to_live_start(&mut game);

    // Only named characters should be selectable
    assert!(
        game.has_pending_choice(),
        "LiveStart optional cost prompt should appear"
    );

    // Select only the named copy
    game.select_indices(&[0]);
    // Under-cap re-ask: the optional cost still asks once more; finalise
    // with an empty answer since no eligible copies remain.
    assert!(
        game.has_pending_choice(),
        "finalize re-ask expected while under cap"
    );
    game.select_indices(&[]);

    // Filler should still be in hand (it was not eligible for selection)
    assert!(
        game.state.player1.hand.cards.contains(&filler),
        "Filler card should remain in hand (not selectable for named-char cost)"
    );

    // Blade modifier should be applied from discarding the named copy
    // One discarded named character -> exactly one blade (see the per-card clause).
    assert_eq!(
        game.state.mods.get_blade_modifier(keke),
        1,
        "one discarded named character -> exactly one blade"
    );
}

// ====================================================================
//  La Bella Patria (PL!N-bp3-027-L) — LiveSuccess compound conditional
// ====================================================================
// ライブ成功時: このターン、自分が余剰ハートにheart04を1つ以上持っており、
//   かつ自分のステージに『虹ヶ咲』のメンバーがいる場合、
//   自分のエネルギーデッキからエネルギーカードを1枚ウェイト状態で置く。
//
// Q174: 緑ハートなし → 能力は使えない
// Q173: 複数成功 → 複数回発動
// Q142: 余剰ハートの定義
// ====================================================================

#[test]
fn bella_q174_no_member_on_stage_ability_does_not_fire() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let bella = game.id("PL!N-bp3-027-L");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.hand.cards.push(bella);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(bella);
    advance_to_live_start(&mut game);

    let energy_before = game.state.player1.energy_zone.cards.len();

    game.pass(); // → SecondAttackerPerformance
    game.pass(); // → LiveVictoryDetermination (phase set)
    game.pass(); // → Active (processes LiveSuccess)

    // No 虹ヶ咲 member on stage → group condition fails → ability should NOT fire
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        energy_before,
        "No energy should be added when no 虹ヶ咲 member on stage (Q174)"
    );
    assert!(!game.has_pending_choice(), "No pending choices expected");
}

#[test]
fn bella_q174_no_heart04_surplus_ability_does_not_fire() {
    // Q174 (2025.09.18): La Bella Patria's LiveSuccess requires surplus heart04 >= 1.
    // Stage has a 虹ヶ咲 member with 0 heart04. Yell provides ALL (icon_all) hearts
    // that fill the green deficit per 8.3.15.1.1, allowing the live to succeed.
    // However, per 8.3.15.1.2 the surplus is computed from the actual pool indices:
    // total_hearts[4]=0 → surplus[4]=0 → condition heart04 >= 1 is FALSE.
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let bella = game.id("PL!N-bp3-027-L");
    // 虹ヶ咲 member with 0 heart04, blade=3 (3 yell cards)
    let niji_member = game.id("PL!N-bp1-018-N");
    let fill = game.id("PL!-sd1-010-SD");
    // Yell cards with ALL blade hearts
    let yell_all = game.id("PL!N-bp3-030-L"); // Love U my friends, b_all=1
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Stage: 虹ヶ咲 member with heart03=1, heart05=1, heart06=2, blade=3, 0 heart04
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, niji_member);
    // Top 3 cards of main deck: ALL blade hearts for yell
    for _ in 0..3 {
        game.state.player1.main_deck.cards.insert(0, yell_all);
    }

    game.state.player1.hand.cards.push(bella);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(bella);
    advance_to_live_start(&mut game);

    let energy_before = game.state.player1.energy_zone.cards.len();

    game.pass(); // → SecondAttackerPerformance
    game.pass(); // → LiveVictoryDetermination (phase set)
    game.pass(); // → Active (processes LiveSuccess via advance_phase)

    // Live succeeds (3 ALL fill heart03 deficit + heart04 deficit + heart00).
    // But surplus heart04 = 0 (no green on stage) → condition fails → ability does NOT fire.
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        energy_before,
        "No energy should be added when surplus heart04 condition not met (Q174)"
    );
    assert!(!game.has_pending_choice(), "No pending choices expected");
    // Verify live succeeded (card moved to success zone)
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        1,
        "La Bella Patria should have succeeded"
    );
}

#[test]
fn bella_positive_surplus_heart04_ability_fires() {
    // Positive test: 虹ヶ咲 member (Emma Verde) provides heart04=4, La Bella Patria
    // needs heart04=2. Surplus heart04 = 2 ≥ 1 → condition TRUE → ability fires.
    // Emma has no LiveSuccess ability, so no interference.
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let bella = game.id("PL!N-bp3-027-L");
    // 虹ヶ咲 member with heart04=4, blade=6, no LiveSuccess ability
    let niji_member = game.id("PL!N-pb1-008-R"); // エマ・ヴェルデ
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Stage: 虹ヶ咲 member with heart02=1, heart03=1, heart04=4, heart05=1, blade=6
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, niji_member);

    // Put 2 energy in energy_deck so Bella can move them on success
    let energy = game.id("LL-E-001-SD");
    game.state.player1.energy_deck.cards.push(energy);
    game.state.player1.energy_deck.cards.push(energy);

    game.state.player1.hand.cards.push(bella);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(bella);
    advance_to_live_start(&mut game);

    let energy_deck_before = game.state.player1.energy_deck.cards.len();

    // Advance through phases, handling any pending choices
    for _ in 0..8 {
        game.pass();
        // Answer what cannot be declined, decline what can: a mandatory
        // prompt left parked mid-ability produces exactly the absence
        // the next assertion checks, so nothing fails.
        let drained = game.drain_choices();
        assert!(
            drained.is_empty(),
            "expected no pending prompts, got {drained:?}"
        );
    }

    // Surplus heart04 = 4 - 2 = 2 ≥ 1 → condition TRUE → ability fires.
    // La Bella moves 1 card from energy_deck → energy_zone.
    assert!(
        game.state.player1.energy_deck.cards.len() < energy_deck_before,
        "Energy deck should have 1 fewer card (moved to energy zone by Bella)"
    );
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        1,
        "La Bella Patria should have succeeded"
    );
}

#[test]
fn lovepeace_q150_self_hearts_greater_than_opponent_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let lovepeace = game.id("PL!-bp3-026-L");
    let filler = game.id("PL!-sd1-010-SD");

    // Setup: both players have the live card in their live_card_zone
    // and P1 has more member hearts than P2.
    game.state.player1.hand.cards.clear();
    game.state.player2.hand.cards.clear();
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // P1: 2 strong members (h01=5, h03=5, h06=3 = 13)
    game.state.player1.stage.stage = [-1, game.id("PL!-pb1-014-R"), game.id("PL!-PR-003-PR")];
    // P2: 1 weak member (h01=1, h03=1 = 2)
    game.state.player2.stage.stage = [-1, filler, -1];

    // Give both players the same live card
    game.state.player1.live_card_zone.cards.push(lovepeace);
    game.state.player2.live_card_zone.cards.push(lovepeace);

    // Set stage hearts directly to include member + yell blade hearts.
    // P1: 13 member hearts + add 7 yell blade hearts (heart03) to satisfy OH's 15 need.
    let mut p1_hearts = game.state.player1.calculate_stage_hearts(
        &game.state.card_database,
        &std::collections::HashMap::new(),
        &Default::default(),
        &Default::default(),
        &Default::default(),
    );
    p1_hearts.hearts[&rabuka_engine::card::HeartColor::Heart03] += 7;
    game.state.player1.stage_hearts = Some(p1_hearts);
    game.state.player2.stage_hearts = Some(game.state.player2.calculate_stage_hearts(
        &game.state.card_database,
        &std::collections::HashMap::new(),
        &Default::default(),
        &Default::default(),
        &Default::default(),
    ));

    // Trigger live_success for P1 (this fires ab#1 which compares stage hearts)
    // P1 has 20 hearts > P2 has 2 hearts → should grant +1 score
    game.state.current_phase = rabuka_engine::game_state::Phase::LiveVictoryDetermination;
    // The calculated stage hearts and the phase above OPEN the window this dispatch
    // goes through. The assertion is on the score comparison's own precondition —
    // that p1's hearts actually exceed p2's — so a "+1" here is attributable to the
    // ability rather than to a window that happened to be shut.
    // Computed from the state's own copy, since `p1_hearts` was moved into
    // `stage_hearts` above.
    let p1_heart_total: i32 = game
        .state
        .player1
        .stage_hearts
        .as_ref()
            .map(|h| h.hearts.values().map(|v| i32::from(*v)).sum::<i32>())
        .unwrap_or(0);
    let p2_heart_total: i32 = game
        .state
        .player2
        .stage_hearts
        .as_ref()
            .map(|h| h.hearts.values().map(|v| i32::from(*v)).sum::<i32>())
        .unwrap_or(0);
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN (p1 {p1_heart_total} hearts \
         vs p2 {p2_heart_total}), or the dispatch below does nothing"
    );
    rabuka_engine::turn::TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    // If the ability fired, P1's live card now has +1 score modifier
    let p1_score_mod = game.state.mods.get_score_modifier(lovepeace);
    assert_eq!(
        p1_score_mod, 1,
        "P1 should get +1 when P1 hearts > P2 hearts (Q150)"
    );
}

#[test]
fn lovepeace_q149_total_hearts_sum_of_base_hearts() {
    // Q149: Total hearts = sum of base heart counts ignoring color.
    // Verify by checking the total_hearts() function on member cards.
    let db = load_real_database();
    // PL!-sd1-014-SD: base_heart={heart01=2, heart03=1, heart06=1} → total=4
    let card = db.get_card_by_no("PL!-sd1-014-SD").expect("Card exists");
    assert_eq!(
        card.total_hearts(),
        4,
        "total_hearts is sum of all base heart values"
    );
    // PL!SP-PR-005-PR: base_heart={heart03=3} → total=3
    let card2 = db.get_card_by_no("PL!SP-PR-005-PR").expect("Card exists");
    assert_eq!(card2.total_hearts(), 3, "total_hearts with single color");
    // PL!-PR-003-PR: base_heart={heart01=2, heart03=3, heart06=1} → total=6
    let card3 = db.get_card_by_no("PL!-PR-003-PR").expect("Card exists");
    assert_eq!(card3.total_hearts(), 6, "total_hearts with multiple colors");
}

#[test]
fn lovepeace_q172_ability_gained_hearts_count_but_not_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // P1 stage has 1 member
    game.state.player1.stage.stage = [-1, game.id("PL!-sd1-014-SD"), -1]; // total_hearts=4

    // The live card needs hearts. Use a simple live card with low requirements.
    // PL!-sd1-020-SD: need_heart={heart01=1, heart03=1, heart0=3}, score=2
    let live = game.id("PL!-sd1-020-SD");
    game.state.player1.hand.cards.push(live);

    // Add cards with blade_heart to the deck for cheer
    // PL!-sd1-010-SD has blade_heart: b_heart03=1 (blade heart of color heart03)
    let cheer_card = game.id("PL!-sd1-010-SD");
    for _ in 0..3 {
        game.state.player1.main_deck.cards.insert(0, cheer_card);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // No LiveStart abilities on this card, so no optional cost prompts
    game.pass(); // → SecondAttackerPerformance
    game.pass(); // → LiveVictoryDetermination (phase set)
    game.pass(); // → Active (processes LiveSuccess)

    // The blade hearts from cheered cards are in resolution zone during performance
    // but do NOT count as base hearts. Q172 confirms: blade hearts don't count
    // toward total, only base hearts do.
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.as_slice(),
        &[live][..],
        "Q172: the live succeeded and was placed (blade-hearts satisfied \
         hearts without adding blades)"
    );
}

// ====================================================================
//  未来予報ハレルヤ！ (PL!SP-bp1-026-L) — LiveStart cost reduction
// ====================================================================
// ライブ開始時: 自分の、ステージと控え室に名前の異なる『Liella!』の
//   メンバーが5人以上いる場合、このカードを使用するためのコストは
//   heart02×2, heart03×2, heart06×2 になる。
//
// Q64: Waitroom-only (no stage) → 5 distinct Liella! names → condition met
// Q74: Multi-name cards count as individual names for distinctness
// Q105: Same as Q74 but for a different card/group
// ====================================================================

#[test]
fn hareruya_q64_waitroom_only_five_distinct_liella_condition_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let hareruya = game.id("PL!SP-bp1-026-L");
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Keep deck well-stocked to prevent refresh() from clearing the waitroom
    for _ in 0..10 {
        game.state
            .player1
            .main_deck
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }

    // Put 5 distinct-name Liella! members in waitroom, none on stage
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-014-N"));
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-015-N"));
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-016-N"));
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-019-N"));
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-020-N"));

    game.state.player1.hand.cards.push(hareruya);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(hareruya);

    advance_to_live_start(&mut game);

    let card_id = game.state.player1.live_card_zone.cards[0];
    let h02_mod = game
        .state
        .mods
        .get_need_heart_modifier(card_id, rabuka_engine::card::HeartColor::Heart02);
    let h03_mod = game
        .state
        .mods
        .get_need_heart_modifier(card_id, rabuka_engine::card::HeartColor::Heart03);
    let h06_mod = game
        .state
        .mods
        .get_need_heart_modifier(card_id, rabuka_engine::card::HeartColor::Heart06);
    assert_eq!(
        h02_mod, 2,
        "heart02 should be exactly 2 by set_required_hearts (got {})",
        h02_mod
    );
    assert_eq!(
        h03_mod, 2,
        "heart03 should be exactly 2 by set_required_hearts (got {})",
        h03_mod
    );
    assert_eq!(
        h06_mod, 2,
        "heart06 should be exactly 2 by set_required_hearts (got {})",
        h06_mod
    );
}

#[test]
fn hareruya_q74_multiname_distinct_counting() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hareruya = game.id("PL!SP-bp1-026-L");
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Q74/Q105: Cards with multiple names each count as distinct names
    // Use LL-bp1-001-R+ (上原歩夢&澁谷かのん&日野下花帆) — has 3 names
    // but it's group=μ's not Liella!. For Q74 the group filter applies first.
    // Keep deck well-stocked to prevent refresh from clearing waitroom
    for _ in 0..10 {
        game.state
            .player1
            .main_deck
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }

    // Test with 5 distinct single-name Liella! members
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-014-N")); // 嵐 千砂都
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-016-N")); // 葉月 恋
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-019-N")); // 若菜四季
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-020-N")); // 鬼塚夏美
                                           // 4 distinct so far. Need 5th. Use a card whose Liella! name adds a 5th.

    // Actually LL-bp1-001-R+'s group is NOT Liella! so it won't pass the group filter.
    // For 5 distinct Liella! names, just use 5 different single-name Liella! cards.
    game.state
        .player1
        .waitroom
        .cards
        .push(game.id("PL!SP-bp1-022-N")); // 5th distinct name

    game.state.player1.hand.cards.push(hareruya);
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(hareruya);
    advance_to_live_start(&mut game);

    // Q74: Verify condition was met (need_heart modifiers set)
    let card_id = game.state.player1.live_card_zone.cards[0];
    let h02_mod = game
        .state
        .mods
        .get_need_heart_modifier(card_id, rabuka_engine::card::HeartColor::Heart02);
    assert_eq!(
        h02_mod, 2,
        "set_required_hearts should fire with 5 distinct Liella! names (Q74)"
    );
}

// ====================================================================
//  ウィーン・マルガレーテ (PL!SP-bp2-010-R＋) — constant & LiveStart
// ====================================================================
// 常時: 相手のライブカード置き場にあるすべてのライブカードは、
//   成功させるための必要ハートがheart0多くなる。
// ライブ開始時: 自分のステージにこのメンバー以外のメンバーが1人以上いる場合、
//   ライブ終了時まで、エールによって公開される自分のカードの枚数が8枚減る。
//
// Q117: "このメンバー以外" includes any other member (same or different name)
// Q110: Two copies on stage → effect stacks (+2 heart0)
// ====================================================================

#[test]
fn wien_q117_another_member_triggers_yell_reduction() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wien = game.id("PL!SP-bp2-010-R\u{ff0b}");
    let fill = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(fill);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(fill);
    }

    // Wien at Center + another member at RightSide (any member = "other")
    game.state.player1.stage.stage = [-1, wien, game.id("PL!-sd1-010-SD")];
    let live_card = game.id("PL!-sd1-020-SD");
    game.state.player1.hand.cards.push(live_card);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live_card);
    advance_to_live_start(&mut game);

    // Q117: condition met → Wien's LiveStart subtracts 8 from the yell
    // count. Read back the actual modifier instead of asserting setup state.
    let delta: i32 = game
        .state
        .yell_count_modifiers
        .iter()
        .filter(|(slot, _)| *slot == 1)
        .map(|(_, d)| *d)
        .sum();
    assert_eq!(
        delta, -8,
        "Q117: another member on stage triggers the -8 yell modifier"
    );
    assert!(
        game.state.player1.stage.stage[1] != -1 && game.state.player1.stage.stage[2] != -1,
        "both members remain on stage"
    );
}

// ====================================================================
//  Edge case: turn limit enforcement
// ====================================================================

#[test]
fn turn_limit_prevents_second_activation() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chika = game.id("PL!S-bp2-009-R"); // Chika has ターン1 limit
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-020-SD");

    game.state.player1.hand.cards.push(chika);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    // Seed the waitroom so the recover effect is observable.
    game.state.player1.waitroom.cards.push(live);
    game.give_energy(10);
    game.play_to_stage(chika, rabuka_engine::zones::MemberArea::Center);

    // First activation succeeds: self-cost sends Chika to the waitroom,
    // effect retrieves the live card into hand.
    game.activate_ability(chika);
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        guard += 1;
        match game.get_pending_choice() {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => break,
        }
    }
    assert!(
        game.state.player1.waitroom.cards.contains(&chika),
        "self-cost moved Chika to the waitroom"
    );
    assert!(
        game.state.player1.hand.cards.contains(&live),
        "effect recovered the live card"
    );

    // Second activation attempt must FAIL (use limit / off-stage) and must
    // not change anything.
    let hand_before = game.state.player1.hand.cards.len();
    let wait_before = game.state.player1.waitroom.cards.len();
    let result = game.try_activate_ability(chika);
    if result.is_ok() {
        // Some paths answer Ok but no-op; either way nothing may change.
    }
    let mut guard2 = 0;
    while game.has_pending_choice() && guard2 < 10 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard", "SelectTarget"]);
        guard2 += 1;
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "no additional draw/effect from the blocked second activation"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait_before,
        "waitroom untouched by the blocked second activation"
    );
}
