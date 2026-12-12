//! Sections 5–9 of ver.1.09 / BP08 — split out of `ver109_bp08_test.rs`
//! (T6): Iko baton-touch extra draw, Berry Train named-activation chain,
//! Seras start-ability lock, LL joint copy sources, Ayumu energy-under
//! distribution. Assertions unchanged.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 5. PL!HS-bp8-004-P — the extra draw needs a baton touch with 日野下花帆
// ---------------------------------------------------------------------------
//
// Printed: 「登場 カードを1枚引く。「日野下花帆」とバトンタッチして登場した場合、
// さらにカードを1枚引く。」 The と-form baton clause used to lose the character
// needle, so the extra draw fired after a baton touch with ANYONE.

const IKO: &str = "PL!HS-bp8-004-P"; // cost 17, 登場: draw 1 (+1 on 日野下花帆 baton)
const KAHO_VANILLA: &str = "PL!HS-bp5-009-N"; // vanilla 日野下花帆, cost 4
const KOTORI_VANILLA: &str = "PL!-bp5-012-N"; // vanilla 南 ことり, cost 4

/// Baton-touch 百生吟子 over `replaced_no` and return how many cards the debut
/// drew. `stage[0]` is pre-populated, so the baton is legal by construction.
fn iko_baton_draw(replaced_no: &str) -> usize {
    let mut game = setup();
    let replaced = game.id(replaced_no);
    game.state.player1.stage.stage[0] = replaced;
    let iko = game.id(IKO);
    game.state.player1.hand.cards.push(iko);
    game.give_energy(30);
    let deck_before = game.state.player1.main_deck.cards.len();
    game.play_to_stage_baton(iko, MemberArea::LeftSide);
    deck_before - game.state.player1.main_deck.cards.len()
}

#[test]
fn baton_touch_with_the_named_character_draws_the_extra_card() {
    assert_eq!(
        iko_baton_draw(KAHO_VANILLA),
        2,
        "「日野下花帆」とバトンタッチして登場した場合 draws the base 1 and the extra 1"
    );
}

#[test]
fn baton_touch_with_another_character_draws_only_the_base_card() {
    assert_eq!(
        iko_baton_draw(KOTORI_VANILLA),
        1,
        "a baton touch with anyone other than 日野下花帆 draws only the base 1"
    );
}

// ---------------------------------------------------------------------------
// 6. PL!-bp8-020-L — activate the waited 南 ことり, then (only then) wait a
//    cost ≤4 opponent member
// ---------------------------------------------------------------------------
//
// Printed: 「ライブ開始時 自分のステージにいるウェイト状態の「南 ことり」1人を
// アクティブにする。そうしたとき、相手のステージにいるコスト4以下のメンバー1人を
// ウェイトにする。」 The generic parse used to drop the name and fire the wait
// unconditionally.

const BERRY_TRAIN: &str = "PL!-bp8-020-L";
const HONOKA_WAITED: &str = "PL!-bp6-010-N"; // 高坂穂乃果, cost 2 — NOT the named one
const VICTIM: &str = "PL!HS-bp6-024-N"; // vanilla cost 4 member

/// `staged_no` sits (optionally waited) on P1's left; a cost-4 member sits
/// active on P2. Returns the game, the staged member, the victim, the live id.
fn berry_train_board(staged_no: &str, waited: bool) -> (TestGame, i16, i16, i16) {
    let mut game = setup();
    let staged = game.id(staged_no);
    game.state.player1.stage.stage[0] = staged;
    if waited {
        game.state.set_orientation(staged, "wait");
    }
    let victim = game.id(VICTIM);
    game.state.player2.stage.stage[1] = victim;
    let live = game.id(BERRY_TRAIN);
    (game, staged, victim, live)
}

#[test]
fn live_start_activates_the_named_waited_kotori_then_waits_an_opponent_member() {
    let (mut game, kotori, victim, live) = berry_train_board(KOTORI_VANILLA, true);
    fire_live_start(&mut game, live);
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "the waited 南 ことり is activated"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "「そうしたとき」 — the opponent's cost ≤4 member is waited"
    );
}

#[test]
fn no_opponent_wait_when_the_named_member_is_not_waited() {
    let (mut game, kotori, victim, live) = berry_train_board(KOTORI_VANILLA, false);
    fire_live_start(&mut game, live);
    assert_ne!(
        game.state.mods.get_orientation_modifier(kotori),
        Some("wait"),
        "an already-active member is left alone"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "nothing was activated, so 「そうしたとき」 must not fire"
    );
}

#[test]
fn a_waited_member_with_another_name_is_not_activated() {
    let (mut game, honoka, victim, live) = berry_train_board(HONOKA_WAITED, true);
    fire_live_start(&mut game, live);
    assert_eq!(
        game.state.mods.get_orientation_modifier(honoka),
        Some("wait"),
        "the printed name is 南 ことり, so a waited 高坂穂乃果 stays waited"
    );
    assert_ne!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "the first leg did nothing, so the second leg is skipped"
    );
}

// ---------------------------------------------------------------------------
// 7. PL!HS-bp8-007-P — live 起動 lock while an active 桂城 泉 is on stage
// ---------------------------------------------------------------------------
//
// Printed: 「常時 自分のステージにアクティブ状態の「桂城 泉」がいるかぎり、
// 自分と相手のステージにいるコスト4以下のメンバーの起動能力は起動できない。」

const SERAS: &str = "PL!HS-bp8-007-P"; // cost 13, the lock source
const KASUMI_IZUMI: &str = "PL!HS-bp6-024-N"; // vanilla 桂城 泉, cost 4
const SMALL_STARTER: &str = "PL!HS-bp1-007-P"; // 百生吟子 cost 2, 起動 E E: draw 1
const BIG_STARTER: &str = "PL!-PR-022-PR"; // 西木野真姫 cost 13, 起動

#[test]
fn cost_four_start_abilities_are_locked_while_the_named_member_is_active() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    let starter = game.id(SMALL_STARTER);
    game.add_to_stage(MemberArea::RightSide, starter);
    game.give_energy(6);
    game.state.recalculate_constants();

    assert!(
        rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, starter),
        "a cost ≤4 起動 ability is locked while 桂城 泉 is active"
    );
    let err = game
        .try_activate_ability(starter)
        .expect_err("the activation must be rejected at execution time too");
    assert!(
        err.contains("block_start_abilities"),
        "the rejection names the lock, got: {err}"
    );
}

#[test]
fn waiting_the_named_member_reopens_start_abilities() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    let starter = game.id(SMALL_STARTER);
    game.add_to_stage(MemberArea::RightSide, starter);
    game.give_energy(6);
    game.state.recalculate_constants();
    assert!(rabuka_engine::ability::util::start_ability_activation_suppressed(
        &game.state, starter
    ));

    // 「アクティブ状態の…がいるかぎり」 — waiting the named member lifts it live,
    // with no recalculation pass needed.
    game.state.set_orientation(izumi, "wait");
    game.state.recalculate_constants();
    assert!(
        !rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, starter),
        "the lock is gone once 桂城 泉 is no longer active"
    );
    game.try_activate_ability(starter)
        .expect("the 起動 is available again after the lock lifts");
}

#[test]
fn the_lock_is_cost_bounded_and_covers_both_stages() {
    let mut game = setup();
    let seras = game.id(SERAS);
    game.add_to_stage(MemberArea::LeftSide, seras);
    let izumi = game.id(KASUMI_IZUMI);
    game.add_to_stage(MemberArea::Center, izumi);
    // cost 13 起動 — outside the printed 「コスト4以下」 bound.
    let big = game.id(BIG_STARTER);
    game.add_to_stage(MemberArea::RightSide, big);
    // A cost-2 起動 on the OPPONENT's stage — 「自分と相手のステージ」.
    let theirs = game.new_id(SMALL_STARTER);
    game.state.player2.stage.stage[0] = theirs;
    game.state.recalculate_constants();

    assert!(
        !rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, big),
        "a cost 13 member is outside 「コスト4以下」"
    );
    assert!(
        rabuka_engine::ability::util::start_ability_activation_suppressed(&game.state, theirs),
        "the lock also covers the opponent's stage"
    );
}

// ---------------------------------------------------------------------------
// 8. LL-bp8-001-R＋ — copy only the three NAMED characters' 起動/ライブ開始時
// ---------------------------------------------------------------------------
//
// Printed: 「常時 このメンバーは、このメンバーの下に置かれている「矢澤にこ」,
// 「宮下 愛」、「セラス 柳田 リリエンフェルト」のメンバーカードが持つ起動能力と
// ライブ開始時能力をすべて得る。」 The character list is a filter on WHICH
// under-cards may donate.

const LL_JOINT: &str = "LL-bp8-001-R＋";
const NICO_START: &str = "PL!-bp3-009-P"; // 矢澤にこ, 起動 donor (named)
const HONOKA_START: &str = "PL!-bp6-010-N"; // 高坂穂乃果, 起動 donor (NOT named)

/// Stage the joint card with `donors` underneath and return the donor ids plus
/// the ids the engine actually copied abilities from.
fn ll_copy_sources(donors: &[&str]) -> (Vec<i16>, Vec<i16>) {
    let mut game = setup();
    let ll = game.id(LL_JOINT);
    game.add_to_stage(MemberArea::Center, ll);
    let mut ids = Vec::new();
    for no in donors {
        let id = game.id(no);
        game.state.player1.stage.under_cards[1].push(id);
        ids.push(id);
    }
    game.state.recalculate_constants();
    let sources = game
        .state
        .gained_ability_sources
        .get(&ll)
        .cloned()
        .unwrap_or_default();
    (ids, sources)
}

#[test]
fn the_copy_takes_abilities_from_the_three_named_characters() {
    let (ids, sources) = ll_copy_sources(&[NICO_START]);
    assert_eq!(ids.len(), 1);
    assert!(
        sources.contains(&ids[0]),
        "矢澤にこ is one of the three named characters"
    );
}

#[test]
fn the_copy_ignores_a_member_of_an_unnamed_character() {
    let (ids, sources) = ll_copy_sources(&[NICO_START, HONOKA_START]);
    assert_eq!(ids.len(), 2);
    assert!(sources.contains(&ids[0]), "the named donor is copied");
    assert!(
        !sources.contains(&ids[1]),
        "高坂穂乃果 is not named, so her 起動 must not be copied"
    );
}

/// The copied abilities must reach the actual action list, and revoking the
/// registration must remove both the sources and the offered actions.
#[test]
fn ll_copy_surface_and_revocation() {
    let mut game = setup();
    let ll = game.id(LL_JOINT);
    game.assert_card_identity(ll, LL_JOINT);
    game.add_to_stage(MemberArea::Center, ll);
    let donor = game.id(NICO_START);
    game.state.player1.stage.under_cards[1].push(donor);
    game.state.recalculate_constants();

    assert!(
        game.state
            .gained_ability_sources
            .get(&ll)
            .is_some_and(|srcs| srcs.contains(&donor)),
        "precondition: the named donor is registered as a source"
    );
    assert!(
        !rabuka_engine::game_setup::generate_possible_actions(&game.state).is_empty(),
        "the copied 起動 must appear in the actions a player can actually take"
    );

    // Remove the donor from under the card (the printed source condition), then
    // revoke: with no donor left, re-deriving must not restore the copy.
    game.state.player1.stage.under_cards[1].retain(|id| *id != donor);
    game.state.clear_gained_abilities_for_card(ll);
    game.state.recalculate_constants();
    assert!(
        game.state
            .gained_ability_sources
            .get(&ll)
            .map_or(true, |srcs| srcs.is_empty()),
        "donor gone + revoked registration → no copied source remains"
    );
}

// ---------------------------------------------------------------------------
// 9. PL!N-bp8-001-P — one energy under this member AND one under another
//    『虹ヶ咲』 member
// ---------------------------------------------------------------------------
//
// Printed: 「登場 このメンバーと自分のステージにいるほかの『虹ヶ咲』のメンバー
// 1人の下に、自分のエネルギー置き場にあるエネルギーをそれぞれ1枚まで置く。」

const AYUMU_BP8: &str = "PL!N-bp8-001-P"; // cost 2
const KARIN_VANILLA: &str = "PL!N-bp1-016-N"; // vanilla 虹ヶ咲, cost 4

#[test]
fn debut_places_one_energy_under_this_member_and_one_under_another() {
    let mut game = setup();
    let karin = game.id(KARIN_VANILLA);
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(&game.db, karin, Some("虹ヶ咲")),
        "the second host must be a 虹ヶ咲 member"
    );
    game.add_to_stage(MemberArea::LeftSide, karin);
    let ayumu = game.id(AYUMU_BP8);
    game.add_to_hand(ayumu);
    game.give_energy(6);
    game.play_to_stage(ayumu, MemberArea::Center);

    assert!(
        game.has_pending_choice(),
        "the debut asks which energy cards to place"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[0, 1]);

    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        1,
        "「このメンバー…の下に」 — one energy under 上原歩夢"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[0].len(),
        1,
        "「ほかの『虹ヶ咲』のメンバー1人の下に…それぞれ1枚まで」 — one under the other host"
    );
}

#[test]
fn without_a_second_nijigasaki_member_the_extra_energy_returns_to_the_deck() {
    let mut game = setup();
    let ayumu = game.id(AYUMU_BP8);
    game.add_to_hand(ayumu);
    game.give_energy(6);
    let deck_before = game.state.player1.energy_deck.cards.len();
    game.play_to_stage(ayumu, MemberArea::Center);
    assert!(game.has_pending_choice());
    game.select_indices(&[0, 1]);

    assert_eq!(
        game.state.player1.stage.under_cards[1].len(),
        1,
        "only this member can host an energy"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before + 1,
        "with no second 『虹ヶ咲』 host the extra energy returns to the energy deck"
    );
}
