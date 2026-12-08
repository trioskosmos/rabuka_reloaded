//! PL!N-pb1-012-P＋ 鐘 嵐珠 — ライブ成功時 takes one 『虹ヶ咲』 member card
//! from the player's yell-revealed cards to hand.
//!
//! {{live_success.png|ライブ成功時}}エールにより公開された自分のカードの中から、『虹ヶ咲』の
//! メンバーカードを1枚手札に加える。
//!
//! Driven through the real live phase (`LiveCardSetFirstAttacker` →
//! `LiveVictoryDetermination`) with Lanzhu staged as a member (5 base hearts,
//! blade=3) performing an ability-free `Dream Believers` (need_heart: heart0×4).
//! Includes both a non-Nijigasaki member and a Nijigasaki live card distractor
//! to pin both the group filter and `card_type: member_card`.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const LANZHU: &str = "PL!N-pb1-012-P＋";
/// Ability-free live card (need_heart: heart0×4); Lanzhu alone satisfies it.
const LIVE: &str = "PL!HS-bp1-019-SECL";
/// Nijigasaki member — legal pick.
const NIJI_MEMBER: &str = "PL!N-bp1-016-N";
/// Nijigasaki live card — right group, wrong card_type (must be excluded).
const NIJI_LIVE: &str = "PL!N-bp3-029-L";
/// μ's member — wrong group.
const NON_NIJI: &str = "PL!-sd1-010-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn run_live_with_yell(game: &mut TestGame, yell_cards: [i16; 3]) {
    let lanzhu = game.id(LANZHU);
    game.assert_card_identity(lanzhu, LANZHU);
    let live = game.id(LIVE);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.state.player1.stage.stage = [lanzhu, -1, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker so the Rule 8.2.2 draw happens BEFORE we
    // seed the exact 3 yell cards on top of deck.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    // Put the 3 controlled yell cards on top of deck (Lanzhu has blade=3).
    for &cid in yell_cards.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }

    game.advance_to_phase(Phase::LiveVictoryDetermination);
    // Execute LiveVictoryDetermination so LiveSuccess dispatches.
    game.pass();
    assert!(
        !game.state.performance_snapshots.is_empty(),
        "real performance must record a snapshot"
    );
    assert_eq!(
        game.state.performance_snapshots[0].yell_cards.len(),
        3,
        "Lanzhu (blade=3) must yell exactly 3 cards"
    );
}

#[test]
fn pb1_012_takes_one_nijigasaki_member_from_yell_revealed_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niji_member = game.new_id(NIJI_MEMBER);
    let niji_live = game.new_id(NIJI_LIVE);
    let non_niji = game.new_id(NON_NIJI);
    game.assert_card_in_group(niji_member, "虹ヶ咲", "legal pick must be Nijigasaki");
    game.assert_card_in_group(niji_live, "虹ヶ咲", "live distractor must be Nijigasaki");
    assert!(
        game.db.get_card(niji_live).unwrap().is_live(),
        "live distractor must be a live card"
    );

    run_live_with_yell(&mut game, [non_niji, niji_live, niji_member]);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        hand.contains(&niji_member),
        "the Nijigasaki member must move from yell-revealed to hand"
    );
    assert!(
        !wr.contains(&niji_member),
        "moved card must not remain in waitroom"
    );
    assert!(
        !hand.contains(&niji_live),
        "Nijigasaki live card must be excluded by card_type: member_card"
    );
    assert!(
        !hand.contains(&non_niji),
        "non-Nijigasaki member must not be taken"
    );
    assert!(
        wr.contains(&niji_live) && wr.contains(&non_niji),
        "unselected yell-revealed cards remain in waitroom"
    );
}

#[test]
fn pb1_012_no_nijigasaki_member_among_revealed_moves_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let non_a = game.new_id(NON_NIJI);
    let niji_live = game.new_id(NIJI_LIVE);
    let non_b = game.new_id(NON_NIJI);

    // Even with a Nijigasaki live card yelled, there is no Nijigasaki *member*.
    run_live_with_yell(&mut game, [non_a, niji_live, non_b]);
    game.drain_choices_strict(&[], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        !hand.contains(&non_a) && !hand.contains(&niji_live) && !hand.contains(&non_b),
        "no yelled card may move to hand when no Nijigasaki member is revealed"
    );
    assert!(
        wr.contains(&non_a) && wr.contains(&niji_live) && wr.contains(&non_b),
        "all 3 yell-revealed cards remain in waitroom"
    );
}
