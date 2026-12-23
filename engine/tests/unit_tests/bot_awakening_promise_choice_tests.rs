//! Behavioural probe: at Awakening Promise `PL!N-bp3-025-L`'s real
//! 「好きな枚数」 prompt, does the bot actually recycle the energy under the
//! member (and thereby gain the hearts), or does it answer "done" and get
//! nothing?
//!
//! Both choosers are exercised:
//!   * `choose_choice_action`          — what the real game resolution uses;
//!   * `choose_choice_action_fast_proj` — what the live-set projection uses
//!     inside `project_live_start_full_cached`, i.e. what prices the card
//!     when the bot decides whether to SET it.
//!
//! Fixture: AP is fired with 2 energy under the centre member. A bot that
//! takes the bonus recycles both cards and ends with heart02 ×6; one that
//! skips ends with 0.

use rabuka_engine::ability::types::Choice;
use rabuka_engine::bot::solver::choice_eval::{
    choose_choice_action, choose_choice_action_fast_proj,
};
use rabuka_engine::bot::solver::live_solver::project_live_start_full;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::{AbilityTrigger, TurnPhase};
use rabuka_engine::game_setup;
use rabuka_engine::zones::MemberArea;

use crate::helpers::{load_real_database, TestGame};

const PROMISE: &str = "PL!N-bp3-025-L";
const MEMBER: &str = "PL!N-pb1-002-R";

/// Stage one member with `under` energy under it, then fire AP's LiveStart.
fn fired_with_under(under: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    let member = game.id(MEMBER);
    game.state.player1.stage.stage[1] = member;
    let energy = game.id("LL-E-001-SD");
    for _ in 0..under {
        game.state
            .player1
            .stage
            .place_under_card(MemberArea::Center, energy);
    }

    let live = game.id(PROMISE);
    game.assert_card_identity(live, PROMISE);
    game.state.player1.live_card_zone.cards.push(live);
    let ability_id = {
        let card = game.db.get_card(live).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
            .unwrap_or_else(|| panic!("{PROMISE} lacks a ライブ開始時 ability"));
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let pid = game.state.player1.id.clone();
    game.state.activating_card = Some(live);
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(PROMISE.to_string()),
        Some(live),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
    (game, member)
}

fn heart02(game: &TestGame, member: i16) -> i16 {
    game.state
        .mods
        .get_heart_modifier(member, HeartColor::Heart02)
}

fn is_under_prompt(game: &TestGame) -> bool {
    matches!(
        game.state.get_pending_choice(),
        Some(Choice::SelectCard { zone, .. }) if zone == "under_member"
    )
}

/// Play the pending prompt with `chooser` until the ability finishes and
/// return how many energy cards the chooser picked.
fn play_with<F>(game: &mut TestGame, chooser: F) -> usize
where
    F: Fn(
        &rabuka_engine::game_state::GameState,
        &[game_setup::Action],
        u8,
    ) -> game_setup::Action,
{
    let mut picks = 0;
    for _ in 0..10 {
        if !game.state.has_pending_choice() {
            break;
        }
        let acts = game_setup::generate_possible_actions(&game.state);
        if acts.is_empty() {
            break;
        }
        let chosen = chooser(&game.state, &acts, 0);
        if chosen
            .parameters
            .as_ref()
            .is_some_and(|p| p.card_id.is_some())
        {
            picks += 1;
        }
        let _ = game_setup::execute_action(&mut game.state, &chosen);
        game_setup::settle_single_player_state(&mut game.state);
    }
    picks
}

#[test]
fn the_real_chooser_recycles_under_member_energy() {
    let (mut game, member) = fired_with_under(2);
    assert!(is_under_prompt(&game), "expected the under-member prompt");

    let picks = play_with(&mut game, choose_choice_action);

    assert!(
        picks > 0,
        "the bot never picked an energy card at the 「好きな枚数」 prompt"
    );
    assert_eq!(
        heart02(&game, member),
        6,
        "2 recycled cards x 3 hearts: the bot must end with the full bonus"
    );
}

/// Four cards is past the old 3-prompt projection cap AND the top of the
/// engine range: the real chooser must still take all four (heart02 ×12).
#[test]
fn the_real_chooser_takes_four_under_member_energy() {
    let (mut game, member) = fired_with_under(4);
    assert!(is_under_prompt(&game), "expected the under-member prompt");

    play_with(&mut game, choose_choice_action);

    assert_eq!(
        heart02(&game, member),
        12,
        "4 recycled cards x 3 hearts"
    );
}

#[test]
fn the_fast_projection_chooser_recycles_under_member_energy() {
    let (mut game, member) = fired_with_under(2);
    assert!(is_under_prompt(&game), "expected the under-member prompt");

    let picks = play_with(&mut game, choose_choice_action_fast_proj);

    assert!(
        picks > 0,
        "the live-set projection chooser never picked an energy card"
    );
    assert_eq!(
        heart02(&game, member),
        6,
        "the projection must price the full bonus, not a single pick"
    );
}

/// The live-set projection resolves a bounded number of prompts. An
/// any-number chain is ONE logical ability step that re-prompts after every
/// pick, and the heart reward is only granted when the chain ends - so a cap
/// counted per prompt silently prices Awakening Promise as a vanilla live as
/// soon as the chain is longer than the remaining budget.
///
/// 4 energy under the member needs 4 picks before the reward; the projected
/// pass probability must still rise versus the same board with 0 energy.
#[test]
fn the_live_set_projection_credits_a_long_any_number_chain() {
    let mut game = TestGame::new(load_real_database());
    // LiveEnd-scoped modifiers only survive while the turn is in its live
    // window; the projection is only ever called from there in a real game.
    game.state.current_turn_phase = TurnPhase::Live;
    // Vanilla blade-4 host with heart01 x3 / heart03 x3: AP's own colours are
    // covered except its 5 red hearts, which only the recycled energy can
    // provide (the filler prints no heart02).
    let member = game.id("PL!-bp6-018-N");
    game.state.player1.stage.stage = [-1, member, -1];
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    let live = game.id(PROMISE);
    game.state.player1.hand.cards.push(live);
    let hand_index = game.state.player1.hand.cards.len() - 1;

    let without = project_live_start_full(&game.state, 0, &game.db, &[hand_index], &[]);

    let energy = game.id("LL-E-001-SD");
    for _ in 0..4 {
        game.state
            .player1
            .stage
            .place_under_card(MemberArea::Center, energy);
    }
    let with = project_live_start_full(&game.state, 0, &game.db, &[hand_index], &[]);
    println!(
        "probe board={:?} blades={} need={:?}",
        rabuka_engine::bot::v8_model::board_pool(&game.state, 0, &game.db),
        rabuka_engine::bot::v8_model::active_blades(&game.state, 0, &game.db),
        rabuka_engine::bot::v8_model::life_need(&game.state, live)
    );

    assert!(
        with.p_pass > without.p_pass,
        "4 energy under the member grants 12 red hearts, so the projected pass \
         probability must be strictly higher than without them; got without={} with={} \
         (equal means the reward was dropped: the chain was cut before it closed)",
        without.p_pass,
        with.p_pass
    );
}
