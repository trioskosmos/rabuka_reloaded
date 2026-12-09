//! `PL!S-cl1-012-CL` キセキヒカル ab#0 (ライブ開始時):
//!
//!   自分の成功ライブカード置き場にある『Aqours』の各ライブカードにつき、
//!   自分の控え室から、それぞれそのカードと同じカード名を持つライブカードを
//!   1枚まで選び、それらを好きな順番でデッキの上に置く。
//!
//! The baseline listed idx 1268 as covered-but-undriven: the existing
//! `s_cl1_012_kiseki_hikaru_per_unit_same_name_test.rs` proves the resolver by
//! firing `trigger_auto_ability` directly, but no test walked a real live so
//! that ライブ開始時 hands the ability over itself. These tests set the live
//! card, satisfy nothing about the heart requirement (live start is independent
//! of success), and stop at the first-attacker performance where the scan runs.
//!
//! @covers PL!S-cl1-012 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::Phase;

const LIVE: &str = "PL!S-cl1-012-CL";
/// 未来の僕らは知ってるよ — an Aqours live in the success zone.
const UNIT_A: &str = "PL!S-sd1-019-SD";
/// Its same-name twin in the 控え室 — the intended retrieval.
const SAME_NAME_A: &str = "PL!S-sd1-019-SD";
/// 未体験HORIZON — a different-name Aqours live; must never be a candidate.
const DECOY: &str = "PL!S-bp2-021-L";
const FILLER: &str = "PL!-sd1-010-SD";

struct Walk {
    game: TestGame,
    live: i16,
    same: i16,
    decoy: i16,
}

/// Set the success zone and 控え室, then walk Main → LiveCardSetFirstAttacker →
/// FirstAttackerPerformance, where ライブ開始時 is scanned. The prompt raised by
/// that step is left pending for the caller (that is the whole point of the
/// walk: the engine, not the test, raised the ability).
fn walk_live_start(success_units: &[&str], waitroom: &[&str]) -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // One ability-free stage member. Live start does not require hearts to be
    // satisfied, so no modifiers are added here.
    let member = game.new_id(FILLER);
    game.state.player1.stage.stage = [member, -1, -1];

    game.state.player1.success_live_card_zone.cards.clear();
    for no in success_units {
        let id = game.new_id(no);
        game.assert_card_in_group(
            id,
            "Aqours",
            "fixture: success-zone unit must be an Aqours live",
        );
        game.state.player1.success_live_card_zone.cards.push(id);
    }

    game.state.player1.waitroom.cards.clear();
    let mut same = -1;
    let mut decoy = -1;
    for no in waitroom {
        let id = game.new_id(no);
        if *no == SAME_NAME_A {
            same = id;
        } else if *no == DECOY {
            decoy = id;
        }
        game.state.player1.waitroom.cards.push(id);
    }

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    Walk { game, live, same, decoy }
}

/// The real ライブ開始時 window offers exactly the same-name live from the
/// 控え室, and a selection moves it to the TOP of the deck. No decoy is offered.
#[test]
fn live_start_retrieves_same_name_live_to_deck_top() {
    let mut w = walk_live_start(&[UNIT_A], &[DECOY, SAME_NAME_A]);

    assert!(
        w.game.has_pending_choice(),
        "the live's own ライブ開始時 must raise the retrieval prompt. Got:\n{}",
        w.game.pending_choice_summary()
    );
    match w.game.get_pending_choice() {
        Choice::SelectCard { zone, .. } => {
            assert_eq!(zone, "discard", "the retrieval pool is the 控え室");
        }
        other => panic!("expected a 控え室 SelectCard, got {other:?}"),
    }
    assert_eq!(
        w.game.pending_choice_option_count(),
        Some(1),
        "only the same-name live is offered; the decoy must be filtered out"
    );

    w.game.select_indices(&[0]);
    assert!(
        !w.game.has_pending_choice(),
        "the chain resolves completely. Got:\n{}",
        w.game.pending_choice_summary()
    );

    let deck = &w.game.state.player1.main_deck.cards;
    assert_eq!(
        deck.first().copied(),
        Some(w.same),
        "the retrieved live goes to the TOP of the deck"
    );
    assert!(
        !w.game.state.player1.waitroom.cards.contains(&w.same),
        "the same-name live left the 控え室"
    );
    assert!(
        w.game.state.player1.waitroom.cards.contains(&w.decoy),
        "the decoy stays in the 控え室"
    );
    assert!(
        w.game.state.player1.live_card_zone.cards.contains(&w.live)
            || w.game.state.player1.success_live_card_zone.cards.contains(&w.live),
        "the ability resolved from a real live card"
    );
}

/// 「同じカード名」 with two success-zone units: the engine pools every
/// same-name live from the 控え室 into one prompt (the batching difference from
/// the printed 「各ライブカードにつき」 is documented in the sibling resolver
/// test). What matters here is that the pool spans BOTH units' names — the
/// bp3 twin of the cl1 unit and the sd1 twin of the Aqours unit are both
/// candidates, while the differently-named decoy is filtered out.
#[test]
fn live_start_candidate_pool_spans_all_success_zone_units() {
    let mut w = walk_live_start(&[UNIT_A, "PL!S-cl1-011-CL"], &[
        "PL!S-bp3-021-L", // 想いよひとつになれ — twin of the cl1 unit
        DECOY,
        SAME_NAME_A,
    ]);

    let twin_a = w.same;
    let twin_b = w.game.state.player1.waitroom.cards[0]; // bp3 想いよひとつになれ
    let decoy = w.decoy;

    assert!(
        w.game.has_pending_choice(),
        "the live's own ライブ開始時 raises the retrieval prompt"
    );
    assert_eq!(
        w.game.pending_choice_option_count(),
        Some(2),
        "both success-zone units' same-name twins are pooled as candidates"
    );

    // Picking the first candidate must move that live to the deck top.
    w.game.select_indices(&[0]);
    assert!(
        !w.game.has_pending_choice(),
        "the chain resolves completely. Got:\n{}",
        w.game.pending_choice_summary()
    );

    let deck = &w.game.state.player1.main_deck.cards;
    let top = deck.first().copied();
    assert!(
        top == Some(twin_a) || top == Some(twin_b),
        "the selected same-name live reached the deck top: {:?}",
        deck.iter().take(3).copied().collect::<Vec<_>>()
    );
    assert!(
        w.game.state.player1.waitroom.cards.contains(&decoy),
        "the decoy stays in the 控え室 — never a candidate"
    );
}

/// EDGE: an empty success zone means zero units — the real live start raises no
/// retrieval prompt at all.
#[test]
fn live_start_with_empty_success_zone_raises_no_prompt() {
    let w = walk_live_start(&[], &[SAME_NAME_A]);

    assert!(
        !w.game.has_pending_choice(),
        "no 『Aqours』 live in the success zone means no retrieval unit. Got:\n{}",
        w.game.pending_choice_summary()
    );
}
