use crate::helpers::*;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

fn fire_p1_live_start(game: &mut TestGame) {
    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&[], &[]);
}

/// Butterfly Wing prints 「自分の**ステージにいるメンバー**が持つライブ開始時能力は
/// 発動しない」. The suppressed set is stage members — not every card in the
/// live-start scan. A OTHER LIVE CARD sitting beside it in the live zone keeps
/// its own ライブ開始時 ability.
///
/// `is_trigger_suppressed` currently answers one boolean for the whole scan, so
/// the live card's ability is silenced too. Special Color `PL!SP-bp4-025-L`
/// gives a clean observable: its live-start sets the centre Liella!'s blade
/// modifier to 3.
#[test]
fn butterfly_wing_does_not_suppress_another_live_cards_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let butterfly = game.id("PL!SP-pb2-046-L");
    let special_color = game.id("PL!SP-bp4-025-L");
    let center_liella = game.id("PL!SP-bp5-006-R"); // Liella!, blade 4
    let filler = game.id("PL!-sd1-010-SD");

    game.assert_card_identity(butterfly, "PL!SP-pb2-046-L");
    game.assert_card_identity(special_color, "PL!SP-bp4-025-L");
    assert!(
        game.db
            .get_card(special_color)
            .is_some_and(|c| c.abilities.iter().any(|a| a.with_ability(|a| a
                .triggers
                .as_ref()
                .is_some_and(|t| t.contains("ライブ開始時"))))),
        "fixture: Special Color must carry a live-start ability"
    );

    let filler_right = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, center_liella, filler_right];
    game.state.player1.live_card_zone.cards.clear();
    game.state.player1
        .live_card_zone
        .cards
        .extend_from_slice(&[butterfly, special_color]);

    fire_p1_live_start(&mut game);

    assert_eq!(
        game.state.mods.get_blade_modifier(center_liella),
        3,
        "the live card's own live-start ability is outside 「ステージにいるメンバー」 \
         and must still fire; got modifier {}",
        game.state.mods.get_blade_modifier(center_liella)
    );
}

/// Positive control: the stage-member half of the print still suppresses.
/// 鬼塚夏美's live-start activates two energy; with Butterfly Wing in the live
/// zone that must not happen.
#[test]
fn butterfly_wing_still_suppresses_stage_member_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let butterfly = game.id("PL!SP-pb2-046-L");
    let mei = game.id("PL!SP-pb1-007-R");
    let filler = game.id("PL!-sd1-010-SD");
    let ecard = game.id("LL-E-001-SD");

    let filler_right = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, mei, filler_right];
    game.state.player1.live_card_zone.cards.clear();
    game.state.player1
        .live_card_zone
        .cards
        .push(butterfly);
    for _ in 0..2 {
        game.state.player1.energy_zone.cards.push(ecard);
    }
    game.state.player1.energy_zone.set_active_count(0);

    fire_p1_live_start(&mut game);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "stage members' live-start abilities must remain suppressed"
    );
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn setup_p1_deck(game: &mut TestGame, live_ids: &[i16]) {
    let filler = game.id_ref("PL!-sd1-010-SD");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for (i, &id) in live_ids.iter().enumerate() {
        game.state.player1.main_deck.cards.insert(1 + i, id);
    }
}

/// Q260: Suppressed LiveStart abilities do NOT count as resolved.
///
/// Butterfly Wing's constant ability suppresses LiveStart triggers on stage members.
/// Those suppressed abilities are never queued → never resolved.
/// Contrast with a non-suppressing live card where LiveStart abilities DO queue.
#[test]
fn butterfly_wing_q260_suppressed_not_resolved() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let butterfly = game.id("PL!SP-pb2-046-L");
    let mei_r = game.id("PL!SP-pb1-007-R");
    let mei_p = game.id("PL!SP-pb1-007-P＋");
    let filler = game.id("PL!-sd1-010-SD");

    // Put 2 Meis (both have live_start) + 1 filler on stage
    game.add_to_stage(MemberArea::LeftSide, filler);
    game.add_to_stage(MemberArea::Center, mei_p);
    game.add_to_stage(MemberArea::RightSide, mei_r);

    setup_p1_deck(&mut game, &[]);
    advance_to_live_card_set_p1(&mut game);
    game.state.player1.hand.cards.push(butterfly);
    game.set_live_card(butterfly);

    // Advance to live_start phase
    advance_to_live_start(&mut game);

    // Q260: Suppressed LiveStart abilities are NOT queued → NOT resolved
    assert_eq!(
        game.state.ability_queue.len(),
        0,
        "Q260: Suppressed LiveStart abilities should NOT be in the queue (length 0)"
    );

    // Drain any pending choices (should be none — LiveStart fully suppressed)
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Cross-check: energy didn't change (confirms suppression)
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "Q260: No LiveStart effects fired — energy unchanged"
    );
}

/// Control: WITHOUT suppression, LiveStart abilities ARE queued and resolved.
#[test]
fn butterfly_wing_q260_control_live_start_resolves() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    // Use a non-suppressing live card (PL!-sd1-019-SD is a simple live card)
    let live = game.id("PL!-sd1-019-SD");
    let mei_r = game.id("PL!SP-pb1-007-R");
    let mei_p = game.id("PL!SP-pb1-007-P＋");
    let filler = game.id("PL!-sd1-010-SD");

    // Same stage: 2 Meis (live_start) + 1 filler
    game.add_to_stage(MemberArea::LeftSide, filler);
    game.add_to_stage(MemberArea::Center, mei_p);
    game.add_to_stage(MemberArea::RightSide, mei_r);

    // Give some energy so we can detect changes
    let ecard = game.id("LL-E-001-SD");
    for _ in 0..2 {
        game.state.player1.energy_zone.cards.push(ecard);
        game.state.player1.energy_zone.set_active_count(0);
    }

    setup_p1_deck(&mut game, &[]);
    advance_to_live_card_set_p1(&mut game);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);

    // Advance to live_start — LiveStart abilities should trigger
    advance_to_live_start(&mut game);

    // Meis' LiveStart abilities should be in the queue
    assert!(
        !game.state.ability_queue.is_empty(),
        "Without suppression: LiveStart abilities should be queued (len > 0)"
    );

    // Process all pending choices (LiveStart abilities resolve)
    // Mei's live_start gives "エネルギーを2枚アクティブにする" — 2 Meis = 4 energy activated
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility")),
        "unexpected prompt kinds: {drained:?}"
    );

    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Energy should have increased since LiveStart abilities resolved.
    //
    // The old comment here claimed "2 Meis × 2 energy = 4 activated", but the
    // zone is seeded with TWO energy cards, so 4 was never reachable and
    // ">= 2" was silently satisfied by a single LiveStart. The sharp claim this
    // test can actually make is that the zone is fully activated, and the
    // suppressed twin above pins the 0. (Seed more energy to make the per-Mei
    // multiplication observable; `set_active_count(0)` leaves 2 in the zone.)
    assert_eq!(
        game.state.player1.energy_zone.active_count() as usize,
        game.state.player1.energy_zone.cards.len(),
        "Control: LiveStart resolved → every energy card in the zone is active"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "and the zone really did hold exactly 2, so the comparison above is not \
         vacuous"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        2,
        "…and the zone held exactly those two energy cards"
    );
}

/// Butterfly Wing's own live_success still fires when a live_start member is on stage.
#[test]
fn butterfly_wing_live_success_scores_with_live_start_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let butterfly = game.id("PL!SP-pb2-046-L");
    let mei_r = game.id("PL!SP-pb1-007-R"); // live_start, heart02:2
    let mei_p = game.id("PL!SP-pb1-007-P＋"); // live_start, heart02:2
    let keke = game.id("PL!SP-pb1-013-N"); // no ability, heart06:3

    // Stage: 2 Meis (live_start) + Keke (heart06 for BW's need_heart)
    // Total hearts: heart02:4, heart06:3 → satisfies BW's {heart06:3, heart0:3}
    game.add_to_stage(MemberArea::LeftSide, mei_r);
    game.add_to_stage(MemberArea::Center, mei_p);
    game.add_to_stage(MemberArea::RightSide, keke);

    // Deck setup
    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(keke);
    }
    game.state.player2.main_deck.cards.clear();
    let filler = game.id_ref("PL!-sd1-010-SD");
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.state.player1.hand.cards.push(butterfly);
    game.set_live_card(butterfly);

    // Advance to live_start (suppressed), then performance
    advance_to_live_start(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_score_modifier(butterfly),
        0,
        "LiveSuccess score bonus cleared after live"
    );
    let l = game.state.performance_snapshots[0]
        .lives
        .iter()
        .find(|l| l.card_id == butterfly)
        .unwrap();
    assert_eq!(l.score - l.base_score, 1, "bonus in final score");
}

/// Butterfly Wing's live_success does NOT score when no live_start member is on stage.
#[test]
fn butterfly_wing_no_live_start_member_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let butterfly = game.id("PL!SP-pb2-046-L");
    let keke = game.id("PL!SP-pb1-013-N"); // no ability, heart06:3
    let filler = game.id("PL!-sd1-010-SD");

    // Stage: only non-live-start members
    game.add_to_stage(MemberArea::LeftSide, filler);
    game.add_to_stage(MemberArea::Center, keke);
    game.add_to_stage(MemberArea::RightSide, filler);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(keke);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.state.player1.hand.cards.push(butterfly);
    game.set_live_card(butterfly);

    advance_to_live_start(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let score_mod = game.state.mods.get_score_modifier(butterfly);
    assert_eq!(
        score_mod, 0,
        "Butterfly Wing should NOT get +1 (no live_start member on stage): got {}",
        score_mod
    );
}
