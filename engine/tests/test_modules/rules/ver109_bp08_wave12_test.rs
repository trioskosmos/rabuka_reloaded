//! ver.1.09 / BP08 wave 12 — the final four print groups, pinned behaviourally.
//!
//! All four were mis-encoded, two of them (SOR / DRE) deliberately left OPEN
//! because the engine lacked the surface their printed text needs. Every test
//! here fires the real card ability and asserts the printed outcome; none reads
//! `abilities.json` or pins a partial/characterized result.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const NICO_LIVE: &str = "PL!-bp8-025-L";

/// 矢澤にこ — cost 4, 1 heart, 2 blades. The member the live card selects.
const NICO: &str = "PL!-PR-009-PR";
/// 園田海未 — cost 2, 1 heart, 1 blade. Loses blade and cost, ties hearts.
const WEAK: &str = "PL!-PR-014-PR";
/// 南ことり — cost 2, 0 hearts, 2 blades. Loses hearts and cost, ties blade.
const ZERO_HEART: &str = "PL!-bp3-012-N";
/// 朝香果林 — cost 4, 0 hearts, 2 blades. Loses hearts only; blade/cost tie.
const ZERO_HEART_SAME_COST: &str = "PL!N-PR-027-PR";
/// 高坂穂乃果 — cost 4, 2 hearts, 1 blade. Beats Nico on hearts only.
const HONOKA: &str = "PL!-PR-001-PR";
/// 近江彼方 — cost 9, 4 hearts, 3 blades. Beats Nico on every leg.
const STRONG: &str = "PL!N-bp1-018-N";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Fire にこぷり♡女子道 with `own` / `opp` other members on the two stages and
/// answer its 矢澤にこ selection. Returns the live card id for score assertions.
fn nico_live(own: &[&str], opp: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(NICO_LIVE);
    game.add_to_stage(MemberArea::Center, game.id(NICO));
    for (i, no) in own.iter().enumerate() {
        let area = if i == 0 {
            MemberArea::LeftSide
        } else {
            MemberArea::RightSide
        };
        game.add_to_stage(area, game.id(no));
    }
    for (i, no) in opp.iter().enumerate() {
        let area = if i == 0 {
            MemberArea::LeftSide
        } else {
            MemberArea::RightSide
        };
        game.state.player2.stage.set_area(area, game.id(no));
    }
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        let choice = game.get_pending_choice().clone();
        match choice {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in にこぷり♡女子道: {other:?}"),
        }
    }
    (game, live)
}

// ---------------------------------------------------------------------------
// 1. PL!-bp8-025-L にこぷり♡女子道 — three strict superlatives, both stages
// ---------------------------------------------------------------------------

#[test]
fn nico_bp8_025_grants_blade_and_cost_but_not_a_heart_tie() {
    let (game, live) = nico_live(&[WEAK], &[]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "hearts tie 1–1 (no point), blades 2 > 1 and cost 4 > 2 → two points; \
         the old encoding gained a blade resource and never scored"
    );
}

#[test]
fn nico_bp8_025_grants_the_heart_leg_against_a_zero_heart_member() {
    let (game, live) = nico_live(&[ZERO_HEART_SAME_COST], &[]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "hearts 1 > 0, but blade and cost both tie → only the heart leg scores"
    );
}

#[test]
fn nico_bp8_025_withholds_the_heart_leg_against_a_two_heart_member() {
    let (game, live) = nico_live(&[HONOKA], &[]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "hearts 1 < 2 so no heart point; blades 2 > 1 scores, cost ties"
    );
}

#[test]
fn nico_bp8_025_checks_the_opponent_stage_too() {
    let (game, live) = nico_live(&[WEAK], &[STRONG]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「自分と相手のステージ」 — one stronger opponent member closes all three legs"
    );
}

#[test]
fn nico_bp8_025_the_selected_print_decides_every_leg() {
    // Two 矢澤にこ prints. The prompt lists the weaker PR-017 first, so the
    // choice must be made explicitly: picking it wins nothing, picking PR-009
    // wins blade and cost. A tie on hearts never scores either way.
    let mut game = setup();
    let live = game.id(NICO_LIVE);
    game.add_to_stage(MemberArea::Center, game.id(NICO));
    game.add_to_stage(MemberArea::LeftSide, game.id("PL!-PR-017-PR"));
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "PR-017 (blade 0, cost 2) loses both legs to PR-009; the hearts tie scores nothing"
    );

    let mut game = setup();
    let live = game.id(NICO_LIVE);
    game.add_to_stage(MemberArea::Center, game.id(NICO));
    game.add_to_stage(MemberArea::LeftSide, game.id("PL!-PR-017-PR"));
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[1]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "PR-009 wins blade 2 > 0 and cost 4 > 2; hearts tie 1–1 and stay unscored"
    );
}

// ---------------------------------------------------------------------------
// 2. PL!N-bp8-019-N 優木せつ菜 — chosen colour absent from 3+ 虹ヶ咲 members
// ---------------------------------------------------------------------------

const SETSUNA: &str = "PL!N-bp8-019-N";
const KARAKA: &str = "PL!N-bp1-018-N"; // heart03/05/06
const EMMA: &str = "PL!N-bp1-020-N"; // heart04/05/06

/// Fire せつ菜's live start with `others` on her stage, then pick a heart
/// colour by option index (0=heart01 … 5=heart06).
fn setsuna_chosen(others: &[&str], option: i16) -> (TestGame, i16) {
    let mut game = setup();
    let setsuna = game.id(SETSUNA);
    game.add_to_stage(MemberArea::Center, setsuna);
    for (i, no) in others.iter().enumerate() {
        let area = if i == 0 {
            MemberArea::LeftSide
        } else {
            MemberArea::RightSide
        };
        game.add_to_stage(area, game.id(no));
    }
    fire_live_start(&mut game, setsuna);
    assert!(game.has_pending_choice(), "好きなハートの色を1つ指定する must be asked");
    game.select_option(option);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in 優木せつ菜: {other:?}"),
        }
    }
    (game, setsuna)
}

#[test]
fn setsuna_bp8_019_grants_the_chosen_colour_when_none_of_the_three_has_it() {
    // 彼方 + エマ cover heart03/04/05/06. heart01 is absent, so the printed
    // condition holds and the chosen colour must be granted for live_end.
    let (game, setsuna) = setsuna_chosen(&[KARAKA, EMMA], 0);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart01),
        1,
        "「その色のハートがない場合、ライブ終了時まで、そのハートを1つ得る」"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        0,
        "only the specified colour is gained"
    );
}

#[test]
fn setsuna_bp8_019_grants_nothing_when_the_chosen_colour_is_present() {
    // Option 2 is heart03, which 近江彼方 already has.
    let (game, setsuna) = setsuna_chosen(&[KARAKA, EMMA], 2);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart03),
        0,
        "「それらのメンバーが持つハートの中にその色のハートがない場合」 is false"
    );
}

#[test]
fn setsuna_bp8_019_needs_three_members_of_the_named_group() {
    // Only two 虹ヶ咲 members: the printed 3-or-more gate is closed even
    // though nobody holds heart01.
    let (game, setsuna) = setsuna_chosen(&[KARAKA], 0);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart01),
        0,
        "2 members is below the printed 3人以上"
    );
}

#[test]
fn setsuna_bp8_019_ignores_members_outside_the_named_group() {
    // Two μ's members with no heart01 do not make up the 虹ヶ咲 count.
    let (game, setsuna) = setsuna_chosen(&[WEAK, HONOKA], 0);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart01),
        0,
        "「『虹ヶ咲』のメンバーが3人以上」 — outsiders do not count"
    );
}

// ---------------------------------------------------------------------------
// 3. PL!N-bp8-026-L Solitude Rain — selective recolour + changed-heart gate
// ---------------------------------------------------------------------------

const SOR_LIVE: &str = "PL!N-bp8-026-L";
/// 桜坂しずく — heart02 ×3 and heart05 ×3: exactly six hearts to recolour.
const SHIZUKU_SIX: &str = "PL!N-bp8-015-N";
/// 桜坂しずく PR — heart02 ×2 and heart05 ×2: four, below the printed five.
const SHIZUKU_FOUR: &str = "PL!N-PR-005-PR";

fn sor_live(member_nos: &[&str], pick: usize) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(SOR_LIVE);
    let mut members = Vec::new();
    for (i, no) in member_nos.iter().enumerate() {
        let id = game.id(no);
        let area = match i {
            0 => MemberArea::Center,
            1 => MemberArea::LeftSide,
            _ => MemberArea::RightSide,
        };
        game.add_to_stage(area, id);
        members.push(id);
    }
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[pick]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Solitude Rain: {other:?}"),
        }
    }
    (game, live, members)
}

#[test]
fn solitude_rain_recolours_all_source_hearts_and_scores_at_six() {
    let (game, live, members) = sor_live(&[SHIZUKU_SIX], 0);
    let m = members[0];
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart02), -3);
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart05), -3);
    // heart02 ×3 + heart05 ×3 = six hearts moved onto heart06.
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart06), 6);
    assert_eq!(game.state.mods.last_recolour_changed_count, 6);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "6 hearts became heart06 → 「5つ以上…このカードのスコアを＋１する」"
    );
}

#[test]
fn solitude_rain_recolours_four_hearts_but_scores_nothing() {
    let (game, live, members) = sor_live(&[SHIZUKU_FOUR], 0);
    let m = members[0];
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart06), 4);
    assert_eq!(game.state.mods.last_recolour_changed_count, 4);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "「これにより5つ以上」 — 4 changed hearts do not open the bonus"
    );
}

#[test]
fn solitude_rain_threshold_uses_current_hearts_not_the_printed_base() {
    // Four printed source hearts + one temporarily granted heart05 = five.
    let mut game = setup();
    let live = game.id(SOR_LIVE);
    let m = game.id(SHIZUKU_FOUR);
    game.add_to_stage(MemberArea::Center, m);
    game.state.mods.add_heart_modifier(m, HeartColor::Heart05, 1);
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(game.state.mods.last_recolour_changed_count, 5);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "the gate counts the hearts the member actually HAS at resolution"
    );
}

/// Q333 — the recolour is a SNAPSHOT at resolution. Grant a heart of a source
/// colour AFTER the ability resolved: it keeps its own colour and does not
/// become heart06. The score gate has already been evaluated, so it stays 0.
#[test]
fn q333_hearts_gained_after_the_recolour_keep_their_own_colour() {
    let (mut game, live, members) = sor_live(&[SHIZUKU_FOUR], 0);
    let m = members[0];
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart06), 4);
    assert_eq!(game.state.mods.get_score_modifier(live), 0);

    game.state.mods.add_heart_modifier(m, HeartColor::Heart02, 1);
    game.state.mods.add_heart_modifier(m, HeartColor::Heart01, 2);

    assert_eq!(
        game.state.mods.get_heart_modifier(m, HeartColor::Heart02),
        -2 + 1,
        "two source heart02 were subtracted; the NEW heart02 stays heart02"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(m, HeartColor::Heart06),
        4,
        "only the four hearts present at resolution moved to heart06"
    );
    assert_eq!(game.state.mods.get_heart_modifier(m, HeartColor::Heart01), 2);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "later hearts cannot retroactively open the 5+ gate"
    );
}

#[test]
fn solitude_rain_leaves_unselected_members_and_other_colours_alone() {
    // The stage prompt lists the LeftSide slot first: option 0 is the
    // four-heart しずく print, option 1 the six-heart one.
    let (game, live, members) = sor_live(&[SHIZUKU_SIX, SHIZUKU_FOUR], 0);
    let selected = members[1];
    let other = members[0];
    assert_eq!(game.state.mods.last_recolour_target_card, selected);
    assert_eq!(game.state.mods.last_recolour_changed_count, 4);
    assert_eq!(game.state.mods.get_heart_modifier(other, HeartColor::Heart06), 0);
    assert_eq!(game.state.mods.get_heart_modifier(selected, HeartColor::Heart01), 0);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "only the SELECTED member's four hearts changed — below five"
    );
}

// ---------------------------------------------------------------------------
// 4. PL!N-bp8-028-L Dress Code — heart-colour intersection per-unit
// ---------------------------------------------------------------------------

const DRE_LIVE: &str = "PL!N-bp8-028-L";

/// Put `top` on the deck, stage `stage` members, fire the live and return the
/// live id so the required-heart reduction can be asserted.
fn dress_code(top: &str, stage: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(DRE_LIVE);
    // modify_required_hearts resolves its targets from the live-card zone;
    // a real live start always has the card there.
    game.state.player1.live_card_zone.cards.push(live);
    for (i, no) in stage.iter().enumerate() {
        let area = match i {
            0 => MemberArea::Center,
            1 => MemberArea::LeftSide,
            _ => MemberArea::RightSide,
        };
        game.add_to_stage(area, game.id(no));
    }
    game.state
        .player1
        .main_deck
        .cards
        .insert(0, game.id(top));
    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Dress Code: {other:?}"),
        }
    }
    (game, live)
}

#[test]
fn dress_code_reduces_one_heart0_per_included_colour() {
    // 近江彼方 has heart03/05/06. The stage covers all three via エマ (05/06)
    // and 穂乃果 (03), so the 3-colour intersection reduces heart0 by three.
    let (game, live) = dress_code(KARAKA, &[EMMA, HONOKA]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        -3,
        "「その含まれるハートの色1つにつき」 — three included colours"
    );
}

#[test]
fn dress_code_reduces_one_for_a_single_colour() {
    // 園田海未 has one heart colour (heart01), and she is on stage too.
    let (game, live) = dress_code(WEAK, &[WEAK]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        -1,
        "one included colour → one heart0 removed"
    );
}

#[test]
fn dress_code_gates_on_all_colours_not_a_partial_overlap() {
    // The moved 彼方 has three colours, but the stage only covers heart03.
    let (game, live) = dress_code(KARAKA, &[HONOKA, WEAK]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        0,
        "「すべて含まれる場合」 — a partial overlap closes the gate entirely"
    );
}

#[test]
fn dress_code_ignores_a_moved_card_with_no_heart_colours() {
    // 優木せつ菜 bp8-019-N has an empty base_heart. An empty set must not be
    // vacuously "all included" and must not grant a reduction.
    let (game, live) = dress_code(SETSUNA, &[KARAKA, EMMA]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        0,
        "no colours on the moved member → nothing included"
    );
}
