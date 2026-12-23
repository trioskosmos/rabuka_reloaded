//! PL!N-sd1-001-P/SD 中須かすみ (登場): 「自分のデッキの上からカードを5枚見る。
//! その中から『虹ヶ咲』のライブカードを1枚まで公開して手札に加えてもよい。
//! 残りを控え室に置く。」
//!
//! Pins the group+type filter of the take (a μ's live and a 虹ヶ咲 MEMBER are both
//! rejected) and the remainder sweep.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!N-sd1-001-SD";
const NIJI_LIVE: &str = "PL!N-sd1-025-SD"; // 虹ヶ咲 live
const MUS_LIVE: &str = "PL!-sd1-020-SD"; // μ's live
const NIJI_MEMBER: &str = "PL!N-sd1-002-SD"; // 虹ヶ咲 member
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn takes_the_nijigasaki_live_and_sweeps_the_rest() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    let niji_live = game.new_id(NIJI_LIVE);
    let mus_live = game.new_id(MUS_LIVE);
    let niji_member = game.new_id(NIJI_MEMBER);
    let tops = [mus_live, niji_member, niji_live];
    game.state.player1.main_deck.cards.clear();
    for id in tops {
        game.state.player1.main_deck.cards.push(id);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    }
    let waitroom_before = game.state.player1.waitroom.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    assert!(
        game.has_pending_choice(),
        "look 5 must offer the take: {:?}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]); // the only offered candidate (the 虹ヶ咲 live)
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }

    assert!(
        game.state.player1.hand.cards.contains(&niji_live),
        "the 虹ヶ咲 live is taken"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mus_live),
        "a μ's live is not offered"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&niji_member),
        "a 虹ヶ咲 MEMBER is not offered - the filter is live_card too"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len() - waitroom_before,
        4,
        "the four looked cards that were not taken go to the waitroom"
    );
}
