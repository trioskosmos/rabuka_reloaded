//! Official card-linked gameplay FAQ rulings previously uncited in engine tests:
//!
//! - **Q69** (`LL-bp1-001-R＋`): optional 3-card discard cost naming 上原歩夢 / 澁谷かのん /
//!   日野下花帆 accepts any combination (e.g. 3× 上原歩夢).
//! - **Q90** (`LL-bp1-001-R＋` + `PL!SP-sd1-026-SD`): a live card whose name contains
//!   「澁谷かのん」 (`私のSymphony ～澁谷かのんVer.～`) is legal for that cost.
//! - **Q124** (`PL!S-bp2-005-R＋`): `heart02 / heart04 / heart05` filter checks BASE
//!   hearts only — a member printing only `b_heart05` blade heart (no base heart02/04/05)
//!   must NOT be selectable.
//! - **Q151** (`PL!S-bp3-001-R＋`): the granted `常時 ライブの合計スコアを＋１する` on the
//!   waited member disappears if that member leaves the stage before live scoring.
//! - **Q152** (`PL!S-bp3-001-R＋`): the `メンバー1人をウェイトにする` cost cannot wait an
//!   opponent's stage member (only own active members are legal).
//! - **Q154** (`PL!S-bp3-006-R＋`): when no `cost + 2` Aqours member exists in waitroom
//!   after moving the stage member to waitroom, the ability ends cleanly as a no-op.
//! - **Q191** (`PL!N-bp4-030-L` Daydream Mermaid): when the Nijigasaki success-zone
//!   upgrade lets you choose 1+ options at ライブ成功時, you cannot choose the same
//!   option twice.
//! - **Q244** (`PL!HS-pb1-003-R` 大沢瑠璃乃): discarding 0 『みらくらぱーく！』 members on
//!   登場 still draws `0 + 1 = 1` card.
//! - **Q258** (`PL!HS-bp6-014-R` 安養寺姫芽): hand-activated 起動 can be used even when
//!   neither 「藤島 慈」 nor 「大沢瑠璃乃」 is on stage — draws 1 and ends cleanly.
//! - **Q270** (`PL!N-bp7-020-N` エマ・ヴェルデ): milling 3 cards whose blade hearts are
//!   `b_all` (live) + `b_heart04` (member) + none does NOT satisfy 「メンバーカードの中に
//!   2種類以上のブレードハートの色」 (positive control with `b_heart01` + `b_heart04`
//!   members DOES grant `heart04`).
use crate::helpers::*;
use rabuka_engine::core::game_modifiers::CardOrientation;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const EASY_LIVE: &str = "PL!HS-bp1-019-SECL"; // need_heart: heart0×4, ability-free

// ---------------------------------------------------------------------------
// Q69 & Q90 — LL-bp1-001-R＋ (上原歩夢&澁谷かのん&日野下花帆)
// ---------------------------------------------------------------------------

const TRIO: &str = "LL-bp1-001-R＋";
const AYUMU: &str = "PL!N-sd1-001-SD";
const SYMPHONY_KANON: &str = "PL!SP-sd1-026-SD"; // live card: 私のSymphony ～澁谷かのんVer.～

fn run_trio_live_start_with_hand(hand_cards: &[&str]) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let trio = game.id(TRIO);
    game.assert_card_identity(trio, TRIO);
    let live = game.id(EASY_LIVE);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [trio, -1, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();
    for &cn in hand_cards {
        let id = game.new_id(cn);
        game.state.player1.hand.cards.push(id);
    }

    // Enter FirstAttackerPerformance -> fires Trio's LiveStart.
    game.pass();
    assert_eq!(game.state.current_phase, Phase::FirstAttackerPerformance);
    assert!(
        game.has_pending_choice(),
        "LL-bp1-001-R＋ LiveStart optional 3-card discard must be offered"
    );
    // If SelectAutoAbility or Confirm precedes SelectCard, accept it first.
    if matches!(
        game.pending_choice_type().as_deref(),
        Some("SelectAutoAbility") | Some("Confirm") | Some("SelectTarget")
    ) {
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "optional 3-card hand cost must offer a SelectCard prompt"
    );
    game.select_indices(&[0, 1, 2]);
    game.drain_choices_strict(&[], &[]);
    game
}

#[test]
fn q69_trio_live_start_accepts_three_copies_of_ayumu() {
    let game = run_trio_live_start_with_hand(&[AYUMU, AYUMU, AYUMU]);
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "Q69: all 3 Ayumu cards must be accepted and discarded to pay the cost"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 3,
        "Q69: paying 3× Ayumu must grant +3 live total score"
    );
}

#[test]
fn q90_trio_live_start_accepts_live_card_containing_kanon_in_name() {
    let game = run_trio_live_start_with_hand(&[AYUMU, AYUMU, SYMPHONY_KANON]);
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "Q90: 私のSymphony ～澁谷かのんVer.～ must be accepted as a 「澁谷かのん」 card"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 3,
        "Q90: paying with 私のSymphony ～澁谷かのんVer.～ must grant +3 live total score"
    );
}

// ---------------------------------------------------------------------------
// Q124 — PL!S-bp2-005-R＋ (渡辺 曜) base heart vs blade heart filter
// ---------------------------------------------------------------------------

const YOU_BP2_005: &str = "PL!S-bp2-005-R＋";
/// Base heart: {heart01: 1}; blade_heart: {b_heart05: 1} — MUST be excluded by Q124.
const BLADE_ONLY_HEART05: &str = "PL!-bp5-222-P＋";
/// Base heart: {heart02: 3} — legal pick.
const BASE_HEART02: &str = "PL!S-pb1-010-N";

#[test]
fn q124_bp2_005_look_seven_ignores_blade_hearts_and_checks_base_hearts_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.id(YOU_BP2_005);
    game.assert_card_identity(you, YOU_BP2_005);
    let cost_card = game.new_id(FILLER);
    let legal = game.new_id(BASE_HEART02);
    let blade_only = game.new_id(BLADE_ONLY_HEART05);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Seed top 7 of deck: 5 non-matching fillers + 1 blade-only-heart05 + 1 base-heart02.
    let mut top7 = vec![blade_only, legal];
    for _ in 0..5 {
        top7.push(game.new_id("PL!-bp3-016-N")); // heart03 only
    }
    for &cid in top7.iter().rev() {
        put_on_deck_top(&mut game, 0, cid);
    }

    game.give_energy(20);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(you);
    game.state.player1.hand.cards.push(cost_card);
    game.advance_to_phase(Phase::Main);

    game.play_to_stage(you, MemberArea::Center);
    // Pay optional discard-1 cost.
    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Now look-7 selection: ONLY `legal` (base heart02) should be offered, NOT `blade_only`.
    assert!(
        game.has_pending_choice(),
        "Q124: look-7 selection must be offered when 1 base-heart02 member is seen"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(1),
        "Q124: member with only b_heart05 blade heart (no base heart02/04/05) must be excluded"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert!(game.state.player1.hand.cards.contains(&legal));
    assert!(
        !game.state.player1.hand.cards.contains(&blade_only),
        "Q124: blade-heart-only member must go to waitroom, never hand"
    );
    assert!(game.state.player1.waitroom.cards.contains(&blade_only));
}

// ---------------------------------------------------------------------------
// Q151 & Q152 — PL!S-bp3-001-R＋ (高海千歌) center 起動
// ---------------------------------------------------------------------------

const CHIKA_BP3_001: &str = "PL!S-bp3-001-R＋";

#[test]
fn q151_granted_total_score_plus_one_vanishes_when_waited_member_leaves_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id(CHIKA_BP3_001);
    game.assert_card_identity(chika, CHIKA_BP3_001);
    let ally = game.new_id("PL!S-pb1-010-N");
    let replacement = game.new_id("PL!S-bp5-012-N"); // cost 2 ability-free Aqours to baton-touch ally off stage
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.state.player1.stage.stage = [ally, chika, -1]; // Chika in Center (slot 1)
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(replacement);
    game.advance_to_phase(Phase::Main);

    // Activate Chika's 起動 and wait `ally` (slot 0).
    game.activate_ability(chika);
    assert!(game.has_pending_choice());
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(ally),
        Some("wait"),
        "ally must be waited by Chika's cost"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 1,
        "Q151 precondition: while ally is on stage, its granted 常時 must contribute +1 total score"
    );

    // Baton-touch `replacement` onto LeftSide (slot 0), sending `ally` off stage to waitroom.
    game.play_to_stage_baton(replacement, MemberArea::LeftSide);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&ally),
        "Q151 setup: ally must have left the stage to waitroom"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "Q151: once the waited member leaves stage, its granted +1 total score must vanish"
    );
}

#[test]
fn q152_bp3_001_wait_cost_cannot_target_opponent_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let chika = game.id(CHIKA_BP3_001);
    let opp_member = game.new_id("PL!S-pb1-010-N");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    // Player1 has ONLY Chika (already waited) on stage; Player2 has an active member.
    game.state.player1.stage.stage = [-1, chika, -1];
    game.state.player2.stage.stage = [opp_member, -1, -1];
    game.advance_to_phase(Phase::Main);
    game.state
        .mods
        .orientation_modifiers
        .insert(chika, CardOrientation::Wait);

    // Because player1 has no active own member, Chika's cost cannot be paid using opp_member.
    let res = game.try_activate_ability(chika);
    assert!(
        res.is_err() || !game.has_pending_choice(),
        "Q152: must not offer opponent's member for own wait cost"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(opp_member),
        Some("wait"),
        "Q152: opponent's member must remain active"
    );
}

// ---------------------------------------------------------------------------
// Q154 — PL!S-bp3-006-R＋ (松浦果南) no cost+2 target in waitroom
// ---------------------------------------------------------------------------

const KANAN_BP3_006: &str = "PL!S-bp3-006-R＋";
const AQOURS_COST2: &str = "PL!S-bp5-012-N";

#[test]
fn q154_bp3_006_ends_cleanly_when_no_cost_plus_two_aqours_in_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanan = game.id(KANAN_BP3_006);
    game.assert_card_identity(kanan, KANAN_BP3_006);
    let sac = game.new_id(AQOURS_COST2);
    let hand_cost = game.new_id(FILLER);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    game.state.player1.stage.stage = [sac, kanan, -1]; // Kanan in Center
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(hand_cost);
    game.state.player1.waitroom.cards.clear(); // No cost-4 Aqours in waitroom!
    game.advance_to_phase(Phase::Main);

    game.activate_ability(kanan);
    // Pay hand discard cost if prompted, then choose `sac` if prompted.
    game.drain_choices_strict(&["SelectCard", "SelectTarget"], &[0]);

    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "Q154: sacrificed member's area must remain empty when no cost+2 Aqours exists in waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&sac),
        "Q154: sacrificed member moved to waitroom"
    );
    assert!(
        !game.has_pending_choice(),
        "Q154: ability must terminate cleanly with no stray prompt"
    );
}

// ---------------------------------------------------------------------------
// Q191 — PL!N-bp4-030-L (Daydream Mermaid) — also retires idx 879!
// ---------------------------------------------------------------------------

const DAYDREAM: &str = "PL!N-bp4-030-L"; // need: heart05:1, heart06:3, heart0:4
const NIJI_LIVE: &str = "PL!N-bp3-029-L";
const KUKU_H6: &str = "PL!SP-pb1-013-N"; // heart06:3, blade:1
const RIKO_H5: &str = "PL!S-pb1-011-N"; // heart05:3, blade:1
const KANAN_H4: &str = "PL!S-pb1-012-N"; // heart04:3, blade:1

#[test]
fn q191_daydream_mermaid_cannot_choose_same_option_twice_with_niji_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let daydream = game.id(DAYDREAM);
    game.assert_card_identity(daydream, DAYDREAM);
    let niji_success = game.new_id(NIJI_LIVE);
    let recover_member = game.new_id(FILLER);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Stage satisfies Daydream Mermaid (heart05:3, heart06:3, heart04:3 = 9 hearts).
    game.state.player1.stage.stage = [
        game.new_id(KUKU_H6),
        game.new_id(RIKO_H5),
        game.new_id(KANAN_H4),
    ];
    // Nijigasaki live in success zone -> upgrades "choose 1" to "choose 1 or more".
    game.state.player1.success_live_card_zone.cards.push(niji_success);
    game.state.player1.waitroom.cards.push(recover_member);
    // Stock energy deck so option 0 (place energy WAIT) is legal. REAL energy
    // cards: the energy zone refuses non-energy cards (Rule 7.2).
    for _ in 0..4 {
        game.state.player1.energy_deck.cards.push(game.new_id("LL-E-001-SD"));
    }
    game.state.player1.hand.cards.push(daydream);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(daydream);
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass(); // executes LiveVictoryDetermination -> fires Daydream Mermaid LiveSuccess

    assert!(
        game.has_pending_choice(),
        "Q191: Daydream Mermaid LiveSuccess must offer choice prompt"
    );
    // With Nijigasaki in success zone ("1つ以上を選ぶ"), the engine offers each
    // distinct option at most once: pick option 0 (energy +1), then option 1
    // (recover member) is offered once (allow_skip=true) — option 0 can never
    // be selected a second time.
    let energy_before = game.state.player1.energy_zone.cards.len();
    // Pick option 0 (place energy WAIT).
    game.select_indices(&[0]);
    // With Nijigasaki in success zone ("1つ以上を選ぶ"), the engine now offers
    // ONLY the remaining unselected option (option 1: recover member) via
    // SelectTarget — option 0 cannot be chosen a second time.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "Q191: second prompt must offer only the remaining unselected option"
    );
    game.select_indices(&[0]);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    let energy_after = game.state.player1.energy_zone.cards.len();
    assert_eq!(
        energy_after,
        energy_before + 1,
        "Q191: option 0 (energy +1) must execute exactly once, never twice (before={}, after={})",
        energy_before,
        energy_after
    );
    assert!(
        game.state.player1.hand.cards.contains(&recover_member),
        "Q191: distinct option 1 (recover member to hand) must also resolve"
    );
}

// ---------------------------------------------------------------------------
// Q244 — PL!HS-pb1-003-R (大沢瑠璃乃) discard 0 -> draw 1
// ---------------------------------------------------------------------------

const RURINO_PB1_003: &str = "PL!HS-pb1-003-R";

#[test]
fn q244_rurino_debut_discarding_zero_still_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rurino = game.id(RURINO_PB1_003);
    game.assert_card_identity(rurino, RURINO_PB1_003);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.advance_to_phase(Phase::Main);

    // Hand has ONLY Rurino (0 『みらくらぱーく！』 members left to discard after playing her).
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(rurino);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(rurino, MemberArea::Center);
    // If an optional/any_number prompt appears, skip (discard 0).
    game.drain_choices_strict(&["SelectCard"], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q244: discarding 0 cards on Rurino 登場 must still draw 0 + 1 = 1 card"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "Q244: exactly 1 card must be drawn from deck"
    );
}

// ---------------------------------------------------------------------------
// Q258 — PL!HS-bp6-014-R (安養寺姫芽) — also retires idx 788!
// ---------------------------------------------------------------------------

const HIME_BP6_014: &str = "PL!HS-bp6-014-R";

#[test]
fn q258_hime_hand_kido_usable_without_megumi_or_rurino_on_stage_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hime = game.id(HIME_BP6_014);
    game.assert_card_identity(hime, HIME_BP6_014);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.advance_to_phase(Phase::Main);

    // Stage is completely empty (neither 藤島 慈 nor 大沢瑠璃乃 present).
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(hime);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(hime);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&hime),
        "Q258: Hime moved from hand to waitroom as cost"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q258: must draw 1 card even with neither Megumi nor Rurino on stage"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 1);
}

// ---------------------------------------------------------------------------
// Q270 — PL!N-bp7-020-N (エマ・ヴェルデ) — also retires idx 895!
// ---------------------------------------------------------------------------

const EMMA_BP7_020: &str = "PL!N-bp7-020-N";
const LIVE_B_ALL: &str = "PL!N-bp3-029-L"; // live card with blade_heart: {b_all: 1}
const MEM_B_GREEN: &str = "PL!HS-PR-003-PR"; // member with blade_heart: {b_heart04: 1}
const MEM_B_PINK: &str = "PL!-bp5-016-N"; // member with blade_heart: {b_heart01: 1}
const MEM_NO_BH: &str = "PL!-bp3-016-N"; // member with no blade_heart

fn play_emma_milling(mill_cards: [&str; 3]) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let emma = game.id(EMMA_BP7_020);
    game.assert_card_identity(emma, EMMA_BP7_020);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(20);
    game.advance_to_phase(Phase::Main);

    for &cn in mill_cards.iter().rev() {
        let id = game.new_id(cn);
        put_on_deck_top(&mut game, 0, id);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(emma);
    game.play_to_stage(emma, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    (game, emma)
}

#[test]
fn q270_emma_all_heart_plus_green_blade_heart_does_not_satisfy_two_colours() {
    let (game, emma) = play_emma_milling([LIVE_B_ALL, MEM_B_GREEN, MEM_NO_BH]);
    let bonus = game
        .state
        .mods
        .get_heart_modifier(emma, rabuka_engine::card::HeartColor::Heart04);
    assert_eq!(
        bonus, 0,
        "Q270: b_all + b_heart04 must NOT satisfy 2+ distinct blade-heart colours (got {})",
        bonus
    );
}

#[test]
fn q270_emma_two_distinct_member_blade_heart_colours_grants_heart04() {
    let (game, emma) = play_emma_milling([MEM_B_PINK, MEM_B_GREEN, MEM_NO_BH]);
    let bonus = game
        .state
        .mods
        .get_heart_modifier(emma, rabuka_engine::card::HeartColor::Heart04);
    assert_eq!(
        bonus, 1,
        "Q270 positive control: b_heart01 + b_heart04 members must grant heart04 (got {})",
        bonus
    );
}
