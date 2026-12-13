//! Tail of `joint_card_live_start_test.rs` (T6 split): bp6 trio section +
//! general multi-name identity checks. Assertions unchanged; shared
//! live-start advance helpers duplicated from that file.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;

// ─────────────────────────────────────────────────────────────
// Shared live-start advance helpers
// ─────────────────────────────────────────────────────────────
fn advance_to_live_start(game: &mut TestGame) {
    // From initial phase: pass 5 times to reach LiveCardSetP1
    game.pass(); // → ActivePhase
    game.pass(); // → EnergyPhase
    game.pass(); // → DrawPhase
    game.pass(); // → MainPhase
    game.pass(); // → LiveCardSetP1
                 // Then P1 sets live card via set_live_card() externally
}

fn finish_live_setup(game: &mut TestGame) {
    game.pass(); // LiveCardSetP1 → LiveCardSetP2
    game.pass(); // LiveCardSetP2 → LiveStart (triggers fire here)
}

// ─────────────────────────────────────────────────────────────
// bp6 — 南ことり＆黒澤ダイヤ＆徒町小鈴
// ライブ開始時: discard ANY NUMBER → gain 1 heart per distinct COLOR of discarded
// ─────────────────────────────────────────────────────────────

/// Discarding 2 cards of 2 different colors → gain 1 of each distinct color.
#[test]
fn test_bp6_live_start_two_distinct_colors_gain_two_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let joint = game.id("LL-bp6-001-R\u{ff0b}"); // 南ことり&黒澤ダイヤ&徒町小鈴
    let kotori = game.id("PL!-bp3-003-R"); // 南ことり — hearts: 01,03,06
    let dia = game.id("PL!S-sd1-004-SD"); // 黒澤ダイヤ — hearts: 02,04,05
    let live = game.id("PL!-sd1-010-SD");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = joint;
    game.add_to_hand(kotori);
    game.add_to_hand(dia);
    game.add_to_hand(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);

    advance_to_live_start(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    assert!(
        game.has_pending_choice(),
        "bp6 should prompt for any-number discard"
    );

    // Discard both cards
    game.try_select_indices(&[0, 1]).unwrap();
    game.select_indices(&[]); // skip re-prompt, finalize

    assert!(
        !game.has_pending_choice(),
        "bp6 should resolve after selection"
    );

    // kotori: heart01, heart03, heart06
    // dia: heart02, heart04, heart05
    // Combined distinct colors: 01+02+03+04+05+06 = 6
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart01),
        1,
        "Heart01 from kotori"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart02),
        1,
        "Heart02 from dia"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart03),
        1,
        "Heart03 from kotori"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart04),
        1,
        "Heart04 from dia"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart05),
        1,
        "Heart05 from dia"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(joint, HeartColor::Heart06),
        1,
        "Heart06 from kotori"
    );
}

/// Discarding 2 cards of the SAME color → only 1 heart gained (deduplication).
#[test]
fn test_bp6_live_start_same_color_deduplicates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let joint = game.id("LL-bp6-001-R\u{ff0b}");
    let live = game.id("PL!-sd1-010-SD");
    let filler = game.new_id("PL!-sd1-010-SD");

    // Use two copies of the same card (same colors guaranteed)
    let kotori1 = game.id("PL!-bp3-003-R"); // 南ことり
    let kotori2 = game.new_id("PL!-bp3-003-R"); // another copy, same colors

    game.state.player1.stage.stage[1] = joint;
    game.add_to_hand(kotori1);
    game.add_to_hand(kotori2);
    game.add_to_hand(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);

    advance_to_live_start(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice(), "bp6 should prompt for discard");

    // Discard both copies
    game.try_select_indices(&[0, 1]).unwrap();
    game.select_indices(&[]); // skip re-prompt, finalize

    // Determine the exact colors from the card.
    // Member cards store their heart colors in base_heart; need_heart is only on live cards.
    let kotori_card = game.db.get_card(kotori1).expect("kotori card must exist");
    let distinct_colors: Vec<HeartColor> = if let Some(ref bh) = kotori_card.base_heart {
        bh.hearts
            .iter()
            .filter(|&&(_, amt)| amt > 0)
            .map(|&(c, _)| c)
            .collect()
    } else {
        vec![]
    };
    let expected: i16 = distinct_colors.len() as i16; // 1 per distinct color, deduped

    let total: i16 = [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
    ]
    .iter()
    .map(|&c| game.state.mods.get_heart_modifier(joint, c))
    .sum();

    assert_eq!(
        total, expected,
        "bp6: 2 same-color cards → {} distinct color(s) → {} heart(s), got {}",
        expected, expected, total
    );
}

/// Skipping the bp6 cost (0 cards) gains no hearts.
#[test]
fn test_bp6_live_start_skip_gains_no_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let joint = game.id("LL-bp6-001-R\u{ff0b}");
    let kotori = game.id("PL!-bp3-003-R");
    let live = game.id("PL!-sd1-010-SD");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = joint;
    game.add_to_hand(kotori);
    game.add_to_hand(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(10);

    advance_to_live_start(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice(), "bp6 should prompt for discard");

    // Skip — select nothing
    game.select_indices(&[]);

    let total: i16 = [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
    ]
    .iter()
    .map(|&c| game.state.mods.get_heart_modifier(joint, c))
    .sum();

    assert_eq!(total, 0, "Skipping bp6 cost should give 0 hearts");
}

// ─────────────────────────────────────────────────────────────
// General: multi-name card identity checks
// ─────────────────────────────────────────────────────────────

/// bp1 card (上原歩夢&澁谷かのん&日野下花帆) must be recognised as having
/// all three individual names (FAQ: the card has all three identities).
#[test]
fn test_joint_card_has_all_three_name_identities() {
    let db = load_real_database();
    let game = TestGame::new(db);

    let joint_id = game.id("LL-bp1-001-R\u{ff0b}");
    let card = game.db.get_card(joint_id).expect("card must exist");
    let names = game.db.get_card_names(joint_id);

    assert!(
        names.iter().any(|n| n.contains("上原歩夢")),
        "Joint card must carry identity '上原歩夢'"
    );
    assert!(
        names.iter().any(|n| n.contains("澁谷かのん")),
        "Joint card must carry identity '澁谷かのん'"
    );
    assert!(
        names.iter().any(|n| n.contains("日野下花帆")),
        "Joint card must carry identity '日野下花帆'"
    );
    assert!(
        card.name.contains('&') || card.name.contains('\u{ff06}'),
        "Card name should contain an ampersand separator"
    );
}

/// The characters filter on a cost matches a multi-name card for ALL constituent names.
#[test]
fn test_multi_name_card_matches_any_constituent_in_characters_filter() {
    use rabuka_engine::ability::util;

    let db = load_real_database();
    let game = TestGame::new(db);

    let joint_id = game.id("LL-bp1-001-R\u{ff0b}");

    // Filter: matches "上原歩夢" — should match the joint card
    let ayumu_names = vec!["上原歩夢".to_string()];
    let filter_ayumu =
        util::filter_from_parts(None, None, None, None, Some(&ayumu_names), None, None);
    assert!(
        filter_ayumu.matches(&game.db, joint_id, false),
        "Joint card should match a filter for '上原歩夢'"
    );

    // Filter: matches "澁谷かのん" — should match the joint card
    let kanon_names = vec!["澁谷かのん".to_string()];
    let filter_kanon =
        util::filter_from_parts(None, None, None, None, Some(&kanon_names), None, None);
    assert!(
        filter_kanon.matches(&game.db, joint_id, false),
        "Joint card should match a filter for '澁谷かのん'"
    );

    // Filter: matches "日野下花帆" — should match the joint card
    let kaho_names = vec!["日野下花帆".to_string()];
    let filter_kaho =
        util::filter_from_parts(None, None, None, None, Some(&kaho_names), None, None);
    assert!(
        filter_kaho.matches(&game.db, joint_id, false),
        "Joint card should match a filter for '日野下花帆'"
    );
}
