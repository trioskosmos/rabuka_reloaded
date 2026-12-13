//! Sections 15–18 of `ver109_bp08_sections10_18_test.rs` (T6 split): Promise
//! two-branch choice, Honoka required-heart gates, Kosuzu live-start blades,
//! Kaho mill gate. Assertions unchanged; `FILLER` + `setup()` duplicated.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const SUGARBEAT_1: &str = "PL!HS-bp1-012-N"; // 乙宗 梢 (vanilla スリーズブーケ)
const SUGARBEAT_2: &str = "PL!HS-bp1-016-N"; // 白生日和 (vanilla スリーズブーケ)
const SUGARBEAT_3: &str = "PL!HS-bp5-009-N"; // 日野下花帆 (vanilla スリーズブーケ)

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 15. PL!N-bp8-027-L — ライブ成功時: choose one of two branches
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ成功時 以下から1つを選ぶ。
//   ・自分の控え室にある『虹ヶ咲』のカード1枚をデッキの一番上に置く。
//   ・自分のエネルギーデッキから、エネルギーカード1枚を自分のステージにいる
//     『虹ヶ咲』のメンバーの下に置く。」
//
// `action: choice` with two sub-effects. The branch that runs is chosen by the
// `ConditionalChoice::Effects` index the player answers with, so both legs have
// to be pinned separately — a single "something happened" assertion would pass
// even if the wrong option executed.

const PROMISE_LIVE: &str = "PL!N-bp8-027-L";
const NIJI_MEMBER: &str = "PL!N-bp1-013-N"; // 上原歩夢, vanilla 虹ヶ咲, cost 4
const NIJI_BURIED: &str = "PL!N-bp1-016-N"; // 朝香果林, 虹ヶ咲 — the discard target

/// The live card in the live zone, one 『虹ヶ咲』 member on stage, one
/// 『虹ヶ咲』 card in the discard, and three cards in the energy deck.
fn promise_board() -> (TestGame, i16, i16, i16) {
    let mut game = setup();
    let live = game.id(PROMISE_LIVE);
    game.state.player1.live_card_zone.cards.push(live);

    let member = game.id(NIJI_MEMBER);
    game.assert_card_in_group(member, "虹ヶ咲", "option-2 host");
    game.add_to_stage(MemberArea::Center, member);

    let buried = game.id(NIJI_BURIED);
    game.assert_card_in_group(buried, "虹ヶ咲", "option-1 target");
    game.add_to_discard(buried);

    for _ in 0..3 {
        let e = game.id("LL-E-001-SD");
        game.state.player1.energy_deck.cards.push(e);
    }
    (game, live, member, buried)
}

#[test]
fn live_success_offers_the_two_printed_branches() {
    let (mut game, live, _, _) = promise_board();
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert!(
        game.has_pending_choice(),
        "「以下から1つを選ぶ」 must present a prompt"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the two-way fork is presented as a target-style choice"
    );
    // 「以下から1つを選ぶ」 — exactly the two printed branches. `execute_choice`
    // joins the option texts into the prompt description, so both branch texts
    // being present is the pin that the fork is the printed one (and only it).
    let json = game
        .state
        .get_pending_choice_json()
        .expect("the choice must be serialisable");
    let title = json["title"].as_str().unwrap_or_default();
    assert!(
        title.contains("デッキの一番上"),
        "branch 1 (deck top) must be offered; prompt was {title:?}"
    );
    assert!(
        title.contains("メンバーの下"),
        "branch 2 (energy under a member) must be offered; prompt was {title:?}"
    );
    game.select_option(0);
}

#[test]
fn option_one_returns_a_nijigasaki_card_to_the_top_of_the_deck() {
    let (mut game, live, _, buried) = promise_board();
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(0);

    assert!(
        !game.state.player1.waitroom.cards.contains(&buried),
        "「控え室にある『虹ヶ咲』のカード1枚をデッキの一番上に置く」 — it left the discard"
    );
    // 「デッキの一番上」 — verified by DRAWING, not by a raw index, so the
    // assertion holds for whatever the zone's internal ordering is.
    assert_eq!(
        game.state.player1.draw_card(),
        Some(buried),
        "the returned card is the very next card drawn"
    );
    // Option 2 must not have run: no energy left the energy deck.
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        3,
        "branch 1 must not touch the energy deck"
    );
}

#[test]
fn option_two_places_an_energy_card_under_the_nijigasaki_member() {
    let (mut game, live, member, buried) = promise_board();
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(1);

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        2,
        "「エネルギーデッキから、エネルギーカード1枚を」 — exactly one left the deck"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[MemberArea::Center.to_index()].len(),
        1,
        "the energy sits UNDER the 『虹ヶ咲』 member, not in the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        0,
        "nothing was placed into the energy zone"
    );
    // Branch 1 must not have run.
    assert!(
        game.state.player1.waitroom.cards.contains(&buried),
        "branch 2 must not move a discard card"
    );
    let _ = member;
}

#[test]
fn option_two_does_nothing_without_a_nijigasaki_member_on_stage() {
    // The host filter is 『虹ヶ咲』, so an own stage with no 虹ヶ咲 member is the
    // printed boundary: the energy must stay in the energy deck.
    let mut game = setup();
    let live = game.id(PROMISE_LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let outsider = game.id(FILLER);
    game.add_to_stage(MemberArea::Center, outsider);
    for _ in 0..3 {
        let e = game.id("LL-E-001-SD");
        game.state.player1.energy_deck.cards.push(e);
    }

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(1);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        3,
        "with no 『虹ヶ咲』 member the branch has no legal host and must place nothing"
    );
}

// ---------------------------------------------------------------------------
// 16. PL!-bp8-001-P — 常時 required-heart reduction bounded by PRINTED score
// ---------------------------------------------------------------------------
//
// Printed: 「常時 自分の成功ライブカード置き場にあるカードのスコアの合計が6以上で
// あるかぎり、自分のライブカード置き場にあるすべての元々のスコアが4以下の
// 『μ's』のライブカードの必要ハートをheart0減らす。」
//
// Two independent gates: the success-zone SCORE TOTAL (≥6) and each target's
// ORIGINAL score (≤4). The second one is the one that used to be dropped — the
// parser emitted `original_operator` without `original_count`, and the engine's
// `OriginalScoreFilter` treats "no threshold" as "accept every card".

const HONOKA_BP8: &str = "PL!-bp8-001-P";
const MU_LIVE_LOW: &str = "PL!-bp3-020-L"; // Snow halation, printed score 2
const MU_LIVE_HIGH: &str = "PL!-bp3-022-L"; // ユメノトビラ, printed score 5

/// `success_lives` Snow halations (2 points each) in the success zone, plus the
/// given lives in the live-card zone.
fn honoka_hearts_board(success_lives: usize, live_zone: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let honoka = game.id(HONOKA_BP8);
    game.add_to_stage(MemberArea::Center, honoka);
    for _ in 0..success_lives {
        let l = game.id(MU_LIVE_LOW);
        game.state.player1.success_live_card_zone.cards.push(l);
    }
    // `game.id()` mints a FRESH instance per call, so the live-zone ids have to
    // be captured here — `id_ref` returns the NEXT unconsumed id, not this one.
    let mut live_ids = Vec::new();
    for no in live_zone {
        let l = game.id(no);
        game.state.player1.live_card_zone.cards.push(l);
        live_ids.push(l);
    }
    game.state.recalculate_constants();
    (game, live_ids)
}

#[test]
fn only_lives_whose_printed_score_is_four_or_less_lose_a_heart() {
    // 3 × Snow halation = 6 points, exactly the printed 「6以上」 boundary.
    let (game, ids) = honoka_hearts_board(3, &[MU_LIVE_LOW, MU_LIVE_HIGH]);
    let (low, high) = (ids[0], ids[1]);

    assert_eq!(
        game.state.mods.get_need_heart_modifier(low, HeartColor::Heart00),
        -1,
        "printed score 2 ≤ 4 → heart0 −1"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(high, HeartColor::Heart00),
        0,
        "「元々のスコアが4以下」 — ユメノトビラ prints score 5, so it is NOT a target"
    );
}

#[test]
fn below_six_points_in_the_success_zone_nothing_is_reduced() {
    // 2 × Snow halation = 4 points, below 「合計が6以上」.
    let (game, ids) = honoka_hearts_board(2, &[MU_LIVE_LOW]);
    let low = ids[0];
    assert_eq!(
        game.state.mods.get_need_heart_modifier(low, HeartColor::Heart00),
        0,
        "「合計が6以上であるかぎり」 — 4 points does not open the gate"
    );
}

#[test]
fn exactly_six_points_is_enough() {
    // The boundary is inclusive: 6 satisfies 「6以上」.
    let (game, ids) = honoka_hearts_board(3, &[MU_LIVE_LOW]);
    let low = ids[0];
    assert_eq!(
        game.state.mods.get_need_heart_modifier(low, HeartColor::Heart00),
        -1,
        "「6以上」 includes exactly 6"
    );
}

// ---------------------------------------------------------------------------
// 17. PL!HS-bp8-013-N — ライブ開始時: 3 blades while a 『DOLLCHESTRA』 live is set
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ開始時 自分のライブカード置き場に『DOLLCHESTRA』のカードが
// ある場合、ライブ終了時まで、ブレード×3を得る。」

const KOSUZU_BP8: &str = "PL!HS-bp8-013-N";
const DOLLCHESTRA_LIVE: &str = "PL!HS-bp1-022-L"; // AWOKE, 『DOLLCHESTRA』
const OTHER_LIVE: &str = "PL!-bp3-020-L"; // Snow halation, μ's — not DOLLCHESTRA

fn kosuzu_blades(live_in_zone: Option<&str>) -> i16 {
    let mut game = setup();
    let kosuzu = game.id(KOSUZU_BP8);
    game.assert_card_in_group(kosuzu, "DOLLCHESTRA", "the member itself");
    game.add_to_stage(MemberArea::Center, kosuzu);
    if let Some(no) = live_in_zone {
        let live = game.id(no);
        game.state.player1.live_card_zone.cards.push(live);
    }
    fire_live_start(&mut game, kosuzu);
    game.state.mods.get_blade_modifier(kosuzu)
}

#[test]
fn a_dollchestra_live_in_the_live_zone_grants_three_blades() {
    assert_eq!(
        kosuzu_blades(Some(DOLLCHESTRA_LIVE)),
        3,
        "「ブレード×3を得る」"
    );
}

#[test]
fn a_live_of_another_group_grants_no_blade() {
    assert_eq!(
        kosuzu_blades(Some(OTHER_LIVE)),
        0,
        "「『DOLLCHESTRA』のカードがある場合」 — a μ's live does not satisfy it"
    );
}

#[test]
fn an_empty_live_zone_grants_no_blade() {
    assert_eq!(
        kosuzu_blades(None),
        0,
        "the condition is a live-zone membership check, not a stage one"
    );
}

// ---------------------------------------------------------------------------
// 18. PL!HS-bp8-001-P — 登場: mill 3, and if ALL THREE are 『スリーズブーケ』,
//     activate 2 energy
// ---------------------------------------------------------------------------
//
// Printed: 「登場 自分のデッキの上からカードを3枚控え室に置く。それらがすべて
// 『スリーズブーケ』の場合、エネルギーを2枚アクティブにする。」
//
// The gate is 「すべて」 (ALL three), evaluated over `preceding_moved` — the
// cards this very effect milled, not the whole discard. Two-of-three must fail.

const KAHO_BP8: &str = "PL!HS-bp8-001-P";

/// Stage 花帆 with a controlled deck top of three and three WAITED energy.
fn kaho_mill_board(top_three: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let kaho = game.id(KAHO_BP8);
    game.add_to_stage(MemberArea::Center, kaho);
    // 3 waited energy cards (plain `push` appends past the active prefix).
    for _ in 0..3 {
        let e = game.id("LL-E-001-SD");
        game.state.player1.energy_zone.cards.push(e);
    }
    // Deck: fillers first, then the three scripted cards inserted at the TOP
    // (index 0 is the top — see MainDeck::cards).
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    for no in top_three.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, kaho)
}

#[test]
fn three_song_for_sugar_members_activate_two_energy() {
    let (mut game, kaho) = kaho_mill_board(&[SUGARBEAT_1, SUGARBEAT_2, SUGARBEAT_3]);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: all three energy cards are waited"
    );

    fire_trigger(&mut game, kaho, AbilityTrigger::Debut, "登場");

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「エネルギーを2枚アクティブにする」"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        3,
        "「デッキの上からカードを3枚控え室に置く」 — exactly three were milled"
    );
}

#[test]
fn two_song_for_sugar_and_one_other_card_activate_nothing() {
    // 「それらがすべて」 — two of three is not all three.
    let (mut game, kaho) = kaho_mill_board(&[SUGARBEAT_1, SUGARBEAT_2, FILLER]);

    fire_trigger(&mut game, kaho, AbilityTrigger::Debut, "登場");

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "a non-『スリーズブーケ』 card among the three closes the gate"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        3,
        "the mill still happens; only the activation is gated"
    );
}
