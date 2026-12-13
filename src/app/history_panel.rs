//! The history list (R-40..R-48), the prune dialog and deleting a selection (R-45).

use super::App;
use super::theme::*;
use super::widgets::{mono, shorten};
use crate::engine;
use crate::history::{self, History, Step};
use eframe::egui::{self, RichText, Sense, Stroke};
use std::collections::BTreeSet;
use std::sync::mpsc;

/// History rows have a fixed height so the list can be virtualised (R-44).
const ROW_HEIGHT: f32 = 54.0;

enum RowAction {
    Continue(Step),
    Edit(Step),
    Pin(i64, bool),
    Delete(i64),
    Copy(String, &'static str),
    Note(Step),
    /// Ctrl+click: add or remove this row from the selection.
    Toggle(i64),
    /// Shift+click: select the rows from the anchor to this one.
    SelectTo,
    DeleteSelected,
}

#[derive(Default)]
pub struct Panel {
    /// The note being edited: step id and text (R-47).
    pub note: Option<(i64, String)>,
    /// A search running on its own thread and connection: at a million steps it takes a
    /// noticeable fraction of a second (R-46). Replacing it drops a stale result.
    search: Option<mpsc::Receiver<history::Result<Vec<i64>>>>,
    /// The search box had focus at the end of the last frame. egui drops focus on Escape
    /// before our shortcuts run, so this is how Esc there still clears the search.
    pub had_focus: bool,
    /// Steps picked with Ctrl/Shift+click (R-45). By id, so reloads and paging keep it.
    pub selected: BTreeSet<i64>,
    /// The row Shift+click selects from: the last row Ctrl+clicked. A row index in the
    /// current list, so it's dropped whenever rows can move (search change, delete).
    anchor: Option<usize>,
    /// Deleting the selection, waiting for confirmation.
    pub delete: Option<DeleteDialog>,
}

pub struct DeleteDialog {
    ids: Vec<i64>,
    /// How many of `ids` are pinned, and so kept.
    pinned: usize,
    focused: bool,
}

pub struct PruneDialog {
    days: u32,
    keep: usize,
    /// What the user is about to confirm.
    confirm: Option<Prune>,
}

#[derive(Clone, Copy)]
enum Prune {
    OlderThan(u32),
    KeepLast(usize),
}

fn search_id() -> egui::Id {
    egui::Id::unique("history-search")
}

pub(super) fn search_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.has_focus(search_id()))
}

/// Ctrl+F (R-46). The caller makes sure the panel is shown this frame.
pub(super) fn focus_search(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.request_focus(search_id()));
}

impl App {
    pub(super) fn open_prune(&mut self) {
        self.prune = Some(PruneDialog {
            days: 90,
            keep: 10_000,
            confirm: None,
        });
    }

    /// Enter keeps the filter, Esc clears it; both send typing back to the expression.
    pub(super) fn end_search(&mut self, ctx: &egui::Context, clear: bool) {
        ctx.memory_mut(|m| m.surrender_focus(search_id()));
        if clear && !self.history.filter.is_empty() {
            self.history.filter.clear();
            self.clear_selection();
            self.search_history();
        }
    }

    pub(super) fn clear_selection(&mut self) {
        self.panel.selected.clear();
        self.panel.anchor = None;
    }

    fn toggle_selected(&mut self, row: usize, id: i64) {
        if !self.panel.selected.remove(&id) {
            self.panel.selected.insert(id);
        }
        self.panel.anchor = Some(row);
    }

    /// Select the rows from the anchor to `row`, replacing the selection, like a file list.
    fn select_to(&mut self, row: usize) {
        let anchor = *self.panel.anchor.get_or_insert(row);
        let (lo, hi) = (anchor.min(row), anchor.max(row));
        let ids = match &self.history.matches {
            Some(ids) => Ok(ids[lo.min(ids.len())..(hi + 1).min(ids.len())].to_vec()),
            None => self.db.page_ids(lo, hi - lo + 1),
        };
        if let Some(ids) = self.check(ids) {
            self.panel.selected = ids.into_iter().collect();
        }
    }

    fn ask_delete_selected(&mut self) {
        let ids: Vec<i64> = self.panel.selected.iter().copied().collect();
        let pinned = self.db.count_pinned(&ids);
        if let Some(pinned) = self.check(pinned) {
            self.panel.delete = Some(DeleteDialog {
                ids,
                pinned,
                focused: false,
            });
        }
    }

    /// Start filtering the list by the search text. The list keeps showing the previous
    /// matches until the new ones arrive.
    pub(super) fn search_history(&mut self) {
        let text = self.history.filter.clone();
        if text.is_empty() {
            self.panel.search = None;
            self.history.matches = None;
            let r = self.history.reload(&self.db);
            self.check(r);
            return;
        }
        let (tx, rx) = mpsc::channel();
        match self.db.path() {
            Some(path) => {
                std::thread::spawn(move || {
                    let _ = tx.send(History::open(&path).and_then(|db| db.search(&text)));
                });
            }
            // In-memory fallback: no second connection, but also no million steps.
            None => {
                let _ = tx.send(self.db.search(&text));
            }
        }
        self.panel.search = Some(rx);
    }

    fn poll_search(&mut self) {
        let Some(rx) = &self.panel.search else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.panel.search = None;
                return;
            }
        };
        self.panel.search = None;
        if let Some(ids) = self.check(result) {
            self.history.matches = Some(ids);
            let r = self.history.reload(&self.db);
            self.check(r);
        }
    }

    /// Every step, not just the search matches (R-49). There's no file dialog: the file goes
    /// to Documents with a timestamped name, and the toast says where.
    pub(super) fn export(&mut self, ctx: &egui::Context, format: history::Export) {
        let Some(dir) = history::export_dir() else {
            self.toast(ctx, "Export failed: no home folder");
            return;
        };
        let msg = match self.db.export(&dir, format) {
            Ok((path, n)) => format!("Exported {n} steps to {}", path.display()),
            Err(e) => format!("Export failed: {e}"),
        };
        // Longer than the usual toast: there's a path to read.
        self.toast = Some((msg, ctx.input(|i| i.time) + 6.0));
    }

    pub(super) fn history_panel(&mut self, ui: &mut egui::Ui) {
        self.poll_search();
        let mut export = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("History").size(BODY).color(TEXT));
            let selected = self.panel.selected.len();
            if selected > 0 {
                ui.label(RichText::new(format!("{selected} selected")).color(ACCENT));
                if ui.small_button("Delete…").clicked() {
                    self.ask_delete_selected();
                }
                if ui.small_button("Clear").on_hover_text("Esc").clicked() {
                    self.clear_selection();
                }
            } else {
                let count = match &self.history.matches {
                    _ if self.history.filter.is_empty() => format!("{} steps", self.history.total),
                    Some(ids) => format!("{} matches", ids.len()),
                    None => "searching…".to_string(),
                };
                ui.label(RichText::new(count).size(SMALL).color(TEXT_3));
            }
            if self.panel.search.is_some() {
                // Also keeps frames coming until the result arrives.
                ui.add(egui::Spinner::new().size(12.0).color(TEXT_3));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Prune…").clicked() {
                    self.open_prune();
                }
                ui.menu_button("Export…", |ui| {
                    if ui.button("CSV").clicked() {
                        export = Some(history::Export::Csv);
                    }
                    if ui.button("JSON").clicked() {
                        export = Some(history::Export::Json);
                    }
                });
            });
        });
        if let Some(format) = export {
            self.export(ui.ctx(), format);
        }
        ui.add_space(XS);
        let search = egui::TextEdit::singleline(&mut self.history.filter)
            .id(search_id())
            .hint_text("Search  (Ctrl+F)")
            .background_color(BG_CARD)
            .margin(egui::Margin::symmetric(S as i8, 5))
            .desired_width(f32::INFINITY);
        if ui.add(search).changed() {
            self.clear_selection();
            self.search_history();
        }
        ui.add_space(S);

        let mut action = None;
        let current_id = self.current.as_ref().and_then(|c| c.id);
        let count = self.history.count;
        let filtered = !self.history.filter.is_empty();
        if count == 0 {
            let empty = if filtered {
                "No matches. Esc clears the search."
            } else {
                "Steps you commit with Enter appear here, forever."
            };
            ui.label(RichText::new(empty).color(TEXT_3));
        }
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, count, |ui, rows| {
                let mut prev_id = None;
                for i in rows {
                    if prev_id.is_none() && i > 0 {
                        let above = self.history.row(&self.db, i - 1).map(|s| s.map(|s| s.id));
                        prev_id = self.check(above).flatten();
                    }
                    let step = self.history.row(&self.db, i).map(|s| s.cloned());
                    let Some(Some(step)) = self.check(step) else {
                        break;
                    };
                    // Filtered rows aren't neighbours in the tree, so every row would look forked.
                    let forked = !filtered && step.parent.is_some() && step.parent != prev_id;
                    let state = RowState {
                        current: Some(step.id) == current_id,
                        forked,
                        selected: self.panel.selected.contains(&step.id),
                        selection: self.panel.selected.len(),
                    };
                    if let Some(a) = row(ui, &step, state) {
                        action = Some((i, a));
                    }
                    prev_id = Some(step.id);
                }
            });

        let ctx = ui.ctx().clone();
        let Some((i, action)) = action else {
            return;
        };
        match action {
            RowAction::Continue(step) => self.continue_from(&step),
            RowAction::Edit(step) => self.edit_step(&step),
            RowAction::Pin(id, pinned) => {
                let r = self.db.set_pinned(id, pinned);
                self.check(r);
                self.reload_history();
            }
            RowAction::Delete(id) => {
                let r = self.db.delete(id);
                self.check(r);
                self.after_delete();
            }
            RowAction::Copy(text, what) => self.copy(&ctx, &text, what),
            RowAction::Note(step) => self.panel.note = Some((step.id, step.note)),
            RowAction::Toggle(id) => self.toggle_selected(i, id),
            RowAction::SelectTo => self.select_to(i),
            RowAction::DeleteSelected => self.ask_delete_selected(),
        }
    }

    /// The current step may be gone: its value still works as `ans`, but new steps can't
    /// point at it any more. Rows moved, so the selection and its anchor go too.
    fn after_delete(&mut self) {
        self.clear_selection();
        if let Some(id) = self.current.as_ref().and_then(|c| c.id) {
            let exists = self.db.get(id).map(|s| s.is_some());
            if self.check(exists) == Some(false) {
                self.current.as_mut().unwrap().id = None;
            }
        }
        self.reload_history();
    }

    /// A one-line note editor: Enter saves, Esc cancels, saving blank text removes the note.
    pub(super) fn note_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, text)) = &mut self.panel.note else {
            return;
        };
        let id = *id;
        let mut save = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("note")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(format!("Note for step #{id}")).strong());
            let edit = egui::TextEdit::singleline(text)
                .hint_text("Empty removes the note")
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                save = true;
            } else if !response.lost_focus() {
                response.request_focus();
            }
            ui.horizontal(|ui| {
                save |= ui.button("Save").clicked();
                close |= ui.button("Cancel").clicked();
            });
        });
        if save {
            let r = self.db.set_note(id, text);
            self.check(r);
            self.reload_history();
            close = true;
        }
        if close || modal.should_close() {
            self.panel.note = None;
        }
    }

    /// Confirm deleting the selected steps; pinned ones are kept (R-45).
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.panel.delete else {
            return;
        };
        let pinned = dialog.pinned;
        let n = dialog.ids.len() - pinned;
        let (mut run, mut close) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("delete-selection")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Delete selection");
            if n > 0 {
                ui.label(
                    RichText::new(format!("Delete {}? This can't be undone.", steps(n)))
                        .color(WARN),
                );
            } else {
                ui.label("Nothing to delete: every selected step is pinned.");
            }
            match pinned {
                0 => {}
                1 => _ = ui.label("1 pinned step is kept."),
                _ => _ = ui.label(format!("{pinned} pinned steps are kept.")),
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let delete = egui::Button::new(RichText::new("Delete").color(WARN))
                    .stroke(Stroke::new(1.0, WARN));
                let delete = ui.add_enabled(n > 0, delete);
                let cancel = ui.button("Cancel");
                // Keyboard first: Enter deletes, Esc cancels, Tab moves between them.
                if !std::mem::replace(&mut dialog.focused, true) {
                    (if n > 0 { &delete } else { &cancel }).request_focus();
                }
                run = delete.clicked();
                close = cancel.clicked();
            });
        });
        if run {
            let ids = std::mem::take(&mut dialog.ids);
            let deleted = self.db.delete_unpinned(&ids);
            if let Some(n) = self.check(deleted) {
                self.toast(ctx, format!("Deleted {}", steps(n)));
            }
            self.after_delete();
            close = true;
        }
        if close || modal.should_close() {
            self.panel.delete = None;
        }
    }

    pub(super) fn prune_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.prune else {
            return;
        };
        let size = self.db.size_bytes().unwrap_or(0);
        let mut close = false;
        let mut run = None;
        let modal = egui::Modal::new(egui::Id::unique("prune")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Prune history");
            ui.label(
                RichText::new(format!(
                    "{} steps, {:.1} MB on disk. Pinned steps are never pruned.",
                    self.history.total,
                    size as f64 / 1_048_576.0
                ))
                .color(TEXT_3),
            );
            ui.add_space(8.0);
            match dialog.confirm {
                None => {
                    ui.horizontal(|ui| {
                        ui.label("Delete steps older than");
                        ui.add(egui::DragValue::new(&mut dialog.days).range(1..=36_500));
                        ui.label("days");
                        if ui.button("Delete…").clicked() {
                            dialog.confirm = Some(Prune::OlderThan(dialog.days));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Keep only the newest");
                        ui.add(egui::DragValue::new(&mut dialog.keep).range(1..=100_000_000));
                        ui.label("steps");
                        if ui.button("Delete…").clicked() {
                            dialog.confirm = Some(Prune::KeepLast(dialog.keep));
                        }
                    });
                    ui.add_space(8.0);
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                }
                Some(prune) => {
                    let what = match prune {
                        Prune::OlderThan(d) => format!("all unpinned steps older than {d} days"),
                        Prune::KeepLast(n) => format!("all unpinned steps except the newest {n}"),
                    };
                    ui.label(
                        RichText::new(format!("Delete {what}? This can't be undone.")).color(WARN),
                    );
                    ui.horizontal(|ui| {
                        let delete = egui::Button::new(RichText::new("Delete").color(WARN))
                            .stroke(Stroke::new(1.0, WARN));
                        if ui.add(delete).clicked() {
                            run = Some(prune);
                        }
                        if ui.button("Cancel").clicked() {
                            dialog.confirm = None;
                        }
                    });
                }
            }
        });
        if modal.should_close() {
            close = true;
        }

        if let Some(prune) = run {
            let deleted = match prune {
                Prune::OlderThan(days) => self.db.delete_older_than_days(days),
                Prune::KeepLast(n) => self.db.keep_last(n),
            };
            if let Some(n) = self.check(deleted) {
                let r = self.db.vacuum();
                self.check(r);
                self.toast(ctx, format!("Deleted {n} steps"));
            }
            self.after_delete();
            close = true;
        }
        if close {
            self.prune = None;
        }
    }
}

fn steps(n: usize) -> String {
    if n == 1 {
        "1 step".to_string()
    } else {
        format!("{n} steps")
    }
}

struct RowState {
    current: bool,
    forked: bool,
    selected: bool,
    /// How many rows are selected in all.
    selection: usize,
}

/// Significant digits a history row shows of a rounded result. The row is a reminder, not
/// the full value: continuing from it or copying it uses every digit.
const ROW_DIGITS: usize = 15;

/// The result as a history row shows it. Steps written with hex literals show hex results;
/// long rounded decimals are cut to `ROW_DIGITS` and end in "…".
fn row_result(step: &Step) -> String {
    let text = step.result.as_str();
    let plain_int = !text.is_empty()
        && text
            .trim_start_matches('-')
            .bytes()
            .all(|b| b.is_ascii_digit());
    let hex_input = step.full_expr.contains("0x") || step.full_expr.contains("0X");
    if plain_int
        && hex_input
        && !text.starts_with('-')
        && let Some(n) = engine::Value::from_storage(&step.value).and_then(|v| v.to_int())
    {
        return format!("0x{}", engine::group(&format!("{n:X}"), 4, '_'));
    }
    let plain_decimal = text.contains('.')
        && text
            .trim_start_matches('-')
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.');
    let significant = text.trim_start_matches(['-', '0', '.']).len();
    if plain_decimal
        && significant > ROW_DIGITS + 2
        && let Some(v) = engine::Value::from_storage(&step.value)
    {
        return format!("{}…", engine::decimal(&v, ROW_DIGITS));
    }
    shorten(text)
}

/// One history row: the full expression above, the result below. Click continues from it,
/// double-click edits it, Ctrl/Shift+click selects, right-click shows everything else.
fn row(ui: &mut egui::Ui, step: &Step, state: RowState) -> Option<RowAction> {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    // Rows are alike and dense, so each gets a hairline below it (docs/DESIGN.md); the fill
    // shows hover and selection, the accent bar the step new input continues from.
    let painter = ui.painter();
    let fill = if state.selected {
        Some(ACCENT_BG)
    } else if response.hovered() {
        Some(BG_CARD)
    } else {
        None
    };
    if let Some(fill) = fill {
        painter.rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), 6.0, fill);
    } else {
        let y = rect.bottom() - 0.5;
        painter.hline(rect.x_range().shrink(S), y, egui::Stroke::new(1.0, BORDER));
    }
    if state.current {
        let bar = egui::Rect::from_min_size(
            rect.min + egui::vec2(0.0, 8.0),
            egui::vec2(3.0, rect.height() - 16.0),
        );
        painter.rect_filled(bar, 1.5, ACCENT);
    }

    let inner = rect.shrink2(egui::vec2(M, S));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        // The step id, so `#id` references are discoverable (R-11). It leads the expression
        // it names, rather than floating in a corner.
        let id = RichText::new(format!("#{}", step.id))
            .font(mono(CAPTION))
            .color(TEXT_3);
        ui.add(egui::Label::new(id).selectable(false));
        if step.pinned {
            ui.label(RichText::new("★").color(ACCENT).size(12.0));
        }
        if state.forked {
            ui.label(RichText::new("⎇").color(TEXT_3).size(12.0))
                .on_hover_text(format!("Branches from step #{}", step.parent.unwrap_or(0)));
        }
        let expr = RichText::new(&step.full_expr)
            .font(mono(BODY))
            .color(TEXT_2);
        ui.add(egui::Label::new(expr).truncate().selectable(false));
    });
    // The note shares the result's line, so every row keeps the same height (R-44).
    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let result = RichText::new(row_result(step))
            .font(mono(VALUE))
            .color(TEXT);
        ui.add(egui::Label::new(result).truncate().selectable(false));
        if !step.note.is_empty() {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let note = RichText::new(&step.note)
                    .italics()
                    .size(SMALL)
                    .color(TEXT_3);
                // Truncated labels show the whole note on hover.
                ui.add(egui::Label::new(note).truncate().selectable(false));
            });
        }
    });

    let response = response.on_hover_text_at_pointer(
        "Click: continue from this result\nDouble-click: edit this expression\n\
         Ctrl/Shift+click: select\nRight-click: more",
    );
    let mut action = None;
    let modifiers = ui.input(|i| i.modifiers);
    if response.clicked() && modifiers.shift {
        action = Some(RowAction::SelectTo);
    } else if response.clicked() && modifiers.command {
        action = Some(RowAction::Toggle(step.id));
    } else if modifiers.shift || modifiers.command {
        // A fast second Ctrl+click is still a selection click, never an edit.
    } else if response.double_clicked() {
        action = Some(RowAction::Edit(step.clone()));
    } else if response.clicked() {
        action = Some(RowAction::Continue(step.clone()));
    }
    response.context_menu(|ui| {
        if state.selected {
            let label = format!("Delete {} selected…", state.selection);
            if ui.button(label).clicked() {
                action = Some(RowAction::DeleteSelected);
            }
            ui.separator();
        }
        if ui.button("Continue from this result").clicked() {
            action = Some(RowAction::Continue(step.clone()));
        }
        if ui.button("Edit expression").clicked() {
            action = Some(RowAction::Edit(step.clone()));
        }
        ui.separator();
        let note = if step.note.is_empty() {
            "Add note…"
        } else {
            "Edit note…"
        };
        if ui.button(note).clicked() {
            action = Some(RowAction::Note(step.clone()));
        }
        ui.separator();
        if ui.button("Copy result").clicked() {
            action = Some(RowAction::Copy(step.result.clone(), "result"));
        }
        if ui.button("Copy expression").clicked() {
            action = Some(RowAction::Copy(step.full_expr.clone(), "expression"));
        }
        ui.separator();
        let pin = if step.pinned {
            "Unpin"
        } else {
            "Pin (never pruned)"
        };
        if ui.button(pin).clicked() {
            action = Some(RowAction::Pin(step.id, !step.pinned));
        }
        if ui.button("Delete").clicked() {
            action = Some(RowAction::Delete(step.id));
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, eval};

    fn shown(expr: &str) -> String {
        let value = eval(expr, None, &Settings::default()).unwrap();
        let step = Step {
            id: 1,
            parent: None,
            expr: expr.into(),
            full_expr: expr.into(),
            result: engine::decimal(&value, 64),
            value: value.to_storage(),
            angle: Default::default(),
            word_bits: 64,
            signed: true,
            wrap: false,
            created_ms: 0,
            pinned: false,
            note: String::new(),
        };
        row_result(&step)
    }

    #[test]
    fn hex_steps_show_hex() {
        assert_eq!(shown("0x4000_0000"), "0x4000_0000");
        assert_eq!(shown("(0xDEADBEEF >> 8) & 0xFF"), "0xBE");
        assert_eq!(shown("align_up(0x1234, 0x1000)"), "0x2000");
        // Negative or fractional results stay decimal.
        assert_eq!(shown("0x10 - 0x20"), "-16");
        assert_eq!(shown("0x10 / 3"), "5.33333333333333…");
        assert_eq!(shown("6 * 7"), "42");
    }

    #[test]
    fn long_decimals_are_cut() {
        assert_eq!(shown("(1.23 - 1.05) / 1.05 * 100"), "17.1428571428571…");
        assert_eq!(shown("1 / 8"), "0.125");
        assert_eq!(shown("-2 / 3"), "-0.666666666666667…");
    }
}
