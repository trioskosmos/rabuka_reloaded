//! Play-time OPTIONAL prerequisite → cost discount (subtract form).
//!
//! * PL!N-bp7-011-P ミア・テイラー ab#1: during play, optionally shuffle
//!   all member cards in your discard under your deck; if you do, this
//!   card's cost is −2.
//! * PL!-pb2-012-R 南ことり ab#0: during play, optionally wait 2
//!   distinct-name 『Printemps』 members on your stage; if you do, this
//!   card's cost is −2.
//!
//! The IR encodes the prerequisite as the modify_cost effect's
//! condition (discard+all / stage+count+distinct), which is exactly
//! what the engine's `play_time_reduction_plan` recognizer
//! (turn/phases.rs) consumes to offer the payment prompt and execute
//! it. These tests pin that end-to-end contract (an earlier parser
//! "fix" re-encoded the prerequisite as an embedded cost and broke
//! the recognizer — the prompt vanished).
//!
//! Prompt idiom copied from play_time_three_named_member_discard_cost_ten_test.rs.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const MIA: &str = "PL!N-bp7-011-P"; // cost 13
const KOTORI: &str = "PL!-pb2-012-R"; // cost 13
const HANAYO: &str = "PL!-pb2-008-R"; // 小泉花陽, 『Printemps』, distinct name from Kotori
const DISCARD_MEMBER: &str = "PL!S-bp2-001-P";

fn answer_play_choice(game: &mut TestGame, accept: bool) -> bool {
    if !game.has_pending_choice() {
        return false;
    }
    if let Choice::SelectTarget { target, options, .. } = game.get_pending_choice() {
        if target == "play_time_cost_reduction" {
            let idx = if accept { 1 } else { 0 };
            if options.as_ref().map(|o| o.len() > idx).unwrap_or(false) {
                game.select_choice_option(idx);
                return true;
            }
        }
    }
    false
}

#[test]
fn mia_accepting_shuffles_discard_under_deck_and_pays_eleven() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);
    game.assert_card_identity(mia, MIA);
    game.assert_card_cost(mia, 13);
    game.state.player1.hand.cards.push(mia);
    let mut discard_ids = Vec::new();
    for _ in 0..2 {
        let id = game.new_id(DISCARD_MEMBER);
        game.state.player1.waitroom.cards.push(id);
        discard_ids.push(id);
    }
    game.give_energy(11);

    game.play_to_stage(mia, MemberArea::Center);
    assert!(
        answer_play_choice(&mut game, true),
        "the optional shuffle must be offered at play time"
    );

    assert!(
        game.state.player1.stage.stage.contains(&mia),
        "Mia reaches the stage at the discounted cost"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "11 energy paid (13 − 2)"
    );
    for id in &discard_ids {
        assert!(
            !game.state.player1.waitroom.cards.contains(id),
            "discard member {id} left the waitroom (shuffled under the deck)"
        );
        assert!(
            game.state.player1.main_deck.cards.contains(id),
            "discard member {id} is under the deck after the shuffle"
        );
    }
}

#[test]
fn mia_declining_pays_full_thirteen_and_keeps_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id(MIA);
    game.state.player1.hand.cards.push(mia);
    let member = game.new_id(DISCARD_MEMBER);
    game.state.player1.waitroom.cards.push(member);
    game.give_energy(13);

    game.play_to_stage(mia, MemberArea::Center);
    assert!(answer_play_choice(&mut game, false), "the offer must appear");

    assert!(game.state.player1.stage.stage.contains(&mia));
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "full 13 paid when declining"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "declining leaves the discard untouched — no free discount, no shuffle"
    );
}

#[test]
fn kotori_accepting_waits_two_distinct_printemps_and_pays_eleven() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    game.assert_card_cost(kotori, 13);
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    let kotori_on_stage = game.new_id(KOTORI);
    game.state.player1.stage.stage = [hanayo, kotori_on_stage, -1];
    game.state.player1.hand.cards.push(kotori);
    game.give_energy(11);

    game.play_to_stage(kotori, MemberArea::RightSide);
    assert!(
        answer_play_choice(&mut game, true),
        "the optional wait payment must be offered at play time"
    );
    // Selecting WHICH two members to wait is a stage SelectCard prompt.
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectCard { zone, .. } if zone == "stage" => {
                game.select_indices(&[0, 1]);
            }
            other => panic!("unexpected prompt after accepting: {other:?}"),
        }
    }

    assert!(
        game.state.player1.stage.stage.contains(&kotori),
        "Kotori reaches the stage at the discounted cost"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "11 energy paid (13 − 2)"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(hanayo),
        Some("wait"),
        "the first 『Printemps』 member was waited as payment"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori_on_stage),
        Some("wait"),
        "the second 『Printemps』 member was waited as payment"
    );
}

#[test]
fn kotori_declining_pays_thirteen_and_waits_nobody() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kotori = game.id(KOTORI);
    let hanayo = game.id(HANAYO);
    let kotori_on_stage = game.new_id(KOTORI);
    game.state.player1.stage.stage = [hanayo, kotori_on_stage, -1];
    game.state.player1.hand.cards.push(kotori);
    game.give_energy(13);

    game.play_to_stage(kotori, MemberArea::RightSide);
    assert!(answer_play_choice(&mut game, false), "the offer must appear");

    assert!(game.state.player1.stage.stage.contains(&kotori));
    assert_eq!(game.state.player1.energy_zone.active_count(), 0, "full 13 paid");
    assert_ne!(
        game.state.mods.get_orientation_modifier(hanayo),
        Some("wait"),
        "declining waits nobody — the discount is not free"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori_on_stage),
        Some("wait"),
        "declining waits nobody"
    );
}
