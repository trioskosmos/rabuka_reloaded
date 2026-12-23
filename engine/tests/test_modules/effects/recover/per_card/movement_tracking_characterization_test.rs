//! R1 characterization tests (audit Part 3, Wave-1 prerequisite).
//!
//! These pin the CURRENT semantics of the movement-tracking surface that the
//! planned unification (event log as single source; deleting the shadow
//! fields `recently_moved_cards` / `recently_moved_from_zone` /
//! `cards_moved_this_turn`) must preserve. If a refactor changes any assertion
//! here, either the refactor broke trigger fidelity or these were the
//! load-bearing quirks to replicate deliberately.

use crate::helpers::*;

const FILLER: &str = "PL!-sd1-010-SD"; // μ's member

// ====================================================================
// Raw sync semantics of push_movement_event across the five views.
// ====================================================================

#[test]
fn push_movement_event_syncs_all_views() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.new_id(FILLER);

    assert!(game.state.recently_moved_cards().is_none());
    game.state.push_movement_event(card, "hand", "waitroom", None, "p1", false);

    // Batch view
    let batch = game.state.batch_movements();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].moved_card_id, card);
    assert_eq!(batch[0].source_zone, rabuka_engine::core::types::ZoneId::Hand);
    assert_eq!(
        batch[0].dest_zone,
        rabuka_engine::core::types::ZoneId::Waitroom
    );
    // Turn view
    assert_eq!(game.state.turn_movements.len(), 1);
    // Recently-batch scratch channel
    let recent = game.state.recently_moved_cards().expect("Some after move");
    assert_eq!(recent.as_slice(), &[card]);
    assert_eq!(
        game.state.recently_moved_from_zone.as_deref(),
        Some("hand")
    );
    // Turn-scoped fast lookup
    assert!(game.state.has_card_moved_this_turn(card));
}

#[test]
fn stage_to_stage_move_also_records_area_movement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.new_id(FILLER);

    game.state.push_movement_event(card, "stage", "stage", None, "p1", false);

    assert_eq!(game.state.turn_area_movements().count(), 1);
    assert!(game.state.position_change_occurred_this_turn);
    assert_eq!(game.state.recently_moved_from_zone.as_deref(), Some("stage"));
}

#[test]
fn non_area_moves_do_not_record_area_movement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.new_id(FILLER);

    game.state.push_movement_event(card, "hand", "waitroom", None, "p1", false);

    assert_eq!(game.state.turn_area_movements().count(), 0);
    // The flag is only set by area moves.
    // (Not asserted here: prior state of position_change_occurred_this_turn.)
}

#[test]
fn second_move_appends_and_updates_recent_zone_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id(FILLER);
    let b = game.new_id(FILLER);

    game.state.push_movement_event(a, "deck_top", "hand", None, "p1", false);
    game.state.push_movement_event(b, "hand", "waitroom", None, "p1", false);

    // recently_* reflects the LATEST batch write: both cards, latest zone wins.
    let recent = game.state.recently_moved_cards().expect("Some");
    assert_eq!(recent.as_slice(), &[a, b]);
    assert_eq!(game.state.recently_moved_from_zone.as_deref(), Some("hand"));
    // Turn scope accumulates both.
    assert!(game.state.has_card_moved_this_turn(a));
    assert!(game.state.has_card_moved_this_turn(b));
}

#[test]
fn clear_card_movement_tracking_resets_turn_scope() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let a = game.new_id(FILLER);

    game.state.push_movement_event(a, "deck_top", "hand", None, "p1", false);
    assert!(game.state.has_card_moved_this_turn(a));

    game.state.clear_card_movement_tracking();

    assert!(!game.state.has_card_moved_this_turn(a));
    assert!(game.state.turn_movements.is_empty());
    assert!(game.state.turn_area_movements().next().is_none());
}

// ====================================================================
// Integration: real activation flow feeds the turn-scoped views.
// Proteinbar: cost discards 2 hand cards → both must be tracked this turn,
// and each discard must emit a hand->waitroom movement event.
// ====================================================================

#[test]
fn activation_discard_cost_feeds_movement_views() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id("PL!N-sd1-005-PR");
    game.state.player1.stage.stage[0] = me;

    let niji = game.id("PL!N-bp3-004-R");
    game.state.player1.waitroom.cards.push(niji);

    let f1 = game.new_id(FILLER);
    let f2 = game.new_id(FILLER);
    game.state.player1.hand.cards.push(f1);
    game.state.player1.hand.cards.push(f2);

    let events_before = game.state.turn_movements.len();

    game.activate_ability(me);
    // Proteinbar's cost is a mandatory 2-card hand discard.
    assert!(
        game.has_pending_choice(),
        "PL!N-sd1-005-PR cost discard prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard (hand cost discard)"
    );
    game.select_indices(&[0, 1]);

    // R1 UNIFIED (2026-08): cost discards paid through the choice path now
    // emit hand->waitroom events and feed cards_moved_this_turn like every
    // other move. (Previously they were invisible to all tracking views.)
    assert!(game.state.has_card_moved_this_turn(f1), "fodder 1 tracked");
    assert!(game.state.has_card_moved_this_turn(f2), "fodder 2 tracked");

    // The effect-side retrieval DOES emit an event (discard->hand).
    let retrievals = game.state.turn_movements[events_before..]
        .iter()
        .filter(|e| {
            e.source_zone == rabuka_engine::core::types::ZoneId::Discard
                && e.dest_zone == rabuka_engine::core::types::ZoneId::Hand
        })
        .count();
    if retrievals == 0 {
        let dump: Vec<String> = game.state.turn_movements[events_before..]
            .iter()
            .map(|e| {
                format!(
                    "{:?} vs {:?} / {:?} vs {:?}",
                    e.source_zone,
                    rabuka_engine::core::types::ZoneId::Discard,
                    e.dest_zone,
                    rabuka_engine::core::types::ZoneId::Hand
                )
            })
            .collect();
        panic!("PROBE retrievals=0; comparisons: {dump:#?}");
    }
    assert!(
        retrievals >= 1,
        "the waitroom->hand retrieval emits a movement event"
    );
}

/// E1 pin: when BOTH the enqueue-time snapshot and the global
/// `recently_moved_cards` batch are present (and different), a
/// `preceding_moved` count condition must read the SNAPSHOT — the batch
/// that enqueued this entry — not whatever the global batch last wrote.
/// The card_count copy of this resolution used to prefer the global.
#[test]
fn preceding_moved_count_prefers_entry_snapshot_over_global_batch() {
    use rabuka_engine::ability::condition::ConditionContext;
    use rabuka_engine::ability::queue::AbilityQueueEntry;
    use rabuka_engine::card::{Condition, ConditionCardType, ConditionCommon};
    use rabuka_engine::core::types::AbilityTrigger;
    use rabuka_engine::Arc;
    use smallvec::SmallVec;

    let db = load_real_database();
    let mut game = TestGame::new(db);
    // Entry snapshot: one LIVE card. Global batch: one MEMBER card.
    let live = game.id("PL!SP-bp4-024-L");
    let member = game.new_id(FILLER);

    let mut entry = AbilityQueueEntry {
        card_no: "PL!SP-bp4-024-L".into(),
        player_id: "p1".into(),
        ability: Arc::new(rabuka_engine::card::Ability::default()),
        ability_index: 0,
        card_id: None,
        trigger_type: AbilityTrigger::Auto,
        completed: false,
        cost_paid: false,
        cost_waived: false,
        cost_paid_index: 0,
        choice_card_no: None,
        conditional_choice: None,
        effect_started: false,
        use_limit_recorded: false,
        optional_cost_result: None,
        choice_player_id: None,
        trigger_moved_cards: Some(SmallVec::from_slice(&[live])),
        trigger_moved_typed: None,
        trigger_appeared_cards: SmallVec::new(),
        optional_moves_all_moved: None,
        pending_actions: Vec::new(),
        resolver: None,
        triggering_member_id: None,
        snapshot_movements: SmallVec::new(),
        choice_effect_text: None,
        choice_repeats_remaining: 0,
        condition_cache: SmallVec::new(),
    };
    entry.completed = false;
    game.state.ability_queue.enqueue(entry);
    assert!(game.state.ability_queue.start_next());
    game.state.set_recently_moved_cards(vec![member]);

    // Fixture sanity: both sources present and different.
    assert_eq!(
        game.state.entry_trigger_moved_cards().map(|v| v.to_vec()),
        Some(vec![live])
    );
    assert_eq!(
        game.state.recently_moved_cards().map(|v| v.to_vec()),
        Some(vec![member])
    );

    let cond = Condition::Location {
        common: Box::new(ConditionCommon {
            source: Some("preceding_moved".into()),
            card_type: Some(ConditionCardType::LiveCard),
            count: Some(1),
            operator: Some(">=".into()),
            ..Default::default()
        }),
        unit: None,
        group_reference: None,
        heart_type: None,
        state: None,
        ability_filter: None,
        sub_checks: None,
    };
    let context = ConditionContext::new(&game.state);
    assert!(
        context.evaluate_condition(&cond),
        "preceding_moved count reads the entry snapshot (live), not the global batch (member)"
    );
}
