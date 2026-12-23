use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// PL!SP-sd1-009-SD 鬼塚夏美 ab#0 (登場):
/// {{E}}支払ってもよい：自分のエネルギーが9枚以上ある場合、自分のデッキの上から
/// カードを5枚見る。その中から1枚を手札に加え、残りを控え室に置く。
///
/// Structural features: an optional energy cost gating a count condition on
/// the energy zone, then a look-5 / take-1 / rest-to-discard.
const LOOKED: [&str; 5] = [
    "PL!-sd1-011-SD",
    "PL!-sd1-012-SD",
    "PL!-sd1-013-SD",
    "PL!-sd1-014-SD",
    "PL!-sd1-015-SD",
];

fn setup() -> (TestGame, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-sd1-009-SD");
    game.assert_card_identity(natsumi, "PL!SP-sd1-009-SD");
    game.give_energy(20);
    game.state.player1.hand.cards.push(natsumi);
    game.state.player1.main_deck.cards.clear();
    let looked: Vec<i16> = LOOKED.iter().map(|no| game.new_id(no)).collect();
    for &cid in &looked {
        game.state.player1.main_deck.cards.push(cid);
    }
    (game, natsumi, looked)
}

/// Paying the energy with 9+ in the zone: look 5, one to hand, four to discard.
#[test]
fn paying_energy_with_nine_plus_looks_five_takes_one() {
    let (mut game, natsumi, looked) = setup();

    game.play_to_stage(natsumi, MemberArea::Center);

    game.assert_pending_choice_type("SelectTarget", "{{E}}支払ってもよい gate");
    game.select_option(1); // pay

    game.assert_pending_choice_type("SelectCard", "look 5, take 1");
    game.select_indices(&[2]);

    assert!(
        game.state.player1.hand.cards.contains(&looked[2]),
        "the picked card is in hand"
    );
    for (i, &cid) in looked.iter().enumerate() {
        if i != 2 {
            assert!(
                game.state.player1.waitroom.cards.contains(&cid),
                "the remaining looked-at cards go to the waitroom (missing {:?})",
                cid
            );
        }
    }
    assert!(
        game.state.player1.main_deck.cards.is_empty(),
        "all five looked-at cards left the deck"
    );
}

/// Declining the optional cost skips the look entirely.
#[test]
fn declining_the_energy_cost_skips_the_look() {
    let (mut game, natsumi, looked) = setup();

    game.play_to_stage(natsumi, MemberArea::Center);
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "precondition: the only hand card was the member just played"
    );

    game.assert_pending_choice_type("SelectTarget", "{{E}}支払ってもよい gate");
    game.select_option(0); // skip

    assert!(!game.has_pending_choice(), "no look prompt after skipping");
    assert_eq!(
        game.state.player1.main_deck.cards.iter().copied().collect::<Vec<_>>(),
        looked,
        "the deck is untouched"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "no card was added to hand"
    );
}
