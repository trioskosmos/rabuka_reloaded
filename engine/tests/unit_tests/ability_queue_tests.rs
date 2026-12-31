// Relocated from src/: these names used to arrive via `use super::*;`,
// which also pulled in the owning module's own `use` list. A glob on the
// module does not re-export those, so they are imported here explicitly.
use rabuka_engine::Arc;
use rabuka_engine::ability::types::*;
use rabuka_engine::card::*;
use smallvec::SmallVec;


use rabuka_engine::ability::queue::*;

    use rabuka_engine::game_state::AbilityTrigger;

    fn make_entry(card_no: &str, player_id: &str) -> AbilityQueueEntry {
        AbilityQueueEntry {
            card_no: card_no.into(),
            player_id: player_id.into(),
            ability: Arc::new(Ability::default()),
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
            trigger_moved_cards: None,
            trigger_moved_typed: None,
            trigger_appeared_cards: SmallVec::new(),
            pending_actions: Vec::new(),
            resolver: None,
            triggering_member_id: None,
            snapshot_movements: SmallVec::new(),
            choice_effect_text: None,
            choice_repeats_remaining: 0,
            optional_moves_all_moved: None,
            condition_cache: SmallVec::new(),
        }
    }

    /// A stand-in prompt. Tests here are about queue state, not about the
    /// shape of a choice, so they share one fixture rather than each spelling
    /// out the same eight fields.
    fn test_choice() -> Choice {
        Choice::SelectTarget {
            target: "test".into(),
            description: "test".into(),
            description_en: None,
            description_ja: None,
            allow_skip: false,
            options: None,
        }
    }

    #[test]
    fn queue_starts_idle() {
        let q = AbilityQueue::new();
        assert!(q.is_idle());
        assert!(q.is_empty());
        assert!(q.is_waiting_for_choice().is_none());
    }

    #[test]
    fn start_next_skips_completed() {
        let mut q = AbilityQueue::new();
        let mut e1 = make_entry("card_1", "p1");
        e1.completed = true;
        q.enqueue(e1);
        q.enqueue(make_entry("card_2", "p1"));

        assert!(q.start_next());
        assert!(matches!(q.state, QueueState::PayingCost { entry_index: 1 }));
    }

    #[test]
    fn start_next_refuses_when_busy() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        assert!(q.start_next());
        assert!(!q.start_next());
    }

    #[test]
    fn complete_returns_to_idle() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        q.start_next();
        q.complete_current();
        assert!(q.is_idle());
    }

    #[test]
    fn complete_marks_entry_completed() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        q.start_next();
        q.complete_current();
        assert!(q.get_entry(0).unwrap().completed);
    }

    #[test]
    fn pause_and_resume_choice() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        q.start_next();

        q.pause_for_choice(test_choice());
        assert!(q.is_waiting_for_choice().is_some());
        assert!(matches!(q.state, QueueState::WaitingForChoice { .. }));

        q.resume_with_choice();
        assert!(matches!(q.state, QueueState::ExecutingEffect { .. }));
    }

    #[test]
    fn complete_sets_choice_player_id() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        q.start_next();

        q.pause_for_choice(test_choice());

        let entry = q.get_entry(0).unwrap();
        assert_eq!(entry.choice_player_id.as_deref(), Some("p1"));
    }

    #[test]
    fn sequential_complete_advances_index() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        q.enqueue(make_entry("card_2", "p1"));
        q.start_next();
        q.complete_current();
        assert!(q.start_next());
        assert!(matches!(q.state, QueueState::PayingCost { entry_index: 1 }));
    }

    #[test]
    fn all_completed_returns_idle() {
        let mut q = AbilityQueue::new();
        let mut e1 = make_entry("card_1", "p1");
        e1.completed = true;
        q.enqueue(e1);
        q.enqueue(make_entry("card_2", "p1"));
        q.start_next();
        q.complete_current();
        assert!(!q.start_next());
        assert!(q.is_idle());
    }

    #[test]
    fn auto_ability_choice_returns_to_idle() {
        let mut q = AbilityQueue::new();
        q.pause_for_auto_ability_choice(test_choice());
        assert!(q.is_waiting_for_choice().is_some());
        q.resume_with_choice();
        assert!(q.is_idle());
    }

    #[test]
    fn constant_context_preserves_a_paused_choice_and_scan_index() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        assert!(q.start_next());
        q.pause_for_choice(test_choice());

        let paused_state = q.get_state().clone();
        let paused_dump = q.dump_state();
        q.push_constant_context("p2".into());
        assert_eq!(q.len(), 2);
        assert!(matches!(
            q.get_state(),
            QueueState::ExecutingEffect { entry_index: 1 }
        ));

        q.pop_constant_context();
        assert_eq!(q.get_state(), &paused_state);
        assert_eq!(q.len(), 1);
        assert_eq!(q.dump_state(), paused_dump);
        assert!(q.take_waiting_choice().is_some());
        assert_eq!(&*q.current_entry().unwrap().card_no, "card_1");
    }

    #[test]
    fn nested_constant_contexts_restore_the_outer_context_then_the_pause() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        assert!(q.start_next());
        q.pause_for_choice(test_choice());
        let paused_state = q.get_state().clone();

        q.push_constant_context("p1".into());
        q.push_constant_context("p2".into());
        assert_eq!(q.len(), 3);
        assert!(matches!(
            q.get_state(),
            QueueState::ExecutingEffect { entry_index: 2 }
        ));

        q.pop_constant_context();
        assert_eq!(q.len(), 2);
        assert!(matches!(
            q.get_state(),
            QueueState::ExecutingEffect { entry_index: 1 }
        ));

        q.pop_constant_context();
        assert_eq!(q.len(), 1);
        assert_eq!(q.get_state(), &paused_state);
    }

    #[test]
    fn clear_discards_a_saved_constant_context() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        assert!(q.start_next());
        q.pause_for_choice(test_choice());
        q.push_constant_context("p2".into());

        q.clear();

        assert!(q.is_idle());
        assert!(q.is_empty());
        q.pop_constant_context();
        assert!(q.is_idle());
        assert!(q.is_empty());
    }

    #[test]
    fn has_entry_with_id_detects_duplicates() {
        let mut q = AbilityQueue::new();
        q.enqueue(make_entry("card_1", "p1"));
        // Entries no longer carry a prebuilt id, so the identity is rebuilt
        // from card_no + ability_index + trigger_type.
        let hit = AbilityId::from_parts("card_1", 0, &AbilityTrigger::Auto);
        let miss = AbilityId::from_parts("card_99", 0, &AbilityTrigger::Auto);
        assert!(q.has_entry_with_id(&hit));
        assert!(!q.has_entry_with_id(&miss));
    }

    #[test]
    fn clone_from_reset_covers_every_entry_field() {
        use rabuka_engine::ability::resolver::AbilityResolver;
        use rabuka_engine::core::card::{Condition, ConditionCommon};
        use rabuka_engine::core::types::{MovementEvent, MovedCard, ZoneId};

        // §4.1: `clone_from_reset`'s manual field-by-field restore is a
        // silent state-loss point on journal rollback.
        // An exhaustive struct literal (no `..`) forces this fixture to be
        // updated when `AbilityQueueEntry` gains a field; the Debug comparison
        // then fails if the new field was forgotten by `clone_from_reset`.
        let source = AbilityQueueEntry {
            card_no: "src_card".into(),
            player_id: "p2".into(),
            ability: Arc::new(Ability::default()),
            ability_index: 3,
            card_id: Some(77),
            trigger_type: AbilityTrigger::Activation,
            completed: true,
            cost_paid: true,
            cost_waived: true,
            cost_paid_index: 2,
            choice_card_no: Some(ChoiceRoute::PayOptionalCost),
            conditional_choice: Some(ConditionalChoice::Str("opt".into())),
            effect_started: true,
            use_limit_recorded: true,
            optional_cost_result: Some(false),
            optional_moves_all_moved: Some(true),
            choice_player_id: Some("p1".into()),
            trigger_moved_cards: Some(SmallVec::from_slice(&[11, 22])),
            trigger_moved_typed: Some(SmallVec::from_vec(vec![MovedCard {
                card_id: 11,
                owner_seat: Some(1),
                from: ZoneId::DeckTop,
                to: ZoneId::Hand,
            }])),
            trigger_appeared_cards: SmallVec::from_slice(&[33]),
            snapshot_movements: SmallVec::from_vec(vec![MovementEvent {
                moved_card_id: 44,
                source_zone: ZoneId::Hand,
                dest_zone: ZoneId::Stage,
                owner_seat: Some(0),
                cause_card_id: Some(55),
                cause_player_id: "p1".into(),
                effect_only: true,
                timestamp: 7,
            }]),
            pending_actions: vec![AbilityEffect::default()],
            resolver: Some(Box::new(AbilityResolver::new(
                Arc::new(CardDatabase::default()),
                Some(9),
            ))),
            triggering_member_id: Some(66),
            choice_effect_text: Some("effect".into()),
            choice_repeats_remaining: 4,
            condition_cache: SmallVec::from_vec(vec![(
                Condition::AlwaysTrue {
                    common: Box::new(ConditionCommon::default()),
                },
                true,
            )]),
        };
        let mut target = make_entry("dst_card", "p1");
        target.clone_from_reset(&source);
        assert_eq!(format!("{:?}", target), format!("{:?}", source));
        assert!(Arc::ptr_eq(&target.ability, &source.ability));
    }
