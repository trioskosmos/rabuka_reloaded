//! 桜内梨子 `PL!S-bp2-002-P/R` ab#0 (自動, idx 538).
//!
//! {{jidou.png|自動}}このメンバーがステージから控え室に置かれたとき、
//! 手札を1枚控え室に置いてもよい。そうした場合、自分の控え室から
//! 『Aqours』のライブカードを1枚手札に加える。
//!
//! Driven by a REAL baton touch: a cost-4 ability-less filler is played onto
//! Riko's centre slot, which sends her stage → waitroom and fires the auto.
//! The retrieval filter is pinned by banking a mixed waitroom: two 『Aqours』
//! live cards (both selectable), a non-Aqours live and an 『Aqours』 member
//! (neither selectable) — the member proves the filter is live-card AND group,
//! not just group.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const RIKO: &str = "PL!S-bp2-002-P"; // cost 4
const FILLER: &str = "PL!-sd1-010-SD"; // cost 4, ability-less
/// 『Aqours』 live cards.
const AQ_LIVE_A: &str = "PL!S-bp2-019-L";
const AQ_LIVE_B: &str = "PL!S-sd1-019-SD";
/// μ's live: wrong group.
const OTHER_LIVE: &str = "PL!-sd1-020-SD";
/// 『Aqours』 MEMBER: right group, wrong card type.
const AQ_MEMBER: &str = "PL!S-sd1-006-SD";

struct Fixture {
    game: TestGame,
    riko: i16,
    cost_card: i16,
    spare: i16,
    aq_a: i16,
    aq_b: i16,
    other_live: i16,
    aq_member: i16,
}

/// Stage Riko at centre, bank the mixed waitroom, then baton-touch a filler
/// over her so the stage → waitroom auto fires for real.
fn leave_stage(accept_baton: bool) -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::Center, riko);

    let cost_card = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(cost_card);
    game.add_to_hand(spare);

    let aq_a = game.id(AQ_LIVE_A);
    let aq_b = game.id(AQ_LIVE_B);
    let other_live = game.id(OTHER_LIVE);
    let aq_member = game.id(AQ_MEMBER);
    game.assert_card_in_group(aq_a, "Aqours", "retrievable Aqours live A");
    game.assert_card_in_group(aq_b, "Aqours", "retrievable Aqours live B");
    game.assert_card_in_group(aq_member, "Aqours", "Aqours member must still be excluded");
    for c in [aq_a, aq_b, other_live, aq_member] {
        game.add_to_discard(c);
    }

    let baton = game.id(FILLER);
    game.add_to_hand(baton);
    game.give_energy(4);
    game.play_to_stage_baton(baton, MemberArea::Center);

    assert!(
        game.has_pending_choice(),
        "Riko leaving the stage must offer the optional discard"
    );
    if accept_baton {
        // First prompt is the optional hand→discard cost.
        game.assert_choice_kind(&["SelectCard"]);
        game.select_indices(&[0]);
    }

    Fixture {
        game,
        riko,
        cost_card,
        spare,
        aq_a,
        aq_b,
        other_live,
        aq_member,
    }
}

#[test]
fn riko_leaves_stage_discard_recovers_aqours_live() {
    let mut f = leave_stage(true);
    let game = &mut f.game;

    assert!(
        game.state.player1.waitroom.cards.contains(&f.riko),
        "precondition: the baton touch sent Riko to the waitroom"
    );

    // The retrieval prompt is filtered to the two 『Aqours』 live cards only.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "accepted discard -> recover prompt"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only the two 『Aqours』 live cards are candidates: the non-Aqours live \
         and the Aqours member are filtered out"
    );
    game.select_waitroom_card_filtered(f.aq_a);

    assert!(
        game.state.player1.hand.cards.contains(&f.aq_a),
        "the chosen Aqours live reached hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&f.aq_b),
        "the unchosen Aqours live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&f.other_live),
        "a non-Aqours live is never retrieved"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&f.aq_member),
        "an Aqours MEMBER is never retrieved: the filter is live_card too"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&f.cost_card),
        "the discarded hand card was paid into the waitroom"
    );
    assert!(
        game.state.player1.hand.cards.contains(&f.spare),
        "only one hand card was paid"
    );
    assert!(!game.has_pending_choice(), "ability finished");
}

#[test]
fn riko_leaves_stage_declined_discard_recovers_nothing() {
    let mut f = leave_stage(false);
    let game = &mut f.game;
    game.select_indices(&[]); // decline the optional discard

    assert!(!game.has_pending_choice(), "declined -> no retrieval prompt");
    assert!(
        game.state.player1.hand.cards.contains(&f.cost_card),
        "declined: nothing was discarded"
    );
    let wr = &game.state.player1.waitroom.cards;
    assert!(
        wr.contains(&f.aq_a) && wr.contains(&f.aq_b),
        "declined: both Aqours lives stay banked"
    );
}

#[test]
fn riko_leaves_stage_no_aqours_live_leaves_waitroom_untouched() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let riko = game.id(RIKO);
    game.add_to_stage(MemberArea::Center, riko);
    let cost_card = game.id(FILLER);
    game.add_to_hand(cost_card);
    let other_live = game.id(OTHER_LIVE);
    let aq_member = game.id(AQ_MEMBER);
    game.add_to_discard(other_live);
    game.add_to_discard(aq_member);

    let baton = game.id(FILLER);
    game.add_to_hand(baton);
    game.give_energy(4);
    game.play_to_stage_baton(baton, MemberArea::Center);

    assert!(game.has_pending_choice(), "optional discard offered");
    game.select_indices(&[0]); // accept the discard

    assert!(
        !game.has_pending_choice(),
        "no 『Aqours』 live in the waitroom -> the recovery leg does nothing"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other_live),
        "the non-Aqours live stays banked"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&aq_member),
        "the Aqours member stays banked"
    );
}
