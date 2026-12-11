//! 園田海未 `PL!-bp5-004-R＋` ab#1 (自動, idx 39 — Anniversary2026 QA):
//! 「自分のエールしたとき、エールにより公開された自分のカードの中に
//! ブレードハートを持たないメンバーカードが3枚以上ある場合、
//! ライブ終了時まで、{{icon_all}}を得る」.
//!
//! The sibling `blade_heartless_reveals_threshold_grants_all_heart_test`
//! pins the condition/threshold by hand-pushing cards into
//! `revealed_cards` and calling the trigger scan directly. This file
//! pins the same clause through a REAL yell: a seeded deck top, the
//! genuine performance phase, three revealed cards (Umi's blades = 3).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const UMI: &str = "PL!-bp5-004-R\u{ff0b}";
const LIVE: &str = "PL!-bp4-026-L"; // score 1, need h03+h06+h0x1, no abilities
const FILLER: &str = "PL!-sd1-010-SD";
/// Members WITHOUT a blade heart (audited by
/// `the_blade_heart_fixtures_are_what_the_clause_assumes`).
const NON_BLADE: [&str; 3] = ["PL!S-bp2-002-R", "PL!S-PR-013-PR", "PL!S-sd1-006-SD"];
/// Member WITH a blade heart (same audit).
const BLADE_HEART: &str = "PL!-pb1-014-R";

/// Stage Umi alone (blades 3 → the yell reveals exactly the top 3),
/// seed the deck top with `seeds`, and walk the real live through
/// performance — the yell resolves when performance is passed out of.
/// Returns Umi's instance id.
fn real_yell_walk(game: &mut TestGame, seeds: Vec<i16>) -> i16 {
    fill_decks_default(game);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in &seeds {
        game.state.player1.main_deck.cards.push(*id);
    }
    for _ in 0..38 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let umi = game.id(UMI);
    game.assert_card_identity(umi, UMI);
    game.add_to_stage(MemberArea::LeftSide, umi);

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);

    game.advance_to_phase(Phase::FirstAttackerPerformance);

    // Traversing to performance draws the deck top into the hand, so
    // the repair must happen HERE, immediately before the pass that
    // runs the yell: re-seat the three seeds at the deck front
    // (staging) so the yell reveals exactly them, in order.
    {
        let p1 = &mut game.state.player1;
        p1.hand.cards.retain(|c| !seeds.contains(c));
        p1.main_deck.cards.retain(|c| !seeds.contains(c));
        for (i, id) in seeds.iter().enumerate() {
            p1.main_deck.cards.insert(i, *id);
        }
    }

    game.pass();
    umi
}

fn settle_prompts(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "yell/自動 chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt after real yell: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

fn all_heart_modifier(game: &TestGame, umi: i16) -> i16 {
    game.state
        .mods
        .get_heart_modifier(umi, rabuka_engine::card::HeartColor::All)
}

#[test]
fn real_yell_three_non_blade_members_grants_umi_all_heart() {
    let mut game = TestGame::new(load_real_database());
    let seeds: Vec<i16> = NON_BLADE.iter().map(|no| game.id(no)).collect();
    for &id in &seeds {
        let card = game.db.get_card(id).unwrap();
        assert!(
            !card.has_blade_heart(),
            "precondition: seed must lack a blade heart"
        );
    }
    let umi = real_yell_walk(&mut game, seeds);
    settle_prompts(&mut game);

    assert_eq!(
        all_heart_modifier(&game, umi),
        1,
        "3 non-blade-heart members among the yell reveals: Umi gains {{icon_all}} until live end"
    );
}

#[test]
fn real_yell_three_blade_heart_members_grants_no_all_heart() {
    let mut game = TestGame::new(load_real_database());
    let seeds: Vec<i16> = (0..3).map(|_| game.id(BLADE_HEART)).collect();
    for &id in &seeds {
        let card = game.db.get_card(id).unwrap();
        assert!(
            card.has_blade_heart(),
            "precondition: seed must carry a blade heart"
        );
    }
    let umi = real_yell_walk(&mut game, seeds);
    settle_prompts(&mut game);

    assert_eq!(
        all_heart_modifier(&game, umi),
        0,
        "all 3 revealed members carry blade hearts: the NOT-filter qualifies none"
    );
}
