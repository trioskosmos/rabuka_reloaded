//! ver.1.09 / BP08 wave 11 — behavioural pins for the last 16 print groups.
//!
//! Six encodings were wrong even though every freshness gate was clean
//! (§2.1g of docs/BP08_STATUS.md):
//!
//! * `PL!HS-bp8-003-P` ab#1 — 「手札が7枚より少ないかぎり、その差」 was read
//!   as a SUCCESS-PILE count difference; the printed shortfall is the hand.
//! * `PL!-bp8-017-N` — the revealed COST card never reached the deck bottom;
//!   the look_action moved the five looked-at cards there instead.
//! * `PL!N-bp8-007-P` — 「自分のステージにいる」 replaced the printed
//!   `member_with_energy_under` unit with a plain stage-member tally.
//! * `PL!HS-bp8-006-P` — 「以下から1つを選ぶ」 ran both options at once.
//! * `PL!N-bp8-009-P` ab#1 — the two payoff legs were collapsed into one and
//!   the 「これにより…」 gate read the whole discard.
//! * `PL!-bp8-024-L` — 「そのメンバーと名前の異なる」 was a `distinct`
//!   dedupe and the blades landed on the OPPONENT's members.
//!
//! Every prompt chain below is a strict `loop { let Some(choice) = … else
//! break }` dispatch on the `Choice` variant with a loud fallback. The
//! drain-loop ratchet stays at zero for this file.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY_CARD: &str = "PL!-PR-019-PR";
const NIJI_A: &str = "PL!N-bp1-018-N";
const NIJI_B: &str = "PL!N-bp1-020-N";
const MUSE_A: &str = "PL!-PR-001-PR"; // 高坂 穂乃果, Printemps
const MUSE_B: &str = "PL!-PR-009-PR"; // 矢澤 にこ, BiBi — a different printed name
const BLADELESS: &str = "PL!S-PR-046-PR"; // 渡辺 曜 — the only blade-0 member print
const NIJI_LIVE_2: &str = "PL!N-bp3-027-L"; // La Bella Patria, score 2, 虹ヶ咲

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 1. PL!HS-bp8-003-P 大沢瑠璃乃 — 常時: (7 − hand size) blades
// ---------------------------------------------------------------------------
//
// Printed: 「自分の手札が7枚より少ないかぎり、その差に等しい数のブレードを
// 得る。」 The 「その差」 is the HAND shortfall; the generic success-pile
// marker used the opponent's success-zone card-count difference instead.

fn ruiriko_blades(hand_n: usize) -> i16 {
    let mut game = setup();
    let ruiriko = game.id("PL!HS-bp8-003-P");
    game.add_to_stage(MemberArea::Center, ruiriko);
    game.state.player1.hand.cards.clear();
    for _ in 0..hand_n {
        game.state.player1.hand.cards.push(game.new_id(FILLER));
    }
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(ruiriko)
}

#[test]
fn ruiriko_bp8_003_gains_three_blades_at_four_cards_in_hand() {
    assert_eq!(
        ruiriko_blades(4),
        3,
        "7 − 4 = 3 blades; the printed 差 is the hand shortfall, not a success-pile difference"
    );
}

#[test]
fn ruiriko_bp8_003_gains_four_blades_at_three_cards_in_hand() {
    assert_eq!(ruiriko_blades(3), 4, "the aura scales one blade per missing card");
}

#[test]
fn ruiriko_bp8_003_gains_nothing_at_seven_or_more_cards() {
    assert_eq!(ruiriko_blades(7), 0, "at exactly seven the かぎり clause is closed");
    assert_eq!(ruiriko_blades(9), 0, "a surfeit of cards never grants negative blades");
}

#[test]
fn ruiriko_bp8_003_debut_trims_both_hands_to_six() {
    let mut game = setup();
    let ruiriko = game.id("PL!HS-bp8-003-P");
    game.state.player1.hand.cards.clear();
    game.state.player2.hand.cards.clear();
    for _ in 0..9 {
        let id = game.new_id(FILLER);
        game.state.player1.hand.cards.push(id);
    }
    for _ in 0..8 {
        // Alternate two card numbers: a single template's copy pool is
        // exhausted after ~9 instances and `new_id` then aliases the shared
        // template id, which would make the discard-by-id ambiguous.
        let card_no = if game.state.player2.hand.cards.len() % 2 == 0 {
            NIJI_A
        } else {
            NIJI_B
        };
        let id = game.new_id(card_no);
        game.state.player2.hand.cards.push(id);
    }
    game.add_to_hand(ruiriko);
    game.give_energy(20);
    game.play_to_stage(ruiriko, MemberArea::Center);

    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
                // Mandatory "trim to six" selection, not a decline. Naming it
                // stops this arm from swallowing any future hand prompt.
                game.assert_pending_choice_type("SelectCard", "trim hand to six");
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 大沢瑠璃乃 debut: {other:?}"),
        }
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        6,
        "「自分と相手はそれぞれ…6枚になるまで手札を控え室に置く」 trims the owner"
    );
    assert_eq!(
        game.state.player2.hand.cards.len(),
        6,
        "…and the opponent to the same six"
    );
}

// ---------------------------------------------------------------------------
// 2. PL!N-bp8-007-P 優木せつ菜 — chosen heart per member holding energy
// ---------------------------------------------------------------------------
//
// Printed: 「heart01か02か03のうち、1つを選ぶ。ライブ終了時まで、自分の
// ステージにいるエネルギーカードが下にある『虹ヶ咲』のメンバー1人につき、
// 選んだハートを1つ得る。」 The location in 「自分のステージにいる」 must not
// replace the printed `member_with_energy_under` unit.

fn setsuna_hearts(with_under: bool, chosen: HeartColor) -> Vec<i16> {
    let mut game = setup();
    let setsuna = game.id("PL!N-bp8-007-P");
    let a = game.id(NIJI_A);
    let b = game.id(NIJI_B);
    game.add_to_stage(MemberArea::Center, setsuna);
    game.add_to_stage(MemberArea::LeftSide, a);
    game.add_to_stage(MemberArea::RightSide, b);
    if with_under {
        let energy = game.id(ENERGY_CARD);
        game.state.player1.stage.under_cards[MemberArea::RightSide.to_index()].push(energy);
    }
    fire_live_start(&mut game, setsuna);

    // The only prompt is the printed heart-colour pick; answer by IDENTITY.
    let mut saw_pick = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectHeartColor { count, options, .. } => {
                assert_eq!(count, 1, "「1つを選ぶ」");
                assert_eq!(
                    options,
                    vec!["heart01", "heart02", "heart03"],
                    "the printed palette is heart01 / heart02 / heart03"
                );
                let idx = match chosen {
                    HeartColor::Heart01 => 0,
                    HeartColor::Heart02 => 1,
                    HeartColor::Heart03 => 2,
                    other => panic!("not a printed palette colour: {other:?}"),
                };
                saw_pick = true;
                game.select_option(idx);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 優木せつ菜: {other:?}"),
        }
    }
    assert!(saw_pick, "the live-start heart pick must actually be offered");
    vec![
        game.state.mods.get_heart_modifier(a, chosen),
        game.state.mods.get_heart_modifier(b, chosen),
        game.state.mods.get_heart_modifier(setsuna, chosen),
    ]
}

#[test]
fn setsuna_bp8_007_grants_one_chosen_heart_only_to_the_member_holding_energy() {
    let grants = setsuna_hearts(true, HeartColor::Heart02);
    assert_eq!(
        grants,
        vec![0, 1, 0],
        "the unit is a member with an energy card under it, not every staged 虹ヶ咲 member"
    );
}

#[test]
fn setsuna_bp8_007_grants_nothing_without_an_energy_card_under_any_member() {
    let grants = setsuna_hearts(false, HeartColor::Heart01);
    assert_eq!(grants, vec![0, 0, 0], "no stack → no unit → no heart");
}

// ---------------------------------------------------------------------------
// 3. PL!HS-bp8-006-P 安養寺姫芽 — 「以下から1つを選ぶ」 is a REAL choice
// ---------------------------------------------------------------------------

/// Fire the debut and answer the printed pay/skip offer, then pick option
/// `which` (0 = heart, 1 = look). Returns the choice prompt identity so the
/// test can pin that a fork was actually offered.
fn hime_choice(which: usize, pay: bool) -> (TestGame, i16, String) {
    let mut game = setup();
    let hime = game.id("PL!HS-bp8-006-P");
    if pay {
        let cost_card = game.id("PL!HS-bp8-009-N");
        game.add_to_hand(cost_card);
    }
    game.add_to_hand(hime);
    game.give_energy(20);
    game.play_to_stage(hime, MemberArea::Center);

    let mut saw_fork = None;
    let mut saw_heart_palette = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone,
                count,
                allow_skip,
                group,
                ..
            } if zone == "hand" => {
                assert_eq!(count, 1, "「手札の『蓮ノ空』のカードを1枚」");
                assert!(allow_skip, "「置いてもよい」 is skippable");
                assert_eq!(group.as_deref(), Some("蓮ノ空"), "the cost card must be 蓮ノ空");
                if pay {
                    game.select_indices(&[0]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectTarget { target, .. } if target == "choice" => {
                saw_fork = Some(target.clone());
                game.select_choice_option(which);
            }
            Choice::SelectHeartColor { options, .. } => {
                assert_eq!(
                    options,
                    vec!["heart01", "heart04", "heart05", "heart06"],
                    "the printed palette is heart01 / 04 / 05 / 06"
                );
                saw_heart_palette = true;
                game.select_option(0);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 安養寺姫芽: {other:?}"),
        }
    }
    if which == 0 {
        assert!(saw_heart_palette, "option 1 must offer the four-colour heart pick");
    }
    (
        game,
        hime,
        saw_fork.unwrap_or_else(|| "no choice offered".to_string()),
    )
}

#[test]
fn hime_bp8_006_offers_the_two_printed_options_and_grants_only_the_picked_heart() {
    let (game, hime, fork) = hime_choice(0, true);
    assert_eq!(fork, "choice", "「以下から1つを選ぶ」 must be a real fork");
    assert_eq!(
        game.state.mods.get_heart_modifier(hime, HeartColor::Heart01),
        1,
        "picking heart01 grants exactly one heart01 until live end"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(hime, HeartColor::Heart04),
        0,
        "the unpicked heart04 must stay at zero — the two options are exclusive"
    );
}

// ---------------------------------------------------------------------------
// 4. PL!-bp8-017-N 小泉花陽 — revealed cost card to the deck bottom
// ---------------------------------------------------------------------------

#[test]
fn hanayo_bp8_017_bottomdecks_the_revealed_card_then_looks_at_five() {
    let mut game = setup();
    let hanayo = game.id("PL!-bp8-017-N");
    let cost_card = game.id(BLADELESS);
    let mus_card = game.id(MUSE_A);
    game.add_to_hand(hanayo);
    game.add_to_hand(cost_card);
    game.add_to_hand(game.new_id(FILLER));
    // Deck top five: one μ's card first, four fillers behind it.
    game.state.player1.main_deck.cards.insert(0, mus_card);
    for _ in 0..4 {
        game.state.player1.main_deck.cards.insert(1, game.new_id(FILLER));
    }
    game.give_energy(20);
    game.play_to_stage(hanayo, MemberArea::Center);

    let mut saw_cost_pick = false;
    let mut saw_take_pick = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone,
                count,
                allow_skip,
                ..
            } if zone == "hand" => {
                assert_eq!(count, 1, "the optional reveal takes one hand member");
                assert!(allow_skip, "「公開してもよい」 is skippable");
                saw_cost_pick = true;
                let hand = &game.state.player1.hand.cards;
                let idx = hand.iter().position(|&id| id == cost_card).expect("cost card in hand");
                game.select_indices(&[idx]);
            }
            Choice::SelectCard {
                zone,
                allow_skip,
                ..
            } if zone == "looked_at" => {
                assert!(allow_skip, "「手札に加えてもよい」 is skippable");
                saw_take_pick = true;
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 小泉花陽: {other:?}"),
        }
    }
    assert!(saw_cost_pick, "the reveal cost must be offered");
    assert!(saw_take_pick, "the five-card look must offer a μ's card");
    assert!(
        !game.state.player1.hand.cards.contains(&cost_card),
        "the revealed card left the hand"
    );
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        deck.last().copied(),
        Some(cost_card),
        "the printed destination of the REVEALED card is the deck bottom"
    );
    assert!(
        game.state.player1.hand.cards.contains(&mus_card),
        "the μ's card from the five looked-at cards reached the hand"
    );
}

// ---------------------------------------------------------------------------
// 5. PL!N-bp8-009-P ab#1 — 「これにより…」 gates leg 1, then leg 2
// ---------------------------------------------------------------------------

#[test]
fn rina_bp8_009_live_start_moves_the_live_card_then_a_discard_live() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-009-P");
    game.add_to_stage(MemberArea::Center, rina);
    // The cost mills the bottom card; make it a live card so leg 1 is allowed.
    let bottom_live = game.id("PL!-sd1-020-SD");
    game.state.player1.main_deck.cards.push(bottom_live);
    // A score≤2 虹ヶ咲 live in the live zone for leg 1.
    let niji_live = game.id(NIJI_LIVE_2);
    game.state.player1.live_card_zone.cards.push(niji_live);
    game.assert_card_score(niji_live, 2);
    // A different live in the discard for leg 2.
    let discard_live = game.id("PL!-sd1-021-SD");
    game.add_to_discard(discard_live);

    fire_live_start(&mut game, rina);

    let mut answered_gate = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectTarget { target, .. } if target == "pay_optional_cost:skip_optional_cost" => {
                answered_gate = true;
                game.select_choice_option(1); // pay the deck-bottom mill
            }
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                // Mill-then-discard resolution: a card selection, not a decline.
                game.assert_pending_choice_type("SelectCard", "discard from milled cards");
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 天王寺璃奈 live start: {other:?}"),
        }
    }
    assert!(answered_gate, "the deck-bottom mill must be optional and ASK");
    assert!(
        game.state.player1.main_deck.cards.first().copied() == Some(niji_live),
        "leg 1 must move the score≤2 虹ヶ咲 live from the live zone to the deck top"
    );
    assert!(
        game.state.player1.live_card_zone.cards.contains(&discard_live),
        "leg 2 must put a discard live face-up into the live card zone"
    );
}

#[test]
fn rina_bp8_009_live_start_does_nothing_when_the_milled_card_is_not_a_live() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-009-P");
    game.add_to_stage(MemberArea::Center, rina);
    game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    let niji_live = game.id(NIJI_LIVE_2);
    game.state.player1.live_card_zone.cards.push(niji_live);
    let discard_live = game.id("PL!-sd1-021-SD");
    game.add_to_discard(discard_live);

    fire_live_start(&mut game, rina);
    let mut answered_gate = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectTarget { target, .. } if target == "pay_optional_cost:skip_optional_cost" => {
                answered_gate = true;
                game.select_choice_option(1);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    assert!(answered_gate, "the optional cost is still offered");
    assert!(
        game.state.player1.live_card_zone.cards.contains(&niji_live),
        "a member card at the deck bottom must not move the live-zone card"
    );
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&discard_live),
        "and the 「そうしたとき」 leg must not run either"
    );
}

/// Q332 (`qa_data.json`) — a refresh performed while paying 璃奈's live-start
/// cost still runs the payoff 可能な限り: leg 1 moves the qualifying live from
/// the live zone to the deck top; leg 2 (waitroom → live zone) is skipped when
/// no live card remains in the waitroom after the refresh.
#[test]
fn q332_refresh_during_live_start_cost_skips_the_waitroom_leg() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-009-R＋");
    game.assert_card_identity(rina, "PL!N-bp8-009-R＋");
    game.add_to_stage(MemberArea::Center, rina);

    // Deck holds exactly ONE live card. Milling it as the cost empties the
    // deck; the immediate refresh shuffles it back, leaving the waitroom empty
    // for leg 2 — exactly Q332's premise.
    game.state.player1.main_deck.cards.clear();
    game.state.player1.waitroom.cards.clear();
    let bottom_live = game.new_id("PL!-sd1-020-SD");
    game.state.player1.main_deck.cards.push(bottom_live);

    // A score≤2 虹ヶ咲 live in the live zone for leg 1.
    let niji_live = game.id(NIJI_LIVE_2);
    game.state.player1.live_card_zone.cards.push(niji_live);
    game.assert_card_score(niji_live, 2);

    fire_live_start(&mut game, rina);
    loop {
        let Some(choice) = game.state.get_pending_choice().cloned() else {
            break;
        };
        match choice {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" => {
                game.select_choice_option(1); // pay the deck-bottom mill
            }
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("Q332: unexpected prompt: {other:?}"),
        }
    }

    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "Q332 premise: paying the cost refreshed the deck"
    );
    assert!(
        game.state.player1.main_deck.cards.first().copied() == Some(niji_live),
        "Q332: leg 1 still moves the qualifying live to the deck top"
    );
    assert!(
        !game.state.player1.live_card_zone.cards.iter().any(|c| *c != niji_live),
        "Q332: leg 2 is skipped — no live card remains in the waitroom"
    );
}



