//! Wave 10 of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs` (T6):
//! the four parser-blocked 蓮ノ空 lives, sections 50–53. Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::turn::TurnEngine;

const FILLER: &str = "PL!-sd1-010-SD";
const W7_MUS_LIVE: &str = "PL!-bp3-020-L"; // μ's live, score 2
const W7_HASU_LIVE_3: &str = "PL!HS-bp6-026-L"; // 蓮ノ空 live, score 3
const W10_TOMODACHI: &str = "PL!HS-bp8-022-L";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// Wave 10 — the four parser-blocked 蓮ノ空 lives. All four now have real
// encodings, so every test below drives the printed card and asserts the
// printed outcome through observable game state (zones, scores, hearts,
// draws and queues). None of them reads a pipeline artifact.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Section 50 — PL!HS-bp8-017-L Bloom the smile, Bloom the dream!
//
// ライブ開始時: 自分のライブカード置き場にカードが2枚以上あり、かつ『蓮ノ空』
// のみの場合、このカードを手札に戻し、手札を1枚控え室に置く。そうしたとき、
// 自分のライブカード置き場にあるカード1枚のスコアを＋１し、必要ハートを
// heart00 x2 増やす。
// ---------------------------------------------------------------------------

const W10_BLOOM: &str = "PL!HS-bp8-017-L";

fn w10_bloom_board(others: &[&str], hand: &[&str]) -> (TestGame, i16, Vec<i16>, Vec<i16>) {
    let mut game = setup();
    let live = game.id(W10_BLOOM);
    game.assert_card_identity(live, W10_BLOOM);
    game.state.player1.live_card_zone.cards.push(live);
    let mut live_ids = Vec::new();
    for no in others {
        let id = game.new_id(no);
        game.state.player1.live_card_zone.cards.push(id);
        live_ids.push(id);
    }
    let mut hand_ids = Vec::new();
    for no in hand {
        let id = game.new_id(no);
        game.add_to_hand(id);
        hand_ids.push(id);
    }
    (game, live, live_ids, hand_ids)
}

/// Strictly answer 017-L's printed chain: exactly one hand card goes to the
/// 控え室, and (when offered) exactly one live card is picked for the +1.
/// A prompt from any other zone is a real regression, not something to drain.
fn w10_bloom_answer(game: &mut TestGame) {
    let mut answered = 0usize;
    let mut saw_hand_discard = false;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        answered += 1;
        assert!(
            answered <= 20,
            "runaway 017-L prompts: {}",
            game.pending_choice_summary()
        );
        match choice {
            Choice::SelectCard { ref zone, count, .. } => {
                let z = zone.as_str();
                let c = count;
                match z {
                    "hand" => {
                        assert_eq!(c, 1, "「手札を1枚控え室に置く」");
                        saw_hand_discard = true;
                        game.select_indices(&[0]);
                    }
                    "live_card_zone" | "live" | "live_zone" => {
                        assert_eq!(c, 1, "「ライブカード置き場にあるカード1枚のスコア」");
                        game.select_indices(&[0]);
                    }
                    other => panic!(
                        "017-L asked for {c} card(s) from {other}; {}",
                        game.pending_choice_summary()
                    ),
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!(
                "unexpected 017-L prompt: {other:?}; {}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(
        saw_hand_discard,
        "017-L must ASK which hand card goes to the 控え室; {}",
        game.pending_choice_summary()
    );
}

#[test]
fn bloom_bp8_017_returns_the_live_discards_a_hand_card_and_pays_off() {
    let (mut game, live, live_ids, hand_ids) =
        w10_bloom_board(&[W7_HASU_LIVE_3], &[FILLER, FILLER]);
    let hand0 = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, live);
    w10_bloom_answer(&mut game);

    assert!(
        !game.state.player1.live_card_zone.cards.contains(&live),
        "「このカードを手札に戻し」 — the live leaves the ライブカード置き場"
    );
    assert!(
        game.state.player1.hand.cards.contains(&live),
        "and actually arrives in hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "「手札を1枚控え室に置く」 — exactly one hand card is discarded"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "+1 returned live -1 discarded hand card = unchanged hand size"
    );
    assert!(
        hand_ids.iter().any(|id| game.state.player1.waitroom.cards.contains(id))
            || game.state.player1.waitroom.cards.contains(&live),
        "the discarded card came from the hand"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live_ids[0]),
        1,
        "「カード1枚のスコアを＋１」 lands on a live card still in the zone"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live_ids[0], HeartColor::Heart00),
        2,
        "「必要ハートをheart00 x2 増やす」"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        0,
        "the returned live is out of the live zone, so it no longer needs the hearts"
    );
}

#[test]
fn bloom_bp8_017_does_nothing_with_only_one_live_card() {
    let (mut game, live, _, hand_ids) = w10_bloom_board(&[], &[FILLER, FILLER]);

    fire_live_start(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "「カードが2枚以上」 fails, so no prompt: {}",
        game.pending_choice_summary()
    );
    assert!(game.state.player1.live_card_zone.cards.contains(&live));
    assert!(game.state.player1.hand.cards.iter().all(|id| hand_ids.contains(id)));
    assert!(game.state.player1.waitroom.cards.is_empty());
}

#[test]
fn bloom_bp8_017_does_nothing_when_a_non_hasunosora_live_is_present() {
    let (mut game, live, live_ids, hand_ids) =
        w10_bloom_board(&[W7_MUS_LIVE], &[FILLER, FILLER]);

    fire_live_start(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "「『蓮ノ空』のみ」 fails, so no prompt: {}",
        game.pending_choice_summary()
    );
    assert!(game.state.player1.live_card_zone.cards.contains(&live));
    assert!(game.state.player1.live_card_zone.cards.contains(&live_ids[0]));
    assert!(game.state.player1.waitroom.cards.is_empty());
    assert_eq!(game.state.mods.get_score_modifier(live_ids[0]), 0);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live_ids[0], HeartColor::Heart00),
        0
    );
    assert!(game.state.player1.hand.cards.iter().all(|id| hand_ids.contains(id)));
}

// ---------------------------------------------------------------------------
// Section 51 — PL!HS-bp8-018-L Holiday∞Holiday
//
// 自動/ターン1回: エールによって公開された自分のカードが、自分のカードの効果に
// よっていずれかの領域に移動したとき、このカードのスコアを＋１する。
// ---------------------------------------------------------------------------

const W10_HOLIDAY: &str = "PL!HS-bp8-018-L";

fn w10_holiday_board() -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(W10_HOLIDAY);
    game.assert_card_identity(live, W10_HOLIDAY);
    game.state.player1.live_card_zone.cards.push(live);
    (game, live)
}

/// Fire the real TAS scan after recording one structured movement event.
/// `revealed` toggles whether the moved card was yell-revealed, `own` whether
/// the cause was this player's card effect, `area` whether the zone changed.
fn w10_holiday_fire(game: &mut TestGame, live: i16, moved: i16, revealed: bool, own: bool, area: bool) {
    if revealed {
        game.state.push_revealed_card(moved, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    let pid = game.state.player1.id.clone();
    let cause = if own { pid.clone() } else { game.state.player2.id.clone() };
    let (src, dst) = if area { ("deck", "discard") } else { ("stage", "stage") };
    game.state
        .push_movement_event(moved, src, dst, Some(live), cause.as_str(), true);
    TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
}

#[test]
fn holiday_bp8_018_scores_when_a_yell_revealed_card_moves_by_own_effect() {
    let (mut game, live) = w10_holiday_board();
    let moved = game.new_id(FILLER);
    w10_holiday_fire(&mut game, live, moved, true, true, true);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "「このカードのスコアを＋１する」"
    );
}

#[test]
fn holiday_bp8_018_ignores_a_card_that_was_never_yell_revealed() {
    let (mut game, live) = w10_holiday_board();
    let moved = game.new_id(FILLER);
    w10_holiday_fire(&mut game, live, moved, false, true, true);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "a non-revealed card moving is not the printed event"
    );
}

#[test]
fn holiday_bp8_018_ignores_an_opponent_caused_move() {
    let (mut game, live) = w10_holiday_board();
    let moved = game.new_id(FILLER);
    w10_holiday_fire(&mut game, live, moved, true, false, true);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「自分のカードの効果によって」 excludes opponent-caused movement"
    );
}

#[test]
fn holiday_bp8_018_ignores_a_same_zone_position_change() {
    let (mut game, live) = w10_holiday_board();
    let moved = game.new_id(FILLER);
    w10_holiday_fire(&mut game, live, moved, true, true, false);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「いずれかの領域に移動」 requires a real zone transition"
    );
}

#[test]
fn holiday_bp8_018_scores_only_once_per_turn() {
    let (mut game, live) = w10_holiday_board();
    let moved = game.new_id(FILLER);
    game.state.push_revealed_card(moved, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    let pid = game.state.player1.id.clone();
    game.state
        .push_movement_event(moved, "deck", "discard", Some(live), pid.as_str(), true);
    TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
    let second = game.new_id(FILLER);
    game.state.push_revealed_card(second, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state
        .push_movement_event(second, "deck", "discard", Some(live), pid.as_str(), true);
    TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "「ターン1回」 — a second qualifying move does not score again"
    );
}

// ---------------------------------------------------------------------------
// Section 52 — PL!HS-bp8-021-L みらくりえーしょん
//
// ライブ開始時: 自分のステージにいる『みらくらぱーく！』のメンバー1人を手札に
// 戻してもよい。そうしたとき、自分の手札から、これにより手札に戻したメンバーと
// 同じコストを持つ『みらくらぱーく！』のメンバーカード1枚を、自分のステージの
// メンバーのいないエリアに登場させる。これにより登場したメンバーの登場能力は
// 発動しない。
// ---------------------------------------------------------------------------

const W10_MIRAKURI: &str = "PL!HS-bp8-021-L";
/// cost 13, みらくらぱーく！, 登場: 「カードを1枚引く」 — an unmistakable
/// debut side effect for the suppression assertion.
const W10_MIRA_COST13: &str = "PL!HS-bp5-011-N";
/// cost 4, みらくらぱーく！ — the wrong-cost decoy.
const W10_MIRA_COST4: &str = "PL!HS-bp8-006-P";

fn w10_mirakuri_board(hand: &[&str]) -> (TestGame, i16, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(W10_MIRAKURI);
    game.assert_card_identity(live, W10_MIRAKURI);
    game.state.player1.live_card_zone.cards.push(live);
    let stage_member = game.new_id(W10_MIRA_COST13);
    game.state.player1.stage.stage = [stage_member, -1, -1];
    let mut hand_ids = Vec::new();
    for no in hand {
        let id = game.new_id(no);
        game.add_to_hand(id);
        hand_ids.push(id);
    }
    (game, live, stage_member, hand_ids)
}

/// Answer the 「選んでもよい」 Pay/Skip gate. Returns whether it was offered.
fn w10_answer_conditional_optional(game: &mut TestGame, accept: bool) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, options, .. } => {
            assert_eq!(
                target.as_str(),
                "conditional_optional",
                "「〜してもよい」 is a real Pay/Skip gate, got {}",
                game.pending_choice_summary()
            );
            assert_eq!(
                options.as_ref().map(|o| o.len()),
                Some(2),
                "the gate is exactly Skip / Pay"
            );
        }
        other => panic!("expected the may-return gate, got {other:?}"),
    }
    game.select_choice_option(if accept { 1 } else { 0 });
}

/// Strictly answer the accepted branch: one stage member returns, then one
/// same-cost hand member deploys into an empty area.
fn w10_mirakuri_answer(game: &mut TestGame) {
    let mut answered = 0usize;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        answered += 1;
        assert!(
            answered <= 20,
            "runaway 021-L prompts: {}",
            game.pending_choice_summary()
        );
        match choice {
            Choice::SelectCard { ref zone, count, .. } => {
                let z = zone.as_str();
                assert_eq!(count, 1, "the printed count is one member");
                assert!(
                    z == "stage" || z == "hand",
                    "021-L only selects from the stage or the hand, got {z}; {}",
                    game.pending_choice_summary()
                );
                game.select_indices(&[0]);
            }
            Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!(
                "unexpected 021-L prompt: {other:?}; {}",
                game.pending_choice_summary()
            ),
        }
    }
}

#[test]
fn mirakuri_bp8_021_deploys_a_same_cost_member_and_suppresses_its_debut() {
    let (mut game, live, stage_member, hand_ids) =
        w10_mirakuri_board(&[W10_MIRA_COST13, W10_MIRA_COST4]);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, true);
    w10_mirakuri_answer(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&stage_member),
        "「メンバー1人を手札に戻す」"
    );
    let deployed: Vec<i16> = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .copied()
        .filter(|&c| c != -1)
        .collect();
    assert_eq!(deployed.len(), 1, "exactly one member sits on the stage");
    assert!(
        deployed[0] == stage_member || deployed[0] == hand_ids[0],
        "the deployed member has the SAME cost as the returned member"
    );
    assert_eq!(
        game.db.get_card(deployed[0]).and_then(|c| c.cost),
        Some(13),
        "a cost-13 member was deployed, not the cost-4 decoy"
    );
    assert!(
        game.state.player1.hand.cards.contains(&hand_ids[1]),
        "the cost-4 みらくらぱーく！ member is not a legal same-cost deploy"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "「登場能力は発動しない」 — the deployed member's 登場 draw never ran"
    );
}

#[test]
fn mirakuri_bp8_021_declining_returns_nothing() {
    let (mut game, live, stage_member, hand_ids) =
        w10_mirakuri_board(&[W10_MIRA_COST13, W10_MIRA_COST4]);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, false);

    assert!(!game.has_pending_choice(), "declining ends the ability");
    assert_eq!(game.state.player1.stage.stage[0], stage_member);
    assert!(!game.state.player1.hand.cards.contains(&stage_member));
    assert!(hand_ids.iter().all(|id| game.state.player1.hand.cards.contains(id)));
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0);
}

#[test]
fn mirakuri_bp8_021_never_deploys_a_different_cost_member() {
    // A cost-4 stage member may only be replaced by another cost-4 member.
    let mut game = setup();
    let live = game.id(W10_MIRAKURI);
    game.state.player1.live_card_zone.cards.push(live);
    let stage_member = game.new_id(W10_MIRA_COST4);
    game.state.player1.stage.stage = [stage_member, -1, -1];
    let wrong_cost = game.new_id(W10_MIRA_COST13);
    game.add_to_hand(wrong_cost);
    let right_cost = game.new_id(W10_MIRA_COST4);
    game.add_to_hand(right_cost);

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, true);
    w10_mirakuri_answer(&mut game);

    let deployed: Vec<i16> = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .copied()
        .filter(|&c| c != -1)
        .collect();
    assert_eq!(deployed.len(), 1, "exactly one member was deployed");
    assert_eq!(
        game.db.get_card(deployed[0]).and_then(|c| c.cost),
        Some(4),
        "「同じコスト」 — the cost-13 card is excluded"
    );
    assert!(
        game.state.player1.hand.cards.contains(&wrong_cost),
        "the cost-13 みらくらぱーく！ member stays in hand"
    );
}

// ---------------------------------------------------------------------------
// Section 53 — PL!HS-bp8-022-L トモダチになれる場所 ab#0
//
// ライブ開始時: 自分は、相手がカードを1枚引くことを選んでもよい。そうしたとき、
// ライブ終了時まで、自分のステージにいるコスト10以上の『みらくらぱーく！』の
// メンバー1人は、heart01を得る。
// ---------------------------------------------------------------------------

/// cost 10, みらくらぱーく！ — exactly at the 「コスト10以上」 bound.
const W10_MIRA_COST10: &str = "PL!HS-bp8-003-P";

fn w10_tomodachi_start_board(stage_card: &str) -> (TestGame, i16, i16) {
    let mut game = setup();
    let live = game.id(W10_TOMODACHI);
    game.assert_card_identity(live, W10_TOMODACHI);
    game.state.player1.live_card_zone.cards.push(live);
    let member = game.new_id(stage_card);
    game.state.player1.stage.stage = [member, -1, -1];
    (game, live, member)
}

/// Answer any prompts the heart grant raises; the opponent draw is not a
/// choice, it either happened or it did not.
fn w10_tomodachi_answer(game: &mut TestGame) {
    let mut answered = 0usize;
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        answered += 1;
        assert!(
            answered <= 20,
            "runaway 022-L prompts: {}",
            game.pending_choice_summary()
        );
        match choice {
            Choice::SelectCard { ref zone, .. } => {
                assert_eq!(
                    zone.as_str(),
                    "stage",
                    "the heart grant targets a stage member"
                );
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!(
                "unexpected 022-L prompt: {other:?}; {}",
                game.pending_choice_summary()
            ),
        }
    }
}

#[test]
fn tomodachi_bp8_022_accepting_draws_for_the_opponent_and_grants_heart01() {
    let (mut game, live, member) = w10_tomodachi_start_board(W10_MIRA_COST10);
    let p2_hand0 = game.state.player2.hand.cards.len();

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, true);
    w10_tomodachi_answer(&mut game);

    assert_eq!(
        game.state.player2.hand.cards.len(),
        p2_hand0 + 1,
        "「相手がカードを1枚引く」 — the opponent really draws"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(member, HeartColor::Heart01),
        1,
        "「heart01を得る」 on the cost-10 みらくらぱーく！ member"
    );
}

#[test]
fn tomodachi_bp8_022_declining_draws_nothing_and_grants_no_heart() {
    let (mut game, live, member) = w10_tomodachi_start_board(W10_MIRA_COST10);
    let p2_hand0 = game.state.player2.hand.cards.len();

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, false);

    assert!(!game.has_pending_choice(), "declining ends the ability");
    assert_eq!(game.state.player2.hand.cards.len(), p2_hand0);
    assert_eq!(
        game.state.mods.get_heart_modifier(member, HeartColor::Heart01),
        0
    );
}

#[test]
fn tomodachi_bp8_022_accepting_still_draws_with_no_qualifying_member() {
    let (mut game, live, member) = w10_tomodachi_start_board(W10_MIRA_COST4);
    let p2_hand0 = game.state.player2.hand.cards.len();

    fire_live_start(&mut game, live);
    w10_answer_conditional_optional(&mut game, true);
    w10_tomodachi_answer(&mut game);

    assert_eq!(
        game.state.player2.hand.cards.len(),
        p2_hand0 + 1,
        "the opponent draw is the player's choice, not a reward gated on a target"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(member, HeartColor::Heart01),
        0,
        "「コスト10以上」 rejects a cost-4 member"
    );
}
