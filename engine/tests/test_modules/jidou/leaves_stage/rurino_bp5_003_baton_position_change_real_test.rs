//! 大沢瑠璃乃 `PL!HS-bp5-003-R＋` ab#0 (自動, idx 67 — Anniversary2026 QA):
//! 「このメンバーがステージから控え室に置かれたとき、メンバー1人を
//! ポジションチェンジさせてもよい」 — when THIS member is placed from
//! stage to waitroom, you may position-change one member.
//!
//! The Q238 file pins targeting/boundaries with a hand-staged trigger;
//! this file drives the genuine path: a real baton-touch debut sends
//! Rurino from stage to waitroom and her auto fires from the engine's
//! own movement tracking.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const RURINO: &str = "PL!HS-bp5-003-R\u{ff0b}";
const TARGET: &str = "PL!-sd1-004-SD"; // 園田海未 — the member to reposition
const REPLACEMENT: &str = "PL!-sd1-002-SD"; // cost 2 — baton-debuted over Rurino

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    fill_decks_default(game);
    let rurino = game.id(RURINO);
    game.assert_card_identity(rurino, RURINO);
    let target = game.id(TARGET);
    game.assert_card_identity(target, TARGET);
    let replacement = game.id(REPLACEMENT);
    game.add_to_stage(MemberArea::Center, rurino);
    game.add_to_stage(MemberArea::LeftSide, target);
    game.add_to_hand(replacement);
    game.give_energy(20);
    (rurino, target, replacement)
}

fn answer_position_chain(game: &mut TestGame) -> bool {
    let mut saw_position_prompt = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "position-change chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => {
                saw_position_prompt = true;
                game.select_option(0);
            }
            Choice::SelectTarget { options, .. } => {
                saw_position_prompt = true;
                let options = options.as_ref().expect("position prompts carry options");
                let idx = options
                    .iter()
                    .position(|o| o == "right" || o.ends_with(":left"))
                    .expect("expected either the left member or the right destination");
                game.select_option(idx as i16);
            }
            Choice::SelectCard { zone, .. } if zone == "stage" => {
                saw_position_prompt = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Rurino position chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    saw_position_prompt
}

#[test]
fn rurino_baton_to_waitroom_fires_optional_position_change() {
    let mut game = TestGame::new(load_real_database());
    let (rurino, target, replacement) = setup(&mut game);

    game.play_to_stage_baton(replacement, MemberArea::Center);

    assert!(
        game.state.player1.waitroom.cards.contains(&rurino),
        "precondition: the baton touch sent Rurino to the waitroom"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        replacement,
        "precondition: the replacement debuted at center"
    );

    let saw = answer_position_chain(&mut game);

    assert!(saw, "Rurino's auto must raise a position-change prompt");
    assert!(
        game.state.player1.stage.stage.contains(&target),
        "the repositioned member is still on my stage"
    );
    assert_ne!(
        game.state.player1.stage.stage[MemberArea::LeftSide as usize],
        target,
        "the target member actually changed position (left vacated)"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::RightSide as usize],
        target,
        "the target moved into the only empty area (right)"
    );
}
