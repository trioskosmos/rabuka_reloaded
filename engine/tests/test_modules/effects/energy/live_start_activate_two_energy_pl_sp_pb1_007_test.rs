//! PL!SP-pb1-007-P＋ / -R 米女メイ (ab#0, ライブ開始時):
//! 「エネルギーを2枚アクティブにする。」
//!
//! Debut copies of this effect exist on other cards (PL!HS-bp1-001 etc.);
//! this is the ライブ開始時 print. Activation flips WAIT-side energy to
//! active, so the zone length never changes and the count is exactly 2.

use crate::helpers::*;

const MEI: &str = "PL!SP-pb1-007-P＋"; // 米女メイ, cost 4
const ENERGY: &str = "LL-E-001-SD";

#[test]
fn live_start_activates_exactly_two_waited_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let mei = game.id(MEI);
    game.assert_card_identity(mei, MEI);
    game.state.player1.stage.stage = [-1, mei, -1];

    // Five energy cards, only one active: activation flips the first two
    // waited cards across the active/wait boundary.
    for _ in 0..5 {
        game.state.player1.energy_zone.cards.push(game.id(ENERGY));
    }
    game.state.player1.energy_zone.set_active_count(1);

    fire_live_start(&mut game, mei);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "exactly 2 waited energy become active"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        5,
        "activation never adds or removes cards"
    );
}
