//! The window itself: always on top and compact mode (R-65), and the global hotkey that
//! shows or hides it from any app (R-66).

use super::App;
use super::widgets::mono;
use crate::history::History;
use eframe::egui::{
    self, Key, Modifiers, Pos2, Rect, RichText, Vec2, ViewportCommand, WindowLevel, pos2, vec2,
};
use global_hotkey::hotkey::{self, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const SIZE_KEY: &str = "window_size";
/// The outer top-left corner, in points.
const POS_KEY: &str = "window_pos";
const MAXIMIZED_KEY: &str = "window_maximized";
/// A saved position outside this range (points, both axes) is ignored. Negative is fine:
/// monitors left of or above the primary have negative coordinates on Windows.
const SANE_POS: RangeInclusive<f32> = -10_000.0..=20_000.0;
/// At least this much of the window's top edge (physical pixels: about a title bar high and
/// wide enough to grab) must be on a monitor, or the window is moved back on screen.
const GRAB_SIZE: [f32; 2] = [100.0, 30.0];
const DEFAULT_SIZE: [f32; 2] = [900.0, 600.0];
const MIN_SIZE: [f32; 2] = [360.0, 240.0];
/// Fits the header row, the input, the result and one more line (fraction or error).
const COMPACT_SIZE: [f32; 2] = [440.0, 170.0];
const COMPACT_MIN_SIZE: [f32; 2] = [300.0, 110.0];
/// Monospace (Hack) glyphs: the bundled proportional font has almost no symbols.
/// A word, like the keypad's "123": "⊤" read as a plain T.
const ON_TOP_ICON: &str = "TOP";
const COMPACT_ICON: &str = "⊟";
const ICON_SIZE: f32 = 14.0;
/// Shown in messages; keep in step with `Hotkey::register`.
const HOTKEY_LABEL: &str = "Win+Alt+C";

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
    hotkey: Option<Hotkey>,
    /// What was last written to the database, so each frame only writes changes.
    saved_size: Option<Vec2>,
    saved_pos: Option<Pos2>,
    saved_maximized: Option<bool>,
}

/// Holding the manager keeps the hotkey registered.
struct Hotkey {
    _manager: GlobalHotKeyManager,
    pressed: Arc<AtomicBool>,
}

impl Hotkey {
    /// Win+Alt+C (D-17). Ctrl+Alt+letter would clash with AltGr, which arrives as Ctrl+Alt on
    /// Windows, and Ctrl+Alt+Space is taken by the Claude desktop app.
    /// Ok(None) on Wayland, where apps can't grab keys (users bind a desktop shortcut).
    /// Err when another app, or another Calc, already holds the key.
    fn register(ctx: &egui::Context) -> Result<Option<Self>, String> {
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return Ok(None);
        }
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let mods = hotkey::Modifiers::META | hotkey::Modifiers::ALT;
        manager
            .register(HotKey::new(Some(mods), hotkey::Code::KeyC))
            .map_err(|_| format!("{HOTKEY_LABEL} is taken by another app: show/hide is off"))?;
        let pressed = Arc::new(AtomicBool::new(false));
        let (flag, ctx) = (pressed.clone(), ctx.clone());
        // Runs on the event loop thread on Windows and on the crate's own thread on X11. The
        // repaint request wakes eframe even while the window is hidden: it then runs only
        // `App::logic`. Nothing polls, so a hidden window stays at 0% CPU.
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                flag.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        }));
        Ok(Some(Self {
            _manager: manager,
            pressed,
        }))
    }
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
            .with_inner_size(saved_size(&state(SIZE_KEY)))
            .with_min_inner_size(MIN_SIZE)
            .with_maximized(state(MAXIMIZED_KEY).as_deref() == Some("1"))
    };
    // Checked against the actual monitors once the window exists (`restore_window`).
    let builder = match state(POS_KEY).as_deref().and_then(saved_pos) {
        Some(pos) => builder.with_position(pos),
        None => builder,
    };
    if state("on_top").as_deref() == Some("1") {
        builder.with_always_on_top()
    } else {
        builder
    }
}

pub(super) fn hide(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
}

fn saved_size(saved: &Option<String>) -> [f32; 2] {
    saved
        .as_deref()
        .and_then(parse_pair)
        .unwrap_or(DEFAULT_SIZE)
}

fn saved_pos(saved: &str) -> Option<Pos2> {
    let [x, y] = parse_pair(saved)?;
    (SANE_POS.contains(&x) && SANE_POS.contains(&y)).then(|| pos2(x, y))
}

fn parse_pair(s: &str) -> Option<[f32; 2]> {
    let (a, b) = s.split_once(',')?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

fn px_rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect::from_min_size(pos2(x as f32, y as f32), vec2(width as f32, height as f32))
}

/// Where to move `window` so the user can see it and grab its title bar, or None if it's fine
/// where it is: mostly on the monitors, with part of its top edge on one. It goes to the
/// monitor it overlaps most, else the primary one, and only as far as needed.
fn move_on_screen(window: Rect, monitors: &[Rect], primary: Option<Rect>) -> Option<Pos2> {
    let overlap = |m: &Rect, r: Rect| {
        if m.intersects(r) {
            m.intersect(r).area()
        } else {
            0.0
        }
    };
    let visible: f32 = monitors.iter().map(|m| overlap(m, window)).sum();
    let top = Rect::from_min_size(window.min, vec2(window.width(), GRAB_SIZE[1]));
    let grab = GRAB_SIZE[0].min(window.width()) * GRAB_SIZE[1];
    let grabbable = monitors.iter().any(|m| overlap(m, top) >= grab);
    if monitors.is_empty() || (grabbable && visible >= window.area() / 2.0) {
        return None;
    }
    let target = monitors
        .iter()
        .copied()
        .filter(|m| overlap(m, window) > 0.0)
        .max_by(|a, b| overlap(a, window).total_cmp(&overlap(b, window)))
        .or(primary)
        .unwrap_or(monitors[0]);
    // A window larger than the monitor keeps its top-left corner on it.
    let clamp = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi.max(lo));
    Some(pos2(
        clamp(window.min.x, target.min.x, target.max.x - window.width()),
        clamp(window.min.y, target.min.y, target.max.y - window.height()),
    ))
}

impl App {
    /// The window was already created as saved (see [`viewport`]): only the fields are read,
    /// and a window left on a monitor that's gone is moved back.
    /// Runs on the event loop thread, which Windows needs for the hotkey.
    pub(super) fn restore_window(&mut self, cc: &eframe::CreationContext<'_>) {
        let ctx = &cc.egui_ctx;
        // Monitors can only be listed once the window exists, which it does now. Before
        // the first frame, so the window never shows up off screen.
        if let Some(window) = cc.winit_window()
            && !window.is_maximized()
            && let Ok(mut pos) = window.outer_position()
        {
            let size = window.outer_size();
            let monitors: Vec<Rect> = window
                .available_monitors()
                .map(|m| {
                    px_rect(
                        m.position().x,
                        m.position().y,
                        m.size().width,
                        m.size().height,
                    )
                })
                .collect();
            let primary = window.primary_monitor().map(|m| {
                px_rect(
                    m.position().x,
                    m.position().y,
                    m.size().width,
                    m.size().height,
                )
            });
            let current = px_rect(pos.x, pos.y, size.width, size.height);
            if let Some(to) = move_on_screen(current, &monitors, primary) {
                // `pos` is winit's own position type, reused so this crate needn't name it.
                (pos.x, pos.y) = (to.x as i32, to.y as i32);
                window.set_outer_position(pos);
            }
        }
        // Said once at startup, and long enough to read: otherwise Esc silently stops hiding.
        self.window.hotkey = Hotkey::register(ctx).unwrap_or_else(|msg| {
            self.toast = Some((msg, ctx.input(|i| i.time) + 6.0));
            None
        });
        let on_top = self.db.state("on_top");
        let on_top = self.check(on_top).flatten().is_some_and(|s| s == "1");
        let compact = self.db.state("compact");
        let compact = self.check(compact).flatten().is_some_and(|s| s == "1");
        self.window.on_top = on_top;
        self.window.applied_on_top = on_top;
        self.window.compact = compact;
        self.window.applied_compact = compact;
    }

    pub(super) fn toggle_on_top(&mut self) {
        self.window.on_top = !self.window.on_top;
        self.save_state("on_top", if self.window.on_top { "1" } else { "0" });
    }

    pub(super) fn set_compact(&mut self, compact: bool) {
        self.window.compact = compact;
        self.save_state("compact", if compact { "1" } else { "0" });
    }

    /// Header buttons, next to the history and keypad toggles.
    pub(super) fn window_buttons(&mut self, ui: &mut egui::Ui) {
        let on_top = egui::Button::new(RichText::new(ON_TOP_ICON).font(mono(12.0)))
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

    /// Esc on empty input hides the window, but only when the hotkey can bring it back.
    pub(super) fn esc_hides(&self) -> bool {
        self.input.is_empty() && self.window.hotkey.is_some()
    }

    /// The hotkey brings the window to the front, or hides it if it already is in front.
    pub(super) fn hotkey_logic(&mut self, ctx: &egui::Context) {
        let Some(hotkey) = &self.window.hotkey else {
            return;
        };
        if !hotkey.pressed.swap(false, Ordering::Relaxed) {
            return;
        }
        let (focused, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.focused == Some(true), v.minimized == Some(true))
        });
        if focused && !minimized {
            hide(ctx);
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        if minimized {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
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
        // Also not while a switch is pending (`apply_window` runs at the end of the frame):
        // leaving compact would otherwise save the compact size as the normal one, then
        // "restore" to it.
        if self.window.compact || self.window.compact != self.window.applied_compact {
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

    /// Save the normal window geometry and the maximized state as they change (R-61).
    pub(super) fn remember_window(&mut self, ctx: &egui::Context) {
        let (inner, outer, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized, v.minimized)
        });
        // Windows parks a minimized window at (-32000, -32000).
        let Some(inner) = inner.filter(|_| minimized != Some(true)) else {
            return;
        };
        let size = inner.size();
        if !self.may_save_window_size(size) {
            return;
        }
        if let Some(maximized) = maximized
            && self.window.saved_maximized != Some(maximized)
        {
            self.window.saved_maximized = Some(maximized);
            self.save_state(MAXIMIZED_KEY, if maximized { "1" } else { "0" });
        }
        // A maximized window has the monitor's geometry: keep the normal one to return to.
        if maximized == Some(true) {
            return;
        }
        if self.window.saved_size != Some(size) {
            self.window.saved_size = Some(size);
            self.save_state(SIZE_KEY, &format!("{},{}", size.x, size.y));
        }
        if let Some(pos) = outer.map(|r| r.min)
            && self.window.saved_pos != Some(pos)
        {
            self.window.saved_pos = Some(pos);
            self.save_state(POS_KEY, &format!("{},{}", pos.x, pos.y));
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
                let saved = self.db.state(SIZE_KEY);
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
        assert_eq!(parse_pair("900,600.5"), Some([900.0, 600.5]));
        assert_eq!(parse_pair("900"), None);
        assert_eq!(parse_pair("a,1"), None);
        assert_eq!(saved_size(&None), DEFAULT_SIZE);
    }

    #[test]
    fn saved_positions_must_be_sane() {
        assert_eq!(saved_pos("100,50"), Some(pos2(100.0, 50.0)));
        assert_eq!(
            saved_pos("-1920,-200"),
            Some(pos2(-1920.0, -200.0)),
            "a monitor left of and above the primary"
        );
        assert_eq!(saved_pos("-32000,-32000"), None, "minimized on Windows");
        assert_eq!(saved_pos("100,1e9"), None);
        assert_eq!(saved_pos("NaN,0"), None);
        assert_eq!(saved_pos("inf,0"), None);
        assert_eq!(saved_pos("100"), None);
    }

    #[test]
    fn windows_are_moved_back_on_screen() {
        let primary = px_rect(0, 0, 1920, 1080);
        let left = px_rect(-2560, -200, 2560, 1440);
        let both = [primary, left];
        let at = |x, y| px_rect(x, y, 800, 600);
        // On a monitor, partly across two, or slightly over an edge: stays.
        assert_eq!(move_on_screen(at(100, 100), &both, Some(primary)), None);
        assert_eq!(move_on_screen(at(-2000, 0), &both, Some(primary)), None);
        assert_eq!(move_on_screen(at(-400, 100), &both, Some(primary)), None);
        assert_eq!(move_on_screen(at(-7, 0), &[primary], Some(primary)), None);
        assert_eq!(move_on_screen(at(1300, 500), &[primary], None), None);
        // The left monitor is gone: onto the primary, which it overlaps most.
        assert_eq!(
            move_on_screen(at(-700, 100), &[primary], Some(primary)),
            Some(pos2(0.0, 100.0))
        );
        // Two thirds off the right edge.
        assert_eq!(
            move_on_screen(at(1500, 700), &[primary], None),
            Some(pos2(1120.0, 480.0))
        );
        // Nowhere near any monitor: the primary, as close as possible to where it was.
        assert_eq!(
            move_on_screen(at(-2000, 300), &[primary], Some(primary)),
            Some(pos2(0.0, 300.0))
        );
        assert_eq!(
            move_on_screen(at(5000, 5000), &both, Some(primary)),
            Some(pos2(1120.0, 480.0))
        );
        assert_eq!(
            move_on_screen(at(5000, 5000), &both, None),
            Some(pos2(1120.0, 480.0)),
            "no primary known: the first monitor"
        );
        // Title bar above the top of the screen, though most of the window shows.
        assert_eq!(
            move_on_screen(at(100, -40), &[primary], Some(primary)),
            Some(pos2(100.0, 0.0))
        );
        // Larger than the monitor: its top-left corner goes on it.
        assert_eq!(
            move_on_screen(px_rect(-3000, 50, 2500, 1200), &[primary], Some(primary)),
            Some(pos2(0.0, 0.0))
        );
        assert_eq!(move_on_screen(at(5000, 5000), &[], None), None);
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
