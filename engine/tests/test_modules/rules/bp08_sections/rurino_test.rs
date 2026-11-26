//! PL!HS-bp8-011-N 大沢瑠璃乃 — 登場 via baton touch from a LOWER-cost member:
//! recover a みらくらぱーく！ live from the discard. Split out of
//! `ver109_bp08_test.rs` (section 33); assertions unchanged.
use super::common::*;
use crate::helpers::TestGame;
use rabuka_engine::zones::MemberArea;

fn rurino_debut(replaced: &str, discard: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let rurino = game.id(W7_RURINO);
    // Literal pin: the inventory follows const bindings declared in the file,
    // not ones imported through `super::common::*`.
    game.assert_card_identity(rurino, "PL!HS-bp8-011-N");
    game.state.player1.stage.stage[1] = game.id(replaced);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.state.player1.hand.cards.push(rurino);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    game.give_energy(20);
    game.play_to_stage_baton(rurino, MemberArea::Center);
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn rurino_recovers_a_miracle_park_live_after_a_cheaper_baton_touch() {
    // Replaced member costs 2, Rurino costs 4 → 「よりコストが低い」 holds.
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_MIRA_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『みらくらぱーく！』のライブカード1枚を手札に加える"
    );
    assert!(!game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn rurino_does_not_trigger_when_the_replaced_member_costs_more() {
    let (game, ids) = rurino_debut(W7_EQUAL_MEMBER, &[W7_MIRA_LIVE]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a cost-5 replaced member is not 「このメンバーよりコストが低い」"
    );
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn rurino_recovers_only_a_miracle_park_live() {
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_DOLL_LIVE, W7_MIRA_LIVE]);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a DOLLCHESTRA live is not 『みらくらぱーく！』"
    );
}

#[test]
fn rurino_ignores_member_cards_in_the_discard() {
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード1枚」 — a member card stays in the discard"
    );
}
