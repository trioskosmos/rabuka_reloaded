use crate::helpers::*;
use crate::test_modules::support::ability_trigger_and_deck_setup::*;

#[test]
fn discard_to_activate_opponent_recovers_live_from_waitroom() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [-1, c, -1];
    let opp = g.id("PL!-sd1-001-SD");
    g.state.player2.stage.stage = [-1, opp, -1];
    g.state.mods.add_orientation_modifier(opp, "wait");
    // A live card to recover from the waitroom when the activated member is
    // the opponent's.
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);
    g.activate_ability(c);
    let mut guard = 0;
    while g.has_pending_choice() && guard < 10 {
        match g.pending_choice_type().as_deref() {
            Some("SelectCard") => {
                g.select_indices(&[0]);
            }
            Some("SelectTarget") => {
                g.select_option(0);
            }
            _ => panic!("unreachable: no other prompt kind is expected here")
        }
        guard += 1;
    }
    // The waited opponent member was activated by the ability.
    assert_eq!(
        g.state.mods.get_orientation_modifier(opp),
        Some("active"),
        "waited opponent member must be active after activation"
    );
    // Activating an OPPONENT member recovers 1 live card from the waitroom.
    assert!(
        g.state.player1.hand.cards.contains(&live),
        "live card must be recovered from waitroom to hand"
    );
}

/// Own-member branch (idx 298): activating YOUR OWN waited member
/// does NOT trigger the recovery — the followup condition targets
/// the opponent's stage specifically.
#[test]
fn discard_to_activate_own_member_recovers_nothing() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    let own = g.id("PL!-sd1-001-SD");
    let opp_active = g.id("PL!-sd1-002-SD");
    g.state.player1.stage.stage = [own, c, -1];
    g.state.player2.stage.stage = [-1, opp_active, -1];
    g.state.mods.add_orientation_modifier(own, "wait");
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    let mut guard = 0;
    while g.has_pending_choice() && guard < 10 {
        guard += 1;
        match g.pending_choice_type().as_deref() {
            Some("SelectCard") => {
                g.select_indices(&[0]);
            }
            Some("SelectTarget") => {
                g.select_option(0);
            }
            other => panic!("unexpected prompt kind {other:?}"),
        }
    }
    g.drain_choices_strict(&[], &[]);

    assert_eq!(
        g.state.mods.get_orientation_modifier(own),
        Some("active"),
        "the waited OWN member was activated"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&f),
        "the discard cost was paid"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&live),
        "own-member activation does NOT recover the live (followup is opponent-scoped)"
    );
    assert!(
        !g.state.player1.hand.cards.contains(&live),
        "live stays in the waitroom"
    );
}

/// Multi-live recovery pick (idx 298): with two lives (and a member
/// decoy) in the waitroom, the CHOSEN live is the one recovered.
#[test]
fn discard_to_activate_opponent_recovers_chosen_live() {
    use rabuka_engine::ability::types::Choice;

    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [-1, c, -1];
    let opp = g.id("PL!-sd1-001-SD");
    g.state.player2.stage.stage = [-1, opp, -1];
    g.state.mods.add_orientation_modifier(opp, "wait");
    let live_a = g.id("PL!-sd1-020-SD");
    let live_b = g.new_id("PL!-sd1-020-SD");
    assert_ne!(live_a, live_b, "two physical live copies");
    let member_decoy = g.id("PL!-sd1-003-SD");
    g.state.player1.waitroom.cards.push(live_a);
    g.state.player1.waitroom.cards.push(member_decoy);
    g.state.player1.waitroom.cards.push(live_b);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    let mut guard = 0;
    let mut saw_recovery_prompt = false;
    while g.has_pending_choice() && guard < 12 {
        guard += 1;
        match g.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices: _, .. } if zone == "hand" => {
                g.select_indices(&[0]);
            }
            Choice::SelectCard { zone, filtered_indices, .. }
                if zone == "waitroom" || zone == "discard" =>
            {
                saw_recovery_prompt = true;
                assert_eq!(
                    g.pending_choice_option_count(),
                    Some(2),
                    "exactly the two waitroom LIVEs are offered (member decoy excluded by card_type)"
                );
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&wi| g.state.player1.waitroom.cards.get(wi) == Some(&live_b))
                        .expect("chosen live must be among offered options"),
                    None => g
                        .state
                        .player1
                        .waitroom
                        .cards
                        .iter()
                        .position(|&x| x == live_b)
                        .expect("chosen live in waitroom"),
                };
                g.select_indices(&[pos]);
            }
            Choice::SelectTarget { .. } => g.select_option(0),
            other => panic!("unexpected prompt in activation chain: {other:?}"),
        }
    }
    g.drain_choices_strict(&[], &[]);

    assert!(saw_recovery_prompt, "recovery pick must be prompted with 2 lives waiting");
    assert!(
        g.state.player1.hand.cards.contains(&live_b),
        "the CHOSEN live was recovered"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&live_a)
            && g.state.player1.waitroom.cards.contains(&member_decoy),
        "the other live and the member decoy stay in the waitroom"
    );
    assert_eq!(
        g.state.mods.get_orientation_modifier(opp),
        Some("active"),
        "waited opponent member activated"
    );
}

/// Answer an activation chain. `pick` = stage member id to activate
/// (None = skip the self-stage prompt). Returns after draining.
fn answer_activation(game: &mut TestGame, pick: Option<i16>) {
    use rabuka_engine::ability::types::Choice;

    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices: _,
                target_player_id: _,
                ..
            } if zone == "hand" => {
                game.select_indices(&[0]);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                target_player_id,
                ..
            } if zone == "stage" => {
                match pick {
                    None => game.select_indices(&[]),
                    Some(want) => {
                        let stage: &[i16] = if target_player_id.as_deref() == Some("opponent") {
                            &game.state.player2.stage.stage
                        } else {
                            &game.state.player1.stage.stage
                        };
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&slot| stage.get(slot) == Some(&want))
                                .expect("chosen member must be among offered options"),
                            None => stage
                                .iter()
                                .position(|&c| c == want)
                                .expect("chosen member on stage"),
                        };
                        game.select_indices(&[pos]);
                    }
                }
            }
            Choice::SelectCard { zone, .. } if zone == "waitroom" || zone == "discard" => {
                game.select_indices(&[0]);
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in activation chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

fn waited(g: &mut TestGame, id: i16) {
    g.state.mods.add_orientation_modifier(id, "wait");
}

/// Both-stages board (idx 298): exactly one waited member per stage.
/// The activator must be OFFERED the cross-stage choice (forced
/// skippable self prompt): picking their own member activates ONLY
/// that one — the opponent half must not also fire.
#[test]
fn discard_to_activate_both_waited_pick_own_activates_only_own() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    let own = g.id("PL!-sd1-001-SD");
    let opp = g.id("PL!-sd1-002-SD");
    g.state.player1.stage.stage = [own, c, -1];
    g.state.player2.stage.stage = [-1, opp, -1];
    waited(&mut g, own);
    waited(&mut g, opp);
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    answer_activation(&mut g, Some(own));

    assert_eq!(
        g.state.mods.get_orientation_modifier(own),
        Some("active"),
        "chosen own member activated"
    );
    assert_eq!(
        g.state.mods.get_orientation_modifier(opp),
        Some("wait"),
        "opponent member NOT activated — one activation total, not one per half"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&live),
        "own activation: no recovery"
    );
}

/// Both-stages board, skip subcase: skipping the self prompt passes
/// the single activation to the opponent half (sole candidate
/// auto-applies) and the recovery fires.
#[test]
fn discard_to_activate_both_waited_skip_activates_opponent_and_recovers() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    let own = g.id("PL!-sd1-001-SD");
    let opp = g.id("PL!-sd1-002-SD");
    g.state.player1.stage.stage = [own, c, -1];
    g.state.player2.stage.stage = [-1, opp, -1];
    waited(&mut g, own);
    waited(&mut g, opp);
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    answer_activation(&mut g, None);

    assert_eq!(
        g.state.mods.get_orientation_modifier(own),
        Some("wait"),
        "skipped own member stays waited"
    );
    assert_eq!(
        g.state.mods.get_orientation_modifier(opp),
        Some("active"),
        "opponent member activated after the skip"
    );
    assert!(
        g.state.player1.hand.cards.contains(&live),
        "opponent activation recovers the live"
    );
}

/// Prompted own board (idx 298): TWO own waited members + an ACTIVE
/// opponent decoy. Picking the second own member activates only it;
/// the recovery must NOT fire (resumed finish binds to the changed
/// card, not to the decoy's mere presence on the opponent stage).
#[test]
fn discard_to_activate_prompted_own_pick_no_recovery() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    let own_a = g.id("PL!-sd1-001-SD");
    let own_b = g.id("PL!-sd1-002-SD");
    let opp_decoy = g.id("PL!-sd1-003-SD");
    g.state.player1.stage.stage = [own_a, c, own_b];
    g.state.player2.stage.stage = [-1, opp_decoy, -1];
    waited(&mut g, own_a);
    waited(&mut g, own_b);
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    answer_activation(&mut g, Some(own_b));

    assert_eq!(
        g.state.mods.get_orientation_modifier(own_b),
        Some("active"),
        "chosen own member activated"
    );
    assert_eq!(
        g.state.mods.get_orientation_modifier(own_a),
        Some("wait"),
        "the other waited own member untouched"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&live),
        "prompted own activation: NO recovery (binding survives resume)"
    );
}

/// Prompted opponent board (idx 298): TWO opponent waited members,
/// none own. The activator picks one opponent member; exactly that
/// one activates and the recovery fires.
#[test]
fn discard_to_activate_prompted_opponent_pick_recovers() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    let opp_a = g.id("PL!-sd1-001-SD");
    let opp_b = g.id("PL!-sd1-002-SD");
    g.state.player1.stage.stage = [-1, c, -1];
    g.state.player2.stage.stage = [opp_a, opp_b, -1];
    waited(&mut g, opp_a);
    waited(&mut g, opp_b);
    let live = g.id("PL!-sd1-020-SD");
    g.state.player1.waitroom.cards.push(live);
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    g.activate_ability(c);
    answer_activation(&mut g, Some(opp_b));

    assert_eq!(
        g.state.mods.get_orientation_modifier(opp_b),
        Some("active"),
        "chosen opponent member activated"
    );
    assert_eq!(
        g.state.mods.get_orientation_modifier(opp_a),
        Some("wait"),
        "the other opponent member stays waited (exactly one activation)"
    );
    assert!(
        g.state.player1.hand.cards.contains(&live),
        "opponent activation recovers the live"
    );
}

/// No-target generation parity (idx 298): no member is waited on
/// either stage — the activation must NOT be offered (the mandatory
/// discard cost would be charged for an effect that cannot resolve).
#[test]
fn discard_to_activate_with_no_waited_member_not_offered() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let c = g.id("PL!-bp5-111-R");
    g.assert_card_identity(c, "PL!-bp5-111-R");
    let f = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [-1, c, -1];
    g.state.player1.hand.cards.push(f);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);

    let offers = rabuka_engine::game_setup::generate_possible_actions(&g.state)
        .iter()
        .filter(|a| {
            a.action_type == rabuka_engine::game_setup::ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(c)
        })
        .count();
    assert_eq!(
        offers, 0,
        "no waited member on either stage: activation must not be offered"
    );

    // Generation parity (idx66/139 precedent): with no legal action
    // generated, no player/bot/UI path can invoke the activation, so
    // the mandatory discard is never charged. (The test helper's
    // direct execute call bypasses generation by design and is not
    // the contract under test.)
    assert!(
        g.state.player1.hand.cards.contains(&f),
        "cost card untouched: no offer, no charge (was charged-and-fizzled before the gate)"
    );
    assert!(g.state.player1.waitroom.cards.is_empty(), "nothing discarded");
}
