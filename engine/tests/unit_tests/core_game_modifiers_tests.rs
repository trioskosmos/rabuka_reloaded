use rabuka_engine::core::game_modifiers::{GameModifiers, Modifier, ModifierEntry, StatChannel};

#[test]
fn effective_cost_uses_printed_base_when_unmodified() {
    let mods = GameModifiers::new();
    assert_eq!(mods.effective_cost(10, 11), 11);
    assert_eq!(mods.effective_cost(10, 0), 0);
}

#[test]
fn effective_cost_adds_positive_and_subtracts_negative_deltas() {
    let mut mods = GameModifiers::new();
    mods.add_cost_modifier(10, 5);
    assert_eq!(mods.effective_cost(10, 11), 16, "+5 on base 11 -> 16");
    mods.add_cost_modifier(10, 4);
    assert_eq!(mods.effective_cost(10, 11), 20, "+9 on base 11 -> 20");

    mods.add_cost_modifier(20, -4);
    assert_eq!(mods.effective_cost(20, 15), 11, "-4 on base 15 -> 11");
    mods.add_cost_modifier(20, -50);
    assert_eq!(mods.effective_cost(20, 15), 1, "large reduction floors at 1 (OCG min member cost)");
}

#[test]
fn effective_cost_set_override_replaces_base_without_double_counting() {
    let mut mods = GameModifiers::new();
    // Q305: 「コストは10になる」 must yield 10, NOT base(15) + 10 = 25.
    mods.set_cost_modifier(10, 10);
    assert_eq!(mods.effective_cost(10, 15), 10);

    // Additive modifiers stack on top of the set override.
    mods.add_cost_modifier(10, 5);
    assert_eq!(mods.effective_cost(10, 15), 15);
    mods.add_cost_modifier(10, -20);
    assert_eq!(mods.effective_cost(10, 15), 1, "set + negative additive floors at 1 (OCG min member cost)");
}

#[test]
fn effective_blade_and_score_replace_base_on_set_without_double_counting() {
    let mut mods = GameModifiers::new();

    // Blade: base + additive, then set override replacing base.
    assert_eq!(mods.effective_blade(1, 3), 3);
    mods.add_blade_modifier(1, 2);
    assert_eq!(mods.effective_blade(1, 3), 5);
    mods.set_blade_modifier(1, 4);
    assert_eq!(mods.effective_blade(1, 3), 6, "set(4) + additive(2) = 6, not base(3)+6");
    mods.add_blade_modifier(1, -10);
    assert_eq!(mods.effective_blade(1, 3), 0, "u8 variant floors at 0");
    assert_eq!(mods.effective_blade_signed(1, 3), -4, "signed variant preserves negative value");

    // Score: base + additive, then set override replacing base.
    assert_eq!(mods.effective_score(2, 5), 5);
    mods.add_score_modifier(2, 1);
    assert_eq!(mods.effective_score(2, 5), 6);
    mods.set_score_modifier(2, 2);
    assert_eq!(mods.effective_score(2, 5), 3, "set(2) + additive(1) = 3, not base(5)+3");
}

#[test]
fn typed_modifier_maps_add_and_set_across_all_stat_channels() {
    let mut mods = GameModifiers::new();

    mods.apply_stat_modifier(StatChannel::Blade, 1, Modifier::Add(2));
    assert_eq!(mods.effective_blade(1, 3), 5);
    mods.apply_stat_modifier(StatChannel::Blade, 1, Modifier::Set(4));
    assert_eq!(mods.effective_blade(1, 3), 6);

    mods.apply_stat_modifier(StatChannel::Score, 2, Modifier::Add(1));
    mods.apply_stat_modifier(StatChannel::Score, 2, Modifier::Set(2));
    assert_eq!(mods.effective_score(2, 5), 3);

    mods.apply_stat_modifier(StatChannel::Cost, 3, Modifier::Add(-1));
    mods.apply_stat_modifier(StatChannel::Cost, 3, Modifier::Set(4));
    assert_eq!(mods.effective_cost(3, 9), 3);

    assert_eq!(Modifier::Add(2).apply_to(3), 5);
    assert_eq!(Modifier::Set(4).apply_to(3), 4);
    assert_eq!(ModifierEntry::from(Modifier::Set(4)), ModifierEntry { additive: 0, set: 4 });
}

#[test]
fn clear_set_keeps_additive_and_reports_empty_entry() {
    let mut entry = ModifierEntry { additive: 2, set: 4 };
    assert!(!entry.clear_set(), "additive survives set expiry");
    assert_eq!(entry, ModifierEntry { additive: 2, set: 0 });

    let mut entry = ModifierEntry { additive: 0, set: 4 };
    assert!(entry.clear_set(), "empty entry can be dropped from its map");
}
