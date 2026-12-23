/// Tests for look_and_select with an Aqours live-card filter (reveal-to-hand shape):
/// 5枚見る → 『Aqours』のライブカードを1枚公開して手札に加えてもよい。残りを控え室に置く。
/// Branches: no-eligible auto-skip, eligible take, declined pick (残り still discarded).
///
/// Card: 松浦果南 (PL!S-sd1-003-SD) 登場.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!S-sd1-003-SD";
/// Aqours live (JIMO-AI Dash!, Sunshine series) — the group filter must accept it.
const AQOURS_LIVE: &str = "PL!S-sd1-020-SD";
/// μ's live — a live card the Aqours filter must reject.
const OTHER_LIVE: &str = "PL!-sd1-020-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage 松浦果南 and stock P1's deck with `deck_top` (index 0 = top).
/// Returns the game and the minted ids in deck order.
fn setup(deck_top: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    let cards: Vec<i16> = deck_top.iter().map(|no| game.id(no)).collect();
    game.state.player1.main_deck.cards = cards.clone().into();
    let opponent = game.id(FILLER);
    game.state.player2.main_deck.cards = vec![opponent].into();
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_hand(me);
    game.give_energy(11);
    game.play_to_stage(me, MemberArea::Center);
    (game, cards)
}

/// A live card of another group among the looked-at five → auto-skip (no
/// prompt), and ALL five go to the waitroom.
#[test]
fn look_five_aqours_no_eligible_cards_auto_skips() {
    let (game, cards) = setup(&[
        FILLER,
        FILLER,
        OTHER_LIVE,
        FILLER,
        FILLER,
        FILLER, // one card below the looked-at window
    ]);

    assert!(!game.has_pending_choice(), "no eligible card → auto-skip");
    assert_eq!(
        game.state.player1.waitroom.cards.as_slice(),
        &cards[..5],
        "all five looked-at non-matching cards go to the waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.as_slice(),
        &cards[5..],
        "deck untouched below the looked-at five"
    );
    assert!(game.state.player1.hand.cards.is_empty());
}

/// An Aqours live card among the five is taken to hand (公開 = revealed
/// selection); the rest go to the waitroom.
#[test]
fn look_five_aqours_takes_group_live_card_to_hand() {
    let (mut game, cards) = setup(&[
        FILLER,
        FILLER,
        AQOURS_LIVE,
        FILLER,
        FILLER,
        FILLER,
    ]);
    let live = cards[2];
    game.assert_card_in_group(live, "Aqours", "Aqours live fixture");

    game.assert_select_card("looked_at", 1, true);
    assert_eq!(game.state.looked_at_cards.as_slice(), &cards[..5]);
    // Frontend protocol: indices are positions WITHIN filtered_indices
    // (only the Aqours live passes the group filter → position 0).
    game.select_indices(&[0]);
    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.hand.cards.as_slice(), &[live]);
    let mut wr = game.state.player1.waitroom.cards.to_vec();
    let mut expected = [&cards[..2], &cards[3..5]].concat();
    wr.sort_unstable();
    expected.sort_unstable();
    assert_eq!(wr, expected);
    assert_eq!(
        game.state.player1.main_deck.cards.as_slice(),
        &cards[5..],
        "deck untouched below the looked-at five"
    );
}

/// Declined branch of the same printed ability: skip the 「てもよい」 pick →
/// nothing returns, ALL five looked-at cards go to the waitroom.
#[test]
fn look_five_aqours_skip_still_discards_remainder_to_waitroom() {
    let (mut game, cards) = setup(&[
        FILLER,
        FILLER,
        AQOURS_LIVE,
        FILLER,
        FILLER,
        FILLER,
    ]);

    game.assert_select_card("looked_at", 1, true);
    game.select_indices(&[]);
    assert!(!game.has_pending_choice());
    assert!(game.state.player1.hand.cards.is_empty());
    let mut wr = game.state.player1.waitroom.cards.to_vec();
    let mut expected = cards.clone();
    expected.truncate(5);
    wr.sort_unstable();
    expected.sort_unstable();
    assert_eq!(wr, expected, "declined pick still sends 残り to the waitroom");
    assert_eq!(game.state.player1.main_deck.cards.as_slice(), &cards[5..]);
}
