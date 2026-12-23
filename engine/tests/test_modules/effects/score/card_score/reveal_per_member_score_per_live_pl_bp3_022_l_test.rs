//! PL!-bp3-022-L ユメノトビラ (ライブ開始時): 「自分のデッキの上から、自分と
//! 相手のステージにいるメンバー1人につき、1枚公開する。それらの中にある
//! ライブカード1枚につき、このカードのスコアを＋１する。その後、これにより
//! 公開したカードを控え室に置く。」
//!
//! Three referents used to be lost when the per-unit clause split the sentence
//! (all measured on this card, see REVEAL_SOURCE_HAND / REVEAL-BOTH-SCOPE in
//! docs/FINDINGS.md):
//!   * the reveal defaulted to source hand -> nothing was revealed;
//!   * the score counted live cards ON STAGE -> always 0;
//!   * the cleanup moved 1 card from `selected_cards` -> the reveal stranded.
//!
//! The per-unit block also ran once per SEAT (`target: both` was the count
//! scope AND the action seat), so the score counted the growing pool (+1 then
//! +2 = +3) and the second pass revealed from the opponent's deck. The count
//! scope now rides on `count_target`, so the block runs once and reads the
//! activating player's deck while counting both stages.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!-bp3-022-L";
const MEMBER: &str = "PL!-sd1-010-SD";
const LIVE_CARD: &str = "PL!-sd1-020-SD";

/// Stage `p1_members` on p1 and `p2_members` on p2, set a known deck top, fire.
/// Returns (game, live, waitroom size before the ability resolved).
fn run(p1_members: usize, p2_members: usize, deck_top: &[&str]) -> (TestGame, i16, usize) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player2.stage.stage = [-1, -1, -1];
    for slot in 0..p1_members {
        game.state.player1.stage.stage[slot] = game.new_id(MEMBER);
    }
    for slot in 0..p2_members {
        game.state.player2.stage.stage[slot] = game.new_id(MEMBER);
    }
    game.state.player1.main_deck.cards.clear();
    for card in deck_top {
        game.state.player1.main_deck.cards.push(game.new_id(card));
    }
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(game.new_id(MEMBER));
    }
    let waitroom_before = game.state.player1.waitroom.cards.len();

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, live, waitroom_before)
}

#[test]
fn reveals_one_per_member_across_both_stages_and_scores_per_revealed_live() {
    let (game, live, waitroom_before) = run(2, 1, &[LIVE_CARD, MEMBER, LIVE_CARD]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "2 live cards among the 3 revealed -> +2 (not +3 from a second pass)"
    );
    assert!(
        game.state.revealed_cards.is_empty(),
        "the cleanup empties the revealed set, got {:?}",
        game.state.revealed_cards
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len() - waitroom_before,
        3,
        "all 3 revealed cards go to the waitroom"
    );
}

#[test]
fn one_revealed_live_scores_one() {
    let (game, live, _) = run(2, 1, &[MEMBER, LIVE_CARD, MEMBER]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "1 live among the revealed -> +1"
    );
}

#[test]
fn no_members_on_stage_reveals_and_scores_nothing() {
    let (game, live, _) = run(0, 0, &[LIVE_CARD, LIVE_CARD]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "0 members -> 0 cards revealed -> +0"
    );
    assert!(
        game.state.revealed_cards.is_empty(),
        "nothing revealed, nothing stranded"
    );
}
