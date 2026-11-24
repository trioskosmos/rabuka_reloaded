//! Q288 / Q289 — a member that APPEARS DURING a ライブ開始時 / ライブ成功時
//! ability does not trigger its own ability of that same timing.
//!
//! These were previously recorded as "not exercisable". That was wrong: the
//! pool does contain both halves.
//!
//! * Q288 — `PL!HS-bp8-021-L` みらくりえーしょん returns a みらくらぱーく！
//!   member to hand and deploys a same-cost one from hand. The newcomer
//!   `PL!HS-bp5-003-P` prints a ライブ開始時 ability (optional hand discard →
//!   heart01), so an extra hand prompt / a heart modifier would prove it fired.
//! * Q289 — `PL!-bp6-003-P` 南ことり's ライブ成功時 deploys a cost≤2 『μ's』
//!   member from under herself. The newcomer `PL!-bp6-016-N` prints a ライブ成功時
//!   ability (look top 3, reorder), so a look/order prompt would prove it fired.
//!
//! The rule is enforced by the trigger scan running to completion before any
//! ability resolves; these tests pin it from the observable prompts and state.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::Phase;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

const MIRAKURI: &str = "PL!HS-bp8-021-L";
/// cost 2 みらくらぱーく！ with NO same-timing ability — the member returned to hand.
const RETURNED: &str = "PL!HS-PR-021-PR";
/// cost 2 みらくらぱーく！ printing ライブ開始時 — the deployed newcomer.
const NEWCOMER: &str = "PL!HS-bp5-003-P";

const KOTORI: &str = "PL!-bp6-003-P";
/// cost 2 『μ's』 printing ライブ成功時 — the deployed under-card.
const UNDER_LIVE_SUCCESS: &str = "PL!-bp6-016-N";
const FILLER: &str = "PL!-sd1-010-SD";

fn fill_decks(game: &mut TestGame) {
    let f = game.new_id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

/// Answer a 「〜してもよい」 Pay/Skip gate and assert its exact kind.
fn answer_optional_yes(game: &mut TestGame) {
    match game.get_pending_choice().clone() {
        Choice::SelectTarget { target, options, .. } => {
            assert_eq!(
                target.as_str(),
                "conditional_optional",
                "expected a Pay/Skip gate, got {}",
                game.pending_choice_summary()
            );
            assert_eq!(options.as_ref().map(|o| o.len()), Some(2));
            game.select_choice_option(1); // 1 = Pay, 0 = Skip
        }
        other => panic!("expected the optional gate, got {other:?}"),
    }
}

#[test]
fn q288_a_member_deployed_during_live_start_does_not_fire_its_own_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let live = game.id(MIRAKURI);
    game.assert_card_identity(live, MIRAKURI);
    game.state.player1.live_card_zone.cards.push(live);

    let returned = game.new_id(RETURNED);
    let newcomer = game.new_id(NEWCOMER);
    game.assert_card_identity(newcomer, NEWCOMER);
    assert!(
        game.db
            .get_card(newcomer)
            .is_some_and(|c| c.ability.contains("\u{30e9}\u{30a4}\u{30d6}\u{958b}\u{59cb}\u{6642}")),
        "precondition: the newcomer must really print a ライブ開始時 ability"
    );
    assert_eq!(
        game.db.get_card(returned).and_then(|c| c.cost),
        game.db.get_card(newcomer).and_then(|c| c.cost),
        "precondition: 同じコスト — both are cost 2"
    );
    game.state.player1.stage.stage = [returned, -1, -1];
    game.add_to_hand(newcomer);

    fire_live_start(&mut game, live);
    answer_optional_yes(&mut game);

    let mut stage_picks = 0usize;
    let mut hand_picks = 0usize;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        match choice {
            Choice::SelectCard { zone, .. } if zone.as_str() == "stage" => {
                stage_picks += 1;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone.as_str() == "hand" => {
                hand_picks += 1;
                game.select_indices(&[0]);
            }
            Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?} — {}", game.pending_choice_summary()),
        }
        assert!(stage_picks + hand_picks <= 4, "runaway prompt loop");
    }

    // The deploy really happened — without this the absence of the newcomer's
    // trigger would be vacuous.
    assert!(
        game.state.player1.hand.cards.contains(&returned),
        "the staged member was returned to hand"
    );
    assert!(
        game.state.player1.stage.stage.contains(&newcomer),
        "the same-cost member was deployed onto the stage"
    );
    assert_eq!(
        (stage_picks, hand_picks),
        (0, 1),
        "Q288: the stage return auto-picks its only candidate, then one hand pick \
         deploys. The deployed member's own ライブ開始時 would add a SECOND hand \
         prompt for its optional discard — got stage={stage_picks}, hand={hand_picks}"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(newcomer, HeartColor::Heart01),
        0,
        "the newcomer's ライブ開始時 heart01 gain must not happen"
    );
}

fn fire_live_success(game: &mut TestGame, live: i16) {
    let need_total: u8 = game
        .db
        .get_card(live)
        .and_then(|c| c.need_heart.as_ref())
        .map(|nh| nh.hearts.values().copied().fold(0u8, |a, b| a.saturating_add(b)))
        .unwrap_or(0);
    assert!(need_total > 0, "precondition: the live prints a need_heart");
    let mut h = BaseHeart { hearts: HeartMap::new() };
    h.hearts.insert(HeartColor::Heart00, need_total);
    game.state.player1.stage_hearts = Some(h);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.current_phase = Phase::LiveVictoryDetermination;
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "the ライブ成功時 window must be open"
    );
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
}

#[test]
fn q289_a_member_deployed_during_live_success_does_not_fire_its_own_live_success() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let live = game.id("PL!-sd1-020-SD");
    let kotori = game.id(KOTORI);
    let newcomer = game.id(UNDER_LIVE_SUCCESS);
    game.assert_card_identity(kotori, KOTORI);
    game.assert_card_identity(newcomer, UNDER_LIVE_SUCCESS);
    assert!(
        game.db
            .get_card(newcomer)
            .is_some_and(|c| c.ability.contains("\u{30e9}\u{30a4}\u{30d6}\u{6210}\u{529f}\u{6642}")),
        "precondition: the under-card must really print a ライブ成功時 ability"
    );
    game.state.player1.stage.stage = [-1, kotori, -1];
    game.state.player1.stage.place_under_card(MemberArea::Center, newcomer);
    let deck_before = game.state.player1.main_deck.cards.clone();

    fire_live_success(&mut game, live);

    // 「〜てもよい」 is carried as `allow_skip` on the under_member selection
    // itself (not a separate Pay/Skip gate): taking = select_indices(&[0]),
    // declining = an empty selection.
    let mut deploy_picks = 0usize;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        match choice {
            Choice::SelectCard { zone, .. } if zone.as_str() == "under_member" => {
                deploy_picks += 1;
                game.select_indices(&[0]);
            }
            Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!(
                "Q289: an unexpected prompt means the newcomer's ライブ成功時 fired: \
                 {other:?} — {}",
                game.pending_choice_summary()
            ),
        }
        assert!(deploy_picks <= 4, "runaway prompt loop");
    }

    assert_eq!(deploy_picks, 1, "one pick: the under-card to deploy");
    assert!(
        game.state.player1.stage.stage.contains(&newcomer),
        "the under-card really appeared on stage — otherwise the test is vacuous"
    );
    assert_eq!(
        game.state.player1.main_deck.cards, deck_before,
        "Q289: the newcomer's ライブ成功時 「デッキの上から3枚見る…」 must not run"
    );
}

// ---------------------------------------------------------------------------
// Positive controls — the "did not fire" assertions above are only meaningful
// if the SAME ability demonstrably fires when its owner is present at the scan.
// ---------------------------------------------------------------------------

#[test]
fn control_q288_the_newcomers_live_start_does_fire_when_it_is_staged_from_the_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let member = game.new_id(NEWCOMER);
    game.assert_card_identity(member, NEWCOMER);
    game.state.player1.stage.stage = [member, -1, -1];
    // The ライブ開始時 cost is 「手札を1枚控え室に置いてもよい」 — with an empty
    // hand the engine skips it silently, which would make this control fail for
    // the wrong reason. Seed an eligible hand card.
    game.add_to_hand(game.new_id("PL!HS-PR-021-PR"));

    // Fire the MEMBER's own ライブ開始時 directly: no live card is needed, and
    // this proves the harness can observe that exact ability before the
    // newcomer-only absence assertion is trusted.
    fire_live_start(&mut game, member);

    match game.get_pending_choice().clone() {
        Choice::SelectCard { zone, allow_skip, .. } => {
            assert_eq!(zone.as_str(), "hand", "the ライブ開始時 asks for a hand discard");
            assert!(allow_skip, "「してもよい」 — this is an optional discard");
            game.select_indices(&[0]); // pay: discard one hand card
        }
        other => panic!("the newcomer's ライブ開始時 did not fire: {other:?}"),
    }
    let gained: i16 = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .filter(|&&id| id != -1)
        .map(|&id| game.state.mods.get_heart_modifier(id, HeartColor::Heart01))
        .sum();
    assert!(
        gained > 0,
        "the discarded card's group heart01 must reach a stage member — this is \
         the observable the Q288 absence test relies on"
    );
}

#[test]
fn control_q289_the_newcomers_live_success_does_fire_when_it_is_staged_from_the_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let live = game.id("PL!-sd1-020-SD"); // abilityless live
    let member = game.id(UNDER_LIVE_SUCCESS);
    game.assert_card_identity(member, UNDER_LIVE_SUCCESS);
    game.state.player1.stage.stage = [member, -1, -1];

    fire_live_success(&mut game, live);

    let seen = game.pending_choice_summary();
    assert!(
        game.has_pending_choice(),
        "the under-card's ライブ成功時 must raise the 「見る…順番で置く」 prompt, \
         otherwise Q289's absence assertion proves nothing"
    );
    // Answer with the strict dispatch the Q289 absence test rejects, proving
    // this harness can observe that exact prompt type.
    match game.get_pending_choice().clone() {
        Choice::SelectCard { .. } | Choice::SelectTarget { .. } | Choice::SelectPosition { .. } => {
            game.select_indices(&[0]);
        }
        other => panic!("unexpected control prompt: {other:?} — {seen}"),
    }
}

#[test]
fn q289_declining_the_optional_deploy_never_creates_a_newcomer_to_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let live = game.id("PL!-sd1-020-SD");
    let kotori = game.id(KOTORI);
    let newcomer = game.id(UNDER_LIVE_SUCCESS);
    game.state.player1.stage.stage = [-1, kotori, -1];
    game.state.player1.stage.place_under_card(MemberArea::Center, newcomer);
    let deck_before = game.state.player1.main_deck.cards.clone();

    fire_live_success(&mut game, live);
    match game.get_pending_choice().clone() {
        Choice::SelectCard { zone, allow_skip, .. } if zone.as_str() == "under_member" => {
            assert!(allow_skip);
            game.select_indices(&[]); // decline
        }
        other => panic!("expected the optional under-member selection, got {other:?}"),
    }
    game.state.process_pending_auto_abilities("p1");

    assert!(
        !game.state.player1.stage.stage.contains(&newcomer),
        "declining leaves the card under ことり, so there is no newcomer at all"
    );
    assert_eq!(game.state.player1.main_deck.cards, deck_before);
}
