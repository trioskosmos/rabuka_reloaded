//! Wave 10 (first block) of ver.1.09 / BP08 — split out of
//! `ver109_bp08_test.rs` (T6): sections 43–49 (Kasumi, Mia, Shioriko, Umi,
//! Honoka, Rina Start, Tomodachi ab#1). Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const W7_MUS_LIVE: &str = "PL!-bp3-020-L"; // μ's live, score 2
const W7_MUS_MEMBER: &str = "PL!-sd1-010-SD"; // μ's member, cost 4
const W7_HASU_LIVE_3: &str = "PL!HS-bp6-026-L"; // 蓮ノ空 live, score 3
const W7_NIJI_BLADELESS: &str = "PL!N-bp1-018-N"; // 虹ヶ咲, no blade heart
const W7_NIJI_BLADELESS_2: &str = "PL!N-bp1-020-N"; // 虹ヶ咲, no blade heart
const W7_NIJI_WITH_BLADE: &str = "PL!N-bp1-003-P"; // 虹ヶ咲, prints b_heart05
const W9_MUS_NO_BLADE: &str = "PL!-bp6-001-P";
const W9_MUS_BLADE: &str = "PL!-PR-017-PR";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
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
