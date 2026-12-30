//! Regression pins for legal-action vs. executor parity bugs caught by the
//! 30-deck real-deck arena sweep (`arena30_v7.err`, 13 -> 3 errors across 120 games).
use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

/// Bug 1: `cannot_activate` / `cannot_activate_by_effect` must withhold
/// `UseAbility` offers in `get_available_actions` (previously offered and then
/// rejected by `handle_use_ability`, causing 5× retry loops in `bot_arena`).
#[test]
fn prohibited_activation_withholds_use_ability_actions() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // PL!HS-bp1-003-P has a stage 起動 (E1: recover cost<=4 蓮ノ空 member).
    let kozue = game.id("PL!HS-bp1-003-P");
    let wr_target = game.new_id("PL!HS-bp1-013-N");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.give_energy(4);
    game.state.player1.stage.stage = [kozue, -1, -1];
    game.state.player1.waitroom.cards.push(wr_target);
    game.advance_to_phase(Phase::Main);

    let before = generate_possible_actions(&game.state);
    assert!(
        before.iter().any(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(kozue)
        }),
        "precondition: Kozue's 起動 must be offered when not prohibited (actions={:?})",
        before.iter().map(|a| a.action_type).collect::<Vec<_>>()
    );

    game.state
        .prohibition_effects
        .push(rabuka_engine::types::Prohibition::Action(
            "cannot_activate".to_string(),
        ));
    let after = generate_possible_actions(&game.state);
    assert!(
        !after.iter().any(|a| a.action_type == ActionType::UseAbility),
        "no UseAbility action may be offered while cannot_activate is active"
    );
}

/// Bug 2: a hand-only `起動` card (`PL!HS-bp6-014-R` 安養寺姫芽) sitting on
/// stage must NOT be offered as a stage `UseAbility` action.
#[test]
fn hand_only_kido_on_stage_is_not_offered_as_use_ability() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let hime = game.id("PL!HS-bp6-014-R");
    game.assert_card_identity(hime, "PL!HS-bp6-014-R");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [hime, -1, -1];
    game.advance_to_phase(Phase::Main);

    let actions = generate_possible_actions(&game.state);
    assert!(
        !actions
            .iter()
            .any(|a| a.action_type == ActionType::UseAbility && a.parameters.as_ref().and_then(|p| p.card_id) == Some(hime)),
        "hand-only 起動 must not be offered while the card is on stage"
    );
}

/// Bug 3: `validate_leaf_cost_for` must resolve the cost player from the
/// activating card's owner, not a stale `gs.activating_card` left over from P1.
#[test]
fn p2_reveal_cost_offer_checks_p2_hand_not_stale_p1_activating_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // PL!HS-bp5-001-R＋ ab#1: 起動 E2 + reveal 1 live card from hand.
    let kaho_p2 = game.new_id("PL!HS-bp5-001-R＋");
    let p1_stage = game.new_id(FILLER);
    let p1_live = game.new_id("PL!HS-bp1-019-SECL");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    game.state.player1.stage.stage = [p1_stage, -1, -1];
    game.state.player2.stage.stage = [kaho_p2, -1, -1];
    game.give_energy_for(Side::P2, 4);
    game.advance_to_phase(Phase::Main);

    // Switch to P2's Main phase, leave P1's card in `activating_card`, put a
    // live card ONLY in P1's hand (P2's hand is empty).
    game.set_active_side(Side::P2);
    game.state.activating_card = Some(p1_stage);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(p1_live);
    game.state.player2.hand.cards.clear();

    let actions = generate_possible_actions(&game.state);
    assert!(
        !actions.iter().any(|a| {
            a.action_type == ActionType::UseAbility && a.parameters.as_ref().and_then(|p| p.card_id) == Some(kaho_p2)
        }),
        "P2's reveal-cost 起動 must not be offered when P2 has no live card in hand (even if P1 does)"
    );
}

/// Bug 4: an optional compound `PayEnergy + MoveCards` cost (`PL!HS-pb1-007-R`
/// セラス: E2 + discard 1 hand card) must auto-decline cleanly when active
/// energy is insufficient, rather than opening a doomed hand `SelectCard` prompt.
#[test]
fn optional_compound_energy_plus_hand_cost_auto_declines_without_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let seles = game.id("PL!HS-pb1-007-R");
    game.assert_card_identity(seles, "PL!HS-pb1-007-R");
    let extra_hand = game.new_id(FILLER);
    let wr_card = game.new_id("PL!HS-bp1-019-SECL");
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Give exact energy to play Seles (cost 13) so 0 active energy remains when
    // her 登場 ability fires!
    let seles_cost = game.db.get_card(seles).unwrap().cost.unwrap() as usize;
    game.give_energy(seles_cost);
    game.advance_to_phase(Phase::Main);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(seles);
    game.state.player1.hand.cards.push(extra_hand);
    game.state.player1.waitroom.cards.push(wr_card);

    game.play_to_stage(seles, MemberArea::Center);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: 0 active energy after playing Seles"
    );
    assert!(
        !game.has_pending_choice(),
        "optional E2 + hand-1 cost must auto-decline when active energy < 2 instead of prompting"
    );
    assert!(
        game.state.player1.hand.cards.contains(&extra_hand),
        "auto-declining must leave hand untouched"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr_card),
        "auto-declining must not recover from waitroom"
    );
}

/// Bug 5 (100-deck sweep): `get_change_state_candidates` must resolve the cost
/// player from `activating_card`, not a stale `gs.activating_card` from P1.
/// Otherwise P2's waited Honoka (`PL!-bp3-001-P`: 起動 wait self) sees P1's
/// active stage member and offers an unpayable `UseAbility`.
#[test]
fn p2_wait_cost_offer_checks_p2_stage_not_stale_p1_activating_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka_p2 = game.new_id("PL!-bp3-001-P");
    let p1_stage = game.new_id(FILLER);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    game.state.player1.stage.stage = [p1_stage, -1, -1];
    game.state.player2.stage.stage = [honoka_p2, -1, -1];
    // Honoka on P2's stage is already WAIT, so her self-wait 起動 is unpayable.
    game.state
        .mods
        .add_orientation_modifier(honoka_p2, "wait");
    game.advance_to_phase(Phase::Main);

    game.set_active_side(Side::P2);
    game.state.activating_card = Some(p1_stage);

    let actions = generate_possible_actions(&game.state);
    assert!(
        !actions.iter().any(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(honoka_p2)
        }),
        "P2's self-wait 起動 must not be offered when Honoka is already WAIT (even with P1 active stage)"
    );
}

/// Bug 6 (100-deck sweep): mandatory multi-member select shortfall (Q306:
/// 渡辺曜 `PL!S-bp7-005-R＋` needs 2 stage members) must withhold `UseAbility`
/// in `generate_possible_actions` rather than offering and failing at execution.
#[test]
fn mandatory_multi_select_shortfall_withholds_use_ability_offer() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.new_id("PL!S-bp7-005-R＋");
    let other_aqours = game.new_id("PL!S-PR-015-PR");
    let hand_cost_1 = game.new_id(FILLER);
    let hand_cost_2 = game.new_id(FILLER);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    game.give_energy(4);
    game.state.player1.stage.stage = [-1, you, -1];
    game.state.player1.hand.cards.push(hand_cost_1);
    game.state.player1.hand.cards.push(hand_cost_2);
    game.advance_to_phase(Phase::Main);

    let actions_alone = generate_possible_actions(&game.state);
    assert!(
        !actions_alone.iter().any(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(you)
        }),
        "You's 2-member mandatory select 起動 must NOT be offered with only 1 member on stage"
    );

    // Adding a second Aqours member makes the 2-member select payable -> offered.
    game.state.player1.stage.stage[MemberArea::RightSide as usize] = other_aqours;
    let actions_pair = generate_possible_actions(&game.state);
    assert!(
        actions_pair.iter().any(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(you)
        }),
        "You's 起動 must be offered once 2 Aqours members are on stage"
    );
}
