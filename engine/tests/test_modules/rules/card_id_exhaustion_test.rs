//! The i16 copy-id counter must fail LOUDLY when exhausted, never wrap.
//!
//! Card copies get unique ids from a single i16 counter (`create_copy`). When
//! a process builds enough decks to exhaust it, the old code wrapped and
//! handed out DUPLICATE ids - two different card copies that are the same
//! entity. Observed by a 500-job arena batch that shared one card database
//! across jobs: `[DECK_DUP] insert_at card 23693 but main_deck already holds
//! it`, then `attempt to add with overflow`. The batch now resets the database
//! per job; this test pins the guard so the next exhaustion is a visible
//! panic instead of silent corruption in release.

use rabuka_engine::card::{Card, CardDatabase};
use serde_json::json;
use std::sync::Arc;

fn test_card(card_no: &str) -> Card {
    serde_json::from_value(json!({
        "card_no": card_no,
        "name": card_no,
        "type": "メンバー",
        "series": "Test",
        "group": "Test",
        "base_heart": {},
        "blade": 0,
        "ability": "",
        "faq": []
    }))
    .unwrap()
}

#[test]
fn exhausting_the_copy_id_space_panics_instead_of_wrapping() {
    let mut db = Arc::new(CardDatabase::load_or_create(vec![
        test_card("TEST-M-000-N"),
        test_card("TEST-M-001-N"),
    ]));
    let template = db.get_card_id("TEST-M-000-N").expect("template id");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // More copies than the i16 id space can hold, whatever it starts at.
        for _ in 0..(usize::from(u16::from(i16::MAX as u16)) + 2) {
            Arc::make_mut(&mut db).create_copy(template);
        }
    }));
    assert!(
        result.is_err(),
        "exhausting the i16 copy-id space must panic, not wrap into duplicate ids"
    );
}
