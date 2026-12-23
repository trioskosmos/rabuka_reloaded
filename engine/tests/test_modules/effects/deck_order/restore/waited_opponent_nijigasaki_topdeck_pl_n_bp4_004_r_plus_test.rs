use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!-sd1-010-SD";

fn trigger_auto(game: &mut TestGame, cid: i16, trigger: AbilityTrigger, trigger_str: &str) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| {
            a.triggers
                .as_deref()
                .is_some_and(|t| t.contains(trigger_str))
        })
        .expect("card should have the requested trigger ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        trigger,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
}

#[test]
fn pl_n_bp4_004_r_plus_live_start_waited_opponents_recover_nijigasaki_member_to_deck_top() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let karin = game.id("PL!N-bp4-004-R＋");

    let opp_a = game.new_id(FILLER);
    let opp_b = game.new_id(FILLER);
    let opp_active = game.new_id(FILLER);
    game.state.player2.stage.stage = [opp_a, opp_b, opp_active];
    game.state.mods.add_orientation_modifier(opp_a, "wait");
    game.state.mods.add_orientation_modifier(opp_b, "wait");
    game.state.player1.stage.stage[1] = karin;

    let niji_a = game.id("PL!N-bp3-002-R");
    let niji_b = game.new_id("PL!N-bp3-002-R");
    let niji_c = game.new_id("PL!N-bp3-002-R");
    game.state
        .player1
        .waitroom
        .cards
        .extend_from_slice(&[niji_a, niji_b, niji_c]);

    trigger_auto(&mut game, karin, AbilityTrigger::LiveStart, "ライブ開始時");

    assert!(
        game.has_pending_choice(),
        "selection from the waitroom should be asked"
    );
    game.select_indices(&[0, 1]);

    let deck_top: Vec<_> = game
        .state
        .player1
        .main_deck
        .cards
        .iter()
        .take(2)
        .copied()
        .collect();
    assert!(
        deck_top.contains(&niji_a) || deck_top.contains(&niji_b),
        "selected members are placed on top of the deck"
    );
}

const AB0: &str = "カードを1枚引く";
const AB1: &str = "ウェイト状態のメンバーの数まで";

/// Trigger the specific ライブ開始時 ability whose text contains `needle`
/// (the card has two of them, so trigger-string matching alone is ambiguous).
fn trigger_ab(game: &mut TestGame, cid: i16, needle: &str) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時") && a.full_text.contains(needle))
        .unwrap_or_else(|| panic!("no ライブ開始時 ability containing {needle}"));
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
}

fn selectable_count(game: &TestGame) -> usize {
    rabuka_engine::game_setup::generate_possible_actions(&game.state)
        .iter()
        .filter(|a| {
            a.parameters
                .as_ref()
                .and_then(|p| p.card_indices.as_ref())
                .is_some_and(|i| !i.is_empty())
        })
        .count()
}

/// ab#0: draw exactly 1, then wait exactly one opponent member - and only a
/// member with cost 9 or less is offered (Karin herself costs 15).
#[test]
fn ab0_draws_one_and_only_waits_a_cheap_opponent_member() {
    let mut game = TestGame::new(load_real_database());
    let karin = game.id("PL!N-bp4-004-R＋");
    game.state.player1.stage.stage[1] = karin;
    let cheap = game.new_id("PL!-sd1-010-SD"); // cost 4
    let pricey = game.new_id("PL!N-bp4-004-P"); // cost 15
    game.state.player2.stage.stage = [cheap, pricey, -1];
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let hand_before = game.state.player1.hand.cards.len();

    trigger_ab(&mut game, karin, AB0);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "ab#0 draws exactly one card"
    );
    assert!(game.has_pending_choice(), "the wait target must be asked");
    assert_eq!(
        selectable_count(&game),
        1,
        "only the cost-4 member is offered; the cost-15 member is filtered out"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(cheap),
        Some("wait"),
        "the cheap member is waited"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(pricey),
        None,
        "the expensive member is never touched"
    );
}

/// ab#1 counts WAITED opponent members: with none waited there is nothing to
/// select and no card may move to the deck top.
#[test]
fn ab1_with_no_waited_opponents_offers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let karin = game.id("PL!N-bp4-004-R＋");
    game.state.player1.stage.stage[1] = karin;
    let opp = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp, -1, -1];
    let niji = game.new_id("PL!N-bp3-002-R");
    game.state.player1.waitroom.cards.push(niji);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let top_before = game.state.player1.main_deck.cards.first().copied();

    trigger_ab(&mut game, karin, AB1);

    if game.has_pending_choice() {
        assert_eq!(selectable_count(&game), 0, "nothing may be selectable");
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        top_before,
        "the deck top must not change"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&niji),
        "the waitroom card stays"
    );
}

/// ab#1 only offers 『虹ヶ咲』 MEMBER cards from the waitroom.
#[test]
fn ab1_offers_only_niji_members() {
    let mut game = TestGame::new(load_real_database());
    let karin = game.id("PL!N-bp4-004-R＋");
    game.state.player1.stage.stage[1] = karin;
    let opp1 = game.new_id("PL!-sd1-010-SD");
    let opp2 = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp1, opp2, -1];
    game.state.mods.add_orientation_modifier(opp1, "wait");
    game.state.mods.add_orientation_modifier(opp2, "wait");
    let niji = game.new_id("PL!N-bp3-002-R"); // 虹ヶ咲 member
    let non_group = game.new_id("PL!-sd1-001-SD"); // member, not 虹ヶ咲
    let live = game.new_id("PL!SP-bp5-025-L"); // 虹ヶ咲 live, not a member
    game.state.player1.waitroom.cards.extend_from_slice(&[niji, non_group, live]);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    trigger_ab(&mut game, karin, AB1);

    assert!(game.has_pending_choice(), "2 waited opponents → a selection is offered");
    assert_eq!(
        selectable_count(&game),
        1,
        "only the 虹ヶ咲 member is offered (not the non-group member, not the live)"
    );
    game.select_indices(&[0]);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(niji),
        "the selected 虹ヶ咲 member goes to the deck top"
    );
}

/// ab#1's count is a MAX of the waited-opponent count: with 1 waited opponent
/// only one card can be selected even when three are available.
#[test]
fn ab1_selects_at_most_the_waited_count() {
    let mut game = TestGame::new(load_real_database());
    let karin = game.id("PL!N-bp4-004-R＋");
    game.state.player1.stage.stage[1] = karin;
    let opp = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp, -1, -1];
    game.state.mods.add_orientation_modifier(opp, "wait");
    let a = game.new_id("PL!N-bp3-002-R");
    let b = game.new_id("PL!N-bp3-002-R");
    let c = game.new_id("PL!N-bp3-002-R");
    game.state.player1.waitroom.cards.extend_from_slice(&[a, b, c]);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    trigger_ab(&mut game, karin, AB1);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        2,
        "exactly one card leaves the waitroom"
    );
}

/// ab#1 with two selected cards: both end up on top of the deck in the chosen
/// order (the card prints 「好きな順で」).
#[test]
fn ab1_two_selected_members_both_go_on_top() {
    let mut game = TestGame::new(load_real_database());
    let karin = game.id("PL!N-bp4-004-R＋");
    game.state.player1.stage.stage[1] = karin;
    let opp1 = game.new_id("PL!-sd1-010-SD");
    let opp2 = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [opp1, opp2, -1];
    game.state.mods.add_orientation_modifier(opp1, "wait");
    game.state.mods.add_orientation_modifier(opp2, "wait");
    let a = game.new_id("PL!N-bp3-002-R");
    let b = game.new_id("PL!N-bp3-002-R");
    game.state.player1.waitroom.cards.extend_from_slice(&[a, b]);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    trigger_ab(&mut game, karin, AB1);

    assert!(game.has_pending_choice());
    game.select_indices(&[0, 1]);
    // Any remaining prompt is the 「好きな順」 placement order: keep order 0,1.
    while game.has_pending_choice() {
        game.select_indices(&[0, 1]);
    }
    let top: Vec<i16> = game.state.player1.main_deck.cards.iter().take(2).copied().collect();
    assert!(
        top.contains(&a) && top.contains(&b),
        "both selected members are on top, got {top:?} (a={a} b={b})"
    );
}
