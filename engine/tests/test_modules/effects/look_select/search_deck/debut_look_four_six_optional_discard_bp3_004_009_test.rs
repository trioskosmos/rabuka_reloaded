//! Real-debut coverage for the two S-bp3 「手札を1枚控え室に置いてもよい：
//! デッキの上からN枚見る」 abilities:
//!  - `PL!S-bp3-004` 黒澤ダイヤ — look 4, take 1 member
//!  - `PL!S-bp3-009` 黒澤ルビィ — look 6, take 1 『Aqours』 member
//!
//! Both cards appeared in the corpus only as yell fixtures, so the debut cost
//! and the look/select/sweep arm were never dispatched in a real phase walk.
//! Every test here plays the member from hand with `play_to_stage` and pays the
//! optional discard (two spare hand cards force the prompt rather than an
//! auto-resolve).
//!
//! @covers PL!S-bp3-004 trigger = 登場
//! @covers PL!S-bp3-009 trigger = 登場
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const DIYA: &str = "PL!S-bp3-004-R";
const RUBY: &str = "PL!S-bp3-009-R";
const SPARE_A: &str = "PL!-sd1-011-SD";
const SPARE_B: &str = "PL!-sd1-013-SD";
const AQOURS_MEMBER: &str = "PL!S-bp3-002-R"; // 桜内梨子
const NON_AQOURS_MEMBER: &str = "PL!N-bp1-004-R"; // 朝香果林
const LIVE_CARD: &str = "PL!-sd1-019-SD"; // not a member card

/// Play `holder` from hand with `top` on the deck (first entry is the top card)
/// and two spares in hand so the optional discard-1 cost must prompt. Returns
/// the game and the exact ids inserted on top, plus the two spare ids.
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
    game.give_energy(10);

    let filler = game.id("PL!-sd1-010-SD");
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

/// Pay the optional 「手札を1枚控え室に置いてもよい」 cost. With two spares in
/// hand this must be a `SelectCard` prompt, not an auto-resolve.
fn pay_discard_cost(game: &mut TestGame) {
    let kind = game.pending_choice_type().unwrap_or_default();
    assert_eq!(
        kind, "SelectCard",
        "optional discard-1 cost must prompt with two spare hand cards: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]);
}

/// Resolve the look's named-select prompt by taking the offered card.
fn take_look(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        match kind.as_str() {
            "SelectCard" | "SelectAutoAbility" => game.select_indices(&[0]),
            _ => panic!(
                "unexpected prompt {kind}: {}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(guard < 20, "the debut look must fully resolve");
}

#[test]
fn diya_debut_pays_discard_takes_one_member_and_sweeps_the_rest() {
    let (mut game, seeds, spares) =
        debut_with_cost(DIYA, &[AQOURS_MEMBER, LIVE_CARD, LIVE_CARD, LIVE_CARD]);
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&seeds[0]),
        "one member among the four looked cards reaches hand"
    );
    assert!(
        spares
            .iter()
            .any(|s| game.state.player1.waitroom.cards.contains(s)),
        "the optional hand-discard cost really moved a spare to the waitroom"
    );
    for &card in &seeds[1..] {
        assert!(
            game.state.player1.waitroom.cards.contains(&card),
            "every unchosen looked card is swept to the waitroom"
        );
    }
}

#[test]
fn diya_debut_with_no_member_looks_four_and_takes_nothing() {
    let (mut game, seeds, _) = debut_with_cost(DIYA, &[LIVE_CARD, LIVE_CARD, LIVE_CARD, LIVE_CARD]);
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(
        seeds
            .iter()
            .all(|s| !game.state.player1.hand.cards.contains(s)),
        "no member card among the looked four → nothing reaches hand"
    );
    assert!(
        seeds
            .iter()
            .all(|s| game.state.player1.waitroom.cards.contains(s)),
        "「残りを控え室に置く」 sweeps all four looked cards"
    );
}

#[test]
fn ruby_debut_pays_discard_takes_aqours_member_and_sweeps_the_rest() {
    let (mut game, seeds, spares) = debut_with_cost(
        RUBY,
        &[
            NON_AQOURS_MEMBER,
            AQOURS_MEMBER,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
        ],
    );
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&seeds[1]),
        "the Aqours member in the looked six is the one taken to hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&seeds[0]),
        "a non-Aqours member is filtered out even when it is looked at"
    );
    assert!(
        spares
            .iter()
            .any(|s| game.state.player1.waitroom.cards.contains(s)),
        "the optional hand-discard cost really moved a spare to the waitroom"
    );
    for (i, &card) in seeds.iter().enumerate() {
        if i == 1 {
            continue; // the Aqours member that was taken to hand
        }
        assert!(
            game.state.player1.waitroom.cards.contains(&card),
            "every unchosen looked card is swept to the waitroom"
        );
    }
}

#[test]
fn ruby_debut_with_no_aqours_member_takes_nothing() {
    let (mut game, seeds, _) = debut_with_cost(
        RUBY,
        &[
            NON_AQOURS_MEMBER,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
        ],
    );
    pay_discard_cost(&mut game);
    take_look(&mut game);

    assert!(
        seeds
            .iter()
            .all(|s| !game.state.player1.hand.cards.contains(s)),
        "no Aqours member among the looked six → nothing reaches hand"
    );
    assert!(
        seeds
            .iter()
            .all(|s| game.state.player1.waitroom.cards.contains(s)),
        "all six looked cards go to the waitroom"
    );
}

/// Drain remaining prompts while failing loudly if a look selection is offered
/// when the look window contains no eligible member.
fn drain_without_look_offer(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        let kind = game.pending_choice_type().unwrap_or_default();
        assert_ne!(
            kind, "SelectCard",
            "no eligible member in the look window → no selection may be offered: {}",
            game.pending_choice_summary()
        );
        game.select_indices(&[]);
    }
    assert!(guard < 20, "the debut must fully resolve");
}

/// Boundary: the look is exactly four cards. An eligible member fifth from the
/// top must stay in the deck.
#[test]
fn diya_debut_look_window_stops_at_four() {
    let (mut game, seeds, _) =
        debut_with_cost(DIYA, &[LIVE_CARD, LIVE_CARD, LIVE_CARD, LIVE_CARD, AQOURS_MEMBER]);
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[4]),
        "the fifth card is outside the look-4 window and stays in the deck"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&seeds[4]),
        "an eligible member beyond the window must not reach hand"
    );
    for &card in &seeds[..4] {
        assert!(
            game.state.player1.waitroom.cards.contains(&card),
            "the four cards inside the window are swept"
        );
    }
}

/// Boundary: the look is exactly six cards; an Aqours member seventh from the
/// top is out of range.
#[test]
fn ruby_debut_look_window_stops_at_six() {
    let (mut game, seeds, _) = debut_with_cost(
        RUBY,
        &[
            NON_AQOURS_MEMBER,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            LIVE_CARD,
            AQOURS_MEMBER,
        ],
    );
    pay_discard_cost(&mut game);
    drain_without_look_offer(&mut game);

    assert!(
        game.state.player1.main_deck.cards.contains(&seeds[6]),
        "the seventh card is outside the look-6 window and stays in the deck"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&seeds[6]),
        "an Aqours member beyond the window must not reach hand"
    );
}
