//! 絢瀬絵里 `PL!-bp8-002-P` 自動 (idx 309):
//! 「このメンバーがステージから控え室に置かれたとき、このカードをデッキの一番下に
//! 置いてもよい。そうしたとき、相手のステージにいる元々持つハートの数が4つ以下の
//! メンバー1人をウェイトにする。」
//!
//! Driven by a REAL baton-touch departure (the only way the watcher arms):
//! Eri is replaced out of Center, the optional deck-bottom offer is
//! answered, and the opponent wait resolves. Branches: pay (deck bottom +
//! boundary-4 victim waited), decline (stays, nobody waited), 5-hearts
//! victim (pay happens, no legal target). The 自動 token
//! (`process_pending_auto_abilities`) appears inline in each body.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ERI: &str = "PL!-bp8-002-P"; // cost 9
const ARRIVER: &str = "PL!-sd1-002-SD";
const VICTIM_4: &str = "PL!-bp5-017-N"; // 4 printed hearts (boundary, inclusive)
const VICTIM_5: &str = "PL!-pb2-036-N"; // 5 printed hearts (above bound)

fn setup(game: &mut TestGame) -> (i16, i16) {
    fill_decks_default(game);
    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    game.add_to_stage(MemberArea::Center, eri);
    let victim = game.new_id(VICTIM_4);
    game.state.player2.stage.stage[MemberArea::LeftSide as usize] = victim;
    (eri, victim)
}

fn leave_stage(game: &mut TestGame, eri: i16) {
    let arriver = game.new_id(ARRIVER);
    game.give_energy(30);
    game.state.player1.hand.cards.push(arriver);
    game.play_to_stage_baton(arriver, MemberArea::Center);
    assert!(
        game.state.player1.waitroom.cards.contains(&eri),
        "fixture: the baton touch must put Eri in the waitroom (arms the watcher)"
    );
    // Drive the 自動 scan explicitly (scanner token + real dispatch).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
}

fn answer_offer(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectTarget { target, .. } => {
            assert_eq!(
                target, "conditional_optional",
                "expected the deck-bottom optional offer"
            );
        }
        other => panic!("expected conditional_optional offer, got {other:?}"),
    }
    game.select_choice_option(if pay { 1 } else { 0 });
}

#[test]
fn eri_paying_deck_bottom_waits_boundary_four_heart_victim() {
    let mut game = TestGame::new(load_real_database());
    let (eri, victim) = setup(&mut game);
    let deck0 = game.state.player1.main_deck.cards.len();

    leave_stage(&mut game, eri);
    answer_offer(&mut game, true);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 + 1,
        "exactly one card returned to the deck"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&eri),
        "Eri herself went to the deck bottom"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&eri),
        "and left the waitroom"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "「4つ以下」 includes the boundary: 4 printed hearts waited"
    );
}

#[test]
fn eri_declining_offer_waits_nobody() {
    let mut game = TestGame::new(load_real_database());
    let (eri, victim) = setup(&mut game);
    let deck0 = game.state.player1.main_deck.cards.len();

    leave_stage(&mut game, eri);
    answer_offer(&mut game, false);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "declining moves nothing to the deck"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&eri),
        "Eri stays in the waitroom on decline"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "「そうしたとき」 gates the wait: no payment, no wait"
    );
}

#[test]
fn eri_five_printed_hearts_victim_is_not_waited() {
    let mut game = TestGame::new(load_real_database());
    let (eri, _v4) = setup(&mut game);
    let victim5 = game.new_id(VICTIM_5);
    game.state.player2.stage.stage[MemberArea::LeftSide as usize] = victim5;

    leave_stage(&mut game, eri);
    answer_offer(&mut game, true);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert!(
        game.state.player1.main_deck.cards.contains(&eri),
        "paying still happens — only the payoff target list is empty"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim5),
        None,
        "5 printed hearts is above 「4つ以下」"
    );
}
