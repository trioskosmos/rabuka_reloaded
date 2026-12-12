//! ダイスキだったらダイジョウブ！ `PL!S-bp3-020-SRL` ab#0
//! (自動 ターン1回, idx 988 — PBLS02 QA): when your yell reveals 1+
//! cards, if at most 2 of them have blade hearts, you may put all
//! revealed cards to the waitroom; lose the blade hearts gained from
//! that yell and yell again.
//!
//! Real-walk idiom follows the certified reyell suite: stage a
//! blade-3 member with NO auto of its own (PL!S-bp2-004-R's auto
//! would hijack the same yell), seed the deck, walk to performance.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;

const DAISUKI: &str = "PL!S-bp3-020-SRL";
const BLADE3_MEMBER: &str = "PL!S-PR-016-PR"; // blade 3, debut-only ability
const BH: &str = "PL!-sd1-010-SD"; // blade-heart member
const BL: &str = "LL-E-001-SD"; // bladeless energy

struct Staged {
    initial: Vec<i16>,
    reyell: Vec<i16>,
}

/// Real yell walk. Deck: draw-phase pad, `seq` (the initial 3-card
/// yell), 3 more BH (the re-yell candidates), padding. Dia-PR (blade
/// 3) staged; Daisuki set as the live; advance to performance and
/// pass. Answers the revealed_cards optional prompt by taking all
/// (accept) or declining. Returns staged ids + prompt facts.
fn setup_walk(
    game: &mut TestGame,
    seq: &[&str],
    accept: bool,
) -> (Staged, bool, Option<usize>) {
    let dia = game.new_id(BLADE3_MEMBER);
    game.assert_card_identity(dia, BLADE3_MEMBER);
    assert_eq!(
        game.db.get_card(dia).map(|c| c.blade),
        Some(3),
        "precondition: yell reveals 3"
    );
    game.state.player1.stage.stage = [dia, -1, -1];
    let dai = game.new_id(DAISUKI);
    game.assert_card_identity(dai, DAISUKI);
    game.state.player1.hand.cards.push(dai);

    let mut deck: Vec<i16> = Vec::new();
    deck.push(game.new_id(BH)); // draw-phase pad
    let mut initial = Vec::new();
    for no in seq {
        let id = game.new_id(no);
        initial.push(id);
        deck.push(id);
    }
    let mut reyell = Vec::new();
    for _ in 0..3 {
        let id = game.new_id(BH);
        reyell.push(id);
        deck.push(id);
    }
    for _ in 0..20 {
        deck.push(game.new_id(BH));
    }
    game.state.player1.main_deck.cards = deck.into();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        let f = game.new_id(BH);
        game.state.player2.main_deck.cards.push(f);
    }
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        27,
        "fixture: deck size (pad + yell + reyell + padding)"
    );

    game.give_energy(15);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(dai);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    game.pass();

    let mut saw = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "yell/re-yell chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                count,
                filtered_indices,
                ..
            } if zone == "revealed_cards" => {
                saw = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                if accept {
                    let n = filtered_indices.as_ref().map(|v| v.len()).unwrap_or(count);
                    let picks: Vec<usize> = (0..n).collect();
                    game.select_indices(&picks);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Daisuki walk: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (
        Staged { initial, reyell },
        saw,
        options,
    )
}

#[test]
fn daisuki_bp3_020_two_blade_hearts_accept_discards_all_and_reyells() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_walk(&mut game, &[BH, BH, BL], true);

    assert!(saw, "optional discard-all prompt must appear at <=2 blade hearts");
    assert_eq!(options, Some(3), "all 3 revealed cards offered");
    for &id in &s.initial {
        assert!(
            game.state.player1.waitroom.cards.contains(&id)
                && !game.state.revealed_cards.contains(&id),
            "accepted: initial reveal {id} put to waitroom, no longer revealed"
        );
    }
    for &id in &s.reyell {
        assert!(
            game.state.revealed_cards.contains(&id),
            "re-yell reveals the next 3 cards"
        );
    }
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        20,
        "deck: 27 - 1 draw - 3 yell - 3 re-yell"
    );
}

#[test]
fn daisuki_bp3_020_decline_keeps_reveal_no_reyell() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_walk(&mut game, &[BH, BH, BL], false);

    assert!(saw, "optional prompt offered before it can be declined");
    for &id in &s.initial {
        assert!(
            game.state.revealed_cards.contains(&id),
            "declined: initial reveal {id} stays revealed"
        );
    }
    for &id in &s.reyell {
        assert!(
            !game.state.revealed_cards.contains(&id),
            "declined: no re-yell happens"
        );
    }
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        23,
        "deck: 27 - 1 draw - 3 yell (no re-yell)"
    );
}

#[test]
fn daisuki_bp3_020_three_blade_hearts_no_trigger() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_walk(&mut game, &[BH, BH, BH], true);

    assert!(!saw, "3 blade hearts > 2 — the gate (2枚以下) is not met");
    for &id in &s.initial {
        assert!(
            game.state.revealed_cards.contains(&id),
            "initial reveal untouched"
        );
    }
    for &id in &s.reyell {
        assert!(
            !game.state.revealed_cards.contains(&id),
            "no re-yell"
        );
    }
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        23,
        "deck: 27 - 1 draw - 3 yell"
    );
}
