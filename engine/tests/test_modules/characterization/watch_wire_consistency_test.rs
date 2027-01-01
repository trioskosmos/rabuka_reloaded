//! Parser-owned subscription gate: every `自動` ability in the bytecode
//! carries a non-empty `subscriptions` list and a `multiplicity` tag; non-auto
//! abilities carry neither.

#[cfg(feature = "bytecode_abilities")]
mod watch_wire_consistency {
    use crate::helpers::load_real_database;
    use rabuka_engine::ability::vm::{ability_count, get_ability};
    use rabuka_engine::card::{Multiplicity, Subscription, SubscriptionKind};
    use rabuka_engine::triggers::TriggerKind;

    #[test]
    fn every_auto_ability_has_parser_stamped_subscriptions() {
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
                    !ability.subscriptions.is_empty(),
                    "ability #{index}: auto ability missing subscriptions"
                );
                assert!(
                    !ability.subscription_mask().is_empty(),
                    "ability #{index}: auto ability has empty subscription mask"
                );
                assert!(
                    matches!(ability.multiplicity, Multiplicity::Once | Multiplicity::PerMatch),
                    "ability #{index}: invalid multiplicity"
                );
            } else {
                assert!(
                    ability.subscriptions.is_empty(),
                    "ability #{index}: non-auto ability carries subscriptions"
                );
            }
        }
        assert!(auto_count > 0, "no auto abilities in the bytecode");
    }

    /// Golden pin: the parser's explicit subscription list for the deck-refresh
    /// watcher (`PL!HS-bp8-001-P`, 花帆) decodes with its from/to zone fields.
    #[test]
    fn zone_change_subscriptions_keep_from_to_and_self_only() {
        let db = load_real_database();
        let cid = db.get_card_id("PL!HS-bp8-001-P").expect("card in db");
        let card = db.get_card(cid).expect("card resolves");
        let auto = card
            .abilities
            .iter()
            .map(|ar| ar.resolve())
            .find(|ab| ab.has_trigger(TriggerKind::Auto))
            .expect("auto ability");
        assert!(auto.subscriptions.contains(&Subscription {
            kind: SubscriptionKind::CardMoved,
            from: Some(rabuka_engine::ability::enums::ZoneId::Discard),
            to: Some(rabuka_engine::ability::enums::ZoneId::Deck),
            self_only: false,
            role: None,
        }));
    }
}
