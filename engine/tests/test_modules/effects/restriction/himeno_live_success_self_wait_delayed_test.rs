//! 姫芽 `PL!HS-bp6-006-R＋` ab#2 ライブ成功時 (idx 76):
//! 「このメンバーをウェイトにし、次のターンのアクティブフェイズにアクティブしない。」
//!
//! Driven through a real live (Mijuku walk pattern): stage Himeno (active,
//! or already wait for the boundary branch), set a live, guarantee or deny
//! the heart check, and pass through `LiveVictoryDetermination` so the
//! ライブ成功時 sequential resolves. The same file's synthetic tick tests
//! only pin the modifier map; this file pins the dispatch + the delayed
//! leg keying on HIMENO herself in every branch — including when she was
//! already waiting before the live (printed leg 2 still applies).

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const HIMENO: &str = "PL!HS-bp6-006-R＋";
const DISTRACTOR: &str = "PL!-sd1-010-SD";
/// START:DASH!! (score 1, need heart00 x1): its own ライブ成功時 queues a
/// look-3 reorder SelectCard next to Himeno's — answered explicitly below.
const LIVE: &str = "PL!-sd1-019-SD";

fn walk(game: &mut TestGame, himeno: i16, success: bool) {
    let live = game.id(LIVE);
    if !success {
        game.state
            .mods
            .add_need_heart_modifier(live, HeartColor::Heart02, 8);
    }
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveVictoryDetermination);
    assert_eq!(
        game.state.should_trigger_live_success(&game.state.player1),
        success,
        "precondition: heart check outcome"
    );
    game.pass();
    assert_eq!(
        game.state.p1_live_success_this_turn, success,
        "precondition: determination outcome"
    );
    // The determination pass queues the live's own ライブ成功時 next to
    // Himeno's: an ordering prompt first (index 0 keeps enqueued order),
    // then START:DASH!!'s look-3 reorder prompt — declining it is fine,
    // the reorder does not affect the assertions.
    if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
        game.select_indices(&[0]);
    }
    if game.pending_choice_type().as_deref() == Some("SelectCard") {
        game.select_indices(&[]);
    }
    game.drain_choices_strict(&[], &[]);
    let _ = himeno;
}

fn setup(game: &mut TestGame, already_wait: bool) -> (i16, i16) {
    let himeno = game.id(HIMENO);
    game.assert_card_identity(himeno, HIMENO);
    let distractor = game.new_id(DISTRACTOR);
    fill_decks_default(game);
    game.state.player1.stage.stage = [himeno, distractor, -1];
    game.give_energy(20);
    if already_wait {
        game.state.mods.add_orientation_modifier(himeno, "wait");
    }
    (himeno, distractor)
}

fn is_wait(game: &TestGame, cid: i16) -> bool {
    game.state.mods.get_orientation_modifier(cid) == Some("wait")
}

#[test]
fn live_success_waits_himeno_and_flags_delayed_only_on_her() {
    let mut game = TestGame::new(load_real_database());
    let (himeno, distractor) = setup(&mut game, false);

    walk(&mut game, himeno, true);

    assert!(is_wait(&game, himeno), "leg 1: Himeno waits herself");
    assert!(
        game.state.mods.is_delayed_cannot_active(himeno),
        "leg 2: delayed cannot-activate keys on Himeno"
    );
    assert!(!is_wait(&game, distractor), "distractor untouched by leg 1");
    assert!(
        !game.state.mods.is_delayed_cannot_active(distractor),
        "distractor must NOT be delayed-flagged"
    );
}

#[test]
fn live_success_already_waited_himeno_still_gets_delayed_flag() {
    let mut game = TestGame::new(load_real_database());
    let (himeno, distractor) = setup(&mut game, true);

    walk(&mut game, himeno, true);

    assert!(is_wait(&game, himeno), "still wait (unchanged)");
    assert!(
        game.state.mods.is_delayed_cannot_active(himeno),
        "leg 2 applies even when leg 1 was a no-op (already wait)"
    );
    assert!(
        !game.state.mods.is_delayed_cannot_active(distractor),
        "distractor must NOT be delayed-flagged via the fallback path"
    );
}

#[test]
fn live_failure_neither_waits_nor_flags_himeno() {
    let mut game = TestGame::new(load_real_database());
    let (himeno, distractor) = setup(&mut game, false);

    walk(&mut game, himeno, false);

    assert!(!is_wait(&game, himeno), "no success: no self-wait");
    assert!(!game.state.mods.is_delayed_cannot_active(himeno));
    assert!(!game.state.mods.is_delayed_cannot_active(distractor));
}

#[test]
fn delayed_flag_expires_at_owner_next_active_and_himeno_activates_after() {
    let mut game = TestGame::new(load_real_database());
    let (himeno, distractor) = setup(&mut game, false);
    walk(&mut game, himeno, true);
    assert!(game.state.mods.is_delayed_cannot_active(himeno));

    // Pass through Active phases until P1's next Active has PROCESSED
    // (the delayed tick runs inside Active processing, phases.rs:226 —
    // arrival at the phase is not enough). Bounded loop on phase + seat.
    let mut saw_p1_active_after = false;
    for _ in 0..40 {
        if game.state.current_phase == rabuka_engine::game_state::Phase::Active
            && game.state.active_player_index() == 0
        {
            game.pass(); // process P1's Active (tick + activation)
            let drained = game.drain_choices();
            assert!(
                drained.is_empty(),
                "expected no pending prompts, got {drained:?}"
            );
            saw_p1_active_after = true;
            break;
        }
        game.pass();
        let drained = game.drain_choices();
        assert!(
            drained.is_empty(),
            "expected no pending prompts, got {drained:?}"
        );
    }
    assert!(saw_p1_active_after, "walk must pass through P1's next Active phase");

    assert!(
        !game.state.mods.is_delayed_cannot_active(himeno),
        "owner tick at P1 Active clears the delayed flag"
    );
    assert!(
        is_wait(&game, himeno),
        "Himeno stays waited through that Active phase (delayed)"
    );
}
