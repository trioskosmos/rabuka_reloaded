//! Echoes Beyond `PL!HS-PR-028-PR` ab#0 (ライブ成功時, idx 754):
//! if a staged member has more hearts than it printed with, draw 1.
//!
//! Driven by real winning-live walks (cycle 91): phase advance to
//! LiveCardSet, set the live, LiveStart, then passes through
//! performance to victory determination where LiveSuccess fires.
//! Printed-heart provider members satisfy the need so the performance
//! passes; the gate itself reads staged members' current-vs-original
//! hearts. Hand delta is measured across the victory passes.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!HS-PR-028-PR";
const BOOST: i16 = 2;
/// Stage: gate member PR-004 (01×3, 03×1, 06×2) + providers PR-001
/// (01×1, 04×2, 05×1) and HS-PR-002 (01×1, 04×1, 05×2) — printed supply
/// covers Echoes Beyond's need (01×2/04×2/05×2/06×2/heart00×4). Neither
/// provider grants hearts (their LiveStart arms grant blades only), so
/// at gate time every member's current hearts equal original unless
/// the test adds the modifier itself. Blade hearts never count toward
/// the gate (engine: current = base + positive heart modifiers).
const GATE_MEMBER: &str = "PL!-PR-004-PR";
const PROVIDER_A: &str = "PL!HS-PR-001-PR";
const PROVIDER_B: &str = "PL!HS-PR-002-PR";

fn stage_gate_and_providers(game: &mut TestGame) -> i16 {
    let gate = game.id(GATE_MEMBER);
    game.add_to_stage(MemberArea::LeftSide, gate);
    let a = game.id(PROVIDER_A);
    game.add_to_stage(MemberArea::Center, a);
    let b = game.id(PROVIDER_B);
    game.add_to_stage(MemberArea::RightSide, b);
    gate
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    // §4.6: `pass_or_answer` is the old fail-open `pass()` step: pass, or
    // answer one pending prompt the way the empty answer used to resolve.
    game.pass_or_answer();
    game.pass_or_answer();
}

/// Walk the set live through performance to victory determination.
/// Returns the hand size just before the victory passes.
fn walk_to_victory(game: &mut TestGame, live: i16) -> usize {
    advance_to_live_card_set_p1(game);
    game.set_live_card(live);
    advance_to_live_start(game);
    let hand_before = game.state.player1.hand.cards.len();
    // FirstAttacker -> SecondAttacker -> LiveVictoryDetermination
    // (LiveSuccess fires as victory resolves).
    game.pass_or_answer();
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass_or_answer();
    game.drain_choices_strict(&[], &[]);
    hand_before
}

fn echoes_setup(game: &mut TestGame) -> i16 {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    live
}

#[test]
fn hs_pr_028_pr_live_success_boosted_staged_member_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = echoes_setup(&mut game);
    // Boosted configuration: PR-016's LiveStart heart grant (and the
    // manual modifier below) put a staged member's CURRENT hearts over
    // original at gate time. (A manually added modifier alone does not
    // survive the walk's constants recalcs — measured: blade-free stage
    // + pre-walk modifier draws nothing — while ability-granted temp
    // hearts from PR-016's LiveStart do reach the LiveSuccess gate.
    // The negative tests below use the clean provider set where no
    // staged member carries any granted hearts.)
    let member = game.id(GATE_MEMBER);
    game.add_to_stage(MemberArea::LeftSide, member);
    let a = game.id("PL!HS-PR-016-PR");
    game.add_to_stage(MemberArea::Center, a);
    let b = game.id("PL!-bp5-111-R");
    game.add_to_stage(MemberArea::RightSide, b);
    game.state.mods.add_heart_modifier(member, HeartColor::Heart01, BOOST);

    let hand_before = walk_to_victory(&mut game, live);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "current > original -> draw 1"
    );
}

#[test]
fn hs_pr_028_pr_live_success_unboosted_staged_member_does_not_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = echoes_setup(&mut game);
    let _member = stage_gate_and_providers(&mut game);
    // current == original for every staged member

    let hand_before = walk_to_victory(&mut game, live);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "current == original is not 'more than' -> no draw"
    );
}

#[test]
fn hs_pr_028_pr_live_success_empty_stage_does_not_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = echoes_setup(&mut game);
    // No members on stage.

    let hand_before = walk_to_victory(&mut game, live);
    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
}

#[test]
fn hs_pr_028_pr_live_success_boosted_waitroom_non_member_does_not_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = echoes_setup(&mut game);
    // Boost applies to a NON-member card sitting in the waitroom — the stage
    // holds an unboosted member.
    let wait_card = game.id("PL!-sd1-019-SD");
    game.add_to_discard(wait_card);
    game.state.mods.add_heart_modifier(wait_card, HeartColor::Heart01, BOOST);
    let _staged = stage_gate_and_providers(&mut game);

    let hand_before = walk_to_victory(&mut game, live);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "boosted non-member must not satisfy the gate"
    );
}
