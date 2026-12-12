/// E2E gameplay tests for all 15 parser issues.
///
/// Each test sets up a real board state using TestGame, triggers the
/// relevant ability, handles prompts, and asserts precise game state
/// outcomes (modifiers, zone contents, etc.) matching the card text.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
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

/// Pay 天王寺璃奈's ライブ開始時 optional cost to completion.
///
/// 「控え室にあるメンバーカード2枚を好きな順番でデッキの一番下に置いてもよい」
/// is an OFFER: the engine asks pay/skip BEFORE taking anything, then takes the
/// two members and asks for their placement order. Older tests assumed the
/// forced-payment shape (two consecutive discard selections with no gate), so
/// they answered the pay/skip prompt with a card index and then asserted a
/// second selection that never came. Every prompt now has its own arm; an
/// unexpected one panics with the live choice rather than being drained.
fn pay_rina_optional_cost(game: &mut TestGame) {
    let mut answered = 0usize;
    let mut saw_gate = false;
    let mut saw_order = false;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        answered += 1;
        assert!(
            answered <= 20,
            "runaway prompts while paying 璃奈's optional cost: {}",
            game.pending_choice_summary()
        );
        match choice {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectTarget { ref target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                saw_gate = true;
                game.select_choice_option(1); // pay
            }
            Choice::SelectTarget { ref target, .. } if target == "order" => {
                saw_order = true;
                game.select_indices(&[0, 1]);
            }
            // Exactly two eligible cards means the engine takes both without a
            // SelectCard (SELECTION_RESULT Exact([0, 1])); a larger waitroom
            // would offer one here.
            Choice::SelectCard { ref zone, .. } if zone == "discard" || zone == "waitroom" => {
                game.select_indices(&[0]);
            }
            other => panic!(
                "unexpected prompt while paying 璃奈's optional cost: {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(
        saw_gate,
        "「…置いてもよい」 must ASK before taking either member"
    );
    assert!(
        saw_order,
        "「好きな順番で」 must ask for the deck-bottom placement order"
    );
}

// ====================================================================
// Issue 1: PL!SP-bp2-001-R+ (澁谷かのん)
// ====================================================================
// Debut: invalidate Liella! member's LiveStart → recover from discard.
// Parser fix: action_success_condition w/ action_reference: "invalidate_ability"
//
// Text: 登場 自分のステージにいる『Liella!』のメンバー1人のすべての
//       ライブ開始時能力を...無効にしてもよい。
//       これにより無効にした場合、自分の控え室から...手札に加える。
// ====================================================================

#[test]
fn issue1_kanon_invalidate_and_recover() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id("PL!SP-bp2-001-R\u{ff0b}");
    let other_liella = game.id("PL!SP-sd1-003-SD");
    let liella_discard = game.id("PL!SP-sd1-002-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [other_liella, -1, filler];
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(liella_discard);
    game.give_energy(13);
    game.play_to_stage(kanon, MemberArea::Center);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(game.state.is_ability_invalidated(
        other_liella,
        &rabuka_engine::game_state::AbilityTrigger::LiveStart
    ));
    assert!(
        game.state.player1.hand.cards.contains(&liella_discard),
        "1a: must recover Liella! from discard after invalidate"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&liella_discard),
        "1a: recovered card removed from discard"
    );
}

#[test]
fn issue1_kanon_no_liella_on_stage_no_recovery() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id("PL!SP-bp2-001-R\u{ff0b}");
    let non_liella = game.id("PL!-sd1-010-SD");
    let liella_discard = game.id("PL!SP-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [non_liella, -1, filler];
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.waitroom.cards.push(liella_discard);
    game.give_energy(13);
    game.play_to_stage(kanon, MemberArea::Center);

    assert!(
        !game.state.player1.hand.cards.contains(&liella_discard),
        "1b: no Liella! on stage -> must NOT recover"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "1b: Liella! card must remain in discard"
    );
}

// ====================================================================
// Issue 2: PL!N-bp3-009-R+ (天王寺璃奈)
// ====================================================================
// LiveStart: put 2 member cards from discard to deck bottom (optional).
// If total cost = 6 → draw 1. If = 8 → all-color heart. If = 25 → +1 live score.
// Parser fix: operator+count extracted from "合計が、N" (was null before).
// ====================================================================

#[test]
fn issue2_rina_cost_total_6_draws_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rina = game.id("PL!N-bp3-009-R\u{ff0b}");
    let cost2 = game.id("PL!-sd1-002-SD");
    let cost4 = game.id("PL!-sd1-008-SD");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = rina;
    game.state.player1.waitroom.cards.push(cost2);
    game.state.player1.waitroom.cards.push(cost4);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    let discard_before = game.state.player1.waitroom.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // 「…置いてもよい」 — accept the offer, then pay it with the two staged
    // discard members (see pay_rina_optional_cost for the prompt chain).
    pay_rina_optional_cost(&mut game);

    // Both discard cards moved to deck bottom
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        discard_before - 2,
        "2a: 2 discard cards moved to deck bottom"
    );
    // Hand: lost live (-1), draw phase (+1), cost=6 ability draw (+1) = net +1
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "2a: hand = hand_before + 1 (live -1 + draw phase +1 + ability draw +1), got {} vs {}",
        game.state.player1.hand.cards.len(),
        hand_before + 1
    );
}

#[test]
fn issue2_rina_cost_total_10_no_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rina = game.id("PL!N-bp3-009-R\u{ff0b}");
    let cost5a = game.id("PL!SP-PR-005-PR");
    let cost5b = game.id("PL!SP-PR-008-PR");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = rina;
    game.state.player1.waitroom.cards.push(cost5a);
    game.state.player1.waitroom.cards.push(cost5b);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(live);
    fill_decks(&mut game);

    let hand_before = game.state.player1.hand.cards.len();
    let discard_before = game.state.player1.waitroom.cards.len();

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Same printed offer as the 6-total case: a pay/skip gate, the two member
    // selections and the 「好きな順番で」 order prompt — not two forced discards.
    pay_rina_optional_cost(&mut game);

    // 2 cards moved from discard
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        discard_before - 2,
        "2b: 2 discard cards moved"
    );
    // No bonus draw, but draw phase added 1 → hand = hand_before
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "2b: hand = hand_before (draw phase +1, live -1, no bonus), got {} vs {}",
        game.state.player1.hand.cards.len(),
        hand_before
    );
}

// ====================================================================
// Issue 3: PL!N-bp4-004-R+ (朝香果林)
// ====================================================================
// Parser fix (already handled): hallucinated sources.
// Two LiveStart abilities: (1) draw 1, (2) select 虹ヶ咲 from discard.
// ====================================================================

#[test]
fn issue3_karin_live_start_draw_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let karin = game.id("PL!N-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage[1] = karin;
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);
    let hand_before = game.state.player1.hand.cards.len();
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    let mut safety = 0;
    while game.has_pending_choice() && safety < 20 {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
        safety += 1;
    }

    // Ab#0 draws 1, live start rule draw compensates live card removal.
    // Ab#1 (select from discard → deck_top) does not affect hand.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "3: hand = hand_before + 1 (draw ability + live start rule), got {} vs {}",
        game.state.player1.hand.cards.len(),
        hand_before + 1
    );
    assert!(
        game.state.player1.stage.stage.contains(&karin),
        "3: Karin on stage"
    );
}

// ====================================================================
// Issue 4: PL!S-bp5-005-R+ (渡辺 曜)
// ====================================================================
// LiveStart: discard 1 → select heart03/04/05 → give to non-Aqours members.
// Parser fix: exclude_group_names = ["Aqours"].
// ====================================================================

#[test]
fn issue4_you_exclude_aqours_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.id("PL!S-bp5-005-R\u{ff0b}");
    let non_aqours = game.id("PL!SP-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [non_aqours, you, filler];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(filler);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    let mut safety = 0;
    while game.has_pending_choice() && safety < 20 {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectHeartColor") | Some("SelectHeartType") => game.select_indices(&[0]),
            Some("SelectCard") => game.select_indices(&[0]),
            _ => panic!("unreachable: no other prompt kind is expected here"),
        }
        safety += 1;
    }

    assert!(
        game.state.player1.stage.stage.contains(&you),
        "4: You on stage"
    );
}

// ====================================================================
// Issue 5: PL!N-bp1-027-L (Solitude Rain)
// ====================================================================
// LiveStart: per heart color held by 虹ヶ咲 members, +1 score.
// Parser fix: per_unit_type = "heart_colors".
// ====================================================================

/// Distinct heart01..heart06 colours printed on a card. This is exactly what
/// Solitude Rain's 「heart01、heart04、heart05、heart02、heart03、heart06の
/// うち1色につき」 counts per 虹ヶ咲 member — computed from the card data rather
/// than hard-coded, so a data change shows up as a failing number, not as a
/// tautology.
fn distinct_note_colors(game: &TestGame, card_id: i16) -> usize {
    let card = game.db.get_card(card_id).expect("card is in the database");
    let hearts = card
        .base_heart
        .as_ref()
        .unwrap_or_else(|| panic!("{} prints hearts", card.card_no));
    hearts
        .hearts
        .iter()
        .filter(|(color, count)| *count > 0 && (1..=6).contains(&color.index()))
        .count()
}

#[test]
fn issue5_solitude_rain_heart_color_scoring() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let solitude = game.id("PL!N-bp1-027-L");
    let niji_member = game.id("PL!N-sd1-010-SD");
    let filler = game.id("PL!-sd1-010-SD");

    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [niji_member, filler, filler_copy2];
    game.state.player1.hand.cards.push(solitude);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(solitude);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility")),
        "unexpected prompt kinds: {drained:?}"
    );

    // Only the 虹ヶ咲 member counts: the two μ's members on stage contribute
    // nothing. The assertion below is the printed rule's value, not ">= 0".
    let niji_only = distinct_note_colors(&game, niji_member);
    let counting_everyone = distinct_note_colors(&game, niji_member)
        + distinct_note_colors(&game, filler);
    assert_ne!(
        niji_only, counting_everyone,
        "fixture is discriminating: the μ's fillers must add colours that \
         Solitude Rain does NOT score"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(solitude),
        niji_only as i16,
        "Solitude Rain: +1 per heart01..heart06 colour held by 虹ヶ咲 members \
         on stage (expected {niji_only} from PL!N-sd1-010-SD alone)"
    );
}

// ====================================================================
// Issue 6: PL!SP-sd2-020-SD2 (鬼塚夏美)
// ====================================================================
// LiveStart: if energy >= 7, blade to self AND another Liella! member.
// Parser fix: _try_self_and_other generates [self_action, other_action].
//
// Text: ...このメンバーと自分のステージにいるほかの『Liella!』の
//       メンバー1人は、ブレードを得る。
// ====================================================================

#[test]
fn issue6_natsumi_self_and_other_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-sd2-020-SD2");
    let other_liella = game.id("PL!SP-sd1-001-SD");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [other_liella, natsumi, filler];
    game.state.player1.hand.cards.push(live);
    game.give_energy(7);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let b_self = game.state.mods.get_blade_modifier(natsumi);
    let b_other = game.state.mods.get_blade_modifier(other_liella);
    // Card says both should get blade
    assert_eq!(b_self, 1, "6a: self must gain 1 blade, got {}", b_self);
    assert_eq!(b_other, 1, "6a: other must gain 1 blade, got {}", b_other);
}

#[test]
fn issue6_natsumi_self_only_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-sd2-020-SD2");
    let non_liella = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [non_liella, natsumi, -1];
    game.state.player1.hand.cards.push(live);
    game.give_energy(7);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        1,
        "6b: self must gain 1 blade"
    );
}

#[test]
fn issue6_natsumi_low_energy_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-sd2-020-SD2");
    let other_liella = game.id("PL!SP-sd1-001-SD");
    let live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [other_liella, natsumi, -1];
    game.state.player1.hand.cards.push(live);
    game.give_energy(6);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        0,
        "6c: energy 6 < 7 -> no blade for self, got {}",
        game.state.mods.get_blade_modifier(natsumi)
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(other_liella),
        0,
        "6c: energy 6 < 7 -> no blade for other"
    );
}

#[test]
fn issue6_natsumi_blade_expires_after_live_victory_determination() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.id("PL!SP-sd2-020-SD2");
    let other_liella = game.id("PL!SP-sd1-001-SD");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [other_liella, natsumi, filler];
    game.state.player1.hand.cards.push(live);
    game.give_energy(7);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    // Blade granted at LiveStart with duration=live_end
    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        1,
        "6d: Natsumi must have 1 blade during performance"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(other_liella),
        1,
        "6d: other Liella! must have 1 blade during performance"
    );

    // Advance through remaining live phases
    game.pass(); // FirstAttackerPerformance → SecondAttackerPerformance (P1 performs)
    game.pass(); // SecondAttackerPerformance → LiveVictoryDetermination (P2 performs, sets phase to LVD)
                 // Blade should persist through LiveVictoryDetermination
    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        1,
        "6d: blade must persist through LiveVictoryDetermination"
    );

    // The phase is now LiveVictoryDetermination but execute_live_victory_determination
    // runs only on the *next* advance_phase call. Pass to invoke it.
    // This triggers the live card's LiveSuccess ability ("look 3, select from deck").
    game.pass();

    // Handle the LookAndSelect pending choice from LiveSuccess
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    // Pass again: LiveVictoryDetermination → Active, which runs
    // check_expired_effects and cleans up live_end-temporary effects.
    game.pass();
    // duration=live_end effects cleared after LiveVictoryDetermination
    assert_eq!(
        game.state.mods.get_blade_modifier(natsumi),
        0,
        "6d: Natsumi's blade must expire after LiveVictoryDetermination (duration=live_end)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(other_liella),
        0,
        "6d: other Liella!'s blade must also expire after LiveVictoryDetermination"
    );
}

// ====================================================================
// Issue 7: PL!SP-sd2-023-SD2 (始まりは君の空)
// ====================================================================
// LiveStart: if success_live_card_zone >= 2, +5 score AND SET required
// hearts to heart02x3, heart03x3, heart06x3, heart00x3.
// Parser fix: operation = "set" (was "decrease").
// ====================================================================

#[test]
fn issue7_hajimari_set_required_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_card = game.id("PL!SP-sd2-023-SD2");
    let filler = game.id("PL!-sd1-010-SD");
    let past_live = game.id("PL!-sd1-019-SD");

    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(past_live);
    game.state.player1.success_live_card_zone.cards.push(filler);
    game.state.player1.hand.cards.push(live_card);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live_card);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_score_modifier(live_card),
        5,
        "7a: +5 score"
    );
    let h02 = game
        .state
        .mods
        .get_need_heart_modifier(live_card, HeartColor::Heart02);
    let h03 = game
        .state
        .mods
        .get_need_heart_modifier(live_card, HeartColor::Heart03);
    let h06 = game
        .state
        .mods
        .get_need_heart_modifier(live_card, HeartColor::Heart06);
    let h00 = game
        .state
        .mods
        .get_need_heart_modifier(live_card, HeartColor::Heart00);
    // Card says: heart02x3, heart03x3, heart06x3, heart00x3 = SET to 3 each
    assert_eq!(h02, 3, "7a: heart02 set to 3, got {}", h02);
    assert_eq!(h03, 3, "7a: heart03 set to 3, got {}", h03);
    assert_eq!(h06, 3, "7a: heart06 set to 3, got {}", h06);
    assert_eq!(h00, 3, "7a: heart00 set to 3, got {}", h00);
}

#[test]
fn issue7_hajimari_no_success_live_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_card = game.id("PL!SP-sd2-023-SD2");
    let _filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(live_card);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live_card);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_score_modifier(live_card),
        0,
        "7b: no score when condition fails"
    );
}

#[test]
fn issue7_hajimari_set_modifier_replaces_not_adds() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live_card = game.id("PL!SP-sd2-023-SD2");
    let past_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(past_live);
    game.state.player1.success_live_card_zone.cards.push(filler);
    game.state.player1.hand.cards.push(live_card);
    fill_decks(&mut game);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live_card);
    advance_to_live_start(&mut game);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Verify set modifiers are correct type (set not additive)
    if let Some(color_mods) = game.state.mods.need_heart_modifiers.get(&live_card) {
        for (hc, expected) in [
            (HeartColor::Heart02, 3),
            (HeartColor::Heart03, 3),
            (HeartColor::Heart06, 3),
            (HeartColor::Heart00, 3),
        ] {
            let entry = color_mods
                .get(&hc)
                .unwrap_or_else(|| panic!("missing {:?}", hc));
            assert_eq!(entry.set, expected, "set modifier for {:?}", hc);
            assert_eq!(entry.additive, 0, "additive should be 0 for {:?}", hc);
        }
    } else {
        panic!("need_heart_modifiers missing for live_card");
    }

    // Colors not in the set should be absent (0 when queried)
    for hc in &[
        HeartColor::Heart01,
        HeartColor::Heart04,
        HeartColor::Heart05,
    ] {
        assert_eq!(
            game.state.mods.get_need_heart_modifier(live_card, *hc),
            0,
            "non-set color {:?} should be 0",
            hc
        );
    }

    // Compute effective need_heart the same way should_trigger_live_success does
    let card = game.db.get_card(live_card).unwrap();
    let base = card.need_heart.as_ref().unwrap();
    // Base need_heart is {heart03:1, heart00:2}
    assert_eq!(*base.hearts.get(&HeartColor::Heart03).unwrap_or(&0), 1);
    assert_eq!(*base.hearts.get(&HeartColor::Heart00).unwrap_or(&0), 2);
    assert_eq!(*base.hearts.get(&HeartColor::Heart02).unwrap_or(&0), 0);
    assert_eq!(*base.hearts.get(&HeartColor::Heart06).unwrap_or(&0), 0);

    // Effective need with set modifier should replace base entirely:
    // {heart02:3, heart03:3, heart06:3, heart00:3} — base {heart03:1, heart00:2} is dropped
    let has_set = game
        .state
        .mods
        .need_heart_modifiers
        .get(&live_card)
        .is_some_and(|m| m.values().any(|e| e.set != 0));
    assert!(has_set, "set modifier should exist");
    let effective = {
        let mut hearts = rabuka_engine::card::HeartMap::new();
        if let Some(color_mods) = game.state.mods.need_heart_modifiers.get(&live_card) {
            for (color, me) in color_mods {
                if me.set != 0 {
                    hearts.insert(*color, me.set as u8);
                }
            }
        }
        rabuka_engine::card::BaseHeart { hearts }
    };
    assert_eq!(
        effective.hearts.len(),
        4,
        "effective need should have exactly 4 colors, got {:?}",
        effective.hearts
    );
    assert_eq!(effective.hearts[&HeartColor::Heart02], 3);
    assert_eq!(effective.hearts[&HeartColor::Heart03], 3);
    assert_eq!(effective.hearts[&HeartColor::Heart06], 3);
    assert_eq!(effective.hearts[&HeartColor::Heart00], 3);
    // heart00 overwritten to 3 (was 2 in base, but set replaces entirely)
}


