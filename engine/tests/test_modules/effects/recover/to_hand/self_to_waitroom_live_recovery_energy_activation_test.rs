use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
/// Aqours, printed score **exactly 6** — the bound 「スコア6以上の」 names.
/// This is the only class of fixture that separates `>= 6` from `> 6`.
const AQOURS_EXACTLY_6: &str = "PL!S-pb1-020-L";

fn live_recovery_energy_activation_board_pl_s_bp3_008_r(game: &mut TestGame, active: u8) -> (i16, i16, i16) {
    let mari = game.id("PL!S-bp3-008-R");
    let aqours_high = game.id("PL!S-pb1-023-L");
    let niji_low = game.id("PL!N-bp1-028-L");
    game.add_to_stage(MemberArea::Center, mari);
    game.add_to_discard(aqours_high);
    game.add_to_discard(niji_low);
    let energy = game.id("LL-E-001-SD");
    for _ in 0..6 {
        game.state.player1.energy_zone.cards.push(energy);
    }
    game.state.player1.energy_zone.set_active_count(active);
    (mari, aqours_high, niji_low)
}

#[test]
fn self_to_waitroom_recovers_high_score_aqours_live_and_activates_four_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, aqours_high, _) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 2);

    game.activate_ability(mari);

    assert!(
        game.state.player1.waitroom.cards.contains(&mari),
        "activation cost sends Mari herself to the waitroom"
    );
    assert_eq!(game.state.player1.stage.stage[1], -1, "Q79: area vacated");

    assert!(game.has_pending_choice(), "live selection must be offered");
    let idx = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&c| c == aqours_high)
        .expect("Aqours high live offered");
    game.select_indices(&[idx]);

    assert!(game.state.player1.hand.cards.contains(&aqours_high));
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        6,
        "Aqours score≥6 fetched → activate 4 (2+4=6)"
    );
}

#[test]
fn recovering_wrong_group_live_skips_energy_activation_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, _, niji_low) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 2);

    game.activate_ability(mari);
    let idx = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&c| c == niji_low)
        .expect("non-Aqours live also selectable");
    game.select_indices(&[idx]);

    assert!(game.state.player1.hand.cards.contains(&niji_low));
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "『Aqours』 filter fails → NO activation"
    );
}

#[test]
fn recovering_aqours_live_below_six_skips_energy_activation_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, aqours_high, _) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 2);

    let aqours_low = game.id("PL!S-PR-024-PR");
    game.state
        .player1
        .waitroom
        .cards
        .retain(|c| *c != aqours_high);
    game.add_to_discard(aqours_low);

    game.activate_ability(mari);
    let idx = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&c| c == aqours_low)
        .expect("low Aqours live selectable");
    game.select_indices(&[idx]);

    assert!(game.state.player1.hand.cards.contains(&aqours_low));
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "スコア6以上 fails at exactly-below boundary → NO activation"
    );
}

/// The bound itself: 「スコア6以上」 must fire at exactly 6.
///
/// The suite's qualifying case uses `PL!S-pb1-023-L` at printed score **9**, and its
/// failing case uses score 5. Nothing sat on 6, so these implementations all passed
/// identically: `>= 6` (correct), `> 6`, `>= 7`, `>= 9`. Only a card printing exactly 6
/// separates them.
#[test]
fn recovering_aqours_live_scoring_exactly_six_still_activates_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, aqours_high, niji_low) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 2);

    // Replace the board with only the exactly-6 live, and pin its printed score AND group.
    // Both matter: the clause is 『Aqours』のライブカード AND スコア6以上, and the suite
    // otherwise pins the group with the score-9 card and the score with the score-5 card,
    // never both on one card.
    let exact = game.id(AQOURS_EXACTLY_6);
    game.assert_card_identity(exact, AQOURS_EXACTLY_6);
    game.assert_card_score(exact, 6);
    game.state
        .player1
        .waitroom
        .cards
        .retain(|c| !(*c == aqours_high || *c == niji_low));
    game.state.player1.waitroom.cards.push(exact);

    game.activate_ability(mari);
    // Only one live is in the waitroom and the clause matches it, so the mandatory fetch
    // resolves on the spot and opens NO prompt. Answering nothing is therefore the correct
    // interaction here — a prompt would mean a second card had wrongly qualified.
    assert!(
        !game.has_pending_choice(),
        "precondition: exactly one live matches スコア6以上 + 『Aqours』, so count:1 resolves \
         without asking. A prompt here means some other card was offered too."
    );

    assert!(
        game.state.player1.hand.cards.contains(&exact),
        "precondition: the score-6 live was recovered"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        6,
        "スコア6以上 — an Aqours live printing EXACTLY 6 satisfies the bound, so 4 energy \
         activate (2+4=6). A value of 2 means the comparison is reading the bound as \
         exclusive (`> 6`) or as 7/9; the rest of this file only ever stages 9 and 5."
    );
}

#[test]
fn self_to_waitroom_cost_paid_without_recoverable_live_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let mari = game.id("PL!S-bp3-008-R");
    game.add_to_stage(MemberArea::Center, mari);
    game.add_to_discard(game.new_id(FILLER));

    game.activate_ability(mari);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&mari),
        "Q123: usable — cost was paid"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "nothing added when no live exists"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "no fetch → no activation"
    );
}

#[test]
fn live_recovery_is_mandatory_and_excludes_members_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, aqours_high, _niji_low) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 2);
    let member_in_waitroom = game.new_id(FILLER);
    game.add_to_discard(member_in_waitroom);

    game.activate_ability(mari);

    let member_idx = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&c| c == member_in_waitroom)
        .expect("member present in waitroom");

    let member_pick = game.try_select_indices(&[member_idx]);
    let _ = member_pick;
    assert!(
        !game.state.player1.hand.cards.contains(&member_in_waitroom),
        "member card must NEVER reach the hand via this ability"
    );

    while game.has_pending_choice() {
        let live_here = game
            .state
            .player1
            .waitroom
            .cards
            .iter()
            .position(|&c| c == aqours_high);
        match live_here {
            Some(idx) => {
                game.select_indices(&[idx]);
                break;
            }
            None => game.select_indices(&[0]),
        }
    }
    assert!(
        game.state.player1.hand.cards.contains(&aqours_high),
        "Q123: mandatory fetch — a live card MUST reach the hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&member_in_waitroom)
            && game.state.player1.waitroom.cards.contains(&member_in_waitroom),
        "the member stayed in the waitroom"
    );
}

#[test]
fn recovered_live_activates_only_available_energy_candidates_pl_s_bp3_008_r() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (mari, aqours_high, _) = live_recovery_energy_activation_board_pl_s_bp3_008_r(&mut game, 1);
    while game.state.player1.energy_zone.cards.len() > 3 {
        game.state.player1.energy_zone.cards.pop();
    }
    game.activate_ability(mari);
    let idx = game
        .state
        .player1
        .waitroom
        .cards
        .iter()
        .position(|&c| c == aqours_high)
        .expect("Aqours high live offered");
    game.select_indices(&[idx]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "activate 4 requested but only 2 waited energies exist → Q167 partial \
         resolution activates those 2 instead of aborting (1+2=3)"
    );
}
