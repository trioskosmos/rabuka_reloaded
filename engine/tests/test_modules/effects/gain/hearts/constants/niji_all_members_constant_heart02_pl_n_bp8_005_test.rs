//! `PL!N-bp8-005-P` 宮下 愛 ab#1 (常時):
//!
//!   自分のステージにいるすべての『虹ヶ咲』のメンバーと相手のステージにいる
//!   すべてのメンバーは{{heart_02.png|heart02}}を得る。
//!
//! The constant heart arm used to write only the SOURCE card (`card_id`), so the
//! 虹ヶ咲 ally and every opponent member got nothing (CONSTANT-HEART-TARGETS-
//! IGNORED in docs/FINDINGS.md). The blade arm had always fanned out; the heart
//! arm now does the same.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const AI: &str = "PL!N-bp8-005-P";

#[test]
fn ai_constant_grants_heart02_to_niji_allies_and_every_opponent_member() {
    let mut game = TestGame::new(load_real_database());
    let ai = game.id(AI);
    game.assert_card_identity(ai, AI);

    let niji_ally = game.new_id("PL!N-PR-008-PR");
    game.assert_card_in_group(niji_ally, "虹ヶ咲", "fixture: 近江彼方 is 虹ヶ咲");
    let own_outsider = game.new_id("PL!-sd1-010-SD");
    game.assert_card_in_group(own_outsider, "μ's", "fixture: a non-虹ヶ咲 member");
    let opp_member = game.new_id("PL!S-bp2-001-P");

    game.state.player1.stage.stage = [ai, niji_ally, own_outsider];
    game.state.player2.stage.stage = [opp_member, -1, -1];
    game.state.recalculate_constants();

    let heart02 = |g: &TestGame, c: i16| g.state.mods.get_heart_modifier(c, HeartColor::Heart02);
    assert_eq!(heart02(&game, ai), 1, "she is a 虹ヶ咲 member herself");
    assert_eq!(heart02(&game, niji_ally), 1, "every own 虹ヶ咲 member gains one");
    assert_eq!(
        heart02(&game, own_outsider),
        0,
        "a non-虹ヶ咲 own member gains nothing"
    );
    assert_eq!(
        heart02(&game, opp_member),
        1,
        "every opponent member gains one regardless of group"
    );
}
