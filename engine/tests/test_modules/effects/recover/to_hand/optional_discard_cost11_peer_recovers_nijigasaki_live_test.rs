//! 上原歩夢 `PL!N-pb1-001-R` 登場 (idx 488):
//! 「手札を1枚控え室に置いてもよい：自分のステージにこのメンバー以外のコスト11の
//! メンバーがいる場合、自分の控え室から『虹ヶ咲』のライブカードを1枚手札に加える。」
//!
//! Driven by a REAL debut (`play_to_stage` from Main). The peer is staged by
//! direct assignment (already on stage — its own debut must not fire).
//! Branches pin: the exact-cost `=` gate (10 and 13 both fail), instance-
//! based `exclude_self` (Ayumu alone does not count; a second Ayumu copy
//! does), the optional-discard decline, and the live+group recovery filter
//! (mixed waitroom pool with filtered-indices pin).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const AYUMU: &str = "PL!N-pb1-001-R"; // cost 11
const PEER_11: &str = "PL!N-pb1-012-R"; // 鐘 嵐珠, cost 11
const PEER_10: &str = "PL!N-pb1-010-R"; // 三船栞子, cost 10
const PEER_13: &str = "PL!N-pb1-002-R"; // 中須かすみ, cost 13
const NIJI_LIVE: &str = "PL!N-bp1-026-L"; // Poppin' Up!
const NON_NIJI_LIVE: &str = "PL!-sd1-019-SD"; // START:DASH!!
const FILLER: &str = "PL!-sd1-010-SD"; // cost 4 member, discard fodder

fn assert_printed(game: &TestGame, card_no: &str, want_cost: u8) {
    let id = game.id(card_no);
    game.assert_card_identity(id, card_no);
    assert_eq!(
        game.db.get_card(id).and_then(|c| c.cost),
        Some(want_cost),
        "{card_no} printed cost"
    );
}

/// Common setup: Ayumu + unique fodder in hand, 20 energy, peer staged on
/// LeftSide by direct assignment (None = Ayumu alone), waitroom pool set.
/// Returns (ayumu, fodder, peer_opt, waitroom_ids in order).
fn setup(game: &mut TestGame, peer: Option<&str>, waitroom: &[&str]) -> (i16, i16, Option<i16>, Vec<i16>) {
    let filler = game.new_id(FILLER);
    fill_decks(game, filler);
    assert_printed(game, AYUMU, 11);
    if let Some(p) = peer {
        assert_printed(game, p, match p {
            PEER_11 => 11,
            PEER_10 => 10,
            PEER_13 => 13,
            _ => unreachable!(),
        });
    }
    let ayumu = game.new_id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    let fodder = game.new_id(FILLER);
    game.add_to_hand(ayumu);
    game.add_to_hand(fodder);
    game.give_energy(20);
    let mut peer_id = None;
    if let Some(p) = peer {
        let pid = game.new_id(p);
        game.state.player1.stage.stage[MemberArea::LeftSide as usize] = pid;
        peer_id = Some(pid);
    }
    let mut wait_ids = Vec::new();
    for no in waitroom {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        wait_ids.push(id);
    }
    (ayumu, fodder, peer_id, wait_ids)
}

/// After `play_to_stage(ayumu)`, drain any SelectAutoAbility ordering prompt
/// (the cost-11 peer 鐘嵐珠 watches cost-11 debuts and queues its own 自動
/// next to Ayumu's 登場), choosing Ayumu's debut first. Returns with the
/// optional-discard cost prompt (if any) still pending.
fn resolve_debut_ordering(game: &mut TestGame, ayumu: i16) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 6 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { options, .. } => {
                let pos = options
                    .iter()
                    .position(|o| o.card_id == Some(ayumu))
                    .expect("Ayumu's debut must be among the auto options");
                game.select_indices(&[pos]);
            }
            _ => break,
        }
    }
}

#[test]
fn debut_cost11_peer_recovers_nijigasaki_live_from_mixed_pool() {
    let mut game = TestGame::new(load_real_database());
    // [non-Niji live, Niji member(declined type), Niji live, Niji live2]
    let (ayumu, fodder, peer, ids) = setup(
        &mut game,
        Some(PEER_11),
        &[NON_NIJI_LIVE, PEER_11, NIJI_LIVE, NIJI_LIVE],
    );
    let [wrong_live, niji_member, live1, live2] = [ids[0], ids[1], ids[2], ids[3]];
    let _ = peer;

    game.play_to_stage(ayumu, MemberArea::Center);
    resolve_debut_ordering(&mut game, ayumu);
    game.assert_select_card("hand", 1, true);
    let fodder_pos = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == fodder)
        .expect("fodder in hand");
    game.select_indices(&[fodder_pos]);

    // Recovery prompt: only the two Niji lives are selectable (positions 2,3
    // in the waitroom pool at prompt time — fodder not yet moved? fodder is
    // paid first, so pool is [wrong_live, niji_member, live1, live2, fodder]).
    match game.get_pending_choice().clone() {
        Choice::SelectCard {
            zone,
            filtered_indices,
            ..
        } => {
            assert_eq!(zone, "discard");
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[2, 3][..]),
                "only 虹ヶ咲 lives selectable"
            );
        }
        other => panic!("expected discard recovery choice, got {other:?}"),
    }
    game.select_waitroom_card_filtered(live1);

    assert!(!game.has_pending_choice());
    assert!(game.state.player1.hand.cards.contains(&live1), "chosen live recovered");
    assert!(game.state.player1.waitroom.cards.contains(&fodder), "fodder paid to waitroom");
    assert!(game.state.player1.waitroom.cards.contains(&wrong_live));
    assert!(game.state.player1.waitroom.cards.contains(&niji_member));
    assert!(game.state.player1.waitroom.cards.contains(&live2));
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], ayumu);
}

#[test]
fn debut_declining_optional_discard_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (ayumu, fodder, _peer, ids) = setup(&mut game, Some(PEER_11), &[NIJI_LIVE]);

    game.play_to_stage(ayumu, MemberArea::Center);
    resolve_debut_ordering(&mut game, ayumu);
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]); // decline 「してもよい」

    assert!(!game.has_pending_choice());
    assert!(game.state.player1.hand.cards.contains(&fodder), "fodder stays in hand on decline");
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]), "live stays in waitroom");
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], ayumu);
}

#[test]
fn debut_without_cost11_peer_does_not_recover() {
    // Ayumu alone: her own cost-11 must not satisfy 「このメンバー以外」.
    // Sequencing (traced): the optional cost prompt fires BEFORE the
    // condition is evaluated — paying it recovers nothing because the
    // condition then fails. Pin that observable exactly.
    let mut game = TestGame::new(load_real_database());
    let (ayumu, fodder, _peer, ids) = setup(&mut game, None, &[NIJI_LIVE]);

    game.play_to_stage(ayumu, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    let fodder_pos = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == fodder)
        .expect("fodder in hand");
    game.select_indices(&[fodder_pos]);
    game.drain_choices_strict(&[], &[]);
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "cost was offered before the condition gate and paid"
    );
    assert!(!game.has_pending_choice());
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "exclude_self: Ayumu alone does not unlock the recovery"
    );
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], ayumu);
}

#[test]
fn debut_second_ayumu_copy_counts_as_cost11_peer() {
    let mut game = TestGame::new(load_real_database());
    let (ayumu, fodder, _peer, ids) = setup(&mut game, None, &[NIJI_LIVE]);
    // Second copy of the SAME print staged as the peer (instance, not name).
    let copy = game.new_id(AYUMU);
    game.state.player1.stage.stage[MemberArea::LeftSide as usize] = copy;

    game.play_to_stage(ayumu, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    let fodder_pos = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == fodder)
        .expect("fodder in hand");
    game.select_indices(&[fodder_pos]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(game.state.player1.hand.cards.contains(&ids[0]), "second copy unlocks recovery");
}

#[test]
fn debut_cost10_peer_does_not_unlock_recovery() {
    let mut game = TestGame::new(load_real_database());
    let (ayumu, _fodder, _peer, ids) = setup(&mut game, Some(PEER_10), &[NIJI_LIVE]);

    game.play_to_stage(ayumu, MemberArea::Center);
    // Cost-before-condition sequencing: the prompt fires, then the
    // exact-cost gate fails and nothing is recovered.
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]);
    game.drain_choices_strict(&[], &[]);
    assert!(!game.has_pending_choice());
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "cost 10 peer: exact-cost `=` gate fails, live unrecovered"
    );
}

#[test]
fn debut_cost13_peer_does_not_unlock_recovery() {
    let mut game = TestGame::new(load_real_database());
    let (ayumu, _fodder, _peer, ids) = setup(&mut game, Some(PEER_13), &[NIJI_LIVE]);

    game.play_to_stage(ayumu, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]);
    game.drain_choices_strict(&[], &[]);
    assert!(!game.has_pending_choice());
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "cost 13 peer: exact-cost `=` gate fails (>= would have fired), live unrecovered"
    );
}

#[test]
fn debut_wrong_pool_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (ayumu, fodder, _peer, ids) = setup(
        &mut game,
        Some(PEER_11),
        &[NON_NIJI_LIVE, PEER_11],
    );

    game.play_to_stage(ayumu, MemberArea::Center);
    resolve_debut_ordering(&mut game, ayumu);
    game.assert_select_card("hand", 1, true);
    let fodder_pos = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == fodder)
        .expect("fodder in hand");
    game.select_indices(&[fodder_pos]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(!game.has_pending_choice());
    assert!(game.state.player1.waitroom.cards.contains(&fodder), "cost still paid");
    assert!(game.state.player1.waitroom.cards.contains(&ids[0]), "non-Niji live stays");
    assert!(game.state.player1.waitroom.cards.contains(&ids[1]), "Niji member stays (live-only filter)");
}
