//! Guilty Night, Guilty Kiss! `PL!S-bp7-025-L` ab#0 — ライブ成功時 choice:
//!   ・相手のステージにいるコスト4以下のメンバーを2人までウェイトにする。
//!     そのメンバーは次のターンのアクティブフェイズにアクティブしない。
//!   ・カードを1枚引く。
//!
//! Previously the only mention of this card in the suite was a
//! stage-assignment tautology (deleted in D20); neither printed option
//! was ever driven. Both branches are driven here through the real
//! LiveSuccess trigger.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const GUILTY_NIGHT: &str = "PL!S-bp7-025-L";
const CHEAP_A: &str = "PL!-sd1-010-SD"; // cost 4 — waitable
const CHEAP_B: &str = "PL!SP-bp5-014-N"; // cost 2 — waitable
const EXPENSIVE: &str = "PL!S-bp2-004-R"; // Dia, cost 11 — never waitable by this text

fn setup_guilty_night(game: &mut TestGame) -> i16 {
    let guilty = game.id(GUILTY_NIGHT);
    game.assert_card_identity(guilty, GUILTY_NIGHT);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(game, filler);
    game.state.player1.live_card_zone.cards.push(guilty);
    guilty
}

fn stage_opponent(game: &mut TestGame) -> (i16, i16, i16) {
    let a = game.id(CHEAP_A);
    let b = game.id(CHEAP_B);
    let expensive = game.id(EXPENSIVE);
    // Pin the printed costs the filter keys on — a fixture swap to a
    // cost>4 "cheap" member silently invalidates the eligible asserts.
    game.assert_card_cost(a, 4);
    game.assert_card_cost(b, 2);
    game.assert_card_cost(expensive, 11);
    game.state.player2.stage.stage = [a, b, expensive];
    (a, b, expensive)
}

#[test]
fn guilty_night_waits_up_to_two_cheap_opponents() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let guilty = setup_guilty_night(&mut game);
    let (a, b, expensive) = stage_opponent(&mut game);

    fire_trigger(
        &mut game,
        guilty,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(game.has_pending_choice(), "the printed choice is presented");
    game.select_option(0); // wait up to 2 cheap opponents

    // Wait selection over opponent stage, cost<=4 filter: exactly the two
    // cheap members are eligible.
    let choice = game
        .state
        .get_pending_choice()
        .cloned()
        .expect("wait option must prompt for its members");
    match &choice {
        rabuka_engine::ability::types::Choice::SelectCard { filtered_indices, .. } => {
            assert_eq!(
                filtered_indices.as_ref().map(|v| v.len()),
                Some(2),
                "only the two cost<=4 opponents are eligible"
            );
        }
        other => panic!("expected SelectCard wait pick, got {other:?}"),
    }
    game.select_indices(&[0, 1]);
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected trailing prompt kinds: {seen:?}"
    );

    assert_eq!(
        game.state.mods.get_orientation_modifier(a),
        Some("wait"),
        "first cheap opponent waited"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(b),
        Some("wait"),
        "second cheap opponent waited"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(expensive),
        Some("wait"),
        "cost>4 opponent is never waited by this text"
    );
    assert!(
        game.state.mods.is_delayed_cannot_active(a)
            && game.state.mods.is_delayed_cannot_active(b),
        "waited members carry the delayed cannot-activate restriction"
    );
    assert!(
        !game.state.mods.is_delayed_cannot_active(expensive),
        "the cost>4 member carries no delayed restriction"
    );
}

#[test]
fn guilty_night_draw_option_draws_one_and_waits_nobody() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let guilty = setup_guilty_night(&mut game);
    let (a, b, expensive) = stage_opponent(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    fire_trigger(
        &mut game,
        guilty,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(game.has_pending_choice(), "the printed choice is presented");
    game.select_option(1); // draw 1
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected trailing prompt kinds: {seen:?}"
    );

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "the draw option puts exactly one card in hand"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "the deck paid for the drawn card"
    );
    for member in [a, b, expensive] {
        assert_ne!(
            game.state.mods.get_orientation_modifier(member),
            Some("wait"),
            "draw option waits nobody"
        );
    }
}

#[test]
fn guilty_night_wait_offers_only_the_one_cheap_opponent() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let guilty = setup_guilty_night(&mut game);
    let cheap = game.id(CHEAP_A);
    let expensive = game.id(EXPENSIVE);
    game.assert_card_cost(cheap, 4);
    game.assert_card_cost(expensive, 11);
    game.state.player2.stage.stage = [cheap, expensive, -1];

    fire_trigger(
        &mut game,
        guilty,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(game.has_pending_choice(), "the printed choice is presented");
    game.select_option(0);

    let choice = game
        .state
        .get_pending_choice()
        .cloned()
        .expect("wait option must prompt for its member");
    match &choice {
        rabuka_engine::ability::types::Choice::SelectCard { filtered_indices, .. } => {
            assert_eq!(
                filtered_indices.as_ref().map(|v| v.len()),
                Some(1),
                "only the single cost<=4 opponent is eligible (2まで means up to)"
            );
        }
        other => panic!("expected SelectCard wait pick, got {other:?}"),
    }
    game.select_indices(&[0]);
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected trailing prompt kinds: {seen:?}"
    );

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait"),
        "the one cheap opponent is waited"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(expensive),
        Some("wait"),
        "the cost>4 opponent is not waitable"
    );
}
