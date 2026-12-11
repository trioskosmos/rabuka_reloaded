//! 三船栞子 `PL!N-bp5-010-R` ab#0 (ライブ成功時, idx 226 — Anniversary2026 QA):
//! surplus hearts 0 → live total +1; surplus ≥ 2 → live total −1
//! (floor 0); surplus exactly 1 → neither.
//!
//! Real winning-live walks (the pre-existing floor file drives
//! synthetic triggers and reads abilities.json directly). Observable:
//! the player-level constant bonus delta across the determination
//! pass, with the surplus snapshot asserted as a precondition so a
//! failed live can never pass vacuously.
//!
//! Pool arithmetic against `PL!S-pb1-022-L` (need heart04 ×3 +
//! heart0 ×3 = 6 consumed): surplus = P − 6. Shioriko prints 6
//! hearts (h04×3, h05, h06×2); each provider adds exactly 1.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const SHIORI: &str = "PL!N-bp5-010-R";
const LIVE: &str = "PL!S-pb1-022-L"; // score 2, need heart04 x3 + heart0 x3; own LS is tie-placement, no score modifier
const PROVIDER: &str = "PL!HS-bp2-004-R"; // prints exactly heart05 x1, blade 1
const FILLER: &str = "PL!-sd1-010-SD";

/// Walk to the victory-determination window with `providers` extra
/// single-heart members staged. Returns (shiori, providers).
fn walk_to_lvd(game: &mut TestGame, providers: usize) -> (i16, Vec<i16>) {
    fill_decks_default(game);
    let shiori = game.id(SHIORI);
    game.assert_card_identity(shiori, SHIORI);
    let mut staged = vec![shiori];
    for _ in 0..providers {
        let p = game.id(PROVIDER);
        game.assert_card_identity(p, PROVIDER);
        staged.push(p);
    }
    game.add_to_stage(MemberArea::LeftSide, shiori);
    if providers >= 1 {
        game.add_to_stage(MemberArea::Center, staged[1]);
    }
    if providers >= 2 {
        game.add_to_stage(MemberArea::RightSide, staged[2]);
    }

    // Yell seeds: heartless lives (strict blade-heart-free) so the
    // yell adds nothing to the pool. Blades: Shioriko 3 + 1/provider.
    let yell_n = 3 + providers;
    let seeds: Vec<i16> = (0..yell_n).map(|_| game.id("PL!-sd1-019-SD")).collect();
    for &id in &seeds {
        let c = game.db.get_card(id).unwrap();
        assert!(
            !c.has_blade_heart_strict(),
            "precondition: yell seed adds no hearts"
        );
    }
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in &seeds {
        game.state.player1.main_deck.cards.push(*id);
    }
    for _ in 0..35 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    {
        let p1 = &mut game.state.player1;
        p1.hand.cards.retain(|c| !seeds.contains(c));
        p1.main_deck.cards.retain(|c| !seeds.contains(c));
        for (i, id) in seeds.iter().enumerate() {
            p1.main_deck.cards.insert(i, *id);
        }
    }
    game.pass();
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    (shiori, staged)
}

fn settle(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "LiveSuccess chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Shioriko walk: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn shioriko_live_success_surplus_zero_grants_plus_one() {
    let mut game = TestGame::new(load_real_database());
    walk_to_lvd(&mut game, 0);
    let bonus_before = game.state.mods.p1_constant_total_score_bonus;

    game.pass();
    assert_eq!(
        game.state.self_live_surplus_count, 0,
        "precondition: pool 6 - heart0 need 6 = surplus 0 (snapshot populates at determination)"
    );
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live succeeded"
    );
    settle(&mut game);

    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus - bonus_before,
        1,
        "surplus 0: live total +1"
    );
}

#[test]
fn shioriko_live_success_surplus_one_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    walk_to_lvd(&mut game, 1);
    let bonus_before = game.state.mods.p1_constant_total_score_bonus;

    game.pass();
    assert_eq!(
        game.state.self_live_surplus_count, 1,
        "precondition: pool 7 - need 6 = surplus 1 (snapshot populates at determination)"
    );
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live succeeded"
    );
    settle(&mut game);

    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus - bonus_before,
        0,
        "surplus exactly 1: neither +1 (needs 0) nor -1 (needs >=2)"
    );
}

#[test]
fn shioriko_live_success_surplus_two_grants_minus_one() {
    let mut game = TestGame::new(load_real_database());
    walk_to_lvd(&mut game, 2);
    let bonus_before = game.state.mods.p1_constant_total_score_bonus;

    game.pass();
    assert_eq!(
        game.state.self_live_surplus_count, 2,
        "precondition: pool 8 - need 6 = surplus 2 (snapshot populates at determination)"
    );
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: the live succeeded"
    );
    settle(&mut game);

    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus - bonus_before,
        -1,
        "surplus >= 2: live total -1"
    );
}
