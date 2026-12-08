//! PL!N-bp3-008 エマ・ヴェルデ ab#1 (ライブ開始時), driven through a real
//! phase walk (first-attacker performance), not a synthetic trigger call.
//!
//! 手札を2枚控え室に置いてもよい：自分のステージにいるこのメンバー以外の
//! ウェイト状態のメンバー1人をアクティブにする。そうした場合、ライブ終了時まで、
//! これによりアクティブにしたメンバーと、このメンバーは、それぞれ heart04 を得る。
//!
//! @covers PL!N-bp3-008 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;

const EMMA: &str = "PL!N-bp3-008-R＋";
const OTHER_MEMBER: &str = "PL!N-sd1-011-SD"; // 起動 only — no live-start ability
const FILLER: &str = "PL!-sd1-010-SD"; // ability-free member
const LIVE: &str = "PL!-sd1-020-SD";

/// Stage Emma plus up to two other members, mark the requested ones wait,
/// and walk Main -> Active -> Energy -> Draw -> Main -> live setup.
fn stage_and_walk(wait_a: bool, wait_b: bool) -> (TestGame, i16, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let emma = game.id(EMMA);
    let member_a = game.id(OTHER_MEMBER);
    let member_b = game.new_id(OTHER_MEMBER);
    game.assert_card_identity(emma, EMMA);
    game.state.player1.stage.stage = [member_a, emma, member_b];
    if wait_a {
        game.state.mods.add_orientation_modifier(member_a, "wait");
    }
    if wait_b {
        game.state.mods.add_orientation_modifier(member_b, "wait");
    }

    // Two hand cards for the optional discard-2 cost, plus a live card to set.
    let hand_a = game.new_id(FILLER);
    let hand_b = game.new_id(FILLER);
    let live_id = game.id(LIVE);
    game.add_to_hand(hand_a);
    game.add_to_hand(hand_b);
    game.add_to_hand(live_id);

    for _ in 0..5 {
        game.pass();
    }
    let live = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .copied()
        .find(|&c| game.db.get_card(c).is_some_and(|card| card.card_type == rabuka_engine::card::CardType::Live))
        .expect("live card in hand");
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    // LiveCardSetP1 -> LiveCardSetP2 -> FirstAttackerPerformance
    game.pass();
    game.pass();
    (game, emma, member_a, member_b)
}

fn assert_discard_two_prompt(game: &TestGame) {
    game.assert_choice_kind(&["SelectCard"]);
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "hand", "the optional cost discards from hand");
            assert_eq!(*count, 2, "the cost is exactly two cards");
            assert!(*allow_skip, "the cost is optional");
        }
        other => panic!("expected hand SelectCard, got {}", other.description()),
    }
}

fn heart04(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart04)
}

#[test]
fn live_start_paying_two_reactivates_chosen_wait_member_and_both_gain_heart04() {
    let (mut game, emma, member_a, member_b) = stage_and_walk(true, true);

    assert_discard_two_prompt(&game);
    game.select_indices(&[0, 1]);

    // Two wait candidates: the activation leg must offer a real selection.
    game.assert_choice_kind(&["SelectCard"]);
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "stage", "the activation target lives on stage");
            assert_eq!(*count, 1, "exactly one wait member is activated");
            assert!(!*allow_skip, "when paid, the activation is mandatory");
        }
        other => panic!("expected stage SelectCard, got {}", other.description()),
    }
    game.select_indices(&[0]); // member_a

    assert_eq!(
        game.state.mods.get_orientation_modifier(member_a),
        Some("active"),
        "the chosen wait member is now active"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(member_b),
        Some("wait"),
        "the unchosen wait member stays waiting"
    );
    assert_eq!(heart04(&game, emma), 1, "Emma gains heart04");
    assert_eq!(heart04(&game, member_a), 1, "the activated member gains heart04");
    assert_eq!(heart04(&game, member_b), 0, "the unchosen member gains nothing");
    assert!(!game.has_pending_choice(), "the chain fully resolves");
}

#[test]
fn live_start_no_wait_member_pays_but_grants_no_heart() {
    let (mut game, emma, member_a, member_b) = stage_and_walk(false, false);

    assert_discard_two_prompt(&game);
    game.select_indices(&[0, 1]);

    assert_eq!(heart04(&game, emma), 0, "「そうした場合」 is false: no activation");
    assert_eq!(heart04(&game, member_a), 0);
    assert_eq!(heart04(&game, member_b), 0);
    assert!(!game.has_pending_choice(), "no orphan prompt is left parked");
}
