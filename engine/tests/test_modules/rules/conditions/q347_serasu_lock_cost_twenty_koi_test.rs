//! Q347 — セラス 柳田 リリエンフェルト `PL!HS-bp8-007-R＋` ab#0 (常時):
//!
//! 「自分のステージにアクティブ状態の「桂城 泉」がいるかぎり、自分と相手の
//!   ステージにいるコスト4以下のメンバーの【起動】能力は起動できない。」
//!
//! 葉月恋 `PL!SP-pb2-005-R` costs 20. The lock is keyed to the MEMBER whose
//! 起動 is being activated, so a cost-4 member's 起動 copied UNDER 恋 is still
//! activatable from 恋 — and so is any other such copied 起動. The low-cost
//! original, staged elsewhere, must remain locked.

use crate::helpers::*;
use rabuka_engine::triggers::TriggerKind;
use rabuka_engine::zones::MemberArea;

/// 葉月恋 `PL!SP-pb2-005-R` — cost 20, KALEIDOSCORE / 『Liella!』.
const KOI: &str = "PL!SP-pb2-005-R";
/// セラス 柳田 リリエンフェルト `PL!HS-bp8-007-R＋` — the lock's owner.
const SERASU: &str = "PL!HS-bp8-007-R＋";
/// 桂城 泉 — セラス's gate; must be ACTIVE on the same stage.
const IZUMI: &str = "PL!HS-bp5-008-R";
/// Cheap 『Liella!』 members whose 起動 is copied under 恋.
const LOW_A: &str = "PL!SP-sd1-006-SD"; // 桜小路きな子, cost 2
const LOW_B: &str = "PL!SP-bp4-018-N"; // 米女メイ, cost 4
/// A 《Liella!》 card and a live card for the copied 起動 effects to fetch.
const LIVE: &str = "PL!-sd1-020-SD";

struct Setup {
    game: TestGame,
    koi: i16,
    low_staged: i16,
    fetched: i16,
}

/// P1: [泉, 恋, セラス]; P2: the low-cost original on stage. `under` is put
/// beneath 恋 and its 起動 is copied by 恋's 常時 on recalculation.
fn setup(under_no: &str, waitroom_card: &str) -> Setup {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let izumi = game.new_id(IZUMI);
    let koi = game.new_id(KOI);
    let serasu = game.new_id(SERASU);
    let low_staged = game.new_id(LOW_A);
    let under = game.new_id(under_no);
    let fetched = game.new_id(waitroom_card);
    game.assert_card_identity(koi, KOI);
    game.assert_card_identity(serasu, SERASU);
    assert_eq!(
        game.db.get_card(koi).and_then(|c| c.cost),
        Some(20),
        "premise: 恋 costs 20, above the lock's cost-4 ceiling"
    );

    game.state.player1.stage.stage = [izumi, koi, serasu];
    game.state.player2.stage.stage = [low_staged, -1, -1];
    game.state
        .mods
        .add_orientation_modifier(izumi, "active");
    game.state.player1.stage.place_under_card(MemberArea::Center, under);
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.push(fetched);
    game.state.player1.hand.cards.clear();
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(5);
    game.state.recalculate_constants();
    Setup {
        game,
        koi,
        low_staged,
        fetched,
    }
}

/// Q347 premise: with an active 泉 beside セラス the lock is live, it reaches
/// the cost-2 original on the opponent's stage, and it does NOT reach 恋.
#[test]
/// Q347 — lock hits the low-cost original, not the cost-20 host.
fn q347_lock_applies_to_low_cost_original_but_not_koi() {
    let setup = setup(LOW_A, LIVE);
    assert!(
        rabuka_engine::ability::util::start_ability_activation_suppressed(
            &setup.game.state,
            setup.low_staged
        ),
        "Q347: the cost-2 original is covered by セラス's cost≤4 lock"
    );
    assert!(
        !rabuka_engine::ability::util::start_ability_activation_suppressed(
            &setup.game.state,
            setup.koi
        ),
        "Q347: 恋's own cost is 20, so the lock cannot attach to her"
    );
    assert!(
        setup
            .game
            .state
            .gained_card_abilities
            .get(&setup.koi)
            .is_some_and(|list| list
                .iter()
                .any(|a| a.has_trigger(TriggerKind::Activation))),
        "premise: 恋 copied a 起動 ability from the card beneath her"
    );
}

/// Q347: the low-cost original's printed 起動 really is blocked — this is the
/// positive control that keeps 恋's success from being "the lock is off".
#[test]
/// Q347 — low-cost original's own 起動 is refused.
fn q347_low_cost_originals_own_kidou_is_blocked() {
    let mut setup = setup(LOW_A, LIVE);
    let err = setup
        .game
        .activate_ability_for(Side::P2, setup.low_staged)
        .expect_err("Q347: セラス's lock must refuse the cost-2 member's 起動");
    assert!(
        err.contains("block_start_abilities"),
        "Q347: the refusal must name the 起動 lock, got: {err}"
    );
}

/// Q347: 「その能力を発動できます」 — 恋 fires the copied 起動. The observable
/// effect of 桜小路きな子's ability is 恋 moving to the waitroom and one live
/// card coming from the waitroom to hand.
#[test]
/// Q347 — koi fires the copied low-cost kidou.
fn q347_koi_fires_copied_low_cost_kidou() {
    let mut setup = setup(LOW_A, LIVE);
    setup.game.activate_ability(setup.koi);
    setup.game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        setup.game.state.player1.hand.cards.contains(&setup.fetched),
        "Q347: the copied 起動 must still resolve — a live card reaches hand"
    );
    assert!(
        setup.game.state.player1.waitroom.cards.contains(&setup.koi),
        "Q347: the copied 起動's self-move cost moves 恋, the host, to the waitroom"
    );
}

/// Q347: 「他に得ている【起動】能力も発動できます」 — a SECOND copied 起動, also
/// from a cost≤4 member, is likewise fireable from 恋 (cost 20).
#[test]
/// Q347 — koi also fires a second gained kidou.
fn q347_koi_fires_a_second_gained_kidou() {
    // 米女メイ `PL!SP-bp4-018-N` (cost 4) fetches a 『Liella!』 card from the
    // waitroom; 桜小路きな子 is such a card and is NOT the under-card here.
    let mut setup = setup(LOW_B, LOW_A);
    let under_second = setup
        .game
        .state
        .gained_card_abilities
        .get(&setup.koi)
        .and_then(|list| list.iter().find(|a| {
            a.has_trigger(TriggerKind::Activation)
                && a.full_text.contains("『Liella!』")
        }))
        .expect("premise: 恋 must have copied 米女メイ's 起動");
    assert!(
        !under_second
            .full_text
            .contains("桜小路きな子"),
        "premise: the second copied ability is the 米女メイ one"
    );

    setup.game.activate_ability(setup.koi);
    setup.game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        setup.game.state.player1.hand.cards.contains(&setup.fetched),
        "Q347: the second gained 起動 must resolve too — the 《Liella!》 card \
         reaches hand"
    );
}
