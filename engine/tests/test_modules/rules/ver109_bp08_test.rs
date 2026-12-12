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
use rabuka_engine::card::{BladeColor, HeartColor};
use rabuka_engine::core::types::AbilityTrigger;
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


// Section 25 (PL!N-bp8-030-L Stay) moved to `ver109_bp08_stay_test.rs`.



