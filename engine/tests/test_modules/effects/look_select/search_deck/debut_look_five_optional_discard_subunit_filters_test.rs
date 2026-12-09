//! Real-debut coverage for three 「手札を1枚控え室に置いてもよい：デッキの上から
//! 5枚見る」 abilities whose filters differ:
//!  - `PL!HS-pb1-018-N` — take one 『DOLLCHESTRA』 card
//!  - `PL!N-bp7-018-N`  — take one 虹ヶ咲 member WITHOUT a blade heart
//!  - `PL!SP-pb1-017-N` — take one 『5yncri5e!』 card
//!
//! The pre-existing file fires each debut with synthetic `fire_trigger`, so the
//! real 登場 path was undriven. Every test here plays the member from hand with
//! `play_to_stage` and forces the optional discard prompt with two spares.
//!
//! @covers PL!HS-pb1-018 trigger = 登場
//! @covers PL!N-bp7-018 trigger = 登場
//! @covers PL!SP-pb1-017 trigger = 登場
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD"; // μ's — wrong group for all three
const SPARE_A: &str = "PL!-sd1-011-SD";
const SPARE_B: &str = "PL!-sd1-013-SD";

const SAYAKA: &str = "PL!HS-pb1-018-N";
const DOLLCHESTRA: &str = "PL!HS-bp2-008-R";
const KANATA: &str = "PL!N-bp7-018-N";
// Vanilla 虹ヶ咲 member: no printed ability, so using it as look-window fodder
// cannot be mistaken for evidence that its own 登場 trigger was driven.
const NO_BLADE_NIJI: &str = "PL!N-bp3-016-N"; // 朝香果林, no blade heart
const BLADE_NIJI: &str = "PL!N-bp7-016-N"; // 朝香果林, 虹ヶ咲, HAS blade heart
const KINAKO: &str = "PL!SP-pb1-017-N";
const FIVE_SYN: &str = "PL!SP-PR-005-PR";

/// Play `holder` from hand with `top` on the deck and two spares in hand so the
/// optional discard-1 cost must prompt. Returns the game, top ids, spare ids.
fn debut_with_cost(holder: &str, top: &[&str]) -> (TestGame, Vec<i16>, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let holder_id = game.id(holder);
    game.assert_card_identity(holder_id, holder);
    let spares = vec![game.new_id(SPARE_A), game.new_id(SPARE_B)];

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(holder_id);
    for &s in &spares {
        game.state.player1.hand.cards.push(s);
    }
    game.give_energy(15);

    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let seeds: Vec<i16> = top.iter().map(|c| game.new_id(c)).collect();
    for &id in seeds.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, id);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.play_to_stage(holder_id, MemberArea::Center);
    (game, seeds, spares)
}

fn pay_discard_cost(game: &mut TestGame) {
    let kind = game.pending_choice_type().unwrap_or_default();
    assert_eq!(
        kind, "SelectCard",
        "optional discard-1 cost must prompt with two spare hand cards: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);
}

fn take_look(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        match kind.as_str() {
            "SelectCard" | "SelectAutoAbility" => game.select_indices(&[0]),
            _ => panic!("unexpected prompt {kind}: {}", game.pending_choice_summary()),
        }
    }
    assert!(guard < 20, "the debut look must fully resolve");
}

fn drain_without_look_offer(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        assert_ne!(
            kind, "SelectCard",
            "no eligible card in the look window → no selection may be offered: {}",
            game.pending_choice_summary()
        );
        game.select_indices(&[]);
    }
    assert!(guard < 20, "the debut must fully resolve");
}

fn assert_swept(game: &TestGame, seeds: &[i16], skip: Option<usize>) {
    for (i, &card) in seeds.iter().enumerate() {
        if Some(i) == skip {
            continue;
        }
        assert!(
            game.state.player1.waitroom.cards.contains(&card),
            "every unchosen looked card is swept to the waitroom (index {i})"
        );
    }
}

#[test]
fn sayaka_debut_takes_dollchestra_and_sweeps_the_rest() {
    let (mut game, seeds, spares) =
        debut_with_cost(SAYAKA, &[DOLLCHESTRA, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(game.state.player1.hand.cards.contains(&seeds[0]));
    assert!(spares.iter().any(|s| game.state.player1.waitroom.cards.contains(s)));
    assert_swept(&game, &seeds, Some(0));
}

#[test]
fn sayaka_debut_with_no_dollchestra_takes_nothing() {
    let (mut game, seeds, _) = debut_with_cost(SAYAKA, &[FILLER, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(seeds.iter().all(|s| !game.state.player1.hand.cards.contains(s)));
    assert_swept(&game, &seeds, None);
}

#[test]
fn sayaka_debut_look_window_stops_at_five() {
    let (mut game, seeds, _) = debut_with_cost(
        SAYAKA,
        &[FILLER, FILLER, FILLER, FILLER, FILLER, DOLLCHESTRA],
    );
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[5]),
        "a 『DOLLCHESTRA』 card sixth from the top is outside the look-5 window"
    );
    assert!(!game.state.player1.hand.cards.contains(&seeds[5]));
}

#[test]
fn kanata_debut_takes_blade_less_niji_member() {
    let (mut game, seeds, spares) =
        debut_with_cost(KANATA, &[NO_BLADE_NIJI, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&seeds[0]),
        "虹ヶ咲 member with no blade heart is the eligible take"
    );
    assert!(spares.iter().any(|s| game.state.player1.waitroom.cards.contains(s)));
    assert_swept(&game, &seeds, Some(0));
}

#[test]
fn kanata_debut_rejects_niji_member_with_blade_heart() {
    let (mut game, seeds, _) =
        debut_with_cost(KANATA, &[BLADE_NIJI, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        !game.state.player1.hand.cards.contains(&seeds[0]),
        "the negation on has_blade_heart must exclude this 虹ヶ咲 member"
    );
    assert_swept(&game, &seeds, None);
}

#[test]
fn kanata_debut_look_window_stops_at_five() {
    let (mut game, seeds, _) = debut_with_cost(
        KANATA,
        &[FILLER, FILLER, FILLER, FILLER, FILLER, NO_BLADE_NIJI],
    );
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[5]),
        "an eligible member sixth from the top is outside the look-5 window"
    );
    assert!(!game.state.player1.hand.cards.contains(&seeds[5]));
}

#[test]
fn kinako_debut_takes_five_syncri5e_card() {
    let (mut game, seeds, spares) =
        debut_with_cost(KINAKO, &[FIVE_SYN, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(game.state.player1.hand.cards.contains(&seeds[0]));
    assert!(spares.iter().any(|s| game.state.player1.waitroom.cards.contains(s)));
    assert_swept(&game, &seeds, Some(0));
}

#[test]
fn kinako_debut_with_no_five_syncri5e_card_takes_nothing() {
    let (mut game, seeds, _) = debut_with_cost(KINAKO, &[FILLER, FILLER, FILLER, FILLER, FILLER]);
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(seeds.iter().all(|s| !game.state.player1.hand.cards.contains(s)));
    assert_swept(&game, &seeds, None);
}

#[test]
fn kinako_debut_look_window_stops_at_five() {
    let (mut game, seeds, _) = debut_with_cost(
        KINAKO,
        &[FILLER, FILLER, FILLER, FILLER, FILLER, FIVE_SYN],
    );
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[5]),
        "a 『5yncri5e!』 card sixth from the top is outside the look-5 window"
    );
    assert!(!game.state.player1.hand.cards.contains(&seeds[5]));
}
