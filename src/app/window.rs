//! The window itself: always on top and compact mode (R-65).

use super::App;
use super::widgets::mono;
use crate::history::History;
use eframe::egui::{self, Key, Modifiers, RichText, Vec2, ViewportCommand, WindowLevel};

const DEFAULT_SIZE: [f32; 2] = [900.0, 600.0];
const MIN_SIZE: [f32; 2] = [360.0, 240.0];
/// Fits the header row, the input, the result and one more line (fraction or error).
const COMPACT_SIZE: [f32; 2] = [440.0, 170.0];
const COMPACT_MIN_SIZE: [f32; 2] = [300.0, 110.0];
/// Monospace (Hack) glyphs: the bundled proportional font has almost no symbols.
const ON_TOP_ICON: &str = "⊤";
const COMPACT_ICON: &str = "⊟";
const ICON_SIZE: f32 = 14.0;

/// Window state the app changes. Toggles only change the fields; `apply_window` turns any
/// difference from what the OS window has into viewport commands, once per frame.
#[derive(Default)]
pub struct WindowState {
    pub on_top: bool,
    pub compact: bool,
    applied_on_top: bool,
    applied_compact: bool,
    /// The normal size asked for on leaving compact mode. Until the window reports it, the
    /// size isn't saved: a frame may still show the compact size (resizing is async on X11).
    restoring: Option<Vec2>,
}

/// The startup window, as the last session left it (R-61).
pub fn viewport(db: &History) -> egui::ViewportBuilder {
    let state = |key| db.state(key).ok().flatten();
    let builder = egui::ViewportBuilder::default().with_title("Calc");
    let builder = if state("compact").as_deref() == Some("1") {
        builder
            .with_inner_size(COMPACT_SIZE)
            .with_min_inner_size(COMPACT_MIN_SIZE)
    } else {
        builder
            .with_inner_size(saved_size(&state(super::WINDOW_SIZE_KEY)))
            .with_min_inner_size(MIN_SIZE)
    };
    if state("on_top").as_deref() == Some("1") {
        builder.with_always_on_top()
    } else {
        builder
    }
}

fn saved_size(saved: &Option<String>) -> [f32; 2] {
    saved
        .as_deref()
        .and_then(parse_size)
        .unwrap_or(DEFAULT_SIZE)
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
        let compact = self.db.state("compact");
        let compact = self.check(compact).flatten().is_some_and(|s| s == "1");
        self.window.on_top = on_top;
        self.window.applied_on_top = on_top;
        self.window.compact = compact;
        self.window.applied_compact = compact;
    }

    fn toggle_on_top(&mut self) {
        self.window.on_top = !self.window.on_top;
        self.save_state("on_top", if self.window.on_top { "1" } else { "0" });
    }

    pub(super) fn set_compact(&mut self, compact: bool) {
        self.window.compact = compact;
        self.save_state("compact", if compact { "1" } else { "0" });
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
        let compact = egui::Button::new(RichText::new(COMPACT_ICON).font(mono(ICON_SIZE)))
            .selected(self.window.compact);
        let tip = "Compact: input and result only (Alt+C)";
        if ui.add(compact).on_hover_text(tip).clicked() {
            self.set_compact(!self.window.compact);
        }
    }

    /// Run before the input line is drawn, so it never sees these keys.
    pub(super) fn window_shortcuts(&mut self, ctx: &egui::Context) {
        let (ctrl_t, alt_c) = ctx.input_mut(|i| {
            let alt_c = i.consume_key(Modifiers::ALT, Key::C);
            if alt_c {
                // On Windows, Alt+C also types "c".
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("c")));
            }
            (i.consume_key(Modifiers::COMMAND, Key::T), alt_c)
        });
        if ctrl_t {
            self.toggle_on_top();
        }
        if alt_c {
            self.set_compact(!self.window.compact);
        }
    }

    /// Compact mode: the input line and result, nothing else.
    pub(super) fn compact_ui(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let width = ui.available_width();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let bar = ui.spacing().scroll;
                    ui.set_max_width(width - bar.bar_width - bar.bar_outer_margin - 2.0);
                    self.input_area(ui);
                });
        });
    }

    /// While compact, or until the restored normal size shows up, the window size isn't saved.
    pub(super) fn may_save_window_size(&mut self, size: Vec2) -> bool {
        if self.window.compact {
            return false;
        }
        match self.window.restoring {
            Some(target) if (target - size).length() > 2.0 => false,
            _ => {
                self.window.restoring = None;
                true
            }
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
        if w.compact != w.applied_compact {
            w.applied_compact = w.compact;
            if w.compact {
                // A maximized window would restore itself over the new size.
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(COMPACT_MIN_SIZE.into()));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(COMPACT_SIZE.into()));
            } else {
                // The normal size was saved before entering compact mode, and not since.
                let saved = self.db.state(super::WINDOW_SIZE_KEY);
                let size = Vec2::from(saved_size(&self.check(saved).flatten()));
                self.window.restoring = Some(size);
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE.into()));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            }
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
        assert_eq!(saved_size(&None), DEFAULT_SIZE);
    }

    #[test]
    fn icons_have_glyphs() {
        use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        for icon in [ON_TOP_ICON, COMPACT_ICON] {
            assert!(fonts.has_glyphs(&mono(ICON_SIZE), icon), "no glyph: {icon}");
        }
    }
}
