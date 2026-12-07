//! idx 236 — PL!S-bp5-007-AR, {{ライブ成功時}}自分のデッキの上からカードを4枚見る。
//! その中からハートに{{heart04}}を**2つ以上**持つメンバーカードを1枚**公開して手札に
//! 加えて**もよい。残りを控え室に置く。
//!
//! Two load-bearing properties:
//! * the 「2つ以上」 threshold is a per-colour heart COUNT (heart_color_count = 2),
//!   not a "has heart04" membership test — a member with exactly 1 heart04 must
//!   be unselectable;
//! * the successful pick is an IN-PLACE reveal into hand at ライブ成功時 — the
//!   exact shape the performance-phase reconcile fix protects (RevealType
//!   Ability/Cost reveals must not drain to the waitroom; FINDINGS.md 恋).

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

/// The audited card.
const AR: &str = "PL!S-bp5-007-AR";
/// 百生吟子, printed heart04 = 2, ability-free.
const QUALIFY: &str = "PL!HS-PR-007-PR";
/// A member with exactly 1 heart04 — the 「2つ以上」 boundary, one short.
const ONE_HEART04: &str = "PL!HS-PR-003-PR";
/// Member filler with no heart04 at all.
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ar = game.id(AR);
    game.state.player1.stage.stage[0] = ar;
    game
}

/// Resolve the post-look "up to 1" prompt with `pick`.
fn resolve(game: &mut TestGame, pick: &[usize]) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 100, "non-terminating prompt loop");
        assert_eq!(
            game.pending_choice_type().unwrap_or_default(),
            "SelectCard",
            "unexpected prompt kind while resolving the look/select"
        );
        game.select_indices(pick);
    }
}

#[test]
fn member_with_two_heart04_is_revealed_into_hand() {
    let mut game = setup();
    let qualify = game.id(QUALIFY);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, qualify);

    let ar = game.id(AR);
    fire_trigger(&mut game, ar, AbilityTrigger::LiveSuccess, "ライブ成功時");
    resolve(&mut game, &[0]);

    assert!(
        game.state.player1.hand.cards.contains(&qualify),
        "「公開して手札に加えてもよい」 must put the qualifying member in hand"
    );
    assert!(
        game.state.revealed_cards.contains(&qualify),
        "the pick must be registered as a reveal"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&qualify),
        "the card is in hand — the live-success drain must not send a copy \
         to the waitroom (RevealType Ability/Cost reveals are in place)"
    );
    let drained_fillers = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .filter(|&&c| c == filler)
        .count();
    assert!(
        drained_fillers >= 3,
        "残りを控え室に置く — the three unselected look cards must reach the waitroom"
    );
}

#[test]
fn member_with_single_heart04_cannot_be_taken() {
    let mut game = setup();
    let one = game.id(ONE_HEART04);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, filler);
    game.state.player1.main_deck.cards.insert(0, one);

    let ar = game.id(AR);
    fire_trigger(&mut game, ar, AbilityTrigger::LiveSuccess, "ライブ成功時");
    resolve(&mut game, &[]);

    assert!(
        !game.state.player1.hand.cards.contains(&one),
        "「2つ以上」 is a count threshold — a member with exactly 1 heart04 \
         must not be selectable"
    );
    assert!(
        !game.state.revealed_cards.contains(&one),
        "nothing was revealed, so the boundary member must not be in revealed_cards"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&one),
        "declined look cards drain to the waitroom, including the boundary member"
    );
}

#[test]
fn no_qualifying_member_leaves_all_four_to_the_waitroom() {
    let mut game = setup();
    let filler = game.id(FILLER);
    for _ in 0..4 {
        game.state.player1.main_deck.cards.insert(0, filler);
    }
    let hand_before = game.state.player1.hand.cards.len();

    let ar = game.id(AR);
    fire_trigger(&mut game, ar, AbilityTrigger::LiveSuccess, "ライブ成功時");
    resolve(&mut game, &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "no member carries 2+ heart04, so the hand must not grow"
    );
    let drained = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .filter(|&&c| c == filler)
        .count();
    assert!(
        drained >= 4,
        "残りを控え室に置く — all four look cards must reach the waitroom"
    );
}
