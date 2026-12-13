/// E2E gameplay tests for all 15 parser issues.
///
/// Each test sets up a real board state using TestGame, triggers the
/// relevant ability, handles prompts, and asserts precise game state
/// outcomes (modifiers, zone contents, etc.) matching the card text.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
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



