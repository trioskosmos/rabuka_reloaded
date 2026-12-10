use crate::helpers::*;
use rabuka_engine::ability::util::compute_play_cost;
use rabuka_engine::zones::MemberArea;

/// Cost reduction applies to no-ability members (4 → 3).
#[test]
fn abilityless_member_play_cost_reduction_applies_to_no_ability_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD"); // no abilities, cost 4

    let chika_cost = game.db.get_card(chika).unwrap().cost.unwrap_or(0) as usize;
    let filler_cost = game.db.get_card(filler).unwrap().cost.unwrap_or(0) as usize;
    assert_eq!(filler_cost, 4, "Filler cost 4");

    game.state.player1.hand.cards.push(chika);
    game.give_energy(chika_cost + filler_cost + 5);
    game.play_to_stage(chika, rabuka_engine::zones::MemberArea::Center);
    // Chika's play raises no prompt; fail loudly if that ever changes.
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count();
    game.state.player1.hand.cards.push(filler);
    game.play_to_stage(filler, rabuka_engine::zones::MemberArea::LeftSide);
    let energy_after = game.state.player1.energy_zone.active_count();

    assert_eq!(energy_before - energy_after, 3, "Cost 4 reduced to 3");
}

/// Cost reduction does NOT apply to members WITH abilities.
#[test]
fn abilityless_member_play_no_reduction_for_member_with_ability() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let has_ability = game.id("PL!SP-PR-003-PR"); // has 登場 ability

    let chika_cost = game.db.get_card(chika).unwrap().cost.unwrap_or(0) as usize;
    let target_cost = game.db.get_card(has_ability).unwrap().cost.unwrap_or(0) as usize;

    game.state.player1.hand.cards.push(chika);
    game.give_energy(chika_cost + target_cost + 5);
    game.play_to_stage(chika, rabuka_engine::zones::MemberArea::Center);
    // Chika's play raises no prompt; fail loudly if that ever changes.
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count();
    game.state.player1.hand.cards.push(has_ability);
    game.play_to_stage(has_ability, rabuka_engine::zones::MemberArea::LeftSide);
    let energy_after = game.state.player1.energy_zone.active_count();

    assert_eq!(
        energy_before - energy_after,
        target_cost as u8,
        "Full cost paid — no reduction"
    );
}

/// Cost reduction applies to no-ability members regardless of cost.
#[test]
fn abilityless_member_play_cost_four_pays_three_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let no_ability = game.id("PL!-sd1-010-SD"); // cost 4, no abilities

    let chika_cost = game.db.get_card(chika).unwrap().cost.unwrap_or(0) as usize;

    game.state.player1.hand.cards.push(chika);
    game.give_energy(chika_cost + 4 + 5);
    game.play_to_stage(chika, rabuka_engine::zones::MemberArea::Center);
    // Chika's play raises no prompt; fail loudly if that ever changes.
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count();
    game.state.player1.hand.cards.push(no_ability);
    game.play_to_stage(no_ability, rabuka_engine::zones::MemberArea::LeftSide);
    let energy_after = game.state.player1.energy_zone.active_count();

    assert_eq!(energy_before - energy_after, 3, "Cost 4 reduced to 3");
}

/// Two Chikas stack reduction (4 → 2, not 3).
#[test]
fn abilityless_member_play_cost_reduction_stacks() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let chika2 = game.id("PL!S-bp5-001-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD"); // cost 4, no abilities

    let chika_cost = game.db.get_card(chika).unwrap().cost.unwrap_or(0) as usize;

    game.state.player1.hand.cards.push(chika);
    game.state.player1.hand.cards.push(chika2);
    game.give_energy(chika_cost * 2 + 4 + 5);
    game.play_to_stage(chika, rabuka_engine::zones::MemberArea::Center);
    // Chika's play raises no prompt; fail loudly if that ever changes.
    game.drain_choices_strict(&[], &[]);
    game.play_to_stage(chika2, rabuka_engine::zones::MemberArea::LeftSide);
    // Chika's play raises no prompt; fail loudly if that ever changes.
    game.drain_choices_strict(&[], &[]);

    let energy_before = game.state.player1.energy_zone.active_count();
    game.state.player1.hand.cards.push(filler);
    game.play_to_stage(filler, rabuka_engine::zones::MemberArea::RightSide);
    let energy_after = game.state.player1.energy_zone.active_count();

    assert_eq!(energy_before - energy_after, 2, "Cost 4 reduced by 2 → 2");
}

// ---------------------------------------------------------------------------
// idx 136 scanner-credit branches: the 常時 token (`recalculate_constants`)
// inline in each direct body, with compute-cost probes. The payment walks
// above already pin the behaviour; these pin the constant-pass observables
// (and probe the suspected owner-keying wart: the aura is Chika's, the
// TARGET is the no-ability hand card — payment reads the aura, the
// modifier map must not land on Chika herself).
// ---------------------------------------------------------------------------

/// Fire: staged Chika discounts a no-ability hand member by exactly 1 at
/// both the compute and payment layers; neither card carries a constant
/// cost modifier (the discount is play-time, keyed on the aura owner).
#[test]
fn chika_constant_discount_fires_on_no_ability_hand_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD"); // cost 4, no abilities

    game.state.player1.hand.cards.push(chika);
    game.give_energy(20);
    game.play_to_stage(chika, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    game.state.player1.hand.cards.push(filler);

    game.state.recalculate_constants();
    assert_eq!(
        compute_play_cost(&game.state, filler, &game.db),
        3,
        "compute: 4 - 1 (Chika's constant aura)"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(filler),
        0,
        "probe: the discounted member carries no constant cost modifier"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(chika),
        0,
        "probe: Chika herself must not carry the -1 (aura owner != target)"
    );

    let energy_before = game.state.player1.energy_zone.active_count();
    game.play_to_stage(filler, MemberArea::LeftSide);
    let energy_after = game.state.player1.energy_zone.active_count();
    assert_eq!(energy_before - energy_after, 3, "payment: 4 reduced to 3");
}

/// No-fire: a hand member WITH abilities gets no discount.
#[test]
fn chika_constant_discount_skips_members_with_abilities() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let target = game.id("PL!SP-PR-003-PR"); // has 登場 ability

    game.state.player1.hand.cards.push(chika);
    game.give_energy(30);
    game.play_to_stage(chika, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    game.state.player1.hand.cards.push(target);

    game.state.recalculate_constants();
    let printed = game.db.get_card(target).unwrap().cost.unwrap_or(0);
    assert_eq!(
        compute_play_cost(&game.state, target, &game.db),
        printed,
        "ability_filter=no_ability: ability carriers pay printed cost"
    );
}

/// No-fire: Chika only in hand (not staged) grants nothing.
#[test]
fn chika_constant_discount_requires_chika_on_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(chika);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(20);

    game.state.recalculate_constants();
    assert_eq!(
        compute_play_cost(&game.state, filler, &game.db),
        4,
        "source not staged: no discount"
    );
}

/// Revocation: once Chika leaves the stage, the discount disappears.
#[test]
fn chika_constant_discount_revokes_when_chika_leaves_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id("PL!S-bp5-001-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(chika);
    game.give_energy(20);
    game.play_to_stage(chika, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    game.state.player1.hand.cards.push(filler);
    game.state.recalculate_constants();
    assert_eq!(compute_play_cost(&game.state, filler, &game.db), 3, "discount live");

    // Chika leaves the stage to the waitroom; constants recompute.
    game.state.player1.stage.stage[MemberArea::Center as usize] = -1;
    game.state.player1.waitroom.cards.push(chika);
    game.state.recalculate_constants();
    assert_eq!(
        compute_play_cost(&game.state, filler, &game.db),
        4,
        "Chika off stage: discount revoked"
    );
}
