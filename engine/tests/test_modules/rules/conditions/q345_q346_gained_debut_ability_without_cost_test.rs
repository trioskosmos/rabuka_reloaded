//! Q345 / Q346 — 百生吟子 `PL!HS-bp8-004-R＋` ab#1, the 「コストを支払わずに発動させる」
//! half of
//!
//! 「【起動】【ターン1回】手札を1枚控え室に置く：これにより控え室に置いたカードが
//!   コスト13以下の『蓮ノ空』のメンバーカードの場合、ライブ終了時まで、このメンバーは、
//!   そのカードが持つ【登場】能力1つを得る。その【登場】能力をコストを支払わずに
//!   発動させる。」
//!
//! The gained 登場 ability belongs to the member that gained it (Q345 calls her
//! 「このメンバー（【登場】能力を得ている吟子）」), and its COST is waived while the
//! rest of it resolves as printed. Both halves matter:
//!
//! * **Q345** (桂城 泉 `PL!HS-bp5-008-R`, cost = 「このメンバーをウェイトにし、手札を
//!   1枚控え室に置いてもよい」) → 「どちらも行わずに、以降の能力を記載の通り処理し
//!   ます」.  So: 吟子 stays active, no second hand discard, and the deck-top-5 look
//!   still resolves.
//! * **Q346** (百生吟子 `PL!HS-pb1-020-N`) → 「手札を控え室に置く処理はコストでは
//!   ありません」.  Its 「手札を2枚控え室に置いてもよい」 sits RIGHT of the colon, so
//!   the waiver does not touch it: with 2 or fewer live cards in the waitroom its
//!   own gate fails and nothing happens; with 3 or more the optional 2-card discard
//!   is still offered and, if taken, the tutor still resolves.
//!
//! Q343 (大沢瑠璃乃) is the mirror image and lives in
//! `q341_q343_cost_is_before_the_colon_test`: there the waived cost gates a
//! 「これにより置いた枚数分」 consequence, so waiving it means drawing nothing.

use crate::helpers::*;

/// 百生吟子 `PL!HS-bp8-004-R＋` — the 起動 that gains and fires a 登場 ability.
const NAGI: &str = "PL!HS-bp8-004-R＋";

/// 桂城 泉 `PL!HS-bp5-008-R` — 登場 with an optional wait-and-discard cost and a
/// deck-top-5 look. Q345's card.
const IZUMI: &str = "PL!HS-bp5-008-R";

/// 百生吟子 `PL!HS-pb1-020-N` — 登場 whose 「手札を2枚控え室に置いてもよい」 sits
/// after the colon. Q346's card.
const NAGI_PB: &str = "PL!HS-pb1-020-N";

/// 『蓮ノ空』 live card, for Q346's 「控え室にライブカードが3枚以上」 gate.
const HASUNOSORA_LIVE: &str = "PL!HS-bp1-020-L";

/// A 『スリーズブーケ』 member — what Q346's tutor is allowed to fetch.
const BOUQUET_MEMBER: &str = "PL!HS-pb1-001-R";

/// Deck size, so the look's five cards are unambiguous.
const DECK_SIZE: usize = 20;

/// What the harness observed while running the 起動.
struct Run {
    game: TestGame,
    nagi: i16,
    /// Prompt kinds offered, in order.
    prompts: Vec<&'static str>,
    /// Hand size before the 起動 (the cost consumes exactly one card).
    hand_before: usize,
    /// Deck size before the 起動.
    deck_before: usize,
}

/// Stage 吟子, put `cost_card` in hand, run the 起動 and answer every prompt by
/// declining what can be declined.
///
/// `lives` stocks the waitroom with that many 『蓮ノ空』 live cards (Q346's gate),
/// and `extra_hand` adds that many spare hand cards after the cost card — the
/// 起動's cost takes exactly one, so any extra card can only be spent by the
/// gained ability, which is what makes a wrongful payment visible.
fn run_kidou(cost_card: &str, lives: usize, extra_hand: usize) -> Run {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nagi = game.new_id(NAGI);
    game.state.player1.stage.stage = [-1, nagi, -1];

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..DECK_SIZE {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.state.player1.waitroom.cards.clear();
    for _ in 0..lives {
        let live = game.new_id(HASUNOSORA_LIVE);
        game.state.player1.waitroom.cards.push(live);
    }

    game.state.player1.hand.cards.clear();
    // Index 0 is the card the cost discards: `drain_choices` answers a mandatory
    // single-card prompt with option 0, and the prompt mirrors hand order.
    let target = game.new_id(cost_card);
    game.state.player1.hand.cards.push(target);
    for _ in 0..extra_hand {
        let spare = game.new_id(IZUMI);
        game.state.player1.hand.cards.push(spare);
    }

    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(nagi);
    let prompts = game.drain_choices();

    Run {
        game,
        nagi,
        prompts,
        hand_before,
        deck_before,
    }
}

/// Wait state of a stage member, read from the orientation modifier — the same
/// signal the engine's 「このメンバーをウェイトにし」 cost writes.
fn is_wait(game: &TestGame, card_id: i16) -> bool {
    game.state
        .mods
        .get_orientation_modifier(card_id)
        .is_some_and(|o| o == "wait")
}

// ─────────────────────────────────────────────────────────────
// Q345 — the gained 登場 ability's cost is waived, its effect still resolves
// ─────────────────────────────────────────────────────────────

/// Q345: 「「このメンバー（【登場】能力を得ている「PL!HS-bp8-004-R+ 百生吟子」）を
/// ウェイトにする」「手札を1枚控え室に置く」のどちらも行わずに、以降の能力を記載の
/// 通り処理します。」
///
/// The 「このメンバー」 in 泉's cost is 吟子 — she is the one who gained the
/// ability — so the self-wait would have hit HER. It must not happen.
#[test]
fn q345_the_cost_cards_self_wait_is_skipped() {
    let run = run_kidou(IZUMI, 0, 0);

    assert!(
        !is_wait(&run.game, run.nagi),
        "Q345: 桂城 泉's 「このメンバーをウェイトにし」 cost must not be paid, so the \
         member that gained the ability (吟子) stays active — Q345 names her \
         explicitly as the one that would have been waited"
    );
}

/// Q345, second half of the same sentence: 「手札を1枚控え室に置く」 is also cost,
/// so nothing is discarded for it. The 起動's own cost takes the only card, so a
/// wrongful payment would have had nothing to take — `extra_hand: 2` gives it
/// something, and the hand must come out of the run still holding both.
#[test]
fn q345_the_cost_cards_hand_discard_is_skipped() {
    let run = run_kidou(IZUMI, 0, 2);

    assert_eq!(
        run.hand_before, 3,
        "premise: three cards in hand, so the 起動's cost takes one and the \
         gained ability's discard would have two to choose from"
    );
    assert_eq!(
        run.game.state.player1.hand.cards.len(),
        2,
        "Q345: only the 起動's own cost may consume a hand card; the gained 登場 \
         ability's 「手札を1枚控え室に置く」 is cost and is skipped"
    );
}

/// Q345: 「以降の能力を記載の通り処理します」 — the rest of 泉's 登場 ability, the
/// deck-top-5 look, must still resolve. A waived cost that swallowed the effect
/// would leave the deck untouched.
#[test]
fn q345_the_deck_top_five_is_still_looked_at() {
    let run = run_kidou(IZUMI, 0, 0);

    assert_eq!(
        run.deck_before, DECK_SIZE,
        "premise: a full deck before the 起動"
    );
    assert_eq!(
        run.game.state.player1.main_deck.cards.len(),
        DECK_SIZE - 5,
        "Q345: 泉's 「自分のデッキの上からカードを5枚見る」 must resolve — five \
         cards leave the deck even though the cost was never paid"
    );
}

/// Q345: the looked-at cards, none of which qualify (the deck is filler), go to
/// the waitroom because the optional reveal is declined. One card is there for
/// the 起動's cost, so six is the count that proves BOTH halves ran.
#[test]
fn q345_the_waitroom_holds_the_cost_card_and_the_five_looked_cards() {
    let run = run_kidou(IZUMI, 0, 0);

    assert_eq!(
        run.game.state.player1.waitroom.cards.len(),
        1 + 5,
        "Q345: one card for the 起動's cost, five for the looked-at deck top; got \
         {:?}",
        run.game.state.player1.waitroom.cards
    );
}

/// Q345: the ability fires as a plain activation, not as a payment — so the run
/// offers exactly the look's own prompt and nothing that could be a cost
/// prompt. A paid cost would have added an optional-cost prompt in front of it.
#[test]
fn q345_no_cost_prompt_is_offered() {
    let run = run_kidou(IZUMI, 0, 0);

    assert_eq!(
        run.prompts,
        vec!["SelectCard"],
        "Q345: only the look's card selection may be prompted; a paid 泉 cost \
         would have raised an optional-cost prompt first"
    );
}

// ─────────────────────────────────────────────────────────────
// Q346 — the hand discard after the colon is NOT a cost
// ─────────────────────────────────────────────────────────────

/// Q346: 「控え室のライブカードが2枚以下の場合、何も起こりません。」
///
/// 百生吟子 `pb1-020`'s own gate is 「自分の控え室にライブカードが3枚以上ある場合」.
/// With two live cards in the waitroom it fails, so the gained ability does
/// nothing at all — no second prompt, no draw, no discard.
#[test]
fn q346_two_live_cards_means_nothing_happens() {
    let run = run_kidou(NAGI_PB, 2, 2);

    assert_eq!(
        run.prompts,
        vec!["SelectCard"],
        "Q346: with two live cards the gained ability's gate fails, so the only \
         prompt is the 起動's own cost"
    );
    assert_eq!(
        run.game.state.player1.hand.cards.len(),
        2,
        "Q346: nothing happens, so the two spare hand cards are untouched"
    );
    assert_eq!(
        run.game.state.player1.main_deck.cards.len(),
        DECK_SIZE,
        "Q346: nothing happens, so no card is drawn"
    );
}

/// Q346: 「控え室にライブカードが3枚以上ある場合、手札を2枚控え室に置くことが選べ
/// ます。」  The gate now passes, and the optional discard is offered — a SECOND
/// prompt, which is what distinguishes this branch from the one above.
#[test]
fn q346_three_live_cards_offers_the_optional_two_card_discard() {
    let run = run_kidou(NAGI_PB, 3, 2);

    assert_eq!(
        run.prompts,
        vec!["SelectCard", "SelectCard"],
        "Q346: the 起動's cost, then the gained ability's optional 2-card discard"
    );
}

/// Q346: 「手札を控え室に置く処理はコストではありません。」 — the waiver applies to
/// COSTS only, so this discard is still offered AND still spends hand cards when
/// taken. The two spare cards are exactly what it takes.
#[test]
fn q346_the_two_card_discard_is_not_waived() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nagi = game.new_id(NAGI);
    game.state.player1.stage.stage = [-1, nagi, -1];

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..DECK_SIZE {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.state.player1.waitroom.cards.clear();
    for _ in 0..3 {
        let live = game.new_id(HASUNOSORA_LIVE);
        game.state.player1.waitroom.cards.push(live);
    }
    // The tutor's first leg wants a 『スリーズブーケ』 member in the waitroom.
    let bouquet = game.new_id(BOUQUET_MEMBER);
    game.state.player1.waitroom.cards.push(bouquet);

    game.state.player1.hand.cards.clear();
    let target = game.new_id(NAGI_PB);
    game.state.player1.hand.cards.push(target);
    let mut spares = Vec::new();
    for _ in 0..2 {
        let spare = game.new_id(IZUMI);
        spares.push(spare);
        game.state.player1.hand.cards.push(spare);
    }

    game.activate_ability(nagi);
    // 1. the 起動's cost: discard pb1-020 (hand index 0). State the prompt kind
    //    so a wrong prompt cannot silently accept [0].
    game.assert_pending_choice_type("SelectCard", "Q346: 起動 cost discard");
    game.select_indices(&[0]);
    // 2. the gained ability's optional 2-card discard: take it.
    game.assert_pending_choice_type("SelectCard", "Q346: gained 登場's optional discard");
    game.select_indices(&[0, 1]);
    // 3. the tutor's own selections, if any.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert!(
        spares
            .iter()
            .all(|id| !game.state.player1.hand.cards.contains(id)),
        "Q346: taking the 2-card discard must spend both spare hand cards — it is \
         an effect instruction, not a waived cost; hand = {:?}",
        game.state.player1.hand.cards
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "Q346: 「そうした場合、以降の能力を記載の通り処理します」 — the tutor must \
         fetch exactly the 『スリーズブーケ』 member and the 『蓮ノ空』 live card, \
         leaving two cards in hand; got {:?}",
        game.state.player1.hand.cards
    );
    let db = &game.db;
    assert!(
        game.state
            .player1
            .hand
            .cards
            .iter()
            .any(|&id| db
                .get_card(id)
                .is_some_and(|c| c.card_type == rabuka_engine::card::CardType::Live)),
        "Q346: one of the two tutored cards is a live card; hand = {:?}",
        game.state.player1.hand.cards
    );
}
