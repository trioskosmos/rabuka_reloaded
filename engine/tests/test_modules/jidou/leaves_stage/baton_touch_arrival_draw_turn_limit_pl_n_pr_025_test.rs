//! 優木せつ菜 `PL!N-PR-025-PR` ab#0 (自動), ターン2回:
//!
//!   自分のステージに、このメンバーか、ほかのメンバーがバトンタッチして登場したとき、
//!   カードを1枚引く。
//!
//! # Why this is a separate file
//!
//! The baseline listed 853 as covered-but-undriven. `PL!N-PR-025` appears in other
//! fixtures, but none of them drives this arm through a real baton touch.
//!
//! # What "working as written" pins here
//!
//!   * The trigger is a baton-touch ARRIVAL on my stage — a member placed without a
//!     baton touch must not draw.
//!   * 「このメンバーか、ほかのメンバー」 — the printed text is an OR of two arms, so
//!     both are asserted: せつ菜 arriving by baton touch herself, and another member
//!     arriving while she watches.
//!   * 「ターン2回」 is a hard use limit. Three arrivals in the same turn must draw
//!     exactly two, not three.
//!
//! @covers PL!N-PR-025 trigger = 自動
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const SETSUNA: &str = "PL!N-PR-025-PR"; // cost 15
const ARRIVER: &str = "PL!-sd1-010-SD"; // μ's, no printed ability
const OCCUPANT: &str = "PL!N-sd1-011-SD"; // 虹ヶ咲, 起動 only — never fires here
const FILLER: &str = "PL!-sd1-010-SD";

/// Draw counts are read off the deck and hand, not a counter.
fn hand_len(game: &TestGame) -> usize {
    game.state.player1.hand.cards.len()
}
fn deck_len(game: &TestGame) -> usize {
    game.state.player1.main_deck.cards.len()
}

/// Set an occupant in `area` and baton-touch `arriver` over them for real.
fn baton_in(game: &mut TestGame, arriver: i16, area: MemberArea) {
    let occupant = game.new_id(OCCUPANT);
    game.state.player1.stage.set_area(area, occupant);
    game.state.player1.hand.cards.push(arriver);
    game.play_to_stage_baton(arriver, area);
    game.drain_auto_ability_choices();
}

/// Board with せつ菜 already on stage and a deck full of drawable cards.
fn board_with_setsuna() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(20);

    let setsuna = game.id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    game.state.player1.stage.stage = [-1, setsuna, -1];
    (game, setsuna)
}

/// A baton-touch arrival by an OTHER member draws exactly one card.
#[test]
fn another_members_baton_touch_arrival_draws_one() {
    let (mut game, _setsuna) = board_with_setsuna();
    let hand_before = hand_len(&game);
    let deck_before = deck_len(&game);

    let arriver = game.new_id(ARRIVER);
    baton_in(&mut game, arriver, MemberArea::LeftSide);

    assert_eq!(
        hand_len(&game) - hand_before,
        1,
        "カードを1枚引く — ほかのメンバーがバトンタッチして登場したとき, one card to hand"
    );
    assert_eq!(
        deck_len(&game),
        deck_before - 1,
        "the card comes from the main deck"
    );
}

/// せつ菜 arriving by baton touch herself also draws — 「このメンバーか」 is an OR,
/// and the card is a watcher on her own arrival.
#[test]
fn setsuna_arriving_by_baton_touch_herself_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(20);

    let setsuna = game.new_id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    let hand_before = hand_len(&game);
    let deck_before = deck_len(&game);

    baton_in(&mut game, setsuna, MemberArea::Center);

    assert_eq!(
        hand_len(&game) - hand_before,
        1,
        "このメンバーが…バトンタッチして登場したとき — せつ菜 arriving herself is one of \
         the two printed arms and must draw"
    );
    assert_eq!(deck_len(&game), deck_before - 1);
}

/// 「ターン2回」: three baton-touch arrivals in one turn draw exactly two.
#[test]
fn the_third_baton_touch_in_the_same_turn_draws_nothing() {
    let (mut game, _setsuna) = board_with_setsuna();
    let hand_before = hand_len(&game);
    let deck_before = deck_len(&game);

    for area in [MemberArea::LeftSide, MemberArea::RightSide] {
        let arriver = game.new_id(ARRIVER);
        baton_in(&mut game, arriver, area);
    }
    assert_eq!(
        hand_len(&game) - hand_before,
        2,
        "two arrivals in the same turn → two draws, one each"
    );

    // A third arrival. Every area is occupied now, so the third baton touch replaces
    // one of the two arrivals already on stage.
    let third = game.new_id(ARRIVER);
    baton_in(&mut game, third, MemberArea::LeftSide);

    assert_eq!(
        hand_len(&game) - hand_before,
        2,
        "ターン2回 — the third baton-touch arrival in the same turn must NOT draw. A third \
         draw here means the use limit is not enforced"
    );
    assert_eq!(
        deck_len(&game),
        deck_before - 2,
        "exactly two cards ever left the deck"
    );
}

/// A member placed WITHOUT a baton touch must not draw — the trigger is the
/// baton touch, not the placement.
#[test]
fn a_plain_placement_does_not_draw() {
    let (mut game, _setsuna) = board_with_setsuna();
    let hand_before = hand_len(&game);
    let deck_before = deck_len(&game);

    let arriver = game.new_id(ARRIVER);
    game.state.player1.hand.cards.push(arriver);
    game.play_to_stage(arriver, MemberArea::LeftSide);
    game.drain_auto_ability_choices();

    assert_eq!(
        hand_len(&game),
        hand_before,
        "the trigger is 「バトンタッチして登場したとき」 — a member placed into an empty \
         area is not a baton-touch arrival, so no card is drawn"
    );
    assert_eq!(deck_len(&game), deck_before);
}
