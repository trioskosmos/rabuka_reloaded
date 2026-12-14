use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn pl_s_bp6_007_r_energy_cost_grants_aqours_constant_score_abilities() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id("PL!S-bp6-007-R");
    game.add_to_stage(MemberArea::Center, hanamaru);
    let aqours_friend = game.id("PL!S-pb1-010-PR");
    // PL!S-bp6-007-R and PL!S-pb1-007-R are one letter apart AND both print
    // 国木田花丸 — the identity pin added here caught that the old fixture was
    // staging a second copy of 花丸, so "up to TWO 『Aqours』 members" was being
    // read off two copies of one character. 高海千歌 is a genuinely different
    // 『Aqours』 member, which is what the printed claim needs.
    game.assert_card_identity(hanamaru, "PL!S-bp6-007-R");
    game.assert_card_identity(aqours_friend, "PL!S-pb1-010-PR");
    game.assert_distinct_card_names(hanamaru, aqours_friend, "花丸 and her Aqours friend");
    game.add_to_stage(MemberArea::LeftSide, aqours_friend);
    let outsider = game.id(FILLER);
    game.add_to_stage(MemberArea::RightSide, outsider);
    game.state
        .player2
        .success_live_card_zone
        .add_card(game.id("PL!-sd1-019-SD"));
    game.state
        .player2
        .success_live_card_zone
        .add_card(game.new_id("PL!-sd1-019-SD"));
    game.give_energy(2);
    let hand_before = game.state.player1.hand.cards.len();
    fire_trigger(
        &mut game,
        hanamaru,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
    );
    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        game.assert_choice_kind(&["SelectCard", "SelectTarget"]);
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_option(0),
            Some("SelectCard") => game.select_indices(&[0, 1]),
            _ => panic!("unreachable: no other prompt kind is expected here"),
        }
    }
    assert!(game.state.player1.energy_zone.active_count() <= 2, "sanity");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "energy payment leaves hand alone"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 2,
        "up to TWO 『Aqours』 members each gain ライブの合計スコア+1 (the \
         non-『Aqours』 member on the right is not counted)"
    );
}

#[test]
fn hanamaru_q_constant_score_success_threshold_matrix() {
    for success_count in 0..=3 {
        let db = load_real_database();
        let mut game = TestGame::new(db);
        let hanamaru = game.id("PL!S-bp6-007-R");
        game.add_to_stage(MemberArea::Center, hanamaru);
        for _ in 0..success_count {
            game.state
                .player2
                .success_live_card_zone
                .add_card(game.new_id("PL!-sd1-019-SD"));
        }
        game.give_energy(2);
        fire_trigger(
            &mut game,
            hanamaru,
            AbilityTrigger::LiveStart,
            "ライブ開始時",
        );
        let mut guard = 0;
        while game.has_pending_choice() && guard < 8 {
        game.assert_choice_kind(&["SelectCard", "SelectTarget"]);
            guard += 1;
            game.select_indices(&[0, 1]);
        }
        assert_eq!(
            game.state.mods.p1_constant_total_score_bonus,
            i16::from(u8::from(success_count >= 2)),
            "success_count={success_count}"
        );
    }
}

/// The option texts the cost prompt is offering, in printed order.
fn cost_option_texts(game: &TestGame) -> Vec<String> {
    match game.get_pending_choice() {
        Choice::SelectTarget {
            target, options, ..
        } => {
            assert_eq!(
                target, "choice_condition",
                "the prompt must be the cost-option route, not some other SelectTarget"
            );
            options.clone().unwrap_or_default()
        }
        other => panic!("expected the cost choice, got {other:?}"),
    }
}

/// Board for the choice-cost branch tests: Hanamaru centre, one Aqours ally
/// left, a non-Aqours member right, `hand` filler cards in hand, and NO
/// active energy (the default TestGame energy is 0).
fn choice_board(hand: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hanamaru = game.id("PL!S-bp6-007-R");
    game.assert_card_identity(hanamaru, "PL!S-bp6-007-R");
    game.add_to_stage(MemberArea::Center, hanamaru);
    let aqours_friend = game.id("PL!S-pb1-010-PR");
    game.assert_card_identity(aqours_friend, "PL!S-pb1-010-PR");
    game.add_to_stage(MemberArea::LeftSide, aqours_friend);
    let outsider = game.id(FILLER);
    game.add_to_stage(MemberArea::RightSide, outsider);
    // The printed condition gates the grant on the opponent holding 2+
    // success-zone lives (same seeding as the energy-pay test above);
    // without it the effect correctly does not resolve.
    game.state
        .player2
        .success_live_card_zone
        .add_card(game.id("PL!-sd1-019-SD"));
    game.state
        .player2
        .success_live_card_zone
        .add_card(game.new_id("PL!-sd1-019-SD"));
    for _ in 0..hand {
        let card = game.new_id(FILLER);
        game.state.player1.hand.cards.push(card);
    }
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "fixture invariant: no active energy, so the pay-2-energy branch is unpayable"
    );
    (game, hanamaru)
}

/// idx562's cost is 「{{E}}{{E}}を支払うか、手札を2枚控え室に置いてもよい」:
/// with 0 active energy the pay-energy branch cannot be paid, so only the
/// discard branch may be offered. Before the R1 fix the pay-energy branch
/// defaulted to "payable" and both options were offered.
#[test]
fn hanamaru_energy_branch_unpayable_offers_only_discard() {
    let (mut game, hanamaru) = choice_board(2);
    fire_trigger(
        &mut game,
        hanamaru,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the choice cost is put to the player"
    );
    let options = cost_option_texts(&game);
    assert_eq!(
        options.len(),
        1,
        "only the discard branch is payable with 0 active energy: {options:?}"
    );
    assert!(
        options[0].contains("控え室"),
        "the surviving option is the discard-2 payment: {options:?}"
    );
    game.select_option(0);
    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        game.assert_choice_kind(&["SelectCard", "SelectTarget"]);
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_option(0),
            Some("SelectCard") => game.select_indices(&[0, 1]),
            _ => panic!("unreachable: no other prompt kind is expected here"),
        }
    }
    assert_eq!(
        game.state.player1.hand.cards.len(),
        0,
        "the discard branch was paid: both hand cards left"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "no energy was (or could be) paid"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 2,
        "paying by discard grants the same printed bonus: up to TWO 『Aqours』 \
         members each +1 (Hanamaru + her Aqours friend)"
    );
}

/// With 0 active energy AND a 1-card hand, neither branch of Hanamaru's
/// choice cost can be paid, so the ability must not resolve: no prompt, no
/// bonus, hand untouched. Before the R1 fix the pay-energy branch was
/// counted payable, so a cost prompt was offered anyway.
#[test]
fn hanamaru_no_payable_cost_branch_resolves_nothing() {
    let (mut game, hanamaru) = choice_board(1);
    fire_trigger(
        &mut game,
        hanamaru,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
    );
    assert!(
        !game.has_pending_choice(),
        "no cost prompt may be offered when neither branch is payable"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "the hand is untouched when the cost cannot be paid"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "the constant score bonus is not granted for free"
    );
}
