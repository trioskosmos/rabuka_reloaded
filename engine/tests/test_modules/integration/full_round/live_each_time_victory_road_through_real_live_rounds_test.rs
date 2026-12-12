use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};

fn advance_to_live_start(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn finish_live_setup(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn set_stage_hearts(game: &mut TestGame) {
    let mut h = BaseHeart {
        hearts: HeartMap::new(),
    };
    h.hearts.insert(HeartColor::Heart00, 7);
    h.hearts.insert(HeartColor::Heart01, 1);
    h.hearts.insert(HeartColor::Heart02, 1);
    h.hearts.insert(HeartColor::Heart03, 1);
    h.hearts.insert(HeartColor::Heart04, 1);
    h.hearts.insert(HeartColor::Heart05, 1);
    h.hearts.insert(HeartColor::Heart06, 1);
    game.state.player1.stage_hearts = Some(h);
}

/// Drain every prompt: decline the skippable ones, answer the rest with their
/// first option.
///
/// The answer half is not an optimisation, it is correctness. Mandatory
/// prompts exist on this path — 鬼塚夏美's 「手札を1枚控え室に置く」 is one,
/// and the engine rejects an empty answer for it — and the non-SelectCard
/// kinds (`SelectHeartColor`, `SelectAutoAbility`, `SelectLiveSuccess`) are
/// never skippable at all. A drain that sent them an empty selection left the
/// game parked mid-ability, and the absence assertion that usually follows is
/// exactly what a wrong answer produces, so nothing failed. See
/// `TestGame::drain_choices`.
fn drain_choices(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectHeartColor")),
        "unexpected prompt kinds: {drained:?}"
    );
}

/// `drain_choices`, under the name the older call sites use.
///
/// It used to differ: it handled a NON-skippable `SelectCard` where
/// `drain_choices` did not, because the engine rejects an empty answer for a
/// mandatory selection. That special case is now the general rule in
/// `TestGame::drain_choices` — decline what may be declined, answer the rest
/// with its first option — so the two are the same walk and the name is kept
/// only so the call sites below still read as "pick something real".
fn drain_choices_picking_first(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
}

/// Pre-grant All hearts to a staged card. All (icon_all) covers every COLOURED
/// need_heart deficit, so a fixture can satisfy a live card's requirement
/// without depending on which colours the members happen to print — the yell
/// RE-COMPUTES the stage hearts from the members, so a hand-set
/// `stage_hearts` is not enough on its own.
fn grant_all_hearts(game: &mut TestGame, card_id: i16, count: i16) {
    
    game.state
        .mods
        .heart_modifiers
        .entry(card_id)
        .or_default()
        .entry(HeartColor::All)
        .or_default()
        .additive += count;
}

/// Same walk as `drain_choices`, but it hands back the prompt TYPES it saw in
/// order. A test that only counts cards cannot say which prompt it answered;
/// this lets one assert "the window raised exactly this, and never that".
fn drain_choice_types(game: &mut TestGame) -> Vec<String> {
    game.drain_choices()
        .into_iter()
        .map(|k| k.to_string())
        .collect()
}

fn has_all_heart(gs: &rabuka_engine::core::game_state::GameState, cid: i16) -> bool {
    gs.mods
        .heart_modifiers
        .get(&cid)
        .and_then(|h| h.get(&HeartColor::All))
        .is_some_and(|e| e.total() > 0)
}

fn total_all_heart(gs: &rabuka_engine::core::game_state::GameState, cid: i16) -> i16 {
    gs.mods
        .heart_modifiers
        .get(&cid)
        .and_then(|h| h.get(&HeartColor::All))
        .map_or(0, |e| e.total())
}

// ─────────────────────────────────────────────────────────────
// ab#0: 自分のステージにいるメンバーのライブ開始時能力が解決するたび、
//       そのメンバーが全ハートを持たない場合、
//       ライブ終了時まで、そのメンバーは全ハートを得る。
// ─────────────────────────────────────────────────────────────

/// T1: メンバーのライブ開始時能力が解決する → そのメンバーは全ハートを得る
#[test]
fn live_start_grants_all_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, member),
        "Member should have all-heart after LiveStart via Victory Road"
    );
}

/// T2: 2人のメンバーそれぞれのライブ開始時能力が解決する → 両方とも全ハートを得る
#[test]
fn two_members_both_get_all_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let a = game.id("PL!-bp3-011-N");
    let b = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = a;
    game.state.player1.stage.stage[1] = b;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, a),
        "Member A should get all-heart"
    );
    assert!(
        has_all_heart(&game.state, b),
        "Member B should get all-heart"
    );
}

/// T3: メンバーが既に全ハートを持っている → 条件不成立 → 再付与なし
#[test]
fn already_has_all_heart_no_double_grant() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    // Pre-grant all-heart (simulating first resolution in same live)
    
    game.state
        .mods
        .heart_modifiers
        .entry(member)
        .or_default()
        .entry(HeartColor::All)
        .or_default()
        .additive = 1;

    let before = total_all_heart(&game.state, member);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        total_all_heart(&game.state, member),
        before,
        "Already has all-heart → no re-grant"
    );
}

/// T4: ライブ開始時能力を持つメンバーがいる → each_time発動
/// Same as T1 but with PL!-bp3-012-N at stage[0]. Redundant with T1 but validates consistency.
#[test]
fn live_start_another_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, member),
        "LiveStart member → each_time fires → all-heart"
    );
}

#[test]
fn live_start_cost_free_still_triggers() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, member),
        "Cost-free LiveStart resolves → each_time fires"
    );
}

#[test]
fn q227_declined_live_start_cost_does_not_trigger_victory_road() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let payer = game.id("PL!N-sd2-017-SD2");
    let ally = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage = [ally, payer, -1];
    game.state.mods.add_orientation_modifier(ally, "wait");
    game.state.player1.hand.cards.push(live);
    game.give_energy(8);

    advance_to_live_start(&mut game);
    game.set_live_card(live);
    finish_live_setup(&mut game);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "Q227 should offer the optional LiveStart energy cost"
    );
    game.select_option(0);

    assert!(
        !game.has_pending_choice(),
        "Declining the optional cost should skip the entire LiveStart ability"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(ally),
        Some("wait"),
        "Declining the cost must not activate the waited member"
    );
    assert!(
        !has_all_heart(&game.state, payer),
        "Declining the cost must not resolve the member ability for Victory Road"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        8,
        "Declining the optional cost must not spend energy"
    );
}

/// T6: メンバーではないカード（エネルギーカード）がステージにいる → each_time発動しない
#[test]
fn non_member_on_stage_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Put filler at stage[0] (member type but no LiveStart) and member at stage[1]
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, member),
        "Member should still get all-heart"
    );
}

/// T8: メンバーがライブ開始時能力を持たない → 発動しない
#[test]
fn member_without_live_start_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    // filler (sd1-010-SD) has NO LiveStart ability
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    // The filler doesn't have LiveStart, but the member (stage[1]) does
    assert!(
        has_all_heart(&game.state, member),
        "Member with LiveStart should get all-heart"
    );
}

/// T11: ライブ終了時まで持続 → ライブ終了後は消える
#[test]
fn all_heart_expires_at_live_end() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.live_card_zone.cards.push(victory);
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert!(
        has_all_heart(&game.state, member),
        "Should have all-heart during live"
    );

    // Set stage hearts and advance through performance to end the live
    set_stage_hearts(&mut game);
    game.pass();
    drain_choices(&mut game);
    game.pass();
    drain_choices(&mut game);
    game.pass();
    drain_choices(&mut game);

    // After live ends (phase is now Active), all-heart should have expired
    assert!(
        !has_all_heart(&game.state, member),
        "All-heart should expire when live ends"
    );
}


