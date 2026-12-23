//! `PL!N-bp4-007-P` 優木せつ菜 ab#0 (登場):
//!
//!   自分と相手はそれぞれ、自身の控え室からライブカードを1枚手札に加える。
//!
//! Pinned here: BOTH players recover, each from their OWN waitroom, and the
//! recovery is filtered to live cards (a member ahead of the lives must not be
//! offered). P2's single candidate auto-resolves, so only P1's pick prompts.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const SETSUNA: &str = "PL!N-bp4-007-P";
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn setsuna_debut_recovers_one_live_for_each_player_from_own_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let setsuna = game.id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.add_to_hand(setsuna);

    // P1: a member sits ahead of two lives, so the pick must offer ONLY the lives.
    let p1_member = game.new_id(FILLER);
    let p1_live_a = game.new_id("PL!-sd1-019-SD");
    let p1_live_b = game.new_id("PL!-sd1-020-SD");
    game.state.player1.waitroom.cards.push(p1_member);
    game.state.player1.waitroom.cards.push(p1_live_a);
    game.state.player1.waitroom.cards.push(p1_live_b);

    // P2: exactly one live -> auto-resolved; the member must stay.
    let p2_member = game.new_id(FILLER);
    let p2_live = game.new_id("PL!-sd1-021-SD");
    game.state.player2.waitroom.cards.push(p2_member);
    game.state.player2.waitroom.cards.push(p2_live);

    game.play_to_stage(setsuna, MemberArea::Center);

    // P1's own pick: two live candidates, the member is filtered out.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "P1 picks from their waitroom: {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "the live-card filter offers exactly the two lives, not the member"
    );
    game.select_indices(&[0]); // filtered index 0 = p1_live_a

    assert!(
        !game.has_pending_choice(),
        "P2's single live resolves without a prompt, got {}",
        game.pending_choice_summary()
    );

    assert!(
        game.state.player1.hand.cards.contains(&p1_live_a),
        "P1 recovered the chosen live"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&p1_live_b),
        "only one P1 live is recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&p1_member),
        "a member is not a live card and must stay"
    );
    assert!(
        game.state.player2.hand.cards.contains(&p2_live),
        "P2 recovers from their OWN waitroom"
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&p2_member),
        "P2's member stays too"
    );
}
