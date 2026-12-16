//! Sections 10–18 of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs`
//! (T6): Kotori start ability, Rin yell re-colour, Nigi discard-to-deck-bottom,
//! Izumi wait immunity (incl. ab#1 sacrifice), Promise two-branch choice,
//! Honoka required-heart reduction gates, Kosuzu live-start blades, Kaho mill
//! gate. Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::card::{BladeColor, HeartColor};
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const SERAS: &str = "PL!HS-bp8-007-P"; // cost 13, the lock source

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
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
    let nigi = game.id(NIGI_BP8); game.assert_card_identity(nigi, NIGI_BP8);
    game.add_to_hand(nigi);
    game.give_energy(10);

    let mut moved = Vec::new();
    for no in [SUGARBEAT_1, SUGARBEAT_2, SUGARBEAT_3]
        .iter()
        .take(group_members)
    {
        let id = game.id(no); game.assert_card_identity(id, no);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
    game.add_to_stage(MemberArea::Center, izumi);
    // NO other 『Edel Note』 member on the stage — the sacrifice leg has nothing
    // to take, so the second leg must not run either.
    let benched = game.id(EDEL_OTHER); game.assert_card_identity(benched, EDEL_OTHER);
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
    let izumi = game.id(IZUMI_BP8); game.assert_card_identity(izumi, IZUMI_BP8);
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


