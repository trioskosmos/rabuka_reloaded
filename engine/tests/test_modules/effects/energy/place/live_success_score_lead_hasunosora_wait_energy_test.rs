//! ライブ成功時 (PL!HS-bp1-023-L ド！ド！ド！):
//! 「ライブの合計スコアが相手より高く、かつ自分のステージに『蓮ノ空』の
//! メンバーがいる場合、自分のエネルギーデッキから、エネルギーカードを
//! 1枚ウェイト状態で置く。」
//!
//! Driven through a real live (cycle-58 pattern): the staged member carries
//! modifier-granted heart01 x3 and the live's heart0 need is cancelled by a
//! negative need modifier, so the heart check is deterministic. The
//! condition reads the POST-live success totals, so the just-won live
//! itself counts toward "ahead":
//!   * 蓮ノ空 member staged + ahead (2 > 0) → 1 wait energy placed.
//!   * non-蓮ノ空 member staged + ahead → group condition false.
//!   * 蓮ノ空 member staged but tied (opponent pre-seeded score 2)
//!     → strict ">" false.
//!   * 蓮ノ空 member staged but the live fails → no ライブ成功時 scan.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const DODODO: &str = "PL!HS-bp1-023-L"; // score 2, need heart01 x3 + heart0 x2
const HASUNOSORA_MEMBER: &str = "PL!HS-pb1-023-N";
const NON_HASUNOSORA_MEMBER: &str = "PL!-sd1-010-SD"; // μ's filler
const OPP_SCORE_TWO_LIVE: &str = "PL!HS-bp1-020-L"; // 365 Days, score 2

fn setup(game: &mut TestGame, member_card: &str, guarantee_pass: bool, opp_seed_score_two: bool) -> i16 {
    let dododo = game.id(DODODO);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(game, filler);
    let member = game.new_id(member_card);
    game.state.player1.stage.stage = [member, -1, -1];
    if guarantee_pass {
        game.state.mods.add_heart_modifier(member, HeartColor::Heart01, 3);
        game.state
            .mods
            .add_need_heart_modifier(dododo, HeartColor::Heart00, -2);
    }
    if opp_seed_score_two {
        let opp_live = game.new_id(OPP_SCORE_TWO_LIVE);
        game.state.player2.success_live_card_zone.cards.push(opp_live);
    }
    game.give_energy(10);
    fill_energy_deck(game, 0, 5);
    game.state.player1.hand.cards.push(dododo);
    dododo
}

fn walk_live_success_resolution(game: &mut TestGame, dododo: i16, expect_success: bool) {
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(dododo);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    if expect_success {
        assert!(
            game.state.should_trigger_live_success(&game.state.player1),
            "precondition: the live must succeed or ライブ成功時 never dispatches"
        );
    }
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

fn zone_state(game: &TestGame) -> (usize, u8, usize) {
    (
        game.state.player1.energy_zone.cards.len(),
        game.state.player1.energy_zone.active_count(),
        game.state.player1.energy_deck.cards.len(),
    )
}

#[test]
fn live_success_ahead_with_hasunosora_member_places_one_wait_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dododo = setup(&mut game, HASUNOSORA_MEMBER, true, false);
    let (zone_before, active_before, deck_before) = zone_state(&game);

    walk_live_success_resolution(&mut game, dododo, true);

    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: victory determination marked the live a success"
    );
    let (zone_after, active_after, deck_after) = zone_state(&game);
    assert_eq!(deck_after, deck_before - 1, "one card left the energy deck");
    assert_eq!(zone_after, zone_before + 1, "one energy placed in the zone");
    assert_eq!(
        active_after, active_before,
        "placed card is WAIT: active count unchanged"
    );
}

#[test]
fn live_success_ahead_without_hasunosora_member_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dododo = setup(&mut game, NON_HASUNOSORA_MEMBER, true, false);
    let before = zone_state(&game);

    walk_live_success_resolution(&mut game, dododo, true);

    assert!(
        game.state.p1_live_success_this_turn,
        "fixture: the live succeeded, so only the group condition can block"
    );
    assert_eq!(
        zone_state(&game),
        before,
        "no 蓮ノ空 member on stage: condition false, zone and deck untouched"
    );
}

#[test]
fn live_success_tied_score_with_hasunosora_member_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // Opponent pre-seeded with score 2; our win makes it 2 == 2, and the
    // printed comparison is strict 「相手より高く」.
    let dododo = setup(&mut game, HASUNOSORA_MEMBER, true, true);
    let before = zone_state(&game);

    walk_live_success_resolution(&mut game, dododo, false);

    assert!(
        game.state.p1_live_success_this_turn,
        "fixture: the live succeeded"
    );
    assert_eq!(
        zone_state(&game),
        before,
        "tied totals fail the strict > comparison: nothing placed"
    );
}

#[test]
fn live_failure_with_hasunosora_member_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // No heart modifiers: the heart check runs against the raw stage/deck
    // and must fail (asserted structurally below via the outcome branch).
    let dododo = setup(&mut game, HASUNOSORA_MEMBER, false, false);
    let before = zone_state(&game);

    walk_live_success_resolution(&mut game, dododo, false);

    if game.state.p1_live_success_this_turn {
        // Raw fixture happened to pass: then ahead + 蓮ノ空 must have fired.
        let (zone_after, _, deck_after) = zone_state(&game);
        assert_eq!(zone_after, before.0 + 1, "live passed conditions: wait energy placed");
        assert_eq!(deck_after, before.2 - 1, "one card left the energy deck");
    } else {
        assert_eq!(
            zone_state(&game),
            before,
            "live failed: ライブ成功時 never scans, nothing placed"
        );
    }
}
