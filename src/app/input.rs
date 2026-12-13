//! The expression input line, the live result, and the toast.

use super::{App, undo};
use std::time::Duration;

/// How long a pasted line may take before the rest of a multi-line paste is dropped.
const PASTED_LINE_WAIT: Duration = Duration::from_secs(2);
use super::theme::*;
use super::widgets::{fit_number, fraction, mono, shorten};
use crate::engine::{self, AngleUnit, Value};
use dashu::base::EstimatedLog2;
use eframe::egui::{
    self, Align2, RichText, Stroke, TextFormat,
    text::{CCursor, CCursorRange, LayoutJob},
};
use std::ops::Range;

impl App {
    /// The row above the cards: which panels are shown on the left, how the window behaves
    /// on the right.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = XS;
            if chip(ui, "History", self.history_shown())
                .on_hover_text("Ctrl+H")
                .clicked()
            {
                self.toggle_history();
            }
            if chip(ui, "Keypad", self.show_keypad)
                .on_hover_text("Alt+K")
                .clicked()
            {
                self.toggle_keypad();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.window_buttons(ui);
            });
        });
    }

    /// Above the expression: what the next input works with. The angle unit on the left,
    /// `ans` (what `* 2` continues from) on the right. Compact mode has no toolbar, so its
    /// window chips end this row.
    fn input_context(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = XS;
            let angle = match self.settings.angle {
                AngleUnit::Deg => "DEG",
                AngleUnit::Rad => "RAD",
                AngleUnit::Grad => "GRAD",
            };
            let tip = "Angle unit for sin, cos, tan… Click or Alt+A to change";
            if chip(ui, angle, false).on_hover_text(tip).clicked() {
                self.cycle_angle();
            }
            let digits = format!("{} digits", self.settings.digits);
            let tip = "Significant digits for rounded results like pi or 1/3. Click to change \
                       (16, 32, 64, 128, 256, 1000); exact integers are always whole";
            if chip(ui, &digits, false).on_hover_text(tip).clicked() {
                let ctx = ui.ctx().clone();
                self.cycle_precision(&ctx);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.window.compact {
                    self.window_buttons(ui);
                    ui.add_space(S);
                }
                if let Some(c) = &self.current {
                    // Where the value came from is one hover away.
                    let value = brief(&c.value, 16);
                    let text = RichText::new(format!("ans = {value}"))
                        .font(mono(SMALL))
                        .color(TEXT_3);
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(format!(
                            "From {}\nNew input continues from this result. Click a history row \
                         to change it.",
                            shorten(&c.full_expr)
                        ));
                }
            });
        });
    }

    pub(super) fn input_area(&mut self, ui: &mut egui::Ui) {
        self.input_context(ui);
        // While evaluating, the error belongs to earlier input: don't mark the new text with it.
        let err_span = (!self.evaluating)
            .then(|| self.error.as_ref().map(|e| e.span.clone()))
            .flatten();
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            ui.fonts_mut(|f| f.layout_job(highlight(buf.as_str(), err_span.as_ref(), ui)))
        };
        let id = egui::Id::unique("expression-input");
        self.smart_paste(ui.ctx(), id);
        let before = undo::Snapshot {
            text: self.input.clone(),
            cursor: self.cursor,
        };
        let edit = egui::TextEdit::singleline(&mut self.input)
            .id(id)
            .hint_text("Type an expression…  (* 2 continues from ans)")
            .desired_width(f32::INFINITY)
            .layouter(&mut layouter);
        // Focus before the field runs, so keys typed in the first frame after a dialog or the
        // palette closes land in the input instead of being dropped.
        let elsewhere = self.panel.note.is_some()
            || self.panel.delete.is_some()
            || super::history_panel::search_focused(ui.ctx())
            || super::programmer::editing_row(ui.ctx());
        if self.prune.is_none() && self.palette.is_none() && !elsewhere {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let response = ui.add(edit);
        if std::mem::take(&mut self.move_cursor_to_end)
            && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id)
        {
            let end = CCursor::new(self.input.chars().count());
            state.cursor.set_char_range(Some(CCursorRange::one(end)));
            state.store(ui.ctx(), id);
        }
        self.cursor = egui::TextEdit::load_state(ui.ctx(), id)
            .and_then(|s| s.cursor.char_range())
            .map_or(self.input.chars().count(), |r| r.primary.index.into());
        if response.changed() {
            self.recall = None;
            let after = undo::Snapshot {
                text: self.input.clone(),
                cursor: self.cursor,
            };
            // A paste is a step of its own, like any change that isn't typing.
            let (pasted, now) = ui.input(|i| {
                let pasted = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
                (pasted, i.time)
            });
            if pasted {
                self.undo.push(before);
            } else {
                self.undo.typed(before, &after, now);
            }
            self.input_changed();
        }
        // R-15: how an expression with easily misread precedence was parsed.
        if self.error.is_none()
            && let Some(reading) = engine::interpretation(&self.input)
        {
            let text = RichText::new(format!("reads as  {reading}"))
                .font(mono(SMALL))
                .color(TEXT_3);
            ui.add(egui::Label::new(text).wrap());
        }

        if let Some((value, text)) = &self.preview {
            let color = if self.error.is_some() || self.evaluating {
                TEXT_3
            } else {
                ui.visuals().strong_text_color()
            };
            let full = text.clone();
            let int = value.to_int().is_some();
            // Exact integers are always shown whole. Anything rounded shows as many digits as
            // fit at full size: readable first, and Ctrl+C still copies every digit.
            let shown = if int {
                shorten(text)
            } else {
                let char_w = ui.fonts_mut(|f| f.glyph_width(&mono(RESULT), '0'));
                let fit = (ui.available_width() / char_w) as usize;
                let digits = fit.saturating_sub(7).clamp(12, self.settings.digits);
                crate::engine::decimal(value, digits)
            };
            // Integers are only shortened past `shorten`'s limit, rounded results to the width.
            // Open, the digits view takes the shortened result's place: it's the same number,
            // and there's rarely room for both.
            let shortened = shown != full;
            if !(shortened && digits_open(ui)) {
                let assign = self.assign.as_deref();
                let response = result_line(ui, assign, &shown, self.unit, color);
                if shown != full {
                    response.on_hover_text(shorten(&full));
                }
            }
            if let Some(frac) = fraction(value) {
                fit_number(ui, &format!("= {frac}"), 16.0, TEXT_3);
            }
            let copy_all = show_all(ui, shortened, &full);
            // Ctrl+C with nothing selected copies the result: the most common copy by far. A
            // selection in a label (such as the digits view) copies itself instead.
            let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
            let selected = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .is_some_and(|r| !r.is_empty())
                || ui
                    .ctx()
                    .with_plugin(|s: &mut egui::text_selection::LabelSelectionState| {
                        s.has_selection()
                    })
                    .unwrap_or(false);
            if copy_all || (copy && !selected && !elsewhere) {
                let ctx = ui.ctx().clone();
                self.copy(&ctx, &full, "result");
            }
        }
        if self.evaluating {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0).color(TEXT_3));
                ui.label(RichText::new("computing…").color(TEXT_3));
                if ui
                    .small_button("Stop")
                    .on_hover_text("Esc clears the input")
                    .clicked()
                {
                    self.stop();
                }
            });
        } else if let Some(digits) = self.too_large() {
            // R-10: a huge result is one confirmation away, not an error.
            ui.horizontal_wrapped(|ui| {
                let digits = engine::group(&digits.to_string(), 3, ',');
                let note = format!("≈ {digits} digits — this may take a while.");
                ui.label(RichText::new(note).color(TEXT_3));
                let button = ui.button("Compute anyway").on_hover_text(
                    "Ctrl+Enter computes it, Enter computes and commits it.\n\
                     Editing the input sets the limit back.",
                );
                if button.clicked() {
                    self.compute_anyway(false);
                }
                ui.label(RichText::new("(Ctrl+Enter)").color(TEXT_3));
            });
        } else if let Some(e) = &self.error {
            ui.label(RichText::new(&e.msg).color(ERROR));
        }
    }

    /// Rewrite a number pasted into the input the way the engine reads it (R-12), and run a
    /// paste of several lines as one step per line (R-16).
    fn smart_paste(&mut self, ctx: &egui::Context, id: egui::Id) {
        if !ctx.memory(|m| m.has_focus(id)) {
            return;
        }
        let mut lines = Vec::new();
        let mut note = None;
        ctx.input_mut(|i| {
            i.events.retain_mut(|e| {
                let egui::Event::Paste(text) = e else {
                    return true;
                };
                let non_empty = text.lines().map(str::trim).filter(|l| !l.is_empty());
                if non_empty.clone().count() > 1 {
                    lines = non_empty.map(String::from).collect();
                    return false;
                }
                let (normal, changed) = engine::normalize_paste(text);
                if let Some(changed) = changed {
                    note = Some(format!("Pasted {normal} ({changed})"));
                    *text = normal;
                }
                true
            });
        });
        if let Some(note) = note {
            self.toast(ctx, note);
        }
        if lines.is_empty() {
            return;
        }
        if !self.input.trim().is_empty() {
            self.toast(ctx, "Clear the input to run several pasted lines as steps");
            return;
        }
        let total = lines.len();
        for (done, line) in lines.into_iter().enumerate() {
            self.set_input(engine::normalize_paste(&line).0);
            // Evaluation runs on the worker: each line needs its own result before the next.
            self.take_result(PASTED_LINE_WAIT);
            if self.evaluating {
                // Still computing: it commits when ready, and the lines after it are dropped.
                self.commit();
                self.toast(
                    ctx,
                    format!(
                        "Ran {done} of {total} lines: line {} is still computing",
                        done + 1
                    ),
                );
                return;
            }
            self.commit();
            // A line that fails stays in the input, with its error shown.
            if !self.input.is_empty() {
                self.move_cursor_to_end = true;
                self.toast(
                    ctx,
                    format!("Ran {done} of {total} lines: stopped at an error"),
                );
                return;
            }
        }
        self.toast(ctx, format!("Ran {total} lines as steps"));
    }

    /// Put the expression input's cursor at a char index.
    pub(super) fn set_cursor(&mut self, ctx: &egui::Context, index: usize) {
        self.move_cursor_to_end = false;
        self.cursor = index;
        let id = egui::Id::unique("expression-input");
        if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
            let cursor = CCursor::new(index);
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            state.store(ctx, id);
        }
    }

    pub(super) fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, until)) = &self.toast else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now > *until {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::CENTER_BOTTOM, [0.0, -24.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .stroke(Stroke::new(1.0, ACCENT))
                    .show(ui, |ui| ui.label(msg.as_str()));
            });
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }
}

/// A value for a label redrawn every frame (the `ans` header, variables, the palette), to
/// `digits` significant digits. A huge integer (R-10) shows its size instead: writing out a
/// million digits takes a fifth of a second, far too slow for every frame.
pub(super) fn brief(v: &Value, digits: usize) -> String {
    match v {
        Value::Exact(r) if r.is_int() && r.numerator().log2_est() > 3400.0 => {
            let digits = (f64::from(r.numerator().log2_est()) * std::f64::consts::LOG10_2) as u64;
            format!("({} digits)", engine::group(&digits.to_string(), 3, ','))
        }
        _ => shorten(&engine::decimal(v, digits)),
    }
}

/// R-17: under a shortened result, a "show all (N digits)" link opens every digit in a
/// scrollable, selectable view. Only the rows in sight are laid out, so a million digits cost no
/// more per frame than a screenful. Returns whether "Copy all" was clicked.
fn show_all(ui: &mut egui::Ui, shortened: bool, text: &str) -> bool {
    let id = egui::Id::unique(SHOW_ALL_ID);
    if !shortened {
        // The next long result starts closed.
        ui.data_mut(|d| d.remove::<bool>(id));
        return false;
    }
    let mut open = digits_open(ui);
    if open {
        digits_view(ui, text);
    }
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let label = if open {
        "hide digits".to_string()
    } else {
        let digits = engine::group(&digits.to_string(), 3, ',');
        format!("show all ({digits} digits)")
    };
    let mut copy = false;
    // A right-to-left layout straight in the card would take all the height left below it.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.link(RichText::new(label).color(TEXT_3)).clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            if open && ui.small_button("Copy all").clicked() {
                copy = true;
            }
        });
    });
    copy
}

const SHOW_ALL_ID: &str = "show-all-digits";

fn digits_open(ui: &egui::Ui) -> bool {
    let id = egui::Id::unique(SHOW_ALL_ID);
    ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
}

/// Every digit, in rows laid out only while visible: one galley of a million digits would
/// take far too long every frame.
fn digits_view(ui: &mut egui::Ui, text: &str) {
    let font = mono(BODY);
    let (char_w, row_h) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
    // At most 40% of the window, and never so tall that the "Copy all" row below falls off
    // the bottom: a compact window is only a few rows high.
    let window = ui.ctx().content_rect();
    // Below the view: the link row, then the card's and the window's margins.
    let below = window.bottom() - ui.cursor().top() - 2.0 * row_h - 3.0 * M;
    let max_height = (window.height() * 0.4).min(below).max(2.0 * row_h);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let room = ui.available_width() - ui.spacing().scroll.bar_width - 4.0;
        let per_row = ((room / char_w) as usize).max(10);
        let rows = text.len().div_ceil(per_row);
        egui::ScrollArea::vertical()
            .max_height(max_height)
            // Inside the central panel's own scroll area the available height is whatever is
            // left on screen, which can be a few rows: ask for the full height regardless.
            .min_scrolled_height(max_height.min(rows as f32 * row_h))
            .auto_shrink([false, true])
            .show_rows(ui, row_h, rows, |ui, range| {
                for row in range {
                    let start = row * per_row;
                    // Decimal text is ASCII, so any byte offset is a char boundary.
                    let line = text.get(start..(start + per_row).min(text.len()));
                    let line = RichText::new(line.unwrap_or_default()).font(font.clone());
                    ui.add(egui::Label::new(line).extend());
                }
            });
    });
}

/// The live result, right-aligned: `x = ` before it when the input assigns a variable, so it's
/// clear what Enter will store, and the unit label after it. Like `fit_number`, the number
/// shrinks to fit the width down to a readable size, then wraps; the labels keep their size.
fn result_line(
    ui: &mut egui::Ui,
    assign: Option<&str>,
    number: &str,
    unit: Option<&str>,
    color: egui::Color32,
) -> egui::Response {
    const MIN_SIZE: f32 = 14.0;
    let width_of = |ui: &mut egui::Ui, text: &str, size: f32| {
        ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), mono(size), color))
            .size()
            .x
    };
    let name = assign.map(|n| format!("{n} = ")).unwrap_or_default();
    let label = unit.map(|u| format!(" {u}")).unwrap_or_default();
    let room = ui.available_width() - width_of(ui, &format!("{name}{label}"), INPUT);
    let natural = width_of(ui, number, RESULT);
    let size = if natural > room {
        (RESULT * room / natural).max(MIN_SIZE)
    } else {
        RESULT
    };
    let mut job = LayoutJob::default();
    let format = |size: f32, color| TextFormat {
        font_id: mono(size),
        color,
        ..Default::default()
    };
    job.append(&name, 0.0, format(INPUT, TEXT_3));
    job.append(number, 0.0, format(size, color));
    job.append(&label, 0.0, format(INPUT, TEXT_3));
    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
        ui.add(egui::Label::new(job).wrap())
    })
    .inner
}

/// Lay out the input with the error span (if any) underlined in red.
fn highlight(text: &str, err: Option<&Range<usize>>, ui: &egui::Ui) -> LayoutJob {
    let normal = TextFormat {
        font_id: mono(INPUT),
        color: ui.visuals().text_color(),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    match err {
        // The span can be one frame stale while typing: check it still fits.
        Some(s)
            if s.start < s.end
                && text.is_char_boundary(s.start)
                && text.is_char_boundary(s.end.min(text.len())) =>
        {
            let end = s.end.min(text.len());
            let bad = TextFormat {
                color: ERROR,
                underline: Stroke::new(1.5, ERROR),
                ..normal.clone()
            };
            job.append(&text[..s.start], 0.0, normal.clone());
            job.append(&text[s.start..end], 0.0, bad);
            job.append(&text[end..], 0.0, normal);
        }
        _ => job.append(text, 0.0, normal),
    }
    job
}
