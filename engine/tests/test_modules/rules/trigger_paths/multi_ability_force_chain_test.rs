//! Combination coverage: ONE engine-level cause (a BiBi effect waiting an
//! opponent member, or an effect placing energy) must fan out to EVERY watcher
//! whose printed condition it satisfies — and to none whose cause scope it
//! does not. Single-ability tests cannot catch a watcher that stays dormant
//! when the cause comes from a different card.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::RecordedState;
use rabuka_engine::zones::MemberArea;

fn drain_combo(game: &mut TestGame) -> Vec<String> {
    let mut seen = Vec::new();
    game.state.process_pending_auto_abilities("p1");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 12, "combo chain: runaway prompt queue");
        let kind = game.pending_choice_type().unwrap_or_default();
        seen.push(kind);
        match choice {
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in combo chain: {other:?}"),
        }
        game.state.process_pending_auto_abilities("p1");
    }
    seen
}

// ─────────────────────────────────────────────────────────────────────────────
// One BiBi-caused wait → Maki draws + pb2-011 places a BiBi card under itself
// + pb2-015 offers its two-option choice.
// ─────────────────────────────────────────────────────────────────────────────

fn wait_fanout(bibi_cause: bool) -> (TestGame, Vec<String>, i16, i16, i16, usize) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    const MAKI: &str = "PL!-pb1-015-P\u{ff0b}";
    const UNDER: &str = "PL!-pb2-011-P\u{ff0b}";
    const CHOICE: &str = "PL!-pb2-015-P\u{ff0b}";
    const CAUSE: &str = "PL!-pb2-011-R"; // a BiBi member
    const OPP: &str = "PL!S-bp5-012-N"; // cost <= 4, active

    let maki = game.id(MAKI);
    let under = game.id(UNDER);
    let choice = game.id(CHOICE);
    let cause = game.id(CAUSE);
    let opp = game.id(OPP);
    game.assert_card_identity(maki, MAKI);
    game.assert_card_identity(under, UNDER);
    game.assert_card_identity(choice, CHOICE);
    game.assert_card_in_group(cause, "BiBi", "precondition: the cause must be BiBi");
    game.assert_card_cost(opp, 2);

    game.state.player1.stage.stage = [maki, under, choice];
    game.state.player2.stage.stage[1] = opp;
    let donation = game.new_id(CAUSE);
    game.state.player1.waitroom.cards.push(donation);

    // The one cause: a recorded Active→Wait transition attributable to a
    // BiBi card (or to a non-BiBi card for the negative control).
    let actual_cause = if bibi_cause { cause } else { game.id("PL!-sd1-010-SD") };
    let pid = game.state.player1.id.clone();
    game.state.activating_card = Some(actual_cause);
    game.state.recently_state_changed.push((
        opp,
        RecordedState::Active,
        RecordedState::Wait,
        pid.clone(),
        actual_cause,
    ));
    game.state.mods.add_orientation_modifier(opp, "wait");
    let hand_before = game.state.player1.hand.cards.len();

    let pid = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    let seen = drain_combo(&mut game);
    (game, seen, maki, under, choice, hand_before)
}

#[test]
fn one_bibi_wait_fans_out_to_all_three_watchers() {
    let (game, seen, _maki, under, _choice, hand_before) = wait_fanout(true);
    assert!(
        seen.iter().any(|k| k == "SelectTarget"),
        "pb2-015's two-option choice must be offered by the SAME wait; saw {seen:?}"
    );
    assert!(
        !game.state.player1.stage.under_cards[1].is_empty(),
        "pb2-011 must place a BiBi card under itself on that wait"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "Maki's draw watcher must run on the same wait"
    );
    let _ = under;
}

#[test]
fn a_non_bibi_wait_only_fires_the_own_effect_watchers() {
    let (game, seen, _maki, _under, _choice, hand_before) = wait_fanout(false);
    assert!(
        !seen.iter().any(|k| k == "SelectTarget"),
        "pb2-015 is scoped to a BiBi cause; saw {seen:?}"
    );
    assert!(
        !game.state.player1.stage.under_cards[1].is_empty(),
        "pb2-011 only asks for an own-effect wait — the cause's group is irrelevant"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "Maki's draw watcher is likewise own-effect scoped"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// One effect-placed energy → all three energy watchers gain their modifier.
// bp4-016 explicitly fires on OPPONENT effects too; bp7-016 and bp7-005 are
// scoped to the player's own effects. A single event must separate them.
// ─────────────────────────────────────────────────────────────────────────────

fn energy_fanout(by_self: bool) -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    const WATCH_BLADE: &str = "PL!SP-bp7-016-N";
    const WATCH_HEART: &str = "PL!SP-bp4-016-N";
    const WATCH_BLADE2: &str = "PL!SP-bp7-005-R\u{ff0b}";

    let blade = game.id(WATCH_BLADE);
    let heart = game.id(WATCH_HEART);
    let blade2 = game.id(WATCH_BLADE2);
    game.assert_card_identity(blade, WATCH_BLADE);
    game.assert_card_identity(heart, WATCH_HEART);
    game.assert_card_identity(blade2, WATCH_BLADE2);
    game.state.player1.stage.stage = [blade, heart, blade2];
    fill_energy_deck(&mut game, 0, 4);

    let causer = if by_self { "p1" } else { "p2" };
    game
        .state
        .push_movement_event(-1, "energy_deck", "energy", None, causer, true);
    let pid = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    drain_combo(&mut game);
    (game, blade, heart, blade2)
}

#[test]
fn one_own_effect_energy_placement_grants_all_three_modifiers() {
    let (game, blade, heart, blade2) = energy_fanout(true);
    assert_eq!(game.state.mods.get_blade_modifier(blade), 1);
    assert_eq!(
        game.state.mods.get_heart_modifier(heart, rabuka_engine::card::HeartColor::Heart06),
        1
    );
    assert_eq!(game.state.mods.get_blade_modifier(blade2), 1);
}

#[test]
fn an_opponent_effect_energy_placement_only_fires_the_cross_player_watcher() {
    let (game, blade, heart, blade2) = energy_fanout(false);
    assert_eq!(
        game.state.mods.get_heart_modifier(heart, rabuka_engine::card::HeartColor::Heart06),
        1,
        "bp4-016 prints 「相手のカードの効果でも発動する」"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(blade),
        0,
        "bp7-016 is scoped to the player's own effects"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(blade2),
        0,
        "bp7-005's blade half is also own-effect scoped"
    );
}

#[test]
fn energy_watchers_ignore_a_non_effect_natural_placement() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let blade = game.id("PL!SP-bp7-016-N");
    let heart = game.id("PL!SP-bp4-016-N");
    game.state.player1.stage.stage = [blade, heart, -1];
    fill_energy_deck(&mut game, 0, 4);

    // Natural placement (no recorded effect cause) must not satisfy either
    // watcher — a bare zone push is not "by a card's effect".
    game.state.player1.energy_zone.cards.push(game.id("LL-E-001-SD"));
    let pid = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    drain_combo(&mut game);

    assert_eq!(game.state.mods.get_blade_modifier(blade), 0);
    assert_eq!(
        game.state.mods.get_heart_modifier(heart, rabuka_engine::card::HeartColor::Heart06),
        0
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// One effect-driven area move feeds FOUR independent watchers on four cards.
// ─────────────────────────────────────────────────────────────────────────────

fn area_move_watcher(move_self: bool) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    const WATCHER: &str = "PL!SP-sd2-002-SD2"; // heart06 when THIS member moves
    const OTHER: &str = "PL!-sd1-005-SD";
    let watcher = game.id(WATCHER);
    game.assert_card_identity(watcher, WATCHER);
    let other = game.id(OTHER);
    game.state.player1.stage.stage = [watcher, other, -1];

    if move_self {
        // The watcher itself is the card an effect moved.
        game.state
            .push_movement_event(watcher, "stage", "stage", Some(watcher), "p1", true);
    } else {
        // A DIFFERENT member moved: the "このメンバー" watcher must stay silent.
        game.state
            .push_movement_event(other, "stage", "stage", Some(other), "p1", true);
    }
    let pid = game.state.player1.id.clone();
    rabuka_engine::turn::TurnEngine::trigger_auto_abilities_for_player(&mut game.state, &pid);
    drain_combo(&mut game);
    (game, watcher)
}

#[test]
fn an_effect_that_moves_the_watcher_fires_its_area_move_watcher() {
    let (game, watcher) = area_move_watcher(true);
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(watcher, rabuka_engine::card::HeartColor::Heart06),
        1,
        "the member the effect moved gains heart06"
    );
}

#[test]
fn an_effect_that_moves_another_member_does_not_fire_it() {
    let (game, watcher) = area_move_watcher(false);
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(watcher, rabuka_engine::card::HeartColor::Heart06),
        0,
        "「このメンバーがエリアを移動したとき」 is about the watcher itself"
    );
}
