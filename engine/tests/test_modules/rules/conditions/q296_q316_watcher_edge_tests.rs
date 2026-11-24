//! Q296 / Q316 — two watcher/negation edges.
//!
//! Q296 — 平安名すみれ's 自動 watches 「自分のカードの効果によって…エネルギーが
//! 置かれたとき」. Placing energy in the ordinary ENERGY phase is NOT a card
//! effect, so it must not trigger (no draw, no heart02).
//!
//! Q316 — two copies of 南ことり negate an opponent member's ライブ成功時 ability.
//! Negating an already-negated ability does nothing, so the second copy does not
//! satisfy 「無効にした場合」 and gains no heart03.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::{AbilityTrigger, Phase};

const SUMIRE: &str = "PL!SP-bp5-004-R＋";
const KOTORI: &str = "PL!-pb2-003-R";
const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "PL!-PR-019-PR";

fn base_game() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let f = game.new_id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
    game
}

#[test]
fn q296_energy_phase_placement_does_not_fire_the_energy_watcher() {
    let mut game = base_game();
    let sumire = game.id(SUMIRE);
    game.assert_card_identity(sumire, SUMIRE);
    game.state.player1.stage.stage = [sumire, -1, -1];
    let hand0 = game.state.player1.hand.cards.len();
    let hearts0 = game.state.mods.get_heart_modifier(sumire, HeartColor::Heart02);

    // The energy phase places an energy by rule, not by a card effect.
    game.state.current_phase = Phase::Energy;
    game.state.player1.energy_zone.cards.push(game.id(ENERGY));
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(game.state.player1.hand.cards.len(), hand0, "no draw");
    assert_eq!(
        game.state.mods.get_heart_modifier(sumire, HeartColor::Heart02),
        hearts0,
        "no heart02 — the watcher's 「自分のカードの効果によって」 gate is false"
    );
}

#[test]
fn q316_negating_an_already_negated_ability_gains_no_second_heart() {
    let mut game = base_game();
    let k1 = game.new_id(KOTORI);
    let k2 = game.new_id(KOTORI);
    let target = game.id("PL!-bp6-001-P"); // opponent member with a ライブ成功時 ability
    game.state.player1.stage.stage = [k1, k2, -1];
    game.state.player2.stage.stage = [target, -1, -1];

    let fire = |game: &mut TestGame, id: i16| {
        let card = game.db.get_card(id).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
            .expect("ことり prints ライブ開始時");
        game.state.trigger_auto_ability(
            format!("{}_{}", card.card_no, ab.full_text),
            AbilityTrigger::LiveStart,
            game.state.player1.id.clone(),
            Some(card.card_no.to_string()),
            Some(id),
            None,
            None,
        );
        game.state.activating_card = Some(id);
        game.state.process_pending_auto_abilities("p1");
        // Select the same opponent member for both copies.
        loop {
            match game.state.get_pending_choice().cloned() {
                Some(Choice::SelectCard { .. }) => game.select_indices(&[0]),
                Some(Choice::SelectAutoAbility { .. }) => game.select_indices(&[]),
                None => break,
                other => panic!("unexpected prompt: {other:?}"),
            }
        }
    };
    fire(&mut game, k1);
    fire(&mut game, k2);

    let total = |id| {
        [
            HeartColor::Heart01, HeartColor::Heart02, HeartColor::Heart03,
            HeartColor::Heart04, HeartColor::Heart05, HeartColor::Heart06,
        ]
        .iter()
        .map(|&c| game.state.mods.get_heart_modifier(id, c))
        .sum::<i16>()
    };
    let hearts1 = total(k1);
    let hearts2 = total(k2);
    assert_eq!(hearts1, 1, "the first negation satisfies 「無効にした場合」 → one heart");
    assert_eq!(
        hearts2, 0,
        "Q316: the second copy negates an already-negated ability, so it gains nothing"
    );
}
