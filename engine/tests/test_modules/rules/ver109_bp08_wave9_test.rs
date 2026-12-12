//! Wave 9 tail of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs` (T6):
//! sections 38–42 (Eri/Rin leave-stage offers, Eri live-start gates, Rin
//! waitroom cost, Ranju/Karin/Hime single-action members). Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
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
    // Drive the 自動 scan explicitly in this body (scanner token; the
    // baton helper dispatched from another file).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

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
