//! Behavioral coverage for the four abilities introduced by the PR promo cards
//! added in the 2026-11-26 `cards.json` drop. Each ability gets its printed
//! positive case plus the boundary that would fail if a clause were dropped.
use crate::helpers::*;
use crate::test_modules::support::baton_swap_auto_helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::RevealType;
use rabuka_engine::zones::MemberArea;

fn game() -> TestGame {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(30);
    game
}

/// Reveal through the same door the performance phase uses: `push_revealed_card`
/// tags each card with the performer's seat, which the 「自分の/相手の」 scope
/// reads back. Pushing straight into `player*_cheer_revealed_cards` would not
/// populate the pool the conditions actually inspect.
fn reveal(game: &mut TestGame, seat: u8, cards: &[i16]) {
    for &cid in cards {
        game.state
            .push_revealed_card(cid, None, false, Some(seat), RevealType::Yell);
    }
}

/// Answer every prompt by TAKING the printed optional actions. Used where the
/// test's point is the payoff after paying, not the declined branch.
fn drain_paying(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "promo ability: runaway prompt queue");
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
            other => panic!("unexpected prompt in promo ability: {other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------
// 自動 (PL!SP-PR-034 / PL!N-PR-038): baton-touched off by a cost<=11 member →
// the arriving member gains 2 blades until live end.
//
/// @covers PL!SP-PR-034 trigger = 自動
/// @covers PL!N-PR-038 trigger = 自動
// ---------------------------------------------------------------------------

#[test]
fn pr034_pr038_cost_11_baton_arriver_gains_two_blades() {
    for no in ["PL!SP-PR-034-PR", "PL!N-PR-038-PR"] {
        let mut game = game();
        let replaced = game.id(no);
        game.assert_card_identity(replaced, no);
        let arriver = game.id("PL!-sd1-001-SD"); // cost 11 — the inclusive bound
        replace_member_by_baton_touch(&mut game, replaced, arriver, MemberArea::Center);
        resolve_auto_choices_accepting_optionals(&mut game);

        assert!(
            game.state.player1.waitroom.cards.contains(&replaced),
            "{no}: the printed 自動 needs this member to leave the stage"
        );
        assert_eq!(
            game.state.mods.get_blade_modifier(arriver),
            2,
            "{no}: exactly two blades on the arriving member"
        );
    }
}

#[test]
fn pr034_pr038_cost_15_baton_arriver_gets_no_blades() {
    for no in ["PL!SP-PR-034-PR", "PL!N-PR-038-PR"] {
        let mut game = game();
        let replaced = game.id(no);
        let arriver = game.id("PL!-sd1-009-SD"); // cost 15 > 11
        replace_member_by_baton_touch(&mut game, replaced, arriver, MemberArea::Center);
        resolve_auto_choices_accepting_optionals(&mut game);

        assert_eq!(
            game.state.mods.get_blade_modifier(arriver),
            0,
            "{no}: 「コスト11以下」 excludes a cost-15 arriving member"
        );
    }
}

// ---------------------------------------------------------------------------
// ライブ成功時 (PL!SP-PR-035 / PL!N-PR-039): opponent's yell reveals >=12 →
// live total score +1.
// ---------------------------------------------------------------------------

#[test]
fn pr035_pr039_twelve_opponent_reveals_add_one_to_live_total() {
    for no in ["PL!SP-PR-035-PR", "PL!N-PR-039-PR"] {
        let mut game = game();
        let me = game.id(no);
        game.assert_card_identity(me, no);
        game.add_to_stage(MemberArea::Center, me);
        let filler = game.id("PL!-sd1-010-SD");
        game.state.clear_revealed_cards();
        reveal(&mut game, 1, &vec![filler; 12]);
        let before = game.state.mods.p1_constant_total_score_bonus;

        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        drain_paying(&mut game);

        assert_eq!(
            game.state.mods.p1_constant_total_score_bonus,
            before + 1,
            "{no}: 12 opponent reveals clear the printed 枚以上 bound → +1"
        );
    }
}

#[test]
fn pr035_pr039_eleven_opponent_reveals_add_nothing() {
    for no in ["PL!SP-PR-035-PR", "PL!N-PR-039-PR"] {
        let mut game = game();
        let me = game.id(no);
        game.add_to_stage(MemberArea::Center, me);
        let filler = game.id("PL!-sd1-010-SD");
        game.state.clear_revealed_cards();
        reveal(&mut game, 1, &vec![filler; 11]);
        let before = game.state.mods.p1_constant_total_score_bonus;

        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        drain_paying(&mut game);

        assert_eq!(
            game.state.mods.p1_constant_total_score_bonus,
            before,
            "{no}: 11 is one short of the printed 12-or-more gate"
        );
    }
}

// ---------------------------------------------------------------------------
// ライブ成功時 (PL!SP-PR-033): optional discard 1, then take a 『Liella!』
// member from own reveals whose blade is <= this member's printed blade (4).
// ---------------------------------------------------------------------------

#[test]
fn pr033_takes_a_liella_member_with_blade_at_most_four() {
    let mut game = game();
    let me = game.id("PL!SP-PR-033-PR");
    game.assert_card_identity(me, "PL!SP-PR-033-PR");
    game.add_to_stage(MemberArea::Center, me);
    let prize = game.id("PL!SP-bp1-001-R"); // Liella!, blade 3 <= 4
    game.state.clear_revealed_cards();
    // A reveal does not move the card: it still lives in its zone. A yell
    // reveal comes from the deck, and the candidate filter mirrors the
    // executor (which takes a real card out of a real zone), so a bare
    // reveal id that exists nowhere is not offered. This used to pass
    // because the filter did not exist, and taking such an id twice copied
    // the card (arena_failure_g24).
    game.state.player1.main_deck.cards.push(prize);
    reveal(&mut game, 0, &[prize]);
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD")); // cost fodder

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    drain_paying(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&prize),
        "a Liella! member with blade <= 4 is fetched into hand"
    );
}

#[test]
fn pr033_rejects_a_member_whose_blade_exceeds_four() {
    let mut game = game();
    let me = game.id("PL!SP-PR-033-PR");
    game.add_to_stage(MemberArea::Center, me);
    let too_many = game.id("PL!-sd1-009-SD"); // blade 5 > 4
    game.state.clear_revealed_cards();
    reveal(&mut game, 0, &[too_many]);
    game.state.player1.hand.cards.push(game.id("PL!-sd1-010-SD"));

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    drain_paying(&mut game);

    assert!(
        !game.state.player1.hand.cards.contains(&too_many),
        "blade 5 exceeds this member's 4 — it is not a legal retrieval"
    );
}

// ---------------------------------------------------------------------------
// ライブ開始時 (PL!N-PR-037): optionally bottom-deck 2 waitroom members; if
// their total hearts >=12, gain 3 blades until live end.
// ---------------------------------------------------------------------------

fn run_pr037(hearts_ok: bool) -> (TestGame, i16) {
    let mut game = game();
    let me = game.id("PL!N-PR-037-PR");
    game.assert_card_identity(me, "PL!N-PR-037-PR");
    game.add_to_stage(MemberArea::Center, me);
    let six = game.id("PL!-sd1-009-SD"); // 6 hearts
    let two = game.id("PL!-sd1-010-SD"); // 2 hearts
    game.state.player1.waitroom.cards.push(six);
    game.state.player1.waitroom.cards.push(if hearts_ok { game.new_id("PL!-sd1-009-SD") } else { two });

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    drain_paying(&mut game);
    (game, me)
}

#[test]
fn pr037_twelve_total_hearts_grants_three_blades() {
    let (game, me) = run_pr037(true);
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        3,
        "two 6-heart members total 12 → the printed +3 blades"
    );
}

#[test]
fn pr037_eight_total_hearts_grants_no_blades() {
    let (game, me) = run_pr037(false);
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        0,
        "6 + 2 = 8 hearts is below the 12-or-more gate → no blades"
    );
}
