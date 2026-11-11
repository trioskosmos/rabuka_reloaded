// Relocated from src/: these names used to arrive via `use super::*;`,
// which also pulled in the owning module's own `use` list. A glob on the
// module does not re-export those, so they are imported here explicitly.


use rabuka_engine::bot::encoding::*;


    #[test]
    fn state_dimension_matches_all_encoded_zones() {
        // Structural: the flat order is zones, then the obs-v2 appended
        // blocks (damage, history, belief) in EncodedState::flatten's order.
        let expected = 10 * CARD_EMBED_DIM
            + 6 * (CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES)
            + GLOBAL_FEATURES
            + DAMAGE_FEATURES
            + HISTORY_FEATURES
            + BELIEF_FEATURES;
        assert_eq!(EncodedState::state_dim(), expected);
        // Pinned: the trainer (tools/train_ppo.py) mirrors this number, and a
        // silent drift between the two would only surface as a parity abort.
        assert_eq!(expected, 2398);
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
