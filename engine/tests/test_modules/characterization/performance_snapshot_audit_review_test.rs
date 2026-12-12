//! Tail of `performance_snapshot_audit_test.rs` (T6 split): full performance
//! review dump (TEST 13), considered-ability surfacing (TEST 11/12/14/15).
//! Assertions unchanged; `setup_game`/`run_to_end_abilities` (+ its
//! `advance_to_live_card_set_p1` dependency) duplicated from that file.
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
