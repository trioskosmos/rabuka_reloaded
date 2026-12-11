//! 松浦果南＆小原鞠莉 `PL!S-pb2-000-DUO` ab#2 (ライブ開始時, idx 587 —
//! PBLS02 QA): if this member entered this turn via baton touch from
//! TWO 『Aqours』 members, place up to 2 『Aqours』 live cards from the
//! waitroom on the deck top in any order.
//!
//! The gate is a turn-scoped STATE check evaluated at LiveStart, long
//! after the play. It used to parse as a temporal_condition that
//! evaluated true unconditionally (diag-proven: every play mode fired),
//! so the negatives below are the actual regression pin, not ceremony.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const DUO: &str = "PL!S-pb2-000-DUO"; // cost 15
const CHIKA_R: &str = "PL!S-pb2-001-R"; // Aqours member
const RIKO_R: &str = "PL!S-pb2-002-R"; // Aqours member
const MUS_MEMBER: &str = "PL!-sd1-001-SD"; // μ's member decoy
const AQ_LIVE_A: &str = "PL!S-sd1-020-SD";
const AQ_LIVE_B: &str = "PL!S-sd1-021-SD";
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const SET_LIVE: &str = "PL!-bp4-026-L"; // ability-free live for the set
const FILLER: &str = "PL!-sd1-013-SD";

#[derive(Clone, Copy, PartialEq, Debug)]
enum PlayMode {
    DoubleBothAqours,
    DoubleAqoursLeftMusRight,
    DoubleMusLeftAqoursRight,
    SingleAqours,
    NoBaton,
}

struct Staged {
    duo: i16,
    live_a: i16,
    live_b: i16,
    decoy: i16,
    bt_count: u8,
}

/// Stage the touch members, waitroom lives and hand, then play the duo
/// in `mode`, answering the debut (draw 2 / discard 2) prompts.
fn setup_play(game: &mut TestGame, mode: PlayMode) -> Staged {
    fill_decks_default(game);
    let duo = game.id(DUO);
    game.assert_card_identity(duo, DUO);
    let aq1 = game.id(CHIKA_R);
    game.assert_card_identity(aq1, CHIKA_R);
    let aq2 = game.id(RIKO_R);
    game.assert_card_identity(aq2, RIKO_R);
    let mus = game.id(MUS_MEMBER);
    game.assert_card_identity(mus, MUS_MEMBER);
    game.assert_card_in_group(aq1, "Aqours", "touch member 1");
    game.assert_card_in_group(aq2, "Aqours", "touch member 2");

    let live_a = game.id(AQ_LIVE_A);
    game.assert_card_identity(live_a, AQ_LIVE_A);
    let live_b = game.id(AQ_LIVE_B);
    game.assert_card_identity(live_b, AQ_LIVE_B);
    let decoy = game.id(MUS_LIVE);
    game.assert_card_identity(decoy, MUS_LIVE);
    game.assert_card_in_group(live_a, "Aqours", "waitroom live A");
    game.assert_card_in_group(live_b, "Aqours", "waitroom live B");
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, decoy, Some("Aqours")),
        "precondition: decoy live is not Aqours"
    );
    game.state.player1.waitroom.cards.push(live_a);
    game.state.player1.waitroom.cards.push(decoy);
    game.state.player1.waitroom.cards.push(live_b);

    game.give_energy(40);
    game.state.player1.hand.cards.push(duo);
    let filler = game.id(FILLER);
    for _ in 0..4 {
        game.state.player1.hand.cards.push(filler);
    }
    let bt_count = match mode {
        PlayMode::DoubleBothAqours => {
            game.state.player1.stage.set_area(MemberArea::LeftSide, aq1);
            game.state.player1.stage.set_area(MemberArea::RightSide, aq2);
            game.play_to_stage_double_baton(
                duo,
                MemberArea::LeftSide,
                MemberArea::RightSide,
                MemberArea::Center,
            );
            2
        }
        PlayMode::DoubleAqoursLeftMusRight => {
            game.state.player1.stage.set_area(MemberArea::LeftSide, aq1);
            game.state.player1.stage.set_area(MemberArea::RightSide, mus);
            game.play_to_stage_double_baton(
                duo,
                MemberArea::LeftSide,
                MemberArea::RightSide,
                MemberArea::Center,
            );
            2
        }
        PlayMode::DoubleMusLeftAqoursRight => {
            game.state.player1.stage.set_area(MemberArea::LeftSide, mus);
            game.state.player1.stage.set_area(MemberArea::RightSide, aq2);
            game.play_to_stage_double_baton(
                duo,
                MemberArea::LeftSide,
                MemberArea::RightSide,
                MemberArea::Center,
            );
            2
        }
        PlayMode::SingleAqours => {
            game.state.player1.stage.set_area(MemberArea::LeftSide, aq1);
            game.play_to_stage_baton(duo, MemberArea::LeftSide);
            1
        }
        PlayMode::NoBaton => {
            game.state.player1.stage.set_area(MemberArea::LeftSide, aq1);
            game.play_to_stage_no_baton(duo, MemberArea::Center);
            0
        }
    };
    // Fixture proof: the play really recorded the touches the mode claims.
    assert_eq!(
        game.state.get_baton_touch_count("p1"),
        bt_count,
        "fixture: baton count for {mode:?} (arriving_n={})",
        game.state.baton_touch_arriving_card_ids.len()
    );
    assert!(
        game.state.player1.stage.stage.contains(&duo),
        "fixture: duo reached the stage in {mode:?}"
    );
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { count, .. } if count >= 2 => game.select_indices(&[0, 1]),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt during debut: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    Staged {
        duo,
        live_a,
        live_b,
        decoy,
        bt_count,
    }
}

/// Walk to LiveStart and answer the chain, placing `place` (waitroom
/// live ids) when the deck-top placement prompt appears. Returns
/// whether that placement prompt ever appeared.
fn walk_and_answer(game: &mut TestGame, place: &[i16]) -> bool {
    let live = game.id(SET_LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    let mut saw_placement = false;
    let mut remaining: Vec<i16> = place.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                destination,
                filtered_indices,
                ..
            } if zone == "discard" && destination.as_deref() == Some("deck_top") => {
                saw_placement = true;
                let mut positions = Vec::new();
                let mut still = Vec::new();
                for &want in &remaining {
                    let found = match &filtered_indices {
                        Some(fi) => fi.iter().position(|&wi| {
                            game.state.player1.waitroom.cards.get(wi) == Some(&want)
                        }),
                        None => game
                            .state
                            .player1
                            .waitroom
                            .cards
                            .iter()
                            .position(|&c| c == want),
                    };
                    match found {
                        Some(pos) => positions.push(pos),
                        None => still.push(want),
                    }
                }
                remaining = still;
                game.select_indices(&positions);
            }
            Choice::SelectCard { zone, .. } if zone == "discard" && remaining.is_empty() => {
                // Remainder re-prompt after a partial pick: finish with
                // what was chosen (「2枚まで」 is a ceiling, not a quota).
                game.select_indices(&[]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    saw_placement
}

#[test]
fn duo_pb2_000_double_aqours_touch_places_two_lives_on_deck_top() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_play(&mut game, PlayMode::DoubleBothAqours);
    assert_eq!(s.bt_count, 2, "fixture: genuine two-member touch");

    let saw = walk_and_answer(&mut game, &[s.live_a, s.live_b]);

    assert!(saw, "the deck-top placement prompt must appear");
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        &deck[..2],
        &[s.live_a, s.live_b],
        "both chosen Aqours lives on the deck top in the chosen order"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "the μ's decoy live stays in the waitroom (group filter)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.live_a)
            && !game.state.player1.waitroom.cards.contains(&s.live_b),
        "placed lives left the waitroom"
    );
}

#[test]
fn duo_pb2_000_double_aqours_touch_places_one_when_one_chosen() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_play(&mut game, PlayMode::DoubleBothAqours);

    let saw = walk_and_answer(&mut game, &[s.live_b]);

    assert!(saw, "placement prompt appears (2枚まで includes 1)");
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(*deck.first().unwrap(), s.live_b, "the CHOSEN life is on top");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a),
        "the unchosen Aqours life stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "decoy untouched"
    );
}

#[test]
fn duo_pb2_000_gate_withholds_placement_without_clean_double_aqours_touch() {
    // Every non-clean mode: single touch, no touch, and both mixed
    // orders. The μ's-left/Aqours-right order is the discriminating
    // case — a last-replaced-only check passes it wrongly.
    for mode in [
        PlayMode::SingleAqours,
        PlayMode::NoBaton,
        PlayMode::DoubleAqoursLeftMusRight,
        PlayMode::DoubleMusLeftAqoursRight,
    ] {
        let mut game = TestGame::new(load_real_database());
        let s = setup_play(&mut game, mode);
        let deck_top_before = game.state.player1.main_deck.cards[0];

        let saw = walk_and_answer(&mut game, &[s.live_a, s.live_b]);

        assert!(
            !saw,
            "{mode:?}: gate must withhold the placement prompt entirely"
        );
        for id in [s.live_a, s.live_b, s.decoy] {
            assert!(
                game.state.player1.waitroom.cards.contains(&id),
                "{mode:?}: waitroom live {id} untouched"
            );
        }
        assert_eq!(
            game.state.player1.main_deck.cards[0], deck_top_before,
            "{mode:?}: deck top unchanged"
        );
        assert!(
            !game.state.player1.main_deck.cards.contains(&s.live_a)
                && !game.state.player1.main_deck.cards.contains(&s.live_b),
            "{mode:?}: no waitroom live reached the deck"
        );
    }
}
