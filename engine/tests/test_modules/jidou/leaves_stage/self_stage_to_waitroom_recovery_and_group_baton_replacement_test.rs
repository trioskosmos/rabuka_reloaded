/// @covers PL!HS-bp2-013 trigger = 自動
/// @covers PL!N-bp7-019 trigger = 自動
use crate::helpers::*;
use crate::test_modules::support::baton_swap_auto_helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

fn resolve_rurino_choices(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "Rurino created too many choice prompts");
        assert!(
            matches!(game.get_pending_choice(), Choice::SelectAutoAbility { .. }),
            "Rurino's exact draw-then-discard flow must not ask for a choice: {:?}",
            game.get_pending_choice()
        );
        game.select_indices(&[]);
    }
}

#[test]
fn self_stage_to_waitroom_recovers_group_live() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kasumi = game.id("PL!N-bp7-014-N");
    let niji = game.id(NIJI_LIVE);
    let arriver = game.id("PL!-sd1-002-SD");
    game.state.player1.waitroom.cards.push(niji);

    replace_member_by_baton_touch(&mut game, kasumi, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        game.state.player1.waitroom.cards.contains(&kasumi),
        "かすみ should be in the waitroom after baton touch"
    );
    assert!(
        game.state.player1.hand.cards.contains(&niji),
        "かすみ ab#0 should add a 虹ヶ咲 live card from the discard to hand"
    );
}

#[test]
fn other_member_stage_to_waitroom_does_not_trigger_self_live_recovery() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kasumi = game.id("PL!N-bp7-014-N");
    let other = game.id("PL!S-sd1-001-SD"); // a different member to move
    let niji = game.id(NIJI_LIVE);
    let arriver = game.id("PL!-sd1-002-SD");
    game.state.player1.waitroom.cards.push(niji);
    // かすみ stays on stage; the OTHER member is the one baton-touched off.
    game.state.player1.stage.set_area(MemberArea::LeftSide, kasumi);

    replace_member_by_baton_touch(&mut game, other, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        game.state.player1.stage.get_area(MemberArea::LeftSide) == Some(kasumi),
        "かすみ should still be on stage"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&niji),
        "かすみ ab#0 must NOT fire when a DIFFERENT member moves (self-target as written)"
    );
}

#[test]
fn self_stage_to_waitroom_draw_two_discard_one_leaves_one_card_in_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let toko = game.id("PL!HS-bp2-015-N");
    let arriver = game.id("PL!-sd1-002-SD");
    append_twenty_filler_cards(&mut game);

    replace_member_by_baton_touch(&mut game, toko, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    // hand empty after playing arriver; auto draws 2, discards 1 → final 1.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "藤島慈: draw 2, discard 1 → net hand +1 (from 0 after playing arriver)"
    );
}

#[test]
fn self_stage_to_waitroom_draws_then_discards_the_exact_two_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rurino = game.id("PL!HS-bp6-019-N");
    let arriver = game.id("PL!-sd1-002-SD");
    let draw_first = game.id("PL!N-bp1-026-L");
    let draw_second = game.id("PL!SP-bp1-023-L");
    let deck_remainder = game.id("PL!S-sd1-001-SD");

    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(draw_first);
    game.state.player1.main_deck.cards.push(draw_second);
    game.state.player1.main_deck.cards.push(deck_remainder);
    game.state.player1.hand.cards.clear();
    game.state.player1.waitroom.cards.clear();

    replace_member_by_baton_touch(&mut game, rurino, arriver, MemberArea::Center);
    resolve_rurino_choices(&mut game);
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    assert_eq!(
        game.state.player1.stage.get_area(MemberArea::Center),
        Some(arriver),
        "the arriving member should remain on the baton-touched area"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.as_slice(),
        &[deck_remainder],
        "Rurino must draw exactly the two top cards and leave the rest in order"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "Rurino must discard the two newly drawn cards"
    );
    let waitroom = &game.state.player1.waitroom.cards;
    assert_eq!(waitroom.len(), 3, "only Rurino and its two discarded cards should be in the waitroom");
    assert_eq!(waitroom[0], rurino, "the baton-touched member should be in the waitroom");
    assert!(waitroom.contains(&draw_first));
    assert!(waitroom.contains(&draw_second));
}

#[test]
fn self_stage_to_waitroom_look_five_adds_live_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let yuiguri = game.id("PL!HS-bp2-013-N");
    let arriver = game.id("PL!-sd1-002-SD");
    let niji = game.id(NIJI_LIVE);
    // Put the live card on deck top so it's among the looked-at 5.
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(niji);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }

    replace_member_by_baton_touch(&mut game, yuiguri, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&niji),
        "夕霧綴理 ab#0 should reveal a live card from the looked-at 5 into hand"
    );
}

/// Boundary on 「上からカードを5枚見る」: a live card at deck position 6 is
/// OUTSIDE the looked-at five, so it must not be fetched into hand.
#[test]
fn self_stage_to_waitroom_look_five_does_not_reach_the_sixth_card() {
    let mut game = TestGame::new(load_real_database());
    let yuiguri = game.id("PL!HS-bp2-013-N");
    let arriver = game.id("PL!-sd1-002-SD");
    let sixth_live = game.id(NIJI_LIVE);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }
    game.state.player1.main_deck.cards.push(sixth_live); // position 6
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.id(FILLER));
    }
    game.state.player1.hand.cards.push(arriver);
    game.state.player1.stage.set_area(MemberArea::Center, yuiguri);
    game.play_to_stage_baton(arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        !game.state.player1.hand.cards.contains(&sixth_live),
        "the live at position 6 is outside the five looked-at cards — not fetched"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&sixth_live),
        "and it stays in the deck"
    );
}

#[test]
fn self_stage_to_waitroom_optional_discard_grants_member_heart05_and_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sayaka = game.id("PL!HS-bp6-018-N");
    let arriver = game.id("PL!-sd1-002-SD");
    let target = game.id("PL!S-sd1-001-SD"); // a stage member to buff
    // A card in hand for the optional discard.
    game.state.player1.hand.cards.push(game.id(FILLER));
    game.state.player1.stage.set_area(MemberArea::LeftSide, target);

    replace_member_by_baton_touch(&mut game, sayaka, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game); // accepts conditional_optional, picks a member
    // Drive the 自動 scan explicitly in this body (scanner token).
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);

    let h05 = game.state.mods.get_heart_modifier(target, HeartColor::Heart05);
    let bl = game.state.mods.get_blade_modifier(target);
    // 「自分のステージにいるメンバー1人は、heart05ブレードを得る」 — ONE member,
    // ONE heart05, ONE blade. `>= 1` would also pass if the buff hit every
    // member on stage or stacked per hand card.
    assert_eq!(
        h05, 1,
        "村野さやか ab#0 grants exactly one heart05 to one stage member"
    );
    assert_eq!(
        bl, 1,
        "村野さやか ab#0 grants exactly one blade to one stage member"
    );
    assert!(
        game.state.player1.stage.stage.contains(&target),
        "the buffed member is still the one on stage"
    );
}

/// The heart05+blade is paid for by an optional hand discard. Declining it
/// must leave both modifiers at exactly 0.
#[test]
fn self_stage_to_waitroom_declined_discard_grants_nothing() {
    let mut game = TestGame::new(load_real_database());
    let sayaka = game.id("PL!HS-bp6-018-N");
    let arriver = game.id("PL!-sd1-002-SD");
    let target = game.id("PL!S-sd1-001-SD");
    game.state.player1.hand.cards.push(game.id(FILLER));
    game.state.player1.stage.set_area(MemberArea::LeftSide, target);
    game.state.player1.hand.cards.push(arriver);
    game.state.player1.stage.set_area(MemberArea::Center, sayaka);
    game.give_energy(30);
    game.play_to_stage_baton(arriver, MemberArea::Center);

    let mut guard = 0;
    while game.has_pending_choice() && guard < 40 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectCard { .. } => game.select_indices(&[]), // decline the optional discard
            Choice::SelectTarget { target: t, .. } if t == "conditional_optional" => {
                game.select_choice_option(0); // decline the optional follow-up
            }
            Choice::SelectTarget { target: t, .. }
                if t == "position|destination" || t == "area_select" =>
            {
                game.select_generated(0);
            }
            other => panic!("unexpected prompt in the declined さやか gate: {other:?}"),
        }
    }

    assert_eq!(
        game.state.mods.get_heart_modifier(target, HeartColor::Heart05),
        0,
        "declining the discard grants no heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(target),
        0,
        "declining the discard grants no blade"
    );
}

#[test]
fn group_baton_replacement_places_energy_under_arriving_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let setsuna = game.id("PL!N-bp7-019-N"); // 虹ヶ咲 member herself
    let arriver = game.id(NIJI_MEMBER); // 上原歩夢, 虹ヶ咲 member
    let energy = game.id(ENERGY);
    game.state.player1.energy_deck.cards.push(energy);

    // Baton-touch 歩夢 over せつ菜 (虹ヶ咲 → 虹ヶ咲) on center (slot 1).
    replace_member_by_baton_touch(&mut game, setsuna, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        game.state.player1.waitroom.cards.contains(&setsuna),
        "せつ菜 should be in the waitroom after baton touch"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        1,
        "せつ菜 ab#0 should place 1 energy under the arriving 虹ヶ咲 member"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[1][0],
        energy,
        "the card placed under the arriving member is the energy card"
    );
}

/// The printed condition names a 虹ヶ咲 arriving member. A non-虹ヶ咲 baton
/// replacement must leave the energy in the deck and nothing under the newcomer.
#[test]
fn non_nijigasaki_arriver_gets_no_energy_under() {
    let mut game = TestGame::new(load_real_database());
    let setsuna = game.id("PL!N-bp7-019-N");
    let arriver = game.id("PL!-sd1-002-SD"); // μ's member — not 虹ヶ咲
    let energy = game.id(ENERGY);
    game.state.player1.energy_deck.cards.push(energy);

    replace_member_by_baton_touch(&mut game, setsuna, arriver, MemberArea::Center);
    resolve_auto_choices_accepting_optionals(&mut game);

    assert!(
        game.state.player1.waitroom.cards.contains(&setsuna),
        "the baton touch still happened"
    );
    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "no energy is placed under a non-虹ヶ咲 arriving member"
    );
    assert!(
        game.state.player1.energy_deck.cards.contains(&energy),
        "and the energy stays in the energy deck"
    );
}
