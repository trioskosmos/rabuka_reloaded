//! PL!HS-sd1-005-SD 徒町小鈴 (登場): 「「徒町小鈴」以外の『蓮ノ空』のメンバー
//! からバトンタッチして登場した場合、自分の控え室からライブカードを1枚手札に
//! 加える。」
//!
//! Three legs: a 蓮ノ空 member that is NOT 小鈴 recovers; another 小鈴 print
//! does not; a non-蓮ノ空 member does not.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!HS-sd1-005-SD"; // 徒町小鈴, the arriving member
const OTHER_HASU: &str = "PL!HS-bp1-005-P"; // 大沢瑠璃乃, 蓮ノ空, not 小鈴
const KOSUZU_PRINT: &str = "PL!HS-bp8-005-R"; // 徒町小鈴 (another print)
const OUTSIDER: &str = "PL!-sd1-010-SD"; // μ's
const LIVE: &str = "PL!-sd1-020-SD";

/// Baton-touch ME over `replaced` and return whether the waitroom live landed
/// in hand.
fn recovered(replaced: &str) -> bool {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let replaced_id = game.new_id(replaced);
    let me = game.new_id(ME);
    let live = game.new_id(LIVE);
    game.state.player1.waitroom.cards.push(live);
    game.give_energy(30);
    game.state.player1.stage.set_area(MemberArea::Center, replaced_id);
    game.state.player1.hand.cards.push(me);
    game.play_to_stage_baton(me, MemberArea::Center);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    game.state.player1.hand.cards.contains(&live)
}

#[test]
fn baton_from_another_hasunosora_member_recovers_a_live() {
    assert!(
        recovered(OTHER_HASU),
        "蓮ノ空 member other than 小鈴 -> recover a live from the waitroom"
    );
}

#[test]
fn baton_from_another_kosuzu_print_recovers_nothing() {
    assert!(
        !recovered(KOSUZU_PRINT),
        "「徒町小鈴」以外 - another 小鈴 print is excluded"
    );
}

#[test]
fn baton_from_a_non_hasunosora_member_recovers_nothing() {
    assert!(!recovered(OUTSIDER), "μ's member -> no recovery");
}
