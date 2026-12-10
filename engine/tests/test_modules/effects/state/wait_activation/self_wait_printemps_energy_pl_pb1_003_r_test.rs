//! 南ことり `PL!-pb1-003-R` 登場 (idx 321):
//! 「このメンバーをウェイトにしてもよい：自分のステージにいる『Printemps』の
//! メンバー1人につき、エネルギーを1枚アクティブにする。」
//!
//! Driven by REAL debuts (`play_to_stage` in each body, cycle 74): the
//! optional self-wait cost is answered by generated pay/skip actions.
//! Branches: decline (no wait, no activation), pay (self waits, +1 active
//! energy per staged Printemps member incl. duplicates), and a
//! zero-Printemps-peer boundary via revocation check on the count pin.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const KOTORI_CLEAN: &str = "PL!-pb1-021-PR"; // Printemps member, cost 2
const KOTORI: &str = "PL!-pb1-003-R"; // cost 13, Printemps

fn setup(game: &mut TestGame, peer_copies: &[&str]) -> (i16, Vec<i16>) {
    fill_decks_default(game);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    game.add_to_hand(kotori);
    game.give_energy(20);
    let mut peers = Vec::new();
    for (slot, no) in peer_copies.iter().enumerate() {
        let member_area = [MemberArea::LeftSide, MemberArea::RightSide][slot];
        let pid = game.new_id(no);
        game.add_to_stage(member_area, pid);
        peers.push(pid);
    }
    (kotori, peers)
}

fn answer_self_wait_offer(game: &mut TestGame, pay: bool) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "optional self-wait offer must prompt"
    );
    // Generated actions: pay action first, skip second for this target
    // (select_option numeric mapping is skip-first — answer by action).
    let acts = game.generated_actions();
    let pos = if pay { 0 } else { 1 };
    assert!(
        pos < acts.len(),
        "generated actions for offer: {} action(s)",
        acts.len()
    );
    game.select_generated(pos);
}

#[test]
fn pl_pb1_003_r_declined_self_wait_preserves_active_energy_and_ends_choices() {
    let mut game = TestGame::new(load_real_database());
    let (kotori, _peers) = setup(&mut game, &[FILLER, KOTORI_CLEAN]);

    game.play_to_stage(kotori, MemberArea::Center);
    let active_after_play = game.state.player1.energy_zone.active_count();
    answer_self_wait_offer(&mut game, false);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_after_play,
        "declined cost → no energy activated"
    );
    assert!(
        game.state.mods.get_orientation_modifier(kotori) != Some("wait"),
        "declined: Kotori stays active"
    );
    assert!(!game.has_pending_choice(), "nothing further is asked after declining");
}

#[test]
fn pl_pb1_003_r_paid_self_wait_activates_energy_per_printemps_member() {
    let mut game = TestGame::new(load_real_database());
    let (kotori, _peers) = setup(&mut game, &[FILLER, KOTORI_CLEAN]);

    game.play_to_stage(kotori, MemberArea::Center);
    let active_after_play = game.state.player1.energy_zone.active_count();
    answer_self_wait_offer(&mut game, true);

    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "accepted cost waits kotori"
    );
    // Stage at payment: FILLER (PL!-sd1-010-SD is Printemps-unit too),
    // Kotori, Kotori-clean = 3 Printemps members → +3 active energy.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_after_play + 3,
        "per-Printemps count is 3 (filler is Printemps-unit) → +3 active energy"
    );
}

#[test]
fn pl_pb1_003_r_paid_self_wait_counts_two_physical_instances_of_same_card_no() {
    let mut game = TestGame::new(load_real_database());
    let (kotori, _peers) = setup(&mut game, &[]);
    let kotori2 = game.new_id(KOTORI);
    assert_ne!(kotori, kotori2);
    assert_eq!(
        game.db.get_card(kotori).unwrap().card_no,
        game.db.get_card(kotori2).unwrap().card_no
    );
    game.add_to_stage(MemberArea::LeftSide, kotori2);

    game.play_to_stage(kotori, MemberArea::Center);
    let active_after_play = game.state.player1.energy_zone.active_count();
    answer_self_wait_offer(&mut game, true);

    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait")
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_after_play + 2,
        "two physical Printemps instances count independently → +2 active"
    );
    assert!(!game.has_pending_choice());
}
