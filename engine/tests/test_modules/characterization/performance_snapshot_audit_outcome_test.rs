//! Tail of `performance_snapshot_audit_test.rs` (T6 split): TEST 8 both-fail,
//! TEST 9 zero-stage regression, TEST 10 P1-pass/P2-fail. Assertions
//! unchanged; `setup_game`/`run_to_end`/`dump_perf` (+ advance dependency)
//! duplicated from that file.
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
