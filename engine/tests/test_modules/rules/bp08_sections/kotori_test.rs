//! PL!-bp8-012-N 南ことり — 起動: wait self + discard 2, then recover a μ's
//! live from the discard. Split out of `ver109_bp08_test.rs` (section 31).
use super::common::*;
use crate::helpers::TestGame;
use rabuka_engine::zones::MemberArea;

fn kotori_activate(extra: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let kotori = game.id(W7_KOTORI);
    // Literal pin in this helper's body: the inventory follows const bindings
    // declared in the file, not ones imported through `super::common::*`.
    game.assert_card_identity(kotori, "PL!-bp8-012-N");
    game.add_to_stage(MemberArea::Center, kotori);
    let mut ids = Vec::new();
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    for _ in 0..3 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.activate_ability(kotori);
    w7_pay_hand_cost(&mut game, 2);
    w7_drain(&mut game);
    (game, kotori, ids)
}

#[test]
fn kotori_waits_herself_discards_two_and_recovers_a_mus_live() {
    let (game, kotori, ids) = kotori_activate(&[W7_MUS_LIVE]);
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "「このメンバーをウェイトにし」"
    );
    // Three fillers, two discarded by the cost, one μ's live recovered from the
    // discard by the effect: the hand finishes at two cards.
    assert_eq!(game.state.player1.hand.cards.len(), 2);
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "自分の控え室から『μ's』のライブカードを1枚手札に加える"
    );
    assert!(!game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn kotori_recovers_only_a_mus_live_card() {
    let (game, _, ids) = kotori_activate(&[W7_DOLL_LIVE, W7_MUS_LIVE]);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a 蓮ノ空 live fails 「『μ's』のライブカード」"
    );
}

#[test]
fn kotori_cannot_recover_a_member_card() {
    let (game, _, ids) = kotori_activate(&[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード」 — a member card is not a legal pick"
    );
}

#[test]
fn kotori_refuses_the_activation_with_fewer_than_two_hand_cards() {
    let mut game = setup();
    let kotori = game.id(W7_KOTORI);
    game.add_to_stage(MemberArea::Center, kotori);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    game.give_energy(9);
    assert!(
        game.try_activate_ability(kotori).is_err(),
        "「手札を2枚控え室に置く」 — one card cannot pay the cost"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "a refused activation must not discard anything"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        9,
        "and must not silently spend energy"
    );
}

#[test]
fn kotori_cannot_activate_a_second_time_in_the_same_turn() {
    let (mut game, kotori, _) = kotori_activate(&[W7_MUS_LIVE]);
    // Put her back in the active state so the refusal cannot be blamed on the
    // self-wait cost: only ターン1回 can still refuse the second attempt.
    game.state.mods.orientation_modifiers.insert(
        kotori,
        rabuka_engine::core::game_modifiers::CardOrientation::Active,
    );
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    let hand_before = game.state.player1.hand.cards.len();
    assert!(
        game.try_activate_ability(kotori).is_err(),
        "「ターン1回」 — the same ability cannot be paid twice in one turn"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "the refused second activation must not discard the freshly stocked hand"
    );
}
