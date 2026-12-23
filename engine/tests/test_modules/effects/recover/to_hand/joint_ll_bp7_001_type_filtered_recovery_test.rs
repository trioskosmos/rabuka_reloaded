//! LL-bp7-001-R＋ (joint card):
//!   ab#0 登場: 「自分の控え室からライブカードを1枚手札に加える。」
//!   ab#1 ライブ成功時: 「自分の控え室からメンバーカードを1枚手札に加える。」
//!
//! The waitroom pool holds BOTH types, so each recovery's type filter is
//! visible: the live pick never takes the member and vice versa.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const JOINT: &str = "LL-bp7-001-R\u{ff0b}";
const LIVE: &str = "PL!-sd1-020-SD";
const MEMBER: &str = "PL!-sd1-010-SD";

fn setup() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let joint = game.id(JOINT);
    game.assert_card_identity(joint, JOINT);
    game.state.player1.stage.stage[1] = joint;
    let live = game.new_id(LIVE);
    let member = game.new_id(MEMBER);
    game.state.player1.waitroom.cards.push(live);
    game.state.player1.waitroom.cards.push(member);
    (game, joint)
}

fn drain_taking_first(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 10, "runaway: {}", game.pending_choice_summary());
        game.select_indices(&[0]);
    }
}

#[test]
fn debut_recovers_only_a_live_from_the_waitroom() {
    let (mut game, joint) = setup();
    let live = game.state.player1.waitroom.cards[0];
    fire_trigger(&mut game, joint, AbilityTrigger::Debut, "登場");
    drain_taking_first(&mut game);
    assert!(
        game.state.player1.hand.cards.contains(&live),
        "the live is recovered"
    );
    assert!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .any(|&c| game.db.get_card(c).is_some_and(|x| x.card_no == MEMBER)),
        "the member stays in the waitroom - the debut recovers a LIVE"
    );
}

#[test]
fn live_success_recovers_only_a_member_from_the_waitroom() {
    let (mut game, joint) = setup();
    let member = game.state.player1.waitroom.cards[1];
    fire_trigger(&mut game, joint, AbilityTrigger::LiveSuccess, "ライブ成功時");
    drain_taking_first(&mut game);
    assert!(
        game.state.player1.hand.cards.contains(&member),
        "the member is recovered"
    );
    assert!(
        game.state
            .player1
            .waitroom
            .cards
            .iter()
            .any(|&c| game.db.get_card(c).is_some_and(|x| x.card_no == LIVE)),
        "the live stays in the waitroom - ライブ成功時 recovers a MEMBER"
    );
}
