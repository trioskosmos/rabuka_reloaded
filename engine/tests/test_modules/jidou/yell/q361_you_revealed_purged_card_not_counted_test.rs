//! Q361 — 渡辺曜 `PL!S-pb2-005-R` ab#1 (ライブ成功時): if the cards
//! revealed by your yell total 10 or more, draw 1 card. Official ruling:
//! a revealed card that an effect has since placed into the waitroom no
//! longer counts — only cards STILL revealed by the yell are the pool.
//!
//! The engine mechanism under test is the same one real effect moves use:
//! `atomic_take_for_transfer` purges the card's revealed snapshot entry
//! (`purge_revealed_snapshot`) when it physically takes the card. The
//! fixture below drives exactly that primitive, then fires the
//! ライブ成功時. Idiom copied from `you_pb2_005_revealed_ten_draw_test.rs`.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-005-PP";
const FILLER: &str = "PL!-sd1-013-SD";

/// Stage You and seed `n` tracked revealed cards. Returns (you, revealed ids).
fn setup_revealed(game: &mut TestGame, n: usize) -> (i16, Vec<i16>) {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    let mut ids = Vec::new();
    for _ in 0..n {
        let cid = game.new_id(FILLER);
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
        ids.push(cid);
    }
    (you, ids)
}

/// Move one revealed card to the waitroom the way an effect does:
/// physical arrival in the waitroom plus the snapshot purge
/// `atomic_take_for_transfer` performs on every successful take.
fn move_revealed_to_waitroom(game: &mut TestGame, cid: i16) {
    game.state.purge_revealed_snapshot(cid);
    game.state.player1.waitroom.cards.push(cid);
}

/// Q361 — 10 revealed, one placed to the waitroom by an effect: the
/// still-revealed pool is 9, below the gate, so no draw.
#[test]
fn q361_purged_revealed_card_no_longer_counts() {
    let mut game = TestGame::new(load_real_database());
    let (you, ids) = setup_revealed(&mut game, 10);
    let victim = ids[0];
    move_revealed_to_waitroom(&mut game, victim);

    assert_eq!(
        game.state.revealed_cards.len(),
        9,
        "premise: the purge removed the placed card from the revealed pool"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&victim),
        "premise: the placed card sits in the waitroom"
    );
    let deck_len_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "Q361: 9 still-revealed cards < 10 — no draw"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before,
        "Q361: deck unchanged (no draw happened)"
    );
}

/// Q361 boundary — 11 revealed, one purged: 10 remain, the gate still
/// draws exactly 1.
#[test]
fn q361_eleven_minus_one_purged_still_draws() {
    let mut game = TestGame::new(load_real_database());
    let (you, ids) = setup_revealed(&mut game, 11);
    move_revealed_to_waitroom(&mut game, ids[0]);
    assert_eq!(
        game.state.revealed_cards.len(),
        10,
        "premise: ten still-revealed cards remain"
    );
    let top_before = game.state.player1.main_deck.cards[0];

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q361: 10 still-revealed cards meet the gate — draw 1"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top_before),
        "Q361: the drawn card is the deck top"
    );
}

/// Q361 locality — purging a card that was never revealed changes
/// nothing: the full pool of 10 still counts and draws.
#[test]
fn q361_purging_an_unrevealed_card_changes_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (you, _ids) = setup_revealed(&mut game, 10);
    // A different card number: pooled instance ids are per-card-number,
    // so this id cannot alias any seeded revealed entry.
    let outsider = game.new_id("PL!-sd1-010-SD");
    game.state.purge_revealed_snapshot(outsider);
    assert_eq!(
        game.state.revealed_cards.len(),
        10,
        "premise: purging a card outside the pool is a no-op"
    );

    fire_trigger(&mut game, you, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q361: all 10 revealed cards still count — draw 1"
    );
}
