use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

/// PL!SP-bp7-012-N 澁谷かのん 登場:
/// 自分の控え室から、『CatChu!』と『KALEIDOSCORE』と『5yncri5e!』のカードをそれぞれ1枚ずつ選び、
/// それらを好きな順番でデッキの下に置いてもよい。そうしたとき、カードを1枚引く。
///
/// Nuance: optional, each group exactly 1, any_order under deck, conditional draw,
/// and decline (0 selection).
///
/// ## Why the whole file answers 「そうしたとき」 explicitly
///
/// The ability is a `conditional_on_optional` node: the FIRST prompt is the
/// 「そうしたとき」 confirmation, `SelectTarget { target: "conditional_optional",
/// options: ["Skip", "Pay"] }`. Answering `select_option(0)` is **Skip** — the
/// optional action never runs, nothing is placed and nothing is drawn.
///
/// This file used to drive the ability by answering `select_option(0)` in a
/// `while has_pending_choice()` loop and then assert that the cards were still
/// in the waitroom and the deck was unchanged, under a comment calling that an
/// engine defect. The engine was never broken: the test declined the ability and
/// then asserted the consequences of declining. Every assertion below is about
/// a branch that was actually taken.
///
/// Returns (kanon, cat, kale, five) — the four INSTANCES it staged.
///
/// The ids come from a pool: every `game.id(card_no)` call returns a DIFFERENT
/// instance, so an assertion that calls `game.id("PL!SP-bp1-004-PR")` again is
/// asking about a card that was never placed anywhere. That is exactly what the
/// old tail of this test did — `let cat = game.id(...)` in the assert — so
/// `!waitroom.contains(&cat)` was true because `cat` did not exist yet, and the
/// placement was never checked at all.
fn setup_kanon(game: &mut TestGame) -> (i16, i16, i16, i16) {
    let kanon = game.id("PL!SP-bp7-012-N");
    let filler = game.id("PL!-sd1-010-SD");
    // Put kanon in hand to debut
    game.state.player1.hand.cards.push(kanon);
    // Fill discard with one of each group (unit field)
    let cat = game.id("PL!SP-bp1-004-PR"); // CatChu! unit
    let kale = game.id("PL!SP-bp1-013-PR"); // KALEIDOSCORE unit
    let five = game.id("PL!SP-pb1-014-PR"); // 5yncri5e! unit
    game.state.player1.waitroom.cards.push(cat);
    game.state.player1.waitroom.cards.push(kale);
    game.state.player1.waitroom.cards.push(five);
    game.state.player1.waitroom.cards.push(filler);
    // A deck. The ability's payoff is 「そうしたとき、カードを1枚引く」, and the
    // fixture used to leave the deck EMPTY — so the draw silently fizzled and
    // `hand >= hand_before - 1` accepted its absence. The test named
    // `..._and_draws` was never observing a draw.
    fill_decks(game, filler);
    game.give_energy(5);
    (kanon, cat, kale, five)
}

/// Answer the 「そうしたとき」 confirmation. Option 0 is Skip, option 1 is Pay.
///
/// Asserted rather than assumed: the whole point of this file is that the two
/// answers lead to opposite outcomes, so the test must fail loudly if the
/// prompt's option order ever changes.
fn answer_conditional_optional(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, options, .. } => {
            assert_eq!(
                target, "conditional_optional",
                "kanon must ask 「そうしたとき」 before doing anything"
            );
            assert_eq!(
                options.as_deref(),
                Some(&["Skip".to_string(), "Pay".to_string()][..]),
                "the Skip/Pay order is what the index below means"
            );
        }
        other => panic!(
            "expected the 「そうしたとき」 confirmation, got {:?}",
            other
        ),
    }
    game.select_option(if pay { 1 } else { 0 });
    game.drain_auto_ability_choices();
}

/// Drive the three per-group selections, one card each.
///
/// The parser emits the 「それぞれ1枚ずつ」 as three separate `move_cards`
/// nodes, so the engine raises three `SelectCard` prompts, each pre-filtered to
/// its own group. Returns the UNIT of the card that actually left the waitroom at
/// each step — the behavioural record of what was taken, not what the prompt
/// claimed. The prompt's `group` label is empty for this card (the scoping lives
/// in `filtered_indices`), so the label would prove nothing anyway.
fn place_one_per_group(game: &mut TestGame) -> Vec<String> {
    let mut units = Vec::new();
    while let Some(choice) = game.state.get_pending_choice() {
        match choice {
            Choice::SelectCard {
                zone,
                count,
                filtered_indices,
                ..
            } => {
                assert_eq!(zone, "discard", "the cards come from 控え室");
                assert_eq!(*count, 1, "one card per group");
                let filtered = filtered_indices.as_ref().unwrap_or_else(|| {
                    panic!(
                        "prompt {} carries no filtered_indices — the 『それぞれ1枚ずつ』 \
                         scoping is not applied to the offered set",
                        units.len()
                    )
                });
                assert_eq!(
                    filtered.len(),
                    1,
                    "each group has exactly one candidate in the fixture, prompt {} \
                     offered {:?}",
                    units.len(),
                    filtered
                );
                assert!(
                    units.len() < 3,
                    "expected exactly three per-group prompts, got {:?}",
                    units
                );
                let before: Vec<i16> = game.state.player1.waitroom.cards.to_vec();
                game.select_indices(&[0]);
                game.drain_auto_ability_choices();
                let after = &game.state.player1.waitroom.cards;
                let moved: Vec<i16> = before
                    .iter()
                    .copied()
                    .filter(|c| !after.contains(c))
                    .collect();
                assert_eq!(
                    moved.len(),
                    1,
                    "prompt {} must take exactly one card out of the 控え室, took {:?}",
                    units.len(),
                    moved
                );
                units.push(
                    game.db
                        .get_card(moved[0])
                        .and_then(|c| c.unit.as_deref().map(|u| u.to_string()))
                        .unwrap_or_default(),
                );
            }
            other => panic!(
                "unexpected prompt while placing one per group: {:?} (units so far {:?})",
                other, units
            ),
        }
    }
    units
}

#[test]
fn kanon_pay_places_one_per_group_under_the_deck_and_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (kanon, cat, kale, five) = setup_kanon(&mut game);
    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(kanon, rabuka_engine::zones::MemberArea::Center);
    game.drain_auto_ability_choices();

    assert!(
        game.has_pending_choice(),
        "登場 must offer 「そうしたとき」 for the waitroom cards"
    );
    answer_conditional_optional(&mut game, true);

    let groups = place_one_per_group(&mut game);
    assert_eq!(
        groups,
        vec![
            "CatChu!".to_string(),
            "KALEIDOSCORE".to_string(),
            "5yncri5e!".to_string()
        ],
        "one prompt per printed group, in printed order"
    );
    // The placement: the three instances setup_kanon staged are gone from the
    // waitroom and sit at the BOTTOM of the deck. Checked by identity — the ids
    // are the ones that were actually staged, not fresh ones from the pool.
    let waitroom = &game.state.player1.waitroom.cards;
    for (card, name) in [(cat, "CatChu!"), (kale, "KALEIDOSCORE"), (five, "5yncri5e!")] {
        assert!(
            !waitroom.contains(&card),
            "{} is still in the waitroom after 「デッキの下に置く」: {:?}",
            name,
            waitroom
        );
    }

    let deck = &game.state.player1.main_deck.cards;
    let bottom_three: Vec<i16> = deck[deck.len() - 3..].to_vec();
    assert_eq!(
        bottom_three,
        vec![cat, kale, five],
        "「好きな順番でデッキの下に置く」 puts them at the bottom, in selection order; \
         deck was {:?}",
        deck
    );

    // The draw. Deck size: +3 from the placement, -1 from the draw.
    assert_eq!(
        deck.len(),
        deck_before + 2,
        "three cards went under the deck and one was drawn from the top"
    );
    // Hand: -1 from the debut, +1 from the draw.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "the debut consumed Kanon and 「カードを1枚引く」 gave one back"
    );
    assert!(!game.has_pending_choice(), "the ability must fully resolve");
}

#[test]
fn kanon_decline_places_nothing_and_draws_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (kanon, cat, kale, five) = setup_kanon(&mut game);
    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.clone();

    game.play_to_stage(kanon, rabuka_engine::zones::MemberArea::Center);
    game.drain_auto_ability_choices();
    assert!(game.has_pending_choice());
    answer_conditional_optional(&mut game, false);

    assert!(
        !game.has_pending_choice(),
        "declining 「そうしたとき」 must end the ability, not raise the \
         per-group prompts: {:?}",
        game.get_pending_choice()
    );
    assert_eq!(
        game.state.player1.waitroom.cards, waitroom_before,
        "declining places nothing"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "declining puts nothing under the deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "declining draws nothing — the debut took Kanon and that is all"
    );
    for (card, name) in [(cat, "CatChu!"), (kale, "KALEIDOSCORE"), (five, "5yncri5e!")] {
        assert!(
            game.state.player1.waitroom.cards.contains(&card),
            "{} must still be in the waitroom after a decline",
            name
        );
    }
}

/// 「それぞれ1枚ずつ」 with only ONE of the three groups in the waitroom.
///
/// Two rules decide this, and they point in opposite directions:
///   * Q167 「実行可能な限り解決」 — you resolve as much as you legally can, so the
///     one available card IS placed on the deck bottom.
///   * Q118 all-or-nothing consequence — 「そうしたとき」 is met only when the
///     placement actually happened as printed, so a partial set draws NOTHING.
///
/// `kanon_missing_group_places_present_but_no_draw` in
/// `bp7_parser_gap_cards_test.rs` pins the two-of-three case. This is the
/// one-of-three edge: the same suppression with a single card placed, which is
/// where an implementation that draws on "at least one card moved" is most
/// likely to slip through.
///
/// The previous version of this test asserted that the ability was a no-op after
/// the prompt — while DECLINING it — so it pinned nothing at all.
#[test]
fn kanon_with_only_one_group_present_places_it_and_draws_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id("PL!SP-bp7-012-N");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(kanon);
    // Captured AFTER the push: the debut is what takes the card out, so the
    // baseline is the hand the ability starts from.
    let hand_before = game.state.player1.hand.cards.len();
    // Only CatChu! in the 控え室 — KALEIDOSCORE and 5yncri5e! are absent.
    let cat = game.id("PL!SP-bp1-004-PR");
    game.state.player1.waitroom.cards.push(cat);
    game.state.player1.waitroom.cards.push(filler);
    fill_decks(&mut game, filler);
    game.give_energy(5);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(kanon, rabuka_engine::zones::MemberArea::Center);
    game.drain_auto_ability_choices();

    assert!(
        game.has_pending_choice(),
        "one group is still present, so 「そうしたとき」 must be offered"
    );
    answer_conditional_optional(&mut game, true);
    // One prompt (or none, if a single candidate auto-resolves), then the
    // ability must be finished — no stray prompts.
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        !game.state.player1.waitroom.cards.contains(&cat),
        "Q167: the one present group's card IS placed; 控え室 {:?}",
        game.state.player1.waitroom.cards
    );
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(cat),
        "the placed card goes to the BOTTOM of the deck"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before + 1,
        "exactly one card was placed and none was drawn"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "Q118: an incomplete set does not satisfy 「そうしたとき」 — no draw"
    );
}
