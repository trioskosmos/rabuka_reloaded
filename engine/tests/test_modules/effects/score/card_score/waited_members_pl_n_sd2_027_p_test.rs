use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

#[test]
fn pl_n_sd2_027_p_declined_wait_grants_no_score_and_three_waited_members_grant_three() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!N-sd2-027-P");
    game.state.player1.live_card_zone.cards.push(live);
    let niji_a = game.id("PL!N-PR-019-PR");
    let niji_b = game.id("PL!N-PR-012-PR");
    let niji_c = game.id("PL!N-PR-014-PR");
    game.state.player1.stage.stage[0] = niji_a;
    game.state.player1.stage.stage[1] = niji_b;
    game.state.player1.stage.stage[2] = niji_c;
    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        game.has_pending_choice(),
        "optional wait-cost must be offered"
    );
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(0),
        Some("SelectCard") => game.select_indices(&[]),
        other => panic!("unexpected choice type {other:?}"),
    }
    assert!(
        !game.has_pending_choice(),
        "declining the optional cost ends the ability"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "waited nobody → +0"
    );
    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(game.has_pending_choice());
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(1),
        Some("SelectCard") => game.select_indices(&[0, 1, 2]),
        other => panic!("unexpected choice type {other:?}"),
    }
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectTarget"]);
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji_a),
        Some("wait"),
        "member 1 waited by the cost"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji_c),
        Some("wait"),
        "member 3 waited by the cost"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        3,
        "ウェイトにした1人につきスコア+1 → three waits = +3"
    );
}

/// Stage two 虹ヶ咲 members, fire, pay the wait gate, wait exactly one.
fn pay_and_wait(game: &mut TestGame, live: i16, waits: usize) {
    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(game.has_pending_choice(), "optional wait-cost must be offered");
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(1),
        Some("SelectCard") => game.select_indices(&[0]),
        other => panic!("unexpected choice type {other:?}"),
    }
    let mut left = waits;
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        if left > 0 {
            game.assert_choice_kind(&["SelectTarget"]);
            game.select_indices(&[0]);
            left -= 1;
        } else {
            game.select_indices(&[]);
        }
    }
}

/// 「これによりウェイトにした」 counts THIS cost only: a member that was
/// already waited before cannot be waited again (Q137) and must not add score.
#[test]
fn pl_n_sd2_027_p_preexisting_wait_does_not_count() {
    let mut game = TestGame::new(load_real_database());
    let live = game.id("PL!N-sd2-027-P");
    game.state.player1.live_card_zone.cards.push(live);
    let a = game.id("PL!N-PR-019-PR");
    let b = game.id("PL!N-PR-012-PR");
    let c = game.id("PL!N-PR-014-PR");
    game.state.player1.stage.stage = [a, b, c];
    game.state.mods.add_orientation_modifier(c, "wait");

    pay_and_wait(&mut game, live, 3);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "only the 2 newly waited members count, the pre-waited one does not"
    );
}

/// Only 『虹ヶ咲』 members are offered: a non-group member is never waited.
#[test]
fn pl_n_sd2_027_p_non_niji_member_not_offered() {
    let mut game = TestGame::new(load_real_database());
    let live = game.id("PL!N-sd2-027-P");
    game.state.player1.live_card_zone.cards.push(live);
    let niji = game.id("PL!N-PR-019-PR");
    let non = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [niji, non, -1];

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    println!("CHOICE {:?}", game.state.get_pending_choice());
    match game.pending_choice_type().as_deref() {
        Some("SelectTarget") => game.select_option(1),
        other => panic!("unexpected first prompt {other:?}"),
    }
    for _ in 0..4 {
        if !game.has_pending_choice() {
            break;
        }
        let acts = rabuka_engine::game_setup::generate_possible_actions(&game.state);
        println!("PROMPT {:?}", game.state.get_pending_choice());
        for a in &acts {
            println!(
                "  ACT {:?} card={:?} idx={:?} desc={:?}",
                a.action_type,
                a.parameters.as_ref().and_then(|p| p.card_id),
                a.parameters.as_ref().and_then(|p| p.card_indices.clone()),
                a.description
            );
        }
        println!("  niji={niji} non={non}");
        game.select_indices(&[0]);
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(niji),
        Some("wait"),
        "the 虹ヶ咲 member is waited"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(non),
        None,
        "a non-虹ヶ咲 member must never be offered"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "only 1 eligible member → +1"
    );
}
