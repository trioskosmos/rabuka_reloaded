//! PL!HS-bp6-005-P 徒町小鈴 — ライブ成功時 takes one 『DOLLCHESTRA』 member card
//! from the player's yell-revealed cards to hand.
//!
//! {{live_success.png|ライブ成功時}}エールにより公開された自分のカードの中から、『DOLLCHESTRA』の
//! メンバーカードを1枚手札に加える。
//!
//! Driven through the real live phase (`LiveCardSetFirstAttacker` →
//! `LiveVictoryDetermination`) with Kosuzu staged as a member (4 base hearts,
//! blade=3) performing an ability-free `Dream Believers` (need_heart: heart0×4).
//! Includes both a non-DOLLCHESTRA member and a DOLLCHESTRA live card distractor
//! to pin both the group filter and `card_type: member_card`.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const KOSUZU: &str = "PL!HS-bp6-005-P";
/// Ability-free live card (need_heart: heart0×4); Kosuzu alone satisfies it.
const LIVE: &str = "PL!HS-bp1-019-SECL";
/// DOLLCHESTRA member — legal pick.
const DOLL_MEMBER: &str = "PL!HS-PR-002-PR";
/// DOLLCHESTRA live card — right unit, wrong card_type (must be excluded).
const DOLL_LIVE: &str = "PL!HS-PR-011-PR";
/// μ's member — wrong group/unit.
const NON_DOLL: &str = "PL!-sd1-010-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Kosuzu on player1's stage, advance to LiveCardSetFirstAttacker, set
/// `LIVE`, seed the exact 3 yell cards on top of player1's deck, then advance
/// into `LiveVictoryDetermination` so Kosuzu's real `LiveSuccess` window fires.
fn run_live_with_yell(game: &mut TestGame, yell_cards: [i16; 3]) {
    let kosuzu = game.id(KOSUZU);
    game.assert_card_identity(kosuzu, KOSUZU);
    let live = game.id(LIVE);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.state.player1.stage.stage = [kosuzu, -1, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker so the Rule 8.2.2 draw happens first, then
    // clear hand so Kosuzu's optional LiveStart discard-1 cost auto-declines.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    // Put the 3 controlled yell cards on top of deck (Kosuzu has blade=3).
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
        "Kosuzu (blade=3) must yell exactly 3 cards"
    );
}

#[test]
fn hs_bp6_005_takes_one_dollchestra_member_from_yell_revealed_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let doll_member = game.new_id(DOLL_MEMBER);
    let doll_live = game.new_id(DOLL_LIVE);
    let non_doll = game.new_id(NON_DOLL);
    game.assert_card_in_group(doll_member, "DOLLCHESTRA", "legal pick must be DOLLCHESTRA");
    game.assert_card_in_group(doll_live, "DOLLCHESTRA", "live distractor must be DOLLCHESTRA");
    assert!(
        game.db.get_card(doll_live).unwrap().is_live(),
        "live distractor must be a live card"
    );

    run_live_with_yell(&mut game, [non_doll, doll_live, doll_member]);
    // Only one legal candidate (doll_member) -> engine auto-resolves or prompts.
    game.drain_choices_strict(&["SelectCard"], &[0]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        hand.contains(&doll_member),
        "the DOLLCHESTRA member must move from yell-revealed to hand"
    );
    assert!(
        !wr.contains(&doll_member),
        "moved card must not remain in waitroom"
    );
    assert!(
        !hand.contains(&doll_live),
        "DOLLCHESTRA live card must be excluded by card_type: member_card"
    );
    assert!(
        !hand.contains(&non_doll),
        "non-DOLLCHESTRA member must not be taken"
    );
    assert!(
        wr.contains(&doll_live) && wr.contains(&non_doll),
        "unselected yell-revealed cards remain in waitroom"
    );
}

#[test]
fn hs_bp6_005_no_dollchestra_member_among_revealed_moves_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let non_a = game.new_id(NON_DOLL);
    let doll_live = game.new_id(DOLL_LIVE);
    let non_b = game.new_id(NON_DOLL);

    // Even with a DOLLCHESTRA live card yelled, there is no DOLLCHESTRA *member*.
    run_live_with_yell(&mut game, [non_a, doll_live, non_b]);
    game.drain_choices_strict(&[], &[]);

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        !hand.contains(&non_a) && !hand.contains(&doll_live) && !hand.contains(&non_b),
        "no yelled card may move to hand when no DOLLCHESTRA member is revealed"
    );
    assert!(
        wr.contains(&non_a) && wr.contains(&doll_live) && wr.contains(&non_b),
        "all 3 yell-revealed cards remain in waitroom"
    );
}
