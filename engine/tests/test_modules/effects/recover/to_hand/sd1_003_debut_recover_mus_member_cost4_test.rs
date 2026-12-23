//! PL!-sd1-003-SD 南 ことり ab#0 (登場):
//! 自分の控え室からコスト4以下の『μ's』のメンバーカードを1枚手札に加える。
//!
//! Three filters stack on this retrieval: cost ≤ 4 (inclusive), group 『μ's』,
//! and card type member. Each is pinned with a fixture that fails only that
//! filter, and 「1枚」 is pinned with a two-candidate prompt.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KOTORI: &str = "PL!-sd1-003-SD";
const MUS_COST_4_A: &str = "PL!-sd1-008-SD"; // μ's, cost 4
const MUS_COST_4_B: &str = "PL!-sd1-010-SD"; // μ's, cost 4
const MUS_OVER: &str = "PL!-sd1-001-SD"; // μ's, cost 11
const NON_MUS: &str = "PL!S-bp5-012-N"; // Aqours, cost 2
const MUS_LIVE: &str = "PL!-sd1-020-SD"; // μ's live

/// Play Kotori with `waitroom` seeded, and return (game, waitroom ids).
fn play_kotori(waitroom: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let ids: Vec<i16> = waitroom.iter().map(|c| game.id(c)).collect();
    for &id in &ids {
        game.state.player1.waitroom.cards.push(id);
    }
    let kotori = game.id(KOTORI);
    game.assert_card_identity(kotori, KOTORI);
    game.add_to_hand(kotori);
    game.give_energy(20);
    game.play_to_stage(kotori, MemberArea::Center);
    game.drain_auto_ability_choices();
    (game, ids)
}

#[test]
fn the_only_eligible_mus_member_is_recovered() {
    let (game, ids) = play_kotori(&[MUS_OVER, MUS_COST_4_A]);
    game.assert_card_cost(ids[0], 11);
    game.assert_card_cost(ids[1], 4);

    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the cost-4 μ's member reached the hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "a μ's member over the cost bound stays in the 控え室"
    );
}

#[test]
fn two_eligible_members_ask_for_exactly_one() {
    let (mut game, ids) = play_kotori(&[MUS_COST_4_A, MUS_COST_4_B]);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "two eligible μ's members → the retrieval asks which one: {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "both eligible members are candidates"
    );
    assert_eq!(game.pending_choice_count(), 1, "1枚 — exactly one");

    game.select_indices(&[1]);
    game.drain_auto_ability_choices();

    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the chosen member reached the hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "the other candidate did not"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "the unchosen candidate stays behind"
    );
}

#[test]
fn non_mus_members_and_live_cards_are_filtered_out() {
    let (game, ids) = play_kotori(&[NON_MUS, MUS_LIVE, MUS_COST_4_A]);

    assert!(
        game.state.player1.hand.cards.contains(&ids[2]),
        "the only eligible card is taken without a prompt"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "an Aqours member fails the 『μ's』 filter"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "a live card fails the member-card filter"
    );
}

#[test]
fn an_empty_waitroom_is_harmless() {
    let (game, _ids) = play_kotori(&[]);

    assert!(
        !game.has_pending_choice(),
        "nothing to recover → no prompt: {}",
        game.pending_choice_summary()
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "no card was invented by the retrieval"
    );
}
