//! Q292 / Q293 / Q294 — what counts as a ライブ開始時 ability having
//! 「解決した」 for a resolution watcher.
//!
//! 繚乱！ビクトリーロード `PL!N-bp5-030-L` ab#0:
//! 「自分のステージにいるメンバーの【ライブ開始時】能力が解決するたび、
//!   そのメンバーが[ALLハート]を持たない場合、ライブ終了まで、そのメンバーは
//!   [ALLハート]を得る。」
//!
//! The three official rulings split one question three ways, and each answers a
//! DIFFERENT half of "resolved":
//!
//! * **Q292** — the ability worked but did nothing (its condition was unmet).
//!   It still counts: the watcher fires.  「解決」 is not 「なにかした」.
//! * **Q293** — the ability was NEGATED.  It does not count: a negated ability
//!   is never resolved, so the watcher must stay dormant.
//! * **Q294** — the ability never triggered at all (a 【センター】 ability on a
//!   member outside the centre area).  It does not count.
//!
//! Q293 and Q294 are therefore the two negative controls for Q292.  Without
//! them "the watcher fired" could just mean the engine fires on every
//! board-state scan — the exact regression
//! `live_start_success_resolved_watcher_arms_only_after_resolution_test.rs`
//! pins from the other side.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const VICTORY_ROAD: &str = "PL!N-bp5-030-L";

/// 嵐 千砂都 `PL!SP-bp5-003-AR` ab#1 — 【ライブ開始時】【センター】:
/// activate every 『Liella!』 member and every own energy.  Cost-free and
/// choice-free, so "did it resolve" is unambiguous.
const CHISATO: &str = "PL!SP-bp5-003-AR";

/// 優木せつ菜 `PL!N-bp5-007-R＋` ab#0 — 【ライブ開始時】: gain heart02 ×2 only
/// when the two success-live zones hold the SAME number of cards.  An unequal
/// pair makes it resolve and do nothing — Q292's exact case.
const SETSUNA: &str = "PL!N-bp5-007-R＋";

/// 澁谷かのん `PL!SP-bp2-001-P` 登場: may negate ALL ライブ開始時 abilities of one
/// own 『Liella!』 member until live end.  Q293's negation source.
const KANON: &str = "PL!SP-bp2-001-P";

/// 繚乱's ALL-heart grant is a `live_end` heart modifier on the member.
fn all_heart_count(game: &TestGame, cid: i16) -> i16 {
    game.state
        .mods
        .heart_modifiers
        .get(&cid)
        .and_then(|h| h.get(&HeartColor::All))
        .map_or(0, |e| e.total())
}

/// Shared fixture: 繚乱 in hand (set_live_card moves it into the live zone),
/// `member_card_no` on the stage at `area`, both decks stocked.
fn stage_fixture(member_card_no: &str, area: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.new_id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    let member = game.new_id(member_card_no);
    game.state.player1.hand.cards.push(game.id(VICTORY_ROAD));
    game.state.player1.hand.cards.push(filler);

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.stage.stage[area] = member;
    (game, member)
}

/// Drive the turn into the ライブ開始時 window and drain it.
fn open_live_start_window(game: &mut TestGame) {
    let victory = game.state.player1.hand.cards[0];
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(victory);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

fn prints_trigger(game: &TestGame, cid: i16, trig: &str) -> bool {
    game.db
        .get_card(cid)
        .unwrap()
        .resolved_abilities()
        .any(|a| a.triggers.as_deref() == Some(trig))
}

// ─────────────────────────────────────────────────────────────
// Q292 — resolved, but the effect did nothing → STILL counts
// ─────────────────────────────────────────────────────────────

/// Q292: 「【ライブ開始時】【ライブ成功時】能力がはたらきましたが、条件を満たさず
/// 能力はなにもしませんでした。このとき、このカードの【自動】能力は誘発しますか？」
/// → はい、誘発します。
#[test]
fn q292_live_start_resolved_but_did_nothing_still_arms_watcher() {
    let (mut game, setsuna) = stage_fixture(SETSUNA, 1);

    assert!(
        prints_trigger(&game, setsuna, "ライブ開始時"),
        "Q292 fixture: {SETSUNA} must print a ライブ開始時 ability"
    );

    // Unequal success-live zones → the condition is NOT met → the ability
    // resolves and does nothing.
    let live = game.new_id("PL!-sd1-020-SD");
    game.state.player1.success_live_card_zone.cards.push(live);
    assert_ne!(
        game.state.player1.success_live_card_zone.cards.len(),
        game.state.player2.success_live_card_zone.cards.len(),
        "Q292 premise: the success-live counts must DIFFER so the ability does nothing"
    );

    let heart02_of = |g: &TestGame| {
        g.state
            .mods
            .heart_modifiers
            .get(&setsuna)
            .and_then(|h| h.get(&HeartColor::Heart02))
            .map_or(0, |e| e.total())
    };
    let before = heart02_of(&game);

    open_live_start_window(&mut game);

    assert_eq!(
        heart02_of(&game),
        before,
        "Q292 premise: the unmet condition must produce no heart02 of its own"
    );
    assert_eq!(
        all_heart_count(&game, setsuna),
        1,
        "Q292: an ability that resolved and did nothing still counts as 解決, so \
         繚乱 must grant exactly one ALL heart"
    );
}

// ─────────────────────────────────────────────────────────────
// Q294 — 【センター】 ability outside the centre area → does NOT count
// ─────────────────────────────────────────────────────────────

/// Q294: 「【ライブ開始時】【センター】…を持つメンバーがセンター以外のエリアに
/// 登場しています。これらによってこのカードの【自動】能力は誘発しますか？」→ いいえ。
#[test]
fn q294_center_ability_off_center_does_not_arm_watcher() {
    let (mut game, chisato) = stage_fixture(CHISATO, 0); // LEFT SIDE, not centre

    assert!(
        prints_trigger(&game, chisato, "ライブ開始時"),
        "Q294 fixture: {CHISATO} must print a ライブ開始時 ability"
    );
    let gated = game
        .db
        .get_card(chisato)
        .unwrap()
        .resolved_abilities()
        .any(|a| {
            a.triggers.as_deref() == Some("ライブ開始時") && a.full_text.contains("センター")
        });
    assert!(
        gated,
        "Q294 fixture: {CHISATO}'s ライブ開始時 ability must be gated on センター"
    );
    assert_ne!(
        game.state.player1.stage.stage[1], chisato,
        "Q294 premise: the member must NOT be in the centre area"
    );

    open_live_start_window(&mut game);

    assert_eq!(
        all_heart_count(&game, chisato),
        0,
        "Q294: a 【センター】 ability that never triggered outside the centre \
         area must not arm 繚乱"
    );
}

/// Q294 control: the SAME card in the centre area DOES resolve, so the negative
/// above measures the centre restriction and not a broken fixture.
#[test]
fn q294_center_ability_in_center_arms_watcher() {
    let (mut game, chisato) = stage_fixture(CHISATO, 1);

    open_live_start_window(&mut game);

    assert_eq!(
        all_heart_count(&game, chisato),
        1,
        "Q294 control: the same 【センター】 ability IN the centre area resolves — \
         that is what makes the off-centre negative meaningful"
    );
}

// ─────────────────────────────────────────────────────────────
// Q293 — a negated ability never resolved → does NOT count
// ─────────────────────────────────────────────────────────────

/// Q293: 「【ライブ開始時】【ライブ成功時】能力が無効になっているとき、このカードの
/// 【自動】能力は誘発しますか？」 → いいえ。無効になっている能力は解決されません。
#[test]
fn q293_negated_live_start_does_not_arm_watcher() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.new_id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    let victory = game.id(VICTORY_ROAD);
    let chisato = game.new_id(CHISATO);
    let kanon = game.new_id(KANON);

    game.state.player1.hand.cards.push(victory);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [-1, chisato, -1];
    game.give_energy(20);

    // かのん debuts and negates 千砂都's ライブ開始時 abilities.
    game.add_to_hand(kanon);
    game.play_to_stage(kanon, MemberArea::LeftSide);
    // The optional invalidation is offered as a SelectCard over ALL own
    // 『Liella!』 members (printed targeting, Q106/Q316 class): picking
    // 千砂都 specifically IS accepting it. Resolve her filtered index
    // from the pending detail instead of assuming position 0 — かのん
    // herself is also a matching member now.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Q293: かのん's debut must offer the optional negation as a stage selection"
    );
    let chisato_slot = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .position(|&id| id == chisato)
        .expect("fixture: chisato staged");
    // Generated ChoiceSelect actions carry positions WITHIN
    // filtered_indices (game_setup.rs), so resolve hers explicitly.
    let filtered_indices = match game.get_pending_choice().clone() {
        rabuka_engine::ability::types::Choice::SelectCard {
            filtered_indices: Some(fi),
            ..
        } => fi,
        other => panic!("Q293: expected SelectCard with filtered_indices, got {other:?}"),
    };
    let chisato_pick = filtered_indices
        .iter()
        .position(|&slot| slot == chisato_slot)
        .unwrap_or_else(|| {
            panic!(
                "Q293: chisato slot {chisato_slot} not offered in {filtered_indices:?}"
            )
        });
    game.select_indices(&[chisato_pick]);
    game.drain_choices_taking(&["SelectCard"]);

    assert!(
        game.state
            .is_ability_invalidated(chisato, &AbilityTrigger::LiveStart),
        "Q293 premise: 千砂都's ライブ開始時 abilities must actually be negated \
         before the live-start window opens"
    );

    open_live_start_window(&mut game);

    assert_eq!(
        all_heart_count(&game, chisato),
        0,
        "Q293: a negated ライブ開始時 ability is never resolved, so 繚乱 must not \
         grant an ALL heart"
    );
}
