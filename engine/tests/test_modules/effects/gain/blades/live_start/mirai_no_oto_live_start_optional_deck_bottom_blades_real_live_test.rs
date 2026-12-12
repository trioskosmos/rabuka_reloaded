//! `PL!SP-bp7-028-L` 未来の音が聴こえる ab#0 (ライブ開始時):
//!
//!   自分の控え室にある『Liella!』のメンバーカードを9枚選び、それらをシャッフルし、
//!   デッキの一番下に置いてもよい。そうしたとき、ライブ終了時まで、自分のステージに
//!   いるすべてのメンバーはブレードを得る。
//!
//! The baseline listed idx 1333 as covered-but-undriven: the resolver test
//! `mirai_no_oto_live_start_optional_deck_bottom_blades_test.rs` fires the ability
//! directly with `trigger_auto_ability`, but no test walked a real live so that
//! ライブ開始時 hands this `conditional_on_optional` over itself.
//!
//! Load-bearing clauses pinned here:
//!   * 「控え室にある『Liella!』のメンバーカード」 — the pool is filtered by group;
//!     a μ's member in the waitroom is never offered or moved.
//!   * 「9枚」 — exactly nine move even when more are available.
//!   * 「デッキの一番下に置いてもよい」 is optional — declining moves nothing.
//!   * 「そうしたとき」 — blade reaches ALL stage members only on accept, and
//!     includes a non-Liella! stage member.
//!   * 「ライブ終了時まで」 — the blade is gone once the live closes.
//!
//! @covers PL!SP-bp7-028 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::Phase;

const MIRAI: &str = "PL!SP-bp7-028-L";
const LIELLA: &str = "PL!SP-sd1-004-SD"; // 平安名すみれ, Liella! member
const NON_LIELLA: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, μ's, not Liella!
const FILLER: &str = "PL!-sd1-010-SD";

struct Walk {
    game: TestGame,
    live: i16,
    liella_stage: i16,
    mus_stage: i16,
    liella_waitroom: Vec<i16>,
    non_liella_waitroom: Vec<i16>,
}

/// Stage a Liella! member and a μ's member, seed the waitroom with 12 Liella!
/// members + 3 μ's cards, then set this live card and walk to the live-start
/// window. The conditional_optional offer is left pending for the caller.
fn walk_live_start() -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(15);

    let liella_stage = game.new_id(LIELLA);
    let mus_stage = game.new_id(NON_LIELLA);
    game.assert_card_in_group(liella_stage, "Liella!", "stage Liella! member");
    game.assert_card_in_group(mus_stage, "μ's", "stage μ's control member");
    game.state.player1.stage.stage = [liella_stage, -1, mus_stage];

    let mut liella_waitroom = Vec::new();
    for _ in 0..12 {
        let id = game.new_id(LIELLA);
        liella_waitroom.push(id);
        game.state.player1.waitroom.cards.push(id);
    }
    let mut non_liella_waitroom = Vec::new();
    for _ in 0..3 {
        let id = game.new_id(NON_LIELLA);
        non_liella_waitroom.push(id);
        game.state.player1.waitroom.cards.push(id);
    }

    let live = game.id(MIRAI);
    game.assert_card_identity(live, MIRAI);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    Walk {
        game,
        live,
        liella_stage,
        mus_stage,
        liella_waitroom,
        non_liella_waitroom,
    }
}

fn blade(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_blade_modifier(id)
}

/// Accept the conditional_optional 「…してもよい」 offer.
fn accept_offer(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "the live's own ライブ開始時 must raise the optional offer. Got:\n{}",
        game.pending_choice_summary()
    );
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } => {
            assert!(
                target == "pay_optional_cost:skip_optional_cost"
                    || target == "conditional_optional",
                "expected the optional offer, got target={target}"
            );
            game.select_option(1); // accept
        }
        other => panic!("expected the optional offer, got {other:?}"),
    }
}

/// After accepting, drain the Liella!-member selection. The prompt lists every
/// eligible Liella! member but caps the pick at `count` (the printed nine).
fn resolve_selection(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectCard { zone, count, .. } => {
                assert_eq!(zone, "discard", "the pool is the 控え室");
                let count = *count;
                let available = game.pending_choice_option_count().unwrap_or(0);
                assert_eq!(available, 12, "all 12 Liella! members are candidates");
                let idxs: Vec<usize> = (0..count).collect();
                game.select_indices(&idxs);
            }
            Choice::SelectTarget { target, .. } if target == "order" => {
                // 「シャッフルし、デッキの一番下に置く」 raises an order prompt for
                // the nine chosen cards; keep their selection order.
                game.select_indices(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);
            }
            other => panic!("unexpected prompt while resolving the move: {other:?}"),
        }
    }
    assert!(
        !game.has_pending_choice(),
        "the chain resolves completely. Got:\n{}",
        game.pending_choice_summary()
    );
}

/// Accepting filters the waitroom to Liella! members, moves exactly nine to the
/// deck bottom, and grants blade to every stage member (including the μ's one).
#[test]
fn live_start_accept_moves_nine_liella_and_grants_blade_to_all() {
    let mut w = walk_live_start();
    let deck_before = w.game.state.player1.main_deck.cards.len();
    let waitroom_before = w.game.state.player1.waitroom.cards.len();

    accept_offer(&mut w.game);
    resolve_selection(&mut w.game);

    assert_eq!(
        w.game.state.player1.waitroom.cards.len(),
        waitroom_before - 9,
        "exactly nine Liella! members left the 控え室"
    );
    assert_eq!(
        w.game.state.player1.main_deck.cards.len(),
        deck_before + 9,
        "nine cards were added to the deck"
    );
    for id in &w.non_liella_waitroom {
        assert!(
            w.game.state.player1.waitroom.cards.contains(id),
            "the μ's cards in the waitroom are never moved"
        );
    }
    assert_eq!(blade(&w.game, w.liella_stage), 1, "Liella! stage member gains blade");
    assert_eq!(
        blade(&w.game, w.mus_stage),
        1,
        "そうしたとき、すべてのメンバー — the μ's stage member gains blade too"
    );
}

/// Declining moves nothing and grants no blade.
#[test]
fn live_start_declining_moves_nothing_and_grants_no_blade() {
    let mut w = walk_live_start();
    let deck_before = w.game.state.player1.main_deck.cards.len();
    let waitroom_before = w.game.state.player1.waitroom.cards.len();

    assert!(w.game.has_pending_choice(), "precondition: the offer is open");
    match w.game.get_pending_choice() {
        Choice::SelectTarget { .. } => w.game.select_option(0), // skip
        other => panic!("expected the optional offer, got {other:?}"),
    }
    assert!(
        !w.game.has_pending_choice(),
        "declining resolves the chain. Got:\n{}",
        w.game.pending_choice_summary()
    );

    assert_eq!(w.game.state.player1.waitroom.cards.len(), waitroom_before);
    assert_eq!(w.game.state.player1.main_deck.cards.len(), deck_before);
    assert_eq!(blade(&w.game, w.liella_stage), 0);
    assert_eq!(blade(&w.game, w.mus_stage), 0);
}

/// 「ライブ終了時まで」 — the blade from the real live start is temporary.
#[test]
fn live_start_blade_expires_when_the_live_ends() {
    let mut w = walk_live_start();
    accept_offer(&mut w.game);
    resolve_selection(&mut w.game);
    assert_eq!(blade(&w.game, w.liella_stage), 1, "precondition: blade is active");

    w.game.advance_to_phase(Phase::LiveVictoryDetermination);
    let drained = w.game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    w.game.advance_to_phase(Phase::Active);
    let drained = w.game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        blade(&w.game, w.liella_stage),
        0,
        "ライブ終了時まで — the blade is gone after the live closes"
    );
}
