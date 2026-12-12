//! Q358 — 高海千歌 `PL!S-pb2-001-R`'s 自動 watcher: each time an 『Aqours』
//! live card is placed from the live zone into the waitroom, you may place
//! THAT card under Chika. Official question: with Chika on stage and THREE
//! 『Aqours』 lives failing together into the waitroom, may all three go
//! under her? Answer: yes.
//!
//! The existing `chika_pb2_001_live_under_self_test.rs` pins the watcher
//! for a single failed live. These legs pin the batch shape the ruling is
//! about: three placements, three prompts, per-card accept/decline/mixed
//! groups. Drive idiom copied from that file (real performance path,
//! prompts answered per placement).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const CHIKA: &str = "PL!S-pb2-001-PP";
const AQ_LIVE: &str = "PL!S-bp3-019-L"; // MIRACLE WAVE, Aqours, needs 12 hearts (fails)
const MUS_LIVE: &str = "PL!-bp5-019-L"; // μ's live — wrong group
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Chika, set `live_nos` as the lives, drive the failed performance
/// answering the watcher prompt with `answers[i]` for the i-th prompt.
/// Returns (live ids in set order, number of watcher prompts seen).
fn drive_triple_failure(game: &mut TestGame, live_nos: &[&str], answers: &[bool]) -> (Vec<i16>, usize) {
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    let filler = game.id(FILLER);
    let mut lives = Vec::new();
    for no in live_nos {
        let live = game.new_id(no);
        game.assert_card_identity(live, no);
        lives.push(live);
        game.state.player1.hand.cards.push(live);
    }
    game.state.player1.stage.stage = [-1, chika, -1];
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    for _ in 0..5 {
        game.pass();
    }
    for &live in &lives {
        game.set_live_card(live);
    }
    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        lives.len(),
        "premise: every life was set into the live zone"
    );

    let mut prompts = 0usize;
    for _ in 0..10 {
        let mut guard = 0;
        while game.has_pending_choice() {
            guard += 1;
            assert!(guard <= 24, "performance chain did not terminate");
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
                    let accept = answers[prompts];
                    prompts += 1;
                    if accept {
                        game.select_indices(&[0]);
                    } else {
                        game.select_indices(&[]);
                    }
                }
                Choice::SelectCard { .. } => game.select_indices(&[0]),
                Choice::SelectTarget { .. } => game.select_option(0),
                Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
                Choice::SelectPosition { .. } => game.select_option(0),
                other => panic!("unexpected prompt during failed live: {other:?}"),
            }
        }
        game.pass();
    }
    game.drain_choices_strict(&[], &[]);
    (lives, prompts)
}

/// Q358 — the ruling itself: three Aqours lives fail together; all three
/// placements are offered and all three may go under Chika.
#[test]
fn q358_three_failed_aqours_lives_all_go_under_chika() {
    let mut game = TestGame::new(load_real_database());
    let probe = game.id(AQ_LIVE);
    game.assert_card_in_group(probe, "Aqours", "the failing lives are Aqours");

    let (lives, prompts) = drive_triple_failure(&mut game, &[AQ_LIVE, AQ_LIVE, AQ_LIVE], &[true, true, true]);

    assert_eq!(prompts, 3, "Q358: each failed live offers its own placement");
    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        3,
        "Q358: all three failed lives sit under Chika"
    );
    for live in &lives {
        assert!(
            game.state.player1.stage.under_cards[1].contains(live),
            "Q358: live {live} is under Chika"
        );
        assert!(
            !game.state.player1.waitroom.cards.contains(live),
            "Q358: accepted live {live} left the waitroom"
        );
    }
}

/// Q358 mixed batch — two Aqours lives and one μ's live fail together:
/// only the Aqours placements are offered (2 prompts); the μ's live stays
/// in the waitroom.
#[test]
fn q358_mixed_batch_offers_only_the_aqours_lives() {
    let mut game = TestGame::new(load_real_database());
    let mus = game.id(MUS_LIVE);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, mus, Some("Aqours")),
        "premise: the μ's live is not Aqours"
    );

    let (lives, prompts) =
        drive_triple_failure(&mut game, &[AQ_LIVE, MUS_LIVE, AQ_LIVE], &[true, true, true]);

    assert_eq!(prompts, 2, "Q358: only the two Aqours lives prompt");
    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        2,
        "Q358: exactly the two Aqours lives went under"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&lives[1]),
        "Q358: the μ's live remains in the waitroom"
    );
    assert!(
        !game.state.player1.stage.under_cards[1].contains(&lives[1]),
        "Q358: the μ's live is not under Chika"
    );
}

/// Q358 decline leg — declining all three placements leaves every failed
/// live in the waitroom and nothing under Chika.
#[test]
fn q358_declining_all_three_leaves_them_in_the_waitroom() {
    let mut game = TestGame::new(load_real_database());

    let (lives, prompts) =
        drive_triple_failure(&mut game, &[AQ_LIVE, AQ_LIVE, AQ_LIVE], &[false, false, false]);

    assert_eq!(prompts, 3, "Q358: all three placements are offered");
    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "Q358: declined ×3 — nothing under Chika"
    );
    for live in &lives {
        assert!(
            game.state.player1.waitroom.cards.contains(live),
            "Q358: declined live {live} remains in the waitroom"
        );
    }
}

/// Q358 per-card leg — accept, decline, accept: each placement is decided
/// independently, so exactly two of the three lives end up under Chika
/// and the declined one stays in the waitroom.
#[test]
fn q358_mixed_accept_decline_accept_is_per_card() {
    let mut game = TestGame::new(load_real_database());

    let (lives, prompts) =
        drive_triple_failure(&mut game, &[AQ_LIVE, AQ_LIVE, AQ_LIVE], &[true, false, true]);

    assert_eq!(prompts, 3, "Q358: three prompts, answered independently");
    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        2,
        "Q358: the two accepted lives are under Chika"
    );
    let declined: Vec<i16> = lives
        .iter()
        .copied()
        .filter(|live| game.state.player1.waitroom.cards.contains(live))
        .collect();
    assert_eq!(declined.len(), 1, "Q358: exactly the declined live remains");
    // (Which physical card was declined depends on the engine's prompt
    // candidate ordering, not set order — the partition asserts below are
    // the ruling-relevant invariant: two placed, the third in waitroom.)
    for live in &lives {
        assert_ne!(
            game.state.player1.stage.under_cards[1].contains(live),
            game.state.player1.waitroom.cards.contains(live),
            "Q358: every failed live is either under Chika or in the waitroom"
        );
    }
}
