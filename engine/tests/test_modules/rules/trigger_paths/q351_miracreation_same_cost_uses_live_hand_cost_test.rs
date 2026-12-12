//! Q351 — みらくりえーしょん `PL!HS-bp8-021-L` (ライブ開始時): return a
//! 『みらくらぱーく！』 member on your stage to hand, then deploy from hand a
//! 『みらくらぱーく！』 member **with the same cost as the returned member**.
//!
//! The ruling's edge is 安養寺姫芽 `PL!HS-bp6-006-R＋`: printed cost 20, but
//! her 常時 makes her hand cost drop by 2 per 『みらくらぱーく！』 member on
//! stage. When she herself is the returned member she is *treated as a
//! 20-cost returned member*, yet:
//!
//! * another 『みらくらぱーく！』 member still on stage → in hand she costs
//!   18 ≠ 20 → she **cannot** be the redeployed member;
//! * no other 『みらくらぱーく！』 member on stage → she costs 20 → she
//!   **can** be redeployed.
//!
//! So the same-cost test reads the candidate's LIVE (effective) hand cost at
//! deploy time, not its printed cost. These tests pin both branches of the
//! ruling plus a distractor (a cost-2 return deploys the cost-2 newcomer,
//! never 姫芽 at her reduced 18) and the decline branch. Idiom copied from
//! `q288_q289_…_test.rs` (same live card, same prompt shapes).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::turn::TurnEngine;

const MIRAKURI: &str = "PL!HS-bp8-021-L";
/// 安養寺姫芽 — printed cost 20, hand cost −2 per Miracula member on stage.
const HIMEGYU: &str = "PL!HS-bp6-006-R＋";
/// 広報… `PL!HS-PR-021-PR` — cost 2 『みらくらぱーく！』 (q288's returned member).
const OTHER2: &str = "PL!HS-PR-021-PR";
/// `PL!HS-bp5-003-P` — cost 2 『みらくらぱーく！』 (q288's newcomer).
const NEWCOMER2: &str = "PL!HS-bp5-003-P";
const FILLER: &str = "PL!-sd1-010-SD";

fn fill_decks(game: &mut TestGame) {
    let f = game.new_id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);
    let live = game.id(MIRAKURI);
    game.assert_card_identity(live, MIRAKURI);
    game.state.player1.live_card_zone.cards.push(live);

    let hime = game.id(HIMEGYU);
    game.assert_card_identity(hime, HIMEGYU);
    assert_eq!(
        game.db.get_card(hime).and_then(|c| c.cost),
        Some(20),
        "premise: 姫芽's printed cost is 20 — the ruling's returned-member value"
    );
    assert_eq!(
        game.db.get_card(hime).and_then(|c| c.unit.as_deref()),
        Some("みらくらぱーく！"),
        "premise: 姫芽 is 『みらくらぱーく！』"
    );
    let other = game.id(OTHER2);
    assert_eq!(
        game.db.get_card(other).and_then(|c| c.cost),
        Some(2),
        "premise: the second Miracula fixture costs 2"
    );
    (game, live)
}

/// Answer the 「戻してもよい」 gate. `yes=true` picks Pay (option 1).
fn answer_optional(game: &mut TestGame, yes: bool) {
    match game.get_pending_choice().clone() {
        Choice::SelectTarget { target, options, .. } => {
            assert_eq!(
                target.as_str(),
                "conditional_optional",
                "expected the return-or-not gate, got {}",
                game.pending_choice_summary()
            );
            assert_eq!(options.as_ref().map(|o| o.len()), Some(2));
            game.select_choice_option(if yes { 1 } else { 0 });
        }
        other => panic!("expected the optional gate, got {other:?}"),
    }
}

struct Tally {
    stage_picks: usize,
    hand_picks: usize,
    auto_picks: usize,
}

/// Drain prompts strictly after the gate: the stage return pick resumes
/// directly with the STAGE SLOT under test (callers arrange it; the
/// generated-action helper forwards a `card_id` this effect's resume
/// misreads as a skip — diagnosed: state unchanged), while the hand deploy
/// pick answers through the generated path with the ORDINAL of
/// `deploy_card` inside the prompt's `filtered_indices` (the convention
/// `select_waitroom_card_filtered` uses). Any other prompt kind fails loudly.
fn drain(game: &mut TestGame, return_slot: usize, deploy_card: i16) -> Tally {
    let mut t = Tally { stage_picks: 0, hand_picks: 0, auto_picks: 0 };
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        match choice {
            Choice::SelectCard { zone, .. } if zone.as_str() == "stage" => {
                t.stage_picks += 1;
                TurnEngine::resume_with_choice(
                    &mut game.state,
                    None,
                    Some(smallvec::smallvec![return_slot]),
                )
                .expect("Q351: the stage return pick must resume");
            }
            Choice::SelectCard { zone, filtered_indices, .. } if zone.as_str() == "hand" => {
                t.hand_picks += 1;
                let pos = game
                    .state
                    .player1
                    .hand
                    .cards
                    .iter()
                    .position(|&c| c == deploy_card)
                    .expect("Q351: the deployable card must be in hand at the prompt");
                let ordinal = filtered_indices
                    .as_ref()
                    .and_then(|fi| fi.iter().position(|&p| p == pos))
                    .unwrap_or_else(|| {
                        panic!("Q351: deployable card {deploy_card} (hand pos {pos}) not offered, filtered={filtered_indices:?}")
                    });
                game.select_indices(&[ordinal]);
            }
            Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => {
                t.auto_picks += 1;
                game.select_indices(&[]);
            }
            other => panic!("unexpected prompt: {other:?} — {}", game.pending_choice_summary()),
        }
        assert!(
            t.stage_picks + t.hand_picks + t.auto_picks <= 6,
            "runaway prompt loop"
        );
    }
    t
}

/// Q351 case 1 — another 『みらくらぱーく！』 member remains on stage, so the
/// returned 姫芽's live hand cost is 18 ≠ 20: no deploy, and crucially NO
/// hand deploy prompt at all.
#[test]
fn q351_with_another_miracula_her_cost_is_18_and_no_redeploy() {
    let (mut game, live) = setup();
    let hime = game.new_id(HIMEGYU);
    let other = game.new_id(OTHER2);
    let copy = game.new_id(HIMEGYU);
    // 姫芽 in slot 1: the drain's direct resume names her slot explicitly.
    game.state.player1.stage.stage = [other, hime, -1];
    game.add_to_hand(copy);

    fire_live_start(&mut game, live);
    answer_optional(&mut game, true);
    // 姫芽 sits in slot 1 (centre): the return pick resumes with her slot.
    let t = drain(&mut game, 1, copy);

    assert!(
        game.state.player1.hand.cards.contains(&hime),
        "Q351: the staged 姫芽 was returned to hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&copy),
        "Q351: the hand copy was NOT deployed (18 ≠ 20)"
    );
    assert!(
        game.state.player1.stage.stage.contains(&other),
        "Q351: the other Miracula member stays on stage"
    );
    assert_eq!(
        game.state.player1.stage.stage.iter().filter(|&&c| c == copy).count(),
        0,
        "Q351: the copy must not appear on stage"
    );
    assert_eq!(
        t.hand_picks, 0,
        "Q351: there must be NO deploy prompt — no hand card has cost 20"
    );
    assert_eq!(t.auto_picks, 0, "Q351: no auto-ability ordering may appear");

    // Premise pin for the branch: with one Miracula left on stage her live
    // hand cost really is 18 — that is what excluded her.
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.effective_cost(copy, 20),
        18,
        "Q351 premise: 20 − 2×1 staged Miracula = 18 after the return"
    );
}

/// Q351 case 2 — she is the ONLY 『みらくらぱーく！』 member: returned at
/// "20", her hand cost is still 20, so the redeploy happens.
#[test]
fn q351_alone_her_cost_is_20_and_she_redeploys() {
    let (mut game, live) = setup();
    let hime = game.new_id(HIMEGYU);
    let copy = game.new_id(HIMEGYU);
    game.state.player1.stage.stage = [hime, -1, -1];
    game.add_to_hand(copy);

    fire_live_start(&mut game, live);
    answer_optional(&mut game, true);
    let t = drain(&mut game, 0, copy);

    assert!(
        game.state.player1.stage.stage.contains(&copy),
        "Q351: with no other Miracula member, the 20-cost 姫芽 redeploys"
    );
    assert!(
        game.state.player1.hand.cards.contains(&hime),
        "Q351: the returned original stays in hand (the copy was deployed)"
    );
    assert_eq!(
        t.hand_picks, 1,
        "Q351: exactly one hand deploy prompt must occur"
    );
    assert_eq!(t.auto_picks, 0, "Q351: no auto-ability ordering may appear");
}

/// Q351 distractor — return the cost-2 member instead. The deploy filter
/// targets the RETURNED member's cost (2): the cost-2 newcomer deploys and
/// the 20-print 姫芽 copy stays in hand. Arrangement mirrors q288 (single
/// staged returnee, newcomer first in hand) so the deploy pick is the
/// proven one-candidate-list shape; the effective-cost exclusion itself is
/// pinned by the two ruling cases above.
#[test]
fn q351_cost_two_return_deploys_the_cost_two_newcomer_not_himegyu() {
    let (mut game, live) = setup();
    let other = game.new_id(OTHER2);
    let newcomer = game.new_id(NEWCOMER2);
    let copy = game.new_id(HIMEGYU);
    assert_eq!(
        game.db.get_card(newcomer).and_then(|c| c.cost),
        Some(2),
        "premise: the newcomer costs 2, matching the returned member"
    );
    game.state.player1.stage.stage = [other, -1, -1];
    game.add_to_hand(newcomer);
    game.add_to_hand(copy);

    fire_live_start(&mut game, live);
    answer_optional(&mut game, true);
    let t = drain(&mut game, 0, newcomer);

    assert!(
        game.state.player1.stage.stage.contains(&newcomer),
        "Q351: the cost-2 newcomer is the same-cost deploy"
    );
    assert!(
        game.state.player1.hand.cards.contains(&copy),
        "Q351: 姫芽 stays in hand — a 20-cost card is not a cost-2 deploy"
    );
    assert!(
        game.state.player1.hand.cards.contains(&other),
        "Q351: the returned cost-2 member is in hand"
    );
    assert_eq!(t.hand_picks, 1, "Q351: exactly one deploy prompt");
    assert_eq!(t.auto_picks, 0, "Q351: no auto-ability ordering may appear");
}

/// Q351 decline branch — 「手札に戻してもよい」 declined: nobody moves.
#[test]
fn q351_declining_the_return_moves_nobody() {
    let (mut game, live) = setup();
    let hime = game.new_id(HIMEGYU);
    let copy = game.new_id(HIMEGYU);
    game.state.player1.stage.stage = [hime, -1, -1];
    game.add_to_hand(copy);

    fire_live_start(&mut game, live);
    answer_optional(&mut game, false);

    assert!(
        !game.has_pending_choice(),
        "Q351: declining the optional return must end the ability quietly"
    );
    assert!(
        game.state.player1.stage.stage.contains(&hime),
        "Q351: declined — 姫芽 never left the stage"
    );
    assert!(
        game.state.player1.hand.cards.contains(&copy),
        "Q351: declined — the hand copy was not deployed"
    );
}
