//! 小泉花陽 `PL!-pb1-017-R` 登場 (idx 337):
//! 「このメンバーをウェイトにしてもよい：カードを1枚引く。その後、このメンバーが
//! 『Printemps』のメンバーからバトンタッチして登場していないかぎり、手札を1枚控え室に置く。」
//!
//! Driven by REAL debuts (`play_to_stage`, cycle 76): without a baton
//! touch the accepted self-wait draws 1 then discards 1 (net zero); after
//! a Printemps baton touch the conditional discard is skipped (net +1).
//! The self-wait offer is answered by generated pay/skip action —
//! numeric `select_option` mapping for this gate is skip-first.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD"; // Printemps-unit member (also the draw stock)
const HANAYO: &str = "PL!-pb1-017-R"; // cost 7, Printemps

fn is_waited(game: &TestGame, cid: i16) -> bool {
    game.state.mods.get_orientation_modifier(cid) == Some("wait")
}

fn answer_self_wait(game: &mut TestGame, pay_index: usize) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "optional self-wait offer must prompt"
    );
    let acts = game.generated_actions();
    assert!(pay_index < acts.len(), "generated actions for offer: {}", acts.len());
    game.select_generated(pay_index);
}

#[test]
fn hanayo_pb1_017_debut_without_baton_touch_waits_self_draws_then_discards() {
    let mut game = TestGame::new(load_real_database());
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    fill_decks_default(&mut game);
    game.give_energy(20);
    game.add_to_hand(hanayo);
    let spare = game.new_id(FILLER);
    game.add_to_hand(spare);
    let deck_card = game.new_id(FILLER);
    put_on_deck_top(&mut game, 0, deck_card);

    game.play_to_stage(hanayo, MemberArea::Center);
    answer_self_wait(&mut game, 0); // generated pay action first

    assert!(is_waited(&game, hanayo), "accepted cost waits her");
    // Draw +1 then mandatory discard −1 → net zero. Resolve the discard
    // pick explicitly (first offered hand card).
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "conditional discard prompt must follow the draw"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "draw 1 then discard 1 without baton touch → hand back to 1"
    );
}

#[test]
fn hanayo_pb1_017_debut_after_baton_touch_draws_without_discard() {
    let mut game = TestGame::new(load_real_database());
    let hanayo = game.id(HANAYO);
    game.assert_card_identity(hanayo, HANAYO);
    fill_decks_default(&mut game);
    game.give_energy(20);
    game.add_to_hand(hanayo);
    let spare = game.new_id(FILLER);
    game.add_to_hand(spare);
    let deck_card = game.new_id(FILLER);
    put_on_deck_top(&mut game, 0, deck_card);

    // Real Printemps baton touch: a Printemps member occupies Center and
    // Hanayo replaces her. (FILLER sd1-010 is Printemps-unit.)
    let origin = game.new_id(FILLER);
    game.add_to_stage(MemberArea::Center, origin);
    game.play_to_stage_baton(hanayo, MemberArea::Center);
    answer_self_wait(&mut game, 0);

    assert!(is_waited(&game, hanayo), "accepted cost waits her");
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "Printemps baton touch → conditional discard skipped → net +1 card"
    );
}
