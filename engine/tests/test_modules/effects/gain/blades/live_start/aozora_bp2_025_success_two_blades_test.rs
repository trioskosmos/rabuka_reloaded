//! 青空Jumping Heart `PL!S-bp2-025-L` ab#0 (ライブ開始時, idx 946):
//! if your success live zone has 2+ cards, every member on your stage
//! gains 2 blades until live end.
//!
//! Real LiveStart walks (cycle 105): assertions read blade modifiers
//! right after LiveStart fires.

use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const AOZORA: &str = "PL!S-bp2-025-L";

fn walk_to_live_start(game: &mut TestGame, live: i16) {
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.pass();
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    // LiveStart enqueues a member pick; answer it (all offered members).
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => {
                let n = game.pending_choice_option_count().unwrap_or(1);
                game.select_indices(&(0..n).collect::<Vec<_>>());
            }
            Some("SelectAutoAbility") => game.select_indices(&[0]),
            Some("SelectTarget") => game.select_option(0),
            other => panic!("unexpected prompt in Aozora LiveStart: {other:?}"),
        }
    }
}

fn setup(game: &mut TestGame, success_count: usize) -> (i16, Vec<i16>) {
    fill_decks_default(game);
    let live = game.id(AOZORA);
    game.assert_card_identity(live, AOZORA);
    game.add_to_hand(live);
    for _ in 0..success_count {
        let s = game.id("PL!-sd1-019-SD");
        game.state.player1.success_live_card_zone.cards.push(s);
    }
    let m1 = game.id("PL!-sd1-010-SD");
    let m2 = game.id("PL!S-sd1-001-SD");
    game.add_to_stage(MemberArea::LeftSide, m1);
    game.add_to_stage(MemberArea::Center, m2);
    (live, vec![m1, m2])
}

#[test]
fn aozora_two_success_cards_grants_all_staged_two_blades() {
    let mut game = TestGame::new(load_real_database());
    let (live, members) = setup(&mut game, 2);

    walk_to_live_start(&mut game, live);

    for m in &members {
        assert_eq!(
            game.state.mods.get_blade_modifier(*m),
            2,
            "2+ success cards -> every staged member +2 blades"
        );
    }
}

#[test]
fn aozora_one_success_card_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (live, members) = setup(&mut game, 1);

    walk_to_live_start(&mut game, live);

    for m in &members {
        assert_eq!(
            game.state.mods.get_blade_modifier(*m),
            0,
            "1 success card -> condition unmet, no blades"
        );
    }
}
