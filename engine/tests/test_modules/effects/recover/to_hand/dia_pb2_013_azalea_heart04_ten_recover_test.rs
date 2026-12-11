//! 黒澤ダイヤ `PL!S-pb2-013-P＋` ab#1 (登場, idx 605 — PBLS02 QA):
//! if 『AZALEA』 members on your stage hold 10+ heart04 in total,
//! recover 1 『AZALEA』 live card from your waitroom to hand.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const DIA: &str = "PL!S-pb2-013-P＋"; // heart04 5
const HANA2: &str = "PL!S-pb2-016-P＋"; // heart04 3
const KANAN2: &str = "PL!S-pb2-012-P＋"; // heart04 2
const KANAN1: &str = "PL!S-PR-015-PR"; // heart04 1
const AZ_LIVE: &str = "PL!S-bp6-023-L"; // AZALEA live
const MUS_LIVE: &str = "PL!-sd1-020-SD";

struct Staged {
    az_live: i16,
    mus_live: i16,
    az_member: Option<i16>,
    az_live2: Option<i16>,
}

/// Dia center + `others` sides; waitroom holds one AZALEA live + one
/// μ's live decoy (+ optional AZALEA member decoy / second AZALEA
/// live); fire Debut, answer any prompt by taking option 0.
/// Returns staged ids + saw-prompt.
fn setup_fire(
    game: &mut TestGame,
    others: &[&str],
    member_decoy: bool,
    second_live: bool,
) -> (Staged, bool) {
    fill_decks_default(game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    game.add_to_stage(MemberArea::Center, dia);
    let areas = [MemberArea::LeftSide, MemberArea::RightSide];
    for (i, no) in others.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.add_to_stage(areas[i], id);
    }
    let az_live = game.new_id(AZ_LIVE);
    game.assert_card_identity(az_live, AZ_LIVE);
    game.assert_card_in_group(az_live, "AZALEA", "seeded live is AZALEA");
    let mus_live = game.new_id(MUS_LIVE);
    game.assert_card_identity(mus_live, MUS_LIVE);
    game.state.player1.waitroom.cards.push(az_live);
    game.state.player1.waitroom.cards.push(mus_live);
    let az_member = if member_decoy {
        let id = game.new_id(KANAN1);
        game.assert_card_identity(id, KANAN1);
        game.assert_card_in_group(id, "AZALEA", "decoy member is AZALEA");
        game.state.player1.waitroom.cards.push(id);
        Some(id)
    } else {
        None
    };
    let az_live2 = if second_live {
        let id = game.new_id("PL!S-bp7-024-L");
        game.assert_card_identity(id, "PL!S-bp7-024-L");
        game.state.player1.waitroom.cards.push(id);
        Some(id)
    } else {
        None
    };

    fire_trigger(game, dia, AbilityTrigger::Debut, "登場");

    let mut saw = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "recover chain did not terminate");
        saw = true;
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Dia recover chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (
        Staged {
            az_live,
            mus_live,
            az_member,
            az_live2,
        },
        saw,
    )
}

#[test]
fn dia_pb2_013_heart04_ten_recovers_azalea_live_only() {
    let mut game = TestGame::new(load_real_database());
    // 5 (Dia) + 3 + 2 = exactly 10.
    // Single eligible candidate: the engine auto-takes it with no
    // prompt, so only the outcome is pinned here.
    let (s, _saw) = setup_fire(&mut game, &[HANA2, KANAN2], false, false);
    assert!(
        game.state.player1.hand.cards.contains(&s.az_live),
        "the AZALEA live is recovered to hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.mus_live)
            && game.state.player1.waitroom.cards.contains(&s.mus_live),
        "the μ's decoy live is not offered (group filter)"
    );
}

#[test]
fn dia_pb2_013_heart04_nine_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    // 5 + 3 + 1 = 9 < 10: the ＝10以上 gate is not met.
    let (s, _saw) = setup_fire(&mut game, &[HANA2, KANAN1], false, false);

    assert!(
        !game.state.player1.hand.cards.contains(&s.az_live)
            && game.state.player1.waitroom.cards.contains(&s.az_live),
        "below 10 heart04 — no recovery"
    );
}

#[test]
fn dia_pb2_013_azalea_member_decoy_not_recovered() {
    let mut game = TestGame::new(load_real_database());
    let (s, _saw) = setup_fire(&mut game, &[HANA2, KANAN2], true, false);
    let decoy = s.az_member.expect("fixture: member decoy seeded");

    assert!(
        game.state.player1.hand.cards.contains(&s.az_live),
        "the AZALEA live is recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&decoy),
        "AZALEA member (not a live) stays in the waitroom — live_card leg"
    );
}

#[test]
fn dia_pb2_013_two_azalea_lives_recovers_exactly_one() {
    let mut game = TestGame::new(load_real_database());
    let (s, _saw) = setup_fire(&mut game, &[HANA2, KANAN2], false, true);
    let second = s.az_live2.expect("fixture: second AZALEA live seeded");

    let recovered = [s.az_live, second]
        .iter()
        .filter(|&&id| game.state.player1.hand.cards.contains(&id))
        .count();
    assert_eq!(recovered, 1, "exactly 1 AZALEA live recovered (not all)");
    assert!(
        game.state.player1.hand.cards.contains(&s.az_live),
        "answers take option 0 = first seeded AZALEA live"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&second),
        "the other AZALEA live stays in the waitroom"
    );
}
