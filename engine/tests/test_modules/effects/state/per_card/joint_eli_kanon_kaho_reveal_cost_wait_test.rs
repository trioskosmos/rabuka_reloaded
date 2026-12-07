//! 絢瀬絵里&朝香果林&葉月恋 `LL-bp4-001-R＋` — a one-print joint member whose
//! 登場/ライブ開始時 looks at five cards, optionally reveals one of the three
//! named members to hand, then waits EVERY opponent member that is both
//! 「公開したカードのコスト以下」 and 「元々持つブレード3つ以下」.
//!
//! The follow-up reads the cost from the REVEALED card, not from the first
//! looked-at card, so the deck order is deliberately arranged with a cheap
//! filler in front of the expensive revealed member. An engine that takes
//! `revealed_cards.first()` from the whole look pool would use the wrong cost.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::turn::TurnEngine;

const JOINT: &str = "LL-bp4-001-R＋";
const FILLER: &str = "PL!-sd1-010-SD";
/// 9 cost, 1 blade — the named card the test reveals.
const REVEALED: &str = "PL!-bp3-002-P";
/// 9 cost, 1 blade — inside BOTH bounds.
const LOW: &str = "PL!-bp3-002-R";
/// 11 cost, 3 blades — blades qualify, COST does not.
const OVER_COST: &str = "PL!-bp3-004-P";
/// 9 cost, 4 blades — cost qualifies, PRINTED BLADES do not.
const OVER_BLADE: &str = "PL!-bp4-001-P";

#[test]
fn revealed_card_cost_and_original_blades_both_gate_the_wait() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let joint = game.id(JOINT);
    game.assert_card_identity(joint, JOINT);
    game.state.player1.stage.stage = [joint, -1, -1];

    let revealed = game.id(REVEALED);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(filler);
    game.state.player1.main_deck.cards.push(revealed);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }

    let low = game.id(LOW);
    let over_cost = game.id(OVER_COST);
    let over_blade = game.id(OVER_BLADE);
    let revealed_cost = game.db.get_card(revealed).and_then(|c| c.cost).unwrap_or(0);
    assert!(
        game.db.get_card(low).is_some_and(|c| c.cost <= Some(revealed_cost) && c.blade <= 3),
        "fixture: LOW must be inside both bounds"
    );
    assert!(
        game.db.get_card(over_cost).is_some_and(|c| c.cost > Some(revealed_cost) && c.blade <= 3),
        "fixture: OVER_COST must violate only the cost bound"
    );
    assert!(
        game.db.get_card(over_blade).is_some_and(|c| c.cost <= Some(revealed_cost) && c.blade > 3),
        "fixture: OVER_BLADE must violate only the blade bound"
    );
    assert!(
        game.db.get_card(over_blade).is_some_and(|c| c.blade > 3),
        "fixture: OVER_BLADE must have more than 3 printed blades"
    );
    game.state.player2.stage.stage = [low, over_cost, over_blade];

    TurnEngine::trigger_live_start_abilities(&mut game.state, "p1");
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    // Five cards looked at: choose the named member at index 1, not the
    // cheap filler at index 0.
    match game.get_pending_choice().clone() {
        Choice::SelectCard {
            count,
            filtered_indices,
            ..
        } => {
            assert_eq!(count, 1, "look-and-select offers one named member");
            // The prompt maps to the FILTERED pool (named members only), not
            // raw deck positions, so index 0 here is the card at deck index 1.
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[1][..]),
                "the only eligible looked-at card must be the named member at index 1"
            );
            game.select_indices(&[0]);
        }
        other => panic!("expected the look-and-select prompt, got {other:?}"),
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&revealed),
        "the chosen named member must reach hand"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "9 cost / 1 printed blade — inside both bounds, must be waited"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(over_cost),
        Some("wait"),
        "11 cost exceeds the revealed card's 9 — must stay active"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(over_blade),
        Some("wait"),
        "4 printed blades exceeds 3 — must stay active"
    );
}
