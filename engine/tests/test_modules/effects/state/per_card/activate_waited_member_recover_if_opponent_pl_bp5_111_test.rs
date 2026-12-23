//! PL!-bp5-111-P＋/R A-RISE 綺羅ツバサ (起動, ターン1回): 「手札を1枚控え室に
//! 置く：ウェイト状態のメンバー1人をアクティブにする。これにより相手のステージ
//! にいるメンバーをアクティブにした場合、自分の控え室からライブカードを1枚
//! 手札に加える。」
//!
//! The recovery is conditional on WHOSE member was activated - the same
//! activation with a member of the other seat must not recover.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-bp5-111-P＋";
const FILLER: &str = "PL!-sd1-010-SD";
const LIVE: &str = "PL!-sd1-020-SD";

/// Stage ME, wait `waited` (owned by p1 when `own` else p2), put a live in the
/// waitroom, activate and answer. Returns (is the waited member active now,
/// was the live recovered).
fn run(own: bool) -> (bool, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.new_id(FILLER));
    let waited = game.new_id(FILLER);
    if own {
        game.state.player1.stage.stage[0] = waited;
    } else {
        game.state.player2.stage.stage[0] = waited;
    }
    game.state.mods.add_orientation_modifier(waited, "wait");
    let live = game.new_id(LIVE);
    game.state.player1.waitroom.cards.push(live);

    game.activate_ability(me);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        game.select_indices(&[0]);
    }
    (
        game.state.mods.get_orientation_modifier(waited) != Some("wait"),
        game.state.player1.hand.cards.contains(&live),
    )
}

#[test]
fn activating_an_opponent_member_recovers_a_live() {
    let (active, recovered) = run(false);
    assert!(active, "the opponent's waited member is activated");
    assert!(recovered, "相手のメンバーをアクティブにした -> recover a live");
}

#[test]
fn activating_own_member_recovers_nothing() {
    let (active, recovered) = run(true);
    assert!(active, "my own waited member is activated");
    assert!(!recovered, "自分のメンバー -> no recovery");
}
