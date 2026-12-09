//! Two 「手札を1枚控え室に置いてもよい：…『X』のメンバー1人は、ハートを得る」 live-start
//! abilities, both driven through a REAL live-start phase walk:
//!
//! * `PL!HS-bp6-003-P` / `-R` 大沢瑠璃乃 ab#1 (ability 394) — 『みらくらぱーく！』の
//!   メンバー1人は heart01 を得る。**このメンバー以外** is NOT printed, so 瑠璃乃 may
//!   target herself.
//! * `PL!N-bp3-002-P` / `-R` 中須かすみ ab#0 (ability 446) — 好きなハートの色を1つ指定し、
//!   **このメンバー以外**の『虹ヶ咲』のメンバー1人がそのハートを得る。
//!
//! # Why this is a separate file
//!
//! `rurino_debut_activate_wait_member_add_live_card_test.rs` only ever drives
//! 瑠璃乃's 登場 ability (393), so ab#1 (394) was never dispatched at all. かすみ's
//! 446 has the same shape and the same hole. Both are the 「optional discard, then
//! pick a group member」 pattern, so one fixture walks both.
//!
//! The self-exclusion pair is the point of covering them together: 394 prints no
//! 「このメンバー以外」 and must therefore allow 瑠璃乃 to buff herself, while 446
//! prints it and must not allow かすみ to buff herself. An engine that applies one
//! rule to both fails exactly one of the two tests.
//!
//! @covers PL!HS-bp6-003 trigger = ライブ開始時
//! @covers PL!N-bp3-002 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;

const RURINO: &str = "PL!HS-bp6-003-P"; // 大沢瑠璃乃, みらくらぱーく！
const MIRAKURA: &str = "PL!HS-sd1-011-SD"; // 大沢瑠璃乃, みらくらぱーく！, NO printed ability
const KASUMI: &str = "PL!N-bp3-002-P"; // 中須かすみ, 虹ヶ咲
const NIJI: &str = "PL!N-sd1-011-SD"; // 虹ヶ咲, 起動 only — never fires at live start
const OUTSIDER: &str = "PL!-sd1-010-SD"; // μ's, no printed ability
const LIVE: &str = "PL!-sd1-020-SD"; // ability-free live
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage `stage` (left, centre, right), give the player a hand and a live, then
/// walk Main → LiveCardSetP1 → LiveCardSetP2 → FirstAttackerPerformance so the
/// ライブ開始時 window opens for real.
fn walk_to_live_start(stage: [&str; 3]) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let mut stage_ids = [-1i16; 3];
    for (slot, card_no) in stage.iter().enumerate() {
        let id = game.id(card_no);
        game.assert_card_identity(id, card_no);
        stage_ids[slot] = id;
    }
    game.state.player1.stage.stage = stage_ids;

    let live_id = game.id(LIVE);
    game.add_to_hand(live_id);
    for _ in 0..3 {
        let h = game.new_id(FILLER);
        game.add_to_hand(h);
    }
    game.give_energy(10);

    for _ in 0..5 {
        game.pass();
    }
    let live = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .copied()
        .find(|&c| {
            game.db
                .get_card(c)
                .is_some_and(|card| card.card_type == rabuka_engine::card::CardType::Live)
        })
        .expect("the fixture must still hold the live card in hand");
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();
    game
}

/// The optional-cost pair: confirm the ability, then answer the hand prompt with
/// `pay == true` (discard one) or `false` (skip the whole cost).
fn answer_optional_cost(game: &mut TestGame, pay: bool) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(
                    *allow_skip,
                    "手札を1枚控え室に置いてもよい — the hand cost is optional"
                );
                if pay {
                    game.select_indices(&[0]);
                } else {
                    game.select_indices(&[]);
                }
                return;
            }
            other => panic!(
                "unexpected prompt while answering the optional cost: {}",
                other.description()
            ),
        }
    }
    panic!("the optional cost prompt never appeared (guard exhausted)");
}

fn heart01(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart01)
}

/// The 「…のメンバー1人」 pick when exactly ONE candidate is legal: the engine
/// resolves it without asking, so this only answers a prompt if one appears.
/// Anything other than a stage card prompt is a failure.
fn answer_single_candidate_pick(game: &mut TestGame) {
    if !game.has_pending_choice() {
        return;
    }
    game.assert_choice_kind(&["SelectCard"]);
    let (zone, count) = match game.get_pending_choice() {
        Choice::SelectCard { zone, count, .. } => (zone.clone(), *count),
        _ => unreachable!(),
    };
    assert_eq!(zone, "stage", "the target is a stage member");
    assert_eq!(count, 1, "exactly one member gains the heart");
    game.select_indices(&[0]);
}

/// 394, paying the cost: the 『みらくらぱーく！』 member the player picks gains
/// exactly one heart01, and the non-group member beside her gains nothing.
#[test]
fn rurino_live_start_paid_discard_grants_heart01_to_the_chosen_group_member() {
    // Candidates for 「自分のステージにいる『みらくらぱーく！』のメンバー1人」 are
    // MIRAKURA (left) and 瑠璃乃 (centre), in stage order; OUTSIDER is not eligible.
    let mut game = walk_to_live_start([MIRAKURA, RURINO, OUTSIDER]);
    let mira = game.state.player1.stage.stage[0];
    let rurino = game.state.player1.stage.stage[1];
    let outsider = game.state.player1.stage.stage[2];
    assert_eq!(heart01(&game, mira), 0, "precondition: no heart01 yet");

    let waitroom_before = game.state.player1.waitroom.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    answer_optional_cost(&mut game, true);
    assert!(
        game.has_pending_choice(),
        "the effect must then ask WHICH 『みらくらぱーく！』 member gains the heart"
    );
    game.assert_choice_kind(&["SelectCard"]);
    let (zone, count) = match game.get_pending_choice() {
        Choice::SelectCard { zone, count, .. } => (zone.clone(), *count),
        _ => unreachable!(),
    };
    assert_eq!(zone, "stage", "the target is a stage member");
    assert_eq!(count, 1, "exactly one member gains the heart");
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 1,
        "the optional cost was paid — one card reached the waitroom"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "the cost came out of hand"
    );
    assert_eq!(
        heart01(&game, mira),
        1,
        "『みらくらぱーく！』のメンバー1人は heart01 を得る — the chosen group member gains +1"
    );
    assert_eq!(
        heart01(&game, rurino),
        0,
        "only ONE member gains it — 瑠璃乃 is a legal target but was not the one chosen"
    );
    assert_eq!(
        heart01(&game, outsider),
        0,
        "the target is scoped to 『みらくらぱーく！』 — the μ's member must gain nothing"
    );
}

/// 394, declining: nothing happens at all.
#[test]
fn rurino_live_start_declined_cost_grants_no_heart() {
    let mut game = walk_to_live_start([MIRAKURA, RURINO, OUTSIDER]);
    let mira = game.state.player1.stage.stage[0];
    let rurino = game.state.player1.stage.stage[1];
    let waitroom_before = game.state.player1.waitroom.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    answer_optional_cost(&mut game, false);

    assert!(
        !game.has_pending_choice(),
        "declining 「手札を1枚控え室に置いてもよい」 resolves the whole ability; got:\n{}",
        game.pending_choice_summary()
    );
    assert_eq!(heart01(&game, mira), 0, "no cost paid → no heart on the group member");
    assert_eq!(heart01(&game, rurino), 0, "no cost paid → no heart on 瑠璃乃 either");
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before,
        "declining the cost must not write to the waitroom"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declining the cost keeps the hand intact"
    );
}

/// 394 does NOT print 「このメンバー以外」, so 瑠璃乃 must be allowed to target
/// herself — this is the half of the pair that 446's `exclude_self` would break.
#[test]
fn rurino_live_start_may_target_herself_because_this_member_other_is_not_printed() {
    // Only 瑠璃乃 is 『みらくらぱーく！』 on this stage, so she is the sole candidate
    // and the engine resolves the single-candidate pick without asking.
    let mut game = walk_to_live_start([OUTSIDER, RURINO, OUTSIDER]);
    let rurino = game.state.player1.stage.stage[1];

    answer_optional_cost(&mut game, true);
    answer_single_candidate_pick(&mut game);

    assert_eq!(
        heart01(&game, rurino),
        1,
        "自分のステージにいる『みらくらぱーく！』のメンバー1人 — with no 「このメンバー以外」 \
         clause, the source member is a legal target and must gain the heart herself"
    );
}

/// 446, paying the cost: choose heart04, and the 『虹ヶ咲』 member OTHER than かすみ
/// gains exactly +1 heart04.
#[test]
fn kasumi_live_start_paid_discard_grants_the_chosen_heart_to_another_niji_member() {
    // NIJI (left) is the only 『虹ヶ咲』 member besides かすみ (centre); OUTSIDER is μ's.
    let mut game = walk_to_live_start([NIJI, KASUMI, OUTSIDER]);
    let niji = game.state.player1.stage.stage[0];
    let kasumi = game.state.player1.stage.stage[1];

    answer_optional_cost(&mut game, true);

    // 好きなハートの色を1つ指定する — SelectHeartColor is heart01..heart06, 0-indexed.
    game.assert_choice_kind(&["SelectHeartColor"]);
    game.select_option(3); // -> heart04

    answer_single_candidate_pick(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(niji, HeartColor::Heart04),
        1,
        "そのハートを1つ得る — the chosen colour (heart04) lands on the other 虹ヶ咲 member"
    );
    assert_eq!(
        heart01(&game, niji),
        0,
        "only the CHOSEN colour is granted — the selection must not be ignored"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kasumi, HeartColor::Heart04),
        0,
        "このメンバー以外 — かすみ must not grant the heart to herself"
    );
}

/// 446, declining: no colour prompt, no heart, no waitroom write.
#[test]
fn kasumi_live_start_declined_cost_grants_no_heart() {
    let mut game = walk_to_live_start([NIJI, KASUMI, OUTSIDER]);
    let niji = game.state.player1.stage.stage[0];
    let kasumi = game.state.player1.stage.stage[1];
    let waitroom_before = game.state.player1.waitroom.cards.len();

    answer_optional_cost(&mut game, false);

    assert!(
        !game.has_pending_choice(),
        "declining resolves the whole ability, so no colour prompt follows; got:\n{}",
        game.pending_choice_summary()
    );
    let all = [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
    ];
    for c in all {
        assert_eq!(
            game.state.mods.get_heart_modifier(niji, c),
            0,
            "no cost paid → no {c:?} on the other 虹ヶ咲 member"
        );
        assert_eq!(
            game.state.mods.get_heart_modifier(kasumi, c),
            0,
            "no cost paid → no {c:?} on かすみ either"
        );
    }
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before,
        "declining the cost must not write to the waitroom"
    );
}
