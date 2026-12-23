//! Tail of `ver109_bp08_wave11_test.rs` (T6 split): section 6 Sunny Day Song
//! blades-on-selected + section 8 fixture pin groups (Karaka/Karin/Emma/Mia/
//! Kotori/Rina021). Assertions unchanged; consts + `setup()` duplicated from
//! that file (`ENERGY_CARD` omitted — unused in this chunk).
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const NIJI_A: &str = "PL!N-bp1-018-N";
const NIJI_B: &str = "PL!N-bp1-020-N";
const MUSE_A: &str = "PL!-PR-001-PR"; // 高坂 穂乃果, Printemps
const MUSE_B: &str = "PL!-PR-009-PR"; // 矢澤 にこ, BiBi — a different printed name
const BLADELESS: &str = "PL!S-PR-046-PR"; // 渡辺 曜 — the only blade-0 member print
const NIJI_LIVE_2: &str = "PL!N-bp3-027-L"; // La Bella Patria, score 2, 虹ヶ咲

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 6. PL!-bp8-024-L SUNNY DAY SONG — blades on the SELECTED member
// ---------------------------------------------------------------------------

fn sunny_blades(opponent: &[(&str, bool)]) -> (i16, i16) {
    let mut game = setup();
    let live = game.id("PL!-bp8-024-L");
    let chosen = game.id(MUSE_A);
    let other = game.id(MUSE_B);
    game.add_to_stage(MemberArea::Center, chosen);
    game.add_to_stage(MemberArea::LeftSide, other);
    for (no, _) in opponent {
        let id = game.id(no);
        let slot = game
            .state
            .player2
            .stage
            .stage
            .iter()
            .position(|&x| x == -1)
            .expect("free opponent slot");
        game.state.player2.stage.stage[slot] = id;
    }
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "stage" => {
                let hand = &game.state.player1.stage.stage;
                let idx = hand.iter().position(|&id| id == chosen).expect("μ's member on stage");
                game.select_indices(&[idx]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in SUNNY DAY SONG: {other:?}"),
        }
    }
    (
        game.state.mods.get_blade_modifier(chosen),
        game.state.mods.get_blade_modifier(other),
    )
}

#[test]
fn sunny_day_song_bp8_024_grants_blades_to_the_selected_member_only() {
    let (selected, unselected) = sunny_blades(&[(MUSE_A, false), (MUSE_B, false)]);
    assert_eq!(
        selected, 1,
        "one opponent member whose name differs from the selected one → one blade"
    );
    assert_eq!(unselected, 0, "the other μ's member gains nothing");
}

// ---------------------------------------------------------------------------
// 8. The remaining fixture-only pin groups (no parser/engine change needed)
// ---------------------------------------------------------------------------

const BLADE_HEART_MEMBER: &str = "PL!-PR-003-PR"; // 南 ことり, b_heart03
const COST_TWO_MEMBER: &str = "PL!-PR-014-PR"; // 園田海未, printed cost 2
const COST_13_NO_BLADE_HEART: &str = "PL!N-PR-005-PR"; // 桜坂しずく, cost 13

#[test]
fn karaka_bp8_004_start_recovers_only_a_blade_heart_member() {
    let mut game = setup();
    let kar = game.id("PL!N-bp8-004-P");
    let target = game.id(BLADE_HEART_MEMBER);
    let other = game.id(NIJI_A);
    game.add_to_hand(kar);
    game.add_to_discard(target);
    game.add_to_discard(other);
    game.give_energy(10);
    assert!(
        game.try_activate_ability(kar).is_ok(),
        "the 起動 must be available from the hand"
    );
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                let idx = game
                    .state
                    .player1
                    .waitroom
                    .cards
                    .iter()
                    .position(|&id| id == target)
                    .expect("only the blade-heart member is offered");
                game.select_indices(&[idx]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 朝香果林 起動: {other:?}"),
        }
    }
    assert!(
        game.state.player1.hand.cards.contains(&target),
        "the blade-heart member reached the hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "the bladeless member stayed in the waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&kar),
        "the activating card was discarded as the printed cost"
    );
}

#[test]
fn karaka_bp8_004_live_start_bottomdecks_the_revealed_card_and_gains_a_heart() {
    let mut game = setup();
    let kar = game.id("PL!N-bp8-004-P");
    let reveal = game.id(NIJI_A);
    game.add_to_stage(MemberArea::Center, kar);
    game.add_to_hand(reveal);
    fire_live_start(&mut game, kar);
    let mut saw_gate = false;
    let mut saw_palette = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectHeartColor { options, .. } => {
                assert_eq!(
                    options,
                    ["heart01", "heart02", "heart03", "heart04", "heart05", "heart06"],
                    "「好きなハートの色を1つ指定する」 offers the six colours"
                );
                saw_palette = true;
                game.select_option(0);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 朝香果林 live start: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional reveal must be offered");
    assert!(saw_palette, "the heart-colour choice must be offered");
    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(reveal),
        "「これにより公開したカードをデッキの一番上に置く」"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(kar, HeartColor::Heart01),
        1,
        "one chosen heart until live end"
    );
}

#[test]
fn karin_bp8_006_debut_takes_one_nijigasaki_card_from_the_five_looked_at() {
    let mut game = setup();
    let karin = game.id("PL!N-bp8-006-P");
    let take = game.id(NIJI_A);
    game.add_to_hand(karin);
    game.add_to_hand(game.new_id(FILLER));
    game.give_energy(20);
    // Shield the first draw, then put the target at deck[1] so it survives the
    // single phase draw if the fixture is ever driven through a phase.
    game.state.player1.main_deck.cards.insert(0, game.new_id(FILLER));
    game.state.player1.main_deck.cards.insert(1, take);
    game.play_to_stage(karin, MemberArea::Center);
    let mut saw_gate = false;
    let mut saw_look = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone, allow_skip, ..
            } if zone == "hand" => {
                assert!(allow_skip, "「置いてもよい」 is skippable");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "looked_at" => {
                saw_look = true;
                assert!(
                    game.state.looked_at_cards.contains(&take),
                    "the 虹ヶ咲 member is among the five"
                );
                // The prompt is already filtered to the single matching card,
                // so its option index is 0 — not the card's absolute position
                // inside `looked_at_cards`.
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 近江彼方 debut: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional hand cost must be offered");
    assert!(saw_look, "the five-card look must be offered");
    assert!(
        game.state.player1.hand.cards.contains(&take),
        "the 虹ヶ咲 member was taken into the hand"
    );
}

/// Declining the optional hand discard must skip the five-card look entirely:
/// the seeded 虹ヶ咲 member stays in the deck and never reaches hand.
#[test]
fn karin_bp8_006_declined_cost_takes_nothing() {
    let mut game = setup();
    let karin = game.id("PL!N-bp8-006-P");
    let take = game.id(NIJI_A);
    game.add_to_hand(karin);
    game.add_to_hand(game.new_id(FILLER));
    game.give_energy(20);
    game.state.player1.main_deck.cards.insert(0, game.new_id(FILLER));
    game.state.player1.main_deck.cards.insert(1, take);
    game.play_to_stage(karin, MemberArea::Center);

    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "「置いてもよい」 is skippable");
                game.select_indices(&[]); // decline
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the declined 彼方 debut: {other:?}"),
        }
    }

    assert!(
        !game.state.player1.hand.cards.contains(&take),
        "declining the cost skips the look: no 虹ヶ咲 member is taken"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&take),
        "and the seeded card stays in the deck"
    );
}

#[test]
fn emma_bp8_008_start_reveals_self_and_waits_a_cost_two_opponent() {
    let mut game = setup();
    let emma = game.id("PL!N-bp8-008-P");
    let niji = game.id(NIJI_A);
    let victim = game.id(COST_TWO_MEMBER);
    game.add_to_stage(MemberArea::Center, niji);
    game.state.player2.stage.stage[1] = victim;
    game.add_to_hand(emma);
    game.give_energy(20);
    assert!(
        game.try_activate_ability(emma).is_ok(),
        "「このカードが手札にある場合のみ起動できる」"
    );
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in エマ・ヴェルデ 起動: {other:?}"),
        }
    }
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(emma),
        "「このカードをデッキの一番下に置く」"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "the cost≤2 opponent member was waited"
    );
}

/// The ウェイト clause is bounded by 「コスト2以下」: a cost-11 opponent
/// member must remain active even though a cheaper colleague is waited.
#[test]
fn emma_bp8_008_does_not_wait_a_cost_eleven_opponent_member() {
    let mut game = setup();
    let emma = game.id("PL!N-bp8-008-P");
    let niji = game.id(NIJI_A);
    let cheap = game.id(COST_TWO_MEMBER);
    let pricey = game.id("PL!S-bp5-002-R\u{ff0b}"); // cost 11 > 2
    game.assert_card_identity(pricey, "PL!S-bp5-002-R\u{ff0b}");
    game.add_to_stage(MemberArea::Center, niji);
    game.state.player2.stage.stage[1] = cheap;
    game.state.player2.stage.stage[0] = pricey;
    game.add_to_hand(emma);
    game.give_energy(20);
    assert!(game.try_activate_ability(emma).is_ok(), "the 起動 must be available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the cost-bounded エマ gate: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(pricey),
        None,
        "cost 11 exceeds the printed 2-or-less bound → stays active"
    );
}

#[test]
fn mia_bp8_011_live_success_may_mill_five_from_the_deck_top() {
    fn run(pay: bool) -> (TestGame, Vec<i16>) {
        let mut game = setup();
        let mia = game.id("PL!N-bp8-011-P");
        game.add_to_stage(MemberArea::Center, mia);
        // Mark the exact five printed cards. Mia's separate 自動 ability
        // watches `DeckRefreshed` and must NOT fire here because no refresh
        // occurs during this 5-card mill.
        let top_five: Vec<i16> = [MUSE_A, MUSE_B, NIJI_A, NIJI_B, BLADELESS]
            .into_iter()
            .map(|card_no| game.id(card_no))
            .collect();
        for (offset, &card_id) in top_five.iter().enumerate() {
            game.state.player1.main_deck.cards.insert(offset, card_id);
        }
        fire_trigger(&mut game, mia, AbilityTrigger::LiveSuccess, "ライブ成功時");
        let mut saw_gate = false;
        loop {
            if !game.has_pending_choice() {
                break;
            }
            let choice = game.get_pending_choice().clone();
            match choice {
                Choice::SelectTarget {
                    target,
                    allow_skip,
                    ..
                } if target == "pay_optional_cost:skip_optional_cost" => {
                    assert!(allow_skip, "「置いてもよい」 must be skippable");
                    saw_gate = true;
                    game.select_choice_option(if pay { 1 } else { 0 });
                }
                Choice::SelectCard { zone, .. } if zone == "hand" => {
                    // Five-card mill resolution: a card selection, not a decline.
                    game.assert_pending_choice_type("SelectCard", "mill five discard");
                    game.select_indices(&[0]);
                }
                Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
                other => panic!("unexpected prompt in ミア・テイラー live success: {other:?}"),
            }
        }
        assert!(saw_gate, "the five-card mill must be optional and ASK");
        (game, top_five)
    }
    let (paid, paid_top_five) = run(true);
    let (skipped, skipped_top_five) = run(false);

    let paid_waitroom = &paid.state.player1.waitroom.cards;
    for (offset, &card_id) in paid_top_five.iter().enumerate() {
        assert!(
            paid_waitroom.contains(&card_id),
            "accepted mill: deck top card #{} reached the waiting room",
            offset + 1
        );
    }
    assert!(
        skipped
            .state
            .player1
            .main_deck
            .cards
            .starts_with(&skipped_top_five),
        "declining leaves all five marked cards on top of the deck"
    );
}

#[test]
fn mia_bp8_011_refresh_draws_two_and_discards_one() {
    let mut game = setup();
    let mia = game.id("PL!N-bp8-011-P");
    game.add_to_stage(MemberArea::Center, mia);
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(game.new_id(FILLER));
    // A real refresh: empty the deck, then let `refresh()` recycle the 控え室.
    game.state.player1.main_deck.cards.clear();
    for _ in 0..6 {
        let id = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(id);
    }
    game.state.player1.refresh(&game.db);
    assert!(
        game.state.player1.deck_refreshed_this_turn,
        "setup: the deck must actually have refreshed"
    );
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_abilities_for_player(&pid);
    game.state.process_pending_auto_abilities(&pid);

    let mut saw_discard = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
                saw_discard = true;
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in ミア・テイラー refresh: {other:?}"),
        }
    }
    assert!(saw_discard, "「手札を1枚控え室に置く」 must ask");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "one card before + two drawn − one discarded = two in hand"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "exactly one card was discarded"
    );
}

#[test]
fn kotori_bp8_018_live_start_reveals_a_cost_11_bladeless_member_and_waits() {
    let mut game = setup();
    let hanayo = game.id("PL!N-bp8-018-N");
    let cost = game.id(COST_13_NO_BLADE_HEART);
    let victim = game.id("PL!-PR-001-PR"); // 高坂 穂乃果, cost 4 ≤ 11
    game.add_to_stage(MemberArea::Center, hanayo);
    game.add_to_hand(cost);
    game.state.player2.stage.stage[1] = victim;
    fire_live_start(&mut game, hanayo);
    let mut saw_gate = false;
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard {
                zone,
                allow_skip,
                cost_limit,
                ..
            } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                assert_eq!(cost_limit, Some(11), "「コスト11以上」 is the printed bound");
                saw_gate = true;
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "stage" => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 近江彼方 live start: {other:?}"),
        }
    }
    assert!(saw_gate, "the optional reveal must be offered");
    assert_eq!(
        game.state.player1.main_deck.cards.last().copied(),
        Some(cost),
        "「これにより公開したカードをデッキの一番下に置く」"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        Some("wait"),
        "a cost≤11 opponent member was waited"
    );
}

/// Negative for the optional reveal: with no cost≥11 bladeless 虹ヶ咲 member
/// in hand, declining the gate must leave the opponent active and the deck alone.
#[test]
fn kotori_bp8_018_declining_the_reveal_waits_nobody() {
    let mut game = setup();
    let hanayo = game.id("PL!N-bp8-018-N");
    let victim = game.id("PL!-PR-001-PR"); // cost 4 ≤ 11, so only the gate can stop it
    game.add_to_stage(MemberArea::Center, hanayo);
    game.add_to_hand(game.id(FILLER)); // cost 4 — below the printed 11
    game.state.player2.stage.stage[1] = victim;
    let deck0 = game.state.player1.main_deck.cards.len();
    fire_live_start(&mut game, hanayo);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, allow_skip, .. } if zone == "hand" => {
                assert!(allow_skip, "「公開してもよい」 is skippable");
                game.select_indices(&[]); // decline
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the declined 彼方 gate: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(victim),
        None,
        "no reveal → no cost≤11 opponent member is waited"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0,
        "and nothing was placed at the deck bottom"
    );
}

#[test]
fn rina_bp8_021_start_recovers_a_nijigasaki_live_and_cuts_the_next_set_limit() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-021-N");
    let live = game.id(NIJI_LIVE_2);
    let h1 = game.new_id(FILLER);
    let h2 = game.new_id(FILLER);
    game.add_to_stage(MemberArea::Center, rina);
    game.add_to_hand(h1);
    game.add_to_hand(h2);
    game.add_to_discard(live);
    game.give_energy(20);
    assert!(game.try_activate_ability(rina).is_ok(), "the 起動 must be available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 天王寺璃奈 起動: {other:?}"),
        }
    }
    assert!(
        game.state.player1.live_card_zone.cards.contains(&live),
        "the 虹ヶ咲 live reached the live-card zone"
    );
    assert_eq!(
        game.state.player1.live_card_set_limit_reduction,
        1,
        "「次のライブカードセットフェイズで…上限が1枚減る」"
    );
}

/// Negative for 「ライブカード置き場にカードがない場合」: when a live card is
/// already present, the 起動 must not recover another one from the discard.
#[test]
fn rina_bp8_021_does_not_recover_when_a_live_is_already_present() {
    let mut game = setup();
    let rina = game.id("PL!N-bp8-021-N");
    let live = game.id(NIJI_LIVE_2);
    game.add_to_stage(MemberArea::Center, rina);
    game.add_to_hand(game.new_id(FILLER));
    game.add_to_hand(game.new_id(FILLER));
    game.add_to_discard(live);
    game.state.player1.live_card_zone.cards.push(game.id("PL!-sd1-020-SD"));
    game.give_energy(20);
    assert!(game.try_activate_ability(rina).is_ok(), "the 起動 is still available");
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { zone, .. } if zone == "hand" => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in the gated 璃奈 起動: {other:?}"),
        }
    }
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&live),
        "the live-card zone was occupied, so the discard live is NOT recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "and it stays in the discard"
    );
}
