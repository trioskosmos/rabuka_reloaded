use crate::helpers::*;



fn trigger_live_start_ability(game: &mut TestGame, card_id: i16) {
    let card = game.db.get_card(card_id).unwrap();
    let live_start_ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("Card must have LiveStart ability");

    let ability_id = format!("{}_{}", card.card_no, live_start_ab.full_text);
    game.state.trigger_auto_ability(
        ability_id,
        rabuka_engine::core::types::AbilityTrigger::LiveStart,
        game.state.player1.id.clone(),
        Some(card.card_no.to_string()),
        Some(card_id),
        None,
        None,
    );
    game.state.activating_card = Some(card_id);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
}

/// Drain all remaining auto-ability prompts.
fn drain_auto_abilities(game: &mut TestGame) {
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => {
                game.select_indices(&[]);
            }
            Some("SelectTarget") => {
                game.select_indices(&[]);
            }
            Some("SelectCard") => {
                game.select_indices(&[]);
            }
            _ => break,
        }
    }
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
}

/// The cost is optional & any_number: every round re-offers the matching cards
/// that REMAIN in hand, and discarding shifts their positions. So the wanted
/// cards are named by CARD ID, not by the hand index they started at - a fixed
/// index list is stale from the second pick on (the old helper force-fed the
/// stale index, which only worked because `select_indices` used to swallow its
/// own validation error, C83).
fn handle_optional_cost(game: &mut TestGame, card_ids: &[i16]) {
    let mut wanted: Vec<i16> = card_ids.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "optional-cost drain: runaway prompt loop");
        let ct = game.pending_choice_type().unwrap_or_default();
        if ct != "SelectCard" {
            break;
        }
        // The first wanted card the engine currently offers, with the
        // filtered index it offered it at.
        let pick = game.generated_actions().into_iter().find_map(|a| {
            let p = a.parameters.as_ref()?;
            let cid = p.card_id?;
            if a.action_type == rabuka_engine::game_setup::ActionType::ChoiceSelect
                && wanted.contains(&cid)
            {
                Some((cid, p.card_indices.clone()))
            } else {
                None
            }
        });
        match pick {
            Some((cid, indices)) => {
                wanted.retain(|&w| w != cid);
                let idx: Vec<usize> = indices.unwrap_or_default().iter().copied().collect();
                game.select_indices(&idx);
            }
            // Nothing wanted is left to discard: finish the optional cost.
            None => game.select_indices(&[]),
        }
    }
    drain_auto_abilities(game);
}

// ================================================================
// LL-bp1-001-R+ — ab#1: ライブ開始時
// Cost: optional discard any combination of up to 3 named cards
//   (上原歩夢, 澁谷かのん, 日野下花帆) from hand
// Effect: gain +3 constant score until live end
// ================================================================

#[test]
fn joint_live_start_discard_three_gains_score3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp1-001-R+");
    let ayumu = game.id("PL!N-bp1-001-R");
    let kanon = game.id("PL!SP-bp1-001-R");
    let kaho = game.id("PL!HS-bp1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(ayumu);
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(kaho);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    let hand_before = game.state.player1.hand.cards.len();
    trigger_live_start_ability(&mut game, joint);
    handle_optional_cost(&mut game, &[ayumu, kanon, kaho]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 3,
        "3 discarded"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        3,
        "+3 live-total bonus"
    );
}

#[test]
fn joint_live_start_discard_two_gains_score3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp1-001-R+");
    let ayumu = game.id("PL!N-bp1-001-R");
    let kanon = game.id("PL!SP-bp1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(ayumu);
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    let hand_before = game.state.player1.hand.cards.len();
    trigger_live_start_ability(&mut game, joint);
    handle_optional_cost(&mut game, &[ayumu, kanon]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 2,
        "2 discarded"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        3,
        "+3 live-total bonus"
    );
}

#[test]
fn joint_live_start_skip_optional_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp1-001-R+");
    let ayumu = game.id("PL!N-bp1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(ayumu);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    let hand_before = game.state.player1.hand.cards.len();
    trigger_live_start_ability(&mut game, joint);
    handle_optional_cost(&mut game, &[]); // skip with empty indices

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "no discard"
    );
    assert_eq!(game.state.mods.get_score_modifier(joint), 0, "no score");
}

#[test]
fn joint_live_start_no_named_skips_gracefully() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp1-001-R+");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    trigger_live_start_ability(&mut game, joint);

    // No matching cards in hand → cost auto-skips, effect should not fire
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "no cards discarded when skipping"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(joint),
        0,
        "no score modifier when cost skipped"
    );
}

#[test]
fn joint_live_start_discard_mixed_named_gains_score3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint = game.id("LL-bp1-001-R+");
    let kanon = game.id("PL!SP-bp1-001-R");
    let kaho = game.id("PL!HS-bp1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(kaho);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    let hand_before = game.state.player1.hand.cards.len();
    trigger_live_start_ability(&mut game, joint);
    handle_optional_cost(&mut game, &[kanon, kaho]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 2,
        "2 mixed discarded"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        3,
        "+3 live-total bonus"
    );
}

// (手札のこのカードもこの効果で控え室に置ける。) — a hand copy of the joint
// card itself qualifies as one of the named members for the optional discard.
#[test]
fn joint_live_start_hand_copy_counts_as_named_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let joint_on_stage = game.id("LL-bp1-001-R+");
    let joint_in_hand = game.new_id("LL-bp1-001-R+");
    let kanon = game.id("PL!SP-bp1-001-R");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [-1, joint_on_stage, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(joint_in_hand);
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);

    let hand_before = game.state.player1.hand.cards.len();
    trigger_live_start_ability(&mut game, joint_on_stage);
    handle_optional_cost(&mut game, &[joint_in_hand, kanon]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 2,
        "hand copy of the joint card + 澁谷かのん discarded"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&joint_in_hand),
        "the self-copy counts as a named card and is discarded"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        3,
        "+3 live-total bonus with the self-copy counting as a named card"
    );
}
