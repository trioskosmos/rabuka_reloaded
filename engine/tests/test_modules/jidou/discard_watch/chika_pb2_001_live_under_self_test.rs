//! 高海千歌 `PL!S-pb2-001-PP` ab#0 (自動, idx 588 — PBLS02 QA):
//! each time an 『Aqours』 live card is placed from your live card zone
//! into the waitroom, you may place that live card under this member.
//!
//! Driven through the REAL performance path: the set live fails its
//! heart requirement, the failed live enters the waitroom, and the
//! each-time watcher must offer the placement (accept → under Chika,
//! decline → stays in the waitroom).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-pb2-001-PP";
const AQ_LIVE: &str = "PL!S-bp3-019-L"; // MIRACLE WAVE — Aqours, needs 12 hearts (fails)
const MUS_LIVE: &str = "PL!-bp5-019-L"; // μ's live — wrong group
const FILLER: &str = "PL!-sd1-010-SD";

struct Staged {
    live: i16,
}

/// Stage Chika, set `live_no` as the live, and drive the full failed
/// performance answering the watcher prompt per `accept`. Returns the
/// staging plus whether the placement prompt ever appeared.
fn drive_failure(game: &mut TestGame, live_no: &str, accept: bool) -> (Staged, bool) {
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    let filler = game.id(FILLER);
    let live = game.id(live_no);
    game.assert_card_identity(live, live_no);

    game.state.player1.stage.stage = [-1, chika, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);

    let mut saw_prompt = false;
    for _ in 0..8 {
        let mut guard = 0;
        while game.has_pending_choice() {
            guard += 1;
            assert!(guard <= 16, "performance chain did not terminate");
            match game.get_pending_choice().clone() {
                Choice::SelectCard {
                    zone,
                    group,
                    card_type,
                    ..
                } if zone == "discard"
                    && group.as_deref() == Some("Aqours")
                    && card_type.as_deref() == Some("live_card") =>
                {
                    saw_prompt = true;
                    if accept {
                        game.select_indices(&[0]);
                    } else {
                        game.select_indices(&[]);
                    }
                }
                Choice::SelectCard { .. } => game.select_indices(&[0]),
                Choice::SelectTarget { .. } => {
                    if accept {
                        game.select_option(0);
                    } else {
                        game.select_option(-1);
                    }
                }
                Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
                Choice::SelectPosition { .. } => game.select_option(0),
                other => panic!("unexpected prompt during failed live: {other:?}"),
            }
        }
        game.pass();
    }
    game.drain_choices_strict(&[], &[]);
    (Staged { live }, saw_prompt)
}

#[test]
fn chika_pb2_001_failed_aqours_live_placed_under_self_on_accept() {
    let mut game = TestGame::new(load_real_database());
    let live_id = game.id(AQ_LIVE);
    game.assert_card_in_group(live_id, "Aqours", "the failing live is Aqours");

    let (s, saw) = drive_failure(&mut game, AQ_LIVE, true);

    assert!(saw, "the optional under-placement prompt must appear");
    assert_eq!(
        game.state.player1.stage.under_cards[1].as_slice(),
        &[s.live][..],
        "accepted: the failed Aqours live sits under Chika"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.live),
        "accepted live left the waitroom"
    );
}

#[test]
fn chika_pb2_001_failed_aqours_live_stays_in_waitroom_on_decline() {
    let mut game = TestGame::new(load_real_database());

    let (s, saw) = drive_failure(&mut game, AQ_LIVE, false);

    assert!(saw, "the optional placement is offered before it can be declined");
    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "declined: nothing placed under Chika"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live),
        "declined live remains in the waitroom"
    );
}

#[test]
fn chika_pb2_001_failed_non_aqours_live_never_triggers() {
    let mut game = TestGame::new(load_real_database());
    let mus_id = game.id(MUS_LIVE);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, mus_id, Some("Aqours")),
        "precondition: failing live is not Aqours"
    );

    let (s, saw) = drive_failure(&mut game, MUS_LIVE, true);

    assert!(
        !saw,
        "『Aqours』のライブカードが…置かれるたび — a μ's live must not offer the placement"
    );
    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "nothing placed under Chika"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live),
        "failed μ's live stays in the waitroom"
    );
}

/// Source-zone operand: the watcher fires only for live-zone → waitroom
/// placements. Discarding the same Aqours live FROM HAND (here: the
/// duo's debut draw-2/discard-2) must not offer the placement.
#[test]
fn chika_pb2_001_hand_discarded_aqours_live_does_not_trigger() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.add_to_stage(MemberArea::Center, chika);

    let duo = game.id("PL!S-pb2-000-DUO");
    game.assert_card_identity(duo, "PL!S-pb2-000-DUO");
    let aq1 = game.id("PL!S-pb2-001-R");
    game.assert_card_identity(aq1, "PL!S-pb2-001-R");
    let aq2 = game.id("PL!S-pb2-002-R");
    game.assert_card_identity(aq2, "PL!S-pb2-002-R");
    game.assert_card_in_group(aq1, "Aqours", "touch member 1");
    game.assert_card_in_group(aq2, "Aqours", "touch member 2");
    game.state.player1.stage.set_area(MemberArea::LeftSide, aq1);
    game.state.player1.stage.set_area(MemberArea::RightSide, aq2);

    let live = game.id(AQ_LIVE);
    game.assert_card_in_group(live, "Aqours", "hand-discarded live is Aqours");
    game.give_energy(40);
    game.state.player1.hand.cards.push(duo);
    game.state.player1.hand.cards.push(live);
    let mut filler_ids = Vec::new();
    for _ in 0..3 {
        let f = game.id(FILLER);
        game.state.player1.hand.cards.push(f);
        filler_ids.push(f);
    }

    game.play_to_stage_double_baton(
        duo,
        MemberArea::LeftSide,
        MemberArea::RightSide,
        MemberArea::LeftSide,
    );
    assert!(
        game.state.player1.stage.stage.contains(&duo),
        "fixture: duo played"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], chika,
        "fixture: watcher still staged at center"
    );

    let mut saw_watcher = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "debut discard chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "hand" => {
                // Duo debut discard: choose the Aqours live + one filler.
                let hand = game.state.player1.hand.cards.clone();
                let want = [live, filler_ids[0]];
                let mut positions = Vec::new();
                let mut still = Vec::new();
                for &w in &want {
                    let found = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| hand.get(hi) == Some(&w)),
                        None => hand.iter().position(|&c| c == w),
                    };
                    match found {
                        Some(p) => positions.push(p),
                        None => still.push(w),
                    }
                }
                assert!(still.is_empty(), "discard targets must be offered: {still:?}");
                game.select_indices(&positions);
            }
            Choice::SelectCard { zone, group, .. }
                if (zone == "discard" || zone == "waitroom")
                    && group.as_deref() == Some("Aqours") =>
            {
                saw_watcher = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        !saw_watcher,
        "hand discard is not a live-zone placement — watcher must not offer"
    );
    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "nothing placed under Chika"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "live sits in the waitroom (discarded from hand)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "live left the hand"
    );
}
