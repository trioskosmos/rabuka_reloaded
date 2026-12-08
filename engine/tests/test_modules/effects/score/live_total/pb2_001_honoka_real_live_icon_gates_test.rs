//! PL!-pb2-001-PP 高坂穂乃果 ab#1 (ライブ開始時), driven through a real
//! first-attacker performance. The companion file drives the same ability with a
//! bare `trigger_auto_ability` and explicitly records that the スコア clause
//! cannot be observed there because no live is stood up. This file stands one up.
//!
//! Three independent gates on the 成功ライブカード置き場:
//!   score icon    -> gain 「常時 ライブの合計スコア+1」 until live end
//!   all-blade icon -> +1 HeartColor::All on the acting member
//!   draw icon     -> recover one μ's card from the waitroom to hand
//!
//! @covers PL!-pb2-001 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const HONOKA: &str = "PL!-pb2-001-PP";
const FILLER: &str = "PL!-sd1-010-SD";
const SCORE_ICON: &str = "PL!-bp3-019-L";
const BALL_ICON: &str = "PL!-bp3-020-L";
const DRAW_ICON: &str = "PL!-bp3-021-L";
const NO_ICON: &str = "PL!-pb2-039-L";
const RECOVERABLE: &str = "PL!-pb2-003-PP"; // ことり, μ's

/// Stage Honoka, seed the success zone, walk the real phase machine to live start.
fn walk(zone: &[&str], waitroom: &[&str]) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    for _ in 0..15 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let honoka = game.id(HONOKA);
    game.assert_card_identity(honoka, HONOKA);
    game.state.player1.stage.stage = [-1, honoka, -1];
    game.state.player1.success_live_card_zone.cards.clear();
    for &c in zone {
        game.state
            .player1
            .success_live_card_zone
            .cards
            .push(game.new_id(c));
    }
    game.state.player1.waitroom.cards.clear();
    for &c in waitroom {
        game.state.player1.waitroom.cards.push(game.new_id(c));
    }

    let live = game.id("PL!-sd1-020-SD");
    game.add_to_hand(live);
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom.len(),
        "premise: seeded waitroom survives setup"
    );
    for _ in 0..5 {
        game.pass();
    }
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom.len(),
        "premise: seeded waitroom survives the main/active/energy/draw walk"
    );
    game.set_live_card(live);
    // Keep the main deck stocked: emptying it would refresh the waitroom into
    // the deck at live setup and erase the recovery fixture before the ability.
    game.pass();
    game.pass();
    game.state.recalculate_constants();
    (game, honoka)
}

fn waitroom_len(game: &TestGame) -> usize {
    game.state.player1.waitroom.cards.len()
}

#[test]
fn real_live_score_icon_grants_the_live_total_constant() {
    let (game, _) = walk(&[SCORE_ICON], &[]);
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        1,
        "with a real live stood up, the gained 常時 is scanned: +1 live total"
    );
}

#[test]
fn real_live_all_blade_icon_grants_all_heart_only() {
    let (game, honoka) = walk(&[BALL_ICON], &[]);
    assert_eq!(
        game.state.mods.get_heart_modifier(honoka, HeartColor::All),
        1,
        "全ブレード clause grants one ALL heart on the acting member"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "this clause is not the score one"
    );
}

#[test]
fn real_live_draw_icon_recovers_one_mus_card_and_nothing_else() {
    let (game, honoka) = walk(&[DRAW_ICON], &[RECOVERABLE]);
    assert_eq!(
        waitroom_len(&game),
        0,
        "the μ's card left the waitroom for hand"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "no score icon, so no live-total constant"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(honoka, HeartColor::All),
        0,
        "no all-blade icon, so no ALL heart"
    );
}

#[test]
fn real_live_icon_free_card_fires_no_clause() {
    let (game, _) = walk(&[NO_ICON], &[RECOVERABLE]);
    assert_eq!(game.state.mods.p1_constant_total_score_bonus, 0);
    assert_eq!(waitroom_len(&game), 1, "no recovery without a draw icon");
}
