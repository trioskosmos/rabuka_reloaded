//! Tail of `live_each_time_victory_road_late_test.rs` (T6 split): T18
//! live_success force-drain, T14 own-live no-trigger, Baad Cage cost-limit
//! block (T19–T23). Assertions unchanged; head helpers duplicated
//! (`total_all_heart` omitted — unused in this chunk).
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

/// T18: ab#1 (LiveSuccess each_time) resolves through the same force-drain the
///      LiveStart each_time uses (T15/T16) — the player is never asked to order
///      it. Records the prompt TYPES the ライブ成功時 window raises, which a
///      "3 cards were drawn" count can never say.
#[test]
fn test_live_success_each_time_drains_after_success() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let member = game.id("PL!SP-bp2-009-R\u{ff0b}");
    let filler = game.new_id("PL!-sd1-010-SD");
    let hand_card = game.new_id("PL!-bp3-013-N");
    let yell_h04 = game.id("PL!S-sd1-003-SD");
    let yell_h05 = game.id("PL!S-PR-014-PR");
    let m1 = game.id("PL!-sd1-001-SD");
    let m2 = game.id("PL!-sd1-002-SD");
    let m3 = game.id("PL!-sd1-003-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    put_on_deck_top(&mut game, 0, yell_h05);
    put_on_deck_top(&mut game, 0, yell_h04);
    game.pass();
    drain_choices(&mut game);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&victory),
        "the yell must MEET the heart requirement or no ライブ成功時 resolves"
    );

    put_on_deck_top(&mut game, 0, m3);
    put_on_deck_top(&mut game, 0, m2);
    put_on_deck_top(&mut game, 0, m1);
    let deck_before = game.state.player1.main_deck.cards.len();
    set_stage_hearts(&mut game);

    // p2's yell (no members → no reveals), then the ライブ成功時 window.
    let mut window_prompts: Vec<String> = Vec::new();
    game.pass();
    window_prompts.extend(drain_choice_types(&mut game));
    game.pass();
    window_prompts.extend(drain_choice_types(&mut game));
    game.advance_to_phase(rabuka_engine::game_state::Phase::Active);
    window_prompts.extend(drain_choice_types(&mut game));

    // Precondition FIRST: a failed live would leave the deck untouched and the
    // draw assertions below would read as a confusing "0 cards drawn".
    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&victory),
        "the live must SUCCEED before the ライブ成功時 draws mean anything"
    );
    // The each_time is FORCE-drained: had it leaked into the player's choice
    // pool, a SelectAutoAbility ordering prompt would appear here (that is
    // exactly what T15/T16 guard against on the LiveStart side).
    assert!(
        !window_prompts.iter().any(|t| t == "SelectAutoAbility"),
        "the each_time must be auto-resolved, never offered as a choice; \
         prompts in the ライブ成功時 window were {:?}",
        window_prompts
    );
    // The only prompt the window may raise is 鬼塚夏美's mandatory discard.
    assert_eq!(
        window_prompts
            .iter()
            .filter(|t| *t == "SelectCard")
            .count(),
        1,
        "exactly one SelectCard — 「手札を1枚控え室に置く」; got {:?}",
        window_prompts
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 3,
        "LiveSuccess (2) + each_time (1) = exactly 3 draws"
    );
    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&m1), "deck top (PL!-sd1-001-SD) reached hand");
    assert!(hand.contains(&m2), "deck 2nd (PL!-sd1-002-SD) reached hand");
    assert!(hand.contains(&m3), "deck 3rd (PL!-sd1-003-SD) reached hand");
}

/// T14: ライブカード自身のライブ成功時能力 → メンバーでない → ビクトリーロード発動しない
/// 君のこころは輝いてるかい？ (PL!S-bp2-024-L) is a live card with LiveSuccess "draw 2, discard 1".
/// Victory Road ab#1 watches "メンバーの" (member's) LiveSuccess → live card's own LiveSuccess
/// does NOT trigger it.
#[test]
fn live_card_own_live_success_no_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let victory = game.id("PL!N-bp5-030-L");
    let live_card = game.id("PL!S-bp2-024-L");
    let member = game.id("PL!-bp3-012-N");
    let filler = game.new_id("PL!-sd1-010-SD");
    let hand_card = game.new_id("PL!-bp3-013-N");
    // Yell supply, as in T12: the live card's need_heart (h01..h06 + h0×7)
    // must actually be MET, or the live never succeeds and the 「draw 2」 this
    // test measures never resolves. The two members here print h01/h03 only,
    // so the coloured gaps are covered with All hearts instead — 君のこころは
    // 輝いてるかい？ additionally needs h05, which the yelled card covers.
    let yell_h05 = game.id("PL!S-PR-014-PR");
    let m1 = game.id("PL!-sd1-001-SD");
    let m2 = game.id("PL!-sd1-002-SD");
    let m3 = game.id("PL!-sd1-003-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Don't push to live_card_zone yet; set_live_card handles that.
    game.state.player1.stage.stage[0] = filler;
    game.state.player1.stage.stage[1] = member;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(live_card);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);
    game.state.player1.hand.cards.push(hand_card);

    advance_to_live_start(&mut game);
    game.set_live_card(victory);
    // Manually add the second live card (君のこころは輝いてるかい？) to the zone
    game.state.player1.live_card_zone.cards.push(live_card);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    // Heart budget. 繚乱！ビクトリーロード needs heart01..heart06 PLUS heart0×7
    // — 13 icons — and 君のこころは輝いてるかい？ needs 2 more. Three staged
    // members cannot print that many hearts (an All heart covers a coloured
    // deficit, not the whole heart0 bucket), so the live FAILS at the yell and
    // the ライブ成功時 under test never resolves. Cancel the COLORLESS (heart0)
    // requirement on both live cards; the six coloured icons stay enforced,
    // which is all this test needs in order to reach a successful live.
    game.state
        .mods
        .add_need_heart_modifier(victory, HeartColor::Heart00, -7);
    game.state
        .mods
        .add_need_heart_modifier(live_card, HeartColor::Heart00, -1);
    put_on_deck_top(&mut game, 0, yell_h05);
    grant_all_hearts(&mut game, filler, 10);
    grant_all_hearts(&mut game, member, 10);
    game.pass();
    drain_choices(&mut game);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&victory),
        "the yell must MEET the heart requirement or no ライブ成功時 resolves"
    );

    put_on_deck_top(&mut game, 0, m3);
    put_on_deck_top(&mut game, 0, m2);
    put_on_deck_top(&mut game, 0, m1);
    let deck_before = game.state.player1.main_deck.cards.len();
    set_stage_hearts(&mut game);

    game.pass();
    drain_choices_picking_first(&mut game);
    game.pass();
    drain_choices_picking_first(&mut game);
    game.advance_to_phase(rabuka_engine::game_state::Phase::Active);
    drain_choices_picking_first(&mut game);

    // Precondition FIRST: a failed live would leave the deck untouched and the
    // draw assertion below would read as a confusing "0 cards drawn".
    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&victory),
        "the live must SUCCEED before the ライブ成功時 draw means anything"
    );
    // The live card (PL!S-bp2-024-L) has LiveSuccess → draws 2, discards 1.
    // The member (PL!-bp3-012-N) has NO LiveSuccess.
    // Victory Road should NOT fire: 「自分のステージにいるメンバーの」 — a live
    // card is not a member. Exactly 2, not 3: the third draw is the whole
    // difference T12 measures, and "the deck shrank" cannot tell them apart.
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 2,
        "only the live card's own LiveSuccess (draw 2) — no each_time draw"
    );
    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&m1), "deck top (PL!-sd1-001-SD) reached hand");
    assert!(hand.contains(&m2), "deck 2nd (PL!-sd1-002-SD) reached hand");
    assert!(
        !hand.contains(&m3),
        "the 3rd deck card must NOT be drawn — that is the each_time draw"
    );
}

/// T19: バアドケージ card_count_condition with cost_limit — NO qualifying members.
///
/// Place Baad Cage as live card with 2 filler members on stage
/// (no 蓮ノ空 group, no cost >= 10). The condition should be false.
#[test]
fn baad_cage_cost_limit_no_match() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Verify cost_limit is parsed correctly on the ability
    let card_data = game.state.card_database.get_card(baad_cage);
    assert!(card_data.is_some(), "Baad Cage card should load");
    if let Some(card) = card_data {
        let has_cost_limit = card.resolved_abilities().any(|ab| {
            ab.effect.as_ref().is_some_and(|eff| {
                eff.condition.as_ref().is_some_and(|cond| {
                    cond.get_cost_limit() == Some(10)
                        && cond.get_cost_limit_operator()
                            == Some(rabuka_engine::card::Operator::Gte)
                })
            })
        });
        assert!(
            has_cost_limit,
            "Baad Cage should have cost_limit=10, operator=>="
        );
    }

    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        0,
        "No qualifying members → score 0"
    );
}

/// T20: バアドケージ — 2 蓮ノ空 members with cost >= 10 → score +1.
///
/// Place Baad Cage as live card with 2 蓮ノ空 members on stage
/// (sayaka cost=11, kozue cost=13). Both match the condition
/// (group=蓮ノ空, cost >= 10, count >= 2) → LiveStart grants +1 score.
#[test]
fn baad_cage_cost_limit_two_hasunosora_members_grants_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let sayaka = game.id("PL!HS-bp1-002-R");
    let kozue = game.id("PL!HS-bp1-003-R\u{ff0b}");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Stage: 2 蓮ノ空 members (both cost >= 10) → condition met
    game.state.player1.stage.stage[0] = sayaka;
    game.state.player1.stage.stage[1] = kozue;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        1,
        "2 蓮ノ空 members with cost >= 10 → score +1"
    );
}

#[test]
fn baad_cage_counts_two_physical_instances_of_same_hasunosora_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let sayaka1 = game.id("PL!HS-bp1-002-R");
    let sayaka2 = game.new_id("PL!HS-bp1-002-R");
    let filler = game.new_id("PL!-sd1-010-SD");
    assert_ne!(sayaka1, sayaka2);

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[0] = sayaka1;
    game.state.player1.stage.stage[1] = sayaka2;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    assert!(!game.has_pending_choice());

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        1,
        "two physical copies of one cost-11 member satisfy the two-member threshold"
    );
}

/// T21: バアドケージ — 1 蓮ノ空 member with cost >= 10 → score 0.
///
/// Only 1 member meets the condition (count >= 2 required).
/// Verifies the count threshold is enforced independently of cost_limit.
#[test]
fn baad_cage_cost_limit_one_member_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let sayaka = game.id("PL!HS-bp1-002-R"); // cost=11, 蓮ノ空
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Stage: 1 蓮ノ空 member (cost >= 10) + 1 filler → condition fails (count < 2)
    game.state.player1.stage.stage[0] = sayaka;
    game.state.player1.stage.stage[1] = filler;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        0,
        "Only 1 qualifying member → score 0"
    );
}

/// T22: バアドケージ — 2 蓮ノ空 members, one cost < 10 → score 0.
///
/// Verify cost_limit works: one member has cost=9 (< 10) so only 1
/// member meets the full condition → count < 2 → no score.
#[test]
fn baad_cage_cost_limit_one_below_threshold_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let sayaka = game.id("PL!HS-bp1-002-R"); // cost=11, 蓮ノ空 ✓
    let low_cost = game.id("PL!HS-bp1-005-PR"); // cost=9, 蓮ノ空 ✗ (< 10)
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Stage: 2 蓮ノ空 members, but one cost=9 → only 1 qualifies → condition fails
    game.state.player1.stage.stage[0] = sayaka;
    game.state.player1.stage.stage[1] = low_cost;
    game.state.player1.stage.stage[2] = -1;
    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        0,
        "Only 1 of 2 蓮ノ空 members has cost >= 10 → score 0"
    );
}

/// T23: 3 qualifying 蓮ノ空 members → score +1 (same as 2, condition is >=2).
#[test]
fn baad_cage_three_members_score_still_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let baad_cage = game.id("PL!HS-bp5-020-L");
    let sayaka = game.id("PL!HS-bp1-002-R"); // cost=11
    let kozue = game.id("PL!HS-bp1-003-R\u{ff0b}"); // cost=13
    let multiname = game.id("LL-bp1-001-R\u{ff0b}"); // cost=20, matches 蓮ノ空
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Stage: 3 qualifying 蓮ノ空 members (all cost >= 10)
    game.state.player1.stage.stage[0] = sayaka;
    game.state.player1.stage.stage[1] = kozue;
    game.state.player1.stage.stage[2] = multiname;
    game.state.player1.hand.cards.push(baad_cage);
    game.state.player1.hand.cards.push(filler);

    advance_to_live_start(&mut game);
    game.set_live_card(baad_cage);
    finish_live_setup(&mut game);
    drain_choices(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(baad_cage),
        1,
        "3 qualifying members → score +1 (condition is >=2)"
    );
}
