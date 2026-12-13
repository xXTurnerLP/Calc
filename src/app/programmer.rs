//! The programmer panel: every base at once, word size and signedness, and a clickable,
//! draggable bit grid (R-20..R-25).

use super::theme::*;
use super::widgets::mono;
use super::{App, undo};
use crate::engine::{Fit, Float, Value, Width, Word, group, unix_time};
use eframe::egui::{
    self, RichText, Sense, Stroke,
    text::{CCursor, CCursorRange},
};

pub const WORD_SIZES: [u32; 4] = [8, 16, 32, 64];
const BIT_W: f32 = 15.0;
const BIT_H: f32 = 24.0;
const NIBBLE_GAP: f32 = 5.0;
const BYTE_GAP: f32 = 9.0;

impl App {
    /// The value the panel describes: what's being typed, or else the current `ans`.
    fn panel_value(&self) -> Option<&Value> {
        if self.input.trim().is_empty() {
            self.current.as_ref().map(|c| &c.value)
        } else {
            self.preview.as_ref().map(|(v, _)| v)
        }
    }

    fn word(&self) -> Word {
        let zero = Value::from(0);
        let v = self.panel_value().unwrap_or(&zero);
        Word::new(v, self.settings.word_bits, self.settings.signed)
    }

    pub(super) fn set_word_bits(&mut self, bits: u32) {
        self.settings.word_bits = bits;
        self.save_state("word_bits", &bits.to_string());
        self.evaluate();
    }

    pub(super) fn toggle_signed(&mut self) {
        self.settings.signed = !self.settings.signed;
        self.save_state("signed", if self.settings.signed { "1" } else { "0" });
        self.evaluate();
    }

    pub(super) fn toggle_wrap(&mut self) {
        self.settings.wrap = !self.settings.wrap;
        self.save_state("wrap", if self.settings.wrap { "1" } else { "0" });
        self.evaluate();
    }

    pub(super) fn copy_base(&mut self, ctx: &egui::Context, base: Base) {
        let w = self.word();
        let text = literal(&w, base, self.settings.signed);
        self.copy(ctx, &text, base.name());
    }

    /// Turn a base row into a text field holding its digits, all selected (R-25).
    pub(super) fn start_row_edit(&mut self, ctx: &egui::Context, base: Base) {
        let w = self.word();
        let text = literal(&w, base, self.settings.signed)
            .trim_start_matches(base.prefix())
            .to_string();
        let mut state = egui::TextEdit::load_state(ctx, row_edit_id()).unwrap_or_default();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ctx, row_edit_id());
        ctx.memory_mut(|m| m.request_focus(row_edit_id()));
        self.row_edit = Some(RowEdit {
            base,
            text,
            before: self.input.clone(),
            error: None,
        });
    }

    /// Leave a base row's text field: keep what it typed as one undo step, or put back the
    /// input it replaced.
    fn end_row_edit(&mut self, cancel: bool) {
        let Some(edit) = self.row_edit.take() else {
            return;
        };
        if edit.before == self.input {
            return;
        }
        if cancel {
            self.input = edit.before;
            self.input_changed();
        } else {
            self.undo.push(undo::Snapshot {
                text: edit.before,
                cursor: self.cursor,
            });
        }
        self.move_cursor_to_end = true;
    }

    /// Replace the input with the given bits, so the user can keep editing or press Enter.
    fn set_bits(&mut self, raw: u64) {
        let w = Word { raw, ..self.word() };
        let text = if self.settings.signed && w.signed() < 0 {
            format!("-0x{:X}", w.signed().unsigned_abs())
        } else {
            format!("0x{:X}", w.unsigned())
        };
        self.recall = None;
        self.set_input(text);
        self.move_cursor_to_end = true;
    }

    pub(super) fn programmer_panel(&mut self, ui: &mut egui::Ui) {
        let w = self.word();

        ui.horizontal_wrapped(|ui| {
            for bits in WORD_SIZES {
                let key = WORD_SIZES.iter().position(|&b| b == bits).unwrap() + 1;
                let selected = self.settings.word_bits == bits;
                if chip(ui, &bits.to_string(), selected)
                    .on_hover_text(format!("{bits}-bit word (Alt+{key})"))
                    .clicked()
                {
                    self.set_word_bits(bits);
                }
            }
            ui.add_space(6.0);
            let sign = if self.settings.signed {
                "signed"
            } else {
                "unsigned"
            };
            if chip(ui, sign, false)
                .on_hover_text("Signed / unsigned (Alt+S)")
                .clicked()
            {
                self.toggle_signed();
            }
            if chip(ui, "wrap", self.settings.wrap)
                .on_hover_text(
                    "Wrap integer results to the word size and signedness, like C's u32/i32",
                )
                .clicked()
            {
                self.toggle_wrap();
            }
            let mut notes = Vec::new();
            if w.fraction_dropped {
                notes.push("fraction dropped".to_string());
            }
            if w.wrapped {
                let kind = if self.settings.signed {
                    "signed"
                } else {
                    "unsigned"
                };
                notes.push(format!("doesn't fit {}-bit {kind}: low bits shown", w.bits));
            }
            if !notes.is_empty() {
                ui.label(RichText::new(format!("⚠ {}", notes.join(", "))).color(WARN));
            }
        });
        ui.add_space(4.0);

        let ctx = ui.ctx().clone();
        // The four readings of one number are one block: tight rows, like a table.
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 2.0;
        for base in [Base::Hex, Base::Dec, Base::Oct, Base::Bin] {
            if self.row_edit.as_ref().is_some_and(|e| e.base == base) {
                self.edit_row(ui, base);
                continue;
            }
            let response = self.base_row(ui, &w, base);
            // A double-click's first click has already copied; the edit takes over from there.
            if response.double_clicked() {
                self.toast = None;
                self.start_row_edit(&ctx, base);
            } else if response.clicked() {
                self.copy_base(&ctx, base);
            }
            response.context_menu(|ui| self.row_menu(ui, base));
        }
        ui.spacing_mut().item_spacing.y = spacing;
        self.hints(ui);
        ui.add_space(S);
        if let Some(raw) = self.bit_grid(ui, &w) {
            self.set_bits(raw);
        }
    }

    /// One dim line each, only when they apply (R-14): the value as a unix timestamp, and a
    /// colour swatch for a literal that looks like `0xRRGGBB`.
    fn hints(&self, ui: &mut egui::Ui) {
        let source = if self.input.trim().is_empty() {
            self.current.as_ref().map_or("", |c| c.full_expr.as_str())
        } else {
            &self.input
        };
        if let Some(([r, g, b], alpha)) = colour_literal(source) {
            ui.horizontal(|ui| {
                ui.add_space(LABEL_W + S);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                let a = alpha.unwrap_or(255);
                ui.painter().rect_filled(
                    rect,
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                );
                ui.painter().rect_stroke(
                    rect,
                    2.0,
                    Stroke::new(1.0, TEXT_3),
                    egui::StrokeKind::Outside,
                );
                let alpha = alpha.map(|a| format!("  A {a}")).unwrap_or_default();
                ui.label(
                    RichText::new(format!("R {r}  G {g}  B {b}{alpha}"))
                        .font(mono(SMALL))
                        .color(TEXT_3),
                );
            });
        }
        // Timestamps are written in decimal; a value typed in hex, octal or binary is a bit
        // pattern or an address, and a date under it is noise.
        let lower = source.to_ascii_lowercase();
        let radix_literal = ["0x", "0b", "0o"].iter().any(|p| lower.contains(p));
        if let Some(time) = self
            .panel_value()
            .filter(|_| !radix_literal)
            .and_then(unix_time)
        {
            ui.horizontal(|ui| {
                ui.add_space(LABEL_W + S);
                ui.label(
                    RichText::new(format!("≈ {time}"))
                        .font(mono(SMALL))
                        .color(TEXT_3),
                )
                .on_hover_text("The value read as a unix timestamp");
            });
        }
    }

    /// The value as f64/f32, or the integer's bits read as one (R-28).
    pub(super) fn float_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_sized([LABEL_W, 20.0], egui::Label::new(row_label("FLOAT")));
            for (bits, label, hover) in [
                (false, "value", "The value stored as a float"),
                (
                    true,
                    "bits",
                    "The value's bits read as a float (0x3F800000 → 1 as f32)",
                ),
            ] {
                if chip(ui, label, self.float_bits == bits)
                    .on_hover_text(hover)
                    .clicked()
                {
                    self.float_bits = bits;
                }
            }
        });
        let zero = Value::from(0);
        let v = self.panel_value().unwrap_or(&zero);
        // Bits mode reads the low 64 bits whatever the word size, so an f64 pattern fits.
        let raw = Word::new(v, 64, false).raw;
        let floats = [Width::F64, Width::F32].map(|width| {
            if self.float_bits {
                Float::from_bits(raw, width)
            } else {
                Float::from_value(v, width)
            }
        });
        let ctx = ui.ctx().clone();
        for f in floats {
            // Copy what this mode is for: the bits of a value, or the value of some bits.
            let copy = if self.float_bits {
                f.short.clone()
            } else {
                format!("0x{}", f.hex())
            };
            if float_row(ui, &f, &copy) {
                self.copy(&ctx, &copy, name(f.width));
            }
        }
    }

    pub(super) fn set_grouping(&mut self, grouping: Grouping) {
        self.grouping = grouping;
        self.save_state("grouping", &grouping.to_state());
    }

    /// Right-click on a base row: edit, copy, and how digits are grouped (R-20).
    fn row_menu(&mut self, ui: &mut egui::Ui, base: Base) {
        let ctx = ui.ctx().clone();
        if ui.button(format!("Edit {}", base.name())).clicked() {
            self.start_row_edit(&ctx, base);
            ui.close();
        }
        if ui.button(format!("Copy {}", base.name())).clicked() {
            self.copy_base(&ctx, base);
            ui.close();
        }
        ui.separator();
        let mut g = self.grouping;
        ui.label(RichText::new("HEX / BIN groups").color(TEXT_3));
        for &(groups, _, label) in &RADIX_GROUPS {
            ui.radio_value(&mut g.radix, groups, label);
        }
        ui.label(RichText::new("DEC separator").color(TEXT_3));
        for &(sep, _, label) in &DEC_SEPS {
            ui.radio_value(&mut g.dec, sep, RichText::new(label).font(mono(BODY)));
        }
        if g != self.grouping {
            self.set_grouping(g);
        }
    }

    /// A base row being typed in: every valid edit replaces the input with the matching
    /// literal, so the result, the other rows and the bit grid follow as you type.
    fn edit_row(&mut self, ui: &mut egui::Ui, base: Base) {
        let Some(edit) = &mut self.row_edit else {
            return;
        };
        let color = if edit.error.is_some() {
            ERROR
        } else {
            ui.visuals().strong_text_color()
        };
        let response = ui
            .horizontal_wrapped(|ui| {
                ui.add_sized(
                    [LABEL_W, 20.0],
                    egui::Label::new(
                        RichText::new(base.name().to_uppercase())
                            .font(mono(SMALL))
                            .color(ACCENT),
                    ),
                );
                let response = ui.add(
                    egui::TextEdit::singleline(&mut edit.text)
                        .id(row_edit_id())
                        .font(mono(VALUE))
                        .text_color(color)
                        .desired_width(ui.available_width().min(560.0)),
                );
                if let Some(error) = &edit.error {
                    ui.label(RichText::new(error).font(mono(SMALL)).color(ERROR));
                }
                response
            })
            .inner
            .on_hover_text("Enter or click away to keep, Esc to undo");
        if response.changed() {
            match row_literal(
                base,
                &edit.text,
                self.settings.word_bits,
                self.settings.signed,
            ) {
                Ok(text) => {
                    edit.error = None;
                    if text != self.input {
                        self.recall = None;
                        self.input = text;
                        self.input_changed();
                    }
                }
                Err(e) => edit.error = Some(e),
            }
        }
        // Enter, Tab and clicks elsewhere take the focus; Esc does too (egui clears it).
        if !response.has_focus() {
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            self.end_row_edit(escape);
        }
    }

    /// One "HEX  FFFF 0000" row: click copies, double-click edits.
    fn base_row(&self, ui: &mut egui::Ui, w: &Word, base: Base) -> egui::Response {
        let text = row_text(w, base, self.settings.signed, self.grouping);
        // The other reading of the same bits, when it differs (R-21).
        let other = match base {
            Base::Dec if self.settings.signed && w.signed() < 0 => {
                Some(format!("unsigned {}", w.unsigned()))
            }
            Base::Dec if !self.settings.signed && w.signed() < 0 => {
                Some(format!("signed {}", w.signed()))
            }
            _ => None,
        };

        let label = row_label(&base.name().to_uppercase());
        let response = copy_row(ui, label, |ui| {
            ui.add(
                egui::Label::new(RichText::new(&text).font(mono(VALUE)).color(TEXT))
                    .wrap()
                    .selectable(false),
            );
            if let Some(other) = other {
                ui.label(RichText::new(other).font(mono(SMALL)).color(TEXT_3));
            }
        });
        let shortcut = base.name().chars().next().unwrap().to_ascii_uppercase();
        response.on_hover_text(format!(
            "Click to copy as {} (Ctrl+Shift+{shortcut})\nDouble-click to type a {} value\nRight-click for digit grouping",
            literal(w, base, self.settings.signed),
            base.name(),
        ))
    }

    /// The bits, most significant first. Click toggles a bit; dragging paints the same state
    /// across bits. Returns the new bits if any changed.
    fn bit_grid(&mut self, ui: &mut egui::Ui, w: &Word) -> Option<u64> {
        let per_line_width = |n: u32| {
            n as f32 * BIT_W
                + (n / 4) as f32 * NIBBLE_GAP
                + (n / 8) as f32 * (BYTE_GAP - NIBBLE_GAP)
        };
        let per_line = [32u32, 16, 8]
            .into_iter()
            .find(|&n| n <= w.bits && per_line_width(n) <= ui.available_width())
            .unwrap_or(8)
            .min(w.bits);

        let (pointer, primary_down, primary_pressed) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
            )
        });
        // A quick click can press and release within one frame, so the press itself toggles;
        // the drag state only matters while the button stays down.
        if !primary_down && !primary_pressed {
            self.bit_drag = None;
        }
        let mut raw = w.raw;
        let mut any_hovered = false;
        let painter = ui.painter().clone();

        for line in 0..w.bits / per_line {
            let high = w.bits - 1 - line * per_line;
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(per_line_width(per_line), BIT_H + 16.0),
                Sense::click_and_drag(),
            );
            let mut x = rect.left();
            for k in 0..per_line {
                let i = high - k;
                let bit_rect = egui::Rect::from_min_size(
                    egui::pos2(x, rect.top()),
                    egui::vec2(BIT_W - 2.0, BIT_H),
                );
                let on = raw >> i & 1 == 1;
                let hovered =
                    pointer.is_some_and(|p| bit_rect.expand2(egui::vec2(1.0, 0.0)).contains(p));
                any_hovered |= hovered;

                if hovered && primary_pressed {
                    self.bit_drag = Some(!on);
                    raw ^= 1 << i;
                } else if let (true, Some(target)) = (hovered && primary_down, self.bit_drag)
                    && on != target
                {
                    raw ^= 1 << i;
                }
                let on = raw >> i & 1 == 1;

                let fill = if hovered {
                    ui.visuals().widgets.hovered.weak_bg_fill
                } else {
                    ui.visuals().extreme_bg_color
                };
                painter.rect_filled(bit_rect, 2.0, fill);
                let color = if on { ACCENT } else { TEXT_3 };
                painter.text(
                    bit_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if on { "1" } else { "0" },
                    mono(BODY),
                    color,
                );
                if i.is_multiple_of(4) {
                    painter.text(
                        egui::pos2(bit_rect.right(), bit_rect.bottom() + 2.0),
                        egui::Align2::RIGHT_TOP,
                        i.to_string(),
                        mono(CAPTION - 1.0),
                        TEXT_3,
                    );
                }

                x += BIT_W;
                if i.is_multiple_of(4) {
                    x += if i.is_multiple_of(8) {
                        BYTE_GAP
                    } else {
                        NIBBLE_GAP
                    };
                }
            }
        }
        if any_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        (raw != w.raw).then_some(raw)
    }
}

/// One "f64  3FB9 9999 9999 999A  0.1  rounded" row; sign, exponent and exact value on hover. Returns true when clicked (copy).
fn float_row(ui: &mut egui::Ui, f: &Float, copy: &str) -> bool {
    let mut tags = Vec::new();
    match f.fit {
        Fit::Exact => {}
        Fit::Rounded => tags.push("rounded"),
        Fit::Overflow => tags.push("overflow"),
    }
    if f.category == std::num::FpCategory::Subnormal {
        tags.push("subnormal");
    }
    // One line, unlike a BIN row: a long decimal reading is cut short rather than wrapped
    // under the bits.
    let response = copy_row(ui, row_label(name(f.width)), |ui| {
        ui.horizontal(|ui| float_row_line(ui, f, &tags));
    });
    let exponent = match f.unbiased_exponent() {
        Some(e) => format!("{} (2^{e})", f.exponent),
        None => f.exponent.to_string(),
    };
    response
        .on_hover_text(format!(
            "sign {}, exponent {exponent}, mantissa 0x{:X}\n= {}\n\nClick to copy {copy}",
            u8::from(f.negative),
            f.mantissa,
            f.exact,
        ))
        .clicked()
}

fn float_row_line(ui: &mut egui::Ui, f: &Float, tags: &[&str]) {
    ui.label(
        RichText::new(group(&f.hex(), 4, ' '))
            .font(mono(VALUE))
            .color(TEXT),
    );
    ui.add_space(8.0);
    let tags = tags.join(" ");
    // Room for the tags is kept, so truncating the decimal never pushes them off the row.
    let tags_width = if tags.is_empty() {
        0.0
    } else {
        let galley = ui
            .painter()
            .layout_no_wrap(tags.clone(), mono(SMALL), TEXT_3);
        galley.size().x + ui.spacing().item_spacing.x
    };
    let color = if f.fit == Fit::Overflow { WARN } else { TEXT_2 };
    ui.scope(|ui| {
        ui.set_max_width((ui.available_width() - tags_width).max(0.0));
        ui.add(
            egui::Label::new(RichText::new(&f.short).font(mono(VALUE)).color(color))
                .truncate()
                .selectable(false),
        );
    });
    if !tags.is_empty() {
        ui.label(RichText::new(tags).font(mono(SMALL)).color(TEXT_3));
    }
}

fn name(width: Width) -> &'static str {
    match width {
        Width::F32 => "f32",
        Width::F64 => "f64",
    }
}

/// A "HEX  FFFF 0000" row: the label in a fixed column, the contents wrapping in their own
/// column beside it (a hanging indent), so a 64-bit BIN row that breaks between nibble groups
/// still lines up under its first digits.
fn copy_row(
    ui: &mut egui::Ui,
    label: RichText,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    // As tall as a line of values, so the label centres on the first line's text.
    let line = ui.fonts_mut(|f| f.row_height(&mono(VALUE)));
    // Reserved before the row is drawn, so the hover fill sits behind its text.
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui
        .horizontal_top(|ui| {
            ui.add_sized([LABEL_W, line], egui::Label::new(label).selectable(false));
            ui.vertical(|ui| ui.horizontal_wrapped(contents));
        })
        .response
        .interact(Sense::click());
    if response.hovered() {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(response.rect.expand2(egui::vec2(XS, 1.0)), 4.0, CONTROL),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The label column of the base and float rows.
const LABEL_W: f32 = 36.0;

fn row_label(text: &str) -> RichText {
    RichText::new(text).font(mono(SMALL)).color(TEXT_3)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    Hex,
    Dec,
    Oct,
    Bin,
}

impl Base {
    fn name(self) -> &'static str {
        match self {
            Base::Hex => "hex",
            Base::Dec => "dec",
            Base::Oct => "oct",
            Base::Bin => "bin",
        }
    }

    fn radix(self) -> u32 {
        match self {
            Base::Hex => 16,
            Base::Dec => 10,
            Base::Oct => 8,
            Base::Bin => 2,
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Base::Hex => "0x",
            Base::Dec => "",
            Base::Oct => "0o",
            Base::Bin => "0b",
        }
    }

    fn digits(self, n: u64) -> String {
        match self {
            Base::Hex => format!("{n:X}"),
            Base::Dec => n.to_string(),
            Base::Oct => format!("{n:o}"),
            Base::Bin => format!("{n:b}"),
        }
    }
}

/// How HEX and BIN digits are grouped (OCT follows in threes unless grouping is off).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RadixGroups {
    /// `FFFF 0000`, `1111 0000`.
    #[default]
    Four,
    /// `FF 00`, `11110000 00001111`.
    Bytes,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DecSep {
    #[default]
    Comma,
    Underscore,
    Space,
    Off,
}

/// Digit grouping in the base rows (R-20). Only what's shown: copies stay plain literals.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grouping {
    pub radix: RadixGroups,
    pub dec: DecSep,
}

/// (choice, saved as, menu label)
const RADIX_GROUPS: [(RadixGroups, &str, &str); 3] = [
    (RadixGroups::Four, "4", "4 digits"),
    (RadixGroups::Bytes, "bytes", "bytes"),
    (RadixGroups::Off, "none", "none"),
];
const DEC_SEPS: [(DecSep, &str, &str); 4] = [
    (DecSep::Comma, "comma", "1,000,000"),
    (DecSep::Underscore, "underscore", "1_000_000"),
    (DecSep::Space, "space", "1 000 000"),
    (DecSep::Off, "none", "1000000"),
];

type Table<T> = [(T, &'static str, &'static str)];

fn entry<T: PartialEq>(table: &'static Table<T>, x: T) -> &'static (T, &'static str, &'static str) {
    table.iter().find(|e| e.0 == x).unwrap_or(&table[0])
}

/// The choice after `x` in a table, wrapping around.
fn next<T: PartialEq + Copy>(table: &'static Table<T>, x: T) -> T {
    let i = table.iter().position(|e| e.0 == x).unwrap_or(0);
    table[(i + 1) % table.len()].0
}

impl RadixGroups {
    pub fn next(self) -> Self {
        next(&RADIX_GROUPS, self)
    }

    pub fn label(self) -> &'static str {
        entry(&RADIX_GROUPS, self).2
    }

    /// Digits per group in a base's row.
    fn size(self, base: Base) -> Option<usize> {
        match (self, base) {
            (RadixGroups::Off, _) => None,
            (_, Base::Oct | Base::Dec) => Some(3),
            (RadixGroups::Four, _) => Some(4),
            (RadixGroups::Bytes, Base::Hex) => Some(2),
            (RadixGroups::Bytes, Base::Bin) => Some(8),
        }
    }
}

impl DecSep {
    pub fn next(self) -> Self {
        next(&DEC_SEPS, self)
    }

    pub fn label(self) -> &'static str {
        entry(&DEC_SEPS, self).2
    }

    fn char(self) -> Option<char> {
        match self {
            DecSep::Comma => Some(','),
            DecSep::Underscore => Some('_'),
            DecSep::Space => Some(' '),
            DecSep::Off => None,
        }
    }
}

impl Grouping {
    /// Saved as `"<groups> <separator>"`, e.g. `4 comma`.
    fn to_state(self) -> String {
        format!(
            "{} {}",
            entry(&RADIX_GROUPS, self.radix).1,
            entry(&DEC_SEPS, self.dec).1
        )
    }

    /// Unknown parts keep their default.
    pub fn from_state(s: &str) -> Self {
        let mut parts = s.split(' ');
        let mut g = Grouping::default();
        if let Some(e) = parts
            .next()
            .and_then(|p| RADIX_GROUPS.iter().find(|e| e.1 == p))
        {
            g.radix = e.0;
        }
        if let Some(e) = parts
            .next()
            .and_then(|p| DEC_SEPS.iter().find(|e| e.1 == p))
        {
            g.dec = e.0;
        }
        g
    }
}

/// A row's digits as shown: zero-padded to the word for HEX and BIN, then grouped.
fn row_text(w: &Word, base: Base, signed: bool, g: Grouping) -> String {
    let (sign, digits) = match base {
        Base::Hex => (
            "",
            format!(
                "{:0width$X}",
                w.unsigned(),
                width = w.bits.div_ceil(4) as usize
            ),
        ),
        Base::Bin => (
            "",
            format!("{:0width$b}", w.unsigned(), width = w.bits as usize),
        ),
        Base::Oct => ("", format!("{:o}", w.unsigned())),
        Base::Dec if signed && w.signed() < 0 => ("-", w.signed().unsigned_abs().to_string()),
        Base::Dec if signed => ("", w.signed().to_string()),
        Base::Dec => ("", w.unsigned().to_string()),
    };
    let size = match base {
        Base::Dec => g.dec.char().map(|_| 3),
        _ => g.radix.size(base),
    };
    let sep = match base {
        Base::Dec => g.dec.char().unwrap_or(' '),
        _ => ' ',
    };
    match size {
        Some(n) => format!("{sign}{}", group(&digits, n, sep)),
        None => format!("{sign}{digits}"),
    }
}

/// A base row turned into a text field (R-25).
pub struct RowEdit {
    base: Base,
    text: String,
    /// The input before editing, put back by Esc.
    before: String,
    /// Why the text isn't a number, shown in red until it is again.
    error: Option<String>,
}

fn row_edit_id() -> egui::Id {
    egui::Id::unique("base-row-edit")
}

/// A base row's text field has the keyboard, so the expression input must not take it back.
pub fn editing_row(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.has_focus(row_edit_id()))
}

/// Literal text for a base, the way it's copied: it always parses back as the same number.
fn literal(w: &Word, base: Base, signed: bool) -> String {
    match base {
        Base::Dec if signed => w.signed().to_string(),
        _ => format!("{}{}", base.prefix(), base.digits(w.unsigned())),
    }
}

/// The expression for what's typed in a base row, or why it isn't a number. Separators (`_`,
/// space, and `,` in DEC) and the base's own prefix are allowed; DEC also takes a leading `-`.
/// HEX/OCT/BIN digits that fit the word are bits, so with `signed` a set top bit means a
/// negative number, as in the bit grid (`FF` at 8 bits is `-0x1`). Wider digits stay as they
/// are, so the panel says they don't fit. Empty text is zero.
fn row_literal(base: Base, text: &str, bits: u32, signed: bool) -> Result<String, String> {
    let text = text.trim();
    let (minus, text) = match text.strip_prefix('-') {
        Some(rest) if base == Base::Dec => ("-", rest),
        _ => ("", text),
    };
    let prefix = base.prefix();
    let text = match text.get(..prefix.len()) {
        Some(p) if !prefix.is_empty() && p.eq_ignore_ascii_case(prefix) => &text[prefix.len()..],
        _ => text,
    };
    let mut digits = String::new();
    for c in text.chars() {
        if c == '_' || c == ' ' || (c == ',' && base == Base::Dec) {
            continue;
        }
        if !c.is_digit(base.radix()) {
            return Err(format!("'{c}' isn't a {} digit", base.name()));
        }
        digits.push(c);
    }
    if digits.is_empty() {
        return Ok(format!("{prefix}0"));
    }
    if base == Base::Dec {
        return Ok(format!("{minus}{digits}"));
    }
    match u64::from_str_radix(&digits, base.radix()) {
        Ok(raw) if signed && (bits == 64 || raw >> bits == 0) => {
            let w = Word {
                raw,
                bits,
                fraction_dropped: false,
                wrapped: false,
            };
            match w.signed() {
                n if n < 0 => Ok(format!("-{prefix}{}", base.digits(n.unsigned_abs()))),
                _ => Ok(format!("{prefix}{digits}")),
            }
        }
        _ => Ok(format!("{prefix}{digits}")),
    }
}

/// `#RRGGBB` / `0xRRGGBB` as RGB, plus alpha for `#RRGGBBAA`. Only a lone literal counts, so
/// ordinary numbers don't grow a colour swatch. Eight digits need `#`: `0x3F800000` is a float
/// pattern or an address far more often than a colour.
fn colour_literal(src: &str) -> Option<([u8; 3], Option<u8>)> {
    let src = src.trim();
    let (digits, lengths): (&str, &[usize]) = if let Some(d) = src.strip_prefix('#') {
        (d, &[6, 8])
    } else {
        (src.strip_prefix("0x").or(src.strip_prefix("0X"))?, &[6])
    };
    if !lengths.contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    let alpha = if digits.len() == 8 {
        Some(byte(6)?)
    } else {
        None
    };
    Some(([byte(0)?, byte(2)?, byte(4)?], alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_literals() {
        assert_eq!(colour_literal("0xFF8800"), Some(([255, 136, 0], None)));
        assert_eq!(
            colour_literal(" #ff880080 "),
            Some(([255, 136, 0], Some(128)))
        );
        assert_eq!(colour_literal("0X000000"), Some(([0, 0, 0], None)));
        for src in [
            "0xFF88",
            "0xFF88001",
            "0xFF8800 + 1",
            "0x3F800000",
            "#12",
            "16746496",
            "0xGG8800",
            "",
        ] {
            assert_eq!(colour_literal(src), None, "{src}");
        }
    }

    #[test]
    fn rows_group_as_configured() {
        let w = Word::new(&Value::from(-1234567), 32, true);
        let text = |base, radix, dec| row_text(&w, base, true, Grouping { radix, dec });
        use {DecSep as D, RadixGroups as R};
        assert_eq!(text(Base::Hex, R::Four, D::Comma), "FFED 2979");
        assert_eq!(text(Base::Hex, R::Bytes, D::Comma), "FF ED 29 79");
        assert_eq!(text(Base::Hex, R::Off, D::Comma), "FFED2979");
        assert_eq!(
            text(Base::Bin, R::Bytes, D::Comma),
            "11111111 11101101 00101001 01111001"
        );
        assert_eq!(text(Base::Bin, R::Four, D::Comma).len(), 32 + 7);
        assert_eq!(text(Base::Oct, R::Four, D::Comma), "37 773 224 571");
        assert_eq!(text(Base::Oct, R::Off, D::Comma), "37773224571");
        assert_eq!(text(Base::Dec, R::Off, D::Comma), "-1,234,567");
        assert_eq!(text(Base::Dec, R::Four, D::Underscore), "-1_234_567");
        assert_eq!(text(Base::Dec, R::Four, D::Space), "-1 234 567");
        assert_eq!(text(Base::Dec, R::Four, D::Off), "-1234567");
        assert_eq!(
            row_text(&w, Base::Dec, false, Grouping::default()),
            "4,293,732,729"
        );
        let byte = Word::new(&Value::from(5), 8, false);
        assert_eq!(row_text(&byte, Base::Hex, false, Grouping::default()), "05");
    }

    #[test]
    fn grouping_round_trips_through_state() {
        for &(radix, ..) in &RADIX_GROUPS {
            for &(dec, ..) in &DEC_SEPS {
                let g = Grouping { radix, dec };
                assert_eq!(Grouping::from_state(&g.to_state()), g);
            }
        }
        assert_eq!(Grouping::from_state("junk"), Grouping::default());
        assert_eq!(Grouping::from_state(""), Grouping::default());
        assert_eq!(RadixGroups::Off.next(), RadixGroups::Four);
        assert_eq!(DecSep::Comma.next(), DecSep::Underscore);
    }

    #[test]
    fn row_text_becomes_a_literal() {
        let lit = |base, text| row_literal(base, text, 32, false);
        assert_eq!(lit(Base::Hex, "ff"), Ok("0xff".into()));
        assert_eq!(lit(Base::Hex, "0xDEAD_BEEF"), Ok("0xDEADBEEF".into()));
        assert_eq!(lit(Base::Hex, "0XFF 00"), Ok("0xFF00".into()));
        assert_eq!(lit(Base::Oct, "0o17"), Ok("0o17".into()));
        assert_eq!(lit(Base::Bin, "1010 0101"), Ok("0b10100101".into()));
        assert_eq!(lit(Base::Dec, "-1,234_567 8"), Ok("-12345678".into()));
        assert_eq!(lit(Base::Dec, "007"), Ok("007".into()));
        for base in [Base::Hex, Base::Dec, Base::Oct, Base::Bin] {
            let zero = row_literal(base, "  ", 8, true).unwrap();
            let value = crate::engine::eval(&zero, None, &Default::default()).unwrap();
            assert_eq!(value, Value::from(0), "{zero}");
        }
    }

    #[test]
    fn row_text_rejects_other_digits() {
        let lit = |base, text| row_literal(base, text, 32, false);
        assert_eq!(lit(Base::Hex, "fg"), Err("'g' isn't a hex digit".into()));
        assert!(lit(Base::Oct, "8").is_err());
        assert!(lit(Base::Bin, "102").is_err());
        assert!(lit(Base::Dec, "1.5").is_err());
        assert!(lit(Base::Hex, "-1").is_err(), "only DEC takes a sign");
        assert!(lit(Base::Hex, "1,000").is_err(), "only DEC takes commas");
        assert!(lit(Base::Dec, "1-2").is_err());
        assert!(lit(Base::Bin, "0x1").is_err(), "another base's prefix");
    }

    #[test]
    fn row_digits_are_bits_in_a_signed_word() {
        assert_eq!(row_literal(Base::Hex, "FF", 8, true), Ok("-0x1".into()));
        assert_eq!(row_literal(Base::Hex, "7F", 8, true), Ok("0x7F".into()));
        assert_eq!(
            row_literal(Base::Bin, "10000000", 8, true),
            Ok("-0b10000000".into())
        );
        assert_eq!(
            row_literal(Base::Oct, "177777", 16, true),
            Ok("-0o1".into())
        );
        assert_eq!(
            row_literal(Base::Hex, "8000000000000000", 64, true),
            Ok("-0x8000000000000000".into())
        );
        assert_eq!(row_literal(Base::Hex, "FF", 8, false), Ok("0xFF".into()));
        // Wider than the word: left alone, so the panel says it doesn't fit.
        assert_eq!(row_literal(Base::Hex, "1FF", 8, true), Ok("0x1FF".into()));
        let wide = "1".repeat(80);
        assert_eq!(
            row_literal(Base::Bin, &wide, 64, true),
            Ok(format!("0b{wide}"))
        );
        // DEC is a number, not bits.
        assert_eq!(row_literal(Base::Dec, "255", 8, true), Ok("255".into()));
    }

    #[test]
    fn edited_literals_read_back_as_the_same_bits() {
        let settings = crate::engine::Settings::default();
        for (bits, signed) in [(8, true), (8, false), (16, true), (64, true), (64, false)] {
            for raw in [0u64, 1, 0x7F, 0x80, 0xFF, u64::MAX] {
                let w = Word::new(&Value::from(dashu::integer::IBig::from(raw)), bits, false);
                for base in [Base::Hex, Base::Dec, Base::Oct, Base::Bin] {
                    let shown = literal(&w, base, signed);
                    let typed = shown.trim_start_matches(base.prefix());
                    let src = row_literal(base, typed, bits, signed).unwrap();
                    let back = crate::engine::eval(&src, None, &settings).unwrap();
                    assert_eq!(Word::new(&back, bits, signed).raw, w.raw, "{src}");
                }
            }
        }
    }
}
