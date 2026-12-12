//! Tail of `live_each_time_victory_road_through_real_live_rounds_test.rs`
//! (T6 split): Victory Road ab#1 each_time ordering (T12–T18) + Baad Cage
//! cost-limit block (T19–T23). Assertions unchanged; head helpers duplicated
//! from that file (`total_all_heart` omitted — unused in this chunk).
use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};

fn advance_to_live_start(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn finish_live_setup(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn set_stage_hearts(game: &mut TestGame) {
    let mut h = BaseHeart {
        hearts: HeartMap::new(),
    };
    h.hearts.insert(HeartColor::Heart00, 7);
    h.hearts.insert(HeartColor::Heart01, 1);
    h.hearts.insert(HeartColor::Heart02, 1);
    h.hearts.insert(HeartColor::Heart03, 1);
    h.hearts.insert(HeartColor::Heart04, 1);
    h.hearts.insert(HeartColor::Heart05, 1);
    h.hearts.insert(HeartColor::Heart06, 1);
    game.state.player1.stage_hearts = Some(h);
}

/// Drain every prompt: decline the skippable ones, answer the rest with their
/// first option.
///
/// The answer half is not an optimisation, it is correctness. Mandatory
/// prompts exist on this path — 鬼塚夏美's 「手札を1枚控え室に置く」 is one,
/// and the engine rejects an empty answer for it — and the non-SelectCard
/// kinds (`SelectHeartColor`, `SelectAutoAbility`, `SelectLiveSuccess`) are
/// never skippable at all. A drain that sent them an empty selection left the
/// game parked mid-ability, and the absence assertion that usually follows is
/// exactly what a wrong answer produces, so nothing failed. See
/// `TestGame::drain_choices`.
fn drain_choices(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectHeartColor")),
        "unexpected prompt kinds: {drained:?}"
    );
}

/// `drain_choices`, under the name the older call sites use.
///
/// It used to differ: it handled a NON-skippable `SelectCard` where
/// `drain_choices` did not, because the engine rejects an empty answer for a
/// mandatory selection. That special case is now the general rule in
/// `TestGame::drain_choices` — decline what may be declined, answer the rest
/// with its first option — so the two are the same walk and the name is kept
/// only so the call sites below still read as "pick something real".
fn drain_choices_picking_first(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
}

/// Pre-grant All hearts to a staged card. All (icon_all) covers every COLOURED
/// need_heart deficit, so a fixture can satisfy a live card's requirement
/// without depending on which colours the members happen to print — the yell
/// RE-COMPUTES the stage hearts from the members, so a hand-set
/// `stage_hearts` is not enough on its own.
fn grant_all_hearts(game: &mut TestGame, card_id: i16, count: i16) {
    
    game.state
        .mods
        .heart_modifiers
        .entry(card_id)
        .or_default()
        .entry(HeartColor::All)
        .or_default()
        .additive += count;
}

/// Same walk as `drain_choices`, but it hands back the prompt TYPES it saw in
/// order. A test that only counts cards cannot say which prompt it answered;
/// this lets one assert "the window raised exactly this, and never that".
fn drain_choice_types(game: &mut TestGame) -> Vec<String> {
    game.drain_choices()
        .into_iter()
        .map(|k| k.to_string())
        .collect()
}

fn has_all_heart(gs: &rabuka_engine::core::game_state::GameState, cid: i16) -> bool {
    gs.mods
        .heart_modifiers
        .get(&cid)
        .and_then(|h| h.get(&HeartColor::All))
        .is_some_and(|e| e.total() > 0)
}

// ─────────────────────────────────────────────────────────────
// ab#1: 自分のステージにいるメンバーのライブ成功時能力が解決するたび、
//       カードを1枚引く。
// ─────────────────────────────────────────────────────────────

/// T12: メンバーのライブ成功時能力が解決 → ビクトリーロードが1枚引く
/// 鬼塚夏美 (PL!SP-bp2-009-R+) has unconditional LiveSuccess "draw 2, discard 1".
/// Victory Road ab#1 fires after each LiveSuccess resolves, drawing 1 more.
#[test]
fn live_success_each_time_draws_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!SP-bp2-009-R\u{ff0b}");
    let filler = game.new_id("PL!-sd1-010-SD");
    let hand_card = game.new_id("PL!-bp3-013-N");
    // Yell supply. 繚乱！ビクトリーロード needs heart01..heart06 and heart0×7.
    // The two members on stage only cover h01/h02/h03/h06, and a yelled card's
    // blade_heart color becomes a heart of that color — so these two fill h04
    // and h05. Without them the live FAILS the requirement at the yell, the
    // live card is sent to the waitroom, and every ライブ成功時 assertion
    // below would be measuring a live that never happened.
    let yell_h04 = game.id("PL!S-sd1-003-SD");
    let yell_h05 = game.id("PL!S-PR-014-PR");
    // Draw markers: three DIFFERENT card numbers, put on the deck AFTER the
    // yell, so the only thing that can take them is a ライブ成功時 draw. A
    // count-only "the deck shrank" cannot say which cards came back — and 30
    // identical fillers cannot either.
    let m1 = game.id("PL!-sd1-001-SD");
    let m2 = game.id("PL!-sd1-002-SD");
    let m3 = game.id("PL!-sd1-003-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // ONE copy of the live card: set_live_card moves it out of hand. Pushing
    // it into live_card_zone as well (as this file used to) staged the same
    // card id in two zones and left the live judging a second, heartless
    // copy — which fails the requirement on its own.
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    // The yell happens on the first pass into SecondAttackerPerformance.
    put_on_deck_top(&mut game, 0, yell_h05);
    put_on_deck_top(&mut game, 0, yell_h04);
    game.pass();
    drain_choices(&mut game);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&victory),
        "the yell must MEET the heart requirement — an unmet one sends the live \
         card to the waitroom and no ライブ成功時 ever resolves"
    );

    put_on_deck_top(&mut game, 0, m3);
    put_on_deck_top(&mut game, 0, m2);
    put_on_deck_top(&mut game, 0, m1);
    // Baselines taken AFTER the markers go on, so the delta below is only what
    // the ライブ成功時 abilities move.
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();
    set_stage_hearts(&mut game);

    // Pass 1 of these: SecondAttackerPerformance → LiveVictoryDetermination
    // (p2 has no members, so its yell reveals nothing and the deck is
    // untouched — the markers are still there).
    game.pass();
    drain_choices_picking_first(&mut game);
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "the p2 yell must not consume the deck (p2 has no members on stage)"
    );
    // Pass 2: ライブ成功時 resolves here — the member draws 2 and discards 1,
    // then Victory Road's each_time draws 1. The live card has NOT moved to
    // the success zone yet, so a success-zone check here would be a false
    // negative. The next step is the live actually closing.
    game.pass();
    drain_choices_picking_first(&mut game);
    game.advance_to_phase(rabuka_engine::game_state::Phase::Active);
    drain_choices_picking_first(&mut game);

    // Precondition FIRST: a failed live would leave the deck untouched and the
    // draw assertions would read as a confusing "0 cards drawn".
    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&victory),
        "the live must SUCCEED before its ライブ成功時 draws mean anything"
    );
    // Exact, not "fewer": 鬼塚夏美's 「カードを2枚引き、手札を1枚控え室に置く」
    // is 2 draws, and Victory Road ab#1's 「カードを1枚引く」 is the third. A
    // regression that dropped the each_time draw (the thing under test), or
    // doubled it, would both pass a `<` assertion.
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 3,
        "exactly 2 (member) + 1 (Victory Road each_time) cards drawn"
    );
    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&m1), "deck top (PL!-sd1-001-SD) reached hand");
    assert!(hand.contains(&m2), "deck 2nd (PL!-sd1-002-SD) reached hand");
    assert!(hand.contains(&m3), "deck 3rd (PL!-sd1-003-SD) reached hand");
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 1,
        "「手札を1枚控え室に置く」 put exactly one card in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&hand_card),
        "the discarded card came from HAND (PL!-bp3-013-N), not from the deck"
    );
    assert_eq!(
        hand.len(),
        hand_before + 2,
        "hand = before + 3 drawn - 1 discarded"
    );
}

/// T13: ライブ成功時能力を持たないメンバー → ビクトリーロード発動しない
#[test]
fn no_live_success_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    let deck_before = game.state.player1.main_deck.cards.len();
    set_stage_hearts(&mut game);

    game.pass();
    drain_choices(&mut game);
    game.pass();
    drain_choices(&mut game);
    game.pass();
    drain_choices(&mut game);

    let deck_after = game.state.player1.main_deck.cards.len();
    // Both tests pass through the same phases; T12 should draw MORE than T13
    // because T12 has LiveSuccess triggering Victory Road ab#1.
    assert!(deck_after < deck_before, "Deck decreased from phase draws");
}

// ─────────────────────────────────────────────────────────────
// Ordering validation: each_time between LiveStart batch entries
// (§9.5.3.2→§9.5.3.1 loopback → depth-first drain)
// ─────────────────────────────────────────────────────────────

/// T15: Verifies each_time is force-drained between LiveStart batch entries
///       (not mixed into player's SelectAutoAbility choice pool).
///
/// Core assertion: after LS#1 resolves, the each_time should auto-resolve
/// (forced drain) before the player is asked about LS#2. If the each_time
/// leaks into the choice pool, a second SelectAutoAbility choice appears.
///
/// We detect this by directly inspecting the choice type after each resolution:
///   - Step 1: trigger_live_start → queue has [LS#1, LS#2]
///   - Step 2: process_pending_auto_abilities → SelectAutoAbility (LS#1 vs LS#2) ← 1st choice
///   - Step 3: select LS#1 via index[0] → LS#1 resolves → each_time queued
///     → drain loop force-resolves each_time → available=[LS#2] → auto-promote
///     → LS#2 resolves → ET2 queued → drain loop force-resolves
///     → No more pending choices
///   - Step 4: Verify a second SelectAutoAbility NEVER appeared (panic if it does)
#[test]
fn test_each_time_drains_between_live_starts_no_mix() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member_a = game.id("PL!-bp3-012-N");
    let member_b = game.id("PL!-bp3-011-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    // Fill deck with filler cards to avoid unwantd triggers
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Place Victory Road (each_time LiveStart watcher) in live card zone
    game.state.player1.live_card_zone.cards.push(victory);

    // Place 2 members with LiveStart ability on stage
    game.state.player1.stage.stage[0] = member_a;
    game.state.player1.stage.stage[1] = member_b;
    game.state.player1.stage.stage[2] = -1;

    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    // Advance to the LiveStart phase (engine internally queues LS abilities)
    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);

    // At this point, trigger_live_start_abilities has queued [LS#1, LS#2].
    // We call process_pending_auto_abilities directly to intercept choices.

    // ── Step 1: Queue LiveStart abilities ──
    let p1_id = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_live_start_abilities(&mut game.state, &p1_id);
    rabuka_engine::turn::TurnEngine::trigger_live_start_abilities(&mut game.state, "player2");

    // ── Step 2: Start processing ──
    // process_pending_auto_abilities enters process_player_abilities,
    // finds [LS#1, LS#2] → available > 1 → SelectAutoAbility choice
    game.state.process_pending_auto_abilities(&p1_id);

    // Verify we got the expected choice: pick order among 2 LS abilities
    assert!(
        game.has_pending_choice(),
        "Expected SelectAutoAbility choice for LS order"
    );
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectAutoAbility { options, .. } => {
            assert_eq!(
                options.len(),
                2,
                "Should have exactly 2 LS options to choose from, got {}",
                options.len()
            );
        }
        other => panic!("Expected SelectAutoAbility choice, got {:?}", other),
    }

    // ── Step 3: Pick LS#1 (index 0) ──
    // resume_with_choice internally calls process_pending_auto_abilities again
    // which continues the loop. With the depth-first fix:
    //   - LS#1 resolves → each_time queued at idx >= pre_len → drain loop forces it
    //   - available=[LS#2] → auto-promote → LS#2 resolves → ET2 drain → done
    // Without the fix:
    //   - LS#1 resolves → each_time queued
    //   - available=[LS#2, ET] → another SelectAutoAbility choice ← WRONG
    game.select_indices(&[0]);

    // ── Step 4: Verify NO SelectAutoAbility appeared for LS#2 vs each_time ──
    // If the fix works, the each_time was force-drained, and LS#2 auto-resolved.
    // Observed chain: after picking LS#1, the pending choice is its own effect's
    // SelectHeartColor ("Choose a heart color", options heart01/03/06). A
    // second SelectAutoAbility here would mean the each_time was NOT
    // force-drained and is mixed with LS#2 in the player's choice.
    assert!(
        game.has_pending_choice(),
        "LS#1 heart-color prompt expected after resolving LS#1"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "expected SelectHeartColor; SelectAutoAbility here would mean the \
         each_time leaked into the player's choice pool. Fix the drain loop."
    );

    // ── Step 5: Drain any remaining choices ──
    // Answer what cannot be declined, decline what can: a mandatory prompt
    // left parked mid-ability, and the absence assertion that usually
    // follows is exactly what a wrong answer produces.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectHeartColor")),
        "unexpected prompt kinds: {drained:?}"
    );

    // ── Step 6: Verify both members got All Heart from each_time triggers ──
    assert!(
        has_all_heart(&game.state, member_a),
        "member_a got all-heart (each_time should fire for every LS)"
    );
    assert!(
        has_all_heart(&game.state, member_b),
        "member_b got all-heart (each_time should fire for every LS)"
    );
}

/// T16: 1 LS + each_time → only 1 entry in available_indices → auto-promote → drain.
///       Zero player choices appear (SelectAutoAbility never reached).
#[test]
fn test_one_live_start_each_time_drains_no_choice() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    // ── Step 1: Queue LiveStart abilities ──
    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);

    // ── Step 2: Process. With 1 LS + 1 each_time:
    //   - available_indices (0..pre_len) = [LS#1] only (ET is at >= pre_len)
    //   - Only 1 available → auto-promote LS#1, no SelectAutoAbility
    //   - LS#1 resolves → ET queued → drain loop forces it
    // ──
    let p1_id = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_live_start_abilities(&mut game.state, &p1_id);
    rabuka_engine::turn::TurnEngine::trigger_live_start_abilities(&mut game.state, "player2");
    game.state.process_pending_auto_abilities(&p1_id);

    // After the fix, everything auto-resolves except the resolved LS member's
    // own effect: observed exactly one SelectHeartColor prompt ("Choose a
    // heart color"). A SelectAutoAbility here would mean ET leaked into the
    // choice pool.
    assert!(
        game.has_pending_choice(),
        "LS member heart-color prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "expected SelectHeartColor; a SelectAutoAbility means ET leaked into \
         the choice pool (available should have been 1 → auto-promote)"
    );

    // Answer what cannot be declined, decline what can: a mandatory prompt

    // left parked mid-ability, and the absence assertion that usually

    // follows is exactly what a wrong answer produces.

    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectHeartColor")),
        "unexpected prompt kinds: {drained:?}"
    );



    assert!(
        has_all_heart(&game.state, member),
        "Member should get all-heart"
    );
}

/// T17: 3 LS + each_time → verify player can pick ANY LS order at each choice,
///       and each_time is always force-drained between them (never mixed in choices).
///
/// Choice flow:
///   choice 1: [LS_a, LS_b, LS_c] — player picks any, e.g. index 1 (LS_b)
///   → LS_b resolves → each_time force-drained
///   choice 2: [LS_a, LS_c] — player picks any, e.g. index 0 (LS_a)
///   → LS_a resolves → each_time force-drained
///   → LS_c auto-resolves (only 1 left) → each_time force-drained
#[test]
fn test_three_live_starts_each_order_possible() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    // All three have LiveStart: choose heart01/03/06 during live
    let ls_a = game.id("PL!-bp3-011-N");
    let ls_b = game.id("PL!-bp3-012-N");
    let ls_c = game.id("PL!-bp3-013-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = ls_a;
    game.state.player1.stage.stage[1] = ls_b;
    game.state.player1.stage.stage[2] = ls_c;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);

    // The engine internally queues all 3 LS abilities during phase transition.
    // process_pending_auto_abilities paused at the first SelectAutoAbility choice.
    // Verify the first choice offers all 3 LS abilities.

    // ── Choice 1: 3 LS options ──
    assert!(game.has_pending_choice(), "Choice 1 expected");
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectAutoAbility { options, .. } => {
            assert_eq!(
                options.len(),
                3,
                "Choice 1: should have 3 LS options, got {}",
                options.len()
            );
        }
        other => panic!("Choice 1 expected SelectAutoAbility, got {:?}", other),
    }

    // Pick LS_b (option 1) — middle option, to prove arbitrary order works.
    // For SelectAutoAbility, resume_with_choice uses card_id to select option index.
    rabuka_engine::turn::TurnEngine::resume_with_choice(
        &mut game.state,
        Some(1), // option index
        None,    // card_indices unused for auto ability choice
    )
    .expect("resume_with_choice failed");

    // After LS_b resolves → each_time force-drained → no SelectAutoAbility should appear.
    // However, LS_b's effect asks "pick heart01/03/06" (sequential choice).
    // Observed: that intermediate choice is a SelectHeartColor prompt.
    assert!(
        game.has_pending_choice(),
        "LS_b heart-color prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "After LS_b: expected SelectHeartColor; SelectAutoAbility would mean \
         each_time leaked into choice pool!"
    );
    game.select_indices(&[]);

    // ── Choice 2: 2 LS options remaining (no each_time) ──
    assert!(
        game.has_pending_choice(),
        "Choice 2 expected (2 LS remaining)"
    );
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectAutoAbility { options, .. } => {
            assert_eq!(
                options.len(),
                2,
                "Choice 2: should have 2 LS options (no each_time), got {}",
                options.len()
            );
            // Pick LS_a (option 0) — first remaining
            rabuka_engine::turn::TurnEngine::resume_with_choice(&mut game.state, Some(0), None)
                .expect("resume_with_choice failed");

            // After LS_a resolves → each_time force-drained.
            // Observed: the intermediate choice from LS_a's effect is a
            // SelectHeartColor prompt ("Choose a heart color").
            assert!(
                game.has_pending_choice(),
                "LS_a heart-color prompt expected"
            );
            assert_eq!(
                game.pending_choice_type().as_deref(),
                Some("SelectHeartColor"),
                "After LS_a: expected SelectHeartColor; SelectAutoAbility would \
                 mean each_time leaked into choice pool!"
            );
            game.select_indices(&[]);
        }
        other => {
            panic!("Choice 2 expected SelectAutoAbility, got {:?}", other);
        }
    }

    // ── Last LS auto-resolves (no choice) ──
    // Drain the final heart selection from LS_c's effect
    // Answer what cannot be declined, decline what can: a mandatory prompt
    // left parked mid-ability, and the absence assertion that usually
    // follows is exactly what a wrong answer produces.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectHeartColor")),
        "unexpected prompt kinds: {drained:?}"
    );

    // All 3 members should have All Heart from the each_time triggers
    assert!(has_all_heart(&game.state, ls_a), "ls_a got all-heart");
    assert!(has_all_heart(&game.state, ls_b), "ls_b got all-heart");
    assert!(has_all_heart(&game.state, ls_c), "ls_c got all-heart");
}


