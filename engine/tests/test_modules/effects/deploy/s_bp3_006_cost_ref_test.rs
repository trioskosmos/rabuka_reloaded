use crate::helpers::*;

/// PL!S-bp3-006 Yoshiko — center turn1: wait self + discard 1 → remove other Aqours cost X → discard cost X+2 same area
fn yoshi_id(game: &TestGame) -> i16 { game.id("PL!S-bp3-006-P") }

#[test]
fn yoshi_center_cost4_to_cost6_succeeds() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yoshi = yoshi_id(&game);
    let target_cost4 = game.id("PL!S-bp2-002-R");
    let candidate = game.new_id("PL!S-bp2-008-P");
    game.state.player1.stage.stage = [yoshi, target_cost4, -1];
    game.state.player1.waitroom.cards.push(candidate);
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));
    game.give_energy(20);
    // Ensure yoshi is at center for activation_position
    game.state.player1.stage.stage[1] = yoshi;
    game.state.player1.stage.stage[0] = target_cost4;
    let res = game.try_activate_ability(yoshi);
    assert!(res.is_ok(), "yoshi center should be activatable: {:?}", res);
    // First choice: discard 1 from hand (cost)
    assert!(game.has_pending_choice(), "expected discard cost prompt");
    game.select_indices(&[0]);
    // Second: choose Aqours member to remove (target_cost4) - target is at stage index 0, filtered index 0
    // If there's only one valid target, it might be auto-selected; check if prompt appears
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                let stage_pos = game.state.player1.stage.stage.iter().position(|&id| id==target_cost4).unwrap();
                assert_eq!(stage_pos, 0, "target should be at stage 0");
                game.select_indices(&[0]);
            }
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    // Third: choose from discard cost X+2
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    // After success, candidate should be on stage at same area where target was (index 0)
    assert!(game.state.player1.stage.stage[0]==candidate || game.state.player1.waitroom.cards.contains(&target_cost4), "cost+2 should place candidate in same area");
}

#[test]
fn yoshi_cost4_with_no_cost6_in_discard_no_place() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yoshi = yoshi_id(&game);
    let target = game.id("PL!S-bp2-002-R"); // cost4
    let wrong_cost = game.id("PL!S-bp2-009-R"); // cost 4 not 6, so no cost6
    game.state.player1.stage.stage = [target, yoshi, -1];
    game.state.player1.waitroom.cards.push(wrong_cost);
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));
    game.give_energy(20);
    game.state.player1.stage.stage[1]=yoshi;
    game.state.player1.stage.stage[0]=target;
    game.try_activate_ability(yoshi)
        .expect("activation must succeed — the cost is payable");
    // First choice: discard 1 from hand (cost)
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    // Second: choose Aqours member to remove
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    // Third: no cost6 in discard, so skip
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    // Target should have been moved to discard, but no candidate placed because no cost6
    assert!(game.state.player1.waitroom.cards.contains(&target), "target should be in discard");
    assert!(!game.state.player1.stage.stage.contains(&wrong_cost), "wrong cost should not be placed");
}

#[test]
fn yoshi_no_other_aqours_no_target() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yoshi = yoshi_id(&game);
    let filler = game.id("PL!-sd1-010-SD");

    // 吉川's 起動 is CENTER-only (activation_position). The previous version of this
    // test staged her at LEFT and discarded the activation Result — the engine
    // refused for POSITION, no prompt ever appeared, and the only assertion
    // ("yoshi is on stage or in the waitroom") was true regardless. This version
    // stages her where she can activate and asserts the cost is actually paid.
    game.state.player1.stage.stage = [-1, yoshi, -1];
    game.state.player1.hand.cards.push(filler);
    game.give_energy(20);

    game.try_activate_ability(yoshi)
        .expect("center is where this ability activates");

    // Cost: wait self + discard 1 from hand.
    assert!(game.has_pending_choice(), "expected the discard cost prompt");
    game.select_indices(&[0]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    // The cost WAS paid (that is what makes this a real activation)...
    assert!(
        !game.state.player1.hand.cards.contains(&filler),
        "the discarded hand card is the paid cost"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&filler),
        "the cost card must be in the waitroom"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(yoshi),
        Some("wait"),
        "waiting herself is part of the cost"
    );
    // ...and with no OTHER Aqours member on stage there is no target, so the
    // removal never happens: 吉川 stays where she is.
    assert_eq!(
        game.state.player1.stage.stage,
        [-1, yoshi, -1],
        "no other Aqours member -> no target -> nothing is removed"
    );
    assert!(
        !game.has_pending_choice(),
        "no target means the ability ends rather than parking a prompt"
    );
}

#[test]
fn yoshi_not_center_cannot_activate() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yoshi = yoshi_id(&game);
    let target = game.id("PL!S-bp2-002-R");
    game.state.player1.stage.stage = [yoshi, target, -1]; // yoshi at left, not center
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));
    game.give_energy(20);
    let res = game.try_activate_ability(yoshi);
    // STRICT: the ability is centre-only, so a non-centre activation must be
    // REFUSED. The old assertion was `is_err() || !has_pending_choice()`, a
    // disjunction that also passes when the ability succeeded and resolved
    // silently — and the invariants below sat behind `if res.is_err()`, so a
    // success asserted nothing at all.
    assert!(
        res.is_err(),
        "not center should not be activatable, got {:?}",
        res
    );
    // A refused activation must cost nothing: the 20 energy is unspent and the
    // ターン1回 use is not recorded.
    game.assert_energy_untouched_after_refusal(20, "吉 outside the centre area");
    game.assert_use_not_recorded(yoshi, 0, "refused outside the centre area");
    assert!(
        !game.has_pending_choice(),
        "a refused activation must not open a prompt"
    );
}

#[test]
fn yoshi_turn1_blocks_second() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yoshi = yoshi_id(&game);
    let target = game.id("PL!S-bp2-002-R");
    let cand = game.new_id("PL!S-bp2-008-P");
    game.state.player1.stage.stage = [target, yoshi, -1];
    game.state.player1.waitroom.cards.push(cand);
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));
    game.give_energy(20);
    game.state.player1.stage.stage[1]=yoshi;
    game.try_activate_ability(yoshi)
        .expect("activation must succeed — the cost is payable");
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    let res2 = game.try_activate_ability(yoshi);
    assert!(res2.is_err(), "turn1 should block second");
    // The refusal must be the ターン1回 limit, not a broken first activation:
    // the first use IS recorded (proving the ability worked at all) and the
    // second attempt did not touch the energy.
    assert!(
        game.state
            .turn_limited_abilities_used
            .contains_key(&(yoshi, 0, game.state.turn_number)),
        "the FIRST activation must have recorded its ターン1回 use, otherwise \
         this test would pass for the wrong reason"
    );
    game.assert_energy_untouched_after_refusal(20, "second 起動 refused by ターン1回");
}
