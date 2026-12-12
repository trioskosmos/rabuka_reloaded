//! Shared fixtures for the BP08 wave-7 sections split out of the mega-file.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use std::collections::BTreeMap;

pub const FILLER: &str = "PL!-sd1-010-SD";

pub const W7_KOTORI: &str = "PL!-bp8-012-N";
pub const W7_SAYAKA: &str = "PL!HS-bp8-010-N";
pub const W7_RURINO: &str = "PL!HS-bp8-011-N";
pub const W7_IZUMI: &str = "PL!HS-bp8-016-N";
pub const W7_SHIZUKU: &str = "PL!N-bp8-003-P";
pub const W7_MUS_LIVE: &str = "PL!-bp3-020-L";
pub const W7_MUS_MEMBER: &str = "PL!-sd1-010-SD";
pub const W7_DOLL_LIVE: &str = "PL!HS-bp2-023-L";
pub const W7_MIRA_LIVE: &str = "PL!HS-bp8-021-L"; // みらくらぱーく！ live, score 2
pub const W7_HASU_LIVE_3: &str = "PL!HS-bp6-026-L";
pub const W7_HASU_LIVE_4: &str = "PL!HS-bp2-024-L";
pub const W7_HASU_LIVE_6: &str = "PL!HS-bp5-019-L"; // 蓮ノ空 live, score 6
pub const W7_HASU_MEMBER_11: &str = "PL!HS-bp1-001-R";
pub const W7_HASU_MEMBER_15: &str = "PL!HS-bp6-007-R";
pub const W7_HASU_MEMBER_4: &str = "PL!HS-bp1-013-N";
pub const W7_NOT_HASU_HIGH_A: &str = "PL!-PR-003-PR";
pub const W7_NOT_HASU_HIGH_B: &str = "PL!-PR-004-PR";
pub const W7_CHEAP_MEMBER: &str = "PL!-bp6-017-N"; // cost 2
pub const W7_SAME_COST_MEMBER: &str = "PL!-bp3-015-N"; // cost 4 — Rurino's own cost
pub const W7_EQUAL_MEMBER: &str = "PL!-pb1-021-N"; // cost 5
pub const W7_NIJI_BLADELESS: &str = "PL!N-bp1-018-N";
pub const W7_NIJI_BLADELESS_2: &str = "PL!N-bp1-020-N";
pub const W7_NIJI_WITH_BLADE: &str = "PL!N-bp1-003-P";

pub fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// T4 pin: `W7_SHIZUKU` (bp8-003-P) and `W7_NIJI_WITH_BLADE` (bp1-003-P) are
/// a transposition away from each other; `game.id`'s fuzzy fallback would
/// silently stage the wrong print. Pin both consts to their exact prints.
#[test]
fn w7_confusable_consts_resolve_to_their_prints() {
    let mut game = setup();
    let shizuku = game.id(W7_SHIZUKU);
    game.assert_card_identity(shizuku, "PL!N-bp8-003-P");
    let with_blade = game.id(W7_NIJI_WITH_BLADE);
    game.assert_card_identity(with_blade, "PL!N-bp1-003-P");
    let no1 = game.db.get_card(shizuku).map(|c| c.card_no.to_string());
    let no2 = game.db.get_card(with_blade).map(|c| c.card_no.to_string());
    assert_ne!(no1, no2, "bp8-003-P and bp1-003-P must be different cards");
}

/// Answer the remaining card-selection prompts with their first candidate,
/// naming the kinds so a misrouted prompt fails.
pub fn w7_drain(game: &mut TestGame) {
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
}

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

/// Pay a 「手札をN枚控え室に置く」 cost. The discriminator is the multiset of
/// ORIGINAL hand ids that disappeared — the effect's recovery adds a different
/// card to the same hand, so net length is not a valid check.
pub fn w7_pay_hand_cost(game: &mut TestGame, count: usize) {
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
    game.select_indices(&(0..count).collect::<Vec<_>>());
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
