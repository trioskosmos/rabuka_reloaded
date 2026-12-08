//! 夕霧綴理 `PL!HS-bp1-004-R＋` ab#0 (起動, idx 54) — 4-print family.
//!
//! 「起動 ターン1回 E E E：自分の控え室から『蓮ノ空』のライブカードを1枚手札に
//! 加える。」
//!
//! Driven through a REAL `ActionType::UseAbility` activation. The printed
//! `live_card` card-type gate and the 蓮ノ空 group gate are pinned in the same
//! prompt: a μ's live sits ahead of two Hasunosora lives in the waitroom, so an
//! unfiltered recovery would take the wrong card. A second Hasunosora live is
//! required to force a prompt — one eligible candidate auto-resolves silently.
//! The E E E cost is pinned as an active-energy delta of exactly three.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const TSUREGI: &str = "PL!HS-bp1-004-R＋"; // 夕霧綴理, cost 15; 起動 is ab#0
const ABILITY_INDEX: usize = 0;
const HS_LIVE: &str = "PL!HS-bp1-019-L"; // Dream Believers, 蓮ノ空
const HS_LIVE2: &str = "PL!HS-bp1-020-L"; // 365 Days, 蓮ノ空
const MUS_LIVE: &str = "PL!-bp4-025-L"; // 微熱からMystery, μ's
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    tsuregi: i16,
    hs_live: i16,
    hs_live2: i16,
    mus_live: i16,
}

/// Waitroom order: [μ's live, HS live A, HS live B].
fn stage_tsuregi() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let tsuregi = game.id(TSUREGI);
    game.assert_card_identity(tsuregi, TSUREGI);
    let hs_live = game.id(HS_LIVE);
    let hs_live2 = game.id(HS_LIVE2);
    let mus_live = game.id(MUS_LIVE);
    game.assert_card_in_group(hs_live, "蓮ノ空", "the live card the recovery must take");
    game.assert_card_in_group(hs_live2, "蓮ノ空", "second eligible candidate");
    game.assert_card_in_group(mus_live, "μ's", "not a 蓮ノ空 live card");

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.waitroom.cards.extend([mus_live, hs_live, hs_live2]);
    game.state.player1.stage.stage[0] = tsuregi;
    game.give_energy(10);
    Fixture { game, tsuregi, hs_live, hs_live2, mus_live }
}

fn assert_hs_live_prompt(game: &TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            card_type,
            ..
        } => {
            assert_eq!(zone, "discard", "控え室 is the choice zone `discard`");
            assert_eq!(*count, 1, "ライブカードを1枚手札に加える");
            assert_eq!(
                card_type.as_deref(),
                Some("live_card"),
                "only live cards are legal picks"
            );
        }
        _other => panic!(
            "expected a group-filtered live-card SelectCard, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn activation_recovers_the_hs_live_and_not_the_mus_live() {
    let Fixture { mut game, tsuregi, hs_live, hs_live2, mus_live } = stage_tsuregi();
    let energy0 = game.state.player1.energy_zone.active_count();

    game.activate_ability_index(tsuregi, ABILITY_INDEX);
    assert_hs_live_prompt(&game);
    // Filtered candidates are [HS live A, HS live B]; the μ's live first in
    // the waitroom must not appear, so [0] is unambiguous.
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0 - 3,
        "E E E — the printed three-energy cost"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(
        hand.len(),
        1,
        "ライブカードを1枚 — exactly one card joins the hand, got {hand:?}"
    );
    assert!(hand.contains(&hs_live), "the 蓮ノ空 live reaches hand");
    assert!(
        game.state.player1.waitroom.cards.contains(&mus_live),
        "『蓮ノ空』のライブカード — the μ's live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&hs_live2),
        "1枚 — the second 蓮ノ空 live stays in the waitroom"
    );
}

#[test]
fn no_hs_live_means_no_prompt_and_no_recovery() {
    let Fixture { mut game, tsuregi, hs_live, hs_live2, mus_live } = stage_tsuregi();
    game.state.player1.waitroom.cards.retain(|cid| *cid == mus_live);
    let _ = (hs_live, hs_live2);

    game.activate_ability_index(tsuregi, ABILITY_INDEX);

    assert!(
        !game.has_pending_choice(),
        "no eligible 蓮ノ空 live must not produce an empty selection prompt"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "nothing is recovered when the pool has no 蓮ノ空 live"
    );
}
