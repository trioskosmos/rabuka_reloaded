//! Q356 — TWO 徒町小鈴 `PL!HS-bp8-005-R` (ab#1 自動: 「ほかの
//! 『DOLLCHESTRA』メンバーがいないとき、このメンバーを控え室に置く」) and
//! one other 『DOLLCHESTRA』 member (夕霧綴理 `PL!HS-bp1-013-N`) are on
//! stage. 綴理 baton-touches to a NON-『DOLLCHESTRA』 member. Are the 小鈴
//! sent to the waitroom?
//!
//! Official answer: **no**. In the baton transient window (Q335) 綴理 has
//! left and the arriver has not landed, but each 小鈴 still sees the OTHER
//! 小鈴 as an "other 『DOLLCHESTRA』 member", so neither auto's condition
//! ever holds. The single-小鈴 control (Q335's shape with a non-DOLLCHESTRA
//! arriver) pins the contrast: with no second 小鈴, the window is empty of
//! 『DOLLCHESTRA』 and 小鈴 does leave. Idiom copied from
//! `q335_q336_kosuzu_leave_play_window_test.rs`.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KOSUZU: &str = "PL!HS-bp8-005-R";
const TSUZURI: &str = "PL!HS-bp1-013-N";
/// 高坂穂乃果 `PL!-sd1-010-SD` — cost 4, μ's (NOT 『DOLLCHESTRA』), no abilities.
const NON_DOLL_ARRIVER: &str = "PL!-sd1-010-SD";
/// 『DOLLCHESTRA』 arriver for the symmetry leg (q335's arriver, debut may prompt).
const DOLL_ARRIVER: &str = "PL!HS-bp2-004-R";

fn drain(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q356: runaway prompt");
        match choice {
            Choice::SelectTarget { .. } | Choice::SelectCard { .. } => {
                game.select_indices(&[]);
            }
            // Two identical 小鈴 autos queued together: order between them
            // is immaterial (each re-evaluates its condition at resolution,
            // after the arriver has landed).
            Choice::SelectAutoAbility { .. } => {
                game.select_option(0);
            }
            other => panic!("Q356: unexpected prompt: {other:?}"),
        }
    }
    game.state.process_pending_auto_abilities("p1");
}

fn assert_dollchestra(game: &TestGame, id: i16, what: &str) {
    game.assert_card_in_group(id, "DOLLCHESTRA", what);
}

/// Q356 — the ruling itself: two 小鈴 + 綴理; 綴理 batons to a μ's member.
/// Both 小鈴 stay: in the transient window each still has the other as an
/// "other 『DOLLCHESTRA』 member".
#[test]
fn q356_two_kosuzu_survive_each_other_on_baton_to_non_dollchestra() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu1 = game.new_id(KOSUZU);
    let kosuzu2 = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    assert_dollchestra(&game, kosuzu1, "小鈴 #1");
    assert_dollchestra(&game, kosuzu2, "小鈴 #2");
    assert_dollchestra(&game, tsuzuri, "綴理");
    game.assert_card_identity(kosuzu1, KOSUZU);
    game.assert_card_identity(kosuzu2, KOSUZU);
    let arriver = game.new_id(NON_DOLL_ARRIVER);
    game.assert_card_identity(arriver, NON_DOLL_ARRIVER);
    assert!(
        game.db
            .get_card(arriver)
            .is_some_and(|c| c.unit.as_deref() != Some("DOLLCHESTRA")),
        "premise: the arriver is NOT 『DOLLCHESTRA』"
    );
    game.state.player1.stage.stage = [kosuzu1, kosuzu2, tsuzuri];
    game.add_to_hand(arriver);
    game.give_energy(20);

    game.play_to_stage_baton(arriver, MemberArea::RightSide);
    drain(&mut game);

    assert!(
        !game.state.player1.stage.stage.contains(&tsuzuri)
            && game.state.player1.waitroom.cards.contains(&tsuzuri),
        "premise: 綴理 left via the baton touch"
    );
    assert!(
        game.state.player1.stage.stage.contains(&arriver),
        "premise: the μ's arriver landed in 綴理's area"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kosuzu1)
            && game.state.player1.stage.stage.contains(&kosuzu2),
        "Q356: BOTH 小鈴 stay — each covers the other through the transient window"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&kosuzu1)
            && !game.state.player1.waitroom.cards.contains(&kosuzu2),
        "Q356: neither 小鈴 was sent to the waitroom"
    );
}

/// Q356 control — ONE 小鈴 + 綴理, same baton to a non-『DOLLCHESTRA』
/// member: the transient window has no other 『DOLLCHESTRA』 member, so
/// 小鈴's auto fires (Q335's mechanism with a non-DOLLCHESTRA arriver).
#[test]
fn q356_single_kosuzu_leaves_on_baton_to_non_dollchestra() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(NON_DOLL_ARRIVER);
    game.assert_card_identity(kosuzu, KOSUZU);
    game.state.player1.stage.stage = [kosuzu, tsuzuri, -1];
    game.add_to_hand(arriver);
    game.give_energy(20);

    game.play_to_stage_baton(arriver, MemberArea::Center);
    drain(&mut game);

    assert!(
        game.state.player1.stage.stage.contains(&arriver),
        "premise: the arriver landed"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&kosuzu),
        "Q356 control: alone, 小鈴 leaves in the transient window"
    );
}

/// Q356 symmetry — 綴理 batons to another 『DOLLCHESTRA』 member with two
/// 小鈴 present: trivially covered in the window, both 小鈴 stay.
#[test]
fn q356_two_kosuzu_stay_on_baton_to_dollchestra_arriver() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu1 = game.new_id(KOSUZU);
    let kosuzu2 = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(DOLL_ARRIVER);
    game.assert_card_identity(arriver, DOLL_ARRIVER);
    assert_dollchestra(&game, arriver, "the DOLLCHESTRA arriver");
    game.state.player1.stage.stage = [kosuzu1, kosuzu2, tsuzuri];
    game.add_to_hand(arriver);
    game.give_energy(20);

    game.play_to_stage_baton(arriver, MemberArea::RightSide);
    drain(&mut game);

    assert!(
        game.state.player1.stage.stage.contains(&arriver),
        "premise: the 『DOLLCHESTRA』 arriver landed"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kosuzu1)
            && game.state.player1.stage.stage.contains(&kosuzu2),
        "Q356: both 小鈴 stay when the window also offers a 『DOLLCHESTRA』 arriver"
    );
}

/// Q356 edge — baton away ONE of the two 小鈴 (to a non-『DOLLCHESTRA』
/// member): the remaining 小鈴 still has 綴理 as her other 『DOLLCHESTRA』
/// member throughout, so she stays; the batonned 小鈴 is in the waitroom
/// by the baton itself, not by her auto.
#[test]
fn q356_batonning_one_kosuzu_away_keeps_the_other() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kosuzu_out = game.new_id(KOSUZU);
    let kosuzu_stay = game.new_id(KOSUZU);
    let tsuzuri = game.new_id(TSUZURI);
    let arriver = game.new_id(NON_DOLL_ARRIVER);
    game.state.player1.stage.stage = [kosuzu_out, kosuzu_stay, tsuzuri];
    game.add_to_hand(arriver);
    game.give_energy(20);

    game.play_to_stage_baton(arriver, MemberArea::LeftSide);
    drain(&mut game);

    assert!(
        game.state.player1.waitroom.cards.contains(&kosuzu_out),
        "premise: the batonned 小鈴 left via the baton touch"
    );
    assert!(
        game.state.player1.stage.stage.contains(&kosuzu_stay)
            && !game.state.player1.waitroom.cards.contains(&kosuzu_stay),
        "Q356: the remaining 小鈴 stays — 綴理 covers her in the window"
    );
    assert!(
        game.state.player1.stage.stage.contains(&tsuzuri),
        "premise: 綴理 never left"
    );
}
