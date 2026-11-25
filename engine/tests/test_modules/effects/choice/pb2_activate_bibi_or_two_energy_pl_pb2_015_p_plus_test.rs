//! 西木野真姫 `PL!-pb2-015-P＋` (自動, ターン1回)
//!
//! Text, with the icon markup rendered as plain labels:
//!
//!   自動／ターン1回 — 自分の『BiBi』のカードの効果によって、相手のステージにいる
//!   メンバーがウェイト状態になったとき、以下から1つを選ぶ。
//!     ・自分のステージにいる『BiBi』のメンバー1人をアクティブにする。
//!     ・エネルギーを2枚アクティブにする。
//!
//! In English: once per turn, when one of MY BiBi cards' effects puts an OPPONENT's
//! member into wait, choose one of: (1) make one BiBi member on my stage active
//! again, or (2) activate 2 energy.
//!
//! The mechanism is shared with 19 other cards — all parse as `action: choice` with N
//! sub-effects under `options` (this one has 2; `PL!S-bp6-020-L` and `PL!SP-pb2-011-PP`
//! have 3). The prompt is a `SelectTarget` whose option list is read from
//! `game.state.get_pending_choice_json()` and answered with `select_option(n)`; see
//! `conditional_choice_options_execution_test.rs::bouken_three_options`.
//!
//! # What is pinned here
//!
//! Both branches are pinned end to end: branch 2 activates exactly two energy cards
//! and asks nothing further; branch 1 activates the 『BiBi』 member on the stage. The
//! gate is also pinned negatively — a non-BiBi own card's effect that waits an
//! opponent member must NOT satisfy the 自動.
//!
//! The trigger is a `state_change_condition` scoped by `self_effect_only` +
//! `cause_group_names: [BiBi]` (see `evaluate_state_change_condition` and the parser's
//! `_try_state_change`). The fixture therefore stages a REAL recorded transition —
//! pushing onto `recently_state_changed` with the causing card id — rather than only
//! setting an orientation modifier. See docs/PBLL02_ABILITY_REVIEW.md §8.3.

use crate::helpers::*;
use rabuka_engine::core::game_state::RecordedState;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ERI: &str = "PL!-pb2-015-P＋";
const BIBI_MEMBER: &str = "PL!-pb2-002-PP"; // 絢瀬絵里, BiBi
const ENERGY: &str = "LL-E-001-SD";
const FILLER: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, μ's — a NON-BiBi own card
const OPPONENT: &str = "PL!S-bp5-012-N";

fn fill_decks(game: &mut TestGame) {
    let f = game.id(FILLER);
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

/// Stage ERI, wait an opponent member (the trigger), and fire the 自動 with the
/// choice pending. Three energy cards sit in the zone and none are active, so
/// 「2枚」 is observable.
///
/// The trigger must be a real recorded transition caused by a BiBi card:
/// `cause_group = Some(bibi_cause)`. The card's condition is a
/// `state_change_condition` scoped with `self_effect_only` + `cause_group_names:
/// [BiBi]`, so a bare `add_orientation_modifier` (no recorded transition) no
/// longer satisfies it — see `evaluate_state_change_condition`.
fn fired_with_cause(bibi_cause: bool) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);

    let eri = game.id(ERI);
    game.assert_card_identity(eri, ERI);
    let bibi = game.id(BIBI_MEMBER);
    game.assert_card_in_group(bibi, "BiBi", "branch-1 target");
    let opp = game.id(OPPONENT);
    game.assert_card_identity(opp, OPPONENT);

    game.state.player1.stage.stage[MemberArea::LeftSide as usize] = eri;
    game.state.player1.stage.stage[MemberArea::Center as usize] = bibi;
    game.state.player2.stage.stage[MemberArea::Center as usize] = opp;

    // The causer: a BiBi card (Eri herself) or a non-BiBi own card (Honoka).
    let cause = if bibi_cause { eri } else { game.id(FILLER) };
    let pid = game.state.player1.id.clone();
    game.state.activating_card = Some(cause);
    game.state.recently_state_changed.push((
        opp,
        RecordedState::Active,
        RecordedState::Wait,
        pid.clone(),
        cause,
    ));
    game.state.mods.add_orientation_modifier(opp, "wait");

    for _ in 0..3 {
        game.state.player1.energy_zone.cards.push(game.id(ENERGY));
    }

    let ability_id = {
        let card = game.db.get_card(eri).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref() == Some("自動"))
            .unwrap_or_else(|| panic!("{} lacks a 自動 ability", card.card_no));
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let card_no = game.db.get_card(eri).unwrap().card_no.to_string();
    game.state.activating_card = Some(eri);
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::Auto,
        pid.clone(),
        Some(card_no),
        Some(eri),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
    game
}

/// BiBi-caused wait: the trigger is satisfied.
fn fired() -> TestGame {
    fired_with_cause(true)
}

/// A choice is presented when the trigger fires.
#[test]
fn a_choice_is_presented_on_the_trigger() {
    let mut game = fired();
    assert!(
        game.has_pending_choice(),
        "以下から1つを選択 must present a prompt"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the two-way fork is presented as a target-style choice"
    );
    game.select_option(0);
}

/// Branch 2: exactly two energy cards activate, and nothing else is asked.
#[test]
fn option_two_activates_two_energy() {
    let mut game = fired();
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "precondition: no energy is active before the choice"
    );
    game.select_option(1);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "エネルギーを2枚アクティブにする — exactly two energy cards became active"
    );
    assert!(
        !game.has_pending_choice(),
        "this branch needs no follow-up prompt; got {:?}. A prompt here would mean \
         branch 1 leaked in.",
        game.pending_choice_type()
    );
}

/// Branch 1: the 『BiBi』 member on the stage is activated.
///
/// This branch had no test at all. Its option parses as `change_state` on a counted
/// stage member, which is the shape `_fix_member_selection_target` corrected: it used
/// to carry `target: "self"`, so the engine resolved it to the activating card and
/// auto-selected that instead of the member, and the branch silently did nothing.
#[test]
fn option_one_activates_the_bibi_member() {
    let mut game = fired();
    let bibi = game.state.player1.stage.stage[MemberArea::Center as usize];
    assert_ne!(bibi, -1, "precondition: a member stands on the centre stage");
    game.state.mods.add_orientation_modifier(bibi, "wait");
    assert_eq!(
        game.state.mods.get_orientation_modifier(bibi),
        Some("wait"),
        "precondition: the member is waited, so activating it is observable"
    );

    game.select_option(0);
    let mut g = 0;
    while game.has_pending_choice() && g < 5 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectTarget"]);
        game.select_indices(&[0]);
        g += 1;
    }

    assert_ne!(
        game.state.mods.get_orientation_modifier(bibi),
        Some("wait"),
        "自分のステージにいる『BiBi』のメンバー1人をアクティブにする — the member named by \
         the clause is the object of the effect"
    );
}

/// Choosing branch 2 must not activate a member — that is branch 1's job.
///
/// Note the staged card is read back from the stage rather than re-requested with
/// `game.id(BIBI_MEMBER)`. `id()` hands out a FRESH pooled instance per call, so the
/// old version of this test asserted on a card that was never in play and passed for
/// the wrong reason.
#[test]
fn option_two_activates_no_member() {
    let mut game = fired();
    let bibi = game.state.player1.stage.stage[MemberArea::Center as usize];
    assert_ne!(bibi, -1, "precondition: a member stands on the centre stage");
    game.select_option(1);

    assert_ne!(
        game.state.mods.get_orientation_modifier(bibi),
        Some("active"),
        "エネルギーを2枚 branch must not also activate the BiBi member — \
         「以下から1つを選ぶ」 means exactly one branch applies"
    );
}

/// The 自動 is scoped to 自分の『BiBi』のカードの効果. A non-BiBi own card's
/// effect putting an opponent member into wait must NOT satisfy it.
#[test]
fn a_non_bibi_cause_does_not_fire() {
    let game = fired_with_cause(false);
    assert!(
        !game.has_pending_choice(),
        "cause_group_names: [BiBi] must reject a μ's card as the cause; got prompt {:?}",
        game.pending_choice_type()
    );
}
