//! Tiny Stars `PL!SP-bp1-024-L` ab#1 (ライブ成功時, idx 622):
//!
//!   自分のステージに「澁谷かのん」と「唐 可可」がいる場合、カードを1枚引く。
//!
//! The gate is a compound `and` of TWO name conditions, so a test that only
//! stages one of the two names (or stages both on the opponent's stage) must
//! observe no draw at all.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const TINY_STARS: &str = "PL!SP-bp1-024-L";
const KANON: &str = "PL!SP-sd1-001-SD"; // 澁谷かのん
const KEKE: &str = "PL!SP-sd1-002-SD"; // 唐 可可
const FILLER: &str = "PL!-sd1-010-SD";

/// Live card in the live zone, both decks stocked, empty stage.
fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(TINY_STARS);
    game.assert_card_identity(live, TINY_STARS);
    game.state.player1.live_card_zone.cards.push(live);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    (game, live)
}

fn fire_live_success(game: &mut TestGame, live: i16) {
    fire_trigger(game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
}

/// Both printed names on the OWN stage: exactly one card is drawn.
#[test]
fn tiny_stars_live_success_draws_with_kanon_and_keke() {
    let (mut game, live) = setup();
    let kanon = game.id(KANON);
    let keke = game.id(KEKE);
    game.state.player1.stage.stage = [kanon, keke, -1];

    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    fire_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "both 「澁谷かのん」 and 「唐 可可」 on stage → draw 1"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "the drawn card left the deck"
    );
}

/// Only Kanon: the compound `and` is not satisfied.
#[test]
fn tiny_stars_live_success_no_draw_with_kanon_only() {
    let (mut game, live) = setup();
    let kanon = game.id(KANON);
    game.state.player1.stage.stage = [kanon, -1, -1];

    let hand_before = game.state.player1.hand.cards.len();
    fire_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "「唐 可可」 missing → no draw"
    );
}

/// Only Keke: the other half of the compound is missing.
#[test]
fn tiny_stars_live_success_no_draw_with_keke_only() {
    let (mut game, live) = setup();
    let keke = game.id(KEKE);
    game.state.player1.stage.stage = [-1, keke, -1];

    let hand_before = game.state.player1.hand.cards.len();
    fire_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "「澁谷かのん」 missing → no draw"
    );
}

/// Both names on the OPPONENT's stage: the condition reads 「自分のステージ」.
#[test]
fn tiny_stars_live_success_ignores_opponent_named_members() {
    let (mut game, live) = setup();
    let kanon = game.id(KANON);
    let keke = game.id(KEKE);
    game.state.player2.stage.stage = [kanon, keke, -1];

    let hand_before = game.state.player1.hand.cards.len();
    fire_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "the names must be on the OWN stage, not the opponent's"
    );
}
