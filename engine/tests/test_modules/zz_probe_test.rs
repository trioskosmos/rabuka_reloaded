use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

#[test]
fn probe_cl1_007_pay() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let maru = game.id("PL!S-cl1-007-CL");
    let cost_card = game.id("PL!S-sd1-019-SD");
    let top = [game.id("PL!S-sd1-001-SD"), game.id("PL!S-sd1-001-SD"), game.id("PL!S-sd1-001-SD")];
    let bottom = [game.id("PL!N-bp1-001-R"), game.id("PL!N-bp1-001-R"), game.id("PL!N-bp1-001-R")];
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.extend_from_slice(&top);
    game.state.player1.main_deck.cards.extend_from_slice(&bottom);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(cost_card);
    game.state.player1.stage.stage[1] = maru;
    fire_trigger(&mut game, maru, AbilityTrigger::LiveStart, "ライブ開始時");
    eprintln!("P7 pending={} type={:?}", game.has_pending_choice(), game.pending_choice_type());
    game.select_indices(&[0]);
    eprintln!("P7 after select: pending={}", game.has_pending_choice());
    game.drain_auto_ability_choices();
    eprintln!("P7 hand={:?} waitroom={:?} deck_len={} deck_last={:?}",
        game.state.player1.hand.cards, game.state.player1.waitroom.cards,
        game.state.player1.main_deck.cards.len(), game.state.player1.main_deck.cards.last());
    let pid = game.state.player1.id.clone();
    game.state.perform_cheer_check(&pid, 3).unwrap();
    let rev: Vec<i16> = game.state.resolution_zone.cards.iter().copied().collect();
    eprintln!("P7 revealed={:?} (bottom[0]={})", rev, bottom[0]);
}
