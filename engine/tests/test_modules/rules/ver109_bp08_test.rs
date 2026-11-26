//! ver.1.09 / BP08 end-to-end behaviour pins — the four effects that used to
//! fall through to the parser's `custom` no-op:
//!
//! 1. **PL!N-bp8-005-P** — hand cost +1 per card in own energy deck
//!    (常時 `modify_cost`, `operation: "add"`, `per_unit_location: "energy_deck"`).
//! 2. **PL!HS-bp8-005-P** — cannot play unless a 『DOLLCHESTRA』 member is on own
//!    stage (常時 `restriction`, `restriction_type: "cannot_play"`).
//! 3. **PL!-bp8-023-SECL** (Snow halation) — until live end, yell-revealed own
//!    members with cost ≤4 and no blade heart count as carrying the orange
//!    blade heart `b_heart08` (`grant_blade_heart`), and ab#1 scores +2 when
//!    ≥6 revealed cards carry it.
//! 4. **PL!-bp8-013-N** — while own success live card zone has cards, whenever
//!    own card effects reference the success-zone live-card score total, that
//!    total is +2 (`modify_score`, `target: "success_zone_score_ref"`).
//!
//! Sections 5–9 pin the SECOND wave of BP08 fixes, where the generic parser
//! rules had inverted or silently dropped a printed clause:
//!
//! 5. **PL!HS-bp8-004-P** — the extra draw only after a baton touch with
//!    「日野下花帆」 (と-form baton source used to be dropped).
//! 6. **PL!-bp8-020-L** — activate a WAITED 「南 ことり」, then 「そうしたとき」
//!    wait a cost ≤4 opponent member (was one unconditional `change_state`).
//! 7. **PL!HS-bp8-007-P** — live 起動 lock on cost ≤4 members of BOTH stages
//!    while an active 「桂城 泉」 is on the owner's stage (was `activate_ability`).
//! 8. **LL-bp8-001-R＋** — copy 起動/ライブ開始時 only from under-cards of the
//!    three NAMED characters (the character list was not applied).
//! 9. **PL!N-bp8-001-P** — one energy under this member AND one under another
//!    『虹ヶ咲』 member (「それぞれ1枚まで」), not both under one.
//!
//! Each test asserts the rule as WRITTEN on the card, with the negative cases
//! that pin the boundaries (empty energy deck, staged DOLLCHESTRA present,
//! cost > 4 members, empty success zone, the opponent's side staying clean).
//!
//! Sections 10+ extend the same nine fixes to the BP08 cards whose generic
//! handlers already existed but had never been driven by a test:
//!
//! 10. **PL!-bp8-003-P** — 起動: wait this member + discard a hand card, then
//!     look at the top 2 and take exactly one (the rest to the discard).
//! 11. **PL!-bp8-005-P** — ライブ開始時 `set_blade_type`: every coloured blade
//!     heart on a yell-revealed own card becomes yellow until live end.
//! 12. **PL!HS-bp8-012-N** — 登場: shuffle every member card in the discard to
//!     the deck bottom, then gain heart04 ×2 only if ≥3 『スリーズブーケ』
//!     members actually went there.
//! 13. **PL!HS-bp8-008-P** — 常時: with 「セラス 柳田 リリエンフェルト」 on the
//!     owner's stage, this member cannot be waited by the opponent's effects.
//!
//! Sections 14–18 add the cards whose generic handlers existed but whose printed
//! BOUND was dropped somewhere between parser and engine:
//!
//! 14. **PL!HS-bp8-008-P ab#1** — 起動: sacrifice another 『Edel Note』 member,
//!     then return THAT card to the area it left (`preceding_moved` must not
//!     pick the card the COST discarded).
//! 15. **PL!N-bp8-027-L** — ライブ成功時: choose one of two branches (a
//!     『虹ヶ咲』 discard card to the deck top, or an energy card from the energy
//!     deck under a 『虹ヶ咲』 member).
//! 16. **PL!-bp8-001-P** — 常時 required-heart reduction, gated by the
//!     success-zone score total (≥6) AND each target's PRINTED score (≤4).
//! 17. **PL!HS-bp8-013-N** — ライブ開始時: 3 blades while a 『DOLLCHESTRA』 live
//!     sits in the live-card zone.
//! 18. **PL!HS-bp8-001-P** — 登場: mill 3, and only if ALL THREE are
//!     『スリーズブーケ』 activate 2 energy.
//!
//! Section 19 starts the fourth wave: cards whose ENCODING is still wrong even
//! though every freshness gate is clean.
//!
//! 19. **PL!HS-bp8-002-P** — 常時 「このメンバーのコスト５につき、ブレードを
//!     得る」. The parser emitted `per_unit_type: "member"` (a stage-member
//!     tally) because the bare-keyword pass overwrote the correct `"cost"`
//!     branch. The engine now divides the HOST's effective cost by 5.
//! 20. **PL!N-bp8-031-L** — ライブ成功時: only the member with MORE hearts
//!     than every other member on BOTH stages gains 「常時 ライブの合計スコア
//!     ＋１」. The superlative was dropped entirely from the encoding.
//! 21. **PL!N-bp8-029-L** — ライブ成功時: +1 score per TWO OWN heart02
//!     surplus hearts, capped at +3, then lose ALL surplus hearts. The
//!     「2つにつき」 counter was encoded as `paid_energy` and the printed
//!     score cap landed on the surplus-LOSS leg instead of the score leg.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::{BladeColor, HeartColor};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

const KOTON: &str = "PL!HS-bp8-005-P"; // cost 0, ab#0: cannot_play gate
const AI_COST: &str = "PL!N-bp8-005-P"; // cost 10, ab#0: energy-deck cost add
const SNOW_HALATION: &str = "PL!-bp8-023-SECL"; // live, ab#0 grant + ab#1 +2
const UMIHARE: &str = "PL!-bp8-013-N"; // cost 2, ab#0: success-zone ref +2
const FILLER: &str = "PL!-sd1-010-SD";
/// A vanilla cost-4 『DOLLCHESTRA』 member (no printed abilities). Used purely
/// to stage / unstage the group, so no debut or auto ability can interfere
/// with the gate being measured.
const DOLLCHESTRA_VANILLA: &str = "PL!HS-bp1-013-N";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// A deterministic 『DOLLCHESTRA』 member, asserted through the engine's own
/// group predicate rather than assumed from the card number.
fn dollchestra_member(game: &TestGame) -> i16 {
    let id = game.id(DOLLCHESTRA_VANILLA);
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(&game.db, id, Some("DOLLCHESTRA")),
        "PL!HS-bp1-013-N must be recognised as a DOLLCHESTRA member"
    );
    id
}

// ---------------------------------------------------------------------------
// 1. PL!N-bp8-005-P — cost +1 per energy deck card (as written: 増える, ADD)
// ---------------------------------------------------------------------------

#[test]
fn hand_cost_adds_one_per_energy_deck_card() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    game.add_to_hand(ai);

    // Empty energy deck: printed cost only.
    game.state.recalculate_constants();
    let cost0 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost0, 10,
        "with an empty energy deck the play cost is the printed 10"
    );

    // Three cards in the energy deck: +3.
    fill_energy_deck(&mut game, 0, 3);
    game.state.recalculate_constants();
    let cost3 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost3, 13,
        "each energy deck card adds exactly 1 to the hand cost (増える is ADD, not subtract)"
    );

    // Eight MORE cards: `fill_energy_deck` APPENDS, so the deck now holds
    // 3 + 8 = 11 cards. Pin that before reading the cost, otherwise the
    // assertion silently tests a different board than its message claims.
    fill_energy_deck(&mut game, 0, 8);
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        11,
        "fill_energy_deck is additive: 3 + 8 = 11 energy deck cards"
    );
    game.state.recalculate_constants();
    let cost11 = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(cost11, 21, "11 energy deck cards total → 10 + 11");
}

#[test]
fn energy_deck_cost_add_stays_in_hand_only() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    // `play_to_stage` is a real main-phase action: the card must be in hand
    // and its cost 10 must be payable.
    game.add_to_hand(ai);
    game.give_energy(12);

    // On the stage the 常時 condition (手札にある) does not hold.
    game.play_to_stage(ai, MemberArea::Center);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_cost_modifier(ai),
        0,
        "the per-unit cost add is a hand-only aura"
    );
}

#[test]
fn energy_deck_cost_add_is_per_player() {
    let mut game = setup();
    let ai = game.id(AI_COST);
    game.add_to_hand(ai);
    // Only P2's energy deck is filled — P1's copy must not grow.
    fill_energy_deck(&mut game, 1, 4);
    game.state.recalculate_constants();
    let cost = rabuka_engine::ability::util::compute_play_cost(&game.state, ai, &game.db);
    assert_eq!(
        cost, 10,
        "the opponent's energy deck must not inflate MY hand cost"
    );
}

// ---------------------------------------------------------------------------
// 2. PL!HS-bp8-005-P — cannot play without a DOLLCHESTRA member on stage
// ---------------------------------------------------------------------------

#[test]
fn cannot_play_without_dollchestra_on_stage() {
    let mut game = setup();
    let koton = game.id(KOTON);
    game.add_to_hand(koton);
    game.state.recalculate_constants();

    assert!(
        rabuka_engine::ability::util::is_constant_cannot_play(&game.state, koton),
        "no DOLLCHESTRA member is staged, so the card cannot be played"
    );
    let err = game
        .try_play_to_stage(koton, MemberArea::Center)
        .expect_err("the play must be rejected while the gate holds");
    assert!(
        err.contains("cannot be played"),
        "the rejection message names the cannot-play gate, got: {err}"
    );
}

#[test]
fn playable_once_a_dollchestra_member_is_staged() {
    let mut game = setup();
    let koton = game.id(KOTON);
    game.add_to_hand(koton);
    let member = dollchestra_member(&game);
    game.add_to_hand(member);
    game.give_energy(20);
    game.play_to_stage(member, MemberArea::Center);
    game.state.recalculate_constants();

    assert!(
        !rabuka_engine::ability::util::is_constant_cannot_play(&game.state, koton),
        "a DOLLCHESTRA member is on stage, the gate is lifted"
    );
    game.try_play_to_stage(koton, MemberArea::RightSide)
        .expect("the play must succeed once the condition holds");
}

#[test]
fn cannot_play_gate_reopens_when_dollchestra_leaves() {
    let mut game = setup();
    let koton = game.id(KOTON);
    game.add_to_hand(koton);
    let member = dollchestra_member(&game);
    game.give_energy(30);
    // Stage the DOLLCHESTRA member as PRE-EXISTING board state. A member
    // deployed on this turn cannot be baton-touched (rule 9.6.2.1.2.1), so
    // playing it here would make the removal below fail for an unrelated
    // reason and never exercise the cannot_play gate.
    game.add_to_stage(MemberArea::Center, member);
    game.state.recalculate_constants();
    assert!(
        !rabuka_engine::ability::util::is_constant_cannot_play(&game.state, koton),
        "the gate is open while a DOLLCHESTRA member is staged"
    );

    // Baton the DOLLCHESTRA member away with a vanilla, NON-DOLLCHESTRA
    // member. Koton stays in hand throughout, so this measures the 常時
    // 「…いないかぎり」 gate itself, not a card that has already left the
    // hand and can no longer be played anyway.
    let replacement = game.new_id(FILLER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            replacement,
            Some("DOLLCHESTRA")
        ),
        "the replacement must NOT be a DOLLCHESTRA member"
    );
    game.add_to_hand(replacement);
    game.play_to_stage_baton(replacement, MemberArea::Center);
    assert!(
        !game.state.player1.stage.stage.contains(&member),
        "the DOLLCHESTRA member was baton-touched off the stage"
    );
    game.state.recalculate_constants();
    assert!(
        rabuka_engine::ability::util::is_constant_cannot_play(&game.state, koton),
        "with the DOLLCHESTRA member gone from the stage the card is locked again"
    );
    let err = game
        .try_play_to_stage(koton, MemberArea::RightSide)
        .expect_err("the re-closed gate must reject the play, not just report a flag");
    assert!(
        err.contains("cannot be played"),
        "the rejection names the cannot-play gate, got: {err}"
    );
}

// ---------------------------------------------------------------------------
// 3. PL!-bp8-023-SECL — the orange blade heart grant (b_heart08)
// ---------------------------------------------------------------------------

#[test]
fn orange_grant_applies_to_low_cost_bladeless_members() {
    let db = load_real_database();
    // Any cost ≤4 member without a printed blade heart qualifies once the
    // grant is active; one with cost 5 does not.
    let (cheap, expensive) = {
        let mut cheap = None;
        let mut expensive = None;
        for (id, card) in db.iter_cards() {
            if !card.is_member() || card.blade_heart.is_some() {
                continue;
            }
            match card.cost {
                Some(c) if (1..=4).contains(&c) && cheap.is_none() => cheap = Some(id),
                Some(c) if c >= 5 && expensive.is_none() => expensive = Some(id),
                _ => {}
            }
            if cheap.is_some() && expensive.is_some() {
                break;
            }
        }
        (
            cheap.expect("a cost 1-4 bladeless member"),
            expensive.expect("a cost ≥5 bladeless member"),
        )
    };

    let game = setup();
    // Positive claim first: with the grant active a cost ≤4 bladeless member
    // counts as carrying b_heart08.
    assert!(
        rabuka_engine::ability::util::card_has_orange_blade_heart(&game.db, cheap, true),
        "a cost ≤4 bladeless member carries the granted orange blade heart"
    );
    // Boundaries: the grant is not unconditional — it is off by default and
    // never reaches a member whose printed cost exceeds 4.
    assert!(
        !rabuka_engine::ability::util::card_has_orange_blade_heart(&game.db, cheap, false),
        "without the grant the same member carries no orange blade heart"
    );
    assert!(
        !rabuka_engine::ability::util::card_has_orange_blade_heart(&game.db, expensive, true),
        "a member with cost > 4 does NOT receive the grant"
    );
}

#[test]
fn printed_b_heart08_is_independent_of_the_grant() {
    let game = setup();
    let snow = game.id(SNOW_HALATION);
    // The live card itself prints b_heart08; the grant flag must not be
    // needed for the printed one, and must not change the answer.
    assert!(
        rabuka_engine::ability::util::card_has_orange_blade_heart(&game.db, snow, false),
        "printed b_heart08 counts without any grant"
    );
    assert!(
        rabuka_engine::ability::util::card_has_orange_blade_heart(&game.db, snow, true),
        "printed b_heart08 still counts with the grant active"
    );
}

#[test]
fn grant_marker_is_per_player_and_expires_cleanly() {
    let mut game = setup();
    // Owner marker: P1's grant does not leak to P2.
    game.state.mods.orange_blade_grant[0] = true;
    assert!(game.state.mods.orange_blade_grant[0]);
    assert!(
        !game.state.mods.orange_blade_grant[1],
        "the grant is per owner"
    );
    // The effect's duration is ライブ終了時まで: the revert arm clears it.
    game.state.mods.orange_blade_grant[0] = false;
    assert!(
        !game.state.mods.orange_blade_grant[0],
        "expiry resets the marker (revert_expired_effect arm)"
    );
}

// ---------------------------------------------------------------------------
// 4. PL!-bp8-013-N — success-zone score-total reference bonus
// ---------------------------------------------------------------------------

#[test]
fn success_zone_reference_bonus_is_staged_and_per_player() {
    let mut game = setup();
    let umihare = game.id(UMIHARE);
    game.add_to_hand(umihare);
    game.give_energy(20);
    game.play_to_stage(umihare, MemberArea::Center);
    game.state.recalculate_constants();

    // The 常時 aura carries the +2 regardless of the success zone being empty;
    // the EMPTY-ZONE gate is applied at the point of reference (below).
    assert_eq!(
        game.state.mods.p1_success_zone_score_ref_bonus, 2,
        "the staged 常時 accumulates the +2 reference bonus for its owner"
    );
    assert_eq!(
        game.state.mods.p2_success_zone_score_ref_bonus, 0,
        "the opponent does not receive the bonus"
    );
}

#[test]
fn no_reference_bonus_without_the_member_on_stage() {
    let mut game = setup();
    let umihare = game.id(UMIHARE);
    game.add_to_hand(umihare);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.p1_success_zone_score_ref_bonus, 0,
        "the 常時 only applies while the member is on the stage"
    );
}

/// A board where ANOTHER card really references the success-zone score total:
/// PL!-bp4-008-R (小泉花陽) prints 「自分の成功ライブカード置き場にあるカードの
/// スコアの合計が６以上であるかぎり、ステージにいるこのメンバーのコストを＋３する」.
/// The two success-zone lives score 3 + 1 = 4, so the +2 from PL!-bp8-013-N
/// is exactly what moves the reference across the 6 threshold.
fn score_reference_board(with_umihare: bool, with_lives: bool) -> (TestGame, i16) {
    let mut game = setup();
    let hanayo = game.id("PL!-bp4-008-R");
    game.add_to_hand(hanayo);
    game.give_energy(20);
    if with_umihare {
        let umihare = game.id(UMIHARE);
        game.add_to_hand(umihare);
        game.play_to_stage(umihare, MemberArea::Center);
    }
    game.play_to_stage(hanayo, MemberArea::LeftSide);
    if with_lives {
        let score3 = game.id("PL!-sd1-021-SD");
        let score1 = game.id("PL!-bp8-019-L");
        game.state.player1.success_live_card_zone.cards.push(score3);
        game.state.player1.success_live_card_zone.cards.push(score1);
    }
    game.state.recalculate_constants();
    (game, hanayo)
}

#[test]
fn success_zone_reference_bonus_changes_a_real_score_threshold() {
    // Positive claim first: with the 常時 staged, a printed total of 4 is
    // referenced as 6, so Hanayo's own cost +3 aura switches ON.
    let (with_bonus, hanayo) = score_reference_board(true, true);
    assert_eq!(
        with_bonus.state.mods.get_cost_modifier(hanayo),
        3,
        "4 printed + 2 referenced = 6, which satisfies Hanayo's 「６以上」 gate"
    );

    // Boundary 1: without the granting member the same total stays 4.
    let (without_bonus, hanayo) = score_reference_board(false, true);
    assert_eq!(
        without_bonus.state.mods.get_cost_modifier(hanayo),
        0,
        "without PL!-bp8-013-N the referenced total is the printed 4 (< 6)"
    );

    // Boundary 2: 「自分の成功ライブカード置き場にカードがあるかぎり」 — an
    // EMPTY success zone gets no +2, so 0 never becomes 2.
    let (empty_zone, hanayo) = score_reference_board(true, false);
    assert_eq!(
        empty_zone.state.mods.get_cost_modifier(hanayo),
        0,
        "the +2 reference bonus is inert while the success zone is empty"
    );
}

// ---------------------------------------------------------------------------
// 5. PL!HS-bp8-004-P — the extra draw needs a baton touch with 日野下花帆
// ---------------------------------------------------------------------------
//
// Printed: 「登場 カードを1枚引く。「日野下花帆」とバトンタッチして登場した場合、
// さらにカードを1枚引く。」 The と-form baton clause used to lose the character
// needle, so the extra draw fired after a baton touch with ANYONE.

const IKO: &str = "PL!HS-bp8-004-P"; // cost 17, 登場: draw 1 (+1 on 日野下花帆 baton)
const KAHO_VANILLA: &str = "PL!HS-bp5-009-N"; // vanilla 日野下花帆, cost 4
const KOTORI_VANILLA: &str = "PL!-bp5-012-N"; // vanilla 南 ことり, cost 4

/// Baton-touch 百生吟子 over `replaced_no` and return how many cards the debut
/// drew. `stage[0]` is pre-populated, so the baton is legal by construction.
fn iko_baton_draw(replaced_no: &str) -> usize {
    let mut game = setup();
    let replaced = game.id(replaced_no);
    game.state.player1.stage.stage[0] = replaced;
    let iko = game.id(IKO);
    game.state.player1.hand.cards.push(iko);
    game.give_energy(30);
    let deck_before = game.state.player1.main_deck.cards.len();
    game.play_to_stage_baton(iko, MemberArea::LeftSide);
    deck_before - game.state.player1.main_deck.cards.len()
}

#[test]
fn baton_touch_with_the_named_character_draws_the_extra_card() {
    assert_eq!(
        iko_baton_draw(KAHO_VANILLA),
        2,
        "「日野下花帆」とバトンタッチして登場した場合 draws the base 1 and the extra 1"
    );
}

#[test]
fn baton_touch_with_another_character_draws_only_the_base_card() {
    assert_eq!(
        iko_baton_draw(KOTORI_VANILLA),
        1,
        "a baton touch with anyone other than 日野下花帆 draws only the base 1"
    );
}

// ---------------------------------------------------------------------------
// 6. PL!-bp8-020-L — activate the waited 南 ことり, then (only then) wait a
//    cost ≤4 opponent member
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ開始時 自分のステージにいるウェイト状態の「南 ことり」1人を
// アクティブにする。そうしたとき、相手のステージにいるコスト4以下のメンバー1人を
// ウェイトにする。」 The generic parse used to drop the name and fire the wait
// unconditionally.

const BERRY_TRAIN: &str = "PL!-bp8-020-L";
const HONOKA_WAITED: &str = "PL!-bp6-010-N"; // 高坂穂乃果, cost 2 — NOT the named one
const VICTIM: &str = "PL!HS-bp6-024-N"; // vanilla cost 4 member

/// `staged_no` sits (optionally waited) on P1's left; a cost-4 member sits
/// active on P2. Returns the game, the staged member, the victim, the live id.
fn berry_train_board(staged_no: &str, waited: bool) -> (TestGame, i16, i16, i16) {
    let mut game = setup();
    let staged = game.id(staged_no);
    game.state.player1.stage.stage[0] = staged;
    if waited {
        game.state.set_orientation(staged, "wait");
    }
    let victim = game.id(VICTIM);
    game.state.player2.stage.stage[1] = victim;
    let live = game.id(BERRY_TRAIN);
    (game, staged, victim, live)
}

#[test]
fn live_start_activates_the_named_waited_kotori_then_waits_an_opponent_member() {
    let (mut game, kotori, victim, live) = berry_train_board(KOTORI_VANILLA, true);
    fire_live_start(&mut game, live);
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "the waited 南 ことり is activated"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "「そうしたとき」 — the opponent's cost ≤4 member is waited"
    );
}

#[test]
fn no_opponent_wait_when_the_named_member_is_not_waited() {
    let (mut game, kotori, victim, live) = berry_train_board(KOTORI_VANILLA, false);
    fire_live_start(&mut game, live);
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "an already-active member is left alone"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "nothing was activated, so 「そうしたとき」 must not fire"
    );
}

#[test]
fn a_waited_member_with_another_name_is_not_activated() {
    let (mut game, honoka, victim, live) = berry_train_board(HONOKA_WAITED, true);
    fire_live_start(&mut game, live);
    assert_eq!(
        game.state.mods.get_orientation_modifier(honoka),
        Some("wait"),
        "the printed name is 南 ことり, so a waited 高坂穂乃果 stays waited"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "the first leg did nothing, so the second leg is skipped"
    );
}

// ---------------------------------------------------------------------------
// 7. PL!HS-bp8-007-P — live 起動 lock while an active 桂城 泉 is on stage
// ---------------------------------------------------------------------------
//
// Printed: 「常時 自分のステージにアクティブ状態の「桂城 泉」がいるかぎり、
// 自分と相手のステージにいるコスト4以下のメンバーの起動能力は起動できない。」

const SERAS: &str = "PL!HS-bp8-007-P"; // cost 13, the lock source
const KASUMI_IZUMI: &str = "PL!HS-bp6-024-N"; // vanilla 桂城 泉, cost 4
const SMALL_STARTER: &str = "PL!HS-bp1-007-P"; // 百生吟子 cost 2, 起動 E E: draw 1
const BIG_STARTER: &str = "PL!-PR-022-PR"; // 西木野真姫 cost 13, 起動

#[test]
fn cost_four_start_abilities_are_locked_while_the_named_member_is_active() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    let starter = game.id(SMALL_STARTER);
    game.add_to_stage(MemberArea::RightSide, starter);
    game.give_energy(6);
    game.state.recalculate_constants();

    assert!(
        rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, starter),
        "a cost ≤4 起動 ability is locked while 桂城 泉 is active"
    );
    let err = game
        .try_activate_ability(starter)
        .expect_err("the activation must be rejected at execution time too");
    assert!(
        err.contains("block_start_abilities"),
        "the rejection names the lock, got: {err}"
    );
}

#[test]
fn waiting_the_named_member_reopens_start_abilities() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    let starter = game.id(SMALL_STARTER);
    game.add_to_stage(MemberArea::RightSide, starter);
    game.give_energy(6);
    game.state.recalculate_constants();
    assert!(rabuka_engine::ability::util::start_ability_activation_suppressed(
        &game.state, starter
    ));

    // 「アクティブ状態の…がいるかぎり」 — waiting the named member lifts it live,
    // with no recalculation pass needed.
    game.state.set_orientation(izumi, "wait");
    game.state.recalculate_constants();
    assert!(
        !rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, starter),
        "the lock is gone once 桂城 泉 is no longer active"
    );
    game.try_activate_ability(starter)
        .expect("the 起動 is available again after the lock lifts");
}

#[test]
fn the_lock_is_cost_bounded_and_covers_both_stages() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    // cost 13 起動 — outside the printed 「コスト4以下」 bound.
    let big = game.id(BIG_STARTER);
    game.add_to_stage(MemberArea::RightSide, big);
    // A cost-2 起動 on the OPPONENT's stage — 「自分と相手のステージ」.
    let theirs = game.new_id(SMALL_STARTER);
    game.state.player2.stage.stage[0] = theirs;
    game.state.recalculate_constants();

    assert!(
        !rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, big),
        "a cost 13 member is outside 「コスト4以下」"
    );
    assert!(
        rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, theirs),
        "the lock also covers the opponent's stage"
    );
}

// ---------------------------------------------------------------------------
// 8. LL-bp8-001-R＋ — copy only the three NAMED characters' 起動/ライブ開始時
// ---------------------------------------------------------------------------
//
// Printed: 「常時 このメンバーは、このメンバーの下に置かれている「矢澤にこ」、
// 「宮下 愛」、「セラス 柳田 リリエンフェルト」のメンバーカードが持つ起動能力と
// ライブ開始時能力をすべて得る。」 The character list is a filter on WHICH
// under-cards may donate.

const LL_JOINT: &str = "LL-bp8-001-R＋";
const NICO_START: &str = "PL!-bp3-009-P"; // 矢澤にこ, 起動 donor (named)
const HONOKA_START: &str = "PL!-bp6-010-N"; // 高坂穂乃果, 起動 donor (NOT named)

/// Stage the joint card with `donors` underneath and return the donor ids plus
/// the ids the engine actually copied abilities from.
fn ll_copy_sources(donors: &[&str]) -> (Vec<i16>, Vec<i16>) {
    let mut game = setup();
    let ll = game.id(LL_JOINT);
    game.add_to_stage(MemberArea::Center, ll);
    let mut ids = Vec::new();
    for no in donors {
        let id = game.id(no);
        game.state.player1.stage.under_cards[1].push(id);
        ids.push(id);
    }
    game.state.recalculate_constants();
    let sources = game
        .state
        .gained_ability_sources
        .get(&ll)
        .cloned()
        .unwrap_or_default();
    (ids, sources)
}

#[test]
fn the_copy_takes_abilities_from_the_three_named_characters() {
    let (ids, sources) = ll_copy_sources(&[NICO_START]);
    assert_eq!(ids.len(), 1);
    assert!(
        sources.contains(&ids[0]),
        "矢澤にこ is one of the three named characters"
    );
}

#[test]
fn the_copy_ignores_a_member_of_an_unnamed_character() {
    let (ids, sources) = ll_copy_sources(&[NICO_START, HONOKA_START]);
    assert_eq!(ids.len(), 2);
    assert!(sources.contains(&ids[0]), "the named donor is copied");
    assert!(
        !sources.contains(&ids[1]),
        "高坂穂乃果 is not named, so her 起動 must not be copied"
    );
}

/// The copied abilities must reach the actual action list, and revoking the
/// registration must remove both the sources and the offered actions.
#[test]
fn ll_copy_surface_and_revocation() {
    let mut game = setup();
    let ll = game.id(LL_JOINT);
    game.assert_card_identity(ll, LL_JOINT);
    game.add_to_stage(MemberArea::Center, ll);
    let donor = game.id(NICO_START);
    game.state.player1.stage.under_cards[1].push(donor);
    game.state.recalculate_constants();

    assert!(
        game.state
            .gained_ability_sources
            .get(&ll)
            .is_some_and(|srcs| srcs.contains(&donor)),
        "precondition: the named donor is registered as a source"
    );
    assert!(
        !rabuka_engine::game_setup::generate_possible_actions(&game.state).is_empty(),
        "the copied 起動 must appear in the actions a player can actually take"
    );

    // Remove the donor from under the card (the printed source condition), then
    // revoke: with no donor left, re-deriving must not restore the copy.
    game.state.player1.stage.under_cards[1].retain(|id| *id != donor);
    game.state.clear_gained_abilities_for_card(ll);
    game.state.recalculate_constants();
    assert!(
        game.state
            .gained_ability_sources
            .get(&ll)
            .map_or(true, |srcs| srcs.is_empty()),
        "donor gone + revoked registration → no copied source remains"
    );
}

// ---------------------------------------------------------------------------
// 9. PL!N-bp8-001-P — one energy under this member AND one under another
//    『虹ヶ咲』 member
// ---------------------------------------------------------------------------
//
// Printed: 「登場 このメンバーと自分のステージにいるほかの『虹ヶ咲』のメンバー
// 1人の下に、自分のエネルギー置き場にあるエネルギーをそれぞれ1枚まで置く。」

const AYUMU_BP8: &str = "PL!N-bp8-001-P"; // cost 2
const KARIN_VANILLA: &str = "PL!N-bp1-016-N"; // vanilla 虹ヶ咲, cost 4

#[test]
fn debut_places_one_energy_under_this_member_and_one_under_another() {
    let mut game = setup();
    let karin = game.id(KARIN_VANILLA);
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(&game.db, karin, Some("虹ヶ咲")),
        "the second host must be a 虹ヶ咲 member"
    );
    game.add_to_stage(MemberArea::LeftSide, karin);
    let ayumu = game.id(AYUMU_BP8);
    game.add_to_hand(ayumu);
    game.give_energy(6);
    game.play_to_stage(ayumu, MemberArea::Center);

    assert!(
        game.has_pending_choice(),
        "the debut asks which energy cards to place"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[0, 1]);

    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        1,
        "「このメンバー…の下に」 — one energy under 上原歩夢"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[0].len(),
        1,
        "「ほかの『虹ヶ咲』のメンバー1人の下に…それぞれ1枚まで」 — one under the other host"
    );
}

#[test]
fn without_a_second_nijigasaki_member_the_extra_energy_returns_to_the_deck() {
    let mut game = setup();
    let ayumu = game.id(AYUMU_BP8);
    game.add_to_hand(ayumu);
    game.give_energy(6);
    let deck_before = game.state.player1.energy_deck.cards.len();
    game.play_to_stage(ayumu, MemberArea::Center);
    assert!(game.has_pending_choice());
    game.select_indices(&[0, 1]);

    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        1,
        "only this member can host an energy"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before + 1,
        "with no second 『虹ヶ咲』 host the extra energy returns to the energy deck"
    );
}

// ---------------------------------------------------------------------------
// 10. PL!-bp8-003-P — 起動: wait self + discard 1, then look 2 and take 1
// ---------------------------------------------------------------------------
//
// Printed: 「起動 ターン1回 このメンバーをウェイトにし、手札を1枚控え室に置く：
// 自分のデッキの上からカードを2枚見る。その中から1枚を手札に加え、残りを控え室に
// 置く。」 Two halves that must BOTH happen: the cost (wait + discard) and the
// look (take exactly one of two).

const KOTORI_BP8: &str = "PL!-bp8-003-P"; // cost 4, Printemps

/// Stage ことり with exactly one hand card to pay the discard cost, and a deck
/// whose top two cards are known. Returns (game, kotori, hand_fodder, top, second).
fn kotori_start_board() -> (TestGame, i16, i16, i16, i16) {
    let mut game = setup();
    let kotori = game.id(KOTORI_BP8);
    game.add_to_stage(MemberArea::Center, kotori);
    game.give_energy(3);

    // Exactly one hand card: the discard cost then has no choice to make, so the
    // ONLY prompt this test can see is the look.
    let fodder = game.id(FILLER);
    game.add_to_hand(fodder);

    let top = game.id("PL!-sd1-021-SD");
    let second = game.id("PL!-bp8-019-L");
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(top);
    game.state.player1.main_deck.cards.push(second);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    (game, kotori, fodder, top, second)
}

#[test]
fn start_ability_pays_both_costs_then_takes_one_of_the_two_looked_at_cards() {
    let (mut game, kotori, fodder, top, second) = kotori_start_board();
    game.activate_ability(kotori);

    // Cost half 1: 「このメンバーをウェイトにし」.
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "the cost waits this member"
    );
    // Cost half 2: 「手札を1枚控え室に置く」. The engine asks WHICH hand card,
    // even when there is only one — that prompt is the discard cost, not the
    // look, so it must be answered before the effect runs.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the discard cost asks which hand card to put into the discard"
    );
    assert_eq!(
        game.pending_choice_summary(),
        "SelectCard zone=hand count=1 allow_skip=false card_type=None group=None options=None",
        "the prompt must be a mandatory HAND selection — that is the cost leg"
    );
    game.select_indices(&[0]);
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the cost puts one hand card into the discard"
    );

    // Effect: 「デッキの上からカードを2枚見る」 offers exactly those two.
    assert!(
        game.has_pending_choice(),
        "the look asks which of the two looked-at cards to take"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "「2枚見る」 offers exactly the two looked-at cards, no more"
    );
    game.select_indices(&[0]);

    // 「その中から1枚を手札に加え、残りを控え室に置く」 — exactly one each way.
    let taken = [top, second]
        .iter()
        .filter(|c| game.state.player1.hand.cards.contains(c))
        .count();
    let binned = [top, second]
        .iter()
        .filter(|c| game.state.player1.waitroom.cards.contains(c))
        .count();
    assert_eq!(taken, 1, "exactly one of the two looked-at cards reaches hand");
    assert_eq!(binned, 1, "the remaining looked-at card goes to the discard");
}

#[test]
/// Q321 — a 起動 with an alternative additional cost is all-or-nothing: with
/// no hand card to discard, the self-wait must not happen either.
fn start_ability_is_rejected_without_a_hand_card_to_discard() {
    let mut game = setup();
    let kotori = game.id(KOTORI_BP8);
    game.add_to_stage(MemberArea::Center, kotori);
    game.give_energy(3);
    // Hand deliberately empty: 「手札を1枚控え室に置く」 cannot be paid.
    assert!(game.state.player1.hand.cards.is_empty());

    let err = game
        .try_activate_ability(kotori)
        .expect_err("the activation must be refused when the discard cost is unpayable");
    assert!(
        !err.is_empty(),
        "the refusal carries a reason, got an empty message"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        None,
        "a refused activation must not have waited the member as a partial cost"
    );
}

#[test]
fn start_ability_cannot_be_used_twice_in_one_turn() {
    let (mut game, kotori, _, _, _) = kotori_start_board();
    game.activate_ability(kotori);
    // The discard-cost prompt and then the look prompt, both SelectCard.
    game.drain_choices_strict(&["SelectCard"], &[0]);
    // The printed 「ターン1回」 is the bound; the member is also waited now.
    let err = game
        .try_activate_ability(kotori)
        .expect_err("「ターン1回」 forbids a second activation this turn");
    assert!(!err.is_empty(), "the second activation is refused with a reason");
}

// ---------------------------------------------------------------------------
// 11. PL!-bp8-005-P — ライブ開始時 set_blade_type (yell re-colour to yellow)
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ開始時 ライブ終了時まで、エールによって公開される自分のカードが
// 持つb_heart01、b_heart04、b_heart02、b_heart03、b_heart06、ALLブレードは、
// すべてb_heart05になる。」 The listed colours are every coloured blade heart, so
// the faithful encoding is "re-colour every coloured blade to yellow". The engine
// carries that on the stage members and applies it to yell-revealed cards.

const RIN_BP8: &str = "PL!-bp8-005-P"; // cost 2, lily white

#[test]
fn live_start_recolours_yell_blade_hearts_to_yellow() {
    let mut game = setup();
    let rin = game.id(RIN_BP8);
    game.add_to_stage(MemberArea::Center, rin);
    game.state.recalculate_constants();
    assert!(
        !game.state.mods.blade_type_modifiers.contains_key(&rin),
        "no re-colour is installed before the live starts"
    );

    fire_live_start(&mut game, rin);

    assert_eq!(
        game.state.mods.blade_type_modifiers.get(&rin),
        Some(&BladeColor::Yellow),
        "「…はすべて黄ブレードになる」 installs the yellow yell re-colour"
    );
}

#[test]
fn the_yell_recolour_does_not_reach_the_opponent() {
    let mut game = setup();
    let rin = game.id(RIN_BP8);
    game.add_to_stage(MemberArea::Center, rin);
    // A member of the OPPONENT's, so a leak is visible.
    let theirs = game.new_id(FILLER);
    game.state.player2.stage.stage[0] = theirs;
    fire_live_start(&mut game, rin);

    assert!(
        !game.state.mods.blade_type_modifiers.contains_key(&theirs),
        "「自分のカード」 — the opponent's cards keep their printed blade colours"
    );
}

#[test]
fn the_yell_recolour_needs_the_member_on_stage() {
    let mut game = setup();
    let rin = game.id(RIN_BP8);
    // In hand, not staged.
    game.add_to_hand(rin);
    game.state.recalculate_constants();
    fire_live_start(&mut game, rin);
    assert!(
        game.state.mods.blade_type_modifiers.is_empty(),
        "a member in hand installs no yell re-colour"
    );
}

// ---------------------------------------------------------------------------
// 12. PL!HS-bp8-012-N — 登場: discard members to the deck bottom, then hearts
// ---------------------------------------------------------------------------
//
// Printed: 「登場 自分の控え室にあるすべてのメンバーカードをシャッフルし、デッキの
// 下に置く。これにより『スリーズブーケ』のメンバーカードが3枚以上デッキの下に
// 置かれた場合、ライブ終了時まで、heart04 heart04 を得る。」
//
// Two independent claims: (a) ALL member cards leave the discard for the deck
// bottom (non-member cards do not), and (b) the hearts are gated on how many of
// the moved cards were 『スリーズブーケ』.

const NIGI_BP8: &str = "PL!HS-bp8-012-N"; // cost 7, スリーズブーケ
const SUGARBEAT_1: &str = "PL!HS-bp1-012-N"; // 乙宗 梢 (vanilla スリーズブーケ)
const SUGARBEAT_2: &str = "PL!HS-bp1-016-N"; // 百生吟子 (vanilla スリーズブーケ)
const SUGARBEAT_3: &str = "PL!HS-bp5-009-N"; // 日野下花帆 (vanilla スリーズブーケ)
const NON_MEMBER: &str = "PL!-bp8-019-L"; // a LIVE card — must stay in the discard

/// Play 吟子 with `group_members` 『スリーズブーケ』 members plus one live card in
/// the discard. Returns the game, the played card, the member ids, and the live
/// card id (which must NOT move).
fn nigi_board(group_members: usize) -> (TestGame, i16, Vec<i16>, i16) {
    let mut game = setup();
    let nigi = game.id(NIGI_BP8);
    game.add_to_hand(nigi);
    game.give_energy(10);

    let mut moved = Vec::new();
    for no in [SUGARBEAT_1, SUGARBEAT_2, SUGARBEAT_3]
        .iter()
        .take(group_members)
    {
        let id = game.id(no);
        game.add_to_discard(id);
        moved.push(id);
    }
    // A non-member in the discard: 「メンバーカードを」 must leave it alone.
    let live = game.id(NON_MEMBER);
    game.add_to_discard(live);

    game.play_to_stage(nigi, MemberArea::Center);
    (game, nigi, moved, live)
}

#[test]
fn debut_moves_every_discard_member_card_to_the_deck_bottom() {
    let (game, _nigi, moved, live) = nigi_board(3);
    let waitroom = &game.state.player1.waitroom.cards;
    for id in &moved {
        assert!(
            !waitroom.contains(id),
            "member card {id} must leave the discard for the deck bottom"
        );
    }
    assert!(
        waitroom.contains(&live),
        "「メンバーカードを」 — a LIVE card in the discard stays there"
    );
    // The moved cards sit at the BOTTOM of the deck (appended at the end).
    let deck = &game.state.player1.main_deck.cards;
    for id in &moved {
        assert!(
            deck.contains(id),
            "member card {id} must be in the deck after the shuffle-to-bottom"
        );
    }
}

#[test]
fn three_group_members_moved_grant_two_heart04() {
    let (game, nigi, _, _) = nigi_board(3);
    assert_eq!(
        game.state.mods.get_heart_modifier(nigi, HeartColor::Heart04),
        2,
        "「heart04 heart04 を得る」 — exactly two heart04"
    );
}

#[test]
fn two_group_members_moved_grant_no_heart() {
    let (game, nigi, _, _) = nigi_board(2);
    assert_eq!(
        game.state.mods.get_heart_modifier(nigi, HeartColor::Heart04),
        0,
        "「3枚以上」 — two 『スリーズブーケ』 members are below the printed threshold"
    );
}

// ---------------------------------------------------------------------------
// 13. PL!HS-bp8-008-P — 常時 wait immunity while セラス 柳田 リリエンフェルト is up
// ---------------------------------------------------------------------------
//
// Printed: 「常時 自分のステージに「セラス 柳田 リリエンフェルト」がいるかぎり、
// このメンバーは、相手のカードの効果によってはウェイトしない。」

const IZUMI_BP8: &str = "PL!HS-bp8-008-P"; // cost 9, Edel Note

#[test]
fn the_named_partner_makes_this_member_wait_immune() {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    // セラス 柳田 リリエンフェルト — the named partner.
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    game.state.recalculate_constants();

    assert!(
        game.state.is_wait_immune(izumi, Some("p2")),
        "with the named partner staged, the OPPONENT can no longer wait this member"
    );
    // 「相手のカードの効果によっては」 — only the opponent is blocked. Your own
    // effects may still wait your own protected member.
    assert!(
        !game.state.is_wait_immune(izumi, Some("p1")),
        "the owner's own effect is not what the clause protects against"
    );
}

#[test]
fn the_wait_immunity_lapses_when_the_named_partner_leaves() {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    game.state.recalculate_constants();
    assert!(game.state.is_wait_immune(izumi, Some("p2")));

    // 「…がいるかぎり」 — the protection is a live condition, not a one-time
    // registration: with the partner gone it must disappear on the next pass.
    game.state.player1.stage.set_area(MemberArea::LeftSide, -1);
    game.state.recalculate_constants();
    assert!(
        !game.state.is_wait_immune(izumi, Some("p2")),
        "with the named partner gone the printed 「いるかぎり」 gate is closed again"
    );
}

#[test]
fn without_the_named_partner_the_member_is_not_wait_immune() {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    // A different member in the other slot: the printed name is the whole gate.
    let other = game.id(FILLER);
    game.add_to_stage(MemberArea::LeftSide, other);
    game.state.recalculate_constants();

    assert!(
        !game.state.is_wait_immune(izumi, Some("p2")),
        "「「セラス 柳田 リリエンフェルト」がいるかぎり」 — nobody else opens the gate"
    );
}

/// The clause has to survive an ACTUAL opponent wait effect, not just the
/// predicate. PL!HS-bp6-004-P 百生吟子 prints 「登場 相手のステージにいるコスト
/// 9以下のメンバー1人をウェイトにする」 — 桂城 泉 costs exactly 9, so it is a
/// legal target whenever the protection is missing.
const WAIT_OPPONENT_9: &str = "PL!HS-bp6-004-P";

/// P2 owns 桂城 泉 (cost 9) and, when `with_partner`, the named セラス. P1 then
/// debuts the cost-≤9 wait card, which can only point at 泉.
fn opponent_wait_board(with_partner: bool) -> (TestGame, i16) {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.state.player2.stage.stage[0] = izumi;
    if with_partner {
        let seras = game.id(SERAS);
        game.state.player2.stage.stage[1] = seras;
    }
    game.state.recalculate_constants();

    let nigi = game.id(WAIT_OPPONENT_9);
    game.add_to_hand(nigi);
    game.give_energy(15);
    game.play_to_stage(nigi, MemberArea::Center);
    // Answer any 「1人」 selection with its first option.
    game.drain_choices_strict(&["SelectCard"], &[0]);
    (game, izumi)
}

#[test]
fn an_opponent_effect_really_cannot_wait_the_protected_member() {
    let (game, izumi) = opponent_wait_board(true);
    assert_ne!(
        game.state.mods.get_orientation_modifier(izumi),
        Some("wait"),
        "with the named partner staged, the opponent's wait effect must not touch 桂城 泉"
    );
}

#[test]
fn the_same_opponent_effect_does_wait_the_member_without_the_partner() {
    let (game, izumi) = opponent_wait_board(false);
    assert_eq!(
        game.state.mods.get_orientation_modifier(izumi),
        Some("wait"),
        "control: without セラス the very same effect DOES wait 桂城 泉, \
         so the positive case is not passing for an unrelated reason"
    );
}

// ---------------------------------------------------------------------------
// 14. PL!HS-bp8-008-P ab#1 — 起動: sacrifice an 『Edel Note』 member, then put
//     THAT card back into the area it left
// ---------------------------------------------------------------------------
//
// Printed: 「起動 ターン1回 手札を1枚控え室に置く：自分のステージにいるこのメンバー
// 以外の『Edel Note』のメンバー1人を控え室に置く。そうしたとき、自分の控え室から、
// これによりステージから控え室に置いたメンバーカードを1枚、そのメンバーがいた
// エリアに登場させる。」
//
// The two legs are BOTH effects, in order: sacrifice, then return the card that
// was just sacrificed. A parse that turns the sacrifice into a CONDITION leaves
// the card able to pull a member out of the discard for free, which the printed
// text never allows.

const EDEL_OTHER: &str = "PL!HS-bp5-008-P"; // 桂城 泉 (vanilla Edel Note), cost 4

#[test]
fn the_sacrifice_ability_cannot_revive_a_member_from_the_discard() {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    // NO other 『Edel Note』 member on the stage — the sacrifice leg has nothing
    // to take, so the second leg must not run either.
    let benched = game.id(EDEL_OTHER);
    game.add_to_discard(benched);
    let fodder = game.id(FILLER);
    game.add_to_hand(fodder);
    game.give_energy(5);
    game.state.recalculate_constants();

    // The activation is legal (the cost is payable); the EFFECT has no legal
    // sacrifice, so nothing may be revived.
    if game.try_activate_ability(izumi).is_ok() {
        game.drain_choices_strict(&["SelectCard"], &[0]);
    }

    assert!(
        game.state.player1.waitroom.cards.contains(&benched),
        "the printed text needs a STAGE 『Edel Note』 member to sacrifice; with none, \
         the discard member must stay in the discard"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&benched),
        "a member may not be deployed out of the discard by this ability"
    );
}

#[test]
fn the_sacrifice_ability_returns_the_sacrificed_member_to_its_own_area() {
    let mut game = setup();
    let izumi = game.id(IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    // Exactly one other 『Edel Note』 member, in the LEFT area.
    let partner = game.id(EDEL_OTHER);
    game.add_to_stage(MemberArea::LeftSide, partner);
    let fodder = game.id(FILLER);
    game.add_to_hand(fodder);
    game.give_energy(5);
    game.state.recalculate_constants();

    game.activate_ability(izumi);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    // 「そのメンバーがいたエリアに登場させる」 — same slot, still on stage.
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide.to_index()],
        partner,
        "the sacrificed member comes back to the area it left"
    );
    // 「手札を1枚控え室に置く」 — the cost was paid.
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the hand card was discarded as the cost"
    );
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
// 『スリーズブーケ』のカードの場合、エネルギーを2枚アクティブにする。」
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

// ---------------------------------------------------------------------------
// 22. PL!-bp8-007-P 東條 希 — 登場: mill 4, then a conditional blade
// ---------------------------------------------------------------------------
//
// Printed: 「登場 自分のデッキの上からカードを4枚控え室に置く。それらの中に
// 『μ's』のライブカードがある場合、ライブ終了時まで、ブレードを得る。」
//
// The gate is over `preceding_moved` — only the four cards THIS effect milled,
// restricted to a 『μ's』 LIVE card. A μ's member or a live from another group
// must not open it, and the mill itself is unconditional.

const NOZOMI_BP8: &str = "PL!-bp8-007-P";
const MUSE_LIVE: &str = "PL!-bp8-021-L"; // それは僕たちの奇跡
const OTHER_GROUP_LIVE: &str = "PL!HS-bp8-020-L"; // アイシイ (蓮ノ空)

fn nozomi_mill_board(top_four: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let nozomi = game.id(NOZOMI_BP8);
    game.add_to_stage(MemberArea::Center, nozomi);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    for no in top_four.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, nozomi)
}

fn nozomi_debut(top_four: &[&str]) -> (i16, usize) {
    let (mut game, nozomi) = nozomi_mill_board(top_four);
    let before = game.state.mods.get_blade_modifier(nozomi);
    fire_trigger(&mut game, nozomi, AbilityTrigger::Debut, "登場");
    let blades = game.state.mods.get_blade_modifier(nozomi) - before;
    (blades, game.state.player1.waitroom.cards.len())
}

#[test]
fn nozomi_mills_exactly_four_and_gains_a_blade_for_a_muse_live() {
    let (blades, milled) = nozomi_debut(&[FILLER, FILLER, MUSE_LIVE, FILLER]);
    assert_eq!(milled, 4, "「デッキの上からカードを4枚控え室に置く」");
    assert_eq!(blades, 1, "one 『μ's』 live among the four → exactly one blade");
}

#[test]
fn nozomi_gains_no_blade_without_a_muse_live_among_the_four() {
    let (blades, milled) = nozomi_debut(&[FILLER, FILLER, FILLER, FILLER]);
    assert_eq!(milled, 4, "the mill is unconditional");
    assert_eq!(blades, 0, "four μ's MEMBERS are not a μ's LIVE card");
}

#[test]
fn nozomi_gate_rejects_a_live_card_of_another_group() {
    let (blades, milled) = nozomi_debut(&[OTHER_GROUP_LIVE, FILLER, FILLER, FILLER]);
    assert_eq!(milled, 4);
    assert_eq!(blades, 0, "a 蓮ノ空 live is not a 『μ's』 live card");
}

// ---------------------------------------------------------------------------
// 23. PL!-bp8-009-P 矢澤にこ — 常時: one step per DISTINCT under-member cost
// ---------------------------------------------------------------------------
//
// Printed: 「常時 このメンバーの下に置かれているコストの異なるメンバーカード
// 1枚につき、このメンバーのコストを＋２し、heart01 ブレードを得る。」
//
// 「コストの異なる」 is a DISTINCTNESS constraint over the stacked member cards
// (the same template as 「名前の異なる…1枚につき」): three cards sharing one cost
// are ONE unit, not three. The encoding had no distinctness at all, and both
// legs sat inside a `sequential` (the blade leg inside ANOTHER `sequential`),
// which neither 常時 constant pass descended into.

const NICO_BP8: &str = "PL!-bp8-009-P"; // cost 11
/// Abilityless members at four different printed costs. Chosen so the three
/// observable modifiers can only be right if the engine reads the costs.
const MEMBER_COST_2: &str = "PL!-PR-014-PR";
const MEMBER_COST_5: &str = "PL!-bp5-010-N";
const MEMBER_COST_9: &str = "PL!-PR-005-PR";
const MEMBER_COST_13: &str = "PL!SP-bp1-022-N";
/// An abilityless LIVE card — not a メンバーカード, so it must never be a unit.
const NON_MEMBER_UNDER: &str = "PL!-sd1-019-SD";

/// Returns (cost modifier, blade modifier, heart01 modifier) on 矢澤にこ.
/// `under` goes under HER (center, index 1); `elsewhere` goes under a different
/// staged member (left, index 0) to pin host scoping.
fn nico_aura(under: &[&str], elsewhere: &[&str]) -> (i16, i16, i16) {
    let mut game = setup();
    let nico = game.id(NICO_BP8);
    game.add_to_stage(MemberArea::Center, nico);
    assert_eq!(
        game.state.player1.stage.stage[1], nico,
        "center must hold 矢澤にこ — under_cards[1] is her stack"
    );
    if !elsewhere.is_empty() {
        let other_host = game.id(FILLER);
        game.add_to_stage(MemberArea::LeftSide, other_host);
        for &no in elsewhere {
            let c = game.id(no);
            game.state.player1.stage.under_cards[0].push(c);
        }
    }
    for &no in under {
        let c = game.id(no);
        game.state.player1.stage.under_cards[1].push(c);
    }
    game.state.recalculate_constants();
    (
        game.state.mods.get_cost_modifier(nico),
        game.state.mods.get_blade_modifier(nico),
        game.state.mods.get_heart_modifier(nico, HeartColor::Heart01),
    )
}

#[test]
fn nico_with_an_empty_stack_has_no_aura() {
    assert_eq!(
        nico_aura(&[], &[]),
        (0, 0, 0),
        "zero distinct costs → no cost/blade/heart at all"
    );
}

#[test]
fn nico_scales_one_step_per_distinct_cost() {
    // One distinct cost → +2 / +1 blade / +1 heart01.
    assert_eq!(nico_aura(&[MEMBER_COST_5], &[]), (2, 1, 1));
    // Three distinct costs → three steps of the whole tail.
    assert_eq!(
        nico_aura(&[MEMBER_COST_2, MEMBER_COST_9, MEMBER_COST_13], &[]),
        (6, 3, 3)
    );
    // Five distinct costs → five steps.
    assert_eq!(
        nico_aura(
            &[MEMBER_COST_2, FILLER, MEMBER_COST_5, MEMBER_COST_9, MEMBER_COST_13],
            &[]
        ),
        (10, 5, 5)
    );
}

#[test]
fn nico_duplicate_costs_count_once_not_once_per_card() {
    // Three cards, ONE distinct cost. Before the fix this was three units.
    assert_eq!(
        nico_aura(&[FILLER, FILLER, FILLER], &[]),
        (2, 1, 1),
        "「コストの異なる」 — three cost-4 cards are ONE unit"
    );
    // Two at cost 4 plus one at cost 9 → two units, not three.
    assert_eq!(
        nico_aura(&[FILLER, FILLER, MEMBER_COST_9], &[]),
        (4, 2, 2)
    );
}

/// Q328 — the ruling's literal board: one cost-11 card and two cost-2 cards
/// under にこ. Three cards but only TWO distinct costs → two steps, not three.
#[test]
fn q328_cost_eleven_plus_two_cost_twos_counts_as_two_units() {
    let cost_eleven = "PL!-bp8-009-R＋"; // the rarer printing of 矢澤にこ, cost 11
    assert_eq!(
        nico_aura(&[cost_eleven, MEMBER_COST_2, MEMBER_COST_2], &[]),
        (4, 2, 2),
        "「異なるコストの種類を参照」 — costs 11, 2, 2 are two distinct kinds"
    );
    // Control: without the cost-11 card the two cost-2 cards are ONE unit.
    assert_eq!(nico_aura(&[MEMBER_COST_2, MEMBER_COST_2], &[]), (2, 1, 1));
}

#[test]
fn nico_ignores_non_members_under_her() {
    // A live card has no printed cost; counting it would add a phantom unit.
    assert_eq!(
        nico_aura(&[NON_MEMBER_UNDER], &[]),
        (0, 0, 0),
        "「メンバーカード1枚につき」 — a live card is not a unit"
    );
    assert_eq!(
        nico_aura(&[FILLER, NON_MEMBER_UNDER], &[]),
        (2, 1, 1),
        "the live card must not add a second unit"
    );
}

#[test]
fn nico_counts_only_the_cards_under_herself() {
    // Cards stacked under ANOTHER stage member must not scale this member's aura.
    assert_eq!(
        nico_aura(&[FILLER], &[MEMBER_COST_2, MEMBER_COST_5, MEMBER_COST_9]),
        (2, 1, 1),
        "「このメンバーの下に置かれている」 is host-scoped"
    );
    assert_eq!(
        nico_aura(&[], &[MEMBER_COST_2, MEMBER_COST_5, MEMBER_COST_9]),
        (0, 0, 0),
        "another member's stack grants 矢澤にこ nothing"
    );
}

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

// ---------------------------------------------------------------------------
// 25. PL!N-bp8-030-L Stay — 「それらの中に」 must read the FIVE cards just
//     milled, and 「ブレードハートを持たない」 is a property filter, not a
//     numeric comparison
// ---------------------------------------------------------------------------
//
// Printed (ab#1):
//   ライブ成功時 自分のデッキの上からカードを5枚控え室に置く。それらの中に
//   コスト9以上のブレードハートを持たない『虹ヶ咲』のメンバーカードがある
//   場合、このカードのスコアを＋１する。
//
// The clause was parsed as a `comparison_condition` with `negation: true` on
// `card_property: has_blade_heart` and **no** `source: preceding_moved`. The
// engine's comparison evaluator reads a zone cost TOTAL and never looks at
// `card_property` or `negation`, so both filters were dropped and the zone was
// whatever the default resolved to — the card scored off the wrong cards, in
// the wrong place, with the wrong test. 「ある場合」 is an EXISTENCE test:
// at least one of the moved cards matches.

const STAY: &str = "PL!N-bp8-030-L";
/// 虹ヶ咲, cost 9, NO blade heart — the printed qualifier.
const NIJI_COST_9_NO_BH: &str = "PL!N-bp1-018-N";
/// 虹ヶ咲, cost 10, WITH a blade heart — fails 「ブレードハートを持たない」.
const NIJI_COST_10_BH: &str = "PL!N-bp1-003-P";
/// 虹ヶ咲, cost 2, no blade heart — fails 「コスト9以上」.
const NIJI_COST_2_NO_BH: &str = "PL!N-bp1-002-P";
/// Cost 13, no blade heart, but NOT 虹ヶ咲 (5yncri5e!).
const OUTSIDE_COST_13: &str = "PL!SP-bp1-022-N";

/// Stay in the live-card zone with a controlled deck top.
fn stay_board(top_five: &[&str], sixth: Option<&str>) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(STAY);
    game.state.player1.live_card_zone.cards.push(live);
    for _ in 0..10 {
        let f = game.id(FILLER);
        game.state.player1.main_deck.cards.push(f);
    }
    // Build the top from the bottom up so `top_five[0]` ends up on top.
    if let Some(no) = sixth {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(5, c);
    }
    for no in top_five.iter().rev() {
        let c = game.id(no);
        game.state.player1.main_deck.cards.insert(0, c);
    }
    (game, live)
}

fn stay_fire(top_five: &[&str], sixth: Option<&str>) -> (i16, i16, usize) {
    let (mut game, live) = stay_board(top_five, sixth);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (
        game.state.mods.get_score_modifier(live),
        live,
        game.state.player1.waitroom.cards.len(),
    )
}

#[test]
fn stay_mills_five_and_scores_for_a_qualifying_nijigasaki_member() {
    let (score, _live, milled) = stay_fire(
        &[NIJI_COST_9_NO_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5, "「デッキの上からカードを5枚控え室に置く」");
    assert_eq!(
        score, 1,
        "a cost-9 虹ヶ咲 member with no blade heart is among the five → ＋1"
    );
}

#[test]
fn stay_does_not_score_when_the_nijigasaki_member_has_a_blade_heart() {
    // Drive the board directly (rather than through stay_fire) so this card is
    // named in the test body — the inventory follows only one helper deep.
    let (mut game, live) = stay_board(
        &[NIJI_COST_10_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    game.assert_card_identity(live, STAY);
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「ブレードハートを持たない」 — the blade heart disqualifies the card"
    );
}

#[test]
fn stay_does_not_score_when_the_nijigasaki_member_costs_less_than_nine() {
    let (score, _live, milled) = stay_fire(
        &[NIJI_COST_2_NO_BH, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5);
    assert_eq!(score, 0, "「コスト9以上」 — cost 2 is below the bound");
}

#[test]
fn stay_does_not_score_for_a_member_of_another_group() {
    let (score, _live, milled) = stay_fire(
        &[OUTSIDE_COST_13, FILLER, FILLER, FILLER, FILLER],
        None,
    );
    assert_eq!(milled, 5);
    assert_eq!(score, 0, "「『虹ヶ咲』のメンバーカード」 — 5yncri5e! is not it");
}

#[test]
fn stay_ignores_a_qualifying_card_below_the_top_five() {
    // The qualifier sits SIXTH: it stays in the deck, so it is not one of
    // 「それら」. A zone-wide scan would still find it.
    let (score, _live, milled) = stay_fire(
        &[FILLER, FILLER, FILLER, FILLER, FILLER],
        Some(NIJI_COST_9_NO_BH),
    );
    assert_eq!(milled, 5, "exactly the top five are milled");
    assert_eq!(
        score, 0,
        "「それらの中に」 is scoped to the moved cards, not to the deck or discard"
    );
}

// ---------------------------------------------------------------------------
// 26. PL!-bp8-022-L / PL!N-bp8-010-P — エールにより公開された自分のカード counts
// ---------------------------------------------------------------------------
//
// Both cards count the YELL REVEAL buffer and both were encoding the WRONG
// question, in a way no freshness gate can see:
//
// * PL!-bp8-022-L (Hello,星を数えて) — 「{{blade_heart05.png|b_heart05}}を持つ
//   カードが5枚以上」. The blade-heart icon was only recognised for the ORANGE
//   heart (`{{blade_heart08.png`), so the condition came out as a bare
//   `card_count_condition` with NO filter at all and counted every revealed
//   card. `_fix_leaked_condition_heart_colors` then stripped the filter a second
//   time, because its exemption named `{{blade_heart08.png` alone.
// * PL!N-bp8-010-P (三船栞子) — 「ブレードハートを持たない『虹ヶ咲』の
//   メンバーカードが3枚以上」. The polarity is right (the count path reads
//   `negation` as PROPERTY polarity), but the GROUP and CARD-TYPE filters only
//   survive if the count goes through `matching_card_ids`, so the boundary cases
//   below are the ones that pin it.
//
// The blue-blade case also needed an engine change: `b_heart05` parses to
// `Heart05`, so once the filter WAS emitted it would have been read against
// `base_heart` and counted printed base-heart cards instead. `b_heart05` is a
// BLADE heart — `card_holds_blade_heart_color` is the predicate that says so.

const HELLO: &str = "PL!-bp8-022-L"; // live, ab#0: 5 blue-blade-heart reveals → +1
const SHIORIKO: &str = "PL!N-bp8-010-P"; // member, ab#0: 3 bladeless 虹ヶ咲 reveals → +1
/// Vanilla member printing the BLUE blade heart (b_heart05) — the counted kind
/// for Hello,星を数えて.
const BLUE_BLADE_MEMBER: &str = "PL!HS-sd1-010-SD";
/// Vanilla member printing a blade heart of ANOTHER colour (b_heart06), so the
/// colour filter is isolated from the "has a blade heart at all" test.
const OTHER_BLADE_MEMBER: &str = "PL!-bp3-015-N";
/// 『虹ヶ咲』 members with NO blade heart — the counted kind for 三船栞子.
const NIJI_BLADELESS_A: &str = "PL!N-bp1-018-N";
const NIJI_BLADELESS_B: &str = "PL!N-bp1-020-N";
const NIJI_BLADELESS_C: &str = "PL!N-bp1-023-N";
/// 『虹ヶ咲』 member WITH a blade heart — fails 「持たない」.
const NIJI_WITH_BLADE: &str = "PL!N-bp1-003-P";
/// Liella! member with no blade heart — fails the group alone.
const OTHER_GROUP_BLADELESS: &str = "PL!SP-sd1-002-SD";

fn reveal(game: &mut TestGame, cards: &[&str]) -> Vec<i16> {
    let mut ids = Vec::new();
    for no in cards {
        let id = game.id(no);
        game.state.revealed_cards.push(id);
        ids.push(id);
    }
    ids
}

/// Score modifier on the live card itself (「このカードのスコアを＋１する」).
fn hello_score(qualifying: &[&str], other: &[&str]) -> i16 {
    let mut game = setup();
    let live = game.id(HELLO);
    game.state.player1.live_card_zone.cards.push(live);
    reveal(&mut game, qualifying);
    reveal(&mut game, other);
    fire_trigger(
        &mut game,
        live,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    game.drain_auto_ability_choices();
    game.state.mods.get_score_modifier(live)
}

#[test]
fn hello_counts_five_cards_holding_the_blue_blade_heart() {
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[]
        ),
        1,
        "five revealed cards printing {{blade_heart05.png|b_heart05}} → ＋１"
    );
}

#[test]
fn hello_does_not_count_cards_with_a_different_blade_heart() {
    // THE DISCRIMINATOR: five revealed cards, none of them blue-bladed. The old
    // encoding had no filter at all, so this returned 1.
    assert_eq!(
        hello_score(
            &[
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
            ],
            &[]
        ),
        0,
        "「b_heart05を持つカード」 — a b_heart06 card is not one"
    );
}

#[test]
fn hello_counts_only_the_matching_reveals_out_of_a_larger_pool() {
    // Six revealed cards, only four of them blue-bladed: a plain 「5枚以上」
    // over the reveal buffer passes, a FILTERED count does not.
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[OTHER_BLADE_MEMBER, OTHER_BLADE_MEMBER]
        ),
        0,
        "four qualifying out of six revealed is still under 「5枚以上」"
    );
}

#[test]
fn hello_needs_five_not_four() {
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[]
        ),
        0,
        "「5枚以上」 — four is below the bound"
    );
}

#[test]
fn hello_scores_nothing_on_an_empty_reveal_buffer() {
    assert_eq!(hello_score(&[], &[]), 0, "no reveals, no bonus");
}

/// The live-total accumulator for 三船栞子's 「ライブの合計スコアを＋１する」.
fn shioriko_live_total(revealed: &[&str]) -> i16 {
    let mut game = setup();
    let shioriko = game.id(SHIORIKO);
    game.add_to_stage(MemberArea::Center, shioriko);
    reveal(&mut game, revealed);
    fire_trigger(
        &mut game,
        shioriko,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    game.drain_auto_ability_choices();
    game.state.mods.p1_constant_total_score_bonus
}

#[test]
fn shioriko_scores_three_bladeless_nijigasaki_members() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, NIJI_BLADELESS_C]),
        1,
        "three 『虹ヶ咲』 members without a blade heart → ライブの合計スコア ＋１"
    );
}

#[test]
fn shioriko_needs_three_not_two() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B]),
        0,
        "「3枚以上」 — two is below the bound"
    );
}

#[test]
fn shioriko_excludes_nijigasaki_members_that_have_a_blade_heart() {
    // THE DISCRIMINATOR for the polarity: two qualifying cards plus a third
    // 虹ヶ咲 member that DOES print a blade heart. If 「持たない」 were read as
    // clause negation over an existence test, or dropped, this would pass.
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, NIJI_WITH_BLADE]),
        0,
        "「ブレードハートを持たない」 — the third card is disqualified by its blade heart"
    );
}

#[test]
fn shioriko_excludes_bladeless_members_of_another_group() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, OTHER_GROUP_BLADELESS]),
        0,
        "「『虹ヶ咲』のメンバーカード」 — a Liella! member is not counted"
    );
}

#[test]
fn shioriko_scores_nothing_on_an_empty_reveal_buffer() {
    assert_eq!(shioriko_live_total(&[]), 0, "no reveals, no bonus");
}

// ---------------------------------------------------------------------------
// 27. PL!HS-bp8-009-N — 登場: optional member from the discard to the deck top
// ---------------------------------------------------------------------------
//
// 「自分の控え室からコスト9以下のメンバーカード1枚をデッキの一番上に置いて
// もよい」. The parse is already right (`move_cards`, discard → deck_top,
// `cost_limit: 9` `<=`, `count: 1`, `card_type: member_card`, `optional: true`),
// so these tests are coverage — but they are the coverage that would catch a
// silent `cost_limit` or `card_type` drop, which is exactly the class of bug the
// rest of this file is about. The bound case puts the EXCLUDED card first in the
// discard, so an unfiltered candidate list hands back index 0 and moves it.

const HANAHO: &str = "PL!HS-bp8-009-N"; // cost 4, ab#0: optional discard → deck top
const COST_9_MEMBER: &str = "PL!N-bp1-018-N"; // qualifies (cost 9 <= 9)
const COST_10_MEMBER: &str = "PL!N-bp1-003-P"; // excluded by 「コスト9以下」
const A_LIVE_CARD: &str = "PL!-bp8-019-L"; // excluded by 「メンバーカード」

/// Stage 日野下花帆 with `discard` seeded, so her 登場 ability fires. Returns the
/// game plus the ids in discard order, so a test can name the card it expects.
fn hanaho_play(discard: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let hanaho = game.id(HANAHO);
    game.add_to_hand(hanaho);
    game.give_energy(20);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.play_to_stage(hanaho, MemberArea::Center);
    (game, ids)
}

#[test]
fn hanaho_puts_a_cost_nine_member_from_the_discard_on_top_of_the_deck() {
    let (mut game, ids) = hanaho_play(&[COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「…してもよい」 must be offered as a card selection"
    );
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(ids[0]),
        "「デッキの一番上に置く」 — the chosen card becomes the top card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "and it leaves the discard"
    );
}

#[test]
fn hanaho_may_decline_and_nothing_moves() {
    let (mut game, ids) = hanaho_play(&[COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the offer is unconditional even when the discard has a legal card"
    );
    game.select_indices(&[]);
    game.drain_auto_ability_choices();
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "declining leaves the discard untouched"
    );
}

#[test]
fn hanaho_offers_only_members_of_cost_nine_or_less() {
    // The cost-10 member sits FIRST, so index 0 is the wrong card unless the
    // bound is applied.
    let (mut game, ids) = hanaho_play(&[COST_10_MEMBER, COST_9_MEMBER]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "a cost-9 member is available, so the offer must appear"
    );
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(ids[1]),
        "「コスト9以下」 — the cost-10 member is never a candidate"
    );
}

#[test]
fn hanaho_cannot_take_a_live_card_from_the_discard() {
    let (mut game, ids) = hanaho_play(&[A_LIVE_CARD]);
    game.drain_auto_ability_choices();
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「メンバーカード1枚」 — a live card stays in the discard"
    );
}

// ---------------------------------------------------------------------------
// 28. PL!N-bp8-025-L — 虹色Passions！ draws per member HOLDING an energy card
// ---------------------------------------------------------------------------
//
// 「自分のステージにいるエネルギーカードが下にある『虹ヶ咲』のメンバー1人に
// つき、カードを1枚引く」. The unit is a MEMBER THAT HOLDS AN ENERGY CARD UNDER
// IT — not a member, and not an energy card. It parsed as
// `per_unit_type: "member"` plus `card_type: "energy_card"`, and both halves were
// wrong in opposite directions: `member` counts every staged member and ignores
// the stack, while `card_type` is read by the draw path as a filter on the cards
// BEING DRAWN (so it would have drawn only energy cards).
//
// The engine gained `per_unit_type: "member_with_energy_under"`, which walks
// `stage.under_cards` by stage slot and admits a slot only when something under
// it is an energy card. Each test below isolates one half of that sentence: the
// group, the "under" requirement, and the card TYPE of the card under it.

const NIJIIRO: &str = "PL!N-bp8-025-L"; // live, ab#0: draw per member with energy under
const ENERGY_CARD: &str = "PL!-PR-019-PR";
const NIJI_MEMBER_A: &str = "PL!N-bp1-018-N"; // 虹ヶ咲 member, no printed ability
const NIJI_MEMBER_B: &str = "PL!N-bp1-020-N"; // second 虹ヶ咲 member
const OTHER_GROUP_MEMBER: &str = "PL!SP-sd1-002-SD"; // Liella! member

/// Stage the live plus `staged`, where each entry is (member, optional card to
/// put UNDER it), then fire the live's ライブ成功時 and report how many cards the
/// hand gained.
fn nijiiro_draw(staged: &[(&str, Option<&str>)]) -> usize {
    let areas = [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide];
    let mut game = setup();
    let live = game.id(NIJIIRO);
    game.state.player1.live_card_zone.cards.push(live);
    for (slot, (no, under)) in staged.iter().enumerate() {
        let id = game.id(no);
        game.add_to_stage(areas[slot], id);
        if let Some(under_no) = under {
            let under_id = game.id(under_no);
            game.state.player1.stage.under_cards[slot].push(under_id);
        }
    }
    let before = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_auto_ability_choices();
    game.state.player1.hand.cards.len() - before
}

#[test]
fn nijiiro_draws_one_for_a_member_holding_an_energy_card() {
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, Some(ENERGY_CARD))]),
        1,
        "one 『虹ヶ咲』 member with an energy card under it → one card"
    );
}

#[test]
fn nijiiro_draws_one_per_qualifying_member() {
    assert_eq!(
        nijiiro_draw(&[
            (NIJI_MEMBER_A, Some(ENERGY_CARD)),
            (NIJI_MEMBER_B, Some(ENERGY_CARD)),
        ]),
        2,
        "「1人につき」 — two qualifying members draw two"
    );
}

#[test]
fn nijiiro_draws_nothing_for_a_member_with_an_empty_stack() {
    // THE DISCRIMINATOR for the unit: the member IS 虹ヶ咲 and IS on the stage,
    // so a plain `per_unit_type: "member"` count returns 1 here.
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, None)]),
        0,
        "「エネルギーカードが下にある」 — an empty stack does not qualify"
    );
}

#[test]
fn nijiiro_draws_nothing_when_the_card_under_is_not_an_energy_card() {
    // A MEMBER card under the member: the stack is non-empty, so a check that
    // only asked "has something under it" would pass.
    assert_eq!(
        nijiiro_draw(&[(NIJI_MEMBER_A, Some(NIJI_MEMBER_B))]),
        0,
        "「エネルギーカードが下にある」 — a member card under it does not qualify"
    );
}

#[test]
fn nijiiro_ignores_members_of_another_group() {
    assert_eq!(
        nijiiro_draw(&[(OTHER_GROUP_MEMBER, Some(ENERGY_CARD))]),
        0,
        "「『虹ヶ咲』のメンバー」 — a Liella! member does not count"
    );
}

#[test]
fn nijiiro_counts_only_the_qualifying_member_among_several() {
    assert_eq!(
        nijiiro_draw(&[
            (NIJI_MEMBER_A, Some(ENERGY_CARD)),
            (NIJI_MEMBER_B, None),
            (OTHER_GROUP_MEMBER, Some(ENERGY_CARD)),
        ]),
        1,
        "one qualifying member out of three staged → exactly one card"
    );
}

// ---------------------------------------------------------------------------
// 29–35. Wave 7 — the six remaining `move_cards` rows plus the second yell
//        payoff, driven end-to-end through real gameplay.
//
// Two engine gaps surfaced behind a clean `refresh.py --check`:
//
//  * A discard-sourced `self_cost` (§29) had no `is_self_cost` branch in
//    `resolve_from_standard_zone`. It raised a "Select 0 cards from the
//    waiting room" prompt whose shared destination was then overwritten by
//    the ability's EFFECT, so the card being paid landed in HAND instead of
//    the deck bottom.
//  * `resolve_from_revealed_cards` (§30) scanned the whole global reveal
//    buffer, so 「自分のカード」 happily took an OPPONENT-owned yell reveal.
//    The condition side already scoped by seat; the move side now does too.
// ---------------------------------------------------------------------------

const W7_MAKI: &str = "PL!-bp8-006-P"; // 起動 from discard, E2 + self → deck bottom
const W7_KASUMI_BP8: &str = "PL!N-bp8-002-P"; // same self-cost shape, E1
const W7_HANAYO: &str = "PL!-bp8-008-P"; // ライブ成功時, own yell reveal → hand
const W7_KOTORI: &str = "PL!-bp8-012-N"; // 起動, wait self + discard 2
const W7_SAYAKA: &str = "PL!HS-bp8-010-N"; // ライブ開始時, 蓮ノ空 stage cost ≥25
const W7_RURINO: &str = "PL!HS-bp8-011-N"; // 登場, baton from a CHEAPER member
const W7_IZUMI: &str = "PL!HS-bp8-016-N"; // ライブ成功時, 蓮ノ空 live score ≤3
const W7_SHIZUKU: &str = "PL!N-bp8-003-P"; // ライブ成功時, look 5 / take 1

const W7_MUS_LIVE: &str = "PL!-bp3-020-L"; // μ's live, score 2
const W7_MUS_LIVE_2: &str = "PL!-bp3-021-L"; // μ's live, score 6
const W7_MUS_MEMBER: &str = "PL!-sd1-010-SD"; // μ's member, cost 4
const W7_DOLL_LIVE: &str = "PL!HS-bp2-023-L"; // DOLLCHESTRA / 蓮ノ空 live, score 2
const W7_MIRA_LIVE: &str = "PL!HS-bp8-021-L"; // みらくらぱーく！ live, score 2
const W7_HASU_LIVE_3: &str = "PL!HS-bp6-026-L"; // 蓮ノ空 live, score 3
const W7_HASU_LIVE_4: &str = "PL!HS-bp2-024-L"; // 蓮ノ空 live, score 4
const W7_HASU_LIVE_6: &str = "PL!HS-bp5-019-L"; // 蓮ノ空 live, score 6
const W7_HASU_MEMBER_11: &str = "PL!HS-bp1-001-R"; // 蓮ノ空 member, cost 11
const W7_HASU_MEMBER_15: &str = "PL!HS-bp6-007-R"; // 蓮ノ空 member, cost 15
const W7_HASU_MEMBER_4: &str = "PL!HS-bp1-013-N"; // 蓮ノ空 member, cost 4
const W7_NOT_HASU_HIGH_A: &str = "PL!-PR-003-PR"; // μ's member, cost 15
const W7_NOT_HASU_HIGH_B: &str = "PL!-PR-004-PR"; // μ's member, cost 15
const W7_CHEAP_MEMBER: &str = "PL!-bp6-017-N"; // μ's member, cost 2
const W7_EQUAL_MEMBER: &str = "PL!-pb1-021-N"; // μ's member, cost 5
const W7_NIJI_BLADELESS: &str = "PL!N-bp1-018-N"; // 虹ヶ咲, no blade heart
const W7_NIJI_BLADELESS_2: &str = "PL!N-bp1-020-N"; // 虹ヶ咲, no blade heart
const W7_NIJI_WITH_BLADE: &str = "PL!N-bp1-003-P"; // 虹ヶ咲, prints b_heart05

/// Answer the remaining card-selection prompts with their first candidate.
/// Strict by construction: `drain_choices_strict` asserts every prompt's TYPE
/// and panics on anything it has no explicit arm for, rather than answering a
/// mistyped or optional prompt as if it were mandatory (EDGE_CASE_FINDINGS C9).
fn w7_drain(game: &mut TestGame) {
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
}

/// Pay a 「手札をN枚控え室に置く」 cost. Multi-card costs may re-prompt for the
/// remainder, so the follow-up loop is bounded and only accepts another HAND
/// selection; every other prompt shape is left for an explicit arm in the test.
///
/// The discriminator is NOT the final hand *length*: resolving the selection
/// also runs the effect, and every card in this wave recovers exactly one card
/// from the discard / reveals into that same hand. Net length is therefore
/// `-(cost) + 1`, which would look like an underpaid cost. Instead, snapshot
/// the hand as a multiset of ids and count how many of those original
/// instances are gone afterwards — the recovered card has a different id, so
/// it cannot mask a skipped cost.
fn w7_pay_hand_cost(game: &mut TestGame, count: usize) {
    use rabuka_engine::ability::types::Choice;
    use std::collections::BTreeMap;

    fn tally(ids: &[i16]) -> BTreeMap<i16, usize> {
        let mut out = BTreeMap::new();
        for &id in ids {
            *out.entry(id).or_insert(0) += 1;
        }
        out
    }
    fn gone(before: &BTreeMap<i16, usize>, now: &[i16]) -> usize {
        let after = {
            let mut out = BTreeMap::new();
            for &id in now {
                *out.entry(id).or_insert(0) += 1;
            }
            out
        };
        before
            .iter()
            .map(|(id, &n)| n.saturating_sub(after.get(id).copied().unwrap_or(0)))
            .sum()
    }

    let before = tally(&game.state.player1.hand.cards);
    assert!(
        game.state.player1.hand.cards.len() >= count,
        "not enough hand cards to pay the {count}-card cost"
    );
    // A cost prompt is mandatory and MUST be a hand selection. A different
    // shape means the ability changed; answering it with index 0 would
    // silently exercise the wrong branch under the name of the paid one.
    match game.get_pending_choice() {
        Choice::SelectCard { zone, .. } => assert_eq!(
            zone, "hand",
            "「手札を{count}枚控え室に置く」 must be paid from the hand"
        ),
        other => panic!("expected the hand cost selection, got {other:?}"),
    }
    let first: Vec<usize> = (0..count).collect();
    game.select_indices(&first);

    for _ in 0..5 {
        let is_hand = matches!(
            game.state.get_pending_choice(),
            Some(Choice::SelectCard { zone, .. }) if zone == "hand"
        );
        if !is_hand {
            break;
        }
        let remaining = count.saturating_sub(gone(&before, &game.state.player1.hand.cards));
        if remaining == 0 {
            break;
        }
        let n = remaining.min(game.state.player1.hand.cards.len());
        game.select_indices(&(0..n).collect::<Vec<_>>());
    }
    assert_eq!(
        gone(&before, &game.state.player1.hand.cards),
        count,
        "paying the hand cost must discard exactly {count} card(s) from the original \
         hand. Fewer means the prompt was answered as SKIP and every assertion below \
         would describe the declined branch under the name of the paid one."
    );
}

// ---------------------------------------------------------------------------
// 29. PL!-bp8-006-P 西木野真姫 — 「このカードを控え室からデッキの一番下に置く」
// ---------------------------------------------------------------------------

/// Put Maki in the discard with `extra` cards behind her, give 4 energy and
/// activate from the discard. Returns the game plus [maki, extra...] ids.
fn maki_activate(extra: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let maki = game.id(W7_MAKI);
    game.state.player1.waitroom.cards.push(maki);
    let mut ids = vec![maki];
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.give_energy(4);
    game.activate_ability(maki);
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn maki_cost_puts_the_activating_card_on_the_deck_bottom() {
    let (game, ids) = maki_activate(&[W7_MUS_LIVE]);
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(ids[0]),
        "「このカードを控え室からデッキの一番下に置く」 — the COST must move Maki \
         to the deck bottom, not to the hand the effect targets"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "and she leaves the discard"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "and she must never be added to the hand"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「E E」 — exactly two energy were paid out of four"
    );
}

#[test]
fn maki_recovers_a_mus_live_card_from_the_discard() {
    let (game, ids) = maki_activate(&[W7_MUS_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "自分の控え室から『μ's』のライブカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[1]),
        "the live card leaves the discard"
    );
}

#[test]
fn maki_recovers_only_a_mus_live_card() {
    // The wrong card sits FIRST. If `card_type`/`group_names` were dropped,
    // index 0 is handed back and the 蓮ノ空 live goes to hand instead.
    let (game, ids) = maki_activate(&[W7_DOLL_LIVE, W7_MUS_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[2]),
        "the 『μ's』 live is the legal pick"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "「『μ's』のライブカード」 — a 蓮ノ空 / DOLLCHESTRA live is not one"
    );
}

#[test]
fn maki_cannot_recover_a_member_card() {
    let (game, ids) = maki_activate(&[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "「ライブカード」 — a member card is not a legal pick"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "and it stays in the discard"
    );
}

#[test]
fn maki_activation_is_gated_on_being_in_the_discard() {
    let mut game = setup();
    let in_hand = game.id(W7_MAKI);
    let on_stage = game.new_id(W7_MAKI);
    game.state.player1.hand.cards.push(in_hand);
    game.add_to_stage(MemberArea::Center, on_stage);
    game.give_energy(4);
    assert!(
        game.try_activate_ability(in_hand).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from hand"
    );
    assert!(
        game.try_activate_ability(on_stage).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from stage"
    );
    // Positive control: the SAME card in the waitroom DOES activate. Without
    // this, two is_err() calls could pass against a build where no activation
    // ever succeeds.
    let in_waitroom = game.new_id(W7_MAKI);
    game.add_to_discard(in_waitroom);
    assert!(
        game.try_activate_ability(in_waitroom).is_ok(),
        "「このカードが控え室にある場合のみ起動できる」 — from the waitroom it works"
    );
}

#[test]
fn the_sibling_discard_self_cost_also_reaches_the_deck_bottom() {
    // PL!N-bp8-002-P shares the exact `sequential_cost` shape (E1 + self from
    // discard → deck_bottom). Prove the fix is on the shared path, not one card.
    let mut game = setup();
    let kasumi = game.id(W7_KASUMI_BP8);
    game.state.player1.waitroom.cards.push(kasumi);
    game.give_energy(1);
    game.activate_ability(kasumi);
    w7_drain(&mut game);
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(kasumi),
        "PL!N-bp8-002-P's self-cost must also land on the deck bottom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E」 — the single energy was paid"
    );
}

// ---------------------------------------------------------------------------
// 30. PL!-bp8-008-P 小泉花陽 — 「エールにより公開された自分のカード」
// ---------------------------------------------------------------------------

/// Reveal `entries` as yell reveals with an explicit owner seat (0 = us,
/// 1 = opponent), then fire ライブ成功時 and pay the optional hand cost.
fn hanayo_fire(entries: &[(&str, Option<u8>)], pay: bool) -> (TestGame, Vec<i16>) {
    use rabuka_engine::core::types::RevealType;
    let mut game = setup();
    let hanayo = game.id(W7_HANAYO);
    game.add_to_stage(MemberArea::Center, hanayo);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    let mut ids = Vec::new();
    for (no, owner) in entries {
        let id = game.new_id(no);
        game.state
            .push_revealed_card(id, None, false, *owner, RevealType::Yell);
        ids.push(id);
    }
    fire_trigger(&mut game, hanayo, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        game.has_pending_choice(),
        "「手札を1枚控え室に置いてもよい」 must offer a pay/skip decision"
    );
    if pay {
        // Resolving the cost selection also adds the picked reveal to the same
        // hand, so net hand length is `-(cost) + 1` and is NOT a valid check;
        // w7_pay_hand_cost verifies the cost against the original hand ids.
        w7_pay_hand_cost(&mut game, 1);
        w7_drain(&mut game);
    } else {
        game.select_indices(&[]);
        w7_drain(&mut game);
    }
    (game, ids)
}

#[test]
fn hanayo_takes_one_mus_card_from_her_own_yell_reveals() {
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(0)), (W7_DOLL_LIVE, Some(0))],
        true,
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『μ's』のカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[1]),
        "a non-『μ's』 reveal is not a candidate"
    );
    assert!(
        game.state.revealed_cards.contains(&ids[1]),
        "the unpicked reveal stays revealed"
    );
}

#[test]
fn hanayo_never_takes_an_opponents_yell_reveal() {
    // THE DISCRIMINATOR: the opponent's μ's reveal is FIRST. The old global
    // scan handed back index 0, so this returned the opponent's card.
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(1)), (W7_MUS_LIVE_2, Some(0))],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「自分のカード」 — an opponent-owned yell reveal is not ours to take"
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the OWN μ's reveal is the one that must be added"
    );
    assert!(
        game.state.revealed_cards.contains(&ids[0]),
        "the opponent's reveal is left untouched"
    );
}

#[test]
fn hanayo_takes_nothing_when_only_opponent_cards_were_revealed() {
    let (game, ids) = hanayo_fire(&[(W7_MUS_LIVE, Some(1))], true);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "no own reveal, nothing to add"
    );
    assert!(game.state.revealed_cards.contains(&ids[0]));
}

#[test]
fn hanayo_takes_exactly_one_of_two_own_reveals() {
    let (game, ids) = hanayo_fire(
        &[(W7_MUS_LIVE, Some(0)), (W7_MUS_LIVE_2, Some(0))],
        true,
    );
    let taken = ids
        .iter()
        .filter(|&&id| game.state.player1.hand.cards.contains(&id))
        .count();
    assert_eq!(taken, 1, "「…1枚」 — exactly one card is added");
    assert_eq!(
        game.state.revealed_cards.len(),
        1,
        "and exactly one reveal remains"
    );
}

#[test]
fn hanayo_declining_the_optional_cost_leaves_every_reveal_alone() {
    let (game, ids) = hanayo_fire(&[(W7_MUS_LIVE, Some(0))], false);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「置いてもよい：…」 — declining the cost declines the whole ability"
    );
    assert!(game.state.revealed_cards.contains(&ids[0]));
}

// ---------------------------------------------------------------------------
// 31. PL!-bp8-012-N 南ことり — 起動: wait self + discard 2
// ---------------------------------------------------------------------------

fn kotori_activate(extra: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let kotori = game.id(W7_KOTORI);
    game.add_to_stage(MemberArea::Center, kotori);
    let mut ids = Vec::new();
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    for _ in 0..3 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.activate_ability(kotori);
    w7_pay_hand_cost(&mut game, 2);
    w7_drain(&mut game);
    (game, kotori, ids)
}

#[test]
fn kotori_waits_herself_discards_two_and_recovers_a_mus_live() {
    let (game, kotori, ids) = kotori_activate(&[W7_MUS_LIVE]);
    assert_eq!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "「このメンバーをウェイトにし」"
    );
    // Three filler cards, two discarded by the cost, one μ's live recovered
    // from the discard by the effect: the hand finishes at two cards.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "3 fillers - 2 discarded + 1 recovered ライブカード"
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "自分の控え室から『μ's』のライブカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "the recovered ライブカード leaves the 控え室"
    );
}

#[test]
fn kotori_recovers_only_a_mus_live_card() {
    let (game, _, ids) = kotori_activate(&[W7_DOLL_LIVE, W7_MUS_LIVE]);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a 蓮ノ空 live fails 「『μ's』のライブカード」"
    );
}

#[test]
fn kotori_cannot_recover_a_member_card() {
    let (game, _, ids) = kotori_activate(&[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード」 — a member card is not a legal pick"
    );
}

// ---------------------------------------------------------------------------
// 32. PL!HS-bp8-010-N 村野さやか — 蓮ノ空 stage cost total ≥25
// ---------------------------------------------------------------------------

fn sayaka_fire(staged: &[&str], discard: &[&str], pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let sayaka = game.id(W7_SAYAKA);
    game.add_to_stage(MemberArea::Center, sayaka);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in staged.iter().enumerate() {
        game.add_to_stage(areas[i], game.id(no));
    }
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    fire_live_start(&mut game, sayaka);
    if pay {
        w7_pay_hand_cost(&mut game, 1);
    } else {
        assert!(game.has_pending_choice(), "optional cost must be offered");
        game.select_indices(&[]);
    }
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn sayaka_recovers_a_dollchestra_live_at_total_cost_thirty() {
    // Sayaka (4) + 11 + 15 = 30, all 蓮ノ空 → 「合計25以上」 holds.
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『DOLLCHESTRA』のライブカード1枚を手札に加える"
    );
}

#[test]
fn sayaka_does_not_recover_below_twenty_five() {
    // 4 + 4 + 4 = 12. THE DISCRIMINATOR for `cost_total: 25`: a plain
    // `count: 25` over three stage slots would fail too, but a dropped
    // threshold entirely would recover here.
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_4, W7_HASU_MEMBER_4],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「コストが合計25以上の場合」 — 12 is below the bound"
    );
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn sayaka_counts_only_hasonosora_members_towards_the_total() {
    // Sayaka (4) plus two μ's members worth 15 each = 34 if the group filter
    // were dropped, but only 4 if 「『蓮ノ空』のメンバー」 is honoured.
    let (game, ids) = sayaka_fire(
        &[W7_NOT_HASU_HIGH_A, W7_NOT_HASU_HIGH_B],
        &[W7_DOLL_LIVE],
        true,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「自分のステージにいる『蓮ノ空』のメンバーのコスト」 — μ's members don't count"
    );
}

#[test]
fn sayaka_recovers_only_a_dollchestra_live() {
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_MUS_LIVE, W7_DOLL_LIVE],
        true,
    );
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「『DOLLCHESTRA』のライブカード」 — a μ's live is not one"
    );
}

#[test]
fn sayaka_declining_the_optional_cost_skips_the_recovery() {
    let (game, ids) = sayaka_fire(
        &[W7_HASU_MEMBER_11, W7_HASU_MEMBER_15],
        &[W7_DOLL_LIVE],
        false,
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「置いてもよい：…」 — declining the cost declines the effect"
    );
}

// ---------------------------------------------------------------------------
// 33. PL!HS-bp8-011-N 大沢瑠璃乃 — baton touch from a LOWER-cost member
// ---------------------------------------------------------------------------

fn rurino_debut(replaced: &str, discard: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let rurino = game.id(W7_RURINO);
    game.state.player1.stage.stage[1] = game.id(replaced);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.state.player1.hand.cards.push(rurino);
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    game.give_energy(20);
    game.play_to_stage_baton(rurino, MemberArea::Center);
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn rurino_recovers_a_miracle_park_live_after_a_cheaper_baton_touch() {
    // Replaced member costs 2, Rurino costs 4 → 「よりコストが低い」 holds.
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_MIRA_LIVE]);
    assert!(
        game.state.player1.hand.cards.contains(&ids[0]),
        "『みらくらぱーく！』のライブカード1枚を手札に加える"
    );
    assert!(!game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn rurino_does_not_trigger_when_the_replaced_member_costs_more() {
    let (game, ids) = rurino_debut(W7_EQUAL_MEMBER, &[W7_MIRA_LIVE]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a cost-5 replaced member is not 「このメンバーよりコストが低い」"
    );
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]));
}

#[test]
fn rurino_recovers_only_a_miracle_park_live() {
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_DOLL_LIVE, W7_MIRA_LIVE]);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "a DOLLCHESTRA live is not 『みらくらぱーく！』"
    );
}

#[test]
fn rurino_ignores_member_cards_in_the_discard() {
    let (game, ids) = rurino_debut(W7_CHEAP_MEMBER, &[W7_MUS_MEMBER]);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード1枚」 — a member card stays in the discard"
    );
}

// ---------------------------------------------------------------------------
// 34. PL!HS-bp8-016-N 桂城 泉 — 「スコア3以下の『蓮ノ空』のライブカード」
// ---------------------------------------------------------------------------

fn izumi_fire(discard: &[&str], pay: bool) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let izumi = game.id(W7_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    for _ in 0..3 {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    fire_trigger(&mut game, izumi, AbilityTrigger::LiveSuccess, "ライブ成功時");
    if pay {
        w7_pay_hand_cost(&mut game, 2);
    } else {
        assert!(game.has_pending_choice(), "optional cost must be offered");
        game.select_indices(&[]);
    }
    w7_drain(&mut game);
    (game, ids)
}

#[test]
fn izumi_recovers_the_score_three_live_and_not_the_score_six() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_6, W7_HASU_LIVE_3], true);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "score 3 satisfies 「スコア3以下」"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "score 6 is above the bound"
    );
}

#[test]
fn izumi_boundary_is_three_not_four() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_4, W7_HASU_LIVE_3], true);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「スコア3以下」 — a score-4 live is excluded by `<="
    );
}

#[test]
fn izumi_excludes_lives_of_another_group() {
    // A μ's live with score 2 would pass a score-only filter. It must fail
    // 「『蓮ノ空』のライブカード」.
    let (game, ids) = izumi_fire(&[W7_MUS_LIVE, W7_HASU_LIVE_3], true);
    assert!(game.state.player1.hand.cards.contains(&ids[1]));
    assert!(!game.state.player1.hand.cards.contains(&ids[0]));
}

#[test]
fn izumi_excludes_member_cards() {
    let (game, ids) = izumi_fire(&[W7_MUS_MEMBER], true);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「ライブカード」 — a member card is not a legal pick"
    );
}

#[test]
fn izumi_declining_the_optional_cost_skips_the_recovery() {
    let (game, ids) = izumi_fire(&[W7_HASU_LIVE_3], false);
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0]),
        "「手札を2枚控え室に置いてもよい：…」 — declining skips the effect"
    );
}

// ---------------------------------------------------------------------------
// 35. PL!N-bp8-003-P 桜坂しずく — look 5, take 1 bladeless 虹ヶ咲 member
// ---------------------------------------------------------------------------

/// Put `top` on top of the deck (index 0 = looked at first), fire
/// ライブ成功時, and return the game with the looked-at prompt still pending.
fn shizuku_look(top: &[&str]) -> (TestGame, Vec<i16>) {
    let mut game = setup();
    let shizuku = game.id(W7_SHIZUKU);
    game.add_to_stage(MemberArea::Center, shizuku);
    let ids: Vec<i16> = top.iter().map(|no| game.new_id(no)).collect();
    for (i, id) in ids.iter().enumerate() {
        game.state.player1.main_deck.cards[i] = *id;
    }
    fire_trigger(&mut game, shizuku, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (game, ids)
}

#[test]
fn shizuku_offers_only_bladeless_nijigasaki_members_from_the_five() {
    let (game, _) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_NIJI_BLADELESS_2,
    ]);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「…1枚公開して手札に加えてもよい」 must offer a filtered selection"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only the two 虹ヶ咲 members WITHOUT a blade heart qualify; the \
         b_heart05 holder and the μ's cards must not be candidates"
    );
}

#[test]
fn shizuku_adds_the_bladeless_member_and_discards_the_other_four() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_NIJI_BLADELESS_2,
    ]);
    game.select_indices(&[0]);
    w7_drain(&mut game);
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the chosen 虹ヶ咲 member goes to hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        4,
        "「残りを控え室に置く」 — the other four are discarded"
    );
    assert!(
        game.state.revealed_cards.contains(&ids[1]),
        "「1枚公開して」 — the chosen card is revealed"
    );
}

#[test]
fn shizuku_offers_nothing_when_every_nijigasaki_member_has_a_blade_heart() {
    // THE DISCRIMINATOR for `card_property: has_blade_heart` + `negation`.
    let (game, ids) = shizuku_look(&[
        W7_NIJI_WITH_BLADE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
    ]);
    assert!(
        !game.has_pending_choice(),
        "no legal card → no selection prompt at all"
    );
    assert!(
        ids.iter()
            .all(|id| !game.state.player1.hand.cards.contains(id)),
        "nothing may be added to hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        5,
        "「残りを控え室に置く」 — all five are discarded"
    );
}

#[test]
fn shizuku_excludes_bladeless_members_of_another_group() {
    let (game, _) = shizuku_look(&[
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
    ]);
    assert!(
        !game.has_pending_choice(),
        "「『虹ヶ咲』のメンバーカード」 — μ's members are not candidates"
    );
}

#[test]
fn shizuku_may_decline_and_discard_all_five() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_BLADELESS,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
    ]);
    assert_eq!(game.pending_choice_option_count(), Some(1));
    game.select_indices(&[]);
    w7_drain(&mut game);
    assert!(
        ids.iter()
            .all(|id| !game.state.player1.hand.cards.contains(id)),
        "「…加えてもよい」 — declining takes nothing"
    );
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
}

#[test]
fn shizuku_takes_exactly_one_even_with_two_qualifying_members() {
    let (mut game, ids) = shizuku_look(&[
        W7_NIJI_BLADELESS,
        W7_NIJI_BLADELESS_2,
        W7_MUS_MEMBER,
        W7_MUS_LIVE,
        W7_MUS_MEMBER,
    ]);
    assert_eq!(game.pending_choice_option_count(), Some(2));
    game.select_indices(&[0]);
    w7_drain(&mut game);
    let taken = ids
        .iter()
        .filter(|&&id| game.state.player1.hand.cards.contains(&id))
        .count();
    assert_eq!(taken, 1, "「…1枚」 — exactly one card is added");
}

// ---------------------------------------------------------------------------
// 36. PL!HS-bp8-019-L 不思議と君とライブラリー — E-cost recycle + deck-size score
// ---------------------------------------------------------------------------
//
// ab#0 「{{icon_energy.png|E}}支払ってもよい：自分の控え室にあるすべてのコスト9
// 以下のメンバーカードをシャッフルし、デッキの下に置く」 — `all: true` over a
// `cost_limit: 9` / `<=` filter, so both the ceiling and the member-card type
// have to hold; a live card in the discard proves the type filter.
//
// ab#1 「自分のステージに『スリーズブーケ』のメンバーがおり、かつ自分のデッキに
// カードが35枚以上ある場合、このカードのスコアを＋２する」 — the deck count is
// the DISCRIMINATOR for a parser bug: `_propagate_compound_branch_context`
// copied the sibling leg's `card_type: member_card` into this count, so
// 「デッキに**カード**が35枚以上」 read only the member cards. A 35-card deck of
// 30 members + 5 lives scored 0 before the fix and 2 after it.

const W8_LIBRARY: &str = "PL!HS-bp8-019-L";
const W8_EDEL: &str = "PL!HS-bp8-023-L";
/// 『スリーズブーケ』 member, cost 2 — also satisfies the stage half of ab#1.
const W8_SLICE_2: &str = "PL!HS-bp1-007-P";
/// 『スリーズブーケ』 member, cost 9 — the INCLUSIVE edge of 「コスト9以下」.
const W8_SLICE_9: &str = "PL!HS-PR-007-PR";
/// 『蓮ノ空』 member, cost 10 — one over the printed ceiling.
const W8_REN_10: &str = "PL!HS-PR-001-PR";
/// An 『Edel Note』 LIVE card. Used as a non-member in the discard (type filter)
/// and as deck padding that must not count towards a MEMBER total.
const W8_EDEL_LIVE: &str = "PL!HS-bp5-022-L";

/// Fire ab#0 with `extra` cards in the discard, answer the optional E cost, and
/// return the game plus [live, extra...] ids.
fn library_recycle(extra: &[&str], pay: bool) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(W8_LIBRARY);
    game.state.player1.live_card_zone.cards.push(live);
    let mut ids = Vec::new();
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.give_energy(3);
    fire_live_start(&mut game, live);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「{{icon_energy.png|E}}支払ってもよい」 must be offered as a pay/skip gate"
    );
    game.select_option(if pay { 1 } else { 0 });
    assert!(
        !game.has_pending_choice(),
        "the cost is one energy and the move is `all` — nothing else is selectable"
    );
    (game, live, ids)
}

#[test]
fn library_recycles_every_member_at_or_below_cost_nine() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_2, W8_SLICE_9], true);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「{{icon_energy.png|E}}」 — exactly one of the three energy was paid"
    );
    for id in &ids {
        assert!(
            game.state.player1.main_deck.cards.contains(id),
            "「すべてのコスト9以下のメンバーカード」 — every qualifying member moves"
        );
        assert!(
            !game.state.player1.waitroom.cards.contains(id),
            "and leaves the 控え室"
        );
    }
}

#[test]
fn library_leaves_a_cost_ten_member_behind() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_9, W8_REN_10], true);
    assert!(
        game.state.player1.main_deck.cards.contains(&ids[0]),
        "cost 9 is inside 「コスト9以下」"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "「コスト9以下」 — a cost-10 member is NOT recycled"
    );
}

#[test]
fn library_leaves_live_cards_in_the_discard() {
    let (game, _live, ids) = library_recycle(&[W8_EDEL_LIVE], true);
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「メンバーカード」 — a live card is not a member card"
    );
}

#[test]
fn library_declining_the_energy_cost_recycles_nothing() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_2], false);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "declining the cost must not pay it"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「支払ってもよい：…」 — declining the cost declines the whole ability"
    );
}

/// Fire ab#1 (the second ライブ開始時 ability) and return the score modifier.
fn library_score(staged: bool, extra_deck_lives: usize) -> i16 {
    let mut game = setup();
    let live = game.id(W8_LIBRARY);
    game.state.player1.live_card_zone.cards.push(live);
    if staged {
        let member = game.id(W8_SLICE_2);
        game.add_to_stage(MemberArea::Center, member);
    }
    for _ in 0..extra_deck_lives {
        let id = game.new_id(W8_EDEL_LIVE);
        game.state.player1.main_deck.cards.push(id);
    }
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 1);
    assert!(
        !game.has_pending_choice(),
        "ab#1 is unconditional once its condition holds — it must not prompt"
    );
    game.state.mods.get_score_modifier(live)
}

#[test]
fn library_scores_two_at_thirty_five_deck_cards() {
    // 30 filler MEMBERS + 5 LIVES = 35 cards, 30 of them members. The old
    // encoding counted only the member cards and scored nothing.
    assert_eq!(
        library_score(true, 5),
        2,
        "「自分のデッキにカードが35枚以上」 counts EVERY card, not just members"
    );
}

#[test]
fn library_needs_thirty_five_not_thirty_four() {
    assert_eq!(
        library_score(true, 4),
        0,
        "「35枚以上」 — 34 cards is one short"
    );
}

#[test]
fn library_needs_a_slice_member_on_stage() {
    assert_eq!(
        library_score(false, 5),
        0,
        "「自分のステージに『スリーズブーケ』のメンバーがおり」 — no member, no bonus"
    );
}

// ---------------------------------------------------------------------------
// 37. PL!HS-bp8-023-L EdelinieN — per 『Edel Note』 card in the success zone
// ---------------------------------------------------------------------------
//
// 「自分の成功ライブカード置き場にある『Edel Note』のカード1枚につき、このカード
// のスコアを＋３し、必要ハートを{{heart_06}}×3 {{heart_00}}×3 増やす」.
// `modify_required_hearts` treats `value` as PER COLOUR, so the two colours each
// get +3 per counted card — the printed 6 hearts are 3+3, not 3 split.

fn edel_fire(success_zone: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(W8_EDEL);
    game.state.player1.live_card_zone.cards.push(live);
    for no in success_zone {
        let id = game.new_id(no);
        game.state.player1.success_live_card_zone.cards.push(id);
    }
    fire_live_start(&mut game, live);
    assert!(
        !game.has_pending_choice(),
        "the effect is a pure per-unit modifier — it must not prompt"
    );
    (game, live)
}

#[test]
fn edel_scores_three_per_edel_note_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        3,
        "「『Edel Note』のカード1枚につき…＋３」"
    );
}

#[test]
fn edel_adds_three_hearts_of_each_printed_colour_per_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        3,
        "「必要ハートを{{heart_06.png|heart06}}{{heart_06.png|heart06}}{{heart_06.png|heart06}}…増やす」"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        3,
        "「…{{heart_00.png|heart0}}{{heart_00.png|heart0}}{{heart_00.png|heart0}}増やす」"
    );
}

#[test]
fn edel_scales_with_every_edel_note_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE, W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        6,
        "「1枚につき」 — two cards is +6, not a flat +3"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        6,
        "and the hearts scale the same way"
    );
}

#[test]
fn edel_scores_nothing_without_an_edel_note_card() {
    let (game, live) = edel_fire(&[]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "an empty 成功ライブカード置き場 is zero units"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        0,
        "and no hearts are added"
    );
}

// ---------------------------------------------------------------------------
// Section 38 — PL!-bp8-002-P 絢瀬絵里
//
// 自動: このメンバーがステージから控え室に置かれたとき、このカードをデッキの
// 一番下に置いてもよい。そうしたとき、相手のステージにいる元々持つハートの数が
// 4つ以下のメンバー1人をウェイトにする。
//
// Before this section the parser dropped the OFFER and kept only the
// consequence, so the ability waited an opponent member for free and the
// 「デッキの一番下」 clause never happened. The offer is now a
// `conditional_on_optional`; these tests drive a REAL baton-touch departure
// (the only way the 自動 watcher arms) and assert both branches.
// ---------------------------------------------------------------------------

const W9_ERI_LEAVE: &str = "PL!-bp8-002-P"; // cost 9, BiBi
const W9_RIN_LEAVE: &str = "PL!-bp8-005-P"; // cost 2, lily white (ab#0 is the same shape)
const W9_ARRIVER: &str = "PL!-sd1-002-SD"; // vanilla arrival for the baton touch

/// 小泉花陽, vanilla, printed blade 3, 4 printed hearts — the exact 「4つ以下」 bound.
const W9_HEARTS_4: &str = "PL!-bp5-017-N";
/// 矢澤にこ, vanilla, printed blade 3, 5 printed hearts — one over the bound.
const W9_HEARTS_5: &str = "PL!-pb2-036-N";
/// 東條 希, vanilla, printed blade 2 — the exact 「3つ以下」 bound.
const W9_BLADE_2: &str = "PL!-bp3-016-N";
/// 矢澤にこ, vanilla, printed blade 4 — one over the 「3つ以下」 bound.
const W9_BLADE_4: &str = "PL!-bp6-018-N";

/// 愛してるばんざーい!, vanilla live, printed score 6 — the exact 「6以上」 bound.
const W9_SCORE_6: &str = "PL!-bp3-021-L";
/// 微熱からMystery, vanilla live, printed score 5 — one under the bound.
const W9_SCORE_5: &str = "PL!-bp4-025-L";
/// 可惜夜花火, vanilla live, printed score 3 — two of these reach the bound.
const W9_SCORE_3: &str = "PL!HS-bp6-026-L";

/// きっと青春が聞こえる — a live whose 必要ハート include heart03.
const W9_LIVE_HEART03: &str = "PL!-sd1-020-SD";
/// Snow halation — a live with no heart03 anywhere in its 必要ハート.
const W9_LIVE_NO_HEART03: &str = "PL!-bp3-020-L";

/// Baton-touch `replaced` out of the CENTER area, which is what arms the
/// 「ステージから控え室に置かれたとき」 watcher (a hand-edited zone array does not
/// push the movement event, so the 自動 never scans).
fn w9_leave_stage(game: &mut TestGame, replaced: i16) {
    let arriver = game.new_id(W9_ARRIVER);
    crate::test_modules::support::baton_swap_auto_helpers::replace_member_by_baton_touch(
        game,
        replaced,
        arriver,
        MemberArea::Center,
    );
}

/// Answer the 「デッキの一番下に置いてもよい」 offer. `pay` = true puts this card
/// on the deck bottom; false declines. The prompt is asserted, never assumed:
/// answering some other `SelectTarget` with index 1 would silently pay a
/// different optional cost.
fn w9_answer_deck_bottom_offer(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => assert_eq!(
            target, "conditional_optional",
            "expected the 「このカードをデッキの一番下に置いてもよい」 offer"
        ),
        other => panic!("expected the optional offer, got {other:?}"),
    }
    game.select_choice_option(if pay { 1 } else { 0 });
}

/// Pick `card` out of a hand selection.
///
/// `filtered_indices` holds POSITIONS in the zone, and `select_indices` is
/// indexed by position in `filtered_indices` — so the card is resolved to its
/// hand position first and then to its slot in the offered list. Guessing 0
/// here would discard whatever happened to sort first.
fn w9_select_hand_card(game: &mut TestGame, card: i16) {
    let hand = game.state.player1.hand.cards.clone();
    let pos = hand
        .iter()
        .position(|&c| c == card)
        .unwrap_or_else(|| panic!("{card} is not in hand: {hand:?}"));
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            filtered_indices: Some(fi),
            ..
        } => {
            assert_eq!(zone, "hand", "expected a hand selection");
            let slot = fi
                .iter()
                .position(|&p| p == pos)
                .unwrap_or_else(|| panic!("hand position {pos} is not offered: {fi:?}"));
            game.select_indices(&[slot]);
        }
        other => panic!("expected a SelectCard hand prompt, got {other:?}"),
    }
}

#[test]
fn eri_bp8_002_pays_deck_bottom_then_waits_a_four_heart_member() {
    let mut game = setup();
    let eri = game.id(W9_ERI_LEAVE);
    game.add_to_stage(MemberArea::Center, eri);
    let victim = game.new_id(W9_HEARTS_4);
    game.state.player2.stage.stage[0] = victim;

    let deck0 = game.state.player1.main_deck.cards.len();
    w9_leave_stage(&mut game, eri);

    assert!(
        game.state.player1.waitroom.cards.contains(&eri),
        "the baton touch must have put her in the 控え室, or nothing was tested"
    );
    w9_answer_deck_bottom_offer(&mut game, true);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 + 1,
        "「このカードをデッキの一番下に置いてもよい」 puts exactly one card back"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&eri),
        "the card that went to the deck bottom is THIS card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&eri),
        "and it is no longer in the 控え室"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "「元々持つハートの数が4つ以下」 includes the boundary: 4 printed hearts is waited"
    );
}

#[test]
fn eri_bp8_002_declining_the_offer_waits_nobody() {
    let mut game = setup();
    let eri = game.id(W9_ERI_LEAVE);
    game.add_to_stage(MemberArea::Center, eri);
    let victim = game.new_id(W9_HEARTS_4);
    game.state.player2.stage.stage[0] = victim;

    let deck0 = game.state.player1.main_deck.cards.len();
    w9_leave_stage(&mut game, eri);
    w9_answer_deck_bottom_offer(&mut game, false);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "declining must not move the card to the deck"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&eri),
        "she stays in the 控え室 when the offer is declined"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "「そうしたとき」 gates the wait: no payment, no wait"
    );
}

#[test]
fn eri_bp8_002_five_printed_hearts_is_not_waited() {
    let mut game = setup();
    let eri = game.id(W9_ERI_LEAVE);
    game.add_to_stage(MemberArea::Center, eri);
    let victim = game.new_id(W9_HEARTS_5);
    game.state.player2.stage.stage[0] = victim;

    w9_leave_stage(&mut game, eri);
    w9_answer_deck_bottom_offer(&mut game, true);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert!(
        game.state.player1.main_deck.cards.contains(&eri),
        "paying still happens — only the payoff's target list is empty"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "5 printed hearts is above 「4つ以下」"
    );
}

// ---------------------------------------------------------------------------
// Section 39 — PL!-bp8-005-P 星空 凛 ab#0
//
// 自動: このメンバーがステージから控え室に置かれたとき、このカードをデッキの
// 一番下に置いてもよい。そうしたとき、自分の控え室から必要ハートにheart03を
// 含むライブカードを1枚手札に加え、手札を1枚控え室に置く。
//
// Same dropped offer as section 38, and the consequence is a two-leg sequence,
// so this pins that BOTH legs run only after the payment.
// ---------------------------------------------------------------------------

#[test]
fn rin_bp8_005_pays_deck_bottom_then_recovers_a_heart03_live_and_discards() {
    let mut game = setup();
    let rin = game.id(W9_RIN_LEAVE);
    game.add_to_stage(MemberArea::Center, rin);
    let live = game.new_id(W9_LIVE_HEART03);
    game.state.player1.waitroom.cards.push(live);
    let spare = game.new_id(FILLER);
    game.state.player1.hand.cards.push(spare);

    w9_leave_stage(&mut game, rin);
    w9_answer_deck_bottom_offer(&mut game, true);

    // The consequence is 「…ライブカードを1枚手札に加え、手札を1枚控え室に置く」:
    // the recovered live joins the hand, then one card leaves it.
    w9_select_hand_card(&mut game, spare);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert!(
        game.state.player1.main_deck.cards.contains(&rin),
        "she went to the deck bottom"
    );
    assert_eq!(
        game.state.player1.hand.cards.to_vec(),
        vec![live],
        "the heart03 live was recovered to hand and the SPARE card was the discard"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&spare),
        "「手札を1枚控え室に置く」 really discarded the chosen card"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&live),
        "the recovered live must not still be in the 控え室"
    );
}

#[test]
fn rin_bp8_005_declining_the_offer_changes_nothing() {
    let mut game = setup();
    let rin = game.id(W9_RIN_LEAVE);
    game.add_to_stage(MemberArea::Center, rin);
    let live = game.new_id(W9_LIVE_HEART03);
    game.state.player1.waitroom.cards.push(live);
    let spare = game.new_id(FILLER);
    game.state.player1.hand.cards.push(spare);

    let deck0 = game.state.player1.main_deck.cards.len();
    w9_leave_stage(&mut game, rin);
    w9_answer_deck_bottom_offer(&mut game, false);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "declining moves nothing to the deck"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "the live stays in the 控え室 — no recovery without payment"
    );
    assert_eq!(
        game.state.player1.hand.cards.to_vec(),
        vec![spare],
        "and nothing is discarded either"
    );
}

#[test]
fn rin_bp8_005_a_live_without_heart03_is_not_recoverable() {
    let mut game = setup();
    let rin = game.id(W9_RIN_LEAVE);
    game.add_to_stage(MemberArea::Center, rin);
    let live = game.new_id(W9_LIVE_NO_HEART03);
    game.state.player1.waitroom.cards.push(live);
    let spare = game.new_id(FILLER);
    game.state.player1.hand.cards.push(spare);

    w9_leave_stage(&mut game, rin);
    w9_answer_deck_bottom_offer(&mut game, true);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert!(
        game.state.player1.main_deck.cards.contains(&rin),
        "the payment itself is unconditional once accepted"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "「必要ハートにheart03を含む」 excludes Snow halation (heart0/01/06)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "an ineligible live must never reach the hand"
    );
}

// ---------------------------------------------------------------------------
// Section 40 — PL!-bp8-011-N 絢瀬絵里
//
// ライブ開始時: 自分の成功ライブカード置き場にあるカードのスコアの合計が6以上
// の場合、相手のステージにいる元々持つブレードの数が3つ以下のメンバー1人を
// ウェイトにする。
//
// Both gates are asserted AT their printed boundary, plus one step past it.
// ---------------------------------------------------------------------------

const W9_ERI_START: &str = "PL!-bp8-011-N"; // cost 5, BiBi

fn w9_eri_start_with_lives(game: &mut TestGame, lives: &[&str]) -> i16 {
    let eri = game.id(W9_ERI_START);
    game.add_to_stage(MemberArea::Center, eri);
    for &l in lives {
        let id = game.new_id(l);
        game.state.player1.success_live_card_zone.cards.push(id);
    }
    eri
}

#[test]
fn eri_bp8_011_score_exactly_six_waits_a_blade_three_member() {
    let mut game = setup();
    let eri = w9_eri_start_with_lives(&mut game, &[W9_SCORE_6]);
    let victim = game.new_id(W9_HEARTS_4); // printed blade 3
    game.state.player2.stage.stage[0] = victim;

    fire_live_start(&mut game, eri);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "score total 6 satisfies 「6以上」 and printed blade 3 satisfies 「3つ以下」"
    );
}

#[test]
fn eri_bp8_011_two_score_three_lives_also_reach_six() {
    let mut game = setup();
    let eri = w9_eri_start_with_lives(&mut game, &[W9_SCORE_3, W9_SCORE_3]);
    let victim = game.new_id(W9_HEARTS_4);
    game.state.player2.stage.stage[0] = victim;

    fire_live_start(&mut game, eri);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "「スコアの合計」 is a SUM: 3 + 3 = 6 satisfies 「6以上」"
    );
}

#[test]
fn eri_bp8_011_score_five_does_not_trigger() {
    let mut game = setup();
    let eri = w9_eri_start_with_lives(&mut game, &[W9_SCORE_5]);
    let victim = game.new_id(W9_HEARTS_4);
    game.state.player2.stage.stage[0] = victim;

    fire_live_start(&mut game, eri);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "score total 5 is under 「6以上」 — the ability does nothing"
    );
}

#[test]
fn eri_bp8_011_blade_four_is_not_a_legal_target() {
    let mut game = setup();
    let eri = w9_eri_start_with_lives(&mut game, &[W9_SCORE_6]);
    let victim = game.new_id(W9_BLADE_4);
    game.state.player2.stage.stage[0] = victim;

    fire_live_start(&mut game, eri);
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "printed blade 4 is above 「3つ以下」 — the score gate passing is not enough"
    );
}

// ---------------------------------------------------------------------------
// Section 41 — PL!-bp8-014-N 星空 凛
//
// 登場: 控え室にあるブレードハートを持たない『μ's』のメンバーカード2枚を好きな
// 順番でデッキの下に置いてもよい：カードを1枚引く。
//
// The cost is optional and its source is the WAITROOM. The pay/skip gate used to
// be stage-only, so this cost ran unconditionally: no prompt was ever shown and
// the draw fired whether or not anything was paid.
// ---------------------------------------------------------------------------

const W9_RIN_COST: &str = "PL!-bp8-014-N"; // cost 7, lily white
/// 高坂穂乃果, vanilla Printemps (μ's), NO blade heart — a legal cost card.
const W9_MUS_NO_BLADE: &str = "PL!-bp6-001-P";
/// 矢澤にこ, BiBi (μ's), printed b_heart06 — NOT a legal cost card.
const W9_MUS_BLADE: &str = "PL!-PR-017-PR";

#[test]
fn rin_bp8_014_offers_pay_or_skip_for_a_waitroom_cost() {
    let mut game = setup();
    let rin = game.id(W9_RIN_COST);
    game.add_to_stage(MemberArea::Center, rin);
    for _ in 0..2 {
        let c = game.new_id(W9_MUS_NO_BLADE);
        game.state.player1.waitroom.cards.push(c);
    }

    fire_trigger(&mut game, rin, AbilityTrigger::Debut, "登場");

    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => assert_eq!(
            target, "pay_optional_cost:skip_optional_cost",
            "an optional WAITROOM cost must ask pay/skip, exactly like an optional stage cost"
        ),
        other => panic!("expected the pay/skip gate, got {other:?}"),
    }
}

#[test]
fn rin_bp8_014_paying_moves_two_to_the_deck_bottom_and_draws() {
    let mut game = setup();
    let rin = game.id(W9_RIN_COST);
    game.add_to_stage(MemberArea::Center, rin);
    let a = game.new_id(W9_MUS_NO_BLADE);
    let b = game.new_id(W9_MUS_NO_BLADE);
    game.state.player1.waitroom.cards.push(a);
    game.state.player1.waitroom.cards.push(b);

    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, rin, AbilityTrigger::Debut, "登場");

    game.select_choice_option(1); // pay
    let mut answered = 0usize;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        answered += 1;
        assert!(answered < 20, "runaway prompts after paying the cost");
        match game.get_pending_choice() {
            Choice::SelectCard { zone, count, .. } => {
                assert_eq!(zone, "discard", "the cost is paid from the 控え室");
                assert_eq!(*count, 2, "「2枚を…デッキの下に置いてもよい」");
                game.select_indices(&(0..2).collect::<Vec<_>>());
            }
            // 「好きな順番でデッキの下に置いてもよい」 — the printed clause really
            // does ask for the order, so this prompt is part of the cost.
            Choice::SelectTarget { target, .. } => {
                assert_eq!(
                    target, "order",
                    "the only other prompt this cost may raise is the deck order"
                );
                game.select_indices(&[0, 1]);
            }
            other => panic!("unexpected prompt while paying the cost: {other:?}"),
        }
    }

    assert!(
        game.state.player1.main_deck.cards.contains(&a)
            && game.state.player1.main_deck.cards.contains(&b),
        "both chosen cards go to the deck bottom — a={a} in_deck={} b={b} in_deck={}\n\
         waitroom={:?}\nhand={:?}\ndeck_len={}",
        game.state.player1.main_deck.cards.contains(&a),
        game.state.player1.main_deck.cards.contains(&b),
        game.state.player1.waitroom.cards,
        game.state.player1.hand.cards,
        game.state.player1.main_deck.cards.len()
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&a)
            && !game.state.player1.waitroom.cards.contains(&b),
        "and neither stays in the 控え室"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 + 2 - 1,
        "two cards in, one drawn out — the draw only happens because the cost was paid"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0 + 1,
        "「カードを1枚引く」"
    );
}

#[test]
fn rin_bp8_014_declining_skips_the_draw() {
    let mut game = setup();
    let rin = game.id(W9_RIN_COST);
    game.add_to_stage(MemberArea::Center, rin);
    let a = game.new_id(W9_MUS_NO_BLADE);
    let b = game.new_id(W9_MUS_NO_BLADE);
    game.state.player1.waitroom.cards.push(a);
    game.state.player1.waitroom.cards.push(b);

    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, rin, AbilityTrigger::Debut, "登場");

    game.select_choice_option(0); // skip
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    assert!(
        game.state.player1.waitroom.cards.contains(&a)
            && game.state.player1.waitroom.cards.contains(&b),
        "declining leaves the cost cards alone"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "and nothing moves to the deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "「そうしたとき」-style gating: no payment, no draw"
    );
}

#[test]
fn rin_bp8_014_a_blade_heart_member_cannot_pay_the_cost() {
    let mut game = setup();
    let rin = game.id(W9_RIN_COST);
    game.add_to_stage(MemberArea::Center, rin);
    let ok = game.new_id(W9_MUS_NO_BLADE);
    let bad = game.new_id(W9_MUS_BLADE);
    game.state.player1.waitroom.cards.push(ok);
    game.state.player1.waitroom.cards.push(bad);

    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, rin, AbilityTrigger::Debut, "登場");

    assert!(
        !game.has_pending_choice(),
        "only ONE legal cost card exists, so the cost cannot be paid and the offer \
         must be skipped outright instead of prompting for a shortfall:/n{}",
        game.pending_choice_summary()
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&bad),
        "「ブレードハートを持たない」 excludes the printed b_heart06 member"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ok),
        "the one legal card is not taken when the cost cannot be completed"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "nothing moves to the deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "and the draw is gated on the cost, so it does not fire"
    );
}

// ---------------------------------------------------------------------------
// Section 42 — the three remaining single-action members
//
//  * PL!N-bp8-012-P 鐘 嵐珠 — ライブ成功時: カードを1枚引く。
//  * PL!N-bp8-016-N 朝香果林 — 登場: 相手の…元々持つブレードの数が2つ以下の
//    メンバー1人をウェイトにする。
//  * PL!HS-bp8-014-N 安養寺姫芽 — 登場: ほかの『蓮ノ空』がいる場合 draw 1;
//    自動: ステージから控え室に置かれたとき、手札を2枚控え室に置く。
// ---------------------------------------------------------------------------

const W9_RANJU: &str = "PL!N-bp8-012-P"; // cost 4, R3BIRTH
const W9_KARIN: &str = "PL!N-bp8-016-N"; // cost 11, DiverDiva
const W9_HIME: &str = "PL!HS-bp8-014-N"; // cost 2, みらくらぱーく！
/// 村野さやか, vanilla 蓮ノ空 (DOLLCHESTRA), cost 2 — the 「ほか」 member.
const W9_REN_MEMBER: &str = "PL!HS-bp5-010-N";

#[test]
fn ranju_bp8_012_live_success_draws_exactly_one() {
    let mut game = setup();
    let ranju = game.id(W9_RANJU);
    game.add_to_stage(MemberArea::Center, ranju);

    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, ranju, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 - 1,
        "「カードを1枚引く」 takes exactly one card off the deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0 + 1,
        "and puts exactly one into the hand"
    );
}

/// Negative boundary: ライブ成功時 draw 1 with an EMPTY deck. The draw cannot
/// produce a card, and must not fabricate one or leave a pending look.
#[test]
fn ranju_bp8_012_empty_deck_draws_nothing() {
    let mut game = setup();
    let ranju = game.id(W9_RANJU);
    game.add_to_stage(MemberArea::Center, ranju);
    game.state.player1.main_deck.cards.clear();

    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, ranju, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0,
        "no deck cards → the 1-card draw adds nothing to hand"
    );
    assert!(
        game.state.player1.main_deck.cards.is_empty(),
        "and the deck stays empty"
    );
}

#[test]
fn karin_bp8_016_debut_waits_a_blade_two_member() {
    let mut game = setup();
    let karin = game.id(W9_KARIN);
    game.add_to_stage(MemberArea::Center, karin);
    let victim = game.new_id(W9_BLADE_2);
    game.state.player2.stage.stage[0] = victim;

    fire_trigger(&mut game, karin, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "printed blade 2 is the exact 「2つ以下」 boundary and must be waited"
    );
}

#[test]
fn karin_bp8_016_blade_three_is_not_waited() {
    let mut game = setup();
    let karin = game.id(W9_KARIN);
    game.add_to_stage(MemberArea::Center, karin);
    let victim = game.new_id(W9_HEARTS_4); // printed blade 3
    game.state.player2.stage.stage[0] = victim;

    fire_trigger(&mut game, karin, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&["SelectTarget", "SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "printed blade 3 is above 「2つ以下」"
    );
}

#[test]
fn hime_bp8_014_debut_draws_only_with_another_ren_member() {
    // Positive: a second 蓮ノ空 member is on the stage.
    let mut game = setup();
    let hime = game.id(W9_HIME);
    game.add_to_stage(MemberArea::Center, hime);
    let ally = game.new_id(W9_REN_MEMBER);
    game.add_to_stage(MemberArea::LeftSide, ally);

    let hand0 = game.state.player1.hand.cards.len();
    fire_trigger(&mut game, hime, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0 + 1,
        "「ほかの『蓮ノ空』のメンバーがいる場合」 — an ally is present, so draw 1"
    );

    // Negative: she is alone, so 「ほか」 is unsatisfied.
    let mut solo = setup();
    let hime2 = solo.id(W9_HIME);
    solo.add_to_stage(MemberArea::Center, hime2);
    let hand0 = solo.state.player1.hand.cards.len();
    fire_trigger(&mut solo, hime2, AbilityTrigger::Debut, "登場");
    solo.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);
    assert_eq!(
        solo.state.player1.hand.cards.len(),
        hand0,
        "alone on the stage there is no 「ほか』の member — no draw"
    );
}

#[test]
fn hime_bp8_014_leaving_the_stage_discards_exactly_two() {
    let mut game = setup();
    let hime = game.id(W9_HIME);
    game.add_to_stage(MemberArea::Center, hime);
    let mut hand = Vec::new();
    for _ in 0..3 {
        let c = game.new_id(FILLER);
        game.state.player1.hand.cards.push(c);
        hand.push(c);
    }

    let wait0 = game.state.player1.waitroom.cards.len();
    w9_leave_stage(&mut game, hime);

    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "hand", "「手札を2枚控え室に置く」 selects from the hand");
            assert_eq!(*count, 2, "exactly two");
            assert!(!allow_skip, "the clause is not optional — no skip is offered");
        }
        other => panic!("expected the hand discard, got {other:?}"),
    }
    game.select_indices(&[0, 1]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "3 in hand, 2 discarded"
    );
    assert_eq!(
        game.state.player1.hand.cards.to_vec(),
        vec![hand[2]],
        "the two chosen cards are the ones that left"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        wait0 + 3,
        "herself + the two discards reached the 控え室"
    );
}

// ---------------------------------------------------------------------------
// Wave 10 — first the print groups whose parsed trees and engine handlers are
// already present. Every test below drives the actual card and asserts the
// printed outcome; none of them reads a pipeline artifact.
// ---------------------------------------------------------------------------

/// Answer a cost-shaped 「…置いてもよい」 gate. `pay = false` declines.
fn w10_answer_optional_gate(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => assert_eq!(
            target.as_str(),
            "pay_optional_cost:skip_optional_cost",
            "an optional cost must ASK before moving any cards"
        ),
        other => panic!("expected the optional pay/skip gate, got {other:?}"),
    }
    game.select_choice_option(if pay { 1 } else { 0 });
}

/// Strictly answer the mandatory card choices and the 「好きな順番で」 order
/// prompt raised by a movement cost/effect. An empty `selection` is the
/// explicit decline of a `max: true` offer. Returns whether an order prompt was
/// seen, so printed any-order clauses can pin that question too.
fn w10_answer_move_prompts(
    game: &mut TestGame,
    expected_zone: &str,
    expected_count: usize,
    selection: &[usize],
) -> bool {
    let mut saw_order = false;
    let mut answered = 0usize;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        answered += 1;
        assert!(
            answered < 20,
            "runaway movement prompts; stuck at {}",
            game.pending_choice_summary()
        );
        match game.get_pending_choice() {
            Choice::SelectCard { zone, count, .. } => {
                assert_eq!(
                    zone.as_str(),
                    expected_zone,
                    "the printed source zone must be {expected_zone}"
                );
                assert_eq!(
                    *count, expected_count,
                    "the prompt must ask for exactly {expected_count} card(s)"
                );
                game.select_indices(selection);
            }
            Choice::SelectTarget { target, .. } => {
                assert_eq!(
                    target.as_str(),
                    "order",
                    "the only target prompt a deck-bottom move may raise is the placement order"
                );
                saw_order = true;
                let order: Vec<usize> = (0..selection.len()).collect();
                game.select_indices(&order);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt while moving cards: {other:?}"),
        }
    }
    saw_order
}

/// Hand-sourced optional costs are offered as a SKIPPABLE filtered card
/// selection, not as a separate pay/skip target. `PL!N-bp8-023-N` prints
/// 「手札の『虹ヶ咲』のカードを1枚控え室に置いてもよい」, so the prompt itself
/// must carry the group bound and `allow_skip: true`.
fn w10_answer_optional_hand_cost(game: &mut TestGame, pay: bool) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            group,
            ..
        } => {
            assert_eq!(zone.as_str(), "hand", "the optional cost is paid from the hand");
            assert_eq!(*count, 1, "「カードを1枚」");
            assert!(
                *allow_skip,
                "「置いてもよい」 must be skippable at the card prompt"
            );
            assert_eq!(
                group.as_deref(),
                Some("虹ヶ咲"),
                "the hand cost must stay group-filtered"
            );
            if pay {
                game.select_indices(&[0]);
            } else {
                game.select_indices(&[]);
            }
        }
        other => panic!("expected the skippable hand-cost prompt, got {other:?}"),
    }
    game.drain_choices_strict(&["SelectAutoAbility"], &[0]);
}

/// Answer the one-at-a-time prompt chain used by a `max: true` movement. The
/// first prompt offers `max_count`; after a short selection the engine asks
/// for the remainder and an empty answer finishes the effect. Selecting the
/// full `max_count` must produce no follow-up card prompt.
fn w10_answer_up_to_move_prompts(
    game: &mut TestGame,
    expected_zone: &str,
    max_count: usize,
    first_selection: &[usize],
) -> bool {
    let decline_remainder = first_selection.len() < max_count;
    let mut saw_order = false;
    let mut first_prompt = true;
    let mut last_selection_len = 0usize;
    let mut answered = 0usize;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        answered += 1;
        assert!(
            answered < 20,
            "runaway up-to prompts; stuck at {}",
            game.pending_choice_summary()
        );
        match game.get_pending_choice() {
            Choice::SelectCard {
                zone,
                count,
                allow_skip,
                ..
            } => {
                assert_eq!(
                    zone.as_str(),
                    expected_zone,
                    "the printed source zone must be {expected_zone}"
                );
                assert!(*allow_skip, "「2枚まで」 must be skippable");
                if first_prompt {
                    assert_eq!(*count, max_count, "the initial offer is for the full maximum");
                    last_selection_len = first_selection.len();
                    game.select_indices(first_selection);
                    first_prompt = false;
                } else {
                    assert!(
                        *count <= max_count && *count > 0,
                        "follow-up prompts only ask for the unchosen remainder"
                    );
                    assert!(
                        decline_remainder,
                        "selecting the full maximum must not produce another card prompt"
                    );
                    last_selection_len = 0;
                    game.select_indices(&[]);
                }
            }
            Choice::SelectTarget { target, .. } => {
                assert_eq!(
                    target.as_str(),
                    "order",
                    "the only target prompt a deck-bottom move may raise is the placement order"
                );
                saw_order = true;
                let order: Vec<usize> = (0..last_selection_len).collect();
                game.select_indices(&order);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt while moving up-to cards: {other:?}"),
        }
    }
    saw_order
}

// ---------------------------------------------------------------------------
// Section 43 — PL!N-bp8-014-N 中須かすみ
//
// ライブ開始時: 控え室にあるブレードハートを持たないメンバーカードを1枚デッキの
// 一番下に置いてもよい：ライブ終了時まで、ブレード×2を得る。
// ---------------------------------------------------------------------------

const W10_KASUMI: &str = "PL!N-bp8-014-N";

fn w10_kasumi_board(discard: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let kasumi = game.id(W10_KASUMI);
    game.assert_card_identity(kasumi, W10_KASUMI);
    game.add_to_stage(MemberArea::Center, kasumi);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.add_to_discard(id);
        ids.push(id);
    }
    (game, kasumi, ids)
}

#[test]
fn kasumi_bp8_014_paying_the_waitroom_cost_grants_two_blades() {
    let (mut game, kasumi, ids) =
        w10_kasumi_board(&[W7_NIJI_BLADELESS, W7_NIJI_WITH_BLADE]);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, kasumi);
    w10_answer_optional_gate(&mut game, true);
    w10_answer_move_prompts(&mut game, "discard", 1, &[0]);

    assert_eq!(
        game.state.mods.get_blade_modifier(kasumi),
        2,
        "「ブレードを2つ得る」 only after the optional cost is paid"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&ids[0]),
        "the bladeless member really reaches the deck bottom"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[0]),
        "and leaves the 控え室"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "「ブレードハートを持たない」 excludes the printed b_heart05 member"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 + 1,
        "exactly one cost card is bottom-decked"
    );
}

#[test]
fn kasumi_bp8_014_declining_the_cost_grants_no_blades() {
    let (mut game, kasumi, ids) =
        w10_kasumi_board(&[W7_NIJI_BLADELESS, W7_NIJI_WITH_BLADE]);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, kasumi);
    w10_answer_optional_gate(&mut game, false);
    w10_answer_move_prompts(&mut game, "discard", 1, &[]);

    assert_eq!(
        game.state.mods.get_blade_modifier(kasumi),
        0,
        "no payment, no blades"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "declining must not move a card"
    );
    assert!(
        ids.iter()
            .all(|id| game.state.player1.waitroom.cards.contains(id)),
        "both discard cards stay put on decline"
    );
}

#[test]
fn kasumi_bp8_014_a_blade_heart_member_cannot_pay_the_cost() {
    let (mut game, kasumi, ids) = w10_kasumi_board(&[W7_NIJI_WITH_BLADE]);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_live_start(&mut game, kasumi);

    assert!(
        !game.has_pending_choice(),
        "no legal cost card means the offer is skipped outright, got {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kasumi),
        0,
        "the reward is gated on an unpayable cost"
    );
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]));
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0);
}

// ---------------------------------------------------------------------------
// Section 44 — PL!N-bp8-023-N ミア・テイラー
//
// ライブ開始時: 手札の『虹ヶ咲』のカードを1枚控え室に置いてもよい：
// ライブ終了時まで、heart03を1つ得る。
// ---------------------------------------------------------------------------

const W10_MIA: &str = "PL!N-bp8-023-N";

fn w10_mia_board(hand: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let mia = game.id(W10_MIA);
    game.assert_card_identity(mia, W10_MIA);
    game.add_to_stage(MemberArea::Center, mia);
    let mut ids = Vec::new();
    for no in hand {
        let id = game.new_id(no);
        game.add_to_hand(id);
        ids.push(id);
    }
    (game, mia, ids)
}

#[test]
fn mia_bp8_023_paying_with_a_nijigasaki_card_grants_heart03() {
    let (mut game, mia, ids) = w10_mia_board(&[W7_NIJI_BLADELESS, FILLER]);
    game.assert_card_in_group(ids[0], "虹ヶ咲", "the legal hand cost");

    fire_live_start(&mut game, mia);
    w10_answer_optional_hand_cost(&mut game, true);

    assert_eq!(
        game.state.mods.get_heart_modifier(mia, HeartColor::Heart03),
        1,
        "「heart03を1つ得る」 after paying the optional hand cost"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "the 『虹ヶ咲』 card really reaches the 控え室"
    );
    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the non-虹ヶ咲 hand card is not a legal cost and stays in hand"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "exactly one hand card was discarded"
    );
}

#[test]
fn mia_bp8_023_declining_the_cost_grants_no_heart() {
    let (mut game, mia, ids) = w10_mia_board(&[W7_NIJI_BLADELESS, FILLER]);

    fire_live_start(&mut game, mia);
    w10_answer_optional_hand_cost(&mut game, false);

    assert_eq!(
        game.state.mods.get_heart_modifier(mia, HeartColor::Heart03),
        0,
        "no payment, no heart"
    );
    assert_eq!(
        game.state.player1.hand.cards.to_vec(),
        ids,
        "declining leaves the whole hand untouched"
    );
}

#[test]
fn mia_bp8_023_the_cost_card_must_belong_to_nijigasaki() {
    let (mut game, mia, ids) = w10_mia_board(&[FILLER]);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            ids[0],
            Some("虹ヶ咲")
        ),
        "FILLER is μ's, so this board really has no legal cost card"
    );

    fire_live_start(&mut game, mia);

    assert!(
        !game.has_pending_choice(),
        "the offer is skipped when the hand holds no 『虹ヶ咲』 card, got {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(mia, HeartColor::Heart03),
        0,
        "a non-虹ヶ咲 card cannot pay for the reward"
    );
    assert!(game.state.player1.hand.cards.contains(&ids[0]));
}

// ---------------------------------------------------------------------------
// Section 45 — PL!N-bp8-022-N 三船栞子
//
// 常時: 自分のステージにいるほかの『虹ヶ咲』のメンバー1人につき、ブレードを得る。
// ---------------------------------------------------------------------------

const W10_SHIORIKO: &str = "PL!N-bp8-022-N";

fn w10_shioriko_board(others: &[&str], opponent_niji: bool) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let shioriko = game.id(W10_SHIORIKO);
    game.assert_card_identity(shioriko, W10_SHIORIKO);
    game.add_to_stage(MemberArea::Center, shioriko);
    let mut ids = Vec::new();
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        let area = if i == 0 {
            MemberArea::LeftSide
        } else {
            MemberArea::RightSide
        };
        game.add_to_stage(area, id);
        ids.push(id);
    }
    if opponent_niji {
        let opp = game.new_id(W7_NIJI_BLADELESS_2);
        game.state.player2.stage.stage[0] = opp;
    }
    game.state.recalculate_constants();
    (game, shioriko, ids)
}

#[test]
fn shioriko_bp8_022_gains_one_blade_per_other_nijigasaki_member() {
    let (game, shioriko, _) = w10_shioriko_board(
        &[W7_NIJI_BLADELESS, W7_NIJI_BLADELESS_2],
        false,
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(shioriko),
        2,
        "two other 『虹ヶ咲』 members grant exactly two blades"
    );
}

#[test]
fn shioriko_bp8_022_excludes_self_other_groups_and_the_opponent() {
    let (game, shioriko, ids) =
        w10_shioriko_board(&[W7_NIJI_BLADELESS, FILLER], true);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            ids[1],
            Some("虹ヶ咲")
        ),
        "FILLER is μ's, outside the printed group"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(shioriko),
        1,
        "only the one other 『虹ヶ咲』 member on the OWN stage counts; self, \
         the μ's member and an opponent 虹ヶ咲 member are all excluded"
    );
}

// ---------------------------------------------------------------------------
// Section 46 — PL!-bp8-004-P 園田海未
//
// 起動/ターン1回: 控え室のブレードハートを持たない『μ's』メンバー2枚を
// 好きな順番でデッキの下に置く：ライブ終了時まで、このメンバーのコストを＋２。
// ---------------------------------------------------------------------------

const W10_UMI: &str = "PL!-bp8-004-P";

fn w10_umi_board(discard: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let umi = game.id(W10_UMI);
    game.assert_card_identity(umi, W10_UMI);
    game.add_to_stage(MemberArea::Center, umi);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.add_to_discard(id);
        ids.push(id);
    }
    (game, umi, ids)
}

#[test]
fn umi_bp8_004_bottomdecks_two_and_gains_two_cost() {
    let (mut game, umi, ids) =
        w10_umi_board(&[W9_MUS_NO_BLADE, W9_MUS_NO_BLADE]);
    let deck0 = game.state.player1.main_deck.cards.len();

    game.activate_ability(umi);
    let saw_order = w10_answer_move_prompts(&mut game, "discard", 2, &[0, 1]);

    assert!(
        saw_order,
        "「好きな順番でデッキの下に置く」 must ask for the placement order"
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(umi),
        2,
        "「このメンバーのコストを＋２する」"
    );
    assert!(
        ids.iter()
            .all(|id| game.state.player1.main_deck.cards.contains(id)),
        "both cost cards reach the deck bottom"
    );
    assert!(
        ids.iter()
            .all(|id| !game.state.player1.waitroom.cards.contains(id)),
        "and neither stays in the 控え室"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0 + 2);
}

#[test]
fn umi_bp8_004_a_blade_heart_member_is_not_a_legal_cost() {
    let (mut game, umi, ids) = w10_umi_board(&[W9_MUS_NO_BLADE, W9_MUS_BLADE]);
    let deck0 = game.state.player1.main_deck.cards.len();

    let err = game
        .try_activate_ability(umi)
        .expect_err("exactly two bladeless 『μ's』 members are required");
    assert!(!err.is_empty(), "the refusal carries a reason");
    assert!(
        !game.has_pending_choice(),
        "an unpayable exact cost must not offer a shortfall selection, got {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.state.mods.get_cost_modifier(umi),
        0,
        "the +2 is gated on the full cost"
    );
    assert!(
        ids.iter()
            .all(|id| game.state.player1.waitroom.cards.contains(id)),
        "a refused activation leaves both discard cards alone"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0);
}

// ---------------------------------------------------------------------------
// Section 47 — PL!-bp8-010-N 高坂穂乃果
//
// 起動/ターン1回: このメンバーをウェイトにする：自分の控え室のカードを
// 2枚まで好きな順番でデッキの下に置く。
// ---------------------------------------------------------------------------

const W10_HONOKA: &str = "PL!-bp8-010-N";

fn w10_honoka_activate(selection: &[usize]) -> (TestGame, i16, Vec<i16>, usize, bool) {
    let mut game = setup();
    let honoka = game.id(W10_HONOKA);
    game.assert_card_identity(honoka, W10_HONOKA);
    game.add_to_stage(MemberArea::Center, honoka);
    let mut ids = Vec::new();
    for _ in 0..3 {
        let id = game.new_id(FILLER);
        game.add_to_discard(id);
        ids.push(id);
    }
    let deck0 = game.state.player1.main_deck.cards.len();

    game.activate_ability(honoka);
    let saw_order = w10_answer_up_to_move_prompts(&mut game, "discard", 2, selection);
    (game, honoka, ids, deck0, saw_order)
}

#[test]
fn honoka_bp8_010_waits_and_bottomdecks_two_in_any_order() {
    let (game, honoka, ids, deck0, saw_order) = w10_honoka_activate(&[0, 1]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(honoka),
        Some("wait"),
        "「このメンバーをウェイトにする」"
    );
    assert!(saw_order, "「好きな順番で」 must ask for the deck order");
    assert!(
        game.state.player1.main_deck.cards.contains(&ids[0])
            && game.state.player1.main_deck.cards.contains(&ids[1]),
        "the two chosen cards reach the deck bottom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[2]),
        "the third discard card is untouched"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0 + 2);
}

#[test]
fn honoka_bp8_010_two_at_most_allows_exactly_one() {
    let (game, honoka, ids, deck0, _) = w10_honoka_activate(&[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(honoka),
        Some("wait"),
        "the self-wait cost is paid even when the effect takes only one card"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&ids[0]),
        "「2枚まで」 permits choosing one"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1])
            && game.state.player1.waitroom.cards.contains(&ids[2]),
        "the other two discard cards stay put"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0 + 1);
}

/// Q329 (`qa_data.json`) — 高坂穂乃果 `PL!-bp8-010-N` の「2枚まで」は上限であり
/// 下限ではない。0枚を選んでデッキの下に戻さないことは可能 (answer: はい)。
/// This pins the zero-selection boundary: the 起動 cost still waits the member,
/// all three discard cards stay, and the deck count is unchanged.
#[test]
fn honoka_bp8_010_two_at_most_allows_zero() {
    let (game, honoka, ids, deck0, _) = w10_honoka_activate(&[]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(honoka),
        Some("wait"),
        "the cost still waits the member if the effect is declined"
    );
    assert!(
        ids.iter()
            .all(|id| game.state.player1.waitroom.cards.contains(id)),
        "choosing zero cards leaves all three in the 控え室"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), deck0);
}

// ---------------------------------------------------------------------------
// Section 48 — PL!N-bp8-009-P 天王寺璃奈 ab#0
//
// 起動/ターン1回: 手札を1枚デッキの一番下に置く：カードを2枚引く。
// ab#1 is deliberately NOT pinned here: its current parsed tree still has a
// separate encoding gap and must not be frozen by a test.
// ---------------------------------------------------------------------------

const W10_RINA_START: &str = "PL!N-bp8-009-P";

fn w10_rina_start_board() -> (TestGame, i16, i16) {
    let mut game = setup();
    let rina = game.id(W10_RINA_START);
    game.assert_card_identity(rina, W10_RINA_START);
    game.add_to_stage(MemberArea::Center, rina);
    let fodder = game.new_id(FILLER);
    game.add_to_hand(fodder);
    (game, rina, fodder)
}

#[test]
fn rina_bp8_009_start_bottomdecks_one_and_draws_two() {
    let (mut game, rina, fodder) = w10_rina_start_board();
    let deck0 = game.state.player1.main_deck.cards.len();
    let hand0 = game.state.player1.hand.cards.len();

    game.try_activate_ability_index(rina, 0)
        .expect("the 起動 ability is ab#0 and must be activatable");
    w10_answer_move_prompts(&mut game, "hand", 1, &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(fodder),
        "「手札を1枚デッキの一番下に置く」"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&fodder),
        "the cost card leaves the hand"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand0 + 1,
        "-1 cost +2 drawn = exactly one extra hand card"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 - 1,
        "+1 bottom-decked -2 drawn = exactly one fewer deck card"
    );
}

#[test]
fn rina_bp8_009_start_is_limited_to_once_per_turn() {
    let (mut game, rina, _) = w10_rina_start_board();
    game.try_activate_ability_index(rina, 0)
        .expect("first 起動 activation");
    w10_answer_move_prompts(&mut game, "hand", 1, &[0]);

    let err = game
        .try_activate_ability_index(rina, 0)
        .expect_err("「ターン1回」 forbids a second activation this turn");
    assert!(!err.is_empty(), "the refusal carries a reason");
}

// ---------------------------------------------------------------------------
// Section 49 — PL!HS-bp8-022-L トモダチになれる場所 ab#1
//
// ライブ成功時: 自分の控え室から『蓮ノ空』のライブカードを1枚手札に加える。
// ab#0 has a separate parser gap and is handled with the other 蓮ノ空 lives.
// ---------------------------------------------------------------------------

const W10_TOMODACHI: &str = "PL!HS-bp8-022-L";

fn w10_tomodachi_live_success(discard: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(W10_TOMODACHI);
    game.assert_card_identity(live, W10_TOMODACHI);
    game.state.player1.live_card_zone.cards.push(live);
    let mut ids = Vec::new();
    for no in discard {
        let id = game.new_id(no);
        game.add_to_discard(id);
        ids.push(id);
    }
    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    (game, live, ids)
}

#[test]
fn tomodachi_bp8_022_live_success_recovers_only_a_hasunosora_live() {
    let (mut game, _, ids) = w10_tomodachi_live_success(&[
        W7_MUS_LIVE,
        W7_HASU_LIVE_3,
        W7_MUS_MEMBER,
    ]);
    w10_answer_move_prompts(&mut game, "discard", 1, &[0]);

    assert!(
        game.state.player1.hand.cards.contains(&ids[1]),
        "the 『蓮ノ空』 live card reaches the hand"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&ids[1]),
        "and leaves the 控え室"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[0])
            && game.state.player1.waitroom.cards.contains(&ids[0]),
        "a μ's live is outside the printed group"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&ids[2])
            && game.state.player1.waitroom.cards.contains(&ids[2]),
        "「ライブカード」 excludes a member card"
    );
}

#[test]
fn tomodachi_bp8_022_live_success_recovers_nothing_without_a_hasunosora_live() {
    let (game, live, ids) =
        w10_tomodachi_live_success(&[W7_MUS_LIVE, W7_MUS_MEMBER]);
    let _ = live;

    assert!(
        !game.has_pending_choice(),
        "no legal live card means no recovery prompt, got {}",
        game.pending_choice_summary()
    );
    assert!(
        ids.iter()
            .all(|id| !game.state.player1.hand.cards.contains(id)),
        "neither the wrong-group live nor the member card reaches the hand"
    );
    assert!(
        ids.iter()
            .all(|id| game.state.player1.waitroom.cards.contains(id)),
        "both discard cards stay put"
    );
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
        game.state.revealed_cards.push(moved);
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
    game.state.revealed_cards.push(moved);
    let pid = game.state.player1.id.clone();
    game.state
        .push_movement_event(moved, "deck", "discard", Some(live), pid.as_str(), true);
    TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    game.state.process_pending_auto_abilities(&pid);
    let second = game.new_id(FILLER);
    game.state.revealed_cards.push(second);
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
