//! 登場「カードを2枚引き、手札を2枚控え室に置く」(idx 19) — 5-print family.
//!
//! PL!N-PR-005-PR (桜坂しずく), PL!N-PR-007-PR (宮下愛), PL!N-PR-011-PR (天王寺璃奈),
//! PL!N-bp3-024-N (鐘嵐珠), PL!S-bp2-010-N (高海千歌).
//!
//! Driven through the REAL debut (`play_to_stage`, no synthetic trigger). Pins:
//!
//! 1. The draw takes the deck TOP — the two known cards seeded there land in
//!    hand, deck shrinks by exactly 2.
//! 2. The discard is a mandatory hand SelectCard (`allow_skip == false`,
//!    `count == 2`).
//! 3. The discard pool is the POST-DRAW hand: the just-drawn cards are legal
//!    discard fodder (「手札を2枚控え室に置く」 reads the hand after the draw).
//! 4. Print parity: 千歌 (S-bp2-010-N) behaves identically.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SHIZUKU: &str = "PL!N-PR-005-PR"; // cost 13
const CHIKA: &str = "PL!S-bp2-010-N"; // cost 13, same 登場
const KNOWN_A: &str = "PL!-sd1-019-SD";
const KNOWN_B: &str = "PL!-bp4-024-L";
const FILLER: &str = "PL!-sd1-010-SD";

/// Seed hand (member + 2 fodder), pin 2 known cards on deck top, and perform
/// the REAL debut. The caller answers the discard prompt.
fn debut_with(game: &mut TestGame, member: &str, known: [i16; 2]) -> (i16, i16, i16) {
    let card = game.id(member);
    game.assert_card_identity(card, member);
    let fodder_a = game.id(FILLER);
    let fodder_b = game.id(FILLER);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    for &cid in known.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }
    game.add_to_hand(card);
    game.add_to_hand(fodder_a);
    game.add_to_hand(fodder_b);
    game.give_energy(20);
    game.play_to_stage(card, MemberArea::Center);
    (card, fodder_a, fodder_b)
}

fn assert_mandatory_discard_prompt(game: &mut TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "hand", "the discard must come from the hand");
            assert_eq!(*count, 2, "the printed clause discards exactly 2");
            assert!(!allow_skip, "the discard is mandatory (no もよい)");
        }
        _other => panic!(
            "expected SelectCard for the hand discard, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn shizuku_debut_draws_two_then_discards_two_preexisting_fodder() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let known_a = game.id(KNOWN_A);
    let known_b = game.id(KNOWN_B);

    let (_, fodder_a, fodder_b) = debut_with(&mut game, SHIZUKU, [known_a, known_b]);
    assert_mandatory_discard_prompt(&mut game);

    let hand_at_prompt = game.state.player1.hand.cards.len();
    // Discard the two PRE-EXISTING fodder cards (hand order: [fodder_a, fodder_b,
    // known_a, known_b] — draw appends).
    game.select_indices(&[0, 1]);

    let hand = &game.state.player1.hand.cards;
    assert!(
        hand.contains(&known_a) && hand.contains(&known_b),
        "the two deck-top cards must be drawn to hand"
    );
    assert_eq!(
        hand.len(),
        hand_at_prompt - 2,
        "hand at the prompt is post-draw (member already on stage); discarding \
         2 leaves the drawn pair"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        30,
        "32 seeded (30 fillers + 2 known on top) minus the 2 drawn = 30; the \
         discard itself moves nothing out of the deck"
    );
    let wr = &game.state.player1.waitroom.cards;
    assert!(
        wr.contains(&fodder_a) && wr.contains(&fodder_b),
        "both selected fodder cards must reach the waitroom"
    );
    assert!(
        !wr.contains(&known_a) && !wr.contains(&known_b),
        "the drawn cards stayed in hand"
    );
}

#[test]
fn debut_discard_pool_includes_the_just_drawn_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let known_a = game.id(KNOWN_A);
    let known_b = game.id(KNOWN_B);

    let (_, fodder_a, _fodder_b) = debut_with(&mut game, SHIZUKU, [known_a, known_b]);
    assert_mandatory_discard_prompt(&mut game);

    // Discard the two DRAWN cards instead (indices 2 and 3).
    game.select_indices(&[2, 3]);

    let hand = &game.state.player1.hand.cards;
    assert!(
        hand.contains(&fodder_a),
        "the pre-existing fodder was not selected and stays in hand"
    );
    let wr = &game.state.player1.waitroom.cards;
    assert!(
        wr.contains(&known_a) && wr.contains(&known_b),
        "the just-drawn cards are legal discard fodder and reach the waitroom"
    );
    assert_eq!(
        hand.len(),
        2,
        "hand: 2 fodder + 1 debuting member, net of +2/-2"
    );
}

#[test]
fn chika_print_debut_draws_two_then_discards_two() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let known_a = game.id(KNOWN_A);
    let known_b = game.id(KNOWN_B);

    let (_, fodder_a, fodder_b) = debut_with(&mut game, CHIKA, [known_a, known_b]);
    assert_mandatory_discard_prompt(&mut game);

    game.select_indices(&[0, 1]);

    let hand = &game.state.player1.hand.cards;
    assert!(
        hand.contains(&known_a) && hand.contains(&known_b),
        "print parity: 千歌's 登場 draws the same 2 deck-top cards"
    );
    let wr = &game.state.player1.waitroom.cards;
    assert!(
        wr.contains(&fodder_a) && wr.contains(&fodder_b),
        "print parity: the same mandatory 2-card discard"
    );
}
