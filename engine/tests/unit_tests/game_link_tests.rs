// Relocated from src/: these names used to arrive via `use super::*;`,
// which also pulled in the owning module's own `use` list. A glob on the
// module does not re-export those, so they are imported here explicitly.
use rabuka_engine::game_setup::*;
use rabuka_engine::game::sav::*;
use rabuka_engine::game::match_runner::build_match_state;
use rabuka_engine::game::platform_ui::PlatformUi;
use rabuka_engine::game_state::{GameResult, GameState};


use rabuka_engine::game::link::*;

    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    struct Hub {
        to_a: VecDeque<Vec<u8>>,
        to_b: VecDeque<Vec<u8>>,
        budget: usize,
        alive: bool,
        sent_a: usize,
        sent_b: usize,
        /// Remaining MSG_SETUP packets to silently drop per direction
        /// (lossy-link regression: setup copies lost while the peer is
        /// still picking a deck must not strand one side in exchange).
        drop_setup_ab: usize,
        drop_setup_ba: usize,
    }

    /// Cross-connected loopback pair: A's sends land in B's inbox and back.
    /// `budget` bounds total packets so a desync bug aborts instead of
    /// hanging the suite (libtest has no per-test timeout).
    #[derive(Clone)]
    struct TestTransport {
        hub: Arc<Mutex<Hub>>,
        is_a: bool,
    }

    impl TestTransport {
        fn pair(budget: usize) -> (Self, Self) {
            let hub = Arc::new(Mutex::new(Hub {
                to_a: VecDeque::new(),
                to_b: VecDeque::new(),
                budget,
                alive: true,
                sent_a: 0,
                sent_b: 0,
                drop_setup_ab: 0,
                drop_setup_ba: 0,
            }));
            (
                TestTransport { hub: hub.clone(), is_a: true },
                TestTransport { hub, is_a: false },
            )
        }
    }

    impl LinkTransport for TestTransport {
        fn is_up(&mut self) -> bool {
            let hub = self.hub.lock().unwrap();
            hub.alive && hub.budget > 0
        }
        fn send_packet(&mut self, packet: &[u8]) -> bool {
            let mut hub = self.hub.lock().unwrap();
            if !hub.alive || hub.budget == 0 {
                hub.alive = false;
                return false;
            }
            hub.budget -= 1;
            if packet.first() == Some(&MSG_SETUP) {
                let drop = if self.is_a {
                    &mut hub.drop_setup_ab
                } else {
                    &mut hub.drop_setup_ba
                };
                if *drop > 0 {
                    *drop -= 1;
                    return true;
                }
            }
            if self.is_a {
                hub.to_b.push_back(packet.to_vec());
                hub.sent_a += 1;
            } else {
                hub.to_a.push_back(packet.to_vec());
                hub.sent_b += 1;
            }
            true
        }
        fn recv_packet(&mut self) -> Option<Vec<u8>> {
            let mut hub = self.hub.lock().unwrap();
            if self.is_a {
                hub.to_a.pop_front()
            } else {
                hub.to_b.pop_front()
            }
        }
    }

    #[test]
    fn link_action_codec_roundtrip() {
        let la = LinkAction {
            tag: 6,
            card_id: Some(42),
            card_indices: vec![1, 2, 3],
            stage_area: 2,
            use_baton_touch: true,
            ability_index: Some(7),
            seq: 0xDEAD_BEEF,
        };
        let bytes = la.encode();
        assert_eq!(bytes[0], MSG_ACTION);
        assert_eq!(LinkAction::decode(&bytes), Some(la));
        let bare = LinkAction {
            tag: 22,
            card_id: None,
            card_indices: vec![],
            stage_area: 0,
            use_baton_touch: false,
            ability_index: None,
            seq: 0,
        };
        assert_eq!(LinkAction::decode(&bare.encode()), Some(bare));
        assert_eq!(LinkAction::decode(&[]), None);
        assert_eq!(LinkAction::decode(&[0x09]), None);
    }

    #[test]
    fn setup_codec_roundtrip() {
        let deck = SavDeck {
            name: String::from(" 体力測定* "),
            cards: vec![String::from("PL!S-bp2-022-L"), String::from("LL-bp2-001-R＋")],
        };
        let bytes = encode_setup(0x1234_5678_9ABC_DEF0, &deck);
        assert_eq!(bytes[0], MSG_SETUP);
        let (seed, back) = decode_setup(&bytes).expect("setup decodes");
        assert_eq!(seed, 0x1234_5678_9ABC_DEF0);
        assert_eq!(back, deck);
        assert_eq!(decode_setup(&bytes[..4]), None);
    }

    #[test]
    fn find_local_action_matches_and_rejects() {
        use rabuka_engine::game::game_setup::{ActionParameters, ActionType};
        let mk = |t: ActionType, cid: Option<i16>| Action {
            description: String::from("row"),
            description_ja: None,
            action_type: t,
            parameters: Some(ActionParameters {
                card_id: cid,
                card_index: None,
                card_indices: None,
                stage_area: None,
                stage_area_index: None,
                use_baton_touch: None,
                card_name: None,
                card_no: None,
                ability_index: None,
                source_ability: None,
                base_cost: None,
                final_cost: None,
                available_areas: None,
                double_baton_pairs: None,
                disabled: None,
            }),
            selected: None,
        };
        let acts = vec![
            mk(ActionType::RockChoice, None),
            mk(ActionType::PaperChoice, None),
            mk(ActionType::ChoiceDecision, Some(1)),
        ];
        let la = LinkAction::from_action(&acts[2], 9);
        assert_eq!(find_local_action(&acts, &la), Some(2));
        let mut wrong = la.clone();
        wrong.card_id = Some(0);
        assert_eq!(find_local_action(&acts, &wrong), None);
    }

    #[test]
    fn loopback_transport_moves_packets_both_ways() {
        let (mut ta, mut tb) = TestTransport::pair(10);
        assert!(ta.send_packet(&[1, 2, 3]));
        assert!(tb.send_packet(&[4, 5]));
        assert_eq!(tb.recv_packet(), Some(vec![1, 2, 3]));
        assert_eq!(ta.recv_packet(), Some(vec![4, 5]));
        assert_eq!(ta.recv_packet(), None);
        assert!(ta.is_up() && tb.is_up());
    }

    // Lean lockstep regression: ONE full match over the in-memory
    // transport pair, both sides scripted first-row (Paper on RPS for
    // side 1). Proves the two GameStates stay identical — the property
    // 3DS<->3DS UDS and a future DS<->DS cable/wireless transport rely
    // on. (The earlier 2x2-language-pair version was removed for time;
    // this keeps one mixed-language pair, blob-decoded decks, and a
    // single match.) Frame-paced wait_vblank mirrors the old harness:
    // send_reliable's retransmit cadence assumes ~60fps waits.

    use std::cell::Cell;

    struct ScriptedUi {
        local: u8,
        lang: rabuka_engine::game::language::Lang,
        frame: Cell<usize>,
        rows: Vec<String>,
        /// Last menu title (first line after a clear). The frame
        /// counter resets when the title changes: the embedded flow
        /// polls input through pairing/exchange waits before the
        /// match, and an exact-frame A policy would miss its window.
        menu_title: String,
        /// Prepaired transport + host flag for `open_link` (embedded
        /// link-flow test); absent = offline UI.
        link_preset: Option<(TestTransport, bool)>,
    }

    impl ScriptedUi {
        fn new(local: u8) -> Self {
            ScriptedUi {
                local,
                lang: rabuka_engine::game::language::Lang::Japanese,
                frame: Cell::new(0),
                rows: Vec::new(),
                menu_title: String::new(),
                link_preset: None,
            }
        }
        fn downs(&self) -> usize {
            // Mode menu: Local MP is row 4 when present.
            if self.rows.iter().any(|r| r.contains("Local MP")) {
                return 4;
            }
            if self
                .rows
                .iter()
                .any(|r| r.contains("Rock") || r.contains("グー"))
            {
                return self.local as usize;
            }
            0
        }
    }

    impl PlatformUi for ScriptedUi {
        fn clear_screen(&mut self) {
            self.rows.clear();
        }
        fn println(&mut self, text: &str) {
            if self.rows.is_empty() && text != self.menu_title {
                self.menu_title = text.to_string();
                self.frame.set(0);
            }
            if self.rows.len() < 12 {
                self.rows.push(text.to_string());
            }
        }
        fn swap_buffers(&mut self) {}
        fn poll_input(&mut self) {
            self.frame.set(self.frame.get() + 1);
        }
        fn just_pressed_a(&self) -> bool {
            if self.frame.get() == self.downs() + 1 {
                self.frame.set(0);
                true
            } else {
                false
            }
        }
        fn just_pressed_b(&self) -> bool {
            false
        }
        fn just_pressed_up(&self) -> bool {
            false
        }
        fn just_pressed_down(&self) -> bool {
            let f = self.frame.get();
            f >= 1 && f <= self.downs()
        }
        fn just_pressed_start(&self) -> bool {
            false
        }
        fn ui_lang(&self) -> rabuka_engine::game::language::Lang {
            self.lang
        }
        fn supports_link(&self) -> bool {
            self.link_preset.is_some()
        }
        fn open_link(&mut self) -> Option<(Box<dyn LinkTransport>, bool)> {
            self.link_preset
                .take()
                .map(|(t, is_host)| (Box::new(t) as Box<dyn LinkTransport>, is_host))
        }
        fn load_link_cards(
            &mut self,
            p1: &[String],
            p2: &[String],
        ) -> Vec<rabuka_engine::card::Card> {
            let want: std::collections::HashSet<&str> =
                p1.iter().chain(p2).map(|s| s.as_str()).collect();
            tiny_deck_cards()
                .iter()
                .filter(|c| want.contains(c.card_no.as_ref()))
                .cloned()
                .collect()
        }
        fn wait_vblank(&mut self) {
            std::thread::sleep(std::time::Duration::from_micros(120));
        }
    }

    /// 12 members + 6 lives from the embedded blob (sorted by card_no),
    /// parsed once. Blob decode avoids the multi-second cards.json
    /// parse this test used to pay per side.
    fn tiny_deck_cards() -> &'static [rabuka_engine::card::Card] {
        static DECK_CARDS: std::sync::OnceLock<Vec<rabuka_engine::card::Card>> =
            std::sync::OnceLock::new();
        DECK_CARDS.get_or_init(|| {
            let mut all: Vec<rabuka_engine::card::Card> = Vec::new();
            for i in 0..rabuka_engine::core::card_binary::blob_card_count() {
                if let Some(c) = rabuka_engine::core::card_binary::decode_card_from_blob(i) {
                    all.push(c);
                }
            }
            let mut members: Vec<&rabuka_engine::card::Card> =
                all.iter().filter(|c| c.is_member()).collect();
            members.sort_by(|a, b| a.card_no.as_ref().cmp(b.card_no.as_ref()));
            let mut lives: Vec<&rabuka_engine::card::Card> =
                all.iter().filter(|c| c.is_live()).collect();
            lives.sort_by(|a, b| a.card_no.as_ref().cmp(b.card_no.as_ref()));
            assert!(
                members.len() >= 12 && lives.len() >= 6,
                "test needs 12 members and 6 lives, found {} and {}",
                members.len(),
                lives.len()
            );
            members[..12]
                .iter()
                .chain(lives[..6].iter())
                .map(|c| (*c).clone())
                .collect()
        })
    }

    /// Strong state fingerprint for sync proofs: phase/turn, full hand
    /// order, deck-head order (catches shuffle divergence, which pure
    /// counts would miss), zone counts, RPS picks, result, log length.
    /// With `sort_ids`, card lists compare as multisets: host std
    /// HashMap iteration order is per-thread (RandomState), so the
    /// two lockstep threads legitimately apply order-sensitive
    /// effects in different orders — on target builds the fixed
    /// PspHasher makes iteration identical across consoles, which is
    /// what real link play relies on. The single-threaded equivalence
    /// test uses the strict ordered form.
    fn state_digest(gs: &GameState, sort_ids: bool) -> String {
        let ids = |v: &[i16]| {
            let mut list: Vec<i16> = v.to_vec();
            if sort_ids {
                list.sort_unstable();
            }
            list.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        let head = |v: &[i16]| {
            let mut list: Vec<i16> = v.iter().take(8).copied().collect();
            if sort_ids {
                list.sort_unstable();
            }
            list.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            "{:?}|{}|H1:{}|H2:{}|M1:{}|E1:{}|A{}|M2:{}|E2:{}|A{}|S{}|{}|W{}|{}|{:?}|{:?}|{:?}|{}",
            gs.current_phase,
            gs.turn_number,
            ids(&gs.player1.hand.cards),
            ids(&gs.player2.hand.cards),
            head(&gs.player1.main_deck.cards),
            ids(&gs.player1.energy_zone.cards),
            gs.player1.energy_zone.active_count(),
            head(&gs.player2.main_deck.cards),
            ids(&gs.player2.energy_zone.cards),
            gs.player2.energy_zone.active_count(),
            gs.player1.success_live_card_zone.cards.len(),
            gs.player2.success_live_card_zone.cards.len(),
            gs.player1.waitroom.cards.len(),
            gs.player2.waitroom.cards.len(),
            gs.player1_rps_choice,
            gs.player2_rps_choice,
            gs.game_result,
            gs.rule_log.len()
        )
    }

    /// The tiny two decks (P1 = members 0..6 + lives 0..3,
    /// P2 = members 6..12 + lives 3..6 of the sorted blob decode).
    fn tiny_deck_lists() -> (Vec<String>, Vec<String>) {
        let deck_cards = tiny_deck_cards();
        let card_no = |i: usize| deck_cards[i].card_no.as_ref().to_string();
        (
            (0..6).map(card_no).chain((12..15).map(card_no)).collect(),
            (6..12).map(card_no).chain((15..18).map(card_no)).collect(),
        )
    }

    /// The 3DS graphical MP guest construction (template ids ->
    /// create_copy in deck order -> default energy -> seeded shuffle),
    /// rebuilt here so the equivalence test pins it to
    /// `build_match_state` (the host/canonical path). Shuffle-order
    /// drift between these two is exactly the desync class a
    /// two-console match cannot survive.
    fn build_via_templates(
        p1: &[&str],
        p2: &[&str],
        all: Vec<rabuka_engine::card::Card>,
        seed: u32,
    ) -> GameState {
        use rabuka_engine::card::{CardDatabase, CardType};
        use rabuka_engine::deck_builder::{Deck, DeckBuilder};
        use rabuka_engine::player::Player;
        let mut db = std::sync::Arc::new(CardDatabase::load_or_create(all));
        let build = |db: &mut std::sync::Arc<CardDatabase>, nos: &[&str]| -> Deck {
            let mut deck = Deck {
                main_deck: std::collections::VecDeque::new(),
                energy_deck: std::collections::VecDeque::new(),
            };
            for no in nos {
                let tid = db.get_card_id(no).expect("template id");
                let cid = std::sync::Arc::make_mut(db).create_copy(tid);
                match db.get_card(cid).map(|c| &c.card_type) {
                    Some(CardType::Energy) => deck.energy_deck.push_back(cid),
                    _ => deck.main_deck.push_back(cid),
                }
            }
            deck
        };
        let mut pd1 = build(&mut db, p1);
        let mut pd2 = build(&mut db, p2);
        DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
        DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
        rabuka_engine::rng::seed(seed);
        pd1.shuffle_main_deck();
        pd1.shuffle_energy_deck();
        pd2.shuffle_main_deck();
        pd2.shuffle_energy_deck();
        let mut p1p = Player::new("p1".into(), "P1".into(), true);
        p1p.set_main_deck(pd1.main_deck);
        p1p.set_energy_deck(pd1.energy_deck);
        let mut p2p = Player::new("p2".into(), "P2".into(), false);
        p2p.set_main_deck(pd2.main_deck);
        p2p.set_energy_deck(pd2.energy_deck);
        let mut gs = GameState::new(p1p, p2p, db);
        rabuka_engine::game_setup::setup_game(&mut gs);
        gs
    }

    #[test]
    fn initial_state_identical_across_build_paths() {
        let deck_cards = tiny_deck_cards();
        let (p1deck, p2deck) = tiny_deck_lists();
        let p1: Vec<&str> = p1deck.iter().map(|s| s.as_str()).collect();
        let p2: Vec<&str> = p2deck.iter().map(|s| s.as_str()).collect();
        for seed in [0x5EEDu32, 0xBEEF, 0x1234] {
            rabuka_engine::rng::seed(seed);
            let a = build_match_state(&p1, &p2, deck_cards.to_vec());
            let b = build_via_templates(&p1, &p2, deck_cards.to_vec(), seed);
            assert_eq!(
                state_digest(&a, false),
                state_digest(&b, false),
                "seed {seed:#x}: canonical vs template-path initial states diverge"
            );
        }
    }

    #[test]
    fn loopback_full_match_stays_in_lockstep() {
        let deck_cards = tiny_deck_cards();
        let (p1deck, p2deck) = tiny_deck_lists();
        for seed in [0x5EEDu32, 0xBEEF, 0x1234] {
            let p1: Vec<&str> = p1deck.iter().map(|s| s.as_str()).collect();
            let p2: Vec<&str> = p2deck.iter().map(|s| s.as_str()).collect();
            let p1b: Vec<&str> = p1deck.iter().map(|s| s.as_str()).collect();
            let p2b: Vec<&str> = p2deck.iter().map(|s| s.as_str()).collect();
            let all_cards: Vec<rabuka_engine::card::Card> = deck_cards.to_vec();
            let all_cards_b = all_cards.clone();

            let (mut ta, mut tb) = TestTransport::pair(20_000);
            let hub = ta.hub.clone();

            // Identical initial states: same decks, same seed, built
            // serially (build_match_state draws the shared global RNG).
            rabuka_engine::rng::seed(seed);
            let gs_a = build_match_state(&p1, &p2, all_cards);
            rabuka_engine::rng::seed(seed);
            let gs_b = build_match_state(&p1b, &p2b, all_cards_b);

            // Mixed languages on purpose: the wire carries numeric
            // tags, never text, so JP vs EN must not affect sync.
            let (ra, rb) = std::thread::scope(|s| {
                let hb = s.spawn(move || {
                    let mut ub = ScriptedUi::new(1);
                    ub.lang = rabuka_engine::game::language::Lang::English;
                    run_link_match_prebuilt(&mut ub, &mut tb, 1, gs_b)
                });
                let mut ua = ScriptedUi::new(0);
                let ra = run_link_match_prebuilt(&mut ua, &mut ta, 0, gs_a);
                (ra, hb.join().expect("side B finishes"))
            });

            assert_eq!(ra.result, rb.result, "seed {seed:#x}: sides agree on result");
            assert_ne!(
                ra.result,
                GameResult::Ongoing,
                "seed {seed:#x}: match must reach a terminal result"
            );
            assert!(
                ra.final_state.game_ended && rb.final_state.game_ended,
                "seed {seed:#x}: both sides ended"
            );
            assert_eq!(
                state_digest(&ra.final_state, true),
                state_digest(&rb.final_state, true),
                "seed {seed:#x}: both sides hold identical states (multiset)"
            );
            let hub = hub.lock().unwrap();
            assert!(hub.sent_a > 20, "seed {seed:#x}: a real exchange happened, not a stub");
        }
    }

    /// End-to-end embedded flow: language picker -> mode menu (Local MP
    /// row present because the UI supports link) -> pairing/open_link ->
    /// setup-packet exchange -> lockstep match, both sides driven
    /// through `run_embedded_game` concurrently. This is the exact
    /// path the DS Local MP mode takes (with dswifi under the preset).
    #[test]
    fn embedded_link_flow_stays_in_lockstep() {
        let (p1deck, p2deck) = tiny_deck_lists();
        // cards_of must yield &'static slices: leak the tiny lists.
        let p1_static: &'static [String] = Box::leak(p1deck.into_boxed_slice());
        let p2_static: &'static [String] = Box::leak(p2deck.into_boxed_slice());
        let p1_refs: &'static [&'static str] =
            Box::leak(p1_static.iter().map(|s| s.as_str()).collect::<Vec<_>>().into_boxed_slice());
        let p2_refs: &'static [&'static str] =
            Box::leak(p2_static.iter().map(|s| s.as_str()).collect::<Vec<_>>().into_boxed_slice());
        let deck_names: [&str; 2] = ["T1", "T2"];
        let cards_of = move |i: usize| if i == 0 { p1_refs } else { p2_refs };

        let (ta, tb) = TestTransport::pair(20_000);
        let hub = ta.hub.clone();
        let mut ua = ScriptedUi::new(0);
        ua.link_preset = Some((ta, true));
        let mut ub = ScriptedUi::new(1);
        ub.lang = rabuka_engine::game::language::Lang::English;
        ub.link_preset = Some((tb, false));

        let (ra, rb) = std::thread::scope(|s| {
            let hb = s.spawn(move || {
                rabuka_engine::game::platform_ui::run_embedded_game(
                    &mut ub,
                    &deck_names,
                    cards_of,
                    |_, _| Vec::new(),
                )
            });
            let ra = rabuka_engine::game::platform_ui::run_embedded_game(
                &mut ua,
                &deck_names,
                cards_of,
                |_, _| Vec::new(),
            );
            (ra, hb.join().expect("side B finishes"))
        });

        assert_eq!(ra, rb, "embedded link sides agree on the result");
        assert_ne!(ra, GameResult::Ongoing, "embedded link match terminated");
        let hub = hub.lock().unwrap();
        assert!(hub.sent_a > 20, "embedded link exchanged real packets");
    }

    /// Regression (DS "one end in, one end out"): the first setup
    /// copies each way are lost in transit — the copies sent while
    /// the peer is still in setup screens. The exchange must not
    /// complete on one side until the peer has acked receipt of its
    /// setup; both embedded flows terminate with the same result
    /// instead of one side playing on while the other waits forever.
    #[test]
    fn embedded_link_flow_survives_setup_loss() {
        let (p1deck, p2deck) = tiny_deck_lists();
        let p1_static: &'static [String] = Box::leak(p1deck.into_boxed_slice());
        let p2_static: &'static [String] = Box::leak(p2deck.into_boxed_slice());
        let p1_refs: &'static [&'static str] =
            Box::leak(p1_static.iter().map(|s| s.as_str()).collect::<Vec<_>>().into_boxed_slice());
        let p2_refs: &'static [&'static str] =
            Box::leak(p2_static.iter().map(|s| s.as_str()).collect::<Vec<_>>().into_boxed_slice());
        let deck_names: [&str; 2] = ["T1", "T2"];
        let cards_of = move |i: usize| if i == 0 { p1_refs } else { p2_refs };

        let (ta, tb) = TestTransport::pair(20_000);
        {
            let mut hub = ta.hub.lock().unwrap();
            hub.drop_setup_ab = 3;
            hub.drop_setup_ba = 2;
        }
        let mut ua = ScriptedUi::new(0);
        ua.link_preset = Some((ta, true));
        let mut ub = ScriptedUi::new(1);
        ub.lang = rabuka_engine::game::language::Lang::English;
        ub.link_preset = Some((tb, false));

        let (ra, rb) = std::thread::scope(|s| {
            let hb = s.spawn(move || {
                rabuka_engine::game::platform_ui::run_embedded_game(
                    &mut ub,
                    &deck_names,
                    cards_of,
                    |_, _| Vec::new(),
                )
            });
            let ra = rabuka_engine::game::platform_ui::run_embedded_game(
                &mut ua,
                &deck_names,
                cards_of,
                |_, _| Vec::new(),
            );
            (ra, hb.join().expect("side B finishes"))
        });

        assert_eq!(ra, rb, "lossy-setup link sides agree on the result");
        assert_ne!(ra, GameResult::Ongoing, "lossy-setup link match terminated");
    }


