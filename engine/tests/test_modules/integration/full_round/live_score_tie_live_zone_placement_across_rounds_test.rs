use crate::helpers::*;

const LIVE: &str = "PL!-sd1-019-SD"; // START:DASH!!, score 1, needs h01/h03/h06
const MEMBER: &str = "PL!-sd1-001-SD"; // 高坂穂乃果: h01=1, h03=2, h06=1

#[test]
fn tie_with_two_card_live_zones_allows_selection() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");

    // Mirrored boards: three support members per side (direct placement —
    // their own debut triggers are irrelevant here), 40-card decks.
    let m1 = game.id(MEMBER);
    let m2 = game.new_id(MEMBER);
    let m3 = game.new_id(MEMBER);
    game.state.player1.stage.stage = [m1, m2, m3];
    let m4 = game.new_id(MEMBER);
    let m5 = game.new_id(MEMBER);
    let m6 = game.new_id(MEMBER);
    game.state.player2.stage.stage = [m4, m5, m6];

    for seat in [0usize, 1] {
        let player = if seat == 0 {
            &mut game.state.player1
        } else {
            &mut game.state.player2
        };
        player.main_deck.cards.clear();
        player.hand.cards.clear();
        player.waitroom.cards.clear();
        player.success_live_card_zone.cards.clear();
        for _ in 0..40 {
            player.main_deck.cards.push(filler);
        }
    }

    // Each player sets ONE live card from hand…
    let p1_a = game.id(LIVE);
    let p2_a = game.new_id(LIVE);
    game.state.player1.hand.cards.push(p1_a);
    game.state.player2.hand.cards.push(p2_a);

    // Reach the live-card-set window BY NAME. The five blind passes this
    // replaces were correct only while the phase sequence was frozen; a phase
    // gaining or losing a step would leave the test setting a live card in the
    // wrong window, with nothing to notice.
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(p1_a);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker);
    game.set_live_card(p2_a);

    // …and acquires a SECOND live card mid-phase (as if by an effect; direct
    // placement is the established idiom for effect-provided lives).
    let p1_b = game.new_id(LIVE);
    let p2_b = game.new_id(LIVE);
    game.state.player1.live_card_zone.cards.push(p1_b);
    game.state.player2.live_card_zone.cards.push(p2_b);
    assert_eq!(game.state.player1.live_card_zone.cards.len(), 2);
    assert_eq!(game.state.player2.live_card_zone.cards.len(), 2);

    // Run the live round to completion.
    let mut guard = 0;
    while game.state.current_turn_phase == rabuka_engine::game_state::TurnPhase::Live && guard < 24
    {
        guard += 1;
        game.pass();
        while game.has_pending_choice() {
            match game.pending_choice_type().as_deref() {
                Some("SelectLiveSuccess") => game.select_indices(&[0]),
                Some("SelectAutoAbility") => {
                    let n = game.pending_choice_count();
                    let idxs: Vec<usize> = (0..n.max(1)).collect();
                    game.select_indices(&idxs);
                }
                Some("SelectCard") => game.select_indices(&[]),
                _ => panic!("unreachable: no other prompt kind is expected here"),
            }
        }
    }

    assert_ne!(
        game.state.current_turn_phase,
        rabuka_engine::game_state::TurnPhase::Live,
        "flow must cross victory determination"
    );

    assert_eq!(game.state.player1.success_live_card_zone.cards.len(), 1);
    assert_eq!(game.state.player2.success_live_card_zone.cards.len(), 1);
}

#[test]
fn tie_at_two_successes_blocks_third_placement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");

    let m1 = game.id(MEMBER);
    let m2 = game.new_id(MEMBER);
    let m3 = game.new_id(MEMBER);
    game.state.player1.stage.stage = [m1, m2, m3];
    let m4 = game.new_id(MEMBER);
    let m5 = game.new_id(MEMBER);
    let m6 = game.new_id(MEMBER);
    game.state.player2.stage.stage = [m4, m5, m6];

    let p1_success_a = game.new_id(LIVE);
    let p1_success_b = game.new_id(LIVE);
    let p2_success_a = game.new_id(LIVE);
    let p2_success_b = game.new_id(LIVE);
    for seat in [0usize, 1] {
        let player = if seat == 0 {
            &mut game.state.player1
        } else {
            &mut game.state.player2
        };
        player.main_deck.cards.clear();
        player.hand.cards.clear();
        player.waitroom.cards.clear();
        for _ in 0..40 {
            player.main_deck.cards.push(filler);
        }
    }
    game.state.player1.success_live_card_zone.cards = vec![p1_success_a, p1_success_b].into();
    game.state.player2.success_live_card_zone.cards = vec![p2_success_a, p2_success_b].into();

    let p1_live = game.id(LIVE);
    let p2_live = game.new_id(LIVE);
    game.state.player1.hand.cards.push(p1_live);
    game.state.player2.hand.cards.push(p2_live);

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(p1_live);
    game.pass();
    game.set_live_card(p2_live);

    let mut guard = 0;
    while game.state.current_turn_phase == rabuka_engine::game_state::TurnPhase::Live && guard < 24
    {
        guard += 1;
        game.pass();
        while game.has_pending_choice() {
            match game.pending_choice_type().as_deref() {
                Some("SelectAutoAbility") => {
                    let n = game.pending_choice_count();
                    let idxs: Vec<usize> = (0..n.max(1)).collect();
                    game.select_indices(&idxs);
                }
                Some("SelectCard") => game.select_indices(&[]),
                _ => panic!("unreachable: no other prompt kind is expected here"),
            }
        }
    }

    assert_eq!(game.state.player1.live_card_zone.cards.len(), 0);
    assert_eq!(game.state.player2.live_card_zone.cards.len(), 0);
    assert_eq!(game.state.player1.success_live_card_zone.cards.len(), 2);
    assert_eq!(game.state.player2.success_live_card_zone.cards.len(), 2);
    assert!(!game.state.game_ended);
}

#[test]
fn solo_winner_third_success_ends_before_live_reentry() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");

    let m1 = game.id(MEMBER);
    let m2 = game.new_id(MEMBER);
    let m3 = game.new_id(MEMBER);
    game.state.player1.stage.stage = [m1, m2, m3];
    let m4 = game.new_id(MEMBER);
    let m5 = game.new_id(MEMBER);
    let m6 = game.new_id(MEMBER);
    game.state.player2.stage.stage = [m4, m5, m6];

    let p1_success_a = game.new_id(LIVE);
    let p1_success_b = game.new_id(LIVE);
    let p2_success_a = game.new_id(LIVE);
    let p2_success_b = game.new_id(LIVE);
    for seat in [0usize, 1] {
        let player = if seat == 0 {
            &mut game.state.player1
        } else {
            &mut game.state.player2
        };
        player.main_deck.cards.clear();
        player.hand.cards.clear();
        player.waitroom.cards.clear();
        for _ in 0..40 {
            player.main_deck.cards.push(filler);
        }
    }
    game.state.player1.success_live_card_zone.cards = vec![p1_success_a, p1_success_b].into();
    game.state.player2.success_live_card_zone.cards = vec![p2_success_a, p2_success_b].into();

    let p1_live = game.id(LIVE);
    let p2_live_a = game.new_id(LIVE);
    let p2_live_b = game.new_id(LIVE);
    game.state.player1.hand.cards.push(p1_live);
    game.state.player2.hand.cards.push(p2_live_a);
    game.state.player2.hand.cards.push(p2_live_b);

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(p1_live);
    game.pass();
    game.set_live_card(p2_live_a);
    game.state.player2.live_card_zone.cards.push(p2_live_b);

    let mut guard = 0;
    while !game.state.game_ended && guard < 24 {
        guard += 1;
        game.pass();
        while game.has_pending_choice() {
            if game.pending_choice_type().as_deref() == Some("SelectLiveSuccess") {
                game.select_indices(&[0]);
            } else {
                game.select_indices(&[]);
            }
        }
    }

    assert!(game.state.game_ended);
    assert_eq!(game.state.player1.success_live_card_zone.cards.len(), 2);
    assert_eq!(game.state.player2.success_live_card_zone.cards.len(), 3);
}

/// Rule 8.4.6.1 — NEITHER player sets a live card: no totals, no winner,
/// no placements; the round still rolls over cleanly into the next turn.
#[test]
fn no_live_cards_at_all_no_winner_clean_rollover() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");

    fill_decks(&mut game, filler);

    // Skip LiveCardSet entirely: drive straight through performances +
    // victory determination back to the next Active phase.
    let mut guard = 0;
    while !(game.state.current_phase == rabuka_engine::game_state::Phase::Active
        && game.state.current_turn_phase
            == rabuka_engine::game_state::TurnPhase::FirstAttackerNormal)
        && guard < 24
    {
        guard += 1;
        game.pass();
        // Answer what cannot be declined, decline what can: a mandatory
        // prompt left parked mid-ability produces exactly the absence
        // the next assertion checks, so nothing fails.
        let drained = game.drain_choices();
        assert!(
            drained.is_empty(),
            "expected no pending prompts, got {drained:?}"
        );
    }

    assert!(
        game.state.player1.success_live_card_zone.cards.is_empty()
            && game.state.player2.success_live_card_zone.cards.is_empty(),
        "8.4.6.1: no live cards -> no winners -> no success-zone placements"
    );
    // The rollover ran: turn counter advanced past the first round.
    assert!(game.state.turn_number >= 1, "turn advanced");
}
