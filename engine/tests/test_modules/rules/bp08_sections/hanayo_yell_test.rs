//! PL!-bp8-008-P 小泉花陽 — ライブ成功時: 「エールにより公開された自分のカード」
//! from own yell reveals only. Split out of `ver109_bp08_test.rs` (section 30);
//! assertions unchanged. The engine previously scanned the global reveal buffer
//! and took an opponent-owned μ's reveal.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::{AbilityTrigger, RevealType};
use rabuka_engine::zones::MemberArea;
use std::collections::BTreeMap;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

const W7_HANAYO: &str = "PL!-bp8-008-P";
const W7_MUS_LIVE: &str = "PL!-bp3-020-L"; // μ's live, score 2
const W7_MUS_LIVE_2: &str = "PL!-bp3-021-L"; // μ's live, score 6
const W7_DOLL_LIVE: &str = "PL!HS-bp2-023-L"; // DOLLCHESTRA / 蓮ノ空 live, score 2

fn w7_drain(game: &mut TestGame) {
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
}

/// Pay a 「手札をN枚控え室に置く」 cost. The discriminator is the multiset of
/// ORIGINAL hand ids that disappeared — the effect adds a revealed card to the
/// same hand, so net hand length is `-(cost) + 1` and is not a valid check.
fn w7_pay_hand_cost(game: &mut TestGame, count: usize) {
    fn tally(ids: &[i16]) -> BTreeMap<i16, usize> {
        let mut out = BTreeMap::new();
        for &id in ids {
            *out.entry(id).or_insert(0) += 1;
        }
        out
    }
    fn gone(before: &BTreeMap<i16, usize>, now: &[i16]) -> usize {
        let after = tally(now);
        before
            .iter()
            .map(|(id, &n)| n.saturating_sub(after.get(id).copied().unwrap_or(0)))
            .sum()
    }

    let before = tally(&game.state.player1.hand.cards);
    assert!(
        game.state.player1.hand.cards.len() >= count,
        "not enough hand cards to pay the {count}-card cost"
    );
    match game.get_pending_choice() {
        Choice::SelectCard { zone, .. } => assert_eq!(
            zone, "hand",
            "「手札を{count}枚控え室に置く」 must be paid from the hand"
        ),
        other => panic!("expected the hand cost selection, got {other:?}"),
    }
    let first: Vec<usize> = (0..count).collect();
    game.select_indices(&first);

    for _ in 0..5 {
        let is_hand = matches!(
            game.state.get_pending_choice(),
            Some(Choice::SelectCard { zone, .. }) if zone == "hand"
        );
        if !is_hand {
            break;
        }
        let remaining = count.saturating_sub(gone(&before, &game.state.player1.hand.cards));
        if remaining == 0 {
            break;
        }
        let n = remaining.min(game.state.player1.hand.cards.len());
        game.select_indices(&(0..n).collect::<Vec<_>>());
    }
    assert_eq!(
        gone(&before, &game.state.player1.hand.cards),
        count,
        "paying the hand cost must discard exactly {count} card(s) from the original hand"
    );
}

/// Reveal `entries` as yell reveals with an explicit owner seat (0 = us,
/// 1 = opponent), then fire ライブ成功時 and pay the optional hand cost.
fn hanayo_fire(entries: &[(&str, Option<u8>)], pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let hanayo = game.id(W7_HANAYO);
    game.add_to_stage(MemberArea::Center, hanayo);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    let mut ids = Vec::new();
    for (no, owner) in entries {
        let id = game.new_id(no);
        // A reveal does not move the card: keep it in the yell resolution
        // zone so the engine's candidate filter can offer it.
        game.state.resolution_zone.cards.push(id);
        game.state
            .push_revealed_card(id, None, false, *owner, RevealType::Yell);
        ids.push(id);
    }
    fire_trigger(&mut game, hanayo, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        game.has_pending_choice(),
        "「手札を1枚控え室に置いてもよい」 must offer a pay/skip decision"
    );
    if pay {
        w7_pay_hand_cost(&mut game, 1);
        w7_drain(&mut game);
    } else {
        game.select_indices(&[]);
        w7_drain(&mut game);
    }
    (game, ids)
}

#[test]
fn hanayo_takes_one_mus_card_from_her_own_yell_reveals() {
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(0)), (W7_DOLL_LIVE, Some(0))],
        true,
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『μ's』のカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "a non-『μ's』 reveal is not a candidate"
    );
    assert!(
        game.state.revealed_cards.contains(&ids[1]),
        "the unpicked reveal stays revealed"
    );
}

#[test]
fn hanayo_never_takes_an_opponents_yell_reveal() {
    // THE DISCRIMINATOR: the opponent's μ's reveal is FIRST. The old global
    // scan handed back index 0, so this returned the opponent's card.
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(1)), (W7_MUS_LIVE_2, Some(0))],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「自分のカード」 — an opponent-owned yell reveal is not ours to take"
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the OWN μ's reveal is the one that must be added"
    );
    assert!(game.state.revealed_cards.contains(&ids[0]));
}

#[test]
fn hanayo_takes_nothing_when_only_opponent_cards_were_revealed() {
    let (game, ids) = hanayo_fire(&[(W7_MUS_LIVE, Some(1))], true);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "no own reveal, nothing to add"
    );
    assert!(game.state.revealed_cards.contains(&ids[0]));
}

#[test]
fn hanayo_takes_exactly_one_of_two_own_reveals() {
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(0)), (W7_MUS_LIVE_2, Some(0))],
        true,
    );
    let taken = ids
        .iter()
        .filter(|&&id| game.state.player1.hand.cards.contains(&id))
        .count();
    assert_eq!(taken, 1, "「…1枚」 — exactly one card is added");
    assert_eq!(game.state.revealed_cards.len(), 1, "and exactly one reveal remains");
}

#[test]
fn hanayo_declining_the_optional_cost_leaves_every_reveal_alone() {
    let (game, ids) = hanayo_fire(&[(W7_MUS_LIVE, Some(0))], false);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「置いてもよい：…」 — declining the cost declines the whole ability"
    );
    assert!(game.state.revealed_cards.contains(&ids[0]));
}
