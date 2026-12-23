use crate::helpers::*;

/// 僕らのLIVE 君とのLIFE `PL!-bp3-019-L` ab#0 (ライブ開始時):
///   自分のライブ中の『μ's』のカードが2枚以上ある場合、このカードのスコアを＋１する。
///
/// The condition reads MY live card zone, counts only 『μ's』 cards, and the
/// reward lands on this card's own score. Each case pins the boundary from one
/// side: one card is short, two qualify, a non-μ's second card does not count,
/// and the opponent's zone is not read.
const BOKURA: &str = "PL!-bp3-019-L";
/// Two different μ's lives.
const MUS_LIVE_A: &str = "PL!-bp3-024-L"; // 夏色えがおで1,2,Jump!
const MUS_LIVE_B: &str = "PL!-bp4-020-L"; // Love wing bell
/// Aqours, not μ's.
const AQOURS_LIVE: &str = "PL!S-bp2-020-L";

fn score_modifier(mine: &[&str], opponents: &[&str]) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(BOKURA);
    game.assert_card_identity(me, BOKURA);
    // The live card's ability is fired directly; staging it gives the trigger a
    // real source, exactly like the other live-card ability tests.
    game.state.player1.stage.stage = [me, -1, -1];
    for no in mine {
        let id = game.id(no);
        game.assert_card_in_group(id, "μ's", no);
        game.state.player1.live_card_zone.cards.push(id);
    }
    for no in opponents {
        let id = game.id(no);
        game.assert_card_in_group(id, "μ's", no);
        game.state.player2.live_card_zone.cards.push(id);
    }

    fire_live_start(&mut game, me);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    game.state.mods.get_score_modifier(me)
}

/// One μ's card is below 「2枚以上」.
#[test]
fn one_mus_live_in_zone_scores_zero() {
    assert_eq!(
        score_modifier(&[MUS_LIVE_A], &[]),
        0,
        "1 μ's live is one short of the printed 2"
    );
}

/// Exactly two μ's cards satisfy the gate.
#[test]
fn two_mus_lives_in_zone_score_one() {
    assert_eq!(
        score_modifier(&[MUS_LIVE_A, MUS_LIVE_B], &[]),
        1,
        "2 μ's lives → このカードのスコア＋１"
    );
}

/// Two cards in the zone, but only one is μ's: the group filter must reject the
/// Aqours live rather than counting every card.
#[test]
fn mus_plus_non_mus_live_scores_zero() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(BOKURA);
    game.assert_card_identity(me, BOKURA);
    game.state.player1.stage.stage = [me, -1, -1];
    let mus = game.id(MUS_LIVE_A);
    game.assert_card_in_group(mus, "μ's", MUS_LIVE_A);
    let aqours = game.id(AQOURS_LIVE);
    game.assert_card_in_group(aqours, "Aqours", AQOURS_LIVE);
    game.state.player1.live_card_zone.cards.push(mus);
    game.state.player1.live_card_zone.cards.push(aqours);

    fire_live_start(&mut game, me);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(me),
        0,
        "one μ's + one Aqours is still only one μ's card"
    );
}

/// The condition targets `self`: two μ's lives in the OPPONENT's live zone do
/// not satisfy my gate.
#[test]
fn opponent_mus_lives_do_not_score() {
    assert_eq!(
        score_modifier(&[], &[MUS_LIVE_A, MUS_LIVE_B]),
        0,
        "the condition reads MY live card zone"
    );
}
