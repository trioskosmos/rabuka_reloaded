//! These three abilities were previously "covered" only because a combinatorial
//! fuzz test used their card numbers as discard fodder. Their own printed gates
//! are driven directly here, with both sides of each boundary.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::types::PositionChangeEvent;
use rabuka_engine::zones::MemberArea;

fn game() -> TestGame {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(30);
    game
}

fn drain_paying(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "fuzz-gap card: runaway prompt queue");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { .. } => game.select_option(1),
            Choice::SelectCard { count, .. } => {
                if count > 0 {
                    game.select_indices(&(0..count).collect::<Vec<_>>());
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in fuzz-gap card: {other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------
// PL!N-sd1-007 起動 (turn 1): discard 2 hand → take a 虹ヶ咲 live from waitroom.
// ---------------------------------------------------------------------------

fn run_setsuna(has_live: bool) -> (TestGame, i16, i16) {
    let mut game = game();
    const SETSUNA: &str = "PL!N-sd1-007-SD";
    const NIJI_LIVE: &str = "PL!N-bp1-026-L";
    let me = game.id(SETSUNA);
    game.assert_card_identity(me, SETSUNA);
    game.add_to_stage(MemberArea::Center, me);
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
    let live = game.id(NIJI_LIVE);
    if has_live {
        game.state.player1.waitroom.cards.push(live);
    }
    game.activate_ability(me);
    drain_paying(&mut game);
    (game, me, live)
}

#[test]
fn n_sd1_007_retrieves_a_nijigasaki_live_from_waitroom() {
    let (game, _me, live) = run_setsuna(true);
    assert!(
        game.state.player1.hand.cards.contains(&live),
        "the 虹ヶ咲 live in the waitroom is fetched into hand"
    );
}

#[test]
fn n_sd1_007_no_eligible_live_adds_nothing() {
    let (game, _me, live) = run_setsuna(false);
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "no 虹ヶ咲 live in the waitroom → the retrieval adds nothing"
    );
}

// ---------------------------------------------------------------------------
// PL!S-bp7-016 常時: 3+ stage members → heart02/04/05.
// ---------------------------------------------------------------------------

#[test]
fn s_bp7_016_three_stage_members_grant_the_three_hearts() {
    let mut game = game();
    const HANAMARU: &str = "PL!S-bp7-016-N";
    let me = game.id(HANAMARU);
    game.assert_card_identity(me, HANAMARU);
    game.state.player1.stage.stage = [
        me,
        game.new_id("PL!-sd1-010-SD"),
        game.new_id("PL!-sd1-010-SD"),
    ];
    game.state.recalculate_constants();
    for color in [HeartColor::Heart02, HeartColor::Heart04, HeartColor::Heart05] {
        assert_eq!(
            game.state.mods.get_heart_modifier(me, color),
            1,
            "3 members on stage → exactly one of each printed heart"
        );
    }
}

#[test]
fn s_bp7_016_two_stage_members_grant_no_hearts() {
    let mut game = game();
    const HANAMARU: &str = "PL!S-bp7-016-N";
    let me = game.id(HANAMARU);
    game.state.player1.stage.stage = [me, game.new_id("PL!-sd1-010-SD"), -1];
    game.state.recalculate_constants();
    for color in [HeartColor::Heart02, HeartColor::Heart04, HeartColor::Heart05] {
        assert_eq!(
            game.state.mods.get_heart_modifier(me, color),
            0,
            "2 is one short of the printed 3-or-more gate"
        );
    }
}

// ---------------------------------------------------------------------------
// PL!SP-bp5-014 登場: if ANOTHER member moved area this turn → draw 1.
// ---------------------------------------------------------------------------

fn run_chisato(move_other: bool) -> (TestGame, i16, usize) {
    let mut game = game();
    const CHISATO: &str = "PL!SP-bp5-014-N";
    const MOVER: &str = "PL!SP-bp5-006-R";
    let me = game.id(CHISATO);
    game.assert_card_identity(me, CHISATO);
    let mover = game.id(MOVER);
    game.add_to_stage(MemberArea::RightSide, mover);
    game.state.player1.hand.cards.push(me);
    game.give_energy(20);

    if move_other {
        game.activate_ability(mover);
        assert!(game.has_pending_choice(), "the mover must offer a position choice");
        let actions = game.generated_actions();
        let action = actions
            .iter()
            .find(|a| {
                a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition
                    && a.description.contains('左')
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    a.action_type == rabuka_engine::game_setup::ActionType::ChoicePosition
                })
            })
            .expect("a position option must exist");
        let p = action.parameters.as_ref().expect("params");
        rabuka_engine::turn::TurnEngine::resume_with_choice(
            &mut game.state,
            p.card_id,
            p.card_indices.clone(),
        )
        .expect("position change failed");
    }

    let deck_before = game.state.player1.main_deck.cards.len();
    game.play_to_stage(me, MemberArea::Center);
    drain_paying(&mut game);
    let drawn = deck_before - game.state.player1.main_deck.cards.len();
    (game, me, drawn)
}

#[test]
fn sp_bp5_014_other_member_moved_area_draws_one() {
    let (_game, _me, drawn) = run_chisato(true);
    assert_eq!(
        drawn, 1,
        "another member moved area this turn → the 登場 draws exactly one"
    );
}

#[test]
fn sp_bp5_014_without_an_area_move_draws_nothing() {
    let (_game, _me, drawn) = run_chisato(false);
    assert_eq!(
        drawn, 0,
        "no other member moved this turn → the draw clause is inert"
    );
}

// ---------------------------------------------------------------------------
// has_moved subject resolution (temporal this_turn):
//   * PL!SP-bp5-014 self-move must NOT satisfy 「ほかのメンバー」 (exclude_self)
//   * PL!SP-sd2-003-SD2 self-move MUST satisfy 「このメンバー」 (self_target),
//     another member's move must NOT
// These fail under the old any-member scan (which credited any mover).
// ---------------------------------------------------------------------------

/// Manually move a member between stage slots, recording the same movement
/// facts a real repositioning ability would (ability_chain_combo idiom).
fn manually_move_stage(game: &mut TestGame, cid: i16, from: usize, to: usize) {
    game.state.player1.stage.stage[from] = -1;
    game.state.player1.stage.stage[to] = cid;
    game.state.position_change_events.push(PositionChangeEvent {
        moved_card_id: cid,
        old_position: from as u8,
        new_position: to as u8,
        cause_card_id: None,
        cause_player_id: "p1".into(),
        effect_only: false,
    });
    game.state.record_card_movement(cid);
    game.state.push_movement_event(cid, "stage", "stage", None, "p1", false);
    game.state.position_change_occurred_this_turn = true;
}

#[test]
fn sp_bp5_014_self_move_alone_does_not_draw_on_debut() {
    let mut game = game();
    const CHISATO: &str = "PL!SP-bp5-014-N";
    let me = game.id(CHISATO);
    game.assert_card_identity(me, CHISATO);
    game.state.player1.stage.stage = [-1, me, -1];

    // Only Chisato herself moved this turn — 「ほかのメンバー」 excludes her.
    manually_move_stage(&mut game, me, 1, 0);
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected prompt kinds: {seen:?}"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        0,
        "self-move alone must not satisfy the other-member draw clause"
    );
}

#[test]
fn sp_sd2_003_self_move_draws_bonus_card() {
    let mut game = game();
    const CHISATO_SD2: &str = "PL!SP-sd2-003-SD2";
    let me = game.id(CHISATO_SD2);
    game.assert_card_identity(me, CHISATO_SD2);
    game.state.player1.stage.stage = [-1, me, -1];

    manually_move_stage(&mut game, me, 1, 0);
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected prompt kinds: {seen:?}"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        2,
        "「このメンバーが移動している場合」: base draw + bonus draw"
    );
}

#[test]
fn sp_sd2_003_other_member_move_does_not_draw_bonus() {
    let mut game = game();
    const CHISATO_SD2: &str = "PL!SP-sd2-003-SD2";
    let me = game.id(CHISATO_SD2);
    game.assert_card_identity(me, CHISATO_SD2);
    let other = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [other, me, -1];

    // Only the OTHER member moved; Chisato herself stayed put.
    manually_move_stage(&mut game, other, 0, 2);
    let deck_before = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let seen = game.drain_choices();
    assert!(
        seen.iter().all(|k| *k == "SelectAutoAbility"),
        "unexpected prompt kinds: {seen:?}"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        1,
        "another member's move must not satisfy the self-subject bonus draw"
    );
}

// ---------------------------------------------------------------------------
// PL!SP-bp2-002 登場: look top 3, optionally take a cost>=11 card into hand.
// ---------------------------------------------------------------------------

fn run_keke(top: &[&str]) -> (TestGame, i16, i16) {
    let mut game = game();
    const KEKE: &str = "PL!SP-bp2-002-P";
    let me = game.id(KEKE);
    game.assert_card_identity(me, KEKE);
    game.state.player1.hand.cards.push(me);
    game.state.player1.main_deck.cards.clear();
    let mut ids = Vec::new();
    for no in top {
        let id = game.id(no); // id() consumes a copy — keep THIS id, don't re-resolve it
        ids.push(id);
        game.state.player1.main_deck.cards.insert(0, id);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.new_id("PL!-sd1-010-SD"));
    }
    game.play_to_stage(me, MemberArea::Center);
    drain_paying(&mut game);
    (game, me, ids[0])
}

#[test]
fn sp_bp2_002_takes_a_cost_eleven_card_from_the_look() {
    let (game, _me, prize) = run_keke(&["PL!-sd1-001-SD"]); // cost 11
    let hand_nos: Vec<String> = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .map(|&id| game.db.get_card(id).map(|c| c.card_no.to_string()).unwrap_or_default())
        .collect();
    assert!(
        game.state.player1.hand.cards.contains(&prize),
        "a cost-11 card among the three looked-at cards is added to hand; hand={hand_nos:?}"
    );
}

#[test]
fn sp_bp2_002_cost_ten_card_is_not_taken() {
    let (game, _me, prize) = run_keke(&["PL!-sd1-010-SD"]); // cost 4 < 11
    assert!(
        !game.state.player1.hand.cards.contains(&prize),
        "cost below 11 is filtered out — nothing is added to hand"
    );
}
