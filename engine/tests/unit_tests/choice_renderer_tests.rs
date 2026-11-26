//! Unit tests for the card-choice grid's input semantics: the renderer owns
//! the A/B/dimmed/arrow decisions before the engine ever sees a choice result,
//! so a wrong key path can strand a prompt without any gameplay test noticing.
use rabuka_engine::choice_renderer::render_card_choice_grid;
use rabuka_engine::game::platform_ui::PlatformUi;
use crate::helpers::{load_real_database, TestGame};

#[derive(Clone, Copy)]
enum Key {
    A,
    B,
    Right,
    None,
}

struct MockUi {
    keys: Vec<Key>,
    frame: usize,
    current: Key,
    lines: Vec<String>,
}

impl MockUi {
    fn with_keys(keys: Vec<Key>) -> Self {
        Self { keys, frame: 0, current: Key::None, lines: Vec::new() }
    }
}

impl PlatformUi for MockUi {
    fn clear_screen(&mut self) {
        self.lines.clear();
    }
    fn println(&mut self, text: &str) {
        self.lines.push(text.to_string());
    }
    fn swap_buffers(&mut self) {}
    fn poll_input(&mut self) {
        self.current = self.keys.get(self.frame).copied().unwrap_or(Key::None);
        self.frame += 1;
    }
    fn just_pressed_a(&self) -> bool {
        matches!(self.current, Key::A)
    }
    fn just_pressed_b(&self) -> bool {
        matches!(self.current, Key::B)
    }
    fn just_pressed_up(&self) -> bool {
        false
    }
    fn just_pressed_down(&self) -> bool {
        false
    }
    fn just_pressed_left(&self) -> bool {
        false
    }
    fn just_pressed_right(&self) -> bool {
        matches!(self.current, Key::Right)
    }
    fn just_pressed_start(&self) -> bool {
        false
    }
    fn wait_vblank(&mut self) {}
}

fn game() -> TestGame {
    TestGame::new(load_real_database())
}

#[test]
fn empty_mandatory_grid_returns_none_without_waiting_for_input() {
    let mut ui = MockUi::with_keys(vec![]);
    let game = game();
    let gs = &game.state;
    let result = render_card_choice_grid(&mut ui, gs, "Pick", &[], &[], false, None);
    assert_eq!(result, None, "no items and no skip row → nothing to choose");
}

#[test]
fn a_confirms_the_first_option() {
    let mut ui = MockUi::with_keys(vec![Key::A]);
    let game = game();
    let gs = &game.state;
    let items = vec!["member".to_string()];
    let nos = vec!["PL!-sd1-010-SD".to_string()];
    assert_eq!(
        render_card_choice_grid(&mut ui, gs, "Pick", &items, &nos, false, None),
        Some(0)
    );
}

#[test]
fn right_then_a_confirms_the_second_option() {
    let mut ui = MockUi::with_keys(vec![Key::Right, Key::A]);
    let game = game();
    let gs = &game.state;
    let items = vec!["first".to_string(), "second".to_string()];
    let nos = vec!["PL!-sd1-010-SD".to_string(), "PL!-sd1-005-SD".to_string()];
    assert_eq!(
        render_card_choice_grid(&mut ui, gs, "Pick", &items, &nos, false, None),
        Some(1)
    );
}

#[test]
fn a_on_a_dimmed_option_is_ignored_and_b_skips_when_allowed() {
    let mut ui = MockUi::with_keys(vec![Key::A, Key::B]);
    let game = game();
    let gs = &game.state;
    let items = vec!["unpickable".to_string()];
    let nos = vec!["PL!-sd1-010-SD".to_string()];
    assert_eq!(
        render_card_choice_grid(&mut ui, gs, "Pick", &items, &nos, true, Some(&[true])),
        None,
        "A must be ignored on a dimmed row; B then takes the skip row"
    );
}
