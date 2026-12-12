//! 津島善子 `PL!S-pb2-033-N` ab#0 (自動 ターン1回, idx 1046 — PBLS02 QA):
//! when you yell, if a live card is among the revealed cards, gain
//! heart05 x2 until end of live.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const YOSHIKO: &str = "PL!S-pb2-033-N";
const LIVE: &str = "PL!-sd1-020-SD";
const FILLER: &str = "PL!-sd1-013-SD";

fn setup(game: &mut TestGame, revealed_nos: &[&str]) -> i16 {
    fill_decks_default(game);
    let yoshi = game.id(YOSHIKO);
    game.assert_card_identity(yoshi, YOSHIKO);
    game.add_to_stage(MemberArea::Center, yoshi);
    for no in revealed_nos {
        game.state.push_revealed_card(
            game.new_id(no),
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }
    yoshi
}

fn fire_yell(game: &mut TestGame) {
    game.state.yell_occurred = true;
    game.state.trigger_auto_abilities_for_player("p1");
    game.state.process_pending_auto_abilities("p1");
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn yoshiko_pb2_033_live_in_reveal_gains_heart05x2_turn_limit() {
    let mut game = TestGame::new(load_real_database());
    let yoshi = setup(&mut game, &[LIVE, FILLER]);
    let live_id = game.state.revealed_cards[0];
    game.assert_card_identity(live_id, LIVE);
    assert!(
        game.db.get_card(live_id).is_some_and(|c| c.is_live()),
        "precondition: first revealed card is a live"
    );

    fire_yell(&mut game);
    assert_eq!(
        game.state.mods.get_heart_modifier(yoshi, HeartColor::Heart05),
        2,
        "live among reveals -> heart05 x2 until live end"
    );

    // ターン1回： a second yell this turn adds nothing more.
    fire_yell(&mut game);
    assert_eq!(
        game.state.mods.get_heart_modifier(yoshi, HeartColor::Heart05),
        2,
        "turn-1 limit: no double gain"
    );
}

#[test]
fn yoshiko_pb2_033_no_live_in_reveal_gains_nothing() {
    let mut game = TestGame::new(load_real_database());
    let yoshi = setup(&mut game, &[FILLER, FILLER]);

    fire_yell(&mut game);
    assert_eq!(
        game.state.mods.get_heart_modifier(yoshi, HeartColor::Heart05),
        0,
        "no live card among reveals — no gain"
    );
}
