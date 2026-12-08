//! 乙宗 梢 `PL!HS-bp1-003-R＋` ab#1 (起動, idx 53) — 4-print family.
//!
//! 「起動 ターン1回 E：自分の控え室から4コスト以下の『蓮ノ空』のメンバーカードを
//! 1枚手札に加える。」
//!
//! Driven through a REAL `ActionType::UseAbility` activation (`activate_ability_index`),
//! never a synthetic effect call. The two printed gates are pinned separately:
//! `cost_limit <= 4` excludes a cost-10 Hasunosora member, and the 蓮ノ空 group
//! filter excludes an equally cheap μ's member. The bound is asserted as
//! inclusive at exactly 4, and an ineligible-only pool must not raise a prompt.
//!
//! The prompt's `group` field stays unset: the engine filters the candidate
//! list by group but does not echo that filter into the choice.
//! Group correctness is instead pinned behaviourally — an ineligible μ's card
//! is seeded AHEAD of the eligible members, so a group-blind `[0]` answer would
//! take the wrong card and fail the hand assertions.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const KOZUE: &str = "PL!HS-bp1-003-R＋"; // 乙宗 梢, cost 13; 起動 is ab#1
const ABILITY_INDEX: usize = 1;
const HS_COST2: &str = "PL!HS-PR-014-PR"; // 日野下花帆, cost 2, 蓮ノ空
const HS_COST4: &str = "PL!HS-PR-003-PR"; // 乙宗 梢, cost 4, 蓮ノ空
const HS_COST10: &str = "PL!HS-PR-001-PR"; // 日野下花帆, cost 10, 蓮ノ空
const MUS_COST4: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, cost 4, μ's
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    kozue: i16,
    hs2: i16,
    hs4: i16,
    hs10: i16,
    mus4: i16,
}

/// Waitroom order: [μ's cost4, HS cost10, HS cost2, HS cost4].
fn stage_kozue() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kozue = game.id(KOZUE);
    game.assert_card_identity(kozue, KOZUE);
    let hs2 = game.id(HS_COST2);
    let hs4 = game.id(HS_COST4);
    let hs10 = game.id(HS_COST10);
    let mus4 = game.id(MUS_COST4);
    game.assert_card_cost(hs2, 2);
    game.assert_card_cost(hs4, 4);
    game.assert_card_cost(hs10, 10);
    game.assert_card_cost(mus4, 4);
    game.assert_card_in_group(hs2, "蓮ノ空", "the card the recovery must take");
    game.assert_card_in_group(hs4, "蓮ノ空", "the inclusive cost-4 boundary");
    game.assert_card_in_group(mus4, "μ's", "not a 蓮ノ空 member");

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.waitroom.cards.extend([mus4, hs10, hs2, hs4]);
    game.state.player1.stage.stage[0] = kozue;
    game.give_energy(10);
    Fixture { game, kozue, hs2, hs4, hs10, mus4 }
}

fn assert_recovery_prompt(game: &TestGame) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            cost_limit,
            cost_limit_operator,
            card_type,
            ..
        } => {
            assert_eq!(zone, "discard", "控え室 is the choice zone `discard`");
            assert_eq!(*count, 1, "メンバーカードを1枚手札に加える");
            assert_eq!(cost_limit, &Some(4), "コスト4以下");
            assert_eq!(
                cost_limit_operator.as_deref(),
                Some("<="),
                "4以下 — cost 4 itself qualifies"
            );
            assert_eq!(
                card_type.as_deref(),
                Some("member_card"),
                "only member cards are legal picks"
            );
        }
        _other => panic!(
            "expected a cost-filtered waitroom SelectCard, got {}",
            game.pending_choice_summary()
        ),
    }
}

#[test]
fn activation_takes_one_cheap_hs_member_and_leaves_the_expensive_and_other_group() {
    let Fixture { mut game, kozue, hs2, hs4, hs10, mus4 } = stage_kozue();
    let energy0 = game.state.player1.energy_zone.active_count();

    game.activate_ability_index(kozue, ABILITY_INDEX);
    assert_recovery_prompt(&game);
    // Filtered candidates are [HS cost2, HS cost4]; take ONLY the first.
    // A group-blind prompt would offer μ's cost4 at [0] instead.
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0 - 1,
        "the printed E cost paid exactly one energy"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(
        hand.len(),
        1,
        "メンバーカードを1枚 — exactly one card joins the hand, got {hand:?}"
    );
    assert!(hand.contains(&hs2), "the selected 蓮ノ空 member reaches hand");
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&hs4), "1枚 — the second eligible member stays");
    assert!(wr.contains(&hs10), "コスト4以下 — cost 10 is not eligible");
    assert!(wr.contains(&mus4), "『蓮ノ空』 — a μ's member is not eligible");
}

#[test]
fn cost_four_is_inclusive() {
    let Fixture { mut game, kozue, hs2, hs4, hs10, mus4 } = stage_kozue();
    // Keep two eligible cost-4 instances so the engine must prompt instead of
    // auto-resolving a singleton candidate list.
    game.state.player1.waitroom.cards.retain(|cid| *cid != hs2);
    let hs4_second = game.new_id(HS_COST4);
    game.state.player1.waitroom.cards.push(hs4_second);

    game.activate_ability_index(kozue, ABILITY_INDEX);
    assert_recovery_prompt(&game);
    game.select_indices(&[0]);

    assert!(
        game.state.player1.hand.cards.contains(&hs4),
        "コスト4以下 includes cost 4 itself"
    );
    assert!(game.state.player1.waitroom.cards.contains(&hs10));
    assert!(game.state.player1.waitroom.cards.contains(&mus4));
}

#[test]
fn an_ineligible_only_pool_raises_no_prompt_and_recovers_nothing() {
    let Fixture { mut game, kozue, hs2, hs4, hs10, mus4 } = stage_kozue();
    game.state.player1.waitroom.cards.retain(|cid| *cid == hs10 || *cid == mus4);
    // hs2 and hs4 are now absent; dedupe the unused bindings explicitly.
    let _ = (hs2, hs4);

    game.activate_ability_index(kozue, ABILITY_INDEX);

    assert!(
        !game.has_pending_choice(),
        "no eligible member must not produce an empty selection prompt"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "nothing is recovered from an ineligible-only waitroom"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        2,
        "both non-qualifying cards stay in the waitroom"
    );
}
