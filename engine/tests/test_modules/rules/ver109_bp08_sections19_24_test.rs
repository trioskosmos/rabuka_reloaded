//! Sections 19–24 of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs`
//! (T6): Sayaka cost-scaled blades + live-start legs, Seras debut tutor,
//! Eutopia most-hearts grant, Circle of Love surplus scoring, Aiishii
//! wait-cost lock + cost-boost gate. Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 19. PL!HS-bp8-002-P 村野さやか — 常時: one blade per 5 of THIS MEMBER's cost
// ---------------------------------------------------------------------------
//
// Printed: 「常時 このメンバーのコスト５につき、{{icon_blade.png|ブレード}}を得る。」
//
// The unit is the HOST's cost, NOT a tally of members on the stage. Before the
// fix the parser wrote `per_unit_type: "member"`, so the constant pass counted
// the OTHER stage members and divided by five — a board with five extra
// members granted one blade regardless of さやか's cost. Base cost is 11.

const SAYAKA_BP8: &str = "PL!HS-bp8-002-P"; // cost 11

/// Stage さやか, apply `cost_delta` to her displayed cost, and return the blade
/// modifier the 常時 pass puts on HER (not on anyone else).
fn sayaka_blades(cost_delta: i16, extra_stage_members: usize) -> i16 {
    let mut game = setup();
    let sayaka = game.id(SAYAKA_BP8);
    game.add_to_stage(MemberArea::Center, sayaka);
    for _ in 0..extra_stage_members {
        let vanilla = game.id(FILLER);
        let free = game
            .state
            .player1
            .stage
            .stage
            .iter()
            .position(|&id| id == -1)
            .expect("test board needs a free stage slot");
        game.state.player1.stage.stage[free] = vanilla;
    }
    if cost_delta != 0 {
        game.state.mods.add_cost_modifier(sayaka, cost_delta);
    }
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(sayaka)
}

#[test]
fn sayaka_gains_two_blades_at_her_printed_cost_11() {
    assert_eq!(
        sayaka_blades(0, 0),
        2,
        "cost 11 / 5 = 2 blades (floor, not round)"
    );
}

#[test]
fn sayaka_gains_three_blades_when_her_cost_reaches_16() {
    // Her own ライブ開始時 ability grants +5 until live end. Here the delta is
    // applied directly so the pin measures only the 常時 per-unit resolver.
    assert_eq!(sayaka_blades(5, 0), 3, "cost 16 / 5 = 3 blades");
}

#[test]
fn sayaka_gains_no_blade_below_cost_5() {
    assert_eq!(sayaka_blades(-7, 0), 0, "cost 4 / 5 = 0 blades");
}

#[test]
fn sayaka_blade_count_does_not_depend_on_how_many_members_are_staged() {
    // The regression this whole section exists for: with `per_unit_type:
    // "member"` the blade count tracked the number of OTHER stage members
    // instead of her cost. A stage has three areas, so two vanilla members
    // fill the remaining two.
    assert_eq!(sayaka_blades(0, 0), 2);
    assert_eq!(sayaka_blades(0, 2), 2, "a full stage changes nothing");
    assert_eq!(
        sayaka_blades(5, 2),
        3,
        "at cost 16, still exactly three blades with a full stage"
    );
}

// ---------------------------------------------------------------------------
// 19b. bp8-002 ab#1 (ライブ開始時 +5 cost) and bp8-007 ab#1 (look-5 heart06
//      live tutor) — restored after fixing the signed cost-modifier bug in
//      comparison.rs and the look_and_select discard_remaining stranding bug.
// ---------------------------------------------------------------------------

/// Pay the optional 「手札を1枚」 cost, stay BELOW the printed 20 threshold,
/// and pin that the +5 modifier lands but the activate + draw gate stays shut.
///
/// さやか's printed cost is 11, so the ability's own +5 takes her to 16 — four
/// short of the 「コストが20以上」 gate. The draw assertion is the discriminator:
/// a parser that treated the two sequential legs as one unconditionally would
/// draw here, and a test that only checked the cost modifier could not tell.
#[test]
fn sayaka_live_start_pays_five_cost_but_draws_nothing_below_twenty() {
    let mut game = setup();
    let sayaka = game.id(SAYAKA_BP8);
    game.assert_card_identity(sayaka, SAYAKA_BP8);
    game.add_to_stage(MemberArea::Center, sayaka);
    game.state.player1.hand.cards.push(game.id(FILLER));
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, sayaka);
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]); // pay: 「手札を1枚控え室に置いてもよい」

    assert_eq!(
        game.state.mods.get_cost_modifier(sayaka),
        5,
        "the printed +5 until live end, from the live-start ability itself"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "11 + 5 = 16 < 20, so 「このメンバーをアクティブにし、カードを1枚引く」 is gated off"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "only the cost card left the hand — nothing was retrieved"
    );
}

/// The same ability at exactly cost 20 (11 printed + 4 from another source +
/// 5 from this ability): the trailing leg must activate her and draw one.
#[test]
fn sayaka_live_start_activates_and_draws_at_exactly_twenty() {
    let mut game = setup();
    let sayaka = game.id(SAYAKA_BP8);
    game.add_to_stage(MemberArea::Center, sayaka);
    game.state.mods.add_cost_modifier(sayaka, 4); // 11 + 4 = 15, +5 => 20
    game.state.mods.orientation_modifiers.insert(
        sayaka,
        rabuka_engine::core::game_modifiers::CardOrientation::Wait,
    );
    game.state.player1.hand.cards.push(game.id(FILLER));
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, sayaka);
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);

    assert_eq!(
        game.state.mods.get_cost_modifier(sayaka),
        9,
        "the external +4 plus the ability's own +5"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "at cost 20 exactly, the printed 「カードを1枚引く」 fires"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(sayaka),
        Some("wait"),
        "and 「このメンバーをアクティブにし」 lifts a wait state"
    );
}

/// セラス bp8-007 登場: look the top five, reveal ONE live card that has
/// heart06 and take it. The arithmetic (5 leave the deck, 4 banked, 1 in hand)
/// is what proves the heart06 filter was applied rather than a generic
/// 「look 5, take 1」 stub.
#[test]
fn seras_debut_looks_five_and_tutors_a_heart06_live_card() {
    let mut game = setup();
    let seras = game.id("PL!HS-bp8-007-P");
    let live = game.id("PL!HS-pb1-030-L"); // heart06 ×9, a Hasunosora live card
    game.assert_card_identity(seras, "PL!HS-bp8-007-P");
    assert_eq!(
        game.db.get_card(live).unwrap().card_type,
        rabuka_engine::card::CardType::Live,
        "precondition: the seeded card must be a live card"
    );

    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(live); // first card the look sees
    for _ in 0..24 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(seras);
    game.give_energy(20); // セラス is cost 13
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    game.play_to_stage(seras, MemberArea::Center);
    game.assert_select_card("looked_at", 1, true);
    game.select_indices(&[0]); // take the heart06 live card

    assert!(
        game.state.player1.hand.cards.contains(&live),
        "the heart06 live card from the looked five reaches the hand"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 5,
        "exactly five cards left the deck for the look"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 4,
        "「残りを控え室に置く」 — the four untaken looked cards are banked"
    );
}

// ---------------------------------------------------------------------------
// 20. PL!N-bp8-031-L Eutopia — ライブ成功時: the strictly-most-hearts member
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ成功時 自分と相手のステージの中で、ほかのすべてのメンバー
// より多くのハートを持つメンバーは、ライブ終了時まで、「常時 ライブの合計
// スコアを＋１する。」を得る。」
//
// The parser kept `all: true` (「…メンバーは」) but dropped the superlative
// 「ほかのすべてのメンバーより多くのハートを持つ」. The engine then bound the
// gain to the activating LIVE card. Now `picker: "most_hearts"` selects over
// BOTH stages with a STRICT comparison — a tie grants the ability to nobody.

const EUTOPIA_BP8: &str = "PL!N-bp8-031-L";
const HEART6_A: &str = "PL!SP-bp1-022-N"; // 鬼塚冬毬 — 6 hearts, vanilla
const HEART6_B: &str = "PL!S-bp2-017-N"; // 6 hearts, vanilla
const HEART5: &str = "PL!SP-sd2-019-SD2"; // 若菜四季 — 5 hearts, vanilla
// FILLER (高坂 穂乃果) is a vanilla 2-heart member.

/// Put Eutopia in the live-card zone and script both stages. Returns the ids
/// in the same order as the inputs, plus the live card id.
fn eutopia_board(own: &[&str], opp: &[&str]) -> (TestGame, Vec<i16>, Vec<i16>, i16) {
    let mut game = setup();
    let live = game.id(EUTOPIA_BP8);
    game.state.player1.live_card_zone.cards.push(live);
    let mut own_ids = Vec::new();
    for (slot, no) in own.iter().enumerate() {
        let id = game.id(no);
        game.state.player1.stage.stage[slot] = id;
        own_ids.push(id);
    }
    let mut opp_ids = Vec::new();
    for (slot, no) in opp.iter().enumerate() {
        let id = game.id(no);
        game.state.player2.stage.stage[slot] = id;
        opp_ids.push(id);
    }
    game.state.recalculate_constants();
    (game, own_ids, opp_ids, live)
}

fn eutopia_fire(own: &[&str], opp: &[&str]) -> (TestGame, Vec<i16>, Vec<i16>, i16) {
    let (mut game, own_ids, opp_ids, live) = eutopia_board(own, opp);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (game, own_ids, opp_ids, live)
}

#[test]
fn eutopia_grants_only_the_unique_most_hearts_member_on_both_stages() {
    let (game, own, opp, live) =
        eutopia_fire(&[HEART6_A, FILLER], &[HEART5, FILLER]);

    let gained = &game.state.gained_abilities;
    assert_eq!(
        gained.len(),
        1,
        "exactly one member qualifies; got {gained:?}"
    );
    assert!(
        gained.contains_key(&own[0]),
        "the 6-heart own member must gain 「常時 ライブの合計スコアを＋１する」"
    );
    for id in own.iter().skip(1).chain(opp.iter()) {
        assert!(!gained.contains_key(id), "a lower-heart member must not gain it");
    }
    assert!(
        !gained.contains_key(&live),
        "the live card itself is not a stage member and must not gain it"
    );
}

#[test]
fn eutopia_can_grant_to_an_opponent_member() {
    // 「自分と相手のステージの中で」 — the search space is both stages.
    let (game, own, opp, _) = eutopia_fire(&[FILLER], &[HEART6_A, HEART5]);
    assert_eq!(game.state.gained_abilities.len(), 1);
    assert!(game.state.gained_abilities.contains_key(&opp[0]));
    assert!(!game.state.gained_abilities.contains_key(&own[0]));
}

#[test]
fn eutopia_grants_nothing_when_two_members_tie_for_most_hearts() {
    // 「より多く」 is strict: with two 6-heart members neither is greater than
    // ALL others, so nobody gains the ability.
    let (game, own, opp, _) =
        eutopia_fire(&[HEART6_A, FILLER], &[HEART6_B, HEART5]);
    assert!(
        game.state.gained_abilities.is_empty(),
        "a tie must grant nothing; got {:?}",
        game.state.gained_abilities
    );
    let _ = (own, opp);
}

#[test]
fn eutopia_gained_constant_really_adds_one_to_the_live_total_score() {
    let (mut game, own, _, live) = eutopia_board(&[HEART6_A, FILLER], &[HEART5]);
    // The board itself can carry unrelated constant score bonuses; pin the
    // DELTA contributed by the freshly gained 常時, not an absolute zero.
    let before = game.state.mods.p1_constant_total_score_bonus;
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        before + 1,
        "the gained 「常時 ライブの合計スコアを＋１する」 must add exactly one"
    );

    // The grant is live-scoped: revoking the registration must remove the +1.
    assert!(
        game.state.gained_abilities.contains_key(&own[0]),
        "precondition: the +1 sits on the unique most-hearts member"
    );
    game.state.clear_gained_abilities_for_card(own[0]);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        before,
        "revoked grant → the live-total score bonus is gone"
    );
}

/// The grant needs a UNIQUE most-hearts member across both stages. Two tied
/// heart06 members produce no unique winner, so no constant is granted at all.
#[test]
fn eutopia_tied_most_hearts_grants_no_constant() {
    let (mut game, _, _, live) = eutopia_board(&[HEART6_A, HEART6_A], &[HEART5]);
    let before = game.state.mods.p1_constant_total_score_bonus;
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        before,
        "a tie for most hearts has no unique winner → no score constant is gained"
    );
}

// ---------------------------------------------------------------------------
// 21. PL!N-bp8-029-L Circle of Love — ライブ成功時: surplus-heart scoring
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ成功時 自分が持つ余剰ハートの heart02 2つにつき、このカード
// のスコアを＋１する。その後、自分は余剰ハートをすべて失う。この能力では
// スコアは＋３までしか増えない。」
//
// Two independent encoding holes:
//   * 「…2つにつき」 was read as the generic 「つ」 counter, i.e. `paid_energy`.
//     A costless ライブ成功時 ability has paid 0 energy, so the card scored +0
//     on every board. Surplus hearts are not cards and not energy; their
//     per-colour breakdown lives in `performance_snapshots[].surplus_hearts`.
//   * The generic 「Nまでしか」 pass attached `max_repeats: 3` to whichever leg
//     carried the trailing sentence — the その後 surplus-LOSS leg — leaving the
//     score leg uncapped. Exactly backwards from the printed rule.
//
// The score is measured BEFORE the loss (「その後」), so a +N result with the
// surplus subsequently zeroed also pins the sequential ordering.

const CIRCLE_OF_LOVE_BP8: &str = "PL!N-bp8-029-L";

/// Build the state the real live flow produces before ライブ成功時 fires:
/// per-colour surplus in a performance snapshot plus the total counters.
/// `other_color` surplus deliberately sits on heart03 so the colour filter
/// has something to reject.
fn circle_board(heart02_surplus: u8, other_color_surplus: u8) -> (TestGame, i16) {
    use rabuka_engine::types::{Breakdown, PerformanceSnapshot};

    let mut game = setup();
    let live = game.id(CIRCLE_OF_LOVE_BP8);
    game.state.player1.live_card_zone.cards.push(live);

    let mut surplus = [0u8; 8];
    surplus[HeartColor::Heart02.index()] = heart02_surplus;
    surplus[HeartColor::Heart03.index()] = other_color_surplus;
    let total = heart02_surplus.saturating_add(other_color_surplus);
    // `execute_gain_surplus_heart` derives `last_surplus_loss_count` from
    // total_hearts minus the lives' requirements. With no lives in this
    // scripted snapshot, total_hearts IS the surplus — the same number the
    // engine writes into the counters at live resolution.
    game.state.performance_snapshots.push(PerformanceSnapshot {
        turn: 1,
        player_id: game.state.player1.id.to_string(),
        lives: Vec::new(),
        member_contributions: Vec::new(),
        yell_cards: Vec::new(),
        total_hearts: surplus,
        total_score: 0,
        success: true,
        note_icons: 0,
        yell_count: 0,
        breakdown: Breakdown {
            hearts: Vec::new(),
            blades: Vec::new(),
            allocations: Vec::new(),
            requirements: Vec::new(),
            transforms: Vec::new(),
            scores: Vec::new(),
        },
        triggered_abilities: Vec::new(),
        p0_wins: false,
        p1_wins: true,
        performance_need_heart_modifiers: Vec::new(),
        surplus_hearts: surplus,
        revealed_ids: Vec::new(),
        base_score_total: 0,
        card_bonus_total: 0,
    });
    game.state.live_surplus_ready_this_turn = true;
    game.state.self_live_surplus_count = total;
    (game, live)
}

/// Fire the printed ability and return the DELTA on the live card's own score.
fn circle_score_delta(heart02_surplus: u8, other_color_surplus: u8) -> (TestGame, i16, i16) {
    let (mut game, live) = circle_board(heart02_surplus, other_color_surplus);
    let before = game.state.mods.get_score_modifier(live);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        !game.has_pending_choice(),
        "Circle of Love has no choice to answer: {:?}",
        game.get_pending_choice()
    );
    let delta = game.state.mods.get_score_modifier(live) - before;
    (game, live, delta)
}

#[test]
fn circle_of_love_scores_one_per_two_heart02_surplus_hearts() {
    assert_eq!(circle_score_delta(2, 0).2, 1, "2 heart02 surplus → +1");
    assert_eq!(circle_score_delta(4, 0).2, 2, "4 heart02 surplus → +2");
    assert_eq!(circle_score_delta(5, 0).2, 2, "5 / 2 floors to +2");
}

/// Generated-but-legal decks can hold a live whose printed requirement is
/// larger than the hearts actually present in the performance snapshot. The
/// "lose ALL surplus hearts" leg used to subtract two `u8` sums and panicked in
/// debug builds. It must clamp to zero surplus lost, not crash the game.
#[test]
fn circle_of_love_surplus_loss_clamps_when_requirement_exceeds_supply() {
    use rabuka_engine::core::types::LiveCardResult;

    let (mut game, live) = circle_board(0, 0);
    let mut required = [0u8; 8];
    required[HeartColor::Heart02.index()] = 3; // 3 required, 0 supplied
    game.state.performance_snapshots[0].lives.push(LiveCardResult {
        passed: false,
        score: 0,
        base_score: 0,
        spare: [0; 8],
        required,
        filled: [0; 8],
        adjustments: Vec::new(),
        card_id: live,
        card_no: CIRCLE_OF_LOVE_BP8.into(),
    });
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert_eq!(
        game.state.mods.last_surplus_loss_count, 0,
        "a shortfall must clamp to zero surplus lost, not underflow"
    );
}

#[test]
fn circle_of_love_counts_only_heart02_surplus() {
    // 「余剰ハートの heart02 2つにつき」 — surplus of other colours is still
    // surplus, but it is not what this card counts.
    assert_eq!(
        circle_score_delta(0, 8).2,
        0,
        "eight heart03 surplus hearts must not score anything"
    );
    assert_eq!(
        circle_score_delta(2, 8).2,
        1,
        "heart03 surplus must not join the heart02 pairs"
    );
}

#[test]
fn circle_of_love_scores_nothing_without_surplus() {
    assert_eq!(circle_score_delta(0, 0).2, 0, "no surplus → +0");
    assert_eq!(circle_score_delta(1, 0).2, 0, "a single heart02 → +0");
}

#[test]
fn circle_of_love_score_increase_is_capped_at_plus_three() {
    // 16 heart02 surplus would be +8; 「この能力ではスコアは＋３までしか
    // 増えない」 caps it. Before the fix this was uncapped (0, because the
    // counter read paid energy) while `max_repeats` sat on the loss leg.
    assert_eq!(circle_score_delta(6, 0).2, 3, "6 hearts → +3 (cap reached)");
    assert_eq!(circle_score_delta(16, 0).2, 3, "16 hearts → still +3");
}

/// Q334 — a heart gained DURING the ライブ勝敗判定フェイズ is not part of the
/// performance snapshot, so it cannot become surplus and cannot score here.
#[test]
fn q334_hearts_gained_during_victory_determination_are_not_surplus() {
    let (mut game, live) = circle_board(0, 0);
    game.state.current_phase = rabuka_engine::core::types::Phase::LiveVictoryDetermination;
    let member = game.id("PL!-bp6-001-P");
    game.state.player1.stage.stage[0] = member;
    game.state.mods.add_heart_modifier(member, HeartColor::Heart02, 4);
    assert_eq!(
        game.state.mods.get_heart_modifier(member, HeartColor::Heart02),
        4,
        "precondition: four heart02 really arrived in the judgment phase"
    );

    let before = game.state.mods.get_score_modifier(live);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert_eq!(
        game.state.mods.get_score_modifier(live) - before,
        0,
        "Q334: the snapshot was taken before those hearts existed → no surplus → no score"
    );
    assert_eq!(
        game.state.performance_snapshots[0].surplus_hearts[HeartColor::Heart02.index()],
        0,
        "the snapshot must not be retroactively updated"
    );
}

#[test]
fn circle_of_love_scores_before_losing_all_surplus_hearts() {
    let (game, _, delta) = circle_score_delta(4, 2);
    assert_eq!(delta, 2, "the score used the PRE-loss heart02 count");
    assert_eq!(
        game.state.self_live_surplus_count, 0,
        "「その後、自分は余剰ハートをすべて失う」 must zero own surplus"
    );
    assert_eq!(
        game.state.mods.last_surplus_loss_count, 6,
        "the engine must record all 6 surplus hearts as lost"
    );
    assert_eq!(
        game.state.opponent_live_surplus_count, 0,
        "the opponent's surplus is untouched by this ability"
    );
}

// Section 22 (PL!-bp8-007-P 東條 希) moved to `bp08_sections/nozomi_test.rs`.

// Section 23 (PL!-bp8-009-P 矢澤にこ) moved to `bp08_sections/nico_test.rs`.

// ---------------------------------------------------------------------------
// 24. PL!HS-bp8-020-L アイシイ — an optional wait cost that locks its victims,
//     and a cost boost that must land BEFORE the 30-cost gate
// ---------------------------------------------------------------------------
//
// Printed (ab#0):
//   ライブ開始時 メンバー2人をウェイトにしてもよい：このカードの必要ハートを
//   heart00 ×3 減らす。これによりウェイトにしたメンバーは、次のターンの
//   アクティブフェイズにアクティブしない。
//
// Printed (ab#1):
//   ライブ開始時 ライブ終了時まで、『DOLLCHESTRA』のメンバー1人のコストを＋５
//   する。その後、自分のステージにいる『蓮ノ空』のメンバーのコストが合計30
//   以上の場合、このカードのスコアを＋１する。
//
// Three encoding bugs were fixed for this card:
//   * 「これによりウェイトにしたメンバーは」 became a SECOND `change_state`
//     (waiting a third member) instead of a restriction on the members the cost
//     already waited;
//   * 「メンバー1人」 on the cost boost had no `target`, so the implicit
//     single-member pick was never inserted and +5 hit every DOLLCHESTRA member;
//   * the wait cost's exact count was treated as a ceiling, so one member could
//     pay 「2人」.

const AIISHI: &str = "PL!HS-bp8-020-L";
/// Vanilla 蓮ノ空 members — no printed ability can perturb the totals.
const HS_DOLL_9: &str = "PL!HS-bp1-017-N"; // 徒町小鈴, DOLLCHESTRA, cost 9
const HS_DOLL_4: &str = "PL!HS-bp1-013-N"; // 夕霧綴理, DOLLCHESTRA, cost 4
const HS_SLICE_9: &str = "PL!HS-bp1-016-N"; // 百生吟子, スリーズブーケ, cost 9
const HS_EDEL_15: &str = "PL!HS-pb1-023-N"; // セラス, Edel Note, cost 15
/// A cost-13 member OUTSIDE 蓮ノ空 (5yncri5e!, Superstar series).
const OUTSIDE_13: &str = "PL!SP-bp1-022-N";

const AREAS: [MemberArea; 3] = [
    MemberArea::LeftSide,
    MemberArea::Center,
    MemberArea::RightSide,
];

/// アイシイ in the live-card zone with the given members on stage.
fn aiishi_board(members: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(AIISHI);
    game.state.player1.live_card_zone.cards.push(live);
    let mut ids = Vec::new();
    for (i, no) in members.iter().enumerate() {
        let id = game.id(no);
        game.add_to_stage(AREAS[i], id);
        ids.push(id);
    }
    (game, live, ids)
}

/// Answer the 「メンバー2人をウェイトにしてもよい」 offer.
///
/// The prompt is COST-shaped, so it arrives as a SelectTarget over
/// `pay_optional_cost:skip_optional_cost`; `indices` empty means decline.
fn aiishi_answer_wait_cost(game: &mut TestGame, indices: &[usize]) {
    match game.get_pending_choice() {
        rabuka_engine::ability::types::Choice::SelectTarget { target, .. } => assert_eq!(
            target, "pay_optional_cost:skip_optional_cost",
            "「してもよい」 must be offered as a pay/skip gate"
        ),
        other => panic!("expected the pay/skip gate, got {other:?}"),
    }
    game.select_option(if indices.is_empty() { 0 } else { 1 });
    game.drain_auto_ability_choices();
    if !indices.is_empty() {
        assert_eq!(
            game.pending_choice_type().as_deref(),
            Some("SelectCard"),
            "after paying, the two members to wait must be chosen"
        );
        game.select_indices(indices);
        game.drain_auto_ability_choices();
    }
}

#[test]
fn aiishi_paying_the_wait_cost_reduces_required_hearts_and_locks_the_waited_members() {
    let (mut game, live, members) = aiishi_board(&[HS_DOLL_9, HS_SLICE_9, HS_EDEL_15]);
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 0);
    aiishi_answer_wait_cost(&mut game, &[0, 1]);

    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        -3,
        "「このカードの必要ハートをheart00×3減らす」"
    );
    for (i, &id) in members.iter().enumerate() {
        let waited = i < 2;
        assert_eq!(
            game.state.mods.get_orientation_modifier(id),
            if waited { Some("wait") } else { None },
            "member {i}: exactly the two chosen members are waited"
        );
        assert_eq!(
            game.state.mods.is_delayed_cannot_active(id),
            waited,
            "member {i}: 「これによりウェイトにしたメンバーは…アクティブしない」 \
             keys on the members the COST waited"
        );
    }
}

#[test]
fn aiishi_declining_the_wait_cost_changes_nothing() {
    let (mut game, live, members) = aiishi_board(&[HS_DOLL_9, HS_SLICE_9, HS_EDEL_15]);
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 0);
    aiishi_answer_wait_cost(&mut game, &[]);

    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        0,
        "no payment, no reduction"
    );
    for (i, &id) in members.iter().enumerate() {
        assert_eq!(
            game.state.mods.get_orientation_modifier(id),
            None,
            "member {i} must stay active"
        );
        assert!(
            !game.state.mods.is_delayed_cannot_active(id),
            "member {i} must not be locked"
        );
    }
}

#[test]
fn aiishi_the_wait_cost_needs_two_members() {
    // 「メンバー2人」 is EXACT: one active member cannot pay it, so the offer is
    // never made and the effect does not run.
    let (mut game, live, only) = aiishi_board(&[HS_DOLL_9]);
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 0);

    assert!(
        !game.has_pending_choice(),
        "an unpayable exact cost must not be offered, got {:?}",
        game.get_pending_choice()
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        0,
        "the reduction must not happen without paying"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(only[0]),
        None,
        "the lone member stays active"
    );
    assert!(!game.state.mods.is_delayed_cannot_active(only[0]));
}

/// Fire ab#1 and answer the 『DOLLCHESTRA』 member pick, returning the live card.
///
/// Every caller stages TWO 『DOLLCHESTRA』 members, so the pick is always
/// offered and the chain is asserted rather than probed.
fn aiishi_cost_boost(members: &[&str], pick: usize) -> (TestGame, i16, Vec<i16>) {
    let (mut game, live, ids) = aiishi_board(members);
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 1);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「『DOLLCHESTRA』のメンバー1人」 must be chosen"
    );
    game.select_indices(&[pick]);
    game.drain_auto_ability_choices();
    (game, live, ids)
}

#[test]
fn aiishi_the_cost_boost_is_evaluated_before_the_thirty_cost_gate() {
    // 9 + 9 + 9 = 27. The +5 must be included in the 蓮ノ空 total, which then
    // reads 32 ≥ 30. Reading the total first would leave the score at +0.
    let (game, live, members) = aiishi_cost_boost(&[HS_DOLL_9, HS_DOLL_9, HS_SLICE_9], 0);

    assert_eq!(
        game.state.mods.get_cost_modifier(members[0]),
        5,
        "the chosen 『DOLLCHESTRA』 member gets exactly +5"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(members[1]),
        0,
        "the other 『DOLLCHESTRA』 member must NOT be boosted — 「1人」"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "27 + 5 = 32 ≥ 30 → 「このカードのスコアを＋１する」"
    );
}

#[test]
fn aiishi_the_thirty_cost_gate_stays_closed_below_the_threshold() {
    // 9 + 9 + 4 = 22, +5 = 27 < 30.
    let (game, live, _) = aiishi_cost_boost(&[HS_DOLL_9, HS_DOLL_4, HS_SLICE_9], 0);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "27 is below the printed 30, so no score"
    );
}

#[test]
fn aiishi_non_rennosora_members_do_not_count_toward_the_total() {
    // 9 + 4 (蓮ノ空) + 13 (5yncri5e!) = 13 once the outsider is excluded, and
    // 18 after the +5. Counting the outsider would read 26 + 5 = 31 and
    // wrongly award the point.
    let (game, live, _) = aiishi_cost_boost(&[HS_DOLL_9, HS_DOLL_4, OUTSIDE_13], 0);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「『蓮ノ空』のメンバー」 — a Superstar member is not counted"
    );
}

#[test]
fn aiishi_offers_only_dollchestra_members_for_the_cost_boost() {
    // Two 『DOLLCHESTRA』 members plus a 『スリーズブーケ』 one: the pick must
    // offer two candidates, not three.
    let (mut game, live, _) = aiishi_board(&[HS_DOLL_9, HS_DOLL_4, HS_SLICE_9]);
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 1);
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "「『DOLLCHESTRA』のメンバー1人」 excludes the スリーズブーケ member"
    );
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
    assert!(!game.has_pending_choice());
}

// Section 25 (PL!N-bp8-030-L Stay) moved to `ver109_bp08_stay_test.rs`.
