//! LL-bp5-001-L 「Live with a smile!」 ライブ成功時 (idx 671).
//!
//! 「{{live_success.png|ライブ成功時}}エールにより公開された自分のカードの中にライブカードが
//! 2枚以上あるか、自分のステージにいるメンバーが持つハートの中にheart01〜heart06のうち
//! 合計5種類以上あるか、このターンに自分のステージにいるメンバーがエリアを移動している場合、
//! このカードのスコアを＋１する。」
//!
//! OR of three branches; driven through the REAL live phase
//! (`LiveCardSetFirstAttacker` → `LiveVictoryDetermination`) with the LIVE CARD
//! ITSELF performing — its own LiveSuccess fires from the live-card scan.
//! Branches A (≥2 lives revealed) and B (5 distinct heart types on stage) are
//! isolated against each other by the deck-top seeding and the staged members.
//!
//! Not covered here: branch C (エリアを移動 this turn). It routes through the
//! state.rs temporal evaluator, whose no-position shape falls back to
//! `position_change_occurred_this_turn` (whole-stage, group-filtered) — the
//! correct scoping for 「ステージにいるメンバーが…移動している場合」. But area
//! moves are effect-gated (no player-facing rule action), so driving branch C
//! needs another card's real position-change ability mid-walk; left for a
//! dedicated audit rather than a synthetic flag write.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "LL-bp5-001-L";
/// 渡辺 曜 (heart02+04+05, blade 1, ability-free) — need_heart heart02 + 3 total.
const YOU: &str = "PL!S-bp3-014-N";
/// 高海千歌 (heart02×3, blade 1, ability-free) — shares 曜's types (keeps B false).
const CHIKA: &str = "PL!S-pb1-010-N";
/// 西木野真姫 (heart03+06, blade 1, ability-free) — adds the 4th/5th types (B on).
const Maki: &str = "PL!-bp3-015-N";
const NIJI_LIVE_A: &str = "PL!N-bp1-025-L"; // 虹色Passions！
const NIJI_LIVE_B: &str = "PL!N-bp1-026-L"; // Poppin' Up!
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage the given members, perform the live, and arrive in
/// `LiveVictoryDetermination` with the yell about to fire. Caller seeds the
/// deck top BEFORE calling — the yell reveals the top `blades` cards.
fn run_live(game: &mut TestGame, members: [i16; 2], reveal_top: [i16; 2]) {
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    let deck_filler = game.id(FILLER);
    fill_decks(game, deck_filler);
    game.state.player1.stage.stage = [members[0], members[1], -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker (Rule 8.2.2 draw), then clear hand.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    for &cid in reveal_top.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }

    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.pass();
    assert!(
        !game.state.performance_snapshots.is_empty(),
        "real performance must record a snapshot"
    );
    assert_eq!(
        game.state.performance_snapshots[0].yell_cards.len(),
        2,
        "two blade-1 members must yell exactly 2 cards"
    );
}

#[test]
fn smile_branch_a_two_revealed_lives_score_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.id(YOU);
    let chika = game.id(CHIKA);
    let live_a = game.id(NIJI_LIVE_A);
    let live_b = game.id(NIJI_LIVE_B);
    let smile = game.id(LIVE);

    // 曜+千歌 cover only heart02/04/05 (3 types < 5 → branch B false).
    run_live(&mut game, [you, chika], [live_a, live_b]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    // The +1 lands in the victory-determination total (base score 1 → 2), NOT
    // in the persistent modifier table: the resolution applies ライブ成功時
    // score bonuses via the pre-game extras, then deliberately reverts the
    // mods entry so the next live's computation starts clean.
    assert_eq!(
        game.state.performance_snapshots[0].total_score, 2,
        "branch A: both revealed cards are live cards (2 ≥ 2) → score +1"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(smile),
        0,
        "the +1 is counted for THIS determination, then reverted from the mods"
    );
}

#[test]
fn smile_branch_b_five_heart_types_score_plus_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.id(YOU);
    let maki = game.id(Maki);
    let filler_a = game.id(FILLER);
    let filler_b = game.id(FILLER);
    let smile = game.id(LIVE);

    // 曜+真姫 cover heart02/03/04/05/06 (5 types → branch B true); the deck
    // top holds two MEMBER cards so branch A stays false.
    run_live(&mut game, [you, maki], [filler_a, filler_b]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    assert_eq!(
        game.state.performance_snapshots[0].total_score, 2,
        "branch B: 5 distinct heart types on stage → score +1 even with 0 lives revealed"
    );
}

#[test]
fn smile_no_branch_matches_score_unchanged() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.id(YOU);
    let chika = game.id(CHIKA);
    let niji_live = game.id(NIJI_LIVE_A);
    let filler = game.id(FILLER);
    let smile = game.id(LIVE);

    // 3 heart types (< 5) and only ONE live revealed (< 2): no branch holds.
    run_live(&mut game, [you, chika], [niji_live, filler]);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    assert_eq!(
        game.state.performance_snapshots[0].total_score, 1,
        "no branch: one live revealed, three heart types, no area move → base score only"
    );
}
