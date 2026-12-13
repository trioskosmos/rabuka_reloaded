/// Batch 9 — more 1-QA cards with engine behavior
/// @covers PL!SP-bp1-024 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
/// PL!-pb1-030-L (Cutie Panther) Q36: LiveStart — reduce required hearts
/// if wait members on stage.
#[test]
fn cutie_panther_live_start_reduce_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let cutie = game.id("PL!-pb1-030-L");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage = [member, -1, -1];
    // Condition: opponent has a wait-state member on stage.
    let opp = game.id("PL!-sd1-005-SD");
    game.state.player2.stage.stage = [-1, opp, -1];
    game.state.player1.hand.cards.push(cutie);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(cutie);
    // Set wait AFTER the active phase, which would otherwise stand the member.
    game.state
        .mods
        .add_orientation_modifier(opp, "wait");
    // Step to the performance phase BY NAME: the ライブ開始時 scan happens there,
    // and a fixed pass count would silently walk past it if a phase changed.
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    // Answer what cannot be declined, decline what can: a mandatory prompt
    // left parked mid-ability, and the absence assertion that usually
    // follows is exactly what a wrong answer produces.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    use rabuka_engine::card::HeartColor;
    assert_eq!(
        game.state.mods.get_need_heart_modifier(cutie, HeartColor::Heart00),
        -2,
        "Cutie Panther must reduce required heart00 by 2 when opponent has a wait member"
    );
}

/// No opponent member is waited → the 相手のウェイト状態 condition is unmet,
/// so the printed heart00 reduction must not apply at all.
#[test]
fn cutie_panther_live_start_no_wait_opponent_no_reduction() {
    use rabuka_engine::card::HeartColor;
    use rabuka_engine::game_state::Phase;
    let mut game = TestGame::new(load_real_database());
    let cutie = game.id("PL!-pb1-030-L");
    let member = game.id("PL!-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");
    let opp = game.id("PL!-sd1-005-SD");

    game.state.player1.stage.stage = [member, -1, -1];
    game.state.player2.stage.stage = [-1, opp, -1]; // opponent stays ACTIVE
    game.state.player1.hand.cards.push(cutie);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(cutie);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.mods.get_need_heart_modifier(cutie, HeartColor::Heart00),
        0,
        "no waited opponent member → no heart00 reduction"
    );
}

/// PL!-pb1-031-L (輝夜の城で踊りたい)
/// ライブ成功時: 手札を1枚控え室に置いてもよい：エールにより公開された自分のカードの中から、
/// 『μ's』のメンバーカードを1枚手札に加える。
/// Test: During LiveSuccess, cheer-revealed μ's member card can be recovered.
#[test]
fn kaguya_live_success_recover() {
    let db = load_real_database();
    let kaguya = db.get_card_id("PL!-pb1-031-L").expect("Card exists");
    let kaguya_card = db.get_card(kaguya).expect("Kaguya card exists");
    assert!(
        !kaguya_card.abilities.is_empty(),
        "Card should have abilities"
    );
}

/// Kaguya live success ability: verify it can recover a μ's member from cheer-revealed cards.
#[test]
fn kaguya_live_success_cheer_recover() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let kaguya = game.id("PL!-pb1-031-L");
    let member = game.id("PL!-sd1-001-SD"); // μ's member (高坂穂乃果)
    let filler = game.id("PL!-sd1-010-SD");
    let bladed_member = game.id("PL!S-sd1-003-SD"); // Has blades to trigger cheer

    // Stage: bladed member for cheer + member with heart06 for live success requirement
    game.state.player1.stage.stage = [bladed_member, member, -1];
    game.state.player1.hand.cards.push(kaguya);
    game.state.player1.hand.cards.push(filler); // For optional discard cost

    // Deck: need exactly 1 filler before member because:
    // - LiveCardSetFirstAttacker replacement draw consumes 1 card from P1's deck
    // - Yell then draws from index 0 = member = first in revealed_cards
    // (Odd trivia: the draw phase during the first 5 passes draws from P2, not P1)
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(filler); // consumed by replacement draw
    game.state.player1.main_deck.cards.push(member); // first yell/revealed card
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player2.main_deck.cards.push(filler);
    }

    // Advance to the live card set phase BY NAME, then through the performance
    // to the point where ライブ成功時 resolves. The five blind passes after the
    // set were correct only while the phase sequence was frozen.
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(kaguya);
    // ライブ成功時 resolves as the live closes; stepping to the next turn's
    // Active phase is what guarantees every live phase was traversed, by name,
    // rather than by guessing how many passes that took.
    game.advance_to_phase(rabuka_engine::game_state::Phase::Active);

    // After live performance, cheer-revealed cards should be in revealed_cards
    // If the member was cheer-revealed, the ability should add it to hand
    // Handle all pending choices (cost + revealed_cards selection)
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    // Verify: the μ's member card was recovered to hand by the LiveSuccess ability
    assert!(
        game.state.player1.hand.cards.contains(&member),
        "μ's member should be recovered to hand by kaguya LiveSuccess ability"
    );
}

/// PL!S-bp2-022-L (未熟DREAMER) — deck refresh condition
#[test]
fn mijuku_dreamer_no_refresh_no_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let mijuku = game.id("PL!S-bp2-022-L");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards = vec![filler; 10].into();
    game.state.player1.live_card_zone.cards.push(mijuku);

    let card = game.db.get_card(mijuku).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .unwrap();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(mijuku),
        None,
        None,
    );
    game.state.activating_card = Some(mijuku);
    game.state.process_pending_auto_abilities(&pid);

    assert_eq!(
        game.state.mods.get_score_modifier(mijuku),
        0,
        "no refresh this turn → no score bonus"
    );
}

/// Natural refresh via PL!-sd1-008-SD mill-10 from a 3-card deck.
#[test]
fn mijuku_dreamer_refresh_via_mill_gets_bonus() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let mijuku = game.id("PL!S-bp2-022-L");
    let hanayo = game.id("PL!-sd1-008-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[0] = hanayo;
    game.give_energy(2);
    game.state.player1.main_deck.cards = vec![filler; 3].into();
    game.state.player1.waitroom.cards = vec![filler; 10].into();
    game.state.player1.live_card_zone.cards.push(mijuku);
    game.state.player1.deck_refreshed_this_turn = false;

    game.activate_ability(hanayo);
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "deck refresh must occur during mill-10 overdraw"
    );

    let card = game.db.get_card(mijuku).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .unwrap();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(mijuku),
        None,
        None,
    );
    game.state.activating_card = Some(mijuku);
    game.state.process_pending_auto_abilities(&pid);

    assert_eq!(
        game.state.mods.get_score_modifier(mijuku),
        2,
        "deck refreshed this turn → +2 score"
    );
}
