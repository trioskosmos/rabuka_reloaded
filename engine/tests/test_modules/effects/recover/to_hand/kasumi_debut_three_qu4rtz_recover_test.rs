//! 中須かすみ `PL!N-bp7-002-P` 登場 (idx 464):
//! 「自分のステージに『QU4RTZ』のメンバーが3人以上いる場合、自分の控え室から
//! カードを1枚手札に加える。」
//!
//! Real debuts (`play_to_stage`, cycle 78). Condition counts staged QU4RTZ
//! members at debut resolution — Kasumi herself is QU4RTZ, so she counts
//! toward the 3 (2 peers + herself fires; 1 peer + herself does not).
//! Branches: fire (recover any waitroom card), boundary below (2 total),
//! wrong-group staging does not count, revocation shape via 2-peer+self.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KASUMI: &str = "PL!N-bp7-002-P"; // cost 13, QU4RTZ
const PEER: &str = "PL!N-PR-004-PR"; // 中須かすみ QU4RTZ cost 4
const NONQUARTZ: &str = "PL!-sd1-010-SD"; // μ's filler member

fn setup(game: &mut TestGame, staged: &[&str]) -> (i16, Vec<i16>) {
    fill_decks_default(game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    assert_eq!(
        game.db.get_card(kasumi).and_then(|c| c.cost),
        Some(13),
        "fixture: Kasumi printed cost 13"
    );
    game.assert_card_in_group(kasumi, "QU4RTZ", "fixture: Kasumi is QU4RTZ");
    game.add_to_hand(kasumi);
    game.give_energy(20);
    let mut staged_ids = Vec::new();
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in staged.iter().enumerate() {
        let id = game.new_id(no);
        game.add_to_stage(areas[i], id);
        staged_ids.push(id);
    }
    (kasumi, staged_ids)
}

#[test]
fn kasumi_debut_with_three_qu4rtz_total_recovers_waitroom_card() {
    let mut game = TestGame::new(load_real_database());
    // 2 QU4RTZ peers staged + Kasumi herself = 3 → condition met.
    let (kasumi, _peers) = setup(&mut game, &[PEER, PEER]);
    let target = game.new_id(NONQUARTZ);
    game.add_to_discard(target);

    game.play_to_stage(kasumi, MemberArea::Center);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        game.state.player1.hand.cards.contains(&target),
        "condition met: waitroom card recovered to hand"
    );
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], kasumi);
}

#[test]
fn kasumi_debut_with_two_qu4rtz_total_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    // 1 QU4RTZ peer + Kasumi herself = 2 < 3 → no fire, no prompt.
    let (kasumi, _peers) = setup(&mut game, &[PEER]);
    let target = game.new_id(NONQUARTZ);
    game.add_to_discard(target);

    game.play_to_stage(kasumi, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&target),
        "below threshold: target stays in the waitroom"
    );
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], kasumi);
}

#[test]
fn kasumi_debut_non_qu4rtz_peers_do_not_count() {
    let mut game = TestGame::new(load_real_database());
    // 2 non-QU4RTZ staged + Kasumi = still only 1 QU4RTZ → no fire.
    let (kasumi, _peers) = setup(&mut game, &[NONQUARTZ, NONQUARTZ]);
    let target = game.new_id(NONQUARTZ);
    game.add_to_discard(target);

    game.play_to_stage(kasumi, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&target),
        "non-QU4RTZ peers don't count toward the 3"
    );
}
