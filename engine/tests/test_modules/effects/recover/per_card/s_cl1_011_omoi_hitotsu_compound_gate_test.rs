//! PL!S-cl1-011-CL 想いよひとつになれ — ライブ成功時, a two-clause gate on the stage
//! before taking an 『Aqours』 member from the yell-revealed cards.
//!
//! {{live_success.png|ライブ成功時}}自分のステージに『Aqours』のメンバーが3人以上おり、かつ、
//! それらのメンバーが同じ色のハートを持つ場合、エールにより公開された自分のカードの中から、
//! その色のハートを持つ『Aqours』のメンバーカード1枚を手札に加える。
//!
//! The gate is a COMPOUND of two clauses, and the two negatives are what make the
//! pair meaningful:
//!
//! | board | expected |
//! |---|---|
//! | 3 Aqours members sharing heart02 | fires, one Aqours member to hand |
//! | 2 Aqours members sharing heart02 | nothing (count clause fails) |
//! | 3 Aqours members with NO shared colour | nothing (colour clause fails) |
//!
//! Without the third board, an implementation that dropped 「同じ色のハートを持つ」
//! passes both others: any 3 Aqours members would satisfy it.
//!
//! Driven through the real live phase (`LiveCardSetFirstAttacker` →
//! `LiveVictoryDetermination`) using ability-free Aqours stage members whose
//! hearts satisfy `cl1-011` (`heart02:2, heart04:1, heart05:1, heart0:3`) on
//! every board.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const LIVE: &str = "PL!S-cl1-011-CL";
/// Three ability-free Aqours members whose heart intersection is uniquely heart02
/// (total hearts: heart02:3, heart04:3, heart05:3; total blades: 3+1+1 = 5).
const SHARED_A: &str = "PL!S-bp2-011-N"; // heart02:1, heart04:2, heart05:2; blade:3
const SHARED_B: &str = "PL!S-PR-015-PR"; // heart02:1, heart04:1; blade:1
const SHARED_C: &str = "PL!S-PR-017-PR"; // heart02:1, heart05:1; blade:1
/// Three ability-free Aqours members with NO common heart colour
/// ({heart02} ∩ {heart05} ∩ {heart04} = ∅; total hearts: 3 each; total blades: 3).
const DISJOINT_A: &str = "PL!S-pb1-010-N"; // heart02:3; blade:1
const DISJOINT_B: &str = "PL!S-pb1-011-N"; // heart05:3; blade:1
const DISJOINT_C: &str = "PL!S-pb1-012-N"; // heart04:3; blade:1
/// An Aqours member with heart02 — the retrieval target.
const REVEALED: &str = "PL!S-PR-016-PR"; // heart02:1, heart04:2
const FILLER: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

/// Stage `members` on player1's stage, advance to `LiveCardSetFirstAttacker`,
/// set `PL!S-cl1-011-CL`, seed `yell_cards` on top of player1's deck, and
/// advance into `LiveVictoryDetermination`.
fn run_live_with_yell(game: &mut TestGame, members: &[&str], yell_cards: &[i16]) {
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.state.player1.stage.stage = [-1, -1, -1];
    for (slot, card_no) in members.iter().enumerate().take(3) {
        let id = game.new_id(card_no);
        game.assert_card_in_group(id, "Aqours", "stage member must be Aqours");
        game.state.player1.stage.stage[slot] = id;
    }
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker so the Rule 8.2.2 draw happens BEFORE we
    // seed the controlled yell cards on top of deck.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    for &cid in yell_cards.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }

    game.advance_to_phase(Phase::LiveVictoryDetermination);
    // Execute LiveVictoryDetermination so LiveSuccess dispatches.
    game.pass();
    assert!(
        !game.state.performance_snapshots.is_empty(),
        "real performance must record a snapshot"
    );
    assert!(
        game.state.performance_snapshots[0].yell_cards.len() >= yell_cards.len(),
        "yell must reveal at least the seeded cards"
    );
}

/// The positive pin for the SECOND compound clause.
///
/// 「それらのメンバーが同じ色のハートを持つ場合」 is evaluated by intersecting the
/// base-heart colour sets of the matching stage members. With three Aqours members
/// all printing heart02 the intersection is non-empty, so the gate opens and the
/// revealed Aqours member goes to hand.
#[test]
fn cl1_011_three_aqours_sharing_a_colour_take_one_aqours_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.new_id(REVEALED);
    run_live_with_yell(&mut game, &[SHARED_A, SHARED_B, SHARED_C], &[target]);

    // One matching candidate is auto-resolved by the engine (no prompt), so the
    // strict drain no-ops on an empty queue and answers the prompt if one exists.
    game.drain_choices_strict(&["SelectCard"], &[0]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        hand.contains(&target),
        "the revealed Aqours member goes to hand, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&target),
        "moved card must not remain in waitroom"
    );
}

#[test]
fn cl1_011_two_aqours_members_do_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.new_id(REVEALED);
    // SHARED_A + SHARED_B still satisfy cl1-011's need_heart (heart02:2, heart04:3,
    // heart05:2), so the live succeeds, isolating the 「3人以上」 gate.
    run_live_with_yell(&mut game, &[SHARED_A, SHARED_B], &[target]);
    game.drain_choices_strict(&[], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(!hand.contains(&target), "only 2 Aqours members — nothing may be retrieved");
    assert!(
        game.state.player1.waitroom.cards.contains(&target),
        "unretrieved yell card remains in waitroom"
    );
}

/// Three Aqours members whose hearts share NO colour: the 「同じ色のハートを持つ」
/// clause must block the ability even though the count clause is satisfied and
/// the live succeeds.
#[test]
fn cl1_011_three_aqours_without_a_shared_colour_do_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.new_id(REVEALED);
    run_live_with_yell(&mut game, &[DISJOINT_A, DISJOINT_B, DISJOINT_C], &[target]);
    game.drain_choices_strict(&[], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        !hand.contains(&target),
        "3 Aqours members with no shared heart colour must not retrieve anything"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&target),
        "unretrieved yell card remains in waitroom"
    );
}

/// The retrieved card must be an 『Aqours』 member: a non-Aqours card among the
/// revealed is not a candidate. Two Aqours members are revealed so the engine has
/// to prompt (a single candidate is auto-resolved and would not expose the
/// candidate count); the non-Aqours card must not be in the offered set.
#[test]
fn cl1_011_non_aqours_revealed_cards_are_not_candidates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aqours = game.new_id(REVEALED);
    let aqours2 = game.new_id(SHARED_C);
    let non = game.new_id(FILLER);
    // Non-Aqours first: a dropped group filter would offer it as a candidate.
    run_live_with_yell(
        &mut game,
        &[SHARED_A, SHARED_B, SHARED_C],
        &[non, aqours, aqours2],
    );

    assert!(
        game.has_pending_choice(),
        "two Aqours members are revealed — the engine must prompt"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only the two Aqours members are candidates — a dropped group filter would \
         offer the non-Aqours card too"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        !hand.contains(&non),
        "the non-Aqours card must not be taken, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non),
        "the non-Aqours card remains in waitroom"
    );
}
