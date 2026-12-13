//! Tail of `live_success_recover_different_group_name_to_hand_ll_bp5_002_l_test.rs`
//! (T6 split): ab#1 section (different-group recover, multiname blocking,
//! real winning-live walk). Assertions unchanged; `fill_deck` +
//! `force_live_success` duplicated from that file.
use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::Phase;
use rabuka_engine::turn::TurnEngine;

fn fill_deck(game: &mut TestGame, filler: i16) {
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }
}

/// Bypass the actual live resolution and directly trigger LiveSuccess
/// abilities.  Injects enough hearts into stage_hearts so the engine's
/// should_trigger_live_success check passes, then fires the abilities.
/// The live card must be in live_card_zone for the trigger scan to find it.
fn force_live_success(game: &mut TestGame, live_card_id: i16) {
    // Technique: inject stage_hearts directly (heart00=20 wildcard
    // is enough to satisfy ANY live card's need_heart).
    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart00, 20);
    game.state.player1.stage_hearts = Some(BaseHeart { hearts: heart_map });

    // Place the live card in the zone so trigger_live_success_abilities scans it
    game.state.player1.live_card_zone.cards.push(live_card_id);

    // Set phase to LiveVictoryDetermination (required by should_trigger_live_success)
    game.state.current_phase = Phase::LiveVictoryDetermination;

    // The three lines above are what open the ライブ成功時 window; this asserts it.
    // Without the assertion the dispatch below is a silent no-op if any of them stops
    // being sufficient, and every NEGATIVE expectation in this file then passes for
    // the wrong reason. Asserted once here rather than at each call site, because
    // this helper is the single door the whole file comes through.
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN before the dispatch — a \
         heart00 wildcard plus LiveVictoryDetermination is what opens it, and if this \
         is false the trigger below does nothing at all"
    );

    // Fire LiveSuccess and process
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
}

// ── Simple positive/negative ─────────────────────────────────────────

/// Discard has a card from a group NOT on stage → auto-moved to hand.
#[test]
fn ab1_different_group_moved_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse = game.id("PL!-bp3-003-R"); // μ's (stage, left)
    let filler = game.id("PL!-sd1-010-SD"); // μ's (stage, center)
    let aqours_discard = game.id("PL!S-pb1-003-R"); // Aqours (discard)

    game.state.player1.stage.stage = [muse, filler, -1];
    game.state.player1.waitroom.cards.push(aqours_discard);
    force_live_success(&mut game, live);

    assert!(
        game.state.player1.hand.cards.contains(&aqours_discard),
        "Aqours card should move to hand (differs from stage μ's)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&aqours_discard),
        "Aqours card should no longer be in discard"
    );
}

#[test]
fn ab1_group_bearing_live_card_can_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse = game.id("PL!-bp3-003-R");
    let aqours_live = game.id("PL!S-sd1-019-SD");

    game.state.player1.stage.stage = [muse, -1, -1];
    game.state.player1.waitroom.cards.push(aqours_live);
    force_live_success(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "A single eligible card should auto-resolve"
    );
    assert!(
        game.state.player1.hand.cards.contains(&aqours_live),
        "Aqours live card should move to hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&aqours_live),
        "Aqours live card should leave the waitroom"
    );
}

/// Discard has a card from a group ON stage → NOT moved, stays in discard.
#[test]
fn ab1_same_group_not_moved() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse_stage = game.id("PL!-bp3-003-R"); // μ's (stage)
    let muse_discard = game.id("PL!-sd1-010-SD"); // μ's (discard, same group)

    game.state.player1.stage.stage = [muse_stage, -1, -1];
    game.state.player1.waitroom.cards.push(muse_discard);
    force_live_success(&mut game, live);

    assert!(
        !game.state.player1.hand.cards.contains(&muse_discard),
        "μ's card should NOT move to hand (same group as stage)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&muse_discard),
        "μ's card should remain in discard"
    );
}

/// Empty discard → no cards moved.
#[test]
fn ab1_empty_discard_nothing_happens() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse = game.id("PL!-bp3-003-R");

    game.state.player1.stage.stage = [muse, -1, -1];
    let hand_before = game.state.player1.hand.cards.len();
    force_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "No cards should move (empty discard)"
    );
}

/// Multiple discard cards: only the non-matching-group one is moved.
#[test]
fn ab1_mixed_discard_only_different_group_moved() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse_stage = game.id("PL!-bp3-003-R"); // μ's (stage)
    let filler = game.id("PL!-sd1-010-SD"); // μ's (stage)
    let aqours_discard = game.id("PL!S-pb1-003-R"); // Aqours (should move)
    let muse_discard = game.id("PL!-sd1-010-SD"); // μ's (should stay)

    game.state.player1.stage.stage = [muse_stage, filler, -1];
    game.state.player1.waitroom.cards.push(muse_discard);
    game.state.player1.waitroom.cards.push(aqours_discard);
    force_live_success(&mut game, live);

    assert!(
        game.state.player1.hand.cards.contains(&aqours_discard),
        "Aqours card should move (differs from stage)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&muse_discard),
        "μ's card should NOT move (same group as stage)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&muse_discard),
        "μ's card should remain in discard"
    );
}

#[test]
fn ab1_empty_stage_moves_one_eligible_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let aqours_card = game.id("PL!S-pb1-003-R");
    let muse_card = game.id("PL!-bp3-003-R");

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.waitroom.cards.push(aqours_card);
    game.state.player1.waitroom.cards.push(muse_card);
    force_live_success(&mut game, live);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Bring the LOVE must select exactly one eligible card"
    );
    game.select_indices(&[0]);

    let moved = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&id| id == aqours_card || id == muse_card)
        .count();
    assert_eq!(moved, 1, "Only one eligible card moves");
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "The other eligible card remains in the waitroom"
    );
}

// ── Multi-name card on stage ─────────────────────────────────────────

/// Multi-name card on stage blocks ALL constituent groups from discard.
/// Q89: multi-name has the group via series.  For exclusion we block ALL
/// groups the multi-name can match via its series.
#[test]
fn ab1_multiname_stage_blocks_all_its_groups() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let multi_stage = game.id("LL-bp2-001-R\u{ff0b}"); // Aqours, Liella!, 蓮ノ空
    let aqours_discard = game.id("PL!S-pb1-003-R"); // Aqours — blocked by multi
    let muse_discard = game.id("PL!-bp3-003-R"); // μ's — NOT blocked

    game.state.player1.stage.stage = [multi_stage, -1, -1];
    game.state.player1.waitroom.cards.push(aqours_discard);
    game.state.player1.waitroom.cards.push(muse_discard);
    force_live_success(&mut game, live);

    // Aqours card blocked (multi matches Aqours)
    assert!(
        game.state.player1.waitroom.cards.contains(&aqours_discard),
        "Aqours should stay in discard (blocked by multi-name's Aqours group)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&aqours_discard),
        "Aqours should NOT be in hand"
    );

    // μ's card should move (μ's is not in multi's groups)
    assert!(
        game.state.player1.hand.cards.contains(&muse_discard),
        "μ's should move to hand (not blocked by multi)"
    );
}

/// Two multi-name cards on stage: combined groups block even more.
#[test]
fn ab1_two_multiname_stage_blocks_more_groups() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let multi1 = game.id("LL-bp2-001-R\u{ff0b}"); // Aqours, Liella!, 蓮ノ空
    let multi2 = game.id("LL-bp1-001-R\u{ff0b}"); // 虹ヶ咲, Liella!, 蓮ノ空
    let muse = game.id("PL!-bp3-003-R"); // μ's — NOT blocked
    let aqours = game.id("PL!S-pb1-003-R"); // Aqours — blocked by multi1
    let nijigasaki = game.id("PL!N-pb1-001-R"); // 虹ヶ咲 — blocked by multi2

    game.state.player1.stage.stage = [multi1, multi2, -1];
    game.state.player1.waitroom.cards.push(muse);
    game.state.player1.waitroom.cards.push(aqours);
    game.state.player1.waitroom.cards.push(nijigasaki);
    force_live_success(&mut game, live);

    assert!(
        game.state.player1.hand.cards.contains(&muse),
        "μ's should move (not blocked)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&aqours),
        "Aqours should NOT move (blocked by multi1)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&nijigasaki),
        "虹ヶ咲 should NOT move (blocked by multi2)"
    );
}

// ── Multi-name card in discard ──────────────────────────────────────

/// Multi-name card in discard is selectable when ALL its groups differ
/// from every stage member's group.
#[test]
fn ab1_multiname_discard_selectable_when_groups_differ() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse = game.id("PL!-bp3-003-R");
    let filler = game.id("PL!-sd1-010-SD");
    let multi_discard = game.id("LL-bp2-001-R\u{ff0b}"); // Aqours, Liella!, 蓮ノ空

    game.state.player1.stage.stage = [muse, filler, -1];
    game.state.player1.waitroom.cards.push(multi_discard);
    force_live_success(&mut game, live);

    assert!(
        game.state.player1.hand.cards.contains(&multi_discard),
        "Multi-name card should move (all its groups differ from μ's)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&multi_discard),
        "Multi-name card should no longer be in discard"
    );
}

/// Multi-name card in discard is BLOCKED when any of its constituent
/// groups matches a stage member's group.
#[test]
fn ab1_multiname_discard_blocked_when_group_matches_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let aqours_stage = game.id("PL!S-pb1-003-R");
    let filler = game.id("PL!-bp3-003-R");
    let multi_discard = game.id("LL-bp2-001-R\u{ff0b}"); // has Aqours → blocked

    game.state.player1.stage.stage = [aqours_stage, filler, -1];
    game.state.player1.waitroom.cards.push(multi_discard);
    force_live_success(&mut game, live);

    assert!(
        !game.state.player1.hand.cards.contains(&multi_discard),
        "Multi-name card should NOT move (its Aqours group matches stage)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&multi_discard),
        "Multi-name card should remain in discard"
    );
}

/// Multi-name card in discard blocked when ANY of its groups matches.
#[test]
fn ab1_multiname_discard_blocked_by_one_matching_group() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let nijigasaki = game.id("PL!N-pb1-001-R"); // 虹ヶ咲 (stage)
    let filler = game.id("PL!-bp3-003-R");
    let multi_discard = game.id("LL-bp1-001-R\u{ff0b}"); // has 虹ヶ咲 → blocked

    game.state.player1.stage.stage = [nijigasaki, filler, -1];
    game.state.player1.waitroom.cards.push(multi_discard);
    force_live_success(&mut game, live);

    assert!(
        !game.state.player1.hand.cards.contains(&multi_discard),
        "Multi-name card should NOT move (its 虹ヶ咲 group matches stage)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&multi_discard),
        "Multi-name card should remain in discard"
    );
}

#[test]
fn ab1_two_multiname_discards_moves_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("LL-bp5-002-L");
    let muse = game.id("PL!-bp3-003-R");
    let filler = game.id("PL!-sd1-010-SD");
    let multi = game.id("LL-bp2-001-R\u{ff0b}");

    game.state.player1.stage.stage = [muse, filler, -1];
    game.state.player1.waitroom.cards.push(multi);
    game.state.player1.waitroom.cards.push(multi);
    force_live_success(&mut game, live);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Bring the LOVE must select one of two eligible cards"
    );
    game.select_indices(&[0]);

    let count_in_hand = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&c| c == multi)
        .count();
    assert_eq!(count_in_hand, 1, "Exactly one multi-name card moves");
    assert_eq!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .filter(|&&c| c == multi)
            .count(),
        1,
        "The second multi-name card remains in the waitroom"
    );
}

// ═══ ab#1 REAL walk (idx 673): the synthetic force_live_success
// section above pins the filter; this drives a genuine winning live
// through performance + determination so the LiveSuccess recovery is
// proven reachable through the production entry, not just dispatch.
// Stage groups are {μ's, Aqours}: the eligible waitroom card must
// carry a FOURTH group (Liella! here); a μ's decoy sharing the stage
// μ's group must stay behind.
#[test]
fn ab1_real_winning_live_recovers_different_group_card() {
    use rabuka_engine::ability::types::Choice;
    use rabuka_engine::zones::MemberArea;

    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks_default(&mut game);

    let live = game.id("LL-bp5-002-L");
    game.assert_card_identity(live, "LL-bp5-002-L");
    let umi = game.id("PL!-sd1-004-SD"); // μ's: h01x2 h03x1 h06x1, blades 3
    game.assert_card_identity(umi, "PL!-sd1-004-SD");
    let chika = game.id("PL!S-sd1-001-SD"); // Aqours: h02x3 h04x2 h05x2, blades 6
    game.assert_card_identity(chika, "PL!S-sd1-001-SD");
    let kotori = game.id("PL!-bp5-003-R\u{ff0b}"); // μ's: h03x3 h05x1, blades 4
    game.assert_card_identity(kotori, "PL!-bp5-003-R\u{ff0b}");
    game.add_to_stage(MemberArea::LeftSide, umi);
    game.add_to_stage(MemberArea::Center, chika);
    game.add_to_stage(MemberArea::RightSide, kotori);

    // Waitroom: eligible Liella! member + same-group (μ's) decoy.
    let eligible = game.id("PL!SP-bp2-006-R\u{ff0b}"); // Kanon, Liella!
    game.assert_card_identity(eligible, "PL!SP-bp2-006-R\u{ff0b}");
    let decoy = game.id("PL!-sd1-001-SD"); // Honoka, μ's — matches stage μ's
    game.assert_card_identity(decoy, "PL!-sd1-001-SD");
    game.state.player1.waitroom.cards.push(decoy);
    game.state.player1.waitroom.cards.push(eligible);

    // Yell seeds: 13 blades total, all heartless lives.
    let seeds: Vec<i16> = (0..13).map(|_| game.id("PL!-sd1-019-SD")).collect();
    for &id in &seeds {
        assert!(
            !game.db.get_card(id).unwrap().has_blade_heart_strict(),
            "precondition: yell seed adds no hearts"
        );
    }
    let filler = game.id("PL!-sd1-013-SD");
    game.state.player1.main_deck.cards.clear();
    for id in &seeds {
        game.state.player1.main_deck.cards.push(*id);
    }
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    // Traversal drew the deck top; re-seat seeds before the yell pass.
    {
        let p1 = &mut game.state.player1;
        p1.hand.cards.retain(|c| !seeds.contains(c));
        p1.main_deck.cards.retain(|c| !seeds.contains(c));
        for (i, id) in seeds.iter().enumerate() {
            p1.main_deck.cards.insert(i, *id);
        }
    }
    game.pass();
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the real live succeeded (pool meets need h01x2 h02x2 h03x1 h0x5)"
    );

    // Answer the LiveSuccess recovery by identity IF prompted. With a
    // sole eligible candidate the engine auto-recovers without a
    // prompt (traced: CardMoved Discard→Hand straight after the
    // LiveSuccess resolve line) — the zone asserts below are the pin.
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "LiveSuccess chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "waitroom" || zone == "discard" => {
                assert_eq!(
                    game.pending_choice_option_count(),
                    Some(1),
                    "only the different-group card may be offered (μ's decoy excluded)"
                );
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&wi| {
                            game.state.player1.waitroom.cards.get(wi) == Some(&eligible)
                        })
                        .expect("eligible card must be among offered options"),
                    None => game
                        .state
                        .player1
                        .waitroom
                        .cards
                        .iter()
                        .position(|&c| c == eligible)
                        .expect("eligible card in waitroom"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in real-walk chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&eligible),
        "different-group card recovered through the REAL live walk (sole eligible auto-resolves, no prompt needed)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&decoy),
        "same-group decoy stays in the waitroom"
    );
}
