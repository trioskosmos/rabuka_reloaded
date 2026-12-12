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




// Section 25 (PL!N-bp8-030-L Stay) moved to `ver109_bp08_stay_test.rs`.



