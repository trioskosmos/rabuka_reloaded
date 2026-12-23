//! PL!HS-sd1-001-SD 日野下花帆 (自動): 「このメンバーがコスト10以上の
//! 『蓮ノ空』のメンバーとバトンタッチして控え室に置かれたとき、エネルギーを
//! 2枚アクティブにする。」
//!
//! Each pair of runs is identical except for the ARRIVING member's group, and
//! both members of a pair print the SAME cost - so the baton payment is the
//! same and the active-energy difference is exactly the activation. This pins
//! the cost-10 bound and the 蓮ノ空 filter without assuming the baton formula.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!HS-sd1-001-SD"; // 日野下花帆, the replaced member
// Equal-cost pairs: 蓮ノ空 vs μ's.
const HASU_11: &str = "PL!HS-bp1-002-R"; // 蓮ノ空, cost 11
const MUS_11: &str = "PL!-sd1-001-SD"; // μ's, cost 11
const HASU_4: &str = "PL!HS-bp5-009-N"; // 蓮ノ空, cost 4
const MUS_4: &str = "PL!-sd1-010-SD"; // μ's, cost 4

/// Baton-touch `arriver` over a fresh ME with plenty of active energy and
/// return the active energy afterwards.
fn active_after(arriver: &str) -> usize {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let replaced = game.new_id(ME);
    let arriver_id = game.new_id(arriver);
    game.give_energy(30); // all active (set_active_count not called)
    game.state.player1.stage.set_area(MemberArea::Center, replaced);
    game.state.player1.hand.cards.push(arriver_id);
    game.play_to_stage_baton(arriver_id, MemberArea::Center);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    game.state.player1.energy_zone.active_count() as usize
}

#[test]
fn a_cost_eleven_hasunosora_arriver_activates_two_more_than_a_mus_one() {
    let hasu = active_after(HASU_11);
    let mus = active_after(MUS_11);
    assert_eq!(
        hasu,
        mus + 2,
        "same cost, only the group differs -> the 蓮ノ空 arriver activates exactly 2 \
         (hasu={hasu}, mus={mus})"
    );
}

#[test]
fn a_cheap_hasunosora_arriver_activates_nothing_extra() {
    let hasu = active_after(HASU_4);
    let mus = active_after(MUS_4);
    assert_eq!(
        hasu, mus,
        "cost 4 < 10 -> no activation regardless of group (hasu={hasu}, mus={mus})"
    );
}
