//! `PL!N-bp7-007-P` 優木せつ菜 ab#2 (ライブ成功時):
//!
//!   自分のエネルギーデッキから、エネルギーカード1枚をこのメンバーの下に置く。
//!
//! The baseline listed idx 1261 as covered-but-undriven: existing tests pin
//! the 常時 heart arms and the sibling `PL!SP-bp7-007` live-success, but nothing
//! walked a real live so that THIS stage member's ライブ成功時 hands the
//! `place_energy_under_member` over itself.
//!
//! Load-bearing clauses pinned here:
//!   * the card comes from the OWNER's energy deck, not the main deck or zone;
//!   * it is placed UNDER the activating member (exactly one stage member, so
//!     there is no ambiguity);
//!   * it fires only on a successful live.
//!
//! @covers PL!N-bp7-007 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::Phase;
use rabuka_engine::zones::MemberArea;

const SETSUNA: &str = "PL!N-bp7-007-P";
const CHASE: &str = "PL!N-bp5-028-L"; // need heart02:2 + heart05:1
const FAIL_LIVE: &str = "PL!-bp3-021-L"; // need heart01:3 + heart06:4 + heart0:7
const ENERGY: &str = "LL-E-001-SD";

struct Walk {
    game: TestGame,
    setsuna: i16,
}

fn walk_live_with(live_no: &str) -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(ENERGY);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let setsuna = game.new_id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    game.state.player1.stage.stage = [setsuna, -1, -1];
    // Base hearts are h02:1 + h03:1 + h05:1; CHASE! needs h02:2 + h05:1. One
    // extra heart02 fills it without crossing CHASE!'s 4-heart02 live-start gate.
    // The energy deck (seat 0 = P1) is what the ability draws from.
    fill_energy_deck(&mut game, 0, 8);
    game.state.mods.add_heart_modifier(setsuna, HeartColor::Heart02, 1);

    let live = game.id(live_no);
    game.assert_card_identity(live, live_no);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    Walk { game, setsuna }
}

fn finish(game: &mut TestGame) {
    game.pass();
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

fn under(setsuna: &TestGame, id: i16) -> Vec<i16> {
    setsuna
        .state
        .player1
        .stage
        .get_under_cards(MemberArea::LeftSide)
        .iter()
        .copied()
        .chain(
            setsuna
                .state
                .player1
                .stage
                .get_under_cards(MemberArea::Center)
                .iter()
                .copied(),
        )
        .chain(
            setsuna
                .state
                .player1
                .stage
                .get_under_cards(MemberArea::RightSide)
                .iter()
                .copied(),
        )
        .filter(|&c| c == id || setsuna.db.get_card(c).map(|x| x.is_energy()).unwrap_or(false))
        .collect()
}

/// On a real successful live, one energy card is drawn from the owner's energy
/// deck and placed under the activating member.
#[test]
fn live_success_places_one_energy_under_the_member() {
    let mut w = walk_live_with(CHASE);
    let deck_before = w.game.state.player1.energy_deck.cards.len();
    let under_before = under(&w.game, w.setsuna).len();

    finish(&mut w.game);

    assert!(
        w.game.state.p1_live_success_this_turn,
        "precondition: the live must SUCCEED"
    );
    assert!(
        deck_before >= 1,
        "precondition: the energy deck must have a card to place, got {deck_before}"
    );
    assert_eq!(
        w.game.state.player1.energy_deck.cards.len(),
        deck_before - 1,
        "one energy card left the owner's energy deck"
    );
    assert_eq!(
        under(&w.game, w.setsuna).len(),
        under_before + 1,
        "one energy card was placed under the activating member"
    );
}

/// EDGE: a failed live places nothing under the member.
#[test]
fn failed_live_places_no_energy_under_member() {
    let mut w = walk_live_with(FAIL_LIVE);
    let deck_before = w.game.state.player1.energy_deck.cards.len();
    let under_before = under(&w.game, w.setsuna).len();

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
    assert_eq!(w.game.state.player1.energy_deck.cards.len(), deck_before);
    assert_eq!(under(&w.game, w.setsuna).len(), under_before);
}
