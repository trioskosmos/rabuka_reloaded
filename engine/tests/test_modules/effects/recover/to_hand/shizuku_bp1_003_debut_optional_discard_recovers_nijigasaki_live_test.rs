//! 桜坂しずく `PL!N-bp1-003-P` ab#0 (登場, idx 11):
//!
//! 「手札を1枚控え室に置いてもよい：自分の控え室から『虹ヶ咲』のライブカードを
//!   1枚手札に加える。」
//!
//! The cost and the recovery read different zones, so "a card came back" cannot
//! tell a paid cost from an auto-paid one. The waitroom holds a 虹ヶ咲 live
//! (legal), a μ's live (wrong group) and a 虹ヶ咲 member (wrong type) with the
//! WRONG cards first, so a `[0]` answer without the filter takes the wrong card.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SHIZUKU: &str = "PL!N-bp1-003-P";
const NIJI_LIVE: &str = "PL!N-bp1-026-L";
const MUS_LIVE: &str = "PL!-sd1-019-SD";
const NIJI_MEMBER: &str = "PL!N-bp1-013-N"; // 上原歩夢, 虹ヶ咲 but a MEMBER
const FILLER: &str = "PL!-sd1-010-SD";

struct Staged {
    game: TestGame,
    niji_live: i16,
    niji_live_b: i16,
    mus_live: i16,
    niji_member: i16,
    fodder: i16,
}

/// Play しずく and fire her 登場. Waitroom order: [μ's live, 虹ヶ咲 member,
/// 虹ヶ咲 live A, 虹ヶ咲 live B] — only the last two are legal recovery picks.
fn stage_and_play() -> Staged {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let shizuku = game.id(SHIZUKU);
    game.assert_card_identity(shizuku, SHIZUKU);
    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(shizuku);
    game.state.player1.hand.cards.push(fodder);
    let mus_live = game.new_id(MUS_LIVE);
    let niji_member = game.new_id(NIJI_MEMBER);
    let niji_live = game.new_id(NIJI_LIVE);
    let niji_live_b = game.new_id(NIJI_LIVE);
    game.state
        .player1
        .waitroom
        .cards
        .extend([mus_live, niji_member, niji_live, niji_live_b]);
    game.give_energy(30);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(shizuku, MemberArea::Center);
    Staged {
        game,
        niji_live,
        niji_live_b,
        mus_live,
        niji_member,
        fodder,
    }
}

#[test]
fn paying_the_cost_recovers_only_the_nijigasaki_live() {
    let Staged {
        mut game,
        niji_live,
        niji_live_b,
        mus_live,
        niji_member,
        fodder,
    } = stage_and_play();

    // Cost: optional discard of one hand card.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the optional 「手札を1枚控え室に置いてもよい」 is offered first"
    );
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);

    // Recovery: filtered to live cards of the 虹ヶ咲 group.
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            card_type,
            filtered_indices,
            ..
        } => {
            assert_eq!(zone, "discard", "the source is the waitroom");
            assert_eq!(card_type.as_deref(), Some("live_card"));
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[2, 3][..]),
                "only waitroom indices 2 and 3 (the 虹ヶ咲 lives) may be offered"
            );
        }
        other => panic!("expected the filtered recovery prompt, got {other:?}"),
    }
    game.select_indices(&[0]);

    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&niji_live), "the 虹ヶ咲 live reached hand");
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&mus_live), "a μ's live is not 『虹ヶ咲』");
    assert!(wr.contains(&niji_member), "a 虹ヶ咲 MEMBER is not a live");
    assert!(wr.contains(&niji_live_b), "1枚 — the second live stays");
    assert!(wr.contains(&fodder), "the discarded hand card is in the waitroom");
    assert!(!wr.contains(&niji_live), "the recovered live left the waitroom");
}

#[test]
fn declining_the_cost_recovers_nothing() {
    let Staged {
        mut game,
        niji_live,
        fodder,
        ..
    } = stage_and_play();

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard")
    );
    game.select_indices(&[]); // decline
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&niji_live),
        "declined cost → the live stays in the waitroom"
    );
    assert!(
        game.state.player1.hand.cards.contains(&fodder),
        "declined cost → the hand card is untouched"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&niji_live),
        "nothing was recovered"
    );
}
