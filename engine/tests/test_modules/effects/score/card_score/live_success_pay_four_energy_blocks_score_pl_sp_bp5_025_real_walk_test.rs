/// PL!SP-bp5-025-L (常夏☆サンシャイン) — ライブ成功時:
///   pay any number of energy; each four paid grants +1 to this live.
///
/// The existing characterization tests walk a live with blind passes. These
/// tests name the `LiveVictoryDetermination` window that dispatches
/// ライブ成功時 and assert the score frozen into the performance snapshot.
use crate::helpers::*;
use rabuka_engine::bot::solver::choice_eval::choose_choice_action;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::Phase;

/// Set up a live that is guaranteed to succeed, with `energy` energy in the
/// zone, advance to victory determination and resolve it, leaving the
/// optional-payment prompt pending.
fn setup_live_success(energy: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    // One ability-free member supplies the printed coloured hearts exactly;
    // heart00 is cancelled so the success gate is deterministic.
    let member = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [member, -1, -1];
    for (color, count) in [
        (HeartColor::Heart02, 2),
        (HeartColor::Heart03, 2),
        (HeartColor::Heart06, 2),
    ] {
        game.state.mods.add_heart_modifier(member, color, count);
    }

    let live = game.id("PL!SP-bp5-025-L");
    game.assert_card_identity(live, "PL!SP-bp5-025-L");
    game.state
        .mods
        .add_need_heart_modifier(live, HeartColor::Heart00, -8);
    game.give_energy(energy);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the live must succeed or ライブ成功時 never dispatches"
    );

    // Advance stops at entry; determination and the optional-payment prompt
    // run on the next pass.
    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: victory determination marked the live a success"
    );
    (game, live)
}

fn walk_live_success(pay: usize) -> (TestGame, i16) {
    let (mut game, live) = setup_live_success(10);
    let mut paid = 0;
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectCard") if paid < pay => {
                game.select_indices(&[0]);
                paid += 1;
            }
            Some("SelectCard") => {
                game.select_indices(&[]);
                break;
            }
            other => panic!("unexpected prompt kind: {other:?}"),
        }
    }
    assert_eq!(paid, pay, "the test must pay exactly the intended energy count");
    (game, live)
}

#[test]
fn real_live_success_eight_energy_paid_grants_plus_two() {
    let (game, live) = walk_live_success(8);
    // Unlike score-only LiveSuccess abilities, this one keeps its modifier
    // after the choice-driven payment resolves (the existing characterization
    // test asserts the same observable). The prompt-driven resolution happens
    // after snapshot finalization, so read the live modifier here.
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "8 paid energy = two complete four-energy blocks → +2"
    );
}

#[test]
fn real_live_success_no_energy_paid_grants_nothing() {
    let (game, live) = walk_live_success(0);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "declining every optional payment leaves no complete block"
    );
}

/// The payoff is per FOUR paid energy, not per energy: 1..3 paid is still
/// zero complete blocks, 4 is exactly one, 7 is still one (the second block
/// is incomplete). A per-energy credit or a round-up implementation would
/// pass the existing 0/8 tests and fail here.
#[test]
fn real_live_success_score_counts_complete_four_energy_blocks() {
    for (paid, expected) in [(1, 0), (3, 0), (4, 1), (7, 1)] {
        let (game, live) = walk_live_success(paid);
        assert_eq!(
            game.state.mods.get_score_modifier(live),
            expected,
            "{paid} paid energy = {expected} complete four-energy block(s)"
        );
    }
}

/// Two passing lives: p1's SP live (score 6) against p2's vanilla UNIVERSE!!
/// (score 7). The score comparison decides the live, so the paid +1 blocks
/// are the only thing that can flip it:
///   pay 0 → 6 vs 7 → p2 wins;
///   pay 4 → 7 vs 7 → tie → both win;
///   pay 8 → 8 vs 7 → p1 wins.
fn setup_two_lives(energy: usize) -> (TestGame, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let member = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [member, -1, -1];
    for (color, count) in [
        (HeartColor::Heart02, 2),
        (HeartColor::Heart03, 2),
        (HeartColor::Heart06, 2),
    ] {
        game.state.mods.add_heart_modifier(member, color, count);
    }
    let p1_live = game.id("PL!SP-bp5-025-L");
    game.state
        .mods
        .add_need_heart_modifier(p1_live, HeartColor::Heart00, -8);
    // Vanilla score-7 live for p2, its whole need cancelled so it passes with
    // an empty stage.
    let p2_live = game.id("PL!SP-bp2-027-L");
    for (color, n) in [
        (HeartColor::Heart02, 3),
        (HeartColor::Heart03, 3),
        (HeartColor::Heart06, 3),
        (HeartColor::Heart00, 7),
    ] {
        game.state.mods.add_need_heart_modifier(p2_live, color, -n);
    }
    game.give_energy(energy);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(p1_live);
    game.set_live_card(p1_live);
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    // At the second-attacker set phase the engine already addresses p2, so
    // set_live_card reads p2's hand (an explicit set_active_side(P2) would
    // flip the flags back and make the action look in p1's hand).
    game.state.player2.hand.cards.push(p2_live);
    game.set_live_card(p2_live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();
    (game, p1_live, p2_live)
}

fn walk_two_lives(pay: usize) -> (TestGame, i16, i16) {
    let (mut game, p1_live, p2_live) = setup_two_lives(10);
    let mut paid = 0;
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectCard") if paid < pay => {
                game.select_indices(&[0]);
                paid += 1;
            }
            Some("SelectCard") => {
                game.select_indices(&[]);
                break;
            }
            other => panic!("unexpected prompt kind: {other:?}"),
        }
    }
    assert_eq!(paid, pay, "the test must pay exactly the intended energy count");
    game.advance_to_phase(Phase::Active);
    (game, p1_live, p2_live)
}

/// Same two-live board, but the REAL bot chooser answers every prompt.
/// Returns (game, energy paid by p1, p1 live reached success zone).
fn walk_two_lives_with_bot(energy: usize) -> (TestGame, usize, bool) {
    let (mut game, p1_live, _p2_live) = setup_two_lives(energy);
    let mut paid = 0;
    for _ in 0..30 {
        if !game.has_pending_choice() {
            break;
        }
        let acts = game_setup::generate_possible_actions(&game.state);
        if acts.is_empty() {
            break;
        }
        let chosen = choose_choice_action(&game.state, &acts, 0);
        if chosen.action_type == game_setup::ActionType::ChoiceSelect {
            if let Some(p) = chosen.parameters.as_ref() {
                paid += p.card_indices.as_ref().map_or(0, |i| i.len());
            }
        }
        let _ = game_setup::execute_action(&mut game.state, &chosen);
        game_setup::settle_single_player_state(&mut game.state);
    }
    game.advance_to_phase(Phase::Active);
    let won = game
        .state
        .player1
        .success_live_card_zone
        .cards
        .contains(&p1_live);
    (game, paid, won)
}

/// The bot must pay when the paid blocks decide the live. Against a score-7
/// opponent live, p1's score-6 live loses unless it pays: 4 energy ties it
/// (both win) and 8 wins it outright. Before the any-number whole-chain
/// candidate the bot declined at every energy count (the chain's payoff is
/// invisible to a per-card step).
#[test]
fn the_bot_pays_for_blocks_that_decide_the_live() {
    let (_game, paid, won) = walk_two_lives_with_bot(4);
    assert!(paid >= 4, "with 4 energy the bot must pay a full block, paid={paid}");
    assert!(
        won,
        "paying 4 ties the live 7 vs 7 - the bot must not lose it (paid={paid})"
    );

    let (game, paid, won) = walk_two_lives_with_bot(8);
    assert!(paid >= 4, "with 8 energy the bot must pay at least one block, paid={paid}");
    assert!(won, "8 energy can win the live outright (paid={paid})");
    // The tie and the outright win differ in exactly one observable: at 4
    // paid (7 vs 7) BOTH players place their live, at 8 (8 vs 7) only p1 does.
    if paid >= 8 {
        assert!(
            game.state.player2.success_live_card_zone.cards.is_empty(),
            "paying 8 wins the live outright: p2 must not place a live (paid={paid})"
        );
    } else {
        assert!(
            !game.state.player2.success_live_card_zone.cards.is_empty(),
            "paying 4 only ties: both players win the live (paid={paid})"
        );
    }
}

/// The avoid side: with only 3 energy no complete block is reachable, so the
/// extra score is 0 and the bot must not waste the payment.
#[test]
fn the_bot_declines_when_no_complete_block_is_reachable() {
    let (_game, paid, won) = walk_two_lives_with_bot(3);
    assert_eq!(paid, 0, "3 energy is zero complete blocks: the bot must decline");
    assert!(!won, "without a block the score stays 6 vs 7: p1 loses this live");
}

#[test]
fn two_lives_paid_blocks_flip_the_winner() {
    // pay 0 → 6 vs 7 → p2 wins; pay 4 → 7 vs 7 → tie → both win;
    // pay 8 → 8 vs 7 → p1 wins.
    for (pay, p1_should_win, p2_should_win) in
        [(0usize, false, true), (4, true, true), (8, true, false)]
    {
        let (game, p1_live, p2_live) = walk_two_lives(pay);
        let p1_in = game
            .state
            .player1
            .success_live_card_zone
            .cards
            .contains(&p1_live);
        let p2_in = game
            .state
            .player2
            .success_live_card_zone
            .cards
            .contains(&p2_live);
        assert_eq!(
            (p1_in, p2_in),
            (p1_should_win, p2_should_win),
            "pay={pay}: the paid score blocks must feed the live comparison \
             (p1 in success zone: expected {p1_should_win}, got {p1_in}; \
             p2: expected {p2_should_win}, got {p2_in})"
        );
        assert_eq!(
            game.state.mods.get_score_modifier(p1_live),
            (pay / 4) as i16,
            "pay={pay}: the live keeps its earned score modifier"
        );
    }
}
