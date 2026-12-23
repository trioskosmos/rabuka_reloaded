//! 平安名すみれ `PL!SP-bp7-004-P/R` ab#0 (ライブ開始時, idx 654).
//!
//! {{live_start.png|ライブ開始時}}自分の控え室から『Liella!』のメンバーカード3枚を
//! 好きな順番でデッキの一番下に置いてもよい。これによりデッキの下に置いたカードの中に
//! ブレードハートを持たないメンバーカードが1枚以上ある場合、ライブ終了時まで、
//! {{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}を得る。
//!
//! Pins three things the parser/engine could each get wrong:
//!  * the waitroom filter is 『Liella!』 MEMBER cards (a Liella! live and a
//!    non-Liella! member are not selectable);
//!  * 「好きな順番でデッキの一番下」 raises one order prompt per card except
//!    the last, the first answer naming the group's top card, and the group
//!    lands at the BOTTOM (not on top);
//!  * the follow-up blade gain is gated on the moved cards: at least one placed
//!    card without a blade heart → exactly 2 blades; all with blade hearts →
//!    nothing; declined → nothing moved and nothing gained.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const SUMIRE: &str = "PL!SP-bp7-004-P"; // cost 13
const FILLER: &str = "PL!-sd1-010-SD";
/// Liella! members WITHOUT a blade heart.
const NO_BH_A: &str = "PL!SP-sd1-004-SD";
/// Liella! members WITH a blade heart.
const BH_A: &str = "PL!SP-sd1-001-SD";
const BH_B: &str = "PL!SP-sd1-015-SD";
const BH_C: &str = "PL!SP-sd1-013-SD";
/// A Liella! LIVE: right group, wrong card type.
const LIVE: &str = "PL!S-bp2-019-L";

/// Fire the live-start ability of the staged member.
fn fire(game: &mut TestGame, sumire: i16) {
    fire_live_start(game, sumire);
}

/// Answer the SelectCard (take 3) then the two order prompts.
/// `first_order` is the candidate index answered at the FIRST order prompt.
fn take_three(game: &mut TestGame, first_order: usize) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "three-card pick expected, got {:?}",
        game.pending_choice_summary()
    );
    game.try_select_indices(&[0, 1, 2]).unwrap();

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「好きな順番で」 order prompt #1"
    );
    game.select_option(first_order as i16);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「好きな順番で」 order prompt #2 (3 cards -> N-1 prompts)"
    );
    game.select_option(0);
    assert!(
        !game.has_pending_choice(),
        "ability finished, got {:?}",
        game.pending_choice_summary()
    );
}

#[test]
fn places_three_liella_members_at_deck_bottom_and_gains_two_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let sumire = game.id(SUMIRE);
    game.add_to_stage(MemberArea::Center, sumire);

    let m_no_bh = game.id(NO_BH_A);
    let m_bh_a = game.id(BH_A);
    let m_bh_b = game.id(BH_B);
    assert!(!game.db.get_card(m_no_bh).unwrap().has_blade_heart());
    assert!(game.db.get_card(m_bh_a).unwrap().has_blade_heart());
    assert!(game.db.get_card(m_bh_b).unwrap().has_blade_heart());
    let non_liella = game.id(FILLER);
    let liella_live = game.id(LIVE);
    for c in [m_no_bh, m_bh_a, m_bh_b, non_liella, liella_live] {
        game.add_to_discard(c);
    }
    game.state.current_phase = Phase::FirstAttackerPerformance;

    fire(&mut game, sumire);

    assert_eq!(
        game.pending_choice_option_count(),
        Some(3),
        "only the three Liella! MEMBER cards are candidates"
    );
    let deck_before = game.state.player1.main_deck.cards.len();
    take_three(&mut game, 1);

    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.len(), deck_before + 3, "three cards joined the deck");
    // handle_order_selection appends `ordered` for deck_bottom; the first
    // answer names the group's top card. Answering candidate 1 first, then 0,
    // fixes the group to [m_bh_a, m_no_bh, m_bh_b].
    assert_eq!(
        &deck[deck.len() - 3..],
        &[m_bh_a, m_no_bh, m_bh_b],
        "the chosen order is honoured, at the BOTTOM of the deck"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(sumire),
        2,
        "one placed card without a blade heart -> exactly 2 blades"
    );
}

#[test]
fn all_placed_cards_have_blade_hearts_so_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let sumire = game.id(SUMIRE);
    game.add_to_stage(MemberArea::Center, sumire);

    let a = game.id(BH_A);
    let b = game.id(BH_B);
    let c = game.id(BH_C);
    for m in [a, b, c] {
        assert!(game.db.get_card(m).unwrap().has_blade_heart());
        game.add_to_discard(m);
    }
    game.state.current_phase = Phase::FirstAttackerPerformance;

    fire(&mut game, sumire);
    take_three(&mut game, 0);

    assert_eq!(
        game.state.mods.get_blade_modifier(sumire),
        0,
        "every placed card has a blade heart -> the follow-up grants nothing"
    );
}

#[test]
fn declined_placement_moves_nothing_and_grants_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let sumire = game.id(SUMIRE);
    game.add_to_stage(MemberArea::Center, sumire);

    let m = game.id(NO_BH_A);
    game.add_to_discard(m);
    game.add_to_discard(game.id(BH_A));
    game.add_to_discard(game.id(BH_B));
    game.state.current_phase = Phase::FirstAttackerPerformance;

    fire(&mut game, sumire);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "optional placement offered"
    );
    game.select_indices(&[]); // decline

    assert!(!game.has_pending_choice(), "declined -> nothing follows");
    assert!(
        !game.state.player1.main_deck.cards.contains(&m),
        "declined: no card was placed on the deck"
    );
    assert_eq!(game.state.mods.get_blade_modifier(sumire), 0);
}
