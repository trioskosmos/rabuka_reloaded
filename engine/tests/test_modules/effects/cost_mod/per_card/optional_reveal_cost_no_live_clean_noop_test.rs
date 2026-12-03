//! PL!S-bp2-007-P 国木田花丸 (ab#1)
//! {{live_start.png|ライブ開始時}}手札のライブカードを1枚公開し、デッキの一番下に置いてもよい：
//! 自分のデッキの上からカードを2枚見る。その中から好きな枚数を好きな順番でデッキの上に置き、
//! 残りを控え室に置く。
//!
//! The reveal is an optional cost. With no live card in hand it cannot be paid,
//! which is a clean decline — not a failed ability resolution.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const HANAMARU: &str = "PL!S-bp2-007-P";

#[test]
fn live_start_optional_reveal_without_live_in_hand_is_clean_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id(HANAMARU);

    game.add_to_stage(MemberArea::Center, hanamaru);
    game.state.player1.hand.cards.clear();

    fire_live_start(&mut game, hanamaru);

    assert!(
        !game.has_pending_choice(),
        "an unpayable optional reveal is auto-declined, not prompted"
    );
    assert!(
        game.state.rule_log.iter().any(|l| l.contains("log_cost_skip:reason=no_cards_to_reveal")),
        "the auto-decline should be logged as a cost skip"
    );
    assert!(
        !game.event_trace_contains(&format!(
            "resolve FAIL card=Some({hanamaru}) idx=1 err=No cards to reveal"
        )),
        "an auto-declined optional reveal is a clean no-op, not a resolution failure"
    );
}
