//! Tail of `position_change_multi_test.rs` (T6 split): formation-change
//! group/empty-slot pins, Chance Day decline + claimed-area exclusion,
//! Kanono formation change (declinable, self-inclusive). Assertions
//! unchanged. `game_state_ref`/`pending_target_options` live at this file's
//! end verbatim and are duplicated back into the source file, whose earlier
//! tests also call `pending_target_options`.
use crate::helpers::*;

#[test]
fn formation_change_with_group_names_and_empty_slots() {
    use rabuka_engine::card::{HeartColor, HeartMap};
    use rabuka_engine::turn::TurnEngine;

    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chance_day = game.id("PL!SP-bp4-027-L");
    let liella_member = game.id("PL!SP-bp1-014-N"); // 唐 可可, Liella!
    let filler = game.id("PL!-sd1-010-SD");

    // Fill decks
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // 1 Liella! member in center, left and right empty
    game.state.player1.stage.stage = [-1, liella_member, -1];

    // Put Chance Day in live card zone
    game.state.player1.live_card_zone.cards.push(chance_day);

    // Set stage hearts to satisfy Chance Day's need_heart: heart02=1, heart0=2
    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart02, 1);
    heart_map.insert(HeartColor::Heart00, 2);
    let hearts = rabuka_engine::card::BaseHeart { hearts: heart_map };
    game.state.player1.stage_hearts = Some(hearts);

    let player_id = game.state.player1.id.clone();

    // Set phase for LiveVictoryDetermination (required by should_trigger_live_success)
    game.state.current_phase = rabuka_engine::game_state::Phase::LiveVictoryDetermination;

    // Trigger live success abilities — this fires Chance Day's ability.
    // The group_condition checks ALL members on stage are Liella! (true:
    // the only member is 唐 可可 from Liella!). Then the position_change
    // effect fires with multiple_targets=true and group_names=["Liella!"].
    game.state.live_success_triggered_this_turn = false;
    // The wildcard hearts and the phase above are what OPEN the window this
    // dispatch goes through, and the effect under test only fires if it is open —
    // so the premise is asserted rather than assumed. Without it, a "the ability
    // did nothing" outcome could mean a shut window rather than a position-change
    // that failed to apply.
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN, or the dispatch below \
         does nothing and the position-change outcome is not attributable to the \
         ability"
    );
    TurnEngine::trigger_live_success_abilities(&mut game.state, &player_id);
    game.state.process_pending_auto_abilities(&player_id);

    // Should have a position change choice now
    assert!(
        game.has_pending_choice(),
        "Position change choice should be presented"
    );

    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let position_actions: Vec<_> = actions
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition)
        .collect();

    // After the fix: all 3 positions should be valid destinations even though
    // group_names=["Liella!"] is set, because this is a formation change
    // (multiple_targets=true). Empty slots are valid destinations for
    // formation changes — you can move the Liella! member to any area.
    assert_eq!(
        position_actions.len(),
        3,
        "All 3 positions should be offered as destinations for formation change with group_names"
    );

    // Verify all position labels
    let offered: Vec<&str> = position_actions
        .iter()
        .filter_map(|a| a.parameters.as_ref()?.stage_area.as_deref())
        .collect();
    assert!(
        offered.contains(&"left"),
        "Left should be offered (empty slot)"
    );
    assert!(
        offered.contains(&"center"),
        "Center should be offered (Liella! member)"
    );
    assert!(
        offered.contains(&"right"),
        "Right should be offered (empty slot)"
    );
}

/// Chance Day, Chance Way! (PL!SP-bp4-027-L) — 「…フォーメーションチェンジして
/// **もよい**」. Every other test for this card accepts the change, so the してもよい
/// half was never exercised: a defect making it mandatory, or moving members anyway,
/// would have passed them all. The board is compared explicitly and
/// `cards_moved_this_turn` must be empty — a decline asserted only by absence would
/// pass for the wrong reason.
#[test]
fn chance_day_formation_change_can_be_declined() {
    use rabuka_engine::card::{HeartColor, HeartMap};
    use rabuka_engine::turn::TurnEngine;

    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chance_day = game.id("PL!SP-bp4-027-L");
    let liella = game.id("PL!SP-bp1-014-N");
    let filler = game.id("PL!-sd1-010-SD");

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, liella, -1];
    game.state.player1.live_card_zone.cards.push(chance_day);

    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart02, 1);
    heart_map.insert(HeartColor::Heart00, 2);
    game.state.player1.stage_hearts =
        Some(rabuka_engine::card::BaseHeart { hearts: heart_map });

    let player_id = game.state.player1.id.clone();
    game.state.current_phase = rabuka_engine::game_state::Phase::LiveVictoryDetermination;
    game.state.live_success_triggered_this_turn = false;
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN, or the outcome is not \
         attributable to the ability"
    );
    TurnEngine::trigger_live_success_abilities(&mut game.state, &player_id);
    game.state.process_pending_auto_abilities(&player_id);

    let before = game.state.player1.stage.stage;
    assert!(
        game.has_pending_choice(),
        "precondition: the stage is all Liella!, so the OPTIONAL formation change is offered"
    );

    let declined = game.decline_all_remaining();
    assert!(
        declined.iter().any(|k| *k == "SelectTarget"),
        "precondition: what was declined must be the destination prompt (declined {declined:?})"
    );
    assert!(
        !game.has_pending_choice(),
        "declining must end the ability, not park a prompt"
    );
    assert_eq!(
        game.state.player1.stage.stage, before,
        "フォーメーションチェンジしてもよい — declining leaves every member where it was"
    );
    assert!(
        game.state.cards_moved_this_turn.is_empty(),
        "and nothing may be recorded as having moved, got {:?}",
        game.state.cards_moved_this_turn
    );
}

/// Rule pin for Chance Day's parenthetical: 「この効果で1つのエリアに2人以上の
/// メンバーを移動させることはできない。」 During a multi-member formation
/// change, each member's destination choice must EXCLUDE areas already claimed
/// by an earlier member of the same effect.
#[test]
fn formation_change_destination_excludes_already_claimed_area() {
    use rabuka_engine::card::{HeartColor, HeartMap};
    use rabuka_engine::turn::TurnEngine;

    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let chance_day = game.id("PL!SP-bp4-027-L");
    let liella_a = game.id("PL!SP-bp1-014-N"); // 唐 可可 copy A
    let liella_b = game.new_id("PL!SP-bp1-014-N"); // copy B
    let filler = game.id("PL!-sd1-010-SD");

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Two Liella! members at Left and Center; Right empty.
    game.state.player1.stage.stage = [liella_a, liella_b, -1];
    game.state.player1.live_card_zone.cards.push(chance_day);

    let mut heart_map = HeartMap::new();
    heart_map.insert(HeartColor::Heart02, 1);
    heart_map.insert(HeartColor::Heart00, 2);
    game.state.player1.stage_hearts =
        Some(rabuka_engine::card::BaseHeart { hearts: heart_map });

    let player_id = game.state.player1.id.clone();
    game.state.current_phase =
        rabuka_engine::game_state::Phase::LiveVictoryDetermination;
    game.state.live_success_triggered_this_turn = false;
    TurnEngine::trigger_live_success_abilities(game_state_ref(&mut game), &player_id);
    game.state.process_pending_auto_abilities(&player_id);

    // First member's destination choice.
    assert!(game.has_pending_choice(), "first destination choice");
    let first_opts = pending_target_options(&game);
    assert_eq!(first_opts.len(), 3, "first member sees all 3 areas");

    // Claim RIGHT for the first member.
    let right_idx = first_opts.iter().position(|o| o == "right").unwrap();
    game.select_option(right_idx as i16);

    // Second member's destination choice: RIGHT must now be excluded.
    assert!(game.has_pending_choice(), "second destination choice");
    let second_opts = pending_target_options(&game);
    assert!(
        !second_opts.contains(&"right".to_string()),
        "collision rule: an area claimed by the first member must not be \
         offered to the second member (options={:?})",
        second_opts
    );
    assert_eq!(
        second_opts.len(),
        2,
        "exactly the two unclaimed areas remain"
    );

    // Send the second member LEFT and confirm the final arrangement has no
    // collisions and matches the plan.
    let left_idx = second_opts.iter().position(|o| o == "left").unwrap();
    game.select_option(left_idx as i16);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let st = game.state.player1.stage.stage;
    assert_eq!(
        st[2], liella_a,
        "first member moved to the RIGHT area it claimed"
    );
    assert_eq!(
        st[0], liella_b,
        "second member moved to LEFT"
    );
    assert_eq!(st[1], -1, "center ends empty — no collision occurred");
}

/// The same printed restriction, driven through 澁谷かのん — the card the audit actually
/// flagged (docs/FINDINGS.md §AD1), rather than through Chance Day.
///
/// Also pins the other half of that card, which the parse used to get wrong: her target
/// set is 「自分のステージにいるメンバー」, which includes HER, so the parse must not
/// carry `exclude_self`. Before the fix the field was set (the only 「それぞれ」 lives in
/// the parenthetical, which `parse_effect` strips before the rule runs), and the
/// destination helper honours `exclude_self` at position.rs:712 — so her own area was
/// being filtered out of her own move. The multi-target COLLECTION loop ignores the field,
/// which is why the board still came out right and nothing caught it.
#[test]
fn kanono_formation_change_keeps_one_member_per_area_and_may_move_itself() {
    use rabuka_engine::core::types::AbilityTrigger;

    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let kanono = game.id("PL!SP-sd2-001-SD2");
    let filler = game.id("PL!-sd1-010-SD");
    // EXACTLY one card in the deck: カードを1枚引く then resolves without a prompt, so the
    // only choice this test has to answer is the formation change's destination.
    game.state.player1.main_deck.cards.push(filler);

    // Kanono Center, a second member Left, Right empty.
    let other = game.id("PL!SP-bp1-014-N");
    game.state.player1.stage.stage = [other, kanono, -1];

    // Her ability is ライブ開始時, NOT ライブ成功時 like Chance Day above.
    fire_trigger(
        &mut game,
        kanono,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
    );

    // First member sees all three areas. This assertion is also the D2 discriminator:
    // the destination helper honours `exclude_self` (position.rs:712) by dropping the
    // activating card's OWN area, so with the bogus flag still on the parse this is 2, not
    // 3 — Kanono's Center would be missing from her own formation change.
    assert!(
        game.has_pending_choice(),
        "precondition: the draw resolved on its own and the formation change is now asking \
         for a destination"
    );
    let first_opts = pending_target_options(&game);
    assert_eq!(
        first_opts.len(),
        3,
        "precondition: 自分のステージにいるメンバーをフォーメーションチェンジ includes the \
         activating card, so Kanono's own Center must be offered. Seeing 2 here means the \
         parse regained exclude_self and she cannot keep or reclaim her own area. \
         (options={first_opts:?})"
    );
    assert!(
        first_opts.contains(&"center".to_string()),
        "precondition: the activating card's own area is among the choices (options={first_opts:?})"
    );

    // Claim the EMPTY area first, so the interesting assertion is about the two occupied
    // ones rather than about emptiness.
    let right_idx = first_opts.iter().position(|o| o == "right").unwrap();
    game.select_option(right_idx as i16);

    // Second member must not be offered the area the first just claimed.
    assert!(game.has_pending_choice(), "second destination choice");
    let second_opts = pending_target_options(&game);
    assert!(
        !second_opts.contains(&"right".to_string()),
        "この効果で1つのエリアに2人以上のメンバーを移動させることはできない — the area \
         claimed by the first member must not be offered again (options={second_opts:?})"
    );
    assert_eq!(
        second_opts.len(),
        2,
        "exactly the two unclaimed areas remain (options={second_opts:?})"
    );

    game.select_option(0);
    let st = game.state.player1.stage.stage;
    assert!(
        !st.contains(&-1) || st.iter().filter(|&&c| c != -1).count() == 2,
        "still exactly 2 members on stage, one per area (stage={st:?})"
    );
    assert_eq!(
        st.iter().filter(|&&c| c != -1).count(),
        2,
        "no member was lost or duplicated by the formation change (stage={st:?})"
    );
    assert_eq!(
        st.iter().filter(|&&c| c != -1).collect::<std::collections::HashSet<_>>().len(),
        2,
        "no card occupies two areas at once (stage={st:?})"
    );
}

/// 澁谷かのん (PL!SP-sd2-001-SD2) — 「…フォーメーションチェンジして**もよい**」 must be
/// declinable. The parse carries `optional: true` on the nested leg; if the prompt is
/// built without that flag the printed してもよい becomes mandatory.
///
/// This is the H4 Fault A reproduction. `decline_all_remaining` asserts `allow_skip()`
/// before declining, so a mandatory prompt fails here loudly rather than silently
/// accepting — and the board is compared afterwards, so a decline that corrupts the
/// stage fails too.
#[test]
fn kanono_formation_change_can_be_declined() {
    use rabuka_engine::core::types::AbilityTrigger;

    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let kanono = game.id("PL!SP-sd2-001-SD2");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.push(filler);
    let drawn = filler;
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    assert_eq!(deck_before, 1, "precondition: the deck must hold exactly one draw card");

    let other = game.id("PL!SP-bp1-014-N");
    let before = [other, kanono, -1];
    game.state.player1.stage.stage = before;

    fire_trigger(&mut game, kanono, AbilityTrigger::LiveStart, "ライブ開始時");

    assert!(
        game.has_pending_choice(),
        "precondition: the draw resolved on its own and the formation change is asking \
         for a destination"
    );
    let declined = game.decline_all_remaining();
    assert!(
        declined.iter().any(|k| *k == "SelectTarget"),
        "precondition: what was declined must be the destination prompt (declined {declined:?})"
    );
    assert!(
        !game.has_pending_choice(),
        "declining must end the ability, not park a prompt"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "カードを1枚引く is mandatory and precedes the optional formation change; \
         declining the later clause must not roll the draw back"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "the drawn card must still be in hand after the decline"
    );
    assert!(
        game.state.player1.hand.cards.contains(&drawn),
        "and it must be the card that was on top of the deck (got {:?})",
        game.state.player1.hand.cards
    );
    assert_eq!(
        game.state.player1.stage.stage, before,
        "フォーメーションチェンジしてもよい — declining leaves every member exactly where \
         it was. Diagnostics: hand={:?} waitroom={:?} deck_len={} cards_moved_this_turn={:?}",
        game.state.player1.hand.cards,
        game.state.player1.waitroom.cards,
        game.state.player1.main_deck.cards.len(),
        game.state.cards_moved_this_turn,
    );
    assert!(
        game.state.cards_moved_this_turn.is_empty(),
        "and nothing may be recorded as having moved"
    );
}

fn game_state_ref(
    game: &mut crate::helpers::TestGame,
) -> &mut rabuka_engine::game_state::GameState {
    &mut game.state
}

fn pending_target_options(game: &crate::helpers::TestGame) -> Vec<String> {
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectTarget { options, .. } => {
            options.as_ref().map(|o| o.to_vec()).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}
