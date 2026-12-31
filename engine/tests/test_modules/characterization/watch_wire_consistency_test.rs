//! Parser-owned watch subscription gate: every `自動` ability in the bytecode
//! carries a stamped `WatchEvent` and a non-empty `WatchMask`; non-auto
//! abilities carry neither.

#[cfg(feature = "bytecode_abilities")]
mod watch_wire_consistency {
    use rabuka_engine::ability::vm::{ability_count, get_ability};
    use rabuka_engine::card::WatchEvent;
    use rabuka_engine::triggers::TriggerKind;

    #[test]
    fn every_auto_ability_has_a_parser_stamped_watch_event() {
        let total = ability_count();
        assert!(total > 0, "bytecode ability store is empty");
        let mut auto_count = 0;
        for index in 0..total {
            let Some(ability) = get_ability(index).ok() else {
                continue;
            };
            if ability.has_trigger(TriggerKind::Auto) {
                auto_count += 1;
                assert!(
                    ability.watch_event != Some(WatchEvent::NotAuto),
                    "ability #{index}: auto ability missing watch_event"
                );
                assert!(
                    !ability.watch_mask().is_empty(),
                    "ability #{index}: auto ability has empty watch_mask"
                );
            } else {
                assert_eq!(
                    ability.watch_event, None,
                    "ability #{index}: non-auto ability carries a watch_event"
                );
            }
        }
        assert!(auto_count > 0, "no auto abilities in the bytecode");
    }
}
