//! The window itself: always on top (R-65).

use super::App;
use super::widgets::mono;
use crate::history::History;
use eframe::egui::{self, Key, Modifiers, RichText, ViewportCommand, WindowLevel};

const DEFAULT_SIZE: [f32; 2] = [900.0, 600.0];
const MIN_SIZE: [f32; 2] = [360.0, 240.0];
/// Monospace (Hack) glyphs: the bundled proportional font has almost no symbols.
const ON_TOP_ICON: &str = "⊤";
const ICON_SIZE: f32 = 14.0;

/// Window state the app changes. Toggles only change the fields; `apply_window` turns any
/// difference from what the OS window has into viewport commands, once per frame.
#[derive(Default)]
pub struct WindowState {
    pub on_top: bool,
    applied_on_top: bool,
}

/// The startup window, as the last session left it (R-61).
pub fn viewport(db: &History) -> egui::ViewportBuilder {
    let state = |key| db.state(key).ok().flatten();
    let size = state(super::WINDOW_SIZE_KEY)
        .and_then(|s| parse_size(&s))
        .unwrap_or(DEFAULT_SIZE);
    let builder = egui::ViewportBuilder::default()
        .with_title("Calc")
        .with_inner_size(size)
        .with_min_inner_size(MIN_SIZE);
    if state("on_top").as_deref() == Some("1") {
        builder.with_always_on_top()
    } else {
        builder
    }
}

fn parse_size(s: &str) -> Option<[f32; 2]> {
    let (w, h) = s.split_once(',')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

impl App {
    /// The window was already created as saved (see [`viewport`]): only the fields are read.
    pub(super) fn restore_window(&mut self) {
        let on_top = self.db.state("on_top");
        let on_top = self.check(on_top).flatten().is_some_and(|s| s == "1");
        self.window.on_top = on_top;
        self.window.applied_on_top = on_top;
    }

    fn toggle_on_top(&mut self) {
        self.window.on_top = !self.window.on_top;
        self.save_state("on_top", if self.window.on_top { "1" } else { "0" });
    }

    /// Header buttons, next to the history and keypad toggles.
    pub(super) fn window_buttons(&mut self, ui: &mut egui::Ui) {
        let on_top = egui::Button::new(RichText::new(ON_TOP_ICON).font(mono(ICON_SIZE)))
            .selected(self.window.on_top);
        if ui
            .add(on_top)
            .on_hover_text("Always on top (Ctrl+T)")
            .clicked()
        {
            self.toggle_on_top();
        }
    }

    /// Run before the input line is drawn, so it never sees these keys.
    pub(super) fn window_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            self.toggle_on_top();
        }
    }

    pub(super) fn apply_window(&mut self, ctx: &egui::Context) {
        let w = &mut self.window;
        if w.on_top != w.applied_on_top {
            w.applied_on_top = w.on_top;
            let level = if w.on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("900,600.5"), Some([900.0, 600.5]));
        assert_eq!(parse_size("900"), None);
        assert_eq!(parse_size("a,1"), None);
    }

    #[test]
    fn icons_have_glyphs() {
        use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        assert!(fonts.has_glyphs(&mono(ICON_SIZE), ON_TOP_ICON));
    }
}
