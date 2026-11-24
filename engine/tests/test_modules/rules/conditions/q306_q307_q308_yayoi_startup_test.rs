//! Q306 / Q307 / Q308 — 渡辺曜 `PL!S-bp7-005-R＋` 起動 ab#2:
//! 「手札を2枚控え室に置く：このメンバーと自分のステージにいるほかの『Aqours』の
//! メンバー1人を選ぶ。それらが持つ【登場】能力それぞれ1つを発動させる。」
//!
//! Q306 — no other Aqours member → the two-member SELECT is unpayable, so the
//! whole 起動 is refused (and its hand cost is not paid).
//! Q307 — another Aqours member with NO 登場 ability is still a legal pick.
//! Q308 — 花丸's 登場 fires but its 「控え室から登場している場合」 condition is
//! judged FALSE (she was already on stage), so look-three/take-one does nothing.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::Phase;
use rabuka_engine::game_setup::ActionType as MainAction;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

const YAYOI: &str = "PL!S-bp7-005-R\u{ff0b}";
/// Aqours member with no 登場 ability.
const PLAIN: &str = "PL!S-PR-015-PR"; // 松浦果南, Aqours, no 登場 ability
/// Aqours member whose 登場 is gated on "appeared from the waiting room".
const HANAMARU: &str = "PL!S-bp6-016-N";
const DISCARD_MEMBER: &str = "PL!-sd1-001-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn board(other: Option<&str>) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yayoi = game.id(YAYOI);
    game.assert_card_identity(yayoi, YAYOI);
    game.state.player1.stage.stage = [-1, yayoi, -1];
    if let Some(no) = other {
        game.state.player1.stage.stage[MemberArea::RightSide as usize] = game.id(no);
    }
    let f = game.new_id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
    game.state.player1.waitroom.cards.push(game.id(DISCARD_MEMBER));
    for _ in 0..2 {
        game.add_to_hand(game.new_id(FILLER));
    }
    game.state.current_phase = Phase::Main;
    game
}

/// Drive ab#2 the same way the Q273 test does: explicit ability index, then a
/// strict prompt dispatch that panics on anything unexpected.
fn fire_ab2(game: &mut TestGame, yayoi: i16) -> Result<(), String> {
    TurnEngine::execute_main_phase_action_with_ability_index(
        &mut game.state,
        &MainAction::UseAbility,
        Some(yayoi),
        None,
        None,
        None,
        Some(2),
    )?;
    let mut guard = 0;
    loop {
        guard += 1;
        assert!(guard < 60, "runaway prompt chain");
        match game.state.get_pending_choice().cloned() {
            None => break,
            Some(Choice::SelectCard { zone, count, .. }) if zone.as_str() == "hand" && count == 2 => {
                game.select_indices(&[0, 1]);
            }
            Some(Choice::SelectCard { zone, .. }) if zone.as_str() == "stage" => {
                game.select_indices(&[0, 1]);
            }
            Some(Choice::SelectCard { zone, .. }) if zone.as_str() == "discard" => {
                game.select_indices(&[0]);
            }
            Some(Choice::SelectAutoAbility { .. }) => game.select_indices(&[]),
            Some(Choice::SelectPosition { .. }) => game.select_option(0),
            Some(other) => panic!("unexpected prompt: {other:?}"),
        }
    }
    Ok(())
}

#[test]
fn q306_no_other_aqours_member_makes_the_activation_illegal() {
    let mut game = board(None);
    let yayoi = game.state.player1.stage.stage[1];
    let hand0 = game.state.player1.hand.cards.len();
    let err = game
        .try_activate_ability(yayoi)
        .expect_err("Q306: no other Aqours member → the 起動 must be refused upfront");
    assert!(
        err.contains("select") || err.contains("card") || err.contains("need"),
        "the refusal must name the unpayable select, got {err}"
    );
    assert_eq!(game.state.player1.hand.cards.len(), hand0, "the hand cost was not paid");
}

#[test]
fn q307_a_member_without_a_debut_ability_is_a_legal_pick() {
    let mut game = board(Some(PLAIN));
    let yayoi = game.state.player1.stage.stage[1];
    fire_ab2(&mut game, yayoi).expect("Q307: an Aqours member without 登場 is a legal pick");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "the two cost cards were paid");
    assert!(
        !game.state.player1.stage.get_under_cards(MemberArea::Center).is_empty()
            || !game.state.player1.stage.get_under_cards(MemberArea::RightSide).is_empty(),
        "the resolved 起動 placed a discard member under one of the selected members"
    );
}

#[test]
fn q308_picked_debut_fires_but_its_waitroom_condition_is_false() {
    let mut game = board(Some(HANAMARU));
    let yayoi = game.state.player1.stage.stage[1];
    let deck0 = game.state.player1.main_deck.cards.len();
    fire_ab2(&mut game, yayoi).expect("the activation is legal with 花丸 on stage");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "Q308: 花丸's 登場 「控え室から登場している場合」 is false — no look, no take"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "only the two cost cards were discarded; the 登場 added no hand card"
    );
}
