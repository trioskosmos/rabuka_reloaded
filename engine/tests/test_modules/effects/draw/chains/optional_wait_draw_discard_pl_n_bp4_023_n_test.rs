use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

/// Negative half, named explicitly: 「ウェイトにしてもよい」 is optional, so
/// declining it must leave the hand and every stage member untouched.
#[test]
fn pl_n_bp4_023_n_declined_wait_draws_and_discards_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp4-023-N");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.add_to_stage(MemberArea::Center, mia);
    let niji = game.id("PL!N-PR-019-PR");
    game.add_to_stage(MemberArea::LeftSide, niji);
    game.add_to_hand(game.id("PL!N-PR-012-PR"));
    let hand0 = game.state.player1.hand.cards.clone();

    fire_trigger(&mut game, mia, AbilityTrigger::Debut, "登場");
    assert!(game.has_pending_choice(), "optional cost offer expected");
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(0), // Skip
        Some("SelectCard") => game.select_indices(&[]),
        other => panic!("unexpected {other:?}"),
    }
    game.state.process_pending_auto_abilities("player1");

    assert_eq!(game.state.player1.hand.cards, hand0, "no draw and no discard");
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji),
        None,
        "no member was waited"
    );
}

#[test]
fn pl_n_bp4_023_n_optional_member_wait_gates_draw_discard() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.id("PL!N-bp4-023-N");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.add_to_stage(MemberArea::Center, mia);
    let niji = game.id("PL!N-PR-019-PR");
    game.add_to_stage(MemberArea::LeftSide, niji);
    let keep = game.id("PL!N-PR-012-PR");
    game.add_to_hand(keep);
    let hand_before = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, mia, AbilityTrigger::Debut, "登場");
    assert!(
        game.has_pending_choice(),
        "optional wait-cost offer expected on debut"
    );
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(0),
        Some("SelectCard") => game.select_indices(&[]),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declined cost → no draw/discard"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji),
        None,
        "member untouched when declined"
    );
    let sacrifice = game.new_id(FILLER);
    game.add_to_hand(sacrifice);
    fire_trigger(&mut game, mia, AbilityTrigger::Debut, "登場");
    assert!(game.has_pending_choice(), "cost offer expected");
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(1),
        Some("SelectCard") => game.select_indices(&[0]),
        other => panic!("unexpected {other:?}"),
    }
    for _ in 0..3 {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice() {
            rabuka_engine::ability::types::Choice::SelectCard { zone, .. } if zone == "stage" => {
                let idx = game
                    .state
                    .player1
                    .stage
                    .stage
                    .iter()
                    .position(|&c| c == niji)
                    .expect("Niji member still on stage");
                game.select_indices(&[idx]);
            }
            _ => {
                let idx = game
                    .state
                    .player1
                    .hand
                    .cards
                    .iter()
                    .position(|&c| c == sacrifice)
                    .unwrap_or(0);
                game.select_indices(&[idx]);
            }
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji),
        Some("wait"),
        "accepting waited the Niji member"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&sacrifice),
        "the discard step put the chosen card in the waitroom"
    );
    assert!(game.state.player1.hand.cards.contains(&keep));
}
