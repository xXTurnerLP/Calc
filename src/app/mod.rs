//! App state and actions. Drawing lives in the submodules, which can see these private fields.

mod history_panel;
pub mod icon;
mod input;
mod keypad;
mod palette;
mod programmer;
mod theme;
mod undo;
mod vars_panel;
mod widgets;
mod window;
mod worker;

pub use window::viewport;

use crate::engine::{self, AngleUnit, Settings, Value};
use crate::history::{self, History, NewStep, Step};
use eframe::egui::{self, Key, Modifiers};
use std::collections::HashMap;
use std::time::Duration;

const PAGE_SIZE: usize = 64;
/// How long a frame waits for a result before showing "computing…". Almost every result
/// arrives well within this, so the preview updates in the same frame without flicker.
const FAST_RESULT: Duration = Duration::from_millis(15);
/// Below this window width the history side panel would squeeze the centre under ~400 px.
const HISTORY_SIDE_MIN_WINDOW: f32 = 720.0;
/// The centre keeps at least this width before the keypad moves from its side panel to below.
const CENTRE_MIN_WIDTH: f32 = 360.0;
/// Past this the centre column stops growing and centres: a 64-bit BIN row still fits on one
/// line, and labels stay near their values.
const CENTRE_MAX_WIDTH: f32 = 640.0;

pub struct App {
    db: History,
    /// Shown as a banner: history can't be saved, or a database call failed.
    db_warning: Option<String>,
    input: String,
    settings: Settings,
    /// The step new input continues from. Its result is `ans`.
    current: Option<Current>,
    /// The last successful evaluation of the current input. Kept (dimmed) while the input is
    /// incomplete or wrong, so the result never flickers away while typing.
    preview: Option<(Value, String)>,
    error: Option<engine::Error>,
    /// Evaluates the input off the UI thread (R-10).
    worker: worker::Worker,
    /// The worker has the current input and its result isn't in yet. `preview` and `error`
    /// still describe an earlier input.
    evaluating: bool,
    /// Enter was pressed while evaluating: commit as soon as the result arrives. Any newer
    /// evaluation clears it, so a result for other input is never committed.
    commit_when_ready: bool,
    /// Input text the user chose to compute despite its size (R-10). Editing the input ends it.
    compute_anyway: Option<String>,
    /// The variable the current input assigns (`x = …`), stored on commit (R-11).
    assign: Option<String>,
    /// The unit label of the preview (`in MiB`): shown after the number and stored in the
    /// history result text, while the value stays a plain number (R-13).
    unit: Option<&'static str>,
    /// User variables, saved in the `vars` state key so they survive restarts.
    vars: HashMap<String, Value>,
    /// The variables panel is expanded (saved as `vars_open`).
    vars_open: bool,
    history: HistoryView,
    /// Step being shown while walking history with Up/Down (R-48).
    recall: Option<i64>,
    /// The user's choice for the history side panel, used whenever the window is wide enough.
    show_history: bool,
    /// History opened by hand in a window too narrow for the side panel (shown as a bottom
    /// panel instead). Session only: a narrow window starts uncluttered.
    narrow_history: bool,
    /// Whether the window is wide enough for the history side panel, as of this frame.
    history_fits: bool,
    show_keypad: bool,
    /// The FLOAT rows read the value's bits as a float instead of storing the value as one.
    float_bits: bool,
    /// While dragging across the bit grid: the state being painted onto each bit.
    bit_drag: Option<bool>,
    /// Digit grouping in the base rows (R-20).
    grouping: programmer::Grouping,
    /// A base row being typed in (R-25).
    row_edit: Option<programmer::RowEdit>,
    prune: Option<history_panel::PruneDialog>,
    palette: Option<palette::Palette>,
    /// History panel state: the note editor (R-47).
    panel: history_panel::Panel,
    /// A short confirmation like "Copied hex", shown until the given time.
    toast: Option<(String, f64)>,
    /// Set after replacing the input programmatically, so typing continues at the end.
    move_cursor_to_end: bool,
    /// The expression input's char cursor as of the last frame, for undo snapshots.
    cursor: usize,
    undo: undo::Undo,
    window: window::WindowState,
}

struct Current {
    /// None once the step has been pruned: its value still works as `ans`.
    id: Option<i64>,
    full_expr: String,
    value: Value,
}

impl Current {
    fn from_step(step: &Step) -> Option<Self> {
        Some(Self {
            id: Some(step.id),
            full_expr: step.full_expr.clone(),
            value: Value::from_storage(&step.value)?,
        })
    }
}

/// Steps loaded from the database in pages, on demand, so a million-step history costs no
/// more than the rows on screen (R-44).
#[derive(Default)]
struct HistoryView {
    /// Rows in the list: all steps, or the search matches.
    count: usize,
    total: usize,
    /// The history search text (R-46), and the ids of the matching steps once it has run.
    filter: String,
    matches: Option<Vec<i64>>,
    pages: HashMap<usize, Vec<Step>>,
}

impl HistoryView {
    fn reload(&mut self, db: &History) -> history::Result<()> {
        self.pages.clear();
        self.total = db.count()?;
        self.count = self.matches.as_ref().map_or(self.total, Vec::len);
        Ok(())
    }

    fn row(&mut self, db: &History, i: usize) -> history::Result<Option<&Step>> {
        let page = i / PAGE_SIZE;
        if let std::collections::hash_map::Entry::Vacant(e) = self.pages.entry(page) {
            let start = page * PAGE_SIZE;
            e.insert(match &self.matches {
                Some(ids) => {
                    db.steps(&ids[start.min(ids.len())..(start + PAGE_SIZE).min(ids.len())])?
                }
                None => db.page(start, PAGE_SIZE)?,
            });
        }
        Ok(self.pages[&page].get(i % PAGE_SIZE))
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, db: History, db_warning: Option<String>) -> Self {
        theme::apply(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let mut app = Self {
            db,
            db_warning,
            input: String::new(),
            settings: Settings::default(),
            current: None,
            preview: None,
            error: None,
            worker: worker::Worker::spawn(move || ctx.request_repaint()),
            evaluating: false,
            commit_when_ready: false,
            compute_anyway: None,
            assign: None,
            unit: None,
            vars: HashMap::new(),
            vars_open: true,
            history: HistoryView::default(),
            recall: None,
            show_history: true,
            narrow_history: false,
            history_fits: true,
            show_keypad: true,
            float_bits: false,
            bit_drag: None,
            grouping: programmer::Grouping::default(),
            row_edit: None,
            prune: None,
            palette: None,
            panel: history_panel::Panel::default(),
            toast: None,
            move_cursor_to_end: true,
            cursor: 0,
            undo: undo::Undo::default(),
            window: window::WindowState::default(),
        };
        app.restore();
        app.restore_window(cc);
        app.evaluate();
        app
    }

    /// Pick up where the last session left off (R-61).
    fn restore(&mut self) {
        let input = self.db.state("input");
        if let Some(input) = self.check(input).flatten() {
            self.input = input;
        }
        let angle = self.db.state("angle");
        if let Some(angle) = self.check(angle).flatten() {
            self.settings.angle = history::angle_from_str(&angle);
        }
        let shown = self.db.state("show_history");
        if let Some(shown) = self.check(shown).flatten() {
            self.show_history = shown != "0";
        }
        let keypad = self.db.state("show_keypad");
        if let Some(keypad) = self.check(keypad).flatten() {
            self.show_keypad = keypad != "0";
        }
        let bits = self.db.state("word_bits");
        if let Some(bits) = self.check(bits).flatten().and_then(|b| b.parse().ok())
            && programmer::WORD_SIZES.contains(&bits)
        {
            self.settings.word_bits = bits;
        }
        let signed = self.db.state("signed");
        if let Some(signed) = self.check(signed).flatten() {
            self.settings.signed = signed != "0";
        }
        let wrap = self.db.state("wrap");
        if let Some(wrap) = self.check(wrap).flatten() {
            self.settings.wrap = wrap != "0";
        }
        let digits = self.db.state("digits");
        if let Some(digits) = self.check(digits).flatten().and_then(|d| d.parse().ok()) {
            self.settings.digits = digits;
        }
        let grouping = self.db.state("grouping");
        if let Some(grouping) = self.check(grouping).flatten() {
            self.grouping = programmer::Grouping::from_state(&grouping);
        }
        let vars = self.db.state("vars");
        if let Some(vars) = self.check(vars).flatten() {
            self.vars = vars
                .lines()
                .filter_map(|line| {
                    let (name, value) = line.split_once('=')?;
                    Some((name.to_string(), Value::from_storage(value)?))
                })
                .collect();
        }
        let vars_open = self.db.state("vars_open");
        if let Some(open) = self.check(vars_open).flatten() {
            self.vars_open = open != "0";
        }
        let saved = self.saved_current();
        self.current = saved.or_else(|| {
            let last = self.db.last();
            self.check(last)
                .flatten()
                .as_ref()
                .and_then(Current::from_step)
        });
        self.reload_history();
    }

    /// The current value is stored itself, not just its step id: the step may be pruned.
    fn saved_current(&mut self) -> Option<Current> {
        let value = self.db.state("ans_value");
        let value = Value::from_storage(&self.check(value).flatten()?)?;
        let expr = self.db.state("ans_expr");
        let full_expr = self.check(expr).flatten().unwrap_or_default();
        let id = self.db.state("current");
        let id = self.check(id).flatten().and_then(|s| s.parse::<i64>().ok());
        let id = id.filter(|&id| matches!(self.db.get(id), Ok(Some(_))));
        Some(Current {
            id,
            full_expr,
            value,
        })
    }

    /// Keep the app running on a database error, but say so.
    fn check<T>(&mut self, r: history::Result<T>) -> Option<T> {
        r.map_err(|e| self.db_warning = Some(format!("History error: {e}")))
            .ok()
    }

    fn reload_history(&mut self) {
        let r = self.history.reload(&self.db);
        self.check(r);
        // New, deleted or edited steps can change what matches (R-46).
        if !self.history.filter.is_empty() {
            self.search_history();
        }
    }

    fn save_state(&mut self, key: &str, value: &str) {
        let r = self.db.set_state(key, value);
        self.check(r);
    }

    fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time) + 1.5));
    }

    fn copy(&mut self, ctx: &egui::Context, text: &str, what: &str) {
        ctx.copy_text(text.to_string());
        self.toast(ctx, format!("Copied {what}"));
    }

    /// Replace the input programmatically. Every such change is one undo step (R-67).
    fn set_input(&mut self, text: String) {
        if text != self.input {
            let before = undo::Snapshot {
                text: std::mem::replace(&mut self.input, text),
                cursor: self.cursor,
            };
            self.undo.push(before);
        }
        self.input_changed();
    }

    /// Ctrl+Z / Ctrl+Y on the expression input (R-67).
    fn undo(&mut self, ctx: &egui::Context, redo: bool) {
        let current = undo::Snapshot {
            text: self.input.clone(),
            cursor: self.cursor,
        };
        let state = if redo {
            self.undo.redo(current)
        } else {
            self.undo.undo(current)
        };
        let Some(state) = state else {
            return;
        };
        self.recall = None;
        self.input = state.text;
        self.input_changed();
        self.set_cursor(ctx, state.cursor);
    }

    fn input_changed(&mut self) {
        let input = self.input.clone();
        self.save_state("input", &input);
        self.evaluate();
    }

    fn evaluate(&mut self) {
        self.commit_when_ready = false;
        if self.input.trim().is_empty() {
            self.worker.cancel();
            self.evaluating = false;
            self.preview = None;
            self.error = None;
            return;
        }
        let mut steps = HashMap::new();
        for id in engine::step_refs(&self.input) {
            let step = self.db.get(id);
            if let Some(v) = self
                .check(step)
                .flatten()
                .and_then(|s| Value::from_storage(&s.value))
            {
                steps.insert(id, v);
            }
        }
        let ans = self.current.as_ref().map(|c| c.value.clone());
        let mut settings = self.settings.clone();
        if self.compute_anyway.as_ref() == Some(&self.input) {
            settings.max_bits = engine::MAX_BITS_CONFIRMED;
        } else {
            self.compute_anyway = None;
        }
        self.worker.request(worker::Request {
            input: self.input.clone(),
            ans,
            vars: self.vars.clone(),
            steps,
            settings,
        });
        self.evaluating = true;
        self.take_result(FAST_RESULT);
    }

    /// The current input's result would be huge: about this many digits (R-10).
    fn too_large(&self) -> Option<u64> {
        let e = self.error.as_ref().filter(|_| !self.evaluating)?;
        e.too_large
    }

    /// Evaluate the current input despite its size, and commit it when done if `commit` (R-10).
    /// Enter, or the keypad's "=": commit, or on a huge-result prompt compute anyway and then
    /// commit (R-10).
    fn enter(&mut self) {
        if self.too_large().is_some() {
            self.compute_anyway(true);
        } else {
            self.commit();
        }
    }

    fn compute_anyway(&mut self, commit: bool) {
        if self.too_large().is_none() {
            return;
        }
        self.compute_anyway = Some(self.input.clone());
        self.evaluate();
        if commit {
            self.commit();
        }
    }

    /// Stop the evaluation in progress, keeping the input.
    fn stop(&mut self) {
        self.worker.cancel();
        self.evaluating = false;
        self.commit_when_ready = false;
        self.compute_anyway = None;
        self.error = Some(engine::Error {
            msg: "stopped: edit the input to try again".into(),
            span: 0..0,
            too_large: None,
        });
    }

    /// Apply the worker's result for the current input if it arrives within `wait`.
    fn take_result(&mut self, wait: Duration) {
        // Polled even when idle, so a superseded thread's reply is dropped as soon as it ends.
        let wait = if self.evaluating {
            wait
        } else {
            Duration::ZERO
        };
        let Some(outcome) = self.worker.result(wait) else {
            return;
        };
        self.evaluating = false;
        match outcome {
            Ok(done) => {
                self.preview = Some((done.value, done.text));
                self.assign = done.assign;
                self.unit = done.unit;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        if std::mem::take(&mut self.commit_when_ready) {
            self.commit();
        }
    }

    fn commit(&mut self) {
        if self.evaluating {
            self.commit_when_ready = true;
            return;
        }
        if self.error.is_some() {
            return;
        }
        let Some((value, text)) = self.preview.take() else {
            return;
        };
        let expr = self.input.trim().to_string();
        let full_expr = self
            .current
            .as_ref()
            .and_then(|c| engine::expand_ans(&expr, &c.full_expr))
            .unwrap_or_else(|| expr.clone());
        // The worker's text of an exact integer is its numerator: reusing it saves writing out a
        // huge result again on the UI thread (R-10).
        let stored = match &value {
            Value::Exact(r) if r.is_int() => format!("{text}/1"),
            _ => value.to_storage(),
        };
        let result = match self.unit {
            Some(unit) => format!("{text} {unit}"),
            None => text.clone(),
        };
        let id = self.db.append(&NewStep {
            parent: self.current.as_ref().and_then(|c| c.id),
            expr: &expr,
            full_expr: &full_expr,
            result: &result,
            value: &stored,
            angle: self.settings.angle,
            word_bits: self.settings.word_bits,
            signed: self.settings.signed,
            wrap: self.settings.wrap,
        });
        let Some(id) = self.check(id) else {
            // Not saved: keep the input and preview so nothing is lost.
            self.preview = Some((value, text));
            return;
        };
        if let Some(name) = self.assign.take() {
            self.vars.insert(name, value.clone());
            self.save_vars();
        }
        self.set_current(
            Current {
                id: Some(id),
                full_expr,
                value,
            },
            &stored,
        );
        self.reload_history();
        self.recall = None;
        self.set_input(String::new());
    }

    fn save_vars(&mut self) {
        let mut saved: Vec<_> = self
            .vars
            .iter()
            .map(|(name, v)| format!("{name}={}", v.to_storage()))
            .collect();
        saved.sort();
        self.save_state("vars", &saved.join("\n"));
    }

    /// `stored` is the value in storage form, which callers already have: writing out a huge
    /// value again would stall the UI (R-10).
    fn set_current(&mut self, current: Current, stored: &str) {
        let id = current.id.map(|id| id.to_string()).unwrap_or_default();
        self.save_state("current", &id);
        self.save_state("ans_expr", &current.full_expr);
        self.save_state("ans_value", stored);
        self.current = Some(current);
    }

    /// Continue from an older step: the next commit branches off it (R-42).
    fn continue_from(&mut self, step: &Step) {
        if let Some(current) = Current::from_step(step) {
            self.set_current(current, &step.value);
            self.evaluate();
        }
    }

    /// Load a step's expression for editing, in the same context it was evaluated in: continue
    /// from its parent, so the edit becomes a sibling branch. If the parent is gone, the full
    /// expression stands on its own.
    fn edit_step(&mut self, step: &Step) {
        let parent = step.parent.map(|id| self.db.get(id));
        let parent = parent.and_then(|r| self.check(r)).flatten();
        match parent {
            Some(parent) if step.expr != step.full_expr => {
                self.continue_from(&parent);
                self.set_input(step.expr.clone());
            }
            _ => self.set_input(step.full_expr.clone()),
        }
        // The settings it was evaluated with, saved like the toggles that set them (R-40).
        self.settings.angle = step.angle;
        self.settings.word_bits = step.word_bits;
        self.settings.signed = step.signed;
        self.settings.wrap = step.wrap;
        self.save_state("angle", history::angle_str(step.angle));
        self.save_state("word_bits", &step.word_bits.to_string());
        self.save_state("signed", if step.signed { "1" } else { "0" });
        self.save_state("wrap", if step.wrap { "1" } else { "0" });
        self.evaluate();
        self.move_cursor_to_end = true;
    }

    /// Up/Down on empty input walk through earlier expressions, like a shell (R-48).
    fn recall(&mut self, older: bool) {
        if self.recall.is_none() && !older {
            return;
        }
        // By step id, not list row: unaffected by the history search filter.
        let step = self.db.adjacent(self.recall, older);
        let Some(step) = self.check(step) else {
            return;
        };
        let text = match step {
            Some(step) => {
                self.recall = Some(step.id);
                step.expr
            }
            // Already at the oldest: stay there.
            None if older => return,
            None => {
                self.recall = None;
                String::new()
            }
        };
        self.set_input(text);
        self.move_cursor_to_end = true;
    }

    /// Significant digits for rounded results (R-04), in the order a click steps through them.
    const PRECISIONS: [usize; 6] = [16, 32, 64, 128, 256, 1000];

    fn cycle_precision(&mut self, ctx: &egui::Context) {
        let next = Self::PRECISIONS
            .into_iter()
            .find(|&d| d > self.settings.digits)
            .unwrap_or(Self::PRECISIONS[0]);
        self.settings.digits = next;
        self.save_state("digits", &next.to_string());
        self.evaluate();
        self.toast(ctx, format!("Rounded results: {next} significant digits"));
    }

    fn cycle_angle(&mut self) {
        self.settings.angle = match self.settings.angle {
            AngleUnit::Deg => AngleUnit::Rad,
            AngleUnit::Rad => AngleUnit::Grad,
            AngleUnit::Grad => AngleUnit::Deg,
        };
        self.save_state("angle", history::angle_str(self.settings.angle));
        self.evaluate();
    }

    /// Ctrl+H toggles what's on screen: the remembered side panel when it fits, otherwise a
    /// bottom panel for this session only, so a narrow window never changes the saved choice.
    fn toggle_history(&mut self) {
        if self.window.compact {
            self.set_compact(false);
        } else if self.history_fits {
            self.show_history = !self.show_history;
            self.save_state("show_history", if self.show_history { "1" } else { "0" });
        } else {
            self.narrow_history = !self.narrow_history;
        }
    }

    fn history_shown(&self) -> bool {
        if self.history_fits {
            self.show_history
        } else {
            self.narrow_history
        }
    }

    fn toggle_keypad(&mut self) {
        if self.window.compact {
            return self.set_compact(false);
        }
        self.show_keypad = !self.show_keypad;
        self.save_state("show_keypad", if self.show_keypad { "1" } else { "0" });
    }

    /// Global shortcuts. Keys the text field would otherwise act on are consumed here.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use programmer::Base;
        // A base row's field takes Enter and Esc itself (R-25). Compact mode doesn't show it.
        let editing_row = self.row_edit.is_some() && !self.window.compact;
        let dialog_open = self.prune.is_some()
            || self.palette.is_some()
            || self.panel.note.is_some()
            || self.panel.delete.is_some()
            || editing_row;
        let searching = history_panel::search_focused(ctx) || self.panel.had_focus;
        let browsing = !searching && (self.input.is_empty() || self.recall.is_some());
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut copy_base = None;
        let mut word_bits = None;
        let (mut undo, mut redo, mut ctrl_k) = (false, false, false);
        let ctrl_enter =
            !dialog_open && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let (enter, escape, alt_a, alt_s, alt_k, ctrl_h, ctrl_f, up, down) = ctx.input_mut(|i| {
            // Consumed before the text field sees them, so egui's own undo never runs: it
            // misses programmatic changes. Ctrl+Z also matches Ctrl+Shift+Z, so redo goes first.
            // Not while searching: there Ctrl+Z belongs to the search box.
            if !dialog_open && !searching {
                redo =
                    i.consume_key(ctrl_shift, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y);
                undo = i.consume_key(Modifiers::COMMAND, Key::Z);
            }
            for (key, base) in [
                (Key::H, Base::Hex),
                (Key::D, Base::Dec),
                (Key::O, Base::Oct),
                (Key::B, Base::Bin),
            ] {
                if i.consume_key(ctrl_shift, key) {
                    copy_base = Some(base);
                }
            }
            // Alt shortcuts, with the character each one would also type on Windows.
            let alt = |i: &mut egui::InputState, key: Key, ch: &str| {
                let hit = i.consume_key(Modifiers::ALT, key);
                if hit {
                    i.events.retain(
                        |e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case(ch)),
                    );
                }
                hit
            };
            for ((key, ch), bits) in [
                (Key::Num1, "1"),
                (Key::Num2, "2"),
                (Key::Num3, "3"),
                (Key::Num4, "4"),
            ]
            .into_iter()
            .zip(programmer::WORD_SIZES)
            {
                if alt(i, key, ch) {
                    word_bits = Some(bits);
                }
            }
            let alt_a = alt(i, Key::A, "a");
            let alt_s = alt(i, Key::S, "s");
            let alt_k = alt(i, Key::K, "k");
            if self.prune.is_none() {
                ctrl_k = i.consume_key(Modifiers::COMMAND, Key::K);
            }
            // If Alt is still held, any text is a stray from an Alt shortcut. AltGr arrives as
            // Ctrl+Alt and must keep typing (it's how many layouts type @ { } [ ]).
            if i.modifiers.alt && !i.modifiers.ctrl {
                i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
            }
            (
                // Consumed so the text field never sees Enter: it would drop focus, and a key
                // typed in the same frame (fast typing right after Enter) would be lost.
                !dialog_open && i.consume_key(Modifiers::NONE, Key::Enter),
                !dialog_open && i.consume_key(Modifiers::NONE, Key::Escape),
                alt_a,
                alt_s,
                alt_k,
                i.consume_key(Modifiers::COMMAND, Key::H),
                !dialog_open && i.consume_key(Modifiers::COMMAND, Key::F),
                !dialog_open && browsing && i.consume_key(Modifiers::NONE, Key::ArrowUp),
                !dialog_open && browsing && i.consume_key(Modifiers::NONE, Key::ArrowDown),
            )
        });
        if ctrl_k {
            self.toggle_palette(ctx);
        }
        if undo || redo {
            self.undo(ctx, redo);
        }
        if searching && (enter || escape) {
            self.end_search(ctx, escape);
        } else if ctrl_enter {
            self.compute_anyway(false);
        } else if enter {
            self.enter();
        } else if escape && !self.panel.selected.is_empty() {
            self.clear_selection();
        } else if escape && self.esc_hides() {
            window::hide(ctx);
        } else if escape {
            self.recall = None;
            self.set_input(String::new());
        }
        if alt_a {
            self.cycle_angle();
        }
        if alt_s {
            self.toggle_signed();
        }
        if let Some(bits) = word_bits {
            self.set_word_bits(bits);
        }
        if let Some(base) = copy_base {
            self.copy_base(ctx, base);
        }
        if ctrl_h {
            self.toggle_history();
        }
        if ctrl_f {
            if !self.history_shown() {
                self.toggle_history();
            }
            history_panel::focus_search(ctx);
        }
        if alt_k {
            self.toggle_keypad();
        }
        if up || down {
            self.recall(up);
        }
    }
}

impl App {
    /// The central column: the toolbar, then one card per group.
    fn centre(&mut self, ui: &mut egui::Ui, keypad_side: bool) {
        ui.spacing_mut().item_spacing.y = theme::M;
        self.toolbar(ui);
        theme::card(ui, |ui| self.input_area(ui));
        theme::card(ui, |ui| self.programmer_panel(ui));
        theme::card(ui, |ui| self.float_section(ui));
        if self.show_keypad && !keypad_side {
            theme::card(ui, |ui| self.keypad(ui));
        }
        theme::card(ui, |ui| self.vars_panel(ui));
    }
}

impl eframe::App for App {
    /// Also runs while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.hotkey_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_result(Duration::ZERO);
        self.history_fits = ctx.content_rect().width() >= HISTORY_SIDE_MIN_WINDOW;
        if self.history_fits {
            self.narrow_history = false;
        }
        self.shortcuts(&ctx);
        self.window_shortcuts(&ctx);
        self.remember_window(&ctx);

        if let Some(warning) = &self.db_warning {
            egui::Panel::top("warning").show(ui, |ui| {
                ui.label(egui::RichText::new(warning).color(theme::WARN));
            });
        }
        if self.window.compact {
            self.compact_ui(ui);
            self.draw_toast(&ctx);
            self.apply_window(&ctx);
            return;
        }
        // R-62: wide windows put history | centre | keypad side by side. As the window narrows,
        // the keypad moves below the programmer panel first, then history leaves the side and
        // only opens (Ctrl+H) as a bottom panel.
        if self.history_fits && self.show_history {
            egui::Panel::left("history")
                .frame(theme::side_frame())
                .resizable(true)
                .default_size(320.0)
                .min_size(200.0)
                .show(ui, |ui| self.history_panel(ui));
        }
        let keypad_side = ui.available_width() >= CENTRE_MIN_WIDTH + keypad::SIDE_WIDTH;
        if self.show_keypad && keypad_side {
            // Fixed width: extra room goes to the centre, where the bit grid can use it.
            egui::Panel::right("keypad")
                .frame(theme::side_frame())
                .exact_size(keypad::SIDE_WIDTH)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.keypad(ui));
                });
        }
        if !self.history_fits && self.narrow_history {
            let height = ctx.content_rect().height();
            egui::Panel::bottom("history-narrow")
                .frame(theme::side_frame())
                .resizable(true)
                .default_size(height * 0.45)
                .min_size(100.0)
                .show(ui, |ui| self.history_panel(ui));
        }
        egui::CentralPanel::default()
            .frame(theme::central_frame())
            .show(ui, |ui| {
                let width = ui.available_width();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Keep the content clear of the (floating) scroll bar, so right-aligned
                        // results don't sit under it. On a wide window the column stays a
                        // readable width and centres, instead of stretching labels and values
                        // to opposite edges.
                        let bar = ui.spacing().scroll;
                        let room = width - bar.bar_width - bar.bar_outer_margin - 2.0;
                        let column = room.min(CENTRE_MAX_WIDTH);
                        ui.horizontal_top(|ui| {
                            ui.add_space(((room - column) / 2.0).floor());
                            ui.vertical(|ui| {
                                ui.set_width(column);
                                self.centre(ui, keypad_side);
                            });
                        });
                    });
            });
        self.prune_dialog(&ctx);
        self.delete_dialog(&ctx);
        self.palette_dialog(&ctx);
        self.note_dialog(&ctx);
        self.draw_toast(&ctx);
        self.panel.had_focus = history_panel::search_focused(&ctx);
        self.apply_window(&ctx);
    }
}
