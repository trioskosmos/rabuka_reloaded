//! PL!-PR-003-PR / PL!-PR-004-PR (起動, ターン1回): 「手札を2枚控え室に置く：
//! 自分の控え室から必要ハートに heart03 (PR-003) / heart01 (PR-004) を1つ以上
//! 含むライブカードを1枚手札に加える。」
//!
//! The filter is on the live's NEED hearts, not its identity: a live without the
//! colour is never offered even though it is a live card.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const PR3: &str = "PL!-PR-003-PR";
const PR4: &str = "PL!-PR-004-PR";
const FILLER: &str = "PL!-sd1-010-SD";

/// The first live from `candidates` whose need_heart includes `color`.
/// A live from the real database whose need_heart count of `color` is >= 3
/// (when `want` is true) or < 3 (when false) - the cards print 「3以上」.
fn live_with(game: &mut TestGame, color: HeartColor, want: bool) -> i16 {
    let card_no = game
        .db
        .iter_cards()
        .filter(|(_, c)| c.card_type == rabuka_engine::card::CardType::Live)
        .filter(|(_, c)| {
            let cnt = c
                .need_heart
                .as_ref()
                .map(|nh| nh.hearts.get(&color).copied().unwrap_or(0))
                .unwrap_or(0);
            (cnt >= 3) == want
        })
        .map(|(_, c)| c.card_no.to_string())
        .next()
        .unwrap_or_else(|| {
            panic!(
                "no live card with {color:?} need count {} in the database",
                if want { ">= 3" } else { "< 3" }
            )
        });
    game.new_id(&card_no)
}

fn recover_with(me_no: &str, color: HeartColor) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(me_no);
    game.assert_card_identity(me, me_no);
    game.add_to_stage(MemberArea::Center, me);
    for _ in 0..2 {
        game.add_to_hand(game.new_id(FILLER));
    }
    let wanted = live_with(&mut game, color, true);
    let decoy = live_with(&mut game, color, false);
    game.state.player1.waitroom.cards.push(wanted);
    game.state.player1.waitroom.cards.push(decoy);

    game.activate_ability(me);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        game.select_indices(&[0]);
    }
    (game, wanted)
}

#[test]
fn pr003_recovers_a_live_whose_need_includes_heart03() {
    let (game, wanted) = recover_with(PR3, HeartColor::Heart03);
    assert!(
        game.state.player1.hand.cards.contains(&wanted),
        "the heart03-need live is recovered"
    );
}

#[test]
fn pr004_recovers_a_live_whose_need_includes_heart01() {
    let (game, wanted) = recover_with(PR4, HeartColor::Heart01);
    assert!(
        game.state.player1.hand.cards.contains(&wanted),
        "the heart01-need live is recovered"
    );
}
