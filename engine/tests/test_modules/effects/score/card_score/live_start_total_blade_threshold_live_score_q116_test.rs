/// Q116: Dream with You (PL!N-sd1-028-SD) — LiveStart: total blade ≥ 10 → score +1.
/// The check is at LiveStart timing, independent of actual cheer count.
use crate::helpers::*;

fn advance_to_live_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

#[test]
fn dream_with_you_blade_10_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let dream = game.id("PL!N-sd1-028-SD");
    let filler = game.id("PL!-sd1-010-SD");
    // 3 members with total blade ≥ 10
    let blader = game.id("PL!S-PR-014-PR"); // blade=6 each

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // 2 bladers = 12 blade ≥ 10
    let blader_copy2 = game.new_id("PL!S-PR-014-PR");
    game.state.player1.stage.stage = [blader, blader_copy2, filler];
    game.state.player1.hand.cards.push(dream);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_set(&mut game);
    game.set_live_card(dream);
    game.pass();
    game.pass();

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let mod_val = game.state.mods.get_score_modifier(dream);
    assert_eq!(mod_val, 1, "Blade ≥10 → score +1");
}

/// The printed threshold is 10 or more. The previous fixtures staged 12 and 7,
/// so a threshold of 9, 10, 11 or 12 produced identical results. These two
/// members total exactly 10; the empty third slot matters because filler cards
/// themselves often carry a blade.
#[test]
fn dream_with_you_blade_exactly_ten_scores_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let dream = game.id("PL!N-sd1-028-SD");
    let filler = game.id("PL!-sd1-010-SD");
    let blader6 = game.id("PL!S-PR-014-PR");
    let blader4 = game.id("PL!HS-pb1-014-R");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    assert_eq!(
        game.db.get_card(blader6).map(|c| c.blade),
        Some(6),
        "fixture blade6 must contribute exactly six"
    );
    assert_eq!(
        game.db.get_card(blader4).map(|c| c.blade),
        Some(4),
        "fixture blade4 must contribute exactly four"
    );
    game.state.player1.stage.stage = [blader6, blader4, -1];
    game.state.player1.hand.cards.push(dream);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_set(&mut game);
    game.set_live_card(dream);
    game.pass();
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_score_modifier(dream),
        1,
        "total blade exactly 10 satisfies 「10以上」"
    );
}

#[test]
fn dream_with_you_blade_6_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let dream = game.id("PL!N-sd1-028-SD");
    let filler = game.id("PL!-sd1-010-SD");
    let blader = game.id("PL!S-PR-014-PR"); // blade=6
    let low = game.id("PL!-sd1-002-SD"); // blade=1

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // 1 blader + 1 low = 7 blade < 10
    game.state.player1.stage.stage = [blader, low, filler];
    game.state.player1.hand.cards.push(dream);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_set(&mut game);
    game.set_live_card(dream);
    game.pass();
    game.pass();

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let mod_val = game.state.mods.get_score_modifier(dream);
    assert_eq!(mod_val, 0, "Blade <10 → no score");
}

#[test]
fn dream_with_you_reduced_yell_count_does_not_block_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dream = game.id("PL!N-sd1-028-SD");
    let wien = game.id("PL!SP-bp2-010-R\u{ff0b}");
    let blader = game.id("PL!S-PR-014-PR");
    let filler = game.id("PL!-sd1-010-SD");

    let blader_copy2 = game.new_id("PL!S-PR-014-PR");
    game.state.player1.stage.stage = [wien, blader, blader_copy2];
    game.state.player1.hand.cards.push(dream);
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_set(&mut game);
    game.set_live_card(dream);
    game.pass();
    game.pass();
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility")),
        "unexpected prompt kinds: {drained:?}"
    );

    // The yell buffer has already been consumed by this point, so assert the
    // printed Wien reduction through the value it actually controls. A base of
    // 10 checks minus the printed 8 must leave exactly 2, while the blade
    // threshold below still scores +1.
    let p1_id = game.state.player1.id.clone();
    let _ = game.state.perform_cheer_check(&p1_id, 10);
    assert_eq!(
        game.state.cheer_checks_required, 2,
        "Wien's printed eight-card yell reduction must be active"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(dream),
        1,
        "Q116: total blade threshold is independent of Wien's reduced yell count"
    );
}
