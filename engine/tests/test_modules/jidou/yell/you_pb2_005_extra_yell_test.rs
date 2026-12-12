//! 渡辺 曜 `PL!S-pb2-005-PP` ab#0 (自動 ターン1回, idx 593 — PBLS02 QA):
//! when you yell, if an 『Aqours』 live card is among the cards
//! revealed by that yell, yell 2 additional cards.
//!
//! Fixture idiom follows the certified natsumi yell-watcher tests:
//! seed the revealed pool, mark the yell occurred, then run the real
//! auto-ability scan/process for p1.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-005-PP";
const AQ_LIVE: &str = "PL!S-sd1-020-SD";
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const AQ_MEMBER: &str = "PL!S-pb2-001-R";
const FILLER: &str = "PL!-sd1-013-SD";

fn setup(game: &mut TestGame, revealed_nos: &[&str]) -> i16 {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    for no in revealed_nos {
        game.state.push_revealed_card(
            game.new_id(no),
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }
    you
}

fn fire_yell(game: &mut TestGame) {
    game.state.yell_occurred = true;
    game.state.trigger_auto_abilities_for_player("p1");
    game.state.process_pending_auto_abilities("p1");
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn you_pb2_005_aqours_live_reveal_adds_two_yell_turn_limit() {
    let mut game = TestGame::new(load_real_database());
    setup(&mut game, &[AQ_LIVE, FILLER]);
    game.assert_card_in_group(
        *game.state.revealed_cards.first().unwrap(),
        "Aqours",
        "revealed seed is an Aqours live",
    );
    assert_eq!(game.state.revealed_cards.len(), 2, "fixture: 2 revealed");
    let deck_before = game.state.player1.main_deck.cards.clone();
    assert_eq!(deck_before.len(), 40, "fixture: default deck size");

    fire_yell(&mut game);
    assert_eq!(
        game.state.revealed_cards.len(),
        4,
        "triggering yell (2) + exactly 2 additional yell cards = 4 revealed"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        38,
        "the 2 additional yell cards came off the deck top"
    );
    assert!(
        game.state.revealed_cards.contains(&deck_before[0])
            && game.state.revealed_cards.contains(&deck_before[1]),
        "additional revealed cards are the deck's top two, by identity"
    );

    // Turn-1 limit: a second yell this turn adds nothing.
    game.state.yell_occurred = true;
    game.state.trigger_auto_abilities_for_player("p1");
    game.state.process_pending_auto_abilities("p1");
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.revealed_cards.len(),
        4,
        "ターン1回: second yell same turn adds no cards"
    );

    // Turn-limit keying: exhausted this turn, re-armed next turn. (A
    // synthetic re-fire through the event scan cannot reproduce a real
    // next-turn yell's fresh event batch — the scan's batch guard
    // dedupes it — so the re-arm is pinned at the turn-keyed limit API
    // the scan itself consults.)
    let you_id = game.state.player1.stage.stage[1];
    assert!(
        !game.state.ability_has_remaining_uses(you_id, 0),
        "ターン1回： no remaining uses this turn"
    );
    game.state.turn_number += 1;
    assert!(
        game.state.ability_has_remaining_uses(you_id, 0),
        "ターン1回 re-arms on the next turn (turn-keyed limit)"
    );
}

#[test]
fn you_pb2_005_aqours_live_not_first_in_reveal_still_extras() {
    let mut game = TestGame::new(load_real_database());
    // Aqours live is the SECOND revealed card: the gate is "among the
    // reveals" (中に…がある), not first-position.
    setup(&mut game, &[FILLER, AQ_LIVE]);
    let live_id = game.state.revealed_cards[1];
    game.assert_card_identity(live_id, AQ_LIVE);
    game.assert_card_in_group(live_id, "Aqours", "second revealed is an Aqours live");
    assert_eq!(game.state.revealed_cards.len(), 2, "fixture: 2 revealed");

    fire_yell(&mut game);
    assert_eq!(
        game.state.revealed_cards.len(),
        4,
        "Aqours live anywhere among reveals -> +2 yell"
    );
}

#[test]
fn you_pb2_005_no_aqours_live_in_reveal_adds_nothing() {
    let mut game = TestGame::new(load_real_database());
    setup(&mut game, &[MUS_LIVE, FILLER]);
    game.assert_card_identity(game.state.revealed_cards[0], MUS_LIVE);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            game.state.revealed_cards[0],
            Some("Aqours")
        ),
        "precondition: revealed live is μ's, not Aqours"
    );

    fire_yell(&mut game);
    assert_eq!(
        game.state.revealed_cards.len(),
        2,
        "no Aqours live among reveals -> no additional yell"
    );
}

#[test]
fn you_pb2_005_aqours_member_in_reveal_adds_nothing() {
    let mut game = TestGame::new(load_real_database());
    setup(&mut game, &[AQ_MEMBER, FILLER]);
    let member_id = game.state.revealed_cards[0];
    game.assert_card_in_group(member_id, "Aqours", "revealed seed is an Aqours member");
    assert!(
        game.db.get_card(member_id).is_some_and(|c| c.is_member()),
        "precondition: revealed Aqours card is a member, not a live"
    );

    fire_yell(&mut game);
    assert_eq!(
        game.state.revealed_cards.len(),
        2,
        "Aqours MEMBER (not live) in reveals -> no additional yell (live_card leg)"
    );
}
