//! Tail of `parser_issues_e2e_test.rs` (T6 split): issues 9–17 (Izumi debut,
//! Dream with You, Fanfare, Hanamaru cost comparison, Suzu cost bonus).
//! The former Kurage/Ticket existence-only fns were deleted (D14): both
//! cards are driven behaviourally in the reyell both-orders tests.
//! assertions unchanged for the rest; head helpers
//! (`advance_*` pair + local `fill_decks` variant) duplicated.
//! `pay_rina_optional_cost`/`distinct_note_colors` are head-only, not needed here.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn fill_decks(game: &mut TestGame) {
    let f = game.id_ref("PL!-sd1-010-SD");
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

// ====================================================================
// Issue 9: PL!HS-sd1-008-SD (桂城 泉)
// ====================================================================
// Debut (ab#0): draw 2 cards, then discard 1 from hand.
// Parser fix: infer_count_from_icons prefers explicit "2枚".
// ====================================================================

#[test]
fn issue9_izumi_debut_draw_2_discard_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let izumi = game.id("PL!HS-sd1-008-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(izumi);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(13);
    fill_decks(&mut game);

    // 4 cards in hand (izumi + 3 fillers)
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(izumi, MemberArea::Center);

    // Debut: draw 2 → then discard 1 ("Select 1 card from hand", allow_skip=false)
    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            break;
        }
    }
    assert!(game.has_pending_choice(), "discard-1 selection expected");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard"
    );
    game.select_indices(&[0]);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // net: -izumi + 2 draws - 1 discard = 0
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "9a: net hand change 0 (draw 2 - discard 1), got {} vs {}",
        game.state.player1.hand.cards.len(),
        hand_before
    );
    assert!(
        game.state.player1.stage.stage.contains(&izumi),
        "9a: Izumi on stage"
    );
}

#[test]
fn issue9_izumi_debut_empty_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let izumi = game.id("PL!HS-sd1-008-SD");
    game.state.player1.hand.cards.push(izumi);
    game.give_energy(13);
    fill_decks(&mut game);

    game.play_to_stage(izumi, MemberArea::Center);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            break;
        }
    }
    assert!(game.has_pending_choice(), "discard-1 selection expected");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard"
    );
    game.select_indices(&[0]);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // draw 2 - discard 1 = 1 card in hand
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "9b: draw 2 - discard 1 = 1 in hand, got {}",
        game.state.player1.hand.cards.len()
    );
}

// ====================================================================
// Issue 10: PL!N-sd1-028-SD (Dream with You)
// ====================================================================
// LiveStart: if total blade on P1 stage >= 10, score +1.
// Parser fix: resource_condition type with blade resource.
// ====================================================================

#[test]
fn issue10_dream_with_you_no_blade_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dream = game.id("PL!N-sd1-028-SD");
    let _filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(dream);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(dream);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // No blade on stage → condition fails
    assert_eq!(
        game.state.mods.get_score_modifier(dream),
        0,
        "10: 0 blade -> no score"
    );
}

#[test]
fn issue10_dream_with_you_high_blade_plus_1_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dream = game.id("PL!N-sd1-028-SD");

    // Three high-blade members with no side abilities (no LiveStart/Debut triggers).
    // Total blade: 4 + 3 + 3 = 10 >= 10, so condition should be met.
    let m1 = game.id("PL!SP-sd1-010-SD"); // blade=4, no abilities
    let m2 = game.id("PL!-sd1-014-SD"); // blade=3, no abilities
    let m3 = game.id("PL!-sd1-017-SD"); // blade=3, no abilities

    game.state.player1.stage.stage = [m1, m2, m3];
    game.state.player1.hand.cards.push(dream);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(dream);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // With 3+4+5 = 12 blade on stage, condition should be met
    let score = game.state.mods.get_score_modifier(dream);
    assert_eq!(
        score, 1,
        "10: >= 10 blade on stage -> +1 score, got {}",
        score
    );
}

// ====================================================================
// Issue 11: PL!HS-bp6-031-L (ファンファーレ！！！)
// ====================================================================
// LiveStart: optional — move ALL member cards from discard to deck bottom.
// If 15+ みらくらぱーく！ cards moved → 3 blade on 姫芽.
// Parser fix: source = "previous_moved_cards" (not location: "deck").
// ====================================================================

const MIRAKLUR_CARDS: &[&str] = &[
    "PL!HS-PR-021-PR",
    "PL!HS-bp5-003-R\u{ff0b}",
    "PL!HS-bp5-003-P",
    "PL!HS-bp5-003-AR",
    "PL!HS-bp5-003-SEC",
    "PL!HS-PR-021-RM",
    "PL!HS-pb1-019-N",
    "PL!HS-bp6-011-R",
    "PL!HS-bp6-014-R",
    "PL!HS-PR-006-PR",
    "PL!HS-PR-018-PR",
    "PL!HS-bp1-009-R",
    "PL!HS-bp1-009-P",
    "PL!HS-bp1-014-N",
    "PL!HS-bp1-015-N",
    "PL!HS-bp2-014-N",
    "PL!HS-bp5-014-N",
    "PL!HS-PR-018-RM",
];

fn push_miracluck(game: &mut TestGame, n: usize) {
    let mut c = 0;
    while c < n {
        let no = MIRAKLUR_CARDS[c % MIRAKLUR_CARDS.len()];
        game.state.player1.waitroom.cards.push(game.new_id(no));
        c += 1;
    }
}

#[test]
fn issue11_fanfare_15plus_cards_gives_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!HS-bp6-031-L");
    let himeno = game.id("PL!HS-bp6-014-R");
    let filler = game.id("PL!-sd1-010-SD");

    push_miracluck(&mut game, 15);
    game.state.player1.waitroom.cards.push(filler); // non-miracluck too

    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [himeno, filler, filler_copy2];
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            // OPTIONAL-ALL-MOVE: the optional 「すべて」 move now offers its
            // skip instead of executing silently. This test is about the
            // 15-card payoff, so accept the whole move.
            Some("SelectCard") => {
                let n = game.pending_choice_count() as usize;
                game.select_indices(&(0..n).collect::<Vec<_>>());
            }
            _ => panic!("unreachable: no other prompt kind is expected here"),
        }
    }

    let blade = game.state.mods.get_blade_modifier(himeno);
    assert_eq!(
        blade, 3,
        "11a: 15+ miracluck moved -> 3 blade, got {}",
        blade
    );
}

#[test]
fn issue11_fanfare_few_cards_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!HS-bp6-031-L");
    let himeno = game.id("PL!HS-bp6-014-R");
    let filler = game.id("PL!-sd1-010-SD");

    push_miracluck(&mut game, 3);
    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [himeno, filler, filler_copy2];
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            // Same as the 15+ case: accept the optional all-move so the
            // below-15 payoff is what the assertion measures.
            Some("SelectCard") => {
                let n = game.pending_choice_count() as usize;
                game.select_indices(&(0..n).collect::<Vec<_>>());
            }
            _ => panic!("unreachable: no other prompt kind is expected here"),
        }
    }

    assert_eq!(
        game.state.mods.get_blade_modifier(himeno),
        0,
        "11b: < 15 miracluck -> 0 blade"
    );
}

// ====================================================================
// Issue 14: PL!S-bp6-024-L (コワレヤスキ)
// ====================================================================
// LiveSuccess: opponent loses all surplus hearts. If lost 2+ → score +1.
// Driven through the real resolver: seed the opponent surplus counter
// (the snapshot-less fallback execute_gain_surplus_heart reads), fire
// LiveSuccess, assert the surplus is consumed and the score lands.
// ====================================================================

#[test]
fn issue14_koware_yasuki_opponent_surplus_loss_scores_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let koware = game.id("PL!S-bp6-024-L");
    game.assert_card_identity(koware, "PL!S-bp6-024-L");
    game.state.player1.hand.cards.push(koware);
    fill_decks(&mut game);

    // Opponent (P2) surplus: 3 hearts beyond their live requirement.
    game.state.opponent_live_surplus_count = 3;

    fire_trigger(
        &mut game,
        koware,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected prompt kinds: {seen:?}"
    );

    assert_eq!(
        game.state.opponent_live_surplus_count, 0,
        "all surplus hearts lost"
    );
    assert_eq!(
        game.state.mods.last_surplus_loss_count, 3,
        "delta recorded for the followup condition"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(koware),
        1,
        "2+ surplus hearts lost → +1 score"
    );
}

#[test]
fn issue14_koware_yasuki_single_surplus_loss_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let koware = game.id("PL!S-bp6-024-L");
    game.assert_card_identity(koware, "PL!S-bp6-024-L");
    game.state.player1.hand.cards.push(koware);
    fill_decks(&mut game);

    game.state.opponent_live_surplus_count = 1;

    fire_trigger(
        &mut game,
        koware,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected prompt kinds: {seen:?}"
    );

    assert_eq!(
        game.state.opponent_live_surplus_count, 0,
        "the single surplus heart is still lost"
    );
    assert_eq!(game.state.mods.last_surplus_loss_count, 1);
    assert_eq!(
        game.state.mods.get_score_modifier(koware),
        0,
        "only 1 lost → no +1 score"
    );
}

// ====================================================================
// Issue 16: PL!S-bp5-016-N (国木田花丸) — all_cost_comparison_condition
// ====================================================================
// LiveStart: if self has a member whose cost > ALL opponent members'
// individual costs, gain 2 blade until live end.
// ====================================================================

#[test]
fn issue16_hanamaru_all_cost_higher_than_opponent_gains_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id("PL!S-bp5-016-N");
    let live = game.id("PL!-sd1-019-SD");
    let _filler = game.id("PL!-sd1-010-SD");

    // Self stage: Hanamaru (cost=9)
    game.state.player1.stage.stage = [hanamaru, -1, -1];
    // Opponent stage: fillers (cost=4 each), so max=4 < Hanamaru's 9
    let opp_filler_a = game.new_id("PL!-sd1-010-SD");
    let opp_filler_b = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp_filler_a, opp_filler_b, -1];

    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
    }

    // Condition: 9 > 4 → passes → +2 blade
    assert_eq!(
        game.state.mods.get_blade_modifier(hanamaru),
        2,
        "16a: Hanamaru gains 2 blade (cost 9 > opponent max 4)"
    );
}

#[test]
fn issue16_hanamaru_opponent_higher_cost_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id("PL!S-bp5-016-N");
    let live = game.id("PL!-sd1-019-SD");
    let _filler = game.id("PL!-sd1-010-SD");

    // Self stage: Hanamaru (cost=9)
    game.state.player1.stage.stage = [hanamaru, -1, -1];
    // Opponent stage: sd1-009-SD (cost=15) > Hanamaru's 9 → condition fails
    let opp_high = game.new_id("PL!-sd1-009-SD");
    let opp_filler = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp_high, opp_filler, -1];

    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
    }

    // Condition: 9 vs opponent max 15 → fails → no blade
    assert_eq!(
        game.state.mods.get_blade_modifier(hanamaru),
        0,
        "16b: Hanamaru gains 0 blade (cost 9 < opponent max 15)"
    );
}

// ====================================================================
// Issue 17: PL!HS-bp6-005-R＋ (徒町 小鈴)
// ====================================================================
// LiveStart: optional discard 1 → this member's cost +6.
// Then if self 蓮ノ空 total cost > opponent total cost, gain heart05 + blade.
// Parser fix: stop group_names leaking to modify_cost;
//             get_count_for_condition handles cost+location+opponent target.
// ====================================================================

#[test]
fn issue17_suzu_cost_bonus_condition_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let suzu = game.id("PL!HS-bp6-005-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    // Self stage: Suzu (cost 10, 蓮ノ空) + filler (not 蓮ノ空, cost 4)
    // 蓮ノ空 total after +6: 10 + 6 = 16
    game.state.player1.stage.stage = [suzu, -1, filler];

    // Opponent stage: 3 fillers (cost 4+4+4 = 12)
    // 16 > 12 → demonstrates the +6 pushes kosuzu past opponent's total
    let opp1 = game.new_id("PL!-sd1-010-SD");
    let opp2 = game.new_id("PL!-sd1-010-SD");
    let opp3 = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp1, opp2, opp3];

    // Hand: 2 cards (1 to set as live, 1 to discard as optional cost)
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);

    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Handle prompts:
    //   SelectAutoAbility → skip
    //   SelectTarget (conditional_optional) → pay (option 1)
    //   SelectCard (hand discard) → select first (the filler card)
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => {
                game.select_indices(&[]);
            }
            Some("SelectTarget") => {
                game.select_option(1); // Pay optional cost
            }
            Some("SelectCard") => {
                game.select_indices(&[0]); // Discard first card from hand (filler)
            }
            _ => panic!("unreachable: no other prompt kind is expected here")
        }
    }

    // Assert: cost modifier +6 (10 → 16)
    let cost_mod = game.state.mods.get_cost_modifier(suzu);
    assert_eq!(
        cost_mod, 6,
        "17a: Suzu should have +6 cost modifier (10→16), got {}",
        cost_mod
    );

    // Self 蓮ノ空 total after +6: 16 > opponent 12 → condition met
    let heart05 = game
        .state
        .mods
        .get_heart_modifier(suzu, HeartColor::Heart05);
    assert_eq!(
        heart05, 1,
        "17a: Suzu should gain heart05 (16>12), got {}",
        heart05
    );

    let blade = game.state.mods.get_blade_modifier(suzu);
    assert_eq!(
        blade, 1,
        "17a: Suzu should gain 1 blade (16>12), got {}",
        blade
    );
}

#[test]
fn issue17_suzu_cost_bonus_condition_not_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let suzu = game.id("PL!HS-bp6-005-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    // Self stage: Suzu (cost 10, 蓮ノ空) + filler (not 蓮ノ空)
    game.state.player1.stage.stage = [suzu, -1, filler];

    // Opponent stage: total cost > 16 so condition fails
    // sd1-009-SD has cost 15, plus a filler cost 4 = 19
    let opp_high = game.new_id("PL!-sd1-009-SD");
    let opp_filler = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp_high, opp_filler, -1];

    // Hand: 2 cards (1 to set as live, 1 to discard as optional cost)
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);

    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => {
                game.select_indices(&[]);
            }
            Some("SelectTarget") => {
                game.select_option(1);
            }
            Some("SelectCard") => {
                game.select_indices(&[0]);
            }
            _ => panic!("unreachable: no other prompt kind is expected here")
        }
    }

    // Cost modifier SHOULD still be applied (+6) since the cost was paid
    let cost_mod = game.state.mods.get_cost_modifier(suzu);
    assert_eq!(
        cost_mod, 6,
        "17b: Suzu should have +6 cost modifier (cost was paid), got {}",
        cost_mod
    );

    // Self 蓮ノ空 total after +6: 16. Opponent total: 15 + 4 = 19.
    // Condition NOT met → no resources
    let heart05 = game
        .state
        .mods
        .get_heart_modifier(suzu, HeartColor::Heart05);
    assert_eq!(
        heart05, 0,
        "17b: Suzu should NOT gain heart05 (16 < 19), got {}",
        heart05
    );

    let blade = game.state.mods.get_blade_modifier(suzu);
    assert_eq!(
        blade, 0,
        "17b: Suzu should NOT gain blade (16 < 19), got {}",
        blade
    );
}
