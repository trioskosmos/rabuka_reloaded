//! 絢瀬絵里 `PL!-pb2-011-P＋` / `-R` — ab#1 (自動):
//!
//! 相手のステージにいるメンバーが自分のカードの効果によってウェイト状態になるたび、
//! このメンバーの下に置かれているカードが2枚以下の場合、自分の控え室にある
//! 『BiBi』のメンバーカード1枚をこのメンバーの下に置く。
//!
//! Three clauses stack: the trigger (an OPPONENT stage member becomes wait BY YOUR
//! card's effect), the gate (2 or fewer cards already under THIS member), and the
//! placement (a BiBi member from discard goes under THIS member). The sibling test
//! file `.../under_member/pb2_bibi_member_under_per_blade_pl_pb2_011_p_plus_test.rs`
//! covers only ab#0 (the 常時 per-Blade gain), so ab#1 is pinned here.

use crate::helpers::*;
use rabuka_engine::core::game_state::RecordedState;

const ERI: &str = "PL!-pb2-011-R";
const BIBI_MAKI: &str = "PL!-bp5-006-P"; // 西木野真姫, BiBi
const BIBI_ERI: &str = "PL!-bp5-011-N"; // 絢瀬絵里, BiBi
const BIBI_HONOKA: &str = "PL!-bp5-002-P"; // 高坂穂乃果, BiBi
const OPP_CHEAP: &str = "PL!N-PR-009-PR"; // 優木せつ菜, cost 2, opponent stage

/// Eri at center, a BiBi member in discard, an opponent member on stage that turns
/// wait by an OWN card's effect. ab#1 must place the discard BiBi member under Eri.
#[test]
fn own_effect_wait_places_a_bibi_member_under_this_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    let maki = game.id(BIBI_MAKI);
    game.assert_card_identity(maki, BIBI_MAKI);
    let opp = game.id(OPP_CHEAP);

    game.state.player1.stage.stage = [-1, eri, -1];
    game.state.player2.stage.stage = [opp, -1, -1];
    game.add_to_discard(maki);

    // Own-caused wait of the opponent member.
    game.state.recently_state_changed.push((
        opp,
        RecordedState::Active,
        RecordedState::Wait,
        "p1".into(),
        -1,
    ));
    scan_autos_both(&mut game);

    assert!(
        !game.state.player1.waitroom.cards.contains(&maki),
        "the BiBi member must leave the discard (waitroom={:?})",
        game.state.player1.waitroom.cards
    );
    assert!(
        game.state.player1.stage.under_cards[1].contains(&maki),
        "自分のカードの効果によって…ウェイト状態になるたび — an own-effect wait must place \
         the discard BiBi member under THIS member (under={:?})",
        game.state.player1.stage.under_cards[1]
    );
}

/// The gate: 「このメンバーの下に置かれているカードが2枚以下の場合」. With THREE cards
/// already under Eri the clause is false, so the ability must NOT place a fourth.
#[test]
fn three_under_cards_block_the_placement() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    let under1 = game.new_id(BIBI_MAKI);
    let under2 = game.new_id(BIBI_ERI);
    let under3 = game.new_id(BIBI_HONOKA);
    let discard_bibi = game.id(BIBI_MAKI);
    let opp = game.id(OPP_CHEAP);

    game.state.player1.stage.stage = [-1, eri, -1];
    game.state.player2.stage.stage = [opp, -1, -1];
    for card in [under1, under2, under3] {
        game.state
            .player1
            .stage
            .place_under_card(rabuka_engine::zones::MemberArea::Center, card);
    }
    game.add_to_discard(discard_bibi);
    let under_before = game.state.player1.stage.under_cards[1].len();
    assert_eq!(under_before, 3, "precondition: three cards are under Eri");

    game.state.recently_state_changed.push((
        opp,
        RecordedState::Active,
        RecordedState::Wait,
        "p1".into(),
        -1,
    ));
    scan_autos_both(&mut game);

    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        3,
        "カードが2枚以下の場合 — with 3 already underneath the clause is false and no \
         fourth card may be placed (under={:?}, discard={:?})",
        game.state.player1.stage.under_cards[1],
        game.state.player1.waitroom.cards
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&discard_bibi),
        "the discard BiBi member must stay in the discard when the gate is closed"
    );
}

/// The trigger: no wait transition → the ability must not place anything. Guards
/// against the ability firing on an unrelated scan sweep.
#[test]
fn no_wait_transition_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    let maki = game.id(BIBI_MAKI);
    let opp = game.id(OPP_CHEAP);

    game.state.player1.stage.stage = [-1, eri, -1];
    game.state.player2.stage.stage = [opp, -1, -1];
    game.add_to_discard(maki);

    // No recently_state_changed record: no member turned wait.
    scan_autos_both(&mut game);

    assert!(
        game.state.player1.stage.under_cards[1].is_empty(),
        "with no wait transition nothing may be placed (under={:?})",
        game.state.player1.stage.under_cards[1]
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&maki),
        "the BiBi member must remain in the discard"
    );
}
