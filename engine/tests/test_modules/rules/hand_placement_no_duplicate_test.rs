//! A revealed card that is already in the hand must not be added a second time.
//!
//! PL!-pb1-031-L 輝夜の城で踊りたい 「ライブ成功時: 手札を1枚控え室に置いてもよい。
//! エールにより公開された自分のカードの中から、『μ's』のメンバーカードを1枚
//! 手札に加える」 - the revealed pool is a visibility SNAPSHOT, and a card can
//! already have reached the hand since it was revealed (a draw, a tutor). Moving
//! it "from revealed to hand" is then a no-op; adding it anyway put the same
//! physical card in the hand twice (found by the 1000-deck corpus smoke: the
//! arena conservation gate caught 2 copies of one id in p1.hand).

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_setup;

const LIVE: &str = "PL!-pb1-031-L"; // 輝夜の城で踊りたい
const MUS_MEMBER: &str = "PL!-sd1-010-SD"; // 高坂穂乃果
const FODDER: &str = "PL!-sd1-013-SD";

#[test]
fn moving_a_revealed_card_that_is_already_in_hand_does_not_duplicate_it() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let mus = game.id(MUS_MEMBER);
    let fodder = game.id(FODDER);
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(mus);
    game.state.player1.hand.cards.push(fodder);
    // The reveal snapshot still lists the member even though it is in hand.
    // Pushed through the real reveal door: an entry with no owner meta is
    // eligible for NEITHER seat (fail-closed), and the ability's
    // 「自分のカード」 scope would then have nothing to offer.
    game.state.push_revealed_card(
        mus,
        None,
        false,
        Some(0),
        rabuka_engine::core::types::RevealType::Yell,
    );

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");

    let mut guard = 0;
    while game.state.get_pending_choice().is_some() {
        guard += 1;
        assert!(
            guard < 10,
            "runaway prompt: {}",
            game.pending_choice_summary()
        );
        let acts = game_setup::generate_possible_actions(&game.state);
        // Pay the discard cost with the fodder when it is offered; otherwise
        // take the μ's member (the add prompt).
        let pick = acts
            .iter()
            .position(|a| a.parameters.as_ref().and_then(|p| p.card_id) == Some(fodder))
            .or_else(|| {
                acts.iter()
                    .position(|a| a.parameters.as_ref().and_then(|p| p.card_id) == Some(mus))
            })
            .unwrap_or(0);
        game.select_indices(&[pick]);
    }

    let copies = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&c| c == mus)
        .count();
    assert_eq!(
        copies, 1,
        "the same physical card must not be in the hand twice"
    );
}
