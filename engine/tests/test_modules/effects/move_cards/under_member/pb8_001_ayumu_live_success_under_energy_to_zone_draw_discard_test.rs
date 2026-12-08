//! PL!N-bp8-001-P 上原歩夢 — ライブ成功時 moves ONE energy card from under a
//! stage member to the energy zone in WAIT state; only when that move happened
//! (「そうしたとき」) does the player draw 1 and then put 1 card from hand into
//! the waitroom.
//!
//! {{live_success.png|ライブ成功時}}自分のステージにいるメンバー1人の下にあるエネルギーカード1枚を、
//! 自分のエネルギー置き場にウェイト状態で置いてもよい。そうしたとき、カードを1枚引き、
//! 手札を1枚控え室に置く。
//!
//! Driven through the real live phase (`LiveCardSetFirstAttacker` →
//! `LiveVictoryDetermination`) with Ayumu (blade=2, heart02×1) staged next to an
//! ability-free heart06 helper so the ability-free live's need_heart is met.
//! Ayumu's own LiveStart ability (idx 117, optional energy-zone→under) must
//! auto-decline on the empty energy zone, so the zone stays empty until after
//! `LiveCardSetSecondAttacker`.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const AYUMU: &str = "PL!N-bp8-001-P";
/// Ability-free member (heart06×2) — supplies the live's heart06 need.
const HELPER: &str = "PL!-pb1-020-N";
/// Ability-free live: need_heart heart02×1 + heart06×1 + heart0×1 (total ≥1);
/// Ayumu + helper cover it exactly.
const LIVE: &str = "PL!SP-sd1-023-SRL";
const ENERGY: &str = "LL-E-001-SD";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage Ayumu + helper, perform the live setup, and arrive in
/// `LiveVictoryDetermination` ready for `perform_live_success`. Caller seeds
/// under-cards / deck / hand BEFORE calling `perform_live_success` — the
/// LiveSuccess ability resolves synchronously inside that pass.
/// Caller seeds under-cards / deck / hand for the scenario under test.
fn run_live_until_success_window(game: &mut TestGame, yell_cards: [i16; 3]) {
    let ayumu = game.id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    let helper = game.id(HELPER);
    let live = game.id(LIVE);
    let filler = game.id(FILLER);
    fill_decks(game, filler);
    game.state.player1.stage.stage = [ayumu, helper, -1];
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Pass LiveCardSetFirstAttacker (Rule 8.2.2 draw fires here), then clear
    // hand so the board is exactly what each test wants. Ayumu's LiveStart
    // auto-declined: the energy zone was empty through the whole set phase.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    game.state.player1.hand.cards.clear();

    // Deck top at pass() time: yell1..yell3 (consumed by the blade=2+1 yell),
    // then DRAWN on top of the remainder for the そうしたとき draw.
    for &cid in yell_cards.iter().rev() {
        put_on_deck_top(game, 0, cid);
    }

    game.advance_to_phase(Phase::LiveVictoryDetermination);
}

/// Execute the LiveVictoryDetermination pass that dispatches Ayumu's
/// LiveSuccess and pins the real performance facts.
fn perform_live_success(game: &mut TestGame) {
    game.pass();
    assert!(
        !game.state.performance_snapshots.is_empty(),
        "real performance must record a snapshot"
    );
    assert_eq!(
        game.state.performance_snapshots[0].yell_cards.len(),
        3,
        "Ayumu (blade=2) + helper (blade=1) must yell exactly 3 cards"
    );
}

/// Answer the under-member move prompts: pick the prompted stage member (or
/// skip with an empty answer when `accept` is false), then answer any follow-up
/// prompts with index 0.
fn answer_move_prompts(game: &mut TestGame, accept: bool) {
    if accept {
        game.select_indices(&[0]);
    } else {
        game.select_indices(&[]);
    }
}

#[test]
fn pb8_001_accept_moves_energy_to_zone_then_draws_and_discards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let energy = game.id(ENERGY);
    let drawn = game.id(FILLER);
    let yell_a = game.id(FILLER);
    let yell_b = game.id(FILLER);
    let yell_c = game.id(FILLER);
    let discard_me = game.id(FILLER);

    run_live_until_success_window(&mut game, [yell_a, yell_b, yell_c]);
    game.state.player1.main_deck.cards.insert(3, drawn);
    game.state.player1.hand.cards.push(discard_me);
    game.state.player1.stage.place_under_card(MemberArea::LeftSide, energy);

    perform_live_success(&mut game);
    let zone_len_before = game.state.player1.energy_zone.cards.len();
    let deck_len_before = game.state.player1.main_deck.cards.len();
    let wr_len_before = game.state.player1.waitroom.cards.len();
    answer_move_prompts(&mut game, true);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    // The energy card moved INTO the energy zone, in WAIT state.
    assert!(
        game.state.player1.energy_zone.cards.contains(&energy),
        "the under-energy must join the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "the moved energy lands in the wait state — active count is unchanged"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_len_before + 1,
        "exactly one card joined the energy zone"
    );
    assert!(
        game.state.player1.stage.under_cards[0].is_empty(),
        "the member's under-cards are drained"
    );

    // そうしたとき: draw 1, then hand→waitroom 1 — exactly once each. The
    // draw takes whatever the yell left on top, and the hand prompt lets the
    // player choose the discard, so pin the counts, not card identities.
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    let wr: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(
        hand.len(),
        1,
        "draw 1 then discard 1 leaves the hand at its previous size"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before - 1,
        "the そうしたとき draw removed exactly one card from the deck"
    );
    assert_eq!(
        wr.len(),
        wr_len_before + 1,
        "the そうしたとき discard put exactly one card in the waitroom"
    );
    assert!(
        wr.contains(&discard_me),
        "the discard answered index 0 of [discard_me, drawn]: discard_me goes to the waitroom"
    );
}

#[test]
fn pb8_001_skip_moves_nothing_and_draw_discard_is_gated() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let energy = game.id(ENERGY);
    let drawn = game.id(FILLER);
    let yell_a = game.id(FILLER);
    let yell_b = game.id(FILLER);
    let yell_c = game.id(FILLER);
    let discard_me = game.id(FILLER);

    run_live_until_success_window(&mut game, [yell_a, yell_b, yell_c]);
    game.state.player1.main_deck.cards.insert(3, drawn);
    game.state.player1.hand.cards.push(discard_me);
    game.state.player1.stage.place_under_card(MemberArea::LeftSide, energy);

    perform_live_success(&mut game);
    let deck_len_before = game.state.player1.main_deck.cards.len();

    // Skip the optional move (empty answer). そうしたとき gates the draw AND
    // the discard: neither may run.
    answer_move_prompts(&mut game, false);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    assert!(
        game.state.player1.stage.under_cards[0].contains(&energy),
        "the declined energy card stays under its member"
    );
    assert!(
        !game.state.player1.energy_zone.cards.contains(&energy),
        "the declined energy card must not reach the energy zone"
    );
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert_eq!(
        hand,
        vec![discard_me],
        "skipping the move must not draw (そうしたとき gate)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&discard_me),
        "skipping the move must not discard either"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before,
        "no draw happened, so the deck length is unchanged"
    );
}

#[test]
fn pb8_001_no_under_energy_auto_skips_without_prompt() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let drawn = game.id(FILLER);
    let yell_a = game.id(FILLER);
    let yell_b = game.id(FILLER);
    let yell_c = game.id(FILLER);
    let discard_me = game.id(FILLER);

    run_live_until_success_window(&mut game, [yell_a, yell_b, yell_c]);
    game.state.player1.main_deck.cards.insert(3, drawn);
    game.state.player1.hand.cards.push(discard_me);

    perform_live_success(&mut game);
    let deck_len_before = game.state.player1.main_deck.cards.len();

    // No energy under any member → zero candidates → the move auto-skips
    // without any prompt, and そうしたとき gates draw + discard.
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);

    assert!(
        !game.has_pending_choice(),
        "no move prompt with zero eligible under-cards"
    );
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert_eq!(hand, vec![discard_me], "no draw without the move");
    assert!(
        !game.state.player1.waitroom.cards.contains(&discard_me),
        "no discard without the move"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before,
        "deck length unchanged"
    );
}

/// 「エネルギーカード1枚」 — the clause moves exactly ONE energy card even when
/// the member holds two under it.
#[test]
fn pb8_001_count_is_one_even_with_two_energies_under() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let energy_a = game.id(ENERGY);
    let energy_b = game.id(ENERGY);
    let drawn = game.id(FILLER);
    let yell_a = game.id(FILLER);
    let yell_b = game.id(FILLER);
    let yell_c = game.id(FILLER);
    let discard_me = game.id(FILLER);

    run_live_until_success_window(&mut game, [yell_a, yell_b, yell_c]);
    game.state.player1.main_deck.cards.insert(3, drawn);
    game.state.player1.hand.cards.push(discard_me);
    game.state.player1.stage.place_under_card(MemberArea::LeftSide, energy_a);
    game.state.player1.stage.place_under_card(MemberArea::LeftSide, energy_b);

    perform_live_success(&mut game);
    let zone_len_before = game.state.player1.energy_zone.cards.len();
    answer_move_prompts(&mut game, true);
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[0]);

    let zone_now = game.state.player1.energy_zone.cards.len();
    assert_eq!(
        zone_now,
        zone_len_before + 1,
        "count=1: exactly ONE under-energy joins the zone, not both"
    );
    let under: Vec<i16> = game
        .state
        .player1
        .stage
        .under_cards[0]
        .iter()
        .copied()
        .collect();
    assert_eq!(
        under.len(),
        1,
        "the second energy card stays under its member (count=1)"
    );
}
