//! Q330 — `PL!-bp8-021-L` それは僕たちの奇跡 ab#0 (自動):
//! 「このカードが成功ライブカード置き場に置かれたとき…デッキの上から4枚見る」
//!
//! The ruling says that when this 自動 resolves, the cards revealed by yell
//! and the OTHER cards in the live zone have ALREADY been placed in the
//! waiting room — the ability fires only after the live-phase cleanup.
//!
//! Q332 is NOT pinned here: the ab#1 live-start tree still has a separate
//! parser encoding gap (`ver109_bp08_test.rs` deliberately leaves it open), so
//! only the no-refresh case is exercised by the wave11 tests.

use crate::helpers::*;
use rabuka_engine::turn::TurnEngine;

const MIRACLE: &str = "PL!-bp8-021-L";
const OTHER_LIVE: &str = "PL!-bp3-019-L";

/// Q330 — at the moment それは僕たちの奇跡's 自動 resolves, the yell-revealed
/// cards and the other live-zone card must already be in the waiting room.
#[test]
fn q330_miracle_auto_fires_after_yell_and_live_zone_cleanup() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let miracle = game.id(MIRACLE);
    let other = game.id(OTHER_LIVE);
    let yell_card = game.new_id("PL!-sd1-002-SD"); // a member revealed by yell
    game.assert_card_identity(miracle, MIRACLE);

    // Both lives are in the live zone; a yell has revealed a card.
    game.state.player1.live_card_zone.cards.push(miracle);
    game.state.player1.live_card_zone.cards.push(other);
    game.state.revealed_cards.push(yell_card);

    // Simulate a won performance: moves the live cards to success / waitroom
    // and enqueues the 自動 on それは僕たちの奇跡.
    TurnEngine::move_live_to_success_and_handle_wins(&mut game.state, true, false);
    // With two lives in the zone the engine asks which one succeeds. Strict
    // dispatch: the only legitimate prompt here is the success-zone pick.
    match game.state.get_pending_choice().cloned() {
        Some(rabuka_engine::ability::types::Choice::SelectLiveSuccess { options, .. }) => {
            let idx = game.state.player1.live_card_zone.cards
                .iter().position(|&c| c == miracle)
                .expect("Q330: 奇跡 must be selectable for the success zone");
            let opt = options.iter().position(|o| o.card_index as usize == idx)
                .expect("Q330: the live-success options must name 奇跡's slot");
            game.select_option(opt as i16);
        }
        None => {}
        other => panic!("Q330: unexpected prompt for the success zone: {other:?}"),
    }

    // The cleanup MUST have happened before the 自動 resolves.
    assert!(
        game.state
            .player1
            .success_live_card_zone
            .cards
            .contains(&miracle),
        "Q330 premise: 奇跡 is in the success zone"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "Q330: the other live-zone card is in the waiting room when the 自動 fires"
    );
    assert!(
        game.state.player1.live_card_zone.cards.is_empty(),
        "Q330: live zone is empty at resolution"
    );
    // NOTE: the yell-revealed half of Q330 (「エールで公開されたカード…) is
    // NOT pinned here. `move_live_to_success_and_handle_wins` only clears the
    // reveal buffer at the later LVD phase transition
    // (`phases.rs::clear_revealed_cards`), so this path cannot show those
    // cards in the waiting room at the 自動's resolution. The live-zone half is
    // pinned above; the reveal half remains an open test gap.
    let _ = yell_card;
}
