use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::RevealType;

/// PL!-pb1-031-L 輝夜の城で踊りたい ab#0 (ライブ成功時):
/// 手札を1枚控え室に置いてもよい：エールにより公開された自分のカードの中から、
/// 『μ's』のメンバーカードを1枚手札に加える。
///
/// Structural features: an optional hand-discard cost gating a pick out of the
/// yell-reveal buffer, filtered by group AND card type.
fn stage_and_reveal(game: &mut TestGame, revealed: &[i16]) -> i16 {
    let me = game.id("PL!-pb1-031-L");
    game.assert_card_identity(me, "PL!-pb1-031-L");
    game.state.player1.live_card_zone.cards.push(me);
    for &cid in revealed {
        game.state
            .push_revealed_card(cid, None, false, Some(0), RevealType::Yell);
    }
    me
}

#[test]
fn optional_discard_takes_mus_member_from_yell_reveal() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let discard = game.new_id("PL!-sd1-013-SD");
    game.state.player1.hand.cards.push(discard);
    let mus_member = game.new_id("PL!-sd1-010-SD"); // μ's member
    let non_mus_member = game.new_id("PL!HS-sd1-010-SD"); // 蓮ノ空 member
    let mus_live = game.new_id("PL!-sd1-019-SD"); // μ's LIVE card, not a member
    let me = stage_and_reveal(&mut game, &[non_mus_member, mus_live, mus_member]);

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");

    // First the optional hand-discard cost, then the pick from the reveal.
    game.drain_choices_taking(&["SelectCard"]);

    assert!(
        game.state.player1.hand.cards.contains(&mus_member),
        "the 『μ's』 member card must be added to hand, hand={:?}",
        game.state.player1.hand.cards
    );
    assert!(
        !game.state.player1.hand.cards.contains(&non_mus_member),
        "a non-『μ's』 member is not a legal pick"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mus_live),
        "a 『μ's』 LIVE card is not a member card"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&discard),
        "the optional cost card really was discarded"
    );
}

#[test]
fn declining_the_discard_cost_adds_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let keep = game.new_id("PL!-sd1-013-SD");
    game.state.player1.hand.cards.push(keep);
    let mus_member = game.new_id("PL!-sd1-010-SD");
    let me = stage_and_reveal(&mut game, &[mus_member]);

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");

    game.assert_pending_choice_type("SelectCard", "optional hand-discard cost");
    game.select_indices(&[]); // decline

    assert!(
        !game.has_pending_choice(),
        "declining the cost resolves the ability"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&mus_member),
        "no card is added when the cost is declined"
    );
    assert!(
        game.state.player1.hand.cards.contains(&keep),
        "the declined cost card stays in hand"
    );
}
