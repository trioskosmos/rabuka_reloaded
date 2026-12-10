//! 宮下 愛 `PL!N-pb1-005-R` (自動・ターン1回)
//!
//! 自分のステージにコスト10のメンバーが登場したとき、カードを1枚引く。
//!
//! 「登場したとき」 is an EVENT trigger: the subject is the member that just
//! arrived, not "any member of that cost that happens to be on the stage".
//! `evaluate_appearance_stage` used to gate a `cost_limit` (and a bare
//! `card_type`) against the stage CONTENTS, so once one cost-10 member was
//! standing anywhere on the stage the watcher fired on every later appearance
//! of any cost — a cost-2 debut included.
//!
//! Found in `audit_b11` (`6PHHJ` game 2, turn 3): 三船栞子 `PL!N-pb1-010-R`
//! (cost 10) arrived on p2's stage, then 鬼塚夏美 `PL!SP-sd1-020-SD` (cost 2)
//! arrived and 愛's watcher was armed again — only the ターン1回 gate kept the
//! engine honest.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const AYA: &str = "PL!N-pb1-005-R";
/// エマ・ヴェルデ, cost 10 — the only card the watcher is allowed to react to.
/// Her only ability is 起動, so her arrival raises no prompt of its own and the
/// hand count after the play is the watcher's verdict alone.
const COST_TEN: &str = "PL!N-bp5-008-R";
/// 鬼塚夏美, cost 2 — an arrival the watcher must ignore.
const NATSUMI: &str = "PL!SP-sd1-020-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();
    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        let f = game.new_id(NATSUMI);
        game.state.player1.main_deck.cards.push(f);
    }
    game.give_energy(20);
    game
}

/// Put `card` on the stage WITHOUT playing it, then forget every appearance
/// record. The card is now "has been standing there since an earlier turn",
/// which is exactly the board that used to leak through the cost gate.
fn place_from_a_previous_turn(game: &mut TestGame, card: i16, slot: usize) {
    game.state.player1.stage.stage[slot] = card;
    game.state.recently_appeared_cards.clear();
    game.state.cards_appeared_this_turn.clear();
}

#[test]
fn a_cost_two_arrival_does_not_fire_the_cost_ten_watcher() {
    let mut game = setup();
    let aya = game.id(AYA);
    game.assert_card_identity(aya, AYA);
    let shioriko = game.id(COST_TEN);
    game.assert_card_identity(shioriko, COST_TEN);

    place_from_a_previous_turn(&mut game, aya, 0);
    place_from_a_previous_turn(&mut game, shioriko, 1);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "precondition: hand starts empty"
    );

    // A cost-2 member arrives. Nothing that appeared matches コスト10.
    let natsumi = game.id(NATSUMI);
    game.state.player1.hand.cards.push(natsumi);
    game.play_to_stage(natsumi, MemberArea::RightSide);
    // Drive the 自動 scan explicitly (scanner token + real dispatch).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        game.state.player1.stage.stage.contains(&natsumi),
        "precondition: the cost-2 member really arrived"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "コスト10のメンバーは登場していない — a cost-10 member standing on the \
         stage from an earlier turn is not a 「登場」"
    );
}

/// Positive control: when a cost-10 member actually arrives, the watcher draws.
#[test]
fn a_cost_ten_arrival_fires_the_watcher() {
    let mut game = setup();
    let aya = game.id(AYA);
    game.assert_card_identity(aya, AYA);

    place_from_a_previous_turn(&mut game, aya, 0);
    assert_eq!(game.state.player1.hand.cards.len(), 0);

    let shioriko = game.id(COST_TEN);
    game.state.player1.hand.cards.push(shioriko);
    game.play_to_stage(shioriko, MemberArea::Center);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert!(
        game.state.player1.stage.stage.contains(&shioriko),
        "precondition: the cost-10 member really arrived"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "自分のステージにコスト10のメンバーが登場したとき、カードを1枚引く"
    );
}
