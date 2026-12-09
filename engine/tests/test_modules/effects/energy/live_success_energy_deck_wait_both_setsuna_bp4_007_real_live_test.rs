//! `PL!N-bp4-007-P` 優木せつ菜 ab#2 (ライブ成功時):
//!
//!   自分と相手はそれぞれ、自身のエネルギーデッキから、エネルギーカードを1枚
//!   ウェイト状態で置く。
//!
//! The baseline listed idx 96 as covered-but-undriven: existing tests only
//! assert the 常時/登場 arms or fire the resolver directly. No test walked a real
//! live so that a stage member's ライブ成功時 hands this ability over itself.
//!
//! Load-bearing clauses pinned here:
//!   * both players — P1 AND P2 each place one card from their own energy deck;
//!   * the card comes off the ENERGY DECK, not the main deck or the waitroom;
//!   * 「ウェイト状態で置く」 — the placed card is waited (active count unchanged);
//!   * it fires only on a successful live (a failed live places nothing).
//!
//! @covers PL!N-bp4-007 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::Phase;

const SETSUNA: &str = "PL!N-bp4-007-P"; // stage member carrying the ライブ成功時 arm
const CHASE: &str = "PL!N-bp5-028-L"; // need heart02:2 + heart05:1 — Setsuna's base hearts fill it
const ENERGY: &str = "LL-E-001-SD";

struct Walk {
    game: TestGame,
    setsuna: i16,
    live: i16,
}

/// Stage Setsuna, fill BOTH players' energy decks, set CHASE! as the live card
/// and walk to the victory determination. CHASE!'s live-start ability does not
/// fire (Setsuna has only two heart02, below its four-heart02 gate), so her base
/// hearts heart02:2 + heart05:1 satisfy the live with no extra modifiers.
fn walk_live_with(live_no: &str) -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // Heart-free filler so the yell's deck-top reveal adds no surplus hearts.
    let filler = game.id(ENERGY);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let setsuna = game.new_id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    game.state.player1.stage.stage = [setsuna, -1, -1];

    // Both energy decks seeded distinctly is impossible (shared template id),
    // so seed different counts and assert deltas rather than identities.
    fill_energy_deck(&mut game, 0, 4); // seat 0 = player1
    fill_energy_deck(&mut game, 1, 4); // seat 1 = player2

    let live = game.id(live_no);
    game.assert_card_identity(live, live_no);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    Walk { game, setsuna, live }
}

fn walk_live() -> Walk {
    walk_live_with(CHASE)
}

/// Finish the live (success) and resolve every ライブ成功時 prompt. Returns to a
/// quiet choice queue at the determination window.
fn finish_success(game: &mut TestGame) {
    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live must SUCCEED for ライブ成功時 to run. Got:\n{}",
        game.pending_choice_summary()
    );
    while game.has_pending_choice() {
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                game.select_option(0)
            }
            other => panic!("unexpected ライブ成功時 prompt: {other:?}"),
        }
    }
}

fn energy_count(game: &TestGame, player: u8) -> (usize, usize) {
    let p = game.state.seat_player(player);
    (p.energy_deck.cards.len(), p.energy_zone.cards.len())
}

fn active_count(game: &TestGame, player: u8) -> u8 {
    game.state.seat_player(player).energy_zone.active_energy_count
}

/// On a real successful live, BOTH players draw one energy card from their own
/// energy deck into the energy zone in WAIT state.
#[test]
fn live_success_places_one_wait_energy_for_both_players() {
    let mut w = walk_live();
    let (p1_deck_before, p1_zone_before) = energy_count(&w.game, 0);
    let (p2_deck_before, p2_zone_before) = energy_count(&w.game, 1);
    let p1_active_before = active_count(&w.game, 0);
    let p2_active_before = active_count(&w.game, 1);

    finish_success(&mut w.game);

    let (p1_deck_after, p1_zone_after) = energy_count(&w.game, 0);
    let (p2_deck_after, p2_zone_after) = energy_count(&w.game, 1);
    assert_eq!(
        p1_deck_after,
        p1_deck_before - 1,
        "P1: one card left the energy deck"
    );
    assert_eq!(
        p1_zone_after,
        p1_zone_before + 1,
        "P1: one card entered the energy zone"
    );
    assert_eq!(
        p2_deck_after,
        p2_deck_before - 1,
        "P2: one card left the energy deck"
    );
    assert_eq!(
        p2_zone_after,
        p2_zone_before + 1,
        "P2: one card entered the energy zone"
    );
    assert_eq!(
        active_count(&w.game, 0),
        p1_active_before,
        "P1: the placed card is WAITED — active count is unchanged"
    );
    assert_eq!(
        active_count(&w.game, 1),
        p2_active_before,
        "P2: the placed card is WAITED — active count is unchanged"
    );
}

/// EDGE: with no live success the arm does not run — neither player's energy
/// deck is touched. 愛してるばんざーい! needs heart01:3 + heart06:4 + heart0:7,
/// which Setsuna's heart02:2 / heart05:2 / heart06:2 cannot fill.
#[test]
fn failed_live_places_no_energy() {
    let mut w = walk_live_with("PL!-bp3-021-L");
    let (p1_deck_before, _) = energy_count(&w.game, 0);
    let (p2_deck_before, _) = energy_count(&w.game, 1);
    w.game.pass();
    while w.game.has_pending_choice() {
        match w.game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => w.game.select_indices(&[]),
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                w.game.select_option(0)
            }
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    assert!(
        !w.game.state.p1_live_success_this_turn,
        "precondition: this live must FAIL"
    );
    let (p1_deck_after, _) = energy_count(&w.game, 0);
    let (p2_deck_after, _) = energy_count(&w.game, 1);
    assert_eq!(
        p1_deck_after, p1_deck_before,
        "P1 energy deck untouched on a failed live"
    );
    assert_eq!(
        p2_deck_after, p2_deck_before,
        "P2 energy deck untouched on a failed live"
    );
}
