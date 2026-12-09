//! `PL!N-bp7-026-L` / `-SECL` Just Believe!!! ab#0 (ライブ開始時), driven through a REAL
//! live-start phase walk:
//!
//!   ライブ開始時 手札を2枚まで控え室に置いてもよい：自分のステージにいる『虹ヶ咲』の
//!   メンバーを、これにより控え室に置いたカードの枚数に等しい数まで選ぶ。ライブ終了時まで、
//!   それらはブレードを得る。
//!
//! # Why this is a separate file
//!
//! `live_start_discard_two_grants_blade_to_distinct_niji_members_q272_test.rs` already
//! checks that two discarded cards buy two blades, but it reaches the ability through
//! `fire_trigger`, so it never shows the ライブ開始時 window handing the ability over.
//! It also only exercises the discard-2 case, where 「2枚まで」 and 「2枚」 are
//! indistinguishable.
//!
//! The dynamic count is the load-bearing part: the number of 『虹ヶ咲』 members you may
//! pick is `these_waitroom_placed_count`, i.e. how many cards you ACTUALLY discarded,
//! not the printed maximum of 2. Discarding one must therefore buy exactly one blade.
//!
//! @covers PL!N-bp7-026 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const JUST_BELIEVE: &str = "PL!N-bp7-026-L";
const NIJI: &str = "PL!N-sd1-011-SD"; // 虹ヶ咲, 起動 only — never fires at live start
const OUTSIDER: &str = "PL!-sd1-010-SD"; // μ's, no printed ability
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage two 虹ヶ咲 members and one μ's member, set JUST_BELIEVE as this live, then
/// walk Main → LiveCardSetP1 → LiveCardSetP2 → FirstAttackerPerformance.
fn walk_to_live_start() -> (TestGame, [i16; 3]) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let niji_a = game.id(NIJI);
    let niji_b = game.new_id(NIJI);
    let outsider = game.new_id(OUTSIDER);
    game.assert_card_identity(niji_a, NIJI);
    game.state.player1.stage.stage = [niji_a, niji_b, outsider];

    let live = game.id(JUST_BELIEVE);
    game.assert_card_identity(live, JUST_BELIEVE);
    game.add_to_hand(live);
    for _ in 0..3 {
        let h = game.new_id(FILLER);
        game.add_to_hand(h);
    }
    game.give_energy(10);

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
        .find(|&c| {
            game.db
                .get_card(c)
                .is_some_and(|card| card.card_type == rabuka_engine::card::CardType::Live)
        })
        .expect("the fixture must still hold the live card in hand");
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();

    (game, [niji_a, niji_b, outsider])
}

/// Confirm the ability and answer the 「手札を2枚まで控え室に置いてもよい」 prompt with
/// `discard` cards (0 = decline). Returns the number of cards actually discarded.
fn answer_cost(game: &mut TestGame, discard: usize) -> usize {
    let hand_before = game.state.player1.hand.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(
                    *allow_skip,
                    "手札を2枚まで控え室に置いてもよい — the cost is optional"
                );
                let answer: Vec<usize> = (0..discard).collect();
                game.select_indices(&answer);
                // 「2枚まで」 is an `any_number` cost: the hand prompt re-opens after each
                // pick and is closed by an EMPTY selection. With `discard` below the
                // printed maximum it is still open here, so finish it explicitly.
                let mut finish = 0;
                while finish < 6 && game.has_pending_choice() {
                    finish += 1;
                    match game.get_pending_choice() {
                        Choice::SelectCard { zone, .. } if zone == "hand" => {
                            game.select_indices(&[]);
                        }
                        _ => break,
                    }
                }
                break;
            }
            other => panic!(
                "unexpected prompt while answering the optional cost: {}",
                other.description()
            ),
        }
    }
    let discarded = game.state.player1.waitroom.cards.len() - waitroom_before;
    assert_eq!(
        game.state.player1.hand.cards.len() + discarded,
        hand_before,
        "the cost moves cards out of hand into the waitroom"
    );
    discarded
}

fn blade(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_blade_modifier(id)
}

/// The headline: discard 2 → pick 2 『虹ヶ咲』 members → each gains exactly one blade.
#[test]
fn discarding_two_cards_grants_blade_to_two_niji_members_at_a_real_live_start() {
    let (mut game, ids) = walk_to_live_start();
    let [a, b, outsider] = ids;

    assert_eq!(answer_cost(&mut game, 2), 2, "two hand cards were discarded");

    assert!(
        game.has_pending_choice(),
        "the effect must then ask WHICH 『虹ヶ咲』 members gain the blade"
    );
    game.assert_choice_kind(&["SelectCard"]);
    let (zone, count) = match game.get_pending_choice() {
        Choice::SelectCard { zone, count, .. } => (zone.clone(), *count),
        _ => unreachable!(),
    };
    assert_eq!(zone, "stage", "the targets are stage members");
    assert_eq!(
        count, 2,
        "これにより控え室に置いたカードの枚数に等しい数まで — 2 discarded means up to 2 picks"
    );
    game.select_indices(&[0, 1]);

    assert_eq!(blade(&game, a), 1, "the first chosen 虹ヶ咲 member gains +1 blade");
    assert_eq!(
        blade(&game, b),
        1,
        "the second chosen 虹ヶ咲 member gains +1 blade"
    );
    assert_eq!(
        blade(&game, outsider),
        0,
        "the target is scoped to 『虹ヶ咲』 — the μ's member must gain nothing even though \
         she sits on the stage"
    );
}

/// 「2枚まで」 + the dynamic count: discarding ONE buys exactly ONE blade, not two.
#[test]
fn discarding_one_card_buys_only_one_blade() {
    let (mut game, ids) = walk_to_live_start();
    let [a, b, outsider] = ids;

    assert_eq!(answer_cost(&mut game, 1), 1, "one hand card was discarded");

    game.assert_choice_kind(&["SelectCard"]);
    let count = match game.get_pending_choice() {
        Choice::SelectCard { count, .. } => *count,
        _ => unreachable!(),
    };
    assert_eq!(
        count, 1,
        "these_waitroom_placed_count — the pick limit follows the cards ACTUALLY discarded, \
         not the printed maximum of 2; prompt was:\n{}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);

    let total = blade(&game, a) + blade(&game, b) + blade(&game, outsider);
    assert_eq!(
        total, 1,
        "discarding one card grants exactly one blade in total, got {total}"
    );
}

/// Declining 「手札を2枚まで控え室に置いてもよい」 buys nothing.
#[test]
fn declining_the_cost_grants_no_blade() {
    let (mut game, ids) = walk_to_live_start();
    let [a, b, outsider] = ids;
    let waitroom_before = game.state.player1.waitroom.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    assert_eq!(answer_cost(&mut game, 0), 0, "no card was discarded");

    assert!(
        !game.has_pending_choice(),
        "declining resolves the whole ability, so no member pick follows; got:\n{}",
        game.pending_choice_summary()
    );
    for (label, id) in [("a", a), ("b", b), ("outsider", outsider)] {
        assert_eq!(
            blade(&game, id),
            0,
            "no cost paid → no blade on member {label}"
        );
    }
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before,
        "declining the cost must not write to the waitroom"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declining the cost keeps the hand intact"
    );
}
