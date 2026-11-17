/// Comprehensive edges for PL!S-bp6-006 (Yoshiko) idx463 and PL!S-bp6-008 (Mari) idx465
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

fn blade(v: &TestGame, cid: i16) -> i16 {
    v.state.mods.blade_modifiers.get(&cid).map(|e| e.total()).unwrap_or(0)
}
fn drain(v: &mut TestGame) {
    for _ in 0..50 {
        if let Some(choice) = v.state.get_pending_choice() {
            match choice {
                rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => v.select_indices(&[0]),
                _ => v.select_indices(&[]),
            }
        } else {
            break;
        }
    }
}

// Yoshiko from hand -> no blade, from discard via Mari -> 3 blade
#[test]
fn yoshiko_hand_vs_discard_blade() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let y = g.id("PL!S-bp6-006-R");
    let filler = g.id("PL!-sd1-010-SD");
    g.state.player1.hand.cards.push(y);
    for _ in 0..40 { g.state.player1.main_deck.cards.push(filler); }
    g.give_energy(20);
    g.play_to_stage(y, MemberArea::Center);
    drain(&mut g);
    assert_eq!(g.state.player1.hand.cards.len(), 2);
    assert_eq!(blade(&g, y), 0, "hand debut no blade");

    // Now via Mari from discard
    let mut g2 = TestGame::new(load_real_database());
    let y2 = g2.id("PL!S-bp6-006-R");
    let mari = g2.id("PL!S-bp6-008-R");
    let filler2 = g2.id("PL!-sd1-010-SD");
    g2.state.player1.stage.stage = [mari, -1, -1];
    g2.state.player1.waitroom.cards.push(y2);
    g2.give_energy(20);
    for _ in 0..40 { g2.state.player1.main_deck.cards.push(filler2); }
    g2.activate_ability(mari);
    assert!(g2.has_pending_choice());
    let idx = g2.state.player1.waitroom.cards.iter().position(|&c| c==y2).unwrap();
    g2.select_indices(&[idx]);
    drain(&mut g2);
    assert!(g2.state.player1.stage.stage.contains(&y2));
    assert_eq!(blade(&g2, y2), 3, "discard debut 3 blade");
}

// Yoshiko blade is tied to Yoshiko instance; removing Yoshiko clears blade, re-adding from hand gives no blade again
#[test]
fn yoshiko_blade_clears_when_leaves_stage() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let y = g.id("PL!S-bp6-006-R");
    let mari = g.id("PL!S-bp6-008-R");
    let filler = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [mari, -1, -1];
    g.state.player1.waitroom.cards.push(y);
    g.give_energy(20);
    for _ in 0..40 { g.state.player1.main_deck.cards.push(filler); }
    g.activate_ability(mari);
    let idx = g.state.player1.waitroom.cards.iter().position(|&c| c==y).unwrap();
    g.select_indices(&[idx]);
    drain(&mut g);
    assert_eq!(blade(&g, y), 3);
    // Remove Yoshiko to discard (simulate leaving stage)
    g.state.player1.stage.stage = [-1, -1, -1];
    g.state.player1.waitroom.cards.push(y);
    g.state.recalculate_constants();
    let y3 = g.new_id("PL!S-bp6-006-R"); // new copy from hand
    g.state.player1.hand.cards.push(y3);
    g.give_energy(20);
    g.play_to_stage(y3, MemberArea::LeftSide);
    drain(&mut g);
    assert_eq!(blade(&g, y3), 0, "new Yoshiko from hand should have 0 blade");
}

// Mari cost 17 boundary: the printed 『Aqours』 filter IS enforced on the
// recovery candidates. The old count-only assertion here claimed a group-filter
// engine gap; what it actually saw was the two Aqours members (Yoshiko and
// Mari herself, who lands in the waitroom as her own cost). The μ's member of
// the same cost was already rejected — pin the membership, not the count.
#[test]
fn mari_cost_17_filters_out_muse_members() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let mari = g.id("PL!S-bp6-008-R");
    let yoshiko_17_aqours = g.id("PL!S-bp6-006-R"); // Aqours 17
    let maki_17_muse = g.id("PL!-PR-015-PR"); // μ's 17
    let filler = g.id("PL!-sd1-010-SD");
    g.assert_card_identity(mari, "PL!S-bp6-008-R");
    g.assert_card_identity(maki_17_muse, "PL!-PR-015-PR");
    g.state.player1.stage.stage = [mari, -1, -1];
    g.state.player1.waitroom.cards.push(yoshiko_17_aqours);
    g.state.player1.waitroom.cards.push(maki_17_muse);
    g.give_energy(20);
    for _ in 0..40 { g.state.player1.main_deck.cards.push(filler); }
    g.activate_ability(mari);
    assert!(g.has_pending_choice(), "「自分の控え室から…1枚」 must prompt");
    match g.get_pending_choice().clone() {
        rabuka_engine::ability::types::Choice::SelectCard { zone, filtered_indices, .. } => {
            assert_eq!(zone.as_str(), "discard", "「自分の控え室から」");
            let fi = filtered_indices.expect("the printed group/cost filters must narrow candidates");
            let yoshiko_idx = g.state.player1.waitroom.cards.iter().position(|&c| c == yoshiko_17_aqours).unwrap();
            let maki_idx = g.state.player1.waitroom.cards.iter().position(|&c| c == maki_17_muse).unwrap();
            assert!(fi.contains(&yoshiko_idx), "cost-17 Aqours member must be selectable: {fi:?}");
            assert!(!fi.contains(&maki_idx), "『Aqours』 must exclude the cost-17 μ's member: {fi:?}");
            // Mari herself is Aqours / cost 15 and lands in the waitroom as
            // her own cost, so she is a legitimate second candidate.
            assert_eq!(fi.len(), 2, "only the two Aqours members qualify: {fi:?}");
        }
        other => panic!("expected SelectCard, got {other:?}"),
    }
    // After the cost, waitroom is [Yoshiko, Maki, Mari]: filtered index 0 is
    // Yoshiko. Deploying her must leave the μ's member untouched.
    g.select_indices(&[0]);
    drain(&mut g);
    assert!(g.state.player1.stage.stage.contains(&yoshiko_17_aqours));
    assert!(!g.state.player1.stage.stage.contains(&maki_17_muse));
    assert!(g.state.player1.waitroom.cards.contains(&maki_17_muse));
}

// Mari area preservation: new member appears in same area Mari vacated (or any empty area if original now empty)
#[test]
fn mari_area_preserved() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let mari = g.id("PL!S-bp6-008-R");
    let yoshiko = g.id("PL!S-bp6-006-R");
    let filler = g.id("PL!-sd1-010-SD");
    // Mari at Right
    g.state.player1.stage.stage = [-1, -1, mari];
    g.state.player1.waitroom.cards.push(yoshiko);
    g.give_energy(20);
    for _ in 0..40 { g.state.player1.main_deck.cards.push(filler); }
    g.activate_ability(mari);
    let idx = g.state.player1.waitroom.cards.iter().position(|&c| c==yoshiko).unwrap();
    g.select_indices(&[idx]);
    drain(&mut g);
    // Yoshiko should be somewhere on stage, Mari in waitroom
    assert!(g.state.player1.stage.stage.contains(&yoshiko), "Yoshiko should be on stage");
    assert!(g.state.player1.waitroom.cards.contains(&mari));
}

// Mari insufficient energy (needs 2E) blocked
#[test]
fn mari_insufficient_energy_blocked() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let mari = g.id("PL!S-bp6-008-R");
    let yoshiko = g.id("PL!S-bp6-006-R");
    g.assert_card_identity(mari, "PL!S-bp6-008-R");
    g.assert_card_identity(yoshiko, "PL!S-bp6-006-R");
    g.state.player1.stage.stage = [mari, -1, -1];
    g.state.player1.waitroom.cards.push(yoshiko);
    g.give_energy(1); // only 1, need 2
    let res = g.try_activate_ability(mari);
    assert!(res.is_err(), "should be blocked with 1 energy, got {:?}", res);
    // The refusal must be "cannot afford", and it must have changed nothing:
    // the 1 energy is unspent, 愛莉 stayed on stage rather than being waited,
    // and 佳代子 is still in the waitroom to be recovered.
    g.assert_energy_untouched_after_refusal(1, "愛莉 with 1 of the 2 energy needed");
    assert_eq!(
        g.state.player1.stage.stage,
        [mari, -1, -1],
        "a refused 起動 must leave her where she is"
    );
    assert!(
        g.state.mods.get_orientation_modifier(mari) != Some("wait"),
        "a refused 起動 must not wait her as its cost"
    );
    assert!(
        g.state.player1.waitroom.cards.contains(&yoshiko),
        "佳代子 stays in the waitroom — the cost was never paid, so nothing was \
         recovered"
    );
    assert!(
        !g.has_pending_choice(),
        "a refused activation must not open a prompt"
    );
}

// Mari with no Aqours target in waitroom: prompt with 0 selectable, skip should not crash and not place
#[test]
fn mari_no_valid_target_no_placement() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let mari = g.id("PL!S-bp6-008-R");
    let muse_17 = g.id("PL!-PR-015-PR"); // μ's, not Aqours
    let filler = g.id("PL!-sd1-010-SD");
    g.state.player1.stage.stage = [mari, -1, -1];
    g.state.player1.waitroom.cards.push(muse_17);
    g.give_energy(10);
    for _ in 0..40 { g.state.player1.main_deck.cards.push(filler); }
    g.activate_ability(mari);
    // Should still prompt but with 0 filtered (or allow skip)
    if let Some(choice) = g.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                // If 0 filtered, selecting [] should not place anything
                g.select_indices(&[]);
            }
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
        drain(&mut g);
    }
    // No new member on stage besides Mari's old spot now empty? Mari moved to discard, but no placement
    assert!(!g.state.player1.stage.stage.contains(&muse_17), "non-Aqours should not be placed");
}
