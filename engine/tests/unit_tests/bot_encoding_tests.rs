// Relocated from src/: these names used to arrive via `use super::*;`,
// which also pulled in the owning module's own `use` list. A glob on the
// module does not re-export those, so they are imported here explicitly.


use rabuka_engine::bot::encoding::*;


    #[test]
    fn state_dimension_matches_all_encoded_zones() {
        // Structural: the flat order is zones, then the obs-v2 appended
        // blocks (damage, history, belief), schema v10 card_slots, and schema v11 selected_hand.
        let expected = 10 * CARD_EMBED_DIM
            + 6 * (CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES)
            + GLOBAL_FEATURES
            + DAMAGE_FEATURES
            + HISTORY_FEATURES
            + BELIEF_FEATURES
            + CARD_SLOT_ATTR_FEATURES
            + SELECTED_HAND_FEATURES;
        assert_eq!(EncodedState::state_dim(), expected);
        // Pinned: the trainer (tools/train_ppo.py) mirrors this number, and a
        // silent drift between the two would only surface as a parity abort.
        assert_eq!(expected, 2940);
    }

    #[test]
    fn action_encoding_selects_one_action_type_row() {
        let mut rows = vec![0.0; ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM];
        rows[0] = 1.0;
        rows[ACTION_TYPE_EMBED_DIM] = 2.0;
        let action = ActionEncoding {
            action_type: 1,
            target_card_id: 0,
            target_zone: 0,
            position: 0,
            ability_index: 0,
            choice_option: u16::MAX,
            flags: 0,
            final_cost: u8::MAX,
            card_index: u8::MAX,
            card_indices_count: 0,
        };
        let encoded = action.encode(
            &[0.0; CARD_EMBED_DIM],
            &[0.0; ZONE_EMBED_DIM],
            &rows,
        );
        assert_eq!(encoded.len(), ACTION_ENC_DIM);
        assert_eq!(encoded[0], 2.0);
    }

    /// The Rule 12-1 loop prompt ("Stop the repeated action and draw the
    /// game?" / "Continue") must produce two DISTINCT action encodings.
    ///
    /// It did not. `choice_option_actions` stamps the option's position into
    /// `card_id` (the "card" is a label, not a card) and leaves `card_index`
    /// unset, while `ActionEncoding::from_action` read `choice_option` from
    /// `card_index` alone. Both options therefore encoded as
    /// `choice_option = 65535` with `target_card_id = -1` — byte-identical
    /// rows. A policy cannot learn to prefer "Continue" over "Stop" when it
    /// cannot see a difference, so the loop prompt was a permanent coin flip:
    /// measured in mirror self-play, 60/60 games ended in a turn-1 draw with
    /// reward -0.5 on every step and no PPO update ever moved it.
    ///
    /// This is an end-to-end test (real choice -> real actions -> real
    /// encoding) rather than a struct-literal one because the bug lived in the
    /// join between the action builder and the encoder, and either side alone
    /// looks correct.
    #[test]
    fn rule_12_1_options_encode_differently() {
        use rabuka_engine::ability::types::Choice;
        use rabuka_engine::bot::PublicObservation;
        use rabuka_engine::card::CardDatabase;
        use rabuka_engine::core::game_state::PermanentLoopProtocol;
        use rabuka_engine::game_setup::generate_possible_actions;
        use rabuka_engine::game_state::{GameState, Phase};
        use rabuka_engine::player::Player;
        use std::sync::Arc;

        let db = Arc::new(CardDatabase::new());
        let p1 = Player::new("player1".into(), "Player 1".into(), true);
        let p2 = Player::new("player2".into(), "Player 2".into(), false);
        let mut gs = GameState::new(p1, p2, db);
        gs.current_phase = Phase::Main;
        gs.pending_loop_protocol = Some(PermanentLoopProtocol {
            choice: Choice::SelectTarget {
                target: "rule_12_1".to_string(),
                description: "Stop the repeated action and draw the game?".to_string(),
                description_en: Some("Stop the repeated action and draw the game?".to_string()),
                description_ja: None,
                allow_skip: false,
                options: Some(vec!["Stop".to_string(), "Continue".to_string()]),
            },
        });

        let actions = generate_possible_actions(&gs);
        assert_eq!(
            actions.len(),
            2,
            "rule 12-1 must offer exactly Stop and Continue, got {} actions",
            actions.len()
        );

        let obs = PublicObservation::from_state(&gs, 0);
        let enc: Vec<ActionEncoding> = actions
            .iter()
            .map(|a| ActionEncoding::from_action(a, &obs))
            .collect();

        assert_ne!(
            enc[0].choice_option, enc[1].choice_option,
            "Stop and Continue encoded with the same choice_option ({}): the \
             policy is blind to the option index",
            enc[0].choice_option
        );
        assert_eq!(enc[0].choice_option, 0, "Stop is option 0");
        assert_eq!(enc[1].choice_option, 1, "Continue is option 1");

        let zero_card = [0.0f32; CARD_EMBED_DIM];
        let zero_zone = [0.0f32; ZONE_EMBED_DIM];
        let rows = [0.0f32; ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM];
        let a = enc[0].encode(&zero_card, &zero_zone, &rows);
        let b = enc[1].encode(&zero_card, &zero_zone, &rows);
        assert_ne!(
            a, b,
            "the two loop-protocol options must not produce identical action \
             embeddings"
        );
    }

    #[test]
    fn absent_choice_option_is_bounded_and_distinct_from_option_zero() {
        let zero_card = [0.0f32; CARD_EMBED_DIM];
        let zero_zone = [0.0f32; ZONE_EMBED_DIM];
        let zero_type = [0.0f32; ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM];
        let absent = ActionEncoding {
            action_type: 0,
            target_card_id: -1,
            target_zone: 0,
            position: 0,
            ability_index: 0,
            choice_option: u16::MAX,
            flags: 0,
            final_cost: u8::MAX,
            card_index: u8::MAX,
            card_indices_count: 0,
        };
        let mut opt_zero = ActionEncoding {
            choice_option: 0,
            ..absent
        };
        let enc_absent = absent.encode(&zero_card, &zero_zone, &zero_type);
        let enc_zero = opt_zero.encode(&zero_card, &zero_zone, &zero_type);
        assert!(
            enc_absent.iter().all(|&x| x.is_finite() && x.abs() <= 2.0),
            "absent choice_option must not inject an unnormalised sentinel; max={}",
            enc_absent.iter().fold(0.0f32, |m, &x| m.max(x.abs()))
        );
        assert_ne!(
            enc_absent, enc_zero,
            "absent choice_option must remain distinct from choice_option == 0"
        );
        // Silence unused_mut if not modified further.
        opt_zero.choice_option = 1;
        let enc_one = opt_zero.encode(&zero_card, &zero_zone, &zero_type);
        assert_ne!(enc_zero, enc_one);
    }

    #[test]
    fn card_attrs_and_encode_with_attrs_encode_stats_and_match_dim() {
        use rabuka_engine::card::CardDatabase;
        let db = CardDatabase::load_or_create(rabuka_engine::card_loader::test_cards().to_vec());
        let mut checked_member = false;
        let mut checked_live = false;
        let zero_card = [0.0f32; CARD_EMBED_DIM];
        let zero_zone = [0.0f32; ZONE_EMBED_DIM];
        let zero_type = [0.0f32; ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM];

        for (cid, card) in db.iter_cards() {
            let feats = card_attr_features(&db, cid);
            assert!(
                feats.iter().all(|x| x.is_finite() && *x >= 0.0 && *x <= 4.0),
                "out-of-range card attr feature for {}: {:?}",
                card.card_no,
                feats
            );
            if card.card_type == rabuka_engine::card::CardType::Member && !checked_member {
                assert_eq!(feats[1], 1.0);
                checked_member = true;
            }
            if card.card_type == rabuka_engine::card::CardType::Live && !checked_live {
                assert_eq!(feats[0], 1.0);
                checked_live = true;
            }
            if checked_member && checked_live {
                let mut table = vec![0.0f32; (cid.max(0) as usize + 1) * CARD_ATTR_DIM];
                let base = cid.max(0) as usize * CARD_ATTR_DIM;
                table[base..base + CARD_ATTR_DIM].copy_from_slice(&feats);
                let enc_act = ActionEncoding {
                    action_type: 14,
                    target_card_id: cid,
                    target_zone: 0,
                    position: 0,
                    ability_index: 0,
                    choice_option: u16::MAX,
                    flags: 0,
                    final_cost: u8::MAX,
                    card_index: u8::MAX,
                    card_indices_count: 0,
                }
                .encode_with_attrs(&zero_card, &zero_zone, &zero_type, &table);
                assert_eq!(enc_act.len(), ACTION_ENC_DIM);
                assert_eq!(&enc_act[ACTION_ENC_DIM - CARD_ATTR_DIM..], &feats);
                break;
            }
        }
        assert!(checked_member && checked_live);
        assert_eq!(card_attr_features(&db, -1), [0.0f32; CARD_ATTR_DIM]);
    }
