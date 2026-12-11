//! 渡辺曜 `PL!S-bp5-005-R＋` ab#0 (ライブ開始時, idx 138 — Anniversary2026 QA):
//! optional discard 1 from hand; choose 1 of heart03/04/05; until live
//! end, all own-stage members that DEBUTED THIS TURN and are not
//! 『Aqours』 gain 1 of the chosen heart.
//!
//! Discriminators staged side by side: a non-Aqours member debuted
//! THIS turn (gains), a non-Aqours member staged before the turn
//! (timing leg fails), and You herself debuted this turn but Aqours
//! (group leg fails).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-bp5-005-R\u{ff0b}";
const LIVE: &str = "PL!-bp4-026-L"; // score 1, need h03+h06+h0, no abilities
const DEBUTED_NON_AQOURS: &str = "PL!-sd1-001-SD"; // 高坂穂乃果 μ's
const OLD_NON_AQOURS: &str = "PL!-sd1-004-SD"; // 園田海未 μ's
const FILLER: &str = "PL!-sd1-010-SD";

struct Staged {
    you: i16,
    debuted: i16,
    old: i16,
    fodder: i16,
}

/// Stage the three discriminator members (You + Honoka played this
/// turn; Umi staged directly = not appeared) and walk to performance.
fn setup_walk(game: &mut TestGame) -> Staged {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    let debuted = game.id(DEBUTED_NON_AQOURS);
    game.assert_card_identity(debuted, DEBUTED_NON_AQOURS);
    let old = game.id(OLD_NON_AQOURS);
    game.assert_card_identity(old, OLD_NON_AQOURS);

    game.add_to_stage(MemberArea::LeftSide, old);
    game.add_to_hand(you);
    game.add_to_hand(debuted);
    game.give_energy(20);
    game.play_to_stage(you, MemberArea::Center);
    game.play_to_stage(debuted, MemberArea::RightSide);
    game.drain_choices_strict(&[], &[]);

    let fodder = game.id(FILLER);
    game.add_to_hand(fodder);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    Staged {
        you,
        debuted,
        old,
        fodder,
    }
}

/// Answer You's LiveStart chain: optional hand discard (pay picks the
/// fodder by identity; decline skips), then the heart03/04/05 choice
/// (picked by option label when labels exist). Returns
/// (saw_cost_prompt, saw_heart_choice).
fn answer_chain(game: &mut TestGame, pay: bool, fodder: i16, heart_label: &str) -> (bool, bool) {
    let mut saw_cost = false;
    let mut saw_choice = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "You LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
                saw_cost = true;
                if pay {
                    let pos = game
                        .state
                        .player1
                        .hand
                        .cards
                        .iter()
                        .position(|&c| c == fodder)
                        .expect("fodder must be among the offered hand cards");
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectTarget { options, .. } => {
                saw_choice = true;
                let idx = options
                    .as_ref()
                    .and_then(|opts| opts.iter().position(|o| o.contains(heart_label)))
                    .unwrap_or(0);
                game.select_option(idx as i16);
            }
            Choice::SelectHeartColor { options, .. } => {
                saw_choice = true;
                let idx = options
                    .iter()
                    .position(|o| o.contains(heart_label))
                    .expect("chosen heart must be among the offered colours");
                game.select_option(idx as i16);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in You LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_choice)
}

fn heart03(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_heart_modifier(card, HeartColor::Heart03)
}

#[test]
fn you_live_start_pay_grants_chosen_heart_to_debuted_non_aqours_only() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_walk(&mut game);

    let (saw_cost, saw_choice) = answer_chain(&mut game, true, s.fodder, "03");

    assert!(saw_cost, "the optional discard must be offered");
    assert!(saw_choice, "paying must open the heart03/04/05 choice");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.fodder),
        "the discard cost card is in the waitroom"
    );
    assert_eq!(
        heart03(&game, s.debuted),
        1,
        "non-Aqours member debuted THIS turn gains the chosen heart03"
    );
    assert_eq!(
        heart03(&game, s.old),
        0,
        "non-Aqours member NOT debuted this turn gains nothing (timing leg)"
    );
    assert_eq!(
        heart03(&game, s.you),
        0,
        "Aqours member debuted this turn gains nothing (group leg)"
    );
}

#[test]
fn you_live_start_decline_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_walk(&mut game);

    let (saw_cost, saw_choice) = answer_chain(&mut game, false, s.fodder, "03");

    assert!(saw_cost, "the optional discard is offered before declining");
    assert!(!saw_choice, "declining must skip the heart choice entirely");
    assert!(
        game.state.player1.hand.cards.contains(&s.fodder),
        "declining keeps the would-be discard in hand"
    );
    for member in [s.debuted, s.old, s.you] {
        assert_eq!(
            heart03(&game, member),
            0,
            "declined cost: nobody gains heart03"
        );
    }
}

/// Variant staging: left/right occupants are PLAYED this turn as
/// well (both appeared), You at center played. Returns
/// (you, left, right, fodder).
fn setup_all_played(game: &mut TestGame, left_no: &str, right_no: &str) -> (i16, i16, i16, i16) {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    let left = game.id(left_no);
    game.assert_card_identity(left, left_no);
    let right = game.id(right_no);
    game.assert_card_identity(right, right_no);

    game.add_to_hand(you);
    game.add_to_hand(left);
    game.add_to_hand(right);
    game.give_energy(30);
    game.play_to_stage(left, MemberArea::LeftSide);
    game.play_to_stage(you, MemberArea::Center);
    game.play_to_stage(right, MemberArea::RightSide);
    game.drain_choices_strict(&[], &[]);

    let fodder = game.id(FILLER);
    game.add_to_hand(fodder);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    (you, left, right, fodder)
}

/// Multi-recipient + heart04 mapping: TWO debuted non-Aqours members
/// both gain the CHOSEN heart (heart04 here, not heart03).
#[test]
fn you_live_start_pay_grants_heart04_to_every_debuted_non_aqours() {
    let mut game = TestGame::new(load_real_database());
    let (you, left, right, fodder) =
        setup_all_played(&mut game, OLD_NON_AQOURS, DEBUTED_NON_AQOURS);

    let (saw_cost, saw_choice) = answer_chain(&mut game, true, fodder, "04");

    assert!(saw_cost && saw_choice, "cost and heart04 choice both offered");
    for member in [left, right] {
        assert_eq!(
            game.state
                .mods
                .get_heart_modifier(member, HeartColor::Heart04),
            1,
            "every debuted-this-turn non-Aqours member gains the chosen heart04"
        );
        assert_eq!(
            heart03(&game, member),
            0,
            "heart03 was not chosen: no heart03 gain (option mapping pin)"
        );
    }
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(you, HeartColor::Heart04),
        0,
        "You herself is Aqours: excluded by the group leg"
    );
}

/// Saint Snow exclusion: a debuted Saint Snow member gains NOTHING —
/// 『Aqours』以外 excludes her because Saint Snow membership in
/// 『Aqours』 holds by the engine's series-match predicate (Q303
/// membership NOTE, ability/util.rs card_matches_group_str).
#[test]
fn you_live_start_debuted_saint_snow_member_gains_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (you, _left_old, ria, fodder) =
        setup_all_played(&mut game, OLD_NON_AQOURS, "PL!S-bp5-222-R");

    let (saw_cost, saw_choice) = answer_chain(&mut game, true, fodder, "03");

    assert!(saw_cost && saw_choice, "cost and heart choice both offered");
    assert_eq!(
        heart03(&game, ria),
        0,
        "debuted Saint Snow member: 『Aqours』 membership (series match) excludes her"
    );
    assert_eq!(
        heart03(&game, you),
        0,
        "You (Aqours) also excluded"
    );
}
