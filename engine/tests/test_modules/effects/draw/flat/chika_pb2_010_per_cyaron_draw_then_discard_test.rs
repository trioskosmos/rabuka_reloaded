//! 高海千歌 `PL!S-pb2-010-P＋` ab#1 (ライブ成功時, idx 600 — PBLS02 QA):
//! for each OTHER 『CYaRon！』 member on your stage, draw 1 card; then
//! discard 1 card from your hand.
//!
//! The per-unit draw used to count EVERY staged member (Chika herself
//! and non-CYaRon members included — diag-proven: 0 others drew 1,
//! 1 other + a μ's decoy drew 3). The sequential parent's group_names
//! now propagates to the draw step and the member multiplier counts
//! group members excluding self.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-pb2-010-P＋";
const YOU: &str = "PL!S-PR-017-PR"; // CYaRon! member
const RUBY: &str = "PL!S-PR-021-PR"; // CYaRon! member
const MUS_MEMBER: &str = "PL!-sd1-001-SD";
const SEED: &str = "PL!-sd1-013-SD";

struct Staged {
    chika: i16,
    seeded: Vec<i16>,
    deck_top: Vec<i16>,
}

/// Stage Chika (center) + `others` (left/right in order), seed the
/// hand with `hand_n` known cards, fire LiveSuccess, and answer the
/// single discard prompt by discarding the FIRST seeded card.
/// Returns whether the discard prompt appeared and its option count.
fn setup_fire(
    game: &mut TestGame,
    others: &[&str],
    hand_n: usize,
    opp_cyaron: bool,
) -> (Staged, bool, Option<usize>) {
    fill_decks_default(game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.assert_card_in_group(chika, "CYaRon！", "activator is CYaRon!");
    game.add_to_stage(MemberArea::Center, chika);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        if *no != MUS_MEMBER {
            game.assert_card_in_group(id, "CYaRon！", "staged other is CYaRon!");
        } else {
            assert!(
                !rabuka_engine::ability::util::card_matches_group_str(
                    &game.db,
                    id,
                    Some("CYaRon！")
                ),
                "precondition: decoy is not CYaRon!"
            );
        }
        game.add_to_stage(areas[i], id);
    }
    if opp_cyaron {
        let opp_id = game.new_id(YOU);
        game.assert_card_in_group(opp_id, "CYaRon！", "opponent decoy is CYaRon!");
        game.state
            .player2
            .stage
            .set_area(MemberArea::LeftSide, opp_id);
    }
    let mut seeded = Vec::new();
    for _ in 0..hand_n {
        let id = game.new_id(SEED);
        seeded.push(id);
        game.state.player1.hand.cards.push(id);
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_n,
        "fixture: hand size before firing"
    );
    let deck_top: Vec<i16> = game.state.player1.main_deck.cards[..3].to_vec();

    fire_trigger(game, chika, AbilityTrigger::LiveSuccess, "ライブ成功時");

    let mut saw_prompt = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "draw/discard chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                destination,
                ..
            } if zone == "hand" && destination.as_deref() == Some("discard") => {
                saw_prompt = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                // Position 0 of the hand pool: the seeded card when one
                // was seeded (drawn cards append after it).
                game.select_indices(&[0]);
            }
            other => panic!("unexpected prompt in Chika draw/discard chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (
        Staged {
            chika,
            seeded,
            deck_top,
        },
        saw_prompt,
        options,
    )
}

#[test]
fn chika_pb2_010_one_other_cyaron_draws_one_then_discards_seeded() {
    let mut game = TestGame::new(load_real_database());
    // 1 CYaRon! other; the μ's decoy must NOT count (per-unit group).
    let (s, saw, options) = setup_fire(&mut game, &[YOU, MUS_MEMBER], 1, false);

    assert!(saw, "discard prompt must appear after the draw");
    assert_eq!(
        options,
        Some(2),
        "hand at discard = seeded card + exactly 1 drawn"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seeded[0]),
        "chosen seeded card discarded to waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.seeded[0]),
        "discarded seed left the hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.deck_top[0]),
        "the single drawn card is the deck top"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        39,
        "exactly 1 card drawn (μ's decoy and Chika herself excluded)"
    );
    let _ = s.chika;
}

#[test]
fn chika_pb2_010_no_other_cyaron_draws_nothing_still_discards() {
    let mut game = TestGame::new(load_real_database());
    // Hand holds only the seeded card, so the discard auto-resolves
    // with no prompt (sole candidate). The printed behaviour pinned
    // here is the outcome: draw 0, then discard happens anyway.
    let (s, _saw, _options) = setup_fire(&mut game, &[], 1, false);
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seeded[0]),
        "seeded card discarded"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        40,
        "no card drawn with zero other CYaRon! members (self excluded)"
    );
}

#[test]
fn chika_pb2_010_two_other_cyaron_draws_two_then_discards_one() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_fire(&mut game, &[YOU, RUBY], 0, false);

    assert!(saw, "discard prompt appears after drawing 2 into an empty hand");
    assert_eq!(options, Some(2), "both drawn cards are discard candidates");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "draw 2, discard 1 — one card remains"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        38,
        "exactly 2 cards drawn (one per other CYaRon! member)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.deck_top[0])
            || game.state.player1.hand.cards.contains(&s.deck_top[1]),
        "remaining card is one of the deck-top pair"
    );
}

#[test]
fn chika_pb2_010_opponent_stage_cyaron_not_counted() {
    let mut game = TestGame::new(load_real_database());
    // Opponent stages a CYaRon! member: the per-unit counts YOUR stage
    // only, so with 1 own CYaRon! other the draw is still exactly 1.
    let (_s, saw, options) = setup_fire(&mut game, &[YOU], 1, true);

    assert!(saw, "discard prompt must appear after the draw");
    assert_eq!(
        options,
        Some(2),
        "hand at discard = seeded + 1 drawn (opponent CYaRon! excluded)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        39,
        "exactly 1 drawn despite the opponent's CYaRon! member"
    );
}

#[test]
fn chika_pb2_010_zero_others_empty_hand_discards_and_draws_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, &[], 0, false);

    assert!(!saw, "empty hand: no discard prompt can be offered");
    assert_eq!(game.state.player1.hand.cards.len(), 0, "hand stays empty");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        40,
        "no draw with zero other CYaRon! members"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        0,
        "nothing discarded from an empty hand"
    );
    let _ = s;
}
