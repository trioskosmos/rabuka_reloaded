/// BP07 C9: PL!HS-PR-035-PR 百生吟子 ab#0 (登場).
///
/// 登場：相手の控え室にあるメンバーカードを3枚選び、相手のデッキの下に好きな順番で
/// 置いてもよい。そうした場合、相手のステージにいる元々持つブレードの数が3つ以下の
/// メンバー1人をウェイトにする。
///
/// (Debut) Choose 3 member cards in the OPPONENT's discard and may place them under
/// the OPPONENT's deck in any order. If you do, wait 1 member on the opponent's
/// stage whose ORIGINAL blade count is <= 3.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const GINKO: &str = "PL!HS-PR-035-PR";
const M1: &str = "PL!-sd1-001-SD";
const M2: &str = "PL!-sd1-003-SD";
const M3: &str = "PL!-sd1-004-SD";

/// Seed the opponent's deck so its bottom 3 are identifiable, then verify the
/// 3 chosen opponent-discard cards land on the opponent's deck bottom.
#[test]
fn gin_ko_places_opponent_discard_under_opponent_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    // Opponent discard: 3 member cards to be chosen.
    let a = game.id(M1);
    let b = game.id(M2);
    let c = game.id(M3);
    game.state.player2.waitroom.cards.push(a);
    game.state.player2.waitroom.cards.push(b);
    game.state.player2.waitroom.cards.push(c);

    // Opponent deck with fillers (so we can see the bottom after placement).
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..5 {
        game.state.player2.main_deck.cards.push(filler);
    }
    let p2_deck_before = game.state.player2.main_deck.cards.len();

    // 百生吟子 debuts for real (cycle 91; previously synthetic dispatch).
    let gin = game.id(GINKO);
    game.assert_card_identity(gin, GINKO);
    assert_eq!(
        game.db.get_card(gin).and_then(|c| c.cost),
        Some(11),
        "fixture: Ginko printed cost 11"
    );
    game.add_to_hand(gin);
    game.give_energy(20);
    game.play_to_stage(gin, MemberArea::Center);
    game.drain_auto_ability_choices();

    // Accept the optional "置いてもよい" (the SelectCard's allow_skip):
    // select all 3 opponent-discard slots, then answer the deck-order
    // choice. (Prompt chain per round5 drain_ginko.)
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            rabuka_engine::ability::types::Choice::SelectCard { count, .. } => {
                let n = (*count).max(1);
                let idxs: Vec<usize> = (0..n).collect();
                game.select_indices(&idxs);
            }
            rabuka_engine::ability::types::Choice::SelectTarget { target, .. }
                if target == "order" =>
            {
                game.select_option(0);
            }
            rabuka_engine::ability::types::Choice::SelectTarget { .. } => {
                game.select_choice_option(1); // Pay / accept
            }
            _ => panic!("unreachable: no other prompt kind is expected here")
        }
    }

    let p2_deck = &game.state.player2.main_deck.cards;
    // The 3 chosen cards moved from opponent discard to opponent deck bottom.
    for id in [a, b, c] {
        assert!(
            !game.state.player2.waitroom.cards.contains(&id),
            "chosen card {} should leave the opponent's discard",
            id
        );
        assert!(
            p2_deck.contains(&id),
            "chosen card {} should be on the opponent's deck",
            id
        );
    }
    assert_eq!(
        p2_deck.len(),
        p2_deck_before + 3,
        "3 cards added to the opponent's deck bottom"
    );
}
