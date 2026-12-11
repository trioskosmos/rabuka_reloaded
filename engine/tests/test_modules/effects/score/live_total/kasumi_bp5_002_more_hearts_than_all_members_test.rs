//! 中須かすみ `PL!N-bp5-002-R` ab#0 (常時, idx 219 — Anniversary2026 QA):
//! 「自分と相手のステージの中で、このメンバーがほかのすべての
//! メンバーより多くのハートを持つかぎり、ライブの合計スコアを+1する」
//! — while Kasumi has strictly more hearts than EVERY other member on
//! BOTH stages, live total score +1.
//!
//! Kasumi's printed hearts: heart03×3 + heart04×1 + heart05×1 +
//! heart06×1 = 6 total.

use crate::helpers::*;

const KASUMI: &str = "PL!N-bp5-002-R"; // 6 printed hearts
const FEWER: &str = "PL!-sd1-010-SD"; // fewer hearts than Kasumi
const EQUAL6: &str = "PL!-bp5-004-R\u{ff0b}"; // 園田海未: 2+2+2 = 6 printed hearts
const MORE7: &str = "PL!S-sd1-001-SD"; // 高海千歌: 3+2+2 = 7 printed hearts

fn total_hearts(game: &TestGame, card_no: &str) -> u32 {
    let id = game.id(card_no);
    game.db
        .get_card(id)
        .and_then(|c| c.base_heart.as_ref())
        .map(|b| b.hearts.values_sum() as u32)
        .unwrap_or(0)
}

fn bonus(game: &TestGame) -> i16 {
    game.state.mods.p1_constant_total_score_bonus
}

fn stage(
    game: &mut TestGame,
    kasumi: i16,
    own_others: Vec<i16>,
    opp_others: Vec<i16>,
) {
    let mut own = [-1i16; 3];
    own[0] = kasumi;
    for (i, &m) in own_others.iter().enumerate() {
        own[i + 1] = m;
    }
    game.state.player1.stage.stage = own;
    let mut opp = [-1i16; 3];
    for (i, &m) in opp_others.iter().enumerate() {
        opp[i] = m;
    }
    game.state.player2.stage.stage = opp;
    game.state.recalculate_constants();
}

#[test]
fn kasumi_bonus_when_every_other_member_has_fewer_hearts() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    assert_eq!(total_hearts(&game, KASUMI), 6, "fixture: Kasumi prints 6 hearts");
    let fewer_own = game.id(FEWER);
    let fewer_opp = game.id(FEWER);
    assert!(
        total_hearts(&game, FEWER) < 6,
        "fixture: the filler prints fewer than 6 hearts"
    );

    stage(&mut game, kasumi, vec![fewer_own], vec![fewer_opp]);

    assert_eq!(
        bonus(&game),
        1,
        "strictly more hearts than every other member on both stages: +1 live total"
    );
}

#[test]
fn kasumi_no_bonus_when_another_member_ties_her_hearts() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    let equal = game.id(EQUAL6);
    game.assert_card_identity(equal, EQUAL6);
    assert_eq!(total_hearts(&game, EQUAL6), 6, "fixture: Umi prints exactly 6 hearts");

    stage(&mut game, kasumi, vec![equal], vec![]);

    assert_eq!(
        bonus(&game),
        0,
        "tied at 6: NOT strictly more — no bonus (own stage)"
    );
}

#[test]
fn kasumi_no_bonus_when_opponent_member_has_more_hearts() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    let more = game.id(MORE7);
    game.assert_card_identity(more, MORE7);
    assert_eq!(total_hearts(&game, MORE7), 7, "fixture: Chika prints 7 hearts");

    stage(&mut game, kasumi, vec![], vec![more]);

    assert_eq!(
        bonus(&game),
        0,
        "opponent member with 7 > 6 hearts breaks 「ほかのすべて」 (both stages)"
    );
}

#[test]
fn kasumi_alone_on_stage_bonus_state_pinned() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);

    stage(&mut game, kasumi, vec![], vec![]);

    // No other members exist: "more than every other member" over an
    // empty comparison set. Pins the engine's vacuous-truth reading.
    assert_eq!(
        bonus(&game),
        1,
        "alone: universal over the empty set holds -> +1 (pinned engine semantics)"
    );
}

#[test]
fn kasumi_bonus_revokes_when_a_peer_reaches_her_hearts() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    let fewer = game.id(FEWER);
    let equal = game.id(EQUAL6);

    stage(&mut game, kasumi, vec![fewer], vec![]);
    assert_eq!(bonus(&game), 1, "precondition: bonus on with a weaker peer");

    stage(&mut game, kasumi, vec![equal], vec![]);
    assert_eq!(
        bonus(&game),
        0,
        "peer reaches 6 hearts: 「かぎり」 revokes the bonus"
    );
}

/// Effective-hearts reading (idx 219, Anniversary2026 QA): the
/// comparison counts printed hearts PLUS heart modifiers — a peer
/// printed at 1 heart but granted +6 effective hearts (7 total)
/// breaks Kasumi's strict-greater claim.
#[test]
fn kasumi_peer_with_granted_hearts_breaks_bonus() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    let peer = game.id(FEWER);

    stage(&mut game, kasumi, vec![peer], vec![]);
    assert_eq!(bonus(&game), 1, "precondition: bonus on against the printed-1 peer");

    game.state
        .mods
        .add_heart_modifier(peer, rabuka_engine::card::HeartColor::Heart01, 6);
    game.state.recalculate_constants();

    assert_eq!(
        bonus(&game),
        0,
        "peer effective hearts 1+6=7 > Kasumi 6: bonus revoked (effective, not printed, hearts count)"
    );
}
