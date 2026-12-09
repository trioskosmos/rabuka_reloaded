//! `PL!N-bp7-031-L` Like a Treasure ab#0 (ライブ成功時):
//!
//!   自分のデッキの上からカードを3枚控え室に置く。
//!
//! The baseline listed idx 903 as covered-but-undriven: the existing file fires
//! ab#0 directly with `trigger_auto_ability` (which proves the resolver) but no
//! test walked a real live so that ライブ成功時 hands the ability over itself.
//! These tests set the live card, satisfy its heart requirement, and stop at the
//! victory determination where the mill is raised.
//!
//! @covers PL!N-bp7-031 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::Phase;

const LIVE: &str = "PL!N-bp7-031-L";
const STAGE: &str = "PL!-sd1-010-SD"; // ability-free μ's member, hearts granted below
const FILLER: &str = "PL!-sd1-010-SD";
const MARKER_A: &str = "PL!-sd1-021-SD"; // live card, top of deck
const MARKER_B: &str = "PL!-sd1-020-SD"; // live card, second
const MARKER_C: &str = "PL!-sd1-010-SD"; // member, third — 「カード」 accepts any type

struct Walk {
    game: TestGame,
    live: i16,
    markers: [i16; 3],
}

/// Walk Main → LiveCardSetP1 → victory determination. The live needs
/// heart01×2, heart03×2, heart04×2 and heart00×6; a single stage member is
/// given the three coloured hearts and the colourless requirement is cancelled
/// (no card in this fixture prints heart00).
fn walk_to_victory() -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);

    let member = game.new_id(STAGE);
    game.state.player1.stage.stage = [member, -1, -1];
    for (color, count) in [
        (HeartColor::Heart01, 2),
        (HeartColor::Heart03, 2),
        (HeartColor::Heart04, 2),
    ] {
        game.state.mods.add_heart_modifier(member, color, count);
    }

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state
        .mods
        .add_need_heart_modifier(live, HeartColor::Heart00, -6);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    // The yell has already consumed from the deck; only now is the top of the
    // deck deterministic. Index 0 is the top, so insert in reverse order.
    let markers = [
        game.new_id(MARKER_A),
        game.new_id(MARKER_B),
        game.new_id(MARKER_C),
    ];
    for m in markers.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, *m);
    }
    Walk { game, live, markers }
}

/// The real ライブ成功時 window mills exactly the three deck-top cards, of any
/// card type, into the waitroom.
#[test]
fn live_success_mills_exactly_the_three_deck_top_cards() {
    let mut w = walk_to_victory();
    let deck_before = w.game.state.player1.main_deck.cards.len();
    let waitroom_before = w.game.state.player1.waitroom.cards.len();
    let hand_before = w.game.state.player1.hand.cards.clone();

    // `advance_to_phase` stops at the entry; the determination runs on the pass.
    w.game.pass();
    assert!(
        w.game.state.p1_live_success_this_turn,
        "precondition: the live must SUCCEED for ライブ成功時 to run"
    );

    // The 自動 watcher may raise a conditional_optional about a 虹ヶ咲 live
    // among the milled cards; declining it keeps this test about ab#0 alone.
    while w.game.has_pending_choice() {
        match w.game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => w.game.select_indices(&[]),
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                w.game.select_option(0)
            }
            other => panic!("unexpected prompt from the mill: {other:?}"),
        }
    }

    for (i, marker) in w.markers.iter().enumerate() {
        assert!(
            w.game.state.player1.waitroom.cards.contains(marker),
            "deck-top card {} ({}) was milled to the waitroom",
            i + 1,
            marker
        );
        assert!(
            !w.game.state.player1.hand.cards.contains(marker),
            "markers stay out of hand when the optional is declined"
        );
    }
    assert_eq!(
        w.game.state.player1.waitroom.cards.len(),
        waitroom_before + 3,
        "exactly three cards were placed in the waitroom"
    );
    assert_eq!(
        w.game.state.player1.main_deck.cards.len(),
        deck_before - 3,
        "the three cards came off the TOP of the deck"
    );
    assert_eq!(
        w.game.state.player1.hand.cards, hand_before,
        "declining the watcher's optional leaves the hand untouched"
    );
    assert!(
        w.game.state.player1.success_live_card_zone.cards.contains(&w.live)
            || w.game.state.player1.live_card_zone.cards.contains(&w.live),
        "the live resolved from a real live card"
    );
}
