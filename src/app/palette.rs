//! The command palette (R-64): Ctrl+K, type to filter every action, function and constant,
//! Enter runs. The expression input keeps its text and cursor throughout.

use super::App;
use super::programmer::Base;
use super::theme::*;
use super::widgets::mono;
use crate::engine::FUNCTIONS;
use crate::history::Export;
use eframe::egui::{self, Key, Modifiers, Sense};

const ROW_HEIGHT: f32 = 26.0;
const LIST_HEIGHT: f32 = 340.0;

#[derive(Clone)]
pub enum Command {
    ToggleHistory,
    ToggleKeypad,
    CycleAngle,
    WordBits(u32),
    ToggleSigned,
    ToggleWrap,
    CopyResult,
    CopyBase(Base),
    EditBase(Base),
    CycleRadixGroups,
    CycleDecSep,
    CyclePrecision,
    ClearInput,
    Undo,
    Redo,
    Prune,
    ToggleOnTop,
    ToggleCompact,
    SearchHistory,
    Export(Export),
    /// Insert `name(` at the cursor, wrapping a selection.
    InsertFunction(&'static str),
    InsertConstant(&'static str),
    InsertVariable(String),
    DeleteVariable(String),
}

struct Entry {
    command: Command,
    name: String,
    desc: String,
    key: &'static str,
}

#[derive(Default)]
pub struct Palette {
    query: String,
    /// Index into the filtered list.
    selected: usize,
}

const WORD: &str = "Word size for the bases, bit grid and bit functions";

/// (command, name, description, shortcut)
#[rustfmt::skip]
const ACTIONS: &[(Command, &str, &str, &str)] = &[
    (Command::ToggleHistory, "Toggle history", "Show or hide the history panel", "Ctrl+H"),
    (Command::ToggleKeypad, "Toggle keypad", "Show or hide the keypad", "Alt+K"),
    (Command::CycleAngle, "Cycle angle unit", "Degrees, radians, gradians", "Alt+A"),
    (Command::WordBits(8), "Word size 8", WORD, "Alt+1"),
    (Command::WordBits(16), "Word size 16", WORD, "Alt+2"),
    (Command::WordBits(32), "Word size 32", WORD, "Alt+3"),
    (Command::WordBits(64), "Word size 64", WORD, "Alt+4"),
    (Command::ToggleSigned, "Toggle signed", "Read words as signed or unsigned", "Alt+S"),
    (Command::ToggleWrap, "Toggle wrap", "Wrap integer results to the word size", ""),
    (Command::CopyResult, "Copy result", "Every digit of the result", "Ctrl+C"),
    (Command::CopyBase(Base::Hex), "Copy as hex", "The value as a hex literal", "Ctrl+Shift+H"),
    (Command::CopyBase(Base::Dec), "Copy as dec", "The value in the word view", "Ctrl+Shift+D"),
    (Command::CopyBase(Base::Oct), "Copy as oct", "The value as an octal literal", "Ctrl+Shift+O"),
    (Command::CopyBase(Base::Bin), "Copy as bin", "The value as a binary literal", "Ctrl+Shift+B"),
    (Command::EditBase(Base::Hex), "Edit hex row", "Type a hex value; the input follows", ""),
    (Command::EditBase(Base::Dec), "Edit dec row", "Type a decimal value; the input follows", ""),
    (Command::EditBase(Base::Oct), "Edit oct row", "Type an octal value; the input follows", ""),
    (Command::EditBase(Base::Bin), "Edit bin row", "Type a binary value; the input follows", ""),
    (Command::CycleRadixGroups, "Cycle hex/bin grouping", "Groups of 4 digits, bytes, none", ""),
    (Command::CycleDecSep, "Cycle decimal separator", "1,000  1_000  1 000  1000", ""),
    (Command::CyclePrecision, "Cycle precision", "Digits of rounded results: 16 … 1000", ""),
    (Command::ClearInput, "Clear input", "Empty the expression line", "Esc"),
    (Command::Undo, "Undo", "Undo the last input edit", "Ctrl+Z"),
    (Command::Redo, "Redo", "Redo an undone input edit", "Ctrl+Y"),
    (Command::Prune, "Prune history…", "Delete old steps to save space", ""),
    (Command::SearchHistory, "Search history", "Filter history by expression, result or note", "Ctrl+F"),
    (Command::Export(Export::Csv), "Export history as CSV", "Every step, to Documents", ""),
    (Command::Export(Export::Json), "Export history as JSON", "Every step, to Documents", ""),
    (Command::ToggleOnTop, "Toggle always on top", "Keep the window above other apps", "Ctrl+T"),
    (Command::ToggleCompact, "Toggle compact mode", "Input and result only", "Alt+C"),
];

const CONSTANTS: &[(&str, &str)] = &[
    ("pi", "3.14159…, the circle constant"),
    ("e", "2.71828…, Euler's number"),
    ("tau", "6.28318…, 2 pi"),
];

/// Actions first, then the user's variables, functions and constants: the order shown for an
/// empty query. `vars` is (name, value text), sorted.
fn entries(vars: &[(String, String)]) -> Vec<Entry> {
    let entry = |command, name: &str, desc: &str, key| Entry {
        command,
        name: name.to_string(),
        desc: desc.to_string(),
        key,
    };
    let actions = ACTIONS
        .iter()
        .map(|(command, name, desc, key)| entry(command.clone(), name, desc, key));
    let variables = vars.iter().flat_map(|(name, value)| {
        [
            entry(
                Command::InsertVariable(name.clone()),
                name,
                &format!("= {value}"),
                "",
            ),
            entry(
                Command::DeleteVariable(name.clone()),
                &format!("Delete variable {name}"),
                &format!("= {value}"),
                "",
            ),
        ]
    });
    let functions = FUNCTIONS
        .iter()
        .map(|&(name, desc)| entry(Command::InsertFunction(name), name, desc, ""));
    let constants = CONSTANTS
        .iter()
        .map(|&(name, desc)| entry(Command::InsertConstant(name), name, desc, ""));
    actions
        .chain(variables)
        .chain(functions)
        .chain(constants)
        .collect()
}

/// How well `query` matches `target` as a case-insensitive subsequence, or None if it doesn't.
/// Prefixes rank first, then contiguous matches, then matches at word starts and in runs;
/// shorter targets break ties.
fn score(query: &str, target: &str) -> Option<i32> {
    let q: Vec<char> = query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let t: Vec<char> = target.to_lowercase().chars().collect();
    let mut score = 0;
    let mut next = 0;
    let mut last = None;
    for (i, &c) in t.iter().enumerate() {
        if next == q.len() {
            break;
        }
        if c != q[next] {
            continue;
        }
        score += 1;
        if i == 0 || !t[i - 1].is_alphanumeric() {
            score += 15;
        }
        if last.is_some_and(|l| l + 1 == i) {
            score += 5;
        }
        last = Some(i);
        next += 1;
    }
    if next < q.len() {
        return None;
    }
    if t.starts_with(&q) {
        score += 100;
    } else if t.windows(q.len()).any(|w| w == q) {
        score += 20;
    }
    Some(score * 100 - t.len() as i32)
}

/// Entries matching `query`, best first. A name match beats a description that merely
/// contains the query, so "root" still finds sqrt.
fn filter(entries: Vec<Entry>, query: &str) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return entries;
    }
    let mut scored: Vec<_> = entries
        .into_iter()
        .filter_map(|e| {
            let s = score(&query, &e.name)
                .or_else(|| e.desc.to_lowercase().contains(&query).then_some(-10_000))?;
            Some((s, e))
        })
        .collect();
    // Stable: equal scores keep the list order.
    scored.sort_by_key(|(s, _)| -s);
    scored.into_iter().map(|(_, e)| e).collect()
}

impl App {
    pub(super) fn toggle_palette(&mut self, ctx: &egui::Context) {
        if self.palette.take().is_some() {
            return;
        }
        // Letters typed in the same frame as Ctrl+K are meant for the palette. Left alone,
        // the expression input, which still has focus this frame, would take them.
        let mut palette = Palette::default();
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Text(text) => {
                    palette.query.push_str(text);
                    false
                }
                _ => true,
            })
        });
        self.palette = Some(palette);
    }

    pub(super) fn palette_dialog(&mut self, ctx: &egui::Context) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let mut vars: Vec<(String, String)> = self
            .vars
            .iter()
            .map(|(name, v)| (name.clone(), super::input::brief(v, 16)))
            .collect();
        vars.sort();
        let shown = filter(entries(&vars), &palette.query);
        let moved = up || down;
        if up {
            palette.selected = palette.selected.saturating_sub(1);
        }
        if down {
            palette.selected += 1;
        }
        palette.selected = palette.selected.min(shown.len().saturating_sub(1));
        let mut run = if enter {
            shown.get(palette.selected).map(|e| e.command.clone())
        } else {
            None
        };

        let modal = egui::Modal::new(egui::Id::unique("palette")).show(ctx, |ui| {
            ui.set_width(520.0f32.min(ctx.content_rect().width() - 48.0));
            let search = egui::TextEdit::singleline(&mut palette.query)
                .hint_text("Type a command, function or constant…")
                .font(mono(16.0))
                .desired_width(f32::INFINITY);
            let response = ui.add(search);
            response.request_focus();
            if response.changed() {
                // The list below was filtered before this keystroke.
                palette.selected = 0;
                ui.ctx().request_repaint();
            }
            ui.add_space(4.0);
            if shown.is_empty() {
                ui.label(egui::RichText::new("No match").color(TEXT_3));
            }
            egui::ScrollArea::vertical()
                .max_height(LIST_HEIGHT)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, e) in shown.iter().enumerate() {
                        let row = entry_row(ui, e, i == palette.selected);
                        if i == palette.selected && moved {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            run = Some(e.command.clone());
                        }
                    }
                });
        });
        if run.is_some() || modal.should_close() {
            self.palette = None;
            // The expression line was drawn before the palette: redraw it with the change and
            // give it focus back.
            ctx.request_repaint();
        }
        if let Some(command) = run {
            self.run(ctx, command);
        }
    }

    fn run(&mut self, ctx: &egui::Context, command: Command) {
        match command {
            Command::ToggleHistory => self.toggle_history(),
            Command::ToggleKeypad => self.toggle_keypad(),
            Command::CycleAngle => self.cycle_angle(),
            Command::WordBits(bits) => self.set_word_bits(bits),
            Command::ToggleSigned => self.toggle_signed(),
            Command::ToggleWrap => self.toggle_wrap(),
            Command::CopyResult => match self.preview.clone() {
                Some((_, text)) if !self.input.trim().is_empty() => self.copy(ctx, &text, "result"),
                _ => self.toast(ctx, "No result to copy"),
            },
            Command::CopyBase(base) => self.copy_base(ctx, base),
            Command::EditBase(base) => self.start_row_edit(ctx, base),
            Command::CyclePrecision => self.cycle_precision(ctx),
            Command::CycleRadixGroups => {
                let mut g = self.grouping;
                g.radix = g.radix.next();
                self.set_grouping(g);
                self.toast(ctx, format!("Hex/bin grouping: {}", g.radix.label()));
            }
            Command::CycleDecSep => {
                let mut g = self.grouping;
                g.dec = g.dec.next();
                self.set_grouping(g);
                self.toast(ctx, format!("Decimal separator: {}", g.dec.label()));
            }
            Command::ClearInput => {
                self.recall = None;
                self.set_input(String::new());
            }
            Command::Undo => self.undo(ctx, false),
            Command::Redo => self.undo(ctx, true),
            Command::Prune => self.open_prune(),
            Command::InsertFunction(name) => {
                let text = format!("{name}(");
                self.edit_input(ctx, |input, sel| super::keypad::insert(input, sel, &text));
            }
            Command::InsertConstant(name) => {
                self.edit_input(ctx, |input, sel| super::keypad::insert(input, sel, name));
            }
            Command::InsertVariable(name) => {
                self.edit_input(ctx, |input, sel| super::keypad::insert(input, sel, &name));
            }
            Command::DeleteVariable(name) => {
                self.vars.remove(&name);
                self.vars_changed();
                self.toast(ctx, format!("Deleted {name}"));
            }
            Command::ToggleOnTop => self.toggle_on_top(),
            Command::ToggleCompact => self.set_compact(!self.window.compact),
            Command::SearchHistory => {
                if !self.history_shown() {
                    self.toggle_history();
                }
                super::history_panel::focus_search(ctx);
            }
            Command::Export(format) => self.export(ctx, format),
        }
    }
}

/// Name, description (clipped), and the shortcut right-aligned.
fn entry_row(ui: &mut egui::Ui, e: &Entry, selected: bool) -> egui::Response {
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 4.0, visuals.selection.bg_fill);
    } else if response.hovered() {
        painter.rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let pad = 8.0;
    let text = visuals.strong_text_color();
    let key = painter.layout_no_wrap(e.key.to_string(), mono(12.0), TEXT_3);
    let key_left = rect.right() - pad - key.size().x;
    painter.galley(
        egui::pos2(key_left, rect.center().y - key.size().y / 2.0),
        key,
        TEXT_3,
    );
    let name = painter.layout_no_wrap(e.name.clone(), mono(14.0), text);
    let name_right = rect.left() + pad + name.size().x;
    painter.galley(
        egui::pos2(rect.left() + pad, rect.center().y - name.size().y / 2.0),
        name,
        text,
    );
    let body = egui::TextStyle::Body.resolve(ui.style());
    let desc = painter.layout_no_wrap(e.desc.clone(), body, TEXT_3);
    let clip = egui::Rect::from_x_y_ranges(name_right + 12.0..=key_left - 12.0, rect.y_range());
    painter
        .with_clip_rect(clip.intersect(painter.clip_rect()))
        .galley(
            egui::pos2(clip.left(), rect.center().y - desc.size().y / 2.0),
            desc,
            TEXT_3,
        );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str) -> Vec<String> {
        let vars = [("size".to_string(), "1.5".to_string())];
        filter(entries(&vars), query)
            .into_iter()
            .map(|e| e.name)
            .collect()
    }

    #[test]
    fn subsequence_or_nothing() {
        assert!(score("sqt", "sqrt").is_some());
        assert!(score("tqs", "sqrt").is_none());
        assert!(score("SQ", "sqrt").is_some(), "case-insensitive");
        assert_eq!(score("", "anything").map(|s| s > 0), Some(true));
    }

    #[test]
    fn prefix_ranks_first_then_shorter() {
        assert_eq!(&names("sin")[..3], ["sin", "sinh", "asin"]);
        assert_eq!(names("log")[0], "log");
        assert_eq!(names("pi")[0], "pi");
    }

    #[test]
    fn word_starts_beat_scattered_matches() {
        assert!(score("ts", "Toggle signed") > score("ts", "hot pies"));
        assert_eq!(names("ts")[0], "Toggle signed");
        assert_eq!(names("ws32")[0], "Word size 32");
        assert_eq!(names("hex")[0], "Copy as hex");
    }

    #[test]
    fn descriptions_match_as_a_fallback() {
        assert!(names("root").iter().any(|n| n == "sqrt"));
        assert!(names("xyzzy").is_empty());
    }

    #[test]
    fn every_function_and_constant_is_listed() {
        let all = names("");
        for (name, _) in FUNCTIONS {
            assert!(all.iter().any(|n| n == name), "{name}");
        }
        for name in ["pi", "e", "tau", "size", "Delete variable size"] {
            assert!(all.iter().any(|n| n == name), "{name}");
        }
    }

    #[test]
    fn variables_rank_by_name() {
        assert_eq!(names("siz")[0], "size");
        assert!(names("del size").contains(&"Delete variable size".to_string()));
    }

    #[test]
    fn every_inserted_name_evaluates() {
        let settings = crate::engine::Settings::default();
        for e in entries(&[]) {
            if let Command::InsertConstant(name) = e.command {
                assert!(crate::engine::eval(name, None, &settings).is_ok(), "{name}");
            }
        }
    }
}
