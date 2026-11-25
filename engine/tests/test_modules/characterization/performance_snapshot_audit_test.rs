/// Audit tests for performance snapshot correctness.
/// Uses only abilityless cards to minimize variables.
/// DUMPS all snapshot values so we can verify them against rules.txt.
use crate::helpers::*;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn setup_game(game: &mut TestGame, p1_stage: [i16; 3], filler: i16) {
    game.state.player1.main_deck.cards.clear();
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();
    game.state.player1.success_live_card_zone.cards.clear();
    game.state.player1.energy_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    game.state.player2.hand.cards.clear();
    game.state.player2.waitroom.cards.clear();
    game.state.player2.success_live_card_zone.cards.clear();
    game.state.player2.energy_deck.cards.clear();

    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage = p1_stage;
    game.state.player2.stage.stage = [-1, filler, -1];
}

fn run_to_end(game: &mut TestGame, live_cards: &[i16]) {
    advance_to_live_card_set_p1(game);
    for &lc in live_cards {
        game.set_live_card(lc);
    }
    game.pass(); // LiveCardSetFirstAttacker -> LiveCardSetSecondAttacker
    game.pass(); // LiveCardSetSecondAttacker -> FirstAttackerPerformance

    // Loop until we return to Active phase, resolving any choices created by LiveStart/yell/LiveSuccess.
    // The ONLY legal prompt in these abilityless-card flows is START:DASH!!'s
    // optional looked_at arrange (SelectCard, empty = legal skip); anything
    // else must fail loudly instead of being blindly skipped.
    for _ in 0..20 {
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && !game.has_pending_choice()
        {
            break;
        }
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            Some(other) => panic!(
                "unexpected prompt during run_to_end (expected SelectCard arrange or none), got {:?}",
                other
            ),
            None => {}
        }
        if !game.has_pending_choice() {
            game.pass();
        }
    }
}

/// run_to_end variant for stages carrying conditional
/// abilities: two live_start abilities on one stage queue
/// simultaneously, which raises the SelectAutoAbility
/// order prompt on top of START:DASH!!'s looked_at
/// arrange. Both are answered with an empty selection
/// (default order / decline).
///
/// Returns the performer's hand size measured right
/// after the live cards are set, so a caller can prove
/// a live_start draw fired (final hand = returned + 1;
/// the two normal-phase Draw steps already happened
/// during advance_to_live_card_set_p1).
fn run_to_end_abilities(game: &mut TestGame, live_cards: &[i16]) -> usize {
    advance_to_live_card_set_p1(game);
    for &lc in live_cards {
        game.set_live_card(lc);
    }
    let hand_after_set = game.state.player1.hand.cards.len();
    game.pass(); // LiveCardSetFirstAttacker -> LiveCardSetSecondAttacker
    game.pass(); // LiveCardSetSecondAttacker -> FirstAttackerPerformance

    for _ in 0..20 {
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && !game.has_pending_choice()
        {
            break;
        }
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectIndices") => game.select_indices(&[]),
            Some(other) => panic!(
                "unexpected prompt during run_to_end_abilities (expected SelectCard/SelectAutoAbility or none), got {:?}",
                other
            ),
            None => {}
        }
        if !game.has_pending_choice() {
            game.pass();
        }
    }
    hand_after_set
}

fn dump_perf(game: &mut TestGame, label: &str) {
    eprintln!("\n===== {} =====", label);
    for snap in &game.state.performance_snapshots {
        if snap.player_id != "p1" {
            continue;
        }
        eprintln!("  total_hearts={:?}", snap.total_hearts);
        eprintln!(
            "  total_score={} success={}",
            snap.total_score, snap.success
        );
        eprintln!(
            "  note_icons={} yell_count={}",
            snap.note_icons, snap.yell_count
        );
        eprintln!("  surplus_hearts={:?}", snap.surplus_hearts);
        eprintln!(
            "  base_score_total={} card_bonus_total={}",
            snap.base_score_total, snap.card_bonus_total
        );
        for (i, l) in snap.lives.iter().enumerate() {
            let req_total: u8 = l.required.iter().sum();
            let filled_total: u8 = l.filled.iter().sum();
            eprintln!(
                "  live[{}]: passed={} score={} base_score={} req_total={} filled_total={}",
                i, l.passed, l.score, l.base_score, req_total, filled_total
            );
            eprintln!("    required={:?}", l.required);
            eprintln!("    filled={:?}", l.filled);
            eprintln!("    spare={:?}", l.spare);
        }
        for (i, a) in snap.breakdown.allocations.iter().enumerate() {
            eprintln!(
                "  alloc[{}]: target={} color={} amt={} phase={:?}",
                i, a.target_idx, a.color, a.amount, a.phase
            );
        }
    }
    eprintln!("===== END {} =====\n", label);
}

// ──────────────────────────────────────────────────────────────────
// TEST 1: Sufficient hearts → card PASS
//
// Live: PL!-sd1-019-SD (START:DASH!!) — score=1, needs h01=1 h03=1 h06=1
// Members: PL!-sd1-001-SD (穂乃果) — bh={h01=1,h03=2,h06=1} blade=3
// Filler: PL!-sd1-010-SD — bh={h01=1,h03=1} bs={b_h03=1} blade=1
//
// Stage base: h01=1, h03=2, h06=1
// Blades: 3 → 3 yell cards × b_h03=1 → h03+=3
// Total: h01=1, h03=5, h06=1 = 7
// Need: h01=1, h03=1, h06=1 = 3 → PASS
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_sufficient_hearts_passes() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, member, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "sufficient_hearts");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();
    let lc = &perf.lives[0];

    assert!(lc.passed, "Card should PASS: 7 hearts >= 3 needed");
    assert!(perf.total_score > 0, "score > 0 on pass");
    assert!(perf.success, "success on pass");
    eprintln!(
        "VERIFY: base_score_total={} card_bonus_total={}",
        perf.base_score_total, perf.card_bonus_total
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 2: Two live cards, second fails → Rule 8.3.16
//
// Live A: PL!N-sd1-025-SD — needs h0=4 (any 4 hearts)
// Live B: same
// Member: PL!-sd1-001-SD — bh={h01=1,h03=2,h06=1} blade=3
// Filler: PL!-sd1-010-SD — bs={b_h03=1}
//
// Total: h01=1, h03=5, h06=1 = 7
// Live A gets h03=4 → PASS, leaves h01=1,h03=1,h06=1=3
// Live B needs h0=4, only 3 left → FAIL
// Rule 8.3.16: when ANY fails, success=false
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_two_cards_second_fails() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_a = game.id("PL!N-sd1-025-SD");
    let live_b = game.new_id("PL!N-sd1-025-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, member, -1], filler);
    game.state.player1.hand.cards.push(live_a);
    game.state.player1.hand.cards.push(live_b);

    run_to_end(&mut game, &[live_a, live_b]);
    dump_perf(&mut game, "two_cards");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();

    eprintln!(
        "VERIFY: live[0] passed={} live[1] passed={}",
        perf.lives[0].passed, perf.lives[1].passed
    );
    assert!(
        !perf.lives[1].passed,
        "Second card should FAIL: only 3 hearts left, needs 4"
    );
    assert!(!perf.success, "success=false when any card fails");
}

// ──────────────────────────────────────────────────────────────────
// TEST 3: Allocations match filled array
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_allocations_match_filled() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!N-sd1-025-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, member, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "alloc_match");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();

    let mut alloc_filled = [0u8; 8];
    for a in &perf.breakdown.allocations {
        if a.target_idx == 0 {
            alloc_filled[a.color as usize] += a.amount;
        }
    }
    let lc = &perf.lives[0];
    eprintln!(
        "VERIFY: alloc_filled={:?} snapshot_filled={:?}",
        alloc_filled, lc.filled
    );
    assert_eq!(
        alloc_filled, lc.filled,
        "filled from allocations must match snapshot filled"
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 4: Additive requirement modifier stacks on top of base
//
// Live: PL!-sd1-019-SD — base: h01=1, h03=1, h06=1
// Modifier: heart03 += 2 (additive, no set)
// Effective: h01=1, h03=3, h06=1 = 5 needed
//
// Member: PL!-sd1-001-SD — bh={h01=1, h03=2, h06=1} blade=3
// Filler: PL!-sd1-010-SD — bs={b_h03=1}
// Total: h01=1, h03=5, h06=1
//
// With modifier: h03 requirement = 3, only 5 total but h01=1, h03=5, h06=1.
// h03 covers 3 of h03_req → PASS.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_additive_modifier_stacks_on_base() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, member, -1], filler);
    game.state.player1.hand.cards.push(live);

    // Additive +2 to h03 requirement
    {
        use rabuka_engine::card::HeartColor;
        use rabuka_engine::core::game_modifiers::ModifierEntry;
        game.state
            .mods
            .need_heart_modifiers
            .entry(live)
            .or_default()
            .insert(
                HeartColor::Heart03,
                ModifierEntry {
                    set: 0,
                    additive: 2,
                },
            );
    }

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "additive_modifier");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();
    let lc = &perf.lives[0];

    // Base h03=1 + additive 2 = 3 required for h03
    // Other colors unchanged from base: h01=1, h06=1
    eprintln!(
        "VERIFY: required={:?} filled={:?} passed={}",
        lc.required, lc.filled, lc.passed
    );
    assert_eq!(
        lc.required[3], 3,
        "h03 required should be base(1) + additive(2) = 3"
    );
    assert_eq!(lc.required[1], 1, "h01 required unchanged from base");
    assert_eq!(lc.required[6], 1, "h06 required unchanged from base");
    // h03 provided = 5, so h03_req(3) is satisfied → PASS
    assert!(
        lc.passed,
        "Card should PASS: h03 filled(5) >= h03_req(3) and others met"
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 5: Additive modifier making total requirement too high → FAIL
//
// Live: PL!-sd1-019-SD — base: h01=1, h03=1, h06=1
// Modifier: heart01 += 5 (additive)
// Effective: h01=6 — impossible with stage providing only 1 h01
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_additive_modifier_can_cause_failure() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, member, -1], filler);
    game.state.player1.hand.cards.push(live);

    // Additive +5 to h01 requirement — makes it impossible to satisfy
    {
        use rabuka_engine::card::HeartColor;
        use rabuka_engine::core::game_modifiers::ModifierEntry;
        game.state
            .mods
            .need_heart_modifiers
            .entry(live)
            .or_default()
            .insert(
                HeartColor::Heart01,
                ModifierEntry {
                    set: 0,
                    additive: 5,
                },
            );
    }

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "additive_causes_fail");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();
    let lc = &perf.lives[0];

    eprintln!(
        "VERIFY: required={:?} filled={:?} passed={}",
        lc.required, lc.filled, lc.passed
    );
    assert_eq!(
        lc.required[1], 6,
        "h01 required should be base(1) + additive(5) = 6"
    );
    assert_eq!(lc.required[3], 1, "h03 required unchanged");
    assert_eq!(lc.required[6], 1, "h06 required unchanged");
    assert!(
        !lc.passed,
        "Card should FAIL: h01 required=6, only 1 available"
    );
    assert!(!perf.success, "success=false when card fails");
}

// ──────────────────────────────────────────────────────────────────
// TEST 6: set=0 modifier zeroes a color requirement → card easier to pass
//
// Live: PL!-sd1-019-SD — base: h01=1, h03=1, h06=1
// Modifier: heart06 set=0 → requirement for h06 becomes 0 (no longer needed)
// Stage: only h01=1, h03=2 (no h06)
//
// Without modifier: would fail (missing h06).
// With set=0: h06 required = 0, so h01+h03 is enough → PASS.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_set_zero_removes_requirement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD"); // needs h01=1, h03=1, h06=1
    let filler = game.id("PL!-sd1-010-SD"); // bh={h01=1, h03=1}

    // Stage has filler providing h01=1, h03=1 but NO h06
    setup_game(&mut game, [-1, filler, -1], filler);
    game.state.player1.hand.cards.push(live);

    // set h06 requirement to 0 — h06 no longer needed
    {
        use rabuka_engine::card::HeartColor;
        use rabuka_engine::core::game_modifiers::ModifierEntry;
        game.state
            .mods
            .need_heart_modifiers
            .entry(live)
            .or_default()
            .insert(
                HeartColor::Heart06,
                ModifierEntry {
                    set: 0,
                    additive: -1,
                },
            );
    }

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "set_zero_removes_req");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();
    let lc = &perf.lives[0];

    eprintln!(
        "VERIFY: required={:?} filled={:?} passed={}",
        lc.required, lc.filled, lc.passed
    );
    // h01 and h03 still required, h06 reduced to 0
    assert_eq!(lc.required[1], 1, "h01 still required");
    assert_eq!(lc.required[3], 1, "h03 still required");
    assert_eq!(
        lc.required[6], 0,
        "h06 requirement should be 0 after additive -1"
    );
    assert!(lc.passed, "Card should PASS with h06 requirement removed");
    assert!(perf.success, "success=true when all requirements met");
}

// ──────────────────────────────────────────────────────────────────
// TEST 7: Invalid live-zone card (a MEMBER) yields no live performance
//
// Every ライブ card in the DB has need_heart, so "live card without
// requirements" is untestable fiction. What IS real: check_timing removes a
// non-live card from the live zone before performance (rules 8.3.x invalid
// live card), so it must produce NO lives entry, no success-zone placement,
// and zero score. The old version of this test asserted nothing — its
// `if let Some(lc)` never ran because lives was always empty.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_member_as_live_card_is_invalid_no_live_entry() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let member_as_live = game.id("PL!-sd1-001-SD"); // 穂乃果, a MEMBER
    let filler = game.id("PL!-sd1-010-SD");

    // Zero stage — no hearts at all
    setup_game(&mut game, [-1, -1, -1], filler);
    game.state.player1.hand.cards.push(member_as_live);

    run_to_end(&mut game, &[member_as_live]);
    dump_perf(&mut game, "member_as_live_invalid");

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .unwrap();

    eprintln!(
        "VERIFY: lives={:?}",
        perf.lives.iter().map(|l| l.passed).collect::<Vec<_>>()
    );
    assert!(
        perf.lives.is_empty(),
        "a member removed as an invalid live card must not produce a lives entry"
    );
    assert!(
        !perf.success,
        "no valid live performed -> no success"
    );
    assert_eq!(perf.total_score, 0, "no valid live -> zero score");
}

// ──────────────────────────────────────────────────────────────────
// TEST 8: Both players fail live → neither wins, neither gets success zone card
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_both_players_fail_no_winner() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD"); // needs h01=1, h03=1, h06=1
    let live2 = game.new_id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Both players have no stage cards → both fail
    game.state.player1.main_deck.cards.clear();
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();
    game.state.player1.success_live_card_zone.cards.clear();
    game.state.player1.energy_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    game.state.player2.hand.cards.clear();
    game.state.player2.waitroom.cards.clear();
    game.state.player2.success_live_card_zone.cards.clear();
    game.state.player2.energy_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player2.stage.stage = [-1, -1, -1];

    game.state.player1.hand.cards.push(live);
    game.state.player2.hand.cards.push(live2);

    // Advance to live card set
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker);
    game.state.player2.hand.cards.push(live2);
    game.set_live_card(live2);

    // Run to Active — same strict prompt contract as run_to_end: only the
    // START:DASH!! looked_at arrange may appear.
    for _ in 0..20 {
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && !game.has_pending_choice()
        {
            break;
        }
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            Some(other) => panic!(
                "unexpected prompt running to Active (expected SelectCard arrange or none), got {:?}",
                other
            ),
            None => {}
        }
        if !game.has_pending_choice() {
            game.pass();
        }
    }

    eprintln!(
        "VERIFY: p1_success_zone={} p2_success_zone={}",
        game.state.player1.success_live_card_zone.cards.len(),
        game.state.player2.success_live_card_zone.cards.len()
    );

    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        0,
        "P1 failed live should NOT get a success zone card"
    );
    assert_eq!(
        game.state.player2.success_live_card_zone.cards.len(),
        0,
        "P2 failed live should NOT get a success zone card"
    );

    let p1_snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("P1 must have a performance snapshot");
    let p2_snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p2")
        .expect("P2 must have a performance snapshot");
    assert!(!p1_snap.success, "P1 success should be false");
    assert!(!p2_snap.success, "P2 success should be false");
}

// ──────────────────────────────────────────────────────────────────
// TEST 9: THE CORE REGRESSION — zero stage, live card with requirements → FAIL
//
// This is the exact bug: "even with no cards on stage every live card passes."
// Live: PL!-sd1-019-SD — needs h01=1, h03=1, h06=1
// Stage: [-1, -1, -1] — zero hearts
//
// Expected: passed=false, success=false, card in waitroom, NOT success zone.
//
// Dumps every relevant field so any future regression is immediately visible.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_zero_stage_live_card_must_fail() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD"); // needs h01=1, h03=1, h06=1
    let filler = game.id("PL!-sd1-010-SD");

    // P1 has zero stage cards — NO hearts whatsoever
    setup_game(&mut game, [-1, -1, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end(&mut game, &[live]);
    dump_perf(&mut game, "zero_stage_must_fail");

    // Dump card locations
    eprintln!(
        "VERIFY card locations: waitroom={} success_zone={}",
        game.state.player1.waitroom.cards.contains(&live),
        game.state
            .player1
            .success_live_card_zone
            .cards
            .contains(&live),
    );
    eprintln!(
        "VERIFY live_card_zone after: {:?}",
        game.state.player1.live_card_zone.cards
    );

    // Card must NOT be in success zone
    assert!(
        !game
            .state
            .player1
            .success_live_card_zone
            .cards
            .contains(&live),
        "FAIL: card landed in success zone despite zero stage hearts"
    );

    // Card must be in waitroom
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "FAIL: card not found in waitroom after failing requirements"
    );

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("P1 must have a snapshot");

    eprintln!(
        "VERIFY snapshot: success={} total_score={} lives_len={}",
        perf.success,
        perf.total_score,
        perf.lives.len()
    );

    // Snapshot must reflect failure
    assert!(
        !perf.success,
        "FAIL: snapshot.success=true with zero stage hearts"
    );
    assert_eq!(
        perf.total_score, 0,
        "FAIL: total_score > 0 on a failed live"
    );

    // If lives is populated, every entry must show passed=false and required > 0
    for (i, lc) in perf.lives.iter().enumerate() {
        let req_total: u8 = lc.required.iter().sum();
        let filled_total: u8 = lc.filled.iter().sum();
        eprintln!(
            "VERIFY live[{}]: passed={} required={:?} (total={}) filled={:?} (total={})",
            i, lc.passed, lc.required, req_total, lc.filled, filled_total
        );
        assert!(!lc.passed, "FAIL: live[{}] passed=true with zero hearts", i);
        assert!(
            req_total > 0,
            "FAIL: live[{}] required_total=0 — requirements not loaded from card",
            i
        );
        assert_eq!(
            filled_total, 0,
            "FAIL: live[{}] filled_total={} with zero stage hearts",
            i, filled_total
        );
    }
}

// ──────────────────────────────────────────────────────────────────
// TEST 10: P1 passes, P2 fails → P1 wins success zone card, P2 waitroom
//
// P1: member on stage providing all needed hearts → PASS
// P2: empty stage → FAIL
// Expected: P1 gets success zone card, P2 gets waitroom
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_p1_passes_p2_fails_p1_wins() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let live2 = game.new_id("PL!-sd1-019-SD");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // P1 has member → provides h01, h03, h06 → PASS
    // P2 has empty stage → FAIL
    game.state.player1.main_deck.cards.clear();
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();
    game.state.player1.success_live_card_zone.cards.clear();
    game.state.player1.energy_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    game.state.player2.hand.cards.clear();
    game.state.player2.waitroom.cards.clear();
    game.state.player2.success_live_card_zone.cards.clear();
    game.state.player2.energy_deck.cards.clear();

    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, member, -1];
    game.state.player2.stage.stage = [-1, -1, -1]; // zero stage for P2

    game.state.player1.hand.cards.push(live);
    game.state.player2.hand.cards.push(live2);

    // Advance to live card set
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);

    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker);
    game.state.player2.hand.cards.push(live2);
    game.set_live_card(live2);

    // Run to Active — same strict prompt contract as run_to_end: only the
    // START:DASH!! looked_at arrange may appear.
    for _ in 0..20 {
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && !game.has_pending_choice()
        {
            break;
        }
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            Some(other) => panic!(
                "unexpected prompt running to Active (expected SelectCard arrange or none), got {:?}",
                other
            ),
            None => {}
        }
        if !game.has_pending_choice() {
            game.pass();
        }
    }

    eprintln!(
        "VERIFY: p1_success={} p2_success={}",
        game.state.player1.success_live_card_zone.cards.len(),
        game.state.player2.success_live_card_zone.cards.len()
    );
    eprintln!(
        "VERIFY: p1_waitroom_has_live={} p2_waitroom_has_live2={}",
        game.state.player1.waitroom.cards.contains(&live),
        game.state.player2.waitroom.cards.contains(&live2)
    );

    let p1 = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1");
    let p2 = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p2");
    if let Some(s) = p1 {
        eprintln!(
            "VERIFY P1 snap: success={} total_score={}",
            s.success, s.total_score
        );
        for (i, l) in s.lives.iter().enumerate() {
            eprintln!(
                "  live[{}]: passed={} required={:?} filled={:?}",
                i, l.passed, l.required, l.filled
            );
        }
    }
    if let Some(s) = p2 {
        eprintln!(
            "VERIFY P2 snap: success={} total_score={}",
            s.success, s.total_score
        );
        for (i, l) in s.lives.iter().enumerate() {
            eprintln!(
                "  live[{}]: passed={} required={:?} filled={:?}",
                i, l.passed, l.required, l.filled
            );
        }
    }

    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        1,
        "FAIL: P1 (passed requirements) should have card in success zone"
    );
    assert_eq!(
        game.state.player2.success_live_card_zone.cards.len(),
        0,
        "FAIL: P2 (failed requirements) should NOT have card in success zone"
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&live2),
        "FAIL: P2 failed live card should be in waitroom"
    );
}

/// Full performance review dump: lives, member
/// contributions, yell cards, triggered abilities
/// (with condition verdicts), and the score/requirement
/// breakdown — everything the review menu renders.
fn dump_perf_review(perf: &rabuka_engine::types::PerformanceSnapshot) {
    eprintln!(
        "===== performance review: turn={} player={} success={} score={} (base={} bonus={}) note_icons={} yell_count={}",
        perf.turn,
        perf.player_id,
        perf.success,
        perf.total_score,
        perf.base_score_total,
        perf.card_bonus_total,
        perf.note_icons,
        perf.yell_count
    );
    for (i, l) in perf.lives.iter().enumerate() {
        let req: u8 = l.required.iter().sum();
        let filled: u8 = l.filled.iter().sum();
        eprintln!(
            "  live[{}] {} passed={} score={} (base={}) required={} filled={}",
            i, l.card_no, l.passed, l.score, l.base_score, req, filled
        );
        for adj in &l.adjustments {
            eprintln!("    adjustment: {:?}", adj);
        }
    }
    for mc in &perf.member_contributions {
        eprintln!(
            "  member {} base_hearts={:?} bonus_hearts={:?} base_blades={} bonus_blades={}",
            mc.source_id, mc.base_hearts, mc.bonus_hearts, mc.base_blades, mc.bonus_blades
        );
        for b in mc.ability_heart_bonuses.iter().chain(mc.ability_blade_bonuses.iter()) {
            eprintln!(
                "    ability bonus: amount={} color={:?} source={} text={}",
                b.amount, b.color, b.source, b.ability_text
            );
        }
    }
    for yc in &perf.yell_cards {
        eprintln!(
            "  yell {} blade_hearts={:?} note_icons={} draw_icons={}",
            yc.card_no, yc.blade_hearts, yc.note_icons, yc.draw_icons
        );
    }
    for ta in &perf.triggered_abilities {
        let verdict = match (ta.condition_passed, ta.applied) {
            (Some(true), true) => "OK  applied",
            (Some(true), false) => "OK* condition met, no heart/blade effect",
            (Some(false), _) => "NG  condition failed",
            (None, _) => "--  no condition",
        };
        eprintln!(
            "  ability {} [{}] cond={:?} eff={}",
            ta.card_name, verdict, ta.condition_text, ta.effect_text
        );
    }
    for s in &perf.breakdown.scores {
        eprintln!("  score line: {} = {}", s.source, s.value);
    }
    for t in &perf.breakdown.transforms {
        eprintln!("  transform: {} {} ({})", t.source, t.value, t.desc);
    }
    for r in &perf.breakdown.requirements {
        eprintln!("  requirement: {} {} ({})", r.source, r.value, r.desc);
    }
    eprintln!("===== end review =====");
}

// ──────────────────────────────────────────────────────────────────
// TEST 13: Performance view dump
//
// A live that PASSES so live_success abilities fire on
// top of live_start: 高坂穂乃果 PL!-bp6-001-P carries a
// CENTER-ONLY conditional live_start (µ's card in the
// live zone → blades) and a conditional live_success
// (draw + waitroom); 星空凛 PL!-sd1-001-SD supplies
// the hearts the live card needs. Dumps the full review
// so every ability timing and contribution is visible.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_perf_review_dump() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let honoka = game.id("PL!-bp6-001-P");
    let rikko = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // 穂乃果's live_start is center-only, so she must
    // occupy the center slot (index 1).
    setup_game(&mut game, [rikko, honoka, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end_abilities(&mut game, &[live]);

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("p1 must have a performance snapshot");
    dump_perf_review(perf);

    eprintln!(
        "VERIFY raw considered log ({}): {:?}",
        game.state.considered_abilities.len(),
        game.state
            .considered_abilities
            .iter()
            .map(|c| (c.source_card_id, c.condition_passed))
            .collect::<Vec<_>>()
    );
    eprintln!(
        "VERIFY raw applications ({}): {:?}",
        game.state.ability_applications.len(),
        game.state
            .ability_applications
            .iter()
            .map(|a| (a.source_card_id, a.effect_type.as_str()))
            .collect::<Vec<_>>()
    );
    eprintln!(
        "VERIFY stage={:?} live_zone={:?}",
        game.state.player1.stage.stage,
        game.state.player1.live_card_zone.cards
    );

    assert!(perf.success, "the live should pass");
    assert!(
        perf.lives.iter().all(|l| l.passed),
        "every live card should pass"
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 11: Performance review shows considered abilities
//
// The review menu must surface every ability that reached its
// condition gate during the performance window — both the ones
// that applied and the ones considered but skipped (failed
// condition) — each with its condition text and verdict.
//
// Stage: 黒澤ダイヤ PL!S-bp6-004-P (live_start, needs 2+ cards
// in the live card zone → FAILS with one live card set) and
// 高坂穂乃果 PL!-bp6-001-P (live_start, µ's card in the live
// card zone → PASSES, grants a blade to every µ's member).
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_perf_review_shows_considered_abilities() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let honoka = game.id("PL!-bp6-001-P");
    let dia = game.id("PL!S-bp6-004-P");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [dia, honoka, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end_abilities(&mut game, &[live]);

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("p1 must have a performance snapshot");

    // Applied ability: condition passed, contributed a blade.
    let honoka_entry = perf
        .triggered_abilities
        .iter()
        .find(|ta| ta.source_card_id == honoka)
        .expect("honoka's applied ability must appear in the review");
    assert!(honoka_entry.applied, "honoka's ability applied");
    assert_eq!(honoka_entry.condition_passed, Some(true));
    assert!(
        honoka_entry
            .condition_text
            .as_deref()
            .is_some_and(|c| c.contains("ライブカード置き場")),
        "honoka's condition text must be recovered, got {:?}",
        honoka_entry.condition_text
    );
    let honoka_mc = perf
        .member_contributions
        .iter()
        .find(|mc| mc.source_id == honoka)
        .expect("honoka must have a member contribution");
    assert_eq!(honoka_mc.bonus_blades, 1, "honoka granted a blade");

    // Considered-but-skipped ability: condition failed.
    let dia_entry = perf
        .triggered_abilities
        .iter()
        .find(|ta| ta.source_card_id == dia)
        .expect("dia's considered ability must appear in the review");
    assert!(!dia_entry.applied, "dia's ability did not apply");
    assert_eq!(dia_entry.condition_passed, Some(false));
    assert!(
        dia_entry
            .condition_text
            .as_deref()
            .is_some_and(|c| c.contains("2枚以上")),
        "dia's condition text must be recovered, got {:?}",
        dia_entry.condition_text
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 12: Performance review shows condition-met abilities with
// no heart/blade effect
//
// 西木野真姫 PL!-bp5-006-P ab#0: live_start, "if 2+ cards in
// your live card zone, draw a card". With two live cards set the
// condition PASSES and the draw fires, but a draw records no
// heart/blade application — the review must still surface it as
// considered, condition met, without a resource contribution.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_perf_review_condition_met_without_resource_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let live2 = game.new_id("PL!-sd1-019-SD");
    let majiki = game.id("PL!-bp5-006-P");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [-1, majiki, -1], filler);
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(live2);

    run_to_end_abilities(&mut game, &[live, live2]);

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("p1 must have a performance snapshot");

    // Match on the effect text: the same card also produces the
    // "draw a card" pseudo-entry, so source id alone is ambiguous.
    let majiki_entry = perf
        .triggered_abilities
        .iter()
        .find(|ta| ta.source_card_id == majiki && ta.effect_text.contains("2枚以上"))
        .expect("majiki's considered ability must appear in the review");
    assert!(
        !majiki_entry.applied,
        "a draw records no heart/blade application"
    );
    assert_eq!(majiki_entry.condition_passed, Some(true));
    assert!(
        majiki_entry
            .condition_text
            .as_deref()
            .is_some_and(|c| c.contains("2枚以上")),
        "majiki's condition text must be recovered, got {:?}",
        majiki_entry.condition_text
    );

    // The condition passed, so the ability resolved and
    // its draw fired: the hand holds the cards drawn
    // during the run (the two live cards left it).
    assert!(
        !game.state.player1.hand.cards.is_empty(),
        "majiki's live_start draw must have filled the hand"
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 14: Rule log shows considered abilities
//
// The chronological rule log must show every ability that
// reached its condition gate during the performance window —
// the ones that applied (verdict result_pass) and the ones
// considered but skipped (verdict result_fail) — each with
// the card name and the effect text, so the log explains
// what the performance involved without per-action tracing.
//
// Same stage as TEST 11: 黒澤ダイヤ (live_start, needs 2+
// live-zone cards → FAILS) vs 高坂穂乃果 (live_start, µ's
// card in the live zone → PASSES, grants a blade).
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_rule_log_shows_considered_abilities() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let honoka = game.id("PL!-bp6-001-P");
    let dia = game.id("PL!S-bp6-004-P");
    let filler = game.id("PL!-sd1-010-SD");

    setup_game(&mut game, [dia, honoka, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end_abilities(&mut game, &[live]);

    let dump = || {
        game.state
            .rule_log
            .iter()
            .map(|l| format!("[RULE] {}", l))
            .collect::<Vec<_>>()
            .join("\n")
    };
    // Honoka's live_start condition (µ's card in the live
    // card zone) passed and her ability applied.
    assert!(
        game.state.rule_log.iter().any(|l| {
            l.contains("log_ability_considered")
                && l.contains("result_pass")
                && l.contains("高坂穂乃果")
        }),
        "rule log must show honoka's considered ability with a pass verdict:\n{}",
        dump()
    );
    // Dia's live_start condition (2+ cards in the live card
    // zone) failed with one live card set.
    assert!(
        game.state.rule_log.iter().any(|l| {
            l.contains("log_ability_considered")
                && l.contains("result_fail")
                && l.contains("黒澤ダイヤ")
        }),
        "rule log must show dia's considered ability with a fail verdict:\n{}",
        dump()
    );
    // The applied ability's line carries its effect text so
    // the log names what fired, not just that something did.
    assert!(
        game.state.rule_log.iter().any(|l| {
            l.contains("log_ability_considered")
                && l.contains("高坂穂乃果")
                // The line ends with the printed effect text, not a bare verdict.
                && l.trim_end().ends_with("ブレード}}を得る")
        }),
        "honoka's rule log line must carry the printed effect text:\n{}",
        dump()
    );
}

// ──────────────────────────────────────────────────────────────────
// TEST 15: Performance review shows live_success abilities
//
// ライブ成功時 abilities gate during
// LiveVictoryDetermination — outside the performance
// phases — so their conditions were never recorded: a
// live_success ability that records no heart/blade
// application (高坂穂乃果's draw + waitroom) was
// invisible to the review. The review must surface it
// with its verdict and recovered condition text, and
// the rule log must carry the gate line.
//
// 穂乃果 PL!-bp6-001-P ab#1 (live_success): "if a
// cheer-revealed µ's member card without blade
// hearts exists, draw a card and put a hand card in
// the waitroom". The test stages no yells, so no
// cards were cheer-revealed and the condition FAILS.
// ──────────────────────────────────────────────────────────────────
#[test]
fn audit_perf_review_shows_live_success_abilities() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-019-SD");
    let honoka = game.id("PL!-bp6-001-P");
    let rikko = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // 穂乃果's live_start is center-only.
    setup_game(&mut game, [rikko, honoka, -1], filler);
    game.state.player1.hand.cards.push(live);

    run_to_end_abilities(&mut game, &[live]);

    let perf = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == "p1")
        .expect("p1 must have a performance snapshot");

    // The live_start ability applied (blade grant).
    let live_start = perf
        .triggered_abilities
        .iter()
        .find(|ta| ta.source_card_id == honoka && ta.applied)
        .expect("honoka's live_start ability must appear as applied");
    assert_eq!(live_start.condition_passed, Some(true));

    // The live_success ability (draw + waitroom) gated
    // at victory determination. With no cheer-revealed
    // µ's member without blade hearts its condition
    // FAILS, so the review must surface it as
    // considered-but-skipped.
    let live_success = perf
        .triggered_abilities
        .iter()
        .find(|ta| {
            ta.source_card_id == honoka
                && !ta.applied
                && ta.effect_text.contains("カードを1枚引き")
        })
        .expect("honoka's live_success ability must appear in the review");
    assert_eq!(live_success.condition_passed, Some(false));
    assert!(
        live_success
            .condition_text
            .as_deref()
            .is_some_and(|c| c.contains("エールにより公開")),
        "live_success condition text must be recovered, got {:?}",
        live_success.condition_text
    );

    // The rule log carries the gate verdict.
    assert!(
        game.state.rule_log.iter().any(|l| {
            l.contains("log_ability_considered")
                && l.contains("result_fail")
                && l.contains("高坂穂乃果")
                && l.contains("カードを1枚引き")
        }),
        "rule log must show honoka's live_success gate verdict:\n{}",
        game
            .state
            .rule_log
            .iter()
            .map(|l| format!("[RULE] {}", l))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
