/// Hard-tier untested abilities — tests written FIRST from printed text;
/// engine/parser fixes follow so these pass exactly as the cards read.
///
/// - PL!HS-bp5-005-R 徒町小鈴 (ライブ開始時): opt. discard a 『DOLLCHESTRA』
///   card from hand -> choose an own-stage 『DOLLCHESTRA』 member; until live
///   end THIS member's cost equals (chosen member's ORIGINAL cost - 1). If
///   this card's cost thereby becomes >= 10 -> gain {{heart05}} until live end.
/// - PL!SP-bp5-017-N 桜小路きな子 (常時): while ANY own-stage 『Liella!』
///   member has moved areas this turn, this card IN HAND costs -2.
/// - PL!S-bp6-003-R 松浦果南 (起動 turn1, {E}{E}+hand): mill an other『Aqours』
///   member from own stage -> then debut from waitroom an 『Aqours』 member
///   whose cost EXACTLY equals (milled cost + 2) into the vacated area.
/// - PL!HS-cl1-011-CL ド！ド！ド！ (ライブ成功時, opt. {E}): choose one —
///   retrieve a member from waitroom; OR if own live zone has >= 2 cards,
///   retrieve a 『蓮ノ空』 live card from waitroom.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

fn effective_cost(game: &TestGame, cid: i16) -> i16 {
    let printed = game
        .db
        .get_card(cid)
        .and_then(|c| c.cost)
        .expect("test card must have printed cost") as i16;
    printed + game.state.mods.get_cost_modifier(cid)
}

const FILLER: &str = "PL!N-sd1-010-SD"; // Nijigasaki filler (NOT DOLLCHESTRA/Aqours/Liella)

/// Drain the prompts these abilities raise. Every one is answered with index 0,
/// but dispatch on the Choice variant so a misrouted or unexpected prompt FAILS
/// instead of being silently swallowed by a blind `select_indices(&[0])` loop.
fn drain_taking_first(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "drain_taking_first: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. }
            | rabuka_engine::ability::types::Choice::SelectTarget { .. }
            | rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_indices(&[0]);
            }
            other => panic!("unexpected prompt in hard-tier test: {other:?}"),
        }
    }
}

// ====================================================================
// IDX 227 — PL!HS-bp5-005-R 徒町小鈴 cost-copy mirror (original - 1)
// ====================================================================

fn kokoro_setup(game: &mut TestGame, stage_dolls: &[&str], hand_doll: Option<&str>) -> i16 {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    let me = game.id("PL!HS-bp5-005-R"); // 小鈴, printed cost 4, DOLLCHESTRA
    game.state.player1.stage.stage[1] = me;
    for (i, no) in stage_dolls.iter().enumerate() {
        let cid = game.new_id(no);
        game.state.player1.stage.stage[i] = cid;
    }
    if let Some(no) = hand_doll {
        let cid = game.new_id(no);
        game.add_to_hand(cid);
    }
    me
}

/// Choose さやか cost17 -> holder cost becomes 16 >= 10 -> heart05 granted.
#[test]
fn kokoro_high_member_sets_cost_and_grants_heart05() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!HS-bp5-005-R"); // 小鈴, printed cost 4, DOLLCHESTRA
    game.state.player1.stage.stage[1] = me;
    let ref_id = game.new_id("PL!HS-PR-017-PR"); // さやか, printed cost 17
    game.state.player1.stage.stage[0] = ref_id;
    let hand_doll = game.new_id("PL!HS-bp2-008-R");
    game.add_to_hand(hand_doll);
    assert_eq!(game.db.get_card(ref_id).and_then(|c| c.cost), Some(17));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        game.has_pending_choice(),
        "optional discard gate must be offered"
    );
    game.select_option(0); // accept the discard (this gate lists pay first)
    drain_taking_first(&mut game); // pick the staged DOLLCHESTRA member

    assert_eq!(
        effective_cost(&game, me),
        16,
        "holder cost = chosen member's original 17 - 1"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        1,
        "cost became 16 >= 10 -> heart05 until live end"
    );
}

/// Boundary: chosen member original cost 11 -> holder 10 >= 10 -> heart granted.
#[test]
fn kokoro_boundary_eleven_exactly_reaches_ten() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // bp1-002-R 瑠璃乃 original cost 11.
    let me = kokoro_setup(&mut game, &["PL!HS-bp1-002-R"], Some("PL!HS-bp2-008-R"));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_option(0); // accept (pay-first ordering)
    drain_taking_first(&mut game);

    assert_eq!(effective_cost(&game, me), 10, "11 - 1 = 10");
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        1,
        "exactly 10 satisfies 「10以上」 (inclusive)"
    );
}

/// Chosen member cost 10 -> holder 9 < 10 -> cost set but NO heart.
#[test]
fn kokoro_below_threshold_sets_cost_without_heart() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    // bp6-005-R+ 小鈴 original cost 10.
    let me = kokoro_setup(&mut game, &["PL!HS-bp6-005-R＋"], Some("PL!HS-bp2-004-R"));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_option(0); // accept (pay-first ordering)
    drain_taking_first(&mut game);

    assert_eq!(effective_cost(&game, me), 9, "10 - 1 = 9");
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0,
        "9 < 10 -> no heart05"
    );
}

/// Declining the optional discard does nothing at all.
#[test]
fn kokoro_decline_leaves_everything_untouched() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kokoro_setup(&mut game, &["PL!HS-PR-017-PR"], Some("PL!HS-bp2-008-R"));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(game.has_pending_choice(), "gate offered");
    game.select_option(1); // decline (skip)

    assert_eq!(
        effective_cost(&game, me),
        4,
        "declined -> holder cost unchanged"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0,
        "declined -> no heart"
    );
    assert!(
        !game.has_pending_choice(),
        "declined -> no member selection follows"
    );
}

/// No 『DOLLCHESTRA』 card in hand -> no gate, nothing happens.
#[test]
fn kokoro_no_dollchestra_in_hand_no_gate() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kokoro_setup(&mut game, &["PL!HS-PR-017-PR"], None);

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        !game.has_pending_choice(),
        "no payable cost target -> no gate"
    );
    assert_eq!(effective_cost(&game, me), 4);
}

/// Discard-group leg (idx 213, Anniversary2026 QA): a NON-DOLLCHESTRA
/// card in hand cannot pay the cost — no gate is offered even though
/// the hand is non-empty. (The empty-hand case above cannot tell
/// "group filter" from "hand empty".)
#[test]
fn kokoro_non_dollchestra_hand_card_cannot_pay() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kokoro_setup(&mut game, &["PL!HS-PR-017-PR"], None);
    let muse_hand = game.new_id("PL!-sd1-010-SD"); // μ's, not DOLLCHESTRA
    game.add_to_hand(muse_hand);

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        !game.has_pending_choice(),
        "non-DOLLCHESTRA hand card cannot pay the discard cost -> no gate"
    );
    assert_eq!(effective_cost(&game, me), 4, "holder cost unchanged");
    assert!(
        game.state.player1.hand.cards.contains(&muse_hand),
        "the non-DOLLCHESTRA card was not discarded"
    );
}

/// Choose-member leg (idx 213, Anniversary2026 QA): a
/// NON-DOLLCHESTRA stage member must not be choosable — the offered
/// options are exactly the DOLLCHESTRA members (doll + Kozue herself),
/// and the copy reads the doll's printed 11 (-> holder 10), never
/// the μ's member's 4 (-> 3).
#[test]
fn kokoro_non_dollchestra_stage_member_not_choosable() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!HS-bp5-005-R"); // holder, printed cost 4, DOLLCHESTRA
    game.state.player1.stage.stage[1] = me;
    let doll = game.new_id("PL!HS-bp1-002-R"); // DOLLCHESTRA, printed cost 11
    game.assert_card_identity(doll, "PL!HS-bp1-002-R");
    let muse = game.new_id("PL!-sd1-010-SD"); // non-DOLLCHESTRA, slots LAST
    // Stage: [doll, Kozue, μ's]. Choosable = DOLLCHESTRA members only:
    // doll AND Kozue herself (she is DOLLCHESTRA) = exactly 2 options;
    // the μ's member at right must NOT expand it to 3. drain index 0
    // picks the leftmost choosable = doll.
    game.state.player1.stage.stage[0] = doll;
    game.state.player1.stage.stage[2] = muse;
    let hand_doll = game.new_id("PL!HS-bp2-008-R");
    game.add_to_hand(hand_doll);

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "gate offered (DOLLCHESTRA in hand)"
    );
    game.select_option(0); // accept the discard
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "exactly the DOLLCHESTRA members are choosable (doll + Kozue herself); the μ's member is excluded"
    );
    drain_taking_first(&mut game);

    assert_eq!(
        effective_cost(&game, me),
        10,
        "copy reads the DOLLCHESTRA member's printed 11 - 1 = 10, never the μ's member's 4"
    );
}

/// Two cost-copy abilities on one card, plus a third ability that raises the
/// CHOSEN reference's cost — three abilities whose results feed each other.
///
/// Printed (PL!HS-bp5-005-R 徒町小鈴, ab#0 & ab#1 — the AR print splits them):
///   「このメンバーのコストは、選んだメンバーが元々持つコストより1低い値に等しくなる」
/// 「元々持つ」 is the reference's ORIGINAL printed cost. Whatever else has
/// raised that member's cost must NOT count — the copy is from the printed
/// value, not the live one.
///
/// The AR print's two abilities each run their own select step, so the card's
/// own two copies stack. The interaction that is easy to get wrong: a third
/// ability raising the chosen member's cost between the two copies. If the
/// second copy read the live (raised) value instead of 「元々持つ」, its delta
/// would be larger than printed and the two copies would disagree.
#[test]
fn kokoro_second_copy_still_reads_printed_cost_after_reference_was_raised() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id("PL!HS-bp5-005-R"); // holder, printed cost 4
    game.state.player1.stage.stage[1] = me;
    let ref_id = game.new_id("PL!HS-PR-017-PR"); // reference, printed cost 17
    game.state.player1.stage.stage[0] = ref_id;
    let hand_doll = game.new_id("PL!HS-bp2-008-R");
    game.add_to_hand(hand_doll);

    // First copy: reference さやか printed 17 -> me = 16, heart05 = 1.
    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(game.has_pending_choice(), "first gate must be offered");
    game.select_option(0);
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    assert_eq!(effective_cost(&game, me), 16, "first copy: 17 - 1");
    assert_eq!(game.state.mods.get_heart_modifier(me, HeartColor::Heart05), 1);

    // A third ability raises the REFERENCE's cost by +2, and recalc runs.
    // さやか's printed cost is still 17; only the live value moved to 19.
    game.state.mods.add_cost_modifier(ref_id, 2);
    game.state.recalculate_constants();
    assert_eq!(
        effective_cost(&game, ref_id),
        19,
        "third ability raised the reference's LIVE cost to 19"
    );

    // Second copy. Printed semantics: still 17 - 1 = 16, NOT 19 - 1 = 18.
    // The delta is applied to me's printed 4: 16 - 4 = +12 either way, so the
    // assert below is what pins the choice of base.
    // (Pay the gate explicitly like the first copy — a blind
    // drain_choices() here would DECLINE the gate and pass vacuously
    // on first-copy leftovers. A fresh DOLLCHESTRA hand card is also
    // required: the first copy discarded the original one, so without
    // it no second gate is offered at all.)
    let hand_doll2 = game.new_id("PL!HS-bp2-008-R");
    game.add_to_hand(hand_doll2);
    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert!(
        game.has_pending_choice(),
        "second copy: the optional discard gate must be offered again"
    );
    game.select_option(0);
    drain_taking_first(&mut game);
    assert_eq!(
        effective_cost(&game, me),
        16,
        "「元々持つコスト」 is the reference's PRINTED 17, so the second copy \
         re-derives 16 — a raised reference cost must not leak into the copy"
    );
    // Observed engine semantics (pinned, with the ruling question noted):
    // conditional_on_result evaluates its result condition on the
    // RESULTING state (cost 16 >= 10 still true after the delta-0
    // re-derivation), so the followup heart05 grants AGAIN. The first
    // version of this test asserted a THEREBY-BECAUSE transition gate
    // (no second heart) but never actually fired the second copy —
    // it was vacuous. Whether 「これにより…になった場合」 demands a
    // transition is an open rules question; the cost re-derivation
    // (16, not 18/28) above is the load-bearing pin here.
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        2,
        "followup re-evaluates on resulting state: cost still >=10 after re-derivation -> second heart05"
    );
}

/// Mirror: choosing a reference whose cost was LOWERED by another ability
/// must also copy from the printed value, not the lowered one.
#[test]
fn kokoro_copy_ignores_reference_cost_lowered_by_other_ability() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    // bp6-005-R+ 小鈴, printed cost 10 -> holder 10 - 1 = 9, below the 10 threshold.
    let me = game.id("PL!HS-bp5-005-R"); // holder, printed cost 4
    game.state.player1.stage.stage[1] = me;
    let ref_id = game.new_id("PL!HS-bp6-005-R＋"); // printed cost 10
    game.state.player1.stage.stage[0] = ref_id;
    let hand_doll = game.new_id("PL!HS-bp2-004-R");
    game.add_to_hand(hand_doll);
    assert_eq!(game.db.get_card(ref_id).and_then(|c| c.cost), Some(10));

    // A third ability lowers the REFERENCE by -2 before the copy runs.
    game.state.mods.add_cost_modifier(ref_id, -2);
    game.state.recalculate_constants();
    assert_eq!(effective_cost(&game, ref_id), 8, "reference live cost is 8");

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    game.select_option(0);
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    assert_eq!(
        effective_cost(&game, me),
        9,
        "「元々持つコスト」 is printed 10, so 10 - 1 = 9; a lowered reference \
         (8) must not produce 7"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0,
        "9 < 10 -> no heart, as printed"
    );
}

// ====================================================================
// IDX 726 — PL!SP-bp5-017-N 桜小路きな子 常時 hand cost -2 while moved
// ====================================================================

fn kinako_hand(game: &mut TestGame) -> i16 {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    let k = game.id("PL!SP-bp5-017-N"); // printed cost 9
    game.add_to_hand(k);
    k
}

#[test]
fn kinako_hand_cost_minus_two_while_liella_moved() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let k = kinako_hand(&mut game);
    // A Liella! member on stage that moved areas this turn.
    let liella = game.new_id("PL!SP-sd1-002-SD"); // 澁谷かのん, Liella!
    game.state.player1.stage.stage[0] = liella;
    game.state.cards_moved_this_turn.push(liella);
    game.state.position_change_occurred_this_turn = true;

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(k),
        -2,
        "a Liella! member moved this turn -> this hand card costs -2"
    );
}

#[test]
fn kinako_hand_cost_normal_when_liella_did_not_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let k = kinako_hand(&mut game);
    let liella = game.new_id("PL!SP-sd1-002-SD");
    game.state.player1.stage.stage[0] = liella; // staged, never moved

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(k),
        0,
        "no movement this turn -> normal cost"
    );
}

/// Group-filter edge: only a NON-Liella! member moved -> no discount.
#[test]
fn kinako_non_liella_movement_gives_no_discount() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let k = kinako_hand(&mut game);
    let outsider = game.new_id(FILLER); // Nijigasaki member
    game.state.player1.stage.stage[0] = outsider;
    game.state.cards_moved_this_turn.push(outsider);
    game.state.position_change_occurred_this_turn = true;

    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_cost_modifier(k),
        0,
        "the moved member must be 『Liella!』 — others don't count"
    );
}

// ====================================================================
// IDX 461 — PL!S-bp6-003-R 松浦果南 mill -> exact-cost+2 rebirth
// ====================================================================

fn kanan_setup(game: &mut TestGame) -> i16 {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    let me = game.id("PL!S-bp6-003-R"); // 松浦果南, Aqours
    game.state.player1.stage.stage[1] = me;
    game.give_energy(10);
    game.add_to_hand(game.new_id(FILLER)); // hand-discard cost target
    me
}

#[test]
fn kanan_mill_then_debut_exact_cost_plus_two_same_area() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kanan_setup(&mut game);
    // Sacrifice: 千歌 cost 9 on left side. Rebirth target: ダイヤ cost 11 = 9+2.
    let chika = game.new_id("PL!S-bp2-001-R");
    game.state.player1.stage.stage[0] = chika;
    let dia = game.new_id("PL!S-bp2-004-R");
    game.state.player1.waitroom.cards.push(dia);

    game.activate_ability(me);
    drain_taking_first(&mut game); // pay cost, pick sacrifice, pick rebirth

    assert!(
        game.state.player1.waitroom.cards.contains(&chika),
        "sacrificed Aqours member went to the waitroom"
    );
    assert_eq!(
        game.state.player1.stage.stage[0], dia,
        "cost-11 Aqours debuted into the vacated LEFT area"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&dia),
        "reborn member left the waitroom"
    );
}

#[test]
fn kanan_no_matching_cost_only_the_mill_happens() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kanan_setup(&mut game);
    let chika = game.new_id("PL!S-bp2-001-R"); // cost 9
    game.state.player1.stage.stage[0] = chika;
    // Only a WRONG-cost Aqours member in the waitroom (9 != 9+2).
    let wrong = game.new_id("PL!S-PR-016-PR"); // ダイヤ cost 9
    game.state.player1.waitroom.cards.push(wrong);

    game.activate_ability(me);
    drain_taking_first(&mut game);

    assert!(
        game.state.player1.waitroom.cards.contains(&chika),
        "the sacrifice still happened"
    );
    assert_eq!(
        game.state.player1.stage.stage[0], -1,
        "no member debuted into the vacated area (no cost-11 available)"
    );
}

/// exclude_self edge: the ability holder can't be its own sacrifice.
#[test]
fn kanan_cannot_mill_itself() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = kanan_setup(&mut game);
    // Holder is the ONLY own Aqours member on stage.
    let dia = game.new_id("PL!S-bp2-004-R"); // cost 11 = 9(holder)+2
    game.state.player1.waitroom.cards.push(dia);

    game.activate_ability(me);
    drain_taking_first(&mut game);

    assert_eq!(
        game.state.player1.stage.stage[1], me,
        "holder stays on stage — exclude_self prevents self-milling"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&dia),
        "without a sacrifice there is no rebirth either"
    );
}

// ====================================================================
// IDX 840 — PL!HS-cl1-011-CL ド！ド！ド！ choice after optional {E}
// ====================================================================

fn dokidoki_setup(game: &mut TestGame) -> i16 {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    let live = game.id("PL!HS-cl1-011-CL");
    game.give_energy(5);
    live
}

#[test]
fn ddd_decline_pay_does_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = dokidoki_setup(&mut game);
    let mate = game.new_id(FILLER);
    game.state.player1.waitroom.cards.push(mate);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(game.has_pending_choice(), "optional pay gate offered");
    game.select_option(0); // decline

    assert!(
        game.state.player1.waitroom.cards.contains(&mate),
        "declined -> waitroom untouched"
    );
}

#[test]
fn ddd_option_a_retrieves_any_member_from_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = dokidoki_setup(&mut game);
    let mate = game.new_id(FILLER);
    game.state.player1.waitroom.cards.push(mate);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(1); // pay 1 energy
    game.select_option(0); // option A: member retrieval
    drain_taking_first(&mut game); // pick the member

    assert!(
        game.state.player1.hand.cards.contains(&mate),
        "option A retrieved the member to hand"
    );
}

#[test]
fn ddd_option_b_requires_two_cards_in_live_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = dokidoki_setup(&mut game);
    // Exactly ONE card in the live zone -> option B's gate fails.
    game.add_to_hand(live);
    game.set_live_card(live);
    let hs_live = game.new_id("PL!HS-bp1-020-L"); // 蓮ノ空 live in waitroom
    game.state.player1.waitroom.cards.push(hs_live);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(1); // pay
    game.select_option(1); // option B
    drain_taking_first(&mut game);

    assert!(
        !game.state.player1.hand.cards.contains(&hs_live),
        "live zone has <2 cards -> option B must not retrieve anything"
    );
}

#[test]
fn ddd_option_b_with_two_live_cards_fetches_hasunosora_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = dokidoki_setup(&mut game);
    game.add_to_hand(live);
    game.set_live_card(live);
    // Second card in the live zone satisfies 「2枚以上」.
    let second = game.new_id("PL!HS-bp1-021-L");
    game.state.player1.live_card_zone.cards.push(second);
    let hs_live = game.new_id("PL!HS-bp1-020-L");
    game.state.player1.waitroom.cards.push(hs_live);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.select_option(1); // pay
    game.select_option(1); // option B
    drain_taking_first(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&hs_live),
        "gate met -> 『蓮ノ空』 live card retrieved to hand"
    );
}
