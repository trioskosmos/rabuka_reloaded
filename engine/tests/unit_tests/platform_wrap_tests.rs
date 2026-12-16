//! Line-wrap maths for `{{icon|label}}` texticon tokens.
//!
//! The default token width is a label-length estimate: a heart
//! token (`{{heart_01.png|heart01}}`) estimates 8 halfwidth columns
//! while every icon renderer draws it ~2 columns wide, so lines
//! wrapped at a third of the screen; wide word icons were charged
//! the opposite way and overflowed. Ports with real per-icon
//! advances override `PlatformUi::icon_token_cols`; these tests pin
//! that `wrap_text_with`/`one_line_with` actually pack and truncate
//! by the estimator they are given, and that the default estimator
//! stays the historical label estimate (zero behaviour change for
//! ports that do not override).
use rabuka_engine::game::platform_ui::{
    one_line, one_line_with, token_label_cols, wrap_text, wrap_text_with, PlatformUi,
};

const HEART: &str = "{{heart_01.png|heart01}}";

#[derive(Default)]
struct MockUi {
    /// When Some(w), every token charges w columns (a port whose
    /// icons are all w wide); None = trait default.
    fixed_token_cols: Option<usize>,
}

impl PlatformUi for MockUi {
    fn clear_screen(&mut self) {}
    fn println(&mut self, _text: &str) {}
    fn swap_buffers(&mut self) {}
    fn poll_input(&mut self) {}
    fn just_pressed_a(&self) -> bool {
        false
    }
    fn just_pressed_b(&self) -> bool {
        false
    }
    fn just_pressed_up(&self) -> bool {
        false
    }
    fn just_pressed_down(&self) -> bool {
        false
    }
    fn just_pressed_start(&self) -> bool {
        false
    }
    fn wait_vblank(&mut self) {}
    fn icon_token_cols(&self, inner: &str) -> usize {
        self.fixed_token_cols
            .unwrap_or_else(|| token_label_cols(inner))
    }
}

#[test]
fn label_estimate_charges_heart_token_seven_columns() {
    // "heart01" is 7 ASCII columns; the estimate floor is 2 and the
    // label wins: this is the historical mischarge the override fixes
    // (the glyph itself advances 2 columns on the DS bitmap font).
    assert_eq!(token_label_cols("heart_01.png|heart01"), 7);
}

#[test]
fn default_wrap_text_matches_label_estimator() {
    let text = format!("{HEART}3 {HEART}2 {HEART}1");
    let ui = MockUi::default();
    assert_eq!(
        wrap_text(&text, 10),
        wrap_text_with(&text, 10, &|inner: &str| ui.icon_token_cols(inner))
    );
    assert_eq!(
        one_line(&text, 10),
        one_line_with(&text, 10, &|inner: &str| ui.icon_token_cols(inner))
    );
}

#[test]
fn true_icon_width_packs_hearts_that_label_estimate_splits() {
    // Four hearts at their true 2-column advance fit a 10-column
    // line (8); at the label estimate (8 each) each wraps alone.
    let text = format!("{HEART}{HEART}{HEART}{HEART}");
    let ui = MockUi {
        fixed_token_cols: Some(2),
    };
    let est = |inner: &str| ui.icon_token_cols(inner);
    assert_eq!(wrap_text_with(&text, 10, &est).len(), 1);
    assert_eq!(wrap_text(&text, 10).len(), 4);
    // Truncation likewise: true width keeps all four tokens whole
    // with no ".." marker; the label estimate cuts after the first.
    assert_eq!(one_line_with(&text, 10, &est), text);
    assert_eq!(one_line(&text, 10), format!("{HEART}.."));
}

#[test]
fn wide_word_icon_charged_its_true_width_not_its_label() {
    // `leftside`'s JP label is short (2 columns estimated) but the
    // glyph is wide: with a true charge of 9 the token after a
    // 4-column prefix no longer fits a 10-column line and moves
    // whole to the next line instead of overflowing this one.
    let text = "ABCD{{leftside.png|左}}XY";
    let est = |inner: &str| {
        if inner.starts_with("leftside") {
            9
        } else {
            token_label_cols(inner)
        }
    };
    let lines = wrap_text_with(text, 10, &est);
    assert_eq!(
        lines,
        vec![
            "ABCD".to_string(),
            "{{leftside.png|左}}X".to_string(),
            "Y".to_string()
        ]
    );
    // And one_line keeps the token whole-or-not-at-all.
    assert_eq!(one_line_with(text, 10, &est), "ABCD..");
}
