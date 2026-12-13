use crate::helpers::*;
use rabuka_engine::game_state::RevealType;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!N-sd1-010-SD";

#[test]
fn pl_sp_pr_018_pr_seven_liella_reveals_add_one_energy_on_live_success() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!SP-PR-018-PR");
    game.state.player1.stage.stage[1] = me;
    game.give_energy(5);
    fill_energy_deck(&mut game, 0, 3);
    let zone_before = game.state.player1.energy_zone.cards.len();
    game.state.clear_revealed_cards();
    for _ in 0..7 {
        game.state.push_revealed_card(game.new_id("PL!SP-bp1-026-L"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    game.state.push_revealed_card(filler, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard"]);
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 1,
        ">=7 Liella! reveals -> energy placed from the deck"
    );
}

#[test]
fn pl_sp_pr_018_pr_six_liella_reveals_add_no_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!SP-PR-018-PR");
    game.state.player1.stage.stage[1] = me;
    game.give_energy(5);
    fill_energy_deck(&mut game, 0, 3);
    let zone_before = game.state.player1.energy_zone.cards.len();
    game.state.clear_revealed_cards();
    for _ in 0..6 {
        game.state.push_revealed_card(
            game.new_id("PL!SP-bp1-026-L"),
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }
    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard"]);
        game.select_indices(&[0]);
    }
    assert_eq!(game.state.player1.energy_zone.cards.len(), zone_before);
}

#[test]
fn pl_sp_pr_018_pr_opponents_liella_reveals_add_no_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!SP-PR-018-PR");
    game.state.player1.stage.stage[1] = me;
    game.give_energy(5);
    fill_energy_deck(&mut game, 0, 3);
    let zone_before = game.state.player1.energy_zone.cards.len();
    game.state.clear_revealed_cards();
    // 「エールによって公開された自分のカードの中に」— at LiveVictoryDetermination
    // the pool holds BOTH performers' reveals, each tagged with its performer's
    // seat (phases.rs:437-439). The opponent's seven Liella! cards must not
    // count toward 自分の; p1 revealed one card, and it is not a Liella!.
    game.state
        .push_revealed_card(filler, None, false, Some(0), RevealType::Yell);
    for _ in 0..7 {
        let opp = game.new_id("PL!SP-bp1-026-L");
        game.state
            .push_revealed_card(opp, None, false, Some(1), RevealType::Yell);
    }
    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "相手のエール公開分は「自分のカード」に数えない — 7枚 Liella! でもエネルギーは置かれない"
    );
}
