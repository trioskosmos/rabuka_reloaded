use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn stock_group_look_deck(game: &mut TestGame, top: &[i16]) {
    for &cid in top {
        game.state.player1.main_deck.cards.push(cid);
    }
    while game.state.player1.main_deck.cards.len() < 40 {
        let f = game.new_id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
}

fn assert_paid_discard_group_look_reveals_to_hand(
    db: std::sync::Arc<rabuka_engine::card::CardDatabase>,
    me_no: &str,
    target_no: &str,
) {
    let mut game = TestGame::new(db);
    let me = game.id(me_no);
    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(me);
    game.state.player1.hand.cards.push(fodder);

    let target = game.id(target_no);
    stock_group_look_deck(&mut game, &[target]);
    game.give_energy(15);

    game.play_to_stage(me, MemberArea::Center);
    assert!(
        game.has_pending_choice(),
        "optional discard cost prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard for the discard cost"
    );
    game.select_indices(&[0]);

    assert!(
        game.has_pending_choice(),
        "looked_at reveal prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard for the looked_at pick"
    );
    game.select_indices(&[0]);

    assert!(
        game.state.player1.hand.cards.contains(&target),
        "{} should be revealed from the looked cards to hand",
        target_no
    );
}

/// Negative half of the group filter: with no matching group card among the
/// looked cards, nothing may be taken into hand and the looked cards still go
/// to the waiting room (「残りを控え室に置く」).
fn assert_paid_discard_group_look_with_no_match(me_no: &str) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(me_no);
    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(me);
    game.state.player1.hand.cards.push(fodder);
    // A μ's member — never a member of KALEIDOSCORE or 虹ヶ咲.
    let no_match = game.new_id("PL!-PR-001-PR");
    stock_group_look_deck(&mut game, &[no_match]);
    game.give_energy(15);
    game.play_to_stage(me, MemberArea::Center);
    game.select_indices(&[0]); // pay the optional discard

    // The pick prompt must be skippable when nothing matches. Strict dispatch:
    // any other prompt kind is a failure, not something to silently drain.
    loop {
        match game.state.get_pending_choice().cloned() {
            Some(rabuka_engine::ability::types::Choice::SelectCard { .. }) => {
                game.select_indices(&[]);
            }
            None => break,
            other => panic!("unexpected prompt in the no-match case: {other:?}"),
        }
    }
    game.state.process_pending_auto_abilities("player1");

    assert!(
        !game.state.player1.hand.cards.contains(&no_match),
        "no group match → nothing enters hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&no_match),
        "「残りを控え室に置く」 still discards the looked card"
    );
}

#[test]
fn pl_sp_pb1_016_n_no_group_match_takes_nothing() {
    assert_paid_discard_group_look_with_no_match("PL!SP-pb1-016-N");
}

#[test]
fn pl_n_sd2_012_no_group_match_takes_nothing() {
    assert_paid_discard_group_look_with_no_match("PL!N-sd2-012-SD2");
}

#[test]
fn pl_sp_pb1_015_n_paid_discard_looks_five_takes_catchu_card() {
    let db = load_real_database();
    assert_paid_discard_group_look_reveals_to_hand(db, "PL!SP-pb1-015-N", "PL!SP-bp1-004-PR");
}

#[test]
fn pl_sp_pb1_015_n_no_group_match_takes_nothing() {
    assert_paid_discard_group_look_with_no_match("PL!SP-pb1-015-N");
}

#[test]
fn pl_sp_pb1_016_n_paid_discard_looks_five_takes_kaleidoscore_card() {
    let db = load_real_database();
    assert_paid_discard_group_look_reveals_to_hand(db, "PL!SP-pb1-016-N", "PL!SP-bp1-013-PR");
}

#[test]
fn pl_n_sd2_012_sd2_paid_discard_looks_three_takes_nijigasaki_card() {
    let db = load_real_database();
    assert_paid_discard_group_look_reveals_to_hand(db, "PL!N-sd2-012-SD2", "PL!N-bp3-004-R");
}
