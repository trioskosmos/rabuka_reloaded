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

// ---------------------------------------------------------------------------
// 6. PL!-bp8-024-L SUNNY DAY SONG — blades on the SELECTED member
// ---------------------------------------------------------------------------

fn sunny_blades(opponent: &[(&str, bool)]) -> (i16, i16) {
    let mut game = setup();
    let live = game.id("PL!-bp8-024-L");
    let chosen = game.id(MUSE_A);
    let other = game.id(MUSE_B);
    game.add_to_stage(MemberArea::Center, chosen);
    game.add_to_stage(MemberArea::LeftSide, other);
    for (no, _) in opponent {
        let id = game.id(no);
        let slot = game
            .state
            .player2
            .stage
            .stage
            .iter()
            .position(|&x| x == -1)
            .expect("free opponent slot");
        game.state.player2.stage.stage[slot] = id;
    }
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "stage" => {
                let hand = &game.state.player1.stage.stage;
                let idx = hand.iter().position(|&id| id == chosen).expect("μ's member on stage");
                game.select_indices(&[idx]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in SUNNY DAY SONG: {other:?}"),
        }
    }
    (
        game.state.mods.get_blade_modifier(chosen),
        game.state.mods.get_blade_modifier(other),
    )
}

#[test]
fn sunny_day_song_bp8_024_grants_blades_to_the_selected_member_only() {
    let (selected, unselected) = sunny_blades(&[(MUSE_A, false), (MUSE_B, false)]);
    assert_eq!(
        selected, 1,
        "one opponent member whose name differs from the selected one → one blade"
    );
    assert_eq!(unselected, 0, "the other μ's member gains nothing");
}

// ---------------------------------------------------------------------------
// 8. The remaining fixture-only pin groups (no parser/engine change needed)
// ---------------------------------------------------------------------------

const BLADE_HEART_MEMBER: &str = "PL!-PR-003-PR"; // 南 ことり, b_heart03
const COST_TWO_MEMBER: &str = "PL!-PR-014-PR"; // 園田海未, printed cost 2
const COST_13_NO_BLADE_HEART: &str = "PL!N-PR-005-PR"; // 桜坂しずく, cost 13

#[test]
fn karaka_bp8_004_start_recovers_only_a_blade_heart_member() {
    let mut game = setup();
    let kar = game.id("PL!N-bp8-004-P");
    let target = game.id(BLADE_HEART_MEMBER);
    let other = game.id(NIJI_A);
    game.add_to_hand(kar);
    game.add_to_discard(target);
    game.add_to_discard(other);
    game.give_energy(10);
    assert!(
        game.try_activate_ability(kar).is_ok(),
        "the 起動 must be available from the hand"
    );
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                let idx = game
                    .state
                    .player1
                    .waitroom
                    .cards
                    .iter()
                    .position(|&id| id == target)
                    .expect("only the blade-heart member is offered");
                game.select_indices(&[idx]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 朝香果林 起動: {other:?}"),
        }
    }
    assert!(
        game.state.player1.hand.cards.contains(&target),
        "the blade-heart member reached the hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "the bladeless member stayed in the waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&kar),
        "the activating card was discarded as the printed cost"
    );
}

#[test]
fn karaka_bp8_004_live_start_bottomdecks_the_revealed_card_and_gains_a_heart() {
    let mut game = setup();
    let kar = game.id("PL!N-bp8-004-P");
    let reveal = game.id(NIJI_A);
    game.add_to_stage(MemberArea::Center, kar);
    game.add_to_hand(reveal);
    fire_live_start(&mut game, kar);
    let mut saw_gate = false;
    let mut saw_palette = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectHeartColor { options, .. } => {
                assert_eq!(
                    options,
                    ["heart01", "heart02", "heart03", "heart04", "heart05", "heart06"],
                    "「好きなハートの色を1つ指定する」 offers the six colours"
                );
                saw_palette = true;
                game.select_option(0);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 朝香果林 live start: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional reveal must be offered");
    assert!(saw_palette, "the heart-colour choice must be offered");
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(reveal),
        "「これにより公開したカードをデッキの一番上に置く」"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kar, HeartColor::Heart01),
        1,
        "one chosen heart until live end"
    );
}

#[test]
fn karin_bp8_006_debut_takes_one_nijigasaki_card_from_the_five_looked_at() {
    let mut game = setup();
    let karin = game.id("PL!N-bp8-006-P");
    let take = game.id(NIJI_A);
    game.add_to_hand(karin);
    game.add_to_hand(game.new_id(FILLER));
    game.give_energy(20);
    // Shield the first draw, then put the target at deck[1] so it survives the
    // single phase draw if the fixture is ever driven through a phase.
    game.state.player1.main_deck.cards.insert(0, game.new_id(FILLER));
    game.state.player1.main_deck.cards.insert(1, take);
    game.play_to_stage(karin, MemberArea::Center);
    let mut saw_gate = false;
    let mut saw_look = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(allow_skip, "「置いてもよい」 is skippable");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "looked_at" => {
                saw_look = true;
                assert!(
                    game.state.looked_at_cards.contains(&take),
                    "the 虹ヶ咲 member is among the five"
                );
                // The prompt is already filtered to the single matching card,
                // so its option index is 0 — not the card's absolute position
                // inside `looked_at_cards`.
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 近江彼方 debut: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional hand cost must be offered");
    assert!(saw_look, "the five-card look must be offered");
    assert!(
        game.state.player1.hand.cards.contains(&take),
        "the 虹ヶ咲 member was taken into the hand"
    );
}

/// Declining the optional hand discard must skip the five-card look entirely:
/// the seeded 虹ヶ咲 member stays in the deck and never reaches hand.
#[test]
fn karin_bp8_006_declined_cost_takes_nothing() {
    let mut game = setup();
    let karin = game.id("PL!N-bp8-006-P");
    let take = game.id(NIJI_A);
    game.add_to_hand(karin);
    game.add_to_hand(game.new_id(FILLER));
    game.give_energy(20);
    game.state.player1.main_deck.cards.insert(0, game.new_id(FILLER));
    game.state.player1.main_deck.cards.insert(1, take);
    game.play_to_stage(karin, MemberArea::Center);

    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "「置いてもよい」 is skippable");
                game.select_indices(&[]); // decline
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the declined 彼方 debut: {other:?}"),
        }
    }

    assert!(
        !game.state.player1.hand.cards.contains(&take),
        "declining the cost skips the look: no 虹ヶ咲 member is taken"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&take),
        "and the seeded card stays in the deck"
    );
}

#[test]
fn emma_bp8_008_start_reveals_self_and_waits_a_cost_two_opponent() {
    let mut game = setup();
    let emma = game.id("PL!N-bp8-008-P");
    let niji = game.id(NIJI_A);
    let victim = game.id(COST_TWO_MEMBER);
    game.add_to_stage(MemberArea::Center, niji);
    game.state.player2.stage.stage[1] = victim;
    game.add_to_hand(emma);
    game.give_energy(20);
    assert!(
        game.try_activate_ability(emma).is_ok(),
        "「このカードが手札にある場合のみ起動できる」"
    );
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in エマ・ヴェルデ 起動: {other:?}"),
        }
    }
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(emma),
        "「このカードをデッキの一番下に置く」"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "the cost≤2 opponent member was waited"
    );
}

/// The ウェイト clause is bounded by 「コスト2以下」: a cost-11 opponent
/// member must remain active even though a cheaper colleague is waited.
#[test]
fn emma_bp8_008_does_not_wait_a_cost_eleven_opponent_member() {
    let mut game = setup();
    let emma = game.id("PL!N-bp8-008-P");
    let niji = game.id(NIJI_A);
    let cheap = game.id(COST_TWO_MEMBER);
    let pricey = game.id("PL!S-bp5-002-R\u{ff0b}"); // cost 11 > 2
    game.assert_card_identity(pricey, "PL!S-bp5-002-R\u{ff0b}");
    game.add_to_stage(MemberArea::Center, niji);
    game.state.player2.stage.stage[1] = cheap;
    game.state.player2.stage.stage[0] = pricey;
    game.add_to_hand(emma);
    game.give_energy(20);
    assert!(game.try_activate_ability(emma).is_ok(), "the 起動 must be available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the cost-bounded エマ gate: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(pricey),
        None,
        "cost 11 exceeds the printed 2-or-less bound → stays active"
    );
}

#[test]
fn mia_bp8_011_live_success_may_mill_five_from_the_deck_top() {
    fn run(pay: bool) -> (TestGame, Vec<i16>) {
        let mut game = setup();
        let mia = game.id("PL!N-bp8-011-P");
        game.add_to_stage(MemberArea::Center, mia);
        // Mark the exact five printed cards. Mia's separate 自動 ability also
        // fires in this fixture (deck-count deltas are therefore 5 vs 7), so
        // identity — not net deck length — is the reliable assertion.
        let top_five: Vec<i16> = [MUSE_A, MUSE_B, NIJI_A, NIJI_B, BLADELESS]
            .into_iter()
            .map(|card_no| game.id(card_no))
            .collect();
        for (offset, &card_id) in top_five.iter().enumerate() {
            game.state.player1.main_deck.cards.insert(offset, card_id);
        }
        fire_trigger(&mut game, mia, AbilityTrigger::LiveSuccess, "ライブ成功時");
        let mut saw_gate = false;
        loop {
            if !game.has_pending_choice() {
                break;
            }
            let choice = game.get_pending_choice().clone();
            match choice {
                Choice::SelectTarget {
                    target,
                    allow_skip,
                    ..
                } if target == "pay_optional_cost:skip_optional_cost" => {
                    assert!(allow_skip, "「置いてもよい」 must be skippable");
                    saw_gate = true;
                    game.select_choice_option(if pay { 1 } else { 0 });
                }
                Choice::SelectCard { zone, .. } if zone == "hand" => {
                    // Five-card mill resolution: a card selection, not a decline.
                    game.assert_pending_choice_type("SelectCard", "mill five discard");
                    game.select_indices(&[0]);
                }
                Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
                other => panic!("unexpected prompt in ミア・テイラー live success: {other:?}"),
            }
        }
        assert!(saw_gate, "the five-card mill must be optional and ASK");
        (game, top_five)
    }
    let (paid, paid_top_five) = run(true);
    let (skipped, skipped_top_five) = run(false);

    let paid_waitroom = &paid.state.player1.waitroom.cards;
    for (offset, &card_id) in paid_top_five.iter().enumerate() {
        assert!(
            paid_waitroom.contains(&card_id),
            "accepted mill: deck top card #{} reached the waiting room",
            offset + 1
        );
    }
    assert!(
        skipped
            .state
            .player1
            .main_deck
            .cards
            .starts_with(&skipped_top_five),
        "declining leaves all five marked cards on top of the deck"
    );
}

#[test]
fn mia_bp8_011_refresh_draws_two_and_discards_one() {
    let mut game = setup();
    let mia = game.id("PL!N-bp8-011-P");
    game.add_to_stage(MemberArea::Center, mia);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    // A real refresh: empty the deck, then let `refresh()` recycle the 控え室.
    game.state.player1.main_deck.cards.clear();
    for _ in 0..6 {
        let id = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(id);
    }
    game.state.player1.refresh();
    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "setup: the deck must actually have refreshed"
    );
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_abilities_for_player(&pid);
    game.state.process_pending_auto_abilities(&pid);

    let mut saw_discard = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
                saw_discard = true;
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in ミア・テイラー refresh: {other:?}"),
        }
    }
    assert!(saw_discard, "「手札を1枚控え室に置く」 must ask");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "one card before + two drawn − one discarded = two in hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "exactly one card was discarded"
    );
}

#[test]
fn kotori_bp8_018_live_start_reveals_a_cost_11_bladeless_member_and_waits() {
    let mut game = setup();
    let hanayo = game.id("PL!N-bp8-018-N");
    let cost = game.id(COST_13_NO_BLADE_HEART);
    let victim = game.id("PL!-PR-001-PR"); // 高坂 穂乃果, cost 4 ≤ 11
    game.add_to_stage(MemberArea::Center, hanayo);
    game.add_to_hand(cost);
    game.state.player2.stage.stage[1] = victim;
    fire_live_start(&mut game, hanayo);
    let mut saw_gate = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone,
                allow_skip,
                cost_limit,
                ..
            } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                assert_eq!(cost_limit, Some(11), "「コスト11以上」 is the printed bound");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 近江彼方 live start: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional reveal must be offered");
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(cost),
        "「これにより公開したカードをデッキの一番下に置く」"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "a cost≤11 opponent member was waited"
    );
}

/// Negative for the optional reveal: with no cost≥11 bladeless 虹ヶ咲 member
/// in hand, declining the gate must leave the opponent active and the deck alone.
#[test]
fn kotori_bp8_018_declining_the_reveal_waits_nobody() {
    let mut game = setup();
    let hanayo = game.id("PL!N-bp8-018-N");
    let victim = game.id("PL!-PR-001-PR"); // cost 4 ≤ 11, so only the gate can stop it
    game.add_to_stage(MemberArea::Center, hanayo);
    game.add_to_hand(game.id(FILLER)); // cost 4 — below the printed 11
    game.state.player2.stage.stage[1] = victim;
    let deck0 = game.state.player1.main_deck.cards.len();
    fire_live_start(&mut game, hanayo);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                game.select_indices(&[]); // decline
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the declined 彼方 gate: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "no reveal → no cost≤11 opponent member is waited"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "and nothing was placed at the deck bottom"
    );
}

#[test]
fn rina_bp8_021_start_recovers_a_nijigasaki_live_and_cuts_the_next_set_limit() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-021-N");
    let live = game.id(NIJI_LIVE_2);
    let h1 = game.new_id(FILLER);
    let h2 = game.new_id(FILLER);
    game.add_to_stage(MemberArea::Center, rina);
    game.add_to_hand(h1);
    game.add_to_hand(h2);
    game.add_to_discard(live);
    game.give_energy(20);
    assert!(game.try_activate_ability(rina).is_ok(), "the 起動 must be available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 天王寺璃奈 起動: {other:?}"),
        }
    }
    assert!(
        game.state.player1.live_card_zone.cards.contains(&live),
        "the 虹ヶ咲 live reached the live-card zone"
    );
    assert_eq!(
        game.state.player1.live_card_set_limit_reduction,
        1,
        "「次のライブカードセットフェイズで…上限が1枚減る」"
    );
}

/// Negative for 「ライブカード置き場にカードがない場合」: when a live card is
/// already present, the 起動 must not recover another one from the discard.
#[test]
fn rina_bp8_021_does_not_recover_when_a_live_is_already_present() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-021-N");
    let live = game.id(NIJI_LIVE_2);
    game.add_to_stage(MemberArea::Center, rina);
    game.add_to_hand(game.new_id(FILLER));
    game.add_to_hand(game.new_id(FILLER));
    game.add_to_discard(live);
    game.state.player1.live_card_zone.cards.push(game.id("PL!-sd1-020-SD"));
    game.give_energy(20);
    assert!(game.try_activate_ability(rina).is_ok(), "the 起動 is still available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the gated 璃奈 起動: {other:?}"),
        }
    }
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&live),
        "the live-card zone was occupied, so the discard live is NOT recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "and it stays in the discard"
    );
}

